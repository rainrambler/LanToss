//! HTTP servers: a loopback-only UI/API and the mutual-TLS peer API.

use std::collections::HashSet;
use std::convert::Infallible;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use bytes::Bytes;
use http_body_util::combinators::BoxBody;
use http_body_util::{BodyExt, Full, StreamBody};
use hyper::body::{Frame, Incoming};
use hyper::header::{CACHE_CONTROL, CONNECTION, CONTENT_TYPE, X_CONTENT_TYPE_OPTIONS};
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use serde::Serialize;
use sha2::{Digest, Sha256};
use tokio::io::BufWriter;
use tokio::net::TcpListener;
use tokio::sync::{Semaphore, mpsc};
use tokio_rustls::TlsAcceptor;
use tokio_stream::wrappers::ReceiverStream;
use tokio_util::sync::CancellationToken;

use crate::client;
use crate::config::{AppPaths, Settings};
use crate::discovery;
use crate::model::{
    AcceptRequest, AddPeerRequest, CreateOutgoingRequest, SettingsPatch, Snapshot, TransferRequest,
};
use crate::state::AppState;
use crate::tls::{CertMaterial, server_config};
use crate::util::{constant_time_eq, format_address, random_token};

type Resp = Response<BoxBody<Bytes, Infallible>>;

const INDEX_HTML: &str = include_str!("web/index.html");
const APP_JS: &str = include_str!("web/app.js");
const I18N_JS: &str = include_str!(concat!(env!("OUT_DIR"), "/i18n/i18n.js"));
const STYLE_CSS: &str = include_str!("web/style.css");
const FAVICON: &str = include_str!("web/favicon.svg");

const CSP: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; connect-src 'self'; font-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'";

pub struct ServerOptions {
    pub paths: AppPaths,
    pub settings: Settings,
    pub cert: CertMaterial,
    pub device_id: String,
    pub local_ip: IpAddr,
    /// Effective discovery state for this run (may differ from settings.json).
    pub discovery: bool,
}

pub struct ServerHandle {
    pub state: Arc<AppState>,
    pub api_addr: SocketAddr,
    pub ui_addr: SocketAddr,
    pub ui_token: String,
    shutdown: CancellationToken,
    tasks: Vec<tokio::task::JoinHandle<()>>,
}

impl ServerHandle {
    pub async fn shutdown(mut self) {
        self.shutdown.cancel();
        for task in self.tasks.drain(..) {
            let _ = tokio::time::timeout(Duration::from_secs(2), task).await;
        }
    }
}

impl Drop for ServerHandle {
    fn drop(&mut self) {
        self.shutdown.cancel();
    }
}

pub async fn start(mut options: ServerOptions) -> Result<ServerHandle> {
    std::fs::create_dir_all(&options.settings.download_dir).context("无法创建下载目录")?;

    let api_listener = TcpListener::bind(("0.0.0.0", options.settings.port))
        .await
        .with_context(|| {
            format!(
                "无法监听传输端口 {}，请确认端口未被占用或使用 --port 指定其它端口",
                options.settings.port
            )
        })?;
    let ui_listener = TcpListener::bind(("127.0.0.1", options.settings.ui_port))
        .await
        .with_context(|| {
            format!(
                "无法监听界面端口 {}，请使用 --ui-port 指定其它端口",
                options.settings.ui_port
            )
        })?;
    let api_addr = api_listener.local_addr()?;
    let ui_addr = ui_listener.local_addr()?;
    options.settings.port = api_addr.port();
    options.settings.ui_port = ui_addr.port();

    let ui_token = random_token();
    let state = AppState::new(
        options.paths.clone(),
        options.settings.clone(),
        options.cert.clone(),
        options.device_id,
        options.local_ip,
        api_addr.port(),
        ui_token.clone(),
        options.discovery,
    );

    let shutdown = CancellationToken::new();
    let mut tasks = Vec::new();

    let tls = TlsAcceptor::from(server_config(&options.cert)?);
    tasks.push(tokio::spawn(tls_accept_loop(
        api_listener,
        tls,
        Arc::clone(&state),
        shutdown.clone(),
    )));
    tasks.push(tokio::spawn(ui_accept_loop(
        ui_listener,
        Arc::clone(&state),
        shutdown.clone(),
    )));
    if state.discovery_enabled
        && let Some(task) = discovery::spawn(Arc::clone(&state), shutdown.clone())
    {
        tasks.push(task);
    }
    tasks.push(tokio::spawn(cleanup_loop(
        Arc::clone(&state),
        shutdown.clone(),
    )));
    tasks.push(tokio::spawn(presence_loop(
        Arc::clone(&state),
        shutdown.clone(),
    )));

    Ok(ServerHandle {
        state,
        api_addr,
        ui_addr,
        ui_token,
        shutdown,
        tasks,
    })
}

