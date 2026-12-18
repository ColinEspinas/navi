//! What Mozilla publishes for Firefox's translations, and which of it to
//! download.
//!
//! Firefox is given its translation engine and its models through Remote
//! Settings, Mozilla's service for the data its browser fetches as it runs:
//! a public listing of records for each collection, and the files they name
//! on Mozilla's CDN. The browser reads the same listings, anonymously, and
//! downloads what the user's first translation from a language needs. Each
//! record gives the SHA-256 of its file: a file that does not match is not
//! kept.
//!
//! - `translations-wasm`: the Bergamot engine, compiled to WebAssembly.
//! - `translations-models-v2`: the models, one pair of languages each, as
//!   files compressed with Zstandard, with the hash of each before and after.

use super::Pair;
use serde::Deserialize;
use sha2::{Digest, Sha256};

/// The listing of the engines.
pub const ENGINES: &str = "https://firefox.settings.services.mozilla.com/v1/buckets/main/collections/translations-wasm/records";
/// The listing of the models.
pub const MODELS: &str = "https://firefox.settings.services.mozilla.com/v1/buckets/main/collections/translations-models-v2/records";
/// Where the files the listings name are, their `location` after it.
pub const FILES: &str = "https://firefox-settings-attachments.cdn.mozilla.net/";

/// The version of the engine the browser's script for it was written for:
/// its major number must be this one. See `vendor/bergamot/`.
pub const ENGINE_MAJOR: u64 = 3;
/// The version of the models that engine runs: their major number.
pub const MODELS_MAJOR: u64 = 3;

/// The largest file a record may name: the models are tens of megabytes.
pub const LARGEST_FILE: u64 = 200 * 1024 * 1024;

/// A file a record names.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Attachment {
    /// Its SHA-256, in hexadecimal.
    pub hash: String,
    /// How many bytes it is.
    pub size: u64,
    /// Where it is, after [`FILES`].
    pub location: String,
    pub filename: String,
}

impl Attachment {
    /// The whole address of the file.
    pub fn url(&self) -> String {
        format!("{FILES}{}", self.location.trim_start_matches('/'))
    }
}

/// What a file of a model is for, in the engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FileType {
    /// The weights of the network.
    Model,
    /// The short list of the words each word may become.
    Lex,
    /// The words both languages are cut into.
    Vocab,
    /// The words of the language translated from, where each has its own.
    Srcvocab,
    /// The words of the language translated into, where each has its own.
    Trgvocab,
}

impl FileType {
    /// The name the file is kept under in the model's folder.
    pub fn file_name(self) -> &'static str {
        match self {
            FileType::Model => "model.bin",
            FileType::Lex => "lex.bin",
            FileType::Vocab => "vocab.spm",
            FileType::Srcvocab => "srcvocab.spm",
            FileType::Trgvocab => "trgvocab.spm",
        }
    }

    /// The name the engine's script gives it.
    pub fn key(self) -> &'static str {
        match self {
            FileType::Model => "model",
            FileType::Lex => "lex",
            FileType::Vocab => "vocab",
            FileType::Srcvocab => "srcvocab",
            FileType::Trgvocab => "trgvocab",
        }
    }
}

/// One file of a model, as the listing of the models has it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelRecord {
    /// The file's own name, which says how its numbers are stored.
    pub name: String,
    pub version: String,
    pub file_type: FileType,
    pub source_language: String,
    pub target_language: String,
    #[serde(default)]
    pub architecture: String,
    /// The file as it is downloaded: compressed.
    pub attachment: Attachment,
    /// The SHA-256 of the file once uncompressed.
    pub decompressed_hash: String,
    pub decompressed_size: u64,
    /// When Firefox takes the record, as its rules say; empty for always.
    #[serde(default, rename = "filter_expression")]
    pub filter_expression: String,
}

/// One engine, as the listing of the engines has it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct EngineRecord {
    pub name: String,
    pub version: String,
    pub attachment: Attachment,
    #[serde(default)]
    pub filter_expression: String,
}

#[derive(Deserialize)]
struct Records<T> {
    data: Vec<T>,
}

/// Reads the listing of the models. A record that cannot be read is left
/// out, as are those of a kind this browser does not know.
pub fn parse_models(json: &[u8]) -> Result<Vec<ModelRecord>, String> {
    parse(json)
}

/// Reads the listing of the engines.
pub fn parse_engines(json: &[u8]) -> Result<Vec<EngineRecord>, String> {
    parse(json)
}

