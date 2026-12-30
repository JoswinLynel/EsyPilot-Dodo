//! The agent cursor (decisions D-003, D-020): a native window drawn here, not a web page. It is layered, click-through,
//! topmost, never activated, absent from the taskbar and Alt+Tab, and excluded from screen captures. It shows the owner's
//! arrow pointing right with its hot spot at the tip, and moves only when told to: to each control EsyPilot is about
//! to use (`follow_actions` in main.rs), and in Settings' preview. It is never the Windows pointer.
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::*;

/// The owner's arrow (src-tauri/assets/arrow.json): a 0..1 box, pointing right.
const ARROW: [(f64, f64); 24] = [
    (0.0168, 0.894), (0.0, 0.841), (0.0209, 0.7364), (0.0692, 0.5999), (0.1016, 0.5187), (0.0935, 0.4255),
    (0.0577, 0.274), (0.0399, 0.1476), (0.0658, 0.068), (0.122, 0.0176), (0.1949, 0.0), (0.346, 0.0551),
    (0.5581, 0.1667), (0.7234, 0.259), (0.8659, 0.3439), (0.9697, 0.4345), (1.0, 0.5187), (0.9943, 0.5946),
    (0.9604, 0.6561), (0.7431, 0.7692), (0.3672, 0.9245), (0.1591, 0.9919), (0.1066, 0.9783), (0.0555, 0.9434),
];
const HOT: (f64, f64) = (1.0, 0.5187);
/// Arrow size at 100% scaling, in pixels.
const SIZE_DIP: f64 = 24.0;
/// Deep heading green from the icon (docs/design/direction.md), with a white outline and a small neutral shadow so it
/// reads on any wallpaper.
pub const FILL: (u8, u8, u8) = (0x1F, 0x3B, 0x2D);

enum Cmd {
    Move(i32, i32, u64),
    Result(bool),
    Hide,
    ExcludeFromCapture(bool),
}

#[derive(Clone)]
pub struct Cursor {
    tx: mpsc::Sender<Cmd>,
    thread: u32,
    pub hwnd: isize,
    requested: Arc<AtomicU64>,
    done: Arc<AtomicU64>,
    /// Milliseconds between the frames of the last move, for the smoothness check.
    pub frames: Arc<Mutex<Vec<f64>>>,
}

impl Cursor {
    pub fn start() -> Option<Cursor> {
        let (tx, rx) = mpsc::channel();
        let (ready_tx, ready_rx) = mpsc::channel();
        let done = Arc::new(AtomicU64::new(0));
        let frames = Arc::new(Mutex::new(Vec::new()));
        let (d, f) = (done.clone(), frames.clone());
        std::thread::Builder::new().name("cursor".into()).spawn(move || unsafe { run(rx, ready_tx, d, f) }).ok()?;
        let (thread, hwnd) = ready_rx.recv().ok()??;
        Some(Cursor { tx, thread, hwnd, requested: Arc::new(AtomicU64::new(0)), done, frames })
    }

    fn send(&self, c: Cmd) {
        if self.tx.send(c).is_ok() {
            unsafe {
                let _ = PostThreadMessageW(self.thread, WM_APP, WPARAM(0), LPARAM(0)); // wakes the window's thread
            }
        }
    }

    /// Glides the hot spot to a point in physical screen pixels.
    pub fn move_to(&self, x: i32, y: i32) {
        let id = self.requested.fetch_add(1, Ordering::SeqCst) + 1;
        self.send(Cmd::Move(x, y, id));
    }

