use crate::diagram::models::PgSslMode;
use crate::vault::Profile;
use std::{net::SocketAddr, time::Duration};

const MAX_RESPONSE_BYTES: usize = 8 * 1024 * 1024;

/// Executes one ClickHouse HTTP request while retaining the original hostname
/// for TLS and using the shared last-successful-address fallback.
pub async fn execute(profile: &Profile, sql: &str) -> Result<Vec<u8>, String> {
    let host = profile.host.trim();
    if host.is_empty() || profile.username.trim().is_empty() {
        return Err("Enter the ClickHouse host and username.".into());
    }

    let port: u16 = profile
        .port
        .trim()
        .parse()
        .map_err(|_| "Enter a valid TCP port.")?;
    if port == 0 {
        return Err("Enter a valid TCP port.".into());
    }
    let scheme = match profile.ssl_mode {
        PgSslMode::Disable => "http",
        PgSslMode::Require => "https",
        PgSslMode::Prefer => return Err("Choose Disable (HTTP) or Require (HTTPS) for ClickHouse; automatic TLS downgrade is not supported.".into()),
    };
    let authority = if host.parse::<std::net::Ipv6Addr>().is_ok() {
        format!("[{host}]")
    } else {
        host.to_owned()
    };
    let url = reqwest::Url::parse(&format!("{scheme}://{authority}:{port}/"))
        .map_err(|_| "Enter a valid ClickHouse host.".to_owned())?;
    if host.contains(['/', '?', '#', '@'])
        || url.host_str().is_none()
        || url.port_or_known_default() != Some(port)
        || !url.username().is_empty()
        || url.password().is_some()
        || url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("Enter a hostname or IP address, not a URL.".into());
    }
    let ca = if !profile.ca_file.trim().is_empty() && !profile.trust_server_certificate {
        let pem = std::fs::read(profile.ca_file.trim())
            .map_err(|error| format!("Could not read ClickHouse CA file: {error}"))?;
        Some(
            reqwest::Certificate::from_pem(&pem)
                .map_err(|error| format!("Invalid ClickHouse CA certificate: {error}"))?,
        )
    } else {
        None
    };
    let (addresses, cached) = crate::dbms::address_cache::resolve(host, port).await?;
    let mut last_error = "No usable IP addresses.".to_owned();
    for ip in addresses {
        let mut builder = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(60))
            .danger_accept_invalid_certs(profile.trust_server_certificate)
            .danger_accept_invalid_hostnames(profile.trust_server_certificate)
            .resolve(host, SocketAddr::new(ip, port));
        if let Some(cert) = &ca {
            builder = builder.add_root_certificate(cert.clone());
        }
        let client = builder
            .build()
            .map_err(|error| format!("Could not configure ClickHouse HTTP client: {error}"))?;
        let mut request = client
            .post(url.clone())
            .basic_auth(&profile.username, Some(&profile.password))
            .query(&[("wait_end_of_query", "1")]);
        if !profile.database.trim().is_empty() {
            request = request.query(&[("database", profile.database.trim())]);
        }
        let mut response = match request.body(sql.to_owned()).send().await {
            Ok(response) => response,
            Err(error) if error.is_connect() => {
                last_error = error.without_url().to_string();
                continue;
            }
            Err(error) => {
                return Err(format!(
                    "ClickHouse HTTP request failed: {}",
                    error.without_url()
                ));
            }
        };
        let status = response.status();
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|error| {
            format!(
                "Could not read ClickHouse response: {}",
                error.without_url()
            )
        })? {
            if body.len().saturating_add(chunk.len()) > MAX_RESPONSE_BYTES {
                return Err("ClickHouse response exceeded the 8 MiB limit.".into());
            }
            body.extend_from_slice(&chunk);
        }
        if !status.is_success() {
            let mut message = String::from_utf8_lossy(&body).into_owned();
            if !profile.password.is_empty() {
                message = message.replace(&profile.password, "[redacted]");
            }
            return Err(format!("ClickHouse HTTP {status}: {}", message.trim()));
        }
        crate::dbms::address_cache::remember(host, port, ip)?;
        return Ok(body);
    }
    Err(crate::dbms::address_cache::failed(
        host, port, cached, last_error,
    ))
}

#[cfg(feature = "test-support")]
pub fn execute_for_test(profile: &Profile, sql: &str) -> Result<Vec<u8>, String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("Could not start ClickHouse runtime: {error}"))?;
    runtime.block_on(execute(profile, sql))
}
