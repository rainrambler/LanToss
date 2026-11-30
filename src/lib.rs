// `raw-window-handle` is a Windows-only dependency used by the native front-end.
// In a web-only Windows build nothing else references it, so keep the manifest
// dependency marked as used to avoid an "unused dependency" warning.
#[cfg(all(windows, not(feature = "native")))]
use raw_window_handle as _;

#[cfg(target_os = "android")]
pub mod android_jni;
pub mod client;
pub mod config;
pub mod discovery;
pub mod http;
pub mod i18n;
pub mod model;
#[cfg(feature = "native")]
pub mod native;
pub mod scan;
pub mod state;
pub mod tls;
#[cfg(all(windows, feature = "native"))]
pub mod tray;
pub mod util;
