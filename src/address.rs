//! Turns what is typed in the address bar into a URL.
use serde::{Deserialize, Serialize};

pub const ENGINES: [(&str, &str); 6] = [
    ("Google", "https://www.google.com/search?q="),
    ("DuckDuckGo", "https://duckduckgo.com/?q="),
    ("Bing", "https://www.bing.com/search?q="),
    ("Qwant", "https://www.qwant.com/?q="),
    ("Ecosia", "https://www.ecosia.org/search?q="),
    ("Startpage", "https://www.startpage.com/sp/search?query="),
];

/// A site to search from the address bar: its key and a space, then the words.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct SiteSearch {
    pub key: String,
    pub name: String,
    /// `%s` is where the words go.
    pub url: String,
}
impl SiteSearch {
    pub fn youtube() -> SiteSearch {
        SiteSearch { key: "yt".into(), name: "YouTube".into(), url: "https://www.youtube.com/results?search_query=%s".into() }
    }
    /// One the user made, or what is wrong with it. `all` are those there are.
    pub fn new(key: &str, name: &str, url: &str, all: &[SiteSearch]) -> Result<SiteSearch, String> {
        let (key, name, url) = (key.trim(), name.trim(), url.trim());
        if key.is_empty() || key.chars().count() > 20 || key.contains(char::is_whitespace) {
            return Err("The shortcut must be one short word, such as yt.".into());
        }
        if let Some(s) = all.iter().find(|s| s.key.to_lowercase() == key.to_lowercase()) {
            return Err(format!("{} is already the shortcut for {}.", s.key, s.name));
        }
        if name.is_empty() || name.chars().count() > 40 {
            return Err("Give the site a short name.".into());
        }
        let url = if url.contains("://") { url.to_string() } else { format!("https://{url}") };
        if !(url.starts_with("https://") || url.starts_with("http://")) || url.contains(char::is_whitespace) || !looks_like_host(host(&url)) {
            return Err("This is not the address of a site.".into());
        }
        if !url.contains("%s") {
            return Err("The address needs %s where the words you search for go.".into());
        }
        Ok(SiteSearch { key: key.into(), name: name.into(), url })
    }
    pub fn search(&self, q: &str) -> String {
        self.url.replace("%s", &encode(q.trim()))
    }
    pub fn home(&self) -> String {
        format!("{}://{}/", self.url.split("://").next().unwrap_or("https"), host(&self.url))
    }
    /// Whether an address is on this site.
    pub fn has(&self, u: &str) -> bool {
        site(host(u)) == site(host(&self.url))
    }
    fn is(&self, word: &str) -> bool {
        !word.is_empty() && self.key.to_lowercase() == word.to_lowercase() && self.url.starts_with("http") && !host(&self.url).is_empty()
    }
}
/// The site whose key is all that was typed so far.
pub fn site_key<'a>(all: &'a [SiteSearch], typed: &str) -> Option<&'a SiteSearch> {
    all.iter().find(|s| s.is(typed.trim()))
}
/// The site whose key was typed with a space after it, and the words that follow.
pub fn site_words<'a, 'b>(all: &'a [SiteSearch], typed: &'b str) -> Option<(&'a SiteSearch, &'b str)> {
    let (key, words) = typed.trim_start().split_once(char::is_whitespace)?;
    Some((all.iter().find(|s| s.is(key))?, words.trim_start()))
}

pub fn encode(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => o.push(b as char),
            _ => o.push_str(&format!("%{b:02X}")),
        }
    }
    o
}

/// The extension a Chrome Web Store page is about.
pub fn store_extension(url: &str) -> Option<&str> {
    let path = url.strip_prefix("https://chromewebstore.google.com/detail/")?.split(['?', '#']).next()?;
    path.split('/').find(|s| s.len() == 32 && s.bytes().all(|b| (b'a'..=b'p').contains(&b)))
}
/// Where the store keeps an extension's package. Newer than the oldest Chrome any current package asks for.
pub fn store_package(id: &str) -> String {
    format!("https://clients2.google.com/service/update2/crx?response=redirect&prodversion=143.0.0.0&acceptformat=crx3&x=id%3D{id}%26uc")
}
pub fn host(url: &str) -> &str {
    let Some((scheme, r)) = url.split_once("://") else { return "" };
    // `about:blank#://bank.com` has no host, whatever follows the slashes.
    if !scheme.starts_with(|c: char| c.is_ascii_alphabetic()) || !scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c)) {
        return "";
    }
    let r = r.split(['/', '?', '#']).next().unwrap_or("");
    let r = r.rsplit('@').next().unwrap_or("");
    if r.starts_with('[') { r.split(']').next().unwrap_or("").trim_start_matches('[') } else { r.split(':').next().unwrap_or("") }
}

