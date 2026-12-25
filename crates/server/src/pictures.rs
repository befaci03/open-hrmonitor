//! Uploaded pictures, and sounds, which are kept the same way.
//!
//! Browsers draw every format we accept except JPEG XL, which is converted on arrival. Stream Deck
//! keys are drawn by the OpenDeck plugin, which gets a small PNG that the dashboard renders right
//! after the upload. That way only browsers ever have to understand AVIF or SVG.

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use hrm_protocol::{Layout, PICTURE_PATH};
use jxl_oxide::{AllocTracker, JxlImage};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::sync::Semaphore;

use crate::auth::Session;
use crate::db::Db;
use crate::error::{ApiError, ApiResult};
use crate::{AppState, now_ms};

pub const MAX_UPLOAD: usize = 8 * 1024 * 1024;
const MAX_STILL: usize = 500_000;
const MAX_SOUND: usize = 2 * 1024 * 1024;
/// Decoded size, in pixels. A tiny file can claim to be enormous.
const MAX_JXL_PIXELS: u64 = 16_000_000;
const MAX_JXL_MEMORY: usize = 1024 * 1024 * 1024;
/// Uploads that no saved widget uses are dropped after this long.
const KEEP_UNUSED_MS: i64 = 24 * 60 * 60 * 1000;
const PNG: &str = "image/png";

/// An SVG opened directly is a page that can run scripts, on our own address no less. The sandbox
/// takes that away while pictures inside widgets keep working.
const PICTURE_CSP: &str = "sandbox; default-src 'none'; style-src 'unsafe-inline'; img-src data:; font-src data:";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Format {
    Ready(&'static str),
    JpegXl,
}

/// Trust the first bytes, not the name of the file or what the browser says about it.
fn sniff(bytes: &[u8]) -> Option<Format> {
    let head = &bytes[..bytes.len().min(64)];
    let has = |needle: &[u8]| head.windows(needle.len()).any(|part| part == needle);
    if head.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(Format::Ready(PNG))
    } else if head.starts_with(b"\xff\xd8\xff") {
        Some(Format::Ready("image/jpeg"))
    } else if head.starts_with(b"GIF87a") || head.starts_with(b"GIF89a") {
        Some(Format::Ready("image/gif"))
    } else if head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WEBP") {
        Some(Format::Ready("image/webp"))
    } else if head.get(4..8) == Some(b"ftyp") && (has(b"avif") || has(b"avis")) {
        Some(Format::Ready("image/avif"))
    } else if head.starts_with(b"\xff\x0a") || head.starts_with(b"\0\0\0\x0cJXL \r\n\x87\n") {
        Some(Format::JpegXl)
    } else {
        // Editors like to put declarations and comments in front of the actual drawing.
        let start = std::str::from_utf8(bytes).ok()?.trim_start_matches('\u{feff}').trim_start();
        (start.starts_with('<') && start.contains("<svg")).then_some(Format::Ready("image/svg+xml"))
    }
}

/// The same for sounds: formats that browsers can decode.
fn sniff_sound(bytes: &[u8]) -> Option<&'static str> {
    let is_mp3_frame = bytes.first() == Some(&0xff) && bytes.get(1).is_some_and(|byte| byte & 0xe6 == 0xe2);
    if bytes.starts_with(b"ID3") || is_mp3_frame {
        Some("audio/mpeg")
    } else if bytes.starts_with(b"OggS") {
        Some("audio/ogg")
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WAVE") {
        Some("audio/wav")
    } else if bytes.starts_with(b"fLaC") {
        Some("audio/flac")
    } else if bytes.starts_with(b"\x1a\x45\xdf\xa3") {
        Some("audio/webm")
    } else if bytes.get(4..11) == Some(b"ftypM4A") {
        Some("audio/mp4")
    } else {
        None
    }
}

