//! Native desktop front-end built with egui/eframe.
//!
//! The native window shares the same `AppState` and peer API as the embedded
//! browser UI. It is an additional front-end, not a second implementation of
//! the transfer protocol.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use std::sync::Arc;
#[cfg(windows)]
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId,
    Frame, Id, Layout, Margin, RichText, ScrollArea, Sense, Stroke, TextStyle, Vec2,
};
use futures_util::{StreamExt, stream};
use http_body_util::StreamBody;
use hyper::body::{Bytes, Frame as BodyFrame};
#[cfg(windows)]
use raw_window_handle::{HasWindowHandle, RawWindowHandle, Win32WindowHandle};
use tokio::runtime::Handle;
use tokio_util::io::ReaderStream;
#[cfg(windows)]
use windows_sys::Win32::UI::Shell::IsUserAnAdmin;

use crate::client;
use crate::i18n::{Lang, pick, pick_owned};
use crate::model::{
    Direction, FileMeta, KIND_TEXT, MAX_TEXT_BYTES, SettingsPatch, Snapshot, TransferStatus,
    TransferView,
};
use crate::scan::{LocalFile, collect_local_files};
use crate::state::AppState;
use crate::util::{display_fingerprint, human_bytes, human_speed};

const BG: Color32 = Color32::from_rgb(8, 8, 10);
const SIDE_BG: Color32 = Color32::from_rgb(12, 12, 14);
const MODAL_BG: Color32 = Color32::from_rgb(21, 21, 24);
const CARD: Color32 = Color32::from_rgb(20, 20, 23);
const CARD_HOVER: Color32 = Color32::from_rgb(29, 29, 33);
const CARD_SELECTED: Color32 = Color32::from_rgb(42, 20, 22);
const ACCENT: Color32 = Color32::from_rgb(229, 72, 77);
const ACCENT_DARK: Color32 = Color32::from_rgb(142, 42, 46);
const ACCENT_SOFT: Color32 = Color32::from_rgb(42, 21, 23);
const STEEL: Color32 = Color32::from_rgb(197, 197, 203);
const WARM: Color32 = Color32::from_rgb(255, 154, 158);
const DANGER: Color32 = Color32::from_rgb(255, 99, 105);
const TEXT: Color32 = Color32::from_rgb(244, 244, 245);
const MUTED: Color32 = Color32::from_rgb(161, 161, 168);
const MUTED_2: Color32 = Color32::from_rgb(110, 110, 118);
const LINE: Color32 = Color32::from_rgb(42, 42, 46);

pub fn run(state: Arc<AppState>, runtime: Handle) -> Result<()> {
    let lang = Lang::from_code(&state.snapshot().settings.language);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(pick(lang, "LanToss · 局域网快传", "LanToss · LAN Transfer"))
            .with_inner_size([1200.0, 700.0])
            .with_min_inner_size([960.0, 580.0])
            .with_clamp_size_to_monitor_size(true)
            // Windows-only opt-in (ignored elsewhere). Elevated processes still
            // cannot receive Explorer drops because of UIPI; see
            // `process_is_elevated`.
            .with_drag_and_drop(true)
            .with_icon(app_icon()),
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        "LanToss",
        options,
        Box::new(move |cc| Ok(Box::new(NativeApp::new(cc, state, runtime)))),
    )
    .map_err(|err| anyhow::anyhow!("native UI failed to start: {err}"))
}

/// Whether the current process has an elevated (administrator) token.
///
/// Windows User Interface Privilege Isolation blocks drag-and-drop from the
/// medium-integrity Explorer into a high-integrity process: the shell shows the
/// "forbidden" cursor and the window never receives the files. There is no
/// supported way around it, so the UI has to fall back to the file picker.
/// macOS has no equivalent restriction, which is why the same code works there.
fn process_is_elevated() -> bool {
    #[cfg(windows)]
    {
        // `IsUserAnAdmin` is only TRUE for an unfiltered (elevated) token; under
        // UAC a normal launch of an administrator account gets a filtered token.
        unsafe { IsUserAnAdmin() != 0 }
    }
    #[cfg(not(windows))]
    {
        false
    }
}

#[derive(Clone)]
struct Toast {
    text: String,
    error: bool,
    at: Instant,
}

