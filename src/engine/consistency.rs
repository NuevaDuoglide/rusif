//! Conservative comparison of observed reply signatures. Differences are
//! observations, not proof of hijacking, filtering or DNS misconfiguration.

use crate::{
    engine::scheduler::{SampleStatus, ScanRun},
    models::{QueryOutcome, QueryType, Resolver},
};
use serde::Serialize;
use std::collections::BTreeSet;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct ReplySignature {
    pub rcode: u16,
    pub addresses: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ResolverObservation {
    pub resolver: Resolver,
    pub complete_replies: usize,
    pub signatures: Vec<ReplySignature>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ComparisonStatus {
    Consistent,
    Different,
    InsufficientData,
}

#[derive(Debug, Clone, Serialize)]
pub struct Comparison {
    pub domain: String,
    pub qtype: QueryType,
    pub status: ComparisonStatus,
    pub comparable_resolvers: usize,
    pub planned_resolvers: usize,
    pub full_resolver_coverage: bool,
    pub resolvers: Vec<ResolverObservation>,
}

pub fn compare(run: &ScanRun) -> Vec<Comparison> {
    let mut comparisons = Vec::new();
    for domain in &run.plan.domains {
        for &qtype in &run.plan.qtypes {
            let mut observations = Vec::new();
            let mut all_sets = BTreeSet::new();
            for resolver in &run.plan.resolvers {
                let mut set = BTreeSet::new();
                let mut complete_replies = 0;
                for sample in run.samples.iter().filter(|s| {
                    s.job.domain == *domain
                        && s.job.qtype == qtype
                        && s.job.resolver == *resolver
                        && s.status == SampleStatus::Completed
                }) {
                    let Some(attempt) = &sample.attempt else {
                        continue;
                    };
                    if attempt.outcome != QueryOutcome::Response {
                        continue;
                    }
                    let Some(response) = &attempt.response else {
                        continue;
                    };
                    complete_replies += 1;
                    // Negative RCODEs are compared by RCODE only. For NOERROR,
                    // compare observed address sets, not TTL or answer ordering.
                    let mut addresses = if response.rcode == 0 {
                        response.observed_addresses.clone()
                    } else {
                        Vec::new()
                    };
                    addresses.sort_unstable();
                    addresses.dedup();
                    set.insert(ReplySignature {
                        rcode: response.rcode,
                        addresses,
                    });
                }
                if !set.is_empty() {
                    all_sets.insert(set.clone());
                }
                observations.push(ResolverObservation {
                    resolver: resolver.clone(),
                    complete_replies,
                    signatures: set.into_iter().collect(),
                });
            }
            let comparable_resolvers = observations
                .iter()
                .filter(|r| r.complete_replies > 0)
                .count();
            let status = if comparable_resolvers < 2 {
                ComparisonStatus::InsufficientData
            } else if all_sets.len() == 1 {
                ComparisonStatus::Consistent
            } else {
                ComparisonStatus::Different
            };
            comparisons.push(Comparison {
                domain: domain.clone(),
                qtype,
                status,
                comparable_resolvers,
                planned_resolvers: run.plan.resolvers.len(),
                full_resolver_coverage: comparable_resolvers == run.plan.resolvers.len(),
                resolvers: observations,
            });
        }
    }
    comparisons
}
