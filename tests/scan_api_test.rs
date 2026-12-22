use std::{net::SocketAddr, time::Duration};

use axum::{
    body::{to_bytes, Body},
    http::{header, Request, StatusCode},
    response::Response,
    Router,
};
use rusif::api::{
    router,
    routes::router_with_state,
    state::{AppState, MAX_REPORT_BYTES},
};
use serde_json::{json, Value};
use tokio::{
    net::UdpSocket,
    task::JoinHandle,
    time::{sleep, timeout},
};
use tower::ServiceExt;

fn request(method: &str, path: &str) -> axum::http::request::Builder {
    Request::builder()
        .method(method)
        .uri(path)
        .header(header::HOST, "127.0.0.1:8080")
}

fn config(endpoint: SocketAddr) -> Value {
    json!({
        "domains": ["example.com"],
        "resolvers": [{"name": "local", "endpoint": endpoint.to_string()}],
        "qtypes": ["A"],
        "attempts": 1,
        "timeout_ms": 1000,
        "concurrency": 1,
        "transport": "udp"
    })
}

fn post(body: &Value) -> Request<Body> {
    request("POST", "/api/v1/scans")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

fn get(path: &str) -> Request<Body> {
    request("GET", path).body(Body::empty()).unwrap()
}

async fn call(app: &Router, req: Request<Body>) -> Response {
    app.clone().oneshot(req).await.unwrap()
}

async fn json_body(response: Response) -> Value {
    let bytes = to_bytes(response.into_body(), MAX_REPORT_BYTES)
        .await
        .unwrap();
    serde_json::from_slice(&bytes).unwrap()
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

async fn fixture(nxdomain: bool) -> Fixture {
    let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let endpoint = socket.local_addr().unwrap();
    let task = tokio::spawn(async move {
        let mut buf = [0_u8; 512];
        loop {
            let (n, peer) = socket.recv_from(&mut buf).await.unwrap();
            let mut reply = buf[..n].to_vec();
            let flags = if nxdomain { 0x8183_u16 } else { 0x8180_u16 };
            reply[2..4].copy_from_slice(&flags.to_be_bytes());
            if !nxdomain {
                reply[6..8].copy_from_slice(&1_u16.to_be_bytes());
                reply
                    .extend_from_slice(&[0xc0, 0x0c, 0, 1, 0, 1, 0, 0, 1, 44, 0, 4, 192, 0, 2, 10]);
            }
            let _ = socket.send_to(&reply, peer).await;
        }
    });
    Fixture { endpoint, task }
}

#[tokio::test]
async fn report_lookup_empty_returns_404() {
    let app = router(8080);
    for path in ["/api/v1/scans/latest", "/api/v1/scans/missing/report.json"] {
        let response = call(&app, get(path)).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(
            json_body(response).await["error"]["code"],
            "report_not_found"
        );
    }
}

#[tokio::test]
async fn invalid_scan_config_rejected_before_network() {
    let app = router(8080);
    let mut cfg = config("127.0.0.1:53535".parse().unwrap());
    cfg["attempts"] = json!(0);
    let response = call(&app, post(&cfg)).await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let error = json_body(response).await;
    assert_eq!(error["error"]["code"], "invalid_config");
    assert_eq!(error["error"]["field"], "attempts");
    assert_eq!(
        call(&app, get("/api/v1/scans/latest")).await.status(),
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn scan_rejects_malformed_json() {
    let app = router(8080);
    let response = call(
        &app,
        request("POST", "/api/v1/scans")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from("{"))
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(json_body(response).await["error"]["code"], "invalid_json");
}

#[tokio::test]
async fn scan_rejects_overlarge_body() {
    let app = router(8080);
    let response = call(
        &app,
        request("POST", "/api/v1/scans")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(format!("\"{}\"", "x".repeat(17000))))
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
}

#[tokio::test]
async fn scan_rejects_foreign_origin() {
    let app = router(8080);
    let cfg = config("127.0.0.1:53535".parse().unwrap());
    let response = call(
        &app,
        request("POST", "/api/v1/scans")
            .header(header::ORIGIN, "https://foreign.invalid")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(cfg.to_string()))
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        json_body(response).await["error"]["code"],
        "forbidden_origin"
    );
}

#[tokio::test]
async fn scan_rejects_foreign_host() {
    let app = router(8080);
    let cfg = config("127.0.0.1:53535".parse().unwrap());
    let response = call(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/scans")
            .header(header::HOST, "foreign.invalid:8080")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(cfg.to_string()))
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn actual_dns_scan_returns_and_retains_report() {
    let f = fixture(false).await;
    let app = router(8080);
    let response = call(&app, post(&config(f.endpoint))).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    assert_eq!(response.headers()[header::CONTENT_TYPE], "application/json");
    let report = json_body(response).await;
    assert_eq!(report["stage"], 5);
    assert_eq!(report["run"]["stage"], 4);
    assert_eq!(report["run"]["status"], "complete");
    assert_eq!(report["run"]["counts"]["completed"], 1);
    assert_eq!(
        report["run"]["samples"][0]["attempt"]["response"]["observed_addresses"],
        json!(["192.0.2.10"])
    );
    assert_eq!(report["resolver_summaries"][0]["reply_rate_pct"], 100.0);
    assert_eq!(report["report_id"].as_str().unwrap().len(), 32);
    let retained = call(&app, get(report["report_url"].as_str().unwrap())).await;
    assert_eq!(retained.status(), StatusCode::OK);
    assert!(retained.headers().contains_key(header::CONTENT_DISPOSITION));
    assert_eq!(json_body(retained).await, report);
    assert_eq!(
        json_body(call(&app, get("/api/v1/scans/latest")).await).await,
        report
    );
}

#[tokio::test]
async fn last_report_replaced_and_invalid_request_does_not_overwrite() {
    let f = fixture(false).await;
    let app = router(8080);
    let cfg = config(f.endpoint);
    let first = json_body(call(&app, post(&cfg)).await).await;
    let mut invalid = cfg.clone();
    invalid["attempts"] = json!(0);
    assert_eq!(
        call(&app, post(&invalid)).await.status(),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        json_body(call(&app, get("/api/v1/scans/latest")).await).await,
        first
    );
    let second = json_body(call(&app, post(&cfg)).await).await;
    assert_ne!(first["report_id"], second["report_id"]);
    assert_eq!(
        call(&app, get(first["report_url"].as_str().unwrap()))
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        json_body(call(&app, get("/api/v1/scans/latest")).await).await,
        second
    );
}

#[tokio::test]
async fn negative_reply_is_http_200_and_not_address_success() {
    let f = fixture(true).await;
    let app = router(8080);
    let response = call(&app, post(&config(f.endpoint))).await;
    assert_eq!(response.status(), StatusCode::OK);
    let report = json_body(response).await;
    assert_eq!(report["resolver_summaries"][0]["rcodes"]["NXDOMAIN"], 1);
    assert_eq!(report["resolver_summaries"][0]["address_replies"], 0);
}

#[tokio::test]
async fn timeout_scan_is_http_200_without_fabricated_latency() {
    let silent = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let app = router(8080);
    let mut cfg = config(silent.local_addr().unwrap());
    cfg["timeout_ms"] = json!(150);
    let response = call(&app, post(&cfg)).await;
    assert_eq!(response.status(), StatusCode::OK);
    let report = json_body(response).await;
    assert_eq!(report["run"]["status"], "complete");
    assert_eq!(report["resolver_summaries"][0]["timeouts"], 1);
    assert!(report["resolver_summaries"][0]["latency"].is_null());
}

#[tokio::test]
async fn partial_scan_is_http_200_and_retained() {
    let silent = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let app = router_with_state(8080, AppState::with_budget(300).unwrap());
    let mut cfg = config(silent.local_addr().unwrap());
    cfg["attempts"] = json!(3);
    cfg["timeout_ms"] = json!(5000);
    let response = call(&app, post(&cfg)).await;
    assert_eq!(response.status(), StatusCode::OK);
    let report = json_body(response).await;
    assert_eq!(report["run"]["status"], "partial");
    assert_eq!(report["run"]["counts"]["budget_cancelled"], 1);
    assert_eq!(report["run"]["counts"]["not_started"], 2);
    assert_eq!(
        json_body(call(&app, get("/api/v1/scans/latest")).await).await,
        report
    );
}

#[tokio::test]
async fn simultaneous_scan_conflict_releases_after_completion() {
    let silent = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let app = router(8080);
    let cfg = config(silent.local_addr().unwrap());
    let pending = tokio::spawn(app.clone().oneshot(post(&cfg)));
    // Observe real DNS traffic before sending the second scan.
    let mut buf = [0_u8; 512];
    timeout(Duration::from_secs(2), silent.recv_from(&mut buf))
        .await
        .unwrap()
        .unwrap();
    let health = json_body(call(&app, get("/api/v1/health")).await).await;
    assert_eq!(health["scan_busy"].as_bool(), Some(true));
    let busy = call(&app, post(&cfg)).await;
    assert_eq!(busy.status(), StatusCode::CONFLICT);
    assert_eq!(json_body(busy).await["error"]["code"], "scan_busy");
    assert_eq!(pending.await.unwrap().unwrap().status(), StatusCode::OK);
    let health = json_body(call(&app, get("/api/v1/health")).await).await;
    assert_eq!(health["scan_busy"].as_bool(), Some(false));
    let f = fixture(false).await;
    assert_eq!(
        call(&app, post(&config(f.endpoint))).await.status(),
        StatusCode::OK
    );
}

#[tokio::test]
async fn disconnected_caller_does_not_release_running_scan_slot() {
    let silent = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let app = router(8080);
    let cfg = config(silent.local_addr().unwrap());
    let pending = tokio::spawn(app.clone().oneshot(post(&cfg)));
    let mut buf = [0_u8; 512];
    timeout(Duration::from_secs(2), silent.recv_from(&mut buf))
        .await
        .unwrap()
        .unwrap();
    pending.abort();
    let _ = pending.await;
    let busy = call(&app, post(&cfg)).await;
    assert_eq!(busy.status(), StatusCode::CONFLICT);
    timeout(Duration::from_secs(3), async {
        loop {
            let health = json_body(call(&app, get("/api/v1/health")).await).await;
            if health["scan_busy"].as_bool() == Some(false) {
                break;
            }
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(
        call(&app, get("/api/v1/scans/latest")).await.status(),
        StatusCode::OK
    );
}
