use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IsoInfo {
    pub path: String,
    pub name: String,
    pub size: u64,
    pub valid_iso: bool,
    pub hybrid_mbr: bool,
    pub volume_id: String,
    pub kind: String,
    pub has_efi: bool,
    pub looks_like_windows: bool,
    pub looks_like_linux: bool,
    pub recommended_mode: String,
    pub notes: Vec<String>,
    pub max_file_size: u64,
    pub file_count: u32,
    pub needs_ntfs: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HashResult {
    pub sha256: String,
    pub md5: String,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Drive {
    pub id: String,
    pub name: String,
    pub size: u64,
    pub bus: String,
    pub removable: bool,
    pub system: bool,
    pub mounted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WriteRequest {
    pub iso_path: String,
    pub drive_id: String,
    pub mode: String,
    pub partition: String,
    pub target: String,
    pub file_system: String,
    pub label: String,
    pub verify: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgressEvent {
    pub phase: String,
    pub current: u64,
    pub total: u64,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogEvent {
    pub level: String,
    pub message: String,
}
