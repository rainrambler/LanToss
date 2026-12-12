# Architecture

LanToss keeps the protocol and transfer engine in one Rust library. Desktop,
Web and Android are presentation layers over the same `AppState` and HTTP/TLS
stack.

## Process layout

```text
Desktop / CLI
  main.rs ──► AppState ──► HTTP API (TLS, :53317)
                 │          HTTP UI  (loopback, :53318)
                 └──► discovery (UDP multicast, :53317)

Android
  MainActivity (WebView) ──► local HTTP :53318
  LanTossService (foreground) ──► JNI ──► same Rust library
                                           │
                                           └──► TLS API :53317
```

- `src/main.rs` parses CLI arguments, prepares paths/settings, starts the
  server, and chooses native or Web UI.
- `src/native.rs` is the eframe/egui front-end. Sending from the native UI uses
  `client::upload_remote_file` directly.
- `src/http.rs` serves the local UI and the peer API. Browser/Android uploads
  are streamed through `proxy_outgoing_upload` into the same mTLS client.
- `src/state.rs` owns peers, transfers, trust, history and progress. Both
  front-ends render snapshots from it.
- `src/discovery.rs` sends and receives `DiscoveryPacket` JSON over UDP
  multicast.
- `src/client.rs` is a small hyper HTTP/1.1 over rustls client with certificate
  pinning.
- `src/tls.rs` creates and loads self-signed ML-DSA-65 certificates and the
  pinned verifier. The rustls provider exposes only TLS 1.3,
  X25519MLKEM768 and ML-DSA-65; TLS 1.2 and classical key exchange are disabled.
- `src/config.rs` handles settings, identity, trusted peers and path fallbacks.
- `src/scan.rs` expands files and directories into `LocalFile` entries.

## Transfer lifecycle

1. Sender creates a `TransferRequest` and sends `POST /api/v1/transfers`.
2. Receiver stores it as `Pending`; the UI or auto-trust accepts it.
3. Sender polls `GET /api/v1/transfers/{id}` until `Accepted`.
4. Each file is sent as `PUT /api/v1/transfers/{id}/files/{index}` with a
   `Content-Length` and a per-transfer token.
5. Receiver writes to `<name>.lantoss-part`, checks length, computes SHA-256,
   then atomically renames to the final path.
6. Sender calls `POST /api/v1/transfers/{id}/complete`; receiver validates that
   every file is complete.

## Stream sizing

File bodies use 256 KiB read chunks (`client::STREAM_CHUNK_SIZE`), 256 KiB
hyper buffers, and a 256 KiB `BufWriter` on the receive side. This avoids the
4 KiB default turning a Wi-Fi transfer into thousands of tiny TLS/HTTP writes.
Accepted TCP connections also set `TCP_NODELAY`.

## Android

The Android shell deliberately does not reimplement the protocol:

- `NativeBridge.java` loads `liblantoss.so` and exports two JNI methods.
- `src/android_jni.rs` starts the Tokio runtime and the HTTP server, then keeps
  the server in a process-global singleton.
- `LanTossService` is a `dataSync` foreground service; it owns the multicast
  and Wi-Fi locks and keeps the process alive in the background.
- `MainActivity` hosts a WebView pointed at `http://127.0.0.1:<ui-port>` and
  implements `onShowFileChooser` with Android's document picker.

The Android app saves files into the public Download folder
(`/storage/emulated/0/Download/`), one `<sender>-<date>-<time>` sub-folder per
transfer. Writing there with plain paths needs `MANAGE_EXTERNAL_STORAGE` on
Android 11+ (and the legacy `WRITE_EXTERNAL_STORAGE` grant on Android 10 and
older); `AndroidStorage` checks the grant, probes writability and falls back to
`Android/data/com.lantoss.app/files/Download/` when it is missing.

## Ports

| Port | Protocol | Purpose |
| --- | --- | --- |
| `53317` | UDP | discovery multicast |
| `53317` | TCP + TLS | peer API |
| `53318` | TCP + HTTP | local UI, bound to `127.0.0.1` |

## Known limitations

- IPv4 only.
- No resume support; interrupted transfers restart from zero.
- One TLS connection per file; many tiny files pay handshake overhead.
- Android folder selection is not implemented yet.
- Android receives into app-specific external storage, not public Downloads.
