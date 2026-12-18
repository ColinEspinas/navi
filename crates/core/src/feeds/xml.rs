//! RSS and Atom: feeds written in XML.
//!
//! The document is read into a small tree first, leniently: an end tag that
//! does not match is taken as it comes, an entity only HTML knows is
//! decoded, and a document cut short keeps what was read before the cut.
//! RSS 2.0 (and the 0.9x before it), RSS 1.0 and Atom 1.0 are then read
//! from the tree.

use super::{Entry, Feed, FeedError, dates, text};
use quick_xml::{Reader, events::Event};

/// An element of the document: its name without its prefix, its prefix,
/// its attributes, the text directly in it, and the elements in it.
#[derive(Debug, Default)]
struct Element {
    name: String,
    prefix: Option<String>,
    attributes: Vec<(String, String)>,
    text: String,
    /// Its text and that of the elements in it, in the order they come.
    deep: String,
    children: Vec<Element>,
}

impl Element {
    fn is(&self, name: &str) -> bool {
        self.name.eq_ignore_ascii_case(name)
    }

    /// The value of the attribute `name`, written with a prefix or not.
    fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(key, _)| {
                key.eq_ignore_ascii_case(name)
                    || key
                        .rsplit_once(':')
                        .is_some_and(|(_, local)| local.eq_ignore_ascii_case(name))
            })
            .map(|(_, value)| value.as_str())
    }

    /// The first element in it named `name`, without a prefix.
    fn child(&self, name: &str) -> Option<&Element> {
        self.children
            .iter()
            .find(|child| child.prefix.is_none() && child.is(name))
    }

    /// The first element in it named `name`, with the prefix `prefix`.
    fn prefixed(&self, prefix: &str, name: &str) -> Option<&Element> {
        self.children.iter().find(|child| {
            child.is(name)
                && child
                    .prefix
                    .as_deref()
                    .is_some_and(|own| own.eq_ignore_ascii_case(prefix))
        })
    }

    fn children_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Element> {
        self.children
            .iter()
            .filter(move |child| child.prefix.is_none() && child.is(name))
    }

    /// The text of its first element named `name`, trimmed, if it has
    /// some.
    fn text_of(&self, name: &str) -> Option<&str> {
        self.child(name)
            .map(|child| child.text.trim())
            .filter(|text| !text.is_empty())
    }

    /// Its text and that of every element in it, in order: an Atom title
    /// of type `xhtml` holds a `div` of markup.
    fn all_text(&self) -> &str {
        &self.deep
    }

    fn push_text(&mut self, text: &str) {
        self.text.push_str(text);
        self.deep.push_str(text);
    }

    fn push_child(&mut self, child: Element) {
        self.deep.push_str(&child.deep);
        self.children.push(child);
    }
}

/// The name of an element or an attribute, split into its prefix and the
/// rest.
fn split_name(name: &[u8]) -> (Option<String>, String) {
    let name = String::from_utf8_lossy(name);
    match name.split_once(':') {
        Some((prefix, local)) => (Some(prefix.to_string()), local.to_string()),
        None => (None, name.into_owned()),
    }
}

