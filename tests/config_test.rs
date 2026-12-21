use rusif::{
    config::{build_plan, normalize_domain, parse_resolver},
    models::{QueryType, ResolverInput, ScanConfig},
};

fn config() -> ScanConfig {
    serde_json::from_str(include_str!("../examples/scan.json")).expect("example config")
}

fn resolver(name: &str, endpoint: &str) -> ResolverInput {
    ResolverInput {
        name: name.to_owned(),
        endpoint: endpoint.to_owned(),
    }
}

#[test]
fn default_plan_has_thirty_attempts() {
    let plan = build_plan(&config()).unwrap();
    assert_eq!(plan.planned_attempts, 30);
    assert!(plan.dry_run);
    assert_eq!(plan.stage, 1);
    assert_eq!(plan.overall_budget_ms, 90_000);
}

#[test]
fn normalizes_and_deduplicates_domains() {
    let mut input = config();
    input.domains = vec![
        " EXAMPLE.com ".into(),
        "example.com.".into(),
        "".into(),
        "itb.ac.id".into(),
    ];
    let plan = build_plan(&input).unwrap();
    assert_eq!(plan.domains, vec!["example.com.", "itb.ac.id."]);
    assert_eq!(plan.planned_attempts, 20);
}

#[test]
fn rejects_invalid_domains() {
    for name in [
        "",
        "https://example.com",
        "-bad.example",
        "bad..example",
        "bad_.example",
        "é.example",
        "example.com/path",
    ] {
        assert!(normalize_domain(name).is_err(), "{name} must fail");
    }
}

#[test]
fn rejects_empty_and_excess_domain_list() {
    let mut input = config();
    input.domains = vec![" ".into()];
    assert!(build_plan(&input).is_err());
    input.domains = (1..=11).map(|i| format!("host{i}.example")).collect();
    assert!(build_plan(&input).is_err());
}

#[test]
fn query_type_deduplication() {
    let mut input = config();
    input.qtypes = vec![QueryType::A, QueryType::Aaaa, QueryType::A];
    let plan = build_plan(&input).unwrap();
    assert_eq!(plan.qtypes, vec![QueryType::A, QueryType::Aaaa]);
    assert_eq!(plan.planned_attempts, 60);
}

#[test]
fn rejects_empty_query_types() {
    let mut input = config();
    input.qtypes.clear();
    assert!(build_plan(&input).is_err());
}

#[test]
fn accepts_ipv6_and_local_resolver() {
    let result = parse_resolver(&resolver("Lab", "[::1]:5353")).unwrap();
    assert_eq!(result.name, "lab");
    assert!(result.endpoint.is_ipv6());
    assert_eq!(result.endpoint.port(), 5353);
}

#[test]
fn rejects_invalid_resolver_endpoints() {
    for endpoint in [
        "localhost:53",
        "8.8.8.8:0",
        "8.8.8.8",
        "0.0.0.0:53",
        "224.0.0.1:53",
        "255.255.255.255:53",
        "[::]:53",
    ] {
        assert!(
            parse_resolver(&resolver("test", endpoint)).is_err(),
            "{endpoint} must fail"
        );
    }
    assert!(parse_resolver(&resolver("bad name", "1.1.1.1:53")).is_err());
}

#[test]
fn rejects_duplicate_resolvers() {
    let mut input = config();
    input
        .resolvers
        .push(resolver("CLOUDFLARE", "127.0.0.1:5353"));
    assert!(build_plan(&input).is_err());
    let mut input = config();
    input.resolvers.push(resolver("duplicate", "1.1.1.1:53"));
    assert!(build_plan(&input).is_err());
}

#[test]
fn rejects_empty_and_excess_resolvers() {
    let mut input = config();
    input.resolvers.clear();
    assert!(build_plan(&input).is_err());
    input.resolvers = (1..=5)
        .map(|i| resolver(&format!("r{i}"), &format!("127.0.0.{i}:53")))
        .collect();
    assert!(build_plan(&input).is_err());
}

#[test]
fn rejects_invalid_numeric_limits() {
    let mut input = config();
    input.attempts = 0;
    assert!(build_plan(&input).is_err());
    input.attempts = 11;
    assert!(build_plan(&input).is_err());
    input = config();
    input.timeout_ms = 99;
    assert!(build_plan(&input).is_err());
    input.timeout_ms = 5001;
    assert!(build_plan(&input).is_err());
    input = config();
    input.concurrency = 9;
    assert!(build_plan(&input).is_err());
}

#[test]
fn rejects_excess_workload_and_accepts_boundary() {
    let mut input = config();
    input.domains = (1..=10).map(|i| format!("host{i}.example")).collect();
    input.qtypes.push(QueryType::Aaaa);
    input.attempts = 5;
    assert_eq!(build_plan(&input).unwrap().planned_attempts, 200);
    input.attempts = 6;
    assert!(build_plan(&input).is_err());
}

#[test]
fn rejects_unknown_json_fields_and_unsupported_qtypes() {
    let mut value = serde_json::to_value(config()).unwrap();
    value["unexpected"] = serde_json::json!(true);
    assert!(serde_json::from_value::<ScanConfig>(value).is_err());
    let mut value = serde_json::to_value(config()).unwrap();
    value["qtypes"] = serde_json::json!(["MX"]);
    assert!(serde_json::from_value::<ScanConfig>(value).is_err());
}
