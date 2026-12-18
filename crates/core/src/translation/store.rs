//! What is kept in the profile for translating pages: the engine, and the
//! models of the pairs of languages the user translated between.
//!
//! ```text
//! translations/
//!   engine/bergamot-translator.wasm   the engine
//!   engine/engine.json                its version and hash
//!   models/fr-en/model.bin            the files of a model, uncompressed
//!   models/fr-en/lex.bin
//!   models/fr-en/vocab.spm
//!   models/fr-en/model.json           its version and its files
//!   downloads/                        files on their way
//! ```
//!
//! A file is only put in its place once its hash is the one the listing
//! gave, before and after it is uncompressed; a model counts as there once
//! its `model.json` is written, after its last file. Nothing here goes on
//! the network: see [`super::listing`] for what is downloaded.

use super::{
    Pair,
    listing::{self, EngineRecord, FileType, ModelFiles},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

/// The engine's file, as its script asks for it.
pub const ENGINE_FILE: &str = "bergamot-translator.wasm";
const ENGINE_MANIFEST: &str = "engine.json";
const MODEL_MANIFEST: &str = "model.json";

/// The folder of the profile translations are kept in.
#[derive(Clone, Debug)]
pub struct Store {
    directory: PathBuf,
}

/// What `engine.json` says.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptEngine {
    pub version: String,
    pub hash: String,
    pub size: u64,
}

/// One file of a model kept, as `model.json` says.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptFile {
    /// The name the listing gave it, which says how its numbers are stored.
    pub name: String,
    pub size: u64,
}

/// A model kept, as `model.json` says.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptModel {
    pub version: String,
    pub files: BTreeMap<String, KeptFile>,
    /// Filled in as it is read: the pair of its folder.
    #[serde(skip)]
    pub pair: Option<Pair>,
}

impl KeptModel {
    /// How many bytes its files take.
    pub fn size(&self) -> u64 {
        self.files.values().map(|file| file.size).sum()
    }
}

impl Store {
    pub fn new(directory: impl Into<PathBuf>) -> Self {
        Self {
            directory: directory.into(),
        }
    }

    pub fn directory(&self) -> &Path {
        &self.directory
    }

    fn engine_directory(&self) -> PathBuf {
        self.directory.join("engine")
    }

    fn models_directory(&self) -> PathBuf {
        self.directory.join("models")
    }

    /// The folder of the model of `pair`.
    pub fn model_directory(&self, pair: &Pair) -> PathBuf {
        self.models_directory().join(pair.key())
    }

    /// Where files are put while they download.
    pub fn downloads(&self) -> PathBuf {
        self.directory.join("downloads")
    }

    /// The engine's file.
    pub fn engine_path(&self) -> PathBuf {
        self.engine_directory().join(ENGINE_FILE)
    }

    /// The engine kept, if it is there whole.
    pub fn engine(&self) -> Option<KeptEngine> {
        let manifest = fs::read(self.engine_directory().join(ENGINE_MANIFEST)).ok()?;
        let engine: KeptEngine = serde_json::from_slice(&manifest).ok()?;
        let size = fs::metadata(self.engine_path()).ok()?.len();
        (size == engine.size).then_some(engine)
    }

    /// The model of `pair`, if it is there whole.
    pub fn model(&self, pair: &Pair) -> Option<KeptModel> {
        let directory = self.model_directory(pair);
        let manifest = fs::read(directory.join(MODEL_MANIFEST)).ok()?;
        let mut model: KeptModel = serde_json::from_slice(&manifest).ok()?;
        for (key, file) in &model.files {
            let kind = file_type(key)?;
            let size = fs::metadata(directory.join(kind.file_name())).ok()?.len();
            if size != file.size {
                return None;
            }
        }
        model.pair = Some(pair.clone());
        Some(model)
    }

    /// Every model kept whole, in the order of their pairs.
    pub fn models(&self) -> Vec<KeptModel> {
        let Ok(entries) = fs::read_dir(self.models_directory()) else {
            return Vec::new();
        };
        let mut models: Vec<KeptModel> = entries
            .flatten()
            .filter_map(|entry| Pair::of_key(&entry.file_name().to_string_lossy()))
            .filter_map(|pair| self.model(&pair))
            .collect();
        models.sort_by(|a, b| a.pair.cmp(&b.pair));
        models
    }

    /// Deletes the model of `pair`, and the engine with the last model.
    pub fn delete(&self, pair: &Pair) -> io::Result<()> {
        let directory = self.model_directory(pair);
        if directory.exists() {
            fs::remove_dir_all(directory)?;
        }
        if self.models().is_empty() {
            let engine = self.engine_directory();
            if engine.exists() {
                fs::remove_dir_all(engine)?;
            }
        }
        Ok(())
    }

