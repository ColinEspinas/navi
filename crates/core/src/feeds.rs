//! Feeds: what a site publishes of its new pages, for a **Live folder** to
//! list.
//!
//! A feed is read from what its address answered: RSS (2.0, the 0.9x before
//! it, and 1.0), Atom 1.0, or JSON Feed. What is kept of it is what a row
//! needs: each item's address, its title as plain words, and its date when
//! it has one. A site's page names its feeds in its head; [`feeds_in_page`]
//! finds them, for a user who gives the site's address rather than its
//! feed's.
//!
//! Nothing here fetches: the shell does, and hands the answer over.

mod dates;
mod discovery;
mod text;
mod xml;

pub use discovery::{feeds_in_page, icon_in_page};
use std::fmt;

/// What a feed says of itself and of its items.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Feed {
    /// Its title as plain words: empty when it gives none.
    pub title: String,
    /// The address of the site it is the feed of, when it says.
    pub site: Option<String>,
    /// The address of the icon it names for its site, when it names one:
    /// an Atom feed's `icon`, an RSS channel's `image`, a JSON Feed's
    /// `favicon` or else its `icon`.
    pub icon: Option<String>,
    /// Its items, in the order the feed has them.
    pub entries: Vec<Entry>,
}

/// An item of a feed: a page of the site.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// What tells the item from the others from one fetch to the next: its
    /// `guid` or `id`, or its address when it gives none.
    pub id: String,
    /// Its title as plain words: its address when it has none.
    pub title: String,
    /// The address of its page, a web address.
    pub url: String,
    /// When it was published, in seconds since the Unix epoch.
    pub published: Option<i64>,
}

/// Why an answer is not read as a feed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FeedError {
    /// It is a document of another kind: a web page, most often.
    NotAFeed,
    /// It looks like a feed, and is broken.
    Malformed(String),
}

impl fmt::Display for FeedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FeedError::NotAFeed => f.write_str("not a feed"),
            FeedError::Malformed(why) => write!(f, "the feed is broken: {why}"),
        }
    }
}

impl std::error::Error for FeedError {}

/// Reads the feed `body` holds, fetched from `address`: relative addresses
/// in it are resolved against that one.
pub fn parse(body: &[u8], address: &str) -> Result<Feed, FeedError> {
    let document = decoded(body);
    let document = document.trim_start_matches('\u{feff}').trim_start();
    if document.starts_with('{') {
        return json_feed(document, address);
    }
    xml::parse(document, address)
}

/// The addresses of the feeds the page `body`, fetched from `address`,
/// names in its head: see [`feeds_in_page`].
pub fn feeds_in(body: &[u8], address: &str) -> Vec<String> {
    feeds_in_page(&decoded(body), address)
}

/// The address of the icon the page `body`, fetched from `address`, names
/// in its head: see [`icon_in_page`].
pub fn icon_in(body: &[u8], address: &str) -> Option<String> {
    icon_in_page(&decoded(body), address)
}

/// `body` as text. UTF-8 most often; a document that is not, and says it
/// is Latin-1 or Windows-1252 as feeds of a certain age do, is read as
/// that; anything else has what is not UTF-8 replaced.
fn decoded(body: &[u8]) -> String {
    if let Ok(text) = std::str::from_utf8(body) {
        return text.to_string();
    }
    let head = String::from_utf8_lossy(&body[..body.len().min(256)]).to_ascii_lowercase();
    let latin = [
        "iso-8859-1",
        "latin1",
        "latin-1",
        "windows-1252",
        "us-ascii",
    ]
    .iter()
    .any(|name| head.contains(name));
    if latin {
        // Windows-1252 differs from Latin-1 in 0x80–0x9F, where it has
        // the quotes and dashes feeds use most.
        return body.iter().map(|byte| windows_1252(*byte)).collect();
    }
    String::from_utf8_lossy(body).into_owned()
}

fn windows_1252(byte: u8) -> char {
    const HIGH: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž',
        '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}',
        'ž', 'Ÿ',
    ];
    match byte {
        0x80..=0x9f => HIGH[usize::from(byte - 0x80)],
        _ => char::from(byte),
    }
}

/// `relative` resolved against `base`, when it is a web address.
fn resolve(base: &str, relative: &str) -> Option<String> {
    resolve_any(base, relative)
        .filter(|url| url.starts_with("https://") || url.starts_with("http://"))
}

/// `relative` resolved against `base`, whatever its scheme.
fn resolve_any(base: &str, relative: &str) -> Option<String> {
    let relative = relative.trim();
    if relative.is_empty() {
        return None;
    }
    let joined = match url::Url::parse(base) {
        Ok(base) => base.join(relative),
        Err(_) => url::Url::parse(relative),
    };
    joined.ok().map(String::from)
}

