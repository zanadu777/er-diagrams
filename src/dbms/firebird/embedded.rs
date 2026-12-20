use rsfbclient::SimpleConnection;
use std::{io::Read, path::Path};

pub fn connect(path: &Path) -> Result<SimpleConnection, String> {
    let mut file = std::fs::File::open(path)
        .map_err(|error| format!("Could not open '{}': {error}", path.display()))?;
    let mut header = [0u8; 68];
    file.read_exact(&mut header)
        .map_err(|error| format!("Could not read the Firebird database header: {error}"))?;
    let page_size = u16::from_le_bytes([header[16], header[17]]);
    let ods = u16::from_le_bytes([header[18], header[19]]);
    let minor = u16::from_le_bytes([header[64], header[65]]);
    if header[0] != 1 || !matches!(page_size, 4096 | 8192 | 16384 | 32768) {
        return Err("The file does not have a valid supported Firebird database header.".into());
    }
    if !matches!(
        (ods, minor),
        (0x800b, 2) | (0x800c, 0 | 2) | (0x800d, 0 | 1)
    ) {
        return Err(format!(
            "Unsupported Firebird database format ODS {}.{minor}. Use a compatible Firebird server.",
            ods & 0x7fff
        ));
    }
    connect_embedded(path, ods == 0x800b)
}

#[cfg(all(windows, target_arch = "x86_64"))]
fn connect_embedded(path: &Path, legacy: bool) -> Result<SimpleConnection, String> {
    let runtime = std::env::current_exe()
        .map_err(|error| format!("Could not locate application: {error}"))?
        .parent()
        .ok_or("Could not locate application directory.")?
        .join("firebird")
        .join(if legacy { "2.5" } else { "5" });
    let library = runtime.join(if legacy {
        "fbembed.dll"
    } else {
        "fbclient.dll"
    });
    if !library.is_file()
        || (!legacy
            && (!runtime.join("plugins").join("engine12.dll").is_file()
                || !runtime.join("plugins").join("engine13.dll").is_file()))
    {
        return Err(format!(
            "The bundled Firebird runtime is missing components in '{}'.",
            runtime.display()
        ));
    }
    if legacy {
        preload_legacy(&library)?;
    }
    let library = library
        .to_str()
        .ok_or("The Firebird runtime path is not valid Unicode.")?;
    let path = path
        .to_str()
        .ok_or("The Firebird database path is not valid Unicode.")?;
    let path = path.strip_prefix(r"\\?\").unwrap_or(path);
    if path.starts_with(r"\\") || path.starts_with(r"UNC\") {
        return Err("Embedded Firebird databases must be on a local disk; use a Firebird server for network files.".into());
    }
    if !path.is_ascii() {
        return Err("The bundled Firebird engine cannot open this Unicode path. Move a copy to an ASCII-only local path or use a server connection.".into());
    }
    rsfbclient::builder_native()
        .with_dyn_load(library)
        .with_embedded()
        .user("SYSDBA")
        .db_name(path)
        .connect()
        .map(Into::into)
        .map_err(|error| format!("Could not open embedded Firebird database: {error}"))
}

#[cfg(all(windows, target_arch = "x86_64"))]
fn preload_legacy(path: &Path) -> Result<(), String> {
    use std::{os::windows::ffi::OsStrExt, sync::OnceLock};
    use windows_sys::Win32::System::LibraryLoader::{
        LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LoadLibraryExW,
    };
    static LOADED: OnceLock<Result<isize, String>> = OnceLock::new();
    LOADED
        .get_or_init(|| {
            let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
            let handle = unsafe {
                LoadLibraryExW(
                    wide.as_ptr(),
                    std::ptr::null_mut(),
                    LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
                )
            };
            if handle.is_null() {
                Err(format!(
                    "Could not load bundled Firebird 2.5 runtime: {}",
                    std::io::Error::last_os_error()
                ))
            } else {
                Ok(handle as isize)
            }
        })
        .as_ref()
        .map(|_| ())
        .map_err(Clone::clone)
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
fn connect_embedded(_: &Path, _: bool) -> Result<SimpleConnection, String> {
    Err("The bundled Firebird runtime is available only on Windows x64.".into())
}
