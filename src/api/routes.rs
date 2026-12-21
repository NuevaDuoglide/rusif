use axum::{
    extract::{rejection::JsonRejection, DefaultBodyLimit, Request, State},
    http::{header, HeaderValue, StatusCode},
    middleware::{self, Next},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde_json::{json, Value};

use crate::{config::build_plan, models::ScanConfig};

const INDEX: &str = include_str!("../../web/index.html");
const CSS: &str = include_str!("../../web/app.css");
const JS: &str = include_str!("../../web/app.js");

fn error_response(status: StatusCode, code: &str, message: &str, field: Option<&str>) -> Response {
    (
        status,
        Json(json!({
            "error": {
                "code": code,
                "message": message,
                "field": field
            }
        })),
    )
        .into_response()
}

async fn local_guard(State(port): State<u16>, request: Request, next: Next) -> Response {
    let host = request
        .headers()
        .get(header::HOST)
        .and_then(|h| h.to_str().ok());
    let ipv4_host = format!("127.0.0.1:{port}");
    let localhost_host = format!("localhost:{port}");
    let allowed = host == Some(ipv4_host.as_str())
        || host == Some(localhost_host.as_str())
        || (port == 80 && matches!(host, Some("localhost" | "127.0.0.1")));
    if !allowed {
        return error_response(
            StatusCode::FORBIDDEN,
            "forbidden_host",
            "Rusif accepts only its local Host header.",
            None,
        );
    }
    if let Some(origin) = request.headers().get(header::ORIGIN) {
        let expected = format!("http://{}", host.unwrap_or_default());
        if origin.to_str().ok() != Some(expected.as_str()) {
            return error_response(
                StatusCode::FORBIDDEN,
                "forbidden_origin",
                "Cross-origin requests are not allowed.",
                None,
            );
        }
    }

    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(
        "content-security-policy",
        HeaderValue::from_static(
            "default-src 'self'; script-src 'self'; style-src 'self'; connect-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'self'",
        ),
    );
    headers.insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    headers.insert("referrer-policy", HeaderValue::from_static("no-referrer"));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

async fn index() -> Html<&'static str> {
    Html(INDEX)
}

async fn css() -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "text/css; charset=utf-8")], CSS)
}

async fn js() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        JS,
    )
}

async fn health() -> Json<Value> {
    Json(json!({
        "name": "Rusif",
        "version": env!("CARGO_PKG_VERSION"),
        "stage": 1,
        "mode": "local",
        "status": "ready",
        "measurement_enabled": false
    }))
}

async fn validate_plan(payload: Result<Json<ScanConfig>, JsonRejection>) -> Response {
    let Json(config) = match payload {
        Ok(config) => config,
        Err(err) => {
            // Preserve oversized payload status; otherwise give the UI a stable error.
            let status = if err.status() == StatusCode::PAYLOAD_TOO_LARGE {
                StatusCode::PAYLOAD_TOO_LARGE
            } else if err.status() == StatusCode::UNSUPPORTED_MEDIA_TYPE {
                StatusCode::UNSUPPORTED_MEDIA_TYPE
            } else {
                StatusCode::BAD_REQUEST
            };
            return error_response(
                status,
                "invalid_json",
                "Provide a valid JSON scan configuration.",
                None,
            );
        }
    };

    match build_plan(&config) {
        Ok(plan) => Json(plan).into_response(),
        Err(err) => error_response(
            StatusCode::BAD_REQUEST,
            "invalid_config",
            &err.message,
            Some(err.field),
        ),
    }
}

async fn scans_disabled() -> Response {
    error_response(
        StatusCode::NOT_IMPLEMENTED,
        "measurement_not_available",
        "Live DNS scanning begins after Stage 1. Use /api/v1/plans for validation.",
        None,
    )
}

async fn not_found() -> Response {
    error_response(StatusCode::NOT_FOUND, "not_found", "Route not found.", None)
}

pub fn router(port: u16) -> Router {
    Router::new()
        .route("/", get(index))
        .route("/assets/app.css", get(css))
        .route("/assets/app.js", get(js))
        .route("/api/v1/health", get(health))
        .route("/api/v1/plans", post(validate_plan))
        .route("/api/v1/scans", post(scans_disabled))
        .fallback(not_found)
        .layer(DefaultBodyLimit::max(16 * 1024))
        .layer(middleware::from_fn_with_state(port, local_guard))
}
