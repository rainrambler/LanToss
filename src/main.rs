#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::io::Write;
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use clap::{Args, Parser, Subcommand};
use futures_util::StreamExt;
use http_body_util::StreamBody;
use hyper::body::Frame;
use tokio_util::io::ReaderStream;
use tracing_subscriber::EnvFilter;

use lantoss::client::{self, LocalIdentity, PeerTarget};
use lantoss::config::{AppPaths, Settings};
use lantoss::http::{self, ServerOptions};
use lantoss::i18n::{pick, pick_owned, Lang};
use lantoss::model::{
    CompleteResponse, DeviceInfo, FileMeta, RemoteStatus, TransferRequest, TransferStatus,
    PROTOCOL, VERSION,
};
use lantoss::scan::collect_local_files;
use lantoss::state::AppState;
use lantoss::tls::CertMaterial;
use lantoss::util::{
    display_fingerprint, format_address, human_bytes, human_speed, normalize_alias, parse_target,
    random_token,
};

#[derive(Parser, Debug)]
#[command(
    name = "lantoss",
    version,
    about = "LanToss - 快速、安全、跨平台的局域网文件传输工具",
    long_about = None
)]
struct Cli {
    #[command(flatten)]
    common: CommonArgs,

    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Args, Debug, Clone)]
struct CommonArgs {
    /// 本机显示名称
    #[arg(long)]
    alias: Option<String>,

    /// 传输 API 端口（默认 53317）
    #[arg(long)]
    port: Option<u16>,

    /// 本地界面端口（默认 53318）
    #[arg(long)]
    ui_port: Option<u16>,

    /// 接收文件保存目录
    #[arg(long)]
    download_dir: Option<PathBuf>,

    /// 配置与身份证书目录
    #[arg(long)]
    config_dir: Option<PathBuf>,

    /// 本次运行关闭 UDP 组播自动发现（不写入配置）
    #[arg(long, conflicts_with = "discovery")]
    no_discovery: bool,

    /// 本次运行强制开启 UDP 组播自动发现（不写入配置）
    #[arg(long)]
    discovery: bool,

    /// 强制使用原生桌面窗口（默认）
    #[arg(long, conflicts_with = "web")]
    native: bool,

    /// 强制使用浏览器界面
    #[arg(long, conflicts_with = "native")]
    web: bool,

    /// 浏览器模式下启动后不自动打开页面
    #[arg(long)]
    no_open: bool,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// 命令行发送文件或文件夹（接收端仍需运行 LanToss 并确认）
    Send {
        /// 接收端地址，例如 192.168.1.8 或 192.168.1.8:53317
        #[arg(long)]
        to: String,

        /// 附言
        #[arg(long)]
        message: Option<String>,

        /// 等待对方确认的秒数
        #[arg(long, default_value_t = 600)]
        wait: u64,

        /// 文件或文件夹
        #[arg(required = true)]
        paths: Vec<PathBuf>,
    },
    /// 显示本机身份与配置位置
    Info,
}

#[tokio::main]
async fn main() {
    let has_console = attach_parent_console();
    if let Err(err) = run().await {
        eprintln!("\n错误：{err:#}");
        if !has_console {
            show_error_dialog(&format!("LanToss 启动失败：\n{err:#}"));
        }
        std::process::exit(1);
    }
}