fn parse<T: for<'de> Deserialize<'de>>(json: &[u8]) -> Result<Vec<T>, String> {
    let records: Records<serde_json::Value> =
        serde_json::from_slice(json).map_err(|error| format!("unreadable listing: {error}"))?;
    Ok(records
        .data
        .into_iter()
        .filter_map(|record| serde_json::from_value(record).ok())
        .collect())
}

/// A version, as the listings write them: `3.0`, `3.1`, `3.0a1`. A letter
/// in it makes it a version for testing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Version {
    major: u64,
    minor: u64,
}

impl Version {
    /// A released version; `None` for one for testing, or none.
    fn released(text: &str) -> Option<Self> {
        let (major, minor) = text.split_once('.').unwrap_or((text, "0"));
        Some(Self {
            major: major.parse().ok()?,
            minor: minor.parse().ok()?,
        })
    }
}

/// Whether Firefox on the desktop takes a record with this rule: always, or
/// everywhere but Android. Those for its channels for testing are not taken.
fn for_desktop(filter: &str) -> bool {
    let filter = filter.trim();
    filter.is_empty() || filter.replace('"', "'") == "env.appinfo.OS != 'Android'"
}

/// The files of a model of one pair, ready to download.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelFiles {
    pub pair: Pair,
    pub version: String,
    pub files: Vec<ModelRecord>,
}

impl ModelFiles {
    /// How many bytes are downloaded for it.
    pub fn download_size(&self) -> u64 {
        self.files.iter().map(|file| file.attachment.size).sum()
    }

    /// How many bytes it takes once kept.
    pub fn kept_size(&self) -> u64 {
        self.files.iter().map(|file| file.decompressed_size).sum()
    }
}

/// The files of the newest released model of `pair` that the engine runs:
/// its weights, its words and, when it has one, its short list. `None` when
/// there is no such model.
pub fn model_for(records: &[ModelRecord], pair: &Pair) -> Option<ModelFiles> {
    let of_pair = records.iter().filter(|record| {
        record.source_language == pair.from
            && record.target_language == pair.to
            && for_desktop(&record.filter_expression)
    });
    let newest = of_pair
        .clone()
        .filter_map(|record| Version::released(&record.version))
        .filter(|version| version.major == MODELS_MAJOR)
        .max()?;
    let mut files: Vec<ModelRecord> = Vec::new();
    for record in of_pair {
        if Version::released(&record.version) != Some(newest) {
            continue;
        }
        // One file of each kind: the first listed.
        if files.iter().all(|kept| kept.file_type != record.file_type) {
            files.push(record.clone());
        }
    }
    files.sort_by_key(|file| file.file_type);
    let has = |kind: FileType| files.iter().any(|file| file.file_type == kind);
    let words = has(FileType::Vocab) || (has(FileType::Srcvocab) && has(FileType::Trgvocab));
    (has(FileType::Model) && words).then(|| ModelFiles {
        pair: pair.clone(),
        version: files[0].version.clone(),
        files,
    })
}

/// The newest released engine the browser's script runs.
pub fn engine_for(records: &[EngineRecord]) -> Option<EngineRecord> {
    records
        .iter()
        .filter(|record| record.name == "bergamot-translator")
        .filter(|record| for_desktop(&record.filter_expression))
        .filter_map(|record| Some((Version::released(&record.version)?, record)))
        .filter(|(version, _)| version.major == ENGINE_MAJOR)
        .max_by_key(|(version, _)| *version)
        .map(|(_, record)| record.clone())
}

