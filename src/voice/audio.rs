//! Plays audio with a command-line player on this machine, through pi's `exec`.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use pi_ext_sdk::{ExecOutput, Host};

use crate::error::{Error, Result};

/// Players that exit when the file ends, in order of preference, with their options.
const PLAYERS: [(&str, &[&str]); 4] = [
    ("afplay", &[]),
    ("ffplay", &["-nodisp", "-autoexit", "-loglevel", "quiet"]),
    ("mpv", &["--no-video", "--really-quiet"]),
    ("mpg123", &["-q"]),
];

const LOOKUP: &str = if cfg!(windows) { "where" } else { "which" };

/// A directory that goes away with its file, also when playing is cancelled.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> std::io::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let next = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("pi-telnyx-{}-{next}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        std::fs::create_dir(&dir)?;
        Ok(Self(dir))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Returns when the audio ends. Dropping the future stops the player.
pub async fn play(host: &Host, audio: &[u8], extension: &str) -> Result<()> {
    let (command, options) = find_player(host).await.ok_or_else(|| {
        Error::new("No audio player found. Install ffmpeg or mpv to listen from pi.")
    })?;
    let write_error = |error| Error::new(format!("Cannot write the audio: {error}"));
    let dir = TempDir::new().map_err(write_error)?;
    let file = dir.0.join(format!("audio.{extension}"));
    std::fs::write(&file, audio).map_err(write_error)?;
    let file = file.to_string_lossy();
    let mut args: Vec<&str> = options.to_vec();
    args.push(&file);
    let output = host.exec(command, &args).await?;
    if output.success() {
        return Ok(());
    }
    let reason = match output.stderr.trim().lines().next() {
        Some(line) => format!(": {line}"),
        None => ".".to_owned(),
    };
    Err(Error::new(format!(
        "{command} could not play the audio{reason}"
    )))
}

async fn find_player(host: &Host) -> Option<(&'static str, &'static [&'static str])> {
    for player in PLAYERS {
        let found = host.exec(LOOKUP, &[player.0]).await;
        if found.as_ref().is_ok_and(ExecOutput::success) {
            return Some(player);
        }
    }
    None
}
