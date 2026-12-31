//! Camera worker (1 Jan 2027): WinRT MediaCapture +
//! MediaFrameReader on its own MTA thread. The UI thread
//! never blocks on camera init/permission (hang lesson):
//! commands go in, preview frames + status come out.
//! Camera is only initialized while the Camera page is
//! open (privacy + performance); Stop releases it.
//! Photo = JPG, recording = MP4 (H.264/AAC when mic
//! allowed, video-only fallback), saved to the configured
//! folder. Permission denial / no camera = clear status
//! text in the page, never a crash or hang.
#![allow(unused_imports)]
#[cfg(windows)]
use super::common::*;
use crate::state::*;
use std::sync::mpsc::{Receiver, Sender};
#[cfg(windows)]
use std::time::Duration;

#[cfg(not(windows))]
pub fn spawn_camera(_tx: Sender<CameraState>, _rx: Receiver<CameraCmd>) {}

#[cfg(windows)]
pub fn spawn_camera(tx: Sender<CameraState>, rx: Receiver<CameraCmd>) {
    std::thread::spawn(move || {
        ro_init_mta();
        use windows::Devices::Enumeration::*;
        use windows::Graphics::Imaging::*;
        use windows::Media::Capture::Frames::*;
        use windows::Media::Capture::*;
        use windows::Media::MediaProperties::*;
        use windows::Storage::*;

        let mut capture: Option<MediaCapture> = None;
        let mut reader: Option<MediaFrameReader> = None;
        let mut folder = String::new();
        let mut recording = false;
        let mut photo_png = false;
        let mut video_quality = 0u32;
        let mut frames_seen = 0u64;
        let mut frame_errors = 0u64;
        let mut status = String::new();
        let mut last_saved = String::new();
        let mut last_frame_at = std::time::Instant::now() - Duration::from_secs(1);

        let publish = |tx: &Sender<CameraState>,
                       status: &str,
                       frame: Option<(u32, u32, Vec<u8>)>,
                       recording: bool,
                       last_saved: &str|
         -> bool {
            tx.send(CameraState {
                status: status.to_string(),
                frame,
                recording,
                last_saved: last_saved.to_string(),
            })
            .is_ok()
        };

        loop {
            let timeout = if reader.is_some() {
                Duration::from_millis(66)
            } else {
                Duration::from_millis(500)
            };
            match rx.recv_timeout(timeout) {
                Ok(CameraCmd::Start {
                    folder: f,
                    photo_png: png,
                    video_quality: quality,
                }) => {
                    folder = f;
                    photo_png = png;
                    video_quality = quality;
                    if capture.is_some() {
                        continue;
                    }
                    status = "Starting camera…".into();
                    if !publish(&tx, &status, None, recording, &last_saved) {
                        return;
                    }
                    match start_capture() {
                        Ok((cap, read)) => {
                            capture = Some(cap);
                            reader = Some(read);
                            status = "Camera on — waiting for first frame…".into();
                            frames_seen = 0;
                            frame_errors = 0;
                        }
                        Err(msg) => {
                            status = msg;
                            capture = None;
                            reader = None;
                        }
                    }
                    if !publish(&tx, &status, None, recording, &last_saved) {
                        return;
                    }
                }
                Ok(CameraCmd::Stop) => {
                    if recording {
                        if let Some(cap) = &capture {
                            if let Ok(op) = cap.StopRecordAsync() {
                                let _ = wait_action(&op, Duration::from_secs(5));
                            }
                        }
                        recording = false;
                    }
                    if let Some(read) = reader.take() {
                        if let Ok(op) = read.StopAsync() {
                            let _ = wait_action(&op, Duration::from_secs(3));
                        }
                    }
                    capture = None;
                    status = String::new();
                    if !publish(&tx, &status, None, recording, &last_saved) {
                        return;
                    }
                }
                Ok(CameraCmd::Photo) => {
                    if let Some(cap) = &capture {
                        match save_photo(cap, &folder, photo_png) {
                            Ok(name) => {
                                last_saved = format!("Saved {name}");
                                status = "Camera on — waiting for first frame…".into();
                                frames_seen = 0;
                                frame_errors = 0;
                            }
                            Err(e) => status = format!("Photo failed: {e}"),
                        }
                        if !publish(&tx, &status, None, recording, &last_saved) {
                            return;
                        }
                    }
                }
                Ok(CameraCmd::ToggleRecord) => {
                    if let Some(cap) = &capture {
                        if recording {
                            match cap
                                .StopRecordAsync()
                                .map_err(|e| format!("{e}"))
                                .and_then(|op| wait_action(&op, Duration::from_secs(8)))
                            {
                                Ok(()) => {
                                    recording = false;
                                    status = "Camera on — waiting for first frame…".into();
                                    frames_seen = 0;
                                    frame_errors = 0;
                                }
                                Err(e) => status = format!("Stop recording failed: {e}"),
                            }
                        } else {
                            match start_recording(cap, &folder, video_quality) {
                                Ok(name) => {
                                    recording = true;
                                    last_saved = format!("Recording {name}");
                                    status = "Recording…".into();
                                }
                                Err(e) => status = format!("Recording failed: {e}"),
                            }
                        }
                        if !publish(&tx, &status, None, recording, &last_saved) {
                            return;
                        }
                    }
                }
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            }
            pump_messages();
            // Preview frames, throttled to ~15fps, downscaled
            // in the page texture step. Latest frame only.
            if let Some(read) = &reader {
                if last_frame_at.elapsed() >= Duration::from_millis(66) {
                    match grab_frame(read) {
                        Ok(frame) => {
                            last_frame_at = std::time::Instant::now();
                            frames_seen += 1;
                            if frames_seen == 1 {
                                crate::log::info(&format!(
                                    "camera first frame {}x{}",
                                    frame.0, frame.1
                                ));
                                if status.contains("waiting") {
                                    status = "Camera on".into();
                                }
                            }
                            if !publish(&tx, &status, Some(frame), recording, &last_saved) {
                                return;
                            }
                        }
                        Err(why) => {
                            frame_errors += 1;
                            if frame_errors == 1 || frame_errors % 150 == 0 {
                                crate::log::error(&format!(
                                    "camera frame failed ({frame_errors}): {why}"
                                ));
                            }
                            if frames_seen == 0 && frame_errors > 90 {
                                status = format!(
                                    "Camera is on but no preview frames arrived ({why}). Try reopening this page."
                                );
                                if !publish(&tx, &status, None, recording, &last_saved) {
                                    return;
                                }
                                frame_errors = 0;
                            }
                        }
                    }
                }
            }
        }
    });
}

