//! The guide overlay on Windows: one transparent, click-through,
//! always-on-top layered window per display, painted with GDI+ into a
//! 32-bit DIB and presented with `UpdateLayeredWindow` (per-pixel alpha).
//!
//! - Click-through and never activated: `WS_EX_TRANSPARENT |
//!   WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW`, so drawings never take input
//!   or focus and never appear in the taskbar or Alt-Tab.
//! - Excluded from capture: `WDA_EXCLUDEFROMCAPTURE`, so a drawing never
//!   appears in a frame sent to the brain (`draw`, never `draw.visible`).
//!   If Windows refuses the affinity the renderer does not start and the
//!   session does not advertise `draw`.
//! - The overlay thread owns the windows and the message pump. `show` is
//!   synchronous: the session's acknowledgement means the scene was
//!   accepted and painted, or refused (`draw_secure_field`).
//! - Non-keep drawings fade in their last second and are removed at
//!   `FADE_AFTER_S`; the companion pointer glides to the newest point.
//! - Secure fields: `secure_rects` reads only the focused element's
//!   `IsPassword` and bounding rectangle (frame only, never a value).
//!   In Private mode the session adds every secure field of the bound
//!   target from its accessibility tree. In full-screen mode a password
//!   field that is not focused and belongs to another app is not read
//!   (accessibility reads stay bound to the target), so a drawing could
//!   still land over one the model itself pointed at; that is the known
//!   limit of the full-screen check.

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use freefall_client_core::backend::DrawOverlay;
use freefall_client_core::draw::{self, DrawScene, RenderShape, Rgba};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, CreateCompatibleDC,
    CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, EnumDisplayMonitors, GetMonitorInfoW, HBITMAP, HDC,
    HGDIOBJ, HMONITOR, MONITORINFO, SelectObject,
};
use windows::Win32::Graphics::GdiPlus::{
    DashCapRound, FontStyleRegular, GdiplusShutdown, GdiplusStartup, GdiplusStartupInput, GpBrush, GpFont,
    GpFontFamily, GpGraphics, GpPen, GpSolidFill, GpStringFormat, GdipCreateFont, GdipCreateFontFamilyFromName,
    GdipCreateFromHDC, GdipCreatePen1, GdipCreateSolidFill, GdipCreateStringFormat, GdipDeleteBrush, GdipDeleteFont,
    GdipDeleteFontFamily, GdipDeleteGraphics, GdipDeletePen, GdipDeleteStringFormat, GdipDrawEllipseI, GdipDrawLineI,
    GdipDrawRectangleI, GdipDrawString, GdipFillEllipseI, GdipFillRectangleI, GdipGraphicsClear,
    GdipSetPenLineCap197819, GdipSetSmoothingMode, LineCapRound, RectF, SmoothingModeAntiAlias, Status, UnitPixel,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, HWND_TOPMOST, MONITORINFOF_PRIMARY, MSG,
    PeekMessageW, PM_REMOVE, RegisterClassW, SW_HIDE, SW_SHOWNOACTIVATE, SetWindowDisplayAffinity, SetWindowPos,
    ShowWindow, TranslateMessage, ULW_ALPHA, UpdateLayeredWindow, WDA_EXCLUDEFROMCAPTURE, WINDOW_EX_STYLE,
    WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
};
use windows::core::{PCWSTR, w};

use crate::overlay::{self, Companion, DisplayRect};

enum Msg {
    Show(DrawScene, Sender<Result<(), String>>),
    Clear,
    Shutdown,
}

pub struct WinOverlay {
    tx: Sender<Msg>,
    thread: Option<std::thread::JoinHandle<()>>,
    /// For the focused-password-field check; created on the session thread
    /// (COM is MTA there, from `win::init`).
    uia: Option<IUIAutomation>,
}

impl WinOverlay {
    /// Start the renderer: GDI+, one window per display, capture exclusion
    /// on every window. Err means no renderer and no `draw` capability.
    pub fn start() -> Result<WinOverlay, String> {
        let (tx, rx) = channel::<Msg>();
        let (ready_tx, ready_rx) = channel::<Result<(), String>>();
        let thread = std::thread::Builder::new()
            .name("freefall-guide-overlay".into())
            .spawn(move || run(rx, ready_tx))
            .map_err(|e| format!("overlay: {e}"))?;
        match ready_rx.recv_timeout(Duration::from_secs(5)) {
            Ok(Ok(())) => {}
            Ok(Err(e)) => return Err(e),
            Err(_) => return Err("overlay: renderer did not start".into()),
        }
        // SAFETY: COM is initialized (MTA) by win::init on this thread.
        let uia = unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }.ok();
        Ok(WinOverlay { tx, thread: Some(thread), uia })
    }
}

