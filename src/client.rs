//! Small HTTP/1.1-over-mTLS client used for every peer request.
//!
//! Using hyper directly keeps the dependency footprint small and lets a file
//! upload stream straight from a browser request or from disk without ever
//! buffering the whole file in memory.

use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper::body::Body;
use hyper::header::{CONTENT_LENGTH, CONTENT_TYPE, HOST, USER_AGENT};
use hyper::{Method, Request};
use hyper_util::rt::TokioIo;
use rustls::pki_types::ServerName;
use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;

use crate::model::{
    CompleteResponse, DeviceInfo, PROTOCOL, RemoteStatus, TransferRequest, VERSION,
};
use crate::tls::{CertMaterial, client_config};
use crate::util::{authority, fingerprint_der};

/// Read file uploads in large chunks. The previous 4 KiB default turns a
/// Wi-Fi transfer into thousands of tiny TLS/HTTP writes.
pub const STREAM_CHUNK_SIZE: usize = 256 * 1024;

/// Let hyper coalesce more request/response bytes before flushing.
pub const HTTP_MAX_BUFFER: usize = 256 * 1024;

#[derive(Clone, Debug)]
pub struct LocalIdentity {
    pub info: DeviceInfo,
    pub cert: CertMaterial,
}

#[derive(Clone, Debug)]
pub struct PeerTarget {
    pub id: String,
    pub alias: String,
    pub ip: IpAddr,
    pub port: u16,
    pub fingerprint: String,
}

pub struct HttpResponse {
    pub status: u16,
    pub body: Bytes,
    pub fingerprint: String,
}

#[derive(serde::Deserialize)]
struct ErrorBody {
    #[serde(default)]
    error: String,
}

fn connect_error(addr: std::net::SocketAddr, error: std::io::Error) -> anyhow::Error {
    #[cfg(windows)]
    if error.raw_os_error() == Some(10013) {
        return anyhow::anyhow!(
            "无法连接 {addr}: {error}。Windows 防火墙/安全软件拦截了 lantoss.exe 的出站连接；\
             请在 Windows 防火墙控制中允许 lantoss.exe 访问 TCP/UDP 53317，\
             或以管理员身份运行 scripts\\firewall-lantoss.ps1。"
        );
    }
    anyhow::anyhow!("无法连接 {addr}: {error}")
}

