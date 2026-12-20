//! Bounded streaming transport for Turso SQL-over-HTTP cursors.

use super::remote_protocol::{CursorDecoder, CursorEvent};
use reqwest::{Client, Url, redirect::Policy};
use std::time::Duration;
use zeroize::Zeroizing;

pub struct Connection {
    client: Client,
    origin: Url,
    base: Url,
    token: Zeroizing<String>,
    baton: Option<String>,
    usable: bool,
}

fn parse_url(input: &str) -> Result<Url, String> {
    let input = input.trim();
    let normalized = input
        .strip_prefix("turso://")
        .or_else(|| input.strip_prefix("libsql://"))
        .map(|rest| format!("https://{rest}"))
        .unwrap_or_else(|| input.to_owned());
    let url = Url::parse(&normalized).map_err(|_| "Invalid Turso database URL.")?;
    let loopback = url.scheme() == "http" && url.host_str() == Some("127.0.0.1");
    if (url.scheme() != "https" && !loopback)
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("Turso requires an HTTPS URL without credentials, query, or fragment (HTTP is allowed only for 127.0.0.1).".into());
    }
    Ok(url)
}

fn same_origin(a: &Url, b: &Url) -> bool {
    a.scheme() == b.scheme()
        && a.host_str() == b.host_str()
        && a.port_or_known_default() == b.port_or_known_default()
}

