//! The floating address bar and the find bar.
use crate::app::app;
use crate::model::Id;
use crate::sidebar::with;
use crate::store::Entry;
use crate::motion::{motion, pop};
use crate::util::*;
use crate::views::{Btn, Pan, Row, RowData, RowEvents};
use crate::web::Kind;
use crate::win::Win;
use crate::address::{self, SiteSearch};
use block2::RcBlock;
use objc2::DefinedClass;
use objc2::rc::Retained;
use objc2_app_kit::*;
use objc2_core_foundation::CGSize;
use objc2_foundation::NSRange;
use objc2_web_kit::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const WIDTH: f64 = 640.0;
const MAX: usize = 8;

#[derive(Clone)]
enum Hit {
    Go(String, String),
    /// A site whose key was typed: choosing it searches there.
    Site(SiteSearch),
    /// An open tab: window, tab, title, address.
    Tab(u64, Id, String, String),
    Search(String),
    Page(Entry),
}

pub struct UrlBar {
    win: u64,
    pub shade: Retained<Pan>,
    card: Retained<Pan>,
    blur: Retained<NSVisualEffectView>,
    field: Retained<NSTextField>,
    lens: Retained<NSImageView>,
    /// The site searched, named in front of the words.
    chip: Retained<Pan>,
    chip_text: Retained<NSTextField>,
    site: RefCell<Option<SiteSearch>>,
    /// The user left a site search, so its key is an ordinary word until the field is empty.
    plain: Cell<bool>,
    list: Retained<Pan>,
    rows: RefCell<Vec<Retained<Row>>>,
    hits: RefCell<Vec<Hit>>,
    sel: Cell<usize>,
    /// Whether Return loads in the current tab instead of a new one.
    current: Cell<bool>,
    /// Number of the latest search, so late answers to older ones are dropped.
    asked: Cell<u64>,
    _del: Retained<FieldDelegate>,
}

type OpenTab = (u64, Id, String, String);

/// Tabs one could switch to, last used first. Private and normal windows never see each other's.
fn open_tabs(w: &Rc<Win>) -> Vec<OpenTab> {
    let mut v = vec![];
    for x in app().wins().into_iter().filter(|x| x.id == w.id || !x.private && !w.private) {
        let s = x.s.borrow();
        let here = s.active().filter(|_| x.id == w.id);
        v.extend(s.tabs.iter().filter(|t| Some(t.id) != here).map(|t| (x.id != w.id, std::cmp::Reverse(t.used), (x.id, t.id, t.label().to_string(), t.url.clone()))));
    }
    v.sort_by_key(|t| (t.0, t.1));
    v.into_iter().map(|t| t.2).collect()
}

struct Pick(u64, usize);
impl RowEvents for Pick {
    fn click(&self) {
        with(self.0, |w| {
            w.bar.sel.set(self.1);
            w.bar.go(w)
        })
    }
    fn close(&self) {}
    fn audio(&self) {}
    fn menu(&self) -> Option<Retained<NSMenu>> {
        None
    }
}

