//! Finding a site's feeds from its page.
//!
//! A site names its feeds in the head of its pages, as
//! `<link rel="alternate" type="application/rss+xml" href="/feed">`. The
//! user may give the address of the site rather than of its feed: its page
//! is then read up to the end of its head, the links that name a feed are
//! taken in their order, and their addresses resolved against the page's,
//! or its `<base>`'s.

use super::text;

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

/// The addresses of the feeds the page at `address` names in its head, in
/// their order, each once. Only web addresses are taken.
pub fn feeds_in_page(html: &str, address: &str) -> Vec<String> {
    let mut base = address.to_string();
    let mut found: Vec<String> = Vec::new();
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
                let alternate = tag.attribute("rel").is_some_and(|rel| {
                    rel.split_ascii_whitespace()
                        .any(|word| word.eq_ignore_ascii_case("alternate"))
                });
                let kind = tag
                    .attribute("type")
                    .map(|kind| kind.trim().to_ascii_lowercase());
                let feed = kind.is_some_and(|kind| {
                    FEED_TYPES.iter().any(|feed| {
                        kind.split(';')
                            .next()
                            .is_some_and(|kind| kind.trim() == *feed)
                    })
                });
                let href = tag.attribute("href").map(str::trim).unwrap_or("");
                if alternate
                    && feed
                    && !href.is_empty()
                    && let Some(url) = super::resolve(&base, href)
                    && !found.contains(&url)
                {
                    found.push(url);
                }
            }
            _ => {}
        }
    }
    found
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
