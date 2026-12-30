//! macOS-only helpers.
//!
//! App Store builds run inside the App Sandbox. Spawning `/usr/bin/open`
//! (what the `open` crate does on macOS) can be blocked there, so opening a
//! received folder goes through `NSWorkspace` directly. When AppKit is not
//! loaded (for example a `--no-default-features` web-only build) the caller
//! falls back to the `open` crate.

use std::ffi::{CStr, CString, OsString, c_void};
use std::os::raw::c_char;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::ptr;

use anyhow::{Result, bail};

#[link(name = "objc")]
unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> *mut c_void;
    fn sel_registerName(name: *const c_char) -> *mut c_void;
    fn objc_msgSend();
    fn objc_autoreleasePoolPush() -> *mut c_void;
    fn objc_autoreleasePoolPop(pool: *mut c_void);
}

unsafe fn class(name: &str) -> *mut c_void {
    let name = CString::new(name).expect("class name has no NUL");
    unsafe { objc_getClass(name.as_ptr()) }
}

unsafe fn selector(name: &str) -> *mut c_void {
    let name = CString::new(name).expect("selector has no NUL");
    unsafe { sel_registerName(name.as_ptr()) }
}

/// `objc_msgSend(obj, sel)` for a method returning an object pointer.
unsafe fn send0(obj: *mut c_void, sel: *mut c_void) -> *mut c_void {
    let f: unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void =
        unsafe { std::mem::transmute(objc_msgSend as unsafe extern "C" fn()) };
    unsafe { f(obj, sel) }
}

/// `objc_msgSend(obj, sel, arg)` for a method taking/returning object pointers.
unsafe fn send1_ptr(obj: *mut c_void, sel: *mut c_void, arg: *mut c_void) -> *mut c_void {
    let f: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> *mut c_void =
        unsafe { std::mem::transmute(objc_msgSend as unsafe extern "C" fn()) };
    unsafe { f(obj, sel, arg) }
}

/// `+[NSString stringWithUTF8String:]`.
unsafe fn send1_cstr(obj: *mut c_void, sel: *mut c_void, arg: &CString) -> *mut c_void {
    let f: unsafe extern "C" fn(*mut c_void, *mut c_void, *const c_char) -> *mut c_void =
        unsafe { std::mem::transmute(objc_msgSend as unsafe extern "C" fn()) };
    unsafe { f(obj, sel, arg.as_ptr()) }
}

/// `objc_msgSend(obj, sel, arg)` where the method returns a C `BOOL`.
unsafe fn send1_bool(obj: *mut c_void, sel: *mut c_void, arg: *mut c_void) -> bool {
    let f: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> i8 =
        unsafe { std::mem::transmute(objc_msgSend as unsafe extern "C" fn()) };
    unsafe { f(obj, sel, arg) != 0 }
}

/// `objc_msgSend(obj, sel)` where the method returns a C `BOOL`.
unsafe fn send0_bool(obj: *mut c_void, sel: *mut c_void) -> bool {
    let f: unsafe extern "C" fn(*mut c_void, *mut c_void) -> i8 =
        unsafe { std::mem::transmute(objc_msgSend as unsafe extern "C" fn()) };
    unsafe { f(obj, sel) != 0 }
}

/// `objc_msgSend(obj, sel)` where the method returns `NSUInteger`.
unsafe fn send0_usize(obj: *mut c_void, sel: *mut c_void) -> usize {
    let f: unsafe extern "C" fn(*mut c_void, *mut c_void) -> usize =
        unsafe { std::mem::transmute(objc_msgSend as unsafe extern "C" fn()) };
    unsafe { f(obj, sel) }
}

/// `+[NSData dataWithBytes:length:]`.
unsafe fn send2_data(
    cls: *mut c_void,
    sel: *mut c_void,
    bytes: *const u8,
    len: usize,
) -> *mut c_void {
    let f: unsafe extern "C" fn(*mut c_void, *mut c_void, *const u8, usize) -> *mut c_void =
        unsafe { std::mem::transmute(objc_msgSend as unsafe extern "C" fn()) };
    unsafe { f(cls, sel, bytes, len) }
}

