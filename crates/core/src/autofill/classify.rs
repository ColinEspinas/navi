//! What each field of a form asks for, read from what the page says of it:
//! the `autocomplete` attribute first, which a page sets to say exactly
//! that, then the words of its name, id, label and placeholder.
//!
//! A form is read whole, as the page has it: a field alone says too little.
//! The words "Address" or "Name" are in many forms that ask for neither an
//! address nor a card, so fields read from their words alone are kept only
//! when the form asks for enough of an address (three kinds of field, or
//! two with one the page named), and those of a card only with its number.
//! A form asks for two addresses, for shipping and billing, by asking for
//! the same kinds of field twice: each run is a [section](Classified::section),
//! filled apart.

use serde::Deserialize;

/// A field of a form, as the page describes it. Nothing of what is typed
/// in it is here.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Field {
    /// What kind of field it is: an `<input>`'s type (`text`, `email`,
    /// `tel`...), or `select`, or `textarea`.
    pub kind: String,
    /// Its `autocomplete` attribute.
    pub autocomplete: String,
    pub name: String,
    pub id: String,
    /// The text of its label, or what `aria-label` says.
    pub label: String,
    pub placeholder: String,
    /// The most characters it takes, when the page says.
    pub max_length: Option<u32>,
}

/// What a field asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum FieldType {
    /// The whole name.
    Name,
    GivenName,
    AdditionalName,
    FamilyName,
    Organization,
    /// Every line of the street address in one field, often a text area.
    StreetAddress,
    AddressLine1,
    AddressLine2,
    AddressLine3,
    City,
    /// The state, province or region.
    Region,
    PostalCode,
    Country,
    Phone,
    Email,
    CardName,
    CardNumber,
    /// Month and year in one field.
    CardExpiry,
    CardExpiryMonth,
    CardExpiryYear,
    /// The card's security code: known so that it is never taken for
    /// another field, and never filled nor kept.
    CardCode,
}

impl FieldType {
    pub fn is_card(self) -> bool {
        matches!(
            self,
            FieldType::CardName
                | FieldType::CardNumber
                | FieldType::CardExpiry
                | FieldType::CardExpiryMonth
                | FieldType::CardExpiryYear
                | FieldType::CardCode
        )
    }

    pub fn is_address(self) -> bool {
        !self.is_card()
    }

    /// The type the token of an `autocomplete` attribute names. `None` for
    /// a token of the standard that is not an address's nor a card's, as
    /// `username` or `one-time-code`; [`Named::Unknown`] for a token the
    /// standard does not have, which tells nothing.
    fn named(token: &str) -> Named {
        let named = match token {
            "name" => FieldType::Name,
            "given-name" => FieldType::GivenName,
            "additional-name" => FieldType::AdditionalName,
            "family-name" => FieldType::FamilyName,
            "organization" => FieldType::Organization,
            "street-address" => FieldType::StreetAddress,
            "address-line1" => FieldType::AddressLine1,
            "address-line2" => FieldType::AddressLine2,
            "address-line3" => FieldType::AddressLine3,
            "address-level2" => FieldType::City,
            "address-level1" => FieldType::Region,
            "postal-code" => FieldType::PostalCode,
            "country" | "country-name" => FieldType::Country,
            "tel" | "tel-national" => FieldType::Phone,
            "email" => FieldType::Email,
            "cc-name" => FieldType::CardName,
            "cc-number" => FieldType::CardNumber,
            "cc-exp" => FieldType::CardExpiry,
            "cc-exp-month" => FieldType::CardExpiryMonth,
            "cc-exp-year" => FieldType::CardExpiryYear,
            "cc-csc" => FieldType::CardCode,
            "honorific-prefix"
            | "honorific-suffix"
            | "nickname"
            | "username"
            | "new-password"
            | "current-password"
            | "one-time-code"
            | "organization-title"
            | "address-level3"
            | "address-level4"
            | "cc-given-name"
            | "cc-additional-name"
            | "cc-family-name"
            | "cc-type"
            | "transaction-currency"
            | "transaction-amount"
            | "language"
            | "bday"
            | "bday-day"
            | "bday-month"
            | "bday-year"
            | "sex"
            | "url"
            | "photo"
            | "impp"
            | "tel-country-code"
            | "tel-area-code"
            | "tel-local"
            | "tel-local-prefix"
            | "tel-local-suffix"
            | "tel-extension"
            | "webauthn" => return Named::Nothing,
            _ => return Named::Unknown,
        };
        Named::Type(named)
    }
}

