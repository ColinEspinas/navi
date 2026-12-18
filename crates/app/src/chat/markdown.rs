//! The Markdown Claude answers in, read into what the chat draws:
//! paragraphs, headings, lists, quotes, code blocks, and in their text
//! bold, italics, code and links. What is not read is drawn as written.
//!
//! An answer is read again each time a piece of it arrives: a code block
//! not closed yet runs to the end, as it will once closed.

use std::ops::Range;

/// A block of an answer.
#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Paragraph(Inline),
    Heading(Inline),
    /// An item of a list: its mark (`•` or `3.`), how deep it is, its text.
    Item {
        mark: String,
        depth: usize,
        text: Inline,
    },
    Quote(Inline),
    Code(String),
    Rule,
}

/// Text with what is marked in it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Inline {
    pub text: String,
    pub marks: Vec<(Range<usize>, Mark)>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Mark {
    Bold,
    Italic,
    Code,
    /// A link to this address.
    Link(String),
}

impl Inline {
    /// The text cut where a mark starts or ends: each piece that is marked,
    /// in order, with every mark it has. A link may hold bold text.
    pub fn segments(&self) -> Vec<(Range<usize>, Vec<&Mark>)> {
        let mut cuts: Vec<usize> = self
            .marks
            .iter()
            .flat_map(|(range, _)| [range.start, range.end])
            .collect();
        cuts.sort_unstable();
        cuts.dedup();
        cuts.windows(2)
            .filter_map(|pair| {
                let piece = pair[0]..pair[1];
                let marks: Vec<&Mark> = self
                    .marks
                    .iter()
                    .filter(|(range, _)| range.start <= piece.start && piece.end <= range.end)
                    .map(|(_, mark)| mark)
                    .collect();
                (!marks.is_empty()).then_some((piece, marks))
            })
            .collect()
    }

    /// The links of the text: where each is, and its address.
    pub fn links(&self) -> Vec<(Range<usize>, String)> {
        self.marks
            .iter()
            .filter_map(|(range, mark)| match mark {
                Mark::Link(url) => Some((range.clone(), url.clone())),
                _ => None,
            })
            .collect()
    }
}

/// The blocks of `text`.
pub fn blocks(text: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut paragraph: Vec<&str> = Vec::new();
    let mut lines = text.lines().peekable();
    let flush = |paragraph: &mut Vec<&str>, blocks: &mut Vec<Block>| {
        if !paragraph.is_empty() {
            blocks.push(Block::Paragraph(inline(&paragraph.join(" "))));
            paragraph.clear();
        }
    };
    while let Some(line) = lines.next() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            flush(&mut paragraph, &mut blocks);
            let fence = &trimmed[..3];
            let mut code = Vec::new();
            for line in lines.by_ref() {
                if line.trim_start().starts_with(fence) {
                    break;
                }
                code.push(line);
            }
            blocks.push(Block::Code(code.join("\n")));
            continue;
        }
        if trimmed.is_empty() {
            flush(&mut paragraph, &mut blocks);
            continue;
        }
        let indent = line.len() - trimmed.len();
        if let Some(heading) = heading(trimmed) {
            flush(&mut paragraph, &mut blocks);
            blocks.push(Block::Heading(inline(heading)));
        } else if is_rule(trimmed) {
            flush(&mut paragraph, &mut blocks);
            blocks.push(Block::Rule);
        } else if let Some((mark, rest)) = item(trimmed) {
            flush(&mut paragraph, &mut blocks);
            blocks.push(Block::Item {
                mark,
                depth: indent / 2,
                text: inline(rest),
            });
        } else if let Some(quote) = trimmed.strip_prefix('>') {
            flush(&mut paragraph, &mut blocks);
            blocks.push(Block::Quote(inline(quote.trim_start())));
        } else {
            paragraph.push(trimmed.trim_end());
        }
    }
    flush(&mut paragraph, &mut blocks);
    blocks
}

