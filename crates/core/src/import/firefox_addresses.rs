//! The addresses Firefox keeps for filling forms, in
//! `autofill-profiles.json` of the profile: a list of addresses, each
//! part under the name forms give it. The cards in the same file are not
//! read: their numbers are encrypted with a key only Firefox may use.

use crate::autofill::Address;
use anyhow::Result;
use serde::Deserialize;

#[derive(Deserialize)]
struct File {
    #[serde(default)]
    addresses: Vec<Entry>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
struct Entry {
    name: String,
    given_name: String,
    additional_name: String,
    family_name: String,
    organization: String,
    street_address: String,
    address_level2: String,
    address_level1: String,
    postal_code: String,
    country: String,
    tel: String,
    email: String,
    /// When it was used last, in milliseconds since 1970.
    time_last_used: u64,
}

/// The addresses of the file `text`, the one used last first.
pub(super) fn addresses(text: &str) -> Result<Vec<Address>> {
    let mut entries = serde_json::from_str::<File>(text)?.addresses;
    entries.sort_by_key(|entry| std::cmp::Reverse(entry.time_last_used));
    Ok(entries
        .into_iter()
        .map(|entry| {
            let name = if entry.name.trim().is_empty() {
                [
                    &entry.given_name,
                    &entry.additional_name,
                    &entry.family_name,
                ]
                .into_iter()
                .map(|part| part.trim())
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(" ")
            } else {
                entry.name
            };
            Address {
                name,
                organization: entry.organization,
                street: entry.street_address,
                city: entry.address_level2,
                region: entry.address_level1,
                postal_code: entry.postal_code,
                country: entry.country,
                phone: entry.tel,
                email: entry.email,
            }
            .tidied()
        })
        .filter(|address| !address.is_empty())
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_addresses_are_read_and_the_cards_left() -> Result<()> {
        let read = addresses(
            r#"{"version": 1,
                "addresses": [
                  {"given-name": "Ada", "family-name": "Lovelace", "street-address": "12 Rue de la Paix",
                   "address-level2": "Paris", "postal-code": "75002", "country": "FR",
                   "tel": "+33123456789", "email": "ada@example.com", "timeLastUsed": 0,
                   "time-last-used": 5},
                  {"name": "Charles Babbage", "organization": "Engines", "time-last-used": 9}
                ],
                "creditCards": [{"cc-number-encrypted": "…"}]}"#,
        )?;
        assert_eq!(read.len(), 2);
        assert_eq!(read[0].name, "Charles Babbage");
        assert_eq!(read[0].organization, "Engines");
        assert_eq!(read[1].name, "Ada Lovelace");
        assert_eq!(read[1].city, "Paris");
        assert_eq!(read[1].phone, "+33123456789");
        Ok(())
    }
}
