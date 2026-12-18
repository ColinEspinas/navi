//! Which language a page is in: the one its document says, unless its text
//! plainly says another.
//!
//! Many pages name their language on their root (`<html lang="fr">`), and
//! most of those are right. Some name none, and some name the one of their
//! template whatever their text is in. So a sample of the text is weighed
//! too, by the alphabet it is written in and, for the alphabets several
//! languages share, by how many of the commonest little words of each it
//! holds. It is small on purpose: it tells the languages there are models
//! for apart well enough to offer translating, and leaves close neighbours
//! (Bosnian and Croatian, Danish and Norwegian) to what the page says.

/// The fewest words a sample is weighed with: fewer say too little.
const FEWEST_WORDS: usize = 12;
/// The share of a sample's words that must be little words of a language
/// for the sample to be taken as written in it.
const LEAST_SHARE: f32 = 0.08;
/// How far ahead of the next one the language found must be for the sample
/// to be taken as written in it.
const MARGIN: f32 = 1.25;
/// How far behind the language found the one the page says may be and still
/// be believed: close neighbours share many little words.
const BELIEVED: f32 = 0.5;

/// The commonest little words of the languages written in the Latin
/// alphabet, in small letters.
const LITTLE_WORDS: [(&str, &[&str]); 31] = [
    (
        "en",
        &[
            "the", "and", "of", "to", "is", "that", "it", "was", "for", "with", "as", "on", "are",
            "by", "this", "be", "from", "at", "which", "have", "his", "were", "not", "or",
        ],
    ),
    (
        "fr",
        &[
            "le", "la", "les", "de", "des", "et", "est", "une", "un", "du", "dans", "que", "qui",
            "pour", "par", "sur", "au", "aux", "il", "elle", "pas", "plus", "ce", "sont", "avec",
            "été", "son", "ses",
        ],
    ),
    (
        "de",
        &[
            "der", "die", "das", "und", "ist", "den", "dem", "des", "ein", "eine", "einer",
            "nicht", "mit", "auf", "für", "von", "zu", "sich", "auch", "im", "wurde", "als", "bei",
            "nach", "aus", "sind", "oder", "werden",
        ],
    ),
    (
        "es",
        &[
            "el", "la", "los", "las", "de", "del", "que", "y", "en", "un", "una", "es", "por",
            "con", "para", "se", "su", "al", "como", "más", "fue", "lo", "sus", "entre", "también",
            "pero",
        ],
    ),
    (
        "it",
        &[
            "il", "la", "di", "che", "e", "è", "del", "della", "un", "una", "per", "in", "con",
            "non", "sono", "si", "gli", "le", "nel", "alla", "dei", "delle", "anche", "come",
            "più", "da", "al", "stato",
        ],
    ),
    (
        "pt",
        &[
            "o", "a", "os", "as", "de", "do", "da", "dos", "das", "que", "e", "é", "em", "um",
            "uma", "para", "com", "não", "no", "na", "por", "se", "mais", "foi", "ao", "pela",
            "pelo", "seu", "sua",
        ],
    ),
    (
        "nl",
        &[
            "de", "het", "een", "en", "van", "is", "dat", "die", "in", "op", "te", "met", "voor",
            "zijn", "niet", "er", "aan", "ook", "als", "door", "werd", "bij", "naar", "om",
            "worden", "wordt",
        ],
    ),
    (
        "pl",
        &[
            "i", "w", "z", "na", "się", "nie", "do", "to", "jest", "że", "o", "jak", "po", "od",
            "za", "przez", "był", "jego", "oraz", "które", "który", "która", "przy", "ale", "tak",
            "czy",
        ],
    ),
    (
        "cs",
        &[
            "a", "je", "v", "se", "na", "že", "to", "s", "z", "do", "o", "jako", "pro", "by", "ve",
            "jsou", "byl", "které", "který", "která", "také", "jeho", "ze", "nebo", "při", "až",
        ],
    ),
    (
        "sk",
        &[
            "a", "je", "v", "sa", "na", "že", "to", "s", "z", "do", "o", "ako", "pre", "by", "vo",
            "sú", "bol", "ktoré", "ktorý", "ktorá", "tiež", "jeho", "zo", "alebo", "pri", "aj",
        ],
    ),
    (
        "sv",
        &[
            "och", "i", "att", "det", "som", "en", "är", "på", "av", "för", "med", "den", "till",
            "har", "inte", "om", "ett", "var", "de", "men", "från", "kan", "vid", "sig",
        ],
    ),
    (
        "da",
        &[
            "og", "i", "at", "det", "som", "en", "er", "på", "af", "for", "med", "den", "til",
            "har", "ikke", "de", "et", "var", "fra", "men", "kan", "ved", "sig", "blev", "efter",
        ],
    ),
    (
        "nb",
        &[
            "og", "i", "at", "det", "som", "en", "er", "på", "av", "for", "med", "den", "til",
            "har", "ikke", "de", "et", "var", "fra", "men", "kan", "ved", "seg", "ble", "etter",
        ],
    ),
    (
        "nn",
        &[
            "og", "i", "at", "det", "som", "ein", "er", "på", "av", "for", "med", "den", "til",
            "har", "ikkje", "dei", "eit", "var", "frå", "men", "kan", "ved", "seg", "vart",
            "etter",
        ],
    ),
    (
        "fi",
        &[
            "ja", "on", "oli", "ei", "se", "että", "hän", "mutta", "kun", "ovat", "joka", "myös",
            "sen", "tai", "kuin", "ole", "mukaan", "jossa", "vuonna", "sekä", "hänen", "jälkeen",
        ],
    ),
    (
        "et",
        &[
            "ja", "on", "ei", "see", "et", "oli", "ka", "kui", "mis", "aga", "või", "tema", "ta",
            "oma", "nii", "veel", "ning", "aasta", "siis", "kes", "seda", "mida",
        ],
    ),
    (
        "lv",
        &[
            "un", "ir", "no", "uz", "par", "ar", "kas", "ka", "tā", "arī", "bet", "vai", "bija",
            "tika", "viņš", "kā", "pēc", "līdz", "gada", "savu",
        ],
    ),
    (
        "lt",
        &[
            "ir", "kad", "yra", "į", "su", "iš", "buvo", "kaip", "tai", "jo", "bet", "o", "už",
            "apie", "per", "nuo", "prie", "jis", "metais", "taip",
        ],
    ),
    (
        "hu",
        &[
            "a", "az", "és", "hogy", "nem", "is", "egy", "van", "volt", "meg", "de", "ez", "el",
            "csak", "mint", "már", "még", "pedig", "után", "között", "valamint",
        ],
    ),
    (
        "ro",
        &[
            "și", "de", "la", "în", "a", "cu", "pe", "care", "este", "un", "o", "din", "nu", "mai",
            "pentru", "sau", "fost", "ca", "ale", "lui", "sunt", "prin",
        ],
    ),
    (
        "tr",
        &[
            "ve",
            "bir",
            "bu",
            "da",
            "de",
            "için",
            "ile",
            "olarak",
            "olan",
            "daha",
            "çok",
            "en",
            "ama",
            "gibi",
            "sonra",
            "kadar",
            "ise",
            "değil",
            "var",
            "yılında",
        ],
    ),
    (
        "vi",
        &[
            "và", "của", "là", "có", "các", "được", "trong", "một", "cho", "những", "không", "với",
            "này", "người", "đã", "để", "khi", "từ", "năm",
        ],
    ),
    (
        "id",
        &[
            "dan", "yang", "di", "ini", "itu", "dengan", "untuk", "dari", "tidak", "dalam", "akan",
            "pada", "adalah", "juga", "oleh", "ke", "sebagai", "karena", "telah", "bisa",
        ],
    ),
    (
        "ms",
        &[
            "dan",
            "yang",
            "di",
            "ini",
            "itu",
            "dengan",
            "untuk",
            "dari",
            "tidak",
            "dalam",
            "akan",
            "pada",
            "ialah",
            "juga",
            "oleh",
            "ke",
            "sebagai",
            "kerana",
            "telah",
            "boleh",
            "merupakan",
        ],
    ),
    (
        "ca",
        &[
            "el", "la", "els", "les", "de", "del", "i", "que", "en", "un", "una", "és", "per",
            "amb", "als", "al", "va", "seu", "seva", "també", "però", "més", "aquest", "com",
        ],
    ),
    (
        "hr",
        &[
            "i", "je", "u", "na", "se", "da", "za", "su", "od", "s", "a", "koji", "koja", "kao",
            "ali", "sa", "bio", "bila", "ili", "iz", "nije", "što", "će",
        ],
    ),
    (
        "sl",
        &[
            "in", "je", "v", "na", "se", "da", "za", "so", "z", "ki", "pa", "od", "tudi", "kot",
            "ali", "bil", "bila", "iz", "ne", "po", "pri", "še",
        ],
    ),
    (
        "sq",
        &[
            "dhe", "të", "në", "e", "i", "një", "për", "me", "që", "nga", "është", "u", "nuk",
            "se", "si", "ka", "por", "më", "ishte",
        ],
    ),
    (
        "is",
        &[
            "og", "að", "í", "á", "er", "sem", "til", "um", "var", "en", "með", "ekki", "af",
            "hann", "það", "við", "frá", "hún", "eftir",
        ],
    ),
    (
        "af",
        &[
            "die", "en", "van", "is", "in", "het", "wat", "op", "nie", "te", "met", "vir", "word",
            "deur", "aan", "ook", "sy", "was", "hy",
        ],
    ),
    (
        "tl",
        &[
            "ang", "ng", "sa", "na", "at", "mga", "ay", "si", "ni", "ito", "para", "hindi", "kung",
            "may", "nang",
        ],
    ),
];

