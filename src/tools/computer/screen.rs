use std::io::Cursor;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use base64::Engine;
use image::{imageops::FilterType, DynamicImage, ImageFormat, RgbaImage};
use pinray::{CaptureEvent, CaptureSession, CursorMode, PixelFormat, SourceId, VideoCaptureTarget};

use crate::tools::traits::ToolError;

const MAX_EDGE: u32 = 1024;
const JPEG_QUALITY: u8 = 62;
const FRAME_CACHE_TTL: Duration = Duration::from_secs(3);

static LAST_FRAME: Mutex<Option<(Instant, ScreenShot)>> = Mutex::new(None);

#[derive(Debug, Clone)]
pub struct ScreenShot {
    pub width: u32,
    pub height: u32,
    pub jpeg: Vec<u8>,
    pub display_hint: String,
}

impl ScreenShot {
    pub fn jpeg_base64(&self) -> String {
        base64::engine::general_purpose::STANDARD.encode(&self.jpeg)
    }

    pub fn save_zstd_debug(&self) -> Result<std::path::PathBuf, ToolError> {
        let dir = std::env::temp_dir().join("ai-computer-agent-shots");
        std::fs::create_dir_all(&dir).map_err(|e| ToolError::msg(format!("mkdir shots: {e}")))?;
        let path = dir.join(format!(
            "shot-{}x{}-{}.jpg.zst",
            self.width,
            self.height,
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0)
        ));
        let compressed = zstd::encode_all(self.jpeg.as_slice(), 3)
            .map_err(|e| ToolError::msg(format!("zstd: {e}")))?;
        std::fs::write(&path, compressed)
            .map_err(|e| ToolError::msg(format!("write shot: {e}")))?;
        Ok(path)
    }

    pub fn summary(&self) -> String {
        format!(
            "screenshot {}x{} jpeg={}KB ({})",
            self.width,
            self.height,
            self.jpeg.len() / 1024,
            self.display_hint
        )
    }
}

pub fn capture_primary() -> Result<ScreenShot, ToolError> {
    let mut session = CaptureSession::builder()
        .video_target(VideoCaptureTarget::Display(SourceId::new("auto")))
        .pixel_format(PixelFormat::Rgba8888)
        .cursor_mode(CursorMode::Embedded)
        .frame_rate(Some(5))
        .queue_depth(2)
        .build()
        .map_err(|e| ToolError::msg(format!("pinray build: {e}")))?;

    session
        .start()
        .map_err(|e| ToolError::msg(format!("pinray start: {e}")))?;

    let backend = session.backend_info().kind;
    let mut frame_img: Option<(u32, u32, Vec<u8>)> = None;

    for _ in 0..40 {
        match session.next_event(Some(Duration::from_millis(250))) {
            Ok(CaptureEvent::Video(frame)) => {
                let tight = frame.to_tight_bytes().ok_or_else(|| {
                    ToolError::msg("pinray frame is not host-packed pixels (cannot encode)")
                })?;
                frame_img = Some((frame.width, frame.height, tight));
                break;
            }
            Ok(CaptureEvent::Gap(_)) => continue,
            Ok(_) => continue,
            Err(e) => {
                let _ = session.stop();
                return Err(ToolError::msg(format!("pinray capture: {e}")));
            }
        }
    }

    let _ = session.stop();

    let Some((width, height, rgba)) = frame_img else {
        return Err(ToolError::msg(
            "pinray produced no video frame (check screen-capture permissions)",
        ));
    };

    let mut shot = rgba_to_jpeg_inner(width, height, &rgba)?;
    shot.display_hint = format!("backend={backend:?}");
    store_frame(shot.clone());
    Ok(shot)
}

pub fn store_frame(shot: ScreenShot) {
    if let Ok(mut g) = LAST_FRAME.lock() {
        *g = Some((Instant::now(), shot));
    }
}

pub fn take_fresh_frame(max_age: Duration) -> Option<ScreenShot> {
    let g = LAST_FRAME.lock().ok()?;
    let (at, shot) = g.as_ref()?;
    if at.elapsed() <= max_age {
        Some(shot.clone())
    } else {
        None
    }
}

pub fn capture_or_cached() -> Result<ScreenShot, ToolError> {
    if let Some(shot) = take_fresh_frame(FRAME_CACHE_TTL) {
        return Ok(shot);
    }
    capture_primary()
}

fn rgba_to_jpeg_inner(width: u32, height: u32, rgba: &[u8]) -> Result<ScreenShot, ToolError> {
    let expected = (width as usize)
        .saturating_mul(height as usize)
        .saturating_mul(4);
    if rgba.len() < expected {
        return Err(ToolError::msg(format!(
            "frame buffer too small: got {} want {expected}",
            rgba.len()
        )));
    }

    let img = RgbaImage::from_raw(width, height, rgba[..expected].to_vec())
        .ok_or_else(|| ToolError::msg("failed to build RGBA image"))?;

    let mut dyn_img = DynamicImage::ImageRgba8(img);
    let (w, h) = (dyn_img.width(), dyn_img.height());
    let max_edge = w.max(h);
    if max_edge > MAX_EDGE {
        let scale = MAX_EDGE as f32 / max_edge as f32;
        let nw = ((w as f32) * scale).round().max(1.0) as u32;
        let nh = ((h as f32) * scale).round().max(1.0) as u32;
        dyn_img = dyn_img.resize(nw, nh, FilterType::Triangle);
    }

    let mut jpeg = Cursor::new(Vec::new());
    let rgb = dyn_img.to_rgb8();
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, JPEG_QUALITY);
    encoder
        .encode(
            rgb.as_raw(),
            rgb.width(),
            rgb.height(),
            image::ExtendedColorType::Rgb8,
        )
        .map_err(|e| ToolError::msg(format!("jpeg encode: {e}")))?;

    let _ = ImageFormat::Jpeg;

    Ok(ScreenShot {
        width: rgb.width(),
        height: rgb.height(),
        jpeg: jpeg.into_inner(),
        display_hint: String::new(),
    })
}

pub fn list_window_titles() -> Result<Vec<String>, ToolError> {
    let sources = pinray::enumerate_sources()
        .map_err(|e| ToolError::msg(format!("enumerate_sources: {e}")))?;
    let mut titles = Vec::new();
    for s in sources {
        if let pinray::CaptureSource::Window(w) = s {
            if !w.title.trim().is_empty() {
                titles.push(w.title);
            }
        }
    }
    titles.sort();
    titles.dedup();
    Ok(titles)
}
