//! Finding a site's feeds, and its icon, from its page.
//!
//! A site names its feeds in the head of its pages, as
//! `<link rel="alternate" type="application/rss+xml" href="/feed">`. The
//! user may give the address of the site rather than of its feed: its page
//! is then read up to the end of its head, the links that name a feed are
//! taken in their order, and their addresses resolved against the page's,
//! or its `<base>`'s. Its icon is named there too, as
//! `<link rel="icon" href="/favicon.png">`: for a site that has none at
//! `/favicon.ico`.

use super::text;

/// The side of an icon, in pixels, a row of a list is best drawn from:
/// twice its own, for a screen of two pixels to the point.
const ICON_SIDE: u32 = 32;

/// The types of document a link names a feed by. Plain JSON is not one:
/// WordPress names its API's pages that way.
const FEED_TYPES: [&str; 3] = [
    "application/rss+xml",
    "application/atom+xml",
    "application/feed+json",
];

/// A tag of the page: its name in lower case and its attributes, their
/// names in lower case, their values decoded.
struct Tag {
    name: String,
    attributes: Vec<(String, String)>,
}

impl Tag {
    fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }
}

/// Reads the tag that starts at `rest`, just after its `<`. Gives the tag
/// and what follows its `>`.
fn tag(rest: &str) -> Option<(Tag, &str)> {
    let name_end = rest
        .find(|c: char| c.is_ascii_whitespace() || c == '>' || c == '/')
        .unwrap_or(rest.len());
    let name = rest[..name_end].to_ascii_lowercase();
    let mut rest = &rest[name_end..];
    let mut attributes = Vec::new();
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == '/');
        if let Some(after) = rest.strip_prefix('>') {
            return Some((Tag { name, attributes }, after));
        }
        if rest.is_empty() {
            return None;
        }
        let key_end = rest
            .find(|c: char| c.is_ascii_whitespace() || matches!(c, '=' | '>' | '/'))
            .unwrap_or(rest.len());
        let key = rest[..key_end].to_ascii_lowercase();
        rest = rest[key_end..].trim_start();
        let value = if let Some(after) = rest.strip_prefix('=') {
            let after = after.trim_start();
            let (value, after) = match after.chars().next() {
                Some(quote @ ('"' | '\'')) => {
                    let inner = &after[1..];
                    let end = inner.find(quote)?;
                    (&inner[..end], &inner[end + 1..])
                }
                _ => {
                    let end = after
                        .find(|c: char| c.is_ascii_whitespace() || c == '>')
                        .unwrap_or(after.len());
                    (&after[..end], &after[end..])
                }
            };
            rest = after;
            text::decode_entities(value)
        } else {
            String::new()
        };
        if key.is_empty() {
            // A stray character: step over it.
            rest = rest.get(1..).unwrap_or("");
            continue;
        }
        attributes.push((key, value));
    }
}

/// What follows the end of the element `name`, whose content is not
/// markup: a script's, a style's.
fn after_raw<'a>(rest: &'a str, name: &str) -> &'a str {
    let lower = rest.to_ascii_lowercase();
    match lower.find(&format!("</{name}")) {
        Some(at) => &rest[at..],
        None => "",
    }
}

/// A link of the head of a page: its tag, and its address resolved
/// against the page's, or its `<base>`'s, when it is a web address.
struct Link {
    tag: Tag,
    url: String,
}

impl Link {
    /// Whether one of the words of its `rel` is `word`.
    fn is(&self, word: &str) -> bool {
        self.tag.attribute("rel").is_some_and(|rel| {
            rel.split_ascii_whitespace()
                .any(|each| each.eq_ignore_ascii_case(word))
        })
    }

    /// Its `type`, in lower case, without its parameters.
    fn kind(&self) -> Option<String> {
        let kind = self.tag.attribute("type")?;
        kind.split(';')
            .next()
            .map(|kind| kind.trim().to_ascii_lowercase())
    }
}

/// The links the head of the page at `address` has, in their order, that
/// lead to web addresses.
fn links_in_head(html: &str, address: &str) -> Vec<Link> {
    let mut base = address.to_string();
    let mut found = Vec::new();
    let mut rest = html;
    while let Some(at) = rest.find('<') {
        rest = &rest[at + 1..];
        if let Some(after) = rest.strip_prefix("!--") {
            rest = after.find("-->").map_or("", |end| &after[end + 3..]);
            continue;
        }
        if rest.starts_with(['!', '?']) {
            rest = rest.find('>').map_or("", |end| &rest[end + 1..]);
            continue;
        }
        if !rest.starts_with(|c: char| c.is_ascii_alphabetic() || c == '/') {
            continue;
        }
        let Some((tag, after)) = tag(rest) else {
            break;
        };
        rest = after;
        match tag.name.as_str() {
            // The head is over: what a page names further down is not a
            // feed of the page.
            "/head" | "body" => break,
            "script" | "style" | "template" | "noscript" => rest = after_raw(rest, &tag.name),
            "base" => {
                if let Some(href) = tag.attribute("href") {
                    base = super::resolve_any(&base, href).unwrap_or(base);
                }
            }
            "link" => {
                let href = tag.attribute("href").map(str::trim).unwrap_or("");
                if !href.is_empty()
                    && let Some(url) = super::resolve(&base, href)
                {
                    found.push(Link { tag, url });
                }
            }
            _ => {}
        }
    }
    found
}

/// The addresses of the feeds the page at `address` names in its head, in
/// their order, each once. Only web addresses are taken.
pub fn feeds_in_page(html: &str, address: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for link in links_in_head(html, address) {
        let feed = link
            .kind()
            .is_some_and(|kind| FEED_TYPES.contains(&kind.as_str()));
        if link.is("alternate") && feed && !found.contains(&link.url) {
            found.push(link.url);
        }
    }
    found
}

