//! macOS: the web view sits in a view of forge's own over winit's, which takes a click only
//! inside the page's UI rectangles (`hitTest:` answers nothing elsewhere, so AppKit hands the
//! click to winit's view below: the world). Flipped, so its coordinates are the page's.

use std::ptr::NonNull;
use std::sync::Mutex;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{define_class, msg_send, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSAutoresizingMaskOptions, NSResponder, NSView};
use objc2_foundation::{NSObject, NSPoint, NSString, NSUserDefaults};
use wry::raw_window_handle::{
    AppKitWindowHandle, HandleError, HasWindowHandle, RawWindowHandle, WindowHandle,
};

/// The page's UI rectangles (logical px from the top left), read by `hitTest:`.
static HITS: Mutex<Vec<[f64; 4]>> = Mutex::new(Vec::new());

pub fn set_hits(rects: Vec<[f64; 4]>) {
    *HITS.lock().unwrap_or_else(|e| e.into_inner()) = rects;
}

fn is_hit(x: f64, y: f64) -> bool {
    HITS.lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .any(|r| x >= r[0] && y >= r[1] && x < r[0] + r[2] && y < r[1] + r[3])
}

define_class!(
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ForgeWebHost"]
    struct PassView;

    impl PassView {
        /// `point` is in the superview's coordinates.
        #[unsafe(method(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> *mut NSView {
            let sup: Option<Retained<NSView>> = unsafe { msg_send![self, superview] };
            let local = self.convertPoint_fromView(point, sup.as_deref());
            if !is_hit(local.x, local.y) {
                return std::ptr::null_mut();
            }
            let hit: Option<Retained<NSView>> = unsafe { msg_send![super(self), hitTest: point] };
            hit.map_or(std::ptr::null_mut(), Retained::autorelease_return)
        }

        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
    }
);

/// What's typed into forge goes into a database as typed: macOS' autocorrect, smart quotes
/// and dashes, text replacement, capitals and spell check are off for forge (its own
/// preferences only; the page's boxes also say so themselves).
fn plain_typing() {
    let defaults = NSUserDefaults::standardUserDefaults();
    for key in [
        "NSAutomaticSpellingCorrectionEnabled",
        "NSAutomaticQuoteSubstitutionEnabled",
        "NSAutomaticDashSubstitutionEnabled",
        "NSAutomaticTextReplacementEnabled",
        "NSAutomaticCapitalizationEnabled",
        "NSAutomaticPeriodSubstitutionEnabled",
        "NSAutomaticTextCompletionEnabled",
        "WebAutomaticSpellingCorrectionEnabled",
        "WebAutomaticQuoteSubstitutionEnabled",
        "WebAutomaticDashSubstitutionEnabled",
        "WebAutomaticTextReplacementEnabled",
        "WebContinuousSpellCheckingEnabled",
        "WebGrammarCheckingEnabled",
    ] {
        defaults.setBool_forKey(false, &NSString::from_str(key));
    }
}

/// forge's view around the web view, the window's size.
pub struct Host {
    view: Retained<PassView>,
}

impl Host {
    /// Put a new host view over winit's (the window's content view).
    pub fn new(window: &impl HasWindowHandle) -> Result<Self, String> {
        let mtm = MainThreadMarker::new().ok_or("not on the main thread")?;
        plain_typing();
        let RawWindowHandle::AppKit(h) = window.window_handle().map_err(|e| e.to_string())?.as_raw() else {
            return Err("not an AppKit window".into());
        };
        // Safety: winit's view, alive as long as the window (forge's only one, for its whole run).
        let parent: &NSView = unsafe { h.ns_view.cast::<NSView>().as_ref() };
        let this = PassView::alloc(mtm).set_ivars(());
        let view: Retained<PassView> = unsafe { msg_send![super(this), initWithFrame: parent.bounds()] };
        view.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        parent.addSubview(&view);
        Ok(Self { view })
    }
}

impl Host {
    /// Keep the web view exactly over the host. wry places a child web view once and lets it
    /// slide when the host resizes (a flexible margin), which would leave the page a little
    /// off from what forge draws under it (the model preview): checked every frame, moved
    /// only when it's off.
    pub fn fit(&self) {
        let bounds = self.view.bounds();
        let subs = self.view.subviews();
        for i in 0..subs.count() {
            let v = subs.objectAtIndex(i);
            if v.frame() != bounds {
                v.setAutoresizingMask(
                    NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
                );
                v.setFrame(bounds);
            }
        }
    }

    /// Give the keyboard back to the world: winit's view (the host's parent) becomes the one
    /// that gets the keys. While the web view has them, forge sees a key go down (it's passed
    /// up) but never come up.
    pub fn focus_world(&self) {
        let parent: Option<Retained<NSView>> = unsafe { msg_send![&*self.view, superview] };
        if let (Some(window), Some(parent)) = (self.view.window(), parent) {
            window.makeFirstResponder(Some(&parent));
        }
    }
}

impl HasWindowHandle for Host {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let ptr = NonNull::from(&*self.view).cast::<AnyObject>().cast();
        // Safety: the view lives as long as `self`.
        Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::AppKit(AppKitWindowHandle::new(ptr))) })
    }
}
