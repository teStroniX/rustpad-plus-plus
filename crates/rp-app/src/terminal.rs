//! Seçilen klasörde terminal penceresi açar.
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[cfg_attr(windows, path = "terminal/windows.rs")]
#[cfg_attr(not(windows), path = "terminal/unix.rs")]
mod sys;
pub use sys::*;

/// Ayar dosyası sistemler arasında taşınabilsin diye hepsi her yerde tanınır.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Terminal {
    /// Kurulu olanların ilki.
    #[default]
    Auto,
    /// Windows Terminal.
    #[serde(rename = "windows-terminal")]
    Tabs,
    PowerShell7,
    PowerShell,
    CommandPrompt,
    GitBash,
    Zsh,
    Bash,
    Fish,
    /// Kullanıcının yazdığı komut.
    Custom,
}

/// Terminalin açılacağı klasör.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StartIn {
    /// Etkin dosyanın klasörü.
    #[default]
    File,
    /// Klasör panelinde açık olan klasör.
    Folder,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub program: PathBuf,
    /// Windows'ta tek parça ve programa olduğu gibi verilir.
    pub args: Vec<String>,
    pub dir: PathBuf,
}