/// Release builds use the Windows GUI subsystem so double-clicking the program
/// never spawns a console window. When it is launched from a shell instead,
/// re-attach to that shell's console so the startup banner and CLI output stay
/// visible, while redirected pipes and files are left untouched.
///
/// Returns whether console output is available.
#[cfg(windows)]
fn attach_parent_console() -> bool {
    use windows_sys::Win32::Foundation::{
        GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, GetFileType, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE,
        FILE_TYPE_DISK, FILE_TYPE_PIPE, OPEN_EXISTING,
    };
    use windows_sys::Win32::System::Console::{
        AttachConsole, GetConsoleWindow, GetStdHandle, SetStdHandle, ATTACH_PARENT_PROCESS,
        STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
    };

    let is_redirected = |handle: HANDLE| {
        !handle.is_null()
            && handle != INVALID_HANDLE_VALUE
            && matches!(
                unsafe { GetFileType(handle) },
                FILE_TYPE_PIPE | FILE_TYPE_DISK
            )
    };

    let streams = [
        (STD_OUTPUT_HANDLE, "CONOUT$"),
        (STD_ERROR_HANDLE, "CONOUT$"),
        (STD_INPUT_HANDLE, "CONIN$"),
    ];
    let previous = streams.map(|(which, _)| unsafe { GetStdHandle(which) });

    // Console-subsystem builds (debug) already own a console; Explorer has none,
    // so the attach attempt simply fails there.
    let attached = !unsafe { GetConsoleWindow() }.is_null()
        || unsafe { AttachConsole(ATTACH_PARENT_PROCESS) } != 0;

    if attached {
        for (index, (which, device)) in streams.into_iter().enumerate() {
            // Attaching rewires the standard handles to the console, so any pipe
            // or file handed over by the launching shell is restored afterwards.
            let handle = if is_redirected(previous[index]) {
                previous[index]
            } else {
                let device = wide(device);
                unsafe {
                    CreateFileW(
                        device.as_ptr(),
                        GENERIC_READ | GENERIC_WRITE,
                        FILE_SHARE_READ | FILE_SHARE_WRITE,
                        std::ptr::null(),
                        OPEN_EXISTING,
                        FILE_ATTRIBUTE_NORMAL,
                        std::ptr::null_mut(),
                    )
                }
            };
            if handle != INVALID_HANDLE_VALUE {
                unsafe { SetStdHandle(which, handle) };
            }
        }
    }

    attached || previous.into_iter().any(is_redirected)
}

#[cfg(not(windows))]
fn attach_parent_console() -> bool {
    true
}

#[cfg(windows)]
fn show_error_dialog(message: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};

    let message = wide(message);
    let title = wide("LanToss");
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            message.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}

#[cfg(not(windows))]
fn show_error_dialog(_message: &str) {}

#[cfg(windows)]
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

