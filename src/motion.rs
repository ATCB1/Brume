//! Animation packs: how everything in Brume moves, as numbers in a small JSON file. `docs/MODS.md` describes it.
//! A pack holds no code, and every number is kept within sane limits, so one from a stranger is safe to try.
use crate::store;
use crate::util::*;
use objc2::rc::Retained;
use objc2_app_kit::*;
use objc2_core_foundation::{CFRetained, CGPoint, CGRect, CGSize};
use objc2_core_graphics::CGPath;
use objc2_foundation::*;
use objc2_quartz_core::*;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// Raised when an older Brume would misread a pack.
const FORMAT: u32 = 1;
const BUILT_IN: [&str; 2] = [include_str!("../assets/mods/fluid.json"), include_str!("../assets/mods/classic.json")];

/// A time and a cubic Bézier curve, written as in CSS. Above 1 it overshoots, which is what makes it springy.
#[derive(Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(default)]
pub struct Curve {
    pub secs: f64,
    pub curve: [f64; 4],
}
impl Default for Curve {
    fn default() -> Self {
        Curve { secs: 0.2, curve: [0.32, 0.72, 0.0, 1.0] }
    }
}
impl Curve {
    /// The same movement in a share of the time.
    pub fn times(self, share: f64) -> Curve {
        Curve { secs: self.secs * share, ..self }
    }
    /// How far along the movement is after `t` seconds.
    pub fn at(&self, t: f64) -> f64 {
        if t <= 0.0 && self.secs > 0.0 { return 0.0 }
        if t >= self.secs { return 1.0 }
        let [x1, y1, x2, y2] = self.curve;
        let b = |a: f64, c: f64, s: f64| 3.0 * (1.0 - s) * (1.0 - s) * s * a + 3.0 * (1.0 - s) * s * s * c + s * s * s;
        let (mut lo, mut hi) = (0.0, 1.0);
        for _ in 0..24 {
            let s = (lo + hi) / 2.0;
            if b(x1, x2, s) < t / self.secs { lo = s } else { hi = s }
        }
        b(y1, y2, lo)
    }
    pub fn timing(&self) -> Retained<CAMediaTimingFunction> {
        let [a, b, c, d] = self.curve.map(|v| v as f32);
        CAMediaTimingFunction::functionWithControlPoints(a, b, c, d)
    }
    fn tidy(&mut self, speed: f64) {
        self.secs = limit(self.secs, 0.0, 2.0, 0.2) / speed;
        for (i, v) in self.curve.iter_mut().enumerate() {
            // Time only runs forwards; the movement itself may go past its end and back.
            *v = if i % 2 == 0 { limit(*v, 0.0, 1.0, 0.5) } else { limit(*v, -1.0, 2.5, 0.5) };
        }
    }
}
fn limit(v: f64, lo: f64, hi: f64, other: f64) -> f64 {
    if v.is_finite() { v.clamp(lo, hi) } else { other }
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Motion {
    /// The sidebar and bar coming and going, and the page making room.
    pub slide: Curve,
    /// Tabs finding their place, folders, workspaces.
    pub tabs: Curve,
    /// Things that open: previews, the address, messages.
    pub pop: Scaled,
    /// Things that only appear or disappear.
    pub fade: Curve,
    pub select: Select,
    /// A button let go.
    pub press: Scaled,
    pub drag: Drag,
}
#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(default)]
pub struct Scaled {
    #[serde(flatten)]
    pub how: Curve,
    pub scale: f64,
}
/// The highlight on its way to another tab. Its front edge and back edge each have a curve, so it stretches.
#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(default)]
pub struct Select {
    pub lead: Curve,
    pub trail: Curve,
    /// Degrees the icon is knocked over when the highlight arrives.
    pub icon_tilt: f64,
}
/// A tab in the hand.
#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(default)]
pub struct Drag {
    /// Degrees, clockwise.
    pub tilt: f64,
    pub scale: f64,
    pub opacity: f64,
    /// Gives it a solid background and a shadow.
    pub lift: bool,
    /// The others move aside before it is let go.
    pub make_room: bool,
}
impl Default for Scaled {
    fn default() -> Self { Scaled { how: Curve::default(), scale: 1.0 } }
}
impl Default for Select {
    fn default() -> Self {
        let none = Curve { secs: 0.0, ..Curve::default() };
        Select { lead: none, trail: none, icon_tilt: 0.0 }
    }
}
impl Default for Drag {
    fn default() -> Self { Drag { tilt: 0.0, scale: 1.0, opacity: 0.8, lift: false, make_room: false } }
}
/// What a pack leaves out is as in Classic.
impl Default for Motion {
    fn default() -> Self {
        let c = |secs| Curve { secs, ..Curve::default() };
        Motion { slide: c(0.35), tabs: c(0.24), pop: Scaled { how: c(0.32), scale: 1.0 }, fade: c(0.2), select: Select::default(), press: Scaled { how: c(0.0), scale: 1.0 }, drag: Drag::default() }
    }
}
impl Motion {
    fn tidy(mut self, speed: f64) -> Motion {
        let speed = limit(speed, 0.25, 4.0, 1.0);
        for c in [&mut self.slide, &mut self.tabs, &mut self.pop.how, &mut self.fade, &mut self.select.lead, &mut self.select.trail, &mut self.press.how] {
            c.tidy(speed);
        }
        self.pop.scale = limit(self.pop.scale, 0.5, 1.2, 1.0);
        self.press.scale = limit(self.press.scale, 0.5, 1.2, 1.0);
        self.select.icon_tilt = limit(self.select.icon_tilt, -90.0, 90.0, 0.0);
        self.drag.tilt = limit(self.drag.tilt, -15.0, 15.0, 0.0);
        self.drag.scale = limit(self.drag.scale, 0.8, 1.2, 1.0);
        self.drag.opacity = limit(self.drag.opacity, 0.3, 1.0, 1.0);
        self
    }
}

/// `mod.json`. Parts this version doesn't know, such as colours one day, are skipped.
#[derive(Deserialize, Clone, Debug)]
pub struct Pack {
    format: u32,
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    motion: Motion,
}
/// A line in the settings.
#[derive(Serialize, Debug)]
pub struct Entry {
    id: String,
    name: String,
    about: String,
    /// Why it can't be used, or empty.
    error: String,
}

pub fn folder() -> PathBuf {
    store::dir().join("mods")
}
fn read(text: &str) -> Result<Pack, String> {
    let p: Pack = serde_json::from_str(text).map_err(|e| e.to_string())?;
    if p.format > FORMAT { return Err("It needs a newer version of Brume.".into()) }
    if p.id.is_empty() || p.id.len() > 64 || !p.id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') {
        return Err("Its id may only have small letters, digits and hyphens.".into());
    }
    Ok(p)
}
/// Brume's own packs, then those in `dir`, each in a folder named after its id.
fn all(dir: &Path) -> Vec<(String, Result<Pack, String>)> {
    let mut v: Vec<_> = BUILT_IN.iter().map(|t| read(t).expect("built-in pack")).map(|p| (p.id.clone(), Ok(p))).collect();
    let mut dirs: Vec<_> = std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|d| d.path().join("mod.json").is_file()).collect();
    dirs.sort_by_key(|d| d.file_name());
    for d in dirs {
        let (name, file) = (d.file_name().to_string_lossy().to_string(), d.path().join("mod.json"));
        let p = if v.iter().any(|x| x.0 == name) {
            Err("Another pack has this id.".into())
        } else if std::fs::metadata(&file).map_or(0, |m| m.len()) > 65_536 {
            Err("The file is too large.".into())
        } else {
            std::fs::read_to_string(&file).map_err(|e| e.to_string()).and_then(|t| read(&t))
        };
        v.push((name.clone(), p.and_then(|p| if p.id == name { Ok(p) } else { Err(format!("Its folder must be named \"{}\".", p.id)) })));
    }
    v
}
pub fn list() -> Vec<Entry> {
    all(&folder()).into_iter().map(|(id, p)| match p {
        Ok(p) => {
            let by: Vec<String> = [(p.author.is_empty(), format!("By {}", p.author)), (p.version.is_empty(), format!("version {}", p.version))].into_iter().filter(|x| !x.0).map(|x| x.1).collect();
            Entry { id, name: p.name.chars().take(60).collect(), about: format!("{} {}", p.description.chars().take(300).collect::<String>(), by.join(", ")).trim().into(), error: String::new() }
        }
        Err(e) => Entry { name: id.clone(), id, about: String::new(), error: e },
    }).collect()
}
fn pick(dir: &Path, id: &str) -> Motion {
    all(dir).into_iter().find(|x| x.0 == id).and_then(|x| x.1.ok()).map(|p| p.motion).unwrap_or_default()
}