#[cfg(windows)]
fn start_capture() -> Result<
    (
        windows::Media::Capture::MediaCapture,
        windows::Media::Capture::Frames::MediaFrameReader,
    ),
    String,
> {
    use windows::Devices::Enumeration::*;
    use windows::Media::Capture::Frames::*;
    use windows::Media::Capture::*;

    // Any camera at all? Clear message instead of a hang.
    let devices = DeviceInformation::FindAllAsyncDeviceClass(DeviceClass::VideoCapture)
        .map_err(|e| format!("Camera check failed: {e}"))
        .and_then(|op| wait_async(&op, Duration::from_secs(5)))?;
    if devices.Size().unwrap_or(0) == 0 {
        return Err("No camera found on this PC.".into());
    }
    let device_id = devices
        .GetAt(0)
        .and_then(|d| d.Id())
        .map_err(|e| format!("Camera check failed: {e}"))?;

    // AudioAndVideo first (recordings get sound); if the mic
    // permission blocks it, fall back to video-only. Camera
    // privacy denial surfaces here as an init error.
    let mut last_err = String::new();
    for mode in [
        StreamingCaptureMode::AudioAndVideo,
        StreamingCaptureMode::Video,
    ] {
        let capture = MediaCapture::new().map_err(|e| format!("Camera failed: {e}"))?;
        let settings =
            MediaCaptureInitializationSettings::new().map_err(|e| format!("Camera failed: {e}"))?;
        let _ = settings.SetVideoDeviceId(&device_id);
        let _ = settings.SetStreamingCaptureMode(mode);
        let init = capture
            .InitializeWithSettingsAsync(&settings)
            .map_err(|e| format!("{e}"))
            .and_then(|op| wait_action(&op, Duration::from_secs(10)));
        match init {
            Ok(()) => {
                // Color frame source for preview.
                let sources = capture
                    .FrameSources()
                    .map_err(|e| format!("Camera failed: {e}"))?;
                let mut chosen = None;
                let mut fallback = None;
                for pair in sources.into_iter() {
                    let source = pair.Value().map_err(|e| format!("Camera failed: {e}"))?;
                    if fallback.is_none() {
                        fallback = Some(source.clone());
                    }
                    if let Ok(info) = source.Info() {
                        if info.SourceKind().unwrap_or(MediaFrameSourceKind::Custom)
                            == MediaFrameSourceKind::Color
                        {
                            chosen = Some(source);
                            break;
                        }
                    }
                }
                let source = chosen
                    .or(fallback)
                    .ok_or_else(|| "Camera has no preview source.".to_string())?;
                // Ask for BGRA8 explicitly: without a subtype
                // many webcams deliver NV12 or Direct3D-surface
                // frames, which the old RGBA-assuming reader
                // turned into a blank preview (1 Jan 2027).
                // Fall back through common subtypes, then to
                // the native format (grab_frame converts all).
                use windows::Media::MediaProperties::MediaEncodingSubtypes;
                let mut reader = None;
                for subtype in [
                    MediaEncodingSubtypes::Bgra8(),
                    MediaEncodingSubtypes::Nv12(),
                    MediaEncodingSubtypes::Yuy2(),
                ]
                .into_iter()
                .flatten()
                {
                    if let Ok(op) = capture.CreateFrameReaderWithSubtypeAsync(&source, &subtype) {
                        if let Ok(r) = wait_async(&op, Duration::from_secs(5)) {
                            crate::log::info(&format!("camera frame reader subtype {subtype}"));
                            reader = Some(r);
                            break;
                        }
                    }
                }
                let reader = match reader {
                    Some(r) => r,
                    None => capture
                        .CreateFrameReaderAsync(&source)
                        .map_err(|e| format!("Camera preview failed: {e}"))
                        .and_then(|op| wait_async(&op, Duration::from_secs(5)))?,
                };
                let _ = reader.SetAcquisitionMode(MediaFrameReaderAcquisitionMode::Realtime);
                reader
                    .StartAsync()
                    .map_err(|e| format!("Camera preview failed: {e}"))
                    .and_then(|op| wait_async(&op, Duration::from_secs(5)))?;
                return Ok((capture, reader));
            }
            Err(e) => last_err = e,
        }
    }
    Err(format!(
        "Camera blocked or busy. Allow camera access in Windows Settings → Privacy → Camera, then reopen this page. ({last_err})"
    ))
}

