//! The three view classes the whole interface is made of: `Pan` (container), `Btn` and `Row`.
use crate::motion::{self, Pose, REST, motion, pose};
use crate::store::Glass;
use crate::util::*;
use block2::RcBlock;
use objc2::rc::{Retained, Weak};
use objc2::Message;
use objc2::runtime::{AnyClass, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, DefinedClass, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::*;
use objc2_core_foundation::{CGFloat, CGPoint, CGRect, CGSize};
use objc2_core_graphics::CGColor;
use objc2_foundation::*;
use objc2_quartz_core::{CAAutoresizingMask, CABasicAnimation, CALayer, CATransaction, CAFrameRateRange, CAMediaTiming};
use std::cell::{Cell, OnceCell, RefCell};

type Hook = OnceCell<Box<dyn Fn()>>;

fn track(v: &NSView) {
    for a in v.trackingAreas().iter() {
        v.removeTrackingArea(&a);
    }
    let o = NSTrackingAreaOptions::MouseEnteredAndExited | NSTrackingAreaOptions::ActiveInKeyWindow | NSTrackingAreaOptions::InVisibleRect;
    let t = unsafe { NSTrackingArea::initWithRect_options_owner_userInfo(<NSTrackingArea as objc2::AnyThread>::alloc(), v.bounds(), o, Some(v), None) };
    v.addTrackingArea(&t);
}

// --- Pan -------------------------------------------------------------------

#[derive(Default)]
pub struct PanIvars {
    pub on_layout: Hook,
    pub on_theme: Hook,
    pub on_click: Hook,
    pub on_drag: OnceCell<Box<dyn Fn(CGFloat, CGFloat)>>,
    pub on_menu: OnceCell<Box<dyn Fn() -> Retained<NSMenu>>>,
    pub fixed: Cell<bool>,
    /// Where the pointer was at the last drag event, in the window.
    at: Cell<CGPoint>,
}
define_class!(
    /// Top-left origin container with hooks.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "BrumePan"]
    #[ivars = PanIvars]
    pub struct Pan;
    unsafe impl NSObjectProtocol for Pan {}
    impl Pan {
        #[unsafe(method(isFlipped))]
        fn flipped(&self) -> bool { true }
        #[unsafe(method(mouseDownCanMoveWindow))]
        fn moves(&self) -> bool { !self.ivars().fixed.get() && self.ivars().on_drag.get().is_none() && self.ivars().on_click.get().is_none() }
        #[unsafe(method(setFrameSize:))]
        fn set_size(&self, s: CGSize) {
            let old = self.frame().size;
            let _: () = unsafe { msg_send![super(self), setFrameSize: s] };
            if old != s && let Some(f) = self.ivars().on_layout.get() { f() }
        }
        #[unsafe(method(viewDidChangeEffectiveAppearance))]
        fn theme(&self) { if let Some(f) = self.ivars().on_theme.get() { f() } }
        /// On a screen with larger or smaller pixels.
        #[unsafe(method(viewDidChangeBackingProperties))]
        fn screen(&self) {
            let _: () = unsafe { msg_send![super(self), viewDidChangeBackingProperties] };
            if let Some(f) = self.ivars().on_theme.get() { f() }
        }
        #[unsafe(method(mouseDown:))]
        fn down(&self, e: &NSEvent) {
            self.ivars().at.set(e.locationInWindow());
            if let Some(f) = self.ivars().on_click.get() { f() }
            else if self.ivars().on_drag.get().is_none() {
                let _: () = unsafe { msg_send![super(self), mouseDown: e] };
            }
        }
        #[unsafe(method(mouseDragged:))]
        fn dragged(&self, e: &NSEvent) {
            // Not deltaX and deltaY: those can report movement the pointer never made.
            let p = e.locationInWindow();
            let old = self.ivars().at.replace(p);
            if let Some(f) = self.ivars().on_drag.get() { f(p.x - old.x, old.y - p.y) }
        }
        #[unsafe(method_id(menuForEvent:))]
        fn menu(&self, _e: &NSEvent) -> Option<Retained<NSMenu>> { self.ivars().on_menu.get().map(|f| f()) }
        #[unsafe(method(resetCursorRects))]
        fn cursors(&self) {
            if self.ivars().on_drag.get().is_some() {
                let c = if self.frame().size.width < self.frame().size.height { NSCursor::columnResizeCursor() } else { NSCursor::rowResizeCursor() };
                self.addCursorRect_cursor(self.bounds(), &c);
            }
        }
    }
);
impl Pan {
    pub fn new(r: CGRect) -> Retained<Self> {
        let this = Self::alloc(mtm()).set_ivars(PanIvars::default());
        let v: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: r] };
        v.setWantsLayer(true);
        v
    }
}

// --- Btn -------------------------------------------------------------------

