import Foundation
import Darwin

/// Bridges Bonjour discovery to the Rust daemon.
///
/// Multicast discovery needs Apple's restricted
/// `com.apple.developer.networking.multicast` entitlement. Until it is granted
/// the app publishes and browses `_lantoss._tcp` with Network.framework's
/// legacy NetService API (which only needs local network permission) and
/// injects the resolved peers through `lantoss_ios_note_peer`. The TCP/TLS
/// transfer protocol is unchanged.
final class LanTossBonjour: NSObject, NetServiceBrowserDelegate, NetServiceDelegate {
    static let shared = LanTossBonjour()

    private struct Peer {
        let id: String
        let alias: String
        let deviceType: String
        let fingerprint: String
        let port: UInt16
        let ip: String
    }

    private let serviceType = "_lantoss._tcp."
    private var started = false
    private var browser: NetServiceBrowser?
    private var published: NetService?
    private var services: [String: NetService] = [:]
    private var peers: [String: Peer] = [:]
    private var timer: Timer?

    private override init() {
        super.init()
    }

    func start() {
        guard !started else { return }
        guard let info = LanTossRuntime.shared.localInfo() else { return }
        started = true

        let browser = NetServiceBrowser()
        browser.delegate = self
        browser.searchForServices(ofType: serviceType, inDomain: "local.")
        self.browser = browser

        publish(info: info)

        timer?.invalidate()
        timer = Timer.scheduledTimer(withTimeInterval: 2.0, repeats: true) { [weak self] _ in
            self?.tick()
        }
    }

    func stop() {
        guard started else { return }
        started = false
        timer?.invalidate()
        timer = nil
        browser?.stop()
        browser?.delegate = nil
        browser = nil
        published?.stop()
        published?.delegate = nil
        published = nil
        for service in services.values {
            service.stop()
            service.delegate = nil
        }
        services.removeAll()
        peers.removeAll()
    }

    private func publish(info: [String: Any]) {
        guard let id = info["id"] as? String,
              let alias = info["alias"] as? String,
              let deviceType = info["deviceType"] as? String,
              let fingerprint = info["fingerprint"] as? String,
              let port = (info["port"] as? NSNumber)?.intValue, port > 0,
              let protocolName = info["protocol"] as? String,
              let version = info["version"] as? String else {
            return
        }
        let shortID = truncateUTF8(id, maxBytes: 6)
        let trimmedAlias = truncateUTF8(alias, maxBytes: 48)
            .trimmingCharacters(in: .whitespacesAndNewlines)
        let serviceName = "\(trimmedAlias.isEmpty ? "LanToss" : trimmedAlias)-\(shortID)"
        // TXT record values are limited to 255 bytes each, and service names to
        // 63-byte DNS labels; truncate on a UTF-8 boundary to keep both valid.
        let txt: [String: Data] = [
            "id": Data(truncateUTF8(id, maxBytes: 64).utf8),
            "alias": Data(truncateUTF8(alias, maxBytes: 200).utf8),
            "type": Data(truncateUTF8(deviceType, maxBytes: 32).utf8),
            "fp": Data(truncateUTF8(fingerprint.lowercased(), maxBytes: 64).utf8),
            "port": Data(String(port).utf8),
            "proto": Data(truncateUTF8(protocolName, maxBytes: 32).utf8),
            "ver": Data(truncateUTF8(version, maxBytes: 32).utf8),
        ]
        let service = NetService(
            domain: "local.",
            type: serviceType,
            name: serviceName,
            port: Int32(port)
        )
        service.delegate = self
        _ = service.setTXTRecord(NetService.data(fromTXTRecord: txt))
        published?.stop()
        published?.delegate = nil
        published = service
        service.publish()
    }

    private func truncateUTF8(_ value: String, maxBytes: Int) -> String {
        guard value.utf8.count > maxBytes else { return value }
        var result = ""
        var used = 0
        for character in value {
            let size = String(character).utf8.count
            if used + size > maxBytes { break }
            result.append(character)
            used += size
        }
        return result
    }

    private func tick() {
        for (name, service) in services where peers[name] == nil {
            service.resolve(withTimeout: 3)
        }
        for peer in peers.values {
            _ = LanTossRuntime.shared.notePeer(
                id: peer.id,
                alias: peer.alias,
                deviceType: peer.deviceType,
                fingerprint: peer.fingerprint,
                port: peer.port,
                ip: peer.ip
            )
        }
    }

    // MARK: - NetServiceBrowserDelegate