/// Decode the first frame of a JPEG XL file and pack it as PNG.
fn jxl_to_png(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let image = JxlImage::builder()
        .alloc_tracker(AllocTracker::with_limit(MAX_JXL_MEMORY))
        .read(bytes)
        .map_err(|error| error.to_string())?;
    if u64::from(image.width()) * u64::from(image.height()) > MAX_JXL_PIXELS {
        return Err("it has more than 16 megapixels".into());
    }
    let render = image.render_frame(0).map_err(|error| error.to_string())?;
    let mut stream = render.stream();
    let color = match stream.channels() {
        1 => png::ColorType::Grayscale,
        2 => png::ColorType::GrayscaleAlpha,
        3 => png::ColorType::Rgb,
        4 => png::ColorType::Rgba,
        _ => return Err("its color format is not supported".into()),
    };
    let (width, height) = (stream.width(), stream.height());
    let mut pixels = vec![0u8; width as usize * height as usize * stream.channels() as usize];
    stream.write_to_buffer(&mut pixels);

    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(color);
    encoder.set_depth(png::BitDepth::Eight);
    let written = encoder.write_header().and_then(|mut writer| writer.write_image_data(&pixels));
    written.map_err(|error| error.to_string())?;
    Ok(out)
}

pub async fn upload(State(state): State<AppState>, _: Session, body: Bytes) -> ApiResult<(StatusCode, Json<Value>)> {
    let unknown = "That file is not a picture we know. Use PNG, JPEG, JPEG XL, WebP, AVIF, SVG or GIF.";
    let (kind, bytes) = match sniff(&body).ok_or_else(|| ApiError::bad_request(unknown))? {
        Format::Ready(kind) => (kind, body),
        Format::JpegXl => {
            // Decoding can take a lot of memory, so one at a time.
            static DECODING: Semaphore = Semaphore::const_new(1);
            let _permit = DECODING.acquire().await.map_err(ApiError::internal)?;
            let converted = tokio::task::spawn_blocking(move || jxl_to_png(&body)).await?;
            let problem = |error| ApiError::bad_request(format!("This JPEG XL picture cannot be read: {error}."));
            (PNG, Bytes::from(converted.map_err(problem)?))
        }
    };
    store(&state, kind, bytes).await
}

pub async fn upload_sound(
    State(state): State<AppState>,
    _: Session,
    body: Bytes,
) -> ApiResult<(StatusCode, Json<Value>)> {
    if body.len() > MAX_SOUND {
        return Err(ApiError::bad_request("That sound is too large. Keep it under 2 MB."));
    }
    let unknown = "That file is not a sound we know. Use MP3, Ogg, WAV, FLAC, WebM or M4A.";
    let kind = sniff_sound(&body).ok_or_else(|| ApiError::bad_request(unknown))?;
    store(&state, kind, body).await
}

async fn store(state: &AppState, kind: &'static str, bytes: Bytes) -> ApiResult<(StatusCode, Json<Value>)> {
    // Naming files after their content means the same one is only ever stored once.
    let id: String = Sha256::digest(&bytes)[..16].iter().map(|byte| format!("{byte:02x}")).collect();
    let url = format!("{PICTURE_PATH}{id}");
    state
        .db
        .call(move |db| {
            db.execute(
                "INSERT INTO pictures (id, kind, bytes, created_at) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT (id) DO UPDATE SET created_at = excluded.created_at",
                params![id, kind, &bytes[..], now_ms()],
            )
        })
        .await?;
    Ok((StatusCode::CREATED, Json(json!({ "url": url }))))
}

/// Attach the small PNG that Stream Deck keys show.
pub async fn upload_still(
    State(state): State<AppState>,
    _: Session,
    Path(id): Path<String>,
    body: Bytes,
) -> ApiResult<StatusCode> {
    if body.len() > MAX_STILL || sniff(&body) != Some(Format::Ready(PNG)) {
        return Err(ApiError::bad_request("The still must be a PNG of at most 500 kB."));
    }
    let update =
        move |db: &mut Connection| db.execute("UPDATE pictures SET still = ?1 WHERE id = ?2", params![&body[..], id]);
    match state.db.call(update).await? {
        0 => Err(ApiError::not_found("picture")),
        _ => Ok(StatusCode::NO_CONTENT),
    }
}

