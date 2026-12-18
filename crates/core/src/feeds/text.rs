//! The text of a feed as a row shows it: one line of plain words.
//!
//! Feeds put HTML where text is expected: a title escaped twice, a
//! description in a CDATA section, entities that only HTML knows. What a
//! row shows is the words alone: the tags dropped, the entities turned into
//! their characters, the spaces and lines run together.

/// The character an entity names, without its `&` and `;`: a number,
/// `#38` or `#x26`, or one of the names feeds use. `None` for a name not
/// known here.
pub fn entity(name: &str) -> Option<char> {
    if let Some(number) = name.strip_prefix('#') {
        let value = match number.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => number.parse().ok()?,
        };
        return char::from_u32(value).filter(|c| *c != '\0');
    }
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => '\u{a0}',
        "ndash" => '–',
        "mdash" => '—',
        "hellip" => '…',
        "lsquo" => '‘',
        "rsquo" => '’',
        "sbquo" => '‚',
        "ldquo" => '“',
        "rdquo" => '”',
        "bdquo" => '„',
        "laquo" => '«',
        "raquo" => '»',
        "middot" => '·',
        "bull" => '•',
        "copy" => '©',
        "reg" => '®',
        "trade" => '™',
        "deg" => '°',
        "eacute" => 'é',
        "egrave" => 'è',
        "ecirc" => 'ê',
        "agrave" => 'à',
        "acirc" => 'â',
        "ccedil" => 'ç',
        "ocirc" => 'ô',
        "uuml" => 'ü',
        "ouml" => 'ö',
        "auml" => 'ä',
        "szlig" => 'ß',
        "euro" => '€',
        "pound" => '£',
        "times" => '×',
        _ => return None,
    })
}

/// `text` with its entities turned into the characters they name. One that
/// is not known, or an `&` that starts none, stays as it is.
pub fn decode_entities(text: &str) -> String {
    let mut decoded = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        decoded.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        let named = after
            .find(';')
            .filter(|end| *end <= 32)
            .and_then(|end| entity(&after[..end]).map(|c| (c, end)));
        match named {
            Some((c, end)) => {
                decoded.push(c);
                rest = &after[end + 1..];
            }
            None => {
                decoded.push('&');
                rest = after;
            }
        }
    }
    decoded.push_str(rest);
    decoded
}

/// `text` without its tags: what starts with `<` and a letter, `/`, `!`
/// or `?` up to the next `>`. A `<` that starts no tag, as in "1 < 2",
/// stays. A tag that does not end is dropped to the end. A tag that breaks
/// the text, as `<br>` or `<p>`, leaves a space; one inside a word or a
/// sentence, as `<b>`, leaves nothing.
pub fn strip_tags(text: &str) -> String {
    let mut stripped = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('<') {
        stripped.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        let starts_tag = after
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || matches!(c, '/' | '!' | '?'));
        if !starts_tag {
            stripped.push('<');
            rest = after;
            continue;
        }
        match after.find('>') {
            Some(end) => {
                if breaks_text(&after[..end]) {
                    stripped.push(' ');
                }
                rest = &after[end + 1..];
            }
            None => {
                rest = "";
            }
        }
    }
    stripped.push_str(rest);
    stripped
}

/// `text` on one line: its runs of spaces, tabs and lines as one space,
/// none at either end.
pub fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether the tag `inside` (what is between its `<` and `>`) breaks
/// the text, as a line or a block does: words on each side of it stay
/// apart.
fn breaks_text(inside: &str) -> bool {
    const BREAKING: &[&str] = &[
        "br",
        "p",
        "div",
        "li",
        "ul",
        "ol",
        "h1",
        "h2",
        "h3",
        "h4",
        "h5",
        "h6",
        "hr",
        "tr",
        "td",
        "th",
        "table",
        "blockquote",
        "pre",
        "section",
        "article",
        "header",
        "footer",
        "dt",
        "dd",
        "figure",
        "figcaption",
        "img",
    ];
    let name: String = inside
        .trim_start_matches('/')
        .chars()
        .take_while(char::is_ascii_alphanumeric)
        .collect::<String>()
        .to_ascii_lowercase();
    name.is_empty() || BREAKING.contains(&name.as_str())
}

/// The words of a piece of HTML, as a row shows them: without tags, the
/// entities decoded, on one line. Entities are decoded after the tags are
/// dropped, so an escaped `&lt;b&gt;` shows as written.
pub fn plain(html: &str) -> String {
    one_line(&decode_entities(&strip_tags(html)))
}

/// At most `most` characters of `text`, cut at a space when one is near
/// the end, with an ellipsis when it was cut.
pub fn shortened(text: &str, most: usize) -> String {
    if text.chars().count() <= most {
        return text.to_string();
    }
    let cut: String = text.chars().take(most).collect();
    let cut = match cut.rfind(' ') {
        Some(space) if space > cut.len() / 2 => &cut[..space],
        _ => cut.as_str(),
    };
    format!("{}…", cut.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entities_by_name_and_by_number_are_decoded() {
        assert_eq!(decode_entities("Tom &amp; Jerry"), "Tom & Jerry");
        assert_eq!(decode_entities("&#8220;Hi&#x201D;"), "“Hi”");
        assert_eq!(decode_entities("a&nbsp;b&hellip;"), "a\u{a0}b…");
        // Unknown, or no entity at all: left as written.
        assert_eq!(decode_entities("&bogus; & more"), "&bogus; & more");
        assert_eq!(decode_entities("AT&T"), "AT&T");
        assert_eq!(decode_entities("&#0;"), "&#0;");
    }

    #[test]
    fn tags_are_dropped_and_a_lone_angle_bracket_stays() {
        assert_eq!(plain("<b>Bold</b> move"), "Bold move");
        assert_eq!(plain("1 < 2 and 3 > 2"), "1 < 2 and 3 > 2");
        assert_eq!(plain("line<br/>break"), "line break");
        assert_eq!(plain("  spread \n over\tlines "), "spread over lines");
        assert_eq!(plain("cut <a href"), "cut");
        // Tags inside a sentence leave nothing: no space before a comma.
        assert_eq!(
            plain("Third <b>post</b>, in <i>it</i>"),
            "Third post, in it"
        );
        assert_eq!(plain("<p>One</p><p>Two</p>"), "One Two");
        assert_eq!(plain("a<!-- note -->b"), "a b");
    }

    #[test]
    fn an_escaped_tag_shows_as_written() {
        // `&lt;b&gt;` in a title escaped once more than needed.
        assert_eq!(plain("Use &lt;b&gt; for bold"), "Use <b> for bold");
    }

    #[test]
    fn a_long_text_is_cut_at_a_space() {
        assert_eq!(shortened("short", 10), "short");
        assert_eq!(shortened("the quick brown fox jumps", 12), "the quick…");
        assert_eq!(shortened("abcdefghijkl", 5), "abcde…");
    }
}