pub struct BtnIvars {
    icon: Retained<NSImageView>,
    sym: RefCell<(String, CGFloat)>,
    badge: Retained<NSTextField>,
    text: Retained<NSTextField>,
    act: RefCell<Option<std::rc::Rc<dyn Fn()>>>,
    menu: OnceCell<Box<dyn Fn() -> Retained<NSMenu>>>,
    off: Cell<bool>,
    on: Cell<bool>,
    hover: Cell<bool>,
    over: OnceCell<Box<dyn Fn()>>,
}
define_class!(
    /// Icon button with a soft hover background.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "BrumeButton"]
    #[ivars = BtnIvars]
    pub struct Btn;
    unsafe impl NSObjectProtocol for Btn {}
    impl Btn {
        #[unsafe(method(isFlipped))]
        fn flipped(&self) -> bool { true }
        #[unsafe(method(mouseDownCanMoveWindow))]
        fn moves(&self) -> bool { false }
        #[unsafe(method(acceptsFirstMouse:))]
        fn first(&self, _e: Option<&NSEvent>) -> bool { true }
        #[unsafe(method_id(hitTest:))]
        fn hit(&self, p: CGPoint) -> Option<Retained<NSView>> {
            let inside: Option<Retained<NSView>> = unsafe { msg_send![super(self), hitTest: p] };
            inside.map(|_| self.retain().into_super())
        }
        #[unsafe(method(updateTrackingAreas))]
        fn areas(&self) { track(self) }
        #[unsafe(method(mouseEntered:))]
        fn enter(&self, _e: &NSEvent) { self.ivars().hover.set(true); fade(self); self.paint(false); if let Some(f) = self.ivars().over.get() { f() } }
        #[unsafe(method(mouseExited:))]
        fn exit(&self, _e: &NSEvent) { self.ivars().hover.set(false); fade(self); self.paint(false) }
        #[unsafe(method(mouseDown:))]
        fn down(&self, _e: &NSEvent) { self.paint(true); self.squeeze(true) }
        #[unsafe(method(mouseUp:))]
        fn up(&self, e: &NSEvent) {
            self.paint(false);
            self.squeeze(false);
            let p = self.convertPoint_fromView(e.locationInWindow(), None);
            let b = self.bounds().size;
            if p.x >= 0.0 && p.y >= 0.0 && p.x <= b.width && p.y <= b.height { self.press(); }
        }
        #[unsafe(method_id(menuForEvent:))]
        fn menu(&self, _e: &NSEvent) -> Option<Retained<NSMenu>> { self.ivars().menu.get().map(|f| f()) }
        #[unsafe(method(setFrameSize:))]
        fn size(&self, s: CGSize) {
            let _: () = unsafe { msg_send![super(self), setFrameSize: s] };
            self.arrange();
        }
        #[unsafe(method(accessibilityPerformPress))]
        fn ax_press(&self) -> bool { self.press() }
    }
);
impl Btn {
    pub fn new(symbol_name: &str, size: CGFloat, tip: &str, act: impl Fn() + 'static) -> Retained<Self> {
        let icon = NSImageView::new(mtm());
        icon.setImage(symbol(symbol_name, size).as_deref());
        icon.setContentTintColor(Some(&NSColor::labelColor()));
        let iv = BtnIvars { icon, sym: RefCell::new((symbol_name.into(), size)), badge: label(8.5, true), text: label(12.0, false), act: RefCell::new(Some(std::rc::Rc::new(act))), menu: OnceCell::new(), off: Cell::new(false), on: Cell::new(false), hover: Cell::new(false), over: OnceCell::new() };
        let this = Self::alloc(mtm()).set_ivars(iv);
        let v: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: rect(0.0, 0.0, 28.0, 28.0)] };
        layer(&v).setCornerRadius(7.0);
        v.addSubview(&v.ivars().icon);
        v.addSubview(&v.ivars().text);
        let g = &v.ivars().badge;
        g.setTextColor(Some(&white(1.0, 1.0)));
        g.setAlignment(NSTextAlignment::Center);
        layer(g).setCornerRadius(6.0);
        fill(g, Some(&white(0.25, 0.95)));
        g.setHidden(true);
        v.addSubview(g);
        v.setAccessibilityElement(true);
        v.setAccessibilityRole(Some(unsafe { NSAccessibilityButtonRole }));
        v.set_tip(tip);
        v.arrange();
        v
    }
    pub fn set_tip(&self, t: &str) {
        self.setToolTip(Some(&ns(t)));
        self.setAccessibilityLabel(Some(&ns(t)));
    }
    pub fn set_menu(&self, f: impl Fn() -> Retained<NSMenu> + 'static) {
        let _ = self.ivars().menu.set(Box::new(f));
    }
    /// Runs when the pointer comes in.
    pub fn set_over(&self, f: impl Fn() + 'static) {
        let _ = self.ivars().over.set(Box::new(f));
    }
    pub fn set_image(&self, i: Option<&NSImage>, tint: bool) {
        self.ivars().icon.setImage(i);
        self.ivars().icon.setContentTintColor(tint.then(NSColor::labelColor).as_deref());
        self.arrange();
    }
    /// A short count in the corner, as extensions use.
    pub fn set_badge(&self, t: &str) {
        let g = &self.ivars().badge;
        g.setHidden(t.is_empty());
        g.setStringValue(&ns(t));
        let w = (t.chars().count() as f64 * 6.0 + 7.0).min(28.0);
        g.setFrame(rect(self.bounds().size.width - w, 18.0, w, 12.0));
    }
    pub fn set_symbol(&self, name: &str, size: CGFloat) {
        let mut now = self.ivars().sym.borrow_mut();
        if now.0 != name || now.1 != size {
            *now = (name.into(), size);
            self.ivars().icon.setImage(symbol(name, size).as_deref());
        }
    }
    pub fn set_text(&self, t: &str) {
        self.ivars().text.setStringValue(&ns(t));
        self.arrange();
    }
    pub fn set_enabled(&self, e: bool) {
        if self.ivars().off.replace(!e) == e {
            set_alpha(self, if e { 1.0 } else { 0.35 }, false);
            self.setAccessibilityEnabled(e);
        }
    }
    pub fn set_on(&self, on: bool) {
        if self.ivars().on.replace(on) != on {
            self.paint(false);
        }
    }
    fn press(&self) -> bool {
        // Cloned out first: the action may replace or destroy this button.
        let f = self.ivars().act.borrow().clone();
        match f {
            Some(f) if !self.ivars().off.get() => {
                f();
                true
            }
            _ => false,
        }
    }
    /// Gives a little under the pointer, and springs back.
    fn squeeze(&self, down: bool) {
        let p = motion().press;
        if self.ivars().off.get() || p.scale == 1.0 { return }
        // A wide button would shrink by far more at its ends than an icon does.
        let small = Pose(1.0 - (1.0 - p.scale) * (40.0 / self.bounds().size.width.max(40.0)), 0.0);
        if down { pose(self, REST, small, motion().fade.times(0.4), true) } else { pose(self, small, REST, p.how, false) }
    }
    fn paint(&self, down: bool) {
        let iv = self.ivars();
        let a = if iv.off.get() { 0.0 } else if down { 0.2 } else if iv.hover.get() { 0.12 } else if iv.on.get() { 0.16 } else { 0.0 };
        let base = if is_dark(self) { 1.0 } else { 0.0 };
        fill(self, Some(&white(base, a)));
    }
    fn arrange(&self) {
        let iv = self.ivars();
        let b = self.bounds().size;
        let has_text = !iv.text.stringValue().is_empty();
        if has_text {
            let x = if iv.icon.image().is_some() { 32.0 } else { 10.0 };
            iv.icon.setFrame(rect(8.0, (b.height - 18.0) / 2.0, 18.0, 18.0));
            iv.text.setFrame(rect(x, (b.height - 16.0) / 2.0, b.width - x - 6.0, 16.0));
        } else {
            let s = 18f64.min(b.height);
            iv.icon.setFrame(rect((b.width - s) / 2.0, (b.height - s) / 2.0, s, s));
        }
    }
}

