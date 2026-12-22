use std::{net::SocketAddr, time::Duration};

use rusif::{
    config::{MAX_JOBS, OVERALL_BUDGET_MS},
    engine::{
        consistency::{compare, ComparisonStatus},
        metrics::{latency_summary, summarize},
        scheduler::{
            plan_jobs, run_scan, run_scan_with_budget, SampleStatus, ScanError, ScanStatus,
            RESOLVER_PAUSE_MS,
        },
    },
    models::{QueryOutcome, QueryType, ResolverInput, ScanConfig, Transport},
};
use tokio::{net::UdpSocket, task::JoinHandle, time::sleep};

#[derive(Clone, Copy)]
enum Reply {
    Full,
    Other,
    NxDomain,
    Silent,
    Truncated,
}

struct Fixture {
    endpoint: SocketAddr,
    task: JoinHandle<()>,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.task.abort();
    }
}

// Echo the exact question from the real Rust packet; no hardcoded TXID.
fn answer(query: &[u8], kind: Reply) -> Option<Vec<u8>> {
    if matches!(kind, Reply::Silent) {
        return None;
    }
    let qtype = u16::from_be_bytes([query[query.len() - 4], query[query.len() - 3]]);
    let mut bytes = query.to_vec();
    bytes[2..4].copy_from_slice(
        &match kind {
            Reply::NxDomain => 0x8183_u16,
            Reply::Truncated => 0x8380_u16,
            _ => 0x8180_u16,
        }
        .to_be_bytes(),
    );
    if matches!(kind, Reply::NxDomain | Reply::Truncated) {
        return Some(bytes);
    }
    bytes[6..8].copy_from_slice(&1_u16.to_be_bytes());
    bytes.extend_from_slice(&[0xc0, 0x0c]);
    bytes.extend_from_slice(&qtype.to_be_bytes());
    bytes.extend_from_slice(&1_u16.to_be_bytes());
    bytes.extend_from_slice(&300_u32.to_be_bytes());
    let suffix = if matches!(kind, Reply::Other) { 20 } else { 10 };
    match qtype {
        1 => {
            bytes.extend_from_slice(&4_u16.to_be_bytes());
            bytes.extend_from_slice(&[192, 0, 2, suffix]);
        }
        28 => {
            bytes.extend_from_slice(&16_u16.to_be_bytes());
            bytes
                .extend_from_slice(&[0x20, 1, 0x0d, 0xb8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, suffix]);
        }
        _ => unreachable!("fixture expects A/AAAA"),
    }
    Some(bytes)
}

async fn fixture(kind: Reply, delay_ms: u64) -> Fixture {
    let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let endpoint = socket.local_addr().unwrap();
    let task = tokio::spawn(async move {
        let mut buf = [0_u8; 512];
        loop {
            let (n, peer) = socket.recv_from(&mut buf).await.unwrap();
            if let Some(reply) = answer(&buf[..n], kind) {
                sleep(Duration::from_millis(delay_ms)).await;
                let _ = socket.send_to(&reply, peer).await;
            }
        }
    });
    Fixture { endpoint, task }
}

fn cfg(endpoints: &[SocketAddr]) -> ScanConfig {
    ScanConfig {
        domains: vec!["example.com".into()],
        resolvers: endpoints
            .iter()
            .enumerate()
            .map(|(i, ep)| ResolverInput {
                name: format!("r{}", i + 1),
                endpoint: ep.to_string(),
            })
            .collect(),
        qtypes: vec![QueryType::A],
        attempts: 2,
        timeout_ms: 1000,
        concurrency: 2,
        transport: Transport::Udp,
    }
}

fn dummy() -> ScanConfig {
    cfg(&[
        "127.0.0.1:53535".parse().unwrap(),
        "127.0.0.1:53536".parse().unwrap(),
    ])
}