    /// Puts the engine downloaded at `downloaded` in its place, if it is the
    /// one `record` names. The download is gone either way.
    pub fn install_engine(&self, downloaded: &Path, record: &EngineRecord) -> Result<(), String> {
        let bytes = read_and_remove(downloaded)?;
        if !listing::matches(&bytes, &record.attachment.hash) {
            return Err("the engine downloaded is not the one listed".to_string());
        }
        let directory = self.engine_directory();
        fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
        write_whole(&self.engine_path(), &bytes)?;
        let kept = KeptEngine {
            version: record.version.clone(),
            hash: record.attachment.hash.clone(),
            size: bytes.len() as u64,
        };
        let manifest = serde_json::to_vec_pretty(&kept).map_err(|error| error.to_string())?;
        write_whole(&directory.join(ENGINE_MANIFEST), &manifest)
    }

    /// Uncompresses the file of a model downloaded at `downloaded` into the
    /// model's folder, if it is the one `files` lists for its kind. The
    /// download is gone either way.
    pub fn install_model_file(
        &self,
        downloaded: &Path,
        files: &ModelFiles,
        kind: FileType,
    ) -> Result<(), String> {
        let record = files
            .files
            .iter()
            .find(|file| file.file_type == kind)
            .ok_or("no such file in the model")?;
        let compressed = read_and_remove(downloaded)?;
        if !listing::matches(&compressed, &record.attachment.hash) {
            return Err(format!("{} is not the file listed", record.name));
        }
        let directory = self.model_directory(&files.pair);
        fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
        let path = directory.join(kind.file_name());
        let part = path.with_extension("part");
        let hash = decompress(&compressed, &part)?;
        if !hash.eq_ignore_ascii_case(&record.decompressed_hash) {
            let _ = fs::remove_file(&part);
            return Err(format!(
                "{} does not uncompress to the file listed",
                record.name
            ));
        }
        fs::rename(&part, &path).map_err(|error| error.to_string())
    }

    /// Whether the file of `kind` of a model is in its folder already, as
    /// `files` lists it: a download cut short is taken up from the files it
    /// had put in place.
    pub fn has_model_file(&self, files: &ModelFiles, kind: FileType) -> bool {
        let Some(record) = files.files.iter().find(|file| file.file_type == kind) else {
            return false;
        };
        let path = self.model_directory(&files.pair).join(kind.file_name());
        fs::metadata(path).is_ok_and(|meta| meta.len() == record.decompressed_size)
    }

    /// Says the model is there whole, once its files are.
    pub fn finish_model(&self, files: &ModelFiles) -> Result<(), String> {
        let kept = KeptModel {
            version: files.version.clone(),
            files: files
                .files
                .iter()
                .map(|file| {
                    let kept = KeptFile {
                        name: file.name.clone(),
                        size: file.decompressed_size,
                    };
                    (file.file_type.key().to_string(), kept)
                })
                .collect(),
            pair: None,
        };
        let manifest = serde_json::to_vec_pretty(&kept).map_err(|error| error.to_string())?;
        write_whole(
            &self.model_directory(&files.pair).join(MODEL_MANIFEST),
            &manifest,
        )
    }
}

/// The kind of file a key of `model.json` names.
fn file_type(key: &str) -> Option<FileType> {
    [
        FileType::Model,
        FileType::Lex,
        FileType::Vocab,
        FileType::Srcvocab,
        FileType::Trgvocab,
    ]
    .into_iter()
    .find(|kind| kind.key() == key)
}

/// The file at `path`, which is then removed.
fn read_and_remove(path: &Path) -> Result<Vec<u8>, String> {
    let bytes = fs::read(path).map_err(|error| error.to_string());
    let _ = fs::remove_file(path);
    bytes
}

/// Writes `bytes` beside `path`, then puts them at `path`: a file there is
/// whole or not there.
fn write_whole(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let part = path.with_extension("part");
    fs::write(&part, bytes).map_err(|error| error.to_string())?;
    fs::rename(&part, path).map_err(|error| error.to_string())
}

