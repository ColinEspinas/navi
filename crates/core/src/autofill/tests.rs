use super::{
    classify::Field,
    fill::{Fill, Form, sent},
    fixtures::*,
    *,
};
use crate::sealed::tests::MemoryKeeper;
use std::fs;

const TEST_CARD: &str = "4242 4242 4242 4242";

fn ada() -> Address {
    Address {
        name: "Ada Lovelace".into(),
        organization: "Analytical Engines".into(),
        street: "12 St James's Square\nFlat 3".into(),
        city: "London".into(),
        region: "Greater London".into(),
        postal_code: "SW1Y 4JH".into(),
        country: "United Kingdom".into(),
        phone: "+44 20 7946 0000".into(),
        email: "ada@example.com".into(),
    }
}

fn test_card() -> Card {
    Card {
        name: "Ada Lovelace".into(),
        number: CardNumber::parse(TEST_CARD).expect("the test card"),
        expiry: Expiry::new(4, 2028),
    }
}

/// What a fill puts in each field, by index, the first value of each.
fn first_values(fills: &[Fill]) -> Vec<(usize, &str)> {
    fills
        .iter()
        .map(|fill| (fill.index, fill.values[0].as_str()))
        .collect()
}

#[test]
fn what_is_saved_is_read_back_and_the_file_reveals_nothing() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join(FILE);
    let keeper = MemoryKeeper::default();
    let (mut store, opening) = AutofillStore::open(&path, &keeper);
    assert_eq!(opening, Opening::Opened);
    let address = store.save_address(ada(), None, 10)?;
    let card = store.save_card(test_card(), None, 10)?;
    drop(store);

    let file = fs::read(&path)?;
    for secret in ["4242424242424242", "Lovelace", "London", "SW1Y"] {
        assert!(
            !file
                .windows(secret.len())
                .any(|part| part == secret.as_bytes()),
            "{secret} is in the file as it is"
        );
    }

    let (store, opening) = AutofillStore::open(&path, &keeper);
    assert_eq!(opening, Opening::Opened);
    assert_eq!(
        store.address(address).map(|saved| &saved.address),
        Some(&ada())
    );
    assert_eq!(
        store.card(card).map(|saved| &saved.card),
        Some(&test_card())
    );
    Ok(())
}

#[test]
fn a_store_whose_key_the_system_does_not_give_changes_nothing() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let keeper = MemoryKeeper {
        fails: true,
        ..MemoryKeeper::default()
    };
    let (mut store, opening) = AutofillStore::open(&directory.path().join(FILE), &keeper);
    assert!(matches!(opening, Opening::Unavailable(_)));
    assert!(!store.is_available());
    assert!(store.save_address(ada(), None, 1).is_err());
    assert_eq!(
        store.offer_card(&test_card(), "shop.example"),
        Offer::Nothing
    );
    Ok(())
}

#[test]
fn a_card_is_shown_by_its_network_and_last_digits() {
    let card = test_card();
    assert_eq!(card.title(), "Visa •••• 4242");
    assert_eq!(card.description(), "Ada Lovelace · Expires 04/28");
    assert!(!card.title().contains("4242 4242"));
    assert!(!format!("{card:?}").contains("4242"));
}

#[test]
fn an_address_is_offered_once_and_updated_with_what_it_lacked() -> Result<()> {
    let mut store = AutofillStore::in_memory();
    assert_eq!(store.offer_address(&ada(), "shop.example"), Offer::Save);
    let id = store.save_address(ada(), None, 1)?;
    assert_eq!(store.offer_address(&ada(), "shop.example"), Offer::Nothing);

    // Less of the same address: nothing new.
    let less = Address {
        organization: String::new(),
        phone: String::new(),
        ..ada()
    };
    assert_eq!(store.offer_address(&less, "shop.example"), Offer::Nothing);

    // The same place with another phone: an update.
    let moved_phone = Address {
        phone: "+44 20 7946 0001".into(),
        ..ada()
    };
    assert_eq!(
        store.offer_address(&moved_phone, "shop.example"),
        Offer::Update(id)
    );
    store.save_address(moved_phone, Some(id), 2)?;
    let saved = store.address(id).expect("still saved");
    assert_eq!(saved.address.phone, "+44 20 7946 0001");
    assert_eq!(saved.address.organization, "Analytical Engines");
    assert_eq!(saved.changed, 2);

    // The same street in one line, as a form with one field for it has it:
    // the same place, and the lines it was saved in stay.
    let one_line = Address {
        street: "12 St James's Square, Flat 3".into(),
        email: "ada@lovelace.example".into(),
        ..Address::default()
    };
    assert_eq!(
        store.offer_address(&one_line, "shop.example"),
        Offer::Update(id)
    );
    store.save_address(one_line, Some(id), 3)?;
    let saved = store.address(id).expect("still saved");
    assert_eq!(saved.address.street, "12 St James's Square\nFlat 3");
    assert_eq!(saved.address.email, "ada@lovelace.example");

    // Another place altogether.
    let elsewhere = Address {
        street: "1 Rue de Rivoli".into(),
        postal_code: "75001".into(),
        city: "Paris".into(),
        ..Address::default()
    };
    assert_eq!(store.offer_address(&elsewhere, "shop.example"), Offer::Save);
    Ok(())
}

