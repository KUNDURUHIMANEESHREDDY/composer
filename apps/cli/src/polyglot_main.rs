use std::{error::Error, fs, path::PathBuf};

use clap::Parser;
use composer_integration::{PolyglotOptions, compose_verified_polyglot};

const MAX_SPEC_BYTES: u64 = 1024 * 1024;

#[derive(Debug, Parser)]
#[command(
    name = "composer-polyglot",
    about = "Compose reviewed cross-language Feature Capsules through verified offline process contracts"
)]
struct Cli {
    /// JSON file containing PolyglotOptions.
    #[arg(long)]
    spec: PathBuf,
}

fn main() {
    if let Err(error) = run() {
        eprintln!("composer-polyglot: {error}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), Box<dyn Error>> {
    let cli = Cli::parse();
    let metadata = fs::symlink_metadata(&cli.spec)?;
    if !metadata.file_type().is_file() || metadata.file_type().is_symlink() {
        return Err("spec must be a regular, non-symlink JSON file".into());
    }
    if metadata.len() > MAX_SPEC_BYTES {
        return Err("spec exceeds the 1 MiB limit".into());
    }

    let options: PolyglotOptions = serde_json::from_slice(&fs::read(&cli.spec)?)?;
    let result = compose_verified_polyglot(&options)?;
    println!("{}", serde_json::to_string_pretty(&result)?);
    Ok(())
}
