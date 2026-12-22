use rusif::{
    config::build_plan,
    dns::{
        packet::{CompleteResponse, TruncatedResponse},
        transport::{AttemptFailure, FailureKind, TransportAttempt},
    },
    engine::scheduler::{
        plan_jobs, SampleStatus, ScanCounts, ScanRun, ScanStatus, ScheduledSample,
    },
    models::{QueryOutcome, QueryType, ResolverInput, ScanConfig, Transport, TransportUsed},
    report::{
        analytics::{breakdown, extended_latency},
        csv::{encode_samples, spreadsheet_text, CsvExportError, HEADERS, MAX_CSV_BYTES},
        json::{build_report, ScanReport},
    },
};

/// Explicit synthetic report fixture: no network I/O and no real measurements.
fn fixture() -> ScanReport {
    let cfg = ScanConfig {
        domains: vec!["example.com".into()],
        resolvers: vec![ResolverInput {
            name: "local".into(),
            endpoint: "127.0.0.1:53535".into(),
        }],
        qtypes: vec![QueryType::A, QueryType::Aaaa],
        attempts: 6,
        timeout_ms: 1000,
        concurrency: 1,
        transport: Transport::Auto,
    };
    let plan = build_plan(&cfg).unwrap();
    let samples = plan_jobs(&cfg)
        .unwrap()
        .into_iter()
        .enumerate()
        .map(|(i, job)| {
            let status = match i {
                8 => SampleStatus::BudgetCancelled,
                9 => SampleStatus::NotStarted,
                10 => SampleStatus::EngineError,
                _ => SampleStatus::Completed,
            };
            let outcome = match i {
                3 => QueryOutcome::Timeout,
                4 => QueryOutcome::TcpFallbackFailed,
                5 => QueryOutcome::NetworkError,
                6 => QueryOutcome::InvalidResponse,
                7 => QueryOutcome::Truncated,
                _ => QueryOutcome::Response,
            };
            let response = (outcome == QueryOutcome::Response).then(|| CompleteResponse {
                id: i as u16,
                domain: job.domain.clone(),
                qtype: job.qtype,
                rcode: if i == 2 { 3 } else { 0 },
                rcode_name: if i == 2 {
                    "NXDOMAIN".into()
                } else {
                    "NOERROR".into()
                },
                authoritative: false,
                recursion_available: true,
                authentic_data_flag: false,
                answers: Vec::new(),
                observed_addresses: if i == 0 || i == 11 {
                    vec![if job.qtype == QueryType::A {
                        "192.0.2.10".into()
                    } else {
                        "2001:db8::10".into()
                    }]
                } else {
                    Vec::new()
                },
                authority_count: 0,
                additional_count: 0,
            });
            let failure = match outcome {
                QueryOutcome::Response => None,
                _ => Some(AttemptFailure {
                    kind: match outcome {
                        QueryOutcome::Timeout | QueryOutcome::TcpFallbackFailed => {
                            FailureKind::Timeout
                        }
                        QueryOutcome::NetworkError => FailureKind::NetworkError,
                        QueryOutcome::InvalidResponse => FailureKind::InvalidResponse,
                        _ => FailureKind::Truncated,
                    },
                    phase: "fixture",
                    message: if i == 5 {
                        "=fixture,\"quoted\"\nline".into()
                    } else {
                        "fixture error".into()
                    },
                }),
            };
            let fallback = i == 4 || i == 11;
            let attempt = (status == SampleStatus::Completed).then(|| TransportAttempt {
                resolver: job.resolver.endpoint,
                domain: job.domain.clone(),
                qtype: job.qtype,
                transaction_id: i as u16,
                requested_transport: Transport::Auto,
                initial_transport: TransportUsed::Udp,
                final_transport: if fallback {
                    TransportUsed::Tcp
                } else {
                    TransportUsed::Udp
                },
                timeout_ms: 1000.0,
                elapsed_ms: if outcome == QueryOutcome::Response {
                    10.0 + i as f64
                } else {
                    150.0
                },
                outcome,
                tcp_fallback: fallback,
                rejected_udp_datagrams: 0,
                response,
                truncated_response: fallback.then(|| TruncatedResponse {
                    id: i as u16,
                    domain: job.domain.clone(),
                    qtype: job.qtype,
                    header_rcode: 0,
                }),
                failure,
            });
            ScheduledSample {
                sequence: i + 1,
                job,
                status,
                started_offset_ms: (status != SampleStatus::NotStarted).then_some(i as f64 * 200.0),
                finished_offset_ms: (status != SampleStatus::NotStarted)
                    .then_some(i as f64 * 200.0 + 150.0),
                attempt,
                error: (status != SampleStatus::Completed)
                    .then(|| "synthetic incomplete job".into()),
            }
        })
        .collect();
    build_report(
        ScanRun {
            stage: 4,
            schema_version: 1,
            measurement_vantage_point: "synthetic_test_fixture",
            started_at_unix_ms: 1_760_000_000_000,
            elapsed_ms: 2400.0,
            budget_ms: 90000,
            plan,
            resolver_pause_ms: 50,
            effective_concurrency: 1,
            peak_in_flight: 1,
            status: ScanStatus::Partial,
            counts: ScanCounts {
                planned: 12,
                started: 11,
                completed: 9,
                budget_cancelled: 1,
                not_started: 1,
                engine_errors: 1,
            },
            samples,
        },
        "0123456789abcdef0123456789abcdef".into(),
    )
}