enum UiEvent {
    PeerAdded(std::result::Result<String, String>),
    SendStarted,
    SendFinished(std::result::Result<(), String>),
    Notice(String),
    Error(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SendMode {
    Files,
    Text,
}

struct NativeApp {
    state: Arc<AppState>,
    runtime: Handle,
    snapshot: Snapshot,
    lang: Lang,
    settings_lang: Lang,
    selected_peer: Option<String>,
    files: Vec<LocalFile>,
    message: String,
    send_mode: SendMode,
    text_body: String,
    pending_text_send: bool,
    busy_send: bool,
    incoming_id: Option<String>,
    dismissed_incoming: HashSet<String>,
    trust_incoming: bool,
    show_add_peer: bool,
    add_peer_addr: String,
    add_peer_error: Option<String>,
    add_peer_pending: bool,
    show_settings: bool,
    settings_alias: String,
    settings_download_dir: String,
    settings_auto_accept: bool,
    settings_open_folder: bool,
    settings_error: Option<String>,
    toast: Option<Toast>,
    speed: HashMap<String, SpeedSample>,
    last_refresh: Instant,
    drag_active: bool,
    /// True when the process runs with an elevated (administrator) token.
    /// On Windows that makes Explorer -> app drag-and-drop impossible (UIPI),
    /// so the drop zone explains the restriction instead of inviting a drop.
    elevated: bool,
    logged_metrics: bool,
    tx: Sender<UiEvent>,
    rx: Receiver<UiEvent>,
    #[cfg(windows)]
    tray: Option<crate::tray::TrayIcon>,
    #[cfg(windows)]
    main_hwnd: isize,
    #[cfg(windows)]
    exit_requested: Arc<AtomicBool>,
}

struct SpeedSample {
    at: Instant,
    bytes: u64,
    speed: f64,
}

impl NativeApp {
    fn new(cc: &eframe::CreationContext<'_>, state: Arc<AppState>, runtime: Handle) -> Self {
        install_fonts(&cc.egui_ctx);
        configure_style(&cc.egui_ctx);
        let snapshot = state.snapshot();
        let selected_peer = snapshot
            .peers
            .iter()
            .find(|peer| peer.online)
            .map(|peer| peer.id.clone());
        let (tx, rx) = mpsc::channel();
        let lang = Lang::from_code(&snapshot.settings.language);
        #[cfg(windows)]
        let main_hwnd = match cc.window_handle() {
            Ok(handle) => match handle.as_raw() {
                RawWindowHandle::Win32(Win32WindowHandle { hwnd, .. }) => hwnd.get(),
                _ => 0,
            },
            Err(_) => 0,
        };
        #[cfg(windows)]
        let exit_requested = Arc::new(AtomicBool::new(false));
        #[cfg(windows)]
        let tray = crate::tray::TrayIcon::new(lang, main_hwnd, Arc::clone(&exit_requested));
        let elevated = process_is_elevated();
        if elevated {
            tracing::warn!(
                "运行在管理员身份下：Windows 的 UIPI 会阻止从资源管理器拖入文件，请在界面中改用文件选择，或以普通身份重新启动"
            );
        }
        Self {
            state,
            runtime,
            lang,
            settings_lang: lang,
            selected_peer,
            files: Vec::new(),
            message: String::new(),
            send_mode: SendMode::Files,
            text_body: String::new(),
            pending_text_send: false,
            busy_send: false,
            incoming_id: None,
            dismissed_incoming: HashSet::new(),
            trust_incoming: false,
            show_add_peer: false,
            add_peer_addr: String::new(),
            add_peer_error: None,
            add_peer_pending: false,
            show_settings: false,
            settings_alias: snapshot.settings.alias.clone(),
            settings_download_dir: snapshot.settings.download_dir.display().to_string(),
            settings_auto_accept: snapshot.settings.auto_accept_trusted,
            settings_open_folder: snapshot.settings.open_folder_on_complete,
            settings_error: None,
            toast: None,
            speed: HashMap::new(),
            last_refresh: Instant::now(),
            drag_active: false,
            elevated,
            logged_metrics: false,
            snapshot,
            tx,
            rx,
            #[cfg(windows)]
            tray,
            #[cfg(windows)]
            main_hwnd,
            #[cfg(windows)]
            exit_requested,
        }
    }

    fn refresh(&mut self) {
        self.snapshot = self.state.snapshot();
        self.lang = Lang::from_code(&self.snapshot.settings.language);
        if self
            .selected_peer
            .as_ref()
            .is_none_or(|id| !self.snapshot.peers.iter().any(|peer| &peer.id == id))
        {
            self.selected_peer = self
                .snapshot
                .peers
                .iter()
                .find(|peer| peer.online)
                .map(|peer| peer.id.clone());
        }
        self.last_refresh = Instant::now();
    }

    fn drain_events(&mut self) {
        while let Ok(event) = self.rx.try_recv() {
            match event {
                UiEvent::PeerAdded(Ok(id)) => {
                    self.add_peer_pending = false;
                    self.show_add_peer = false;
                    self.add_peer_addr.clear();
                    self.selected_peer = Some(id);
                    self.toast(pick(self.lang, "设备已添加", "Device added"), false);
                    self.refresh();
                }
                UiEvent::PeerAdded(Err(err)) => {
                    self.add_peer_pending = false;
                    self.add_peer_error = Some(err);
                }
                UiEvent::SendStarted => {
                    self.files.clear();
                    self.message.clear();
                    if self.pending_text_send {
                        self.text_body.clear();
                    }
                    self.refresh();
                }
                UiEvent::SendFinished(Ok(())) => {
                    self.busy_send = false;
                    let text_send = std::mem::take(&mut self.pending_text_send);
                    self.toast(
                        if text_send {
                            pick(self.lang, "文本已发送", "Text sent")
                        } else {
                            pick(self.lang, "文件已发送完成", "Files sent")
                        },
                        false,
                    );
                    self.refresh();
                }
                UiEvent::SendFinished(Err(err)) => {
                    self.busy_send = false;
                    self.pending_text_send = false;
                    self.toast(
                        pick_owned(
                            self.lang,
                            format!("传输失败：{err}"),
                            format!("Transfer failed: {err}"),
                        ),
                        true,
                    );
                    self.refresh();
                }
                UiEvent::Notice(text) => {
                    self.toast(text, false);
                    self.refresh();
                }
                UiEvent::Error(text) => {
                    self.toast(text, true);
                    self.refresh();
                }
            }
        }
    }

    fn toast(&mut self, text: impl Into<String>, error: bool) {
        self.toast = Some(Toast {
            text: text.into(),
            error,
            at: Instant::now(),
        });
    }

    fn select_peer(&mut self, id: String) {
        self.selected_peer = Some(id);
    }

    fn add_paths(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        // Dropping or picking files switches back to the file pane, so the new
        // selection is visible.
        self.send_mode = SendMode::Files;
        match collect_local_files(&paths) {
            Ok(files) => {
                let mut added = 0;
                for file in files {
                    if self.files.len() >= crate::model::MAX_FILES {
                        self.toast(
                            pick(
                                self.lang,
                                "一次最多选择 4096 个文件",
                                "You can select at most 4096 files at once",
                            ),
                            true,
                        );
                        break;
                    }
                    if self.files.iter().any(|existing| existing.path == file.path) {
                        continue;
                    }
                    self.files.push(file);
                    added += 1;
                }
                if added == 0 {
                    self.toast(pick(self.lang, "没有新增文件", "No new files added"), true);
                }
            }
            Err(err) => self.toast(
                pick_owned(
                    self.lang,
                    format!("读取文件失败：{err:#}"),
                    format!("Could not read the files: {err:#}"),
                ),
                true,
            ),
        }
    }

    fn pick_files(&mut self) {
        if let Some(paths) = rfd::FileDialog::new().pick_files() {
            self.add_paths(paths);
        }
    }

    fn pick_folder(&mut self) {
        if let Some(path) = rfd::FileDialog::new().pick_folder() {
            self.add_paths(vec![path]);
        }
    }

    fn start_send(&mut self) {
        if self.busy_send {
            return;
        }
        let Some(peer_id) = self.selected_peer.clone() else {
            self.toast(
                pick(self.lang, "请先选择接收设备", "Select a receiver first"),
                true,
            );
            return;
        };
        if self.send_mode == SendMode::Text {
            self.start_text_send(peer_id);
            return;
        }
        if self.files.is_empty() {
            return;
        }
        let files = self.files.clone();
        let message = {
            let trimmed = self.message.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        };
        self.pending_text_send = false;
        self.busy_send = true;
        let state = Arc::clone(&self.state);
        let tx = self.tx.clone();
        let lang = self.lang;
        self.runtime.spawn(async move {
            let metas = files
                .iter()
                .map(|file| FileMeta {
                    name: file.name.clone(),
                    relative_path: file.relative_path.clone(),
                    size: file.size,
                    mime: file.mime.clone(),
                    kind: None,
                })
                .collect();
            let view = match state.create_outgoing(&peer_id, metas, message).await {
                Ok(view) => view,
                Err(err) => {
                    let _ = tx.send(UiEvent::SendFinished(Err(err.to_string())));
                    return;
                }
            };
            let id = view.id.clone();
            let _ = tx.send(UiEvent::SendStarted);
            let result = send_transfer_files(Arc::clone(&state), id.clone(), files, lang).await;
            if let Err(err) = &result {
                state.outgoing_upload_failed(&id, &format!("{err:#}"));
            }
            let _ = tx.send(UiEvent::SendFinished(
                result.map_err(|err| format!("{err:#}")),
            ));
        });
    }

    /// Text goes out as a one-file transfer carrying `kind: "text"`.
    fn start_text_send(&mut self, peer_id: String) {
        let body = self.text_body.trim().to_string();
        if body.is_empty() {
            return;
        }
        let bytes = body.into_bytes();
        let size = bytes.len() as u64;
        if size > MAX_TEXT_BYTES {
            self.toast(
                pick_owned(
                    self.lang,
                    format!("文本超过 {}，请改用文件发送", human_bytes(MAX_TEXT_BYTES)),
                    format!(
                        "Text exceeds {}; send it as a file instead",
                        human_bytes(MAX_TEXT_BYTES)
                    ),
                ),
                true,
            );
            return;
        }
        let lang = self.lang;
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
        let name = pick_owned(
            lang,
            format!("文本-{stamp}.txt"),
            format!("Text-{stamp}.txt"),
        );
        self.pending_text_send = true;
        self.busy_send = true;
        let state = Arc::clone(&self.state);
        let tx = self.tx.clone();
        self.runtime.spawn(async move {
            let metas = vec![FileMeta {
                name: name.clone(),
                relative_path: name,
                size,
                mime: Some("text/plain".to_string()),
                kind: Some(KIND_TEXT.to_string()),
            }];
            let view = match state.create_outgoing(&peer_id, metas, None).await {
                Ok(view) => view,
                Err(err) => {
                    let _ = tx.send(UiEvent::SendFinished(Err(err.to_string())));
                    return;
                }
            };
            let id = view.id.clone();
            let _ = tx.send(UiEvent::SendStarted);
            let result = send_text_payload(Arc::clone(&state), id.clone(), bytes, lang).await;
            if let Err(err) = &result {
                state.outgoing_upload_failed(&id, &format!("{err:#}"));
            }
            let _ = tx.send(UiEvent::SendFinished(
                result.map_err(|err| format!("{err:#}")),
            ));
        });
    }

    fn submit_add_peer(&mut self) {
        let address = self.add_peer_addr.trim().to_string();
        if address.is_empty() || self.add_peer_pending {
            return;
        }
        self.add_peer_error = None;
        self.add_peer_pending = true;
        let state = Arc::clone(&self.state);
        let tx = self.tx.clone();
        self.runtime.spawn(async move {
            let result = state
                .add_manual_peer(&address)
                .await
                .map(|peer| peer.id)
                .map_err(|err| format!("{err:#}"));
            let _ = tx.send(UiEvent::PeerAdded(result));
        });
    }

    fn refresh_peer(&mut self, id: &str) {
        let state = Arc::clone(&self.state);
        let tx = self.tx.clone();
        let lang = self.lang;
        let id = id.to_string();
        self.runtime.spawn(async move {
            match state.refresh_peer(&id).await {
                Ok(peer) => {
                    let _ = tx.send(UiEvent::Notice(pick_owned(
                        lang,
                        format!("「{}」状态已刷新", peer.alias),
                        format!("{} status refreshed", peer.alias),
                    )));
                }
                Err(err) => {
                    let _ = tx.send(UiEvent::Error(pick_owned(
                        lang,
                        format!("刷新失败：{err:#}"),
                        format!("Refresh failed: {err:#}"),
                    )));
                }
            }
        });
    }

    fn remove_peer(&mut self, id: &str) {
        if self.state.remove_peer(id) {
            if self.selected_peer.as_deref() == Some(id) {
                self.selected_peer = None;
            }
            self.toast(
                pick(
                    self.lang,
                    "设备已移除，信任记录已清除",
                    "Device removed and trust cleared",
                ),
                false,
            );
            self.refresh();
        }
    }

    fn cancel_transfer(&mut self, id: &str) {
        let state = Arc::clone(&self.state);
        let tx = self.tx.clone();
        let lang = self.lang;
        let id = id.to_string();
        self.runtime.spawn(async move {
            match state.cancel_transfer(&id).await {
                Ok(_) => {
                    let _ = tx.send(UiEvent::Notice(
                        pick(lang, "传输已取消", "Transfer cancelled").to_string(),
                    ));
                }
                Err(err) => {
                    let _ = tx.send(UiEvent::Error(pick_owned(
                        lang,
                        format!("取消失败：{err:#}"),
                        format!("Could not cancel: {err:#}"),
                    )));
                }
            }
        });
    }

    fn open_folder(&mut self, id: &str) {
        match self.state.open_folder(id) {
            Ok(()) => {}
            Err(err) => self.toast(format!("{err:#}"), true),
        }
    }

    fn delete_history(&mut self, id: &str) {
        match self.state.remove_transfer(id) {
            Ok(()) => {
                self.toast(pick(self.lang, "记录已删除", "Record deleted"), false);
                self.refresh();
            }
            Err(err) => self.toast(
                pick_owned(
                    self.lang,
                    format!("删除失败：{err:#}"),
                    format!("Could not delete: {err:#}"),
                ),
                true,
            ),
        }
    }

    fn open_settings(&mut self) {
        self.settings_alias = self.snapshot.settings.alias.clone();
        self.settings_download_dir = self.snapshot.settings.download_dir.display().to_string();
        self.settings_auto_accept = self.snapshot.settings.auto_accept_trusted;
        self.settings_open_folder = self.snapshot.settings.open_folder_on_complete;
        self.settings_lang = self.lang;
        self.settings_error = None;
        self.show_settings = true;
    }

    fn save_settings(&mut self) {
        self.settings_error = None;
        let patch = SettingsPatch {
            alias: Some(self.settings_alias.clone()),
            download_dir: Some(self.settings_download_dir.clone()),
            auto_accept_trusted: Some(self.settings_auto_accept),
            open_folder_on_complete: Some(self.settings_open_folder),
            language: Some(self.settings_lang.code().to_string()),
        };
        match self.state.update_settings(patch) {
            Ok(_) => {
                self.show_settings = false;
                self.lang = self.settings_lang;
                self.toast(pick(self.lang, "设置已保存", "Settings saved"), false);
                self.refresh();
            }
            Err(err) => self.settings_error = Some(format!("{err:#}")),
        }
    }

    fn speed_for(&mut self, transfer: &TransferView) -> f64 {
        if !matches!(
            transfer.status,
            TransferStatus::Accepted | TransferStatus::Transferring
        ) {
            return 0.0;
        }
        let now = Instant::now();
        let sample = self
            .speed
            .entry(transfer.id.clone())
            .or_insert(SpeedSample {
                at: now,
                bytes: transfer.transferred,
                speed: 0.0,
            });
        let elapsed = now.duration_since(sample.at).as_secs_f64();
        if elapsed >= 0.5 {
            let instant = transfer.transferred.saturating_sub(sample.bytes) as f64 / elapsed;
            sample.speed = if sample.speed > 0.0 {
                sample.speed * 0.55 + instant * 0.45
            } else {
                instant
            };
            sample.bytes = transfer.transferred;
            sample.at = now;
        }
        sample.speed
    }

    fn detect_incoming(&mut self) {
        let pending: Vec<String> = self
            .snapshot
            .transfers
            .iter()
            .filter(|transfer| {
                transfer.direction == Direction::Incoming
                    && transfer.status == TransferStatus::Pending
            })
            .map(|transfer| transfer.id.clone())
            .collect();
        if let Some(current) = &self.incoming_id
            && !pending.contains(current)
        {
            self.incoming_id = None;
        }
        if self.incoming_id.is_none()
            && let Some(next) = pending
                .into_iter()
                .find(|id| !self.dismissed_incoming.contains(id))
        {
            self.trust_incoming = false;
            self.incoming_id = Some(next);
        }
    }
}

impl eframe::App for NativeApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        #[cfg(windows)]
        {
            // With the tray installed, closing the window hides it instead of
            // quitting: the HTTP server and discovery keep running in the
            // background. The tray's "Exit" sets the flag before posting
            // WM_CLOSE, so that close is allowed through.
            if self.tray.is_some()
                && !self.exit_requested.load(Ordering::SeqCst)
                && ui.ctx().input(|input| input.viewport().close_requested())
            {
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::CancelClose);
                crate::tray::hide_window(self.main_hwnd);
            }
        }
        let ctx = ui.ctx().clone();
        if !self.logged_metrics {
            self.logged_metrics = true;
            tracing::debug!(
                "native ui: ppp={}, available={:?}, monitor={:?}",
                ctx.pixels_per_point(),
                ui.available_size(),
                ctx.input(|i| i.viewport().monitor_size)
            );
        }
        self.drain_events();
        if self.last_refresh.elapsed() >= Duration::from_millis(180) {
            self.refresh();
        }
        self.detect_incoming();
        self.handle_dropped_files(&ctx);
        self.draw_top(ui);
        self.draw_side(ui);
        self.draw_main(ui);
        self.draw_incoming(&ctx);
        self.draw_add_peer(&ctx);
        self.draw_settings(&ctx);
        self.draw_toast(&ctx);
        ctx.request_repaint_after(Duration::from_millis(250));
    }
}