/// The little words of the languages of the Arabic alphabet, and those of
/// Hindi and Marathi, which share theirs.
const ARABIC_WORDS: [(&str, &[&str]); 3] = [
    (
        "ar",
        &[
            "في", "من", "على", "إلى", "التي", "الذي", "أن", "عن", "مع", "هذا", "كان",
        ],
    ),
    (
        "fa",
        &[
            "و", "در", "به", "از", "که", "این", "را", "با", "است", "برای", "می",
        ],
    ),
    (
        "ur",
        &[
            "کے", "ہے", "میں", "کی", "اور", "سے", "کو", "کا", "نے", "یہ", "ہیں",
        ],
    ),
];
const DEVANAGARI_WORDS: [(&str, &[&str]); 2] = [
    (
        "hi",
        &["है", "के", "में", "की", "और", "से", "को", "का", "हैं", "ने", "यह"],
    ),
    (
        "mr",
        &[
            "आहे",
            "व",
            "आणि",
            "या",
            "हे",
            "की",
            "आहेत",
            "होते",
            "म्हणून",
            "तसेच",
        ],
    ),
];

/// Some of the characters only one form of written Chinese uses.
const SIMPLIFIED: &str = "们这说时国会来对学为发经长门问见东车书电话里过还进";
const TRADITIONAL: &str = "們這說時國會來對學為發經長門問見東車書電話裡過還進";

