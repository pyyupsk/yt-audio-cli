use std::error::Error;
use std::fs::File;
use std::io::{BufWriter, Write, copy};
use std::path::Path;

use ureq::Agent;

use crate::youtube::USER_AGENT;

// YouTube throttles single requests for a whole stream, so read it in ranges.
const CHUNK: u64 = 10_000_000;

pub fn fetch(agent: &Agent, url: &str, size: u64, path: &Path) -> Result<(), Box<dyn Error>> {
    let mut file = BufWriter::new(File::create(path)?);
    let mut at = 0;
    while at < size {
        let end = (at + CHUNK).min(size) - 1;
        let mut response = agent
            .get(format!("{url}&range={at}-{end}"))
            .header("User-Agent", USER_AGENT)
            .call()?;

        let read = copy(&mut response.body_mut().as_reader(), &mut file)?;
        if read == 0 {
            return Err("download stopped before the end of the stream".into());
        }
        at += read;
    }
    file.flush()?;

    Ok(())
}
