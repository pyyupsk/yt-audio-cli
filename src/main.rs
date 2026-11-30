mod mp4;
mod webm;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;

/// Save audio from YouTube.
#[derive(Parser)]
#[command(version)]
struct Cli {
    /// WebM file with Opus audio, or M4A file with AAC audio.
    input: PathBuf,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let ext = cli.input.extension().and_then(|e| e.to_str());

    let (output, result) = match ext {
        Some("webm") => {
            let output = cli.input.with_extension("opus");
            let result = webm::to_opus(&cli.input, &output);
            (output, result)
        }
        Some("m4a") => {
            let output = cli.input.with_extension("aac");
            let result = mp4::to_aac(&cli.input, &output);
            (output, result)
        }
        _ => (
            cli.input.clone(),
            Err("input must be a .webm or .m4a file".into()),
        ),
    };

    if let Err(e) = result {
        eprintln!("error: {e}");
        return ExitCode::FAILURE;
    }

    println!("{}", output.display());
    ExitCode::SUCCESS
}
