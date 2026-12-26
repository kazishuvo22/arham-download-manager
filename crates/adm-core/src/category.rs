use std::path::Path;

use serde::{Deserialize, Serialize};

/// File categories used for sidebar filtering in the desktop GUI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FileCategory {
    All,
    Compressed,
    Documents,
    Music,
    Programs,
    Video,
    Other,
}

impl FileCategory {
    /// All concrete categories (excluding `All`) in display order.
    pub const ALL_CONCRETE: [FileCategory; 6] = [
        FileCategory::Compressed,
        FileCategory::Documents,
        FileCategory::Music,
        FileCategory::Programs,
        FileCategory::Video,
        FileCategory::Other,
    ];

    /// Classifies a filename into a category based on its extension.
    pub fn from_filename(name: &str) -> Self {
        let ext = Path::new(name)
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase());

        match ext.as_deref() {
            Some("zip" | "7z" | "rar" | "tar" | "gz" | "bz2" | "xz" | "zst") => Self::Compressed,
            Some(
                "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "txt" | "md" | "csv"
                | "epub",
            ) => Self::Documents,
            Some("mp3" | "flac" | "wav" | "ogg" | "aac" | "m4a" | "opus") => Self::Music,
            Some("exe" | "msi" | "dmg" | "pkg" | "appimage" | "deb" | "rpm" | "apk") => {
                Self::Programs
            }
            Some("mp4" | "mkv" | "webm" | "mov" | "avi" | "flv" | "ts") => Self::Video,
            _ => Self::Other,
        }
    }

    /// Returns a human-readable label for display.
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All Downloads",
            Self::Compressed => "Compressed",
            Self::Documents => "Documents",
            Self::Music => "Music",
            Self::Programs => "Programs",
            Self::Video => "Video",
            Self::Other => "Other",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_common_extensions_case_insensitively() {
        assert_eq!(
            FileCategory::from_filename("archive.ZIP"),
            FileCategory::Compressed
        );
        assert_eq!(
            FileCategory::from_filename("backup.tar.gz"),
            FileCategory::Compressed
        );
        assert_eq!(
            FileCategory::from_filename("report.Pdf"),
            FileCategory::Documents
        );
        assert_eq!(
            FileCategory::from_filename("track.flac"),
            FileCategory::Music
        );
        assert_eq!(
            FileCategory::from_filename("setup.exe"),
            FileCategory::Programs
        );
        assert_eq!(
            FileCategory::from_filename("Arham.AppImage"),
            FileCategory::Programs
        );
        assert_eq!(
            FileCategory::from_filename("movie.MKV"),
            FileCategory::Video
        );
        assert_eq!(
            FileCategory::from_filename("unknown.bin"),
            FileCategory::Other
        );
        assert_eq!(FileCategory::from_filename("noext"), FileCategory::Other);
    }
}