async fn cleanup_loop(state: Arc<AppState>, shutdown: CancellationToken) {
    let mut interval = tokio::time::interval(Duration::from_secs(30));
    loop {
        tokio::select! {
            _ = shutdown.cancelled() => break,
            _ = interval.tick() => {
                state.sweep_expired();
            }
        }
    }
}

/// Keeps saved peers' online status honest without relying on UDP multicast.
///
/// Discovery heartbeats refresh `last_seen` every couple of seconds when they
/// get through. Peers that have not been heard from recently (including manual
/// peers and saved peers when discovery is blocked or disabled) are therefore
/// probed over their authenticated HTTPS API. Probes run concurrently and are
/// deduplicated so a dead host cannot stall checks for the other peers.
async fn presence_loop(state: Arc<AppState>, shutdown: CancellationToken) {
    let mut interval = tokio::time::interval(Duration::from_secs(3));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut tasks = tokio::task::JoinSet::new();
    let mut in_flight: HashSet<String> = HashSet::new();
    loop {
        tokio::select! {
            _ = shutdown.cancelled() => break,
            result = tasks.join_next(), if !tasks.is_empty() => {
                match result {
                    Some(Ok(id)) => {
                        in_flight.remove(&id);
                    }
                    Some(Err(err)) => {
                        tracing::debug!("主动探测任务异常: {err}");
                        in_flight.clear();
                    }
                    None => {}
                }
            }
            _ = interval.tick() => {
                for id in state.peers_needing_probe() {
                    if !in_flight.insert(id.clone()) {
                        continue;
                    }
                    let state = Arc::clone(&state);
                    tasks.spawn(async move {
                        if state.probe_peer(&id).await {
                            tracing::trace!("设备 {id} 主动探测成功");
                        }
                        id
                    });
                }
            }
        }
    }
    tasks.abort_all();
}

