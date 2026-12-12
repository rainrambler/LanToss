//! JNI entry points used by the Android shell.
//!
//! The Android app is a native foreground service + WebView shell around the
//! same Rust transfer daemon used by the desktop app. Keeping the daemon in Rust
//! means discovery, mutual TLS, path sanitization and the streaming protocol are
//! identical on desktop and Android.

use std::ffi::{CStr, CString};
use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::os::raw::c_char;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use anyhow::{Context, Result};
use jni_sys::{JNIEnv, jclass, jint, jstring};
use tokio::runtime::Runtime;

use crate::config::AppPaths;
use crate::http::{self, ServerHandle, ServerOptions};
use crate::tls::CertMaterial;

struct AndroidServer {
    handle: ServerHandle,
    runtime: Runtime,
    ui_port: u16,
}

fn server_cell() -> &'static Mutex<Option<AndroidServer>> {
    static SERVER: OnceLock<Mutex<Option<AndroidServer>>> = OnceLock::new();
    SERVER.get_or_init(|| Mutex::new(None))
}

/// # Safety
///
/// Called by the JVM with a valid `JNIEnv` and local string references.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_com_lantoss_app_NativeBridge_start(
    env: *mut JNIEnv,
    _class: jclass,
    config_dir: jstring,
    download_dir: jstring,
    alias: jstring,
    api_port: jint,
    ui_port: jint,
) -> jint {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        start_inner(env, config_dir, download_dir, alias, api_port, ui_port)
    }));
    match result {
        Ok(Ok(port)) => port,
        Ok(Err(err)) => {
            unsafe { throw_exception(env, &format!("{err:#}")) };
            -1
        }
        Err(_) => {
            unsafe { throw_exception(env, "LanToss 原生服务启动时发生内部错误") };
            -1
        }
    }
}

/// # Safety
///
/// Called by the JVM with a valid `JNIEnv`.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_com_lantoss_app_NativeBridge_stop(
    env: *mut JNIEnv,
    _class: jclass,
) {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(stop_inner));
    if result.is_err() {
        unsafe { throw_exception(env, "LanToss 原生服务停止时发生内部错误") };
    }
}

unsafe fn start_inner(
    env: *mut JNIEnv,
    config_dir: jstring,
    download_dir: jstring,
    alias: jstring,
    api_port: jint,
    ui_port: jint,
) -> Result<jint> {
    if env.is_null() {
        anyhow::bail!("JNIEnv 为空");
    }
    let config_dir = jstring_to_string(env, config_dir).context("读取 Android 配置目录失败")?;
    let download_dir = jstring_to_string(env, download_dir).context("读取 Android 下载目录失败")?;
    let alias = jstring_to_string(env, alias).unwrap_or_else(|| "Android 设备".to_string());
    let api_port = u16::try_from(api_port).context("传输端口无效")?;
    let ui_port = u16::try_from(ui_port).context("界面端口无效")?;

    let mut guard = server_cell()
        .lock()
        .map_err(|_| anyhow::anyhow!("原生服务锁已损坏"))?;
    if let Some(server) = guard.as_ref() {
        return Ok(server.ui_port as jint);
    }

    let paths = AppPaths::discover(Some(config_dir.into()))?;
    // The shell only owns ports, the save directory and discovery; every other
    // preference (notably autoAcceptTrusted) comes from settings.json so it
    // survives an app restart.
    let settings = paths.load_android_settings(&alias, download_dir.into(), api_port, ui_port)?;
    let local_ip = detect_local_ip();
    let cert = CertMaterial::load_or_create(&paths, local_ip)?;
    let identity = paths.load_identity()?;

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .context("创建 Android 异步运行时失败")?;
    let handle = runtime
        .block_on(http::start(ServerOptions {
            paths,
            settings,
            cert,
            device_id: identity.id,
            local_ip,
            discovery: true,
        }))
        .context("启动 Android 传输服务失败")?;
    let ui_port = handle.ui_addr.port();
    *guard = Some(AndroidServer {
        handle,
        runtime,
        ui_port,
    });
    Ok(ui_port as jint)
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

fn detect_local_ip() -> IpAddr {
    if let Ok(socket) = UdpSocket::bind("0.0.0.0:0") {
        if socket.connect("8.8.8.8:80").is_ok() {
            if let Ok(addr) = socket.local_addr() {
                if !addr.ip().is_loopback() {
                    return addr.ip();
                }
            }
        }
    }
    IpAddr::V4(Ipv4Addr::LOCALHOST)
}

unsafe fn jstring_to_string(env: *mut JNIEnv, value: jstring) -> Option<String> {
    if value.is_null() {
        return None;
    }
    let get = (**env).v1_1.GetStringUTFChars;
    let mut is_copy = false;
    let chars = get(env, value, &mut is_copy as *mut _);
    if chars.is_null() {
        return None;
    }
    let text = CStr::from_ptr(chars).to_string_lossy().into_owned();
    ((**env).v1_1.ReleaseStringUTFChars)(env, value, chars);
    Some(text)
}

unsafe fn throw_exception(env: *mut JNIEnv, message: &str) {
    if env.is_null() {
        return;
    }
    let find_class = (**env).v1_1.FindClass;
    let Ok(name) = CString::new("java/lang/RuntimeException") else {
        return;
    };
    let class = find_class(env, name.as_ptr());
    let Ok(message) = CString::new(message.replace('\0', " ")) else {
        return;
    };
    ((**env).v1_1.ThrowNew)(env, class, message.as_ptr() as *const c_char);
}
