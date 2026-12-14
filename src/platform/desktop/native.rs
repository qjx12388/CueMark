#[cfg(any(target_os = "windows", target_os = "linux"))]
use crate::config::HoldKey;
use crate::geometry::{Point, Rect};
use crate::software_render::RgbaBuffer;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DisplayInfo {
    pub id: u32,
    pub frame: Rect,
    pub scale: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlobalPointerState {
    pub position: Point,
    pub left_down: bool,
    pub right_down: bool,
    pub hold_key_down: bool,
}

pub fn active_display_for_point(displays: &[DisplayInfo], pt: Point) -> DisplayInfo {
    if let Some(found) = displays.iter().find(|d| d.frame.contains(pt)) {
        return *found;
    }
    displays
        .iter()
        .copied()
        .min_by(|a, b| {
            let da = a.frame.center().distance_to(pt);
            let db = b.frame.center().distance_to(pt);
            da.total_cmp(&db)
        })
        .unwrap_or(DisplayInfo {
            id: 0,
            frame: Rect::new(0.0, 0.0, 1920.0, 1080.0),
            scale: 1.0,
        })
}

pub fn copy_rgba_to_clipboard(buf: &RgbaBuffer) -> Result<(), String> {
    let mut clipboard =
        arboard::Clipboard::new().map_err(|e| format!("failed to access clipboard: {e}"))?;
    let image = arboard::ImageData {
        width: buf.width as usize,
        height: buf.height as usize,
        bytes: std::borrow::Cow::Borrowed(&buf.pixels),
    };
    clipboard
        .set_image(image)
        .map_err(|e| format!("failed to copy image to clipboard: {e}"))
}

#[cfg(target_os = "windows")]
mod imp {
    use super::{DisplayInfo, GlobalPointerState};
    #[cfg(any(target_os = "windows", target_os = "linux"))]
use crate::config::HoldKey;
    use crate::geometry::{Point, Rect};
    use crate::software_render::RgbaBuffer;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Foundation::{LPARAM, POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC,
        DIB_RGB_COLORS, DeleteDC, DeleteObject, EnumDisplayMonitors, GetDC, GetDIBits,
        GetDeviceCaps, GetMonitorInfoW, HDC, HMONITOR, LOGPIXELSX, MONITORINFO, ReleaseDC,
        SRCCOPY, SelectObject,
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, VK_CAPITAL, VK_LBUTTON, VK_RBUTTON, VK_RMENU,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetCursorPos, GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN, SetWindowDisplayAffinity,
        WDA_EXCLUDEFROMCAPTURE,
    };
    use windows_sys::core::BOOL;

    fn system_scale() -> f64 {
        let hdc = unsafe { GetDC(std::ptr::null_mut()) };
        if hdc.is_null() {
            return 1.0;
        }
        let dpi = unsafe { GetDeviceCaps(hdc, LOGPIXELSX as i32) };
        unsafe {
            ReleaseDC(std::ptr::null_mut(), hdc);
        }
        if dpi > 0 {
            (dpi as f64 / 96.0).clamp(1.0, 4.0)
        } else {
            1.0
        }
    }

    unsafe extern "system" fn monitor_enum_proc(
        hmonitor: HMONITOR,
        _hdc: HDC,
        _lprc: *mut RECT,
        dwdata: LPARAM,
    ) -> BOOL {
        let out = unsafe { &mut *(dwdata as *mut Vec<(u32, RECT)>) };
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            rcMonitor: RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            },
            rcWork: RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            },
            dwFlags: 0,
        };
        if unsafe { GetMonitorInfoW(hmonitor, &mut info) } != 0 {
            let id = out.len() as u32;
            out.push((id, info.rcMonitor));
        }
        1
    }

    pub fn enumerate_displays() -> Vec<DisplayInfo> {
        let scale = system_scale();
        let mut raw: Vec<(u32, RECT)> = Vec::new();
        let ptr = (&raw mut raw) as LPARAM;
        unsafe {
            EnumDisplayMonitors(std::ptr::null_mut(), std::ptr::null(), Some(monitor_enum_proc), ptr);
        }
        let mut displays: Vec<DisplayInfo> = raw
            .into_iter()
            .filter_map(|(id, r)| {
                let w = (r.right - r.left) as f64 / scale;
                let h = (r.bottom - r.top) as f64 / scale;
                if w > 1.0 && h > 1.0 {
                    Some(DisplayInfo {
                        id,
                        frame: Rect::new(r.left as f64 / scale, r.top as f64 / scale, w, h),
                        scale,
                    })
                } else {
                    None
                }
            })
            .collect();

        if displays.is_empty() {
            let w = unsafe { GetSystemMetrics(SM_CXSCREEN) }.max(1280) as f64 / scale;
            let h = unsafe { GetSystemMetrics(SM_CYSCREEN) }.max(720) as f64 / scale;
            displays.push(DisplayInfo {
                id: 0,
                frame: Rect::new(0.0, 0.0, w, h),
                scale,
            });
        }
        displays
    }

    pub fn poll_global_pointer(hold_key: HoldKey) -> Option<GlobalPointerState> {
        let mut pt = POINT { x: 0, y: 0 };
        if unsafe { GetCursorPos(&mut pt) } == 0 {
            return None;
        }
        let scale = system_scale();
        let left_down = (unsafe { GetAsyncKeyState(i32::from(VK_LBUTTON)) }) < 0;
        let right_down = (unsafe { GetAsyncKeyState(i32::from(VK_RBUTTON)) }) < 0;
        let hold_key_down = match hold_key {
            HoldKey::CapsLock => (unsafe { GetAsyncKeyState(i32::from(VK_CAPITAL)) }) < 0,
            HoldKey::RightOption => (unsafe { GetAsyncKeyState(i32::from(VK_RMENU)) }) < 0,
            HoldKey::Fn => false,
        };
        Some(GlobalPointerState {
            position: Point::new(pt.x as f64 / scale, pt.y as f64 / scale),
            left_down,
            right_down,
            hold_key_down,
        })
    }

    pub fn exclude_window_from_capture(cc: &eframe::CreationContext<'_>) {
        if let Ok(handle) = cc.window_handle()
            && let RawWindowHandle::Win32(win32) = handle.as_raw()
        {
            let hwnd = win32.hwnd.get() as *mut core::ffi::c_void;
            unsafe {
                let _ = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
            }
        }
    }

    pub fn capture_region_rgba(physical_frame: Rect) -> Option<RgbaBuffer> {
        let x = physical_frame.x.round() as i32;
        let y = physical_frame.y.round() as i32;
        let w = (physical_frame.width.round() as i32).max(1);
        let h = (physical_frame.height.round() as i32).max(1);

        let screen_dc = unsafe { GetDC(std::ptr::null_mut()) };
        if screen_dc.is_null() {
            return None;
        }
        let mem_dc = unsafe { CreateCompatibleDC(screen_dc) };
        if mem_dc.is_null() {
            unsafe { ReleaseDC(std::ptr::null_mut(), screen_dc) };
            return None;
        }
        let bmp = unsafe { CreateCompatibleBitmap(screen_dc, w, h) };
        if bmp.is_null() {
            unsafe {
                DeleteDC(mem_dc);
                ReleaseDC(std::ptr::null_mut(), screen_dc);
            }
            return None;
        }

        let prev = unsafe { SelectObject(mem_dc, bmp) };
        let ok = unsafe { BitBlt(mem_dc, 0, 0, w, h, screen_dc, x, y, SRCCOPY) } != 0;

        let mut out = None;
        if ok {
            let mut bmi = BITMAPINFO::default();
            bmi.bmiHeader = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            };
            let mut bgra = vec![0u8; (w as usize) * (h as usize) * 4];
            let lines = unsafe {
                GetDIBits(
                    mem_dc,
                    bmp,
                    0,
                    h as u32,
                    bgra.as_mut_ptr().cast(),
                    &mut bmi,
                    DIB_RGB_COLORS,
                )
            };
            if lines == h {
                for px in bgra.as_chunks_mut::<4>().0 {
                    let b = px[0];
                    let g = px[1];
                    let r = px[2];
                    *px = [r, g, b, 255];
                }
                out = RgbaBuffer::from_rgba(w as u32, h as u32, bgra);
            }
        }

        unsafe {
            SelectObject(mem_dc, prev);
            DeleteObject(bmp);
            DeleteDC(mem_dc);
            ReleaseDC(std::ptr::null_mut(), screen_dc);
        }
        out
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use super::{DisplayInfo, GlobalPointerState};
    #[cfg(any(target_os = "windows", target_os = "linux"))]