async fn tls_accept_loop(
    listener: TcpListener,
    acceptor: TlsAcceptor,
    state: Arc<AppState>,
    shutdown: CancellationToken,
) {
    let limit = Arc::new(Semaphore::new(128));
    loop {
        tokio::select! {
            _ = shutdown.cancelled() => break,
            accepted = listener.accept() => {
                let (tcp, remote) = match accepted {
                    Ok(value) => value,
                    Err(err) => {
                        tracing::debug!("接受传输连接失败: {err}");
                        tokio::time::sleep(Duration::from_millis(100)).await;
                        continue;
                    }
                };
                if let Err(err) = tcp.set_nodelay(true) {
                    tracing::debug!("无法为 {remote} 设置 TCP_NODELAY: {err}");
                }
                let permit = match Arc::clone(&limit).try_acquire_owned() {
                    Ok(permit) => permit,
                    Err(_) => {
                        tracing::warn!("连接数达到上限，拒绝 {remote}");
                        continue;
                    }
                };
                let acceptor = acceptor.clone();
                let state = Arc::clone(&state);
                tokio::spawn(async move {
                    let _permit = permit;
                    let tls = match tokio::time::timeout(Duration::from_secs(10), acceptor.accept(tcp)).await {
                        Ok(Ok(tls)) => tls,
                        Ok(Err(err)) => {
                            tracing::debug!("TLS 握手失败（{remote}）: {err}");
                            return;
                        }
                        Err(_) => {
                            tracing::debug!("TLS 握手超时（{remote}）");
                            return;
                        }
                    };
                    let fingerprint = tls
                        .get_ref()
                        .1
                        .peer_certificates()
                        .and_then(|certs| certs.first())
                        .map(|cert| crate::util::fingerprint_der(cert.as_ref()));
                    if fingerprint.is_none() {
                        tracing::warn!("连接 {remote} 未提供客户端证书，已拒绝");
                        return;
                    }
                    let service = service_fn(move |req| {
                        let state = Arc::clone(&state);
                        let fingerprint = fingerprint.clone();
                        async move {
                            Ok::<_, Infallible>(handle_peer(req, state, fingerprint, remote.ip()).await)
                        }
                    });
                    if let Err(err) = hyper::server::conn::http1::Builder::new()
                        .max_buf_size(client::HTTP_MAX_BUFFER)
                        .serve_connection(TokioIo::new(tls), service)
                        .await
                    {
                        tracing::debug!("传输连接结束（{remote}）: {err}");
                    }
                });
            }
        }
    }
}

async fn ui_accept_loop(listener: TcpListener, state: Arc<AppState>, shutdown: CancellationToken) {
    let limit = Arc::new(Semaphore::new(64));
    loop {
        tokio::select! {
            _ = shutdown.cancelled() => break,
            accepted = listener.accept() => {
                let (tcp, remote) = match accepted {
                    Ok(value) => value,
                    Err(err) => {
                        tracing::debug!("接受界面连接失败: {err}");
                        tokio::time::sleep(Duration::from_millis(100)).await;
                        continue;
                    }
                };
                if let Err(err) = tcp.set_nodelay(true) {
                    tracing::debug!("无法为 {remote} 设置 TCP_NODELAY: {err}");
                }
                let permit = match Arc::clone(&limit).try_acquire_owned() {
                    Ok(permit) => permit,
                    Err(_) => continue,
                };
                let state = Arc::clone(&state);
                tokio::spawn(async move {
                    let _permit = permit;
                    let service = service_fn(move |req| {
                        let state = Arc::clone(&state);
                        async move { Ok::<_, Infallible>(handle_local(req, state).await) }
                    });
                    if let Err(err) = hyper::server::conn::http1::Builder::new()
                        .max_buf_size(client::HTTP_MAX_BUFFER)
                        .serve_connection(TokioIo::new(tcp), service)
                        .await
                    {
                        tracing::debug!("界面连接结束（{remote}）: {err}");
                    }
                });
            }
        }
    }
}

