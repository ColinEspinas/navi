//! Payment cards as forms give them: the number, read and checked as card
//! networks write it, its network, how it is shown without being shown,
//! and the month it expires.

use serde::{Deserialize, Serialize};
use std::fmt;
use zeroize::Zeroize as _;

/// How many digits a card number has, at least and at most.
const SHORTEST: usize = 12;
const LONGEST: usize = 19;

/// What stands for the hidden digits of a number.
const HIDDEN: &str = "••••";

/// The number of a card, its digits alone: wiped from memory when dropped,
/// and never written out by `Debug`.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CardNumber(String);

impl CardNumber {
    /// The number in `text`, as a form or the user gives it: digits, with
    /// spaces or dashes between groups. `None` when it is not the number
    /// of a card: not 12 to 19 digits, or digits whose check digit is
    /// wrong (Luhn's check, which every card network uses).
    pub fn parse(text: &str) -> Option<Self> {
        let mut digits = String::with_capacity(LONGEST);
        for character in text.trim().chars() {
            match character {
                '0'..='9' => digits.push(character),
                ' ' | '-' | '\u{a0}' => {}
                _ => {
                    digits.zeroize();
                    return None;
                }
            }
        }
        if !(SHORTEST..=LONGEST).contains(&digits.len()) || !luhn(&digits) {
            digits.zeroize();
            return None;
        }
        Some(Self(digits))
    }

    /// The digits, for what has to have them: the field they are filled
    /// in, the user who asked to see them.
    pub fn expose(&self) -> &str {
        &self.0
    }

    /// The last four digits: what a card is known by when it is not shown.
    pub fn last_four(&self) -> &str {
        &self.0[self.0.len().saturating_sub(4)..]
    }

    /// The number as it is shown everywhere: `•••• 4242`.
    pub fn masked(&self) -> String {
        format!("{HIDDEN} {}", self.last_four())
    }

    /// The digits in groups of four, as a card has them printed, for the
    /// user who asked to see them. American Express groups 4, 6 and 5.
    pub fn grouped(&self) -> String {
        let digits = &self.0;
        let groups: Vec<&str> = if self.network() == Network::Amex && digits.len() == 15 {
            vec![&digits[..4], &digits[4..10], &digits[10..]]
        } else {
            (0..digits.len())
                .step_by(4)
                .map(|start| &digits[start..(start + 4).min(digits.len())])
                .collect()
        };
        groups.join(" ")
    }

    pub fn network(&self) -> Network {
        Network::of(&self.0)
    }
}

impl Drop for CardNumber {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

impl fmt::Debug for CardNumber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("CardNumber(..)")
    }
}

/// Luhn's check: doubling every second digit from the right, the digits
/// of the sum add up to a multiple of ten.
fn luhn(digits: &str) -> bool {
    let sum: u32 = digits
        .bytes()
        .rev()
        .enumerate()
        .map(|(place, digit)| {
            let digit = u32::from(digit - b'0');
            if place % 2 == 1 {
                let doubled = digit * 2;
                if doubled > 9 { doubled - 9 } else { doubled }
            } else {
                digit
            }
        })
        .sum();
    sum.is_multiple_of(10)
}

/// The network a card is of, as its first digits say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Network {
    Visa,
    Mastercard,
    Amex,
    Discover,
    DinersClub,
    Jcb,
    UnionPay,
    Maestro,
    /// One these do not name.
    Other,
}

impl Network {
    /// The network of the card whose digits are `digits`.
    pub fn of(digits: &str) -> Self {
        let prefix = |length: usize| -> u32 {
            digits
                .get(..length.min(digits.len()))
                .and_then(|start| start.parse().ok())
                .unwrap_or(0)
        };
        match (prefix(1), prefix(2), prefix(3), prefix(4)) {
            (4, ..) => Network::Visa,
            (_, 51..=55, ..) | (.., 2221..=2720) => Network::Mastercard,
            (_, 34 | 37, ..) => Network::Amex,
            (.., 6011) | (_, _, 644..=649, _) | (_, 65, ..) => Network::Discover,
            (_, _, 300..=305, _) | (_, 36 | 38 | 39, ..) => Network::DinersClub,
            (.., 3528..=3589) => Network::Jcb,
            (_, 62, ..) => Network::UnionPay,
            (_, 50 | 56..=58, ..) | (6, ..) => Network::Maestro,
            _ => Network::Other,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Network::Visa => "Visa",
            Network::Mastercard => "Mastercard",
            Network::Amex => "American Express",
            Network::Discover => "Discover",
            Network::DinersClub => "Diners Club",
            Network::Jcb => "JCB",
            Network::UnionPay => "UnionPay",
            Network::Maestro => "Maestro",
            Network::Other => "Card",
        }
    }
}

/// The month a card expires: it may be used until that month ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Expiry {
    pub year: u16,
    /// 1 to 12.
    pub month: u8,
}

const MONTHS: [&str; 12] = [
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];

impl Expiry {
    pub fn new(month: u8, year: u16) -> Option<Self> {
        ((1..=12).contains(&month) && (2000..=2099).contains(&year)).then_some(Self { year, month })
    }

