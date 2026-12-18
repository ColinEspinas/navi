//! Reader view: a page's article alone, set as a book sets it, without what
//! is around it on the site.
//!
//! Whether a page has an article is told from what its document holds, as
//! Mozilla's Readability tells it before Firefox offers its reader view:
//! the page counts its paragraphs and what they say, and this weighs them.
//! [`Readable`] is that weighing, ported from `isProbablyReaderable` of
//! Readability (Apache-2.0, see `vendor/readability`). The article itself is
//! taken out of the page by Readability, in the page.
//!
//! How the user likes it set is [`ReaderLook`], kept in the settings.

use serde::{Deserialize, Serialize};

/// The least a block of text says to count, in characters.
const MIN_CONTENT_LENGTH: usize = 140;
/// What the blocks of a page must weigh together for it to have an
/// article.
const MIN_SCORE: f64 = 20.;
/// Words in the class or the id of a block that is no part of an article,
/// as Readability has them.
const UNLIKELY: &[&str] = &[
    "-ad-",
    "ai2html",
    "banner",
    "breadcrumbs",
    "combx",
    "comment",
    "community",
    "cover-wrap",
    "disqus",
    "extra",
    "footer",
    "gdpr",
    "header",
    "legends",
    "menu",
    "related",
    "remark",
    "replies",
    "rss",
    "shoutbox",
    "sidebar",
    "skyscraper",
    "social",
    "sponsor",
    "supplemental",
    "ad-break",
    "agegate",
    "pagination",
    "pager",
    "popup",
    "yom-remote",
];
/// Words that make such a block count all the same.
const MAYBE: &[&str] = &[
    "and", "article", "body", "column", "content", "main", "shadow",
];

/// A block of text of a page, as the page tells it: a paragraph, a `pre`,
/// an `article`, or a `div` whose lines are broken by `br`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Block {
    /// Its class and its id, with a space between.
    pub names: String,
    /// How many characters it says, without the spaces at its ends.
    pub length: usize,
    /// It is in an item of a list.
    pub in_list_item: bool,
    /// It is not hidden by its own style or attributes.
    pub visible: bool,
}

/// What the page tells of its blocks, in their order.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Readable {
    pub blocks: Vec<Block>,
}

impl Readable {
    /// Whether the page likely has an article reader view can show.
    pub fn has_article(&self) -> bool {
        let mut score = 0.;
        self.blocks.iter().any(|block| {
            if !block.visible || block.in_list_item {
                return false;
            }
            let names = block.names.to_lowercase();
            if UNLIKELY.iter().any(|word| names.contains(word))
                && !MAYBE.iter().any(|word| names.contains(word))
            {
                return false;
            }
            if block.length < MIN_CONTENT_LENGTH {
                return false;
            }
            score += ((block.length - MIN_CONTENT_LENGTH) as f64).sqrt();
            score > MIN_SCORE
        })
    }
}

/// How long the article of `words` words takes to read, in whole minutes,
/// one at least.
pub fn minutes_to_read(words: usize) -> usize {
    words.div_ceil(WORDS_A_MINUTE).max(1)
}

/// What an adult reads in a minute, of a text on a screen. Reader view
/// counts its article's words in the page, and says the time in the same
/// way as [`minutes_to_read`].
pub const WORDS_A_MINUTE: usize = 230;

/// How the user likes reader view set.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct ReaderLook {
    pub font: ReaderFont,
    /// The size of the text, in pixels.
    pub size: u8,
    pub width: ReaderWidth,
    pub theme: ReaderTheme,
}

impl ReaderLook {
    pub const SIZES: std::ops::RangeInclusive<u8> = 14..=28;

    /// The look as it is kept, bounds and all, from what a page said.
    pub fn sane(mut self) -> Self {
        self.size = self.size.clamp(*Self::SIZES.start(), *Self::SIZES.end());
        self
    }
}