#[allow(clippy::too_many_arguments)]
async fn send<B>(
    identity: &LocalIdentity,
    ip: IpAddr,
    port: u16,
    expected_fingerprint: Option<&str>,
    method: Method,
    path: &str,
    headers: Vec<(&'static str, String)>,
    body: B,
    timeout_secs: u64,
) -> Result<HttpResponse>
where
    B: Body + Send + 'static,
    B::Data: Send,
    B::Error: Into<Box<dyn std::error::Error + Send + Sync>>,
{
    let config = client_config(&identity.cert, expected_fingerprint)?;
    let connector = TlsConnector::from(config);
    let addr = std::net::SocketAddr::new(ip, port);
    let tcp = tokio::time::timeout(Duration::from_secs(8), TcpStream::connect(addr))
        .await
        .context("连接超时")?
        .map_err(|error| connect_error(addr, error))?;
    let _ = tcp.set_nodelay(true);

    let server_name = ServerName::from(ip);
    let tls = tokio::time::timeout(Duration::from_secs(8), connector.connect(server_name, tcp))
        .await
        .context("TLS 握手超时")?
        .context("TLS 握手失败（设备证书或身份不匹配）")?;
    let observed_fp = tls
        .get_ref()
        .1
        .peer_certificates()
        .and_then(|certs| certs.first())
        .map(|cert| fingerprint_der(cert.as_ref()))
        .unwrap_or_default();

    let (mut sender, conn) = hyper::client::conn::http1::Builder::new()
        .max_buf_size(HTTP_MAX_BUFFER)
        .handshake(TokioIo::new(tls))
        .await
        .context("HTTP 连接初始化失败")?;
    let conn_task = tokio::spawn(async move {
        if let Err(err) = conn.await {
            tracing::debug!("HTTP 连接结束: {err}");
        }
    });

    let authority = authority(&ip, port);
    let uri = format!("https://{authority}{path}");
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header(HOST, authority.clone())
        .header(USER_AGENT, format!("LanToss/{VERSION}"));
    for (name, value) in headers {
        builder = builder.header(name, value);
    }
    let request = builder.body(body).context("构造 HTTP 请求失败")?;
    let response = tokio::time::timeout(
        Duration::from_secs(timeout_secs),
        sender.send_request(request),
    )
    .await
    .with_context(|| format!("请求超时（{timeout_secs} 秒）"))?
    .context("请求发送失败")?;
    let status = response.status().as_u16();
    let body = tokio::time::timeout(Duration::from_secs(30), response.into_body().collect())
        .await
        .context("读取响应超时")?
        .context("读取响应失败")?
        .to_bytes();
    conn_task.abort();
    if body.len() > 4 * 1024 * 1024 {
        bail!("响应体过大");
    }
    Ok(HttpResponse {
        status,
        body,
        fingerprint: observed_fp,
    })
}

fn json_body<T: Serialize>(value: &T) -> Result<Full<Bytes>> {
    let bytes = serde_json::to_vec(value)?;
    Ok(Full::new(Bytes::from(bytes)))
}

fn ensure_ok(response: HttpResponse) -> Result<HttpResponse> {
    if (200..300).contains(&response.status) {
        return Ok(response);
    }
    let message = serde_json::from_slice::<ErrorBody>(&response.body)
        .ok()
        .map(|e| e.error)
        .filter(|e| !e.is_empty())
        .unwrap_or_else(|| {
            String::from_utf8_lossy(&response.body)
                .chars()
                .take(240)
                .collect()
        });
    bail!("对方拒绝请求（HTTP {}）：{}", response.status, message)
}

fn parse_json<T: DeserializeOwned>(response: HttpResponse) -> Result<T> {
    serde_json::from_slice(&response.body).context("对方返回的数据格式无效")
}

pub async fn fetch_device(
    identity: &LocalIdentity,
    ip: IpAddr,
    port: u16,
) -> Result<(DeviceInfo, String)> {
    let response = send(
        identity,
        ip,
        port,
        None,
        Method::GET,
        "/api/v1/info",
        vec![],
        Full::new(Bytes::new()),
        20,
    )
    .await?;
    let observed = response.fingerprint.clone();
    let response = ensure_ok(response)?;
    let info: DeviceInfo = parse_json(response)?;
    if info.protocol != PROTOCOL {
        bail!("对方协议不兼容：{}", info.protocol);
    }
    if info.fingerprint.is_empty() || !info.fingerprint.eq_ignore_ascii_case(&observed) {
        bail!("对方声明的身份与 TLS 证书不一致，已中止连接");
    }
    if info.port == 0 {
        bail!("对方返回了无效端口");
    }
    Ok((info, observed))
}

pub async fn request_transfer(
    identity: &LocalIdentity,
    target: &PeerTarget,
    request: &TransferRequest,
    token: &str,
) -> Result<()> {
    let response = send(
        identity,
        target.ip,
        target.port,
        Some(&target.fingerprint),
        Method::POST,
        "/api/v1/transfers",
        vec![
            (CONTENT_TYPE.as_str(), "application/json".to_string()),
            ("x-transfer-token", token.to_string()),
        ],
        json_body(request)?,
        30,
    )
    .await?;
    ensure_ok(response)?;
    Ok(())
}

pub async fn remote_status(
    identity: &LocalIdentity,
    target: &PeerTarget,
    transfer_id: &str,
    token: &str,
) -> Result<RemoteStatus> {
    let response = send(
        identity,
        target.ip,
        target.port,
        Some(&target.fingerprint),
        Method::GET,
        &format!("/api/v1/transfers/{transfer_id}"),
        vec![("x-transfer-token", token.to_string())],
        Full::new(Bytes::new()),
        20,
    )
    .await?;
    parse_json(ensure_ok(response)?)
}

pub async fn upload_remote_file<B>(
    identity: &LocalIdentity,
    target: &PeerTarget,
    transfer_id: &str,
    token: &str,
    index: usize,
    body: B,
    size: u64,
) -> Result<()>
where
    B: Body + Send + 'static,
    B::Data: Send,
    B::Error: Into<Box<dyn std::error::Error + Send + Sync>>,
{
    let response = send(
        identity,
        target.ip,
        target.port,
        Some(&target.fingerprint),
        Method::PUT,
        &format!("/api/v1/transfers/{transfer_id}/files/{index}"),
        vec![
            (
                CONTENT_TYPE.as_str(),
                "application/octet-stream".to_string(),
            ),
            (CONTENT_LENGTH.as_str(), size.to_string()),
            ("x-transfer-token", token.to_string()),
        ],
        body,
        6 * 60 * 60,
    )
    .await?;
    ensure_ok(response)?;
    Ok(())
}

pub async fn complete_remote(
    identity: &LocalIdentity,
    target: &PeerTarget,
    transfer_id: &str,
    token: &str,
) -> Result<CompleteResponse> {
    let response = send(
        identity,
        target.ip,
        target.port,
        Some(&target.fingerprint),
        Method::POST,
        &format!("/api/v1/transfers/{transfer_id}/complete"),
        vec![("x-transfer-token", token.to_string())],
        Full::new(Bytes::new()),
        120,
    )
    .await?;
    parse_json(ensure_ok(response)?)
}

pub async fn cancel_remote(
    identity: &LocalIdentity,
    target: &PeerTarget,
    transfer_id: &str,
    token: &str,
) -> Result<()> {
    let response = send(
        identity,
        target.ip,
        target.port,
        Some(&target.fingerprint),
        Method::POST,
        &format!("/api/v1/transfers/{transfer_id}/cancel"),
        vec![("x-transfer-token", token.to_string())],
        Full::new(Bytes::new()),
        20,
    )
    .await?;
    ensure_ok(response)?;
    Ok(())
}

/// Resolve a user supplied host to an IP address. IP literals pass through
/// untouched; DNS names are resolved once and pinned by fingerprint afterwards.
pub async fn resolve_host(host: &str) -> Result<IpAddr> {
    if let Ok(ip) = host.parse::<IpAddr>() {
        return Ok(ip);
    }
    let addrs = tokio::net::lookup_host((host, 0))
        .await
        .with_context(|| format!("无法解析主机名 {host}"))?;
    addrs
        .map(|addr| addr.ip())
        .next()
        .context("主机名没有可用地址")
}

pub fn identity_from_parts(info: DeviceInfo, cert: CertMaterial) -> Arc<LocalIdentity> {
    Arc::new(LocalIdentity { info, cert })
}