// --- panels ----------------------------------------------------------------

thread_local! {
    static PANELS: RefCell<Vec<Weak<Pan>>> = const { RefCell::new(vec![]) };
}
/// The rounded background of something that floats. The setting says what it is made of.
pub fn panel(radius: CGFloat) -> Retained<Pan> {
    let v = Pan::new(rect(0.0, 0.0, 0.0, 0.0));
    layer(&v).setCornerRadius(radius);
    layer(&v).setMasksToBounds(true);
    let me = Weak::from_retained(&v);
    PANELS.with_borrow_mut(|p| {
        p.retain(|w| w.load().is_some());
        p.push(me.clone());
    });
    let _ = v.ivars().on_theme.set(Box::new(move || if let Some(v) = me.load() { paint_panel(&v) }));
    paint_panel(&v);
    v
}
/// Shows a change of the setting.
pub fn paint_panels() {
    PANELS.with_borrow(|p| p.iter().filter_map(Weak::load).for_each(|v| paint_panel(&v)));
}
fn paint_panel(v: &Pan) {
    let (l, dark, size) = (layer(v), is_dark(v), v.bounds().size);
    let scale = v.window().map_or_else(|| NSScreen::mainScreen(mtm()).map_or(2.0, |s| s.backingScaleFactor()), |w| w.backingScaleFactor());
    let gray = |shade: f64, solid: f64| CGColor::new_srgb(shade, shade, shade, solid);
    let glass = GLASS.get();
    let frost = if let Glass::Frosted(f) = glass { backdrop(f.blur).map(|b| (f, b)) } else { None };
    let solid = RefCell::new(None);
    v.effectiveAppearance().performAsCurrentDrawingAppearance(&RcBlock::new(|| { solid.replace(Some(NSColor::windowBackgroundColor().CGColor())); }));
    let solid = solid.take().filter(|_| frost.is_none() && glass != Glass::MacOs);
    v.subviews().iter().for_each(|x| x.removeFromSuperview());
    instantly(|| {
        unsafe { l.setSublayers(None) };
        l.setBackgroundColor(solid.as_deref());
        l.setBorderWidth(if frost.is_some() { 1.0 / scale } else { 0.0 });
        l.setBorderColor(Some(&*if dark { gray(1.0, 0.18) } else { gray(0.0, 0.1) }));
        let Some((f, back)) = frost else { return };
        let (veil, noise) = (CALayer::new(), CALayer::new());
        let (shade, much) = f.veil(dark);
        veil.setBackgroundColor(Some(&gray(shade, much)));
        noise.setBackgroundColor(Some(&grain(scale)));
        noise.setContentsScale(scale);
        noise.setOpacity(f.grain(dark) as f32);
        for x in [back, veil, noise] {
            // Sized along at once, where Core Animation would take its time.
            let still = NSDictionary::from_slices(&[&*ns("bounds"), &*ns("position")], &[ProtocolObject::from_ref(&*NSNull::null()), ProtocolObject::from_ref(&*NSNull::null())]);
            x.setActions(Some(&still));
            x.setAutoresizingMask(CAAutoresizingMask::LayerWidthSizable | CAAutoresizingMask::LayerHeightSizable);
            x.setFrame(CGRect::new(CGPoint::ZERO, size));
            l.addSublayer(&x);
        }
    });
    if glass == Glass::MacOs {
        let m = NSVisualEffectView::new(mtm());
        // Of Apple's materials, text is easiest to read on this one over a page of the other shade.
        m.setMaterial(NSVisualEffectMaterial::Sidebar);
        m.setBlendingMode(NSVisualEffectBlendingMode::WithinWindow);
        m.setState(NSVisualEffectState::Active);
        m.setFrame(v.bounds());
        m.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable);
        v.addSubview(&m);
    }
}
/// Shows what is behind it blurred, as WebKit does for pages. Apple's material can't be used for this: macOS decides
/// how it looks, and whether it is see-through at all. None where a macOS lacks these classes.
fn backdrop(blur: f64) -> Option<Retained<CALayer>> {
    let (back, filter) = (AnyClass::get(c"CABackdropLayer")?, AnyClass::get(c"CAFilter")?);
    filter.class_method(sel!(filterWithType:))?;
    let make = |kind: &str, key: &str, v: f64| -> Option<Retained<NSObject>> {
        let f: Option<Retained<NSObject>> = unsafe { msg_send![filter, filterWithType: &*ns(kind)] };
        let _: () = unsafe { msg_send![f.as_deref()?, setValue: &*NSNumber::new_f64(v), forKey: &*ns(key)] };
        f
    };
    let b = make("gaussianBlur", "inputRadius", blur)?;
    let _: () = unsafe { msg_send![&b, setValue: &*NSNumber::new_bool(true), forKey: &*ns("inputNormalizeEdges")] };
    let l: Retained<CALayer> = unsafe { msg_send![back, new] };
    let all: Retained<NSArray> = unsafe { Retained::cast_unchecked(NSArray::from_retained_slice(&[b, make("colorSaturate", "inputAmount", 1.8)?])) };
    unsafe { l.setFilters(Some(&all)) };
    Some(l)
}
/// Noise as fine as the screen can show, lighter and darker by the same amount, to be tiled.
fn grain(scale: f64) -> Retained<CGColor> {
    const N: usize = 256;
    thread_local! { static MADE: RefCell<Option<(f64, Retained<NSColor>)>> = const { RefCell::new(None) }; }
    let made = MADE.with_borrow(|m| m.as_ref().filter(|m| m.0 == scale).map(|m| m.1.clone()));
    made.unwrap_or_else(|| {
        let r = unsafe { NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(NSBitmapImageRep::alloc(), std::ptr::null_mut(), N as isize, N as isize, 8, 4, true, false, NSDeviceRGBColorSpace, N as isize * 4, 32) }.expect("a small picture");
        let px = unsafe { std::slice::from_raw_parts_mut(r.bitmapData(), N * N * 4) };
        let mut x = 0x9E37_79B9_7F4A_7C15u64;
        for p in px.chunks_exact_mut(4) {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            let n = (x >> 40 & 255) as i32 - 128;
            let much = (n.abs() * 2).min(255) as u8;
            p[..3].fill(if n > 0 { much } else { 0 });
            p[3] = much;
        }
        let i = NSImage::initWithSize(NSImage::alloc(), CGSize::new(N as f64 / scale, N as f64 / scale));
        i.addRepresentation(&r);
        let c = NSColor::colorWithPatternImage(&i);
        MADE.set(Some((scale, c.clone())));
        c
    }).CGColor()
}