async fn handle_peer(
    req: Request<Incoming>,
    state: Arc<AppState>,
    fingerprint: Option<String>,
    remote_ip: IpAddr,
) -> Resp {
    let Some(fingerprint) = fingerprint else {
        return error_response(
            StatusCode::UNAUTHORIZED,
            "missing_client_certificate",
            "缺少客户端证书",
        );
    };
    let path = req.uri().path().to_string();
    let method = req.method().clone();
    let segs: Vec<&str> = path
        .trim_matches('/')
        .split('/')
        .filter(|s| !s.is_empty())
        .collect();

    match (method, segs.as_slice()) {
        (Method::GET, ["api", "v1", "info"]) => json_response(StatusCode::OK, state.local_info()),
        (Method::POST, ["api", "v1", "transfers"]) => {
            let Some(token) = header_value(&req, "x-transfer-token") else {
                return error_response(StatusCode::UNAUTHORIZED, "missing_token", "缺少传输令牌");
            };
            let token = token.to_string();
            let request = match read_json::<TransferRequest>(req, 4 * 1024 * 1024).await {
                Ok(value) => value,
                Err(err) => {
                    return error_response(
                        StatusCode::BAD_REQUEST,
                        "operation_failed",
                        &err.to_string(),
                    );
                }
            };
            let peer_address = format_address(&remote_ip, request.sender.port);
            match state
                .create_incoming(&fingerprint, remote_ip, peer_address, request, &token)
                .await
            {
                Ok(view) => json_response(
                    StatusCode::ACCEPTED,
                    serde_json::json!({"id": view.id, "status": view.status}),
                ),
                Err(err) => {
                    error_response(StatusCode::CONFLICT, "operation_failed", &err.to_string())
                }
            }
        }
        (Method::GET, ["api", "v1", "transfers", id]) => {
            let Some(token) = header_value(&req, "x-transfer-token") else {
                return error_response(StatusCode::UNAUTHORIZED, "missing_token", "缺少传输令牌");
            };
            match state.incoming_status(id, token) {
                Ok(status) => json_response(StatusCode::OK, &status),
                Err(err) => {
                    error_response(StatusCode::NOT_FOUND, "operation_failed", &err.to_string())
                }
            }
        }
        (Method::PUT, ["api", "v1", "transfers", id, "files", index]) => {
            let Ok(index) = index.parse::<usize>() else {
                return error_response(
                    StatusCode::BAD_REQUEST,
                    "invalid_file_index",
                    "文件序号无效",
                );
            };
            let Some(token) = header_value(&req, "x-transfer-token").map(str::to_string) else {
                return error_response(StatusCode::UNAUTHORIZED, "missing_token", "缺少传输令牌");
            };
            handle_incoming_upload(req, state, id, index, token).await
        }
        (Method::POST, ["api", "v1", "transfers", id, "complete"]) => {
            let Some(token) = header_value(&req, "x-transfer-token") else {
                return error_response(StatusCode::UNAUTHORIZED, "missing_token", "缺少传输令牌");
            };
            match state.incoming_complete(id, token) {
                Ok(response) => {
                    if state.settings().open_folder_on_complete {
                        let _ = state.open_folder(id);
                    }
                    json_response(StatusCode::OK, &response)
                }
                Err(err) => {
                    error_response(StatusCode::CONFLICT, "operation_failed", &err.to_string())
                }
            }
        }
        (Method::POST, ["api", "v1", "transfers", id, "cancel"]) => {
            let Some(token) = header_value(&req, "x-transfer-token") else {
                return error_response(StatusCode::UNAUTHORIZED, "missing_token", "缺少传输令牌");
            };
            match state.incoming_cancel(id, token) {
                Ok(()) => json_response(
                    StatusCode::OK,
                    serde_json::json!({"id": id, "status": "cancelled"}),
                ),
                Err(err) => {
                    error_response(StatusCode::CONFLICT, "operation_failed", &err.to_string())
                }
            }
        }
        _ => error_response(StatusCode::NOT_FOUND, "not_found", "接口不存在"),
    }
}

