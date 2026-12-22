//! Stage 4: execute a validated JSON scan config and print actual observations.
use std::{fs, path::PathBuf, process::ExitCode};

use anyhow::{Context, Result};
use clap::Parser;
use rusif::{
    config::OVERALL_BUDGET_MS,
    engine::{
        consistency::compare,
        metrics::summarize,
        scheduler::{run_scan_with_budget, ScanStatus},
    },
    models::ScanConfig,
};
use serde_json::json;

#[derive(Debug, Parser)]
#[command(about = "Rusif Stage 4: bounded multi-resolver scan")]
struct Args {
    /// JSON file containing explicit resolver endpoints.
    #[arg(long)]
    config: PathBuf,
    /// Optional shorter experimental budget; maximum 90 seconds.
    #[arg(long, default_value_t = OVERALL_BUDGET_MS)]
    budget_ms: u64,
}

#[tokio::main]
async fn main() -> Result<ExitCode> {
    let args = Args::parse();
    let bytes = fs::read(&args.config).context("cannot read scan config")?;
    let config: ScanConfig = serde_json::from_slice(&bytes).context("invalid scan JSON")?;
    let run = run_scan_with_budget(&config, args.budget_ms).await?;
    let exit = if run.status == ScanStatus::Complete {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(2)
    };
    let summaries = summarize(&run);
    let comparisons = compare(&run);
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "stage": 4,
            "schema_version": 1,
            "run": run,
            "resolver_summaries": summaries,
            "comparisons": comparisons,
            "notes": [
                "Complete means all planned attempts finished, not that all DNS replies succeeded.",
                "Valid negative DNS replies count in reply rate; addresses require NOERROR and observed addresses.",
                "Latency includes complete logical replies only, including TCP fallback.",
                "Signature differences are observations; CDN, cache and geography may legitimately differ."
            ]
        }))?
    );
    Ok(exit)
}