#[test]
fn expands_cartesian_product_in_round_robin_order() {
    let mut c = dummy();
    c.domains.push("github.com".into());
    c.qtypes.push(QueryType::Aaaa);
    let jobs = plan_jobs(&c).unwrap();
    assert_eq!(jobs.len(), 16);
    assert_eq!(jobs[0].resolver.name, "r1");
    assert_eq!(jobs[1].resolver.name, "r2");
    assert_eq!(jobs[0].attempt, 1);
    assert_eq!(jobs[15].attempt, 2);
    assert_eq!(jobs[15].domain, "github.com.");
    assert_eq!(jobs[15].qtype, QueryType::Aaaa);
}

#[test]
fn deduplicates_domains_and_query_types_before_expansion() {
    let mut c = dummy();
    c.domains.push("EXAMPLE.COM.".into());
    c.qtypes.push(QueryType::A);
    assert_eq!(plan_jobs(&c).unwrap().len(), 4);
}

#[test]
fn rejects_over_limit_plan() {
    let mut c = dummy();
    c.domains = (0..10).map(|i| format!("d{i}.example")).collect();
    c.qtypes = vec![QueryType::A, QueryType::Aaaa];
    c.attempts = 6;
    assert!(c.domains.len() * c.resolvers.len() * c.qtypes.len() * c.attempts as usize > MAX_JOBS);
    assert!(plan_jobs(&c).is_err());
}

#[tokio::test]
async fn rejects_invalid_config_before_network_io() {
    let mut c = dummy();
    c.concurrency = 0;
    assert!(matches!(
        run_scan(&c).await,
        Err(ScanError::InvalidConfig(_))
    ));
}

#[tokio::test]
async fn rejects_unbounded_budget() {
    let c = dummy();
    assert!(matches!(
        run_scan_with_budget(&c, 0).await,
        Err(ScanError::InvalidBudget)
    ));
    assert!(matches!(
        run_scan_with_budget(&c, OVERALL_BUDGET_MS + 1).await,
        Err(ScanError::InvalidBudget)
    ));
}

#[test]
fn median_even_and_nearest_rank_p95() {
    let result = latency_summary(&[10.0, 40.0, 30.0, 20.0]).unwrap();
    assert_eq!(result.mean_ms, 25.0);
    assert_eq!(result.p50_ms, 25.0);
    assert_eq!(result.p95_ms, 40.0);
    assert_eq!(result.min_ms, 10.0);
    assert_eq!(result.max_ms, 40.0);
    assert_eq!(result.sample_size, 4);
}

#[test]
fn median_odd() {
    assert_eq!(latency_summary(&[20.0, 10.0, 30.0]).unwrap().p50_ms, 20.0);
}

#[test]
fn p95_twenty_samples() {
    let values: Vec<_> = (1..=20).map(f64::from).collect();
    assert_eq!(latency_summary(&values).unwrap().p95_ms, 19.0);
}

#[test]
fn missing_and_invalid_latency_are_none() {
    assert!(latency_summary(&[]).is_none());
    assert!(latency_summary(&[f64::NAN]).is_none());
    assert!(latency_summary(&[-1.0]).is_none());
}

#[tokio::test]
async fn scan_retains_all_samples_and_stable_sequence() {
    let a = fixture(Reply::Full, 20).await;
    let b = fixture(Reply::Full, 0).await;
    let mut c = cfg(&[a.endpoint, b.endpoint]);
    c.qtypes.push(QueryType::Aaaa);
    let run = run_scan(&c).await.unwrap();
    assert_eq!(run.status, ScanStatus::Complete);
    assert_eq!(run.counts.planned, 8);
    assert_eq!(run.counts.started, 8);
    assert_eq!(run.counts.completed, 8);
    assert_eq!(run.peak_in_flight, 2);
    for (idx, sample) in run.samples.iter().enumerate() {
        assert_eq!(sample.sequence, idx + 1);
        assert_eq!(sample.status, SampleStatus::Completed);
        assert_eq!(
            sample.attempt.as_ref().unwrap().outcome,
            QueryOutcome::Response
        );
        assert!(sample.finished_offset_ms.unwrap() >= sample.started_offset_ms.unwrap());
    }
    let summaries = summarize(&run);
    assert_eq!(summaries[0].valid_replies, 4);
    assert_eq!(summaries[1].reply_rate_pct, Some(100.0));
    assert_eq!(summaries[0].latency.as_ref().unwrap().sample_size, 4);
    let comparisons = compare(&run);
    assert_eq!(comparisons.len(), 2);
    assert!(comparisons
        .iter()
        .all(|c| c.status == ComparisonStatus::Consistent));
}

