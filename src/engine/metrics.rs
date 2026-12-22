//! Preliminary, reproducible resolver summaries from Stage 4 samples.
//! Negative DNS replies count as valid replies, not successful address answers.

use serde::Serialize;
use std::collections::BTreeMap;

use crate::{
    dns::transport::FailureKind,
    engine::scheduler::{SampleStatus, ScanRun},
    models::{QueryOutcome, Resolver},
};

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LatencySummary {
    pub sample_size: usize,
    pub min_ms: f64,
    pub mean_ms: f64,
    pub p50_ms: f64,
    pub p95_ms: f64,
    pub max_ms: f64,
}

/// Ordinary median; P95 is nearest rank (ceil(0.95*n)).
pub fn latency_summary(values: &[f64]) -> Option<LatencySummary> {
    if values.is_empty() || values.iter().any(|v| !v.is_finite() || *v < 0.0) {
        return None;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let n = sorted.len();
    let p50_ms = if n.is_multiple_of(2) {
        (sorted[n / 2 - 1] + sorted[n / 2]) / 2.0
    } else {
        sorted[n / 2]
    };
    let p95_index = (95 * n).div_ceil(100) - 1;
    Some(LatencySummary {
        sample_size: n,
        min_ms: sorted[0],
        mean_ms: sorted.iter().sum::<f64>() / n as f64,
        p50_ms,
        p95_ms: sorted[p95_index],
        max_ms: sorted[n - 1],
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct ResolverSummary {
    pub resolver: Resolver,
    pub planned: usize,
    pub completed: usize,
    pub not_started: usize,
    pub budget_cancelled: usize,
    pub engine_errors: usize,
    pub valid_replies: usize,
    pub address_replies: usize,
    pub timeouts: usize,
    pub network_errors: usize,
    pub invalid_responses: usize,
    pub truncated: usize,
    pub fallback_failures: usize,
    pub fallback_timeouts: usize,
    pub tcp_fallbacks: usize,
    /// Percentages are over completed attempts, not over planned jobs.
    pub reply_rate_pct: Option<f64>,
    pub timeout_rate_pct: Option<f64>,
    pub latency: Option<LatencySummary>,
    pub rcodes: BTreeMap<String, usize>,
}

fn percentage(n: usize, d: usize) -> Option<f64> {
    (d != 0).then(|| 100.0 * n as f64 / d as f64)
}

pub fn summarize(run: &ScanRun) -> Vec<ResolverSummary> {
    run.plan
        .resolvers
        .iter()
        .map(|resolver| {
            let mut s = ResolverSummary {
                resolver: resolver.clone(),
                planned: 0,
                completed: 0,
                not_started: 0,
                budget_cancelled: 0,
                engine_errors: 0,
                valid_replies: 0,
                address_replies: 0,
                timeouts: 0,
                network_errors: 0,
                invalid_responses: 0,
                truncated: 0,
                fallback_failures: 0,
                fallback_timeouts: 0,
                tcp_fallbacks: 0,
                reply_rate_pct: None,
                timeout_rate_pct: None,
                latency: None,
                rcodes: BTreeMap::new(),
            };
            let mut latencies = Vec::new();
            for sample in run
                .samples
                .iter()
                .filter(|sample| sample.job.resolver == *resolver)
            {
                s.planned += 1;
                match sample.status {
                    SampleStatus::NotStarted => {
                        s.not_started += 1;
                        continue;
                    }
                    SampleStatus::BudgetCancelled => {
                        s.budget_cancelled += 1;
                        continue;
                    }
                    SampleStatus::EngineError => {
                        s.engine_errors += 1;
                        continue;
                    }
                    SampleStatus::Completed => s.completed += 1,
                }
                let Some(attempt) = &sample.attempt else {
                    continue;
                };
                if attempt.tcp_fallback {
                    s.tcp_fallbacks += 1;
                }
                match attempt.outcome {
                    QueryOutcome::Response => {
                        if let Some(response) = &attempt.response {
                            s.valid_replies += 1;
                            latencies.push(attempt.elapsed_ms);
                            *s.rcodes.entry(response.rcode_name.clone()).or_insert(0) += 1;
                            if response.rcode == 0 && !response.observed_addresses.is_empty() {
                                s.address_replies += 1;
                            }
                        }
                    }
                    QueryOutcome::Timeout => s.timeouts += 1,
                    QueryOutcome::NetworkError => s.network_errors += 1,
                    QueryOutcome::InvalidResponse => s.invalid_responses += 1,
                    QueryOutcome::Truncated => s.truncated += 1,
                    QueryOutcome::TcpFallbackFailed => {
                        s.fallback_failures += 1;
                        if attempt
                            .failure
                            .as_ref()
                            .is_some_and(|failure| failure.kind == FailureKind::Timeout)
                        {
                            s.fallback_timeouts += 1;
                        }
                    }
                }
            }
            s.reply_rate_pct = percentage(s.valid_replies, s.completed);
            s.timeout_rate_pct = percentage(s.timeouts + s.fallback_timeouts, s.completed);
            s.latency = latency_summary(&latencies);
            s
        })
        .collect()
}