impl NativeApp {
    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        self.drag_active = ctx.input(|i| !i.raw.hovered_files.is_empty());
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|file| file.path().to_path_buf())
                .collect()
        });
        if !dropped.is_empty() {
            self.add_paths(dropped);
        }
    }

    fn draw_top(&mut self, ui: &mut egui::Ui) {
        egui::Panel::top("top")
            .frame(
                Frame::new()
                    .fill(BG)
                    .inner_margin(Margin::symmetric(20, 12))
                    .stroke(Stroke::new(1.0, LINE)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    draw_brand_mark(ui);
                    ui.vertical(|ui| {
                        ui.label(RichText::new("LanToss").size(22.0).strong());
                        ui.label(
                            RichText::new(pick(self.lang, "局域网快传", "LAN TRANSFER"))
                                .size(12.0)
                                .color(MUTED)
                                .extra_letter_spacing(1.0),
                        );
                    });
                    ui.add_space(20.0);

                    Frame::new()
                        .fill(CARD)
                        .stroke(Stroke::new(1.0, LINE))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(10, 6))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("●").size(12.0).color(ACCENT));
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new(&self.snapshot.device.device.alias)
                                            .size(14.0)
                                            .strong(),
                                    );
                                    ui.label(
                                        RichText::new(format!(
                                            "{}:{}",
                                            self.snapshot.device.local_ip,
                                            self.snapshot.device.device.port
                                        ))
                                        .size(12.0)
                                        .color(MUTED_2)
                                        .monospace(),
                                    );
                                    ui.label(
                                        RichText::new(pick(
                                            self.lang,
                                            "后量子 · TLS 1.3",
                                            "POST-QUANTUM · TLS 1.3",
                                        ))
                                        .size(9.5)
                                        .color(ACCENT)
                                        .extra_letter_spacing(0.6),
                                    );
                                });
                                ui.add_space(6.0);
                                ui.label(
                                    RichText::new(short_fp(
                                        &self.snapshot.device.device.fingerprint,
                                    ))
                                    .size(12.0)
                                    .color(MUTED_2)
                                    .monospace(),
                                )
                                .on_hover_text(pick(
                                    self.lang,
                                    "ML-DSA-65 后量子身份指纹",
                                    "ML-DSA-65 post-quantum identity fingerprint",
                                ));
                            });
                        });

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button(pick(self.lang, "设置", "Settings")).clicked() {
                            self.open_settings();
                        }
                        if ui
                            .button(pick(self.lang, "＋ 添加设备", "＋ Add device"))
                            .clicked()
                        {
                            self.add_peer_error = None;
                            self.show_add_peer = true;
                        }
                        if ui
                            .button(pick(self.lang, "复制指纹", "Copy fingerprint"))
                            .on_hover_text(display_fingerprint(
                                &self.snapshot.device.device.fingerprint,
                            ))
                            .clicked()
                        {
                            ui.ctx().copy_text(display_fingerprint(
                                &self.snapshot.device.device.fingerprint,
                            ));
                            self.toast(
                                pick(self.lang, "设备指纹已复制", "Device fingerprint copied"),
                                false,
                            );
                        }
                    });
                });
            });
    }

    fn draw_side(&mut self, ui: &mut egui::Ui) {
        egui::Panel::left("peers")
            .resizable(false)
            .exact_size(320.0)
            .frame(
                Frame::new()
                    .fill(SIDE_BG)
                    .inner_margin(Margin::symmetric(14, 14))
                    .stroke(Stroke::new(1.0, LINE)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(pick(self.lang, "附近设备", "Nearby devices"))
                            .size(18.0)
                            .strong(),
                    )
                    .on_hover_text(pick(
                        self.lang,
                        "同一局域网内自动发现；也可手动输入 IP。",
                        "Discovered automatically on your LAN; you can also enter an IP.",
                    ));
                    let online = self.snapshot.peers.iter().filter(|p| p.online).count();
                    ui.label(
                        RichText::new(pick_owned(
                            self.lang,
                            format!("{online} 在线"),
                            format!("{online} online"),
                        ))
                        .size(12.0)
                        .color(if online > 0 { ACCENT } else { MUTED_2 }),
                    );
                    ui.label(RichText::new("?").size(12.0).color(MUTED_2))
                        .on_hover_text(pick(
                            self.lang,
                            "右键设备可刷新、复制指纹或移除",
                            "Right-click a device to refresh, copy its fingerprint, or remove it",
                        ));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .button("＋")
                            .on_hover_text(pick(self.lang, "手动添加", "Add manually"))
                            .clicked()
                        {
                            self.add_peer_error = None;
                            self.show_add_peer = true;
                        }
                    });
                });
                ui.add_space(8.0);

                if self.snapshot.peers.is_empty() {
                    Frame::new()
                        .fill(CARD)
                        .stroke(Stroke::new(1.0, LINE))
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(Margin::same(14))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.vertical_centered(|ui| {
                                ui.label(RichText::new("◌").size(30.0).color(ACCENT));
                                ui.label(
                                    RichText::new(pick(
                                        self.lang,
                                        "正在搜索设备",
                                        "Searching for devices",
                                    ))
                                    .size(14.0)
                                    .strong(),
                                );
                                ui.label(
                                    RichText::new(pick(
                                        self.lang,
                                        "确保对方也打开了 LanToss",
                                        "Make sure LanToss is running there",
                                    ))
                                    .size(12.0)
                                    .color(MUTED_2),
                                );
                            });
                        });
                }

                let peers = self.snapshot.peers.clone();
                let mut select = None;
                let mut refresh = None;
                let mut remove = None;
                let mut menu_action = None;
                ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for peer in peers {
                            let selected = self.selected_peer.as_deref() == Some(peer.id.as_str());
                            let fill = if selected {
                                CARD_SELECTED
                            } else if peer.online {
                                CARD
                            } else {
                                Color32::from_rgb(18, 18, 20)
                            };
                            let stroke = if selected {
                                Stroke::new(1.0, ACCENT_DARK)
                            } else {
                                Stroke::new(1.0, LINE)
                            };
                            let response = Frame::new()
                                .fill(fill)
                                .stroke(stroke)
                                .corner_radius(CornerRadius::same(10))
                                .inner_margin(Margin::same(10))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(if peer.online { "●" } else { "○" })
                                                .size(12.0)
                                                .color(if peer.online { ACCENT } else { MUTED_2 }),
                                        );
                                        ui.vertical(|ui| {
                                            ui.label(
                                                RichText::new(&peer.alias).size(14.0).strong(),
                                            );
                                            ui.label(
                                                RichText::new(&peer.address)
                                                    .size(12.0)
                                                    .color(MUTED_2)
                                                    .monospace(),
                                            );
                                        });
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                if peer.trusted {
                                                    ui.label(
                                                        RichText::new(pick(
                                                            self.lang,
                                                            "已信任",
                                                            "Trusted",
                                                        ))
                                                        .size(12.0)
                                                        .color(WARM),
                                                    );
                                                }
                                                if peer.manual {
                                                    ui.label(
                                                        RichText::new(pick(
                                                            self.lang, "手动", "Manual",
                                                        ))
                                                        .size(12.0)
                                                        .color(MUTED_2),
                                                    );
                                                }
                                            },
                                        );
                                    });
                                })
                                .response;
                            let interaction = ui.interact(
                                response.rect,
                                ui.make_persistent_id(("peer", &peer.id)),
                                Sense::click(),
                            );
                            if interaction.clicked() {
                                select = Some(peer.id.clone());
                            }
                            if interaction.double_clicked() {
                                select = Some(peer.id.clone());
                            }
                            interaction.context_menu(|ui| {
                                if ui
                                    .button(pick(self.lang, "刷新状态", "Refresh status"))
                                    .clicked()
                                {
                                    refresh = Some(peer.id.clone());
                                    ui.close();
                                }
                                if ui
                                    .button(pick(self.lang, "复制指纹", "Copy fingerprint"))
                                    .clicked()
                                {
                                    ui.ctx().copy_text(display_fingerprint(&peer.fingerprint));
                                    menu_action = Some((
                                        pick(
                                            self.lang,
                                            "设备指纹已复制",
                                            "Device fingerprint copied",
                                        )
                                        .to_string(),
                                        false,
                                    ));
                                    ui.close();
                                }
                                ui.separator();
                                if ui
                                    .button(pick(
                                        self.lang,
                                        "移除设备并清除信任",
                                        "Remove device and trust",
                                    ))
                                    .clicked()
                                {
                                    remove = Some(peer.id.clone());
                                    ui.close();
                                }
                            });
                            ui.add_space(6.0);
                        }
                    });

                if let Some(id) = select {
                    self.select_peer(id);
                }
                if let Some(id) = refresh {
                    self.refresh_peer(&id);
                }
                if let Some(id) = remove {
                    self.remove_peer(&id);
                }
                if let Some((text, error)) = menu_action {
                    self.toast(text, error);
                }

                ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(pick_owned(
                            self.lang,
                            format!("配置：{}", self.state.paths.root.display()),
                            format!("Config: {}", self.state.paths.root.display()),
                        ))
                        .size(12.0)
                        .color(MUTED_2),
                    );
                });
            });
    }

    fn draw_main(&mut self, ui: &mut egui::Ui) {
        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(BG)
                    .inner_margin(Margin::symmetric(20, 16)),
            )
            .show(ui, |ui| {
                ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        self.draw_send_card(ui);
                        ui.add_space(18.0);
                        self.draw_active(ui);
                        ui.add_space(18.0);
                        self.draw_history(ui);
                        ui.add_space(10.0);
                    });
            });
    }

    fn draw_send_card(&mut self, ui: &mut egui::Ui) {
        Frame::new()
            .fill(Color32::from_rgb(18, 18, 20))
            .stroke(Stroke::new(1.0, LINE))
            .corner_radius(CornerRadius::same(16))
            .inner_margin(Margin::same(18))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new("SEND").size(12.0).color(ACCENT).strong());
                        ui.label(
                            RichText::new(if self.send_mode == SendMode::Text {
                                pick(self.lang, "发送文本", "Send text")
                            } else {
                                pick(self.lang, "发送文件", "Send files")
                            })
                            .size(24.0)
                            .strong(),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let target = self
                            .selected_peer
                            .as_ref()
                            .and_then(|id| self.snapshot.peers.iter().find(|peer| &peer.id == id));
                        let lang = self.lang;
                        let text = target
                            .map(|peer| {
                                pick_owned(
                                    lang,
                                    format!("发送到 {}", peer.alias),
                                    format!("Send to {}", peer.alias),
                                )
                            })
                            .unwrap_or_else(|| {
                                pick(lang, "未选择设备", "No device selected").to_string()
                            });
                        let color = if target.is_some() { ACCENT } else { MUTED_2 };
                        Frame::new()
                            .fill(ACCENT_SOFT)
                            .stroke(Stroke::new(1.0, ACCENT_DARK))
                            .corner_radius(CornerRadius::same(20))
                            .inner_margin(Margin::symmetric(10, 4))
                            .show(ui, |ui| {
                                ui.label(RichText::new(text).size(12.0).color(color));
                            });
                    });
                });
                ui.add_space(12.0);

                // 文件 / 文本 segmented control
                Frame::new()
                    .fill(Color32::from_rgb(13, 13, 15))
                    .stroke(Stroke::new(1.0, LINE))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::same(3))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            for (mode, zh, en) in [
                                (SendMode::Files, "文件", "Files"),
                                (SendMode::Text, "文本", "Text"),
                            ] {
                                let active = self.send_mode == mode;
                                let (fill, color) = if active {
                                    (ACCENT_SOFT, ACCENT)
                                } else {
                                    (Color32::TRANSPARENT, MUTED)
                                };
                                let button = egui::Button::new(
                                    RichText::new(pick(self.lang, zh, en))
                                        .size(13.0)
                                        .color(color),
                                )
                                .fill(fill)
                                .corner_radius(CornerRadius::same(7))
                                .min_size(Vec2::new(88.0, 32.0));
                                if ui.add(button).clicked() {
                                    self.send_mode = mode;
                                }
                            }
                        });
                    });
                ui.add_space(10.0);

                if self.send_mode == SendMode::Files {
                    let mut pick_files = false;
                    let mut pick_folder = false;
                    let drag = self.drag_active;
                    let elevated = self.elevated;
                    Frame::new()
                        .fill(if drag {
                            ACCENT_SOFT
                        } else {
                            Color32::from_rgb(10, 10, 12)
                        })
                        .stroke(Stroke::new(1.0, if drag { ACCENT } else { LINE }))
                        .corner_radius(CornerRadius::same(14))
                        .inner_margin(Margin::same(18))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.vertical_centered(|ui| {
                                if elevated {
                                    // Running as administrator: Windows (UIPI)
                                    // refuses drops from Explorer, so don't ask
                                    // the user to try something that cannot work.
                                    ui.label(
                                        RichText::new(pick(
                                            self.lang,
                                            "拖放暂不可用",
                                            "Drag & drop unavailable",
                                        ))
                                        .size(16.0)
                                        .strong()
                                        .color(WARM),
                                    );
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(pick(
                                                self.lang,
                                                "以管理员身份运行时，Windows 会阻止从资源管理器拖入文件。请使用下方按钮选择，或以普通身份重新启动 LanToss。",
                                                "Windows blocks file drops from Explorer while LanToss runs as administrator. Use the buttons below, or restart LanToss without elevation.",
                                            ))
                                            .size(12.0)
                                            .color(MUTED_2),
                                        )
                                        .wrap(),
                                    );
                                } else {
                                    ui.label(RichText::new("↓").size(28.0).color(ACCENT));
                                    ui.label(
                                        RichText::new(pick(
                                            self.lang,
                                            "拖入文件或文件夹",
                                            "Drop files or folders",
                                        ))
                                        .size(16.0)
                                        .strong(),
                                    );
                                    ui.label(
                                        RichText::new(pick(
                                            self.lang,
                                            "支持整个目录，目录结构会原样保留",
                                            "Whole folders are supported; their structure is preserved",
                                        ))
                                        .size(12.0)
                                        .color(MUTED_2),
                                    );
                                }
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    if ui
                                        .button(pick(self.lang, "选择文件", "Choose files"))
                                        .clicked()
                                    {
                                        pick_files = true;
                                    }
                                    if ui
                                        .button(pick(self.lang, "选择文件夹", "Choose folder"))
                                        .clicked()
                                    {
                                        pick_folder = true;
                                    }
                                });
                            });
                        });

                    if pick_files {
                        self.pick_files();
                    }
                    if pick_folder {
                        self.pick_folder();
                    }

                    if !self.files.is_empty() {
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            let total: u64 = self.files.iter().map(|file| file.size).sum();
                            ui.label(
                                RichText::new(pick_owned(
                                    self.lang,
                                    format!(
                                        "已选择 {} 个文件 · {}",
                                        self.files.len(),
                                        human_bytes(total)
                                    ),
                                    format!(
                                        "{} files selected · {}",
                                        self.files.len(),
                                        human_bytes(total)
                                    ),
                                ))
                                .size(12.0)
                                .color(MUTED),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.button(pick(self.lang, "清空", "Clear")).clicked() {
                                    self.files.clear();
                                }
                            });
                        });
                        let mut remove = None;
                        ScrollArea::vertical()
                            .max_height(180.0)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                for (index, file) in self.files.iter().enumerate() {
                                    Frame::new()
                                        .fill(CARD)
                                        .stroke(Stroke::new(1.0, LINE))
                                        .corner_radius(CornerRadius::same(8))
                                        .inner_margin(Margin::symmetric(9, 5))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new(file_extension(&file.name))
                                                        .size(12.0)
                                                        .color(STEEL)
                                                        .monospace()
                                                        .strong(),
                                                );
                                                ui.vertical(|ui| {
                                                    ui.label(RichText::new(&file.name).size(12.0));
                                                    if file.relative_path != file.name {
                                                        ui.label(
                                                            RichText::new(&file.relative_path)
                                                                .size(12.0)
                                                                .color(MUTED_2),
                                                        );
                                                    }
                                                });
                                                ui.with_layout(
                                                    Layout::right_to_left(Align::Center),
                                                    |ui| {
                                                        if ui.button("×").clicked() {
                                                            remove = Some(index);
                                                        }
                                                        ui.label(
                                                            RichText::new(human_bytes(file.size))
                                                                .size(12.0)
                                                                .color(MUTED)
                                                                .monospace(),
                                                        );
                                                    },
                                                );
                                            });
                                        });
                                    ui.add_space(3.0);
                                }
                            });
                        if let Some(index) = remove {
                            self.files.remove(index);
                        }
                    }

                    ui.add_space(10.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut self.message)
                            .hint_text(pick(
                                self.lang,
                                "附一句话（可选）",
                                "Add a message (optional)",
                            ))
                            .desired_width(f32::INFINITY),
                    );
                } else {
                    // The frame stroke is decided before the edit runs; the
                    // counter below is computed after it so it never lags a key.
                    let over_before = self.text_body.len() as u64 > MAX_TEXT_BYTES;
                    Frame::new()
                        .fill(Color32::from_rgb(10, 10, 12))
                        .stroke(Stroke::new(1.0, if over_before { DANGER } else { LINE }))
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(Margin::same(9))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.add(
                                egui::TextEdit::multiline(&mut self.text_body)
                                    .hint_text(pick(
                                        self.lang,
                                        "粘贴或输入要发送的文本…",
                                        "Paste or type the text to send…",
                                    ))
                                    .desired_rows(6)
                                    .desired_width(f32::INFINITY),
                            );
                        });
                    let bytes = self.text_body.len() as u64;
                    let over = bytes > MAX_TEXT_BYTES;
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(pick_owned(
                                self.lang,
                                format!(
                                    "{} 字 · {}",
                                    self.text_body.chars().count(),
                                    human_bytes(bytes)
                                ),
                                format!(
                                    "{} chars · {}",
                                    self.text_body.chars().count(),
                                    human_bytes(bytes)
                                ),
                            ))
                            .size(12.0)
                            .color(if over {
                                DANGER
                            } else {
                                MUTED_2
                            }),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new(pick_owned(
                                    self.lang,
                                    format!("上限 {}", human_bytes(MAX_TEXT_BYTES)),
                                    format!("Limit {}", human_bytes(MAX_TEXT_BYTES)),
                                ))
                                .size(12.0)
                                .color(if over {
                                    DANGER
                                } else {
                                    MUTED_2
                                }),
                            );
                        });
                    });
                }

                ui.add_space(10.0);
                let target_info = self
                    .selected_peer
                    .as_ref()
                    .and_then(|id| self.snapshot.peers.iter().find(|peer| &peer.id == id))
                    .map(|peer| (peer.alias.clone(), peer.address.clone()));
                let has_target = target_info.is_some();
                ui.horizontal(|ui| {
                    if let Some((alias, address)) = &target_info {
                        ui.label(RichText::new("●").size(12.0).color(ACCENT));
                        ui.label(RichText::new(alias).size(12.0));
                        ui.label(RichText::new(address).size(12.0).color(MUTED_2).monospace());
                    } else {
                        ui.label(
                            RichText::new(pick(
                                self.lang,
                                "点击左侧设备以选择接收方",
                                "Select a device on the left as the receiver",
                            ))
                            .size(12.0)
                            .color(MUTED_2),
                        );
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let text_ready = !self.text_body.trim().is_empty()
                            && self.text_body.len() as u64 <= MAX_TEXT_BYTES;
                        let can_send = match self.send_mode {
                            SendMode::Files => !self.files.is_empty(),
                            SendMode::Text => text_ready,
                        };
                        let enabled = !self.busy_send && can_send && has_target;
                        let label = if self.busy_send {
                            pick(self.lang, "发送中…", "Sending…")
                        } else if self.send_mode == SendMode::Text {
                            pick(self.lang, "发送文本  →", "Send text  →")
                        } else {
                            pick(self.lang, "发送  →", "Send  →")
                        };
                        if ui
                            .add_enabled(
                                enabled,
                                egui::Button::new(
                                    RichText::new(label).size(14.0).strong().color(if enabled {
                                        Color32::WHITE
                                    } else {
                                        MUTED
                                    }),
                                )
                                .fill(if enabled { ACCENT } else { CARD })
                                .corner_radius(CornerRadius::same(8))
                                .min_size(Vec2::new(126.0, 38.0)),
                            )
                            .clicked()
                        {
                            self.start_send();
                        }
                        if self.busy_send {
                            ui.spinner();
                        }
                    });
                });
            });
    }

    fn draw_active(&mut self, ui: &mut egui::Ui) {
        section_header(ui, "TRANSFERS", pick(self.lang, "传输任务", "Transfers"));
        let active: Vec<TransferView> = self
            .snapshot
            .transfers
            .iter()
            .filter(|transfer| transfer.status.is_active())
            .cloned()
            .collect();
        if active.is_empty() {
            ui.label(
                RichText::new(pick(
                    self.lang,
                    "暂无进行中的传输",
                    "No transfers in progress",
                ))
                .size(12.0)
                .color(MUTED_2),
            );
            return;
        }
        let mut actions = Vec::new();
        for transfer in active {
            let incoming = transfer.direction == Direction::Incoming;
            let speed = self.speed_for(&transfer);
            let fill = if transfer.status == TransferStatus::Pending {
                Color32::from_rgb(31, 31, 35)
            } else {
                CARD
            };
            Frame::new()
                .fill(fill)
                .stroke(Stroke::new(
                    1.0,
                    if transfer.status == TransferStatus::Failed {
                        DANGER
                    } else {
                        LINE
                    },
                ))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::same(12))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(if incoming { "↓" } else { "↑" })
                                .size(22.0)
                                .color(if incoming { WARM } else { ACCENT }),
                        );
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new(format!(
                                    "{} {}",
                                    if incoming {
                                        pick(self.lang, "来自", "From")
                                    } else {
                                        pick(self.lang, "发送给", "To")
                                    },
                                    transfer.peer_alias
                                ))
                                .size(13.0)
                                .strong(),
                            );
                            ui.label(
                                RichText::new(pick_owned(
                                    self.lang,
                                    format!(
                                        "{} 个文件 · {} · {}",
                                        transfer.files.len(),
                                        human_bytes(transfer.total_size),
                                        transfer.peer_address
                                    ),
                                    format!(
                                        "{} files · {} · {}",
                                        transfer.files.len(),
                                        human_bytes(transfer.total_size),
                                        transfer.peer_address
                                    ),
                                ))
                                .size(12.0)
                                .color(MUTED_2),
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new(status_label(self.lang, transfer.status))
                                    .size(12.0)
                                    .color(status_color(transfer.status)),
                            );
                        });
                    });

                    let fraction = transfer.progress() as f32;
                    ui.add(
                        egui::ProgressBar::new(fraction)
                            .fill(if incoming { WARM } else { ACCENT })
                            .corner_radius(CornerRadius::same(4))
                            .desired_width(ui.available_width())
                            .text(
                                RichText::new(format!(
                                    "{:.0}%  {} / {}",
                                    fraction * 100.0,
                                    human_bytes(transfer.transferred),
                                    human_bytes(transfer.total_size)
                                ))
                                .size(12.0)
                                .color(TEXT),
                            ),
                    );
                    ui.horizontal(|ui| {
                        if speed > 0.0 {
                            ui.label(
                                RichText::new(pick_owned(
                                    self.lang,
                                    format!(
                                        "{}  剩余 {}",
                                        human_speed(speed),
                                        format_duration(
                                            self.lang,
                                            (transfer
                                                .total_size
                                                .saturating_sub(transfer.transferred)
                                                as f64)
                                                / speed
                                        )
                                    ),
                                    format!(
                                        "{}  {} left",
                                        human_speed(speed),
                                        format_duration(
                                            self.lang,
                                            (transfer
                                                .total_size
                                                .saturating_sub(transfer.transferred)
                                                as f64)
                                                / speed
                                        )
                                    ),
                                ))
                                .size(12.0)
                                .color(MUTED_2),
                            );
                        }
                        if let Some(err) = &transfer.error {
                            ui.label(RichText::new(err).size(12.0).color(DANGER));
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if transfer.status.is_active()
                                && transfer.direction == Direction::Outgoing
                            {
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(pick(self.lang, "取消", "Cancel"))
                                                .size(12.0)
                                                .color(DANGER),
                                        )
                                        .fill(Color32::TRANSPARENT)
                                        .stroke(Stroke::new(1.0, DANGER)),
                                    )
                                    .clicked()
                                {
                                    actions.push(TransferAction::Cancel(transfer.id.clone()));
                                }
                            } else if transfer.status == TransferStatus::Pending {
                                if ui.button(pick(self.lang, "拒绝", "Decline")).clicked() {
                                    actions.push(TransferAction::Decline(transfer.id.clone()));
                                }
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(pick(self.lang, "接收", "Receive"))
                                                .size(12.0)
                                                .strong()
                                                .color(Color32::WHITE),
                                        )
                                        .fill(ACCENT)
                                        .corner_radius(CornerRadius::same(6)),
                                    )
                                    .clicked()
                                {
                                    actions.push(TransferAction::Review(transfer.id.clone()));
                                }
                            } else if transfer.status == TransferStatus::Completed
                                && transfer.direction == Direction::Incoming
                                && transfer.save_dir.is_some()
                                && ui
                                    .button(pick(self.lang, "打开文件夹", "Open folder"))
                                    .clicked()
                            {
                                actions.push(TransferAction::Open(transfer.id.clone()));
                            }
                        });
                    });
                });
            ui.add_space(7.0);
        }
        for action in actions {
            match action {
                TransferAction::Review(id) => {
                    self.dismissed_incoming.remove(&id);
                    self.incoming_id = Some(id);
                }
                TransferAction::Decline(id) => {
                    if let Err(err) = self.state.incoming_decline(&id) {
                        self.toast(
                            pick_owned(
                                self.lang,
                                format!("拒绝失败：{err:#}"),
                                format!("Could not decline: {err:#}"),
                            ),
                            true,
                        );
                    } else {
                        self.toast(
                            pick(self.lang, "已拒绝本次传输", "Transfer declined"),
                            false,
                        );
                        self.dismissed_incoming.insert(id);
                        self.refresh();
                    }
                }
                TransferAction::Cancel(id) => self.cancel_transfer(&id),
                TransferAction::Open(id) => self.open_folder(&id),
            }
        }
    }

    fn draw_history(&mut self, ui: &mut egui::Ui) {
        section_header(ui, "RECENT", pick(self.lang, "最近记录", "Recent"));
        let history: Vec<TransferView> = self
            .snapshot
            .transfers
            .iter()
            .filter(|transfer| !transfer.status.is_active())
            .take(12)
            .cloned()
            .collect();
        if history.is_empty() {
            ui.label(
                RichText::new(pick(self.lang, "还没有传输记录", "No transfer history yet"))
                    .size(12.0)
                    .color(MUTED_2),
            );
            return;
        }
        let mut open = None;
        let mut delete = None;
        for transfer in history {
            Frame::new()
                .fill(Color32::from_rgb(16, 16, 18))
                .stroke(Stroke::new(1.0, LINE))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(if transfer.direction == Direction::Incoming {
                                "↓"
                            } else {
                                "↑"
                            })
                            .size(15.0)
                            .color(MUTED_2),
                        );
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new(pick_owned(
                                    self.lang,
                                    format!(
                                        "{} · {} 个文件",
                                        transfer.peer_alias,
                                        transfer.files.len()
                                    ),
                                    format!(
                                        "{} · {} files",
                                        transfer.peer_alias,
                                        transfer.files.len()
                                    ),
                                ))
                                .size(12.0),
                            );
                            ui.label(
                                RichText::new(format!(
                                    "{} · {}",
                                    format_time(transfer.updated_at),
                                    status_label(self.lang, transfer.status)
                                ))
                                .size(12.0)
                                .color(
                                    if transfer.status == TransferStatus::Completed {
                                        ACCENT
                                    } else {
                                        MUTED_2
                                    },
                                ),
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if transfer.direction == Direction::Incoming
                                && transfer.status == TransferStatus::Completed
                                && transfer.save_dir.is_some()
                                && ui.button(pick(self.lang, "打开", "Open")).clicked()
                            {
                                open = Some(transfer.id.clone());
                            }
                            if ui.button("×").clicked() {
                                delete = Some(transfer.id.clone());
                            }
                            ui.label(
                                RichText::new(human_bytes(transfer.total_size))
                                    .size(12.0)
                                    .color(MUTED)
                                    .monospace(),
                            );
                        });
                    });
                });
            ui.add_space(3.0);
        }
        if let Some(id) = open {
            self.open_folder(&id);
        }
        if let Some(id) = delete {
            self.delete_history(&id);
        }
    }

    fn draw_incoming(&mut self, ctx: &egui::Context) {
        let Some(id) = self.incoming_id.clone() else {
            return;
        };
        let Some(transfer) = self
            .snapshot
            .transfers
            .iter()
            .find(|transfer| transfer.id == id)
            .cloned()
        else {
            self.incoming_id = None;
            return;
        };
        if transfer.status != TransferStatus::Pending {
            self.incoming_id = None;
            return;
        }

        let mut accept = false;
        let mut decline = false;
        let response = egui::Modal::new(Id::unique("incoming"))
            .backdrop_color(Color32::from_black_alpha(180))
            .frame(
                Frame::new()
                    .fill(MODAL_BG)
                    .stroke(Stroke::new(1.0, Color32::from_rgb(58, 58, 64)))
                    .corner_radius(CornerRadius::same(18))
                    .inner_margin(Margin::same(20)),
            )
            .show(ctx, |ui| {
                ui.set_width(500.0);
                ui.label(RichText::new("INCOMING").size(12.0).color(ACCENT).strong());
                ui.label(
                    RichText::new(pick_owned(
                        self.lang,
                        format!("「{}」想发送文件", transfer.peer_alias),
                        format!("{} wants to send files", transfer.peer_alias),
                    ))
                    .size(23.0)
                    .strong(),
                );
                ui.label(
                    RichText::new(pick_owned(
                        self.lang,
                        format!(
                            "{} 个文件 · {}",
                            transfer.files.len(),
                            human_bytes(transfer.total_size)
                        ),
                        format!(
                            "{} files · {}",
                            transfer.files.len(),
                            human_bytes(transfer.total_size)
                        ),
                    ))
                    .size(12.0)
                    .color(MUTED),
                );
                if let Some(message) = &transfer.message {
                    ui.add_space(6.0);
                    Frame::new()
                        .fill(CARD)
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::same(8))
                        .show(ui, |ui| {
                            ui.label(RichText::new(message).size(12.0));
                        });
                }
                ui.add_space(8.0);
                Frame::new()
                    .fill(Color32::from_rgb(13, 13, 15))
                    .stroke(Stroke::new(1.0, LINE))
                    .corner_radius(CornerRadius::same(9))
                    .inner_margin(Margin::same(7))
                    .show(ui, |ui| {
                        ScrollArea::vertical()
                            .max_height(180.0)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                for file in transfer.files.iter().take(40) {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(file_extension(&file.name))
                                                .size(12.0)
                                                .color(STEEL)
                                                .monospace(),
                                        );
                                        ui.label(RichText::new(&file.relative_path).size(12.0));
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                ui.label(
                                                    RichText::new(human_bytes(file.size))
                                                        .size(12.0)
                                                        .color(MUTED_2)
                                                        .monospace(),
                                                );
                                            },
                                        );
                                    });
                                }
                                if transfer.files.len() > 40 {
                                    ui.label(
                                        RichText::new(pick_owned(
                                            self.lang,
                                            format!("另有 {} 个文件…", transfer.files.len() - 40),
                                            format!("{} more files…", transfer.files.len() - 40),
                                        ))
                                        .size(12.0)
                                        .color(MUTED_2),
                                    );
                                }
                            });
                    });
                ui.add_space(8.0);
                ui.checkbox(
                    &mut self.trust_incoming,
                    pick(
                        self.lang,
                        "信任此设备，之后自动接收",
                        "Trust this device and auto-accept from now on",
                    ),
                );
                ui.label(
                    RichText::new(display_fingerprint(&transfer.peer_fingerprint))
                        .size(12.0)
                        .color(MUTED_2)
                        .monospace(),
                );
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(pick(self.lang, "拒绝", "Decline"))
                                .fill(Color32::TRANSPARENT)
                                .stroke(Stroke::new(1.0, MUTED_2))
                                .min_size(Vec2::new(96.0, 38.0)),
                        )
                        .clicked()
                    {
                        decline = true;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(pick(
                                        self.lang,
                                        "接收文件  →",
                                        "Receive files  →",
                                    ))
                                    .strong()
                                    .color(Color32::WHITE),
                                )
                                .fill(ACCENT)
                                .corner_radius(CornerRadius::same(8))
                                .min_size(Vec2::new(148.0, 38.0)),
                            )
                            .clicked()
                        {
                            accept = true;
                        }
                    });
                });
            });

        if accept {
            match self.state.incoming_accept(&id, self.trust_incoming) {
                Ok(_) => {
                    self.dismissed_incoming.insert(id.clone());
                    self.incoming_id = None;
                    self.toast(
                        if self.trust_incoming {
                            pick(
                                self.lang,
                                "已接受；该设备已信任，之后将自动接收",
                                "Accepted; this device is now trusted and will be auto-accepted",
                            )
                        } else {
                            pick(
                                self.lang,
                                "已接受，正在接收文件",
                                "Accepted — receiving files",
                            )
                        },
                        false,
                    );
                    self.refresh();
                }
                Err(err) => self.toast(
                    pick_owned(
                        self.lang,
                        format!("接收失败：{err:#}"),
                        format!("Could not receive: {err:#}"),
                    ),
                    true,
                ),
            }
        } else if decline {
            match self.state.incoming_decline(&id) {
                Ok(_) => {
                    self.dismissed_incoming.insert(id.clone());
                    self.incoming_id = None;
                    self.toast(
                        pick(self.lang, "已拒绝本次传输", "Transfer declined"),
                        false,
                    );
                    self.refresh();
                }
                Err(err) => self.toast(
                    pick_owned(
                        self.lang,
                        format!("拒绝失败：{err:#}"),
                        format!("Could not decline: {err:#}"),
                    ),
                    true,
                ),
            }
        } else if response.should_close() {
            self.dismissed_incoming.insert(id.clone());
            self.incoming_id = None;
        }
    }

    fn draw_add_peer(&mut self, ctx: &egui::Context) {
        if !self.show_add_peer {
            return;
        }
        let mut close = false;
        let mut submit = false;
        let response = egui::Modal::new(Id::unique("add_peer"))
            .backdrop_color(Color32::from_black_alpha(170))
            .frame(
                Frame::new()
                    .fill(MODAL_BG)
                    .stroke(Stroke::new(1.0, Color32::from_rgb(58, 58, 64)))
                    .corner_radius(CornerRadius::same(16))
                    .inner_margin(Margin::same(20)),
            )
            .show(ctx, |ui| {
                ui.set_width(420.0);
                ui.label(RichText::new("MANUAL").size(12.0).color(ACCENT).strong());
                ui.label(
                    RichText::new(pick(self.lang, "手动添加设备", "Add device manually"))
                        .size(22.0)
                        .strong(),
                );
                ui.label(
                    RichText::new(pick(
                        self.lang,
                        "输入对方界面顶部显示的地址；自动发现被防火墙拦截时使用。",
                        "Enter the address shown at the top of the other device's UI; use this when discovery is blocked by a firewall.",
                    ))
                    .size(12.0)
                    .color(MUTED),
                );
                ui.add_space(10.0);
                let edit = ui.add(
                    egui::TextEdit::singleline(&mut self.add_peer_addr)
                        .hint_text(pick(
                            self.lang,
                            "192.168.1.23 或 192.168.1.23:53317",
                            "192.168.1.23 or 192.168.1.23:53317",
                        ))
                        .desired_width(f32::INFINITY),
                );
                if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    submit = true;
                }
                if let Some(err) = &self.add_peer_error {
                    ui.label(RichText::new(err).size(12.0).color(DANGER));
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.button(pick(self.lang, "取消", "Cancel")).clicked() {
                        close = true;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add_enabled(
                                !self.add_peer_pending,
                                egui::Button::new(if self.add_peer_pending {
                                    pick(self.lang, "正在连接…", "Connecting…")
                                } else {
                                    pick(self.lang, "连接并添加", "Connect and add")
                                })
                                .fill(ACCENT)
                                .corner_radius(CornerRadius::same(8)),
                            )
                            .clicked()
                        {
                            submit = true;
                        }
                    });
                });
            });
        if submit {
            self.submit_add_peer();
        }
        if close || (response.should_close() && !self.add_peer_pending) {
            self.show_add_peer = false;
        }
    }

    fn draw_settings(&mut self, ctx: &egui::Context) {
        if !self.show_settings {
            return;
        }
        let mut close = false;
        let mut save = false;
        let mut browse = false;
        let mut copy = None;
        let response = egui::Modal::new(Id::unique("settings"))
            .backdrop_color(Color32::from_black_alpha(170))
            .frame(
                Frame::new()
                    .fill(MODAL_BG)
                    .stroke(Stroke::new(1.0, Color32::from_rgb(58, 58, 64)))
                    .corner_radius(CornerRadius::same(16))
                    .inner_margin(Margin::same(20)),
            )
            .show(ctx, |ui| {
                ui.set_width(500.0);
                ui.label(
                    RichText::new("PREFERENCES")
                        .size(12.0)
                        .color(ACCENT)
                        .strong(),
                );
                ui.label(
                    RichText::new(pick(self.lang, "设置", "Settings"))
                        .size(22.0)
                        .strong(),
                );
                ui.add_space(8.0);
                ui.label(
                    RichText::new(pick(self.lang, "本机名称", "Device name"))
                        .size(12.0)
                        .color(MUTED),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut self.settings_alias)
                        .desired_width(f32::INFINITY),
                );
                ui.label(
                    RichText::new(pick(self.lang, "接收文件保存到", "Save received files to"))
                        .size(12.0)
                        .color(MUTED),
                );
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.settings_download_dir)
                            .desired_width(ui.available_width() - 74.0),
                    );
                    if ui.button(pick(self.lang, "浏览…", "Browse…")).clicked() {
                        browse = true;
                    }
                });
                ui.add_space(4.0);
                ui.checkbox(
                    &mut self.settings_auto_accept,
                    pick(
                        self.lang,
                        "自动接收受信任设备",
                        "Auto-accept trusted devices",
                    ),
                )
                .on_hover_text(pick(
                    self.lang,
                    "仅对已固定指纹生效",
                    "Pinned fingerprints only",
                ));
                ui.checkbox(
                    &mut self.settings_open_folder,
                    pick(
                        self.lang,
                        "接收完成后自动打开文件夹",
                        "Open the folder when a transfer completes",
                    ),
                )
                .on_hover_text(pick(
                    self.lang,
                    "仅在接收端生效",
                    "Receiver side only",
                ));
                ui.add_space(6.0);
                ui.label(
                    RichText::new(pick(self.lang, "界面语言", "Language"))
                        .size(12.0)
                        .color(MUTED),
                );
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.settings_lang, Lang::Zh, "中文");
                    ui.selectable_value(&mut self.settings_lang, Lang::En, "English");
                });
                if let Some(err) = &self.settings_error {
                    ui.label(RichText::new(err).size(12.0).color(DANGER));
                }
                ui.add_space(10.0);
                Frame::new()
                    .fill(Color32::from_rgb(13, 13, 15))
                    .stroke(Stroke::new(1.0, LINE))
                    .corner_radius(CornerRadius::same(9))
                    .inner_margin(Margin::same(9))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(pick(
                                self.lang,
                                "后量子加密已启用",
                                "Post-quantum encryption enabled",
                            ))
                            .size(12.0)
                            .color(ACCENT)
                            .strong(),
                        )
                        .on_hover_text(pick(
                            self.lang,
                            "密钥交换使用 ML-KEM-768 + X25519，设备身份使用 ML-DSA-65。",
                            "Key exchange uses ML-KEM-768 + X25519; device identity uses ML-DSA-65.",
                        ));
                        ui.label(
                            RichText::new("TLS 1.3 · X25519MLKEM768 · ML-DSA-65")
                                .size(11.0)
                                .color(MUTED_2)
                                .monospace(),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(pick_owned(
                                self.lang,
                                format!(
                                    "身份指纹  {}",
                                    display_fingerprint(&self.snapshot.device.device.fingerprint)
                                ),
                                format!(
                                    "Fingerprint  {}",
                                    display_fingerprint(&self.snapshot.device.device.fingerprint)
                                ),
                            ))
                            .size(12.0)
                            .color(MUTED_2)
                            .monospace(),
                        )
                        .on_hover_text(pick(
                            self.lang,
                            "双方首次连接会固定此指纹；指纹变化时将拒绝连接。",
                            "The fingerprint is pinned on first contact; a changed fingerprint is rejected.",
                        ));
                        ui.label(
                            RichText::new(pick_owned(
                                self.lang,
                                format!("设备 ID  {}", self.snapshot.device.device.id),
                                format!("Device ID  {}", self.snapshot.device.device.id),
                            ))
                            .size(12.0)
                            .color(MUTED_2)
                            .monospace(),
                        );
                        ui.label(
                            RichText::new(pick_owned(
                                self.lang,
                                format!("配置目录  {}", self.state.paths.root.display()),
                                format!("Config dir  {}", self.state.paths.root.display()),
                            ))
                            .size(12.0)
                            .color(MUTED_2),
                        );
                    });
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.button(pick(self.lang, "取消", "Cancel")).clicked() {
                        close = true;
                    }
                    if ui
                        .button(pick(self.lang, "复制指纹", "Copy fingerprint"))
                        .clicked()
                    {
                        copy = Some(display_fingerprint(
                            &self.snapshot.device.device.fingerprint,
                        ));
                    }
                    if ui
                        .button(pick(self.lang, "打开网页界面", "Open web UI"))
                        .clicked()
                    {
                        let _ = webbrowser::open(&self.snapshot.device.ui_url);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(pick(self.lang, "保存设置", "Save settings"))
                                        .color(Color32::WHITE),
                                )
                                .fill(ACCENT)
                                .corner_radius(CornerRadius::same(8)),
                            )
                            .clicked()
                        {
                            save = true;
                        }
                    });
                });
            });
        if browse
            && let Some(path) = rfd::FileDialog::new()
                .set_directory(&self.settings_download_dir)
                .pick_folder()
        {
            self.settings_download_dir = path.display().to_string();
        }
        if let Some(text) = copy {
            ctx.copy_text(text);
            self.toast(
                pick(self.lang, "设备指纹已复制", "Device fingerprint copied"),
                false,
            );
        }
        if save {
            self.save_settings();
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(
                pick(self.lang, "LanToss · 局域网快传", "LanToss · LAN Transfer").to_string(),
            ));
        } else if close || response.should_close() {
            self.show_settings = false;
        }
    }

    fn draw_toast(&mut self, ctx: &egui::Context) {
        let Some(toast) = self.toast.clone() else {
            return;
        };
        if toast.at.elapsed() > Duration::from_secs(4) {
            self.toast = None;
            return;
        }
        egui::Area::new(Id::unique("toast"))
            .anchor(Align2::RIGHT_BOTTOM, Vec2::new(-18.0, -18.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(Color32::from_rgb(18, 18, 20))
                    .stroke(Stroke::new(
                        1.0,
                        if toast.error { DANGER } else { ACCENT_DARK },
                    ))
                    .corner_radius(CornerRadius::same(9))
                    .inner_margin(Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.label(RichText::new(&toast.text).size(12.0).color(if toast.error {
                            DANGER
                        } else {
                            TEXT
                        }));
                    });
            });
        ctx.request_repaint_after(Duration::from_millis(120));
    }
}