#[tokio::test]
async fn global_concurrency_one() {
    let a = fixture(Reply::Full, 10).await;
    let b = fixture(Reply::Full, 10).await;
    let mut c = cfg(&[a.endpoint, b.endpoint]);
    c.concurrency = 1;
    let run = run_scan(&c).await.unwrap();
    assert_eq!(run.effective_concurrency, 1);
    assert_eq!(run.peak_in_flight, 1);
    assert_eq!(run.counts.completed, 4);
    let mut windows: Vec<_> = run
        .samples
        .iter()
        .map(|s| (s.started_offset_ms.unwrap(), s.finished_offset_ms.unwrap()))
        .collect();
    windows.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert!(windows.windows(2).all(|w| w[1].0 >= w[0].1));
}

#[tokio::test]
async fn per_resolver_pacing_and_no_overlap() {
    let a = fixture(Reply::Full, 5).await;
    let mut c = cfg(&[a.endpoint]);
    c.concurrency = 8;
    c.attempts = 3;
    let run = run_scan(&c).await.unwrap();
    assert_eq!(run.effective_concurrency, 1);
    assert_eq!(run.peak_in_flight, 1);
    for pair in run.samples.windows(2) {
        let gap = pair[1].started_offset_ms.unwrap() - pair[0].finished_offset_ms.unwrap();
        // Allow 1ms precision tolerance; do not use a strict wall-clock upper bound.
        assert!(gap >= RESOLVER_PAUSE_MS as f64 - 1.0, "gap={gap}");
    }
}

#[tokio::test]
async fn silent_resolver_timeouts_do_not_erase_other_replies() {
    let a = fixture(Reply::Full, 0).await;
    let b = fixture(Reply::Silent, 0).await;
    let mut c = cfg(&[a.endpoint, b.endpoint]);
    c.timeout_ms = 200;
    let run = run_scan(&c).await.unwrap();
    assert_eq!(run.status, ScanStatus::Complete);
    let s = summarize(&run);
    assert_eq!(s[0].valid_replies, 2);
    assert_eq!(s[1].timeouts, 2);
    assert_eq!(s[1].reply_rate_pct, Some(0.0));
    assert_eq!(s[1].timeout_rate_pct, Some(100.0));
    assert!(s[1].latency.is_none());
    assert_eq!(compare(&run)[0].status, ComparisonStatus::InsufficientData);
}

#[tokio::test]
async fn negative_reply_not_address_success() {
    let a = fixture(Reply::NxDomain, 0).await;
    let run = run_scan(&cfg(&[a.endpoint])).await.unwrap();
    let s = &summarize(&run)[0];
    assert_eq!(s.valid_replies, 2);
    assert_eq!(s.address_replies, 0);
    assert_eq!(s.rcodes.get("NXDOMAIN"), Some(&2));
    assert_eq!(s.reply_rate_pct, Some(100.0));
    assert_eq!(s.latency.as_ref().unwrap().sample_size, 2);
}

#[tokio::test]
async fn different_rcodes_reported_as_observation() {
    let a = fixture(Reply::Full, 0).await;
    let b = fixture(Reply::NxDomain, 0).await;
    let run = run_scan(&cfg(&[a.endpoint, b.endpoint])).await.unwrap();
    let comparisons = compare(&run);
    assert_eq!(comparisons[0].status, ComparisonStatus::Different);
    assert!(comparisons[0].full_resolver_coverage);
}