thread_local! {
    static NOW: RefCell<Rc<Motion>> = RefCell::new(Rc::new(Motion::default()));
}
/// The pack in use.
pub fn motion() -> Rc<Motion> {
    NOW.with(|m| m.borrow().clone())
}
pub fn apply(id: &str, speed: f64) {
    let m = Rc::new(pick(&folder(), id).tidy(speed));
    NOW.with(|n| n.replace(m));
}

// --- movements a frame animation can't make ---------------------------------

/// Runs `f` for every frame of `secs`, and has `l` go through the numbers it returns, one for each key path.
/// With `hold` it stays at the last ones until something else is played.
fn play<const N: usize>(l: &CALayer, keys: [&str; N], secs: f64, hold: bool, f: impl Fn(f64) -> [Retained<NSObject>; N]) {
    let n = (secs * 120.0).ceil().max(1.0) as usize;
    let mut v: [Vec<Retained<NSObject>>; N] = std::array::from_fn(|_| vec![]);
    for i in 0..=n {
        for (v, x) in v.iter_mut().zip(f(secs * i as f64 / n as f64)) {
            v.push(x)
        }
    }
    for (k, v) in keys.iter().zip(v) {
        let a = CAKeyframeAnimation::animationWithKeyPath(Some(&ns(k)));
        let v = NSArray::from_retained_slice(&v);
        // Numbers, transforms and paths are what these key paths take.
        unsafe { a.setValues(Some(Retained::cast_unchecked::<NSArray>(v).as_ref())) };
        a.setDuration(secs.max(0.001));
        a.setPreferredFrameRateRange(CAFrameRateRange { minimum: 60.0, maximum: 120.0, preferred: 120.0 });
        if hold {
            a.setFillMode(unsafe { kCAFillModeForwards });
            a.setRemovedOnCompletion(false);
        }
        l.addAnimation_forKey(&a, Some(&ns(k)));
    }
}
fn number(v: f64) -> Retained<NSObject> {
    Retained::into_super(Retained::into_super(NSNumber::new_f64(v)))
}

