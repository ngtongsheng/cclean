use clap::Parser;

/// Finds and clears the files that fill a Windows drive.
#[derive(Debug, Parser)]
#[command(name = "cclean", version, arg_required_else_help = true)]
struct Cli {}

fn main() {
    Cli::parse();
}
