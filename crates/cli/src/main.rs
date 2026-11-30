use clap::Parser;

/// Watch folders in your home directory and get notified about new files.
#[derive(Parser)]
#[command(name = "homekeeper", version)]
struct Cli {}

fn main() {
    Cli::parse();
}
