use axum::{
    body::{to_bytes, Body},
    http::{header, Request, StatusCode},
    response::Response,
};
use rusif::api::router;
use serde_json::{json, Value};
use tower::ServiceExt;

fn request(method: &str, path: &str) -> axum::http::request::Builder {
    Request::builder()
        .method(method)
        .uri(path)
        .header(header::HOST, "127.0.0.1:8080")
}

async fn call(request: Request<Body>) -> Response {
    router(8080).oneshot(request).await.unwrap()
}

async fn json_body(response: Response) -> Value {
    serde_json::from_slice(&to_bytes(response.into_body(), 1024 * 1024).await.unwrap()).unwrap()
}

fn example() -> Value {
    serde_json::from_str(include_str!("../examples/scan.json")).unwrap()
}

async fn post_plan(body: Value) -> Response {
    call(
        request("POST", "/api/v1/plans")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap(),
    )
    .await
}

#[tokio::test]
async fn health_reports_stage_five() {
    let response = call(
        request("GET", "/api/v1/health")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    assert_eq!(body["stage"], json!(5));
    assert_eq!(body["measurement_enabled"], json!(true));
    assert_eq!(body["scan_busy"], json!(false));
    assert_eq!(body["mode"], json!("local"));
}

#[tokio::test]
async fn embedded_assets_and_security_headers() {
    for (path, content_type) in [
        ("/", "text/html"),
        ("/assets/app.css", "text/css"),
        ("/assets/app.js", "text/javascript"),
    ] {
        let response = call(request("GET", path).body(Body::empty()).unwrap()).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert!(response.headers()[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .starts_with(content_type));
        assert!(response.headers().contains_key("content-security-policy"));
        assert_eq!(response.headers()["x-content-type-options"], "nosniff");
        assert!(!to_bytes(response.into_body(), 1024 * 1024)
            .await
            .unwrap()
            .is_empty());
    }
}

#[tokio::test]
async fn valid_plan_is_dry_run_and_correct_count() {
    let response = post_plan(example()).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    assert_eq!(body["dry_run"], json!(true));
    assert_eq!(body["planned_attempts"], json!(30));
    assert_eq!(body["domains"][0], json!("example.com."));
    assert!(body.get("measurements").is_none());
}

#[tokio::test]
async fn invalid_config_is_structured_400() {
    let mut body = example();
    body["domains"] = json!(["https://example.com"]);
    let response = post_plan(body).await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let body = json_body(response).await;
    assert_eq!(body["error"]["code"], json!("invalid_config"));
    assert_eq!(body["error"]["field"], json!("domains"));
}

#[tokio::test]
async fn invalid_json_is_structured_400() {
    let response = call(
        request("POST", "/api/v1/plans")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from("{"))
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        json_body(response).await["error"]["code"],
        json!("invalid_json")
    );
}

#[tokio::test]
async fn rejects_non_json() {
    let response = call(
        request("POST", "/api/v1/plans")
            .body(Body::from("x"))
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
}

#[tokio::test]
async fn rejects_large_request_body() {
    let response = call(
        request("POST", "/api/v1/plans")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(format!("\"{}\"", "a".repeat(20_000))))
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
}

#[tokio::test]
async fn rejects_foreign_host() {
    let response = call(
        Request::builder()
            .uri("/api/v1/health")
            .header(header::HOST, "example.invalid:8080")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn rejects_cross_origin() {
    let response = call(
        request("POST", "/api/v1/plans")
            .header(header::ORIGIN, "https://example.invalid")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(example().to_string()))
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn accepts_same_origin() {
    let response = call(
        request("POST", "/api/v1/plans")
            .header(header::ORIGIN, "http://127.0.0.1:8080")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(example().to_string()))
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn live_scan_rejects_missing_json() {
    let response = call(
        request("POST", "/api/v1/scans")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
    assert_eq!(
        json_body(response).await["error"]["code"],
        json!("invalid_json")
    );
}

#[tokio::test]
async fn unknown_route_is_404() {
    let response = call(request("GET", "/unknown").body(Body::empty()).unwrap()).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}
