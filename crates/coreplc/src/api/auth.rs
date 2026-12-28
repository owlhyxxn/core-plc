use crate::config::ApiToken;
use crate::error::{Error, Result};
use axum::{
    extract::{Request, State},
    http::header::AUTHORIZATION,
    middleware::Next,
    response::Response,
};
use tracing::warn;

pub async fn require_token(
    State(token): State<ApiToken>,
    request: Request,
    next: Next,
) -> Result<Response> {
    let sent = request
        .headers()
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split_once(' '))
        .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"))
        .map(|(_, sent)| sent.trim());

    match sent {
        Some(sent) if token.matches(sent) => Ok(next.run(request).await),
        _ => {
            let reason = if sent.is_some() { "wrong token" } else { "no token" };
            warn!("API request rejected ({}): {} {}", reason, request.method(), request.uri().path());
            Err(Error::Unauthorized)
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::api;
    use crate::config::{AppConfig, ConfigFormat, ConnectionConfig};
    use crate::driver::PlcDriver;
    use crate::error::Result;
    use async_trait::async_trait;
    use axum::body::Body;
    use axum::http::{header, Request, StatusCode};
    use axum::{routing::get, Router};
    use std::time::Duration;
    use tower::ServiceExt;

    #[derive(Debug, serde::Deserialize)]
    struct Connection {}
    struct Fake;

    #[async_trait]
    impl PlcDriver for Fake {
        async fn connect(&mut self) -> Result<()> {
            Ok(())
        }
        async fn disconnect(&mut self) {}
        async fn read_words(&mut self, _: &str, count: usize) -> Result<Vec<u16>> {
            Ok(vec![0; count])
        }
        async fn write_words(&mut self, _: &str, _: &[u16]) -> Result<()> {
            Ok(())
        }
        async fn read_bits(&mut self, _: &str, count: usize) -> Result<Vec<bool>> {
            Ok(vec![false; count])
        }
        async fn write_bits(&mut self, _: &str, _: &[bool]) -> Result<()> {
            Ok(())
        }
        async fn read_string(&mut self, _: &str, _: usize) -> Result<String> {
            Ok(String::new())
        }
    }

    impl ConnectionConfig for Connection {
        fn protocol(&self) -> &'static str {
            "FAKE"
        }
        fn endpoint(&self) -> (&str, u16) {
            ("fake", 1)
        }
        fn driver(&self, _: Duration) -> Result<Box<dyn PlcDriver>> {
            Ok(Box::new(Fake))
        }
        fn routes(&self) -> Router<api::AppState> {
            Router::new().route("/api/v1/fake/status", get(|| async { "ok" }))
        }
    }

    fn config(api: &str, env_token: &str) -> std::result::Result<AppConfig<Connection>, String> {
        let yaml = format!("{{plc: {{connection: {{}}}}, api: {api}}}");
        AppConfig::from_yaml_with(&yaml, &ConfigFormat::STANDARD, |name| {
            (name == "API_TOKEN").then(|| env_token.to_string())
        })
        .map_err(|e| e.to_string())
    }

    async fn status(app: &Router, method: &str, path: &str, auth: Option<&str>) -> StatusCode {
        let mut request = Request::builder()
            .method(method)
            .uri(path)
            .header(header::CONTENT_TYPE, "application/json");
        if let Some(auth) = auth {
            request = request.header(header::AUTHORIZATION, auth);
        }
        let body = Body::from(r#"{"device": "D100", "count": 1, "values": [1]}"#);
        let response = app.clone().oneshot(request.body(body).unwrap()).await.unwrap();
        let unauthorized = response.status() == StatusCode::UNAUTHORIZED;
        assert_eq!(response.headers().contains_key(header::WWW_AUTHENTICATE), unauthorized);
        response.status()
    }

    const ROUTES: [(&str, &str); 9] = [
        ("GET", "/api/v1/plc/status"),
        ("POST", "/api/v1/plc/read/word"),
        ("POST", "/api/v1/plc/read/bit"),
        ("POST", "/api/v1/plc/read/dword"),
        ("POST", "/api/v1/plc/read/string"),
        ("POST", "/api/v1/plc/write/word"),
        ("POST", "/api/v1/plc/write/bit"),
        ("POST", "/api/v1/plc/write/dword"),
        ("GET", "/api/v1/fake/status"),
    ];

    #[tokio::test]
    async fn every_route_requires_the_token() {
        let (_state, app) = api::start(&config("{token: s3cret}", "").unwrap()).unwrap();
        for (method, path) in ROUTES {
            for auth in [
                None,
                Some("s3cret"),
                Some("Basic s3cret"),
                Some("Bearer"),
                Some("Bearer "),
                Some("Bearer s3cre"),
                Some("Bearer s3cret1"),
                Some("Bearer S3CRET"),
            ] {
                let result = status(&app, method, path, auth).await;
                assert_eq!(result, StatusCode::UNAUTHORIZED, "{path} {auth:?}");
            }
            for auth in ["Bearer s3cret", "bearer s3cret"] {
                assert_eq!(status(&app, method, path, Some(auth)).await, StatusCode::OK, "{path}");
            }
        }
        let result = status(&app, "POST", "/api/v1/plc/time_sync", None).await;
        assert_eq!(result, StatusCode::UNAUTHORIZED);
        assert_eq!(status(&app, "GET", "/api/v1/health", None).await, StatusCode::OK);
    }

    #[tokio::test]
    async fn without_token_everything_is_open() {
        let (_state, app) = api::start(&config("{}", "").unwrap()).unwrap();
        for (method, path) in ROUTES {
            assert_eq!(status(&app, method, path, None).await, StatusCode::OK, "{path}");
            assert_eq!(status(&app, method, path, Some("Bearer any")).await, StatusCode::OK, "{path}");
        }
    }

    #[test]
    fn token_settings() {
        let matches = |api: &str, env: &str, sent: &str| {
            config(api, env).unwrap().api.token.is_some_and(|token| token.matches(sent))
        };
        assert!(matches("{token: file}", "", "file"));
        assert!(matches("{token: file}", "env", "env"));
        assert!(!matches("{token: file}", "env", "file"));
        assert!(matches("{token: '0123'}", "", "0123"));
        assert!(matches("{}", "0123", "0123"));
        assert!(matches("{token: 1234}", "", "1234"));

        for wrong in ["{token: ''}", "{token: 'a b'}", "{token: 토큰}"] {
            let error = config(wrong, "").unwrap_err();
            assert!(error.contains("api.token"), "{error}");
        }
        let config = config("{token: s3cret}", "").unwrap();
        assert!(!format!("{config:?}").contains("s3cret"));
    }
}
