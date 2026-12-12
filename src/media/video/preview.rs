//! Hover-preview thumbnails for one video. A background thread fills a strip
//! of evenly spaced keyframe thumbs (~10 ms each), so hovering anywhere on the
//! scrubber shows the nearest one at once. Dropping the strip stops the thread.

use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};

use gpui::RenderImage;
use objc2::rc::{autoreleasepool, Retained};
use objc2_av_foundation::{AVAssetImageGenerator, AVURLAsset};
use objc2_core_foundation::{CFRetained, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    kCGColorSpaceSRGB, CGBitmapContextCreate, CGColorSpace, CGContext, CGImage, CGImageAlphaInfo,
    CGImageByteOrderInfo,
};
use objc2_core_media::{kCMTimePositiveInfinity, CMTime};

use super::{macos::file_url, Wake};

/// Longest thumb edge in pixels; 100 thumbs at 240 px stay near 13 MB.
const MAX_EDGE: f64 = 240.0;

pub(crate) type HoverThumb = Arc<RenderImage>;

pub(crate) struct PreviewStrip {
    buckets: Arc<Mutex<Vec<Option<HoverThumb>>>>,
    cancelled: Arc<AtomicBool>,
    duration: f64,
}

impl PreviewStrip {
    /// Starts filling `count` thumbs across `duration` seconds. `wake` runs on
    /// the worker thread whenever new thumbs are ready.
    pub(crate) fn open(path: &Path, duration: f64, count: usize, wake: Wake) -> Self {
        let buckets = Arc::new(Mutex::new(vec![None; count]));
        let cancelled = Arc::new(AtomicBool::new(false));
        let worker = Worker {
            path: path.to_path_buf(),
            duration,
            buckets: buckets.clone(),
            cancelled: cancelled.clone(),
            wake,
        };
        let _ = std::thread::Builder::new()
            .name("video-previews".into())
            .spawn(move || worker.run());
        Self {
            buckets,
            cancelled,
            duration,
        }
    }

    /// The cached thumb nearest to `seconds`. Never blocks on decoding.
    pub(crate) fn nearest(&self, seconds: f64) -> Option<HoverThumb> {
        let buckets = self.buckets.lock().ok()?;
        let index = bucket_index(seconds, buckets.len(), self.duration)?;
        nearest_filled(&buckets, index).cloned()
    }
}

impl Drop for PreviewStrip {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

struct Worker {
    path: PathBuf,
    duration: f64,
    buckets: Arc<Mutex<Vec<Option<HoverThumb>>>>,
    cancelled: Arc<AtomicBool>,
    wake: Wake,
}

impl Worker {
    fn run(self) {
        let Some(generator) = Generator::open(&self.path, MAX_EDGE) else {
            return;
        };
        let count = self.buckets.lock().map_or(0, |b| b.len());
        for next in 0..count {
            if self.cancelled.load(Ordering::Relaxed) {
                return;
            }
            let thumb = generator.thumb(bucket_time(next, count, self.duration));
            if self.cancelled.load(Ordering::Relaxed) {
                return;
            }
            if let Ok(mut buckets) = self.buckets.lock() {
                buckets[next] = thumb;
            }
            if next == 0 || (next + 1) % 8 == 0 || next + 1 == count {
                (self.wake)();
            }
        }
    }
}

/// An `AVAssetImageGenerator` used only on the worker thread.
struct Generator(Retained<AVAssetImageGenerator>);

impl Generator {
    fn open(path: &Path, edge: f64) -> Option<Self> {
        let url = file_url(path).ok()?;
        // SAFETY: Objects are created and used on this one thread only.
        unsafe {
            let asset = AVURLAsset::URLAssetWithURL_options(&url, None);
            let generator = AVAssetImageGenerator::assetImageGeneratorWithAsset(&asset);
            generator.setAppliesPreferredTrackTransform(true);
            generator.setMaximumSize(CGSize::new(edge, edge));
            generator.setRequestedTimeToleranceBefore(kCMTimePositiveInfinity);
            generator.setRequestedTimeToleranceAfter(kCMTimePositiveInfinity);
            Some(Self(generator))
        }
    }