    /// The month as a form gives it: `4`, `04`, `April`, `04 - April`.
    pub fn read_month(text: &str) -> Option<u8> {
        let text = text.trim().to_lowercase();
        let digits: String = text.chars().take_while(char::is_ascii_digit).collect();
        if !digits.is_empty() {
            return digits.parse().ok().filter(|month| (1..=12).contains(month));
        }
        MONTHS
            .iter()
            .position(|name| text.len() >= 3 && name.starts_with(&text[..3.min(text.len())]))
            .and_then(|at| u8::try_from(at + 1).ok())
    }

    /// The year as a form gives it: `28` or `2028`.
    pub fn read_year(text: &str) -> Option<u16> {
        let text = text.trim();
        if !text.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        match text.len() {
            2 => text.parse::<u16>().ok().map(|year| 2000 + year),
            4 => text.parse().ok(),
            _ => None,
        }
    }

    /// Month and year in one field, as forms ask for them: `04/28`,
    /// `04 / 2028`, `04-28`, `0428`.
    pub fn read(text: &str) -> Option<Self> {
        let text = text.trim();
        let (month, year) = match text.split_once(['/', '-', ' ', '.']) {
            Some((month, year)) => (month.trim(), year.trim().trim_start_matches(['/', ' '])),
            None if text.len() == 4 || text.len() == 6 => text.split_at(2),
            None => return None,
        };
        Self::new(Self::read_month(month)?, Self::read_year(year)?)
    }

    /// `04/28`, as cards print it.
    pub fn short(self) -> String {
        format!("{:02}/{:02}", self.month, self.year % 100)
    }

    /// The month in two digits, `04`.
    pub fn month_digits(self) -> String {
        format!("{:02}", self.month)
    }

    /// The English name of the month, as some lists of months write it.
    pub fn month_name(self) -> String {
        let name = MONTHS[usize::from(self.month - 1)];
        let mut letters = name.chars();
        letters
            .next()
            .map(|first| first.to_ascii_uppercase().to_string() + letters.as_str())
            .unwrap_or_default()
    }

    /// Whether the card can no longer be used, in the month `today` is in.
    pub fn is_past(self, today: Expiry) -> bool {
        self < today
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_is_read_with_its_spaces_and_checked() {
        let number = CardNumber::parse("4242 4242 4242 4242").expect("the test card");
        assert_eq!(number.expose(), "4242424242424242");
        assert_eq!(number.network(), Network::Visa);
        assert_eq!(CardNumber::parse("4242-4242-4242-4242"), Some(number));
        // The check digit is wrong.
        assert_eq!(CardNumber::parse("4242 4242 4242 4241"), None);
        assert_eq!(CardNumber::parse("4242"), None);
        assert_eq!(CardNumber::parse("4242 4242 4242 424x"), None);
        assert_eq!(CardNumber::parse(""), None);
    }

    #[test]
    fn a_number_is_shown_by_its_last_four_digits() {
        let number = CardNumber::parse("4242424242424242").expect("the test card");
        assert_eq!(number.masked(), "•••• 4242");
        assert_eq!(number.last_four(), "4242");
        assert!(!number.masked().contains("4242 4242"));
        assert_eq!(format!("{number:?}"), "CardNumber(..)");
        assert_eq!(number.grouped(), "4242 4242 4242 4242");
        let amex = CardNumber::parse("378282246310005").expect("a test card of Amex");
        assert_eq!(amex.network(), Network::Amex);
        assert_eq!(amex.grouped(), "3782 822463 10005");
        assert_eq!(amex.masked(), "•••• 0005");
    }

    #[test]
    fn the_network_is_read_from_the_first_digits() {
        let network = |number: &str| CardNumber::parse(number).map(|number| number.network());
        assert_eq!(network("5555555555554444"), Some(Network::Mastercard));
        assert_eq!(network("2223003122003222"), Some(Network::Mastercard));
        assert_eq!(network("6011111111111117"), Some(Network::Discover));
        assert_eq!(network("3056930009020004"), Some(Network::DinersClub));
        assert_eq!(network("3566002020360505"), Some(Network::Jcb));
        assert_eq!(network("6200000000000005"), Some(Network::UnionPay));
        assert_eq!(Network::of("9999"), Network::Other);
    }

    #[test]
    fn an_expiry_is_read_as_forms_write_it() {
        let april_28 = Expiry::new(4, 2028);
        assert_eq!(Expiry::read("04/28"), april_28);
        assert_eq!(Expiry::read("4 / 2028"), april_28);
        assert_eq!(Expiry::read("04-2028"), april_28);
        assert_eq!(Expiry::read("0428"), april_28);
        assert_eq!(Expiry::read("042028"), april_28);
        assert_eq!(Expiry::read("13/28"), None);
        assert_eq!(Expiry::read("soon"), None);
        assert_eq!(Expiry::read_month("April"), Some(4));
        assert_eq!(Expiry::read_month("04 - Apr"), Some(4));
        assert_eq!(Expiry::read_month("dec"), Some(12));
        assert_eq!(Expiry::read_year("28"), Some(2028));
        assert_eq!(Expiry::read_year("2031"), Some(2031));
        assert_eq!(Expiry::read_year("x"), None);
    }

    #[test]
    fn an_expiry_is_written_as_cards_print_it() {
        let expiry = Expiry::new(4, 2028).expect("a month");
        assert_eq!(expiry.short(), "04/28");
        assert_eq!(expiry.month_digits(), "04");
        assert_eq!(expiry.month_name(), "April");
        assert!(expiry.is_past(Expiry::new(5, 2028).expect("a month")));
        assert!(!expiry.is_past(Expiry::new(4, 2028).expect("a month")));
    }
}
