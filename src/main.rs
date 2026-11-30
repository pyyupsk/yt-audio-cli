mod webm;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;

/// Save audio from YouTube.
#[derive(Parser)]
#[command(version)]
struct Cli {
    /// WebM file with Opus audio.
    input: PathBuf,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let output = cli.input.with_extension("opus");

    if let Err(e) = webm::to_opus(&cli.input, &output) {
        eprintln!("error: {e}");
        return ExitCode::FAILURE;
    }

    println!("{}", output.display());
    ExitCode::SUCCESS
}
