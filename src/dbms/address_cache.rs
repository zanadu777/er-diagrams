use std::{collections::BTreeMap, net::IpAddr, path::PathBuf, sync::Mutex};

static CACHE_LOCK: Mutex<()> = Mutex::new(());

fn cache_path() -> Result<PathBuf, String> {
    let dirs = directories::ProjectDirs::from("", "", "er-diagrams").ok_or(
        "Could not locate the application configuration directory for the server address cache.",
    )?;
    Ok(dirs.config_dir().join("server-addresses.json"))
}

fn key(host: &str, port: u16) -> String {
    format!("{}:{port}", host.trim().to_ascii_lowercase())
}

fn read(path: &std::path::Path) -> Result<BTreeMap<String, IpAddr>, String> {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map_err(|error| format!("Could not read server address cache: {error}")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(error) => Err(format!("Could not read server address cache: {error}")),
    }
}

pub fn get_at(path: &std::path::Path, host: &str, port: u16) -> Result<Option<IpAddr>, String> {
    let _guard = CACHE_LOCK
        .lock()
        .map_err(|_| "Server address cache lock is poisoned.")?;
    Ok(read(path)?.get(&key(host, port)).copied())
}

pub fn remember(host: &str, port: u16, ip: IpAddr) -> Result<(), String> {
    remember_at(&cache_path()?, host, port, ip)
}

pub fn remember_at(
    path: &std::path::Path,
    host: &str,
    port: u16,
    ip: IpAddr,
) -> Result<(), String> {
    let _guard = CACHE_LOCK
        .lock()
        .map_err(|_| "Server address cache lock is poisoned.")?;
    let mut entries = read(path)?;
    if entries.get(&key(host, port)) == Some(&ip) {
        return Ok(());
    }
    entries.insert(key(host, port), ip);
    let parent = path
        .parent()
        .ok_or("Invalid server address cache location.")?;
    std::fs::create_dir_all(parent)
        .map_err(|error| format!("Could not create server address cache directory: {error}"))?;
    let mut file = tempfile::NamedTempFile::new_in(parent)
        .map_err(|error| format!("Could not create server address cache: {error}"))?;
    serde_json::to_writer(&mut file, &entries)
        .map_err(|error| format!("Could not write server address cache: {error}"))?;
    file.persist(path)
        .map_err(|error| format!("Could not save server address cache: {}", error.error))?;
    Ok(())
}

pub async fn resolve(host: &str, port: u16) -> Result<(Vec<IpAddr>, bool), String> {
    resolve_at(&cache_path()?, host, port).await
}

pub async fn resolve_at(
    path: &std::path::Path,
    host: &str,
    port: u16,
) -> Result<(Vec<IpAddr>, bool), String> {
    let host = host.trim();
    match tokio::net::lookup_host((host, port)).await {
        Ok(addresses) => {
            let mut ips = Vec::new();
            for address in addresses {
                if matches!(address.ip(), IpAddr::V6(ip) if ip.is_unicast_link_local()) {
                    continue;
                }
                if !ips.contains(&address.ip()) {
                    ips.push(address.ip());
                }
            }
            if ips.is_empty() {
                return match get_at(path, host, port)? {
                    Some(ip) => Ok((vec![ip], true)),
                    None => Err(format!(
                        "No usable IP addresses were returned for {host}:{port}, and no previously successful address is cached."
                    )),
                };
            }
            Ok((ips, false))
        }
        Err(error) => match get_at(path, host, port)? {
            Some(ip) => Ok((vec![ip], true)),
            None => Err(format!(
                "Could not resolve {host}:{port}: {error}. No previously successful address is cached."
            )),
        },
    }
}

#[cfg(feature = "test-support")]
pub fn resolve_for_test(
    path: &std::path::Path,
    host: &str,
    port: u16,
) -> Result<(Vec<IpAddr>, bool), String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| error.to_string())?;
    runtime.block_on(resolve_at(path, host, port))
}

pub fn failed(host: &str, port: u16, cached: bool, error: impl std::fmt::Display) -> String {
    if cached {
        format!(
            "Could not resolve {host}:{port}, and the last successful IP address also failed: {error}"
        )
    } else {
        format!("Could not connect to {host}:{port}: {error}")
    }
}