async fn handle_incoming_upload(
    req: Request<Incoming>,
    state: Arc<AppState>,
    id: &str,
    index: usize,
    token: String,
) -> Resp {
    let Some(length) = header_value(&req, "content-length").and_then(|v| v.parse::<u64>().ok())
    else {
        return error_response(
            StatusCode::LENGTH_REQUIRED,
            "missing_content_length",
            "缺少 Content-Length",
        );
    };
    let upload = match state.incoming_begin_upload(id, &token, index, Some(length)) {
        Ok(upload) => upload,
        Err(err) => {
            return error_response(StatusCode::CONFLICT, "operation_failed", &err.to_string());
        }
    };
    let file = match tokio::fs::File::create(&upload.part_path).await {
        Ok(file) => file,
        Err(err) => {
            state.incoming_upload_failed(id, index, &format!("无法创建文件：{err}"));
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "cannot_create_target_file",
                "无法创建目标文件",
            );
        }
    };
    // Batch small TLS/HTTP frames into large filesystem writes. Without this,
    // a 16 KiB frame becomes one blocking file write, which is especially slow
    // on Android's external storage.
    let mut file = BufWriter::with_capacity(client::STREAM_CHUNK_SIZE, file);
    let mut body = req.into_body();
    let mut hasher = Sha256::new();
    let mut received = 0u64;
    let result: Result<[u8; 32]> = async {
        while let Some(frame) = body.frame().await {
            let frame = frame.context("接收数据失败")?;
            if let Some(data) = frame.data_ref() {
                if received.saturating_add(data.len() as u64) > upload.size {
                    bail!("接收数据超过声明大小");
                }
                tokio::io::AsyncWriteExt::write_all(&mut file, data).await?;
                hasher.update(data);
                received += data.len() as u64;
                state.incoming_add_progress(id, index, data.len() as u64);
            }
        }
        tokio::io::AsyncWriteExt::flush(&mut file).await?;
        if received != upload.size {
            bail!("文件未接收完整（{received}/{} 字节）", upload.size);
        }
        Ok(hasher.finalize().into())
    }
    .await;
    drop(file);
    match result {
        Ok(hash) => {
            if let Err(err) = state.incoming_finish_upload(id, index, &upload) {
                state.incoming_upload_failed(id, index, &format!("保存文件失败：{err}"));
                return error_response(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "save_failed",
                    "保存文件失败",
                );
            }
            json_response(
                StatusCode::OK,
                serde_json::json!({"received": received, "sha256": hex::encode(hash)}),
            )
        }
        Err(err) => {
            let _ = tokio::fs::remove_file(&upload.part_path).await;
            state.incoming_upload_failed(id, index, &err.to_string());
            error_response(
                StatusCode::BAD_REQUEST,
                "operation_failed",
                &err.to_string(),
            )
        }
    }
}

