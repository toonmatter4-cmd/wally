//! Cursor-monitor screen capture + adaptive JPEG resize ladder (in memory only, never disk).
//! Ported from `reference/tally/src-tauri/src/capture.rs`.

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{ColorType, RgbImage};
use std::io::Cursor;
use thiserror::Error;

pub const RESIZE_LADDER: &[u32] = &[2048, 1920, 1600, 1280];
pub const DEFAULT_JPEG_QUALITY: u8 = 80;
pub const MAX_IMAGE_BYTES: usize = 3_000_000;

#[derive(Debug, Clone, Error)]
pub enum CaptureError {
    #[error("Screen capture failed: {0}")]
    Platform(String),
    #[error("Image encoding failed: {0}")]
    Encode(String),
}

#[derive(Debug, Clone)]
pub struct CapturedImage {
    pub width: u32,
    pub height: u32,
    pub jpeg_bytes: Vec<u8>,
    pub ladder_step: usize,
    pub capture_ms: u64,
}

pub fn fit_within_longest_edge(width: u32, height: u32, max_edge: u32) -> (u32, u32) {
    let longest = width.max(height);
    if longest == 0 || longest <= max_edge {
        return (width.max(1), height.max(1));
    }
    let scale = f64::from(max_edge) / f64::from(longest);
    let new_w = (f64::from(width) * scale).round().max(1.0) as u32;
    let new_h = (f64::from(height) * scale).round().max(1.0) as u32;
    (new_w, new_h)
}

pub fn encode_with_ladder(
    width: u32,
    height: u32,
    rgb: Vec<u8>,
    max_bytes: usize,
    start_step: usize,
) -> Result<CapturedImage, CaptureError> {
    let src = RgbImage::from_raw(width, height, rgb)
        .ok_or_else(|| CaptureError::Encode("invalid RGB buffer size".to_string()))?;
    let start = start_step.min(RESIZE_LADDER.len() - 1);
    let mut last: Option<CapturedImage> = None;

    for (step, &max_edge) in RESIZE_LADDER.iter().enumerate().skip(start) {
        let (tw, th) = fit_within_longest_edge(width, height, max_edge);
        let resized = if (tw, th) == (width, height) {
            src.clone()
        } else {
            image::imageops::resize(&src, tw, th, FilterType::Triangle)
        };
        let mut buf = Cursor::new(Vec::new());
        let mut enc = JpegEncoder::new_with_quality(&mut buf, DEFAULT_JPEG_QUALITY);
        enc.encode(resized.as_raw(), tw, th, ColorType::Rgb8.into())
            .map_err(|e| CaptureError::Encode(e.to_string()))?;
        let jpeg_bytes = buf.into_inner();
        let fits = jpeg_bytes.len() <= max_bytes;
        let candidate = CapturedImage {
            width: tw,
            height: th,
            jpeg_bytes,
            ladder_step: step,
            capture_ms: 0,
        };
        if fits {
            return Ok(candidate);
        }
        last = Some(candidate);
    }

    last.ok_or_else(|| CaptureError::Encode("resize ladder exhausted".to_string()))
}

