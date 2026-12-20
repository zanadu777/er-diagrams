use crate::vault::Profile;
use std::{io, time::Duration};
use tower::Service;

pub fn validate(profile: &Profile) -> Result<(), String> {
    let url = profile.host.trim();
    let normalized = url
        .strip_prefix("libsql://")
        .map(|rest| format!("https://{rest}"))
        .unwrap_or_else(|| url.to_owned());
    let parsed = reqwest::Url::parse(&normalized)
        .map_err(|_| "Enter a valid libsql:// or https:// database URL.")?;
    let loopback = parsed.scheme() == "http" && parsed.host_str() == Some("127.0.0.1");
    if parsed.scheme() != "https" && !loopback {
        return Err("libSQL requires HTTPS (HTTP is allowed only for 127.0.0.1).".into());
    }
    if !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
        || parsed.path() != "/"
    {
        return Err("The libSQL URL must contain only the host and optional port; do not put credentials in the URL.".into());
    }
    if profile.database.trim().is_empty() {
        return Err("Enter a display name for the libSQL database.".into());
    }
    if profile.password.is_empty()
        || http::HeaderValue::from_str(&format!("Bearer {}", profile.password)).is_err()
    {
        return Err("Enter a valid libSQL authentication token.".into());
    }
    Ok(())
}

pub(super) fn redact(error: String, token: &str) -> String {
    if token.is_empty() {
        error
    } else {
        error.replace(token, "[redacted]")
    }
}

pub(super) fn runtime() -> Result<tokio::runtime::Runtime, String> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| error.to_string())
}

pub(super) async fn open(profile: &Profile) -> Result<::libsql::Connection, String> {
    validate(profile)?;
    let raw = profile.host.trim();
    let url = raw
        .strip_prefix("libsql://")
        .map(|rest| format!("https://{rest}"))
        .unwrap_or_else(|| raw.to_owned());
    let parsed = reqwest::Url::parse(&url).map_err(|_| "Invalid libSQL URL.")?;
    let host = parsed
        .host_str()
        .ok_or("libSQL URL must contain a host.")?
        .to_owned();
    let port = parsed
        .port_or_known_default()
        .ok_or("Invalid libSQL port.")?;
    let scheme = parsed.scheme().to_owned();
    let mut http = hyper::client::HttpConnector::new();
    http.enforce_http(false);
    http.set_connect_timeout(Some(Duration::from_secs(15)));
    let https = hyper_rustls::HttpsConnectorBuilder::new()
        .with_native_roots()
        .map_err(|error| format!("Could not load TLS roots: {error}"))?
        .https_or_http()
        .enable_http1()
        .wrap_connector(http);
    let connector = tower::service_fn(move |uri: http::Uri| {
        let mut inner = https.clone();
        let allowed = uri.scheme_str() == Some(scheme.as_str())
            && uri
                .host()
                .is_some_and(|candidate| candidate.eq_ignore_ascii_case(&host))
            && uri
                .port_u16()
                .unwrap_or(if scheme == "https" { 443 } else { 80 })
                == port;
        async move {
            if !allowed {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "libSQL server requested a different origin",
                )
                .into());
            }
            inner.call(uri).await
        }
    });
    let database = ::libsql::Builder::new_remote(url, profile.password.clone())
        .connector(connector)
        .build()
        .await
        .map_err(|error| redact(error.to_string(), &profile.password))?;
    database
        .connect()
        .map_err(|error| redact(error.to_string(), &profile.password))
}