impl Connection {
    pub fn new(url: &str, token: String) -> Result<Self, String> {
        let token = Zeroizing::new(token);
        let base = parse_url(url)?;
        if base.path() != "/" {
            return Err("The Turso database URL must not contain a path.".into());
        }
        if token.is_empty()
            || reqwest::header::HeaderValue::from_str(&format!("Bearer {}", token.as_str()))
                .is_err()
        {
            return Err("Enter a valid Turso authentication token.".into());
        }
        let client = Client::builder()
            .redirect(Policy::none())
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(120))
            .build()
            .map_err(|_| "Could not initialize Turso HTTPS transport.")?;
        Ok(Self {
            client,
            origin: base.clone(),
            base,
            token,
            baton: None,
            usable: true,
        })
    }

    /// Run one statement, delivering rows as they arrive. The caller must
    /// discard emitted rows if this returns an error. Cancellation or failure
    /// makes the stream unusable because its baton may have been consumed.
    pub async fn query(
        &mut self,
        sql: &str,
        mut emit: impl FnMut(CursorEvent) -> Result<(), String>,
    ) -> Result<(), String> {
        if !self.usable {
            return Err("The Turso connection is no longer usable.".into());
        }
        self.usable = false;
        let result = self.query_inner(sql, &mut emit).await;
        if result.is_ok() {
            self.usable = true;
        } else {
            self.baton = None;
        }
        result
    }

    /// Check the server's transaction state on the same retained stream.
    pub async fn is_autocommit(&mut self) -> Result<bool, String> {
        if !self.usable {
            return Err("The Turso connection is no longer usable.".into());
        }
        self.usable = false;
        let result = self.is_autocommit_inner().await;
        if result.is_ok() {
            self.usable = true;
        } else {
            self.baton = None;
        }
        result
    }

    async fn is_autocommit_inner(&mut self) -> Result<bool, String> {
        let mut endpoint = self.base.clone();
        endpoint.set_path(&format!(
            "{}/v3/pipeline",
            endpoint.path().trim_end_matches('/')
        ));
        let mut response = self
            .client
            .post(endpoint)
            .bearer_auth(self.token.as_str())
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(
                serde_json::json!({
                    "baton": self.baton,
                    "requests": [{ "type": "get_autocommit" }]
                })
                .to_string(),
            )
            .send()
            .await
            .map_err(|_| "Turso transaction-state request failed or timed out.")?;
        if !response.status().is_success() {
            return Err(format!(
                "Turso transaction-state request returned HTTP {}.",
                response.status()
            ));
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| "Turso transaction-state response failed or timed out.")?
        {
            if bytes.len().saturating_add(chunk.len()) > 1024 * 1024 {
                return Err("Turso transaction-state response exceeds the size limit.".into());
            }
            bytes.extend_from_slice(&chunk);
        }
        let body: serde_json::Value = serde_json::from_slice(&bytes)
            .map_err(|_| "Invalid Turso transaction-state response.")?;
        let baton = body
            .get("baton")
            .and_then(serde_json::Value::as_str)
            .filter(|baton| !baton.is_empty())
            .ok_or("Turso transaction-state response did not retain its stream.")?;
        let base = match body.get("base_url") {
            None | Some(serde_json::Value::Null) => None,
            Some(serde_json::Value::String(value)) => {
                let base = parse_url(value)?;
                if !same_origin(&self.origin, &base) {
                    return Err("Turso server requested a different origin.".into());
                }
                Some(base)
            }
            _ => return Err("Invalid Turso transaction-state base URL.".into()),
        };
        let results = body
            .get("results")
            .and_then(serde_json::Value::as_array)
            .filter(|results| results.len() == 1)
            .ok_or("Invalid Turso transaction-state response.")?;
        let entry = &results[0];
        if entry.get("type").and_then(serde_json::Value::as_str) == Some("error") {
            let message = entry
                .get("error")
                .and_then(|error| error.get("message"))
                .and_then(serde_json::Value::as_str)
                .ok_or("Invalid Turso transaction-state error.")?;
            let mut message = message
                .replace(self.token.as_str(), "[redacted]")
                .replace(baton, "[redacted]");
            if let Some(old) = self.baton.as_deref().filter(|old| !old.is_empty()) {
                message = message.replace(old, "[redacted]");
            }
            return Err(format!("Turso transaction-state check failed: {message}"));
        }
        let response = entry
            .get("response")
            .ok_or("Invalid Turso transaction-state response.")?;
        if entry.get("type").and_then(serde_json::Value::as_str) != Some("ok")
            || response.get("type").and_then(serde_json::Value::as_str) != Some("get_autocommit")
        {
            return Err("Invalid Turso transaction-state response.".into());
        }
        let autocommit = response
            .get("is_autocommit")
            .and_then(serde_json::Value::as_bool)
            .ok_or("Invalid Turso transaction state.")?;
        self.baton = Some(baton.to_owned());
        if let Some(base) = base {
            self.base = base;
        }
        Ok(autocommit)
    }

    /// Close a retained server stream. A failed or cancelled close is not
    /// retried because the server may already have consumed the baton.
    pub async fn close(&mut self) -> Result<(), String> {
        if !self.usable {
            return Err("The Turso connection is no longer usable.".into());
        }
        self.usable = false;
        let Some(baton) = self.baton.take() else {
            return Ok(());
        };
        let mut endpoint = self.base.clone();
        let path = format!("{}/v3/pipeline", endpoint.path().trim_end_matches('/'));
        endpoint.set_path(&path);
        let body = serde_json::json!({
            "baton": baton,
            "requests": [{ "type": "close" }]
        });
        let mut response = self
            .client
            .post(endpoint)
            .bearer_auth(self.token.as_str())
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(body.to_string())
            .send()
            .await
            .map_err(|_| "Turso close request failed or timed out.".to_owned())?;
        if !response.status().is_success() {
            return Err(format!("Turso close returned HTTP {}.", response.status()));
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| "Turso close response failed or timed out.".to_owned())?
        {
            if bytes.len().saturating_add(chunk.len()) > 1024 * 1024 {
                return Err("Turso close response exceeds the size limit.".into());
            }
            bytes.extend_from_slice(&chunk);
        }
        let body: serde_json::Value =
            serde_json::from_slice(&bytes).map_err(|_| "Invalid Turso close response.")?;
        let results = body
            .get("results")
            .and_then(serde_json::Value::as_array)
            .ok_or("Invalid Turso close response.")?;
        if results.len() == 1
            && results[0].get("type").and_then(serde_json::Value::as_str) == Some("error")
        {
            let message = results[0]
                .get("error")
                .and_then(|error| error.get("message"))
                .and_then(serde_json::Value::as_str)
                .ok_or("Invalid Turso close error.")?;
            let mut message = message.replace(self.token.as_str(), "[redacted]");
            if !baton.is_empty() {
                message = message.replace(&baton, "[redacted]");
            }
            return Err(format!("Turso close failed: {message}"));
        }
        if results.len() != 1
            || results[0].get("type").and_then(serde_json::Value::as_str) != Some("ok")
            || results[0]
                .get("response")
                .and_then(|response| response.get("type"))
                .and_then(serde_json::Value::as_str)
                != Some("close")
        {
            return Err("Turso server did not confirm the stream was closed.".into());
        }
        Ok(())
    }

    async fn query_inner(
        &mut self,
        sql: &str,
        emit: &mut impl FnMut(CursorEvent) -> Result<(), String>,
    ) -> Result<(), String> {
        let mut endpoint = self.base.clone();
        let path = format!("{}/v3/cursor", endpoint.path().trim_end_matches('/'));
        endpoint.set_path(&path);
        let body = serde_json::json!({
            "baton": self.baton,
            "batch": { "steps": [{ "stmt": { "sql": sql, "want_rows": true } }] }
        });
        let mut response = self
            .client
            .post(endpoint)
            .bearer_auth(self.token.as_str())
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(body.to_string())
            .send()
            .await
            .map_err(|_| "Turso request failed or timed out.".to_owned())?;
        if !response.status().is_success() {
            return Err(format!("Turso server returned HTTP {}.", response.status()));
        }
        let mut decoder = CursorDecoder::default();
        let mut next_baton = None;
        let mut next_base = None;
        let result = {
            let mut handle = |event| match event {
                CursorEvent::Header { baton, base_url } => {
                    if baton.as_deref().is_none_or(str::is_empty) {
                        return Err("Turso cursor response did not retain its stream.".into());
                    }
                    if let Some(base_url) = base_url {
                        let base = parse_url(&base_url)?;
                        if !same_origin(&self.origin, &base) {
                            return Err("Turso server requested a different origin.".into());
                        }
                        next_base = Some(base);
                    }
                    next_baton = baton;
                    Ok(())
                }
                other => emit(other),
            };
            async {
                while let Some(chunk) = response
                    .chunk()
                    .await
                    .map_err(|_| "Turso response failed or timed out.".to_owned())?
                {
                    decoder.push(&chunk, &mut handle)?;
                }
                decoder.finish(&mut handle)
            }
            .await
        };
        result.map_err(|mut error| {
            for secret in [
                Some(self.token.as_str()),
                self.baton.as_deref(),
                next_baton.as_deref(),
            ]
            .into_iter()
            .flatten()
            .filter(|secret| !secret.is_empty())
            {
                error = error.replace(secret, "[redacted]");
            }
            error
        })?;
        self.baton = next_baton;
        if let Some(base) = next_base {
            self.base = base;
        }
        Ok(())
    }
}