impl Default for ReaderLook {
    fn default() -> Self {
        Self {
            font: ReaderFont::Serif,
            size: 19,
            width: ReaderWidth::Medium,
            theme: ReaderTheme::Auto,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ReaderFont {
    Sans,
    #[default]
    Serif,
}

/// How wide the column of text is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ReaderWidth {
    Narrow,
    #[default]
    Medium,
    Wide,
}

/// The colours of reader view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ReaderTheme {
    /// Light or dark, as the browser is.
    #[default]
    Auto,
    Light,
    Sepia,
    Dark,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The blocks of a page written as HTML, as the page would tell them:
    /// its `p`, `pre` and `article` elements, by a reading of the markup
    /// good enough for the pages written here. The blocks in an element
    /// that hides them, or in an item of a list, are told so.
    fn blocks_of(html: &str) -> Readable {
        let mut blocks = Vec::new();
        let mut rest = html;
        while let Some(start) = rest.find('<') {
            rest = &rest[start + 1..];
            let tag: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric())
                .collect();
            if !matches!(tag.as_str(), "p" | "pre" | "article") {
                continue;
            }
            let Some(open_end) = rest.find('>') else {
                break;
            };
            let attributes = &rest[tag.len()..open_end];
            let close = format!("</{tag}>");
            let Some(end) = rest.find(&close) else { break };
            let inner = &rest[open_end + 1..end];
            let text = strip_tags(inner);
            let before = &html[..html.len() - rest.len()];
            let attribute = |name: &str| {
                attributes
                    .split(&format!("{name}=\""))
                    .nth(1)
                    .and_then(|value| value.split('"').next())
                    .unwrap_or_default()
                    .to_string()
            };
            blocks.push(Block {
                names: format!("{} {}", attribute("class"), attribute("id")),
                length: text.trim().chars().count(),
                in_list_item: before.rfind("<li").unwrap_or(0) > before.rfind("</li>").unwrap_or(0),
                visible: !attributes.contains("hidden"),
            });
            rest = &rest[open_end + 1..];
        }
        Readable { blocks }
    }

    fn strip_tags(html: &str) -> String {
        let mut text = String::new();
        let mut in_tag = false;
        for c in html.chars() {
            match c {
                '<' => in_tag = true,
                '>' => in_tag = false,
                c if !in_tag => text.push(c),
                _ => {}
            }
        }
        text
    }

    const ARTICLE: &str = include_str!("../tests/fixtures/reader/article.html");
    const BUSY: &str = include_str!("../tests/fixtures/reader/busy.html");

    #[test]
    fn an_article_page_has_an_article() {
        let readable = blocks_of(ARTICLE);
        assert!(readable.blocks.len() > 5);
        assert!(readable.has_article());
    }

    #[test]
    fn a_busy_page_of_links_and_short_bits_has_none() {
        let readable = blocks_of(BUSY);
        assert!(!readable.blocks.is_empty());
        assert!(!readable.has_article());
    }

    #[test]
    fn hidden_blocks_lists_and_asides_do_not_count() {
        let long = "word ".repeat(200);
        let block = |names: &str, in_list_item, visible| Block {
            names: names.to_string(),
            length: long.len(),
            in_list_item,
            visible,
        };
        let page = |block| Readable {
            blocks: vec![block],
        };
        assert!(page(block("story", false, true)).has_article());
        assert!(!page(block("story", false, false)).has_article());
        assert!(!page(block("story", true, true)).has_article());
        assert!(!page(block("sidebar-promo", false, true)).has_article());
        // Unless they also say they are the content.
        assert!(page(block("sidebar main-content", false, true)).has_article());
    }

    #[test]
    fn a_few_long_paragraphs_add_up_to_an_article() {
        // One paragraph of 400 characters weighs about 16: not enough.
        let paragraph = Block {
            names: " ".to_string(),
            length: 400,
            in_list_item: false,
            visible: true,
        };
        let one = Readable {
            blocks: vec![paragraph.clone()],
        };
        assert!(!one.has_article());
        let two = Readable {
            blocks: vec![paragraph.clone(), paragraph],
        };
        assert!(two.has_article());
    }

    #[test]
    fn reading_takes_a_minute_at_least() {
        assert_eq!(minutes_to_read(0), 1);
        assert_eq!(minutes_to_read(230), 1);
        assert_eq!(minutes_to_read(231), 2);
        assert_eq!(minutes_to_read(2300), 10);
    }

    #[test]
    fn a_look_a_page_gives_is_kept_in_bounds() {
        let look = ReaderLook {
            size: 200,
            ..ReaderLook::default()
        };
        assert_eq!(look.sane().size, 28);
        let read: ReaderLook = serde_json::from_str(r#"{ "theme": "dark" }"#).expect("a look");
        assert_eq!(read.theme, ReaderTheme::Dark);
        assert_eq!(read.size, 19);
    }
}
