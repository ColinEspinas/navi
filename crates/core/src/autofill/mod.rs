//! The addresses and payment cards the browser keeps for its user, to fill
//! the forms that ask for them.
//!
//! The [`AutofillStore`] holds them, with the sites the user said never to
//! offer saving on, in a file of the profile encrypted under a key the
//! system keeps (see [`crate::sealed`]): its own file and its own key,
//! apart from the saved logins. A card is kept with its number, the name on
//! it and when it expires; never its security code. Its number is shown by
//! its last four digits everywhere (see [`card::CardNumber::masked`]).
//!
//! [`classify`] reads what each field of a form asks for, and [`fill`] what
//! to fill in each from an address or a card, or what a form sent holds.
//!
//! Nothing here knows of pages or windows. Mods never reach any of it.

pub mod card;
pub mod classify;
pub mod fill;

use crate::sealed::{self, Key, KeyKeeper, Opening};
use anyhow::{Context as _, Result, bail};
use card::{CardNumber, Expiry};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

/// The name of the store's file in the profile.
pub const FILE: &str = "autofill.vault";
/// What the file starts with: the format's name and its version.
const HEADER: &[u8; sealed::HEADER_LENGTH] = b"NAVIAF\x00\x01";

/// Names a saved address or card while the store runs. Kept with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct EntryId(pub u64);

/// What the user keeps: an address or a card.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Address,
    Card,
}

/// An address, as forms ask for it. Every part may be empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Address {
    /// The whole name, given name first.
    pub name: String,
    pub organization: String,
    /// The lines of the street address, one under the other.
    pub street: String,
    pub city: String,
    /// The state, province or region.
    pub region: String,
    pub postal_code: String,
    pub country: String,
    pub phone: String,
    pub email: String,
}

impl Address {
    /// The lines of the street, without the empty ones.
    pub fn street_lines(&self) -> Vec<&str> {
        self.street
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect()
    }

    fn parts(&self) -> [&String; 9] {
        [
            &self.name,
            &self.organization,
            &self.street,
            &self.city,
            &self.region,
            &self.postal_code,
            &self.country,
            &self.phone,
            &self.email,
        ]
    }

    fn parts_mut(&mut self) -> [&mut String; 9] {
        [
            &mut self.name,
            &mut self.organization,
            &mut self.street,
            &mut self.city,
            &mut self.region,
            &mut self.postal_code,
            &mut self.country,
            &mut self.phone,
            &mut self.email,
        ]
    }

    pub fn is_empty(&self) -> bool {
        self.parts().iter().all(|part| part.trim().is_empty())
    }

    /// The address with its parts trimmed, and its street with one line
    /// for each line written.
    pub fn tidied(mut self) -> Self {
        let street = self.street_lines().join("\n");
        self.street = street;
        for part in self.parts_mut() {
            let trimmed = part.trim();
            if trimmed.len() != part.len() {
                *part = trimmed.to_string();
            }
        }
        self
    }

    /// What the address is known by in a list: the name, or else the
    /// organization, the street, the email.
    pub fn title(&self) -> String {
        [
            self.name.as_str(),
            self.organization.as_str(),
            self.street_lines().first().copied().unwrap_or_default(),
            self.email.as_str(),
            self.phone.as_str(),
        ]
        .into_iter()
        .find(|part| !part.is_empty())
        .unwrap_or_default()
        .to_string()
    }

    /// Where it is, in one line: the street's first line, then the postal
    /// code and the city.
    pub fn description(&self) -> String {
        let town = [self.postal_code.as_str(), self.city.as_str()]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        let street = self.street_lines().first().copied().unwrap_or_default();
        let parts: Vec<&str> = [street, town.as_str()]
            .into_iter()
            .filter(|part| !part.is_empty() && *part != self.title())
            .collect();
        if parts.is_empty() {
            return self.email.clone();
        }
        parts.join(", ")
    }

    /// Whether `other` is the same place as this one: the same street and
    /// postal code, as letters and digits. The street is the same by its
    /// first line, or whole: a form with one field for it has every line
    /// in that one.
    fn same_place(&self, other: &Address) -> bool {
        let first = |address: &Address| {
            comparable(address.street_lines().first().copied().unwrap_or_default())
        };
        let whole = |address: &Address| comparable(&address.street);
        !first(self).is_empty()
            && (first(self) == first(other) || whole(self) == whole(other))
            && (self.postal_code.is_empty()
                || other.postal_code.is_empty()
                || comparable(&self.postal_code) == comparable(&other.postal_code))
    }

