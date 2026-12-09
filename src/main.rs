//! DiskScope binary entry point.

use clap::Parser;
use diskscope::cli::{run, Cli};

fn main() {
    let cli = Cli::parse();
    std::process::exit(run(cli));
}
