//! The keys an agent presses in a page, as the developer tools protocol's
//! `Input.dispatchKeyEvent` takes them: `Enter`, `Shift+Tab`, `Control+a`.

use serde_json::{Value, json};

/// A key with its modifiers, read from what an agent names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyPress {
    /// The key's value, as `KeyboardEvent.key` has it.
    key: String,
    /// The physical key, as `KeyboardEvent.code` has it.
    code: String,
    /// What Windows calls the key.
    virtual_key: u32,
    /// What the key types, when it types and no modifier but Shift is held.
    text: Option<String>,
    alt: bool,
    control: bool,
    meta: bool,
    shift: bool,
}

/// The keys that type nothing, by the names an agent may give them: the
/// key's value, its code and its virtual key.
const NAMED: &[(&[&str], &str, &str, u32)] = &[
    (&["enter", "return"], "Enter", "Enter", 13),
    (&["tab"], "Tab", "Tab", 9),
    (&["escape", "esc"], "Escape", "Escape", 27),
    (&["backspace"], "Backspace", "Backspace", 8),
    (&["delete", "del"], "Delete", "Delete", 46),
    (&["arrowup", "up"], "ArrowUp", "ArrowUp", 38),
    (&["arrowdown", "down"], "ArrowDown", "ArrowDown", 40),
    (&["arrowleft", "left"], "ArrowLeft", "ArrowLeft", 37),
    (&["arrowright", "right"], "ArrowRight", "ArrowRight", 39),
    (&["home"], "Home", "Home", 36),
    (&["end"], "End", "End", 35),
    (&["pageup"], "PageUp", "PageUp", 33),
    (&["pagedown"], "PageDown", "PageDown", 34),
    (&["insert"], "Insert", "Insert", 45),
];

impl KeyPress {
    /// Reads `Enter`, `Control+a`, `Shift+Tab`, `F5`, `a`, `Space`. The
    /// modifiers are Control (Ctrl), Alt, Shift and Meta (Cmd).
    pub fn parse(named: &str) -> Result<Self, String> {
        let unknown = || format!("{named:?} isn't a key press_key knows.");
        // "+" alone, or ending a chord, is the key itself.
        let (modifiers, key) = match named.strip_suffix("++") {
            Some(modifiers) => (modifiers, "+"),
            None => match named.rsplit_once('+') {
                Some((modifiers, key)) if !key.is_empty() => (modifiers, key),
                _ => ("", named),
            },
        };
        let mut press = Self::key(key).ok_or_else(unknown)?;
        for modifier in modifiers.split('+').filter(|part| !part.is_empty()) {
            match modifier.trim().to_ascii_lowercase().as_str() {
                "control" | "ctrl" => press.control = true,
                "alt" | "option" => press.alt = true,
                "shift" => press.shift = true,
                "meta" | "cmd" | "command" | "super" => press.meta = true,
                _ => return Err(unknown()),
            }
        }
        if press.control || press.alt || press.meta {
            press.text = None;
        } else if press.shift
            && let Some(text) = &mut press.text
        {
            *text = text.to_uppercase();
            press.key.clone_from(text);
        }
        Ok(press)
    }

    /// The key alone, without modifiers.
    fn key(key: &str) -> Option<Self> {
        let plain = |key: &str, code: &str, virtual_key: u32, text: Option<&str>| Self {
            key: key.to_string(),
            code: code.to_string(),
            virtual_key,
            text: text.map(str::to_string),
            alt: false,
            control: false,
            meta: false,
            shift: false,
        };
        let lower = key.trim().to_ascii_lowercase();
        if let Some((_, key, code, virtual_key)) = NAMED
            .iter()
            .find(|(names, ..)| names.contains(&lower.as_str()))
        {
            // Enter types a line break in a field, as a person's does.
            let text = (*key == "Enter").then_some("\r");
            return Some(plain(key, code, *virtual_key, text));
        }
        if lower == "space" || key == " " {
            return Some(plain(" ", "Space", 32, Some(" ")));
        }
        if let Some(number) = lower.strip_prefix('f').and_then(|n| n.parse::<u32>().ok())
            && (1..=12).contains(&number)
        {
            let name = format!("F{number}");
            return Some(plain(&name, &name, 111 + number, None));
        }
        let mut chars = key.chars();
        let (Some(only), None) = (chars.next(), chars.next()) else {
            return None;
        };
        let text = only.to_string();
        Some(if only.is_ascii_alphabetic() {
            let upper = only.to_ascii_uppercase();
            plain(&text, &format!("Key{upper}"), u32::from(upper), Some(&text))
        } else if only.is_ascii_digit() {
            plain(&text, &format!("Digit{only}"), u32::from(only), Some(&text))
        } else {
            // A sign: what it types matters to the page, not where it is.
            plain(&text, "", 0, Some(&text))
        })
    }

