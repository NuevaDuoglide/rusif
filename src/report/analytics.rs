//! Additive diagnostics derived from the same immutable Stage 4 run.
//! Each planned job contributes to exactly one outcome bucket.
use std::collections::BTreeMap;

use serde::Serialize;

use crate::{
    dns::transport::FailureKind,
    engine::{
        consistency::{Comparison, ComparisonStatus},
        metrics::{latency_summary, LatencySummary},
        scheduler::{SampleStatus, ScanRun, ScheduledSample},
    },
    models::{QueryOutcome, QueryType, Resolver},
};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct OutcomeBreakdown {
    pub noerror_address: usize,
    pub noerror_empty: usize,
    pub nonzero_rcode: usize,
    pub timeout: usize,
    pub network_error: usize,
    pub invalid_response: usize,
    pub truncated: usize,
    pub tcp_fallback_failed: usize,
    pub budget_cancelled: usize,
    pub not_started: usize,
    pub engine_error: usize,
    /// Defensive classification for incomplete internal evidence, not a DNS fault.
    pub missing_evidence: usize,
}

impl OutcomeBreakdown {
    pub fn total(&self) -> usize {
        self.noerror_address
            + self.noerror_empty
            + self.nonzero_rcode
            + self.timeout
            + self.network_error
            + self.invalid_response
            + self.truncated
            + self.tcp_fallback_failed
            + self.budget_cancelled
            + self.not_started
            + self.engine_error
            + self.missing_evidence
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ExtendedLatency {
    #[serde(flatten)]
    pub basic: LatencySummary,
    /// Population dispersion for this observed set, not packet jitter.
    pub population_stddev_ms: f64,
    pub range_ms: f64,
}

pub fn extended_latency(values: &[f64]) -> Option<ExtendedLatency> {
    let basic = latency_summary(values)?;
    let variance = values
        .iter()
        .map(|v| (v - basic.mean_ms).powi(2))
        .sum::<f64>()
        / values.len() as f64;
    let range_ms = basic.max_ms - basic.min_ms;
    Some(ExtendedLatency {
        basic,
        population_stddev_ms: variance.sqrt(),
        range_ms,
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct Breakdown {
    pub planned: usize,
    pub completed: usize,
    pub valid_replies: usize,
    pub address_replies: usize,
    /// Completed-attempt denominators; null if none completed.
    pub reply_rate_pct: Option<f64>,
    pub address_yield_pct: Option<f64>,
    pub timeout_rate_pct: Option<f64>,
    pub outcomes: OutcomeBreakdown,
    /// Subsets/overlays, not extra outcome buckets.
    pub tcp_fallbacks: usize,
    pub fallback_timeouts: usize,
    pub rcodes: BTreeMap<String, usize>,
    pub latency: Option<ExtendedLatency>,
}

fn percentage(n: usize, d: usize) -> Option<f64> {
    (d != 0).then(|| 100.0 * n as f64 / d as f64)
}

/// Aggregate in one pass, keeping valid negative DNS replies separate from
/// addresses, network errors, and scan-budget decisions.
pub fn breakdown<'a>(samples: impl IntoIterator<Item = &'a ScheduledSample>) -> Breakdown {
    let mut planned = 0;
    let mut completed = 0;
    let mut outcomes = OutcomeBreakdown::default();
    let mut tcp_fallbacks = 0;
    let mut fallback_timeouts = 0;
    let mut rcodes = BTreeMap::new();
    let mut latencies = Vec::new();
    for s in samples {
        planned += 1;
        match s.status {
            SampleStatus::NotStarted => {
                outcomes.not_started += 1;
                continue;
            }
            SampleStatus::BudgetCancelled => {
                outcomes.budget_cancelled += 1;
                continue;
            }
            SampleStatus::EngineError => {
                outcomes.engine_error += 1;
                continue;
            }
            SampleStatus::Completed => completed += 1,
        }
        let Some(a) = &s.attempt else {
            outcomes.missing_evidence += 1;
            continue;
        };
        if a.tcp_fallback {
            tcp_fallbacks += 1;
        }
        match a.outcome {
            QueryOutcome::Response => {
                let Some(response) = &a.response else {
                    outcomes.missing_evidence += 1;
                    continue;
                };
                *rcodes.entry(response.rcode_name.clone()).or_insert(0) += 1;
                latencies.push(a.elapsed_ms);
                if response.rcode != 0 {
                    outcomes.nonzero_rcode += 1;
                } else if response.observed_addresses.is_empty() {
                    outcomes.noerror_empty += 1;
                } else {
                    outcomes.noerror_address += 1;
                }
            }
            QueryOutcome::Timeout => outcomes.timeout += 1,
            QueryOutcome::NetworkError => outcomes.network_error += 1,
            QueryOutcome::InvalidResponse => outcomes.invalid_response += 1,
            QueryOutcome::Truncated => outcomes.truncated += 1,
            QueryOutcome::TcpFallbackFailed => {
                outcomes.tcp_fallback_failed += 1;
                if a.failure
                    .as_ref()
                    .is_some_and(|f| f.kind == FailureKind::Timeout)
                {
                    fallback_timeouts += 1;
                }
            }
        }
    }
    let valid_replies = outcomes.noerror_address + outcomes.noerror_empty + outcomes.nonzero_rcode;
    let address_replies = outcomes.noerror_address;
    Breakdown {
        planned,
        completed,
        valid_replies,
        address_replies,
        reply_rate_pct: percentage(valid_replies, completed),
        address_yield_pct: percentage(address_replies, completed),
        timeout_rate_pct: percentage(outcomes.timeout + fallback_timeouts, completed),
        outcomes,
        tcp_fallbacks,
        fallback_timeouts,
        rcodes,
        latency: extended_latency(&latencies),
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ResolverAnalytics {
    pub resolver: Resolver,
    pub breakdown: Breakdown,
}

#[derive(Debug, Clone, Serialize)]
pub struct QueryAnalytics {
    pub domain: String,
    pub qtype: QueryType,
    /// Pooled over selected resolvers (not a resolver ranking).
    pub breakdown: Breakdown,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ComparisonOverview {
    pub groups: usize,
    pub consistent: usize,
    pub different: usize,
    pub insufficient_data: usize,
    pub full_coverage_groups: usize,
    /// Resolver/group pairs with more than one observed signature.
    pub variable_resolver_groups: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct Analytics {
    pub analytics_version: u8,
    pub overall: Breakdown,
    pub per_resolver: Vec<ResolverAnalytics>,
    pub per_query: Vec<QueryAnalytics>,
    pub comparison_overview: ComparisonOverview,
}

pub fn analyze(run: &ScanRun, comparisons: &[Comparison]) -> Analytics {
    let overall = breakdown(&run.samples);
    let per_resolver = run
        .plan
        .resolvers
        .iter()
        .map(|resolver| ResolverAnalytics {
            resolver: resolver.clone(),
            breakdown: breakdown(run.samples.iter().filter(|s| s.job.resolver == *resolver)),
        })
        .collect();
    let mut per_query = Vec::new();
    for domain in &run.plan.domains {
        for &qtype in &run.plan.qtypes {
            per_query.push(QueryAnalytics {
                domain: domain.clone(),
                qtype,
                breakdown: breakdown(
                    run.samples
                        .iter()
                        .filter(|s| s.job.domain == *domain && s.job.qtype == qtype),
                ),
            });
        }
    }
    let mut overview = ComparisonOverview {
        groups: comparisons.len(),
        ..ComparisonOverview::default()
    };
    for comparison in comparisons {
        match comparison.status {
            ComparisonStatus::Consistent => overview.consistent += 1,
            ComparisonStatus::Different => overview.different += 1,
            ComparisonStatus::InsufficientData => overview.insufficient_data += 1,
        }
        if comparison.full_resolver_coverage {
            overview.full_coverage_groups += 1;
        }
        overview.variable_resolver_groups += comparison
            .resolvers
            .iter()
            .filter(|r| r.signatures.len() > 1)
            .count();
    }
    Analytics {
        analytics_version: 1,
        overall,
        per_resolver,
        per_query,
        comparison_overview: overview,
    }
}