#[test]
fn planned_outcomes_are_disjoint_and_match_stage4_counts() {
    let report = fixture();
    let b = &report.analytics.overall;
    assert_eq!(b.outcomes.total(), report.run.counts.planned);
    assert_eq!(b.completed, report.run.counts.completed);
    assert_eq!(b.outcomes.noerror_address, 2);
    assert_eq!(b.outcomes.noerror_empty, 1);
    assert_eq!(b.outcomes.nonzero_rcode, 1);
    assert_eq!(b.outcomes.timeout, 1);
    assert_eq!(b.outcomes.tcp_fallback_failed, 1);
    assert_eq!(b.outcomes.network_error, 1);
    assert_eq!(b.outcomes.invalid_response, 1);
    assert_eq!(b.outcomes.truncated, 1);
    assert_eq!(b.outcomes.budget_cancelled, 1);
    assert_eq!(b.outcomes.not_started, 1);
    assert_eq!(b.outcomes.engine_error, 1);
    assert_eq!(b.fallback_timeouts, 1);
    assert_eq!(b.tcp_fallbacks, 2);
    assert_eq!(b.rcodes.get("NOERROR"), Some(&3));
    assert_eq!(b.rcodes.get("NXDOMAIN"), Some(&1));
}

#[test]
fn analytics_rates_match_existing_summary() {
    let report = fixture();
    let a = &report.analytics.overall;
    let prev = &report.resolver_summaries[0];
    assert_eq!(a.reply_rate_pct, prev.reply_rate_pct);
    assert_eq!(a.timeout_rate_pct, prev.timeout_rate_pct);
    assert_eq!(a.address_replies, prev.address_replies);
    assert_eq!(a.address_yield_pct, Some(200.0 / 9.0));
    assert_eq!(
        a.latency.as_ref().unwrap().basic,
        prev.latency.clone().unwrap()
    );
    assert_eq!(
        report
            .analytics
            .per_query
            .iter()
            .map(|q| q.breakdown.planned)
            .sum::<usize>(),
        12
    );
    assert_eq!(report.analytics.comparison_overview.insufficient_data, 2);
}

#[test]
fn population_dispersion_for_known_samples() {
    let latency = extended_latency(&[10.0, 20.0, 30.0]).unwrap();
    assert_eq!(latency.basic.p50_ms, 20.0);
    assert_eq!(latency.range_ms, 20.0);
    assert!((latency.population_stddev_ms - (200.0_f64 / 3.0).sqrt()).abs() < 1e-10);
    assert_eq!(extended_latency(&[5.0]).unwrap().population_stddev_ms, 0.0);
    assert!(extended_latency(&[]).is_none());
}