    /// The modifiers as the protocol counts them.
    fn modifiers(&self) -> u32 {
        u32::from(self.alt)
            | (u32::from(self.control) << 1)
            | (u32::from(self.meta) << 2)
            | (u32::from(self.shift) << 3)
    }

    /// The parameters of the two events, down then up, that press the key.
    pub fn events(&self) -> [Value; 2] {
        let mut down = json!({
            // A key that types is told with its text, one that does not
            // without: the page then has no character to insert.
            "type": if self.text.is_some() { "keyDown" } else { "rawKeyDown" },
            "key": self.key,
            "code": self.code,
            "windowsVirtualKeyCode": self.virtual_key,
            "nativeVirtualKeyCode": self.virtual_key,
            "modifiers": self.modifiers(),
        });
        if let Some(text) = &self.text {
            down["text"] = json!(text);
            down["unmodifiedText"] = json!(text);
        }
        let up = json!({
            "type": "keyUp",
            "key": self.key,
            "code": self.code,
            "windowsVirtualKeyCode": self.virtual_key,
            "nativeVirtualKeyCode": self.virtual_key,
            "modifiers": self.modifiers(),
        });
        [down, up]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_keys_and_characters_are_read() {
        let enter = KeyPress::parse("Enter").expect("Enter");
        let [down, up] = enter.events();
        assert_eq!(down["type"], "keyDown");
        assert_eq!(down["text"], "\r");
        assert_eq!(down["windowsVirtualKeyCode"], 13);
        assert_eq!(up["type"], "keyUp");

        let [down, _] = KeyPress::parse("ArrowDown").expect("down").events();
        assert_eq!(down["type"], "rawKeyDown");
        assert_eq!(down["code"], "ArrowDown");
        assert!(down.get("text").is_none());

        let [down, _] = KeyPress::parse("F5").expect("F5").events();
        assert_eq!(down["windowsVirtualKeyCode"], 116);

        let [down, _] = KeyPress::parse("a").expect("a").events();
        assert_eq!(down["code"], "KeyA");
        assert_eq!(down["text"], "a");
    }

    #[test]
    fn modifiers_are_counted_and_keep_keys_from_typing() {
        let [down, _] = KeyPress::parse("Control+a").expect("chord").events();
        assert_eq!(down["modifiers"], 2);
        assert_eq!(down["type"], "rawKeyDown");
        assert!(down.get("text").is_none());

        let [down, _] = KeyPress::parse("Shift+Tab").expect("chord").events();
        assert_eq!(down["modifiers"], 8);

        let [down, _] = KeyPress::parse("Shift+a").expect("chord").events();
        assert_eq!(down["text"], "A");
        assert_eq!(down["key"], "A");

        let [down, _] = KeyPress::parse("Ctrl+Shift++").expect("plus").events();
        assert_eq!(down["key"], "+");
        assert_eq!(down["modifiers"], 10);
    }

    #[test]
    fn what_is_no_key_is_refused() {
        assert!(KeyPress::parse("Hyper+a").is_err());
        assert!(KeyPress::parse("Enterr").is_err());
        assert!(KeyPress::parse("").is_err());
        assert!(KeyPress::parse("F13").is_err());
    }
}