enum TransferAction {
    Review(String),
    Decline(String),
    Cancel(String),
    Open(String),
}

fn draw_brand_mark(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::hover());
    let center = rect.center();
    let painter = ui.painter();
    painter.circle_filled(center, 14.0, CARD);
    painter.circle_stroke(center, 10.0, Stroke::new(2.2, ACCENT));
    let dot = center + Vec2::new(8.0, -8.0);
    painter.circle_filled(dot, 3.4, Color32::from_rgb(255, 214, 215));
}

fn section_header(ui: &mut egui::Ui, kicker: &str, title: &str) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(RichText::new(kicker).size(12.0).color(ACCENT).strong());
            ui.label(RichText::new(title).size(20.0).strong());
        });
    });
    ui.add_space(6.0);
}

/// Waits until the receiver accepted the transfer, or reports why it did not.
async fn wait_for_accept(state: &Arc<AppState>, id: &str, lang: Lang) -> Result<()> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5 * 60);
    loop {
        let Some(view) = state.transfer_view(id) else {
            bail!(pick(
                lang,
                "传输任务已不存在",
                "The transfer no longer exists"
            ));
        };
        match view.status {
            TransferStatus::Accepted | TransferStatus::Transferring => return Ok(()),
            TransferStatus::Pending => {}
            TransferStatus::Declined => {
                bail!(pick(lang, "对方拒绝接收", "The other device declined"))
            }
            TransferStatus::Cancelled => {
                bail!(pick(lang, "传输已取消", "The transfer was cancelled"))
            }
            TransferStatus::Failed => bail!(
                "{}",
                view.error
                    .unwrap_or_else(|| pick(lang, "传输失败", "Transfer failed").to_string())
            ),
            TransferStatus::Completed => return Ok(()),
        }
        if tokio::time::Instant::now() >= deadline {
            bail!(pick(
                lang,
                "等待对方确认超时",
                "Timed out waiting for the other device"
            ));
        }
        tokio::time::sleep(Duration::from_millis(400)).await;
    }
}

