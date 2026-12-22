//! Canonical Stage 5 report envelope with additive Stage 7 analytics/CSV link.
use serde::Serialize;

use crate::{
    engine::{
        consistency::{compare, Comparison},
        metrics::{summarize, ResolverSummary},
        scheduler::ScanRun,
    },
    report::analytics::{analyze, Analytics},
};

#[derive(Debug, Clone, Serialize)]
pub struct ScanReport {
    /// Keep the existing API stage/schema for backward compatibility.
    pub stage: u8,
    pub schema_version: u8,
    pub report_id: String,
    pub report_url: String,
    pub csv_url: String,
    pub run: ScanRun,
    pub resolver_summaries: Vec<ResolverSummary>,
    pub comparisons: Vec<Comparison>,
    pub analytics: Analytics,
}

pub fn build_report(run: ScanRun, report_id: String) -> ScanReport {
    let resolver_summaries = summarize(&run);
    let comparisons = compare(&run);
    let analytics = analyze(&run, &comparisons);
    ScanReport {
        stage: 5,
        schema_version: 1,
        report_url: format!("/api/v1/scans/{report_id}/report.json"),
        csv_url: format!("/api/v1/scans/{report_id}/samples.csv"),
        report_id,
        run,
        resolver_summaries,
        comparisons,
        analytics,
    }
}
