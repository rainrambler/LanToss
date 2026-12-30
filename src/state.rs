//! Shared application state: peers, transfers, settings, trust and history.

use std::collections::{HashMap, HashSet};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use chrono::Local;
use tokio::sync::broadcast;

use crate::client::{self, LocalIdentity, PeerTarget};
use crate::config::{AppPaths, SavedPeer, Settings, TrustedEntry, TrustedStore};
use crate::model::{
    CompleteResponse, DeviceInfo, Direction, FileMeta, FileView, KIND_TEXT, LocalDeviceView,
    MAX_FILES, MAX_TEXT_BYTES, PROTOCOL, PeerView, RemoteStatus, Snapshot, TransferRequest,
    TransferStatus, TransferView, VERSION,
};
use crate::tls::CertMaterial;
use crate::util::{
    constant_time_eq, display_fingerprint, format_address, normalize_alias, now_ms, random_token,
    sanitize_component, sanitize_relative_path,
};

const OFFLINE_AFTER_MS: i64 = 12_000;
/// Peers that have not sent a UDP discovery heartbeat recently are actively
/// probed over their authenticated API. This keeps presence working when
/// multicast is blocked and lets manually added devices stay online.
const PROBE_AFTER_MS: i64 = 4_000;
const PENDING_TIMEOUT: Duration = Duration::from_secs(5 * 60);
const ACTIVE_TIMEOUT: Duration = Duration::from_secs(2 * 60 * 60);

#[derive(Clone, Debug)]
pub struct PeerEntry {
    pub info: DeviceInfo,
    pub ip: IpAddr,
    pub last_seen: i64,
    pub manual: bool,
}

pub struct TransferEntry {
    pub view: TransferView,
    pub token: String,
    pub target: Option<PeerTarget>,
    pub save_dir: Option<PathBuf>,
    pub destinations: Vec<PathBuf>,
    pub uploaded: Vec<bool>,
}

pub struct IncomingUpload {
    pub part_path: PathBuf,
    pub final_path: PathBuf,
    pub size: u64,
}

pub struct OutgoingUpload {
    pub target: PeerTarget,
    pub token: String,
    pub size: u64,
}

pub struct AppState {
    pub paths: AppPaths,
    pub local_ip: IpAddr,
    pub cert: CertMaterial,
    pub identity: LocalIdentity,
    pub ui_token: String,
    pub started_at: Instant,
    pub discovery_enabled: bool,
    settings: RwLock<Settings>,
    peers: RwLock<HashMap<String, PeerEntry>>,
    transfers: RwLock<HashMap<String, TransferEntry>>,
    trusted: RwLock<TrustedStore>,
    events: broadcast::Sender<()>,
    last_progress_emit: Mutex<Instant>,
}

