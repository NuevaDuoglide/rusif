//! Execute one bounded DNS attempt over UDP, TCP, or UDP with TCP fallback.
//! The caller supplies a validated query; no scan scheduler or HTTP API here.

use std::{future::Future, io, net::SocketAddr, time::Duration};

use serde::Serialize;
use thiserror::Error;
use tokio::time::{timeout_at, Instant};

use crate::{
    dns::{
        packet::{CompleteResponse, QueryPacket, TruncatedResponse, ValidatedResponse},
        tcp, udp,
    },
    models::{QueryOutcome, QueryType, Transport, TransportUsed},
};

pub const MAX_ATTEMPT_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Error)]
pub enum TransportConfigError {
    #[error("resolver must be a unicast socket address with a nonzero port")]
    InvalidEndpoint,
    #[error("attempt timeout must be greater than zero and at most 5 seconds")]
    InvalidTimeout,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureKind {
    Timeout,
    NetworkError,
    InvalidResponse,
    Truncated,
}

/// Details of a terminal failure; in auto mode this is the TCP leg's cause.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AttemptFailure {
    pub kind: FailureKind,
    pub phase: &'static str,
    pub message: String,
}

impl AttemptFailure {
    pub(crate) fn timeout(phase: &'static str) -> Self {
        Self {
            kind: FailureKind::Timeout,
            phase,
            message: "shared attempt deadline exceeded".into(),
        }
    }

    pub(crate) fn network(phase: &'static str, error: impl ToString) -> Self {
        Self {
            kind: FailureKind::NetworkError,
            phase,
            message: error.to_string(),
        }
    }

    pub(crate) fn invalid(phase: &'static str, detail: impl Into<String>) -> Self {
        Self {
            kind: FailureKind::InvalidResponse,
            phase,
            message: detail.into(),
        }
    }

    fn truncated(phase: &'static str) -> Self {
        Self {
            kind: FailureKind::Truncated,
            phase,
            message: "matched response has TC set; no complete reply".into(),
        }
    }

    fn outcome(&self) -> QueryOutcome {
        match self.kind {
            FailureKind::Timeout => QueryOutcome::Timeout,
            FailureKind::NetworkError => QueryOutcome::NetworkError,
            FailureKind::InvalidResponse => QueryOutcome::InvalidResponse,
            FailureKind::Truncated => QueryOutcome::Truncated,
        }
    }
}

/// Evidence for exactly one logical attempt, including failures.
/// final_transport is the last attempted leg, not a guarantee of success.
#[derive(Debug, Clone, Serialize)]
pub struct TransportAttempt {
    pub resolver: SocketAddr,
    pub domain: String,
    pub qtype: QueryType,
    pub transaction_id: u16,
    pub requested_transport: Transport,
    pub initial_transport: TransportUsed,
    pub final_transport: TransportUsed,
    pub timeout_ms: f64,
    pub elapsed_ms: f64,
    pub outcome: QueryOutcome,
    pub tcp_fallback: bool,
    pub rejected_udp_datagrams: usize,
    pub response: Option<CompleteResponse>,
    /// Most recent matched TC reply, if any (including a successful fallback).
    pub truncated_response: Option<TruncatedResponse>,
    pub failure: Option<AttemptFailure>,
}

pub(crate) fn check_deadline(deadline: Instant, phase: &'static str) -> Result<(), AttemptFailure> {
    if Instant::now() >= deadline {
        Err(AttemptFailure::timeout(phase))
    } else {
        Ok(())
    }
}

/// Every I/O operation is bounded by the same absolute deadline.
pub(crate) async fn deadline_io<T>(
    deadline: Instant,
    phase: &'static str,
    operation: impl Future<Output = io::Result<T>>,
) -> Result<T, AttemptFailure> {
    check_deadline(deadline, phase)?;
    let value = timeout_at(deadline, operation)
        .await
        .map_err(|_| AttemptFailure::timeout(phase))?
        .map_err(|err| {
            // EOF while reading a framed reply means an incomplete response,
            // not a complete reply and not an ordinary silent timeout.
            if err.kind() == io::ErrorKind::UnexpectedEof
                && (phase == "tcp_read_prefix" || phase == "tcp_read_body")
            {
                AttemptFailure::invalid(phase, "peer closed before completing DNS frame")
            } else {
                AttemptFailure::network(phase, err)
            }
        })?;
    check_deadline(deadline, phase)?;
    Ok(value)
}