async fn run() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("lantoss=info")),
        )
        .with_target(false)
        .with_writer(std::io::stderr)
        .init();

    let cli = Cli::parse();
    let paths = AppPaths::discover(cli.common.config_dir.clone())?;
    let mut settings = paths.load_settings()?;
    let identity = paths.load_identity()?;

    if let Some(alias) = &cli.common.alias {
        settings.alias = normalize_alias(alias);
    }
    if let Some(port) = cli.common.port {
        settings.port = port;
    }
    if let Some(port) = cli.common.ui_port {
        settings.ui_port = port;
    }
    if let Some(dir) = &cli.common.download_dir {
        settings.download_dir = dir.clone();
    }
    settings = settings.validate();
    let lang = Lang::from_code(&settings.language);
    std::fs::create_dir_all(&settings.download_dir).ok();

    let local_ip = detect_local_ip().await;
    let cert = CertMaterial::load_or_create(&paths, local_ip)?;

    let mut runtime_settings = settings.clone();
    if cli.common.no_discovery {
        runtime_settings.discovery = false;
    } else if cli.common.discovery {
        runtime_settings.discovery = true;
    }
    if let Err(download_err) = std::fs::create_dir_all(&runtime_settings.download_dir) {
        let fallback = paths.root.join("Downloads");
        std::fs::create_dir_all(&fallback).with_context(|| {
            format!(
                "无法创建下载目录 {}（{}），也无法回退到 {}",
                runtime_settings.download_dir.display(),
                download_err,
                fallback.display()
            )
        })?;
        tracing::warn!(
            "下载目录 {} 不可用（{}），本次改用 {}",
            runtime_settings.download_dir.display(),
            download_err,
            fallback.display()
        );
        runtime_settings.download_dir = fallback;
    }

    match cli.command {
        Some(Command::Info) => {
            print_info(&paths, &runtime_settings, &identity, &cert, local_ip);
            return Ok(());
        }
        Some(Command::Send {
            to,
            message,
            wait,
            paths: inputs,
        }) => {
            return send_cli(&settings, &identity, &cert, &to, message, wait, &inputs).await;
        }
        None => {}
    }

    if cli.common.native && !cfg!(feature = "native") {
        bail!("此构建未启用 native 功能，请改用 --web 或重新启用默认特性编译");
    }
    let use_native = !cli.common.web && cfg!(feature = "native");

    paths.save_settings(&settings)?;
    let discovery_enabled = runtime_settings.discovery;
    let mut start_settings = runtime_settings.clone();
    // Persisted discovery belongs in settings.json; the effective value lives
    // in AppState so runtime flags never leak into the file.
    start_settings.discovery = settings.discovery;
    let handle = http::start(ServerOptions {
        paths: paths.clone(),
        settings: start_settings,
        cert: cert.clone(),
        device_id: identity.id.clone(),
        local_ip,
        discovery: discovery_enabled,
    })
    .await?;

    let ui_url = format!("http://127.0.0.1:{}", handle.ui_addr.port());
    let api = format_address(&local_ip, handle.api_addr.port());
    println!();
    println!("  {}", pick(lang, "LanToss 已启动", "LanToss started"));
    println!("  ─────────────────────────────────────────");
    println!(
        "  {}      {}  ({})",
        pick(lang, "本机", "Device"),
        handle.state.local_info().alias,
        local_ip
    );
    println!("  {}      {ui_url}", pick(lang, "界面", "UI"));
    println!("  {}      https://{api}", pick(lang, "传输", "Transfer"));
    println!(
        "  {}    {}",
        pick(lang, "保存到", "Save to"),
        handle.state.settings().download_dir.display()
    );
    println!(
        "  {}      {}",
        pick(lang, "配置", "Config"),
        handle.state.paths.root.display()
    );
    println!(
        "  {}      {}",
        pick(lang, "指纹", "Fingerprint"),
        display_fingerprint(&cert.fingerprint)
    );
    println!("  ─────────────────────────────────────────");
    println!(
        "  {}\n",
        pick(
            lang,
            "关闭窗口或按 Ctrl+C 退出",
            "Close the window or press Ctrl+C to quit"
        )
    );

    if use_native {
        #[cfg(feature = "native")]
        {
            println!(
                "  {}\n",
                pick(lang, "正在打开原生界面…", "Opening the native window…")
            );
            match lantoss::native::run(Arc::clone(&handle.state), tokio::runtime::Handle::current())
            {
                Ok(()) => {
                    println!("\n{}", pick(lang, "正在关闭…", "Shutting down…"));
                    handle.shutdown().await;
                    return Ok(());
                }
                Err(err) => {
                    tracing::error!("native UI failed to start: {err}");
                    eprintln!(
                        "{}",
                        pick_owned(
                            lang,
                            format!("原生界面启动失败：{err}"),
                            format!("Native UI failed to start: {err}")
                        )
                    );
                    eprintln!(
                        "{}\n",
                        pick(
                            lang,
                            "将回退到浏览器界面。",
                            "Falling back to the browser UI."
                        )
                    );
                }
            }
        }
    }

    if !cli.common.no_open {
        if let Err(err) = webbrowser::open(&ui_url) {
            tracing::warn!("could not open the browser: {err}");
            println!(
                "  {}\n",
                pick_owned(
                    lang,
                    format!("请手动打开：{ui_url}"),
                    format!("Open this URL manually: {ui_url}")
                )
            );
        }
    }

    tokio::signal::ctrl_c().await.context("监听退出信号失败")?;
    println!("\n{}", pick(lang, "正在关闭…", "Shutting down…"));
    handle.shutdown().await;
    Ok(())
}

fn print_info(
    paths: &AppPaths,
    settings: &Settings,
    identity: &lantoss::config::Identity,
    cert: &CertMaterial,
    local_ip: IpAddr,
) {
    let lang = Lang::from_code(&settings.language);
    println!("LanToss {VERSION}");
    println!("  {}     {}", pick(lang, "名称", "Name"), settings.alias);
    println!("  ID       {}", identity.id);
    println!(
        "  {}     {}",
        pick(lang, "指纹", "Fingerprint"),
        display_fingerprint(&cert.fingerprint)
    );
    println!(
        "  {}     http://127.0.0.1:{}",
        pick(lang, "界面", "UI"),
        settings.ui_port
    );
    println!(
        "  {}     https://{local_ip}:{}",
        pick(lang, "传输", "Transfer"),
        settings.port
    );
    println!(
        "  {} {}",
        pick(lang, "下载目录", "Download dir"),
        settings.download_dir.display()
    );
    println!(
        "  {} {}",
        pick(lang, "配置目录", "Config dir"),
        paths.root.display()
    );
    println!(
        "  {} {}",
        pick(lang, "发现服务", "Discovery"),
        if settings.discovery {
            pick(lang, "开启", "on")
        } else {
            pick(lang, "关闭", "off")
        }
    );
}