use crate::config::HoldKey;
    use crate::geometry::{Point, Rect};
    use crate::software_render::RgbaBuffer;
    use std::cell::RefCell;
    use x11rb::connection::Connection;
    use x11rb::protocol::randr;
    use x11rb::protocol::xproto::{self, ImageFormat, KeyButMask};
    use x11rb::rust_connection::RustConnection;

    struct X11State {
        conn: RustConnection,
        root: u32,
    }

    thread_local! {
        static X11_CLIENT: RefCell<Option<X11State>> = const { RefCell::new(None) };
    }

    fn with_x11<T>(f: impl FnOnce(&X11State) -> Option<T>) -> Option<T> {
        X11_CLIENT.with(|cell| {
            let mut slot = cell.borrow_mut();
            if slot.is_none()
                && let Ok((conn, screen_num)) = x11rb::connect(None)
                && let Some(screen) = conn.setup().roots.get(screen_num)
            {
                *slot = Some(X11State {
                    root: screen.root,
                    conn,
                });
            }
            let state = slot.as_ref()?;
            let res = f(state);
            if res.is_none() {
                // Reset cached connection if the display server restarted or disconnected.
                if xproto::get_geometry(&state.conn, state.root)
                    .ok()
                    .and_then(|c| c.reply().ok())
                    .is_none()
                {
                    *slot = None;
                }
            }
            res
        })
    }

    pub fn enumerate_displays() -> Vec<DisplayInfo> {
        if let Some(list) = with_x11(|state| {
            let mut displays = Vec::new();
            if let Ok(cookie) = randr::get_screen_resources_current(&state.conn, state.root)
                && let Ok(res) = cookie.reply()
            {
                for (idx, &crtc) in res.crtcs.iter().enumerate() {
                    if let Ok(c) =
                        randr::get_crtc_info(&state.conn, crtc, x11rb::CURRENT_TIME)
                        && let Ok(info) = c.reply()
                        && info.width > 0
                        && info.height > 0
                    {
                        displays.push(DisplayInfo {
                            id: idx as u32,
                            frame: Rect::new(
                                f64::from(info.x),
                                f64::from(info.y),
                                f64::from(info.width),
                                f64::from(info.height),
                            ),
                            scale: 1.0,
                        });
                    }
                }
            }
            if displays.is_empty()
                && let Some(screen) = state.conn.setup().roots.first()
            {
                displays.push(DisplayInfo {
                    id: 0,
                    frame: Rect::new(
                        0.0,
                        0.0,
                        f64::from(screen.width_in_pixels),
                        f64::from(screen.height_in_pixels),
                    ),
                    scale: 1.0,
                });
            }
            Some(displays)
        }) && !list.is_empty()
        {
            return list;
        }

        vec![DisplayInfo {
            id: 0,
            frame: Rect::new(0.0, 0.0, 1920.0, 1080.0),
            scale: 1.0,
        }]
    }

    pub fn poll_global_pointer(hold_key: HoldKey) -> Option<GlobalPointerState> {
        with_x11(|state| {
            let reply = xproto::query_pointer(&state.conn, state.root)
                .ok()?
                .reply()
                .ok()?;
            let mask = u16::from(reply.mask);
            let left_down = (mask & u16::from(KeyButMask::BUTTON1)) != 0;
            let right_down = (mask & u16::from(KeyButMask::BUTTON3)) != 0;
            let hold_key_down = match hold_key {
                HoldKey::CapsLock => (mask & u16::from(KeyButMask::LOCK)) != 0,
                HoldKey::RightOption => (mask & u16::from(KeyButMask::MOD1)) != 0,
                HoldKey::Fn => false,
            };
            Some(GlobalPointerState {
                position: Point::new(f64::from(reply.root_x), f64::from(reply.root_y)),
                left_down,
                right_down,
                hold_key_down,
            })
        })
    }

    pub fn exclude_window_from_capture(_cc: &eframe::CreationContext<'_>) {}

    pub fn capture_region_rgba(physical_frame: Rect) -> Option<RgbaBuffer> {
        let x = physical_frame.x.round() as i16;
        let y = physical_frame.y.round() as i16;
        let w = (physical_frame.width.round() as u16).max(1);
        let h = (physical_frame.height.round() as u16).max(1);

        if let Some(buf) = with_x11(|state| {
            let reply = xproto::get_image(
                &state.conn,
                ImageFormat::Z_PIXMAP,
                state.root,
                x,
                y,
                w,
                h,
                u32::MAX,
            )
            .ok()?
            .reply()
            .ok()?;

            let expected = usize::from(w) * usize::from(h) * 4;
            if reply.data.len() < expected {
                return None;
            }
            let mut rgba = reply.data[..expected].to_vec();
            for px in rgba.as_chunks_mut::<4>().0 {
                let b = px[0];
                let g = px[1];
                let r = px[2];
                *px = [r, g, b, 255];
            }
            RgbaBuffer::from_rgba(u32::from(w), u32::from(h), rgba)
        }) {
            return Some(buf);
        }

        // Wayland fallback via `grim` if running under a wlroots/Wayland compositor.
        if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            let geom = format!("{x},{y} {w}x{h}");
            if let Ok(output) = std::process::Command::new("grim")
                .args(["-t", "png", "-g", &geom, "-"])
                .output()
                && output.status.success()
            {
                let decoder = png::Decoder::new(std::io::Cursor::new(&output.stdout));
                if let Ok(mut reader) = decoder.read_info()
                    && let Some(buf_size) = reader.output_buffer_size()
                {
                    let mut pixels = vec![0u8; buf_size];
                    if let Ok(info) = reader.next_frame(&mut pixels)
                        && info.color_type == png::ColorType::Rgba
                    {
                        pixels.truncate(info.buffer_size());
                        return RgbaBuffer::from_rgba(info.width, info.height, pixels);
                    }
                }
            }
        }
        None
    }
}

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
mod imp {
    use super::{DisplayInfo, GlobalPointerState};
    #[cfg(any(target_os = "windows", target_os = "linux"))]
use crate::config::HoldKey;
    use crate::geometry::Rect;
    use crate::software_render::RgbaBuffer;

    pub fn enumerate_displays() -> Vec<DisplayInfo> {
        vec![DisplayInfo {
            id: 0,
            frame: Rect::new(0.0, 0.0, 1920.0, 1080.0),
            scale: 1.0,
        }]
    }

    pub fn poll_global_pointer(_hold_key: crate::config::HoldKey) -> Option<GlobalPointerState> {
        None
    }

    pub fn exclude_window_from_capture(_cc: &eframe::CreationContext<'_>) {}

    pub fn capture_region_rgba(_physical_frame: Rect) -> Option<RgbaBuffer> {
        None
    }
}

pub use imp::{
    capture_region_rgba, enumerate_displays, exclude_window_from_capture, poll_global_pointer,
};