    /// Points at a rectangle: the tip goes to the left middle of it, as a person points at a control. Not at one that
    /// has no size or is on no screen.
    pub fn point_at(&self, r: RECT) {
        let (x, y) = (r.left + ((r.right - r.left) / 8).min(24), (r.top + r.bottom) / 2);
        if r.right > r.left && r.bottom > r.top && !unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONULL) }.is_invalid() {
            self.move_to(x, y);
        }
    }

    /// A small push forward for an action that was done, a shake for one that was not.
    pub fn show_result(&self, ok: bool) {
        self.send(Cmd::Result(ok));
    }

    pub fn hide(&self) {
        self.send(Cmd::Hide);
    }

    /// Where the tip is on the screen now, for the tests. None while it is hidden.
    pub fn tip(&self) -> Option<(i32, i32)> {
        let h = HWND(self.hwnd as *mut _);
        let mut r = RECT::default();
        unsafe { IsWindowVisible(h).as_bool() && GetWindowRect(h, &mut r).is_ok() }.then(|| {
            let hot = layout((r.right - r.left) as f64 / layout(1.0).0 as f64).4;
            (r.left + hot.0.round() as i32, r.top + hot.1.round() as i32)
        })
    }

    /// For the capture check only: shows whether the check can see the cursor at all.
    pub fn exclude_from_capture(&self, on: bool) {
        self.send(Cmd::ExcludeFromCapture(on));
    }

    /// True when every move asked for has finished.
    pub fn settled(&self) -> bool {
        self.done.load(Ordering::SeqCst) >= self.requested.load(Ordering::SeqCst)
    }

    pub fn wait_settled(&self, limit: Duration) -> bool {
        let start = Instant::now();
        while !self.settled() {
            if start.elapsed() > limit {
                return false;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        true
    }
}

#[derive(serde::Serialize, Clone, Debug)]
pub struct Monitor {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub work_left: i32,
    pub work_top: i32,
    pub work_right: i32,
    pub work_bottom: i32,
    pub dpi: u32,
}

pub fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> windows::core::BOOL {
        let list = &mut *(data.0 as *mut Vec<Monitor>);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if GetMonitorInfoW(m, &mut mi).as_bool() {
            let (mut x, mut y) = (96, 96);
            let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y);
            let (r, w) = (mi.rcMonitor, mi.rcWork);
            list.push(Monitor {
                left: r.left, top: r.top, right: r.right, bottom: r.bottom,
                work_left: w.left, work_top: w.top, work_right: w.right, work_bottom: w.bottom, dpi: x,
            });
        }
        true.into()
    }
    let mut list = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut list as *mut _ as isize));
    }
    list
}

fn scale_at(x: i32, y: i32) -> f64 {
    unsafe {
        let m = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let (mut dx, mut dy) = (96, 96);
        let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        dx as f64 / 96.0
    }
}

/// The arrow at one scale, in a 32-bit premultiplied bitmap selected into its own DC.
struct Sprite {
    scale: f64,
    w: i32,
    h: i32,
    hot: (f64, f64),
    dc: HDC,
    bmp: HBITMAP,
}

impl Drop for Sprite {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteDC(self.dc);
            let _ = DeleteObject(self.bmp.into());
        }
    }
}

/// Canvas size and hot spot for a scale: the arrow plus room for its outline and shadow.
pub fn layout(scale: f64) -> (i32, i32, f64, f64, (f64, f64)) {
    let size = SIZE_DIP * scale;
    let pad = (5.0 * scale).ceil();
    let side = (size + 2.0 * pad).ceil() as i32;
    (side, side, size, pad, (pad + HOT.0 * size, pad + HOT.1 * size))
}

fn sprite(scale: f64) -> Option<Sprite> {
    let (w, h, size, pad, hot) = layout(scale);
    unsafe {
        let dc = CreateCompatibleDC(None);
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let bmp = CreateDIBSection(Some(dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        SelectObject(dc, bmp.into());
        let px = std::slice::from_raw_parts_mut(bits as *mut u8, (w * h * 4) as usize);
        paint(px, w, h, size, pad, scale);
        Some(Sprite { scale, w, h, hot, dc, bmp })
    }
}

/// Distance from p (in arrow units) to the outline, negative inside.
fn signed_distance(p: (f64, f64)) -> f64 {
    let mut d = f64::MAX;
    let mut inside = false;
    for i in 0..ARROW.len() {
        let a = ARROW[i];
        let b = ARROW[(i + 1) % ARROW.len()];
        let (ex, ey) = (b.0 - a.0, b.1 - a.1);
        let t = (((p.0 - a.0) * ex + (p.1 - a.1) * ey) / (ex * ex + ey * ey)).clamp(0.0, 1.0);
        d = d.min((p.0 - a.0 - t * ex).hypot(p.1 - a.1 - t * ey));
        if (a.1 > p.1) != (b.1 > p.1) && p.0 < a.0 + (p.1 - a.1) / (b.1 - a.1) * ex {
            inside = !inside;
        }
    }
    if inside { -d } else { d }
}

/// Draws the arrow into BGRA premultiplied pixels: shadow, then a white outline, then the green fill, each with one
/// pixel of anti-aliasing.
pub fn paint(px: &mut [u8], w: i32, h: i32, size: f64, pad: f64, scale: f64) {
    let outline = 1.5 * scale;
    let (drop_y, soft) = (1.2 * scale, 2.5 * scale);
    let cover = |sd: f64| (0.5 - sd).clamp(0.0, 1.0);
    for y in 0..h {
        for x in 0..w {
            let at = |dy: f64| signed_distance(((x as f64 + 0.5 - pad) / size, (y as f64 + 0.5 - dy - pad) / size)) * size;
            let sd = at(0.0);
            let shadow = 0.28 * (1.0 - ((at(drop_y) - outline).max(0.0) / soft)).clamp(0.0, 1.0);
            let (mut c, mut a) = ([0.0f64; 3], shadow); // premultiplied: black shadow
            for (colour, alpha) in [((255.0, 255.0, 255.0), cover(sd - outline)), ((FILL.0 as f64, FILL.1 as f64, FILL.2 as f64), cover(sd))] {
                c = [colour.0 * alpha + c[0] * (1.0 - alpha), colour.1 * alpha + c[1] * (1.0 - alpha), colour.2 * alpha + c[2] * (1.0 - alpha)];
                a = alpha + a * (1.0 - alpha);
            }
            let i = ((y * w + x) * 4) as usize;
            px[i] = c[2].round() as u8;
            px[i + 1] = c[1].round() as u8;
            px[i + 2] = c[0].round() as u8;
            px[i + 3] = (a * 255.0).round() as u8;
        }
    }
}

/// "Animation effects" in Windows' settings.
fn animated() -> bool {
    let mut on = windows::core::BOOL(1);
    let _ = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut _ as *mut _), Default::default()) };
    on.as_bool()
}

