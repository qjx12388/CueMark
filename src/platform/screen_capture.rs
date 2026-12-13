use crate::config::AppConfig;
use crate::geometry::Size;
use crate::permissions;
use block2::RcBlock;
use core::ptr::NonNull;
use dispatch2::{DispatchQueue, DispatchRetained};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, ProtocolObject};
use objc2::{AnyThread, DefinedClass, define_class, msg_send};
use objc2_app_kit::{NSGraphicsContext, NSPasteboard, NSPasteboardTypePNG};
use objc2_core_foundation::{CFRetained, CFString, CFURL, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGBitmapContextCreateImage, CGBitmapContextGetBytesPerRow,
    CGBitmapContextGetData, CGColorSpace, CGContext, CGImage, CGImageAlphaInfo,
    CGImageByteOrderInfo,
};
use objc2_core_media::{CMSampleBuffer, CMTime};
use objc2_core_video::{
    CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow, CVPixelBufferGetHeight,
    CVPixelBufferGetIOSurface, CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress,
    CVPixelBufferLockFlags, CVPixelBufferUnlockBaseAddress, kCVPixelFormatType_32BGRA,
};
use objc2_foundation::{
    NSArray, NSData, NSDate, NSDateFormatter, NSError, NSLocale, NSObject, NSObjectProtocol,
    NSProcessInfo, ns_string,
};
use objc2_image_io::CGImageDestination;
use objc2_io_surface::IOSurface;
use objc2_screen_capture_kit::{
    SCContentFilter, SCDisplay, SCRunningApplication, SCScreenshotManager, SCShareableContent,
    SCStream, SCStreamConfiguration, SCStreamDelegate, SCStreamOutput, SCStreamOutputType,
};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

const SHAREABLE_CONTENT_TIMEOUT: Duration = Duration::from_secs(4);
const STREAM_CONTROL_TIMEOUT: Duration = Duration::from_secs(3);
const SINGLE_FRAME_TIMEOUT: Duration = Duration::from_secs(3);

/// Wrapper for Objective-C / CoreFoundation retained handles that Apple documents as thread-safe
/// across ScreenCaptureKit completion queues, avoiding `unsafe impl Send` on foreign types directly.
struct SendHandle<T>(T);

// SAFETY: Used strictly to move retained ScreenCaptureKit objects (`SCContentFilter`,
// `SCStream`, `SCDisplay`, `SCRunningApplication`) or immutable `CGImage` / `CVImageBuffer`
// across a one-shot completion channel after ScreenCaptureKit invokes its XPC callback.
unsafe impl<T> Send for SendHandle<T> {}

#[derive(Default)]
struct StreamOutputIvars {
    latest_surface: Arc<Mutex<Option<Retained<IOSurface>>>>,
    stream_stopped: Arc<Mutex<bool>>,
    first_frame_sender: Mutex<Option<mpsc::Sender<SendHandle<CFRetained<CGImage>>>>>,
}

