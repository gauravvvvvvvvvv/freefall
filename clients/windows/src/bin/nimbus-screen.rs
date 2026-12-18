//! Read-only local preview stream. No networking or input backends.
#[cfg(windows)]
fn main() -> Result<(), String> {
    use freefall_client_core::backend::Capture;
    use freefall_client_core::privacy::{CaptureScope, plan_capture};
    use freefall_windows::win;
    use std::io::Write;
    win::init()?;
    let scope = match std::env::args().nth(1) {
        Some(name) => CaptureScope::Private { display: 1, binding: win::find_target(&name)?, name },
        None => CaptureScope::FullScreen { display: 1 },
    };
    let mut cap = win::capture::WinCapture::new(scope.binding())?;
    let mut out = std::io::stdout().lock();
    loop {
        cap.refresh();
        let bounds = cap.display_bounds(1).ok_or("No primary display")?;
        let windows = if scope.binding().is_some() {cap.windows()} else {vec![]};
        let plan = plan_capture(&scope, bounds, &windows).map_err(|e| format!("{e:?}"))?;
        let frame = cap.grab(1, &plan)?;
        if frame.owner != scope.binding() { return Err("Capture scope changed".into()); }
        out.write_all(&(frame.jpeg.len() as u32).to_le_bytes())
            .and_then(|_|out.write_all(&frame.jpeg))
            .and_then(|_|out.flush()).map_err(|e| e.to_string())?;
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
}
#[cfg(not(windows))]
fn main() {}