/// `-[NSURL bookmarkDataWithOptions:includingResourceValuesForKeys:relativeToURL:error:]`.
unsafe fn send_bookmark_create(url: *mut c_void, sel: *mut c_void, options: usize) -> *mut c_void {
    let f: unsafe extern "C" fn(
        *mut c_void,
        *mut c_void,
        usize,
        *mut c_void,
        *mut c_void,
        *mut *mut c_void,
    ) -> *mut c_void = unsafe { std::mem::transmute(objc_msgSend as unsafe extern "C" fn()) };
    unsafe {
        f(
            url,
            sel,
            options,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
        )
    }
}

/// `+[NSURL URLByResolvingBookmarkData:options:relativeToURL:bookmarkDataIsStale:error:]`.
unsafe fn send_bookmark_resolve(
    cls: *mut c_void,
    sel: *mut c_void,
    data: *mut c_void,
    options: usize,
    stale: *mut i8,
) -> *mut c_void {
    let f: unsafe extern "C" fn(
        *mut c_void,
        *mut c_void,
        *mut c_void,
        usize,
        *mut c_void,
        *mut i8,
        *mut *mut c_void,
    ) -> *mut c_void = unsafe { std::mem::transmute(objc_msgSend as unsafe extern "C" fn()) };
    unsafe {
        f(
            cls,
            sel,
            data,
            options,
            ptr::null_mut(),
            stale,
            ptr::null_mut(),
        )
    }
}

/// True when the process runs inside the macOS App Sandbox.
pub fn is_sandboxed() -> bool {
    if std::env::var_os("APP_SANDBOX_CONTAINER_ID").is_some() {
        return true;
    }
    std::env::var_os("HOME")
        .map(|home| home.to_string_lossy().contains("/Library/Containers/"))
        .unwrap_or(false)
}

/// The real user home directory from passwd, not the sandbox container path
/// that `HOME` points to inside the App Sandbox.
fn real_home_dir() -> Option<PathBuf> {
    // SAFETY: `getpwuid` returns a pointer to libc-owned static storage; we
    // copy `pw_dir` before any other libc call can overwrite it.
    unsafe {
        let pw = libc::getpwuid(libc::getuid());
        if pw.is_null() || (*pw).pw_dir.is_null() {
            return None;
        }
        let bytes = CStr::from_ptr((*pw).pw_dir).to_bytes();
        if bytes.is_empty() {
            return None;
        }
        Some(PathBuf::from(OsString::from_vec(bytes.to_vec())))
    }
}

/// Downloads directory for the current process. Sandboxed App Store builds use
/// the real `~/Downloads` (covered by `com.apple.security.files.downloads`) and
/// not the container's private `Data/Downloads`.
pub fn download_dir() -> Option<PathBuf> {
    if is_sandboxed() {
        real_home_dir().map(|home| home.join("Downloads"))
    } else {
        dirs::download_dir()
    }
}

/// Creates a security-scoped bookmark for `path` so a user-selected save folder
/// remains accessible across launches in the App Sandbox.
pub fn create_security_scoped_bookmark(path: &Path) -> Option<Vec<u8>> {
    let path_c = CString::new(path.as_os_str().as_bytes()).ok()?;
    const WITH_SECURITY_SCOPE: usize = 1 << 11;
    // SAFETY: all Objective-C objects are used inside an autorelease pool and
    // the NSData bytes are copied into a Rust Vec before the pool is drained.
    unsafe {
        let pool = objc_autoreleasePoolPush();
        let result = (|| {
            let nsstring_class = class("NSString");
            let nsurl_class = class("NSURL");
            if nsstring_class.is_null() || nsurl_class.is_null() {
                return None;
            }
            let ns_path = send1_cstr(nsstring_class, selector("stringWithUTF8String:"), &path_c);
            if ns_path.is_null() {
                return None;
            }
            let url = send1_ptr(nsurl_class, selector("fileURLWithPath:"), ns_path);
            if url.is_null() {
                return None;
            }
            let data = send_bookmark_create(
                url,
                selector(
                    "bookmarkDataWithOptions:includingResourceValuesForKeys:relativeToURL:error:",
                ),
                WITH_SECURITY_SCOPE,
            );
            if data.is_null() {
                return None;
            }
            let len = send0_usize(data, selector("length"));
            if len == 0 {
                return None;
            }
            let bytes = send0(data, selector("bytes")) as *const u8;
            if bytes.is_null() {
                return None;
            }
            Some(std::slice::from_raw_parts(bytes, len).to_vec())
        })();
        objc_autoreleasePoolPop(pool);
        result
    }
}

