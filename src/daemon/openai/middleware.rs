use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use axum::{
    extract::State,
    http::{header::AUTHORIZATION, HeaderMap, Request, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    Json,
};

use super::types::{ErrorDetail, ErrorResponse};

#[derive(Clone)]
pub struct HttpAuthState {
    pub api_key: Arc<str>,
}

#[derive(Clone)]
pub struct HttpRateLimitState {
    pub limit: u64,
    pub second: Arc<AtomicU64>,
    pub count: Arc<AtomicU64>,
}

fn header_api_key(headers: &HeaderMap) -> Option<&str> {
    if let Some(value) = headers.get(AUTHORIZATION).and_then(|v| v.to_str().ok()) {
        // The auth scheme is case-insensitive (RFC 9110 section 11.1).
        if let Some((scheme, token)) = value.split_once(' ') {
            if scheme.eq_ignore_ascii_case("bearer") {
                return Some(token.trim());
            }
        }
    }

    headers.get("x-api-key").and_then(|v| v.to_str().ok())
}

pub async fn require_api_key(
    State(auth): State<HttpAuthState>,
    headers: HeaderMap,
    request: Request<axum::body::Body>,
    next: Next,
) -> Response {
    if let Some(key) = header_api_key(&headers) {
        if !key.is_empty()
            && crate::daemon::remote::token::constant_time_eq(
                key.as_bytes(),
                auth.api_key.as_bytes(),
            )
        {
            return next.run(request).await;
        }
    }

    let body = Json(ErrorResponse {
        error: ErrorDetail {
            message: "Missing or invalid API key".to_string(),
            error_type: "authentication_error".to_string(),
            code: Some("invalid_api_key".to_string()),
        },
    });
    (StatusCode::UNAUTHORIZED, body).into_response()
}

pub async fn enforce_rate_limit(
    State(rate): State<HttpRateLimitState>,
    request: Request<axum::body::Body>,
    next: Next,
) -> Response {
    let now = super::types::unix_timestamp_secs();
    let seen_second = rate.second.load(Ordering::Relaxed);

    if seen_second != now {
        if rate
            .second
            .compare_exchange(seen_second, now, Ordering::AcqRel, Ordering::Relaxed)
            .is_ok()
        {
            rate.count.store(1, Ordering::Relaxed);
        } else {
            rate.count.fetch_add(1, Ordering::Relaxed);
        }
    } else {
        rate.count.fetch_add(1, Ordering::Relaxed);
    }

    let count = rate.count.load(Ordering::Relaxed);
    if count > rate.limit {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            Json(ErrorResponse {
                error: ErrorDetail {
                    message: "Rate limit exceeded".to_string(),
                    error_type: "rate_limit_error".to_string(),
                    code: Some("rate_limited".to_string()),
                },
            }),
        )
            .into_response();
    }

    next.run(request).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::Body, middleware::from_fn_with_state, routing::get, Router};
    use tower::Service;

    const KEY: &str = "Zm9vYmFyYmF6cXV4cXV1eGNvcmdlZ3JhdWx0Z2FycGx5";

    fn app(key: &str) -> Router {
        Router::new()
            .route("/v1/models", get(|| async { "models" }))
            .layer(from_fn_with_state(
                HttpAuthState {
                    api_key: Arc::from(key),
                },
                require_api_key,
            ))
    }

    async fn call(app: Router, header: Option<(&str, String)>) -> (StatusCode, String) {
        let mut req = Request::builder().uri("/v1/models");
        if let Some((name, value)) = header {
            req = req.header(name, value);
        }
        let mut app = app;
        std::future::poll_fn(|cx| Service::<Request<Body>>::poll_ready(&mut app, cx))
            .await
            .unwrap();
        let resp = app.call(req.body(Body::empty()).unwrap()).await.unwrap();
        let status = resp.status();
        let body = axum::body::to_bytes(resp.into_body(), 1 << 16)
            .await
            .unwrap();
        (status, String::from_utf8_lossy(&body).into_owned())
    }

    #[tokio::test]
    async fn missing_or_wrong_token_is_401_json() {
        for header in [
            None,
            Some(("authorization", "Bearer nope".to_string())),
            Some(("authorization", format!("Basic {KEY}"))),
            Some(("authorization", "Bearer ".to_string())),
            Some(("authorization", format!("Bearer {KEY}x"))),
            // Correct prefix plus 256 extra bytes: must not wrap to equal.
            Some(("authorization", format!("Bearer {KEY}{}", "a".repeat(256)))),
            Some(("x-api-key", "nope".to_string())),
        ] {
            let (status, body) = call(app(KEY), header.clone()).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{header:?}");
            let json: serde_json::Value = serde_json::from_str(&body).unwrap();
            assert_eq!(json["error"]["type"], "authentication_error");
            assert_eq!(json["error"]["code"], "invalid_api_key");
        }
    }

    #[tokio::test]
    async fn correct_token_is_200() {
        for header in [
            ("authorization", format!("Bearer {KEY}")),
            ("authorization", format!("bearer {KEY}")),
            ("x-api-key", KEY.to_string()),
        ] {
            let (status, body) = call(app(KEY), Some(header.clone())).await;
            assert_eq!(status, StatusCode::OK, "{header:?}");
            assert_eq!(body, "models");
        }
    }

    #[tokio::test]
    async fn empty_configured_key_never_matches() {
        let (status, _) = call(app(""), Some(("authorization", "Bearer ".to_string()))).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        let (status, _) = call(app(""), Some(("x-api-key", String::new()))).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
}
