use super::*;
use crate::autofill::fixtures::*;
use FieldType::*;

/// The type read for each field, `None` where none is.
fn types(fields: &[Field]) -> Vec<Option<FieldType>> {
    classify(fields)
        .into_iter()
        .map(|classified| classified.map(|classified| classified.field_type))
        .collect()
}

fn sections(fields: &[Field]) -> Vec<Option<usize>> {
    classify(fields)
        .into_iter()
        .map(|classified| classified.map(|classified| classified.section))
        .collect()
}

#[test]
fn a_checkout_that_names_its_fields_is_read_by_their_names() {
    assert_eq!(
        types(&declared_checkout()),
        [
            Some(Email),
            Some(Country),
            Some(GivenName),
            Some(FamilyName),
            Some(Organization),
            Some(AddressLine1),
            Some(AddressLine2),
            Some(City),
            Some(Region),
            Some(PostalCode),
            Some(Phone),
        ]
    );
    assert!(
        classify(&declared_checkout())
            .iter()
            .flatten()
            .all(|field| field.declared)
    );
}

#[test]
fn a_checkout_that_names_nothing_is_read_by_its_words() {
    assert_eq!(
        types(&guessed_checkout()),
        [
            Some(GivenName),
            Some(FamilyName),
            Some(Organization),
            Some(Country),
            Some(AddressLine1),
            Some(AddressLine2),
            Some(City),
            Some(Region),
            Some(PostalCode),
            Some(Phone),
            Some(Email),
            None,
        ]
    );
}

#[test]
fn a_card_form_is_read_with_its_number_and_its_code_kept_apart() {
    assert_eq!(
        types(&guessed_card()),
        [
            Some(CardNumber),
            Some(CardExpiry),
            Some(CardCode),
            Some(CardName),
            // A postal code alone is not enough of an address.
            None,
        ]
    );
    assert_eq!(
        types(&card_with_lists()),
        [
            Some(CardName),
            Some(CardNumber),
            Some(CardExpiryMonth),
            Some(CardExpiryYear),
            Some(CardCode),
        ]
    );
}

#[test]
fn a_card_s_fields_without_its_number_are_not_read() {
    let fields = vec![
        field("text", "", "expiry", "Expiry date"),
        field("text", "", "holder", "Name on card"),
    ];
    assert_eq!(types(&fields), [None, None]);
}

#[test]
fn a_sign_in_form_is_not_an_address() {
    assert_eq!(types(&sign_in()), [None]);
    assert_eq!(types(&sign_in_with_email()), [None]);
    assert_eq!(types(&newsletter()), [None, None]);
}

#[test]
fn two_fields_the_page_named_are_enough() {
    let fields = vec![
        field("text", "name", "n", "Name"),
        field("email", "email", "e", "Email"),
    ];
    assert_eq!(types(&fields), [Some(Name), Some(Email)]);
}

#[test]
fn a_search_a_coupon_or_a_gift_card_are_none_of_it() {
    assert_eq!(types(&search_and_coupon()), [None, None, None]);
    let mut fields = guessed_checkout();
    fields.extend(search_and_coupon());
    let read = types(&fields);
    assert_eq!(&read[read.len() - 3..], [None, None, None]);
}

#[test]
fn two_addresses_of_one_form_are_two_sections() {
    let named = sections(&two_addresses());
    assert_eq!(named[..4], [Some(0); 4]);
    assert_eq!(named[4..], [Some(1); 4]);
    let guessed = sections(&two_guessed_addresses());
    assert_eq!(guessed[..4], [Some(0); 4]);
    assert_eq!(guessed[4..], [Some(1); 4]);
    assert_eq!(
        types(&two_guessed_addresses())[..4],
        [Some(Name), Some(AddressLine1), Some(PostalCode), Some(City)]
    );
}

#[test]
fn a_french_form_is_read_with_its_family_name_and_second_line() {
    assert_eq!(
        types(&french()),
        [
            Some(GivenName),
            Some(FamilyName),
            Some(AddressLine1),
            Some(AddressLine2),
            Some(PostalCode),
            Some(City),
            Some(Country),
        ]
    );
}

#[test]
fn an_address_asked_over_two_fields_of_the_same_words_is_two_lines() {
    let fields = vec![
        field("text", "", "name", "Full name"),
        field("text", "", "addr_a", "Address"),
        field("text", "", "addr_b", "Address"),
        field("text", "", "town", "Town"),
    ];
    assert_eq!(
        types(&fields),
        [
            Some(Name),
            Some(AddressLine1),
            Some(AddressLine2),
            Some(City)
        ]
    );
}

#[test]
fn words_written_together_are_read_apart() {
    let words = words_of(&field("text", "", "billingAddressLine2", ""));
    assert!(words.contains("billing address line2"), "{words}");
    assert!(words_of(&field("text", "", "", "Prénom")).contains("prenom"));
}

#[test]
fn autocomplete_off_is_read_by_the_words_and_a_token_for_something_else_is_not() {
    let mut fields = guessed_checkout();
    for field in &mut fields {
        field.autocomplete = "off".into();
    }
    assert_eq!(types(&fields)[..2], [Some(GivenName), Some(FamilyName)]);
    let mut fields = guessed_checkout();
    fields[0].autocomplete = "one-time-code".into();
    assert_eq!(types(&fields)[0], None);
}