    /// Whether every part `other` has, this one has the same.
    fn covers(&self, other: &Address) -> bool {
        self.parts()
            .iter()
            .zip(other.parts())
            .all(|(kept, given)| given.trim().is_empty() || comparable(kept) == comparable(given))
    }

    /// This address, with the parts `newer` has in place of its own. A part
    /// written another way, such as a street in one line, stays as it was.
    fn merged(&self, newer: &Address) -> Address {
        let mut merged = self.clone();
        for (kept, given) in merged.parts_mut().into_iter().zip(newer.parts()) {
            if !given.trim().is_empty() && comparable(kept) != comparable(given) {
                kept.clone_from(given);
            }
        }
        merged
    }
}

/// Text as letters and digits alone, in small letters: two ways of writing
/// the same street read as one.
fn comparable(text: &str) -> String {
    text.chars()
        .filter(|character| character.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct SavedAddress {
    pub id: EntryId,
    pub address: Address,
    /// When it was saved, and last changed, in seconds since 1970.
    pub created: u64,
    pub changed: u64,
}

/// A payment card: its number, the name on it and when it expires. Its
/// security code is never part of it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Card {
    pub name: String,
    pub number: CardNumber,
    pub expiry: Option<Expiry>,
}

impl Card {
    /// What the card is known by: its network and its last four digits,
    /// `Visa •••• 4242`.
    pub fn title(&self) -> String {
        format!("{} {}", self.number.network().name(), self.number.masked())
    }

    /// The name on it and when it expires, in one line.
    pub fn description(&self) -> String {
        let expires = self
            .expiry
            .map(|expiry| format!("Expires {}", expiry.short()));
        [Some(self.name.clone()), expires]
            .into_iter()
            .flatten()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" · ")
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct SavedCard {
    pub id: EntryId,
    pub card: Card,
    pub created: u64,
    pub changed: u64,
}

/// What the browser offers once a form with an address or a card was sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Offer {
    Save,
    /// To give the one saved for the same place, or the same card, what
    /// the form had that it does not.
    Update(EntryId),
    /// Nothing: it is saved as it is, or the user said never on this site.
    Nothing,
}

/// What the file holds, once decrypted.
#[derive(Default, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
struct Kept {
    addresses: Vec<SavedAddress>,
    cards: Vec<SavedCard>,
    /// The sites the user said never to offer saving an address on.
    never_addresses: BTreeSet<String>,
    /// The sites the user said never to offer saving a card on.
    never_cards: BTreeSet<String>,
    /// The id the next address or card is given.
    next_id: u64,
}

pub struct AutofillStore {
    /// Where the store is written, and the key it is sealed under. `None`
    /// for a store that writes nowhere.
    file: Option<(PathBuf, Key)>,
    kept: Kept,
    /// The store could not be opened: it refuses every change.
    unavailable: bool,
}

impl AutofillStore {
    /// Opens the store kept at `path`, with the key `keeper` keeps, which
    /// it draws and has kept the first time. A file that cannot be
    /// decrypted is set aside, never overwritten: see [`Opening`].
    pub fn open(path: &Path, keeper: &dyn KeyKeeper) -> (Self, Opening) {
        let (key, kept, opening) = sealed::read::<Kept>(path, HEADER, keeper);
        if let Opening::Unavailable(why) = &opening {
            log::error!("the addresses and cards are not available: {why}");
        }
        let store = Self {
            unavailable: key.is_none(),
            file: key.map(|key| (path.to_path_buf(), key)),
            kept,
        };
        (store, opening)
    }

    /// A store that keeps what it is given in memory alone.
    pub fn in_memory() -> Self {
        Self {
            file: None,
            kept: Kept::default(),
            unavailable: false,
        }
    }

    /// Whether the store can be changed: it opened, or keeps to memory.
    pub fn is_available(&self) -> bool {
        !self.unavailable
    }

    /// Writes the store to its file, in one step: a crash while writing
    /// leaves the file before, never half of the new one.
    fn write(&self) -> Result<()> {
        if self.unavailable {
            bail!("the addresses and cards are not available");
        }
        let Some((path, key)) = &self.file else {
            return Ok(());
        };
        let plain = zeroize::Zeroizing::new(serde_json::to_vec(&self.kept)?);
        let sealed = sealed::seal(key, HEADER, &plain)?;
        crate::store::write_whole(path, &sealed)
            .with_context(|| format!("writing the addresses and cards to {}", path.display()))
    }

    fn next_id(&mut self) -> EntryId {
        let past = self
            .kept
            .addresses
            .iter()
            .map(|address| address.id.0 + 1)
            .chain(self.kept.cards.iter().map(|card| card.id.0 + 1))
            .max();
        let id = self.kept.next_id.max(past.unwrap_or(0));
        self.kept.next_id = id + 1;
        EntryId(id)
    }

    /// The saved addresses, in the order they were saved.
    pub fn addresses(&self) -> &[SavedAddress] {
        &self.kept.addresses
    }

    /// The saved cards, in the order they were saved.
    pub fn cards(&self) -> &[SavedCard] {
        &self.kept.cards
    }

    pub fn address(&self, id: EntryId) -> Option<&SavedAddress> {
        self.kept.addresses.iter().find(|saved| saved.id == id)
    }

    pub fn card(&self, id: EntryId) -> Option<&SavedCard> {
        self.kept.cards.iter().find(|saved| saved.id == id)
    }

    pub fn is_empty(&self) -> bool {
        self.kept.addresses.is_empty() && self.kept.cards.is_empty()
    }

    /// What to offer the user who sent `address` in a form of `site`.
    pub fn offer_address(&self, address: &Address, site: &str) -> Offer {
        if self.unavailable || address.is_empty() || self.is_never(Kind::Address, site) {
            return Offer::Nothing;
        }
        let saved = self.kept.addresses.iter();
        if saved.clone().any(|saved| saved.address.covers(address)) {
            return Offer::Nothing;
        }
        match saved
            .clone()
            .find(|saved| saved.address.same_place(address))
        {
            Some(saved) => Offer::Update(saved.id),
            None => Offer::Save,
        }
    }

    /// What to offer the user who sent `card` in a form of `site`.
    pub fn offer_card(&self, card: &Card, site: &str) -> Offer {
        if self.unavailable || self.is_never(Kind::Card, site) {
            return Offer::Nothing;
        }
        match self
            .kept
            .cards
            .iter()
            .find(|saved| saved.card.number == card.number)
        {
            Some(saved) => {
                let newer_expiry = card.expiry.is_some() && card.expiry != saved.card.expiry;
                let newer_name = !card.name.trim().is_empty() && card.name != saved.card.name;
                if newer_expiry || newer_name {
                    Offer::Update(saved.id)
                } else {
                    Offer::Nothing
                }
            }
            None => Offer::Save,
        }
    }

    /// Saves `address`, or, for `update`, gives the one saved under that id
    /// the parts it has. `now` is in seconds since 1970.
    pub fn save_address(
        &mut self,
        address: Address,
        update: Option<EntryId>,
        now: u64,
    ) -> Result<EntryId> {
        let address = address.tidied();
        if address.is_empty() {
            bail!("an empty address is not saved");
        }
        if let Some(saved) =
            update.and_then(|id| self.kept.addresses.iter_mut().find(|saved| saved.id == id))
        {
            saved.address = saved.address.merged(&address);
            saved.changed = now;
            let id = saved.id;
            self.write()?;
            return Ok(id);
        }
        let id = self.next_id();
        self.kept.addresses.push(SavedAddress {
            id,
            address,
            created: now,
            changed: now,
        });
        self.write()?;
        Ok(id)
    }

    /// Saves the addresses another browser kept, those not saved already,
    /// at once. How many were saved.
    pub fn take_in_addresses(&mut self, addresses: Vec<Address>, now: u64) -> Result<usize> {
        let before = self.kept.addresses.len();
        for address in addresses {
            let address = address.tidied();
            let saved = self
                .kept
                .addresses
                .iter()
                .any(|saved| saved.address == address);
            if address.is_empty() || saved {
                continue;
            }
            let id = self.next_id();
            self.kept.addresses.push(SavedAddress {
                id,
                address,
                created: now,
                changed: now,
            });
        }
        let added = self.kept.addresses.len() - before;
        if added > 0
            && let Err(error) = self.write()
        {
            self.kept.addresses.truncate(before);
            return Err(error);
        }
        Ok(added)
    }

    /// Puts `address` in place of the one saved under `id`, as the user
    /// edited it. `false` when there is none.
    pub fn replace_address(&mut self, id: EntryId, address: Address, now: u64) -> Result<bool> {
        let address = address.tidied();
        if address.is_empty() {
            bail!("an empty address is not saved");
        }
        let Some(saved) = self.kept.addresses.iter_mut().find(|saved| saved.id == id) else {
            return Ok(false);
        };
        saved.address = address;
        saved.changed = now;
        self.write()?;
        Ok(true)
    }

    pub fn remove_address(&mut self, id: EntryId) -> Result<bool> {
        let before = self.kept.addresses.len();
        self.kept.addresses.retain(|saved| saved.id != id);
        if self.kept.addresses.len() == before {
            return Ok(false);
        }
        self.write()?;
        Ok(true)
    }

    /// Saves `card`, or, for `update`, gives the one saved under that id
    /// its name and expiry when it has them.
    pub fn save_card(&mut self, card: Card, update: Option<EntryId>, now: u64) -> Result<EntryId> {
        if let Some(saved) =
            update.and_then(|id| self.kept.cards.iter_mut().find(|saved| saved.id == id))
        {
            if !card.name.trim().is_empty() {
                saved.card.name = card.name.trim().to_string();
            }
            if card.expiry.is_some() {
                saved.card.expiry = card.expiry;
            }
            saved.changed = now;
            let id = saved.id;
            self.write()?;
            return Ok(id);
        }
        if let Some(saved) = self
            .kept
            .cards
            .iter()
            .find(|saved| saved.card.number == card.number)
        {
            return Ok(saved.id);
        }
        let id = self.next_id();
        self.kept.cards.push(SavedCard {
            id,
            card: Card {
                name: card.name.trim().to_string(),
                ..card
            },
            created: now,
            changed: now,
        });
        self.write()?;
        Ok(id)
    }

    /// Puts `card` in place of the one saved under `id`, as the user edited
    /// it. `false` when there is none, or another card has its number.
    pub fn replace_card(&mut self, id: EntryId, card: Card, now: u64) -> Result<bool> {
        let taken = self
            .kept
            .cards
            .iter()
            .any(|saved| saved.id != id && saved.card.number == card.number);
        let Some(saved) = self.kept.cards.iter_mut().find(|saved| saved.id == id) else {
            return Ok(false);
        };
        if taken {
            return Ok(false);
        }
        saved.card = Card {
            name: card.name.trim().to_string(),
            ..card
        };
        saved.changed = now;
        self.write()?;
        Ok(true)
    }

    pub fn remove_card(&mut self, id: EntryId) -> Result<bool> {
        let before = self.kept.cards.len();
        self.kept.cards.retain(|saved| saved.id != id);
        if self.kept.cards.len() == before {
            return Ok(false);
        }
        self.write()?;
        Ok(true)
    }

    fn never(&self, kind: Kind) -> &BTreeSet<String> {
        match kind {
            Kind::Address => &self.kept.never_addresses,
            Kind::Card => &self.kept.never_cards,
        }
    }

    /// Whether the user said never to offer saving a `kind` on `site`.
    pub fn is_never(&self, kind: Kind, site: &str) -> bool {
        self.never(kind).contains(site)
    }

    /// The sites the user said never to offer saving a `kind` on, in order.
    pub fn never_saved(&self, kind: Kind) -> impl Iterator<Item = &str> {
        self.never(kind).iter().map(String::as_str)
    }

    /// Never offer saving a `kind` on `site` again, or offer it again.
    pub fn set_never(&mut self, kind: Kind, site: &str, never: bool) -> Result<()> {
        let sites = match kind {
            Kind::Address => &mut self.kept.never_addresses,
            Kind::Card => &mut self.kept.never_cards,
        };
        let changed = if never {
            sites.insert(site.to_string())
        } else {
            sites.remove(site)
        };
        if changed {
            self.write()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod fixtures;
#[cfg(test)]
mod tests;