impl DrawOverlay for WinOverlay {
    fn show(&mut self, scene: &DrawScene) -> Result<(), String> {
        // Refuse before painting anything, on this thread too: the render
        // list is the secure-field gate.
        draw::render_list(scene)?;
        let (reply_tx, reply_rx) = channel();
        self.tx
            .send(Msg::Show(scene.clone(), reply_tx))
            .map_err(|_| "overlay: renderer is gone".to_string())?;
        reply_rx
            .recv_timeout(Duration::from_secs(2))
            .map_err(|_| "overlay: renderer did not answer".to_string())?
    }

    fn clear(&mut self) {
        let _ = self.tx.send(Msg::Clear);
    }

    fn secure_rects(&mut self) -> Vec<[f64; 4]> {
        // The focused element only, frame only: IsPassword + its rect.
        // Never a value, never another element of another app.
        let Some(uia) = &self.uia else { return Vec::new() };
        // SAFETY: UIA reads on this thread's client; the element is the
        // system's focused element.
        unsafe {
            let Ok(el) = uia.GetFocusedElement() else { return Vec::new() };
            if !el.CurrentIsPassword().map(|b| b.as_bool()).unwrap_or(false) {
                return Vec::new();
            }
            match el.CurrentBoundingRectangle() {
                Ok(r) if r.right > r.left && r.bottom > r.top => vec![[
                    r.left as f64,
                    r.top as f64,
                    (r.right - r.left) as f64,
                    (r.bottom - r.top) as f64,
                ]],
                _ => Vec::new(),
            }
        }
    }
}