// --- Row -------------------------------------------------------------------

/// Everything a row shows. Equal data means nothing is redrawn.
#[derive(Clone, PartialEq, Default)]
pub struct RowData {
    pub text: String,
    pub icon: Option<Retained<NSImage>>,
    pub symbol: &'static str,
    pub selected: bool,
    pub visible: bool,
    pub asleep: bool,
    pub loading: bool,
    /// The speaker on the right, if any.
    pub sound: &'static str,
    pub tile: bool,
    /// Only the icon shows, for tabs in a narrow sidebar and pinned ones on top.
    pub mini: bool,
    pub header: bool,
    pub closable: bool,
    /// Close button in place of the icon instead of on the right.
    pub left: bool,
    pub indent: CGFloat,
    pub color: usize,
    /// Said by VoiceOver after the name.
    pub note: &'static str,
}

/// How wide the volume in a tab is.
const LEVEL: CGFloat = 76.0;

pub struct SlideIvars {
    at: Cell<f64>,
    act: Box<dyn Fn(f64)>,
    /// The groove, the part of it that is on, and the knob.
    parts: [Retained<CALayer>; 3],
}
define_class!(
    /// A slider from 0 to 1. The one of macOS is a SwiftUI view inside, which is a lot for a tab.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "BrumeSlide"]
    #[ivars = SlideIvars]
    pub struct Slide;
    unsafe impl NSObjectProtocol for Slide {}
    impl Slide {
        #[unsafe(method(mouseDownCanMoveWindow))]
        fn moves(&self) -> bool { false }
        #[unsafe(method(acceptsFirstMouse:))]
        fn first(&self, _e: Option<&NSEvent>) -> bool { true }
        #[unsafe(method(mouseDown:))]
        fn down(&self, e: &NSEvent) { self.follow(e) }
        #[unsafe(method(mouseDragged:))]
        fn dragged(&self, e: &NSEvent) { self.follow(e) }
        #[unsafe(method(mouseUp:))]
        fn up(&self, _e: &NSEvent) {}
        #[unsafe(method(setFrameSize:))]
        fn size(&self, s: CGSize) {
            let _: () = unsafe { msg_send![super(self), setFrameSize: s] };
            self.arrange();
        }
        #[unsafe(method_id(accessibilityValue))]
        fn ax_value(&self) -> Option<Retained<objc2::runtime::AnyObject>> { Some(NSNumber::new_f64(self.ivars().at.get()).into()) }
        #[unsafe(method(accessibilityPerformIncrement))]
        fn ax_more(&self) -> bool { self.go(self.ivars().at.get() + 0.1); true }
        #[unsafe(method(accessibilityPerformDecrement))]
        fn ax_less(&self) -> bool { self.go(self.ivars().at.get() - 0.1); true }
    }
);
impl Slide {
    /// Says where it is while it moves.
    pub fn new(tip: &str, now: f64, r: CGRect, act: impl Fn(f64) + 'static) -> Retained<Self> {
        let parts = [CALayer::new(), CALayer::new(), CALayer::new()];
        let this = Self::alloc(mtm()).set_ivars(SlideIvars { at: Cell::new(now), act: Box::new(act), parts });
        let v: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: r] };
        for (p, r) in v.ivars().parts.iter().zip([1.5, 1.5, 5.0]) {
            p.setCornerRadius(r);
            layer(&v).addSublayer(p);
        }
        v.ivars().parts[2].setBackgroundColor(Some(&white(1.0, 1.0).CGColor()));
        v.ivars().parts[2].setShadowOpacity(0.35);
        v.ivars().parts[2].setShadowRadius(1.0);
        v.ivars().parts[2].setShadowOffset(CGSize::new(0.0, -0.5));
        v.setAccessibilityElement(true);
        v.setAccessibilityRole(Some(unsafe { NSAccessibilitySliderRole }));
        v.setAccessibilityLabel(Some(&ns(tip)));
        v.arrange();
        v
    }
    /// Moves the knob without telling.
    pub fn show(&self, at: f64) {
        if self.ivars().at.replace(at) != at { self.arrange() }
    }
    fn go(&self, at: f64) {
        self.show(at.clamp(0.0, 1.0));
        (self.ivars().act)(self.ivars().at.get());
    }
    fn follow(&self, e: &NSEvent) {
        let x = self.convertPoint_fromView(e.locationInWindow(), None).x;
        self.go((x - 5.0) / (self.bounds().size.width - 10.0).max(1.0));
    }
    fn arrange(&self) {
        let (b, [all, on, knob]) = (self.bounds().size, &self.ivars().parts);
        let (x, y, base) = ((b.width - 10.0) * self.ivars().at.get(), (b.height / 2.0).round(), if is_dark(self) { 1.0 } else { 0.0 });
        instantly(|| {
            all.setFrame(rect(0.0, y - 1.5, b.width, 3.0));
            on.setFrame(rect(0.0, y - 1.5, x + 5.0, 3.0));
            knob.setFrame(rect(x, y - 5.0, 10.0, 10.0));
            all.setBackgroundColor(Some(&white(base, 0.2).CGColor()));
            on.setBackgroundColor(Some(&white(base, 0.65).CGColor()));
        });
    }
}

