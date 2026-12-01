use std::collections::HashSet;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

use super::progress;

/// Only a file from before this run counts. A file this run saved under the same name is kept,
/// and `write_to` gives the new one a number.
pub fn skip(output: &Path, force: bool) -> bool {
    let skip = !force && output.exists() && !claimed().contains(output);
    if skip {
        progress::note(format!(
            "skip: {} already exists, use --force to replace it",
            output.display()
        ));
    }

    skip
}

/// Writes next to `output` under a hidden name and renames it only when complete.
/// Without `force`, a file that appeared meanwhile (another video with the same title) is kept
/// and the new one gets ` (1)`, ` (2)`, ... like v0.2.3.
pub fn write_to(
    output: &Path,
    force: bool,
    write: impl FnOnce(&Path) -> Result<(), Box<dyn Error>>,
) -> Result<PathBuf, Box<dyn Error>> {
    static PART: AtomicU64 = AtomicU64::new(0);

    let name = output.file_name().ok_or("output has no file name")?;
    let n = PART.fetch_add(1, Ordering::Relaxed);
    let part = output.with_file_name(format!(
        ".{}.{}-{n}.part",
        name.to_string_lossy(),
        process::id()
    ));

    let result = write(&part).and_then(|()| {
        let mut claimed = claimed();
        let target = if force && !claimed.contains(output) {
            output.to_path_buf()
        } else {
            free_name(output).ok_or("no free file name")?
        };
        fs::rename(&part, &target)?;
        claimed.insert(output.to_path_buf());
        Ok(target)
    });
    if result.is_err() {
        let _ = fs::remove_file(&part);
    }
    result
}

/// Names this run has saved to. Holding the lock also makes picking a free name and renaming one step.
fn claimed() -> MutexGuard<'static, HashSet<PathBuf>> {
    static CLAIMED: LazyLock<Mutex<HashSet<PathBuf>>> = LazyLock::new(Mutex::default);
    CLAIMED.lock().unwrap_or_else(PoisonError::into_inner)
}

fn free_name(path: &Path) -> Option<PathBuf> {
    if !path.exists() {
        return Some(path.to_path_buf());
    }

    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let ext = path.extension().unwrap_or_default().to_string_lossy();
    (1..=9999)
        .map(|n| path.with_file_name(format!("{stem} ({n}).{ext}")))
        .find(|p| !p.exists())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::temp;

    #[test]
    fn keeps_both_files_when_the_name_is_taken() {
        let dir = temp("names");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("song.mp3");
        fs::write(&path, "first").unwrap();

        let saved = write_to(&path, false, |part| Ok(fs::write(part, "second")?)).unwrap();
        let failed = write_to(&path, false, |_| Err("broken".into()));

        assert_eq!(saved, dir.join("song (1).mp3"));
        assert_eq!(fs::read_to_string(&path).unwrap(), "first");
        assert_eq!(fs::read_to_string(&saved).unwrap(), "second");
        assert!(failed.is_err());
        assert_eq!(fs::read_dir(&*dir).unwrap().count(), 2);
    }
}
