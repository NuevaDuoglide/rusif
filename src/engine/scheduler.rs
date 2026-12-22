//! Stage 4: bounded, paced DNS scans using the Stage 3 transport.
//! No HTTP handlers, persistence, or background detached scan tasks.

use std::{
    collections::{HashMap, VecDeque},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde::Serialize;
use thiserror::Error;
use tokio::{
    task::{Id, JoinSet},
    time::{sleep_until, Instant},
};

use crate::{
    config::{build_plan, OVERALL_BUDGET_MS},
    dns::{
        packet::build_query,
        transport::{execute, TransportAttempt},
    },
    error::ValidationError,
    models::{QueryJob, ScanConfig, ScanPlan, Transport},
};

/// Keep one active logical attempt per resolver; wait after it finishes.
/// Different resolvers can run concurrently, up to the global plan limit.
pub const RESOLVER_PAUSE_MS: u64 = 50;

#[derive(Debug, Error)]
pub enum ScanError {
    #[error(transparent)]
    InvalidConfig(#[from] ValidationError),
    #[error("overall budget must be 1 through 90000 ms")]
    InvalidBudget,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SampleStatus {
    Completed,
    BudgetCancelled,
    NotStarted,
    EngineError,
}

#[derive(Debug, Clone, Serialize)]
pub struct ScheduledSample {
    /// Stable, one-based sequence in the validated plan, not completion order.
    pub sequence: usize,
    pub job: QueryJob,
    pub status: SampleStatus,
    /// Milliseconds relative to the start of this scan, monotonic.
    pub started_offset_ms: Option<f64>,
    pub finished_offset_ms: Option<f64>,
    pub attempt: Option<TransportAttempt>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ScanCounts {
    pub planned: usize,
    pub started: usize,
    pub completed: usize,
    pub budget_cancelled: usize,
    pub not_started: usize,
    pub engine_errors: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ScanStatus {
    Complete,
    Partial,
}

#[derive(Debug, Clone, Serialize)]
pub struct ScanRun {
    pub stage: u8,
    pub schema_version: u8,
    pub measurement_vantage_point: &'static str,
    /// Unix milliseconds (UTC), system clock. Durations use monotonic time.
    pub started_at_unix_ms: u64,
    pub elapsed_ms: f64,
    pub budget_ms: u64,
    pub plan: ScanPlan,
    pub resolver_pause_ms: u64,
    pub effective_concurrency: usize,
    /// Maximum number of admitted, not yet collected worker tasks.
    pub peak_in_flight: usize,
    pub status: ScanStatus,
    pub counts: ScanCounts,
    pub samples: Vec<ScheduledSample>,
}

/// Pure job expansion. Revalidate the raw config first; no unchecked plans
/// are accepted at the public execution boundary.
pub fn plan_jobs(config: &ScanConfig) -> Result<Vec<QueryJob>, ValidationError> {
    Ok(expand(&build_plan(config)?))
}

fn expand(plan: &ScanPlan) -> Vec<QueryJob> {
    let mut jobs = Vec::with_capacity(plan.planned_attempts);
    // Alternate resolvers within each query and round for predictable order.
    for attempt in 1..=plan.attempts {
        for domain in &plan.domains {
            for &qtype in &plan.qtypes {
                for resolver in &plan.resolvers {
                    jobs.push(QueryJob {
                        domain: domain.clone(),
                        resolver: resolver.clone(),
                        qtype,
                        attempt,
                    });
                }
            }
        }
    }
    jobs
}

fn sample_counts(samples: &[ScheduledSample]) -> ScanCounts {
    let mut counts = ScanCounts {
        planned: samples.len(),
        ..ScanCounts::default()
    };
    for sample in samples {
        match sample.status {
            SampleStatus::Completed => counts.completed += 1,
            SampleStatus::BudgetCancelled => counts.budget_cancelled += 1,
            SampleStatus::NotStarted => counts.not_started += 1,
            SampleStatus::EngineError => counts.engine_errors += 1,
        }
    }
    counts.started = counts.completed + counts.budget_cancelled + counts.engine_errors;
    counts
}

fn ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

fn offset(start: Instant) -> f64 {
    ms(start.elapsed())
}

struct WorkerResult {
    status: SampleStatus,
    started_offset_ms: Option<f64>,
    finished_offset_ms: Option<f64>,
    attempt: Option<TransportAttempt>,
    error: Option<String>,
}

async fn run_job(
    job: QueryJob,
    transport: Transport,
    timeout: Duration,
    start: Instant,
    deadline: Instant,
) -> WorkerResult {
    if Instant::now() >= deadline {
        return WorkerResult {
            status: SampleStatus::NotStarted,
            started_offset_ms: None,
            finished_offset_ms: None,
            attempt: None,
            error: Some("overall scan budget expired before worker started".into()),
        };
    }
    let started_offset_ms = Some(offset(start));
    // No additional retry here: the Stage 3 AUTO fallback is part of one
    // logical attempt, and is bounded by its own shared transport deadline.
    let (status, attempt, error) = match build_query(&job.domain, job.qtype) {
        Ok(query) => {
            tokio::select! {
                biased;
                _ = sleep_until(deadline) => (
                    SampleStatus::BudgetCancelled,
                    None,
                    Some("overall scan budget expired during attempt".into()),
                ),
                result = execute(&query, job.resolver.endpoint, transport, timeout) => {
                    match result {
                        Ok(attempt) => (SampleStatus::Completed, Some(attempt), None),
                        Err(err) => (SampleStatus::EngineError, None, Some(err.to_string())),
                    }
                }
            }
        }
        Err(err) => (SampleStatus::EngineError, None, Some(err.to_string())),
    };
    WorkerResult {
        status,
        started_offset_ms,
        finished_offset_ms: Some(offset(start)),
        attempt,
        error,
    }
}

/// Run a validated scan with the production 90-second overall budget.
pub async fn run_scan(config: &ScanConfig) -> Result<ScanRun, ScanError> {
    run_scan_with_budget(config, OVERALL_BUDGET_MS).await
}

/// A shorter budget is useful for experiments and deterministic tests.
/// It cannot raise the production maximum.
pub async fn run_scan_with_budget(
    config: &ScanConfig,
    budget_ms: u64,
) -> Result<ScanRun, ScanError> {
    let plan = build_plan(config)?;
    if !(1..=OVERALL_BUDGET_MS).contains(&budget_ms) {
        return Err(ScanError::InvalidBudget);
    }
    let started_at_unix_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    let start = Instant::now();
    let deadline = start + Duration::from_millis(budget_ms);
    let timeout = Duration::from_millis(plan.timeout_ms);
    let pause = Duration::from_millis(RESOLVER_PAUSE_MS);
    let n = plan.resolvers.len();
    let effective_concurrency = plan.concurrency.min(n);

    let mut samples: Vec<_> = expand(&plan)
        .into_iter()
        .enumerate()
        .map(|(idx, job)| ScheduledSample {
            sequence: idx + 1,
            job,
            status: SampleStatus::NotStarted,
            started_offset_ms: None,
            finished_offset_ms: None,
            attempt: None,
            error: None,
        })
        .collect();

    let mut queues = vec![VecDeque::<usize>::new(); n];
    // Each job's resolver is assigned by the same round-robin expansion.
    for (idx, _) in samples.iter().enumerate() {
        queues[idx % n].push_back(idx);
    }
    let mut next_allowed = vec![start; n];
    let mut busy = vec![false; n];
    let mut cursor = 0;
    let mut workers = JoinSet::<WorkerResult>::new();
    // ID mapping lets us retain the correct failed job even for a JoinError.
    let mut admitted = HashMap::<Id, (usize, usize, f64)>::new();
    let mut peak_in_flight = 0;

    loop {
        // Round robin among eligible resolvers. Pacing is after completion,
        // so even a slow resolver never overlaps a second query of its own.
        while workers.len() < effective_concurrency && Instant::now() < deadline {
            let now = Instant::now();
            let eligible = (0..n)
                .map(|step| (cursor + step) % n)
                .find(|&r| !busy[r] && !queues[r].is_empty() && next_allowed[r] <= now);
            let Some(r) = eligible else { break };
            let idx = queues[r].pop_front().expect("eligible queue is nonempty");
            let handle = workers.spawn(run_job(
                samples[idx].job.clone(),
                plan.transport,
                timeout,
                start,
                deadline,
            ));
            admitted.insert(handle.id(), (idx, r, offset(start)));
            busy[r] = true;
            cursor = (r + 1) % n;
            peak_in_flight = peak_in_flight.max(workers.len());
        }

        if workers.is_empty()
            && (Instant::now() >= deadline || queues.iter().all(VecDeque::is_empty))
        {
            break;
        }

        // Wait either for an eligible resolver's cooldown, the budget, or a
        // completed worker. Once budget has expired, only drain workers:
        // each worker is explicitly bounded by the same absolute deadline.
        let joined = if Instant::now() >= deadline || workers.len() >= effective_concurrency {
            workers.join_next_with_id().await
        } else {
            let wake = (0..n)
                .filter(|&r| !busy[r] && !queues[r].is_empty())
                .map(|r| next_allowed[r])
                .min()
                .unwrap_or(deadline)
                .min(deadline);
            if workers.is_empty() {
                sleep_until(wake).await;
                continue;
            }
            tokio::select! {
                joined = workers.join_next_with_id() => joined,
                _ = sleep_until(wake) => continue,
            }
        };
        let Some(joined) = joined else { continue };
        let (id, result) = match joined {
            Ok((id, result)) => (id, Ok(result)),
            Err(err) => (err.id(), Err(err)),
        };
        let (idx, r, admitted_at) = admitted.remove(&id).expect("worker has one admitted job");
        busy[r] = false;
        next_allowed[r] = Instant::now() + pause;
        let sample = &mut samples[idx];
        match result {
            Ok(result) => {
                sample.status = result.status;
                sample.started_offset_ms = result.started_offset_ms;
                sample.finished_offset_ms = result.finished_offset_ms;
                sample.attempt = result.attempt;
                sample.error = result.error;
            }
            Err(err) => {
                // Worker admission time substitutes for an unavailable start
                // time only in this internal failure case.
                sample.status = SampleStatus::EngineError;
                sample.started_offset_ms = Some(admitted_at);
                sample.finished_offset_ms = Some(offset(start));
                sample.error = Some(format!("worker failed: {err}"));
            }
        }
    }

    for sample in &mut samples {
        if sample.status == SampleStatus::NotStarted && sample.error.is_none() {
            sample.error = Some("overall scan budget expired before dispatch".into());
        }
    }
    let counts = sample_counts(&samples);
    let status = if counts.completed == counts.planned {
        ScanStatus::Complete
    } else {
        ScanStatus::Partial
    };
    Ok(ScanRun {
        stage: 4,
        schema_version: 1,
        measurement_vantage_point: "local_rust_process",
        started_at_unix_ms,
        elapsed_ms: offset(start),
        budget_ms,
        plan,
        resolver_pause_ms: RESOLVER_PAUSE_MS,
        effective_concurrency,
        peak_in_flight,
        status,
        counts,
        samples,
    })
}