impl UrlBar {
    pub fn new(win: u64) -> UrlBar {
        let shade = Pan::new(rect(0.0, 0.0, 0.0, 0.0));
        shade.setHidden(true);
        let _ = shade.ivars().on_click.set(Box::new(move || with(win, |w| w.bar.close(w))));
        let card = Pan::new(rect(0.0, 0.0, WIDTH, 60.0));
        card.ivars().fixed.set(true);
        // Swallow clicks so they do not reach the backdrop and close the bar.
        let _ = card.ivars().on_click.set(Box::new(|| {}));
        let l = layer(&card);
        l.setShadowOpacity(0.35);
        l.setShadowRadius(24.0);
        l.setShadowOffset(CGSize::new(0.0, 8.0));
        let blur = panel(16.0);
        card.addSubview(&blur);
        let lens = NSImageView::new(mtm());
        lens.setImage(symbol("magnifyingglass", 16.0).as_deref());
        lens.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
        card.addSubview(&lens);
        let field = NSTextField::textFieldWithString(&ns(""), mtm());
        field.setBordered(false);
        field.setDrawsBackground(false);
        field.setFocusRingType(NSFocusRingType::None);
        field.setFont(Some(&NSFont::systemFontOfSize(18.0)));
        field.setPlaceholderString(Some(&ns("Search or enter address")));
        field.setUsesSingleLineMode(true);
        field.setAccessibilityLabel(Some(&ns("Address and search field")));
        card.addSubview(&field);
        let chip = Pan::new(rect(0.0, 0.0, 0.0, 26.0));
        layer(&chip).setCornerRadius(8.0);
        chip.setHidden(true);
        let chip_text = label(13.0, true);
        chip.addSubview(&chip_text);
        card.addSubview(&chip);
        let list = Pan::new(rect(0.0, 0.0, 0.0, 0.0));
        card.addSubview(&list);
        shade.addSubview(&card);
        let del = FieldDelegate::attach(
            &field,
            move |t| {
                let t = t.to_string();
                with(win, |w| w.bar.search(w, &t))
            },
            move |c| {
                let mut used = true;
                with(win, |w| match c {
                    // Nothing left to delete but the site itself.
                    "deleteBackward:" | "deleteWordBackward:" | "deleteToBeginningOfLine:" => used = w.bar.leave_site(w),
                    "insertTab:" if w.bar.enter_chosen(w) => {}
                    "moveDown:" | "insertTab:" => w.bar.step(1),
                    "moveUp:" | "insertBacktab:" => w.bar.step(-1),
                    "insertNewline:" => w.bar.go(w),
                    "cancelOperation:" => w.bar.close(w),
                    _ => used = false,
                });
                used
            },
        );
        UrlBar { win, shade, card, blur, field, lens, chip, chip_text, site: RefCell::default(), plain: Cell::new(false), list, rows: RefCell::default(), hits: RefCell::default(), sel: Cell::new(0), current: Cell::new(false), asked: Cell::new(0), _del: del }
    }

    pub fn is_open(&self) -> bool {
        !self.shade.isHidden()
    }

    pub fn open(&self, w: &Rc<Win>, current: bool) {
        w.close_glance(false);
        let u = w.active().filter(|_| current).and_then(|a| w.tab_url(a));
        self.current.set(u.is_some());
        let u = u.unwrap_or_default();
        self.set_site(None);
        self.plain.set(false);
        self.field.setStringValue(&ns(&u));
        self.search(w, "");
        self.shade.setHidden(false);
        self.shade.setAlphaValue(0.0);
        self.layout();
        w.ns.makeFirstResponder(Some(&self.field));
        unsafe { self.field.selectText(None) };
        let to = self.card.frame();
        self.card.setFrame(rect(to.origin.x, to.origin.y - 14.0, to.size.width, to.size.height));
        let (s, c) = (self.shade.clone(), self.card.clone());
        pop(&c);
        animate(motion().pop.how.times(0.625), move || {
            set_alpha(&s, 1.0, true);
            set_frame(&c, to, true);
        }, || {});
    }

    pub fn close(&self, w: &Rc<Win>) {
        if !self.is_open() {
            return;
        }
        let (s, s2) = (self.shade.clone(), self.shade.clone());
        animate(motion().fade.times(0.6), move || set_alpha(&s, 0.0, true), move || if s2.alphaValue() < 0.05 { s2.setHidden(true) });
        match w.active_live() {
            Some(l) => w.ns.makeFirstResponder(Some(&l.web)),
            None => w.ns.makeFirstResponder(None),
        };
    }

    pub fn repaint(&self) {
        for r in self.rows.borrow().iter() {
            r.paint();
        }
    }

