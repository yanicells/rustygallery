//! Native observers that wake the owner when AVFoundation state changes.

use std::{
    ffi::c_void,
    ptr::NonNull,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};

use block2::RcBlock;
use objc2::{
    define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, ProtocolObject},
    AnyThread, DefinedClass, Message,
};
use objc2_av_foundation::{
    AVPlayerItem, AVPlayerItemDidPlayToEndTimeNotification,
    AVPlayerItemFailedToPlayToEndTimeErrorKey, AVPlayerItemFailedToPlayToEndTimeNotification,
};
use objc2_foundation::{
    NSError, NSKeyValueObservingOptions, NSNotification, NSNotificationCenter, NSObject,
    NSObjectNSKeyValueObserverRegistration, NSObjectProtocol, NSOperationQueue, NSString,
};

use super::super::Wake;

/// Tags this module's registrations, so changes registered by anyone else
/// (including a superclass) are never mistaken for ours.
static CONTEXT: u8 = 0;

fn context() -> *mut c_void {
    (&raw const CONTEXT).cast_mut().cast()
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and Observer has no Drop.
    #[unsafe(super(NSObject))]
    #[name = "RustyGalleryVideoObserver"]
    #[ivars = Wake]
    struct Observer;

    impl Observer {
        // NSObject's implementation only raises for unknown registrations, and
        // every registration carrying CONTEXT is ours, so nothing is forwarded.
        #[unsafe(method(observeValueForKeyPath:ofObject:change:context:))]
        fn observe(
            &self,
            _key: Option<&NSString>,
            _object: Option<&AnyObject>,
            _change: Option<&AnyObject>,
            context: *mut c_void,
        ) {
            if context == self::context() {
                (self.ivars())();
            }
        }
    }
);

impl Observer {
    fn new(wake: Wake) -> Retained<Self> {
        let this = Self::alloc().set_ivars(wake);
        // SAFETY: NSObject's designated initializer on a fresh allocation.
        unsafe { msg_send![super(this), init] }
    }
}

/// Calls `wake` whenever one of the observed key paths changes, until dropped.
///
/// Only for `AVPlayer` and `AVPlayerItem` properties, created and dropped on
/// the main thread. AVFoundation documents that it delivers their changes on
/// the main thread, so a notification can't run while the observer is being
/// removed and released. Other objects (`AVPlayerLayer`, say) make no such
/// promise; poll those on the main thread instead.
pub(super) struct Observation {
    observer: Retained<Observer>,
    targets: Vec<(Retained<NSObject>, &'static str)>,
}

impl Observation {
    pub(super) fn new(wake: Wake, targets: &[(&NSObject, &'static str)]) -> Self {
        let observer = Observer::new(wake);
        let targets: Vec<_> = targets
            .iter()
            .map(|&(object, key)| (object.retain(), key))
            .collect();
        for (object, key) in &targets {
            // SAFETY: The observer and object stay retained until `drop`
            // removes this exact registration; the context is a static.
            // `Initial` wakes once now, so a change that landed before
            // registration is not missed.
            unsafe {
                object.addObserver_forKeyPath_options_context(
                    &observer,
                    &NSString::from_str(key),
                    NSKeyValueObservingOptions::Initial,
                    context(),
                );
            }
        }
        Self { observer, targets }
    }
}

impl Drop for Observation {
    fn drop(&mut self) {
        for (object, key) in &self.targets {
            // SAFETY: Removes a registration `new` added with the same context.
            unsafe {
                object.removeObserver_forKeyPath_context(
                    &self.observer,
                    &NSString::from_str(key),
                    context(),
                );
            }
        }
    }
}

/// Records how playback of an item stopped short of a pause: AVFoundation's
/// "played to end" notification, which also covers videos whose duration is
/// unknown, and "failed to play to end", which a mid-playback decode error
/// posts while the item's status stays ready. Each wakes the owner. Removed
/// on drop.
pub(super) struct ItemEnd {
    tokens: [Retained<ProtocolObject<dyn NSObjectProtocol>>; 2],
    reached: Arc<AtomicBool>,
    failure: Arc<Mutex<Option<String>>>,
}

impl ItemEnd {
    pub(super) fn new(item: &AVPlayerItem, wake: Wake) -> Self {
        let reached = Arc::new(AtomicBool::new(false));
        let failure = Arc::new(Mutex::new(None));
        let (flag, end_wake) = (reached.clone(), wake.clone());
        let ended = RcBlock::new(move |_: NonNull<NSNotification>| {
            flag.store(true, Ordering::Release);
            end_wake();
        });
        let message = failure.clone();
        let failed = RcBlock::new(move |notification: NonNull<NSNotification>| {
            // SAFETY: The center passes a live notification for this call.
            let error = unsafe { notification.as_ref() }
                .userInfo()
                .and_then(|info| {
                    // SAFETY: AVFoundation documents an NSError under this key.
                    info.objectForKey(unsafe { AVPlayerItemFailedToPlayToEndTimeErrorKey })
                })
                .and_then(|error| error.downcast::<NSError>().ok())
                .map(|error| error.localizedDescription().to_string());
            if let Ok(mut message) = message.lock() {
                *message = Some(error.unwrap_or_else(|| "Playback stopped unexpectedly.".into()));
            }
            wake();
        });
        // SAFETY: The blocks only touch Send + Sync captures, and the main
        // queue runs them on the thread that adds and removes the observers.
        let tokens = unsafe {
            let center = NSNotificationCenter::defaultCenter();
            let queue = NSOperationQueue::mainQueue();
            [
                (AVPlayerItemDidPlayToEndTimeNotification, &ended),
                (AVPlayerItemFailedToPlayToEndTimeNotification, &failed),
            ]
            .map(|(name, block)| {
                center.addObserverForName_object_queue_usingBlock(
                    Some(name),
                    Some(item),
                    Some(&queue),
                    block,
                )
            })
        };
        Self {
            tokens,
            reached,
            failure,
        }
    }

    /// True once per time playback reached the end.
    pub(super) fn take_reached(&self) -> bool {
        self.reached.swap(false, Ordering::AcqRel)
    }

    /// The error that stopped playback before the end, if any.
    pub(super) fn take_failure(&self) -> Option<String> {
        self.failure.lock().ok()?.take()
    }
}

impl Drop for ItemEnd {
    fn drop(&mut self) {
        let center = NSNotificationCenter::defaultCenter();
        for token in &self.tokens {
            // SAFETY: A token `new` received from this center.
            unsafe { center.removeObserver(token.as_ref()) };
        }
    }
}