define_class!(
    // SAFETY:
    // - `NSObject` has no subclassing requirements.
    // - `StreamOutputHandler` uses `AnyThread` because ScreenCaptureKit invokes output/delegate
    //   callbacks on the dedicated serial capture `DispatchQueue`.
    // - `StreamOutputHandler` does not implement `Drop`.
    #[unsafe(super = NSObject)]
    #[thread_kind = AnyThread]
    #[ivars = StreamOutputIvars]
    struct StreamOutputHandler;

    unsafe impl NSObjectProtocol for StreamOutputHandler {}

    unsafe impl SCStreamOutput for StreamOutputHandler {
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        fn stream_did_output_sample_buffer(
            &self,
            _stream: &SCStream,
            sample_buffer: &CMSampleBuffer,
            output_type: SCStreamOutputType,
        ) {
            if output_type != SCStreamOutputType::Screen {
                return;
            }

            let Some(image_buffer) = (unsafe { sample_buffer.image_buffer() }) else {
                return;
            };

            if let Ok(mut sender_guard) = self.ivars().first_frame_sender.lock()
                && let Some(tx) = sender_guard.take()
            {
                if let Some(cg_img) = copy_pixel_buffer_to_cgimage(&image_buffer) {
                    let _ = tx.send(SendHandle(cg_img));
                } else {
                    *sender_guard = Some(tx);
                }
            }

            if let Some(surface_ref) = CVPixelBufferGetIOSurface(Some(&image_buffer)) {
                let raw_ptr = CFRetained::as_ptr(&surface_ref).as_ptr().cast::<IOSurface>();
                // SAFETY: `IOSurfaceRef` (`__IOSurface`) is toll-free bridged to `IOSurface` on macOS.
                // `Retained::retain` increments the retain count cleanly before `surface_ref` drops.
                if let Some(surface) = unsafe { Retained::retain(raw_ptr) }
                    && surface.width() > 0
                    && surface.height() > 0
                    && let Ok(mut guard) = self.ivars().latest_surface.lock()
                {
                    *guard = Some(surface);
                }
            }
        }
    }

    unsafe impl SCStreamDelegate for StreamOutputHandler {
        #[unsafe(method(stream:didStopWithError:))]
        fn stream_did_stop_with_error(&self, _stream: &SCStream, _error: &NSError) {
            if let Ok(mut stopped) = self.ivars().stream_stopped.lock() {
                *stopped = true;
            }
        }
    }
);

impl StreamOutputHandler {
    fn new(
        latest_surface: Arc<Mutex<Option<Retained<IOSurface>>>>,
        stream_stopped: Arc<Mutex<bool>>,
    ) -> Retained<Self> {
        let this = Self::alloc().set_ivars(StreamOutputIvars {
            latest_surface,
            stream_stopped,
            first_frame_sender: Mutex::new(None),
        });
        unsafe { msg_send![super(this), init] }
    }

    fn new_for_single_frame(tx: mpsc::Sender<SendHandle<CFRetained<CGImage>>>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(StreamOutputIvars {
            latest_surface: Arc::new(Mutex::new(None)),
            stream_stopped: Arc::new(Mutex::new(false)),
            first_frame_sender: Mutex::new(Some(tx)),
        });
        unsafe { msg_send![super(this), init] }
    }
}

pub struct LiveScreenCapturer {
    stream: Option<Retained<SCStream>>,
    output_handler: Option<Retained<StreamOutputHandler>>,
    capture_queue: DispatchRetained<DispatchQueue>,
    latest_surface: Arc<Mutex<Option<Retained<IOSurface>>>>,
    stream_stopped: Arc<Mutex<bool>>,
    active_display: Option<u32>,
}

impl Default for LiveScreenCapturer {
    fn default() -> Self {
        Self::new()
    }
}

impl LiveScreenCapturer {
    pub fn new() -> Self {
        Self {
            stream: None,
            output_handler: None,
            capture_queue: DispatchQueue::new("dev.cuemark.screencapture", None),
            latest_surface: Arc::new(Mutex::new(None)),
            stream_stopped: Arc::new(Mutex::new(false)),
            active_display: None,
        }
    }