async fn handle_local(req: Request<Incoming>, state: Arc<AppState>) -> Resp {
    let path = req.uri().path().to_string();
    let method = req.method().clone();

    // Reject DNS-rebinding style requests: a malicious origin resolving to
    // 127.0.0.1 would still carry its own Host header, not a loopback name.
    if !local_host_allowed(&req) {
        return error_response(
            StatusCode::FORBIDDEN,
            "invalid_host_header",
            "非法 Host 请求头",
        );
    }

    // Static UI. The UI token is injected into the HTML; cross-origin pages
    // cannot read it because this listener sends no CORS headers.
    if method == Method::GET {
        match path.as_str() {
            "/" | "/index.html" => {
                let html = INDEX_HTML.replace("__LANTOSS_UI_TOKEN__", &state.ui_token);
                return html_response(html);
            }
            "/assets/app.js" => {
                return asset_response("application/javascript; charset=utf-8", APP_JS);
            }
            "/assets/i18n.js" => {
                return asset_response("application/javascript; charset=utf-8", I18N_JS);
            }
            "/assets/style.css" => return asset_response("text/css; charset=utf-8", STYLE_CSS),
            "/favicon.svg" => return asset_response("image/svg+xml", FAVICON),
            _ => {}
        }
    }

    if !path.starts_with("/api/") {
        return error_response(StatusCode::NOT_FOUND, "not_found", "页面不存在");
    }

    if path == "/api/events" {
        let token = query_param(req.uri().query(), "token").unwrap_or_default();
        if !constant_time_eq(&token, &state.ui_token) {
            return error_response(StatusCode::UNAUTHORIZED, "invalid_ui_token", "界面令牌无效");
        }
        return handle_events(state).await;
    }

    let token = header_value(&req, "x-lantoss-token").unwrap_or("");
    if !constant_time_eq(token, &state.ui_token) {
        return error_response(StatusCode::UNAUTHORIZED, "invalid_ui_token", "界面令牌无效");
    }

    let segs: Vec<&str> = path
        .trim_matches('/')
        .split('/')
        .filter(|s| !s.is_empty())
        .collect();
    match (method, segs.as_slice()) {
        (Method::GET, ["api", "state"]) => json_response(StatusCode::OK, state.snapshot()),
        (Method::POST, ["api", "peers"]) => {
            let body = match read_json::<AddPeerRequest>(req, 64 * 1024).await {
                Ok(body) => body,
                Err(err) => {
                    return error_response(
                        StatusCode::BAD_REQUEST,
                        "operation_failed",
                        &err.to_string(),
                    );
                }
            };
            match state.add_manual_peer(&body.address).await {
                Ok(peer) => json_response(StatusCode::OK, serde_json::json!({"peer": peer})),
                Err(err) => error_response(
                    StatusCode::BAD_REQUEST,
                    "operation_failed",
                    &err.to_string(),
                ),
            }
        }
        (Method::POST, ["api", "peers", id, "refresh"]) => match state.refresh_peer(id).await {
            Ok(peer) => json_response(StatusCode::OK, serde_json::json!({"peer": peer})),
            Err(err) => error_response(
                StatusCode::BAD_GATEWAY,
                "operation_failed",
                &err.to_string(),
            ),
        },
        (Method::DELETE, ["api", "peers", id]) => {
            if state.remove_peer(id) {
                json_response(StatusCode::OK, serde_json::json!({"ok": true}))
            } else {
                error_response(StatusCode::NOT_FOUND, "peer_not_found", "设备不存在")
            }
        }
        (Method::POST, ["api", "outgoing"]) => {
            let body = match read_json::<CreateOutgoingRequest>(req, 4 * 1024 * 1024).await {
                Ok(body) => body,
                Err(err) => {
                    return error_response(
                        StatusCode::BAD_REQUEST,
                        "operation_failed",
                        &err.to_string(),
                    );
                }
            };
            match state
                .create_outgoing(&body.peer_id, body.files, body.message)
                .await
            {
                Ok(view) => json_response(StatusCode::OK, serde_json::json!({"transfer": view})),
                Err(err) => error_response(
                    StatusCode::BAD_GATEWAY,
                    "operation_failed",
                    &err.to_string(),
                ),
            }
        }
        (Method::PUT, ["api", "outgoing", id, "files", index]) => {
            let Ok(index) = index.parse::<usize>() else {
                return error_response(
                    StatusCode::BAD_REQUEST,
                    "invalid_file_index",
                    "文件序号无效",
                );
            };
            proxy_outgoing_upload(req, state, id, index).await
        }
        (Method::POST, ["api", "outgoing", id, "complete"]) => {
            match state.outgoing_complete(id).await {
                Ok(view) => json_response(StatusCode::OK, serde_json::json!({"transfer": view})),
                Err(err) => error_response(
                    StatusCode::BAD_GATEWAY,
                    "operation_failed",
                    &err.to_string(),
                ),
            }
        }
        (Method::POST, ["api", "transfers", id, "cancel"]) => {
            match state.cancel_transfer(id).await {
                Ok(view) => json_response(StatusCode::OK, serde_json::json!({"transfer": view})),
                Err(err) => {
                    error_response(StatusCode::CONFLICT, "operation_failed", &err.to_string())
                }
            }
        }
        (Method::GET, ["api", "incoming", id, "text"]) => match state.transfer_text(id) {
            Ok(Some(text)) => json_response(StatusCode::OK, serde_json::json!({ "text": text })),
            Ok(None) => error_response(
                StatusCode::NOT_FOUND,
                "not_a_text_transfer",
                "该任务不是文本消息",
            ),
            Err(err) => error_response(StatusCode::NOT_FOUND, "operation_failed", &err.to_string()),
        },
        (Method::POST, ["api", "incoming", id, "accept"]) => {
            let body = match read_json::<AcceptRequest>(req, 16 * 1024).await {
                Ok(body) => body,
                Err(err) => {
                    return error_response(
                        StatusCode::BAD_REQUEST,
                        "operation_failed",
                        &err.to_string(),
                    );
                }
            };
            match state.incoming_accept(id, body.trust) {
                Ok(view) => json_response(StatusCode::OK, serde_json::json!({"transfer": view})),
                Err(err) => {
                    error_response(StatusCode::CONFLICT, "operation_failed", &err.to_string())
                }
            }
        }
        (Method::POST, ["api", "incoming", id, "decline"]) => match state.incoming_decline(id) {
            Ok(view) => json_response(StatusCode::OK, serde_json::json!({"transfer": view})),
            Err(err) => error_response(StatusCode::CONFLICT, "operation_failed", &err.to_string()),
        },
        (Method::POST, ["api", "transfers", id, "open"]) => match state.open_folder(id) {
            Ok(()) => json_response(StatusCode::OK, serde_json::json!({"ok": true})),
            Err(err) => error_response(
                StatusCode::BAD_REQUEST,
                "operation_failed",
                &err.to_string(),
            ),
        },
        (Method::DELETE, ["api", "transfers", id]) => match state.remove_transfer(id) {
            Ok(()) => json_response(StatusCode::OK, serde_json::json!({"ok": true})),
            Err(err) => error_response(StatusCode::CONFLICT, "operation_failed", &err.to_string()),
        },
        (Method::PUT, ["api", "settings"]) => {
            let body = match read_json::<SettingsPatch>(req, 64 * 1024).await {
                Ok(body) => body,
                Err(err) => {
                    return error_response(
                        StatusCode::BAD_REQUEST,
                        "operation_failed",
                        &err.to_string(),
                    );
                }
            };
            match state.update_settings(body) {
                Ok(settings) => {
                    json_response(StatusCode::OK, serde_json::json!({"settings": settings}))
                }
                Err(err) => error_response(
                    StatusCode::BAD_REQUEST,
                    "operation_failed",
                    &err.to_string(),
                ),
            }
        }
        _ => error_response(StatusCode::NOT_FOUND, "not_found", "接口不存在"),
    }
}