/// Reads `document` into a tree, and gives its root element.
fn read_tree(document: &str) -> Result<Element, FeedError> {
    let mut reader = Reader::from_str(document);
    let config = reader.config_mut();
    config.check_end_names = false;
    config.expand_empty_elements = true;
    // Open elements, the root first.
    let mut open: Vec<Element> = Vec::new();
    let mut root: Option<Element> = None;
    loop {
        let event = match reader.read_event() {
            Ok(event) => event,
            // What was read before a fault is kept: a feed cut short still
            // has its first items.
            Err(error) if !open.is_empty() => {
                log::debug!("a feed has a fault, read up to it: {error}");
                break;
            }
            Err(error) => return Err(FeedError::Malformed(error.to_string())),
        };
        match event {
            Event::Start(start) => {
                let (prefix, name) = split_name(start.name().as_ref());
                let attributes = start
                    .attributes()
                    .with_checks(false)
                    .flatten()
                    .map(|attribute| {
                        let key = String::from_utf8_lossy(attribute.key.as_ref()).into_owned();
                        let value = String::from_utf8_lossy(&attribute.value);
                        (key, text::decode_entities(&value))
                    })
                    .collect();
                open.push(Element {
                    name,
                    prefix,
                    attributes,
                    ..Element::default()
                });
            }
            Event::End(end) => {
                // An end tag closes the element it names and those left open
                // in it, as HTML's `<br>` would be; one that names no open
                // element is dropped.
                let (prefix, name) = split_name(end.name().as_ref());
                let Some(at) = open.iter().rposition(|element| {
                    element.is(&name)
                        && element.prefix.as_deref().map(str::to_ascii_lowercase)
                            == prefix.as_deref().map(str::to_ascii_lowercase)
                }) else {
                    continue;
                };
                while open.len() > at + 1 {
                    let inner = open.pop().expect("deeper than `at`");
                    if let Some(parent) = open.last_mut() {
                        parent.push_child(inner);
                    }
                }
                let closed = open.pop().expect("`at` is open");
                match open.last_mut() {
                    Some(parent) => parent.push_child(closed),
                    None => {
                        root = Some(closed);
                        break;
                    }
                }
            }
            Event::Text(content) => {
                if let Some(element) = open.last_mut() {
                    element.push_text(&String::from_utf8_lossy(content.as_ref()));
                }
            }
            Event::CData(content) => {
                if let Some(element) = open.last_mut() {
                    element.push_text(&String::from_utf8_lossy(content.as_ref()));
                }
            }
            Event::GeneralRef(reference) => {
                if let Some(element) = open.last_mut() {
                    let name = String::from_utf8_lossy(reference.as_ref());
                    match text::entity(&name) {
                        Some(c) => element.push_text(c.encode_utf8(&mut [0; 4])),
                        None => element.push_text(&format!("&{name};")),
                    }
                }
            }
            Event::Eof => break,
            Event::Empty(_)
            | Event::Comment(_)
            | Event::Decl(_)
            | Event::PI(_)
            | Event::DocType(_) => {}
        }
    }
    // A document that ends with elements still open closes them.
    while let Some(closed) = open.pop() {
        match open.last_mut() {
            Some(parent) => parent.push_child(closed),
            None => root = Some(closed),
        }
    }
    root.ok_or(FeedError::NotAFeed)
}

/// Reads an RSS or Atom feed fetched from `address`.
pub fn parse(document: &str, address: &str) -> Result<Feed, FeedError> {
    let root = read_tree(document)?;
    if root.is("rss") {
        let channel = root.child("channel").ok_or(FeedError::NotAFeed)?;
        // Some put the items beside the channel, as RSS 1.0 does.
        let items = channel
            .children_named("item")
            .chain(root.children_named("item"));
        Ok(rss(channel, items, address))
    } else if root.is("rdf") {
        let channel = root.child("channel").ok_or(FeedError::NotAFeed)?;
        let items = root
            .children_named("item")
            .chain(channel.children_named("item"));
        Ok(rss(channel, items, address))
    } else if root.is("feed") {
        Ok(atom(&root, address))
    } else {
        Err(FeedError::NotAFeed)
    }
}

/// An RSS channel and its items.
fn rss<'a>(channel: &Element, items: impl Iterator<Item = &'a Element>, address: &str) -> Feed {
    let site = channel
        .text_of("link")
        .and_then(|link| super::resolve(address, link));
    let entries = items
        .filter_map(|item| {
            let link = item
                .text_of("link")
                .and_then(|link| super::resolve(address, link));
            let guid = item.child("guid");
            let guid_text = guid
                .map(|guid| guid.text.trim())
                .filter(|text| !text.is_empty());
            // A guid is the item's address unless it says it is not.
            let permalink = guid.is_some_and(|guid| {
                !guid
                    .attribute("isPermaLink")
                    .is_some_and(|value| value.trim().eq_ignore_ascii_case("false"))
            });
            let enclosure = item
                .child("enclosure")
                .and_then(|enclosure| enclosure.attribute("url"))
                .and_then(|url| super::resolve(address, url));
            let url = link
                .or_else(|| {
                    guid_text
                        .filter(|_| permalink)
                        .and_then(|guid| super::resolve(address, guid))
                })
                .or(enclosure)?;
            let title = item
                .text_of("title")
                .map(text::plain)
                .filter(|title| !title.is_empty())
                .or_else(|| super::title_from(item.text_of("description")));
            let published = item
                .text_of("pubDate")
                .or_else(|| item.prefixed("dc", "date").map(|date| date.text.trim()))
                .and_then(dates::parse);
            Some(Entry {
                id: guid_text.map_or_else(|| url.clone(), str::to_string),
                title: title.unwrap_or_else(|| url.clone()),
                url,
                published,
            })
        })
        .collect();
    Feed {
        title: channel
            .text_of("title")
            .map(text::plain)
            .unwrap_or_default(),
        site,
        icon: channel
            .child("image")
            .and_then(|image| image.text_of("url"))
            .and_then(|url| super::resolve(address, url)),
        entries,
    }
}