    pub fn layout(&self) {
        let b = self.shade.bounds().size;
        let n = self.hits.borrow().len();
        let w = WIDTH.min(b.width - 40.0);
        let h = 58.0 + if n > 0 { n as f64 * 40.0 + 8.0 } else { 0.0 };
        self.card.setFrame(rect((b.width - w) / 2.0, (b.height * 0.2).max(20.0), w, h));
        self.blur.setFrame(rect(0.0, 0.0, w, h));
        self.lens.setFrame(rect(18.0, 19.0, 20.0, 20.0));
        let mut x = 48.0;
        if !self.chip.isHidden() {
            self.chip_text.sizeToFit();
            let t = self.chip_text.frame().size;
            self.chip.setFrame(rect(x, 16.0, t.width + 18.0, 26.0));
            self.chip_text.setFrame(rect(9.0, (26.0 - t.height) / 2.0, t.width, t.height));
            x += t.width + 26.0;
        }
        self.field.setFrame(rect(x, 17.0, w - 18.0 - x, 25.0));
        self.list.setFrame(rect(8.0, 58.0, w - 16.0, n as f64 * 40.0));
        for (i, r) in self.rows.borrow().iter().enumerate() {
            r.setFrame(rect(0.0, i as f64 * 40.0, w - 16.0, 38.0));
        }
    }

    /// Shows which site is searched, or that none is.
    fn set_site(&self, s: Option<SiteSearch>) {
        let icon = s.as_ref().and_then(|s| app().icon(&s.home()));
        self.lens.setContentTintColor(icon.is_none().then(NSColor::secondaryLabelColor).as_deref());
        self.lens.setImage(icon.or_else(|| symbol("magnifyingglass", 16.0)).as_deref());
        self.chip.setHidden(s.is_none());
        fill(&self.chip, Some(&NSColor::quaternaryLabelColor()));
        self.chip_text.setStringValue(&ns(s.as_ref().map_or("", |s| &s.name)));
        self.field.setPlaceholderString(Some(&ns(&s.as_ref().map_or("Search or enter address".into(), |s| format!("Search {}", s.name)))));
        self.site.replace(s);
    }
    /// Replaces what is typed, with the cursor after it.
    fn retype(&self, w: &Rc<Win>, t: &str) {
        self.field.setStringValue(&ns(t));
        if let Some(e) = self.field.currentEditor() { e.setSelectedRange(NSRange::new(e.string().length(), 0)) }
        self.search(w, t);
    }
    fn enter_site(&self, w: &Rc<Win>, s: SiteSearch, words: &str) {
        announce(&w.ns, &format!("Search {}", s.name));
        self.set_site(Some(s));
        self.retype(w, words);
        pop(&self.chip);
    }
    /// Goes to the site search that is offered, if that is the chosen line.
    fn enter_chosen(&self, w: &Rc<Win>) -> bool {
        let hit = self.hits.borrow().get(self.sel.get()).cloned();
        let Some(Hit::Site(s)) = hit else { return false };
        self.enter_site(w, s, "");
        true
    }
    /// Back to the usual search, when there are no words left. Its key stays, as a word to go on from.
    fn leave_site(&self, w: &Rc<Win>) -> bool {
        if self.field.stringValue().length() > 0 { return false }
        let Some(s) = self.site.borrow().clone() else { return false };
        self.set_site(None);
        self.plain.set(true);
        self.retype(w, &s.key);
        true
    }