/// The address of the icon the page at `address` names in its head, for a
/// row of a list: of its `icon` links, a picture nearest
/// [`ICON_SIDE`] pixels and no smaller when it says its sizes, else the
/// first that says none, else a drawing (SVG); the icon made for a phone's
/// home screen when it names no other. Only a web address is taken.
pub fn icon_in_page(html: &str, address: &str) -> Option<String> {
    let links = links_in_head(html, address);
    let icons = links.iter().filter(|link| link.is("icon"));
    // What an icon is worth: the lower, the better.
    let worth = |link: &Link| -> u32 {
        let svg = link.kind().as_deref() == Some("image/svg+xml")
            || link.url.to_ascii_lowercase().ends_with(".svg");
        if svg {
            return 3_000;
        }
        let side = link.tag.attribute("sizes").and_then(|sizes| {
            sizes
                .split_ascii_whitespace()
                .filter_map(|size| {
                    let (width, _) = size.split_once(['x', 'X'])?;
                    width.parse::<u32>().ok()
                })
                .max()
        });
        match side {
            Some(side) if side >= ICON_SIDE => side - ICON_SIDE,
            // Smaller than the row draws it: blurred, kept for want of better.
            Some(side) => 1_000 + ICON_SIDE - side,
            None => 500,
        }
    };
    icons
        .min_by_key(|link| worth(link))
        .or_else(|| links.iter().find(|link| link.is("apple-touch-icon")))
        .map(|link| link.url.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_feeds_a_head_names_are_found_in_order() {
        let page = r#"<!doctype html>
            <html><head>
            <meta charset="utf-8">
            <title>Blog</title>
            <link rel="stylesheet" href="/style.css">
            <link rel="alternate" type="application/rss+xml" title="Posts" href="/feed.xml">
            <LINK REL="Alternate" TYPE="application/atom+xml" HREF='https://blog.example/atom'>
            <link rel=alternate type=application/feed+json href=feed.json>
            <link rel="alternate" type="text/html" hreflang="fr" href="/fr/">
            </head><body>
            <link rel="alternate" type="application/rss+xml" href="/not-in-head.xml">
            </body></html>"#;
        assert_eq!(
            feeds_in_page(page, "https://blog.example/posts/"),
            [
                "https://blog.example/feed.xml",
                "https://blog.example/atom",
                "https://blog.example/posts/feed.json",
            ]
        );
    }

    #[test]
    fn a_base_and_entities_in_addresses_are_followed() {
        let page = r#"<head><base href="https://cdn.example/site/">
            <link rel="alternate" type="application/rss+xml" href="rss?a=1&amp;b=2"></head>"#;
        assert_eq!(
            feeds_in_page(page, "https://blog.example/"),
            ["https://cdn.example/site/rss?a=1&b=2"]
        );
    }

    #[test]
    fn links_in_comments_and_scripts_are_not_feeds() {
        let page = r#"<head>
            <!-- <link rel="alternate" type="application/rss+xml" href="/old"> -->
            <script>var s = '<link rel="alternate" type="application/rss+xml" href="/js">';</script>
            <link rel="alternate" type="application/rss+xml" href="/real">
            </head>"#;
        assert_eq!(
            feeds_in_page(page, "https://blog.example/"),
            ["https://blog.example/real"]
        );
    }

    #[test]
    fn the_icon_a_head_names_is_the_one_best_for_a_row() {
        // As blog.rust-lang.org names its own.
        let page = r##"<head>
            <link rel="apple-touch-icon" sizes="180x180" href="/images/apple-touch-icon.png">
            <link rel="icon" type="image/png" sizes="16x16" href="/images/favicon-16x16.png">
            <link rel="icon" type="image/png" sizes="32x32" href="/images/favicon-32x32.png">
            <link rel="icon" type="image/svg+xml" href="/images/favicon.svg">
            <link rel="mask-icon" href="/images/safari-pinned-tab.svg" color="#5bbad5">
            </head>"##;
        assert_eq!(
            icon_in_page(page, "https://blog.example/").as_deref(),
            Some("https://blog.example/images/favicon-32x32.png")
        );
        // One that says no size is taken over a drawing, and an old
        // "shortcut icon" is an icon.
        let page = r#"<head><link rel="icon" href="/i.svg">
            <link rel="shortcut icon" href="/favicon.png"></head>"#;
        assert_eq!(
            icon_in_page(page, "https://blog.example/").as_deref(),
            Some("https://blog.example/favicon.png")
        );
        // The phone's icon, for want of any other.
        let page = r#"<head><link rel="apple-touch-icon" href="/touch.png"></head>
            <body><link rel="icon" href="/not-in-head.png"></body>"#;
        assert_eq!(
            icon_in_page(page, "https://blog.example/").as_deref(),
            Some("https://blog.example/touch.png")
        );
        assert_eq!(icon_in_page("<head></head>", "https://blog.example/"), None);
        let page = r#"<head><link rel="icon" href="data:image/png;base64,AAAA"></head>"#;
        assert_eq!(icon_in_page(page, "https://blog.example/"), None);
    }

    #[test]
    fn a_page_without_feeds_names_none() {
        assert!(
            feeds_in_page(
                "<html><head></head><body>Hi</body></html>",
                "https://a.example/"
            )
            .is_empty()
        );
        // Nor are addresses other than the web's taken.
        let page =
            r#"<link rel="alternate" type="application/rss+xml" href="javascript:alert(1)">"#;
        assert!(feeds_in_page(page, "https://a.example/").is_empty());
    }
}