/// A title made of the start of an item's text, for an item without one.
fn title_from(description: Option<&str>) -> Option<String> {
    let words = text::plain(description?);
    (!words.is_empty()).then(|| text::shortened(&words, 80))
}

/// The newest `count` of `entries`, the newest first: by their dates when
/// all of them have one, in the feed's own order otherwise, which is the
/// newest first in nearly all feeds. An item listed twice is kept once.
pub fn newest(entries: &[Entry], count: usize) -> Vec<Entry> {
    let mut seen = std::collections::HashSet::new();
    let mut entries: Vec<Entry> = entries
        .iter()
        .filter(|entry| seen.insert(entry.id.clone()))
        .cloned()
        .collect();
    if entries.iter().all(|entry| entry.published.is_some()) {
        // Stable: two items of one date keep the feed's order.
        entries.sort_by_key(|entry| std::cmp::Reverse(entry.published));
    }
    entries.truncate(count);
    entries
}

/// A JSON Feed, version 1 or 1.1.
fn json_feed(document: &str, address: &str) -> Result<Feed, FeedError> {
    use serde_json::Value;
    let value: Value =
        serde_json::from_str(document).map_err(|error| FeedError::Malformed(error.to_string()))?;
    let is_feed = value
        .get("version")
        .and_then(Value::as_str)
        .is_some_and(|version| version.contains("jsonfeed.org"));
    if !is_feed {
        return Err(FeedError::NotAFeed);
    }
    let string = |value: &Value, key: &str| -> Option<String> {
        value
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_string)
    };
    let base = string(&value, "feed_url")
        .and_then(|feed| resolve(address, &feed))
        .unwrap_or_else(|| address.to_string());
    let entries = value
        .get("items")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(|item| {
            let url = string(item, "url")
                .or_else(|| string(item, "external_url"))
                .and_then(|url| resolve(&base, &url))?;
            let id = match item.get("id") {
                Some(Value::String(id)) if !id.trim().is_empty() => id.trim().to_string(),
                Some(Value::Number(id)) => id.to_string(),
                _ => url.clone(),
            };
            let title = string(item, "title")
                .map(|title| text::plain(&title))
                .filter(|title| !title.is_empty())
                .or_else(|| title_from(string(item, "summary").as_deref()))
                .or_else(|| title_from(string(item, "content_text").as_deref()))
                .or_else(|| title_from(string(item, "content_html").as_deref()));
            let published = string(item, "date_published")
                .or_else(|| string(item, "date_modified"))
                .and_then(|date| dates::parse(&date));
            Some(Entry {
                id,
                title: title.unwrap_or_else(|| url.clone()),
                url,
                published,
            })
        })
        .collect();
    Ok(Feed {
        title: string(&value, "title")
            .map(|title| text::plain(&title))
            .unwrap_or_default(),
        site: string(&value, "home_page_url").and_then(|site| resolve(&base, &site)),
        // The favicon is the small one, made for a list.
        icon: string(&value, "favicon")
            .or_else(|| string(&value, "icon"))
            .and_then(|icon| resolve(&base, &icon)),
        entries,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ADDRESS: &str = "https://blog.example/feed/";

    fn read(document: &str) -> Feed {
        parse(document.as_bytes(), ADDRESS).expect("a feed")
    }

    fn titles(feed: &Feed) -> Vec<&str> {
        feed.entries
            .iter()
            .map(|entry| entry.title.as_str())
            .collect()
    }

    fn urls(feed: &Feed) -> Vec<&str> {
        feed.entries
            .iter()
            .map(|entry| entry.url.as_str())
            .collect()
    }

    #[test]
    fn rss_2_is_read() {
        let feed = read(
            r#"<?xml version="1.0" encoding="UTF-8"?>
            <rss version="2.0" xmlns:atom="http://www.w3.org/2005/Atom"
                 xmlns:dc="http://purl.org/dc/elements/1.1/">
              <channel>
                <title>A Blog &amp; Friends</title>
                <atom:link href="https://blog.example/feed/" rel="self"/>
                <link>https://blog.example/</link>
                <item>
                  <title><![CDATA[Hello <em>world</em>]]></title>
                  <link>https://blog.example/hello</link>
                  <guid isPermaLink="false">post-1</guid>
                  <pubDate>Mon, 02 Jan 2006 15:04:05 GMT</pubDate>
                </item>
                <item>
                  <title>Second &#8211; post</title>
                  <link>/second</link>
                  <dc:date>2006-01-03T10:00:00Z</dc:date>
                </item>
              </channel>
            </rss>"#,
        );
        assert_eq!(feed.title, "A Blog & Friends");
        assert_eq!(feed.site.as_deref(), Some("https://blog.example/"));
        assert_eq!(titles(&feed), ["Hello world", "Second – post"]);
        assert_eq!(
            urls(&feed),
            ["https://blog.example/hello", "https://blog.example/second"]
        );
        assert_eq!(feed.entries[0].id, "post-1");
        // No guid: the address tells it apart.
        assert_eq!(feed.entries[1].id, "https://blog.example/second");
        assert_eq!(feed.entries[0].published, Some(1_136_214_245));
        assert_eq!(
            feed.entries[1].published,
            dates::parse("2006-01-03T10:00:00Z")
        );
    }

    #[test]
    fn an_rss_item_without_a_link_takes_its_guid_or_its_enclosure() {
        let feed = read(
            r#"<rss><channel><title>Pod</title>
                <item><title>Permalink</title><guid>https://pod.example/1</guid></item>
                <item><title>Not one</title><guid isPermaLink="false">x</guid>
                      <enclosure url="https://cdn.example/2.mp3" type="audio/mpeg"/></item>
                <item><title>Nowhere</title><guid isPermaLink="false">y</guid></item>
                <item><description>&lt;p&gt;Only a description, which is long enough
                    to be cut somewhere before its end, as titles are short things.&lt;/p&gt;</description>
                      <link>https://pod.example/4</link></item>
            </channel></rss>"#,
        );
        assert_eq!(
            urls(&feed),
            [
                "https://pod.example/1",
                "https://cdn.example/2.mp3",
                "https://pod.example/4"
            ]
        );
        // A title made from the description, without its markup, cut.
        let made = &feed.entries[2].title;
        assert!(made.starts_with("Only a description, which"), "{made}");
        assert!(made.ends_with('…'), "{made}");
    }

    #[test]
    fn rss_1_is_read() {
        let feed = read(
            r#"<?xml version="1.0"?>
            <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"
                     xmlns="http://purl.org/rss/1.0/"
                     xmlns:dc="http://purl.org/dc/elements/1.1/">
              <channel rdf:about="https://old.example/">
                <title>Old style</title>
                <link>https://old.example/</link>
              </channel>
              <item rdf:about="https://old.example/a">
                <title>First</title>
                <link>https://old.example/a</link>
                <dc:date>2006-01-02T15:04:05Z</dc:date>
              </item>
            </rdf:RDF>"#,
        );
        assert_eq!(feed.title, "Old style");
        assert_eq!(titles(&feed), ["First"]);
        assert_eq!(feed.entries[0].published, Some(1_136_214_245));
    }

    #[test]
    fn atom_is_read_with_its_bases_and_its_kinds_of_text() {
        let feed = read(
            r#"<?xml version="1.0" encoding="utf-8"?>
            <feed xmlns="http://www.w3.org/2005/Atom" xml:base="https://atom.example/blog/">
              <title type="html">Atom &lt;b&gt;news&lt;/b&gt;</title>
              <link rel="self" href="https://atom.example/feed.atom"/>
              <link href="./"/>
              <entry>
                <title>Relative</title>
                <link rel="alternate" type="text/html" href="posts/1"/>
                <link rel="edit" href="https://atom.example/edit/1"/>
                <id>tag:atom.example,2006:1</id>
                <updated>2006-01-02T15:04:05Z</updated>
              </entry>
              <entry xml:base="https://elsewhere.example/">
                <title type="xhtml"><div xmlns="http://www.w3.org/1999/xhtml">An <b>xhtml</b> title</div></title>
                <link href="two"/>
                <id>tag:atom.example,2006:2</id>
                <published>2006-01-03T15:04:05+01:00</published>
                <updated>2006-01-04T15:04:05Z</updated>
              </entry>
              <entry>
                <title>No page</title>
                <link rel="enclosure" href="https://atom.example/file.zip"/>
                <id>3</id>
              </entry>
            </feed>"#,
        );
        assert_eq!(feed.title, "Atom news");
        assert_eq!(feed.site.as_deref(), Some("https://atom.example/blog/"));
        assert_eq!(titles(&feed), ["Relative", "An xhtml title"]);
        assert_eq!(
            urls(&feed),
            [
                "https://atom.example/blog/posts/1",
                "https://elsewhere.example/two"
            ]
        );
        assert_eq!(feed.entries[0].id, "tag:atom.example,2006:1");
        // Published wins over updated.
        assert_eq!(
            feed.entries[1].published,
            dates::parse("2006-01-03T14:04:05Z")
        );
    }

    #[test]
    fn json_feed_is_read() {
        let feed = read(
            r#"{
                "version": "https://jsonfeed.org/version/1.1",
                "title": "JSON &amp; more",
                "home_page_url": "https://json.example/",
                "feed_url": "https://json.example/feed.json",
                "items": [
                    {"id": "1", "url": "/one", "title": "One",
                     "date_published": "2006-01-02T15:04:05Z"},
                    {"id": 2, "external_url": "https://other.example/two",
                     "content_text": "No title here, only text."},
                    {"id": "3", "title": "No address"}
                ]
            }"#,
        );
        assert_eq!(feed.title, "JSON & more");
        assert_eq!(feed.site.as_deref(), Some("https://json.example/"));
        assert_eq!(titles(&feed), ["One", "No title here, only text."]);
        assert_eq!(
            urls(&feed),
            ["https://json.example/one", "https://other.example/two"]
        );
        assert_eq!(feed.entries[1].id, "2");
        assert_eq!(feed.entries[0].published, Some(1_136_214_245));
    }

    #[test]
    fn json_that_is_no_feed_is_told_apart() {
        assert_eq!(
            parse(br#"{"name": "a package"}"#, ADDRESS),
            Err(FeedError::NotAFeed)
        );
        assert!(matches!(
            parse(b"{ broken", ADDRESS),
            Err(FeedError::Malformed(_))
        ));
    }

    #[test]
    fn a_feed_in_latin_1_is_read_as_such() {
        let mut body =
            br#"<?xml version="1.0" encoding="ISO-8859-1"?><rss><channel><title>Caf"#.to_vec();
        body.push(0xe9);
        body.extend_from_slice(b" \x93news\x94</title></channel></rss>");
        let feed = parse(&body, ADDRESS).expect("a feed");
        assert_eq!(feed.title, "Café “news”");
    }

    #[test]
    fn a_byte_order_mark_and_space_before_the_feed_are_fine() {
        let body = "\u{feff}\n  <rss><channel><title>T</title></channel></rss>";
        assert_eq!(read(body).title, "T");
    }

    #[test]
    fn links_to_other_than_the_web_are_dropped() {
        let feed = read(
            r#"<rss><channel><title>T</title>
                <item><title>Bad</title><link>javascript:alert(1)</link></item>
                <item><title>Good</title><link>http://plain.example/</link></item>
            </channel></rss>"#,
        );
        assert_eq!(titles(&feed), ["Good"]);
    }

    fn entry(id: &str, published: Option<i64>) -> Entry {
        Entry {
            id: id.into(),
            title: id.into(),
            url: format!("https://a.example/{id}"),
            published,
        }
    }

    #[test]
    fn the_newest_come_first_by_date_when_all_have_one() {
        let entries = [
            entry("old", Some(1)),
            entry("new", Some(3)),
            entry("mid", Some(2)),
            entry("new", Some(3)),
        ];
        let ids: Vec<String> = newest(&entries, 2).into_iter().map(|e| e.id).collect();
        assert_eq!(ids, ["new", "mid"]);
        // One without a date: the feed's order holds.
        let entries = [entry("a", Some(1)), entry("b", None), entry("c", Some(3))];
        let ids: Vec<String> = newest(&entries, 10).into_iter().map(|e| e.id).collect();
        assert_eq!(ids, ["a", "b", "c"]);
    }

    #[test]
    fn a_page_s_feeds_are_found_in_its_bytes() {
        let page = br#"<html><head><link rel="alternate" type="application/atom+xml" href="/atom"></head></html>"#;
        assert_eq!(
            feeds_in(page, "https://blog.example/about"),
            ["https://blog.example/atom"]
        );
        // A page is not a feed.
        assert_eq!(parse(page, ADDRESS), Err(FeedError::NotAFeed));
        let page = br#"<head><link rel="icon" href="/favicon.png"></head>"#;
        assert_eq!(
            icon_in(page, "https://blog.example/").as_deref(),
            Some("https://blog.example/favicon.png")
        );
    }

    #[test]
    fn the_icon_a_feed_names_is_read() {
        let rss = read(
            r#"<rss version="2.0"><channel><title>T</title>
              <image><url>/logo.png</url><title>T</title><link>https://blog.example/</link></image>
            </channel></rss>"#,
        );
        assert_eq!(rss.icon.as_deref(), Some("https://blog.example/logo.png"));
        let atom = read(
            r#"<feed xmlns="http://www.w3.org/2005/Atom"><title>T</title>
              <logo>/wide.png</logo><icon>/square.png</icon></feed>"#,
        );
        assert_eq!(
            atom.icon.as_deref(),
            Some("https://blog.example/square.png")
        );
        let json = read(
            r#"{ "version": "https://jsonfeed.org/version/1.1", "title": "T",
                 "icon": "/big.png", "favicon": "/small.png", "items": [] }"#,
        );
        assert_eq!(json.icon.as_deref(), Some("https://blog.example/small.png"));
        let bare = read(r#"<feed xmlns="http://www.w3.org/2005/Atom"><title>T</title></feed>"#);
        assert_eq!(bare.icon, None);
    }
}