async fn proxy_outgoing_upload(
    req: Request<Incoming>,
    state: Arc<AppState>,
    id: &str,
    index: usize,
) -> Resp {
    let length = header_value(&req, "content-length").and_then(|v| v.parse::<u64>().ok());
    let upload = match state.outgoing_begin_upload(id, index, length) {
        Ok(upload) => upload,
        Err(err) => {
            return error_response(StatusCode::CONFLICT, "operation_failed", &err.to_string());
        }
    };
    let state_for_body = Arc::clone(&state);
    let id_for_body = id.to_string();
    let body = req.into_body().map_frame(move |frame| {
        if let Some(data) = frame.data_ref() {
            state_for_body.outgoing_add_progress(&id_for_body, index, data.len() as u64);
        }
        frame
    });
    let identity = state.client_identity();
    match client::upload_remote_file(
        &identity,
        &upload.target,
        id,
        &upload.token,
        index,
        body,
        upload.size,
    )
    .await
    {
        Ok(()) => {
            if let Err(err) = state.outgoing_finish_file(id, index) {
                return error_response(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "operation_failed",
                    &err.to_string(),
                );
            }
            match state.transfer_view(id) {
                Some(view) => json_response(StatusCode::OK, serde_json::json!({"transfer": view})),
                None => error_response(StatusCode::NOT_FOUND, "transfer_not_found", "传输不存在"),
            }
        }
        Err(err) => {
            state.outgoing_upload_failed(id, &format!("发送文件失败：{err}"));
            error_response(
                StatusCode::BAD_GATEWAY,
                "operation_failed",
                &err.to_string(),
            )
        }
    }
}

