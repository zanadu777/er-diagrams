use super::*;

#[cfg(windows)]
pub(super) fn fit_window(frame: &eframe::Frame, ctx: &egui::Context) -> Result<(), String> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::{
        Foundation::RECT,
        Graphics::Gdi::{
            GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
        },
        UI::{
            HiDpi::GetDpiForWindow,
            WindowsAndMessaging::{
                GetWindowRect, IsIconic, IsZoomed, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos,
            },
        },
    };
    let handle = frame
        .window_handle()
        .map_err(|error| format!("Cannot access window: {error}"))?;
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return Err("Expected a Windows window handle.".into());
    };
    let hwnd = handle.hwnd.get() as windows_sys::Win32::Foundation::HWND;
    // Work-area coordinates and native window bounds are physical pixels.
    unsafe {
        if IsIconic(hwnd) != 0 {
            return Ok(());
        }
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let empty_rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            rcMonitor: empty_rect,
            rcWork: empty_rect,
            dwFlags: 0,
        };
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return Err(format!(
                "Cannot read monitor bounds: {}",
                std::io::Error::last_os_error()
            ));
        }
        let mut window = empty_rect;
        if GetWindowRect(hwnd, &mut window) == 0 {
            return Err(format!(
                "Cannot read window bounds: {}",
                std::io::Error::last_os_error()
            ));
        }
        let dpi = GetDpiForWindow(hwnd);
        if dpi == 0 {
            return Err("Cannot determine window display scaling.".into());
        }
        let scale = dpi as f32 / 96.0;
        let work = Rect::from_min_max(
            Pos2::new(info.rcWork.left as f32, info.rcWork.top as f32),
            Pos2::new(info.rcWork.right as f32, info.rcWork.bottom as f32),
        );
        let current = Rect::from_min_max(
            Pos2::new(window.left as f32, window.top as f32),
            Pos2::new(window.right as f32, window.bottom as f32),
        );
        let safe = safe_bounds(current, work, scale);
        // Leave room for the native frame when constraining the client-area minimum.
        let minimum = Vec2::new(800.0, 500.0)
            .min((work.size() / scale - Vec2::new(32.0, 64.0)).max(Vec2::splat(1.0)));
        ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(minimum));
        if IsZoomed(hwnd) == 0
            && current != safe
            && SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                safe.min.x.round() as i32,
                safe.min.y.round() as i32,
                safe.width().round() as i32,
                safe.height().round() as i32,
                SWP_NOACTIVATE | SWP_NOZORDER,
            ) == 0
        {
            return Err(format!(
                "Cannot reposition window: {}",
                std::io::Error::last_os_error()
            ));
        }
    }
    Ok(())
}

#[cfg(not(windows))]
pub(super) fn fit_window(_frame: &eframe::Frame, _ctx: &egui::Context) -> Result<(), String> {
    Ok(())
}

fn safe_bounds(window: Rect, work: Rect, scale: f32) -> Rect {
    let minimum = (Vec2::new(800.0, 500.0) * scale).min(work.size());
    let size = window.size().max(minimum).min(work.size());
    let position = window.min.max(work.min).min(work.max - size);
    Rect::from_min_size(position, size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restored_window_fits_work_area_without_becoming_tiny() {
        let work = Rect::from_min_max(Pos2::new(-1280.0, 40.0), Pos2::new(0.0, 984.0));
        for (position, size) in [
            (Pos2::new(3000.0, 1000.0), Vec2::new(2400.0, 1600.0)),
            (Pos2::new(-3000.0, -500.0), Vec2::new(40.0, 30.0)),
            (Pos2::new(-1200.0, 100.0), Vec2::new(900.0, 600.0)),
        ] {
            let safe = safe_bounds(Rect::from_min_size(position, size), work, 1.0);
            assert!(work.contains_rect(safe));
            assert!(safe.width() >= 800.0 && safe.height() >= 500.0);
        }
        let current = Rect::from_min_size(Pos2::new(-1200.0, 100.0), Vec2::new(900.0, 600.0));
        assert_eq!(safe_bounds(current, work, 1.0), current);
    }

    #[test]
    fn high_dpi_and_small_displays_override_minimum_to_stay_onscreen() {
        let work = Rect::from_min_size(Pos2::ZERO, Vec2::new(640.0, 440.0));
        let tiny = Rect::from_min_size(Pos2::new(100.0, 200.0), Vec2::splat(10.0));
        assert_eq!(safe_bounds(tiny, work, 2.0), work);
        let work = Rect::from_min_size(Pos2::ZERO, Vec2::new(1920.0, 1040.0));
        let safe = safe_bounds(tiny, work, 1.5);
        assert_eq!(safe.size(), Vec2::new(1200.0, 750.0));
        assert!(work.contains_rect(safe));
    }
}