/// Uploads an in-memory text message through the normal file stream, so the
/// peer sees exactly the same protocol as any other one-file transfer.
async fn send_text_payload(
    state: Arc<AppState>,
    id: String,
    bytes: Vec<u8>,
    lang: Lang,
) -> Result<()> {
    wait_for_accept(&state, &id, lang).await?;
    let size = bytes.len() as u64;
    let upload = state.outgoing_begin_upload(&id, 0, Some(size))?;
    state.outgoing_add_progress(&id, 0, size);
    let identity = state.client_identity();
    let body = StreamBody::new(stream::iter(vec![Ok::<_, std::io::Error>(
        BodyFrame::data(Bytes::from(bytes)),
    )]));
    client::upload_remote_file(
        &identity,
        &upload.target,
        &id,
        &upload.token,
        0,
        body,
        upload.size,
    )
    .await?;
    state.outgoing_finish_file(&id, 0)?;
    state.outgoing_complete(&id).await?;
    Ok(())
}

async fn send_transfer_files(
    state: Arc<AppState>,
    id: String,
    files: Vec<LocalFile>,
    lang: Lang,
) -> Result<()> {
    wait_for_accept(&state, &id, lang).await?;

    for (index, file) in files.iter().enumerate() {
        let metadata = tokio::fs::metadata(&file.path).await.with_context(|| {
            pick_owned(
                lang,
                format!("无法读取 {}", file.path.display()),
                format!("Could not read {}", file.path.display()),
            )
        })?;
        if metadata.len() != file.size {
            bail!(
                "{}",
                pick_owned(
                    lang,
                    format!("文件在选择后被修改：{}", file.name),
                    format!("The file changed after it was selected: {}", file.name),
                )
            );
        }
        let upload = state.outgoing_begin_upload(&id, index, Some(file.size))?;
        let handle = tokio::fs::File::open(&file.path).await.with_context(|| {
            pick_owned(
                lang,
                format!("无法打开 {}", file.path.display()),
                format!("Could not open {}", file.path.display()),
            )
        })?;
        let counter_state = Arc::clone(&state);
        let counter_id = id.clone();
        let stream =
            ReaderStream::with_capacity(handle, client::STREAM_CHUNK_SIZE).map(move |item| {
                if let Ok(chunk) = &item {
                    counter_state.outgoing_add_progress(&counter_id, index, chunk.len() as u64);
                }
                item.map(BodyFrame::data)
            });
        let body = StreamBody::new(stream);
        let identity = state.client_identity();
        client::upload_remote_file(
            &identity,
            &upload.target,
            &id,
            &upload.token,
            index,
            body,
            upload.size,
        )
        .await?;
        state.outgoing_finish_file(&id, index)?;
    }
    state.outgoing_complete(&id).await?;
    Ok(())
}