/// The alphabets a sample may be written in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Script {
    Latin,
    Cyrillic,
    Greek,
    Arabic,
    Hebrew,
    Devanagari,
    Bengali,
    Gujarati,
    Tamil,
    Telugu,
    Kannada,
    Malayalam,
    Thai,
    Hangul,
    Kana,
    Han,
}

impl Script {
    fn of(letter: char) -> Option<Script> {
        let script = match letter as u32 {
            0x41..=0x5A | 0x61..=0x7A | 0xC0..=0x24F | 0x1E00..=0x1EFF => Script::Latin,
            0x370..=0x3FF | 0x1F00..=0x1FFF => Script::Greek,
            0x400..=0x52F => Script::Cyrillic,
            0x590..=0x5FF => Script::Hebrew,
            0x600..=0x6FF | 0x750..=0x77F | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF => Script::Arabic,
            0x900..=0x97F => Script::Devanagari,
            0x980..=0x9FF => Script::Bengali,
            0xA80..=0xAFF => Script::Gujarati,
            0xB80..=0xBFF => Script::Tamil,
            0xC00..=0xC7F => Script::Telugu,
            0xC80..=0xCFF => Script::Kannada,
            0xD00..=0xD7F => Script::Malayalam,
            0xE00..=0xE7F => Script::Thai,
            0x1100..=0x11FF | 0x3130..=0x318F | 0xAC00..=0xD7AF => Script::Hangul,
            0x3040..=0x30FF => Script::Kana,
            0x4E00..=0x9FFF | 0x3400..=0x4DBF => Script::Han,
            _ => return None,
        };
        Some(script)
    }
}

/// The language `sample` is written in, as the models write it, when it
/// says so plainly enough.
pub fn detect(sample: &str) -> Option<&'static str> {
    let scores = scores(sample);
    let (best, score) = *scores.first()?;
    let next = scores.get(1).map_or(0., |(_, score)| *score);
    (score >= LEAST_SHARE && score >= next * MARGIN).then_some(best)
}

/// The language of a page whose root says `declared` (its `lang`, if any),
/// and whose text begins with `sample`, as the models write it. What the page
/// says is believed unless its text is plainly in another language; a page
/// that says nothing is taken to be in the language its text plainly is.
pub fn page_language(declared: Option<&str>, sample: &str) -> Option<&'static str> {
    let declared = declared.and_then(super::model_language);
    let scores = scores(sample);
    let found = detect(sample);
    match (declared, found) {
        (Some(declared), Some(found)) if declared != found => {
            let best = scores.first().map_or(0., |(_, score)| *score);
            let said = scores
                .iter()
                .find(|(language, _)| *language == declared)
                .map_or(0., |(_, score)| *score);
            if said >= best * BELIEVED {
                Some(declared)
            } else {
                Some(found)
            }
        }
        (Some(declared), _) => Some(declared),
        (None, found) => found,
    }
}

