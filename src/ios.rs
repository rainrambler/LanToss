//! C ABI used by the iOS Swift shell.
//!
//! The iOS app is a Swift + WKWebView shell around the same Rust transfer core
//! used by desktop and Android. Swift owns lifecycle, Bonjour discovery and the
//! Files-app integration; Rust owns discovery injection, mutual TLS, transfers
//! and the embedded web UI.

use std::ffi::{CStr, CString};
use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::os::raw::c_char;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use anyhow::{Context, Result};
use tokio::runtime::Runtime;

use crate::config::AppPaths;
use crate::http::{self, ServerHandle, ServerOptions};
use crate::model::{DeviceInfo, PROTOCOL, VERSION};
use crate::tls::CertMaterial;

struct IosServer {
    handle: ServerHandle,
    runtime: Runtime,
    ui_port: u16,
}

fn server_cell() -> &'static Mutex<Option<IosServer>> {
    static SERVER: OnceLock<Mutex<Option<IosServer>>> = OnceLock::new();
    SERVER.get_or_init(|| Mutex::new(None))
}

/// Starts the transfer daemon and returns the local UI port, or `-1` on error.
///
/// `out_err` receives a NUL-terminated UTF-8 error message (at least 512 bytes
/// recommended); it is left untouched on success.
///
/// # Safety
///
/// All string arguments must be valid NUL-terminated C strings, and `out_err`
/// must be writable for `out_err_len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lantoss_ios_start(
    config_dir: *const c_char,
    download_dir: *const c_char,
    alias: *const c_char,
    device_type: *const c_char,
    api_port: u16,
    ui_port: u16,
    out_err: *mut c_char,
    out_err_len: usize,
) -> i32 {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        start_inner(
            config_dir,
            download_dir,
            alias,
            device_type,
            api_port,
            ui_port,
        )
    }));
    match result {
        Ok(Ok(port)) => i32::from(port),
        Ok(Err(err)) => {
            unsafe { write_error(out_err, out_err_len, &format!("{err:#}")) };
            -1
        }
        Err(_) => {
            unsafe {
                write_error(out_err, out_err_len, "LanToss 原生服务启动时发生内部错误")
            };
            -1
        }
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn start_inner(
    config_dir: *const c_char,
    download_dir: *const c_char,
    alias: *const c_char,
    device_type: *const c_char,
    api_port: u16,
    ui_port: u16,
) -> Result<u16> {
    let config_dir = unsafe { read_cstr(config_dir) }.context("配置目录为空")?;
    let download_dir = unsafe { read_cstr(download_dir) }.context("下载目录为空")?;
    let alias = unsafe { read_cstr(alias) }
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "iPhone".to_string());
    let device_type = unsafe { read_cstr(device_type) }.unwrap_or_else(|| "phone".to_string());

    let mut guard = server_cell()
        .lock()
        .map_err(|_| anyhow::anyhow!("原生服务锁已损坏"))?;
    if let Some(server) = guard.as_ref() {
        return Ok(server.ui_port);
    }

    let paths = AppPaths::discover(Some(config_dir.into()))?;
    // User preferences (autoAcceptTrusted, language, ...) come from the saved
    // settings file; the shell owns ports, the save directory and device type.
    let settings = paths.load_mobile_settings(
        &alias,
        Some(&device_type),
        download_dir.into(),
        api_port,
        ui_port,
    )?;
    let local_ip = detect_local_ip();
    let cert = CertMaterial::load_or_create(&paths, local_ip)?;
    let identity = paths.load_identity()?;

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .context("创建 iOS 异步运行时失败")?;
    let handle = runtime
        .block_on(http::start(ServerOptions {
            paths,
            settings,
            cert,
            device_id: identity.id,
            local_ip,
            // Multicast starts when the app has the entitlement; without it
            // discovery::spawn degrades to a warning and Swift's Bonjour
            // bridge still injects peers through `lantoss_ios_note_peer`.
            discovery: true,
        }))
        .context("启动 iOS 传输服务失败")?;
    let ui_port = handle.ui_addr.port();
    *guard = Some(IosServer {
        handle,
        runtime,
        ui_port,
    });
    Ok(ui_port)
}

