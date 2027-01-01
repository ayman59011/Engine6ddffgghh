use std::path::Path;
use studio_render::media;

/// What a media file holds. Sides are 0 for sound, seconds are 0 for pictures.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Facts {
    pub width: u32,
    pub height: u32,
    pub seconds: f32,
}

pub fn extension(path: &Path) -> String {
    path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}

/// Reads a file's size and length. Slow: it may start ffprobe.
pub fn read(path: &Path) -> Result<Facts, String> {
    let kind = extension(path);
    if media::IMAGES.contains(&kind.as_str()) {
        let (width, height) = image::image_dimensions(path).map_err(|e| e.to_string())?;
        return Ok(Facts { width, height, seconds: 0.0 });
    }
    let info = media::probe(path)?;
    // Songs often carry a cover, which ffprobe lists as a video.
    let sound = media::SOUNDS.contains(&kind.as_str());
    let (width, height) = if sound { (0, 0) } else { (info.width, info.height) };
    Ok(Facts { width, height, seconds: info.duration })
}
