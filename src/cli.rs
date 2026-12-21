use std::path::PathBuf;

use clap::{Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(
    name = "rusif",
    version,
    about = "Local-first DNS reliability and Internet diagnostics"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Start the local browser interface on 127.0.0.1.
    Serve {
        #[arg(long, default_value_t = 8080, value_parser = clap::value_parser!(u16).range(1..))]
        port: u16,
    },
    /// Validate a JSON scan configuration without sending DNS packets.
    Plan {
        #[arg(long, value_name = "FILE")]
        config: PathBuf,
    },
}
