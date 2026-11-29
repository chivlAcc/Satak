mod cli;
mod dng;
mod generator;
mod input;
mod stacker;

use anyhow::{Context, Result};
use clap::Parser;
use cli::{Cli, Command};
use std::{fs, path::Path};

fn main() {
    if let Err(error) = run() {
        eprintln!("satak: {error:#}");
        std::process::exit(2);
    }
}

fn run() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Command::Stack { inputs, output, mode, decay, quality, password, skip_errors } => {
            anyhow::ensure!(decay.is_finite() && decay > 0.0 && decay <= 1.0, "--decay must be finite and in (0, 1]");
            anyhow::ensure!((1..=100).contains(&quality), "--quality must be in 1..=100");
            validate_output_parent(&output)?;
            // Validate extension before potentially expensive input scanning.
            stacker::validate_output(&output)?;
            let found = input::discover(&inputs, password.as_deref())?;
            stacker::stack(&found.frames, &output, mode, decay, quality, skip_errors)
        }
        Command::TestGen { out_dir, frames, width, height } => generator::generate(&out_dir, frames, width, height),
    }
}

fn validate_output_parent(path: &Path) -> Result<()> {
    let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    fs::create_dir_all(parent).with_context(|| format!("cannot create output directory {}; check path permissions and available disk space", parent.display()))?;
    anyhow::ensure!(!path.exists() || path.is_file(), "output path {} exists but is not a regular file", path.display());
    Ok(())
}
