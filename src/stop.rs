use std::error::Error;
use std::fmt;
use std::process;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

static STOP: AtomicBool = AtomicBool::new(false);

/// The error every long loop returns after Ctrl-C, so callers can tell it from a real failure.
#[derive(Debug)]
pub struct Stopped;

impl fmt::Display for Stopped {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("stopped by Ctrl-C")
    }
}

impl Error for Stopped {}

/// The first Ctrl-C lets running jobs clean up their files. The second one exits at once.
pub fn listen() -> Result<(), ctrlc::Error> {
    ctrlc::set_handler(|| {
        if STOP.swap(true, Ordering::Relaxed) {
            process::exit(130);
        }
    })
}

pub fn requested() -> bool {
    STOP.load(Ordering::Relaxed)
}

pub fn check() -> Result<(), Box<dyn Error>> {
    if requested() {
        return Err(Box::new(Stopped));
    }
    Ok(())
}

/// Like `thread::sleep`, but returns early after Ctrl-C.
pub fn sleep(duration: Duration) {
    let end = Instant::now() + duration;
    while !requested() {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return;
        }
        thread::sleep(left.min(Duration::from_millis(100)));
    }
}
