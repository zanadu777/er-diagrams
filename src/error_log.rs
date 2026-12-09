use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::Mutex,
    time::SystemTime,
};

pub const MAX_BYTES: u64 = 256 * 1024;
static WRITE_LOCK: Mutex<()> = Mutex::new(());

pub fn path(settings: &Path) -> PathBuf {
    settings.with_file_name("errors.jsonl")
}

pub fn clear(settings: &Path) -> Result<(), String> {
    let _guard = WRITE_LOCK
        .lock()
        .map_err(|_| "Error log lock is poisoned.")?;
    let log = path(settings);
    let parent = log.parent().ok_or("Invalid error log directory.")?;
    fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    fs::write(&log, []).map_err(|error| format!("{}: {error}", log.display()))?;
    let previous = log.with_file_name("errors.previous.jsonl");
    match fs::remove_file(&previous) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("{}: {error}", previous.display())),
    }
}

pub fn append(settings: &Path, operation: &str, target: &str, message: &str) -> Result<(), String> {
    let _guard = WRITE_LOCK
        .lock()
        .map_err(|_| "Error log lock is poisoned.")?;
    let log = path(settings);
    let parent = log.parent().ok_or("Invalid error log directory.")?;
    fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    let timestamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_err(|error| error.to_string())?
        .as_secs();
    let mut line = serde_json::to_vec(&serde_json::json!({
        "unix_seconds": timestamp,
        "timestamp_utc": chrono::Utc::now().to_rfc3339(),
        "severity": "ERROR",
        "version": env!("CARGO_PKG_VERSION"),
        "operation": operation.chars().take(128).collect::<String>(),
        "target": target.chars().take(512).collect::<String>(),
        "error": message.chars().take(4096).collect::<String>(),
    }))
    .map_err(|error| error.to_string())?;
    line.push(b'\n');
    let length = match fs::metadata(&log) {
        Ok(metadata) => metadata.len(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => 0,
        Err(error) => return Err(error.to_string()),
    };
    if length + line.len() as u64 > MAX_BYTES {
        let previous = log.with_file_name("errors.previous.jsonl");
        match fs::remove_file(&previous) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.to_string()),
        }
        fs::rename(&log, previous).map_err(|error| error.to_string())?;
    }
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log)
        .and_then(|mut file| file.write_all(&line))
        .map_err(|error| format!("{}: {error}", log.display()))
}
