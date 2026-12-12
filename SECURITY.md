# Security Policy

## Supported versions

The latest release on the default branch is supported with security fixes.

## Reporting a vulnerability

Please **do not open a public issue** for security problems. Report privately by
emailing the maintainers listed in the repository profile, or use GitHub's
private vulnerability reporting if it is enabled for the repository.

Include:

- affected version/commit;
- platform and build (desktop/Web/Android);
- a minimal reproduction;
- impact and any suggested mitigation.

You should receive an acknowledgement within a few days. Please allow time for a
fix and coordinated disclosure before publishing details.

## Threat model

LanToss is a local-network tool. It assumes the LAN is not fully trusted and
protects peer traffic with mutual TLS and certificate pinning, but it is not a
replacement for a VPN on hostile networks.

In scope:

- TLS / certificate pinning bugs;
- path traversal or arbitrary file write via peer-supplied metadata;
- local UI token bypass or DNS-rebinding;
- denial of service in the HTTP/transfer state machine;
- Android exported-component or file-permission issues.

Out of scope:

- peers with physical access to an unlocked device;
- a compromised operating system or browser;
- traffic analysis on the LAN;
- losing the local config/private key to a local attacker with your user account.

## Security-relevant defaults

- peer API requires a client certificate;
- unknown fingerprints are rejected after first use;
- transport is post-quantum: TLS 1.3 with X25519MLKEM768 key exchange and
  ML-DSA-65 certificates, with no TLS 1.2 or classical-only fallback;
- the local UI binds to `127.0.0.1` and requires `X-LanToss-Token`;
- download paths are confined to a per-transfer directory;
- no telemetry or cloud services are used.