/// How much `sample` looks like each language it may be in, the likeliest
/// first: for an alphabet of one language, the share of the letters in it;
/// for one several share, the share of the words that are little words of
/// each. Nothing for a sample too short to say.
fn scores(sample: &str) -> Vec<(&'static str, f32)> {
    let mut counts: Vec<(Script, usize)> = Vec::new();
    let mut letters = 0;
    for letter in sample.chars().filter(|c| c.is_alphabetic()) {
        letters += 1;
        if let Some(script) = Script::of(letter) {
            match counts.iter_mut().find(|(known, _)| *known == script) {
                Some((_, count)) => *count += 1,
                None => counts.push((script, 1)),
            }
        }
    }
    if letters == 0 {
        return Vec::new();
    }
    // Japanese mixes kana with Chinese characters: some kana says it is.
    let kana = counts
        .iter()
        .find(|(script, _)| *script == Script::Kana)
        .map_or(0, |(_, count)| *count);
    let han = counts
        .iter()
        .find(|(script, _)| *script == Script::Han)
        .map_or(0, |(_, count)| *count);
    if kana > 0 && kana * 10 >= (kana + han) {
        return vec![("ja", (kana + han) as f32 / letters as f32)];
    }
    counts.sort_by_key(|count| std::cmp::Reverse(count.1));
    let Some(&(script, count)) = counts.first() else {
        return Vec::new();
    };
    let share = count as f32 / letters as f32;
    let alone = |language: &'static str| vec![(language, share)];
    match script {
        Script::Latin => by_words(sample, &LITTLE_WORDS),
        Script::Arabic => by_words(sample, &ARABIC_WORDS),
        Script::Devanagari => by_words(sample, &DEVANAGARI_WORDS),
        Script::Cyrillic => cyrillic(sample, share),
        Script::Han => {
            let simplified = sample.chars().filter(|c| SIMPLIFIED.contains(*c)).count();
            let traditional = sample.chars().filter(|c| TRADITIONAL.contains(*c)).count();
            if traditional > simplified {
                vec![("zh-Hant", share), ("zh-Hans", 0.)]
            } else {
                vec![("zh-Hans", share), ("zh-Hant", 0.)]
            }
        }
        Script::Greek => alone("el"),
        Script::Hebrew => alone("he"),
        Script::Bengali => alone("bn"),
        Script::Gujarati => alone("gu"),
        Script::Tamil => alone("ta"),
        Script::Telugu => alone("te"),
        Script::Kannada => alone("kn"),
        Script::Malayalam => alone("ml"),
        Script::Thai => alone("th"),
        Script::Hangul => alone("ko"),
        Script::Kana => alone("ja"),
    }
}