enum Named {
    Type(FieldType),
    /// A token of the standard for something else.
    Nothing,
    /// No token the standard has: `on`, `off`, nothing, or the page's own.
    Unknown,
}

/// A field, as read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Classified {
    pub field_type: FieldType,
    /// The run of fields it belongs to: two addresses of one form, for
    /// shipping and for billing, are two sections.
    pub section: usize,
    /// The page named it with its `autocomplete` attribute.
    pub declared: bool,
}

/// What `field` asks for by its `autocomplete` attribute: its type, and
/// the section it names (`section-…`, `shipping`, `billing`), if any.
/// `Err(())` for a field the attribute says is something else.
fn declared(field: &Field) -> Result<Option<(FieldType, Option<String>)>, ()> {
    let value = field.autocomplete.to_ascii_lowercase();
    let tokens: Vec<&str> = value.split_ascii_whitespace().collect();
    let Some(last) = tokens.last() else {
        return Ok(None);
    };
    match FieldType::named(last) {
        Named::Type(field_type) => {
            let section = tokens[..tokens.len() - 1]
                .iter()
                .filter(|token| {
                    token.starts_with("section-") || matches!(**token, "shipping" | "billing")
                })
                .map(|token| (*token).to_string())
                .reduce(|a, b| format!("{a} {b}"));
            Ok(Some((field_type, section)))
        }
        Named::Nothing => Err(()),
        Named::Unknown => Ok(None),
    }
}

/// The words of a field, made comparable: small letters, words apart where
/// the page wrote them together in camel case or with signs, and a space at
/// each end, so that ` tel ` matches the word and `tel` any part.
fn words_of(field: &Field) -> String {
    let mut words = String::from(" ");
    for text in [&field.name, &field.id, &field.label, &field.placeholder] {
        let mut previous_lower = false;
        for character in text.chars() {
            if character.is_uppercase() && previous_lower {
                words.push(' ');
            }
            previous_lower = character.is_lowercase() || character.is_ascii_digit();
            if character.is_alphanumeric() {
                words.extend(character.to_lowercase());
            } else if !words.ends_with(' ') {
                words.push(' ');
            }
        }
        if !words.ends_with(' ') {
            words.push(' ');
        }
        // Each text apart: `zip` and `code` of two of them are not `zip code`.
        words.push_str("| ");
    }
    // Letters with accents read as without: `prénom` as `prenom`.
    words
        .chars()
        .map(|character| match character {
            'à' | 'á' | 'â' | 'ä' | 'ã' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            'ß' => 's',
            other => other,
        })
        .collect()
}

/// Words that say a field is for something no address or card asks for:
/// a search, a coupon, a message. Read first.
const NOT_FOR_US: &[&str] = &[
    "search",
    " query ",
    " q ",
    "coupon",
    "promo",
    "voucher",
    "discount",
    "gift",
    "captcha",
    "comment",
    "message",
    "instruction",
    "password",
    "username",
    " user name",
    " login",
    " otp ",
    "verification code",
];

