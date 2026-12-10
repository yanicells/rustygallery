//! Native observers that wake the owner when AVFoundation state changes.

use std::{
    ffi::c_void,
    ptr::NonNull,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

use block2::RcBlock;
use objc2::{
    define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, ProtocolObject},
    AnyThread, DefinedClass, Message,
};
use objc2_av_foundation::{AVPlayerItem, AVPlayerItemDidPlayToEndTimeNotification};
use objc2_foundation::{
    NSKeyValueObservingOptions, NSNotification, NSNotificationCenter, NSObject,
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

/// Records AVFoundation's "played to end" notification, which also covers
/// videos whose duration is unknown, and wakes the owner. Removed on drop.
pub(super) struct ItemEnd {
    token: Retained<ProtocolObject<dyn NSObjectProtocol>>,
    reached: Arc<AtomicBool>,
}

impl ItemEnd {
    pub(super) fn new(item: &AVPlayerItem, wake: Wake) -> Self {
        let reached = Arc::new(AtomicBool::new(false));
        let flag = reached.clone();
        let ended = RcBlock::new(move |_: NonNull<NSNotification>| {
            flag.store(true, Ordering::Release);
            wake();
        });
        // SAFETY: The block only touches Send + Sync captures, and the main
        // queue runs it on the thread that adds and removes the observer.
        let token = unsafe {
            NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
                Some(AVPlayerItemDidPlayToEndTimeNotification),
                Some(item),
                Some(&NSOperationQueue::mainQueue()),
                &ended,
            )
        };
        Self { token, reached }
    }

    /// True once per time playback reached the end.
    pub(super) fn take_reached(&self) -> bool {
        self.reached.swap(false, Ordering::AcqRel)
    }
}

impl Drop for ItemEnd {
    fn drop(&mut self) {
        // SAFETY: A token `new` received from this center.
        unsafe { NSNotificationCenter::defaultCenter().removeObserver(self.token.as_ref()) };
    }
}