#[cfg(windows)]
pub fn capture_cursor_monitor() -> Result<CapturedImage, CaptureError> {
    use std::mem::size_of;
    use std::time::Instant;
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{
        BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC,
        GetDIBits, GetMonitorInfoW, MonitorFromPoint, ReleaseDC, SelectObject, BITMAPINFO,
        BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, MONITORINFO, MONITOR_DEFAULTTONEAREST, SRCCOPY,
    };
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

    let started = Instant::now();
    // SAFETY: Standard Win32 GDI calls with matched cleanup on every exit path.
    let (w, h, bgra) = unsafe {
        let mut pt = POINT::default();
        GetCursorPos(&mut pt).map_err(|e| CaptureError::Platform(format!("GetCursorPos: {e}")))?;

        let hmon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(hmon, &mut mi).as_bool() {
            return Err(CaptureError::Platform("GetMonitorInfoW failed".to_string()));
        }
        let rc = mi.rcMonitor;
        let width = rc.right - rc.left;
        let height = rc.bottom - rc.top;
        if width <= 0 || height <= 0 {
            return Err(CaptureError::Platform(
                "invalid monitor dimensions".to_string(),
            ));
        }

        let hdc_screen = GetDC(None);
        if hdc_screen.is_invalid() {
            return Err(CaptureError::Platform("GetDC failed".to_string()));
        }
        let hdc_mem = CreateCompatibleDC(Some(hdc_screen));
        if hdc_mem.is_invalid() {
            let _ = ReleaseDC(None, hdc_screen);
            return Err(CaptureError::Platform(
                "CreateCompatibleDC failed".to_string(),
            ));
        }
        let hbmp = CreateCompatibleBitmap(hdc_screen, width, height);
        if hbmp.is_invalid() {
            let _ = DeleteDC(hdc_mem);
            let _ = ReleaseDC(None, hdc_screen);
            return Err(CaptureError::Platform(
                "CreateCompatibleBitmap failed".to_string(),
            ));
        }
        let old_obj = SelectObject(hdc_mem, hbmp.into());
        let blit_res = BitBlt(
            hdc_mem,
            0,
            0,
            width,
            height,
            Some(hdc_screen),
            rc.left,
            rc.top,
            SRCCOPY,
        );
        if let Err(e) = blit_res {
            SelectObject(hdc_mem, old_obj);
            let _ = DeleteObject(hbmp.into());
            let _ = DeleteDC(hdc_mem);
            let _ = ReleaseDC(None, hdc_screen);
            return Err(CaptureError::Platform(format!("BitBlt: {e}")));
        }

        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels = vec![0u8; (width as usize) * (height as usize) * 4];
        let lines = GetDIBits(
            hdc_mem,
            hbmp,
            0,
            height as u32,
            Some(pixels.as_mut_ptr().cast()),
            &mut bmi,
            DIB_RGB_COLORS,
        );

        SelectObject(hdc_mem, old_obj);
        let _ = DeleteObject(hbmp.into());
        let _ = DeleteDC(hdc_mem);
        let _ = ReleaseDC(None, hdc_screen);

        if lines == 0 {
            return Err(CaptureError::Platform("GetDIBits returned 0".to_string()));
        }
        (width as u32, height as u32, pixels)
    };

    let mut rgb = Vec::with_capacity((w as usize) * (h as usize) * 3);
    for px in bgra.as_chunks::<4>().0 {
        rgb.push(px[2]);
        rgb.push(px[1]);
        rgb.push(px[0]);
    }
    let mut encoded = encode_with_ladder(w, h, rgb, MAX_IMAGE_BYTES, 0)?;
    encoded.capture_ms = started.elapsed().as_millis() as u64;
    Ok(encoded)
}

#[cfg(not(windows))]
pub fn capture_cursor_monitor() -> Result<CapturedImage, CaptureError> {
    Err(CaptureError::Platform(
        "screen capture is supported on Windows only".to_string(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid_rgb(w: u32, h: u32, color: [u8; 3]) -> Vec<u8> {
        let mut out = Vec::with_capacity((w as usize) * (h as usize) * 3);
        for _ in 0..(w * h) {
            out.extend_from_slice(&color);
        }
        out
    }

    #[test]
    fn never_upscales_smaller_displays_and_scales_4k() {
        assert_eq!(fit_within_longest_edge(1366, 768, 2048), (1366, 768));
        assert_eq!(fit_within_longest_edge(3840, 2160, 2048), (2048, 1152));
        assert_eq!(fit_within_longest_edge(3840, 2160, 1280), (1280, 720));
    }

    #[test]
    fn encodes_valid_jpeg_and_steps_down_when_over_budget() {
        let rgb = solid_rgb(1366, 768, [40, 90, 180]);
        let img = encode_with_ladder(1366, 768, rgb, MAX_IMAGE_BYTES, 0).unwrap();
        assert_eq!((img.width, img.height), (1366, 768));
        assert_eq!(&img.jpeg_bytes[0..2], &[0xFF, 0xD8]);

        let rgb_4k = solid_rgb(3840, 2160, [20, 20, 20]);
        let stepped = encode_with_ladder(3840, 2160, rgb_4k, 1, 0).unwrap();
        assert_eq!(stepped.ladder_step, RESIZE_LADDER.len() - 1);
        assert_eq!((stepped.width, stepped.height), (1280, 720));
    }
}