#[cfg(windows)]
fn grab_frame(
    reader: &windows::Media::Capture::Frames::MediaFrameReader,
) -> Result<(u32, u32, Vec<u8>), String> {
    use windows::Graphics::Imaging::*;
    let frame = reader
        .TryAcquireLatestFrame()
        .map_err(|e| format!("acquire: {e}"))?;
    let video = frame
        .VideoMediaFrame()
        .map_err(|e| format!("video frame: {e}"))?;
    // Frames can be a SoftwareBitmap or a Direct3D surface
    // (the blank-preview case): copy the surface to a bitmap.
    let bitmap = match video.SoftwareBitmap() {
        Ok(b) => b,
        Err(_) => {
            let surface = video
                .Direct3DSurface()
                .map_err(|e| format!("no bitmap or surface: {e}"))?;
            SoftwareBitmap::CreateCopyFromSurfaceAsync(&surface)
                .map_err(|e| format!("surface copy: {e}"))
                .and_then(|op| wait_async(&op, Duration::from_secs(3)))?
        }
    };
    // Convert to BGRA8 when possible; otherwise convert the
    // native format ourselves (NV12/YUY2/Gray8/RGBA8).
    let bitmap = SoftwareBitmap::Convert(&bitmap, BitmapPixelFormat::Bgra8).unwrap_or(bitmap);
    let format = match bitmap.BitmapPixelFormat() {
        Ok(BitmapPixelFormat::Bgra8) => "BGRA8",
        Ok(BitmapPixelFormat::Rgba8) => "RGBA8",
        Ok(BitmapPixelFormat::Nv12) => "NV12",
        Ok(BitmapPixelFormat::Yuy2) => "YUY2",
        Ok(BitmapPixelFormat::Gray8) => "GRAY8",
        Ok(other) => return Err(format!("unsupported pixel format {}", other.0)),
        Err(e) => return Err(format!("pixel format: {e}")),
    };
    let w = bitmap.PixelWidth().map_err(|e| format!("{e}"))? as u32;
    let h = bitmap.PixelHeight().map_err(|e| format!("{e}"))? as u32;
    let buffer = bitmap
        .LockBuffer(BitmapBufferAccessMode::Read)
        .map_err(|e| format!("lock buffer: {e}"))?;
    let plane0 = buffer
        .GetPlaneDescription(0)
        .map_err(|e| format!("plane: {e}"))?;
    let uv = if format == "NV12" {
        buffer
            .GetPlaneDescription(1)
            .ok()
            .map(|p| (p.StartIndex.max(0) as usize, p.Stride))
    } else {
        None
    };
    let reference = buffer
        .CreateReference()
        .map_err(|e| format!("buffer reference: {e}"))?;
    let access: windows::Win32::System::WinRT::IMemoryBufferByteAccess =
        windows::core::Interface::cast(&reference).map_err(|e| format!("buffer access: {e}"))?;
    let mut ptr: *mut u8 = std::ptr::null_mut();
    let mut len: u32 = 0;
    unsafe {
        access
            .GetBuffer(&mut ptr, &mut len)
            .map_err(|e| format!("get buffer: {e}"))?;
    }
    if ptr.is_null() || len == 0 {
        return Err("empty frame buffer".into());
    }
    let raw = unsafe { std::slice::from_raw_parts(ptr, len as usize) };
    let start = plane0.StartIndex.max(0) as usize;
    let raw = raw.get(start..).unwrap_or(raw);
    let uv = uv.map(|(i, stride)| (i.saturating_sub(start), stride));
    crate::state::frame_to_rgba(format, w, h, raw, plane0.Stride, uv)
        .ok_or_else(|| format!("convert {format} {w}x{h} stride {}", plane0.Stride))
}

