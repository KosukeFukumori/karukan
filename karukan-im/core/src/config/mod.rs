//! Configuration management
//!
//! This module handles loading and saving IME configuration.

pub mod settings;
pub mod user_words;

pub use settings::Settings;

use std::io;
use std::path::Path;

/// `path` の中身を `content` に置き換える。
///
/// 隣に書いた一時ファイルを改名して差し替えるので、途中で落ちても元の
/// ファイルが欠けない。シンボリックリンクはリンク先を差し替え、既にある
/// ファイルのパーミッションは引き継ぐ。
fn replace_file(path: &Path, content: &str) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let target = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let mut temp = target.clone().into_os_string();
    temp.push(".tmp");
    std::fs::write(&temp, content)?;
    if let Ok(metadata) = std::fs::metadata(&target) {
        std::fs::set_permissions(&temp, metadata.permissions())?;
    }
    std::fs::rename(&temp, &target)
}
