//! Forms as real sites write them, for the tests: the fields each describes,
//! as the page script reads them.

use super::classify::Field;

/// A field of `kind` with an `autocomplete` attribute, a name and a label.
pub fn field(kind: &str, autocomplete: &str, name: &str, label: &str) -> Field {
    Field {
        kind: kind.into(),
        autocomplete: autocomplete.into(),
        name: name.into(),
        id: name.into(),
        label: label.into(),
        ..Field::default()
    }
}

/// `field`, with a placeholder.
pub fn with_placeholder(mut field: Field, placeholder: &str) -> Field {
    field.placeholder = placeholder.into();
    field
}

/// A checkout that names every field with `autocomplete`, as Shopify's
/// does: the shipping address, then the contact.
pub fn declared_checkout() -> Vec<Field> {
    vec![
        field("email", "shipping email", "email", "Email"),
        field(
            "select",
            "shipping country",
            "countryCode",
            "Country/Region",
        ),
        field(
            "text",
            "shipping given-name",
            "firstName",
            "First name (optional)",
        ),
        field("text", "shipping family-name", "lastName", "Last name"),
        field(
            "text",
            "shipping organization",
            "company",
            "Company (optional)",
        ),
        field("text", "shipping address-line1", "address1", "Address"),
        field(
            "text",
            "shipping address-line2",
            "address2",
            "Apartment, suite, etc.",
        ),
        field("text", "shipping address-level2", "city", "City"),
        field("select", "shipping address-level1", "zone", "State"),
        field("text", "shipping postal-code", "postalCode", "ZIP code"),
        field("tel", "shipping tel", "phone", "Phone"),
    ]
}

/// A checkout that says nothing with `autocomplete`, as WooCommerce's
/// billing form: names, ids and labels alone.
pub fn guessed_checkout() -> Vec<Field> {
    vec![
        field("text", "", "billing_first_name", "First name"),
        field("text", "", "billing_last_name", "Last name"),
        field("text", "", "billing_company", "Company name (optional)"),
        field("select", "", "billing_country", "Country / Region"),
        with_placeholder(
            field("text", "", "billing_address_1", "Street address"),
            "House number and street name",
        ),
        with_placeholder(
            field("text", "", "billing_address_2", ""),
            "Apartment, suite, unit, etc. (optional)",
        ),
        field("text", "", "billing_city", "Town / City"),
        field("select", "", "billing_state", "State / County"),
        field("text", "", "billing_postcode", "Postcode / ZIP"),
        field("tel", "", "billing_phone", "Phone"),
        field("email", "", "billing_email", "Email address"),
        field("textarea", "", "order_comments", "Order notes (optional)"),
    ]
}

/// A form of payment with no `autocomplete`, its expiry in one field, as
/// many card forms have it.
pub fn guessed_card() -> Vec<Field> {
    vec![
        with_placeholder(
            field("text", "off", "cardnumber", "Card number"),
            "1234 1234 1234 1234",
        ),
        with_placeholder(field("text", "off", "exp-date", "Expiration"), "MM / YY"),
        with_placeholder(field("text", "off", "cvc", "CVC"), "CVC"),
        field("text", "", "cardholder-name", "Name on card"),
        field("text", "", "billingPostalCode", "ZIP"),
    ]
}

/// A form of payment with lists for the month and the year of expiry.
pub fn card_with_lists() -> Vec<Field> {
    vec![
        field("text", "cc-name", "ccname", "Name on card"),
        field("text", "cc-number", "ccnumber", "Card number"),
        field("select", "", "expMonth", "Expiration month"),
        field("select", "", "expYear", "Expiration year"),
        field("text", "", "securityCode", "Security code"),
    ]
}

/// A form to sign in: a name and a password, which the script does not
/// describe.
pub fn sign_in() -> Vec<Field> {
    vec![field("email", "username", "login", "Email or username")]
}

/// A form to sign in whose name field the page named an email.
pub fn sign_in_with_email() -> Vec<Field> {
    vec![field("email", "email", "email", "Email")]
}

/// A newsletter: a name and an email, which are not enough of an address.
pub fn newsletter() -> Vec<Field> {
    vec![
        field("text", "", "name", "Your name"),
        field("email", "", "email", "Email"),
    ]
}

/// A form with a shipping address and a billing address, named apart.
pub fn two_addresses() -> Vec<Field> {
    vec![
        field("text", "section-ship name", "ship_name", "Name"),
        field(
            "text",
            "section-ship street-address",
            "ship_street",
            "Street",
        ),
        field("text", "section-ship postal-code", "ship_zip", "ZIP"),
        field("text", "section-ship address-level2", "ship_city", "City"),
        field("text", "section-bill name", "bill_name", "Name"),
        field(
            "text",
            "section-bill street-address",
            "bill_street",
            "Street",
        ),
        field("text", "section-bill postal-code", "bill_zip", "ZIP"),
        field("text", "section-bill address-level2", "bill_city", "City"),
    ]
}

/// The same two addresses, without `autocomplete`: the second starts where
/// the name is asked again.
pub fn two_guessed_addresses() -> Vec<Field> {
    vec![
        field("text", "", "shipping_name", "Full name"),
        field("text", "", "shipping_street", "Street address"),
        field("text", "", "shipping_zip", "ZIP code"),
        field("text", "", "shipping_city", "City"),
        field("text", "", "billing_name", "Full name"),
        field("text", "", "billing_street", "Street address"),
        field("text", "", "billing_zip", "ZIP code"),
        field("text", "", "billing_city", "City"),
    ]
}

/// A French form: "Prénom" and "Nom", the address in two fields both
/// labelled "Adresse".
pub fn french() -> Vec<Field> {
    vec![
        field("text", "", "prenom", "Prénom"),
        field("text", "", "nom", "Nom"),
        field("text", "", "adresse", "Adresse"),
        field("text", "", "adresse_suite", "Adresse"),
        field("text", "", "cp", "Code postal"),
        field("text", "", "ville", "Ville"),
        field("text", "", "pays", "Pays"),
    ]
}

/// A page's search, and a coupon at checkout.
pub fn search_and_coupon() -> Vec<Field> {
    vec![
        field("search", "", "q", "Search"),
        field("text", "", "coupon_code", "Coupon code"),
        field("text", "", "gift_card_number", "Gift card number"),
    ]
}
