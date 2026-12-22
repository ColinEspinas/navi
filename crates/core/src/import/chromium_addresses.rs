//! The addresses a browser made on Chromium keeps for filling forms, in its
//! database `Web Data`: a row of `addresses` for each, and a row of
//! `address_type_tokens` for each of its parts, named by the number
//! Chromium gives that kind of field. Versions before Chrome 125 kept them
//! in `local_addresses` and `local_addresses_type_tokens`, alike.
//!
//! The cards it keeps are not read: their numbers are encrypted with a key
//! only that browser may use.

use super::sqlite::Copy;
use crate::autofill::Address;
use anyhow::Result;
use std::{collections::HashMap, path::Path};

/// Chromium's numbers for the kinds of field read here.
mod field {
    pub const FIRST_NAME: i64 = 3;
    pub const MIDDLE_NAME: i64 = 4;
    pub const LAST_NAME: i64 = 5;
    pub const FULL_NAME: i64 = 7;
    pub const EMAIL: i64 = 9;
    pub const PHONE: i64 = 14;
    pub const LINE_1: i64 = 30;
    pub const LINE_2: i64 = 31;
    pub const CITY: i64 = 33;
    pub const REGION: i64 = 34;
    pub const POSTAL_CODE: i64 = 35;
    pub const COUNTRY: i64 = 36;
    pub const ORGANIZATION: i64 = 60;
    pub const STREET: i64 = 77;
}

/// The addresses of the database at `path`, the one used last first.
pub(super) fn addresses(path: &Path) -> Result<Vec<Address>> {
    let copy = Copy::of(path)?;
    let connection = copy.connection();
    let has = |table: &str| {
        connection
            .query_row(
                "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1",
                [table],
                |_| Ok(()),
            )
            .is_ok()
    };
    let (addresses, tokens) = if has("addresses") {
        ("addresses", "address_type_tokens")
    } else if has("local_addresses") {
        ("local_addresses", "local_addresses_type_tokens")
    } else {
        return Ok(Vec::new());
    };
    let mut parts: HashMap<String, HashMap<i64, String>> = HashMap::new();
    let mut query = connection.prepare(&format!("SELECT guid, type, value FROM {tokens}"))?;
    let rows = query.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, i64>(1)?,
            row.get::<_, Option<String>>(2)?.unwrap_or_default(),
        ))
    })?;
    for row in rows {
        let (guid, kind, value) = row?;
        parts.entry(guid).or_default().insert(kind, value);
    }
    let mut query = connection.prepare(&format!(
        "SELECT guid FROM {addresses} ORDER BY use_date DESC"
    ))?;
    let guids = query.query_map([], |row| row.get::<_, String>(0))?;
    let mut read = Vec::new();
    for guid in guids {
        let Some(parts) = parts.get(&guid?) else {
            continue;
        };
        let address = address_of(parts).tidied();
        if !address.is_empty() {
            read.push(address);
        }
    }
    Ok(read)
}

/// The address the parts Chromium keeps make.
fn address_of(parts: &HashMap<i64, String>) -> Address {
    let part = |kind: i64| parts.get(&kind).map(|value| value.trim()).unwrap_or("");
    let joined = |kinds: &[i64], between: &str| {
        kinds
            .iter()
            .map(|kind| part(*kind))
            .filter(|value| !value.is_empty())
            .collect::<Vec<_>>()
            .join(between)
    };
    let name = match part(field::FULL_NAME) {
        "" => joined(
            &[field::FIRST_NAME, field::MIDDLE_NAME, field::LAST_NAME],
            " ",
        ),
        name => name.to_string(),
    };
    let street = match part(field::STREET) {
        "" => joined(&[field::LINE_1, field::LINE_2], "\n"),
        street => street.to_string(),
    };
    Address {
        name,
        organization: part(field::ORGANIZATION).into(),
        street,
        city: part(field::CITY).into(),
        region: part(field::REGION).into(),
        postal_code: part(field::POSTAL_CODE).into(),
        country: part(field::COUNTRY).into(),
        phone: part(field::PHONE).into(),
        email: part(field::EMAIL).into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;

    #[test]
    fn the_addresses_are_read_from_their_parts_the_one_used_last_first() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("Web Data");
        let database = Connection::open(&path)?;
        database.execute_batch(
            "CREATE TABLE addresses (guid VARCHAR PRIMARY KEY, use_count INTEGER, use_date INTEGER);
             CREATE TABLE address_type_tokens (guid VARCHAR, type INTEGER, value VARCHAR);
             INSERT INTO addresses VALUES ('home', 3, 10), ('work', 1, 20), ('empty', 0, 30);
             INSERT INTO address_type_tokens VALUES
                ('home', 7, 'Ada Lovelace'), ('home', 77, '12 Rue de la Paix\nApt 3'),
                ('home', 33, 'Paris'), ('home', 35, '75002'), ('home', 36, 'FR'),
                ('home', 14, '+33 1 23 45 67 89'), ('home', 9, 'ada@example.com'),
                ('work', 3, 'Ada'), ('work', 5, 'Lovelace'), ('work', 60, 'Analytical'),
                ('work', 30, '1 Main St'), ('work', 31, 'Floor 2'), ('work', 34, 'CA'),
                ('empty', 7, '  ');",
        )?;
        drop(database);
        let read = addresses(&path)?;
        assert_eq!(read.len(), 2);
        assert_eq!(read[0].name, "Ada Lovelace");
        assert_eq!(read[0].organization, "Analytical");
        assert_eq!(read[0].street, "1 Main St\nFloor 2");
        assert_eq!(read[0].region, "CA");
        assert_eq!(
            read[1],
            Address {
                name: "Ada Lovelace".into(),
                street: "12 Rue de la Paix\nApt 3".into(),
                city: "Paris".into(),
                postal_code: "75002".into(),
                country: "FR".into(),
                phone: "+33 1 23 45 67 89".into(),
                email: "ada@example.com".into(),
                ..Address::default()
            }
        );
        Ok(())
    }

    #[test]
    fn a_database_without_addresses_has_none() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("Web Data");
        Connection::open(&path)?.execute_batch("CREATE TABLE meta (key TEXT);")?;
        assert!(addresses(&path)?.is_empty());
        Ok(())
    }
}