const PLACE: [&str; 2] = ["position.x", "position.y"];
const SIZE: [&str; 2] = ["bounds.size.width", "bounds.size.height"];

/// Moves `v` to `to` from wherever it is on screen, and has it grow or shrink on the way. What is in it is laid
/// out for its new size at once.
pub fn travel(v: &NSView, to: CGRect, how: Curve) {
    let l = layer(v);
    let (from, was) = here(&l);
    at_once(|| v.setFrame(to));
    let (to, size) = (l.position(), l.bounds().size);
    let go = |a, b, t| edge(a, b, how, t, 250.0);
    play(&l, PLACE, how.secs, false, |t| [go(from.x, to.x, t), go(from.y, to.y, t)].map(number));
    if was == size { return SIZE.iter().for_each(|k| l.removeAnimationForKey(&ns(k))) }
    play(&l, SIZE, how.secs, false, |t| [go(was.width, size.width, t), go(was.height, size.height, t)].map(number));
}
/// Has the shadow of a layer go along with `travel`. `path` gives its outline for a size.
pub fn shade(l: &CALayer, from: CGSize, to: CGSize, how: Curve, path: impl Fn(CGSize) -> CFRetained<CGPath>) {
    let go = |a, b, t| edge(a, b, how, t, 250.0);
    play(l, ["shadowPath"], how.secs, false, |t| {
        let p = path(CGSize::new(go(from.width, to.width, t), go(from.height, to.height, t)));
        // Core Graphics paths are valid Objective-C objects.
        [unsafe { Retained::retain(&*p as *const CGPath as *mut NSObject) }.unwrap()]
    });
}
/// Position and size of a layer on screen. While nothing moves it that is what it was told last: Core Animation
/// would still answer for the last frame, and maybe for the view it was in then.
fn here(l: &CALayer) -> (CGPoint, CGSize) {
    let p = |k: &str| unsafe { l.animationForKey(&ns(k)).and_then(|_| l.presentationLayer()) };
    (p(PLACE[0]).map_or(l.position(), |p| p.position()), p(SIZE[0]).map_or(l.bounds().size, |p| p.bounds().size))
}
/// Puts `v` in another view without moving it on screen, also when it is on its way.
pub fn hand_over(v: &NSView, to: &NSView) {
    let (l, mut r) = (layer(v), v.frame());
    let (at, goal) = (here(&l).0, l.position());
    r.origin = CGPoint::new(r.origin.x + at.x - goal.x, r.origin.y + at.y - goal.y);
    let r = to.convertRect_fromView(r, unsafe { v.superview() }.as_deref());
    at_once(|| instantly(|| {
        PLACE.iter().for_each(|k| l.removeAnimationForKey(&ns(k)));
        to.addSubview(v);
        v.setFrame(r);
    }));
}
/// Ends whatever moves or tilts `v`, where it is headed.
pub fn halt(v: &NSView) {
    let l = layer(v);
    PLACE.iter().chain(&SIZE).chain(&["transform"]).for_each(|k| l.removeAnimationForKey(&ns(k)));
}