#[test]
fn a_card_is_offered_once_and_updated_when_it_expires_later() -> Result<()> {
    let mut store = AutofillStore::in_memory();
    assert_eq!(store.offer_card(&test_card(), "shop.example"), Offer::Save);
    let id = store.save_card(test_card(), None, 1)?;
    assert_eq!(
        store.offer_card(&test_card(), "shop.example"),
        Offer::Nothing
    );
    let renewed = Card {
        expiry: Expiry::new(4, 2031),
        ..test_card()
    };
    assert_eq!(
        store.offer_card(&renewed, "shop.example"),
        Offer::Update(id)
    );
    store.save_card(renewed, Some(id), 2)?;
    assert_eq!(
        store.card(id).and_then(|saved| saved.card.expiry),
        Expiry::new(4, 2031)
    );
    // Saved twice, kept once.
    assert_eq!(store.save_card(test_card(), None, 3)?, id);
    assert_eq!(store.cards().len(), 1);
    Ok(())
}

#[test]
fn never_for_a_site_holds_for_its_kind_alone() -> Result<()> {
    let mut store = AutofillStore::in_memory();
    store.set_never(Kind::Card, "shop.example", true)?;
    assert_eq!(
        store.offer_card(&test_card(), "shop.example"),
        Offer::Nothing
    );
    assert_eq!(store.offer_card(&test_card(), "other.example"), Offer::Save);
    assert_eq!(store.offer_address(&ada(), "shop.example"), Offer::Save);
    assert_eq!(
        store.never_saved(Kind::Card).collect::<Vec<_>>(),
        ["shop.example"]
    );
    store.set_never(Kind::Card, "shop.example", false)?;
    assert_eq!(store.offer_card(&test_card(), "shop.example"), Offer::Save);
    Ok(())
}

#[test]
fn an_edit_replaces_and_a_delete_removes() -> Result<()> {
    let mut store = AutofillStore::in_memory();
    let address = store.save_address(ada(), None, 1)?;
    let edited = Address {
        city: "Cambridge".into(),
        phone: String::new(),
        ..ada()
    };
    assert!(store.replace_address(address, edited.clone(), 2)?);
    assert_eq!(
        store.address(address).map(|saved| &saved.address),
        Some(&edited)
    );
    assert!(
        store
            .replace_address(address, Address::default(), 3)
            .is_err()
    );

    let card = store.save_card(test_card(), None, 1)?;
    let other = store.save_card(
        Card {
            number: CardNumber::parse("5555 5555 5555 4444").expect("a test card"),
            ..test_card()
        },
        None,
        1,
    )?;
    // Another card has that number.
    assert!(!store.replace_card(other, test_card(), 2)?);
    assert!(store.remove_card(card)?);
    assert!(!store.remove_card(card)?);
    assert!(store.remove_address(address)?);
    assert_eq!(store.cards().len(), 1);
    assert!(store.addresses().is_empty());
    Ok(())
}

#[test]
fn an_address_fills_a_named_checkout() {
    let form = Form::new(declared_checkout());
    assert_eq!(form.kind_at(5), Some((Kind::Address, 0)));
    assert_eq!(
        first_values(&form.address_fills(0, &ada())),
        [
            (0, "ada@example.com"),
            (1, "United Kingdom"),
            (2, "Ada"),
            (3, "Lovelace"),
            (4, "Analytical Engines"),
            (5, "12 St James's Square"),
            (6, "Flat 3"),
            (7, "London"),
            (8, "Greater London"),
            (9, "SW1Y 4JH"),
            (10, "+44 20 7946 0000"),
        ]
    );
}

