use std::{
    collections::HashSet,
    fs,
    io::Cursor,
    path::Path,
    sync::{Arc, Mutex},
};

use gpui::{Image, ImageFormat};

use super::preview::{cache_dir, cache_key, preview_jpeg, publish_jpeg};

const THUMB_MAX: u32 = 320;

/// Files that failed to thumbnail this session, by cache key (path, mtime,
/// size), so revisits and folder mosaics never decode or run `sips` on them
/// again. An edited file gets a new key and is tried afresh.
static FAILED: Mutex<Option<HashSet<u64>>> = Mutex::new(None);

fn known_failure(key: u64) -> bool {
    let failed = FAILED.lock().unwrap_or_else(|e| e.into_inner());
    failed.as_ref().is_some_and(|set| set.contains(&key))
}

fn remember_failure(key: u64) {
    let mut failed = FAILED.lock().unwrap_or_else(|e| e.into_inner());
    failed.get_or_insert_with(HashSet::new).insert(key);
}

/// Decode and downscale a still, RAW embed, HEIC, or video poster. An empty
/// file or a known failure returns `None` without trying.
pub fn load_or_make_thumb(path: &Path) -> Option<Arc<Image>> {
    if fs::metadata(path).ok()?.len() == 0 {
        return None;
    }
    let key = cache_key(path)?;
    if known_failure(key) {
        return None;
    }
    let cache_path = cache_dir().join(format!("{key:x}.jpg"));

    if let Ok(bytes) = fs::read(&cache_path) {
        if image::load_from_memory(&bytes).is_ok() {
            return Some(Arc::new(Image::from_bytes(ImageFormat::Jpeg, bytes)));
        }
    }

    #[cfg(target_os = "macos")]
    let native = super::image_io::thumbnail(path, THUMB_MAX);
    #[cfg(not(target_os = "macos"))]
    let native = None;
    let Some(bytes) = native.or_else(|| preview_jpeg(path, THUMB_MAX)) else {
        remember_failure(key);
        return None;
    };
    let _ = publish_jpeg(&cache_path, &bytes);
    Some(Arc::new(Image::from_bytes(ImageFormat::Jpeg, bytes)))
}

pub fn first_frame_image(path: &Path) -> Option<Arc<Image>> {
    let img = image::open(path).ok()?;
    let rgb = img.to_rgb8();
    let mut bytes = Vec::new();
    {
        let mut cursor = Cursor::new(&mut bytes);
        rgb.write_to(&mut cursor, image::ImageFormat::Jpeg).ok()?;
    }
    (!bytes.is_empty()).then(|| Arc::new(Image::from_bytes(ImageFormat::Jpeg, bytes)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_dir(tag: &str) -> std::path::PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "rusty-thumb-{tag}-{}-{}-{id}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn temp_png() -> std::path::PathBuf {
        let dir = unique_temp_dir("png");
        let path = dir.join("alpha.png");
        let mut img = RgbaImage::new(16, 16);
        for pixel in img.pixels_mut() {
            *pixel = Rgba([40, 180, 90, 128]);
        }
        img.save(&path).unwrap();
        path
    }

    #[test]
    fn encodes_png_with_alpha_as_jpeg_thumb() {
        let path = temp_png();
        let cache = cache_dir().join(format!("{:x}.jpg", cache_key(&path).unwrap()));
        fs::write(&cache, b"incomplete cached JPEG").unwrap();
        let thumb = load_or_make_thumb(&path);
        assert!(thumb.is_some(), "alpha PNG should still produce a thumb");
        let decoded = image::open(&cache).expect("corrupt cache must be regenerated");
        assert_eq!((decoded.width(), decoded.height()), (16, 16));
        fs::remove_file(cache).unwrap();
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    /// A file in its own temp folder; `tag` keeps parallel tests apart.
    fn temp_file(tag: &str, bytes: &[u8]) -> std::path::PathBuf {
        let dir = unique_temp_dir(tag);
        let path = dir.join(format!("{tag}.jpg"));
        fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn a_failed_thumb_is_not_retried_until_the_file_changes() {
        let path = temp_file("broken", b"not a jpeg");
        let key = cache_key(&path).unwrap();
        assert!(load_or_make_thumb(&path).is_none());
        assert!(known_failure(key), "the failure is remembered");

        fs::write(&path, b"still not a jpeg, but different").unwrap();
        assert!(
            !known_failure(cache_key(&path).unwrap()),
            "a new size is a new key"
        );
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn an_empty_file_is_skipped_without_decoding() {
        let path = temp_file("empty", b"");
        assert!(load_or_make_thumb(&path).is_none());
        assert!(
            !known_failure(cache_key(&path).unwrap()),
            "never even tried"
        );
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn retains_thumbnail_bytes_when_cache_publication_fails() {
        let path = temp_png();
        let cache = cache_dir().join(format!("{:x}.jpg", cache_key(&path).unwrap()));
        fs::create_dir(&cache).unwrap();
        let thumb = load_or_make_thumb(&path).expect("cache failure must not discard a thumbnail");
        assert!(image::load_from_memory(thumb.bytes()).is_ok());
        assert!(cache.is_dir());
        fs::remove_dir(cache).unwrap();
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }
}