/// Uncompresses Zstandard `compressed` into the file at `path`, and gives the
/// SHA-256 of what was written.
fn decompress(compressed: &[u8], path: &Path) -> Result<String, String> {
    let mut out = io::BufWriter::new(fs::File::create(path).map_err(|error| error.to_string())?);
    let mut hasher = Sha256::new();
    let mut input = compressed;
    let mut buffer = vec![0; 1 << 16];
    // A file may hold several frames, one after the other.
    while !input.is_empty() {
        let mut decoder = ruzstd::decoding::StreamingDecoder::new(&mut input)
            .map_err(|error| format!("not Zstandard: {error}"))?;
        loop {
            let read = decoder
                .read(&mut buffer)
                .map_err(|error| format!("broken Zstandard: {error}"))?;
            if read == 0 {
                break;
            }
            hasher.update(&buffer[..read]);
            out.write_all(&buffer[..read])
                .map_err(|error| error.to_string())?;
        }
    }
    out.flush().map_err(|error| error.to_string())?;
    Ok(hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::translation::listing::{Attachment, ModelRecord};

    /// "hello world\n", compressed with Zstandard.
    const HELLO: [u8; 21] = [
        0x28, 0xb5, 0x2f, 0xfd, 0x20, 0x0c, 0x61, 0x00, 0x00, 0x68, 0x65, 0x6c, 0x6c, 0x6f, 0x20,
        0x77, 0x6f, 0x72, 0x6c, 0x64, 0x0a,
    ];

    fn record(kind: FileType, compressed: &[u8], plain: &[u8]) -> ModelRecord {
        ModelRecord {
            name: format!("{}.fren.bin", kind.key()),
            version: "3.0".to_string(),
            file_type: kind,
            source_language: "fr".to_string(),
            target_language: "en".to_string(),
            architecture: "base-memory".to_string(),
            attachment: Attachment {
                hash: listing::hash(compressed),
                size: compressed.len() as u64,
                location: "x".to_string(),
                filename: "x.zst".to_string(),
            },
            decompressed_hash: listing::hash(plain),
            decompressed_size: plain.len() as u64,
            filter_expression: String::new(),
        }
    }

    #[test]
    fn a_model_is_kept_once_each_file_checks_out() {
        let folder = tempfile::tempdir().expect("a folder");
        let store = Store::new(folder.path());
        let plain = b"hello world\n";
        let pair = Pair::new("fr", "en");
        let files = ModelFiles {
            pair: pair.clone(),
            version: "3.0".to_string(),
            files: vec![
                record(FileType::Model, &HELLO, plain),
                record(FileType::Vocab, &HELLO, plain),
            ],
        };
        fs::create_dir_all(store.downloads()).expect("a folder");
        for kind in [FileType::Model, FileType::Vocab] {
            let downloaded = store.downloads().join("file");
            fs::write(&downloaded, HELLO).expect("written");
            assert!(!store.has_model_file(&files, kind));
            store
                .install_model_file(&downloaded, &files, kind)
                .expect("installed");
            assert!(!downloaded.exists());
            assert!(store.has_model_file(&files, kind));
        }
        // Not there until it is said to be whole.
        assert_eq!(store.model(&pair), None);
        store.finish_model(&files).expect("finished");
        let kept = store.model(&pair).expect("kept");
        assert_eq!(kept.version, "3.0");
        assert_eq!(kept.size(), 24);
        assert_eq!(kept.files["model"].name, "model.fren.bin");
        assert_eq!(
            fs::read(store.model_directory(&pair).join("vocab.spm")).expect("read"),
            plain
        );
        assert_eq!(store.models().len(), 1);
        store.delete(&pair).expect("deleted");
        assert!(store.models().is_empty());
    }

    #[test]
    fn a_file_that_is_not_the_one_listed_is_not_kept() {
        let folder = tempfile::tempdir().expect("a folder");
        let store = Store::new(folder.path());
        let pair = Pair::new("de", "en");
        // Listed as something else than what arrives.
        let files = ModelFiles {
            pair: pair.clone(),
            version: "3.0".to_string(),
            files: vec![record(FileType::Model, b"other", b"other")],
        };
        fs::create_dir_all(store.downloads()).expect("a folder");
        let downloaded = store.downloads().join("file");
        fs::write(&downloaded, HELLO).expect("written");
        assert!(
            store
                .install_model_file(&downloaded, &files, FileType::Model)
                .is_err()
        );
        assert!(!downloaded.exists());
        assert!(!store.has_model_file(&files, FileType::Model));
        // Listed rightly compressed, but not what it uncompresses to.
        let mut wrong = record(FileType::Model, &HELLO, b"hello there\n");
        wrong.decompressed_size = 12;
        let files = ModelFiles {
            files: vec![wrong],
            ..files
        };
        fs::write(&downloaded, HELLO).expect("written");
        assert!(
            store
                .install_model_file(&downloaded, &files, FileType::Model)
                .is_err()
        );
        assert!(!store.has_model_file(&files, FileType::Model));
    }

    #[test]
    fn the_engine_is_kept_once_it_checks_out_and_goes_with_the_last_model() {
        let folder = tempfile::tempdir().expect("a folder");
        let store = Store::new(folder.path());
        let wasm = b"\0asm engine";
        let record = EngineRecord {
            name: "bergamot-translator".to_string(),
            version: "3.0".to_string(),
            attachment: Attachment {
                hash: listing::hash(wasm),
                size: wasm.len() as u64,
                location: "x".to_string(),
                filename: ENGINE_FILE.to_string(),
            },
            filter_expression: String::new(),
        };
        fs::create_dir_all(store.downloads()).expect("a folder");
        let downloaded = store.downloads().join("engine");
        fs::write(&downloaded, b"tampered").expect("written");
        assert!(store.install_engine(&downloaded, &record).is_err());
        assert_eq!(store.engine(), None);
        fs::write(&downloaded, wasm).expect("written");
        store
            .install_engine(&downloaded, &record)
            .expect("installed");
        assert_eq!(
            store.engine().map(|engine| engine.version),
            Some("3.0".into())
        );
        store.delete(&Pair::new("fr", "en")).expect("deleted");
        assert_eq!(store.engine(), None);
    }
}
