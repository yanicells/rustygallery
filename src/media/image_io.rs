//! Downsample stills at decode time and keep the existing JPEG disk cache.

use std::path::Path;

use objc2_core_foundation::{
    CFBoolean, CFDictionary, CFMutableData, CFNumber, CFRetained, CFString, CFType, CFURL,
};
use objc2_core_graphics::CGImage;
use objc2_image_io::{
    kCGImageSourceCreateThumbnailFromImageAlways, kCGImageSourceCreateThumbnailWithTransform,
    kCGImageSourceThumbnailMaxPixelSize, CGImageDestination, CGImageSource,
};

use super::{
    types::{ext_is, VIDEO_EXTS},
    video,
};

pub(super) fn thumbnail(path: &Path, edge: u32) -> Option<Vec<u8>> {
    let image = if ext_is(path, VIDEO_EXTS) {
        video::poster(path, edge)?
    } else {
        scaled_image(path, edge)?
    };
    let data = CFMutableData::new(None, 0)?;
    // SAFETY: The single-image destination owns no other writer. Read the
    // bytes only after finalizing and dropping the destination.
    unsafe {
        let dest =
            CGImageDestination::with_data(&data, &CFString::from_str("public.jpeg"), 1, None)?;
        dest.add_image(&image, None);
        if !dest.finalize() {
            return None;
        }
    }
    Some(data.to_vec())
}

fn scaled_image(path: &Path, edge: u32) -> Option<CFRetained<CGImage>> {
    let url = CFURL::from_file_path(path)?;
    let size = CFNumber::new_i64(i64::from(edge));
    let yes = CFBoolean::new(true);
    // SAFETY: ImageIO receives a file URL and its documented Boolean and
    // number options. The source is local to this worker.
    unsafe {
        let source = CGImageSource::with_url(&url, None)?;
        let options = CFDictionary::<CFString, CFType>::from_slices(
            &[
                kCGImageSourceCreateThumbnailFromImageAlways,
                kCGImageSourceCreateThumbnailWithTransform,
                kCGImageSourceThumbnailMaxPixelSize,
            ],
            &[yes, yes, &size],
        );
        source.thumbnail_at_index(0, Some(options.as_opaque()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_thumbnail_preserves_aspect_and_limits_the_long_edge() {
        let path = std::env::temp_dir().join(format!("gallery-scaled-{}.jpg", std::process::id()));
        image::RgbImage::new(800, 600).save(&path).unwrap();
        let jpeg = thumbnail(&path, 320);
        std::fs::remove_file(path).unwrap();
        let decoded = image::load_from_memory(&jpeg.unwrap()).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (320, 240));
    }
}
