use std::error::Error;
use std::process;
use std::sync::atomic::{AtomicBool, Ordering};

static STOP: AtomicBool = AtomicBool::new(false);

/// The first Ctrl-C lets running jobs clean up their files. The second one exits at once.
pub fn listen() {
    let _ = ctrlc::set_handler(|| {
        if STOP.swap(true, Ordering::Relaxed) {
            process::exit(130);
        }
    });
}

pub fn requested() -> bool {
    STOP.load(Ordering::Relaxed)
}

pub fn check() -> Result<(), Box<dyn Error>> {
    if requested() {
        return Err("stopped by Ctrl-C".into());
    }
    Ok(())
}