    func netServiceBrowser(
        _ browser: NetServiceBrowser,
        didFind service: NetService,
        moreComing: Bool
    ) {
        guard !service.name.isEmpty else { return }
        if let existing = services[service.name], existing !== service {
            existing.stop()
            existing.delegate = nil
        }
        service.delegate = self
        services[service.name] = service
        service.resolve(withTimeout: 5)
    }

    func netServiceBrowser(
        _ browser: NetServiceBrowser,
        didRemove service: NetService,
        moreComing: Bool
    ) {
        peers.removeValue(forKey: service.name)
        if let existing = services.removeValue(forKey: service.name) {
            existing.stop()
            existing.delegate = nil
        }
    }

    func netServiceBrowser(
        _ browser: NetServiceBrowser,
        didNotSearch errorDict: [String: NSNumber]
    ) {
        // Local Network permission denied or Bonjour unavailable. Manual IP
        // entry in the web UI keeps working.
    }

    // MARK: - NetServiceDelegate

    func netServiceDidResolveAddress(_ sender: NetService) {
        guard let peer = parse(service: sender) else { return }
        if let localID = LanTossRuntime.shared.localInfo()?["id"] as? String, localID == peer.id {
            // Drop our own published service so it is not re-resolved forever.
            services.removeValue(forKey: sender.name)
            sender.stop()
            sender.delegate = nil
            return
        }
        peers[sender.name] = peer
        _ = LanTossRuntime.shared.notePeer(
            id: peer.id,
            alias: peer.alias,
            deviceType: peer.deviceType,
            fingerprint: peer.fingerprint,
            port: peer.port,
            ip: peer.ip
        )
    }

    func netService(_ sender: NetService, didNotResolve errorDict: [String: NSNumber]) {
        // Keep the service in `services`; the 2-second timer retries resolution.
    }

    func netServiceDidPublish(_ sender: NetService) {}

    func netService(_ sender: NetService, didNotPublish errorDict: [String: NSNumber]) {}

    // MARK: - Parsing

    private func parse(service: NetService) -> Peer? {
        let txt = txtRecord(service)
        guard let id = txt["id"], !id.isEmpty,
              let alias = txt["alias"], !alias.isEmpty,
              let deviceType = txt["type"], !deviceType.isEmpty,
              let fingerprint = txt["fp"], fingerprint.count == 64 else {
            return nil
        }
        if let protocolName = txt["proto"], protocolName != "lantoss/1" {
            return nil
        }
        let port: UInt16
        if let portText = txt["port"], let parsed = UInt16(portText), parsed > 0 {
            port = parsed
        } else if service.port > 0, let parsed = UInt16(exactly: service.port) {
            port = parsed
        } else {
            return nil
        }
        guard let addresses = service.addresses, let ip = ipv4Address(addresses) else {
            return nil
        }
        return Peer(
            id: id,
            alias: alias,
            deviceType: deviceType,
            fingerprint: fingerprint.lowercased(),
            port: port,
            ip: ip
        )
    }

    private func txtRecord(_ service: NetService) -> [String: String] {
        guard let data = service.txtRecordData() else { return [:] }
        let dictionary = NetService.dictionary(fromTXTRecord: data)
        var result: [String: String] = [:]
        for (key, value) in dictionary {
            if let text = String(data: value, encoding: .utf8) {
                result[key.lowercased()] = text
            }
        }
        return result
    }

    private func ipv4Address(_ addresses: [Data]) -> String? {
        for data in addresses {
            guard data.count >= MemoryLayout<sockaddr_in>.size else { continue }
            var address = sockaddr_in()
            data.withUnsafeBytes { raw in
                guard let base = raw.baseAddress else { return }
                withUnsafeMutableBytes(of: &address) { destination in
                    destination.copyMemory(
                        from: UnsafeRawBufferPointer(
                            start: base,
                            count: MemoryLayout<sockaddr_in>.size
                        )
                    )
                }
            }
            guard Int32(address.sin_family) == AF_INET else { continue }
            var host = [CChar](repeating: 0, count: Int(INET_ADDRSTRLEN))
            var sinAddress = address.sin_addr
            if inet_ntop(AF_INET, &sinAddress, &host, socklen_t(INET_ADDRSTRLEN)) != nil {
                let ip = String(cString: host)
                if !ip.isEmpty && ip != "127.0.0.1" && ip != "0.0.0.0" {
                    return ip
                }
            }
        }
        return nil
    }
}