/// The words that say what a field asks for, in the order they are tried:
/// the first type whose words a field has is its type. A word with a space
/// at an end matches whole words only at that end. English first, then
/// French, German and Spanish.
const RULES: &[(FieldType, &[&str])] = &[
    (
        FieldType::CardCode,
        &[
            " cvc",
            " cvv",
            " csc",
            " cvn",
            "security code",
            "card verification",
            "verification number",
            "cryptogram",
            "cryptogramme",
            "pruefnummer",
            "codigo de seguridad",
        ],
    ),
    (
        FieldType::CardNumber,
        &[
            "card number",
            "cardnumber",
            "card no",
            "cardno",
            "card num",
            " cc number",
            " ccnumber",
            " cc num",
            " ccnum",
            "credit card",
            "debit card",
            "numero de carte",
            "numero carte",
            "kartennummer",
            "numero de tarjeta",
            "numero tarjeta",
            " pan ",
        ],
    ),
    (
        FieldType::CardExpiryMonth,
        &[
            "exp month",
            "expiry month",
            "expiration month",
            "expires month",
            "exp mm",
            "expmonth",
            "expmm",
            "cc month",
            "card month",
            "cc exp month",
            "mois d expiration",
            "mois expiration",
            "ablaufmonat",
            "mes de vencimiento",
        ],
    ),
    (
        FieldType::CardExpiryYear,
        &[
            "exp year",
            "expiry year",
            "expiration year",
            "expires year",
            "exp yy",
            "expyear",
            "expyy",
            "cc year",
            "card year",
            "cc exp year",
            "annee d expiration",
            "annee expiration",
            "ablaufjahr",
            "ano de vencimiento",
        ],
    ),
    (
        FieldType::CardExpiry,
        &[
            "expir",
            " exp date",
            "expdate",
            " cc exp ",
            "valid thru",
            "valid through",
            "valid until",
            " mm yy",
            " mm yyyy",
            " mmyy",
            "date d expiration",
            "ablauf",
            "gueltig bis",
            "vencimiento",
            "caducidad",
        ],
    ),
    (
        FieldType::CardName,
        &[
            "name on card",
            "nameoncard",
            "card name",
            "cardname",
            "cardholder",
            "card holder",
            " cc name",
            " ccname",
            "titulaire",
            "karteninhaber",
            "nombre en la tarjeta",
            "titular",
        ],
    ),
    (FieldType::Email, &["email", "e mail", "courriel", "correo"]),
    (
        FieldType::Phone,
        &[
            "phone",
            " tel ",
            " tel",
            "telephone",
            "mobile",
            " cell",
            "telefon",
            "telefono",
            " portable",
            " handy ",
            "movil",
        ],
    ),
    (
        FieldType::Organization,
        &[
            "company",
            "organization",
            "organisation",
            "business name",
            " firm",
            "entreprise",
            "societe",
            "firma",
            "unternehmen",
            "empresa",
        ],
    ),
    (
        FieldType::GivenName,
        &[
            "first name",
            "firstname",
            "given name",
            "givenname",
            " fname",
            "forename",
            "prenom",
            "vorname",
            " nombre ",
        ],
    ),
    (
        FieldType::AdditionalName,
        &["middle name", "middlename", " mname", "middle initial"],
    ),
    (
        FieldType::FamilyName,
        &[
            "last name",
            "lastname",
            "surname",
            "family name",
            "familyname",
            " lname",
            "nom de famille",
            "nachname",
            "apellido",
        ],
    ),
    (
        FieldType::AddressLine2,
        &[
            "address 2",
            "address line 2",
            "addressline2",
            "address2",
            " addr 2",
            " addr2",
            " line 2",
            " line2",
            "street 2",
            " apt",
            "apartment",
            " suite",
            " unit ",
            "building",
            "complement",
            "adresse 2",
            "adresszusatz",
            " floor",
        ],
    ),
    (
        FieldType::AddressLine3,
        &[
            "address 3",
            "address line 3",
            "addressline3",
            "address3",
            " line 3",
            " line3",
        ],
    ),
    (
        FieldType::PostalCode,
        &[
            " zip",
            "postal",
            "postcode",
            "post code",
            " plz ",
            "code postal",
            "codigo postal",
            " cp ",
            "postleitzahl",
        ],
    ),
    (
        FieldType::AddressLine1,
        &[
            "address 1",
            "address line 1",
            "addressline1",
            "address1",
            " addr 1",
            " addr1",
            " line 1",
            " line1",
            "street",
            "address",
            " addr ",
            "adresse",
            "strasse",
            "direccion",
            " calle",
            " rue ",
        ],
    ),
    (
        FieldType::City,
        &[
            " city",
            " town",
            " ville",
            " stadt",
            " ciudad",
            "locality",
            "suburb",
            " ort ",
            "localite",
            "municipality",
        ],
    ),
    // Before the region: forms ask for the "Country / Region".
    (FieldType::Country, &["country", " pays", " land ", " pais"]),
    (
        FieldType::Region,
        &[
            " state ",
            " state",
            "province",
            " region",
            " county",
            "prefecture",
            "bundesland",
            "provincia",
            " estado",
        ],
    ),
    (
        FieldType::Name,
        &[
            "full name",
            "fullname",
            "your name",
            " name ",
            " nom ",
            " name",
            "recipient",
            " nombre",
            "contact name",
        ],
    ),
];

/// What `field` asks for by its words alone.
fn guessed(field: &Field) -> Option<FieldType> {
    let words = words_of(field);
    if NOT_FOR_US.iter().any(|word| words.contains(word)) {
        return None;
    }
    let by_words = RULES
        .iter()
        .find(|(_, patterns)| patterns.iter().any(|pattern| words.contains(pattern)))
        .map(|(field_type, _)| *field_type);
    by_words.or(match field.kind.as_str() {
        "email" => Some(FieldType::Email),
        "tel" => Some(FieldType::Phone),
        _ => None,
    })
}