#[test]
fn the_street_goes_on_one_line_where_the_form_has_one() {
    let form = Form::new(vec![
        field("text", "name", "n", "Name"),
        field("text", "address-line1", "a", "Address"),
        field("text", "postal-code", "z", "ZIP"),
        field("textarea", "street-address", "s", "Street"),
    ]);
    let fills = form.address_fills(0, &ada());
    assert_eq!(
        first_values(&fills),
        [
            (0, "Ada Lovelace"),
            (1, "12 St James's Square, Flat 3"),
            (2, "SW1Y 4JH"),
            (3, "12 St James's Square\nFlat 3"),
        ]
    );
}

#[test]
fn a_card_fills_its_form_and_never_the_code() {
    let form = Form::new(guessed_card());
    assert_eq!(form.kind_at(0), Some((Kind::Card, 0)));
    // The security code is no field to fill from.
    assert_eq!(form.kind_at(2), None);
    assert_eq!(
        first_values(&form.card_fills(0, &test_card())),
        [(0, "4242424242424242"), (1, "04 / 28"), (3, "Ada Lovelace")]
    );

    let form = Form::new(card_with_lists());
    let fills = form.card_fills(0, &test_card());
    assert_eq!(
        fills.iter().map(|fill| fill.index).collect::<Vec<_>>(),
        [0, 1, 2, 3]
    );
    assert_eq!(fills[2].values, ["04", "4", "April"]);
    assert_eq!(fills[3].values, ["2028", "28"]);
}

#[test]
fn a_short_year_field_gets_two_digits() {
    let mut year = field("text", "cc-exp-year", "y", "Year");
    year.max_length = Some(2);
    let form = Form::new(vec![field("text", "cc-number", "n", "Number"), year]);
    assert_eq!(form.card_fills(0, &test_card())[1].values[0], "28");
}

#[test]
fn a_sent_checkout_gives_its_address_and_card_without_the_code() {
    let mut fields: Vec<(Field, String)> = guessed_checkout()
        .into_iter()
        .zip([
            "Ada",
            "Lovelace",
            "",
            "United Kingdom",
            "12 St James's Square",
            "Flat 3",
            "London",
            "Greater London",
            "SW1Y 4JH",
            "+44 20 7946 0000",
            "ada@example.com",
            "Leave at the door",
        ])
        .map(|(field, value)| (field, value.to_string()))
        .collect();
    fields.extend(
        guessed_card()
            .into_iter()
            .zip([TEST_CARD, "04 / 28", "123", "Ada Lovelace", "SW1Y 4JH"])
            .map(|(field, value)| (field, value.to_string())),
    );
    let sent = sent(fields);
    assert_eq!(
        sent.address,
        Some(Address {
            organization: String::new(),
            ..ada()
        })
    );
    assert_eq!(sent.card, Some(test_card()));
}

#[test]
fn a_sent_form_without_a_street_or_a_real_number_gives_nothing() {
    let fields = newsletter()
        .into_iter()
        .zip(["Ada", "ada@example.com"])
        .map(|(field, value)| (field, value.to_string()))
        .collect();
    assert_eq!(sent(fields), fill::Sent::default());
    let fields = guessed_card()
        .into_iter()
        .zip(["4242 4242 4242 4241", "04/28", "123", "Ada", ""])
        .map(|(field, value)| (field, value.to_string()))
        .collect();
    assert_eq!(sent(fields).card, None);
}

#[test]
fn an_address_is_titled_by_its_name_and_described_by_its_place() {
    assert_eq!(ada().title(), "Ada Lovelace");
    assert_eq!(ada().description(), "12 St James's Square, SW1Y 4JH London");
    let street_only = Address {
        street: "1 Rue de Rivoli".into(),
        city: "Paris".into(),
        ..Address::default()
    };
    assert_eq!(street_only.title(), "1 Rue de Rivoli");
    assert_eq!(street_only.description(), "Paris");
}

#[test]
fn addresses_another_browser_kept_are_saved_once() -> Result<()> {
    let mut store = AutofillStore::in_memory();
    let home = Address {
        name: "Ada Lovelace".into(),
        city: "Paris".into(),
        ..Address::default()
    };
    store.save_address(home.clone(), None, 1)?;
    let work = Address {
        name: "Ada Lovelace".into(),
        organization: "Analytical".into(),
        ..Address::default()
    };
    let added = store.take_in_addresses(vec![home, work.clone(), work, Address::default()], 2)?;
    assert_eq!(added, 1);
    assert_eq!(store.addresses().len(), 2);
    Ok(())
}
