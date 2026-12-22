use axum::{
    extract::{rejection::JsonRejection, DefaultBodyLimit, Path, Request, State},
    http::{header, HeaderValue, StatusCode},
    middleware::{self, Next},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde_json::{json, Value};

use crate::{
    api::state::{encode_report, AppState, ReportError, StoredReport, MAX_REPORT_BYTES},
    config::build_plan,
    engine::scheduler::{run_scan_with_budget, ScanError},
    error::ValidationError,
    models::ScanConfig,
    report::{
        csv::{encode_samples, CsvExportError, MAX_CSV_BYTES},
        json::build_report,
    },
};

const INDEX: &str = include_str!("../../web/index.html");
const CSS: &str = include_str!("../../web/app.css");
const JS: &str = include_str!("../../web/app.js");

fn error_response(status: StatusCode, code: &str, message: &str, field: Option<&str>) -> Response {
    (
        status,
        Json(json!({ "error": { "code": code, "message": message, "field": field } })),
    )
        .into_response()
}

struct ApiError {
    status: StatusCode,
    code: &'static str,
    message: String,
    field: Option<&'static str>,
}

impl ApiError {
    fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
            field: None,
        }
    }

    fn invalid_config(err: ValidationError) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            code: "invalid_config",
            message: err.message,
            field: Some(err.field),
        }
    }

    fn internal() -> Self {
        Self::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "engine_error",
            "Scan engine could not produce a report.",
        )
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        error_response(self.status, self.code, &self.message, self.field)
    }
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

async fn health(State(state): State<AppState>) -> Json<Value> {
    Json(json!({
        "name": "Rusif",
        "version": env!("CARGO_PKG_VERSION"),
        "stage": 5,
        "mode": "local",
        "status": "ready",
        "measurement_enabled": true,
        "scan_busy": state.busy(),
        "overall_budget_ms": state.budget_ms,
        "max_report_bytes": MAX_REPORT_BYTES,
        "max_csv_bytes": MAX_CSV_BYTES,
        "analytics_version": 1,
        "csv_enabled": true
    }))
}

fn parse_config(payload: Result<Json<ScanConfig>, JsonRejection>) -> Result<ScanConfig, ApiError> {
    payload.map(|Json(config)| config).map_err(|err| {
        let status = match err.status() {
            StatusCode::PAYLOAD_TOO_LARGE => StatusCode::PAYLOAD_TOO_LARGE,
            StatusCode::UNSUPPORTED_MEDIA_TYPE => StatusCode::UNSUPPORTED_MEDIA_TYPE,
            _ => StatusCode::BAD_REQUEST,
        };
        ApiError::new(
            status,
            "invalid_json",
            "Provide a valid JSON scan configuration.",
        )
    })
}

async fn validate_plan(
    payload: Result<Json<ScanConfig>, JsonRejection>,
) -> Result<impl IntoResponse, ApiError> {
    let config = parse_config(payload)?;
    let plan = build_plan(&config).map_err(ApiError::invalid_config)?;
    Ok(Json(plan))
}

async fn execute_scan(state: &AppState, config: &ScanConfig) -> Result<StoredReport, ApiError> {
    let run = run_scan_with_budget(config, state.budget_ms)
        .await
        .map_err(|err| match err {
            ScanError::InvalidConfig(err) => ApiError::invalid_config(err),
            ScanError::InvalidBudget => ApiError::internal(),
        })?;
    let report_id = format!("{:032x}", rand::random::<u128>());
    let report = build_report(run, report_id.clone());
    let body = encode_report(&report, MAX_REPORT_BYTES).map_err(|err| match err {
        ReportError::TooLarge => ApiError::new(
            StatusCode::INSUFFICIENT_STORAGE,
            "report_too_large",
            "Report exceeds the local 8 MiB retention limit; use a smaller scan.",
        ),
        ReportError::Serialization => ApiError::internal(),
    })?;
    let csv = encode_samples(&report, MAX_CSV_BYTES)
        .map_err(|err| match err {
            CsvExportError::TooLarge => ApiError::new(
                StatusCode::INSUFFICIENT_STORAGE,
                "csv_too_large",
                "CSV exceeds the local 8 MiB retention limit; use a smaller scan.",
            ),
            CsvExportError::Encoding => ApiError::internal(),
        })?
        .into();
    let retained = StoredReport {
        id: report_id,
        body,
        csv,
    };
    state.retain(retained.clone()).await;
    Ok(retained)
}

fn report_response(report: StoredReport, download: bool) -> Response {
    let mut response = ([(header::CONTENT_TYPE, "application/json")], report.body).into_response();
    if download {
        response.headers_mut().insert(
            header::CONTENT_DISPOSITION,
            HeaderValue::from_static("attachment; filename=\"rusif-report.json\""),
        );
    }
    response
}

async fn start_scan(
    State(state): State<AppState>,
    payload: Result<Json<ScanConfig>, JsonRejection>,
) -> Result<Response, ApiError> {
    let config = parse_config(payload)?;
    build_plan(&config).map_err(ApiError::invalid_config)?;
    let permit = state.try_begin().ok_or_else(|| {
        ApiError::new(
            StatusCode::CONFLICT,
            "scan_busy",
            "Another scan is running. Wait until it finishes.",
        )
    })?;
    // The single bounded task owns its permit through the full execution and
    // report retention. If the client disconnects, it finishes within the
    // engine budget instead of releasing admission while sockets still run.
    let worker = tokio::spawn(async move {
        let result = execute_scan(&state, &config).await;
        drop(permit);
        result
    });
    let report = worker.await.map_err(|_| ApiError::internal())??;
    Ok(report_response(report, false))
}

fn missing_report() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "report_not_found", "No matching retained report. Reports are replaced by the next successful scan or lost on restart.")
}

async fn latest_report(State(state): State<AppState>) -> Result<Response, ApiError> {
    let report = state.latest().await.ok_or_else(missing_report)?;
    Ok(report_response(report, false))
}

async fn download_report(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let report = state
        .latest()
        .await
        .filter(|report| report.id == id)
        .ok_or_else(missing_report)?;
    Ok(report_response(report, true))
}

async fn download_csv(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let report = state
        .latest()
        .await
        .filter(|report| report.id == id)
        .ok_or_else(missing_report)?;
    let mut response = (
        [(header::CONTENT_TYPE, "text/csv; charset=utf-8")],
        report.csv,
    )
        .into_response();
    response.headers_mut().insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_static("attachment; filename=\"rusif-samples.csv\""),
    );
    Ok(response)
}

async fn not_found() -> Response {
    error_response(StatusCode::NOT_FOUND, "not_found", "Route not found.", None)
}

pub fn router(port: u16) -> Router {
    router_with_state(port, AppState::default())
}

/// Keep the same production router in integration tests with an injected
/// shortened budget. State is shared by every clone of the returned router.
pub fn router_with_state(port: u16, state: AppState) -> Router {
    Router::new()
        .route("/", get(index))
        .route("/assets/app.css", get(css))
        .route("/assets/app.js", get(js))
        .route("/api/v1/health", get(health))
        .route("/api/v1/plans", post(validate_plan))
        .route("/api/v1/scans", post(start_scan))
        .route("/api/v1/scans/latest", get(latest_report))
        .route("/api/v1/scans/{id}/report.json", get(download_report))
        .route("/api/v1/scans/{id}/samples.csv", get(download_csv))
        .fallback(not_found)
        .layer(DefaultBodyLimit::max(16 * 1024))
        .layer(middleware::from_fn_with_state(port, local_guard))
        .with_state(state)
}