impl AppState {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        paths: AppPaths,
        mut settings: Settings,
        cert: CertMaterial,
        device_id: String,
        local_ip: IpAddr,
        api_port: u16,
        ui_token: String,
        discovery_enabled: bool,
    ) -> Arc<Self> {
        settings.port = api_port;
        let info = DeviceInfo {
            id: device_id,
            alias: settings.alias.clone(),
            device_type: settings.device_type.clone(),
            fingerprint: cert.fingerprint.clone(),
            port: api_port,
            protocol: PROTOCOL.to_string(),
            version: VERSION.to_string(),
        };
        let identity = LocalIdentity {
            info,
            cert: cert.clone(),
        };
        let trusted = paths.load_trusted();
        let saved = paths.load_saved_peers();
        let (events, _) = broadcast::channel(64);

        let mut peers = HashMap::new();
        for saved_peer in saved.peers {
            if saved_peer.info.id == identity.info.id || saved_peer.info.protocol != PROTOCOL {
                continue;
            }
            if let Ok(ip) = saved_peer.ip.parse::<IpAddr>() {
                peers.insert(
                    saved_peer.info.id.clone(),
                    PeerEntry {
                        info: saved_peer.info,
                        ip,
                        last_seen: 0,
                        manual: saved_peer.manual,
                    },
                );
            }
        }

        let mut transfers = HashMap::new();
        if let Some(history) = crate::config::read_json::<Vec<TransferView>>(&paths.history) {
            for view in history.into_iter().take(100) {
                transfers.insert(
                    view.id.clone(),
                    TransferEntry {
                        view,
                        token: String::new(),
                        target: None,
                        save_dir: None,
                        destinations: Vec::new(),
                        uploaded: Vec::new(),
                    },
                );
            }
        }

        Arc::new(Self {
            paths,
            local_ip,
            cert,
            identity,
            ui_token,
            started_at: Instant::now(),
            discovery_enabled,
            settings: RwLock::new(settings),
            peers: RwLock::new(peers),
            transfers: RwLock::new(transfers),
            trusted: RwLock::new(trusted),
            events,
            last_progress_emit: Mutex::new(Instant::now() - Duration::from_secs(1)),
        })
    }

    pub fn settings(&self) -> Settings {
        let mut settings = self.settings.read().unwrap().clone();
        settings.discovery = self.discovery_enabled;
        settings
    }

    pub fn local_info(&self) -> DeviceInfo {
        let settings = self.settings.read().unwrap();
        let mut info = self.identity.info.clone();
        info.alias = settings.alias.clone();
        info.device_type = settings.device_type.clone();
        info.port = settings.port;
        info
    }

    pub fn client_identity(&self) -> LocalIdentity {
        LocalIdentity {
            info: self.local_info(),
            cert: self.cert.clone(),
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        let settings = self.settings();
        let now = now_ms();
        let trusted = self.trusted.read().unwrap();
        let peers_guard = self.peers.read().unwrap();
        let mut peers: Vec<PeerView> = peers_guard
            .values()
            .map(|peer| {
                let online = now.saturating_sub(peer.last_seen) < OFFLINE_AFTER_MS;
                PeerView {
                    id: peer.info.id.clone(),
                    alias: peer.info.alias.clone(),
                    device_type: peer.info.device_type.clone(),
                    fingerprint: peer.info.fingerprint.clone(),
                    fingerprint_display: display_fingerprint(&peer.info.fingerprint),
                    address: format_address(&peer.ip, peer.info.port),
                    port: peer.info.port,
                    online,
                    manual: peer.manual,
                    trusted: trusted.peers.contains_key(&peer.info.fingerprint),
                    last_seen: peer.last_seen,
                }
            })
            .collect();
        peers.sort_by(|a, b| {
            b.online
                .cmp(&a.online)
                .then_with(|| a.alias.to_lowercase().cmp(&b.alias.to_lowercase()))
        });
        drop(peers_guard);
        drop(trusted);

        let transfers_guard = self.transfers.read().unwrap();
        let mut transfers: Vec<TransferView> = transfers_guard
            .values()
            .map(|entry| entry.view.clone())
            .collect();
        drop(transfers_guard);
        transfers.sort_by(|a, b| {
            b.status
                .is_active()
                .cmp(&a.status.is_active())
                .then_with(|| b.updated_at.cmp(&a.updated_at))
        });
        transfers.truncate(200);

        Snapshot {
            device: LocalDeviceView {
                device: self.local_info(),
                local_ip: self.local_ip.to_string(),
                fingerprint_display: display_fingerprint(&self.cert.fingerprint),
                download_dir: settings.download_dir.to_string_lossy().to_string(),
                discovery: settings.discovery,
                ui_url: format!("http://127.0.0.1:{}", settings.ui_port),
            },
            settings,
            peers,
            transfers,
            version: VERSION.to_string(),
            protocol: PROTOCOL.to_string(),
        }
    }

    pub fn emit(&self) {
        let _ = self.events.send(());
    }

    pub fn emit_progress(&self) {
        let mut last = self.last_progress_emit.lock().unwrap();
        if last.elapsed() >= Duration::from_millis(120) {
            *last = Instant::now();
            drop(last);
            let _ = self.events.send(());
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<()> {
        self.events.subscribe()
    }

    pub fn trusted_count(&self) -> usize {
        self.trusted.read().unwrap().peers.len()
    }

    pub fn is_trusted(&self, fingerprint: &str) -> bool {
        self.trusted
            .read()
            .unwrap()
            .peers
            .contains_key(&fingerprint.to_ascii_lowercase())
    }

    pub fn add_trusted(&self, fingerprint: &str, alias: &str) {
        {
            let mut trusted = self.trusted.write().unwrap();
            trusted.peers.insert(
                fingerprint.to_ascii_lowercase(),
                TrustedEntry {
                    alias: normalize_alias(alias),
                    added_at: now_ms(),
                },
            );
            if let Err(err) = self.paths.save_trusted(&trusted) {
                tracing::warn!("保存信任列表失败: {err}");
            }
        }
        self.emit();
    }

    pub fn note_discovered(&self, info: DeviceInfo, source_ip: IpAddr) -> bool {
        if info.id == self.identity.info.id
            || info.protocol != PROTOCOL
            || info.port == 0
            || info.fingerprint.len() != 64
            || info.alias.is_empty()
        {
            return false;
        }
        let now = now_ms();
        let changed;
        let mut persist = false;
        {
            let mut peers = self.peers.write().unwrap();
            if let Some(existing) = peers.get_mut(&info.id) {
                if !existing
                    .info
                    .fingerprint
                    .eq_ignore_ascii_case(&info.fingerprint)
                {
                    tracing::warn!(
                        "忽略身份指纹发生变化的设备 {}（{} -> {}）",
                        info.alias,
                        &existing.info.fingerprint[..8.min(existing.info.fingerprint.len())],
                        &info.fingerprint[..8.min(info.fingerprint.len())]
                    );
                    return false;
                }
                let was_offline = now.saturating_sub(existing.last_seen) >= OFFLINE_AFTER_MS;
                changed = was_offline
                    || existing.ip != source_ip
                    || existing.info.alias != info.alias
                    || existing.info.port != info.port
                    || existing.info.device_type != info.device_type;
                existing.ip = source_ip;
                existing.info = info;
                existing.last_seen = now;
            } else {
                peers.insert(
                    info.id.clone(),
                    PeerEntry {
                        info,
                        ip: source_ip,
                        last_seen: now,
                        manual: false,
                    },
                );
                changed = true;
                persist = true;
            }
        }
        if persist {
            self.save_peers();
        }
        if changed {
            self.emit();
        }
        changed
    }

    /// IDs of peers whose presence has not been refreshed recently enough and
    /// should be checked over the peer API by the background presence loop.
    pub fn peers_needing_probe(&self) -> Vec<String> {
        let now = now_ms();
        let peers = self.peers.read().unwrap();
        peers
            .iter()
            .filter(|(_, peer)| now.saturating_sub(peer.last_seen) >= PROBE_AFTER_MS)
            .map(|(id, _)| id.clone())
            .collect()
    }

    /// Actively verify a peer over mTLS and mark it online when reachable.
    ///
    /// Discovery beacons are the primary presence signal, but multicast is
    /// often filtered (firewalls, VPNs, client isolation) and manually added
    /// peers never send us beacons. A successful authenticated `info` request
    /// proves the peer is still present, so it refreshes `last_seen` just like
    /// a discovery heartbeat. Metadata changes are persisted, while an already
    /// online peer whose details did not change does not trigger an event.
    pub async fn probe_peer(self: &Arc<Self>, id: &str) -> bool {
        let (ip, port, fingerprint) = {
            let peers = self.peers.read().unwrap();
            let Some(peer) = peers.get(id) else {
                return false;
            };
            (peer.ip, peer.info.port, peer.info.fingerprint.clone())
        };
        let identity = self.client_identity();
        let (info, observed) = match client::fetch_device(&identity, ip, port).await {
            Ok(value) => value,
            Err(err) => {
                tracing::debug!("主动探测设备 {id} 失败: {err}");
                return false;
            }
        };
        if info.id != id
            || info.protocol != PROTOCOL
            || info.port == 0
            || info.fingerprint.len() != 64
            || info.alias.is_empty()
            || !info.fingerprint.eq_ignore_ascii_case(&observed)
            || !fingerprint.eq_ignore_ascii_case(&observed)
        {
            tracing::debug!("主动探测设备 {id} 身份校验失败，忽略结果");
            return false;
        }
        let now = now_ms();
        let changed;
        let persist;
        {
            let mut peers = self.peers.write().unwrap();
            let Some(peer) = peers.get_mut(id) else {
                return false;
            };
            if !peer
                .info
                .fingerprint
                .eq_ignore_ascii_case(&info.fingerprint)
            {
                return false;
            }
            let was_offline = now.saturating_sub(peer.last_seen) >= OFFLINE_AFTER_MS;
            let metadata_changed = peer.info.alias != info.alias
                || peer.info.device_type != info.device_type
                || peer.info.port != info.port
                || peer.info.version != info.version;
            changed = was_offline || metadata_changed;
            persist = metadata_changed;
            peer.info = info;
            peer.last_seen = now;
        }
        if persist {
            self.save_peers();
        }
        if changed {
            self.emit();
        }
        true
    }

    pub async fn add_manual_peer(self: &Arc<Self>, address: &str) -> Result<PeerView> {
        let (host, port) = crate::util::parse_target(address, self.settings().port)
            .context("地址格式应为 IP[:端口]")?;
        let ip = client::resolve_host(&host).await?;
        let identity = self.client_identity();
        let (info, observed) = client::fetch_device(&identity, ip, port).await?;
        if info.id == self.identity.info.id {
            bail!("不能添加本机");
        }
        {
            let mut peers = self.peers.write().unwrap();
            if let Some(existing) = peers.get(&info.id)
                && !existing.info.fingerprint.eq_ignore_ascii_case(&observed)
            {
                bail!("该设备 ID 的证书指纹已变化，请先在列表中移除旧设备");
            }
            let entry = PeerEntry {
                info: info.clone(),
                ip,
                last_seen: now_ms(),
                manual: true,
            };
            peers.insert(info.id.clone(), entry);
        }
        self.save_peers();
        self.emit();
        self.peer_view(&info.id).context("设备添加后未找到")
    }

    pub async fn refresh_peer(self: &Arc<Self>, id: &str) -> Result<PeerView> {
        let (ip, port) = {
            let peers = self.peers.read().unwrap();
            let peer = peers.get(id).context("设备不存在")?;
            (peer.ip, peer.info.port)
        };
        let identity = self.client_identity();
        match client::fetch_device(&identity, ip, port).await {
            Ok((info, observed)) => {
                if info.id != id {
                    bail!("对方身份已变化，请重新添加设备");
                }
                {
                    let mut peers = self.peers.write().unwrap();
                    if let Some(peer) = peers.get_mut(id) {
                        if !peer.info.fingerprint.eq_ignore_ascii_case(&observed) {
                            bail!("设备证书指纹已变化，已拒绝更新");
                        }
                        peer.info = info;
                        peer.ip = ip;
                        peer.last_seen = now_ms();
                    }
                }
                self.save_peers();
                self.emit();
                self.peer_view(id).context("设备不存在")
            }
            Err(err) => {
                if let Some(peer) = self.peers.write().unwrap().get_mut(id) {
                    peer.last_seen = 0;
                }
                self.emit();
                Err(err)
            }
        }
    }

    pub fn remove_peer(&self, id: &str) -> bool {
        let removed = self.peers.write().unwrap().remove(id);
        let Some(peer) = removed else {
            return false;
        };
        {
            let mut trusted = self.trusted.write().unwrap();
            if trusted.peers.remove(&peer.info.fingerprint).is_some()
                && let Err(err) = self.paths.save_trusted(&trusted)
            {
                tracing::warn!("保存信任列表失败: {err}");
            }
        }
        self.save_peers();
        self.emit();
        true
    }

    fn peer_view(&self, id: &str) -> Option<PeerView> {
        let now = now_ms();
        let peer = self.peers.read().unwrap().get(id)?.clone();
        let trusted = self.trusted.read().unwrap();
        Some(PeerView {
            id: peer.info.id.clone(),
            alias: peer.info.alias.clone(),
            device_type: peer.info.device_type.clone(),
            fingerprint: peer.info.fingerprint.clone(),
            fingerprint_display: display_fingerprint(&peer.info.fingerprint),
            address: format_address(&peer.ip, peer.info.port),
            port: peer.info.port,
            online: now.saturating_sub(peer.last_seen) < OFFLINE_AFTER_MS,
            manual: peer.manual,
            trusted: trusted.peers.contains_key(&peer.info.fingerprint),
            last_seen: peer.last_seen,
        })
    }

    fn save_peers(&self) {
        let saved: Vec<SavedPeer> = {
            let peers = self.peers.read().unwrap();
            peers
                .values()
                .map(|p| SavedPeer {
                    info: p.info.clone(),
                    ip: p.ip.to_string(),
                    manual: p.manual,
                })
                .collect()
        };
        let store = crate::config::SavedPeers { peers: saved };
        if let Err(err) = self.paths.save_saved_peers(&store) {
            tracing::warn!("保存设备列表失败: {err}");
        }
    }

    pub fn peer_target(&self, id: &str) -> Result<PeerTarget> {
        let peers = self.peers.read().unwrap();
        let peer = peers.get(id).context("设备已离线或不存在")?;
        Ok(PeerTarget {
            id: peer.info.id.clone(),
            alias: peer.info.alias.clone(),
            ip: peer.ip,
            port: peer.info.port,
            fingerprint: peer.info.fingerprint.clone(),
        })
    }

    pub fn local_peer_target(&self) -> PeerTarget {
        PeerTarget {
            id: self.identity.info.id.clone(),
            alias: self.local_info().alias,
            ip: self.local_ip,
            port: self.settings().port,
            fingerprint: self.cert.fingerprint.clone(),
        }
    }

    fn unique_relative(rel: &str, used: &mut HashSet<String>) -> String {
        let key = rel.to_lowercase();
        if used.insert(key) {
            return rel.to_string();
        }
        for n in 2..10_000 {
            let candidate = append_counter(rel, n);
            if used.insert(candidate.to_lowercase()) {
                return candidate;
            }
        }
        format!("{}-{}", rel, uuid::Uuid::new_v4().simple())
    }

    pub fn prepare_files(files: Vec<FileMeta>) -> Result<Vec<FileView>> {
        if files.is_empty() {
            bail!("至少选择一个文件");
        }
        if files.len() > MAX_FILES {
            bail!("文件数量超过上限（{MAX_FILES}）");
        }
        let mut used = HashSet::new();
        let mut out = Vec::with_capacity(files.len());
        for file in files {
            let raw = if file.relative_path.trim().is_empty() {
                file.name.as_str()
            } else {
                file.relative_path.as_str()
            };
            let rel = sanitize_relative_path(raw).context("文件路径不合法")?;
            let rel = Self::unique_relative(&rel, &mut used);
            let name = rel.rsplit('/').next().unwrap_or(&rel).to_string();
            // A "text" entry is an ordinary file on the wire; only the UI treats
            // it differently. Unknown markers are ignored so a future kind never
            // blocks an otherwise valid transfer.
            let kind = match file.kind.as_deref() {
                Some(KIND_TEXT) => {
                    if file.size > MAX_TEXT_BYTES {
                        bail!("文本消息过大（上限 {} KB）", MAX_TEXT_BYTES / 1024);
                    }
                    Some(KIND_TEXT.to_string())
                }
                _ => None,
            };
            let mime = if kind.is_some() {
                Some("text/plain".to_string())
            } else {
                file.mime.filter(|m| {
                    !m.is_empty() && m.len() <= 120 && !m.chars().any(|c| c.is_control())
                })
            };
            out.push(FileView {
                name,
                relative_path: rel,
                size: file.size,
                transferred: 0,
                mime,
                kind,
            });
        }
        if out.len() != 1 && out.iter().any(|file| file.kind.is_some()) {
            bail!("文本消息不能与其他文件混合发送");
        }
        Ok(out)
    }

    pub async fn create_outgoing(
        self: &Arc<Self>,
        peer_id: &str,
        files: Vec<FileMeta>,
        message: Option<String>,
    ) -> Result<TransferView> {
        let target = self.peer_target(peer_id)?;
        let files = Self::prepare_files(files)?;
        let total_size = files.iter().try_fold(0u64, |acc, f| {
            acc.checked_add(f.size).context("文件总大小溢出")
        })?;
        let id = uuid::Uuid::new_v4().to_string();
        let token = random_token();
        let now = now_ms();
        let message = clean_message(message);
        let request = TransferRequest {
            id: id.clone(),
            sender: self.local_info(),
            files: files
                .iter()
                .map(|f| FileMeta {
                    name: f.name.clone(),
                    relative_path: f.relative_path.clone(),
                    size: f.size,
                    mime: f.mime.clone(),
                    kind: f.kind.clone(),
                })
                .collect(),
            total_size,
            message: message.clone(),
        };
        let view = TransferView {
            id: id.clone(),
            direction: Direction::Outgoing,
            status: TransferStatus::Pending,
            peer_id: target.id.clone(),
            peer_alias: target.alias.clone(),
            peer_fingerprint: target.fingerprint.clone(),
            peer_address: format_address(&target.ip, target.port),
            files,
            total_size,
            transferred: 0,
            message,
            created_at: now,
            updated_at: now,
            error: None,
            save_dir: None,
        };
        {
            self.transfers.write().unwrap().insert(
                id.clone(),
                TransferEntry {
                    view: view.clone(),
                    token: token.clone(),
                    target: Some(target.clone()),
                    save_dir: None,
                    destinations: Vec::new(),
                    uploaded: vec![false; view.files.len()],
                },
            );
        }
        self.emit();

        let identity = self.client_identity();
        if let Err(err) = client::request_transfer(&identity, &target, &request, &token).await {
            self.mark_failed(&id, &format!("发起传输失败：{err}"));
            return Err(err);
        }

        let state = Arc::clone(self);
        let poll_id = id.clone();
        tokio::spawn(async move {
            state.poll_outgoing(poll_id).await;
        });
        Ok(view)
    }

    async fn poll_outgoing(self: Arc<Self>, id: String) {
        let deadline = tokio::time::Instant::now() + PENDING_TIMEOUT;
        let mut errors = 0u32;
        loop {
            if tokio::time::Instant::now() >= deadline {
                self.mark_failed(&id, "等待接收方确认超时");
                return;
            }
            let (target, token, status) = {
                let transfers = self.transfers.read().unwrap();
                let Some(entry) = transfers.get(&id) else {
                    return;
                };
                if entry.view.status != TransferStatus::Pending {
                    return;
                }
                let Some(target) = entry.target.clone() else {
                    return;
                };
                (target, entry.token.clone(), entry.view.status)
            };
            if status != TransferStatus::Pending {
                return;
            }
            let identity = self.client_identity();
            match client::remote_status(&identity, &target, &id, &token).await {
                Ok(remote) => {
                    errors = 0;
                    match remote.status {
                        TransferStatus::Pending => {}
                        TransferStatus::Accepted => {
                            self.set_status(&id, TransferStatus::Accepted, None);
                            return;
                        }
                        TransferStatus::Declined => {
                            self.set_status(&id, TransferStatus::Declined, remote.error);
                            return;
                        }
                        TransferStatus::Cancelled => {
                            self.set_status(&id, TransferStatus::Cancelled, remote.error);
                            return;
                        }
                        TransferStatus::Failed => {
                            self.set_status(
                                &id,
                                TransferStatus::Failed,
                                remote.error.or(Some("接收方传输失败".to_string())),
                            );
                            return;
                        }
                        TransferStatus::Completed => {
                            self.set_status(&id, TransferStatus::Completed, None);
                            return;
                        }
                        TransferStatus::Transferring => {
                            self.set_status(&id, TransferStatus::Accepted, None);
                            return;
                        }
                    }
                }
                Err(err) => {
                    errors += 1;
                    tracing::debug!("查询接收状态失败（{errors}）: {err}");
                    if errors >= 8 {
                        self.mark_failed(&id, &format!("无法连接接收方：{err}"));
                        return;
                    }
                }
            }
            tokio::time::sleep(Duration::from_millis(600)).await;
        }
    }

    pub async fn create_incoming(
        &self,
        peer_fingerprint: &str,
        peer_ip: IpAddr,
        peer_address: String,
        request: TransferRequest,
        token: &str,
    ) -> Result<TransferView> {
        if request.sender.protocol != PROTOCOL {
            bail!("协议不兼容");
        }
        if !request
            .sender
            .fingerprint
            .eq_ignore_ascii_case(peer_fingerprint)
        {
            bail!("请求声明的设备指纹与 TLS 身份不一致");
        }
        if request.sender.id == self.identity.info.id {
            bail!("不能向本机发送");
        }
        if uuid::Uuid::parse_str(&request.id).is_err() {
            bail!("传输 ID 无效");
        }
        if token.len() < 16 || token.len() > 160 {
            bail!("传输令牌无效");
        }
        self.note_discovered(request.sender.clone(), peer_ip);
        let files = Self::prepare_files(request.files)?;
        let total_size = files.iter().try_fold(0u64, |acc, f| {
            acc.checked_add(f.size).context("文件总大小溢出")
        })?;
        if total_size != request.total_size {
            bail!("文件大小与声明不一致");
        }
        if let Some(existing) = self.transfers.read().unwrap().get(&request.id) {
            if !existing
                .view
                .peer_fingerprint
                .eq_ignore_ascii_case(peer_fingerprint)
            {
                bail!("传输 ID 冲突");
            }
            return Ok(existing.view.clone());
        }

        let sender_alias = normalize_alias(&request.sender.alias);
        let settings = self.settings();
        let save_dir = unique_download_dir(&settings.download_dir, &sender_alias);
        let destinations = files
            .iter()
            .map(|f| save_dir.join(Path::new(&f.relative_path)))
            .collect();
        let now = now_ms();
        let message = clean_message(request.message);
        let auto_accept = settings.auto_accept_trusted && self.is_trusted(peer_fingerprint);
        let view = TransferView {
            id: request.id.clone(),
            direction: Direction::Incoming,
            status: if auto_accept {
                TransferStatus::Accepted
            } else {
                TransferStatus::Pending
            },
            peer_id: request.sender.id.clone(),
            peer_alias: sender_alias,
            peer_fingerprint: peer_fingerprint.to_ascii_lowercase(),
            peer_address,
            files,
            total_size,
            transferred: 0,
            message,
            created_at: now,
            updated_at: now,
            error: None,
            save_dir: if auto_accept {
                Some(save_dir.to_string_lossy().to_string())
            } else {
                None
            },
        };
        if auto_accept {
            tokio::fs::create_dir_all(&save_dir).await?;
        }
        let view_clone = view.clone();
        let uploaded = vec![false; view.files.len()];
        self.transfers.write().unwrap().insert(
            request.id.clone(),
            TransferEntry {
                view,
                token: token.to_string(),
                target: None,
                save_dir: Some(save_dir),
                destinations,
                uploaded,
            },
        );
        self.emit();
        Ok(view_clone)
    }

    pub fn incoming_accept(&self, id: &str, trust: bool) -> Result<TransferView> {
        let (view, fingerprint, alias, save_dir) = {
            let mut transfers = self.transfers.write().unwrap();
            let entry = transfers.get_mut(id).context("传输不存在")?;
            if entry.view.direction != Direction::Incoming {
                bail!("不是接收任务");
            }
            match entry.view.status {
                TransferStatus::Pending => {}
                TransferStatus::Accepted | TransferStatus::Transferring => {
                    return Ok(entry.view.clone());
                }
                _ => bail!("该任务已结束"),
            }
            let save_dir = entry.save_dir.clone().context("保存目录缺失")?;
            entry.view.status = TransferStatus::Accepted;
            entry.view.updated_at = now_ms();
            entry.view.save_dir = Some(save_dir.to_string_lossy().to_string());
            (
                entry.view.clone(),
                entry.view.peer_fingerprint.clone(),
                entry.view.peer_alias.clone(),
                save_dir,
            )
        };
        std::fs::create_dir_all(&save_dir).context("无法创建保存目录")?;
        if trust {
            self.add_trusted(&fingerprint, &alias);
            // 「信任此设备，之后自动接收」同时打开全局开关，否则下一次传输
            // 仍然会弹确认，和界面上的承诺不符。
            self.enable_auto_accept_trusted();
        }
        self.emit();
        Ok(view)
    }

    pub fn incoming_decline(&self, id: &str) -> Result<TransferView> {
        let view = {
            let mut transfers = self.transfers.write().unwrap();
            let entry = transfers.get_mut(id).context("传输不存在")?;
            if entry.view.direction != Direction::Incoming {
                bail!("不是接收任务");
            }
            if entry.view.status != TransferStatus::Pending {
                bail!("该任务已不在等待确认");
            }
            entry.view.status = TransferStatus::Declined;
            entry.view.updated_at = now_ms();
            entry.view.error = Some("已拒绝接收".to_string());
            entry.view.clone()
        };
        self.persist_history();
        self.emit();
        Ok(view)
    }

    pub fn incoming_begin_upload(
        &self,
        id: &str,
        token: &str,
        index: usize,
        content_length: Option<u64>,
    ) -> Result<IncomingUpload> {
        let (part_path, final_path, size) = {
            let mut transfers = self.transfers.write().unwrap();
            let entry = transfers.get_mut(id).context("传输不存在")?;
            verify_token(&entry.token, token)?;
            if entry.view.direction != Direction::Incoming {
                bail!("不是接收任务");
            }
            match entry.view.status {
                TransferStatus::Accepted | TransferStatus::Transferring => {}
                _ => bail!("当前状态不允许上传"),
            }
            let file = entry.view.files.get(index).context("文件序号无效")?;
            if let Some(length) = content_length
                && length != file.size
            {
                bail!("文件长度与声明不一致");
            }
            let dest = entry
                .destinations
                .get(index)
                .context("文件目标路径缺失")?
                .clone();
            if let Some(flag) = entry.uploaded.get_mut(index) {
                *flag = false;
            }
            entry.view.status = TransferStatus::Transferring;
            entry.view.updated_at = now_ms();
            (part_path(&dest), dest, file.size)
        };
        if let Some(parent) = final_path.parent() {
            std::fs::create_dir_all(parent).context("无法创建目录")?;
        }
        let _ = std::fs::remove_file(&part_path);
        self.emit();
        Ok(IncomingUpload {
            part_path,
            final_path,
            size,
        })
    }

    pub fn incoming_add_progress(&self, id: &str, index: usize, delta: u64) {
        {
            let mut transfers = self.transfers.write().unwrap();
            let Some(entry) = transfers.get_mut(id) else {
                return;
            };
            let Some(file) = entry.view.files.get_mut(index) else {
                return;
            };
            let remaining = file.size.saturating_sub(file.transferred);
            let delta = delta.min(remaining);
            file.transferred += delta;
            entry.view.transferred = entry.view.transferred.saturating_add(delta);
            entry.view.updated_at = now_ms();
        }
        self.emit_progress();
    }

    pub fn incoming_finish_upload(
        &self,
        id: &str,
        index: usize,
        upload: &IncomingUpload,
    ) -> Result<()> {
        if upload.final_path.exists() {
            let _ = std::fs::remove_file(&upload.final_path);
        }
        std::fs::rename(&upload.part_path, &upload.final_path)
            .with_context(|| format!("无法保存文件 {}", upload.final_path.display()))?;
        {
            let mut transfers = self.transfers.write().unwrap();
            if let Some(entry) = transfers.get_mut(id) {
                if let Some(file) = entry.view.files.get_mut(index) {
                    file.transferred = file.size;
                }
                if let Some(flag) = entry.uploaded.get_mut(index) {
                    *flag = true;
                }
                entry.view.updated_at = now_ms();
            }
        }
        self.emit();
        Ok(())
    }

    pub fn incoming_upload_failed(&self, id: &str, index: usize, error: &str) {
        {
            let mut transfers = self.transfers.write().unwrap();
            let Some(entry) = transfers.get_mut(id) else {
                return;
            };
            entry.view.status = TransferStatus::Failed;
            entry.view.error = Some(error.to_string());
            entry.view.updated_at = now_ms();
            if let Some(file) = entry.view.files.get_mut(index) {
                file.transferred = 0;
            }
        }
        self.persist_history();
        self.emit();
    }

    pub fn incoming_status(&self, id: &str, token: &str) -> Result<RemoteStatus> {
        let transfers = self.transfers.read().unwrap();
        let entry = transfers.get(id).context("传输不存在")?;
        verify_token(&entry.token, token)?;
        Ok(RemoteStatus {
            id: entry.view.id.clone(),
            status: entry.view.status,
            received: entry.view.transferred,
            error: entry.view.error.clone(),
        })
    }

    pub fn incoming_complete(&self, id: &str, token: &str) -> Result<CompleteResponse> {
        let response = {
            let mut transfers = self.transfers.write().unwrap();
            let entry = transfers.get_mut(id).context("传输不存在")?;
            verify_token(&entry.token, token)?;
            if entry.view.direction != Direction::Incoming {
                bail!("不是接收任务");
            }
            if entry.view.status == TransferStatus::Completed {
                return Ok(CompleteResponse {
                    id: id.to_string(),
                    status: TransferStatus::Completed,
                    received: entry.view.transferred,
                    files: entry.view.files.len(),
                });
            }
            if !matches!(
                entry.view.status,
                TransferStatus::Accepted | TransferStatus::Transferring
            ) {
                bail!("当前状态不能完成传输");
            }
            if entry.view.files.iter().any(|f| f.transferred != f.size)
                || entry.uploaded.len() != entry.view.files.len()
                || entry.uploaded.iter().any(|done| !done)
            {
                bail!("仍有文件未接收完整");
            }
            entry.view.status = TransferStatus::Completed;
            entry.view.transferred = entry.view.total_size;
            entry.view.updated_at = now_ms();
            CompleteResponse {
                id: id.to_string(),
                status: TransferStatus::Completed,
                received: entry.view.transferred,
                files: entry.view.files.len(),
            }
        };
        self.persist_history();
        self.emit();
        Ok(response)
    }

    pub fn incoming_cancel(&self, id: &str, token: &str) -> Result<()> {
        {
            let mut transfers = self.transfers.write().unwrap();
            let entry = transfers.get_mut(id).context("传输不存在")?;
            verify_token(&entry.token, token)?;
            if entry.view.status == TransferStatus::Completed {
                bail!("传输已完成，无法取消");
            }
            if entry.view.status.is_terminal() {
                return Ok(());
            }
            entry.view.status = TransferStatus::Cancelled;
            entry.view.updated_at = now_ms();
            for (index, dest) in entry.destinations.iter().enumerate() {
                let _ = std::fs::remove_file(part_path(dest));
                if let Some(file) = entry.view.files.get_mut(index) {
                    file.transferred = 0;
                }
            }
        }
        self.persist_history();
        self.emit();
        Ok(())
    }

    pub fn outgoing_begin_upload(
        &self,
        id: &str,
        index: usize,
        content_length: Option<u64>,
    ) -> Result<OutgoingUpload> {
        let mut transfers = self.transfers.write().unwrap();
        let entry = transfers.get_mut(id).context("传输不存在")?;
        if entry.view.direction != Direction::Outgoing {
            bail!("不是发送任务");
        }
        match entry.view.status {
            TransferStatus::Accepted | TransferStatus::Transferring => {}
            _ => bail!("当前状态不允许上传"),
        }
        let file = entry.view.files.get(index).context("文件序号无效")?;
        if let Some(length) = content_length
            && length != file.size
        {
            bail!("文件长度与声明不一致");
        }
        let target = entry.target.clone().context("设备连接信息缺失")?;
        if let Some(flag) = entry.uploaded.get_mut(index) {
            *flag = false;
        }
        entry.view.status = TransferStatus::Transferring;
        entry.view.updated_at = now_ms();
        let size = file.size;
        let token = entry.token.clone();
        drop(transfers);
        self.emit();
        Ok(OutgoingUpload {
            target,
            token,
            size,
        })
    }

    pub fn outgoing_add_progress(&self, id: &str, index: usize, delta: u64) {
        {
            let mut transfers = self.transfers.write().unwrap();
            let Some(entry) = transfers.get_mut(id) else {
                return;
            };
            let Some(file) = entry.view.files.get_mut(index) else {
                return;
            };
            let remaining = file.size.saturating_sub(file.transferred);
            let delta = delta.min(remaining);
            file.transferred += delta;
            entry.view.transferred = entry.view.transferred.saturating_add(delta);
            entry.view.updated_at = now_ms();
        }
        self.emit_progress();
    }

    pub fn outgoing_finish_file(&self, id: &str, index: usize) -> Result<()> {
        {
            let mut transfers = self.transfers.write().unwrap();
            let entry = transfers.get_mut(id).context("传输不存在")?;
            if let Some(file) = entry.view.files.get_mut(index) {
                file.transferred = file.size;
            }
            if let Some(flag) = entry.uploaded.get_mut(index) {
                *flag = true;
            }
            entry.view.updated_at = now_ms();
        }
        self.emit();
        Ok(())
    }

    pub fn outgoing_upload_failed(&self, id: &str, error: &str) {
        self.mark_failed(id, error);
    }

    pub async fn outgoing_complete(&self, id: &str) -> Result<TransferView> {
        let (target, token) = {
            let transfers = self.transfers.read().unwrap();
            let entry = transfers.get(id).context("传输不存在")?;
            if entry.view.direction != Direction::Outgoing {
                bail!("不是发送任务");
            }
            if entry.view.status == TransferStatus::Completed {
                return Ok(entry.view.clone());
            }
            if entry.view.files.iter().any(|f| f.transferred != f.size)
                || entry.uploaded.len() != entry.view.files.len()
                || entry.uploaded.iter().any(|done| !done)
            {
                bail!("仍有文件未发送完整");
            }
            (
                entry.target.clone().context("设备连接信息缺失")?,
                entry.token.clone(),
            )
        };
        let identity = self.client_identity();
        let response = client::complete_remote(&identity, &target, id, &token).await?;
        if response.status != TransferStatus::Completed {
            bail!("接收方未确认完成");
        }
        let view = {
            let mut transfers = self.transfers.write().unwrap();
            let entry = transfers.get_mut(id).context("传输不存在")?;
            entry.view.status = TransferStatus::Completed;
            entry.view.transferred = entry.view.total_size;
            entry.view.updated_at = now_ms();
            entry.view.clone()
        };
        self.persist_history();
        self.emit();
        Ok(view)
    }

    pub async fn outgoing_cancel(&self, id: &str) -> Result<TransferView> {
        let (target, token) = {
            let transfers = self.transfers.read().unwrap();
            let entry = transfers.get(id).context("传输不存在")?;
            if entry.view.direction != Direction::Outgoing {
                bail!("不是发送任务");
            }
            if entry.view.status.is_terminal() {
                return Ok(entry.view.clone());
            }
            (entry.target.clone(), entry.token.clone())
        };
        if let Some(target) = &target {
            let identity = self.client_identity();
            if let Err(err) = client::cancel_remote(&identity, target, id, &token).await {
                tracing::debug!("通知接收方取消失败: {err}");
            }
        }
        let view = {
            let mut transfers = self.transfers.write().unwrap();
            let entry = transfers.get_mut(id).context("传输不存在")?;
            entry.view.status = TransferStatus::Cancelled;
            entry.view.updated_at = now_ms();
            entry.view.error = Some("已取消".to_string());
            entry.view.clone()
        };
        self.persist_history();
        self.emit();
        Ok(view)
    }

    pub async fn cancel_transfer(&self, id: &str) -> Result<TransferView> {
        let direction = {
            let transfers = self.transfers.read().unwrap();
            let entry = transfers.get(id).context("传输不存在")?;
            entry.view.direction
        };
        match direction {
            Direction::Outgoing => self.outgoing_cancel(id).await,
            Direction::Incoming => {
                let token = {
                    let transfers = self.transfers.read().unwrap();
                    transfers
                        .get(id)
                        .map(|entry| entry.token.clone())
                        .context("传输不存在")?
                };
                if token.is_empty() {
                    bail!("历史任务无法取消");
                }
                self.incoming_cancel(id, &token)?;
                self.transfer_view(id).context("传输不存在")
            }
        }
    }

    pub fn transfer_view(&self, id: &str) -> Option<TransferView> {
        self.transfers
            .read()
            .unwrap()
            .get(id)
            .map(|entry| entry.view.clone())
    }

    pub fn save_dir_for(&self, id: &str) -> Option<PathBuf> {
        self.transfers
            .read()
            .unwrap()
            .get(id)
            .and_then(|entry| entry.save_dir.clone())
    }

    /// Text payload of a received message.
    ///
    /// Text messages are ordinary `.txt` files on the wire, so the content is
    /// read back from the saved file on demand instead of being carried in
    /// every state snapshot (which is pushed over SSE).
    ///
    /// Returns `Ok(None)` when the transfer has no text entry. The `Text` is
    /// capped at [`MAX_TEXT_BYTES`]; older history entries resolve their path
    /// from `save_dir` because `destinations` is not persisted.
    pub fn transfer_text(&self, id: &str) -> Result<Option<String>> {
        let (path, size) = {
            let transfers = self.transfers.read().unwrap();
            let entry = transfers.get(id).context("传输不存在")?;
            let Some(index) = entry
                .view
                .files
                .iter()
                .position(|file| file.kind.as_deref() == Some(KIND_TEXT))
            else {
                return Ok(None);
            };
            let file = &entry.view.files[index];
            if file.size > MAX_TEXT_BYTES {
                bail!("文本消息过大");
            }
            let path = entry
                .destinations
                .get(index)
                .cloned()
                .or_else(|| {
                    entry
                        .view
                        .save_dir
                        .as_ref()
                        .map(|dir| Path::new(dir).join(&file.relative_path))
                })
                .context("文本文件尚未保存")?;
            (path, file.size)
        };
        let data = std::fs::read(&path).context("读取文本失败")?;
        if data.len() as u64 > MAX_TEXT_BYTES || size > MAX_TEXT_BYTES {
            bail!("文本消息过大");
        }
        Ok(Some(String::from_utf8_lossy(&data).into_owned()))
    }

    pub fn open_folder(&self, id: &str) -> Result<()> {
        let dir = self.save_dir_for(id).context("该任务没有保存目录")?;
        if !dir.exists() {
            bail!("保存目录不存在");
        }
        #[cfg(target_os = "ios")]
        {
            // iOS has no shell process for Rust to launch; the Swift shell
            // opens the Files picker/share sheet from the injected UI button.
            let _ = dir;
            Ok(())
        }
        #[cfg(not(target_os = "ios"))]
        {
            #[cfg(target_os = "macos")]
            if crate::macos::open_path(&dir).is_ok() {
                return Ok(());
            }
            open::that(&dir).context("无法打开文件夹")?;
            Ok(())
        }
    }

    pub fn remove_transfer(&self, id: &str) -> Result<()> {
        {
            let mut transfers = self.transfers.write().unwrap();
            let entry = transfers.get(id).context("传输不存在")?;
            if entry.view.status.is_active() {
                bail!("进行中的任务不能删除，请先取消");
            }
            transfers.remove(id);
        }
        self.persist_history();
        self.emit();
        Ok(())
    }

    /// Turn on "auto accept trusted devices".
    ///
    /// Called when the user trusts a device from the incoming confirm dialog:
    /// trusting a device is the user's consent to receive from it unattended, so
    /// the global switch follows instead of leaving the next transfer pending.
    pub fn enable_auto_accept_trusted(&self) {
        if self.settings.read().unwrap().auto_accept_trusted {
            return;
        }
        let patch = crate::model::SettingsPatch {
            auto_accept_trusted: Some(true),
            ..Default::default()
        };
        if let Err(err) = self.update_settings(patch) {
            tracing::warn!("保存自动接收设置失败: {err}");
        }
    }

    pub fn update_settings(&self, patch: crate::model::SettingsPatch) -> Result<Settings> {
        let settings = {
            let mut guard = self.settings.write().unwrap();
            if let Some(alias) = patch.alias {
                guard.alias = normalize_alias(&alias);
            }
            if let Some(dir) = patch.download_dir {
                if dir.trim().is_empty() {
                    bail!("保存目录不能为空");
                }
                let path = PathBuf::from(dir);
                std::fs::create_dir_all(&path).context("无法创建保存目录")?;
                guard.download_dir = path;
            }
            if let Some(auto) = patch.auto_accept_trusted {
                guard.auto_accept_trusted = auto;
            }
            if let Some(open) = patch.open_folder_on_complete {
                guard.open_folder_on_complete = open;
            }
            if let Some(language) = patch.language {
                guard.language = crate::i18n::Lang::from_code(&language).code().to_string();
            }
            guard.clone()
        };
        self.paths.save_settings(&settings)?;
        self.emit();
        let mut effective = settings;
        effective.discovery = self.discovery_enabled;
        Ok(effective)
    }

    pub fn sweep_expired(&self) -> usize {
        let now = now_ms();
        let mut changed = 0usize;
        {
            let mut transfers = self.transfers.write().unwrap();
            for entry in transfers.values_mut() {
                let age_ms = now.saturating_sub(entry.view.updated_at) as u64;
                if entry.view.status == TransferStatus::Pending
                    && age_ms > PENDING_TIMEOUT.as_millis() as u64
                {
                    entry.view.status = TransferStatus::Declined;
                    entry.view.error = Some("等待确认超时".to_string());
                    entry.view.updated_at = now;
                    changed += 1;
                } else if matches!(
                    entry.view.status,
                    TransferStatus::Accepted | TransferStatus::Transferring
                ) && age_ms > ACTIVE_TIMEOUT.as_millis() as u64
                {
                    entry.view.status = TransferStatus::Failed;
                    entry.view.error = Some("传输长时间无进展，已中止".to_string());
                    entry.view.updated_at = now;
                    changed += 1;
                }
            }
        }
        if changed > 0 {
            self.persist_history();
            self.emit();
        }
        changed
    }

    fn set_status(&self, id: &str, status: TransferStatus, error: Option<String>) {
        let changed = {
            let mut transfers = self.transfers.write().unwrap();
            if let Some(entry) = transfers.get_mut(id) {
                entry.view.status = status;
                entry.view.error = error;
                entry.view.updated_at = now_ms();
                true
            } else {
                false
            }
        };
        if changed {
            if status.is_terminal() {
                self.persist_history();
            }
            self.emit();
        }
    }

    fn mark_failed(&self, id: &str, error: &str) {
        self.set_status(id, TransferStatus::Failed, Some(error.to_string()));
    }

    pub fn persist_history(&self) {
        let views: Vec<TransferView> = {
            let transfers = self.transfers.read().unwrap();
            let mut views: Vec<_> = transfers
                .values()
                .filter(|entry| entry.view.status.is_terminal())
                .map(|entry| entry.view.clone())
                .collect();
            views.sort_by_key(|view| std::cmp::Reverse(view.updated_at));
            views.truncate(100);
            views
        };
        if let Err(err) = crate::config::write_json_atomic(&self.paths.history, &views) {
            tracing::warn!("保存历史记录失败: {err}");
        }
    }
}

fn verify_token(expected: &str, actual: &str) -> Result<()> {
    if !constant_time_eq(expected, actual) {
        bail!("传输令牌无效");
    }
    Ok(())
}

fn clean_message(message: Option<String>) -> Option<String> {
    let message = message?;
    let cleaned: String = message
        .chars()
        .filter(|c| !c.is_control() || *c == '\n')
        .take(500)
        .collect();
    let cleaned = cleaned.trim().to_string();
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned)
    }
}