/// Stops the daemon and releases its ports. Safe to call when not running.
#[unsafe(no_mangle)]
pub extern "C" fn lantoss_ios_stop() {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(stop_inner));
}

fn stop_inner() -> Result<()> {
    let mut guard = server_cell()
        .lock()
        .map_err(|_| anyhow::anyhow!("原生服务锁已损坏"))?;
    if let Some(server) = guard.take() {
        server.runtime.block_on(server.handle.shutdown());
        server.runtime.shutdown_timeout(Duration::from_secs(2));
    }
    Ok(())
}

/// Injects a Bonjour-discovered peer into the daemon's device list.
///
/// Returns `true` when the daemon accepted the update. All strings must be
/// valid NUL-terminated C strings; `ip` must be a literal IPv4/IPv6 address.
///
/// # Safety
///
/// Every pointer argument must be a valid NUL-terminated C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lantoss_ios_note_peer(
    id: *const c_char,
    alias: *const c_char,
    device_type: *const c_char,
    fingerprint: *const c_char,
    port: u16,
    ip: *const c_char,
) -> bool {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        note_peer_inner(id, alias, device_type, fingerprint, port, ip)
    }));
    result.unwrap_or(false)
}

unsafe fn note_peer_inner(
    id: *const c_char,
    alias: *const c_char,
    device_type: *const c_char,
    fingerprint: *const c_char,
    port: u16,
    ip: *const c_char,
) -> bool {
    let Some(id) = (unsafe { read_cstr(id) }) else {
        return false;
    };
    let Some(alias) = (unsafe { read_cstr(alias) }) else {
        return false;
    };
    let Some(fingerprint) = (unsafe { read_cstr(fingerprint) }) else {
        return false;
    };
    let Some(ip) = (unsafe { read_cstr(ip) }) else {
        return false;
    };
    let Ok(ip) = ip.trim().parse::<IpAddr>() else {
        return false;
    };
    let device_type = unsafe { read_cstr(device_type) }.unwrap_or_else(|| "phone".to_string());
    let info = DeviceInfo {
        id,
        alias,
        device_type,
        fingerprint: fingerprint.trim().to_ascii_lowercase(),
        port,
        protocol: PROTOCOL.to_string(),
        version: VERSION.to_string(),
    };
    let Ok(guard) = server_cell().lock() else {
        return false;
    };
    let Some(server) = guard.as_ref() else {
        return false;
    };
    server.handle.state.note_discovered(info, ip)
}

/// Returns the local device info (same JSON shape as the browser API) as a
/// heap-allocated C string, or NULL when the daemon is not running. Release it
/// with [`lantoss_ios_free_string`].
#[unsafe(no_mangle)]
pub extern "C" fn lantoss_ios_local_info() -> *mut c_char {
    let result = std::panic::catch_unwind(|| {
        let guard = server_cell().lock().ok()?;
        let server = guard.as_ref()?;
        let json = serde_json::to_string(&server.handle.state.local_info()).ok()?;
        CString::new(json).ok().map(CString::into_raw)
    });
    result.ok().flatten().unwrap_or(std::ptr::null_mut())
}

/// Frees a string returned by [`lantoss_ios_local_info`].
///
/// # Safety
///
/// `ptr` must be NULL or a pointer returned by [`lantoss_ios_local_info`] that
/// has not been freed yet.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lantoss_ios_free_string(ptr: *mut c_char) {
    if ptr.is_null() {
        return;
    }
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        drop(CString::from_raw(ptr));
    }));
}

unsafe fn read_cstr(ptr: *const c_char) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    Some(
        unsafe { CStr::from_ptr(ptr) }
            .to_string_lossy()
            .into_owned(),
    )
}