/// What the address pill shows: the host without `www.`.
pub fn pretty(url: &str) -> String {
    if let Some(p) = url.strip_prefix("brume://") {
        let p = p.trim_end_matches('/');
        return p[..1.min(p.len())].to_uppercase() + p.get(1..).unwrap_or("");
    }
    match host(url) {
        // Only the kind of page: the rest is free text a site could use to look like another one.
        "" => match url.split_once(':') {
            Some((s @ ("about" | "data" | "blob"), _)) => format!("{s}: page"),
            _ => url.to_string(),
        },
        h => h.strip_prefix("www.").unwrap_or(h).to_string(),
    }
}

/// Whether two addresses show the same page, whatever the scheme, `www.`, last slash or `#part`.
pub fn same_page(a: &str, b: &str) -> bool {
    // Only the host ignores case: video and document ids do not.
    fn key(u: &str) -> (String, &str) {
        let u = u.split('#').next().unwrap_or("");
        let u = u.strip_prefix("https://").or(u.strip_prefix("http://")).unwrap_or(u);
        let (h, p) = u.split_at(u.find(['/', '?']).unwrap_or(u.len()));
        let h = h.to_lowercase();
        (h.strip_prefix("www.").unwrap_or(&h).to_string(), p.trim_end_matches('/'))
    }
    // Everything after # is the page itself on many web apps.
    let app = |u: &str| u.contains("#/") || u.contains("#!");
    if app(a) || app(b) { a == b } else { !key(a).0.is_empty() && key(a) == key(b) }
}

/// The site a host belongs to, as WebKit groups cookies: `mail.google.com` is part of `google.com`.
pub fn site(host: &str) -> String {
    let h = host.trim_end_matches('.').to_lowercase();
    if h.parse::<std::net::IpAddr>().is_ok() {
        return h;
    }
    psl::domain_str(&h).map(str::to_string).unwrap_or(h)
}

/// Whether two addresses belong to one site.
// ponytail: compares the last two labels, so everything under co.uk counts as one site; use the public suffix list if that matters.
pub fn same_site(a: &str, b: &str) -> bool {
    fn site(u: &str) -> Vec<&str> {
        host(u).rsplit('.').take(2).collect()
    }
    site(a) == site(b)
}

/// How well an open tab fits what was typed: 0 is best, `None` is not at all. Every word must appear.
pub fn fit(q: &str, title: &str, url: &str) -> Option<u8> {
    let (q, t, u) = (q.trim().to_lowercase(), title.to_lowercase(), url.to_lowercase());
    let bare = |s: &str| {
        let s = s.split_once("://").map_or(s, |x| x.1);
        s.strip_prefix("www.").unwrap_or(s).to_string()
    };
    let (q, u) = (bare(&q), bare(&u));
    if q.is_empty() || !q.split_whitespace().all(|w| t.contains(w) || u.contains(w)) {
        return None;
    }
    Some(if u.starts_with(&q) { 0 } else if t.starts_with(&q) { 1 } else { 2 })
}

/// Where to ask for search suggestions, for engines with a public address for it.
pub fn suggest_url(engine: usize, q: &str) -> Option<String> {
    let base = match engine {
        0 => "https://suggestqueries.google.com/complete/search?client=firefox&ie=utf8&oe=utf8&q=",
        1 => "https://duckduckgo.com/ac/?type=list&q=",
        _ => return None,
    };
    Some(format!("{base}{}", encode(q)))
}

fn looks_like_host(s: &str) -> bool {
    let h = s.split(['/', '?', '#']).next().unwrap_or("");
    let (h, port) = h.rsplit_once(':').unwrap_or((h, "80"));
    if h.is_empty() || port.parse::<u16>().is_err() {
        return false;
    }
    if h == "localhost" || h.parse::<std::net::Ipv4Addr>().is_ok() {
        return true;
    }
    let labels: Vec<&str> = h.split('.').collect();
    let tld = labels.last().unwrap();
    labels.len() > 1
        && labels.iter().all(|l| !l.is_empty() && l.chars().all(|c| c.is_alphanumeric() || c == '-'))
        && tld.chars().count() > 1
        && tld.chars().all(|c| c.is_alphabetic())
}

