use gpui::{App, AppContext, Context, ImageSource, Window};

use crate::media::{load_or_make_thumb, video::probe_video_duration, Entry, MediaKind};

use super::{assets, Gallery};

mod queue;
pub(super) use queue::ThumbRequests;

impl Gallery {
    pub(super) fn queue_thumbs(
        &mut self,
        indices: impl Iterator<Item = usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Folder tiles want their mosaic thumbnails too.
        let demand: Vec<_> = indices
            .flat_map(|index| match self.entries.get(index) {
                Some(Entry::Media(item)) => vec![item.path.clone()],
                Some(Entry::Folder(folder)) => folder.mosaic.clone(),
                None => Vec::new(),
            })
            .collect();
        if self.thumb_demand != demand {
            self.thumb_demand = demand;
            let obsolete: Vec<_> = self
                .thumbs
                .keys()
                .filter(|path| !self.thumb_demand.contains(path))
                .cloned()
                .collect();
            for path in obsolete {
                if let Some(thumb) = self.thumbs.remove(&path) {
                    assets::release_image_in(&ImageSource::from(thumb), window, cx);
                }
            }
            cx.notify();
        }
        let paths = self
            .thumb_demand
            .iter()
            .filter(|path| !self.thumbs.contains_key(*path) && !self.failed_thumbs.contains(*path))
            .cloned()
            .collect();
        self.thumb_requests.set_demand(self.load_gen, paths);
        self.start_thumb_jobs(cx);
    }

    /// While the video stage hides the grid, loads missing filmstrip thumbs
    /// without evicting the grid's, so returning to the grid does not reload.
    pub(super) fn queue_strip_thumbs(&mut self, strip: &[usize], cx: &mut Context<Self>) {
        let missing: Vec<_> = strip
            .iter()
            .filter_map(|&index| match self.entries.get(index) {
                Some(Entry::Media(item)) => Some(item.path.clone()),
                _ => None,
            })
            .filter(|path| !self.thumbs.contains_key(path) && !self.failed_thumbs.contains(path))
            .collect();
        self.thumb_requests.set_demand(self.load_gen, missing);
        self.start_thumb_jobs(cx);
    }

    fn start_thumb_jobs(&mut self, cx: &mut Context<Self>) {
        while let Some(request) = self.thumb_requests.next_request() {
            let need_duration = !self.video_durations.contains_key(&request.path)
                && self.entries.iter().any(|e| {
                    matches!(e, Entry::Media(m) if m.kind == MediaKind::Video && m.path == request.path)
                });
            cx.spawn(async move |this, cx| {
                let id = request.id;
                let (thumb, duration) = cx
                    .background_spawn(async move {
                        // A queued background task can become obsolete before it starts.
                        if !request.is_wanted() {
                            return (None, None);
                        }
                        let thumb = load_or_make_thumb(&request.path);
                        let duration = if need_duration && request.is_wanted() {
                            probe_video_duration(&request.path)
                        } else {
                            None
                        };
                        (thumb, duration)
                    })
                    .await;
                this.update(cx, |this, cx| {
                    if let Some(path) = this.thumb_requests.complete(id) {
                        if let Some(dur) = duration {
                            this.video_durations.insert(path.clone(), dur);
                        }
                        if let Some(thumb) = thumb {
                            this.thumbs.insert(path, thumb);
                        } else {
                            this.failed_thumbs.insert(path);
                        }
                        cx.notify();
                    }
                    this.start_thumb_jobs(cx);
                })
                .ok();
            })
            .detach();
        }
    }

    pub(super) fn clear_thumbs(&mut self, cx: &mut App) {
        for (_, thumb) in self.thumbs.drain() {
            assets::release_image(ImageSource::from(thumb), cx);
        }
        self.failed_thumbs.clear();
    }
}