/// Size and tilt, in degrees clockwise, around the middle of a view.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Pose(pub f64, pub f64);
pub const REST: Pose = Pose(1.0, 0.0);

/// Moves `v` from one pose to another, without changing where it counts as being.
pub fn pose(v: &NSView, from: Pose, to: Pose, how: Curve, hold: bool) {
    let l = layer(v);
    if reduce_motion() || from == to || !hold && how.secs == 0.0 {
        return l.removeAnimationForKey(&ns("transform"));
    }
    swing(&l, middle(v), how.secs, hold, |t| between(from, to, how.at(t)));
}
/// As `pose`, but from however `v` is on screen, and around `pin` instead of its middle.
pub fn lean(v: &NSView, pin: CGPoint, to: Pose, how: Curve, hold: bool) {
    let l = layer(v);
    if reduce_motion() || how.secs == 0.0 && !hold { return l.removeAnimationForKey(&ns("transform")) }
    let from = unsafe { l.presentationLayer() }.map_or(REST, |p| { let m = p.transform(); Pose(m.m11.hypot(m.m12), m.m12.atan2(m.m11).to_degrees()) });
    swing(&l, pin, how.secs, hold, |t| between(from, to, how.at(t)));
}
fn between(a: Pose, b: Pose, e: f64) -> Pose {
    Pose(a.0 + (b.0 - a.0) * e, a.1 + (b.1 - a.1) * e)
}
fn middle(v: &NSView) -> CGPoint {
    let b = v.bounds().size;
    CGPoint::new(b.width / 2.0, b.height / 2.0)
}
/// Knocks `v` over by `tilt` degrees and lets it spring back.
pub fn knock(v: &NSView, tilt: f64, how: Curve) {
    if reduce_motion() || tilt == 0.0 || how.secs == 0.0 { return }
    let hit = how.secs * 0.12;
    swing(&layer(v), middle(v), hit + how.secs, false, |t| Pose(1.0, tilt * if t < hit { t / hit } else { 1.0 - how.at(t - hit) }));
}
fn swing(l: &CALayer, pin: CGPoint, secs: f64, hold: bool, f: impl Fn(f64) -> Pose) {
    // AppKit's layers turn around a corner.
    let (c, b) = (l.anchorPoint(), l.bounds().size);
    let (x, y) = (pin.x - b.width * c.x, pin.y - b.height * c.y);
    play(l, ["transform"], secs, hold, |t| {
        let Pose(s, a) = f(t);
        let m = CATransform3D::new_translation(x, y, 0.0).rotate(a.to_radians(), 0.0, 0.0, 1.0).scale(s, s, 1.0).translate(-x, -y, 0.0);
        [Retained::into_super(unsafe { NSValue::valueWithCATransform3D(m) })]
    });
}
/// Something that opens grows into place.
pub fn pop(v: &NSView) {
    let m = motion();
    pose(v, Pose(m.pop.scale, 0.0), REST, m.pop.how, false);
}

