import Foundation
import UIKit

/// Owns the one-process Rust daemon and serializes every FFI call.
final class LanTossRuntime {
    static let shared = LanTossRuntime()

    private let lock = NSLock()
    private var uiPort: Int32 = -1
    private var errorMessage: String?

    private init() {}

    var currentPort: Int32 {
        lock.lock()
        defer { lock.unlock() }
        return uiPort
    }

    var isRunning: Bool { currentPort > 0 }

    var lastError: String? {
        lock.lock()
        defer { lock.unlock() }
        return errorMessage
    }

    /// Received files live in `Documents/Received`, visible in the Files app
    /// (`On My iPhone > LanToss > Received`) thanks to UIFileSharingEnabled.
    var downloadDirectory: URL {
        let fm = FileManager.default
        let documents = fm.urls(for: .documentDirectory, in: .userDomainMask).first
            ?? fm.temporaryDirectory
        return documents.appendingPathComponent("Received", isDirectory: true)
    }

    @discardableResult
    func startIfNeeded() -> Int32 {
        lock.lock()
        defer { lock.unlock() }
        if uiPort > 0 { return uiPort }

        let fm = FileManager.default
        let documents = fm.urls(for: .documentDirectory, in: .userDomainMask).first
            ?? fm.temporaryDirectory
        let support = (try? fm.url(
            for: .applicationSupportDirectory,
            in: .userDomainMask,
            appropriateFor: nil,
            create: true
        )) ?? documents
        let configDir = support.appendingPathComponent("LanToss", isDirectory: true)
        let downloadDir = documents.appendingPathComponent("Received", isDirectory: true)
        do {
            try fm.createDirectory(at: configDir, withIntermediateDirectories: true)
            try fm.createDirectory(at: downloadDir, withIntermediateDirectories: true)
        } catch {
            errorMessage = "Unable to prepare app directories: \(error.localizedDescription)"
            uiPort = -1
            return -1
        }

        let alias = UIDevice.current.name
        let deviceType = UIDevice.current.userInterfaceIdiom == .pad ? "tablet" : "phone"
        var err = [CChar](repeating: 0, count: 1024)
        let port: Int32 = err.withUnsafeMutableBufferPointer { buffer in
            let errPointer = buffer.baseAddress
            let errLength = buffer.count
            return configDir.path.withCString { configPointer in
                downloadDir.path.withCString { downloadPointer in
                    alias.withCString { aliasPointer in
                        deviceType.withCString { typePointer in
                            lantoss_ios_start(
                                configPointer,
                                downloadPointer,
                                aliasPointer,
                                typePointer,
                                53317,
                                53318,
                                errPointer,
                                errLength
                            )
                        }
                    }
                }
            }
        }
        if port > 0 {
            uiPort = port
            errorMessage = nil
        } else {
            uiPort = -1
            let message = err.withUnsafeBufferPointer { buffer -> String in
                guard let base = buffer.baseAddress else { return "" }
                return String(cString: base)
            }
            errorMessage = message.isEmpty ? "LanToss failed to start" : message
        }
        return port
    }

    func stop() {
        lock.lock()
        defer { lock.unlock() }
        if uiPort > 0 {
            lantoss_ios_stop()
            uiPort = -1
        }
    }

    func localInfo() -> [String: Any]? {
        guard let pointer = lantoss_ios_local_info() else { return nil }
        defer { lantoss_ios_free_string(pointer) }
        guard let json = String(validatingUTF8: pointer),
              let data = json.data(using: .utf8),
              let object = try? JSONSerialization.jsonObject(with: data) else {
            return nil
        }
        return object as? [String: Any]
    }

    func notePeer(
        id: String,
        alias: String,
        deviceType: String,
        fingerprint: String,
        port: UInt16,
        ip: String
    ) -> Bool {
        id.withCString { idPointer in
            alias.withCString { aliasPointer in
                deviceType.withCString { typePointer in
                    fingerprint.withCString { fingerprintPointer in
                        ip.withCString { ipPointer in
                            lantoss_ios_note_peer(
                                idPointer,
                                aliasPointer,
                                typePointer,
                                fingerprintPointer,
                                port,
                                ipPointer
                            )
                        }
                    }
                }
            }
        }
    }
}