fn app_icon() -> egui::IconData {
    const SIZE: u32 = 64;
    let mut rgba = vec![0u8; (SIZE * SIZE * 4) as usize];
    for y in 0..SIZE {
        for x in 0..SIZE {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let corner_x = px.clamp(14.0, 50.0);
            let corner_y = py.clamp(14.0, 50.0);
            let outside_corner = (px < 14.0 || px > 50.0) && (py < 14.0 || py > 50.0);
            if outside_corner && ((px - corner_x).powi(2) + (py - corner_y).powi(2)).sqrt() > 14.0 {
                continue;
            }
            let center = (px - 32.0).powi(2) + (py - 32.0).powi(2);
            let distance = center.sqrt();
            let ring = (distance - 15.0).abs() < 2.2;
            let dot = (px - 45.0).powi(2) + (py - 19.0).powi(2) < 4.5f32.powi(2);
            let (r, g, b) = if dot {
                (229, 72, 77)
            } else if ring {
                (200, 55, 60)
            } else {
                (10, 10, 12)
            };
            let index = ((y * SIZE + x) * 4) as usize;
            rgba[index] = r;
            rgba[index + 1] = g;
            rgba[index + 2] = b;
            rgba[index + 3] = 255;
        }
    }
    egui::IconData {
        rgba,
        width: SIZE,
        height: SIZE,
    }
}