    fn search(&self, w: &Rc<Win>, q: &str) {
        if q.is_empty() { self.plain.set(false) }
        let all = app().settings.borrow().site_searches.clone();
        let usual = self.site.borrow().is_none() && !self.plain.get();
        // An input method still at work on the text would be cut short.
        let busy = self.field.currentEditor().and_then(|e| e.downcast::<NSTextView>().ok()).is_some_and(|e| NSTextInputClient::hasMarkedText(&*e));
        if let Some((s, words)) = address::site_words(&all, q).filter(|_| usual && !busy) {
            return self.enter_site(w, s.clone(), words);
        }
        let site = self.site.borrow().clone();
        let here = |u: &str| site.as_ref().is_none_or(|s| s.has(u));
        let q = q.trim();
        let engine = app().settings.borrow().engine;
        let mut hits = vec![];
        let mut open = open_tabs(w);
        open.retain(|t| here(&t.3));
        let tab = |t: &OpenTab| Hit::Tab(t.0, t.1, t.2.clone(), t.3.clone());
        if !q.is_empty() {
            if let Some(s) = &site {
                hits.push(Hit::Go(s.search(q), format!("{q}  \u{2014}  Search {}", s.name)));
            } else {
                let u = address::resolve(q, engine);
                let is_site = u.starts_with(q) || address::host(&u) == q.split(['/', ':']).next().unwrap_or("");
                hits.push(Hit::Go(u.clone(), if is_site { u } else { format!("{q}  \u{2014}  Search with {}", address::ENGINES[engine.min(5)].0) }));
            }
            let mut fits: Vec<_> = open.iter().filter_map(|t| Some((address::fit(q, &t.2, &t.3)?, t))).collect();
            // `open` is by last use, and this sort keeps that order between equals.
            fits.sort_by_key(|f| f.0);
            hits.extend(fits.iter().take(3).map(|f| tab(f.1)));
            // The very page typed is already open: offer that first.
            let u = address::resolve(q, engine);
            if let Some(t) = open.iter().find(|t| site.is_none() && address::same_page(&t.3, &u)) {
                hits.retain(|h| !matches!(h, Hit::Tab(w, id, ..) if (*w, *id) == (t.0, t.1)));
                hits.insert(0, tab(t));
            }
            if let Some(s) = address::site_key(&all, q).filter(|_| usual) {
                hits.insert(0, Hit::Site(s.clone()));
            }
        }
        // Nothing is offered before the first letter.
        // Private windows still suggest known pages; they only never record new ones.
        // From one site, a longer list is needed to find a few.
        let n = if site.is_some() { 60 } else { MAX };
        for e in if q.is_empty() { vec![] } else { app().store.suggest(q, n) }.into_iter().filter(|e| here(&e.url)) {
            match open.iter().find(|t| address::same_page(&t.3, &e.url)) {
                Some(t) if hits.iter().any(|h| matches!(h, Hit::Tab(w, id, ..) if (*w, *id) == (t.0, t.1))) => {}
                Some(t) => hits.push(tab(t)),
                None => hits.push(Hit::Page(e)),
            }
        }
        hits.truncate(MAX);
        self.ask_engine(w, q, engine);
        *self.hits.borrow_mut() = hits;
        self.sel.set(if q.is_empty() { usize::MAX } else { 0 });
        self.draw();
        self.layout();
    }

    /// Adds the search engine's own suggestions under the rest, if that is turned on.
    fn ask_engine(&self, w: &Rc<Win>, q: &str, engine: usize) {
        let n = self.asked.get() + 1;
        self.asked.set(n);
        // Addresses are nobody else's business, and one letter says little.
        let search = address::resolve(q, engine).starts_with(address::ENGINES[engine.min(5)].1) && q.chars().count() > 1;
        if w.private || !search || self.site.borrow().is_some() || !app().settings.borrow().suggest {
            return;
        }
        let Some(u) = address::suggest_url(engine, q).and_then(|u| url(&u)) else { return };
        let (win, q) = (self.win, q.to_string());
        later(0.15, move || with(win, |w| {
            if w.bar.asked.get() != n || !w.bar.is_open() { return }
            let q = q.clone();
            fetch(&u, 100_000, move |b| with(win, |w| {
                let v: serde_json::Value = b.and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
                if w.bar.asked.get() != n || !w.bar.is_open() { return }
                {
                    let mut h = w.bar.hits.borrow_mut();
                    // History comes first, but leaves room for a few ideas.
                    h.truncate(MAX - 3);
                    let room = MAX - h.len();
                    h.extend(v[1].as_array().into_iter().flatten().filter_map(|s| s.as_str()).filter(|s| !s.eq_ignore_ascii_case(&q)).take(room).map(|s| Hit::Search(s.into())));
                }
                w.bar.draw();
                w.bar.layout();
            }));
        }));
    }

