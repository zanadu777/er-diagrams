//! Initialization of the packaged SQLite extension on database connections.

use rusqlite::Connection;
#[cfg(all(windows, target_arch = "x86_64"))]
use std::sync::{Mutex, MutexGuard};

// The bundled native extension and its dependencies share process-wide state.
// Keep connection creation, use, and destruction mutually exclusive.
#[cfg(all(windows, target_arch = "x86_64"))]
static OPERATIONS: Mutex<()> = Mutex::new(());

#[cfg(all(windows, target_arch = "x86_64"))]
type Guard = MutexGuard<'static, ()>;
#[cfg(not(all(windows, target_arch = "x86_64")))]
type Guard = ();

#[cfg(all(windows, target_arch = "x86_64"))]
pub fn lock() -> Result<Guard, String> {
    OPERATIONS
        .lock()
        .map_err(|_| "SpatiaLite operation lock is poisoned.".into())
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
pub fn lock() -> Result<Guard, String> {
    Ok(())
}

#[cfg(all(windows, target_arch = "x86_64"))]
pub fn lock_for_cleanup() -> Guard {
    OPERATIONS.lock().unwrap_or_else(|error| error.into_inner())
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
pub fn lock_for_cleanup() -> Guard {}

#[cfg(all(windows, target_arch = "x86_64"))]
mod bundled {
    use super::*;
    use std::{
        ffi::{CString, c_char, c_void},
        os::windows::ffi::OsStrExt,
        path::PathBuf,
        sync::OnceLock,
    };
    use windows_sys::Win32::System::LibraryLoader::{
        GetProcAddress, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR,
        LoadLibraryExW,
    };

    struct Runtime {
        extension: PathBuf,
        directory: CString,
        configure: unsafe extern "C" fn(*mut c_void, i32, *const *const c_char),
    }
    static RUNTIME: OnceLock<Result<Runtime, String>> = OnceLock::new();

    fn load_library(path: &std::path::Path) -> Result<isize, String> {
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let handle = unsafe {
            LoadLibraryExW(
                wide.as_ptr(),
                std::ptr::null_mut(),
                LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
            )
        };
        if handle.is_null() {
            return Err(format!(
                "Could not load {}: {}",
                path.display(),
                std::io::Error::last_os_error()
            ));
        }
        Ok(handle as isize)
    }

    fn runtime() -> Result<&'static Runtime, String> {
        RUNTIME
            .get_or_init(|| {
                let executable = std::env::current_exe().map_err(|error| error.to_string())?;
                let directory = executable
                    .parent()
                    .ok_or("Cannot find application directory.")?
                    .join("spatialite");
                let data = directory.join("proj.db");
                if !data.is_file() {
                    return Err(format!(
                        "Packaged SpatiaLite data is missing: {}",
                        data.display()
                    ));
                }
                let text = directory
                    .to_str()
                    .ok_or("The SpatiaLite path is not valid Unicode.")?;
                let directory_c = CString::new(text).map_err(|error| error.to_string())?;
                let extension = directory.join("mod_spatialite.dll");
                load_library(&extension)?;
                let proj = load_library(&directory.join("libproj-25.dll"))?;
                let symbol = unsafe {
                    GetProcAddress(proj as _, c"proj_context_set_search_paths".as_ptr().cast())
                }
                .ok_or("Packaged PROJ library is missing its search-path function.")?;
                let configure = unsafe {
                    std::mem::transmute::<
                        unsafe extern "system" fn() -> isize,
                        unsafe extern "C" fn(*mut c_void, i32, *const *const c_char),
                    >(symbol)
                };
                Ok(Runtime {
                    extension,
                    directory: directory_c,
                    configure,
                })
            })
            .as_ref()
            .map_err(Clone::clone)
    }

    pub fn configure_thread(_guard: &Guard) -> Result<(), String> {
        let runtime = runtime()?;
        let paths = [runtime.directory.as_ptr()];
        unsafe { (runtime.configure)(std::ptr::null_mut(), 1, paths.as_ptr()) };
        Ok(())
    }

    pub fn initialize(connection: &Connection, guard: &Guard) -> Result<(), String> {
        configure_thread(guard)?;
        let runtime = runtime()?;
        // The connection is new and no SQL is run while extension loading is enabled.
        unsafe { connection.load_extension_enable() }
            .map_err(|error| format!("Could not enable SpatiaLite loading: {error}"))?;
        let result = unsafe {
            connection.load_extension(&runtime.extension, Some("sqlite3_modspatialite_init"))
        };
        let disabled = connection.load_extension_disable();
        disabled.map_err(|error| format!("Could not disable SQLite extension loading: {error}"))?;
        result.map_err(|error| format!("Could not initialize packaged SpatiaLite: {error}"))
    }
}

#[cfg(all(windows, target_arch = "x86_64"))]
pub use bundled::{configure_thread, initialize};

#[cfg(not(all(windows, target_arch = "x86_64")))]
pub fn initialize(_connection: &Connection, _guard: &Guard) -> Result<(), String> {
    Ok(())
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
pub fn configure_thread(_guard: &Guard) -> Result<(), String> {
    Ok(())
}
