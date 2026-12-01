use std::fs;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::process;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use crate::net::retry::Retry;
use crate::youtube::client::Client;

/// Frames in `alarm.webm` at 48 kHz, after pre-skip and end trim.
pub const OPUS_FRAMES: u64 = 411_528;
/// Frames in `alarm.m4a` at 44.1 kHz.
pub const AAC_FRAMES: u64 = 379_904;

pub fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

/// A client that never retries and prints nothing.
pub fn client() -> Client {
    Client::new(Retry {
        times: 0,
        base: Duration::ZERO,
        notify: |_| {},
    })
}

/// A temp path no other test uses. The file or folder is removed when this is dropped.
pub struct Temp(PathBuf);

pub fn temp(name: &str) -> Temp {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    Temp(std::env::temp_dir().join(format!("yt-audio-cli-test-{}-{n}-{name}", process::id())))
}

impl Deref for Temp {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl AsRef<Path> for Temp {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}