/// The SHA-256 of `bytes`, in hexadecimal, as the listings write it.
pub fn hash(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Whether `bytes` are those a record names, by their hash.
pub fn matches(bytes: &[u8], expected: &str) -> bool {
    hash(bytes).eq_ignore_ascii_case(expected.trim())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn record(from: &str, to: &str, version: &str, kind: &str, filter: &str) -> serde_json::Value {
        json!({
            "name": format!("{kind}.{from}{to}.bin"),
            "schema": 1,
            "version": version,
            "fileType": kind,
            "attachment": {
                "hash": "aa", "size": 10, "filename": "x.zst",
                "location": format!("main-workspace/translations-models-v2/{from}{to}{kind}{version}.zst"),
                "mimetype": "application/zstd"
            },
            "architecture": "base-memory",
            "sourceLanguage": from,
            "targetLanguage": to,
            "decompressedHash": "bb",
            "decompressedSize": 20,
            "filter_expression": filter,
            "id": "1",
            "last_modified": 1
        })
    }

    fn listing(records: Vec<serde_json::Value>) -> Vec<ModelRecord> {
        let json = json!({ "data": records }).to_string();
        parse_models(json.as_bytes()).expect("a listing")
    }

    #[test]
    fn the_newest_released_model_of_a_pair_is_taken_whole() {
        let records = listing(vec![
            record("fr", "en", "3.0", "model", ""),
            record("fr", "en", "3.0", "lex", ""),
            record("fr", "en", "3.0", "vocab", ""),
            record("fr", "en", "3.1", "model", ""),
            record("fr", "en", "3.1", "vocab", ""),
            record(
                "fr",
                "en",
                "3.2a1",
                "model",
                "env.channel == 'default' || env.channel == 'nightly'",
            ),
            record("fr", "en", "3.2a1", "vocab", ""),
            record("fr", "en", "4.0", "model", ""),
            record("fr", "en", "4.0", "vocab", ""),
            record("fr", "de", "3.5", "model", ""),
        ]);
        let model = model_for(&records, &Pair::new("fr", "en")).expect("a model");
        assert_eq!(model.version, "3.1");
        let kinds: Vec<FileType> = model.files.iter().map(|file| file.file_type).collect();
        assert_eq!(kinds, [FileType::Model, FileType::Vocab]);
        assert_eq!(model.download_size(), 20);
        assert_eq!(model.kept_size(), 40);
        assert_eq!(
            model.files[0].attachment.url(),
            "https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/translations-models-v2/frenmodel3.1.zst"
        );
    }

    #[test]
    fn a_model_without_its_words_or_for_android_alone_is_not_taken() {
        let records = listing(vec![
            record("de", "en", "3.0", "model", ""),
            record("de", "en", "3.0", "lex", ""),
            record("it", "en", "3.0", "model", "env.appinfo.OS == 'Android'"),
            record("it", "en", "3.0", "vocab", "env.appinfo.OS == 'Android'"),
            record(
                "en",
                "zh-Hans",
                "3.0",
                "model",
                "env.appinfo.OS != 'Android'",
            ),
            record("en", "zh-Hans", "3.0", "srcvocab", ""),
            record("en", "zh-Hans", "3.0", "trgvocab", ""),
        ]);
        assert_eq!(model_for(&records, &Pair::new("de", "en")), None);
        assert_eq!(model_for(&records, &Pair::new("it", "en")), None);
        assert_eq!(model_for(&records, &Pair::new("es", "en")), None);
        let chinese = model_for(&records, &Pair::new("en", "zh-Hans")).expect("a model");
        assert_eq!(chinese.files.len(), 3);
    }

    #[test]
    fn records_that_cannot_be_read_are_left_out() {
        let json = json!({ "data": [
            record("fr", "en", "3.0", "model", ""),
            { "name": "odd" },
            record("fr", "en", "3.0", "qualityModel", ""),
        ] })
        .to_string();
        assert_eq!(parse_models(json.as_bytes()).expect("a listing").len(), 1);
        assert!(parse_models(b"not json").is_err());
    }

    #[test]
    fn the_newest_engine_of_the_version_the_script_runs_is_taken() {
        let engine = |version: &str, name: &str| {
            json!({
                "name": name, "version": version, "license": "MPL-2.0",
                "attachment": { "hash": version, "size": 5, "filename": "bergamot-translator.wasm",
                    "location": "main-workspace/translations-wasm/x.wasm" },
                "filter_expression": ""
            })
        };
        let json = json!({ "data": [
            engine("2.0", "bergamot-translator"),
            engine("3.0", "bergamot-translator"),
            engine("3.1a1", "bergamot-translator"),
            engine("4.0", "bergamot-translator"),
            engine("9.0", "fasttext-wasm"),
        ] })
        .to_string();
        let engines = parse_engines(json.as_bytes()).expect("a listing");
        assert_eq!(
            engine_for(&engines).map(|engine| engine.version),
            Some("3.0".into())
        );
    }

    #[test]
    fn a_file_is_known_by_its_hash() {
        // The SHA-256 of "abc".
        let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(hash(b"abc"), abc);
        assert!(matches(b"abc", &abc.to_uppercase()));
        assert!(!matches(b"abd", abc));
    }
}
