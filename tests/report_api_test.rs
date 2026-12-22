use axum::{
    body::{to_bytes, Body},
    http::{header, Request, StatusCode},
    response::Response,
    Router,
};
use rusif::{
    api::{
        router,
        routes::router_with_state,
        state::{AppState, MAX_REPORT_BYTES},
    },
    report::csv::MAX_CSV_BYTES,
};
use serde_json::{json, Value};
use tokio::net::UdpSocket;
use tower::ServiceExt;

fn req(method: &str, path: &str) -> axum::http::request::Builder {
    Request::builder()
        .method(method)
        .uri(path)
        .header(header::HOST, "127.0.0.1:8080")
}

async fn call(app: &Router, request: Request<Body>) -> Response {
    app.clone().oneshot(request).await.unwrap()
}
async fn body(response: Response) -> Value {
    serde_json::from_slice(
        &to_bytes(response.into_body(), MAX_REPORT_BYTES)
            .await
            .unwrap(),
    )
    .unwrap()
}
async fn post(app: &Router, config: &Value) -> Response {
    call(
        app,
        req("POST", "/api/v1/scans")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(config.to_string()))
            .unwrap(),
    )
    .await
}
async fn get(app: &Router, path: &str) -> Response {
    call(app, req("GET", path).body(Body::empty()).unwrap()).await
}
fn config(endpoint: std::net::SocketAddr, attempts: u32, timeout_ms: u64) -> Value {
    json!({"domains":["example.com"],"resolvers":[{"name":"local","endpoint":endpoint.to_string()}],
        "qtypes":["A"],"attempts":attempts,"timeout_ms":timeout_ms,"concurrency":1,"transport":"udp"})
}
async fn read_csv(response: Response) -> Vec<csv::StringRecord> {
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "text/csv; charset=utf-8"
    );
    assert!(response.headers().contains_key(header::CONTENT_DISPOSITION));
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    let bytes = to_bytes(response.into_body(), MAX_CSV_BYTES).await.unwrap();
    csv::Reader::from_reader(bytes.as_ref())
        .records()
        .collect::<Result<Vec<_>, _>>()
        .unwrap()
}

#[tokio::test]
async fn missing_csv_is_structured_404() {
    let app = router(8080);
    let res = get(&app, "/api/v1/scans/missing/samples.csv").await;
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
    assert_eq!(body(res).await["error"]["code"], "report_not_found");
}

#[tokio::test]
async fn actual_dns_report_exports_same_valid_reply_and_old_csv_expires() {
    let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let endpoint = socket.local_addr().unwrap();
    let fixture = tokio::spawn(async move {
        let mut buf = [0_u8; 512];
        loop {
            let (n, peer) = socket.recv_from(&mut buf).await.unwrap();
            let mut reply = buf[..n].to_vec();
            reply[2..4].copy_from_slice(&0x8180_u16.to_be_bytes());
            reply[6..8].copy_from_slice(&1_u16.to_be_bytes());
            reply.extend_from_slice(&[0xc0, 0x0c, 0, 1, 0, 1, 0, 0, 1, 44, 0, 4, 192, 0, 2, 10]);
            let _ = socket.send_to(&reply, peer).await;
        }
    });
    let app = router(8080);
    let cfg = config(endpoint, 2, 1000);
    let res = post(&app, &cfg).await;
    assert_eq!(res.status(), StatusCode::OK);
    let first = body(res).await;
    assert_eq!(
        first["analytics"]["overall"]["outcomes"]["noerror_address"],
        2
    );
    let path = first["csv_url"].as_str().unwrap();
    let rows = read_csv(get(&app, path).await).await;
    assert_eq!(rows.len(), 2);
    for (i, row) in rows.iter().enumerate() {
        assert_eq!(&row[0], first["report_id"].as_str().unwrap());
        assert_eq!(row[4].parse::<usize>().unwrap(), i + 1);
        assert_eq!(&row[11], "response");
        assert_eq!(&row[21], "NOERROR");
        assert_eq!(&row[22], "192.0.2.10");
    }
    let second = body(post(&app, &cfg).await).await;
    assert_ne!(first["report_id"], second["report_id"]);
    assert_eq!(get(&app, path).await.status(), StatusCode::NOT_FOUND);
    fixture.abort();
}

#[tokio::test]
async fn partial_report_csv_retains_cancelled_and_never_started_jobs() {
    let silent = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let app = router_with_state(8080, AppState::with_budget(300).unwrap());
    let res = post(&app, &config(silent.local_addr().unwrap(), 3, 5000)).await;
    assert_eq!(res.status(), StatusCode::OK);
    let report = body(res).await;
    assert_eq!(report["run"]["status"], "partial");
    assert_eq!(
        report["analytics"]["overall"]["outcomes"]["budget_cancelled"],
        1
    );
    assert_eq!(report["analytics"]["overall"]["outcomes"]["not_started"], 2);
    assert!(report["analytics"]["overall"]["reply_rate_pct"].is_null());
    let rows = read_csv(get(&app, report["csv_url"].as_str().unwrap()).await).await;
    assert_eq!(rows.len(), 3);
    assert_eq!(&rows[0][10], "budget_cancelled");
    assert_eq!(&rows[1][10], "not_started");
    assert_eq!(&rows[1][15], "");
    assert!(rows
        .iter()
        .all(|row| row[11].is_empty() && row[18].is_empty()));
}

#[tokio::test]
async fn csv_route_keeps_local_origin_guard() {
    let app = router(8080);
    let response = call(
        &app,
        req("GET", "/api/v1/scans/missing/samples.csv")
            .header(header::ORIGIN, "https://foreign.invalid")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}
