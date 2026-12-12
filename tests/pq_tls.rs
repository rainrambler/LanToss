//! End-to-end checks that the peer transport is post-quantum only.
//!
//! These tests are deliberately independent of the HTTP layer: they inspect the
//! negotiated TLS version, key exchange group and cipher suite, and assert that
//! no classical signature scheme is advertised.

use std::net::IpAddr;

use lantoss::config::AppPaths;
use lantoss::tls::{CertMaterial, client_config, provider, server_config};
use rustls::pki_types::ServerName;
use rustls::{CipherSuite, NamedGroup, ProtocolVersion, SignatureScheme};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::{TlsAcceptor, TlsConnector};

fn identity() -> (tempfile::TempDir, CertMaterial) {
    let temp = tempfile::tempdir().expect("tempdir");
    let paths = AppPaths::discover(Some(temp.path().join("config"))).expect("paths");
    let cert = CertMaterial::load_or_create(&paths, "127.0.0.1".parse().unwrap())
        .expect("post-quantum certificate");
    (temp, cert)
}

#[test]
fn provider_exposes_post_quantum_algorithms_only() {
    let provider = provider();

    assert_eq!(provider.kx_groups.len(), 1);
    assert_eq!(provider.kx_groups[0].name(), NamedGroup::X25519MLKEM768);

    let suites: Vec<_> = provider
        .cipher_suites
        .iter()
        .map(|suite| suite.suite())
        .collect();
    assert_eq!(
        suites,
        vec![
            CipherSuite::TLS13_AES_256_GCM_SHA384,
            CipherSuite::TLS13_CHACHA20_POLY1305_SHA256,
        ]
    );

    assert_eq!(
        provider
            .signature_verification_algorithms
            .supported_schemes(),
        vec![SignatureScheme::ML_DSA_65]
    );
}

#[tokio::test]
async fn handshake_negotiates_tls13_hybrid_mlkem_and_mldsa() {
    let (_a_dir, a) = identity();
    let (_b_dir, b) = identity();
    let server_cfg = server_config(&b).expect("server config");
    let client_cfg = client_config(&a, Some(&b.fingerprint)).expect("client config");

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");

    let server = tokio::spawn(async move {
        let (tcp, _) = listener.accept().await.expect("accept");
        let mut tls = TlsAcceptor::from(server_cfg)
            .accept(tcp)
            .await
            .expect("server handshake");

        let mut request = [0u8; 5];
        tls.read_exact(&mut request).await.expect("read request");
        let (_, session) = tls.get_ref();
        let version = session.protocol_version();
        let suite = session.negotiated_cipher_suite().map(|suite| suite.suite());
        let group = session
            .negotiated_key_exchange_group()
            .map(|group| group.name());

        tls.write_all(b"world").await.expect("write response");
        (request, version, suite, group)
    });

    let tcp = TcpStream::connect(addr).await.expect("connect");
    let server_name = ServerName::from(IpAddr::from([127, 0, 0, 1]));
    let mut tls = TlsConnector::from(client_cfg)
        .connect(server_name, tcp)
        .await
        .expect("client handshake");

    tls.write_all(b"hello").await.expect("write request");
    let mut response = [0u8; 5];
    tls.read_exact(&mut response).await.expect("read response");
    assert_eq!(&response, b"world");

    let (request, version, suite, group) = server.await.expect("server task");
    assert_eq!(&request, b"hello");
    assert_eq!(version, Some(ProtocolVersion::TLSv1_3));
    assert!(matches!(
        suite,
        Some(CipherSuite::TLS13_AES_256_GCM_SHA384)
            | Some(CipherSuite::TLS13_CHACHA20_POLY1305_SHA256)
    ));
    assert_eq!(group, Some(NamedGroup::X25519MLKEM768));
}

#[test]
fn legacy_ecdsa_identity_is_replaced() {
    let temp = tempfile::tempdir().expect("tempdir");
    let paths = AppPaths::discover(Some(temp.path().join("config"))).expect("paths");

    // Write an ECDSA P-256 identity the same way a pre-quantum build would.
    let key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).expect("ecdsa key");
    let cert = rcgen::CertificateParams::new(vec!["localhost".to_string()])
        .expect("params")
        .self_signed(&key)
        .expect("cert");
    let old_der = cert.der().clone();
    std::fs::write(&paths.cert_pem, cert.pem()).expect("cert pem");
    std::fs::write(&paths.key_pem, key.serialize_pem()).expect("key pem");

    let material =
        CertMaterial::load_or_create(&paths, "127.0.0.1".parse().unwrap()).expect("identity");
    assert_ne!(material.cert_chain[0].as_ref(), old_der.as_ref());

    let loaded_key = std::fs::read_to_string(&paths.key_pem).expect("key pem");
    let key_pair = rcgen::KeyPair::from_pem(&loaded_key).expect("parse key");
    assert_eq!(key_pair.algorithm(), &rcgen::PKCS_ML_DSA_65);
    assert_eq!(
        material.fingerprint,
        lantoss::util::fingerprint_der(material.cert_chain[0].as_ref())
    );
}
