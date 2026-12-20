//! Reading a window's text with Windows' own OCR (Windows.Media.Ocr), on the person's PC with no download and no
//! network. Only the target window is read: it is printed by itself (PrintWindow), so nothing else on screen is in the
//! picture. In Milestone 2 OCR is for reading; positions found by OCR are marked as less certain.
use super::error::ToolError;
use super::windows as wins;
use serde::Serialize;
use std::time::Instant;
use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;
use windows::Win32::UI::WindowsAndMessaging::IsWindow;

#[derive(Serialize, Clone, Debug)]
pub struct Line {
    pub text: String,
    /// Screen pixels: left, top, right, bottom.
    pub rect: [i32; 4],
}

#[derive(Serialize, Clone, Debug)]
pub struct Reading {
    pub lines: Vec<Line>,
    pub language: String,
    pub ms: u128,
}

#[cfg(test)]
mod tests {
    #[test]
    fn doubling_keeps_corners_and_blends_between() {
        let px = [0, 0, 0, 255, 200, 200, 200, 255]; // two pixels side by side
        let d = super::double(&px, 2, 1);
        assert_eq!(d.len(), 4 * 2 * 4);
        assert_eq!(d[0], 0);
        assert_eq!(d[4], 100, "half way");
        assert_eq!(d[8], 200);
        assert_eq!(d[12], 200, "edge repeats");
    }
}

impl Reading {
    pub fn text(&self) -> String {
        self.lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n")
    }
}

/// BGRA pixels at twice the size, each new pixel the average of its nearest source pixels (bilinear at half steps).
fn double(px: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut out = vec![0u8; w * h * 16];
    let at = |x: usize, y: usize, c: usize| px[(y.min(h - 1) * w + x.min(w - 1)) * 4 + c] as u16;
    for y in 0..h * 2 {
        for x in 0..w * 2 {
            let (sx, sy, fx, fy) = (x / 2, y / 2, x % 2, y % 2);
            for c in 0..4 {
                let v = (at(sx, sy, c) + at(sx + fx, sy, c) + at(sx, sy + fy, c) + at(sx + fx, sy + fy, c) + 2) / 4;
                out[(y * w * 2 + x) * 4 + c] = v as u8;
            }
        }
    }
    out
}

pub fn read_window(hwnd: isize) -> Result<Reading, ToolError> {
    let t = Instant::now();
    let h = wins::hwnd(hwnd);
    if !unsafe { IsWindow(Some(h)) }.as_bool() {
        return Err(ToolError::Stale("the window has closed".into()));
    }
    if wins::process_info(wins::pid_of(h)).1 {
        return Err(ToolError::Elevated("this window runs as administrator, so EsyPilot does not read it".into()));
    }
    let r = crate::selftest::window_rect(h);
    let (w, hh) = (r.right - r.left, r.bottom - r.top);
    let px = crate::selftest::pixels(h, r, false);
    if px.is_empty() {
        return Err(ToolError::Failed("the window could not be pictured".into()));
    }
    let max = OcrEngine::MaxImageDimension()? as i32;
    if w > max || hh > max {
        // shortcut: refuses windows over the OCR limit (10,000 px today); crop or scale if real windows hit it.
        return Err(ToolError::Failed(format!("the window is {w}×{hh} pixels, more than OCR reads ({max})")));
    }
    // Windows OCR misses text under about 20 px tall; windows of apps that ignore display scaling print theirs at
    // 96 dpi, so the picture is doubled when that still fits.
    let k = if w * 2 <= max && hh * 2 <= max { 2 } else { 1 };
    let px = if k == 2 { double(&px, w as usize, hh as usize) } else { px };
    let dw = DataWriter::new()?;
    dw.WriteBytes(&px)?;
    let bmp = SoftwareBitmap::CreateCopyWithAlphaFromBuffer(&dw.DetachBuffer()?, BitmapPixelFormat::Bgra8, w * k, hh * k, BitmapAlphaMode::Ignore)?;
    let engine = OcrEngine::TryCreateFromUserProfileLanguages()
        .map_err(|_| ToolError::Failed("none of this PC's languages has Windows OCR installed".into()))?;
    let language = engine.RecognizerLanguage().and_then(|l| l.LanguageTag()).map(|s| s.to_string()).unwrap_or_default();
    let result = engine.RecognizeAsync(&bmp)?.join()?;
    let mut lines = Vec::new();
    let all = result.Lines()?;
    for i in 0..all.Size()? {
        let line = all.GetAt(i)?;
        let words = line.Words()?;
        let (mut l, mut tp, mut rt, mut b) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for j in 0..words.Size()? {
            let br = words.GetAt(j)?.BoundingRect()?;
            l = l.min(br.X);
            tp = tp.min(br.Y);
            rt = rt.max(br.X + br.Width);
            b = b.max(br.Y + br.Height);
        }
        let k = k as f32;
        lines.push(Line { text: line.Text()?.to_string(), rect: [r.left + (l / k) as i32, r.top + (tp / k) as i32, r.left + (rt / k).ceil() as i32, r.top + (b / k).ceil() as i32] });
    }
    Ok(Reading { lines, language, ms: t.elapsed().as_millis() })
}
