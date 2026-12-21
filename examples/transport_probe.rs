//! Single actual DNS query using the Stage 3 transport. Explicit resolver only.
use std::{net::SocketAddr, process::ExitCode, time::Duration};

use anyhow::Result;
use clap::{Parser, ValueEnum};
use rusif::{
    dns::{packet::build_query, transport::execute},
    models::{QueryOutcome, QueryType, Transport},
};
use serde_json::json;

#[derive(Debug, Clone, Copy, ValueEnum)]
enum Qtype {
    A,
    Aaaa,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum Mode {
    Auto,
    Udp,
    Tcp,
}

#[derive(Debug, Parser)]
#[command(about = "Rusif Stage 3: single explicit DNS transport probe")]
struct Args {
    #[arg(long, default_value = "example.com")]
    domain: String,
    #[arg(long, value_enum, ignore_case = true, default_value = "a")]
    qtype: Qtype,
    /// Literal IP:PORT, e.g. 127.0.0.1:53535 or [::1]:53535.
    #[arg(long)]
    resolver: SocketAddr,
    #[arg(long, value_enum, default_value = "auto")]
    mode: Mode,
    #[arg(long, default_value_t = 2000, value_parser = clap::value_parser!(u64).range(100..=5000))]
    timeout_ms: u64,
}

#[tokio::main]
async fn main() -> Result<ExitCode> {
    let args = Args::parse();
    let qtype = match args.qtype {
        Qtype::A => QueryType::A,
        Qtype::Aaaa => QueryType::Aaaa,
    };
    let mode = match args.mode {
        Mode::Auto => Transport::Auto,
        Mode::Udp => Transport::Udp,
        Mode::Tcp => Transport::Tcp,
    };
    let query = build_query(&args.domain, qtype)?;
    let result = execute(
        &query,
        args.resolver,
        mode,
        Duration::from_millis(args.timeout_ms),
    )
    .await?;
    let exit = if result.outcome == QueryOutcome::Response {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(2)
    };
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "stage": 3,
            "mode": "single_explicit_probe",
            "network_io": true,
            "measurement_vantage_point": "local_rust_process",
            "attempt": result,
        }))?
    );
    Ok(exit)
}
