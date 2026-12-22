use std::{fs, net::Ipv4Addr, process::ExitCode};

use anyhow::{Context, Result};
use clap::Parser;
use rusif::{
    api::router,
    cli::{Cli, Command},
    config::build_plan,
    models::ScanConfig,
};
use tokio::net::TcpListener;

async fn shutdown_signal() {
    if let Err(err) = tokio::signal::ctrl_c().await {
        eprintln!("Cannot register Ctrl+C handler: {err}");
    }
}

async fn run() -> Result<()> {
    match Cli::parse().command {
        Command::Serve { port } => {
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))
                .await
                .with_context(|| format!("cannot bind local port {port}"))?;
            println!(
                "Rusif {} | Local DNS diagnostics",
                env!("CARGO_PKG_VERSION")
            );
            println!("Open http://127.0.0.1:{port}");
            println!("Local scan API enabled. Dashboard, analytics and CSV ready. Ctrl+C to stop.");
            axum::serve(listener, router(port))
                .with_graceful_shutdown(shutdown_signal())
                .await?;
        }
        Command::Plan { config } => {
            let text = fs::read_to_string(&config)
                .with_context(|| format!("cannot read {}", config.display()))?;
            let input: ScanConfig = serde_json::from_str(&text).context("invalid JSON config")?;
            println!("{}", serde_json::to_string_pretty(&build_plan(&input)?)?);
        }
    }
    Ok(())
}

#[tokio::main]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err:#}");
            ExitCode::from(2)
        }
    }
}
