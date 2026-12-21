use std::net::SocketAddr;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum QueryType {
    A,
    Aaaa,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Transport {
    Auto,
    Udp,
    Tcp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResolverInput {
    pub name: String,
    pub endpoint: String,
}

/// Raw request input from the web API or CLI JSON file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScanConfig {
    pub domains: Vec<String>,
    pub resolvers: Vec<ResolverInput>,
    pub qtypes: Vec<QueryType>,
    pub attempts: u32,
    pub timeout_ms: u64,
    pub concurrency: usize,
    pub transport: Transport,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Resolver {
    pub name: String,
    pub endpoint: SocketAddr,
}

/// Stage 1 creates a plan, never actual measurements.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanPlan {
    pub stage: u8,
    pub dry_run: bool,
    pub domains: Vec<String>,
    pub resolvers: Vec<Resolver>,
    pub qtypes: Vec<QueryType>,
    pub attempts: u32,
    pub timeout_ms: u64,
    pub concurrency: usize,
    pub transport: Transport,
    pub planned_attempts: usize,
    pub overall_budget_ms: u64,
}

/// Identity of a future logical DNS attempt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueryJob {
    pub domain: String,
    pub resolver: Resolver,
    pub qtype: QueryType,
    pub attempt: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QueryOutcome {
    Response,
    Timeout,
    NetworkError,
    InvalidResponse,
    Truncated,
    TcpFallbackFailed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TransportUsed {
    Udp,
    Tcp,
}

/// Future transport measurement contract. Not populated in Stage 1.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DnsSample {
    pub job: QueryJob,
    pub timestamp_utc: String,
    pub initial_transport: TransportUsed,
    pub final_transport: Option<TransportUsed>,
    pub elapsed_ms: f64,
    pub outcome: QueryOutcome,
    pub rcode: Option<String>,
    pub answers: Vec<String>,
    pub tcp_fallback: bool,
    pub error: Option<String>,
}