fn heading(line: &str) -> Option<&str> {
    let hashes = line.chars().take_while(|c| *c == '#').count();
    ((1..=6).contains(&hashes) && line[hashes..].starts_with(' ')).then(|| line[hashes..].trim())
}

fn is_rule(line: &str) -> bool {
    let line = line.trim();
    line.len() >= 3
        && (line.chars().all(|c| c == '-')
            || line.chars().all(|c| c == '*')
            || line.chars().all(|c| c == '_'))
}

/// The mark of a list item and its text: `- a`, `* a`, `+ a`, `3. a`.
fn item(line: &str) -> Option<(String, &str)> {
    for bullet in ["- ", "* ", "+ "] {
        if let Some(rest) = line.strip_prefix(bullet) {
            return Some(("•".into(), rest));
        }
    }
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    if (1..=3).contains(&digits) {
        let rest = &line[digits..];
        if let Some(rest) = rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") ")) {
            return Some((format!("{}.", &line[..digits]), rest));
        }
    }
    None
}

/// The text of a line, read for what is marked in it.
pub fn inline(source: &str) -> Inline {
    let mut text = String::new();
    let mut marks = Vec::new();
    // The marks opened and not closed yet: where they started in `text`.
    let mut bold: Option<usize> = None;
    let mut italic: Option<usize> = None;
    let mut rest = source;
    while let Some(c) = rest.chars().next() {
        // Code: as written, up to its closing backtick.
        if c == '`'
            && let Some(end) = rest[1..].find('`')
        {
            let start = text.len();
            text.push_str(&rest[1..1 + end]);
            marks.push((start..text.len(), Mark::Code));
            rest = &rest[end + 2..];
            continue;
        }
        // A link: [text](address).
        if c == '['
            && let Some((label, url, used)) = link(rest)
        {
            let start = text.len();
            let inner = inline(label);
            for (range, mark) in inner.marks {
                marks.push((range.start + start..range.end + start, mark));
            }
            text.push_str(&inner.text);
            marks.push((start..text.len(), Mark::Link(url.to_string())));
            rest = &rest[used..];
            continue;
        }
        // An address written out.
        if (rest.starts_with("https://") || rest.starts_with("http://"))
            && text
                .chars()
                .next_back()
                .is_none_or(|c| !c.is_alphanumeric())
        {
            let end = rest
                .find(|c: char| c.is_whitespace() || c == ')' || c == '>' || c == '"')
                .unwrap_or(rest.len());
            let url = rest[..end].trim_end_matches(['.', ',', ';', ':', '!', '?']);
            let start = text.len();
            text.push_str(url);
            marks.push((start..text.len(), Mark::Link(url.to_string())));
            rest = &rest[url.len()..];
            continue;
        }
        if rest.starts_with("**") || rest.starts_with("__") {
            match bold.take() {
                Some(start) => marks.push((start..text.len(), Mark::Bold)),
                None if rest[2..].contains(&rest[..2]) => bold = Some(text.len()),
                None => text.push_str(&rest[..2]),
            }
            rest = &rest[2..];
            continue;
        }
        // One star: italics, unless it stands alone between spaces.
        if c == '*' {
            match italic.take() {
                Some(start) => marks.push((start..text.len(), Mark::Italic)),
                None if rest[1..].starts_with(|c: char| !c.is_whitespace())
                    && rest[1..].contains('*') =>
                {
                    italic = Some(text.len());
                }
                None => text.push('*'),
            }
            rest = &rest[1..];
            continue;
        }
        if c == '\\'
            && let Some(escaped) = rest[1..].chars().next()
            && escaped.is_ascii_punctuation()
        {
            text.push(escaped);
            rest = &rest[1 + escaped.len_utf8()..];
            continue;
        }
        text.push(c);
        rest = &rest[c.len_utf8()..];
    }
    marks.retain(|(range, _)| !range.is_empty());
    marks.sort_by_key(|(range, _)| range.start);
    Inline { text, marks }
}