pub fn resolve(input: &str, engine: usize) -> String {
    let s = input.trim();
    let low = s.to_lowercase();
    if ["http://", "https://", "file://", "brume://", "webkit-extension://"].iter().any(|p| low.starts_with(p)) || low == "about:blank" {
        return s.into();
    }
    if !s.contains(char::is_whitespace) && looks_like_host(s) {
        let h = s.split(['/', ':']).next().unwrap_or("");
        let local = h == "localhost" || h.parse::<std::net::Ipv4Addr>().is_ok();
        return format!("{}://{s}", if local { "http" } else { "https" });
    }
    format!("{}{}", ENGINES.get(engine).unwrap_or(&ENGINES[0]).1, encode(s))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn store_pages() {
        let id = "pkehgijcmpdhfbdbbnkijodmdjhbjlgp";
        for u in ["privacy-badger/ID", "ID", "privacy-badger/ID/reviews?hl=fr", "a/ID#x"] {
            assert_eq!(store_extension(&format!("https://chromewebstore.google.com/detail/{}", u.replace("ID", id))), Some(id));
        }
        for u in ["https://chromewebstore.google.com/category/extensions".to_string(), format!("https://evil.com/https://chromewebstore.google.com/detail/{id}"), format!("https://chromewebstore.google.com.evil.com/detail/{id}"), "https://chromewebstore.google.com/detail/zz".into()] {
            assert_eq!(store_extension(&u), None, "{u}");
        }
    }
    #[test]
    fn resolves() {
        for (i, o) in [
            ("example.com", "https://example.com"),
            (" example.com/a b", "https://www.google.com/search?q=example.com%2Fa%20b"),
            ("localhost:3000/x", "http://localhost:3000/x"),
            ("127.0.0.1", "http://127.0.0.1"),
            ("rust", "https://www.google.com/search?q=rust"),
            ("3.14", "https://www.google.com/search?q=3.14"),
            ("what is 1.5?", "https://www.google.com/search?q=what%20is%201.5%3F"),
            ("javascript:alert(1)", "https://www.google.com/search?q=javascript%3Aalert%281%29"),
            ("https://é.fr", "https://é.fr"),
            ("café.fr", "https://café.fr"),
        ] {
            assert_eq!(resolve(i, 0), o, "{i}");
        }
        assert_eq!(host("https://u:p@www.a.com:80/x?y"), "www.a.com");
        assert_eq!(pretty("https://www.a.com/x"), "a.com");
        assert_eq!(pretty("brume://history"), "History");
        for (h, s) in [("mail.google.com", "google.com"), ("a.b.co.uk", "b.co.uk"), ("localhost", "localhost"), ("127.0.0.1", "127.0.0.1"), ("", "")] {
            assert_eq!(site(h), s);
        }
        for u in ["about:blank#://bank.com", "data:text/html,x://bank.com", "://bank.com", "a b://bank.com"] {
            assert_eq!(host(u), "", "{u}");
            assert!(!pretty(u).starts_with("bank"));
        }
        assert_eq!(pretty("about:blank#://bank.com"), "about: page");
        assert!(same_site("https://mail.a.com/x", "http://a.com") && !same_site("https://a.com", "https://b.com"));
    }
    #[test]
    fn searches_sites() {
        let all = [SiteSearch::youtube(), SiteSearch { key: "bad".into(), name: "Bad".into(), url: "javascript:%s".into() }];
        let words = |t| site_words(&all, t).map(|(s, w)| (s.name.as_str(), w));
        assert_eq!((words("yt "), words("YT lofi beats"), words(" yt  a")), (Some(("YouTube", "")), Some(("YouTube", "lofi beats")), Some(("YouTube", "a"))));
        for t in ["yt", "ytterbium ", "lofi yt ", "", " ", "bad x"] {
            assert_eq!(words(t), None, "{t}");
        }
        assert!(site_key(&all, "yt").is_some() && site_key(&all, "y").is_none() && site_key(&all, "").is_none() && site_key(&all, "bad").is_none());
        let y = &all[0];
        assert_eq!(y.search(" lofi & beats "), "https://www.youtube.com/results?search_query=lofi%20%26%20beats");
        assert_eq!(y.home(), "https://www.youtube.com/");
        let new = |k, n, u| SiteSearch::new(k, n, u, &all[..1]);
        let w = new(" w ", "Wikipedia", "en.wikipedia.org/w/index.php?search=%s").unwrap();
        assert_eq!((w.key.as_str(), w.search("a b")), ("w", "https://en.wikipedia.org/w/index.php?search=a%20b".into()));
        assert!(new("gh", "GitHub", "http://localhost:3000/?q=%s").is_ok());
        for (k, n, u) in [("", "A", "https://a.com/%s"), ("a b", "A", "https://a.com/%s"), ("YT", "Other", "https://a.com/%s"), ("a", " ", "https://a.com/%s"), ("a", "A", "https://a.com/"), ("a", "A", "javascript://a.com/%s"), ("a", "A", "file:///%s"), ("a", "A", "https://%s.com/"), ("a", "A", "https://%s"), ("a", "A", "")] {
            assert!(new(k, n, u).is_err(), "{k} {n} {u}");
        }
        assert!(y.has("https://m.youtube.com/watch?v=1") && !y.has("https://notyoutube.com/") && !y.has("https://youtube.com.evil.com/"));
    }
    #[test]
    fn finds_open_tabs() {
        assert!(same_page("https://www.a.com/", "http://a.com"));
        assert!(same_page("https://a.com/x#top", "https://a.com/x"));
        assert!(!same_page("https://a.com/x?v=1", "https://a.com/x?v=2"));
        assert!(!same_page("https://a.com/#/one", "https://a.com/#/two"));
        assert!(!same_page("", ""));
        assert!(same_page("https://A.com/x", "https://a.com/x") && !same_page("https://a.com/X", "https://a.com/x"));
        let f = |q| fit(q, "Rust - YouTube", "https://www.youtube.com/watch?v=1");
        assert_eq!((f("youtu"), f("www.youtube.com"), f("rust"), f("youtube rust"), f("watch")), (Some(0), Some(0), Some(1), Some(2), Some(2)));
        assert_eq!((f("python"), f(" ")), (None, None));
    }
}