    pub fn start_for_display(
        &mut self,
        display_id: u32,
        width_px: usize,
        height_px: usize,
    ) -> Result<(), String> {
        self.stop();

        if !permissions::has_screen_recording_permission() {
            return Err("Screen Recording permission not granted".to_string());
        }

        let content_filter = build_display_filter_excluding_self(display_id)?;

        let sc_config = unsafe { SCStreamConfiguration::new() };
        unsafe {
            sc_config.setWidth(width_px.max(1));
            sc_config.setHeight(height_px.max(1));
            sc_config.setPixelFormat(kCVPixelFormatType_32BGRA);
            sc_config.setMinimumFrameInterval(CMTime::new(1, 60));
            sc_config.setShowsCursor(false);
            sc_config.setQueueDepth(3);
        }

        if let Ok(mut stopped) = self.stream_stopped.lock() {
            *stopped = false;
        }
        let handler =
            StreamOutputHandler::new(Arc::clone(&self.latest_surface), Arc::clone(&self.stream_stopped));
        let delegate_proto: &ProtocolObject<dyn SCStreamDelegate> = ProtocolObject::from_ref(&*handler);
        let output_proto: &ProtocolObject<dyn SCStreamOutput> = ProtocolObject::from_ref(&*handler);

        let stream = unsafe {
            SCStream::initWithFilter_configuration_delegate(
                SCStream::alloc(),
                &content_filter.0,
                &sc_config,
                Some(delegate_proto),
            )
        };

        unsafe {
            stream
                .addStreamOutput_type_sampleHandlerQueue_error(
                    output_proto,
                    SCStreamOutputType::Screen,
                    Some(&self.capture_queue),
                )
                .map_err(|e| format!("failed to add SCStream output: {}", e.localizedDescription()))?;
        }

        let (tx, rx) = mpsc::channel::<Result<(), String>>();
        let block = RcBlock::new(move |err: *mut NSError| {
            let res = if err.is_null() {
                Ok(())
            } else {
                let err_ref = unsafe { &*err };
                Err(err_ref.localizedDescription().to_string())
            };
            let _ = tx.send(res);
        });

        unsafe {
            stream.startCaptureWithCompletionHandler(Some(&block));
        }

        match rx.recv_timeout(STREAM_CONTROL_TIMEOUT) {
            Ok(Ok(())) => {
                self.stream = Some(stream);
                self.output_handler = Some(handler);
                self.active_display = Some(display_id);
                Ok(())
            }
            Ok(Err(msg)) => Err(format!("failed to start SCStream capture: {msg}")),
            Err(_) => Err("timed out starting SCStream capture".to_string()),
        }
    }

    pub fn stop(&mut self) {
        if let Some(stream) = self.stream.take() {
            if let Some(ref handler) = self.output_handler {
                let output_proto: &ProtocolObject<dyn SCStreamOutput> =
                    ProtocolObject::from_ref(&**handler);
                let _ = unsafe {
                    stream.removeStreamOutput_type_error(output_proto, SCStreamOutputType::Screen)
                };
            }
            let (tx, rx) = mpsc::channel::<()>();
            let block = RcBlock::new(move |_err: *mut NSError| {
                let _ = tx.send(());
            });
            unsafe {
                stream.stopCaptureWithCompletionHandler(Some(&block));
            }
            let _ = rx.recv_timeout(Duration::from_millis(800));
        }
        self.output_handler = None;
        self.active_display = None;
        if let Ok(mut guard) = self.latest_surface.lock() {
            *guard = None;
        }
    }

    pub fn active_display_id(&self) -> Option<u32> {
        if let Ok(stopped) = self.stream_stopped.lock()
            && *stopped
        {
            return None;
        }
        self.active_display
    }

    pub fn take_or_get_latest_surface(&self) -> Option<Retained<IOSurface>> {
        self.latest_surface
            .lock()
            .ok()
            .and_then(|guard| guard.clone())
    }
}

impl Drop for LiveScreenCapturer {
    fn drop(&mut self) {
        self.stop();
    }
}