unsafe fn write_error(out: *mut c_char, len: usize, message: &str) {
    if out.is_null() || len == 0 {
        return;
    }
    let bytes = message.as_bytes();
    let take = bytes.len().min(len - 1);
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), out as *mut u8, take);
        *(out.add(take) as *mut u8) = 0;
    }
}

fn detect_local_ip() -> IpAddr {
    if let Ok(socket) = UdpSocket::bind("0.0.0.0:0")
        && socket.connect("8.8.8.8:80").is_ok()
        && let Ok(addr) = socket.local_addr()
        && !addr.ip().is_loopback()
    {
        return addr.ip();
    }
    IpAddr::V4(Ipv4Addr::LOCALHOST)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cstring(value: &str) -> CString {
        CString::new(value).expect("test string has no NUL")
    }

    fn free_port(bind: &str) -> u16 {
        let listener = std::net::TcpListener::bind(bind).expect("bind free port");
        listener.local_addr().expect("local addr").port()
    }

    fn error_text(err: &[c_char]) -> String {
        unsafe { CStr::from_ptr(err.as_ptr()) }
            .to_string_lossy()
            .into_owned()
    }

    #[test]
    fn start_info_note_and_stop_via_c_abi() {
        let temp = tempfile::tempdir().expect("tempdir");
        let config = cstring(temp.path().join("config").to_str().expect("utf8"));
        let downloads = cstring(temp.path().join("downloads").to_str().expect("utf8"));
        let alias = cstring("Test iPhone");
        let device_type = cstring("phone");
        let api_port = free_port("0.0.0.0:0");
        let ui_port = free_port("127.0.0.1:0");
        let mut err = [0 as c_char; 512];

        let port = unsafe {
            lantoss_ios_start(
                config.as_ptr(),
                downloads.as_ptr(),
                alias.as_ptr(),
                device_type.as_ptr(),
                api_port,
                ui_port,
                err.as_mut_ptr(),
                err.len(),
            )
        };
        assert!(port > 0, "start failed: {}", error_text(&err));
        assert_eq!(port, i32::from(ui_port));

        let info_ptr = lantoss_ios_local_info();
        assert!(!info_ptr.is_null());
        let info_text = unsafe { CStr::from_ptr(info_ptr) }
            .to_str()
            .expect("utf8 json")
            .to_string();
        unsafe { lantoss_ios_free_string(info_ptr) };
        let info: serde_json::Value = serde_json::from_str(&info_text).expect("json");
        assert_eq!(info["alias"], "Test iPhone");
        assert_eq!(info["deviceType"], "phone");
        assert_eq!(info["protocol"], PROTOCOL);

        // Reject malformed Bonjour records instead of panicking.
        let bad_id = cstring("bad");
        let bad_alias = cstring("Bad");
        let bad_type = cstring("phone");
        let bad_fp = cstring("00");
        let bad_port: u16 = 53317;
        let bad_ip = cstring("192.168.1.2");
        let accepted = unsafe {
            lantoss_ios_note_peer(
                bad_id.as_ptr(),
                bad_alias.as_ptr(),
                bad_type.as_ptr(),
                bad_fp.as_ptr(),
                bad_port,
                bad_ip.as_ptr(),
            )
        };
        assert!(!accepted);

        lantoss_ios_stop();
        assert!(lantoss_ios_local_info().is_null());
    }

    #[test]
    fn null_arguments_report_error_without_panicking() {
        let mut err = [0 as c_char; 64];
        let port = unsafe {
            lantoss_ios_start(
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                53317,
                53318,
                err.as_mut_ptr(),
                err.len(),
            )
        };
        assert_eq!(port, -1);
        assert!(!error_text(&err).is_empty());

        let accepted = unsafe {
            lantoss_ios_note_peer(
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                std::ptr::null(),
            )
        };
        assert!(!accepted);
    }
}
