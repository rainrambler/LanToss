# LanToss protocol `lantoss/1`

LanToss uses HTTPS (TLS 1.3) with post-quantum mutual TLS on port `53317`.
There is no plaintext peer API and no cloud relay.

## Identity

Every installation creates a self-signed ML-DSA-65 certificate and a stable device ID.
The certificate fingerprint is the SHA-256 of the DER certificate, formatted as
uppercase colon-separated hex.

- First contact is trust-on-first-use (TOFU): the peer fingerprint is stored.
- Later connections with a different fingerprint are rejected.
- Client certificates are mandatory on every peer connection.
- `lantoss/1` is intentionally not compatible with LocalSend or LANDrop.

## Cryptography

`lantoss/1` is post-quantum only. There is no classical fallback:

| Purpose | Algorithm |
| --- | --- |
| Protocol version | TLS 1.3 only (TLS 1.2 disabled) |
| Key exchange | X25519MLKEM768 (ML-KEM-768 + X25519 hybrid) |
| Identity / handshake signatures | ML-DSA-65 (FIPS 204) |
| Record protection | AES-256-GCM or ChaCha20-Poly1305 |
| Certificate fingerprint | SHA-256 of the DER certificate |

The peer API and client both pin X25519MLKEM768, ML-DSA-65 and 256-bit AEAD
suites in the rustls provider. Peers built with the old ECDSA identity must
generate a new certificate; existing identities and peer fingerprints are not
migrated. See [POST-QUANTUM.md](POST-QUANTUM.md) for the migration design.

## Discovery

Devices send a JSON packet to `239.255.77.77:53317` every two seconds:

```json
{
  "magic": "lantoss/1",
  "device": {
    "id": "uuid",
    "alias": "Studio Mac",
    "deviceType": "desktop",
    "fingerprint": "AA:BB:...",
    "port": 53317,
    "protocol": "lantoss/1",
    "version": "0.1.0"
  }
}
```

The socket joins the multicast group on the primary LAN interface. Discovery is
best-effort; manual `IP[:port]` peers are always supported.

## Peer API

All endpoints require a valid client certificate. Transfer endpoints additionally
require `X-Transfer-Token`, a random per-transfer secret sent in the request.

| Method | Path | Purpose |
| --- | --- | --- |
| `GET` | `/api/v1/info` | device metadata and fingerprint |
| `POST` | `/api/v1/transfers` | create an incoming transfer request |
| `GET` | `/api/v1/transfers/{id}` | poll status / received bytes |
| `PUT` | `/api/v1/transfers/{id}/files/{index}` | stream one file |
| `POST` | `/api/v1/transfers/{id}/complete` | finalize after all files |
| `POST` | `/api/v1/transfers/{id}/cancel` | cancel |

The **local** UI API additionally exposes `GET /api/incoming/{id}/text`, which
returns `{ "text": "..." }` for a received text message (read back from the saved
`.txt`, capped at 128 KiB). It is deliberately not part of `Snapshot`, which is
pushed over SSE every few frames.

### Create request

`POST /api/v1/transfers` body:

```json
{
  "id": "uuid",
  "sender": {
    "id": "uuid",
    "alias": "Studio Mac",
    "deviceType": "desktop",
    "fingerprint": "AA:BB:...",
    "port": 53317,
    "protocol": "lantoss/1",
    "version": "0.1.0"
  },
  "files": [
    {
      "name": "photo.jpg",
      "relativePath": "trip/photo.jpg",
      "size": 123456,
      "mime": "image/jpeg"
    }
  ],
  "totalSize": 123456,
  "message": "optional"
}
```

A text message is a **single-file transfer** whose entry carries `"kind": "text"`:

```json
"files": [{
  "name": "文本-20261106-2110.txt",
  "relativePath": "文本-20261106-2110.txt",
  "size": 149,
  "mime": "text/plain",
  "kind": "text"
}]
```

- `kind` is optional and defaults to a regular file. Because the field is
  additive, a peer that predates it simply saves the `.txt` and still works.
- Text is limited to 128 KiB (`MAX_TEXT_BYTES`), must be the only entry, and
  always uses `text/plain`. Unknown `kind` values are treated as regular files
  so a future marker never blocks a transfer.
- The body is uploaded through the normal `PUT .../files/0` stream, so there is
  no separate endpoint and no inline payload in the create request.

The receiver answers `202 Accepted` with `{ "id": "...", "status": "pending" }`.
The sender polls until `accepted`, then uploads files in order.

### Upload

```http
PUT /api/v1/transfers/{id}/files/{index} HTTP/1.1
Content-Type: application/octet-stream
Content-Length: 123456
X-Transfer-Token: <token>

<raw bytes>
```

The receiver writes to `<name>.lantoss-part`, enforces the declared length,
computes SHA-256, and atomically renames the file after a successful body.
Paths are sanitized: absolute paths, `..`, drive letters and reserved Windows
names are rejected.

### Complete

```json
{ "id": "...", "status": "completed", "received": 123456, "files": 1 }
```

The receiver refuses completion if any file is incomplete or missing.

## Local UI API

The browser UI is served on `127.0.0.1:53318` only. `/api/*` requires the random
`X-LanToss-Token` injected into the HTML; the token is regenerated each start.
The Host header is validated to reduce DNS-rebinding risk.

## Failure behavior

- TLS or fingerprint mismatch: connection rejected before HTTP.
- Wrong transfer token: `401 Unauthorized`.
- Length mismatch: upload rejected, `.part` removed, transfer marked failed.
- Receiver goes offline during a transfer: sender marks the transfer failed;
  there is no resume in protocol v1.