    fn draw(&self) {
        let hits = self.hits.borrow().clone();
        while self.rows.borrow().len() < hits.len() {
            let r = Row::new(Rc::new(Pick(self.win, self.rows.borrow().len())));
            self.list.addSubview(&r);
            self.rows.borrow_mut().push(r);
        }
        for (i, r) in self.rows.borrow().iter().enumerate() {
            r.setHidden(i >= hits.len());
            let Some(h) = hits.get(i) else { continue };
            let (text, u, symbol) = match h {
                Hit::Go(u, t) => (t.clone(), u.as_str(), if t == u { "globe" } else { "magnifyingglass" }),
                Hit::Site(s) => (format!("Search {}  \u{2014}  press Space", s.name), s.url.as_str(), "play.rectangle"),
                // The offer comes first, so a long title cannot push it out of sight.
                Hit::Tab(_, _, t, u) => (format!("Switch to tab  \u{2192}  {t}  \u{2014}  {}", address::pretty(u)), u.as_str(), "square.on.square"),
                Hit::Search(t) => (t.clone(), "", "magnifyingglass"),
                Hit::Page(e) => (if e.title.is_empty() { e.url.clone() } else { format!("{}  \u{2014}  {}", e.title, address::pretty(&e.url)) }, e.url.as_str(), if e.bookmarked { "bookmark" } else { "clock" }),
            };
            let icon = if symbol == "magnifyingglass" { None } else { app().icon(u) };
            r.update(RowData { text, icon, symbol, selected: i == self.sel.get(), ..Default::default() });
        }
    }

    fn step(&self, d: isize) {
        let n = self.hits.borrow().len();
        if n == 0 {
            return;
        }
        // Late suggestions must not move the rows under the chosen one.
        self.asked.set(self.asked.get() + 1);
        let s = self.sel.get();
        self.sel.set(if s == usize::MAX { if d > 0 { 0 } else { n - 1 } } else { (s as isize + d).rem_euclid(n as isize) as usize });
        let was = self.rows.borrow().iter().find_map(|r| r.lit());
        self.draw();
        if let (Some(r), Some(w)) = (self.rows.borrow().get(self.sel.get()), self.card.window()) {
            r.glide(was);
            announce(&w, &r.text());
        }
    }

    fn go(&self, w: &Rc<Win>) {
        if self.enter_chosen(w) {
            return;
        }
        let typed = self.field.stringValue().to_string();
        let site = self.site.borrow().clone();
        let hit = self.hits.borrow().get(self.sel.get()).cloned();
        let u = match hit {
            Some(Hit::Tab(win, id, ..)) => {
                self.close(w);
                return with(win, |w| {
                    w.select(id);
                    w.ns.makeKeyAndOrderFront(None);
                });
            }
            Some(Hit::Search(t)) => format!("{}{}", address::ENGINES[app().settings.borrow().engine.min(5)].1, address::encode(&t)),
            Some(Hit::Go(u, _)) => u,
            Some(Hit::Page(e)) => e.url,
            Some(Hit::Site(s)) => s.home(),
            None if site.is_some() => site.map(|s| if typed.trim().is_empty() { s.home() } else { s.search(&typed) }).unwrap_or_default(),
            None if typed.trim().is_empty() => return self.close(w),
            None => address::resolve(&typed, app().settings.borrow().engine),
        };
        self.close(w);
        match w.active().filter(|_| self.current.get()) {
            Some(a) => w.navigate(a, &u),
            None => {
                w.open(&u, None, true);
            }
        }
    }
}

