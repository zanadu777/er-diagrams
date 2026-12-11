#[cfg(windows)]
mod native;
#[cfg(windows)]
pub use native::{Event, NativeEditor, Palette};
