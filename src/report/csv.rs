//! Bounded RFC-style CSV: one row per planned logical job; blank unavailable
//! fields, full evidence retained in canonical JSON. Guard text cells against
//! spreadsheet interpretation of formula-like input.
use std::io::{self, Write};

use crate::{
    dns::{packet::qtype_name, transport::FailureKind},
    engine::scheduler::{SampleStatus, ScanStatus, ScheduledSample},
    models::{QueryOutcome, Transport, TransportUsed},
    report::json::ScanReport,
};

pub const MAX_CSV_BYTES: usize = 8 * 1024 * 1024;
pub const HEADERS: [&str; 30] = [
    "report_id",
    "scan_started_at_unix_ms",
    "measurement_vantage_point",
    "scan_status",
    "sequence",
    "domain",
    "qtype",
    "resolver_name",
    "resolver_endpoint",
    "attempt_number",
    "sample_status",
    "outcome",
    "requested_transport",
    "initial_transport",
    "final_transport",
    "started_offset_ms",
    "finished_offset_ms",
    "elapsed_ms",
    "reply_latency_ms",
    "transaction_id",
    "rcode",
    "rcode_name",
    "observed_addresses",
    "authentic_data_flag",
    "truncated_header_rcode",
    "tcp_fallback",
    "rejected_udp_datagrams",
    "failure_kind",
    "failure_phase",
    "error_message",
];

#[derive(Debug, PartialEq, Eq)]
pub enum CsvExportError {
    TooLarge,
    Encoding,
}

/// CSV quoting alone doesn't stop spreadsheet formula interpretation. Prefix
/// risky textual values with an apostrophe; raw unmodified text stays in JSON.
pub fn spreadsheet_text(value: &str) -> String {
    let dangerous = value.starts_with(['\t', '\r', '\n'])
        || value.trim_start().starts_with(['=', '+', '-', '@']);
    if dangerous {
        format!("'{value}")
    } else {
        value.to_owned()
    }
}

fn sample_status(v: SampleStatus) -> &'static str {
    match v {
        SampleStatus::Completed => "completed",
        SampleStatus::BudgetCancelled => "budget_cancelled",
        SampleStatus::NotStarted => "not_started",
        SampleStatus::EngineError => "engine_error",
    }
}

fn outcome(v: QueryOutcome) -> &'static str {
    match v {
        QueryOutcome::Response => "response",
        QueryOutcome::Timeout => "timeout",
        QueryOutcome::NetworkError => "network_error",
        QueryOutcome::InvalidResponse => "invalid_response",
        QueryOutcome::Truncated => "truncated",
        QueryOutcome::TcpFallbackFailed => "tcp_fallback_failed",
    }
}

fn transport(v: Transport) -> &'static str {
    match v {
        Transport::Auto => "auto",
        Transport::Udp => "udp",
        Transport::Tcp => "tcp",
    }
}

fn used(v: TransportUsed) -> &'static str {
    match v {
        TransportUsed::Udp => "udp",
        TransportUsed::Tcp => "tcp",
    }
}

fn failure_kind(v: FailureKind) -> &'static str {
    match v {
        FailureKind::Timeout => "timeout",
        FailureKind::NetworkError => "network_error",
        FailureKind::InvalidResponse => "invalid_response",
        FailureKind::Truncated => "truncated",
    }
}

fn optional<T: ToString>(value: Option<T>) -> String {
    value.map(|v| v.to_string()).unwrap_or_default()
}

fn row(report: &ScanReport, s: &ScheduledSample) -> [String; HEADERS.len()] {
    let a = s.attempt.as_ref();
    let response = a.and_then(|a| a.response.as_ref());
    let failure = a.and_then(|a| a.failure.as_ref());
    let reply_latency = a
        .filter(|a| a.outcome == QueryOutcome::Response && a.response.is_some())
        .map(|a| a.elapsed_ms);
    let error = failure
        .map(|f| f.message.as_str())
        .or(s.error.as_deref())
        .unwrap_or_default();
    [
        spreadsheet_text(&report.report_id),
        report.run.started_at_unix_ms.to_string(),
        spreadsheet_text(report.run.measurement_vantage_point),
        (match report.run.status {
            ScanStatus::Complete => "complete",
            ScanStatus::Partial => "partial",
        })
        .into(),
        s.sequence.to_string(),
        spreadsheet_text(&s.job.domain),
        qtype_name(s.job.qtype).into(),
        spreadsheet_text(&s.job.resolver.name),
        s.job.resolver.endpoint.to_string(),
        s.job.attempt.to_string(),
        sample_status(s.status).into(),
        optional(a.map(|a| outcome(a.outcome))),
        transport(report.run.plan.transport).into(),
        optional(a.map(|a| used(a.initial_transport))),
        optional(a.map(|a| used(a.final_transport))),
        optional(s.started_offset_ms),
        optional(s.finished_offset_ms),
        optional(a.map(|a| a.elapsed_ms)),
        optional(reply_latency),
        optional(a.map(|a| a.transaction_id)),
        optional(response.map(|r| r.rcode)),
        spreadsheet_text(response.map(|r| r.rcode_name.as_str()).unwrap_or_default()),
        spreadsheet_text(
            &response
                .map(|r| r.observed_addresses.join("|"))
                .unwrap_or_default(),
        ),
        optional(response.map(|r| r.authentic_data_flag)),
        optional(
            a.and_then(|a| a.truncated_response.as_ref())
                .map(|r| r.header_rcode),
        ),
        optional(a.map(|a| a.tcp_fallback)),
        optional(a.map(|a| a.rejected_udp_datagrams)),
        optional(failure.map(|f| failure_kind(f.kind))),
        spreadsheet_text(failure.map(|f| f.phase).unwrap_or_default()),
        spreadsheet_text(error),
    ]
}

struct BoundedOutput {
    bytes: Vec<u8>,
    limit: usize,
    exceeded: bool,
}

impl Write for BoundedOutput {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.len() > self.limit.saturating_sub(self.bytes.len()) {
            self.exceeded = true;
            return Err(io::Error::other("CSV size limit exceeded"));
        }
        self.bytes.extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn write_samples(report: &ScanReport, output: &mut BoundedOutput) -> Result<(), ::csv::Error> {
    let mut writer = ::csv::WriterBuilder::new()
        .terminator(::csv::Terminator::CRLF)
        .from_writer(output);
    writer.write_record(HEADERS)?;
    for sample in &report.run.samples {
        writer.write_record(row(report, sample))?;
    }
    writer.flush()?;
    Ok(())
}

pub fn encode_samples(report: &ScanReport, limit: usize) -> Result<Vec<u8>, CsvExportError> {
    let mut output = BoundedOutput {
        bytes: Vec::new(),
        limit,
        exceeded: false,
    };
    let result = write_samples(report, &mut output);
    if result.is_err() {
        return Err(if output.exceeded {
            CsvExportError::TooLarge
        } else {
            CsvExportError::Encoding
        });
    }
    Ok(output.bytes)
}