#[test]
fn no_completed_sample_has_null_rates_and_latency() {
    let report = fixture();
    let b = breakdown(
        report
            .run
            .samples
            .iter()
            .filter(|s| s.status != SampleStatus::Completed),
    );
    assert_eq!(b.planned, 3);
    assert_eq!(b.completed, 0);
    assert_eq!(b.reply_rate_pct, None);
    assert_eq!(b.address_yield_pct, None);
    assert_eq!(b.timeout_rate_pct, None);
    assert!(b.latency.is_none());
}

#[test]
fn csv_roundtrip_one_row_per_job_and_header() {
    let report = fixture();
    let bytes = encode_samples(&report, MAX_CSV_BYTES).unwrap();
    let mut reader = csv::Reader::from_reader(bytes.as_slice());
    let headers = reader.headers().unwrap().clone();
    assert!(headers.iter().eq(HEADERS));
    let rows = reader.records().collect::<Result<Vec<_>, _>>().unwrap();
    assert_eq!(rows.len(), report.run.counts.planned);
    let index = |name| headers.iter().position(|h| h == name).unwrap();
    assert_eq!(&rows[0][index("report_id")], report.report_id.as_str());
    assert_eq!(&rows[0][index("rcode_name")], "NOERROR");
    assert_eq!(&rows[2][index("rcode_name")], "NXDOMAIN");
    assert_eq!(&rows[2][index("observed_addresses")], "");
    assert_eq!(&rows[3][index("outcome")], "timeout");
    assert_eq!(&rows[3][index("reply_latency_ms")], "");
    assert_eq!(&rows[3][index("elapsed_ms")], "150");
    assert_eq!(&rows[4][index("failure_kind")], "timeout");
    assert_eq!(&rows[9][index("sample_status")], "not_started");
    assert_eq!(&rows[9][index("started_offset_ms")], "");
    assert_eq!(&rows[9][index("outcome")], "");
    assert_eq!(&rows[11][index("tcp_fallback")], "true");
    assert_eq!(
        &rows[5][index("error_message")],
        "'=fixture,\"quoted\"\nline"
    );
}

#[test]
fn csv_size_limit_exact_boundary() {
    let report = fixture();
    let bytes = encode_samples(&report, MAX_CSV_BYTES).unwrap();
    assert_eq!(encode_samples(&report, bytes.len()).unwrap(), bytes);
    assert_eq!(
        encode_samples(&report, bytes.len() - 1).unwrap_err(),
        CsvExportError::TooLarge
    );
    assert_eq!(
        encode_samples(&report, 0).unwrap_err(),
        CsvExportError::TooLarge
    );
}

#[test]
fn csv_safeguards_formula_like_text_not_normal_values() {
    for value in [
        "=1+1", "+1", "-1", "@SUM(A1)", "  =1", "\ttext", "\rtext", "\ntext",
    ] {
        assert_eq!(spreadsheet_text(value), format!("'{value}"));
    }
    for value in [
        "example.com.",
        "192.0.2.10",
        "NXDOMAIN",
        "normal, \"quoted\"",
    ] {
        assert_eq!(spreadsheet_text(value), value);
    }
}

#[test]
fn canonical_report_preserves_previous_envelope_fields() {
    let report = fixture();
    let json = serde_json::to_value(&report).unwrap();
    assert_eq!(json["stage"], 5);
    assert_eq!(json["schema_version"], 1);
    assert_eq!(json["run"]["stage"], 4);
    assert_eq!(json["analytics"]["analytics_version"], 1);
    assert_eq!(
        json["csv_url"],
        format!("/api/v1/scans/{}/samples.csv", report.report_id)
    );
    assert_eq!(json["run"]["samples"].as_array().unwrap().len(), 12);
}