async fn handle_events(state: Arc<AppState>) -> Resp {
    let (tx, rx) = mpsc::channel::<std::result::Result<Frame<Bytes>, Infallible>>(8);
    let mut events = state.subscribe();
    let state_for_task = Arc::clone(&state);
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(10));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                changed = events.recv() => {
                    match changed {
                        Ok(()) => tokio::time::sleep(Duration::from_millis(80)).await,
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                        Err(_) => break,
                    }
                }
                _ = interval.tick() => {}
            }
            let snapshot: Snapshot = state_for_task.snapshot();
            let Ok(data) = serde_json::to_string(&snapshot) else {
                continue;
            };
            let event = format!("event: state\ndata: {data}\n\n");
            if tx.send(Ok(Frame::data(Bytes::from(event)))).await.is_err() {
                break;
            }
        }
    });

    let stream = ReceiverStream::new(rx);
    let body = StreamBody::new(stream).boxed();
    Response::builder()
        .status(StatusCode::OK)
        .header(CONTENT_TYPE, "text/event-stream; charset=utf-8")
        .header(CACHE_CONTROL, "no-cache")
        .header(CONNECTION, "keep-alive")
        .header("X-Accel-Buffering", "no")
        .body(body)
        .unwrap()
}

fn header_value<'a>(req: &'a Request<Incoming>, name: &str) -> Option<&'a str> {
    req.headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
}

async fn read_json<T: serde::de::DeserializeOwned>(
    req: Request<Incoming>,
    max: usize,
) -> Result<T> {
    let bytes = req
        .into_body()
        .collect()
        .await
        .context("读取请求失败")?
        .to_bytes();
    if bytes.len() > max {
        bail!("请求体过大");
    }
    serde_json::from_slice(&bytes).context("请求 JSON 格式无效")
}

fn full(bytes: impl Into<Bytes>) -> BoxBody<Bytes, Infallible> {
    Full::new(bytes.into()).boxed()
}

fn json_response<T: Serialize>(status: StatusCode, value: T) -> Resp {
    let data = serde_json::to_vec(&value).unwrap_or_else(|_| {
        br#"{"error":{"code":"serialization_failed","detail":"serialization failed"}}"#.to_vec()
    });
    Response::builder()
        .status(status)
        .header(CONTENT_TYPE, "application/json; charset=utf-8")
        .header(CACHE_CONTROL, "no-store")
        .header(X_CONTENT_TYPE_OPTIONS, "nosniff")
        .body(full(data))
        .unwrap()
}

fn error_response(status: StatusCode, code: &str, detail: &str) -> Resp {
    json_response(
        status,
        serde_json::json!({"error": {"code": code, "detail": detail}}),
    )
}

fn html_response(body: String) -> Resp {
    Response::builder()
        .status(StatusCode::OK)
        .header(CONTENT_TYPE, "text/html; charset=utf-8")
        .header(CACHE_CONTROL, "no-store")
        .header(X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header("Referrer-Policy", "no-referrer")
        .header("Content-Security-Policy", CSP)
        .body(full(body))
        .unwrap()
}

fn asset_response(content_type: &str, body: &'static str) -> Resp {
    Response::builder()
        .status(StatusCode::OK)
        .header(CONTENT_TYPE, content_type)
        .header(CACHE_CONTROL, "no-cache")
        .header(X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header("Content-Security-Policy", CSP)
        .body(full(body))
        .unwrap()
}

fn local_host_allowed(req: &Request<Incoming>) -> bool {
    let Some(host) = header_value(req, "host") else {
        return false;
    };
    let name = host
        .rsplit_once(':')
        .map(|(name, _)| name)
        .unwrap_or(host)
        .trim();
    name == "127.0.0.1" || name.eq_ignore_ascii_case("localhost") || name == "[::1]"
}

fn query_param(query: Option<&str>, key: &str) -> Option<String> {
    let query = query?;
    for part in query.split('&') {
        let (name, value) = part.split_once('=').unwrap_or((part, ""));
        if name == key {
            let decoded = percent_encoding::percent_decode_str(value)
                .decode_utf8_lossy()
                .to_string();
            return Some(decoded);
        }
    }
    None
}