pub fn capture_annotated_screenshot<F>(
    display_id: u32,
    display_size: Size,
    backing_scale: f64,
    config: &AppConfig,
    is_whiteboard: bool,
    draw_annotations: F,
) -> Result<PathBuf, String>
where
    F: FnOnce(&CGContext),
{
    let scale = if backing_scale.is_finite() && backing_scale > 0.0 {
        backing_scale
    } else {
        1.0
    };
    let width_px = ((display_size.width * scale).round() as usize).max(1);
    let height_px = ((display_size.height * scale).round() as usize).max(1);

    let desktop_bg = if !is_whiteboard && permissions::has_screen_recording_permission() {
        match capture_display_cgimage(display_id, width_px, height_px) {
            Ok(img) => Some(img),
            Err(err) => {
                eprintln!(
                    "CueMark desktop capture unavailable ({err}); saving annotations layer only"
                );
                None
            }
        }
    } else {
        None
    };

    let color_space =
        CGColorSpace::new_device_rgb().ok_or("failed to create RGB color space".to_string())?;
    let bitmap_info =
        CGImageAlphaInfo::PremultipliedFirst.0 | CGImageByteOrderInfo::Order32Little.0;

    let ctx = unsafe {
        CGBitmapContextCreate(
            std::ptr::null_mut(),
            width_px,
            height_px,
            8,
            width_px * 4,
            Some(&color_space),
            bitmap_info,
        )
    }
    .ok_or("failed to allocate offscreen CGBitmapContext".to_string())?;

    if let Some(ref bg_image) = desktop_bg {
        CGContext::draw_image(
            Some(&ctx),
            CGRect::new(
                CGPoint::ZERO,
                CGSize::new(width_px as f64, height_px as f64),
            ),
            Some(bg_image),
        );
    }

    // Apply flipped coordinate transform so annotations draw identically to `AnnotateView` (`isFlipped = true`).
    CGContext::save_g_state(Some(&ctx));
    CGContext::translate_ctm(Some(&ctx), 0.0, height_px as f64);
    CGContext::scale_ctm(Some(&ctx), scale, -scale);

    // Bind a flipped `NSGraphicsContext` so both CoreGraphics/CoreText and AppKit text drawing work.
    let prev_ns_ctx = NSGraphicsContext::currentContext();
    let offscreen_ns_ctx = NSGraphicsContext::graphicsContextWithCGContext_flipped(&ctx, true);
    NSGraphicsContext::setCurrentContext(Some(&offscreen_ns_ctx));

    draw_annotations(&ctx);

    NSGraphicsContext::setCurrentContext(prev_ns_ctx.as_deref());
    CGContext::restore_g_state(Some(&ctx));

    let composite_image = CGBitmapContextCreateImage(Some(&ctx))
        .ok_or("failed to create CGImage from offscreen context".to_string())?;

    let save_dir = config.annotate.resolved_save_folder();
    std::fs::create_dir_all(&save_dir)
        .map_err(|e| format!("failed to create save directory {}: {e}", save_dir.display()))?;

    let out_path = unique_screenshot_path(&save_dir, &current_timestamp_string());
    write_cgimage_png(&composite_image, &out_path)?;

    if config.annotate.copy_screenshot_to_clipboard {
        let png_bytes = std::fs::read(&out_path)
            .map_err(|e| format!("failed to read saved PNG for clipboard: {e}"))?;
        let data = NSData::with_bytes(&png_bytes);
        let pasteboard = NSPasteboard::generalPasteboard();
        pasteboard.clearContents();
        let ok = pasteboard.setData_forType(Some(&data), unsafe { NSPasteboardTypePNG });
        if !ok {
            return Err("saved PNG, but failed to copy image to clipboard".to_string());
        }
    }

    Ok(out_path)
}