fn install_fonts(ctx: &egui::Context) {
    let candidates = [
        r"C:\Windows\Fonts\msyh.ttc",
        r"C:\Windows\Fonts\msyhbd.ttc",
        r"C:\Windows\Fonts\simhei.ttf",
        r"C:\Windows\Fonts\simsun.ttc",
        "/System/Library/Fonts/PingFang.ttc",
        "/System/Library/Fonts/STHeiti Light.ttc",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
    ];
    for path in candidates {
        let Ok(bytes) = std::fs::read(path) else {
            continue;
        };
        let mut fonts = FontDefinitions::default();
        let name = "cjk".to_string();
        fonts
            .font_data
            .insert(name.clone(), Arc::new(FontData::from_owned(bytes)));
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            fonts.families.entry(family).or_default().push(name.clone());
        }
        ctx.set_fonts(fonts);
        tracing::info!("loaded CJK font {path}");
        return;
    }
    tracing::warn!("no CJK font found; Chinese text may not render in the native UI");
}

fn configure_style(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BG;
    visuals.window_fill = MODAL_BG;
    visuals.extreme_bg_color = Color32::from_rgb(8, 8, 10);
    visuals.faint_bg_color = CARD;
    visuals.override_text_color = Some(TEXT);
    visuals.window_corner_radius = CornerRadius::same(14);
    visuals.menu_corner_radius = CornerRadius::same(8);
    visuals.selection.bg_fill = ACCENT_DARK;
    visuals.selection.stroke = Stroke::new(1.0, ACCENT);
    visuals.hyperlink_color = ACCENT;
    visuals.widgets.noninteractive.bg_fill = CARD;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
    visuals.widgets.inactive.bg_fill = CARD;
    visuals.widgets.inactive.weak_bg_fill = CARD;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, LINE);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT);
    visuals.widgets.hovered.bg_fill = CARD_HOVER;
    visuals.widgets.hovered.weak_bg_fill = CARD_HOVER;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT_DARK);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, TEXT);
    visuals.widgets.active.bg_fill = ACCENT_SOFT;
    visuals.widgets.active.weak_bg_fill = ACCENT_SOFT;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, ACCENT);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, TEXT);

    let mut style = (*ctx.style_of(egui::Theme::Dark)).clone();
    style.visuals = visuals;
    style.spacing.item_spacing = Vec2::new(10.0, 9.0);
    style.spacing.button_padding = Vec2::new(14.0, 7.0);
    style.spacing.interact_size.y = 32.0;
    style
        .text_styles
        .insert(TextStyle::Heading, FontId::proportional(26.0));
    style
        .text_styles
        .insert(TextStyle::Body, FontId::proportional(16.0));
    style
        .text_styles
        .insert(TextStyle::Button, FontId::proportional(14.0));
    style
        .text_styles
        .insert(TextStyle::Small, FontId::proportional(12.0));
    style
        .text_styles
        .insert(TextStyle::Monospace, FontId::monospace(13.0));
    ctx.set_style_of(egui::Theme::Dark, style.clone());
    ctx.set_style_of(egui::Theme::Light, style);
    ctx.set_theme(egui::ThemePreference::Dark);
}