async fn detect_local_ip() -> IpAddr {
    if let Ok(socket) = tokio::net::UdpSocket::bind("0.0.0.0:0").await {
        if socket.connect("8.8.8.8:80").await.is_ok() {
            if let Ok(addr) = socket.local_addr() {
                if !addr.ip().is_loopback() {
                    return addr.ip();
                }
            }
        }
    }

    // Isolated LAN without a default route: hostname resolution often still
    // yields the primary private address.
    if let Ok(name) = hostname::get().and_then(|name| {
        name.into_string()
            .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidData, "hostname"))
    }) {
        if let Ok(addrs) = tokio::net::lookup_host((name.as_str(), 0)).await {
            for addr in addrs {
                if let IpAddr::V4(ip) = addr.ip() {
                    if !ip.is_loopback() && !ip.is_unspecified() {
                        return IpAddr::V4(ip);
                    }
                }
            }
        }
    }
    IpAddr::V4(std::net::Ipv4Addr::LOCALHOST)
}

#[allow(clippy::too_many_arguments)]
async fn send_cli(
    settings: &Settings,
    identity: &lantoss::config::Identity,
    cert: &CertMaterial,
    to: &str,
    message: Option<String>,
    wait_secs: u64,
    inputs: &[PathBuf],
) -> Result<()> {
    let files = collect_local_files(inputs)?;
    if files.is_empty() {
        bail!("没有可发送的文件");
    }
    let (host, port) = parse_target(to, settings.port).context("目标地址格式应为 IP[:端口]")?;
    let ip = client::resolve_host(&host).await?;
    let local = LocalIdentity {
        info: DeviceInfo {
            id: identity.id.clone(),
            alias: settings.alias.clone(),
            device_type: settings.device_type.clone(),
            fingerprint: cert.fingerprint.clone(),
            port: settings.port,
            protocol: PROTOCOL.to_string(),
            version: VERSION.to_string(),
        },
        cert: cert.clone(),
    };

    println!("正在连接 {} …", format_address(&ip, port));
    let (peer, observed) = client::fetch_device(&local, ip, port).await?;
    let target = PeerTarget {
        id: peer.id.clone(),
        alias: peer.alias.clone(),
        ip,
        port: peer.port,
        fingerprint: observed,
    };
    println!(
        "已连接到「{}」\n  地址 {}  指纹 {}",
        peer.alias,
        format_address(&ip, peer.port),
        display_fingerprint(&target.fingerprint)
    );

    let metas: Vec<FileMeta> = files
        .iter()
        .map(|file| FileMeta {
            name: file.name.clone(),
            relative_path: file.relative_path.clone(),
            size: file.size,
            mime: file.mime.clone(),
            kind: None,
        })
        .collect();
    let prepared = AppState::prepare_files(metas)?;
    let total_size = prepared.iter().map(|file| file.size).sum::<u64>();
    let transfer_id = uuid::Uuid::new_v4().to_string();
    let token = random_token();
    let request = TransferRequest {
        id: transfer_id.clone(),
        sender: local.info.clone(),
        files: prepared
            .iter()
            .map(|file| FileMeta {
                name: file.name.clone(),
                relative_path: file.relative_path.clone(),
                size: file.size,
                mime: file.mime.clone(),
                kind: None,
            })
            .collect(),
        total_size,
        message: message.filter(|m| !m.trim().is_empty()),
    };

    client::request_transfer(&local, &target, &request, &token).await?;
    println!(
        "已向「{}」发送 {} 个文件（{}），等待对方确认…",
        peer.alias,
        files.len(),
        human_bytes(total_size)
    );

    let accepted = wait_for_accept(&local, &target, &transfer_id, &token, wait_secs).await?;
    if accepted != TransferStatus::Accepted && accepted != TransferStatus::Transferring {
        bail!("接收方未接受传输（{}）", accepted.as_str());
    }
    println!("对方已接受，开始传输");

    let started = Instant::now();
    for (index, (file, meta)) in files.iter().zip(prepared.iter()).enumerate() {
        let handle = tokio::fs::File::open(&file.path)
            .await
            .with_context(|| format!("无法打开 {}", file.path.display()))?;
        let actual_size = handle.metadata().await?.len();
        if actual_size != meta.size {
            bail!("文件在发送前发生变化：{}", file.name);
        }
        let counter = Arc::new(AtomicU64::new(0));
        let counter_for_stream = Arc::clone(&counter);
        let stream =
            ReaderStream::with_capacity(handle, client::STREAM_CHUNK_SIZE).map(move |item| {
                if let Ok(chunk) = &item {
                    counter_for_stream.fetch_add(chunk.len() as u64, Ordering::Relaxed);
                }
                item.map(Frame::data)
            });
        let body = StreamBody::new(stream);
        let done_before: u64 = prepared.iter().take(index).map(|f| f.size).sum();
        let printer = spawn_cli_progress(
            index + 1,
            files.len(),
            Arc::clone(&counter),
            done_before,
            total_size,
            started,
        );
        let result = client::upload_remote_file(
            &local,
            &target,
            &transfer_id,
            &token,
            index,
            body,
            meta.size,
        )
        .await;
        printer.abort();
        clear_progress_line();
        match result {
            Ok(()) => {
                println!(
                    "  [{}/{}] {}  {}",
                    index + 1,
                    files.len(),
                    meta.relative_path,
                    human_bytes(meta.size)
                );
            }
            Err(err) => {
                let _ = client::cancel_remote(&local, &target, &transfer_id, &token).await;
                bail!("上传 {} 失败：{err}", file.name);
            }
        }
    }

    let complete: CompleteResponse =
        client::complete_remote(&local, &target, &transfer_id, &token).await?;
    let elapsed = started.elapsed().as_secs_f64().max(0.001);
    println!(
        "\n传输完成：{} 个文件，{}，耗时 {:.1} 秒（{}）",
        complete.files,
        human_bytes(complete.received),
        elapsed,
        human_speed(complete.received as f64 / elapsed)
    );
    Ok(())
}