// --- switching with Ctrl-Tab ------------------------------------------------

/// Panel listing the latest tabs while Ctrl is held. The chosen one opens on release, so passing
/// over sleeping tabs does not wake them.
pub struct Switcher {
    win: u64,
    pub pan: Retained<Pan>,
    blur: Retained<NSVisualEffectView>,
    rows: RefCell<Vec<Retained<Row>>>,
    tabs: RefCell<Vec<Id>>,
    at: Cell<usize>,
}

struct Choose(u64, usize);
impl RowEvents for Choose {
    fn click(&self) {
        with(self.0, |w| {
            w.switch.at.set(self.1);
            w.switch.commit(w)
        })
    }
    fn close(&self) {}
    fn audio(&self) {}
    fn menu(&self) -> Option<Retained<NSMenu>> {
        None
    }
}

impl Switcher {
    pub fn new(win: u64) -> Switcher {
        let pan = Pan::new(rect(0.0, 0.0, 0.0, 0.0));
        pan.ivars().fixed.set(true);
        pan.setHidden(true);
        let l = layer(&pan);
        l.setShadowOpacity(0.35);
        l.setShadowRadius(24.0);
        let blur = panel(16.0);
        pan.addSubview(&blur);
        Switcher { win, pan, blur, rows: RefCell::default(), tabs: RefCell::default(), at: Cell::new(0) }
    }

    pub fn step(&self, w: &Rc<Win>, d: isize) {
        if self.pan.isHidden() {
            let mut v = w.s.borrow().recent();
            v.truncate(9);
            if v.len() < 2 {
                return;
            }
            // With no tab open, the first press lands on the latest one.
            self.at.set(if w.active().is_some() { 0 } else { v.len() - 1 });
            self.tabs.replace(v);
        }
        let ids = self.tabs.borrow().clone();
        self.at.set((self.at.get() as isize + d).rem_euclid(ids.len() as isize) as usize);
        while self.rows.borrow().len() < ids.len() {
            let r = Row::new(Rc::new(Choose(self.win, self.rows.borrow().len())));
            self.pan.addSubview(&r);
            self.rows.borrow_mut().push(r);
        }
        let b = w.root.bounds().size;
        let (wd, h) = (420f64.min(b.width - 40.0), ids.len() as f64 * 40.0 + 14.0);
        self.pan.setFrame(rect((b.width - wd) / 2.0, ((b.height - h) / 2.0).max(8.0), wd, h));
        self.blur.setFrame(rect(0.0, 0.0, wd, h));
        let was = self.rows.borrow().iter().find_map(|r| r.lit()).filter(|_| !self.pan.isHidden());
        for (i, r) in self.rows.borrow().iter().enumerate() {
            let t = ids.get(i).and_then(|id| w.s.borrow().tab(*id).cloned());
            r.setHidden(t.is_none());
            let Some(t) = t else { continue };
            r.setFrame(rect(8.0, 8.0 + i as f64 * 40.0, wd - 16.0, 38.0));
            r.update(RowData { text: t.label().into(), icon: app().icon(&t.url), symbol: "globe", selected: i == self.at.get(), ..Default::default() });
        }
        if self.pan.isHidden() { pop(&self.pan) }
        self.pan.setHidden(false);
        if let Some(r) = self.rows.borrow().get(self.at.get()) { r.glide(was) }
    }

    pub fn commit(&self, w: &Rc<Win>) {
        if self.cancel() {
            let id = self.tabs.borrow().get(self.at.get()).copied();
            if let Some(id) = id {
                w.select(id)
            }
        }
    }
    /// Hides the panel. True if it was showing.
    pub fn cancel(&self) -> bool {
        let was = !self.pan.isHidden();
        self.pan.setHidden(true);
        was
    }
}

// --- find ------------------------------------------------------------------

pub struct FindBar {
    pub pan: Retained<Pan>,
    field: Retained<NSTextField>,
    none: Retained<NSTextField>,
    _del: Retained<FieldDelegate>,
}