#[tokio::test]
async fn different_addresses_reported_as_observation() {
    let a = fixture(Reply::Full, 0).await;
    let b = fixture(Reply::Other, 0).await;
    let run = run_scan(&cfg(&[a.endpoint, b.endpoint])).await.unwrap();
    assert_eq!(compare(&run)[0].status, ComparisonStatus::Different);
}

#[tokio::test]
async fn normalized_address_order_and_duplicates_compare_equal() {
    let a = fixture(Reply::Full, 0).await;
    let b = fixture(Reply::Full, 0).await;
    let mut run = run_scan(&cfg(&[a.endpoint, b.endpoint])).await.unwrap();
    for sample in &mut run.samples {
        let response = sample.attempt.as_mut().unwrap().response.as_mut().unwrap();
        response.observed_addresses = if sample.job.resolver.name == "r1" {
            vec!["192.0.2.10".into(), "192.0.2.20".into()]
        } else {
            vec![
                "192.0.2.20".into(),
                "192.0.2.10".into(),
                "192.0.2.20".into(),
            ]
        };
    }
    assert_eq!(compare(&run)[0].status, ComparisonStatus::Consistent);
}

#[tokio::test]
async fn partial_coverage_disclosed() {
    let a = fixture(Reply::Full, 0).await;
    let b = fixture(Reply::Full, 0).await;
    let c_fixture = fixture(Reply::Silent, 0).await;
    let mut c = cfg(&[a.endpoint, b.endpoint, c_fixture.endpoint]);
    c.timeout_ms = 150;
    c.concurrency = 3;
    let run = run_scan(&c).await.unwrap();
    let results = compare(&run);
    assert_eq!(results[0].status, ComparisonStatus::Consistent);
    assert_eq!(results[0].comparable_resolvers, 2);
    assert!(!results[0].full_resolver_coverage);
}

#[tokio::test]
async fn overall_budget_cancels_running_and_retains_unstarted() {
    let a = fixture(Reply::Silent, 0).await;
    let mut c = cfg(&[a.endpoint]);
    c.attempts = 4;
    c.timeout_ms = 5000;
    let run = run_scan_with_budget(&c, 300).await.unwrap();
    assert_eq!(run.status, ScanStatus::Partial);
    assert_eq!(run.counts.planned, 4);
    assert_eq!(run.counts.started, 1);
    assert_eq!(run.counts.budget_cancelled, 1);
    assert_eq!(run.counts.not_started, 3);
    assert_eq!(run.counts.completed, 0);
    assert_eq!(run.samples[0].status, SampleStatus::BudgetCancelled);
    assert!(run.samples[1..]
        .iter()
        .all(|s| s.started_offset_ms.is_none() && s.attempt.is_none()));
    let s = &summarize(&run)[0];
    assert_eq!(s.timeouts, 0);
    assert_eq!(s.reply_rate_pct, None);
    assert_eq!(s.timeout_rate_pct, None);
}

#[tokio::test]
async fn partial_scan_preserves_completed_samples() {
    let a = fixture(Reply::Full, 0).await;
    let b = fixture(Reply::Silent, 0).await;
    let mut c = cfg(&[a.endpoint, b.endpoint]);
    c.timeout_ms = 5000;
    let run = run_scan_with_budget(&c, 700).await.unwrap();
    assert_eq!(run.status, ScanStatus::Partial);
    assert_eq!(run.counts.planned, 4);
    assert_eq!(run.counts.completed, 2);
    assert_eq!(run.counts.budget_cancelled, 1);
    assert_eq!(run.counts.not_started, 1);
    assert_eq!(run.counts.started, 3);
    assert_eq!(summarize(&run)[0].reply_rate_pct, Some(100.0));
}

#[tokio::test]
async fn truncated_udp_is_completed_but_not_valid_reply() {
    let a = fixture(Reply::Truncated, 0).await;
    let run = run_scan(&cfg(&[a.endpoint])).await.unwrap();
    let s = &summarize(&run)[0];
    assert_eq!(s.completed, 2);
    assert_eq!(s.truncated, 2);
    assert_eq!(s.valid_replies, 0);
    assert!(s.latency.is_none());
}