async fn wait_for_accept(
    local: &LocalIdentity,
    target: &PeerTarget,
    transfer_id: &str,
    token: &str,
    wait_secs: u64,
) -> Result<TransferStatus> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(wait_secs);
    let mut errors = 0u32;
    loop {
        if tokio::time::Instant::now() >= deadline {
            let _ = client::cancel_remote(local, target, transfer_id, token).await;
            bail!("等待对方确认超时（{} 秒）", wait_secs);
        }
        match client::remote_status(local, target, transfer_id, token).await {
            Ok(RemoteStatus { status, error, .. }) => match status {
                TransferStatus::Pending => {}
                TransferStatus::Accepted | TransferStatus::Transferring => return Ok(status),
                TransferStatus::Declined
                | TransferStatus::Cancelled
                | TransferStatus::Failed
                | TransferStatus::Completed => {
                    bail!(
                        "传输未开始：{}{}",
                        status.as_str(),
                        error.map(|e| format!("（{e}）")).unwrap_or_default()
                    );
                }
            },
            Err(err) => {
                errors += 1;
                if errors >= 10 {
                    return Err(err.context("无法查询接收方状态"));
                }
            }
        }
        tokio::time::sleep(Duration::from_millis(600)).await;
    }
}

fn spawn_cli_progress(
    index: usize,
    count: usize,
    counter: Arc<AtomicU64>,
    done_before: u64,
    total: u64,
    started: Instant,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_millis(250));
        loop {
            ticker.tick().await;
            let sent = counter.load(Ordering::Relaxed);
            let elapsed = started.elapsed().as_secs_f64().max(0.001);
            let speed = (done_before + sent) as f64 / elapsed;
            let percent = if total == 0 {
                100.0
            } else {
                ((done_before + sent) as f64 / total as f64 * 100.0).min(100.0)
            };
            print!(
                "\r  [{index}/{count}] {:>5.1}%  {}  {}",
                percent,
                human_bytes(done_before + sent),
                human_speed(speed)
            );
            let _ = std::io::stdout().flush();
        }
    })
}

fn clear_progress_line() {
    print!("\r{:80}\r", "");
    let _ = std::io::stdout().flush();
}
