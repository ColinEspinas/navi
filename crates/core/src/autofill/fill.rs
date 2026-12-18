//! What goes in the fields of a form from a saved address or card, and what
//! address and card a form that was sent holds.

use super::{
    Address, Card, Kind,
    card::{CardNumber, Expiry},
    classify::{Classified, Field, FieldType, classify},
};

/// What to fill in one field of a form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fill {
    /// The field's place among those of the form.
    pub index: usize,
    /// What may go in it, the best first: a field of text takes the first,
    /// a list the first of its options that reads as one of them.
    pub values: Vec<String>,
}

/// The fields of a form, as read, and which of them the user is in.
#[derive(Clone, Debug)]
pub struct Form {
    pub fields: Vec<Field>,
    pub classified: Vec<Option<Classified>>,
}

impl Form {
    pub fn new(fields: Vec<Field>) -> Self {
        let classified = classify(&fields);
        Self { fields, classified }
    }

    /// What the field at `index` is part of, and its section, when it is
    /// one the browser fills: an address's, or a card's. A card's security
    /// code is none.
    pub fn kind_at(&self, index: usize) -> Option<(Kind, usize)> {
        let classified = self.classified.get(index).copied().flatten()?;
        if classified.field_type == FieldType::CardCode {
            return None;
        }
        let kind = if classified.field_type.is_card() {
            Kind::Card
        } else {
            Kind::Address
        };
        Some((kind, classified.section))
    }

    /// The fields of `section` that are part of a `kind`, with their types.
    fn of(&self, kind: Kind, section: usize) -> impl Iterator<Item = (usize, &Field, FieldType)> {
        self.fields
            .iter()
            .zip(&self.classified)
            .enumerate()
            .filter_map(move |(index, (field, classified))| {
                let classified = (*classified)?;
                let wanted = match kind {
                    Kind::Address => classified.field_type.is_address(),
                    Kind::Card => classified.field_type.is_card(),
                };
                (wanted && classified.section == section).then_some((
                    index,
                    field,
                    classified.field_type,
                ))
            })
    }

    fn has(&self, kind: Kind, section: usize, field_type: FieldType) -> bool {
        self.of(kind, section)
            .any(|(_, _, other)| other == field_type)
    }

    /// What to fill in the fields of `section` from `address`.
    pub fn address_fills(&self, section: usize, address: &Address) -> Vec<Fill> {
        let has = |field_type| self.has(Kind::Address, section, field_type);
        let names = NameParts::of(&address.name, has(FieldType::AdditionalName));
        let lines = address.street_lines();
        let (line_2, line_3) = (has(FieldType::AddressLine2), has(FieldType::AddressLine3));
        let joined = |from: usize| lines.get(from..).unwrap_or_default().join(", ");
        self.of(Kind::Address, section)
            .filter_map(|(index, field, field_type)| {
                let value = match field_type {
                    FieldType::Name => address.name.clone(),
                    FieldType::GivenName => names.given.clone(),
                    FieldType::AdditionalName => names.additional.clone(),
                    FieldType::FamilyName => names.family.clone(),
                    FieldType::Organization => address.organization.clone(),
                    FieldType::StreetAddress if field.kind == "textarea" => lines.join("\n"),
                    FieldType::StreetAddress => lines.join(", "),
                    FieldType::AddressLine1 if !line_2 => joined(0),
                    FieldType::AddressLine1 => lines.first().copied().unwrap_or_default().into(),
                    FieldType::AddressLine2 if !line_3 => joined(1),
                    FieldType::AddressLine2 => lines.get(1).copied().unwrap_or_default().into(),
                    FieldType::AddressLine3 => joined(2),
                    FieldType::City => address.city.clone(),
                    FieldType::Region => address.region.clone(),
                    FieldType::PostalCode => address.postal_code.clone(),
                    FieldType::Country => address.country.clone(),
                    FieldType::Phone => address.phone.clone(),
                    FieldType::Email => address.email.clone(),
                    _ => return None,
                };
                (!value.is_empty()).then(|| Fill {
                    index,
                    values: vec![value],
                })
            })
            .collect()
    }

    /// What to fill in the fields of `section` from `card`: never its
    /// security code, which is not kept.
    pub fn card_fills(&self, section: usize, card: &Card) -> Vec<Fill> {
        self.of(Kind::Card, section)
            .filter_map(|(index, field, field_type)| {
                let values = match (field_type, card.expiry) {
                    (FieldType::CardName, _) if !card.name.is_empty() => vec![card.name.clone()],
                    (FieldType::CardNumber, _) => vec![card.number.expose().to_string()],
                    (FieldType::CardExpiry, Some(expiry)) => vec![expiry_text(field, expiry)],
                    (FieldType::CardExpiryMonth, Some(expiry)) => {
                        let mut values = vec![
                            expiry.month_digits(),
                            expiry.month.to_string(),
                            expiry.month_name(),
                        ];
                        if field.max_length == Some(1) {
                            values.swap(0, 1);
                        }
                        values
                    }
                    (FieldType::CardExpiryYear, Some(expiry)) => {
                        let long = expiry.year.to_string();
                        let short = format!("{:02}", expiry.year % 100);
                        if short_year(field) {
                            vec![short, long]
                        } else {
                            vec![long, short]
                        }
                    }
                    _ => return None,
                };
                Some(Fill { index, values })
            })
            .collect()
    }
}