/// The base addresses relative ones in `element` are resolved against:
/// its `xml:base`, itself resolved against `base`.
fn based(element: &Element, base: &str) -> String {
    element
        .attributes
        .iter()
        .find(|(key, _)| key == "xml:base")
        .and_then(|(_, value)| super::resolve_any(base, value))
        .unwrap_or_else(|| base.to_string())
}

/// The address an Atom element links to as its page: its `link` with no
/// `rel` or `rel="alternate"`, an HTML one first.
fn atom_alternate(element: &Element, base: &str) -> Option<String> {
    let alternates: Vec<&Element> = element
        .children_named("link")
        .filter(|link| {
            link.attribute("rel")
                .is_none_or(|rel| rel.trim().eq_ignore_ascii_case("alternate"))
        })
        .collect();
    let chosen = alternates
        .iter()
        .find(|link| {
            link.attribute("type")
                .is_some_and(|kind| kind.contains("html"))
        })
        .or(alternates.first())?;
    let base = based(chosen, base);
    super::resolve(&base, chosen.attribute("href")?)
}

/// The words of an Atom text construct, of whatever type it is.
fn atom_text(element: &Element) -> String {
    match element.attribute("type") {
        Some("xhtml") => text::one_line(element.all_text()),
        _ => text::plain(&element.text),
    }
}

fn atom(feed: &Element, address: &str) -> Feed {
    let base = based(feed, address);
    let entries = feed
        .children_named("entry")
        .filter_map(|entry| {
            let base = based(entry, &base);
            let url = atom_alternate(entry, &base)?;
            let title = entry
                .child("title")
                .map(atom_text)
                .filter(|title| !title.is_empty())
                .or_else(|| {
                    let summary = entry.child("summary").or(entry.child("content"))?;
                    super::title_from(Some(&atom_text(summary)))
                });
            let published = entry
                .text_of("published")
                .or_else(|| entry.text_of("updated"))
                .and_then(dates::parse);
            Some(Entry {
                id: entry
                    .text_of("id")
                    .map_or_else(|| url.clone(), str::to_string),
                title: title.unwrap_or_else(|| url.clone()),
                url,
                published,
            })
        })
        .collect();
    Feed {
        title: feed.child("title").map(atom_text).unwrap_or_default(),
        site: atom_alternate(feed, &base),
        // Its icon is square, made for a list; its logo is wide.
        icon: feed
            .child("icon")
            .and_then(|icon| super::resolve(&based(icon, &base), icon.text.trim())),
        entries,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_document_that_is_no_feed_is_told_apart() {
        assert_eq!(
            parse("<html><body>Hi</body></html>", "https://a.example/"),
            Err(FeedError::NotAFeed)
        );
        assert!(parse("", "https://a.example/").is_err());
    }

    #[test]
    fn a_feed_cut_short_keeps_what_came_before() {
        let cut = r#"<rss><channel><title>Cut</title>
            <item><title>One</title><link>https://a.example/1</link></item>
            <item><title>Two</title><link>https://a.exa"#;
        let feed = parse(cut, "https://a.example/feed").expect("read up to the cut");
        assert_eq!(feed.title, "Cut");
        assert_eq!(feed.entries[0].title, "One");
    }

    #[test]
    fn end_tags_that_do_not_match_are_taken_as_they_come() {
        let sloppy = r#"<rss><channel><title>Sloppy</Title>
            <item><title>One<br></title><link>https://a.example/1</link></item>
            </channel></rss>"#;
        let feed = parse(sloppy, "https://a.example/feed").expect("read leniently");
        assert_eq!(feed.title, "Sloppy");
        assert!(!feed.entries.is_empty());
    }
}