pub trait RowEvents {
    fn click(&self);
    fn close(&self);
    fn mute(&self) {}
    /// How loud it is, from 0 to 1.
    fn loud(&self) -> f64 {
        1.0
    }
    fn set_loud(&self, _v: f64) {}
    fn double(&self) {}
    fn menu(&self) -> Option<Retained<NSMenu>>;
    /// A drag begins, from where the button went down. True if something else than the row is in the hand.
    fn grab(&self, _p: CGPoint) -> bool {
        false
    }
    /// Mouse moved with the button held; the point is in window coordinates.
    fn drag(&self, _p: CGPoint) {}
    fn dropped(&self, _p: CGPoint) {}
    fn draggable(&self) -> bool {
        false
    }
    /// What a dragged row floats over. Inside its list it would be cut off at the edges.
    fn board(&self) -> Option<Retained<Pan>> {
        None
    }
    /// The file this row stands for. Dragging the row drags the file instead of the row.
    fn file(&self) -> Option<std::path::PathBuf> {
        None
    }
    fn close_tip(&self) -> &'static str {
        "Close tab"
    }
}

pub struct RowIvars {
    icon: Retained<NSImageView>,
    text: Retained<NSTextField>,
    close: OnceCell<Retained<Btn>>,
    sound: OnceCell<Retained<Btn>>,
    /// Its volume, only there while the pointer is.
    level: RefCell<Option<Retained<Slide>>>,
    data: RefCell<RowData>,
    ev: std::rc::Rc<dyn RowEvents>,
    hover: Cell<bool>,
    /// The highlight while it is on its way here, and a count so that only the last one ends it.
    glide: RefCell<Option<Retained<CALayer>>>,
    glides: Cell<u64>,
    /// In the hand, off the list.
    lifted: Cell<bool>,
}
define_class!(
    /// A tab, folder or essential tile in the sidebar.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "BrumeRow"]
    #[ivars = RowIvars]
    pub struct Row;
    unsafe impl NSObjectProtocol for Row {}
    unsafe impl NSDraggingSource for Row {
        #[unsafe(method(draggingSession:sourceOperationMaskForDraggingContext:))]
        fn mask(&self, _s: &NSDraggingSession, _c: NSDraggingContext) -> NSDragOperation { NSDragOperation::Copy }
    }
    impl Row {
        #[unsafe(method(isFlipped))]
        fn flipped(&self) -> bool { true }
        #[unsafe(method(mouseDownCanMoveWindow))]
        fn moves(&self) -> bool { false }
        #[unsafe(method(acceptsFirstMouse:))]
        fn first(&self, _e: Option<&NSEvent>) -> bool { true }
        #[unsafe(method_id(hitTest:))]
        fn hit(&self, p: CGPoint) -> Option<Retained<NSView>> {
            let v: Option<Retained<NSView>> = unsafe { msg_send![super(self), hitTest: p] };
            v.map(|v| if v.isKindOfClass(<Btn as objc2::ClassType>::class()) || v.isKindOfClass(<Slide as objc2::ClassType>::class()) { v } else { self.retain().into_super() })
        }
        #[unsafe(method(updateTrackingAreas))]
        fn areas(&self) { track(self) }
        #[unsafe(method(mouseEntered:))]
        fn enter(&self, _e: &NSEvent) { self.ivars().hover.set(true); fade(self); self.paint() }
        #[unsafe(method(mouseExited:))]
        fn exit(&self, _e: &NSEvent) { self.ivars().hover.set(false); fade(self); self.hide_level(); self.paint() }
        #[unsafe(method(mouseDown:))]
        fn down(&self, e: &NSEvent) { self.track_mouse(e) }
        #[unsafe(method(otherMouseUp:))]
        fn middle(&self, _e: &NSEvent) { if self.ivars().data.borrow().closable { self.ivars().ev.clone().close() } }
        #[unsafe(method_id(menuForEvent:))]
        fn menu(&self, _e: &NSEvent) -> Option<Retained<NSMenu>> { self.ivars().ev.clone().menu() }
        #[unsafe(method(setFrameSize:))]
        fn size(&self, s: CGSize) {
            let _: () = unsafe { msg_send![super(self), setFrameSize: s] };
            self.arrange();
        }
        #[unsafe(method(accessibilityPerformPress))]
        fn ax_press(&self) -> bool { self.ivars().ev.clone().click(); true }
        #[unsafe(method(accessibilityPerformShowMenu))]
        fn ax_menu(&self) -> bool {
            let (v, m): (&NSView, _) = (self, self.ivars().ev.clone().menu());
            m.is_some_and(|m| m.popUpMenuPositioningItem_atLocation_inView(None, CGPoint::new(20.0, 20.0), Some(v)))
        }
    }
);
impl Row {
    pub fn new(ev: std::rc::Rc<dyn RowEvents>) -> Retained<Self> {
        let icon = NSImageView::new(mtm());
        icon.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
        layer(&icon).setCornerRadius(3.0);
        let iv = RowIvars { icon, text: label(13.0, false), close: OnceCell::new(), sound: OnceCell::new(), level: RefCell::new(None), data: RefCell::new(RowData { text: "\0".into(), ..Default::default() }), ev: ev.clone(), hover: Cell::new(false), glide: RefCell::default(), glides: Cell::new(0), lifted: Cell::new(false) };
        let this = Self::alloc(mtm()).set_ivars(iv);
        let v: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: rect(0.0, 0.0, 0.0, 0.0)] };
        layer(&v).setCornerRadius(9.0);
        // The highlight starts out at another row, and a tab in the hand has a shadow.
        v.setClipsToBounds(false);
        v.addSubview(&v.ivars().icon);
        v.addSubview(&v.ivars().text);
        let e = ev.clone();
        let close = Btn::new("xmark", 9.0, ev.close_tip(), move || e.close());
        let sound = Btn::new("speaker.wave.2.fill", 10.0, "Mute tab", move || ev.mute());
        let me = Weak::from_retained(&v);
        // Only for a pointer that stays, not for one on its way to the close button.
        sound.set_over(move || {
            let me = me.clone();
            later(0.15, move || if let Some(r) = me.load() { r.show_level() })
        });
        for b in [&close, &sound] {
            b.setHidden(true);
            v.addSubview(b);
        }
        let _ = v.ivars().close.set(close);
        let _ = v.ivars().sound.set(sound);
        v.setAccessibilityElement(true);
        v.setAccessibilityRole(Some(unsafe { NSAccessibilityButtonRole }));
        v
    }

    pub fn text(&self) -> String {
        self.ivars().data.borrow().text.clone()
    }
    pub fn update(&self, d: RowData) {
        let iv = self.ivars();
        if *iv.data.borrow() == d {
            return;
        }
        let was = iv.data.replace(d.clone());
        if was.text != d.text {
            iv.text.setStringValue(&ns(&d.text));
            self.setToolTip(Some(&ns(&d.text)));
        }
        let muted = d.sound == "speaker.slash.fill";
        if was.sound != d.sound && let Some(b) = iv.sound.get().filter(|_| !d.sound.is_empty()) {
            b.set_symbol(d.sound, 10.0);
            b.set_tip(if muted { "Unmute tab" } else { "Mute tab" });
        }
        if let Some(s) = &*iv.level.borrow() { s.show(iv.ev.loud()) }
        let state = [(d.selected, ", selected"), (d.asleep, ", asleep"), (muted, ", muted")].iter().filter(|x| x.0).map(|x| x.1).collect::<String>();
        self.setAccessibilityLabel(Some(&ns(&format!("{}{}{state}", d.text, d.note))));
        match &d.icon {
            Some(i) => {
                iv.icon.setImage(Some(i));
                iv.icon.setContentTintColor(None);
            }
            None => {
                iv.icon.setImage(symbol(if d.symbol.is_empty() { "globe" } else { d.symbol }, 13.0).as_deref());
                iv.icon.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
            }
        }
        iv.text.setFont(Some(&font(if d.header { 12.0 } else { 13.0 }, d.header)));
        let c = if d.header { NSColor::secondaryLabelColor() } else { NSColor::labelColor() };
        iv.text.setTextColor(Some(&c));
        iv.icon.setAlphaValue(if d.asleep { 0.45 } else { 1.0 });
        iv.text.setAlphaValue(if d.asleep { 0.82 } else { 1.0 });
        if was.loading != d.loading {
            let l = layer(&iv.icon);
            if d.loading && !reduce_motion() {
                let a = CABasicAnimation::animationWithKeyPath(Some(&ns("opacity")));
                unsafe {
                    a.setFromValue(Some(&NSNumber::new_f64(1.0)));
                    a.setToValue(Some(&NSNumber::new_f64(0.25)));
                }
                a.setDuration(0.55);
                a.setAutoreverses(true);
                // The screen cannot rest while this runs, so it is slow and gives up on pages that never finish.
                a.setPreferredFrameRateRange(CAFrameRateRange { minimum: 15.0, maximum: 30.0, preferred: 30.0 });
                a.setRepeatCount(55.0);
                l.addAnimation_forKey(&a, Some(&ns("load")));
            } else {
                l.removeAnimationForKey(&ns("load"));
            }
        }
        self.arrange();
        if !d.selected { self.land() }
        self.paint();
    }

    /// Where the highlight is right now, if this is the selected one: in which view, and there.
    pub fn lit(&self) -> Option<(Retained<NSView>, CGRect)> {
        if !self.ivars().data.borrow().selected || self.isHiddenOrHasHiddenAncestor() { return None }
        let (o, mut r) = (self.frame().origin, self.bounds());
        if let Some(p) = self.ivars().glide.borrow().as_ref().and_then(|g| unsafe { g.presentationLayer() }) { r = p.frame() }
        r.origin.x += o.x;
        r.origin.y += o.y;
        Some((unsafe { self.superview() }?, r))
    }
    /// Has the highlight come over from `was`, which `lit` gave, instead of appearing here.
    pub fn glide(&self, was: Option<(Retained<NSView>, CGRect)>) {
        let (Some((v, mut from)), iv, m) = (was, self.ivars(), motion()) else { return };
        let (f, to) = (self.frame(), self.bounds());
        let near = unsafe { self.superview() }.is_some_and(|p| std::ptr::eq(&*p, &*v));
        if !near || f == from || !iv.data.borrow().selected || to.size.width == 0.0 || m.select.lead.secs == 0.0 || reduce_motion() { return }
        from.origin.x -= f.origin.x;
        from.origin.y -= f.origin.y;
        self.land();
        let g = CALayer::new();
        let l = layer(self);
        instantly(|| {
            g.setFrame(to);
            g.setCornerRadius(l.cornerRadius());
            l.insertSublayer_atIndex(&g, 0);
            // Under the titles it passes on the way.
            l.setZPosition(-1.0);
        });
        let secs = motion::glide(&g, from, to);
        iv.glide.replace(Some(g));
        self.paint();
        motion::knock(&iv.icon, m.select.icon_tilt, m.select.lead);
        let (n, me) = (iv.glides.get() + 1, self.retain());
        iv.glides.set(n);
        later(secs, move || if me.ivars().glides.get() == n { me.land(); me.paint() });
    }
    /// Ends the highlight's way here.
    fn land(&self) {
        let Some(g) = self.ivars().glide.take() else { return };
        instantly(|| {
            g.removeFromSuperlayer();
            let l = layer(self);
            if l.zPosition() < 0.0 { l.setZPosition(0.0) }
        });
    }

    pub fn paint(&self) {
        let iv = self.ivars();
        let d = iv.data.borrow();
        let dark = is_dark(self);
        let hover = iv.hover.get();
        let c = if d.selected {
            Some(if dark { white(1.0, 0.2) } else { white(1.0, 0.85) })
        } else if d.visible {
            Some(if dark { white(1.0, 0.12) } else { white(1.0, 0.5) })
        } else if hover && !(d.header && !d.closable) {
            Some(white(if dark { 1.0 } else { 0.0 }, 0.07))
        } else if d.tile {
            Some(white(if dark { 1.0 } else { 0.0 }, 0.05))
        } else {
            None
        };
        let l = layer(self);
        // On its way, the highlight is a layer of its own.
        let on_way = iv.glide.borrow().clone();
        let lit = d.selected && on_way.is_none();
        let up = iv.lifted.get();
        fill(self, if up { Some(white(if dark { 0.24 } else { 1.0 }, 1.0)) } else if on_way.is_some() { None } else { c.clone() }.as_deref());
        l.setShadowOpacity(if up { 0.35 } else if lit && !dark { 0.12 } else { 0.0 });
        l.setShadowRadius(if up { 10.0 } else { 2.0 });
        l.setShadowOffset(CGSize::new(0.0, if up { 5.0 } else { 1.0 }));
        for (l, on) in [(Some(l), lit), (on_way.clone(), true)] {
            let Some(l) = l.filter(|_| d.tile) else { continue };
            l.setBorderWidth(if on { 2.0 } else { 0.0 });
            l.setBorderColor(Some(&rgba(accent(d.color).0, 0.9).CGColor()));
        }
        if let Some(g) = on_way { instantly(|| g.setBackgroundColor(c.as_deref().map(|c| c.CGColor()).as_deref())) }
        let show = d.closable && !d.tile && !d.mini && hover;
        if iv.close.get().unwrap().isHidden() == show {
            iv.close.get().unwrap().setHidden(!show);
            drop(d);
            self.arrange();
        }
    }

    fn arrange(&self) {
        let iv = self.ivars();
        let (Some(close), Some(sound)) = (iv.close.get(), iv.sound.get()) else { return };
        let d = iv.data.borrow();
        let b = self.bounds().size;
        if d.selected || iv.lifted.get() {
            shadow_path(self, b, layer(self).cornerRadius(), false);
        }
        iv.text.setHidden(d.tile || d.mini);
        if d.tile || d.mini {
            let s = if d.tile { 20.0 } else { 16.0 };
            iv.icon.setHidden(false);
            iv.icon.setFrame(rect((b.width - s) / 2.0, (b.height - s) / 2.0, s, s));
            // Small, in the corner, so the icon stays clickable.
            sound.setHidden(d.sound.is_empty());
            sound.setFrame(rect(b.width - 15.0, 0.0, 15.0, 15.0));
            return;
        }
        let x = 10.0 + d.indent;
        iv.icon.setFrame(rect(x, (b.height - 16.0) / 2.0, 16.0, 16.0));
        let mut right = b.width - 6.0;
        iv.icon.setHidden(d.left && !close.isHidden());
        if !close.isHidden() && d.left {
            close.setFrame(rect(x - 3.0, (b.height - 22.0) / 2.0, 22.0, 22.0));
        } else if !close.isHidden() {
            close.setFrame(rect(right - 22.0, (b.height - 22.0) / 2.0, 22.0, 22.0));
            right -= 24.0;
        }
        sound.setHidden(d.sound.is_empty());
        if !d.sound.is_empty() {
            sound.setFrame(rect(right - 22.0, (b.height - 22.0) / 2.0, 22.0, 22.0));
            right -= 24.0;
        }
        if let Some(s) = &*iv.level.borrow() {
            s.setHidden(d.sound.is_empty());
            if !d.sound.is_empty() {
                s.setFrame(rect(right - LEVEL, (b.height - 18.0) / 2.0, LEVEL, 18.0));
                right -= LEVEL + 4.0;
            }
        }
        iv.text.setFrame(rect(x + 23.0, (b.height - 17.0) / 2.0, right - x - 25.0, 17.0));
    }

    /// Puts the volume beside the speaker while the pointer is on it. In a narrow tab it is only in the menu.
    fn show_level(&self) {
        let iv = self.ivars();
        let fits = { let d = iv.data.borrow(); !(d.sound.is_empty() || d.tile || d.mini) && self.bounds().size.width >= LEVEL + 90.0 };
        if !fits || iv.level.borrow().is_some() || !iv.sound.get().is_some_and(|b| b.ivars().hover.get()) { return }
        let ev = iv.ev.clone();
        let s = Slide::new("Volume of this tab", iv.ev.loud(), rect(0.0, 0.0, LEVEL, 18.0), move |v| ev.set_loud(v));
        fade(self);
        self.addSubview(&s);
        iv.level.replace(Some(s));
        self.arrange();
    }
    fn hide_level(&self) {
        let Some(s) = self.ivars().level.take() else { return };
        s.removeFromSuperview();
        self.arrange();
    }

    fn lift(&self, up: bool) {
        if self.ivars().lifted.replace(up) != up {
            self.arrange();
            self.paint();
        }
    }
    fn track_mouse(&self, e: &NSEvent) {
        let ev = self.ivars().ev.clone();
        if e.clickCount() == 2 {
            return ev.double();
        }
        let (start, Some(w)) = (e.locationInWindow(), self.window()) else { return };
        let me = self.retain();
        let mut origin = me.frame().origin;
        let mut list: Option<Retained<NSView>> = None;
        let (mut moved, mut still) = (false, false);
        loop {
            let Some(n) = w.nextEventMatchingMask(NSEventMask::LeftMouseDragged | NSEventMask::LeftMouseUp) else { break };
            let p = n.locationInWindow();
            if n.r#type() == NSEventType::LeftMouseUp {
                if moved {
                    if !still {
                        let d = motion().drag;
                        layer(&me).setZPosition(0.0);
                        me.setAlphaValue(1.0);
                        pose(&me, Pose(d.scale, d.tilt), REST, motion().tabs, false);
                        me.lift(false);
                        // Without a view, the tab was closed meanwhile.
                        if let Some(l) = list.as_ref().filter(|_| unsafe { me.superview() }.is_some()) { motion::hand_over(&me, l) }
                    }
                    ev.dropped(p);
                    // This loop is not the app's own: left to it, the tab now and then hung for a second.
                    CATransaction::flush();
                } else {
                    ev.click();
                }
                break;
            }
            let far = (p.x - start.x).abs() > 5.0 || (p.y - start.y).abs() > 5.0;
            if far && let Some(f) = ev.file() {
                let u = NSURL::fileURLWithPath(&ns(&f.to_string_lossy()));
                let i = NSDraggingItem::initWithPasteboardWriter(<NSDraggingItem as objc2::AnyThread>::alloc(), ProtocolObject::from_ref(&*u));
                let at = me.convertPoint_fromView(p, None);
                let img = me.ivars().icon.image();
                unsafe { i.setDraggingFrame_contents(rect(at.x - 16.0, at.y - 16.0, 32.0, 32.0), img.as_deref().map(|i| i as &objc2::runtime::AnyObject)) };
                me.beginDraggingSessionWithItems_event_source(&NSArray::from_retained_slice(&[i]), e, ProtocolObject::from_ref(&*me));
                return ev.drag(p);
            }
            if !moved && ev.draggable() && far {
                moved = true;
                still = ev.grab(start);
                if still {
                    ev.drag(p);
                    continue;
                }
                if let Some(b) = ev.board() {
                    list = unsafe { me.superview() };
                    motion::hand_over(&me, &b);
                    origin = me.frame().origin;
                }
                layer(&me).setZPosition(100.0);
                let d = motion().drag;
                me.setAlphaValue(d.opacity);
                me.land();
                me.lift(d.lift);
                pose(&me, REST, Pose(d.scale, d.tilt), motion().tabs.times(0.5), true);
            }
            if moved {
                // Window coordinates grow upwards, the sidebar's downwards.
                if !still { me.setFrameOrigin(CGPoint::new(origin.x + (p.x - start.x), origin.y - (p.y - start.y))) }
                ev.drag(p);
            }
        }
    }
}

