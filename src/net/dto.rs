// SPDX-License-Identifier: GPL-3.0-only
//! The LocalSend protocol's JSON messages (protocol v2.2, https://github.com/localsend/protocol),
//! plus the few v1 fields that older apps still send or expect.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

/// The protocol version this app implements (major.minor).
pub const PROTOCOL_VERSION: &str = "2.2";

/// Who a device says it is: the multicast announcement, the register request and response,
/// and the `info` part of prepare-upload all use this shape (fields that don't apply are left out).
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct InfoDto {
    #[serde(default)]
    pub alias: String,
    /// Missing in protocol v1.
    #[serde(default = "v1", skip_serializing_if = "String::is_empty")]
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_type: Option<String>,
    /// Ignored in HTTPS mode, where the certificate is the fingerprint.
    #[serde(default)]
    pub fingerprint: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    /// "http" or "https".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub download: Option<bool>,
    /// Multicast only: true for an announcement that asks for an answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub announce: Option<bool>,
    /// Protocol v1's name for `announce`, still sent for old apps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub announcement: Option<bool>,
}

fn v1() -> String {
    "1.0".into()
}

impl InfoDto {
    pub fn wants_answer(&self) -> bool {
        self.announce.unwrap_or(false) || self.announcement.unwrap_or(false)
    }
    pub fn is_v1(&self) -> bool {
        self.version.starts_with("1.")
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct FileMetadata {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accessed: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FileDto {
    pub id: String,
    pub file_name: String,
    pub size: u64,
    /// A MIME type in v2 ("image/jpeg"), a category in v1 ("image").
    #[serde(default)]
    pub file_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    /// For a text message, the text itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<FileMetadata>,
}

/// Longest text shown as a message (the official apps' limit); longer text arrives as a .txt file.
pub const MAX_MESSAGE_BYTES: usize = 16 * 1024;

impl FileDto {
    pub fn is_text(&self) -> bool {
        self.file_type == "text" || self.file_type.starts_with("text/")
    }
}

/// The text of a message request: one text file whose content is already in the preview.
pub fn message_of(files: &HashMap<String, FileDto>) -> Option<String> {
    if files.len() != 1 {
        return None;
    }
    let f = files.values().next()?;
    if !f.is_text() || f.size > MAX_MESSAGE_BYTES as u64 {
        return None;
    }
    f.preview.clone().filter(|p| p.len() <= MAX_MESSAGE_BYTES)
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct PrepareUploadRequest {
    pub info: InfoDto,
    pub files: HashMap<String, FileDto>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PrepareUploadResponse {
    pub session_id: String,
    pub files: HashMap<String, String>,
}

/// v1's file categories, for sending to a v1 device.
pub fn v1_file_type(mime: &str) -> &'static str {
    if mime.starts_with("image/") {
        "image"
    } else if mime.starts_with("video/") {
        "video"
    } else if mime == "application/pdf" {
        "pdf"
    } else if mime.starts_with("text/") {
        "text"
    } else {
        "other"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_official_announcement() {
        let j = r#"{"alias":"Nice Orange","version":"2.0","deviceModel":"Samsung","deviceType":"mobile","fingerprint":"abc","port":53317,"protocol":"https","download":true,"announce":true}"#;
        let d: InfoDto = serde_json::from_str(j).unwrap();
        assert!(d.wants_answer());
        assert_eq!(d.port, Some(53317));
        assert!(!d.is_v1());
    }

    #[test]
    fn parses_v1_announcement() {
        let j = r#"{"alias":"Old","deviceModel":null,"deviceType":"desktop","fingerprint":"x","announcement":true}"#;
        let d: InfoDto = serde_json::from_str(j).unwrap();
        assert!(d.wants_answer());
        assert!(d.is_v1());
    }

    #[test]
    fn message_detection() {
        let mut m = HashMap::new();
        m.insert("a".into(), FileDto { id: "a".into(), file_name: "a.txt".into(), size: 5, file_type: "text/plain".into(), preview: Some("hello".into()), ..Default::default() });
        assert_eq!(message_of(&m).as_deref(), Some("hello"));
        m.get_mut("a").unwrap().size = 1_000_000;
        assert_eq!(message_of(&m), None);
    }
}