/// Whether `field` takes a year in two digits.
fn short_year(field: &Field) -> bool {
    let placeholder = field.placeholder.to_lowercase();
    field.max_length == Some(2)
        || (placeholder.contains("yy") && !placeholder.contains("yyyy") && field.kind != "select")
}

/// The month and year as `field` asks for them: `04/28` unless it says
/// otherwise, by the room it has or the example it shows.
fn expiry_text(field: &Field, expiry: Expiry) -> String {
    let placeholder = field.placeholder.to_lowercase();
    let year = if placeholder.contains("yyyy") || placeholder.contains("aaaa") {
        expiry.year.to_string()
    } else {
        format!("{:02}", expiry.year % 100)
    };
    let between = if placeholder.contains(" / ") {
        " / "
    } else if field.max_length == Some(4) || field.max_length == Some(6) {
        ""
    } else {
        "/"
    };
    format!("{}{between}{year}", expiry.month_digits())
}

/// A whole name cut as forms ask for its parts: the given name, the names
/// between, the family name, which is the last word.
struct NameParts {
    given: String,
    additional: String,
    family: String,
}

impl NameParts {
    /// `with_additional`: the form asks for the names between apart;
    /// without, they go with the given name.
    fn of(name: &str, with_additional: bool) -> Self {
        let words: Vec<&str> = name.split_whitespace().collect();
        match words.as_slice() {
            [] => Self {
                given: String::new(),
                additional: String::new(),
                family: String::new(),
            },
            [only] => Self {
                given: (*only).to_string(),
                additional: String::new(),
                family: String::new(),
            },
            [first, between @ .., last] if with_additional => Self {
                given: (*first).to_string(),
                additional: between.join(" "),
                family: (*last).to_string(),
            },
            [before @ .., last] => Self {
                given: before.join(" "),
                additional: String::new(),
                family: (*last).to_string(),
            },
        }
    }
}

/// What a form that was sent holds.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Sent {
    pub address: Option<Address>,
    pub card: Option<Card>,
}

/// The address and the card in `fields`, the fields of a form that was
/// sent with what was in each: an address with a street and a city or a
/// postal code, a card with a number that is one. Its security code is
/// never read.
pub fn sent(fields: Vec<(Field, String)>) -> Sent {
    let (fields, values): (Vec<Field>, Vec<String>) = fields.into_iter().unzip();
    let form = Form::new(fields);
    let sections = form
        .classified
        .iter()
        .flatten()
        .map(|classified| classified.section)
        .max()
        .map_or(0, |last| last + 1);
    let value = |index: usize| values[index].trim();
    let mut sent = Sent::default();
    for section in 0..sections {
        if sent.address.is_none() {
            sent.address = address_in(&form, section, &value);
        }
        if sent.card.is_none() {
            sent.card = card_in(&form, section, &value);
        }
    }
    sent
}

fn address_in<'a>(
    form: &Form,
    section: usize,
    value: &impl Fn(usize) -> &'a str,
) -> Option<Address> {
    let mut address = Address::default();
    let (mut given, mut additional, mut family) = (String::new(), String::new(), String::new());
    let mut lines: [String; 4] = Default::default();
    for (index, _, field_type) in form.of(Kind::Address, section) {
        let text = value(index).to_string();
        if text.is_empty() {
            continue;
        }
        let part = match field_type {
            FieldType::Name => &mut address.name,
            FieldType::GivenName => &mut given,
            FieldType::AdditionalName => &mut additional,
            FieldType::FamilyName => &mut family,
            FieldType::Organization => &mut address.organization,
            FieldType::StreetAddress => &mut lines[0],
            FieldType::AddressLine1 => &mut lines[1],
            FieldType::AddressLine2 => &mut lines[2],
            FieldType::AddressLine3 => &mut lines[3],
            FieldType::City => &mut address.city,
            FieldType::Region => &mut address.region,
            FieldType::PostalCode => &mut address.postal_code,
            FieldType::Country => &mut address.country,
            FieldType::Phone => &mut address.phone,
            FieldType::Email => &mut address.email,
            _ => continue,
        };
        if part.is_empty() {
            *part = text;
        }
    }
    if address.name.is_empty() {
        address.name = [given, additional, family]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
    }
    address.street = if lines[0].is_empty() {
        lines[1..]
            .iter()
            .filter(|line| !line.is_empty())
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        lines[0].clone()
    };
    let address = address.tidied();
    let somewhere =
        !address.street.is_empty() && (!address.city.is_empty() || !address.postal_code.is_empty());
    somewhere.then_some(address)
}

fn card_in<'a>(form: &Form, section: usize, value: &impl Fn(usize) -> &'a str) -> Option<Card> {
    let mut card = Card::default();
    let mut number = None;
    let (mut month, mut year) = (None, None);
    for (index, _, field_type) in form.of(Kind::Card, section) {
        let text = value(index);
        if text.is_empty() {
            continue;
        }
        match field_type {
            FieldType::CardName if card.name.is_empty() => card.name = text.to_string(),
            FieldType::CardNumber if number.is_none() => number = CardNumber::parse(text),
            FieldType::CardExpiry => card.expiry = card.expiry.or(Expiry::read(text)),
            FieldType::CardExpiryMonth => month = month.or(Expiry::read_month(text)),
            FieldType::CardExpiryYear => year = year.or(Expiry::read_year(text)),
            _ => {}
        }
    }
    if card.expiry.is_none()
        && let (Some(month), Some(year)) = (month, year)
    {
        card.expiry = Expiry::new(month, year);
    }
    card.number = number?;
    Some(card)
}