#[cfg(windows)]
fn storage_file(folder: &str, name: &str) -> Result<windows::Storage::StorageFile, String> {
    use windows::Storage::*;
    std::fs::create_dir_all(folder).map_err(|e| format!("folder: {e}"))?;
    let storage_folder = windows::Storage::StorageFolder::GetFolderFromPathAsync(
        &windows::core::HSTRING::from(folder),
    )
    .map_err(|e| format!("folder: {e}"))
    .and_then(|op| wait_async(&op, Duration::from_secs(5)))?;
    storage_folder
        .CreateFileAsync(
            &windows::core::HSTRING::from(name),
            CreationCollisionOption::GenerateUniqueName,
        )
        .map_err(|e| format!("file: {e}"))
        .and_then(|op| wait_async(&op, Duration::from_secs(5)))
}

#[cfg(windows)]
fn stamp_name(prefix: &str, ext: &str) -> String {
    format!("{prefix}-{}.{ext}", super::local_stamp())
}

#[cfg(windows)]
fn save_photo(
    capture: &windows::Media::Capture::MediaCapture,
    folder: &str,
    png: bool,
) -> Result<String, String> {
    use windows::Media::MediaProperties::*;
    let name = stamp_name("Brim", if png { "png" } else { "jpg" });
    let file = storage_file(folder, &name)?;
    let props = if png {
        ImageEncodingProperties::CreatePng()
    } else {
        ImageEncodingProperties::CreateJpeg()
    }
    .map_err(|e| format!("{e}"))?;
    capture
        .CapturePhotoToStorageFileAsync(&props, &file)
        .map_err(|e| format!("{e}"))
        .and_then(|op| wait_action(&op, Duration::from_secs(10)))?;
    Ok(file.Name().map(|n| n.to_string()).unwrap_or(name))
}

#[cfg(windows)]
fn start_recording(
    capture: &windows::Media::Capture::MediaCapture,
    folder: &str,
    quality: u32,
) -> Result<String, String> {
    use windows::Media::MediaProperties::*;
    let name = stamp_name("Brim", "mp4");
    let file = storage_file(folder, &name)?;
    // MP4 H.264/AAC at the chosen quality (Settings).
    let quality = match quality {
        1 => VideoEncodingQuality::HD1080p,
        2 => VideoEncodingQuality::HD720p,
        3 => VideoEncodingQuality::Wvga,
        _ => VideoEncodingQuality::Auto,
    };
    let profile = MediaEncodingProfile::CreateMp4(quality).map_err(|e| format!("{e}"))?;
    capture
        .StartRecordToStorageFileAsync(&profile, &file)
        .map_err(|e| format!("{e}"))
        .and_then(|op| wait_action(&op, Duration::from_secs(10)))?;
    Ok(file.Name().map(|n| n.to_string()).unwrap_or(name))
}