/// Something on its way from `a` to `b`, `t` seconds in. Over more than `far` it overshoots no further than over that.
fn edge(a: f64, b: f64, how: Curve, t: f64, far: f64) -> f64 {
    let e = how.at(t);
    let e = if e > 1.0 { 1.0 + (e - 1.0) * (far / (b - a).abs().max(far)) } else { e };
    a + (b - a) * e
}
/// Where the highlight is after `t` seconds: the edge in front leads and the one behind trails.
fn stretch(from: CGRect, to: CGRect, s: &Select, t: f64) -> CGRect {
    let side = |a: (f64, f64), b: (f64, f64)| {
        let d = (b.0 + b.1) - (a.0 + a.1);
        let (lo, hi) = if d > 0.0 { (s.trail, s.lead) } else if d < 0.0 { (s.lead, s.trail) } else { (s.lead, s.lead) };
        let (lo, hi) = (edge(a.0, b.0, lo, t, 80.0), edge(a.1, b.1, hi, t, 80.0));
        (lo, hi.max(lo))
    };
    let span = |r: CGRect| ((r.origin.x, r.origin.x + r.size.width), (r.origin.y, r.origin.y + r.size.height));
    let ((ax, ay), (bx, by)) = (span(from), span(to));
    let ((x0, x1), (y0, y1)) = (side(ax, bx), side(ay, by));
    rect(x0, y0, x1 - x0, y1 - y0)
}
/// Moves the highlight `l` between two places. Returns how long that takes.
pub fn glide(l: &CALayer, from: CGRect, to: CGRect) -> f64 {
    let s = motion().select;
    let secs = s.lead.secs.max(s.trail.secs);
    let c = l.anchorPoint();
    play(l, ["position.x", "position.y", "bounds.size.width", "bounds.size.height"], secs, false, |t| {
        let r = stretch(from, to, &s, t);
        [r.origin.x + r.size.width * c.x, r.origin.y + r.size.height * c.y, r.size.width, r.size.height].map(number)
    });
    secs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_packs() {
        let none = Path::new("/nonexistent");
        // Classic is what a pack falls back to, so the two must not drift apart.
        assert_eq!(pick(none, "classic"), Motion::default());
        assert_eq!(pick(none, "gone"), Motion::default());
        let f = pick(none, "fluid");
        assert!(f != Motion::default());
        assert_eq!(f.clone().tidy(1.0), f, "within the limits");
        assert_eq!(f.clone().tidy(2.0).slide.secs, f.slide.secs / 2.0);
    }

    /// Against the motion Fluid was modelled on, measured from 60 frames a second: a pill 148 wide that
    /// travels 232. Its edges and width, in the same units.
    #[test]
    fn fluid_moves_like_its_model() {
        let s = pick(Path::new("/nonexistent"), "fluid").select;
        let (from, to) = (rect(522.0, 0.0, 148.0, 148.0), rect(754.0, 0.0, 148.0, 148.0));
        for (t, l, r) in [(0.025, 546.0, 712.0), (0.058, 608.0, 784.0), (0.092, 674.0, 848.0), (0.125, 724.0, 895.0), (0.158, 750.0, 915.0), (0.258, 755.0, 910.0), (0.458, 754.0, 902.0)] {
            let g = stretch(from, to, &s, t);
            assert!((g.origin.x - l).abs() < 8.0, "back at {t}: {} not {l}", g.origin.x);
            assert!((g.origin.x + g.size.width - r).abs() < 12.0, "front at {t}: {} not {r}", g.origin.x + g.size.width);
        }
        let widest = (0..60).map(|i| stretch(from, to, &s, i as f64 / 120.0).size.width).fold(0.0, f64::max);
        assert!((1.12..1.26).contains(&(widest / 148.0)), "{widest}");
        // Backwards is the mirror image, and a long way does not fling it out of the list.
        let back = stretch(to, from, &s, 0.058);
        assert!((back.origin.x + back.size.width - (754.0 + 148.0 - 86.0)).abs() < 8.0, "{back:?}");
        let far = (0..60).map(|i| { let g = stretch(rect(0.0, 0.0, 200.0, 36.0), rect(0.0, 900.0, 200.0, 36.0), &s, i as f64 / 120.0); g.origin.y + g.size.height }).fold(0.0, f64::max);
        assert!(far < 936.0 + 8.0, "{far}");
    }

    #[test]
    fn strange_packs_are_harmless() {
        let m = read(r#"{"format":1,"id":"x","name":"X","colors":{"later":1},"motion":{"slide":{"secs":1e9,"curve":[-5,99,7,-99]},"press":{"scale":-3},"drag":{"tilt":9999,"opacity":0}}}"#).unwrap().motion.tidy(f64::NAN);
        assert_eq!(m.slide, Curve { secs: 2.0, curve: [0.0, 2.5, 1.0, -1.0] });
        assert_eq!((m.press.scale, m.drag.tilt, m.drag.opacity), (0.5, 15.0, 0.3));
        assert_eq!(m.tabs, Motion::default().tabs, "left out, so as in Classic");
        for bad in ["", "[]", r#"{"format":2,"id":"x","name":"X"}"#, r#"{"format":1,"id":"../x","name":"X"}"#, r#"{"format":1,"id":"x","name":"X","motion":{"slide":{"curve":[1]}}}"#] {
            assert!(read(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn finds_packs_in_the_folder() {
        let d = std::env::temp_dir().join(format!("brume-mods-{}", std::process::id()));
        for (n, t) in [("mine", r#"{"format":1,"id":"mine","name":"Mine","motion":{"slide":{"secs":1}}}"#), ("other", r#"{"format":1,"id":"mine","name":"Copy"}"#), ("fluid", r#"{"format":1,"id":"fluid","name":"Fake"}"#), ("broken", "{")] {
            std::fs::create_dir_all(d.join(n)).unwrap();
            std::fs::write(d.join(n).join("mod.json"), t).unwrap();
        }
        let v = all(&d);
        let good: Vec<&str> = v.iter().filter(|x| x.1.is_ok()).map(|x| &*x.0).collect();
        assert_eq!((good, v.len()), (vec!["fluid", "classic", "mine"], 6));
        assert_eq!(pick(&d, "mine").slide.secs, 1.0);
        std::fs::remove_dir_all(d).unwrap();
    }
}
