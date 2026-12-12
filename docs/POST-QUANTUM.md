# Post-quantum transport migration

LanToss moved its peer transport from classical ECDSA/ECDHE to a
post-quantum-only TLS 1.3 stack. This document records the design, the
migration behaviour, and the verification coverage.

## Goals

- Remove Shor-vulnerable algorithms from the peer transport.
- Protect recorded traffic against "harvest now, decrypt later".
- Keep the existing mutual-TLS, TOFU fingerprint-pinning and HTTP application
  layers unchanged.
- Fail closed: never negotiate a classical fallback.

## Non-goals

- Compatibility with pre-quantum certificates or peers.
- Protecting the local `127.0.0.1` browser UI, which stays plain HTTP and uses a
  per-start bearer token.
- Replacing SHA-256 fingerprint pinning; the public key is no longer secret, so
  the pinning threat model is second-preimage resistance, not collision
  resistance.

## Selected algorithms

| Layer | Algorithm | Notes |
| --- | --- | --- |
| Protocol | TLS 1.3 only | TLS 1.2 support is compiled out of rustls and rejected at config time |
| Key exchange | X25519MLKEM768 | ML-KEM-768 hybridised with X25519; one group only |
| Identity | ML-DSA-65 | FIPS 204, self-signed certificate per device |
| Record protection | AES-256-GCM, ChaCha20-Poly1305 | 256-bit keys; AES-128 is not offered |
| Fingerprint | SHA-256 over the DER certificate | Existing 64-hex format and TOFU storage remain valid |

`ML-DSA-65` is NIST category 3 and keeps certificate and signature sizes
reasonable for a LAN tool. `X25519MLKEM768` is the standard TLS 1.3 hybrid: if
ML-KEM is broken the classical X25519 share still protects the handshake, and
if X25519 falls to Shor the ML-KEM share still protects it.

## Provider policy

`src/tls.rs` builds a custom `rustls::crypto::CryptoProvider` from the
`aws-lc-rs` backend and replaces all three algorithm lists:

- `kx_groups`: `[X25519MLKEM768]`;
- `cipher_suites`: `[TLS13_AES_256_GCM_SHA384, TLS13_CHACHA20_POLY1305_SHA256]`;
- `signature_verification_algorithms`: the aws-lc-rs mapping filtered to
  `ML_DSA_65` only.

Both the server `ClientCertVerifier` and the client `ServerCertVerifier`
advertise and verify only that filtered scheme list. A peer presenting an
ECDSA/RSA/Ed25519 certificate therefore cannot complete `CertificateVerify`,
even though the underlying library knows how to parse those keys.

## Identity migration

- New installations generate an ML-DSA-65 key pair and self-signed certificate.
- On startup, an existing identity is parsed and its private-key algorithm is
  checked. A pre-quantum ECDSA key is rejected and a fresh ML-DSA-65 identity is
  generated; there is no in-place upgrade and no dual-certificate chain.
- Because the certificate changes, the device fingerprint changes. Existing
  trusted-peer entries therefore stop matching and must be re-added. This is the
  intended "no compatibility" behaviour.
- The private key is still written with `0600` permissions on Unix.

## UI disclosure

The algorithm choice is visible without opening a log file:

- the web hero summarises the transport as "后量子 / Post-quantum" and
  "TLS 1.3 encrypted";
- the native top bar and the web device pill link the identity to its
  post-quantum fingerprint;
- the settings identity panel shows "后量子加密已启用" /
  "Post-quantum encryption enabled" together with
  `TLS 1.3 · X25519MLKEM768 · ML-DSA-65`;
- the native settings dialog shows the same line under the local identity.

## Build and packaging changes

The `ring` backend is replaced by `aws-lc-rs`; `ring` has no post-quantum
algorithms. `aws-lc-sys` is a native CMake build:

- Desktop builds need CMake 3.20+ and a C toolchain. On Windows the
  `prebuilt-nasm` feature removes the separate NASM requirement.
- Android cross-builds set `ANDROID_NDK_ROOT`, `CC_<triple>`, `AR_<triple>` and
  use the SDK's Ninja generator. `android/build-rust.ps1` and the release
  workflow apply these settings automatically.
- macOS builds pin `MACOSX_DEPLOYMENT_TARGET` / `CMAKE_OSX_DEPLOYMENT_TARGET` to
  the bundle's minimum version so the native library does not silently raise it.

## Verification

`tests/pq_tls.rs` covers:

1. the provider exposes only X25519MLKEM768, the two TLS 1.3 AEAD suites, and
   ML-DSA-65;
2. a real mutually authenticated handshake negotiates TLS 1.3,
   X25519MLKEM768 and a 256-bit cipher suite;
3. an ECDSA P-256 identity is rejected and replaced with an ML-DSA-65 identity.

The existing `tests/e2e.rs` transfer tests continue to exercise the full
HTTP-over-mTLS path. `cargo test --locked --no-default-features`,
`cargo clippy --locked --no-default-features --all-targets -- -D warnings` and
`cargo build --locked --release --no-default-features` are the release gates.

## Future work

- Offer ML-DSA-87 as an opt-in for higher security margins.
- Consider SHA-384 fingerprints if the UI and trust-store format are revised;
  SHA-256 is retained because pinning relies on second-preimage resistance,
  which remains around 128 bits under Grover.
- Review `aws-lc-rs` release notes for provider/API changes before upgrading.