/// Resolves a bookmark created by [`create_security_scoped_bookmark`] and
/// starts security-scoped access. The resolved `NSURL` is intentionally kept
/// alive for the lifetime of the process so the sandbox extension stays active.
pub fn resolve_security_scoped_bookmark(data: &[u8]) -> Option<PathBuf> {
    if data.is_empty() {
        return None;
    }
    const WITH_SECURITY_SCOPE: usize = 1 << 10;
    // SAFETY: the bytes outlive the call to `dataWithBytes:length:`; Apple's
    // APIs retain/copy what they need, and the resolved URL is retained before
    // its autorelease pool is drained.
    unsafe {
        let pool = objc_autoreleasePoolPush();
        let result = (|| {
            let nsdata_class = class("NSData");
            let nsurl_class = class("NSURL");
            if nsdata_class.is_null() || nsurl_class.is_null() {
                return None;
            }
            let ns_data = send2_data(
                nsdata_class,
                selector("dataWithBytes:length:"),
                data.as_ptr(),
                data.len(),
            );
            if ns_data.is_null() {
                return None;
            }
            let mut stale: i8 = 0;
            let url = send_bookmark_resolve(
                nsurl_class,
                selector(
                    "URLByResolvingBookmarkData:options:relativeToURL:bookmarkDataIsStale:error:",
                ),
                ns_data,
                WITH_SECURITY_SCOPE,
                &mut stale,
            );
            if url.is_null() {
                return None;
            }
            if send0_bool(url, selector("startAccessingSecurityScopedResource")) {
                // Retain across the autorelease pool drain; intentionally leaked
                // so access remains active until the process exits.
                let _ = send0(url, selector("retain"));
            }
            let path_ns = send0(url, selector("path"));
            if path_ns.is_null() {
                return None;
            }
            let path_c = send0(path_ns, selector("UTF8String")) as *const c_char;
            if path_c.is_null() {
                return None;
            }
            let bytes = CStr::from_ptr(path_c).to_bytes();
            if bytes.is_empty() {
                return None;
            }
            Some(PathBuf::from(OsString::from_vec(bytes.to_vec())))
        })();
        objc_autoreleasePoolPop(pool);
        result
    }
}

/// Opens `path` in Finder through `NSWorkspace`.
pub fn open_path(path: &Path) -> Result<()> {
    let path_c = CString::new(path.as_os_str().as_bytes())
        .map_err(|_| anyhow::anyhow!("路径包含非法字符"))?;
    // SAFETY: every Objective-C object is created and consumed inside the
    // autorelease pool, and the result no longer references any of them.
    unsafe {
        let pool = objc_autoreleasePoolPush();
        let result = (|| -> Result<()> {
            let nsstring_class = class("NSString");
            let nsurl_class = class("NSURL");
            let nsworkspace_class = class("NSWorkspace");
            if nsstring_class.is_null() || nsurl_class.is_null() || nsworkspace_class.is_null() {
                bail!("AppKit 尚未加载");
            }

            let ns_path = send1_cstr(nsstring_class, selector("stringWithUTF8String:"), &path_c);
            if ns_path.is_null() {
                bail!("无法创建 NSString");
            }
            let ns_url = send1_ptr(nsurl_class, selector("fileURLWithPath:"), ns_path);
            if ns_url.is_null() {
                bail!("无法创建 NSURL");
            }
            let workspace = send0(nsworkspace_class, selector("sharedWorkspace"));
            if workspace.is_null() {
                bail!("无法获取 NSWorkspace");
            }
            if send1_bool(workspace, selector("openURL:"), ns_url) {
                Ok(())
            } else {
                bail!("NSWorkspace 拒绝打开 {}", path.display())
            }
        })();
        objc_autoreleasePoolPop(pool);
        result
    }
}