/// A link at the start of `text`: its label, its address, and how much of
/// `text` it took.
fn link(text: &str) -> Option<(&str, &str, usize)> {
    let close = text.find("](")?;
    let label = &text[1..close];
    if label.contains('[') {
        return None;
    }
    let after = &text[close + 2..];
    let end = after.find(')')?;
    let url = after[..end].trim();
    let web = url.starts_with("https://") || url.starts_with("http://");
    (web && !url.contains(char::is_whitespace)).then_some((label, url, close + 2 + end + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_are_read_line_by_line() {
        let read = blocks(
            "# Title\n\nA paragraph\non two lines.\n\n- one\n  - nested\n2. two\n\n> quoted\n\n---\n```rust\nfn main() {}\n```\nafter",
        );
        assert_eq!(read[0], Block::Heading(inline("Title")));
        assert_eq!(
            read[1],
            Block::Paragraph(inline("A paragraph on two lines."))
        );
        assert_eq!(
            read[2],
            Block::Item {
                mark: "•".into(),
                depth: 0,
                text: inline("one")
            }
        );
        assert!(matches!(&read[3], Block::Item { depth: 1, .. }));
        assert!(matches!(&read[4], Block::Item { mark, .. } if mark == "2."));
        assert_eq!(read[5], Block::Quote(inline("quoted")));
        assert_eq!(read[6], Block::Rule);
        assert_eq!(read[7], Block::Code("fn main() {}".into()));
        assert_eq!(read[8], Block::Paragraph(inline("after")));
    }

    #[test]
    fn a_code_block_still_being_written_runs_to_the_end() {
        assert_eq!(
            blocks("Here:\n```js\nlet a = 1;"),
            vec![
                Block::Paragraph(inline("Here:")),
                Block::Code("let a = 1;".into())
            ]
        );
    }

    #[test]
    fn bold_italics_code_and_links_are_marked() {
        let read = inline("A **bold** and *slanted* `code` [link](https://a.example/x) end");
        assert_eq!(read.text, "A bold and slanted code link end");
        let marked = |mark: &Mark| -> Vec<&str> {
            read.marks
                .iter()
                .filter(|(_, m)| m == mark)
                .map(|(range, _)| &read.text[range.clone()])
                .collect()
        };
        assert_eq!(marked(&Mark::Bold), vec!["bold"]);
        assert_eq!(marked(&Mark::Italic), vec!["slanted"]);
        assert_eq!(marked(&Mark::Code), vec!["code"]);
        assert_eq!(
            read.links(),
            vec![(24..28, "https://a.example/x".to_string())]
        );
    }

    #[test]
    fn marks_inside_a_link_are_cut_into_pieces_that_do_not_overlap() {
        let read = inline("[a **b** c](https://x.example/) d");
        assert_eq!(read.text, "a b c d");
        let segments: Vec<(std::ops::Range<usize>, usize)> = read
            .segments()
            .into_iter()
            .map(|(range, marks)| (range, marks.len()))
            .collect();
        assert_eq!(segments, vec![(0..2, 1), (2..3, 2), (3..5, 1)]);
    }

    #[test]
    fn addresses_written_out_are_links_without_their_last_stop() {
        let read = inline("See https://example.com/a. Then go.");
        assert_eq!(read.text, "See https://example.com/a. Then go.");
        assert_eq!(read.links(), vec![(4..25, "https://example.com/a".into())]);
    }

    #[test]
    fn what_is_not_markdown_stays_as_written() {
        for text in [
            "2 * 3 = 6",
            "a ** b",
            "unclosed `code",
            "[not a link](javascript:alert(1))",
            "snake_case_name",
        ] {
            let read = inline(text);
            assert_eq!(read.text, text, "{text}");
            assert!(read.links().is_empty(), "{text}");
        }
        assert_eq!(inline(r"\*literal\*").text, "*literal*");
    }
}