fn build_display_filter_excluding_self(
    display_id: u32,
) -> Result<SendHandle<Retained<SCContentFilter>>, String> {
    let my_pid = std::process::id() as i32;
    let (tx, rx) = mpsc::channel::<Result<SendHandle<Retained<SCContentFilter>>, String>>();

    let block = RcBlock::new(move |content: *mut SCShareableContent, err: *mut NSError| {
        if !err.is_null() {
            let err_ref = unsafe { &*err };
            let _ = tx.send(Err(format!(
                "SCShareableContent failed: {}",
                err_ref.localizedDescription()
            )));
            return;
        }
        let Some(content_ref) = (unsafe { content.as_ref() }) else {
            let _ = tx.send(Err("SCShareableContent returned null".to_string()));
            return;
        };

        let displays = unsafe { content_ref.displays() };
        let mut target_display: Option<Retained<SCDisplay>> = None;
        for d in displays.iter() {
            if unsafe { d.displayID() } == display_id {
                target_display = Some(d);
                break;
            }
        }
        let Some(display) = target_display else {
            let _ = tx.send(Err(format!("SCDisplay {display_id} not found")));
            return;
        };

        let mut excluded_apps: Vec<Retained<SCRunningApplication>> = Vec::new();
        let apps = unsafe { content_ref.applications() };
        for app in apps.iter() {
            if unsafe { app.processID() } == my_pid {
                excluded_apps.push(app);
            }
        }
        if excluded_apps.is_empty() {
            let windows = unsafe { content_ref.windows() };
            for win in windows.iter() {
                if let Some(app) = unsafe { win.owningApplication() }
                    && unsafe { app.processID() } == my_pid
                {
                    excluded_apps.push(app);
                    break;
                }
            }
        }

        let excluded_arr = NSArray::from_retained_slice(&excluded_apps);
        let excepted_windows = NSArray::new();
        let filter = unsafe {
            SCContentFilter::initWithDisplay_excludingApplications_exceptingWindows(
                SCContentFilter::alloc(),
                &display,
                &excluded_arr,
                &excepted_windows,
            )
        };
        unsafe {
            filter.setIncludeMenuBar(true);
        }
        let _ = tx.send(Ok(SendHandle(filter)));
    });

    unsafe {
        SCShareableContent::getShareableContentWithCompletionHandler(&block);
    }

    match rx.recv_timeout(SHAREABLE_CONTENT_TIMEOUT) {
        Ok(res) => res,
        Err(_) => Err("timed out querying SCShareableContent".to_string()),
    }
}

fn capture_display_cgimage(
    display_id: u32,
    width_px: usize,
    height_px: usize,
) -> Result<CFRetained<CGImage>, String> {
    let filter = build_display_filter_excluding_self(display_id)?;
    let sc_config = unsafe { SCStreamConfiguration::new() };
    unsafe {
        sc_config.setWidth(width_px.max(1));
        sc_config.setHeight(height_px.max(1));
        sc_config.setPixelFormat(kCVPixelFormatType_32BGRA);
        sc_config.setShowsCursor(false);
    }

    let os_ver = NSProcessInfo::processInfo().operatingSystemVersion();
    if os_ver.majorVersion >= 14 && AnyClass::get(c"SCScreenshotManager").is_some() {
        let (tx, rx) = mpsc::channel::<Result<SendHandle<CFRetained<CGImage>>, String>>();
        let block = RcBlock::new(move |img: *mut CGImage, err: *mut NSError| {
            if !err.is_null() {
                let err_ref = unsafe { &*err };
                let _ = tx.send(Err(format!(
                    "SCScreenshotManager failed: {}",
                    err_ref.localizedDescription()
                )));
                return;
            }
            if let Some(nn) = NonNull::new(img) {
                let retained = unsafe { CFRetained::retain(nn) };
                let _ = tx.send(Ok(SendHandle(retained)));
            } else {
                let _ = tx.send(Err("SCScreenshotManager returned null CGImage".to_string()));
            }
        });

        unsafe {
            SCScreenshotManager::captureImageWithFilter_configuration_completionHandler(
                &filter.0,
                &sc_config,
                Some(&block),
            );
        }

        match rx.recv_timeout(SINGLE_FRAME_TIMEOUT) {
            Ok(Ok(img)) => return Ok(img.0),
            Ok(Err(msg)) => return Err(msg),
            Err(_) => return Err("timed out capturing screenshot via SCScreenshotManager".to_string()),
        }
    }

    capture_single_frame_via_scstream(&filter.0, &sc_config)
}