fn validate_endpoint(endpoint: SocketAddr) -> Result<(), TransportConfigError> {
    let ip = endpoint.ip();
    let broadcast = matches!(ip, std::net::IpAddr::V4(v4) if v4.is_broadcast());
    if endpoint.port() == 0 || ip.is_unspecified() || ip.is_multicast() || broadcast {
        return Err(TransportConfigError::InvalidEndpoint);
    }
    Ok(())
}

/// Execute a single query. Auto mode falls back only after a matched TC=1
/// UDP reply, never after silence, bad identity, or a negative RCODE.
/// Configuration errors are returned as Err; network outcomes are evidence.
pub async fn execute(
    query: &QueryPacket,
    resolver: SocketAddr,
    mode: Transport,
    timeout: Duration,
) -> Result<TransportAttempt, TransportConfigError> {
    validate_endpoint(resolver)?;
    if timeout.is_zero() || timeout > MAX_ATTEMPT_TIMEOUT {
        return Err(TransportConfigError::InvalidTimeout);
    }

    let start = Instant::now();
    let deadline = start + timeout;
    let initial_transport = match mode {
        Transport::Tcp => TransportUsed::Tcp,
        Transport::Auto | Transport::Udp => TransportUsed::Udp,
    };
    let mut result = TransportAttempt {
        resolver,
        domain: query.domain().to_owned(),
        qtype: query.qtype(),
        transaction_id: query.id(),
        requested_transport: mode,
        initial_transport,
        final_transport: initial_transport,
        timeout_ms: timeout.as_secs_f64() * 1000.0,
        elapsed_ms: 0.0,
        outcome: QueryOutcome::NetworkError,
        tcp_fallback: false,
        rejected_udp_datagrams: 0,
        response: None,
        truncated_response: None,
        failure: None,
    };

    let first = match initial_transport {
        TransportUsed::Udp => {
            udp::exchange(
                query,
                resolver,
                deadline,
                &mut result.rejected_udp_datagrams,
            )
            .await
        }
        TransportUsed::Tcp => tcp::exchange(query, resolver, deadline).await,
    };

    match first {
        Ok(ValidatedResponse::Complete(response)) => {
            result.response = Some(response);
            result.outcome = QueryOutcome::Response;
        }
        Ok(ValidatedResponse::Truncated(truncated)) => {
            result.truncated_response = Some(truncated);
            if mode == Transport::Auto {
                result.tcp_fallback = true;
                result.final_transport = TransportUsed::Tcp;
                // Crucially: do not create a fresh deadline for fallback.
                match tcp::exchange(query, resolver, deadline).await {
                    Ok(ValidatedResponse::Complete(response)) => {
                        result.response = Some(response);
                        result.outcome = QueryOutcome::Response;
                    }
                    Ok(ValidatedResponse::Truncated(truncated)) => {
                        result.truncated_response = Some(truncated);
                        result.outcome = QueryOutcome::TcpFallbackFailed;
                        result.failure = Some(AttemptFailure::truncated("tcp_response"));
                    }
                    Err(error) => {
                        result.outcome = QueryOutcome::TcpFallbackFailed;
                        result.failure = Some(error);
                    }
                }
            } else {
                result.outcome = QueryOutcome::Truncated;
                result.failure = Some(AttemptFailure::truncated(match initial_transport {
                    TransportUsed::Udp => "udp_response",
                    TransportUsed::Tcp => "tcp_response",
                }));
            }
        }
        Err(error) => {
            result.outcome = error.outcome();
            result.failure = Some(error);
        }
    }
    result.elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
    Ok(result)
}