fn short_fp(fingerprint: &str) -> String {
    if fingerprint.len() < 8 {
        return fingerprint.to_uppercase();
    }
    format!(
        "{}…{}",
        fingerprint[..4].to_uppercase(),
        fingerprint[fingerprint.len() - 4..].to_uppercase()
    )
}

fn file_extension(name: &str) -> String {
    name.rsplit_once('.')
        .map(|(_, ext)| ext.chars().take(4).collect::<String>().to_uppercase())
        .filter(|ext| !ext.is_empty())
        .unwrap_or_else(|| "FILE".to_string())
}

fn status_label(lang: Lang, status: TransferStatus) -> &'static str {
    match status {
        TransferStatus::Pending => pick(lang, "等待确认", "Waiting"),
        TransferStatus::Accepted => pick(lang, "已接受", "Accepted"),
        TransferStatus::Transferring => pick(lang, "传输中", "Transferring"),
        TransferStatus::Completed => pick(lang, "已完成", "Completed"),
        TransferStatus::Declined => pick(lang, "已拒绝", "Declined"),
        TransferStatus::Cancelled => pick(lang, "已取消", "Cancelled"),
        TransferStatus::Failed => pick(lang, "失败", "Failed"),
    }
}

fn status_color(status: TransferStatus) -> Color32 {
    match status {
        TransferStatus::Completed => STEEL,
        TransferStatus::Failed | TransferStatus::Declined | TransferStatus::Cancelled => DANGER,
        TransferStatus::Pending => WARM,
        _ => MUTED,
    }
}

fn format_duration(lang: Lang, seconds: f64) -> String {
    let total = seconds.max(0.0).round() as u64;
    if total < 60 {
        pick_owned(lang, format!("{total} 秒"), format!("{total}s"))
    } else if total < 3600 {
        pick_owned(
            lang,
            format!("{} 分 {} 秒", total / 60, total % 60),
            format!("{}m {}s", total / 60, total % 60),
        )
    } else {
        pick_owned(
            lang,
            format!("{} 小时 {} 分", total / 3600, (total % 3600) / 60),
            format!("{}h {}m", total / 3600, (total % 3600) / 60),
        )
    }
}

fn format_time(timestamp: i64) -> String {
    use chrono::TimeZone;
    chrono::Local
        .timestamp_millis_opt(timestamp)
        .single()
        .map(|time| time.format("%m-%d %H:%M").to_string())
        .unwrap_or_else(|| "—".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{AppPaths, Settings};
    use crate::http::{self, ServerOptions};
    use crate::model::{FileMeta, KIND_TEXT};
    use crate::tls::CertMaterial;

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn native_send_job_completes_a_real_transfer() {
        let temp = tempfile::tempdir().unwrap();
        let a = test_server(&temp.path().join("a"), "Native-A").await;
        let b = test_server(&temp.path().join("b"), "Native-B").await;
        let b_port = b.api_addr.port();
        let peer = a
            .state
            .add_manual_peer(&format!("127.0.0.1:{b_port}"))
            .await
            .unwrap();

        let source = temp.path().join("native.txt");
        std::fs::write(&source, b"sent by the egui front-end\n").unwrap();
        let size = std::fs::metadata(&source).unwrap().len();
        let local = LocalFile {
            path: source,
            name: "native.txt".into(),
            relative_path: "native.txt".into(),
            size,
            mime: Some("text/plain".into()),
        };
        let view = a
            .state
            .create_outgoing(
                &peer.id,
                vec![FileMeta {
                    name: local.name.clone(),
                    relative_path: local.relative_path.clone(),
                    size: local.size,
                    mime: local.mime.clone(),
                    kind: None,
                }],
                Some("native job".into()),
            )
            .await
            .unwrap();

        let mut accepted = false;
        for _ in 0..100 {
            if b.state
                .transfer_view(&view.id)
                .is_some_and(|transfer| transfer.status == TransferStatus::Pending)
            {
                b.state.incoming_accept(&view.id, false).unwrap();
                accepted = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert!(accepted, "receiver never saw the pending transfer");

        send_transfer_files(Arc::clone(&a.state), view.id.clone(), vec![local], Lang::Zh)
            .await
            .unwrap();

        let completed = b.state.transfer_view(&view.id).unwrap();
        assert_eq!(completed.status, TransferStatus::Completed);
        let save_dir = PathBuf::from(completed.save_dir.unwrap());
        let saved = walkdir::WalkDir::new(&save_dir)
            .into_iter()
            .filter_map(|entry| entry.ok())
            .find(|entry| entry.file_name() == "native.txt")
            .expect("saved native.txt");
        assert_eq!(
            std::fs::read(saved.path()).unwrap(),
            b"sent by the egui front-end\n"
        );

        a.shutdown().await;
        b.shutdown().await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn native_text_job_sends_a_readable_message() {
        let temp = tempfile::tempdir().unwrap();
        let a = test_server(&temp.path().join("a"), "Native-Text-A").await;
        let b = test_server(&temp.path().join("b"), "Native-Text-B").await;
        let b_port = b.api_addr.port();
        let peer = a
            .state
            .add_manual_peer(&format!("127.0.0.1:{b_port}"))
            .await
            .unwrap();

        let text = "native egui 文本 ✅\n第二行";
        let bytes = text.as_bytes().to_vec();
        let name = "文本-20260101-000000.txt".to_string();
        let view = a
            .state
            .create_outgoing(
                &peer.id,
                vec![FileMeta {
                    name: name.clone(),
                    relative_path: name.clone(),
                    size: bytes.len() as u64,
                    mime: Some("text/plain".into()),
                    kind: Some(KIND_TEXT.into()),
                }],
                None,
            )
            .await
            .unwrap();

        let mut accepted = false;
        for _ in 0..100 {
            if b.state
                .transfer_view(&view.id)
                .is_some_and(|transfer| transfer.status == TransferStatus::Pending)
            {
                b.state.incoming_accept(&view.id, false).unwrap();
                accepted = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert!(accepted, "receiver never saw the pending text");

        send_text_payload(
            Arc::clone(&a.state),
            view.id.clone(),
            bytes.clone(),
            Lang::Zh,
        )
        .await
        .unwrap();

        let completed = b.state.transfer_view(&view.id).unwrap();
        assert_eq!(completed.status, TransferStatus::Completed);
        assert_eq!(completed.files[0].kind.as_deref(), Some(KIND_TEXT));
        assert_eq!(
            b.state.transfer_text(&view.id).unwrap().as_deref(),
            Some(text)
        );

        let save_dir = PathBuf::from(completed.save_dir.unwrap());
        let saved = walkdir::WalkDir::new(&save_dir)
            .into_iter()
            .filter_map(|entry| entry.ok())
            .find(|entry| entry.file_name().to_string_lossy() == name)
            .expect("saved text file");
        assert_eq!(std::fs::read(saved.path()).unwrap(), bytes);

        a.shutdown().await;
        b.shutdown().await;
    }

    async fn test_server(root: &std::path::Path, alias: &str) -> http::ServerHandle {
        let paths = AppPaths::discover(Some(root.join("config"))).unwrap();
        let cert = CertMaterial::load_or_create(&paths, "127.0.0.1".parse().unwrap()).unwrap();
        let settings = Settings {
            alias: alias.to_string(),
            port: 0,
            ui_port: 0,
            download_dir: root.join("downloads"),
            auto_accept_trusted: false,
            open_folder_on_complete: false,
            discovery: false,
            ..Settings::default()
        };
        http::start(ServerOptions {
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
}