struct Glide {
    from: (f64, f64),
    to: (f64, f64),
    start: Instant,
    duration: f64,
    id: u64,
    last: Instant,
}

struct State {
    hwnd: HWND,
    sprite: Option<Sprite>,
    pos: (f64, f64),
    visible: bool,
    glide: Option<Glide>,
    /// The result being shown, and since when.
    result: Option<(bool, Instant)>,
}

impl State {
    fn ensure_sprite(&mut self, x: i32, y: i32) {
        let scale = scale_at(x, y);
        if self.sprite.as_ref().map_or(true, |s| (s.scale - scale).abs() > 0.01) {
            self.sprite = sprite(scale);
        }
    }

    /// Puts the hot spot at `p` (physical pixels).
    fn present(&mut self, p: (f64, f64)) {
        self.ensure_sprite(p.0 as i32, p.1 as i32);
        let Some(s) = &self.sprite else { return };
        let dst = POINT { x: (p.0 - s.hot.0).round() as i32, y: (p.1 - s.hot.1).round() as i32 };
        let size = SIZE { cx: s.w, cy: s.h };
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
        unsafe {
            let _ = UpdateLayeredWindow(self.hwnd, None, Some(&dst), Some(&size), Some(s.dc), Some(&POINT::default()), COLORREF(0), Some(&blend), ULW_ALPHA);
        }
        self.pos = p;
    }

    fn command(&mut self, c: Cmd, done: &AtomicU64, frames: &Mutex<Vec<f64>>) {
        match c {
            Cmd::Move(x, y, id) => {
                let to = (x as f64, y as f64);
                let scale = scale_at(x, y);
                if !self.visible {
                    // Appears a little to the left of the target and glides in, so the eye catches where it went.
                    self.present((to.0 - 48.0 * scale, to.1 + 24.0 * scale));
                    unsafe {
                        let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                        let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                    }
                    self.visible = true;
                }
                let dist = (to.0 - self.pos.0).hypot(to.1 - self.pos.1) / scale;
                frames.lock().unwrap().clear();
                self.result = None;
                self.glide = Some(Glide {
                    from: self.pos,
                    to,
                    start: Instant::now(),
                    duration: if animated() { (180.0 + dist * 0.25).clamp(180.0, 400.0) } else { 1.0 },
                    id,
                    last: Instant::now(),
                });
            }
            Cmd::Result(ok) => {
                if self.visible && self.glide.is_none() && animated() {
                    self.result = Some((ok, Instant::now()));
                }
            }
            Cmd::Hide => {
                self.result = None;
                unsafe {
                    let _ = ShowWindow(self.hwnd, SW_HIDE);
                }
                self.visible = false;
                if let Some(g) = self.glide.take() {
                    done.fetch_max(g.id, Ordering::SeqCst);
                }
            }
            Cmd::ExcludeFromCapture(on) => unsafe {
                let _ = SetWindowDisplayAffinity(self.hwnd, if on { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE });
            },
        }
    }

