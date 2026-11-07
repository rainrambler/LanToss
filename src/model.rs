//! Wire and view-model types shared by the peers, the local API and the UI.

use serde::{Deserialize, Serialize};

use crate::config::Settings;

pub const PROTOCOL: &str = "lantoss/1";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const DEFAULT_API_PORT: u16 = 53317;
pub const DEFAULT_UI_PORT: u16 = 53318;
pub const DISCOVERY_PORT: u16 = 53317;
pub const DISCOVERY_GROUP: [u8; 4] = [239, 255, 77, 77];
pub const MAX_FILES: usize = 4096;
pub const MAX_RELATIVE_PATH: usize = 1024;
/// Largest text message accepted. Text rides the normal file upload path, so it
/// has to stay small enough to be buffered in memory by the UI and history.
pub const MAX_TEXT_BYTES: u64 = 128 * 1024;
/// `kind` marker for a text message sent as a one-file transfer.
pub const KIND_TEXT: &str = "text";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DeviceInfo {
    pub id: String,
    pub alias: String,
    pub device_type: String,
    pub fingerprint: String,
    pub port: u16,
    pub protocol: String,
    pub version: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileMeta {
    pub name: String,
    pub relative_path: String,
    pub size: u64,
    #[serde(default)]
    pub mime: Option<String>,
    /// `"text"` marks a clipboard-style message. Older peers ignore the field
    /// and simply save the `.txt`, which keeps the protocol additive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferRequest {
    pub id: String,
    pub sender: DeviceInfo,
    pub files: Vec<FileMeta>,
    pub total_size: u64,
    #[serde(default)]
    pub message: Option<String>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TransferStatus {
    Pending,
    Accepted,
    Transferring,
    Completed,
    Declined,
    Cancelled,
    Failed,
}

impl TransferStatus {
    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Completed | Self::Declined | Self::Cancelled | Self::Failed
        )
    }

    pub fn is_active(self) -> bool {
        matches!(self, Self::Pending | Self::Accepted | Self::Transferring)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Accepted => "accepted",
            Self::Transferring => "transferring",
            Self::Completed => "completed",
            Self::Declined => "declined",
            Self::Cancelled => "cancelled",
            Self::Failed => "failed",
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    Outgoing,
    Incoming,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileView {
    pub name: String,
    pub relative_path: String,
    pub size: u64,
    pub transferred: u64,
    #[serde(default)]
    pub mime: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferView {
    pub id: String,
    pub direction: Direction,
    pub status: TransferStatus,
    pub peer_id: String,
    pub peer_alias: String,
    pub peer_fingerprint: String,
    pub peer_address: String,
    pub files: Vec<FileView>,
    pub total_size: u64,
    pub transferred: u64,
    #[serde(default)]
    pub message: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub save_dir: Option<String>,
}

impl TransferView {
    pub fn file_count(&self) -> usize {
        self.files.len()
    }

    pub fn progress(&self) -> f64 {
        if self.total_size == 0 {
            if matches!(
                self.status,
                TransferStatus::Completed | TransferStatus::Accepted | TransferStatus::Transferring
            ) {
                1.0
            } else {
                0.0
            }
        } else {
            (self.transferred as f64 / self.total_size as f64).clamp(0.0, 1.0)
        }
    }

    pub fn can_cancel(&self) -> bool {
        self.status.is_active()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerView {
    pub id: String,
    pub alias: String,
    pub device_type: String,
    pub fingerprint: String,
    pub fingerprint_display: String,
    pub address: String,
    pub port: u16,
    pub online: bool,
    pub manual: bool,
    pub trusted: bool,
    pub last_seen: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalDeviceView {
    #[serde(flatten)]
    pub device: DeviceInfo,
    pub local_ip: String,
    pub fingerprint_display: String,
    pub download_dir: String,
    pub discovery: bool,
    pub ui_url: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub device: LocalDeviceView,
    pub settings: Settings,
    pub peers: Vec<PeerView>,
    pub transfers: Vec<TransferView>,
    pub version: String,
    pub protocol: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteStatus {
    pub id: String,
    pub status: TransferStatus,
    pub received: u64,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompleteResponse {
    pub id: String,
    pub status: TransferStatus,
    pub received: u64,
    pub files: usize,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddPeerRequest {
    pub address: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateOutgoingRequest {
    pub peer_id: String,
    pub files: Vec<FileMeta>,
    #[serde(default)]
    pub message: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcceptRequest {
    #[serde(default)]
    pub trust: bool,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsPatch {
    #[serde(default)]
    pub alias: Option<String>,
    #[serde(default)]
    pub download_dir: Option<String>,
    #[serde(default)]
    pub auto_accept_trusted: Option<bool>,
    #[serde(default)]
    pub open_folder_on_complete: Option<bool>,
    #[serde(default)]
    pub language: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveryPacket {
    pub magic: String,
    pub device: DeviceInfo,
}

impl DiscoveryPacket {
    pub fn new(device: DeviceInfo) -> Self {
        Self {
            magic: PROTOCOL.to_string(),
            device,
        }
    }
}

pub fn valid_device_type(value: &str) -> bool {
    matches!(
        value,
        "desktop" | "laptop" | "phone" | "tablet" | "web" | "server"
    )
}