/// The shares of the words of `sample` that are little words of each
/// language, the likeliest first.
fn by_words(sample: &str, languages: &[(&'static str, &[&str])]) -> Vec<(&'static str, f32)> {
    let words: Vec<String> = sample
        .split(|c: char| !c.is_alphabetic() && !is_mark(c))
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect();
    if words.len() < FEWEST_WORDS {
        return Vec::new();
    }
    let mut scores: Vec<(&'static str, f32)> = languages
        .iter()
        .map(|(language, little)| {
            let found = words
                .iter()
                .filter(|word| little.contains(&word.as_str()))
                .count();
            (*language, found as f32 / words.len() as f32)
        })
        .collect();
    scores.sort_by(|a, b| b.1.total_cmp(&a.1));
    scores
}

/// The marks some alphabets write over or under their letters, which are
/// part of a word though not letters themselves.
fn is_mark(c: char) -> bool {
    matches!(c as u32, 0x300..=0x36F | 0x900..=0x903 | 0x93A..=0x94F | 0x962..=0x963 | 0x64B..=0x65F | 0x670)
}

/// The languages of the Cyrillic alphabet, told apart by the letters only
/// some of them have.
fn cyrillic(sample: &str, share: f32) -> Vec<(&'static str, f32)> {
    let has = |letters: &str| sample.chars().filter(|c| letters.contains(*c)).count();
    let ukrainian = has("їєґЇЄҐ") + has("іІ") / 2;
    let belarusian = has("ўЎ") * 2;
    let serbian = has("ђћџљњјЂЋЏЉЊЈ");
    let bulgarian = if has("ыэЫЭ") == 0 { has("ъЪ") } else { 0 };
    let russian = has("ыэёЫЭЁ");
    let mut scores = [
        ("uk", ukrainian),
        ("be", belarusian),
        ("sr", serbian),
        ("bg", bulgarian),
        ("ru", russian),
    ];
    scores.sort_by_key(|score| std::cmp::Reverse(score.1));
    let total: usize = scores.iter().map(|(_, count)| count).sum();
    if total == 0 {
        return vec![("ru", share)];
    }
    scores
        .iter()
        .map(|(language, count)| (*language, share * *count as f32 / total as f32))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRENCH: &str = "La tour Eiffel est une tour de fer puddlé de 330 mètres de hauteur \
        située à Paris, à l'extrémité nord-ouest du parc du Champ-de-Mars en bordure de la \
        Seine. Elle a été construite par Gustave Eiffel et ses collaborateurs pour \
        l'Exposition universelle de Paris de 1889.";
    const GERMAN: &str = "Berlin ist die Hauptstadt und ein Land der Bundesrepublik \
        Deutschland. Die Stadt ist mit rund 3,7 Millionen Einwohnern die bevölkerungsreichste \
        und mit 891 Quadratkilometern die flächengrößte Gemeinde Deutschlands. Sie bildet das \
        Zentrum der Metropolregion Berlin-Brandenburg.";
    const ENGLISH: &str = "The Eiffel Tower is a wrought-iron lattice tower on the Champ de \
        Mars in Paris, France. It is named after the engineer Gustave Eiffel, whose company \
        designed and built the tower from 1887 to 1889 as the centerpiece of the World's Fair.";
    const SPANISH: &str = "Madrid es un municipio y una ciudad de España. La localidad, con \
        categoría histórica de villa, es la capital del Estado y de la Comunidad de Madrid. \
        En su término municipal, el más poblado de España, viven más de tres millones de \
        personas empadronadas.";

    #[test]
    fn the_language_of_a_text_is_told_by_its_little_words() {
        assert_eq!(detect(FRENCH), Some("fr"));
        assert_eq!(detect(GERMAN), Some("de"));
        assert_eq!(detect(ENGLISH), Some("en"));
        assert_eq!(detect(SPANISH), Some("es"));
    }

    #[test]
    fn other_alphabets_are_told_by_their_letters() {
        assert_eq!(
            detect("Москва — столица России, город федерального значения."),
            Some("ru")
        );
        assert_eq!(
            detect("Київ — столиця та найбільше місто України, розташоване на річці Дніпро."),
            Some("uk")
        );
        assert_eq!(
            detect("東京都は日本の首都であり、関東地方に位置しています。"),
            Some("ja")
        );
        assert_eq!(
            detect("北京是中华人民共和国的首都，我们这里说的是国家的中心。"),
            Some("zh-Hans")
        );
        assert_eq!(
            detect("臺北是中華民國的首都，我們這裡說的是國家的中心。"),
            Some("zh-Hant")
        );
        assert_eq!(
            detect("서울특별시는 대한민국의 수도이자 최대 도시이다."),
            Some("ko")
        );
        assert_eq!(
            detect("Η Αθήνα είναι η πρωτεύουσα της Ελλάδας."),
            Some("el")
        );
    }

    #[test]
    fn too_little_text_says_nothing() {
        assert_eq!(detect("Accueil Contact"), None);
        assert_eq!(detect(""), None);
        assert_eq!(detect("1234 5678 — ©"), None);
    }

    #[test]
    fn what_the_page_says_holds_unless_its_text_plainly_says_otherwise() {
        assert_eq!(page_language(Some("fr"), FRENCH), Some("fr"));
        // A template that says English over a page in German.
        assert_eq!(page_language(Some("en"), GERMAN), Some("de"));
        // Too little text to doubt it.
        assert_eq!(page_language(Some("de"), "Startseite"), Some("de"));
        // Nothing said: the text says it, or nothing does.
        assert_eq!(page_language(None, FRENCH), Some("fr"));
        assert_eq!(page_language(None, "Accueil"), None);
        // A close neighbour the text cannot tell apart is believed.
        let danish = "Danmark er et land i Skandinavien og den sydligste af de nordiske \
            lande. Det er placeret sydvest for Sverige og syd for Norge, og det grænser op til \
            Tyskland mod syd. Landet har været medlem af EU siden 1973.";
        assert_eq!(page_language(Some("nb"), danish), Some("nb"));
        assert_eq!(page_language(Some("da"), danish), Some("da"));
        // A region of the language is the language.
        assert_eq!(page_language(Some("fr-BE"), FRENCH), Some("fr"));
    }
}
