//! Downsample stills at decode time and keep the existing JPEG disk cache.

use std::{borrow::Cow, path::Path};

use objc2::rc::autoreleasepool;
use objc2_core_foundation::{
    CFBoolean, CFDictionary, CFMutableData, CFNumber, CFRetained, CFString, CFType, CFURL,
};
use objc2_core_graphics::CGImage;
use objc2_image_io::{
    kCGImageSourceCreateThumbnailFromImageAlways, kCGImageSourceCreateThumbnailWithTransform,
    kCGImageSourceShouldCache, kCGImageSourceThumbnailMaxPixelSize, CGImageDestination,
    CGImageSource,
};

use super::{
    types::{ext_is, VIDEO_EXTS},
    video,
};

pub(super) fn thumbnail(path: &Path, edge: u32) -> Option<Vec<u8>> {
    autoreleasepool(|_| {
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
        let bytes = data.to_vec();
        (!bytes.is_empty()).then_some(bytes)
    })
}

fn scaled_image(path: &Path, edge: u32) -> Option<CFRetained<CGImage>> {
    let abs = if path.is_absolute() {
        Cow::Borrowed(path)
    } else {
        Cow::Owned(std::env::current_dir().ok()?.join(path))
    };
    let url = CFURL::from_file_path(&abs)?;
    let size = CFNumber::new_i64(i64::from(edge));
    let yes = CFBoolean::new(true);
    let no = CFBoolean::new(false);
    // SAFETY: ImageIO receives a file URL and its documented Boolean and
    // number options. The source is local to this worker.
    unsafe {
        let source = CGImageSource::with_url(&url, None)?;
        let options = CFDictionary::<CFString, CFType>::from_slices(
            &[
                kCGImageSourceCreateThumbnailFromImageAlways,
                kCGImageSourceCreateThumbnailWithTransform,
                kCGImageSourceShouldCache,
                kCGImageSourceThumbnailMaxPixelSize,
            ],
            &[yes, yes, no, &size],
        );
        source.thumbnail_at_index(0, Some(options.as_opaque()))
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::*;

    fn temp_path(tag: &str, ext: &str) -> std::path::PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "gallery-imageio-{tag}-{}-{id}.{ext}",
            std::process::id()
        ))
    }

    /// Inserts a minimal big-endian EXIF APP1 segment with Orientation = `orientation`
    /// right after the JPEG SOI marker (`0xFF 0xD8`).
    fn with_exif_orientation(jpeg: &[u8], orientation: u16) -> Vec<u8> {
        assert_eq!(&jpeg[..2], &[0xff, 0xd8]);
        let mut exif = Vec::new();
        exif.extend_from_slice(b"Exif\0\0");
        // TIFF header: big-endian ("MM"), magic 42, IFD0 offset 8.
        exif.extend_from_slice(b"MM\0\x2a\0\0\0\x08");
        // IFD0: 1 entry, tag 0x0112 (Orientation), type SHORT (3), count 1, value in upper 16 bits.
        exif.extend_from_slice(&1u16.to_be_bytes());
        exif.extend_from_slice(&0x0112u16.to_be_bytes());
        exif.extend_from_slice(&3u16.to_be_bytes());
        exif.extend_from_slice(&1u32.to_be_bytes());
        exif.extend_from_slice(&orientation.to_be_bytes());
        exif.extend_from_slice(&0u16.to_be_bytes());
        // Next IFD offset = 0.
        exif.extend_from_slice(&0u32.to_be_bytes());

        let mut out = Vec::with_capacity(jpeg.len() + exif.len() + 4);
        out.extend_from_slice(&[0xff, 0xd8, 0xff, 0xe1]);
        out.extend_from_slice(&((exif.len() + 2) as u16).to_be_bytes());
        out.extend_from_slice(&exif);
        out.extend_from_slice(&jpeg[2..]);
        out
    }

    #[test]
    fn native_thumbnail_preserves_aspect_and_limits_the_long_edge() {
        let path = temp_path("aspect", "jpg");
        image::RgbImage::new(800, 600).save(&path).unwrap();
        let jpeg = thumbnail(&path, 320);
        fs::remove_file(path).unwrap();
        let decoded = image::load_from_memory(&jpeg.unwrap()).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (320, 240));
    }

    #[test]
    fn native_thumbnail_applies_exif_orientation() {
        let path = temp_path("exif", "jpg");
        let mut raw = Vec::new();
        image::DynamicImage::ImageRgb8(image::RgbImage::new(800, 400))
            .write_to(
                &mut std::io::Cursor::new(&mut raw),
                image::ImageFormat::Jpeg,
            )
            .unwrap();
        fs::write(&path, with_exif_orientation(&raw, 6)).unwrap();
        let jpeg = thumbnail(&path, 320);
        fs::remove_file(path).unwrap();
        let decoded = image::load_from_memory(&jpeg.unwrap()).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (160, 320));
    }

    #[test]
    fn native_thumbnail_handles_png_alpha_gif_webp_and_large_images() {
        let png = temp_path("alpha", "png");
        let mut rgba = image::RgbaImage::new(640, 320);
        for (x, _, p) in rgba.enumerate_pixels_mut() {
            *p = if x < 320 {
                image::Rgba([40, 180, 90, 0])
            } else {
                image::Rgba([200, 60, 40, 255])
            };
        }
        rgba.save(&png).unwrap();
        let png_thumb = image::load_from_memory(&thumbnail(&png, 320).unwrap()).unwrap();
        fs::remove_file(png).unwrap();
        assert_eq!((png_thumb.width(), png_thumb.height()), (320, 160));

        let gif = temp_path("anim", "gif");
        image::RgbaImage::new(400, 200).save(&gif).unwrap();
        let gif_thumb = image::load_from_memory(&thumbnail(&gif, 320).unwrap()).unwrap();
        fs::remove_file(gif).unwrap();
        assert_eq!((gif_thumb.width(), gif_thumb.height()), (320, 160));

        let webp = temp_path("lossless", "webp");
        image::RgbaImage::new(400, 200).save(&webp).unwrap();
        let webp_thumb = image::load_from_memory(&thumbnail(&webp, 320).unwrap()).unwrap();
        fs::remove_file(webp).unwrap();
        assert_eq!((webp_thumb.width(), webp_thumb.height()), (320, 160));

        let large = temp_path("large", "jpg");
        image::RgbImage::new(2400, 1600).save(&large).unwrap();
        let large_thumb = image::load_from_memory(&thumbnail(&large, 320).unwrap()).unwrap();
        fs::remove_file(large).unwrap();
        assert_eq!((large_thumb.width(), large_thumb.height()), (320, 213));
    }

    #[test]
    fn native_thumbnail_rejects_empty_and_corrupt_files() {
        for (tag, ext, bytes) in [
            ("empty", "jpg", b"".as_slice()),
            ("corrupt-jpg", "jpg", b"not a valid jpeg"),
            ("corrupt-mp4", "mp4", b"not a valid mp4"),
        ] {
            let path = temp_path(tag, ext);
            fs::write(&path, bytes).unwrap();
            assert!(
                thumbnail(&path, 320).is_none(),
                "{tag}.{ext} must fail cleanly"
            );
            fs::remove_file(path).unwrap();
        }
    }
}