fn capture_single_frame_via_scstream(
    filter: &SCContentFilter,
    sc_config: &SCStreamConfiguration,
) -> Result<CFRetained<CGImage>, String> {
    unsafe {
        sc_config.setMinimumFrameInterval(CMTime::new(1, 60));
        sc_config.setQueueDepth(1);
    }

    let (frame_tx, frame_rx) = mpsc::channel::<SendHandle<CFRetained<CGImage>>>();
    let handler = StreamOutputHandler::new_for_single_frame(frame_tx);
    let queue = DispatchQueue::new("dev.cuemark.screenshot.fallback", None);
    let delegate_proto: &ProtocolObject<dyn SCStreamDelegate> = ProtocolObject::from_ref(&*handler);
    let output_proto: &ProtocolObject<dyn SCStreamOutput> = ProtocolObject::from_ref(&*handler);

    let stream = unsafe {
        SCStream::initWithFilter_configuration_delegate(
            SCStream::alloc(),
            filter,
            sc_config,
            Some(delegate_proto),
        )
    };
    unsafe {
        stream
            .addStreamOutput_type_sampleHandlerQueue_error(
                output_proto,
                SCStreamOutputType::Screen,
                Some(&queue),
            )
            .map_err(|e| format!("fallback SCStream addStreamOutput failed: {}", e.localizedDescription()))?;
    }

    let (start_tx, start_rx) = mpsc::channel::<Result<(), String>>();
    let start_block = RcBlock::new(move |err: *mut NSError| {
        let res = if err.is_null() {
            Ok(())
        } else {
            Err(unsafe { &*err }.localizedDescription().to_string())
        };
        let _ = start_tx.send(res);
    });
    unsafe {
        stream.startCaptureWithCompletionHandler(Some(&start_block));
    }

    match start_rx.recv_timeout(STREAM_CONTROL_TIMEOUT) {
        Ok(Ok(())) => {}
        Ok(Err(msg)) => return Err(format!("fallback SCStream start failed: {msg}")),
        Err(_) => return Err("timed out starting fallback SCStream".to_string()),
    }

    let frame_res = frame_rx
        .recv_timeout(SINGLE_FRAME_TIMEOUT)
        .map(|h| h.0)
        .map_err(|_| "timed out waiting for single frame from SCStream".to_string());

    let (stop_tx, stop_rx) = mpsc::channel::<()>();
    let stop_block = RcBlock::new(move |_err: *mut NSError| {
        let _ = stop_tx.send(());
    });
    unsafe {
        stream.stopCaptureWithCompletionHandler(Some(&stop_block));
    }
    let _ = stop_rx.recv_timeout(Duration::from_millis(800));

    frame_res
}

fn copy_pixel_buffer_to_cgimage(
    pixel_buffer: &objc2_core_video::CVImageBuffer,
) -> Option<CFRetained<CGImage>> {
    if unsafe { CVPixelBufferLockBaseAddress(pixel_buffer, CVPixelBufferLockFlags::ReadOnly) } != 0 {
        return None;
    }

    let mut out_img = None;
    let width = CVPixelBufferGetWidth(pixel_buffer);
    let height = CVPixelBufferGetHeight(pixel_buffer);
    let src_bpr = CVPixelBufferGetBytesPerRow(pixel_buffer);
    let src_ptr = CVPixelBufferGetBaseAddress(pixel_buffer) as *const u8;

    if !src_ptr.is_null()
        && width > 0
        && height > 0
        && src_bpr >= width * 4
        && let Some(cs) = CGColorSpace::new_device_rgb()
    {
        let binfo =
            CGImageAlphaInfo::PremultipliedFirst.0 | CGImageByteOrderInfo::Order32Little.0;
        if let Some(ctx) =
            unsafe { CGBitmapContextCreate(std::ptr::null_mut(), width, height, 8, width * 4, Some(&cs), binfo) }
        {
            let dst_bpr = CGBitmapContextGetBytesPerRow(Some(&ctx));
            let dst_ptr = CGBitmapContextGetData(Some(&ctx)) as *mut u8;
            if !dst_ptr.is_null() {
                let copy_bytes = (width * 4).min(src_bpr).min(dst_bpr);
                for row in 0..height {
                    unsafe {
                        std::ptr::copy_nonoverlapping(
                            src_ptr.add(row * src_bpr),
                            dst_ptr.add(row * dst_bpr),
                            copy_bytes,
                        );
                    }
                }
                out_img = CGBitmapContextCreateImage(Some(&ctx));
            }
        }
    }

    unsafe {
        CVPixelBufferUnlockBaseAddress(pixel_buffer, CVPixelBufferLockFlags::ReadOnly);
    }
    out_img
}