impl FindBar {
    pub fn new(win: u64) -> FindBar {
        let pan = Pan::new(rect(0.0, 0.0, 336.0, 40.0));
        pan.ivars().fixed.set(true);
        pan.setHidden(true);
        let blur = panel(12.0);
        blur.setFrame(pan.bounds());
        pan.addSubview(&blur);
        let l = layer(&pan);
        l.setShadowOpacity(0.25);
        l.setShadowRadius(10.0);
        let field = NSTextField::textFieldWithString(&ns(""), mtm());
        field.setBordered(false);
        field.setDrawsBackground(false);
        field.setFocusRingType(NSFocusRingType::None);
        field.setFont(Some(&NSFont::systemFontOfSize(14.0)));
        field.setPlaceholderString(Some(&ns("Find on page")));
        field.setFrame(rect(14.0, 10.0, 170.0, 20.0));
        field.setAccessibilityLabel(Some(&ns("Find on page")));
        pan.addSubview(&field);
        let none = label(11.0, false);
        none.setTextColor(Some(&NSColor::secondaryLabelColor()));
        none.setFrame(rect(184.0, 12.0, 60.0, 16.0));
        pan.addSubview(&none);
        let acts: [(&str, &str, fn(&Rc<Win>)); 3] = [
            ("chevron.up", "Previous match", |w| w.find.run(w, true)),
            ("chevron.down", "Next match", |w| w.find.run(w, false)),
            ("xmark", "Close find", |w| w.find.hide(w)),
        ];
        for (i, (s, t, f)) in acts.into_iter().enumerate() {
            let b = Btn::new(s, 11.0, t, move || with(win, |w| f(w)));
            b.setFrame(rect(246.0 + 28.0 * i as f64, 6.0, 28.0, 28.0));
            pan.addSubview(&b);
        }
        let del = FieldDelegate::attach(&field, move |_| with(win, |w| w.find.run(w, false)), move |c| {
            let mut used = true;
            with(win, |w| match c {
                "insertNewline:" => w.find.run(w, false),
                "cancelOperation:" => w.find.hide(w),
                _ => used = false,
            });
            used
        });
        FindBar { pan, field, none, _del: del }
    }

    pub fn show(&self, w: &Rc<Win>) {
        if w.active_live().is_none() {
            return;
        }
        if self.pan.isHidden() { pop(&self.pan) }
        self.pan.setHidden(false);
        w.ns.makeFirstResponder(Some(&self.field));
        unsafe { self.field.selectText(None) };
    }
    pub fn hide(&self, w: &Rc<Win>) {
        if self.pan.isHidden() {
            return;
        }
        self.pan.setHidden(true);
        self.none.setStringValue(&ns(""));
        if let Some(l) = w.active_live() {
            w.ns.makeFirstResponder(Some(&l.web));
            // Clears the highlighted match, except on our own pages.
            if l.kind == Kind::Web {
                l.eval("getSelection().removeAllRanges();''", |_| {});
            }
        }
    }
    pub fn run(&self, w: &Rc<Win>, back: bool) {
        let Some(l) = w.active_live() else { return };
        let q = self.field.stringValue();
        if q.is_empty() {
            return self.none.setStringValue(&ns(""));
        }
        let win = w.id;
        let b = RcBlock::new(move |r: std::ptr::NonNull<WKFindResult>| {
            let ok = unsafe { r.as_ref().matchFound() };
            with(win, |w| {
                w.find.none.setStringValue(&ns(if ok { "" } else { "No match" }));
                if !ok { announce(&w.ns, "No match") }
            })
        });
        unsafe {
            let c = WKFindConfiguration::new(mtm());
            c.setBackwards(back);
            c.setWraps(true);
            l.web.findString_withConfiguration_completionHandler(&q, Some(&c), &b);
        }
    }
}