/// Public like the widgets that show it. The address cannot be guessed without having the file.
pub async fn show(State(state): State<AppState>, Path(id): Path<String>) -> ApiResult<Response> {
    let (kind, bytes): (String, Vec<u8>) = state
        .db
        .call(move |db| {
            db.query_row("SELECT kind, bytes FROM pictures WHERE id = ?1", [id], |row| Ok((row.get(0)?, row.get(1)?)))
                .optional()
        })
        .await?
        .ok_or_else(|| ApiError::not_found("picture"))?;
    let mut headers = HeaderMap::new();
    headers.insert(CONTENT_TYPE, kind.parse().map_err(ApiError::internal)?);
    headers.insert(CONTENT_SECURITY_POLICY, PICTURE_CSP.parse().map_err(ApiError::internal)?);
    headers.insert(CACHE_CONTROL, "public, max-age=31536000, immutable".parse().map_err(ApiError::internal)?);
    Ok((headers, bytes).into_response())
}

/// Replace links to uploads by their stills, for viewers that cannot fetch or decode them.
pub async fn inline(db: &Db, layout: &mut Layout) -> ApiResult<()> {
    let ids: Vec<Option<String>> =
        layout.pictures().map(|url| url.strip_prefix(PICTURE_PATH).map(Into::into)).collect();
    if ids.iter().all(Option::is_none) {
        return Ok(());
    }
    let stills = db
        .call(move |db| {
            let mut statement = db.prepare("SELECT still FROM pictures WHERE id = ?1")?;
            let mut still = |id: String| {
                statement.query_row([id], |row| row.get::<_, Option<Vec<u8>>>(0)).optional().map(Option::flatten)
            };
            ids.into_iter().map(|id| id.map(&mut still).transpose()).collect::<rusqlite::Result<Vec<_>>>()
        })
        .await?;
    for (url, still) in layout.pictures().zip(stills) {
        if let Some(still) = still {
            *url = still.map_or(String::new(), |png| format!("data:{PNG};base64,{}", BASE64_STANDARD.encode(png)));
        }
    }
    Ok(())
}

/// Forget uploads that ended up in no widget.
pub fn drop_unused(db: &Connection, now: i64) -> rusqlite::Result<usize> {
    db.execute(
        "DELETE FROM pictures WHERE created_at < ?1
         AND NOT EXISTS (SELECT 1 FROM widgets WHERE instr(widgets.config, pictures.id) > 0)",
        [now - KEEP_UNUSED_MS],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_are_recognized_by_content() {
        let ready = |kind| Some(Format::Ready(kind));
        assert_eq!(sniff(b"\x89PNG\r\n\x1a\nrest"), ready(PNG));
        assert_eq!(sniff(b"\xff\xd8\xff\xe0"), ready("image/jpeg"));
        assert_eq!(sniff(b"GIF89a"), ready("image/gif"));
        assert_eq!(sniff(b"RIFF\x10\0\0\0WEBPVP8 "), ready("image/webp"));
        assert_eq!(sniff(b"\0\0\0\x20ftypmif1\0\0\0\0mif1avif"), ready("image/avif"));
        assert_eq!(sniff(b"\xff\x0a\x30"), Some(Format::JpegXl));
        assert_eq!(sniff(b"\xef\xbb\xbf<?xml version='1.0'?>\n<!-- hi --><svg/>"), ready("image/svg+xml"));
        for bad in [&b""[..], b"<!doctype html><script>", b"%PDF-1.7", b"RIFF\x10\0\0\0WAVE"] {
            assert_eq!(sniff(bad), None);
        }
    }

    #[test]
    fn sounds_are_told_apart_from_pictures() {
        assert_eq!(sniff_sound(b"RIFF\x10\0\0\0WAVEfmt "), Some("audio/wav"));
        assert_eq!(sniff_sound(b"\xff\xfb\x90\x44"), Some("audio/mpeg"));
        assert_eq!(sniff_sound(b"ID3\x04"), Some("audio/mpeg"));
        for bad in [&b""[..], b"\xff\xd8\xff\xe0", b"RIFF\x10\0\0\0WEBP", b"<svg/>"] {
            assert_eq!(sniff_sound(bad), None);
        }
    }

    #[test]
    fn broken_jpeg_xl_is_an_error_and_not_a_crash() {
        let good = include_bytes!("../tests/data/heart.jxl");
        assert_eq!(sniff(&jxl_to_png(good).unwrap()), Some(Format::Ready(PNG)));
        for end in 0..good.len() {
            let _ = jxl_to_png(&good[..end]);
        }
        assert!(jxl_to_png(&good[..12]).is_err());
    }
}