fn write_cgimage_png(image: &CGImage, path: &Path) -> Result<(), String> {
    let url = CFURL::from_file_path(path)
        .ok_or_else(|| format!("invalid screenshot path {}", path.display()))?;
    let png_type = CFString::from_str("public.png");
    let dest = unsafe { CGImageDestination::with_url(&url, &png_type, 1, None) }
        .ok_or_else(|| format!("failed to create CGImageDestination for {}", path.display()))?;
    unsafe {
        dest.add_image(image, None);
        if !dest.finalize() {
            return Err(format!("failed to finalize PNG at {}", path.display()));
        }
    }
    Ok(())
}

fn current_timestamp_string() -> String {
    let formatter = NSDateFormatter::new();
    let posix = NSLocale::localeWithLocaleIdentifier(ns_string!("en_US_POSIX"));
    formatter.setLocale(Some(&posix));
    formatter.setDateFormat(Some(ns_string!("yyyy-MM-dd_HH-mm-ss")));
    formatter.stringFromDate(&NSDate::now()).to_string()
}

fn unique_screenshot_path(dir: &Path, timestamp: &str) -> PathBuf {
    let base = dir.join(format!("CueMark_{timestamp}.png"));
    if !base.exists() {
        return base;
    }
    for idx in 1..10_000 {
        let candidate = dir.join(format!("CueMark_{timestamp}_{idx}.png"));
        if !candidate.exists() {
            return candidate;
        }
    }
    dir.join(format!("CueMark_{timestamp}_{}.png", std::process::id()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamp_and_unique_path_generation() {
        let stamp = current_timestamp_string();
        assert_eq!(stamp.len(), 19);
        assert_eq!(&stamp[4..5], "-");
        assert_eq!(&stamp[10..11], "_");

        let dir = std::env::temp_dir().join(format!("cuemark-sc-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let p1 = unique_screenshot_path(&dir, "2026-12-13_10-20-30");
        assert_eq!(p1.file_name().unwrap(), "CueMark_2026-12-13_10-20-30.png");
        std::fs::write(&p1, b"x").unwrap();

        let p2 = unique_screenshot_path(&dir, "2026-12-13_10-20-30");
        assert_eq!(p2.file_name().unwrap(), "CueMark_2026-12-13_10-20-30_1.png");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn whiteboard_offscreen_png_export_succeeds_without_screen_permission() {
        let dir = std::env::temp_dir().join(format!("cuemark-png-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);

        let mut cfg = AppConfig::default();
        cfg.annotate.save_folder = dir.clone();
        cfg.annotate.copy_screenshot_to_clipboard = false;

        let out = capture_annotated_screenshot(
            0,
            Size::new(200.0, 120.0),
            2.0,
            &cfg,
            true,
            |ctx| {
                CGContext::set_rgb_fill_color(Some(ctx), 1.0, 1.0, 1.0, 1.0);
                CGContext::fill_rect(Some(ctx), CGRect::new(CGPoint::ZERO, CGSize::new(200.0, 120.0)));
                CGContext::set_rgb_fill_color(Some(ctx), 1.0, 0.2, 0.2, 1.0);
                CGContext::fill_rect(Some(ctx), CGRect::new(CGPoint::new(20.0, 20.0), CGSize::new(80.0, 40.0)));
            },
        )
        .expect("offscreen PNG export should succeed");

        assert!(out.exists());
        let bytes = std::fs::read(&out).unwrap();
        // PNG magic header
        assert_eq!(&bytes[0..8], b"\x89PNG\r\n\x1a\n");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