impl Drop for WinOverlay {
    fn drop(&mut self) {
        let _ = self.tx.send(Msg::Shutdown);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

// ------------------------------------------------------------ overlay thread

struct DisplayWindow {
    hwnd: HWND,
    rect: DisplayRect, // global [x, y, w, h]
    dc: HDC,
    dib: HBITMAP,
    old: HGDIOBJ,
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: the overlay window handles nothing itself; painting is
    // UpdateLayeredWindow from the overlay thread.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

unsafe extern "system" fn collect_monitor(m: HMONITOR, _: HDC, _: *mut RECT, lparam: LPARAM) -> windows::core::BOOL {
    // SAFETY: lparam is the &mut Vec<(bool, RECT)> passed by monitors().
    let out = unsafe { &mut *(lparam.0 as *mut Vec<(bool, RECT)>) };
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: valid monitor handle from the enumeration and a sized struct.
    if unsafe { GetMonitorInfoW(m, &mut info) }.as_bool() {
        out.push((info.dwFlags & MONITORINFOF_PRIMARY != 0, info.rcMonitor));
    }
    windows::core::BOOL(1)
}

/// Display rects, primary first (display 1 is the primary, as capture).
fn monitors() -> Vec<DisplayRect> {
    let mut found: Vec<(bool, RECT)> = Vec::new();
    // SAFETY: the callback only pushes into `found`, which outlives the call.
    let _ = unsafe {
        EnumDisplayMonitors(None, None, Some(collect_monitor), LPARAM(&mut found as *mut _ as isize))
    };
    found.sort_by_key(|(primary, r)| (!primary, r.left, r.top));
    found
        .into_iter()
        .map(|(_, r)| [r.left as f64, r.top as f64, (r.right - r.left) as f64, (r.bottom - r.top) as f64])
        .collect()
}

fn run(rx: Receiver<Msg>, ready: Sender<Result<(), String>>) {
    // SAFETY: GDI+ startup on this thread; shut down before it ends.
    let mut token = 0usize;
    let input = GdiplusStartupInput {
        GdiplusVersion: 1,
        DebugEventCallback: 0,
        SuppressBackgroundThread: windows::core::BOOL(0),
        SuppressExternalCodecs: windows::core::BOOL(0),
    };
    let status = unsafe { GdiplusStartup(&mut token, &input, std::ptr::null_mut()) };
    if status != Status(0) {
        let _ = ready.send(Err(format!("overlay: GDI+ did not start ({})", status.0)));
        return;
    }
    let windows = match create_windows() {
        Ok(w) => w,
        Err(e) => {
            let _ = ready.send(Err(e));
            // SAFETY: token from the startup above.
            unsafe { GdiplusShutdown(token) };
            return;
        }
    };
    let _ = ready.send(Ok(()));
    let mut state = State { windows, scene: None, shown_at: Instant::now(), companion_at: None };
    state.paint();
    loop {
        // Wake for the fade/glide animation only while something is up.
        let timeout = if state.animating() { Duration::from_millis(16) } else { Duration::from_secs(3600) };
        match rx.recv_timeout(timeout) {
            Ok(Msg::Show(scene, reply)) => {
                let result = draw::render_list(&scene).map(|_| ());
                if result.is_ok() {
                    state.shown_at = Instant::now();
                    state.scene = Some(scene);
                    state.paint();
                }
                let _ = reply.send(result);
            }
            Ok(Msg::Clear) => {
                state.scene = None;
                state.companion_at = None;
                state.paint();
            }
            Ok(Msg::Shutdown) | Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => state.paint(),
        }
        pump_messages();
    }
    for w in state.windows {
        // SAFETY: windows and GDI objects this thread created.
        unsafe {
            let _ = DestroyWindow(w.hwnd);
            SelectObject(w.dc, w.old);
            let _ = DeleteObject(HGDIOBJ(w.dib.0));
            let _ = DeleteDC(w.dc);
        }
    }
    // SAFETY: token from the startup above, after the last GDI+ use.
    unsafe { GdiplusShutdown(token) };
}

fn pump_messages() {
    // SAFETY: drains this thread's queue; the wndproc is DefWindowProcW.
    unsafe {
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

fn create_windows() -> Result<Vec<DisplayWindow>, String> {
    let displays = monitors();
    if displays.is_empty() {
        return Err("overlay: no display".into());
    }
    // SAFETY: class registration and window creation on this thread; the
    // class name is ours and RegisterClassW failing because it exists is
    // fine (a second renderer in one process reuses it).
    unsafe {
        let instance = GetModuleHandleW(None).map_err(|e| format!("overlay: {e}"))?;
        let class = w!("FreefallGuideOverlay");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: HINSTANCE(instance.0),
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassW(&wc);
        let ex = WINDOW_EX_STYLE(
            WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0 | WS_EX_TOPMOST.0 | WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0,
        );
        let mut out = Vec::new();
        for rect in displays {
            let hwnd = CreateWindowExW(
                ex,
                class,
                PCWSTR::null(),
                WS_POPUP,
                rect[0] as i32,
                rect[1] as i32,
                rect[2] as i32,
                rect[3] as i32,
                None,
                None,
                Some(HINSTANCE(instance.0)),
                None,
            )
            .map_err(|e| format!("overlay: window: {e}"))?;
            // Drawings must never enter a captured frame. Refusal here
            // means no renderer and no draw capability.
            if SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE).is_err() {
                let _ = DestroyWindow(hwnd);
                for w in out {
                    let w: DisplayWindow = w;
                    let _ = DestroyWindow(w.hwnd);
                }
                return Err("overlay: Windows refused capture exclusion".into());
            }
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                let _ = DestroyWindow(hwnd);
                return Err("overlay: no device context".into());
            }
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: rect[2] as i32,
                    biHeight: -(rect[3] as i32), // top-down
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
            let dib = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)
                .map_err(|e| format!("overlay: bitmap: {e}"))?;
            let old = SelectObject(dc, HGDIOBJ(dib.0));
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            out.push(DisplayWindow { hwnd, rect, dc, dib, old });
        }
        Ok(out)
    }
}

struct State {
    windows: Vec<DisplayWindow>,
    scene: Option<DrawScene>,
    /// When the current scene arrived; scene.now is session time then.
    shown_at: Instant,
    /// Where the companion pointer is drawn now (glides to its target).
    companion_at: Option<[f64; 2]>,
}

impl State {
    fn now(&self) -> f64 {
        self.scene.as_ref().map_or(0.0, |s| s.now) + self.shown_at.elapsed().as_secs_f64()
    }

    fn shapes(&self) -> Vec<(RenderShape, bool, f64)> {
        // (shape, keep, age) for everything still up.
        let Some(scene) = &self.scene else { return Vec::new() };
        let now = self.now();
        scene
            .drawings
            .iter()
            .filter(|d| d.line.keep || now - d.created <= draw::FADE_AFTER_S)
            .filter_map(|d| draw::render_one(d).map(|s| (s, d.line.keep, now - d.created)))
            .collect()
    }

    fn animating(&self) -> bool {
        let shapes = self.shapes();
        if shapes.iter().any(|(_, keep, _)| !keep) {
            return true; // fade tick
        }
        match overlay::companion(&shapes.iter().map(|(s, _, _)| s.clone()).collect::<Vec<_>>()) {
            Companion::Pointing { at, .. } => {
                self.companion_at.is_some_and(|cur| (cur[0] - at[0]).abs() > 1.0 || (cur[1] - at[1]).abs() > 1.0)
            }
            Companion::Hidden => false,
        }
    }

    fn paint(&mut self) {
        let shapes = self.shapes();
        // Glide the companion toward the newest point.
        let plain: Vec<RenderShape> = shapes.iter().map(|(s, _, _)| s.clone()).collect();
        if let Companion::Pointing { at, .. } = overlay::companion(&plain) {
            self.companion_at = Some(match self.companion_at {
                None => at,
                Some(cur) => [cur[0] + (at[0] - cur[0]) * 0.35, cur[1] + (at[1] - cur[1]) * 0.35],
            });
        }
        let displays: Vec<DisplayRect> = self.windows.iter().map(|w| w.rect).collect();
        for (i, win) in self.windows.iter().enumerate() {
            paint_window(win, &shapes, &displays, i, self.companion_at);
        }
    }
}

fn argb(c: Rgba, alpha: u8) -> u32 {
    let a = (c[3] as u32 * alpha as u32 / 255) << 24;
    a | (c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32
}

struct Pen(*mut GpPen);
impl Drop for Pen {
    fn drop(&mut self) {
        // SAFETY: pen from GdipCreatePen1.
        unsafe { GdipDeletePen(self.0) };
    }
}
struct Brush(*mut GpSolidFill);
impl Drop for Brush {
    fn drop(&mut self) {
        // SAFETY: brush from GdipCreateSolidFill.
        unsafe { GdipDeleteBrush(self.0 as *mut GpBrush) };
    }
}

fn pen(color: u32, width: f64) -> Option<Pen> {
    let mut p: *mut GpPen = std::ptr::null_mut();
    // SAFETY: out-parameter call; round caps for ink.
    unsafe {
        if GdipCreatePen1(color, width as f32, UnitPixel, &mut p) != Status(0) || p.is_null() {
            return None;
        }
        GdipSetPenLineCap197819(p, LineCapRound, LineCapRound, DashCapRound);
    }
    Some(Pen(p))
}

fn brush(color: u32) -> Option<Brush> {
    let mut b: *mut GpSolidFill = std::ptr::null_mut();
    // SAFETY: out-parameter call.
    unsafe {
        if GdipCreateSolidFill(color, &mut b) != Status(0) || b.is_null() {
            return None;
        }
    }
    Some(Brush(b))
}

fn paint_window(
    win: &DisplayWindow,
    shapes: &[(RenderShape, bool, f64)],
    displays: &[DisplayRect],
    index: usize,
    companion_at: Option<[f64; 2]>,
) {
    // SAFETY: GDI+ on this thread's DIB DC; every object created here is
    // deleted here. UpdateLayeredWindow presents the DIB with per-pixel
    // alpha; an empty scene presents a fully transparent window.
    unsafe {
        let mut g: *mut GpGraphics = std::ptr::null_mut();
        if GdipCreateFromHDC(win.dc, &mut g) != Status(0) || g.is_null() {
            return;
        }
        GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
        GdipGraphicsClear(g, 0);
        let d = win.rect;
        for (shape, keep, age) in shapes {
            if !overlay::displays_for(shape, displays).contains(&index) {
                continue;
            }
            let alpha = overlay::fade_alpha(*age, *keep);
            paint_shape(g, shape, d, alpha, companion_at);
        }
        GdipDeleteGraphics(g);
        let dst = POINT { x: d[0] as i32, y: d[1] as i32 };
        let size = SIZE { cx: d[2] as i32, cy: d[3] as i32 };
        let src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let _ = UpdateLayeredWindow(
            win.hwnd,
            None,
            Some(&dst),
            Some(&size),
            Some(win.dc),
            Some(&src),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        );
        // Stay above ordinary windows without taking activation.
        let _ = SetWindowPos(
            win.hwnd,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
        let _ = ShowWindow(win.hwnd, if shapes.is_empty() { SW_HIDE } else { SW_SHOWNOACTIVATE });
    }
}

/// SAFETY: `g` is a live GDI+ graphics on the overlay thread.
unsafe fn paint_shape(g: *mut GpGraphics, shape: &RenderShape, d: DisplayRect, alpha: u8, companion_at: Option<[f64; 2]>) {
    // SAFETY: caller guarantees `g` is live; see the fn doc.
    unsafe { paint_shape_inner(g, shape, d, alpha, companion_at) }
}

unsafe fn paint_shape_inner(g: *mut GpGraphics, shape: &RenderShape, d: DisplayRect, alpha: u8, companion_at: Option<[f64; 2]>) {
    // SAFETY: caller guarantees `g` is live; every GDI+ object created
    // here is deleted here (Pen/Brush guards).
    unsafe {
    let loc = |p: [f64; 2]| overlay::local(p, d);
    let rect = |r: [f64; 4]| overlay::local_rect(r, d);
    match shape {
        RenderShape::Point { at, label, color } => {
            let at = companion_at.unwrap_or(*at);
            let p = loc(at);
            // Companion ring + centre dot; the user's pointer never moves.
            if let Some(pen) = pen(argb(*color, alpha), 3.0) {
                GdipDrawEllipseI(g, pen.0, (p[0] - 13.0) as i32, (p[1] - 13.0) as i32, 26, 26);
            }
            if let Some(fill) = brush(argb(*color, alpha)) {
                GdipFillEllipseI(g, fill.0 as *mut GpBrush, (p[0] - 4.0) as i32, (p[1] - 4.0) as i32, 8, 8);
            }
            if let Some(label) = label {
                tag(g, [at[0] - 14.0, at[1] - 14.0, 28.0, 28.0], label, *color, d, alpha);
            }
        }
        RenderShape::Circle { rect: r, label, color, width } => {
            let r = rect(*r);
            if let Some(pen) = pen(argb(*color, alpha), *width) {
                GdipDrawEllipseI(g, pen.0, r[0] as i32, r[1] as i32, r[2] as i32, r[3] as i32);
            }
            if let Some(label) = label {
                tag(g, shape.bounds(), label, *color, d, alpha);
            }
        }
        RenderShape::Highlight { rect: r, label, color, width } => {
            let r = rect(*r);
            // Translucent wash, then the outline.
            let wash = argb(*color, alpha / 5);
            if let Some(fill) = brush(wash) {
                GdipFillRectangleI(g, fill.0 as *mut GpBrush, r[0] as i32, r[1] as i32, r[2] as i32, r[3] as i32);
            }
            if let Some(pen) = pen(argb(*color, alpha), *width) {
                GdipDrawRectangleI(g, pen.0, r[0] as i32, r[1] as i32, r[2] as i32, r[3] as i32);
            }
            if let Some(label) = label {
                tag(g, shape.bounds(), label, *color, d, alpha);
            }
        }
        RenderShape::Ellipse { rect: r, label, color, width } => {
            let r = rect(*r);
            if let Some(fill) = brush(argb(*color, alpha / 5)) {
                GdipFillEllipseI(g, fill.0 as *mut GpBrush, r[0] as i32, r[1] as i32, r[2] as i32, r[3] as i32);
            }
            if let Some(pen) = pen(argb(*color, alpha), *width) {
                GdipDrawEllipseI(g, pen.0, r[0] as i32, r[1] as i32, r[2] as i32, r[3] as i32);
            }
            if let Some(label) = label {
                tag(g, shape.bounds(), label, *color, d, alpha);
            }
        }
        RenderShape::Arrow { from, to, label, color, width } => {
            let (a, b) = (loc(*from), loc(*to));
            if let Some(pen) = pen(argb(*color, alpha), *width) {
                GdipDrawLineI(g, pen.0, a[0] as i32, a[1] as i32, b[0] as i32, b[1] as i32);
                for corner in draw::arrow_head(*from, *to, 15.0) {
                    let c = loc(corner);
                    GdipDrawLineI(g, pen.0, b[0] as i32, b[1] as i32, c[0] as i32, c[1] as i32);
                }
            }
            if let Some(label) = label {
                tag(g, [from[0] - 10.0, from[1] - 10.0, 20.0, 20.0], label, *color, d, alpha);
            }
        }
        RenderShape::Segment { from, to, color, width } => {
            let (a, b) = (loc(*from), loc(*to));
            if let Some(pen) = pen(argb(*color, alpha), *width) {
                GdipDrawLineI(g, pen.0, a[0] as i32, a[1] as i32, b[0] as i32, b[1] as i32);
            }
        }
        RenderShape::Label { at, text, color } => {
            tag(g, [at[0] - 10.0, at[1] - 10.0, 20.0, 20.0], text, *color, d, alpha);
        }
        RenderShape::Step { k, at, label, color } => {
            let p = loc(*at);
            if let Some(fill) = brush(argb(*color, alpha)) {
                GdipFillEllipseI(g, fill.0 as *mut GpBrush, (p[0] - 13.0) as i32, (p[1] - 13.0) as i32, 26, 26);
            }
            text(g, &k.to_string(), [p[0] - 13.0, p[1] - 10.0, 26.0, 20.0], [255, 255, 255, 255], alpha, true);
            if let Some(label) = label {
                tag(g, [at[0] - 14.0, at[1] - 14.0, 28.0, 28.0], label, *color, d, alpha);
            }
        }
    }
    }
}

/// A label tag: dark pill, white text, under the shape's bounds.
/// SAFETY: `g` is a live GDI+ graphics on the overlay thread.
unsafe fn tag(g: *mut GpGraphics, bounds: [f64; 4], label: &str, color: Rgba, d: DisplayRect, alpha: u8) {
    // SAFETY: caller guarantees `g` is live.
    unsafe {
    let r = overlay::tag_rect(bounds, label, Some(d));
    let local = overlay::local_rect(r, d);
    if let Some(fill) = brush(argb([17, 24, 39, 235], alpha)) {
        GdipFillRectangleI(
            g,
            fill.0 as *mut GpBrush,
            local[0] as i32,
            local[1] as i32,
            local[2] as i32,
            local[3] as i32,
        );
    }
    if let Some(pen) = pen(argb(color, alpha), 1.5) {
        GdipDrawRectangleI(g, pen.0, local[0] as i32, local[1] as i32, local[2] as i32, local[3] as i32);
    }
    text(
        g,
        label,
        [local[0] + 8.0, local[1] + 3.0, local[2] - 16.0, local[3] - 6.0],
        [255, 255, 255, 255],
        alpha,
        false,
    );
    }
}

/// SAFETY: `g` is a live GDI+ graphics on the overlay thread.
unsafe fn text(g: *mut GpGraphics, s: &str, rect: [f64; 4], color: Rgba, alpha: u8, center: bool) {
    let mut family: *mut GpFontFamily = std::ptr::null_mut();
    let mut font: *mut GpFont = std::ptr::null_mut();
    let mut format: *mut GpStringFormat = std::ptr::null_mut();
    // SAFETY: out-parameter calls; everything created is deleted below.
    unsafe {
        if GdipCreateFontFamilyFromName(w!("Segoe UI"), std::ptr::null_mut(), &mut family) != Status(0) {
            return;
        }
        if GdipCreateFont(family, 14.0, FontStyleRegular.0, UnitPixel, &mut font) != Status(0) {
            GdipDeleteFontFamily(family);
            return;
        }
        GdipCreateStringFormat(0, 0, &mut format);
        if let Some(fill) = brush(argb(color, alpha)) {
            let wide: Vec<u16> = s.encode_utf16().collect();
            let layout = RectF {
                X: rect[0] as f32 + if center { 0.0 } else { 0.0 },
                Y: rect[1] as f32,
                Width: rect[2] as f32,
                Height: rect[3] as f32,
            };
            GdipDrawString(
                g,
                PCWSTR(wide.as_ptr()),
                wide.len() as i32,
                font,
                &layout,
                format,
                fill.0 as *mut GpBrush,
            );
        }
        if !format.is_null() {
            GdipDeleteStringFormat(format);
        }
        GdipDeleteFont(font);
        GdipDeleteFontFamily(family);
    }
}