    fn frame(&mut self, done: &AtomicU64, frames: &Mutex<Vec<f64>>) {
        if let Some((ok, since)) = self.result {
            let t = (since.elapsed().as_secs_f64() / if ok { 0.2 } else { 0.36 }).min(1.0);
            let turn = std::f64::consts::PI * t;
            let by = if ok { turn.sin() } else { (6.0 * turn).sin() * (1.0 - t) } * 6.0 * self.sprite.as_ref().map_or(1.0, |s| s.scale);
            let at = self.pos;
            self.present((at.0 + by, at.1));
            self.pos = at;
            if t >= 1.0 {
                self.present(at);
                self.result = None;
            }
            return;
        }
        let Some(g) = &mut self.glide else { return };
        let now = Instant::now();
        frames.lock().unwrap().push(now.duration_since(g.last).as_secs_f64() * 1000.0);
        g.last = now;
        let t = (now.duration_since(g.start).as_secs_f64() * 1000.0 / g.duration).min(1.0);
        let e = if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 }; // ease in and out
        let (dx, dy) = (g.to.0 - g.from.0, g.to.1 - g.from.1);
        let len = dx.hypot(dy).max(1.0);
        let bow = (len * 0.08).min(24.0) * (std::f64::consts::PI * t).sin(); // a slight curve, like a hand moving
        let p = (g.from.0 + dx * e - dy / len * bow, g.from.1 + dy * e + dx / len * bow);
        let (finished, id) = (t >= 1.0, g.id);
        self.present(p);
        if finished {
            self.glide = None;
            done.fetch_max(id, Ordering::SeqCst);
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_NCHITTEST {
        return LRESULT(HTTRANSPARENT as isize); // clicks fall through to the window underneath
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

unsafe fn run(rx: mpsc::Receiver<Cmd>, ready: mpsc::Sender<Option<(u32, isize)>>, done: Arc<AtomicU64>, frames: Arc<Mutex<Vec<f64>>>) {
    let instance = GetModuleHandleW(None).ok().map(|m| m.into());
    let class = w!("EsyPilotAgentCursor");
    let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: instance.unwrap_or_default(), lpszClassName: class, ..Default::default() };
    RegisterClassW(&wc);
    let style = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE;
    let Ok(hwnd) = CreateWindowExW(style, class, w!("EsyPilot agent cursor"), WS_POPUP, 0, 0, 1, 1, None, None, instance, None) else {
        warn!("cursor: the window could not be created");
        let _ = ready.send(None);
        return;
    };
    if SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE).is_err() {
        warn!("cursor: could not exclude the cursor from screen captures");
    }
    let _ = ready.send(Some((GetCurrentThreadId(), hwnd.0 as isize)));
    let mut st = State { hwnd, sprite: None, pos: (0.0, 0.0), visible: false, glide: None, result: None };
    let mut msg = MSG::default();
    loop {
        while let Ok(c) = rx.try_recv() {
            st.command(c, &done, &frames);
        }
        if st.glide.is_some() || st.result.is_some() {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    return;
                }
                DispatchMessageW(&msg);
            }
            st.frame(&done, &frames);
            if DwmFlush().is_err() {
                std::thread::sleep(Duration::from_millis(8)); // one frame per screen refresh when composition allows
            }
        } else if !GetMessageW(&mut msg, None, 0, 0).as_bool() {
            return;
        } else {
            DispatchMessageW(&msg);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrow_is_drawn_inside_its_canvas() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let (w, h, size, pad, hot) = layout(scale);
            let mut px = vec![0u8; (w * h * 4) as usize];
            paint(&mut px, w, h, size, pad, scale);
            let at = |x: i32, y: i32| &px[((y * w + x) * 4) as usize..((y * w + x) * 4 + 4) as usize];
            assert_eq!(at(0, 0)[3], 0, "corner is transparent at {scale}");
            let (cx, cy) = ((pad + 0.4 * size) as i32, (pad + 0.5 * size) as i32);
            assert_eq!(at(cx, cy), &[FILL.2, FILL.1, FILL.0, 255], "body is the fill colour at {scale}");
            assert!(hot.0 < w as f64 && hot.1 < h as f64, "hot spot inside the canvas");
            for p in px.chunks(4) {
                assert!(p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3], "premultiplied");
            }
        }
    }

    #[test]
    fn hot_spot_is_the_tip() {
        assert!(signed_distance(HOT).abs() < 1e-9);
        assert!(signed_distance((0.4, 0.5)) < 0.0);
        assert!(signed_distance((1.2, 0.5)) > 0.0);
    }
}
