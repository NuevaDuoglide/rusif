use std::{collections::HashSet, net::SocketAddr};

use crate::{
    error::ValidationError,
    models::{Resolver, ResolverInput, ScanConfig, ScanPlan},
};

pub const MAX_DOMAINS: usize = 10;
pub const MAX_RESOLVERS: usize = 4;
pub const MAX_ATTEMPTS: u32 = 10;
pub const MAX_JOBS: usize = 200;
pub const MAX_CONCURRENCY: usize = 8;
pub const MIN_TIMEOUT_MS: u64 = 100;
pub const MAX_TIMEOUT_MS: u64 = 5_000;
pub const OVERALL_BUDGET_MS: u64 = 90_000;

pub fn normalize_domain(raw: &str) -> Result<String, ValidationError> {
    let trimmed = raw.trim();
    let base = trimmed.strip_suffix('.').unwrap_or(trimmed);
    if base.is_empty() || base.len() > 253 {
        return Err(ValidationError::new(
            "domains",
            "domain length must be 1 through 253 bytes",
        ));
    }
    for label in base.split('.') {
        if label.is_empty()
            || label.len() > 63
            || !label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            || label.starts_with('-')
            || label.ends_with('-')
        {
            return Err(ValidationError::new(
                "domains",
                format!("invalid DNS hostname: {trimmed}"),
            ));
        }
    }
    Ok(format!("{}.", base.to_ascii_lowercase()))
}

pub fn parse_resolver(input: &ResolverInput) -> Result<Resolver, ValidationError> {
    let name = input.name.trim();
    if name.is_empty()
        || name.len() > 32
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(ValidationError::new(
            "resolvers",
            "resolver labels require 1–32 ASCII letters, digits, hyphens or underscores",
        ));
    }
    let endpoint = input.endpoint.trim().parse::<SocketAddr>().map_err(|_| {
        ValidationError::new("resolvers", "use a literal IP:PORT or [IPv6]:PORT endpoint")
    })?;
    let ip = endpoint.ip();
    let broadcast = matches!(ip, std::net::IpAddr::V4(v4) if v4.is_broadcast());
    if endpoint.port() == 0 || ip.is_unspecified() || ip.is_multicast() || broadcast {
        return Err(ValidationError::new(
            "resolvers",
            "resolver must be a unicast destination with a nonzero port",
        ));
    }
    Ok(Resolver {
        name: name.to_ascii_lowercase(),
        endpoint,
    })
}

pub fn build_plan(config: &ScanConfig) -> Result<ScanPlan, ValidationError> {
    let mut domain_set = HashSet::new();
    let mut domains = Vec::new();
    for item in &config.domains {
        if item.trim().is_empty() {
            continue;
        }
        let domain = normalize_domain(item)?;
        if domain_set.insert(domain.clone()) {
            domains.push(domain);
        }
    }
    if domains.is_empty() || domains.len() > MAX_DOMAINS {
        return Err(ValidationError::new(
            "domains",
            format!("provide 1 through {MAX_DOMAINS} unique domains"),
        ));
    }

    if config.resolvers.is_empty() || config.resolvers.len() > MAX_RESOLVERS {
        return Err(ValidationError::new(
            "resolvers",
            format!("choose 1 through {MAX_RESOLVERS} resolvers"),
        ));
    }
    let mut labels = HashSet::new();
    let mut endpoints = HashSet::new();
    let mut resolvers = Vec::new();
    for item in &config.resolvers {
        let resolver = parse_resolver(item)?;
        if !labels.insert(resolver.name.clone()) || !endpoints.insert(resolver.endpoint) {
            return Err(ValidationError::new(
                "resolvers",
                "resolver labels and endpoints must be unique",
            ));
        }
        resolvers.push(resolver);
    }

    let mut seen_types = HashSet::new();
    let qtypes: Vec<_> = config
        .qtypes
        .iter()
        .copied()
        .filter(|qtype| seen_types.insert(*qtype))
        .collect();
    if qtypes.is_empty() {
        return Err(ValidationError::new("qtypes", "choose A or AAAA"));
    }
    if !(1..=MAX_ATTEMPTS).contains(&config.attempts) {
        return Err(ValidationError::new(
            "attempts",
            format!("enter 1 through {MAX_ATTEMPTS} attempts"),
        ));
    }
    if !(MIN_TIMEOUT_MS..=MAX_TIMEOUT_MS).contains(&config.timeout_ms) {
        return Err(ValidationError::new(
            "timeout_ms",
            format!("enter {MIN_TIMEOUT_MS} through {MAX_TIMEOUT_MS} milliseconds"),
        ));
    }
    if !(1..=MAX_CONCURRENCY).contains(&config.concurrency) {
        return Err(ValidationError::new(
            "concurrency",
            format!("enter 1 through {MAX_CONCURRENCY} concurrent attempts"),
        ));
    }
    let planned_attempts =
        domains.len() * resolvers.len() * qtypes.len() * config.attempts as usize;
    if planned_attempts > MAX_JOBS {
        return Err(ValidationError::new(
            "workload",
            format!("scan exceeds the {MAX_JOBS}-attempt limit"),
        ));
    }

    Ok(ScanPlan {
        stage: 1,
        dry_run: true,
        domains,
        resolvers,
        qtypes,
        attempts: config.attempts,
        timeout_ms: config.timeout_ms,
        concurrency: config.concurrency,
        transport: config.transport,
        planned_attempts,
        overall_budget_ms: OVERALL_BUDGET_MS,
    })
}