    /// Keyframe-tolerance decode (~5x faster than exact).
    fn frame(&self, seconds: f64) -> Option<Retained<CGImage>> {
        // SAFETY: Worker-thread generator call with a finite time. Waiting
        // synchronously here keeps the decode inside the worker limit.
        #[allow(deprecated)]
        unsafe {
            self.0
                .copyCGImageAtTime_actualTime_error(
                    CMTime::with_seconds(seconds, 600),
                    std::ptr::null_mut(),
                )
                .ok()
        }
    }

    fn thumb(&self, seconds: f64) -> Option<HoverThumb> {
        autoreleasepool(|_| render_image(&*self.frame(seconds)?))
    }
}

/// Use the same orientation and keyframe tolerance as hover previews.
pub(in crate::media) fn poster(path: &Path, edge: u32) -> Option<CFRetained<CGImage>> {
    autoreleasepool(|_| {
        Generator::open(path, f64::from(edge))?
            .frame(0.)
            .map(Into::into)
    })
}

/// Draws `image` into a BGRA buffer, the pixel order GPUI's `RenderImage` uses.
fn render_image(image: &CGImage) -> Option<HoverThumb> {
    let (width, height) = (CGImage::width(Some(image)), CGImage::height(Some(image)));
    if width == 0 || height == 0 {
        return None;
    }
    let mut pixels = vec![0u8; width * height * 4];
    // SAFETY: The buffer holds height rows of width * 4 bytes and outlives the
    // context, which is dropped before the buffer is moved.
    unsafe {
        let space = CGColorSpace::with_name(Some(kCGColorSpaceSRGB))?;
        let context = CGBitmapContextCreate(
            pixels.as_mut_ptr().cast(),
            width,
            height,
            8,
            width * 4,
            Some(&space),
            CGImageAlphaInfo::PremultipliedFirst.0 | CGImageByteOrderInfo::Order32Little.0,
        )?;
        let rect = CGRect::new(CGPoint::ZERO, CGSize::new(width as f64, height as f64));
        CGContext::draw_image(Some(&context), rect, Some(image));
    }
    let buffer = image::RgbaImage::from_raw(width as u32, height as u32, pixels)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
}

/// Middle of bucket `index`, so thumbs sample the whole timeline evenly.
fn bucket_time(index: usize, count: usize, duration: f64) -> f64 {
    (index as f64 + 0.5) * duration / count as f64
}

fn bucket_index(seconds: f64, count: usize, duration: f64) -> Option<usize> {
    (count > 0 && duration > 0.0 && seconds.is_finite())
        .then(|| ((seconds / duration * count as f64) as usize).min(count - 1))
}

/// The filled slot closest to `index`, preferring the earlier one on ties.
fn nearest_filled<T>(slots: &[Option<T>], index: usize) -> Option<&T> {
    (0..slots.len()).find_map(|distance| {
        let before = index
            .checked_sub(distance)
            .and_then(|i| slots.get(i)?.as_ref());
        before.or_else(|| slots.get(index + distance)?.as_ref())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buckets_cover_the_timeline_and_lookups_find_the_closest_thumb() {
        assert_eq!(bucket_time(0, 4, 8.0), 1.0);
        assert_eq!(bucket_time(3, 4, 8.0), 7.0);
        assert_eq!(bucket_index(0.0, 4, 8.0), Some(0));
        assert_eq!(bucket_index(7.9, 4, 8.0), Some(3));
        assert_eq!(bucket_index(99.0, 4, 8.0), Some(3));
        assert_eq!(bucket_index(1.0, 0, 8.0), None);
        assert_eq!(bucket_index(f64::NAN, 4, 8.0), None);

        let slots = [None, Some('b'), None, None, Some('e')];
        assert_eq!(nearest_filled(&slots, 0), Some(&'b'));
        assert_eq!(nearest_filled(&slots, 3), Some(&'e'));
        assert_eq!(nearest_filled(&slots, 2), Some(&'b'));
        assert_eq!(nearest_filled::<char>(&[None, None], 1), None);
    }
}
