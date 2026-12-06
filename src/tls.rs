//! Self-signed identity certificates and mutual-TLS verification.
//!
//! Every LanToss instance owns one self-signed certificate. That certificate is
//! its long-term identity: peers pin the SHA-256 fingerprint they saw during
//! discovery, and both sides present the certificate during the TLS handshake.
//! There is no public CA and no plaintext fallback.

use std::fmt;
use std::net::IpAddr;
use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result};
use rcgen::{generate_simple_self_signed, CertifiedKey};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{verify_tls12_signature, verify_tls13_signature, WebPkiSupportedAlgorithms};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::{
    ClientConfig, DigitallySignedStruct, DistinguishedName, ServerConfig, SignatureScheme,
};

use crate::config::AppPaths;
use crate::util::fingerprint_der;

pub struct CertMaterial {
    pub cert_chain: Vec<CertificateDer<'static>>,
    pub key: Arc<PrivateKeyDer<'static>>,
    pub fingerprint: String,
}

impl Clone for CertMaterial {
    fn clone(&self) -> Self {
        Self {
            cert_chain: self.cert_chain.clone(),
            key: Arc::clone(&self.key),
            fingerprint: self.fingerprint.clone(),
        }
    }
}

impl fmt::Debug for CertMaterial {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CertMaterial")
            .field("fingerprint", &self.fingerprint)
            .finish_non_exhaustive()
    }
}

impl CertMaterial {
    pub fn load_or_create(paths: &AppPaths, local_ip: IpAddr) -> Result<Self> {
        if paths.cert_pem.exists() && paths.key_pem.exists() {
            if let Ok(material) = Self::load(&paths.cert_pem, &paths.key_pem) {
                return Ok(material);
            }
            tracing::warn!("身份证书无法读取，将重新生成");
        }
        Self::generate(paths, local_ip)
    }

    fn load(cert_path: &Path, key_path: &Path) -> Result<Self> {
        let cert_chain = CertificateDer::pem_file_iter(cert_path)
            .with_context(|| format!("无法读取证书 {}", cert_path.display()))?
            .collect::<std::result::Result<Vec<_>, _>>()
            .context("证书 PEM 格式无效")?;
        if cert_chain.is_empty() {
            anyhow::bail!("证书文件为空");
        }

        let key = PrivateKeyDer::from_pem_file(key_path)
            .with_context(|| format!("无法读取私钥 {}", key_path.display()))?;
        restrict_key_permissions(key_path);

        let fingerprint = fingerprint_der(cert_chain[0].as_ref());
        Ok(Self {
            cert_chain,
            key: Arc::new(key),
            fingerprint,
        })
    }

    fn generate(paths: &AppPaths, local_ip: IpAddr) -> Result<Self> {
        let mut names = vec![
            "lantoss.local".to_string(),
            "localhost".to_string(),
            "127.0.0.1".to_string(),
            "::1".to_string(),
        ];
        if !local_ip.is_unspecified() && !local_ip.is_loopback() {
            names.push(local_ip.to_string());
        }
        let CertifiedKey { cert, signing_key } =
            generate_simple_self_signed(names).context("生成自签名证书失败")?;
        let cert_pem = cert.pem();
        let key_pem = signing_key.serialize_pem();
        std::fs::write(&paths.cert_pem, cert_pem)
            .with_context(|| format!("无法写入 {}", paths.cert_pem.display()))?;
        std::fs::write(&paths.key_pem, key_pem)
            .with_context(|| format!("无法写入 {}", paths.key_pem.display()))?;
        restrict_key_permissions(&paths.key_pem);

        let cert_der = cert.der().clone();
        let fingerprint = fingerprint_der(cert_der.as_ref());
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(signing_key.serialize_der()));
        tracing::info!("已生成新的设备身份证书（{}）", &fingerprint[..12]);
        Ok(Self {
            cert_chain: vec![cert_der],
            key: Arc::new(key),
            fingerprint,
        })
    }

    pub fn client_key(&self) -> PrivateKeyDer<'static> {
        self.key.clone_key()
    }
}

// rustls 0.23.48 deprecated the ring provider because it has no post-quantum
// algorithms. LanToss intentionally keeps the ring backend: it avoids the
// aws-lc-rs native build dependency and PQ is not required for local LAN mTLS.
#[allow(deprecated)]
pub fn provider() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

pub fn server_config(cert: &CertMaterial) -> Result<Arc<ServerConfig>> {
    let provider = provider();
    let verifier = Arc::new(AnyClientCert {
        algs: provider.signature_verification_algorithms,
    });
    let config = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .context("TLS 协议版本配置失败")?
        .with_client_cert_verifier(verifier)
        .with_single_cert(cert.cert_chain.clone(), cert.client_key())
        .context("TLS 服务端证书加载失败")?;
    Ok(Arc::new(config))
}

pub fn client_config(
    cert: &CertMaterial,
    expected_fingerprint: Option<&str>,
) -> Result<Arc<ClientConfig>> {
    let provider = provider();
    let verifier = Arc::new(PinnedServerCert {
        expected: expected_fingerprint.map(|s| s.to_ascii_lowercase()),
        algs: provider.signature_verification_algorithms,
    });
    let config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .context("TLS 协议版本配置失败")?
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_client_auth_cert(cert.cert_chain.clone(), cert.client_key())
        .context("TLS 客户端证书加载失败")?;
    Ok(Arc::new(config))
}

#[derive(Debug)]
struct AnyClientCert {
    algs: WebPkiSupportedAlgorithms,
}

impl ClientCertVerifier for AnyClientCert {
    fn offer_client_auth(&self) -> bool {
        true
    }

    fn client_auth_mandatory(&self) -> bool {
        true
    }

    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }

    fn verify_client_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _now: UnixTime,
    ) -> std::result::Result<ClientCertVerified, rustls::Error> {
        // Identity is established by the pinned fingerprint on the other side and
        // recorded from the presented certificate on this side. There is no CA.
        Ok(ClientCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(message, cert, dss, &self.algs)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(message, cert, dss, &self.algs)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algs.supported_schemes()
    }
}

#[derive(Debug)]
struct PinnedServerCert {
    expected: Option<String>,
    algs: WebPkiSupportedAlgorithms,
}

impl ServerCertVerifier for PinnedServerCert {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> std::result::Result<ServerCertVerified, rustls::Error> {
        let actual = fingerprint_der(end_entity.as_ref());
        match &self.expected {
            Some(expected) if &actual != expected => Err(rustls::Error::General(format!(
                "设备证书指纹不匹配（期望 {}，实际 {}）",
                short_fp(expected),
                short_fp(&actual)
            ))),
            _ => Ok(ServerCertVerified::assertion()),
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(message, cert, dss, &self.algs)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(message, cert, dss, &self.algs)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algs.supported_schemes()
    }
}

fn short_fp(fp: &str) -> String {
    fp.chars().take(12).collect::<String>().to_ascii_uppercase()
}

fn restrict_key_permissions(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
}