fn append_counter(rel: &str, n: usize) -> String {
    let (parent, name) = match rel.rsplit_once('/') {
        Some((parent, name)) => (Some(parent), name),
        None => (None, rel),
    };
    let candidate = match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() => format!("{stem} ({n}).{ext}"),
        _ => format!("{name} ({n})"),
    };
    match parent {
        Some(parent) => format!("{parent}/{candidate}"),
        None => candidate,
    }
}

fn part_path(dest: &Path) -> PathBuf {
    let mut value = dest.as_os_str().to_os_string();
    value.push(".lantoss-part");
    PathBuf::from(value)
}

fn unique_download_dir(base: &Path, sender: &str) -> PathBuf {
    let alias = sanitize_component(sender);
    let stamp = Local::now().format("%Y%m%d-%H%M%S");
    // `<sender>-<date>-<time>`: receive folders land directly in the user's
    // Download folder, where a product-name prefix is only noise.
    let name = format!("{alias}-{stamp}");
    let mut candidate = base.join(&name);
    let mut n = 2;
    while candidate.exists() {
        candidate = base.join(format!("{name}-{n}"));
        n += 1;
    }
    candidate
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(name: &str, path: &str) -> FileMeta {
        FileMeta {
            name: name.to_string(),
            relative_path: path.to_string(),
            size: 10,
            mime: None,
            kind: None,
        }
    }

    #[test]
    fn download_folders_are_named_after_the_sender() {
        let temp = tempfile::tempdir().unwrap();
        let dir = unique_download_dir(temp.path(), "Pixel 9");
        assert_eq!(dir.parent(), Some(temp.path()));
        let name = dir.file_name().unwrap().to_string_lossy().to_string();

        // `<sender>-<YYYYMMDD>-<HHMMSS>`: no product prefix, stays sortable.
        assert!(!name.starts_with("LanToss"), "{name}");
        let rest = name
            .strip_prefix("Pixel 9-")
            .unwrap_or_else(|| panic!("unexpected folder name: {name}"));
        assert_eq!(rest.len(), 15, "{name}");
        assert_eq!(&rest[8..9], "-", "{name}");
        assert!(
            rest[..8].bytes().all(|b| b.is_ascii_digit())
                && rest[9..].bytes().all(|b| b.is_ascii_digit()),
            "{name}"
        );

        // Path separators in a sender alias must not escape the download folder.
        let nested = unique_download_dir(temp.path(), "../evil/host");
        assert_eq!(nested.parent(), Some(temp.path()));
        assert!(!nested.to_string_lossy().contains(".."));
    }

    #[test]
    fn unique_file_names_keep_count_and_order() {
        let files = AppState::prepare_files(vec![
            meta("a.txt", "a.txt"),
            meta("a.txt", "a.txt"),
            meta("a.txt", "../a.txt"),
        ]);
        assert!(files.is_err());
        let files = AppState::prepare_files(vec![
            meta("a.txt", "a.txt"),
            meta("a.txt", "a.txt"),
            meta("a.txt", "dir/a.txt"),
        ])
        .unwrap();
        assert_eq!(files.len(), 3);
        assert_eq!(files[1].relative_path, "a (2).txt");
        assert_eq!(files[2].relative_path, "dir/a.txt");
    }

    #[test]
    fn text_messages_are_single_and_size_limited() {
        let text = |size: u64| FileMeta {
            name: "text-20260101-000000.txt".to_string(),
            relative_path: "text-20260101-000000.txt".to_string(),
            size,
            mime: None,
            kind: Some(KIND_TEXT.to_string()),
        };

        let prepared = AppState::prepare_files(vec![text(5)]).unwrap();
        assert_eq!(prepared.len(), 1);
        assert_eq!(prepared[0].kind.as_deref(), Some(KIND_TEXT));
        // The marker decides the MIME type, whatever the sender claimed.
        assert_eq!(prepared[0].mime.as_deref(), Some("text/plain"));

        assert!(AppState::prepare_files(vec![text(MAX_TEXT_BYTES + 1)]).is_err());
        assert!(AppState::prepare_files(vec![text(5), meta("a.txt", "a.txt")]).is_err());

        // Regular files keep `kind = None` and their own MIME type.
        let files = AppState::prepare_files(vec![meta("a.txt", "a.txt")]).unwrap();
        assert!(files[0].kind.is_none());

        // Unknown markers from a future peer must not block the transfer.
        let future = FileMeta {
            kind: Some("future".to_string()),
            ..meta("f.bin", "f.bin")
        };
        let files = AppState::prepare_files(vec![future]).unwrap();
        assert!(files[0].kind.is_none());
    }

    async fn start_test_instance(
        temp: &tempfile::TempDir,
        alias: &str,
    ) -> crate::http::ServerHandle {
        let paths = AppPaths::discover(Some(temp.path().join("config"))).unwrap();
        let cert = CertMaterial::load_or_create(&paths, "127.0.0.1".parse().unwrap()).unwrap();
        let settings = Settings {
            alias: alias.to_string(),
            port: 0,
            ui_port: 0,
            download_dir: temp.path().join("downloads"),
            discovery: false,
            ..Settings::default()
        };
        crate::http::start(crate::http::ServerOptions {
            paths,
            settings,
            cert,
            device_id: uuid::Uuid::new_v4().to_string(),
            local_ip: "127.0.0.1".parse().unwrap(),
            discovery: false,
        })
        .await
        .unwrap()
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn stale_peers_are_probed_back_online_without_discovery() {
        let temp_a = tempfile::tempdir().unwrap();
        let temp_b = tempfile::tempdir().unwrap();
        let a = start_test_instance(&temp_a, "Probe-A").await;
        let b = start_test_instance(&temp_b, "Probe-B").await;

        let b_id = b.state.local_info().id;
        let added = a
            .state
            .add_manual_peer(&format!("127.0.0.1:{}", b.api_addr.port()))
            .await
            .unwrap();
        assert!(added.online);

        // Simulate a saved peer whose last discovery heartbeat is old (or a
        // peer behind a firewall that drops UDP multicast).
        {
            let mut peers = a.state.peers.write().unwrap();
            peers.get_mut(&b_id).unwrap().last_seen = 0;
        }
        assert!(a.state.peers_needing_probe().contains(&b_id));
        assert!(
            !a.state
                .snapshot()
                .peers
                .iter()
                .find(|peer| peer.id == b_id)
                .unwrap()
                .online
        );

        let mut online = false;
        for _ in 0..80 {
            if a.state
                .snapshot()
                .peers
                .iter()
                .find(|peer| peer.id == b_id)
                .is_some_and(|peer| peer.online)
            {
                online = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert!(online, "presence loop should probe stale peers back online");

        a.shutdown().await;
        b.shutdown().await;
    }
}
