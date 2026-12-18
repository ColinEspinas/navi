//! The addresses and cards of the browser, as its windows use them: the
//! store of the profile, opened with the key the system keeps (see
//! [`browser_core::autofill`]). Every change goes through here, and every
//! window and page hears it.
//!
//! Mods never reach any of it: nothing here is given to them.

pub mod key_keeper;

use anyhow::Result;
use browser_core::{
    autofill::{Address, AutofillStore, Card, EntryId, FILE, Kind},
    sealed::Opening,
    store::seconds_now,
};
use gpui::Context;
use key_keeper::SystemKeeper;
use std::path::Path;

pub struct Autofill {
    store: AutofillStore,
    /// How the store stood when it was opened: its page says when its file
    /// was set aside, or when it could not be opened.
    opening: Opening,
}

impl Autofill {
    /// Opens the store of the profile in `profile`.
    pub fn open(profile: &Path, for_trying: bool) -> Self {
        let keeper = SystemKeeper::new(profile, for_trying);
        let (store, opening) = AutofillStore::open(&profile.join(FILE), &keeper);
        match &opening {
            Opening::Opened => log::info!(
                "the autofill store holds {} addresses and {} cards",
                store.addresses().len(),
                store.cards().len()
            ),
            Opening::SetAside { kept_at, why } => log::error!(
                "the addresses and cards could not be read ({why}): the file was kept at {} and a new one started",
                kept_at.display()
            ),
            Opening::Unavailable(_) => {}
        }
        Self { store, opening }
    }

    pub fn store(&self) -> &AutofillStore {
        &self.store
    }

    pub fn opening(&self) -> &Opening {
        &self.opening
    }

    /// Saves an address a form held, or gives the one saved for the same
    /// place what it lacked.
    pub fn save_address(
        &mut self,
        address: Address,
        update: Option<EntryId>,
        cx: &mut Context<Self>,
    ) -> Result<EntryId> {
        let saved = self.store.save_address(address, update, seconds_now());
        cx.notify();
        saved
    }

    /// Saves the addresses another browser kept, those not saved already.
    /// How many were saved: none when they couldn't be.
    pub fn take_in_addresses(&mut self, addresses: Vec<Address>, cx: &mut Context<Self>) -> usize {
        if addresses.is_empty() {
            return 0;
        }
        let saved = self
            .store
            .take_in_addresses(addresses, seconds_now())
            .unwrap_or_else(|error| {
                log::error!("the addresses imported were not saved: {error:#}");
                0
            });
        cx.notify();
        saved
    }

    pub fn replace_address(
        &mut self,
        id: EntryId,
        address: Address,
        cx: &mut Context<Self>,
    ) -> Result<bool> {
        let replaced = self.store.replace_address(id, address, seconds_now());
        cx.notify();
        replaced
    }

    pub fn save_card(
        &mut self,
        card: Card,
        update: Option<EntryId>,
        cx: &mut Context<Self>,
    ) -> Result<EntryId> {
        let saved = self.store.save_card(card, update, seconds_now());
        cx.notify();
        saved
    }

    pub fn replace_card(
        &mut self,
        id: EntryId,
        card: Card,
        cx: &mut Context<Self>,
    ) -> Result<bool> {
        let replaced = self.store.replace_card(id, card, seconds_now());
        cx.notify();
        replaced
    }

    pub fn remove(&mut self, kind: Kind, id: EntryId, cx: &mut Context<Self>) -> Result<bool> {
        let removed = match kind {
            Kind::Address => self.store.remove_address(id),
            Kind::Card => self.store.remove_card(id),
        };
        cx.notify();
        removed
    }

    pub fn set_never(
        &mut self,
        kind: Kind,
        site: &str,
        never: bool,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let set = self.store.set_never(kind, site, never);
        cx.notify();
        set
    }
}
