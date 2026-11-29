use clap::{Parser, Subcommand, ValueEnum};
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(name = "satak", version, about = "Star Trail Astrophotography Kit")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Blend a sequence of images into a star-trail image.
    Stack {
        /// Images, directories, ZIP files, or 7z files.
        #[arg(required = true, value_name = "INPUTS")]
        inputs: Vec<PathBuf>,
        /// Destination image file.
        #[arg(short, long, value_name = "FILE")]
        output: PathBuf,
        /// Blending algorithm.
        #[arg(long, value_enum, default_value_t = BlendMode::Lighten)]
        mode: BlendMode,
        /// Per-frame decay for comet mode, in (0, 1].
        #[arg(long, default_value_t = 0.95)]
        decay: f32,
        /// JPEG quality, from 1 to 100.
        #[arg(long, default_value_t = 95)]
        quality: u8,
        /// Password for encrypted ZIP or 7z entries.
        #[arg(long)]
        password: Option<String>,
        /// Warn and skip individual unreadable or mismatched frames.
        #[arg(long)]
        skip_errors: bool,
    },
    /// Generate synthetic PNG frames for trying the stacker.
    TestGen {
        #[arg(long, default_value = "./test_frames")]
        out_dir: PathBuf,
        #[arg(long, default_value_t = 30)]
        frames: usize,
        #[arg(long, default_value_t = 1280)]
        width: u32,
        #[arg(long, default_value_t = 720)]
        height: u32,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
pub enum BlendMode {
    Lighten,
    Comet,
}