/// What each of `fields`, the fields of one form in its order, asks for:
/// `None` for one that asks for nothing an address or a card has, or that
/// is not part of enough of one to be trusted.
pub fn classify(fields: &[Field]) -> Vec<Option<Classified>> {
    // Each field on its own: its type, whether the page named it, and the
    // section the page named.
    let mut read: Vec<Option<(FieldType, bool, Option<String>)>> = fields
        .iter()
        .map(|field| match declared(field) {
            Ok(Some((field_type, section))) => Some((field_type, true, section)),
            Ok(None) => guessed(field).map(|field_type| (field_type, false, None)),
            Err(()) => None,
        })
        .collect();

    // Two lines of the street read as the first: the second is the
    // second line, as a form writes "Address" over two fields.
    for at in 1..read.len() {
        let (before, after) = read.split_at_mut(at);
        if let (Some((FieldType::AddressLine1, _, _)), Some((second, false, _))) =
            (&before[at - 1], &mut after[0])
            && *second == FieldType::AddressLine1
        {
            *second = FieldType::AddressLine2;
        }
    }

    // A name asked for beside the given name is the family name, as
    // French forms ask "Prénom" and "Nom".
    let has_given = read
        .iter()
        .flatten()
        .any(|(field_type, _, _)| *field_type == FieldType::GivenName);
    if has_given {
        for (field_type, declared, _) in read.iter_mut().flatten() {
            if *field_type == FieldType::Name && !*declared {
                *field_type = FieldType::FamilyName;
            }
        }
    }

    // A card's fields without its number are not a card's: "Expires" and
    // "Name" say little alone.
    let has_number = read
        .iter()
        .flatten()
        .any(|(field_type, _, _)| *field_type == FieldType::CardNumber);
    if !has_number {
        for field in &mut read {
            if field
                .as_ref()
                .is_some_and(|(field_type, _, _)| field_type.is_card())
            {
                *field = None;
            }
        }
    }

    let sections = sections(&read);
    let mut classified: Vec<Option<Classified>> = read
        .iter()
        .zip(&sections)
        .map(|(field, section)| {
            field.as_ref().map(|(field_type, declared, _)| Classified {
                field_type: *field_type,
                section: *section,
                declared: *declared,
            })
        })
        .collect();

    // The fields of an address are kept only where enough of one is asked
    // for in their section.
    let last_section = sections.iter().copied().max().unwrap_or(0);
    for section in 0..=last_section {
        let of_address = || {
            classified
                .iter()
                .flatten()
                .filter(move |field| field.section == section && field.field_type.is_address())
        };
        let mut kinds: Vec<FieldType> = of_address().map(|field| field.field_type).collect();
        kinds.sort();
        kinds.dedup();
        let named = of_address().any(|field| field.declared);
        let enough = kinds.len() >= 3 || (kinds.len() == 2 && named);
        if !enough {
            for field in classified.iter_mut() {
                if field
                    .is_some_and(|field| field.section == section && field.field_type.is_address())
                {
                    *field = None;
                }
            }
        }
    }
    classified
}

/// The section of each field read: a new one starts where the page names
/// another, or where a field asks again for what its section has already,
/// as a second address does. A field that asks for nothing stays in the
/// section it is in.
fn sections(read: &[Option<(FieldType, bool, Option<String>)>]) -> Vec<usize> {
    let mut section = 0;
    let mut seen: Vec<FieldType> = Vec::new();
    let mut named: Option<&String> = None;
    let mut previous: Option<FieldType> = None;
    read.iter()
        .map(|field| {
            if let Some((field_type, _, name)) = field {
                let renamed = name.is_some() && name.as_ref() != named && named.is_some();
                // A phone or a street asked over two fields in a row is
                // still one.
                let again = seen.contains(field_type) && previous != Some(*field_type);
                if renamed || again {
                    section += 1;
                    seen.clear();
                }
                if name.is_some() {
                    named = name.as_ref();
                }
                seen.push(*field_type);
                previous = Some(*field_type);
            }
            section
        })
        .collect()
}

#[cfg(test)]
#[path = "classify_tests.rs"]
mod tests;
