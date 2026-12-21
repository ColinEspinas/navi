//! Searching with an image: what a site takes one as, and the request that
//! sends it there.
//!
//! A site takes an image as a file sent to it (`upload`), by the address the
//! image has on the web (`address`), or both. Which of them, and where, is
//! part of what describes the site, for the engines the browser comes with,
//! those of mods and those of the user alike: see [`ImageSearch`]. A site
//! that says neither takes no image, and none is ever sent elsewhere in its
//! place.
//!
//! The model is Chromium's: its engines have an address to post to and the
//! fields to post (`image_url` and `image_url_post_params`). Nothing here
//! reads or draws an image: the application hands over a [`Picture`] ready
//! to be sent.

use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, net::IpAddr};
use url::{Host, Url};

/// How a site is searched with an image, as a manifest or the settings
/// write it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct ImageSearch {
    /// Where the image is sent, and in which fields.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upload: Option<Upload>,
    /// The search address for an image that is on the web, with `%s` where
    /// the image's address goes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    /// The name of the parameter that words sent with the image go in, for
    /// a site that takes both. It is added to the address asked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub words: Option<String>,
}

/// How a site is sent an image: a form, as a page would send it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Upload {
    pub url: String,
    /// The field the image goes in.
    pub field: String,
    /// The field has the image written in base64, not the file itself.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub base64: bool,
    /// What else is sent. `{width}` and `{height}` are those of the image
    /// sent, `{original-width}` and `{original-height}` those it had before
    /// it was made smaller.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub fields: BTreeMap<String, String>,
}

/// An image ready to be sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub bytes: Vec<u8>,
    /// Its type: `image/jpeg`.
    pub mime: &'static str,
    /// The name of its file.
    pub name: String,
    /// Its size as it is sent, and as it was found.
    pub size: (u32, u32),
    pub original: (u32, u32),
}

/// What a tab is sent to, to search with an image.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImageRequest {
    /// An address, as any other.
    Address(String),
    /// A form, posted to an address.
    Form {
        url: String,
        content_type: String,
        body: Vec<u8>,
    },
}

/// The placeholders a field sent with an image may have.
const PLACEHOLDERS: [&str; 4] = [
    "{width}",
    "{height}",
    "{original-width}",
    "{original-height}",
];
/// The longest name of a field, and the longest text sent in one.
const FIELD_LENGTH: usize = 200;

impl ImageSearch {
    /// Refuses, with the reason, what could not be asked as it is written,
    /// or what would send the image anywhere else than to the site of
    /// `searched`, the address the engine is searched at.
    pub(crate) fn check(&self, searched: &str) -> Result<(), String> {
        if self.upload.is_none() && self.address.is_none() {
            return Err("its image search needs an `upload` or an `address`".into());
        }
        if let Some(upload) = &self.upload {
            at_the_site("image upload", &upload.url, searched)?;
            let named = std::iter::once(&upload.field).chain(upload.fields.keys());
            for name in named {
                if !is_field_name(name) {
                    return Err(format!("{name:?} cannot be the name of an image field"));
                }
            }
            if upload.fields.contains_key(&upload.field) {
                return Err(format!("the image field {:?} is given twice", upload.field));
            }
            for text in upload.fields.values() {
                let mut rest = text.clone();
                for placeholder in PLACEHOLDERS {
                    rest = rest.replace(placeholder, "");
                }
                if rest.contains(['{', '}']) || text.len() > FIELD_LENGTH {
                    return Err(format!("the image field {text:?} cannot be filled in"));
                }
            }
        }
        if let Some(address) = &self.address {
            if address.matches("%s").count() != 1 {
                return Err(
                    "its image address must contain %s once, where the address of the image goes"
                        .into(),
                );
            }
            // Something stands for the image's address: with nothing in its
            // place, `https://%s/a.com` would read as an address of a.com.
            at_the_site("image address", &address.replace("%s", "x"), searched)?;
        }
        if let Some(words) = &self.words
            && !is_field_name(words)
        {
            return Err(format!("{words:?} cannot be the parameter of the words"));
        }
        Ok(())
    }

    /// Whether the site can be searched with an image: one that is
    /// `on_the_web`, or one that is only here.
    pub fn takes(&self, on_the_web: bool) -> bool {
        self.upload.is_some() || (on_the_web && self.address.is_some())
    }

    /// The search for the image at `image` by its address alone, when the
    /// site takes that: nothing is sent but the address, and the image does
    /// not have to be read. `None` where the image has to be sent.
    pub fn by_address(&self, image: &str, words: &str) -> Option<ImageRequest> {
        let template = self.address.as_ref().filter(|_| is_public(image))?;
        let url = template.replace("%s", &encoded(image));
        Some(ImageRequest::Address(self.with_words(&url, words)))
    }

    /// The search that sends `picture`, with `words` when the site takes
    /// some. `mark` parts the fields of the form: it must be one that does
    /// not show in the image, as any long enough random one.
    pub fn by_upload(&self, picture: &Picture, words: &str, mark: &str) -> Option<ImageRequest> {
        let upload = self.upload.as_ref()?;
        let mut body = Vec::with_capacity(picture.bytes.len() * 4 / 3 + 1024);
        let mut line = |text: &str| {
            body.extend_from_slice(text.as_bytes());
            body.extend_from_slice(b"\r\n");
        };
        for (name, text) in &upload.fields {
            line(&format!("--{mark}"));
            line(&format!("Content-Disposition: form-data; name=\"{name}\""));
            line("");
            line(&picture.filled_in(text));
        }
        line(&format!("--{mark}"));
        let field = &upload.field;
        if upload.base64 {
            line(&format!("Content-Disposition: form-data; name=\"{field}\""));
        } else {
            let file = file_name(&picture.name);
            line(&format!(
                "Content-Disposition: form-data; name=\"{field}\"; filename=\"{file}\""
            ));
        }
        line(&format!("Content-Type: {}", picture.mime));
        line("");
        if upload.base64 {
            body.extend_from_slice(base64(&picture.bytes).as_bytes());
        } else {
            body.extend_from_slice(&picture.bytes);
        }
        body.extend_from_slice(format!("\r\n--{mark}--\r\n").as_bytes());
        Some(ImageRequest::Form {
            url: self.with_words(&upload.url, words),
            content_type: format!("multipart/form-data; boundary={mark}"),
            body,
        })
    }

    /// `url` with the words in their parameter, when the site takes some
    /// and there are any.
    fn with_words(&self, url: &str, words: &str) -> String {
        let words = words.trim();
        match (&self.words, Url::parse(url)) {
            (Some(name), Ok(mut url)) if !words.is_empty() => {
                url.query_pairs_mut().append_pair(name, words);
                url.into()
            }
            _ => url.to_string(),
        }
    }
}

impl Picture {
    fn filled_in(&self, text: &str) -> String {
        text.replace("{width}", &self.size.0.to_string())
            .replace("{height}", &self.size.1.to_string())
            .replace("{original-width}", &self.original.0.to_string())
            .replace("{original-height}", &self.original.1.to_string())
    }
}

/// Whether the image at `address` can be fetched by a site: it is on the
/// web, at a public host, and its address has no credentials in it. One of
/// this computer or of the network around it says nothing to a site, and
/// would tell it of them.
pub fn is_public(address: &str) -> bool {
    let Ok(url) = Url::parse(address) else {
        return false;
    };
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return false;
    }
    match url.host() {
        Some(Host::Domain(host)) => {
            let host = host.trim_end_matches('.');
            // A suffix the public list knows, which `.local`, `.lan` and a
            // bare name do not have.
            psl::suffix(host.as_bytes()).is_some_and(|suffix| suffix.is_known())
                && psl::domain_str(host).is_some()
        }
        Some(Host::Ipv4(ip)) => {
            !(ip.is_private() || ip.is_loopback() || ip.is_link_local() || ip.is_unspecified())
        }
        // Rare enough on the web that telling the kinds apart is not worth
        // being wrong once.
        Some(Host::Ipv6(_)) | None => false,
    }
}

/// Refuses an address the image would be sent to over a connection others
/// can read, or at another site than the one searched.
fn at_the_site(what: &str, address: &str, searched: &str) -> Result<(), String> {
    let url = Url::parse(address).map_err(|_| format!("its {what} is not an address"))?;
    let searched = Url::parse(&searched.replace("%s", "x"))
        .map_err(|_| "its url is not an address".to_string())?;
    if address.contains(char::is_whitespace) {
        return Err(format!("its {what} contains a space"));
    }
    // A search page the user runs on this computer has no certificate, and
    // nothing leaves for the network on the way to it.
    if url.scheme() != "https" && !(url.scheme() == "http" && is_this_computer(&url)) {
        return Err(format!("its {what} must start with https://"));
    }
    if site(&url).is_none() || site(&url) != site(&searched) {
        return Err(format!("its {what} must be at the same site as its url"));
    }
    Ok(())
}

fn is_this_computer(url: &Url) -> bool {
    match url.host() {
        Some(Host::Domain(host)) => host == "localhost",
        Some(Host::Ipv4(ip)) => IpAddr::from(ip).is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    }
}

/// The site an address is of: the domain someone registered, which
/// `lens.google.com` and `www.google.com` share, or the host itself.
fn site(url: &Url) -> Option<String> {
    match url.host()? {
        Host::Domain(host) => Some(psl::domain_str(host).unwrap_or(host).to_string()),
        host => Some(host.to_string()),
    }
}

/// A name that can be written in a form and in an address as it is.
fn is_field_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= FIELD_LENGTH
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '[' | ']'))
}

/// The name of a file as a form writes it: nothing in it ends the line or
/// the quotes it stands in, as browsers write it.
fn file_name(name: &str) -> String {
    name.replace('"', "%22")
        .replace('\r', "%0D")
        .replace('\n', "%0A")
}

/// `text` as the value of a parameter.
fn encoded(text: &str) -> String {
    url::form_urlencoded::byte_serialize(text.as_bytes()).collect()
}

fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for three in bytes.chunks(3) {
        let at = |index: usize| u32::from(three.get(index).copied().unwrap_or(0));
        let bits = (at(0) << 16) | (at(1) << 8) | at(2);
        for letter in 0..4 {
            if letter <= three.len() {
                let index = (bits >> (18 - 6 * letter)) & 63;
                text.push(char::from(LETTERS[index as usize]));
            } else {
                text.push('=');
            }
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEARCHED: &str = "https://www.site.example/search?q=%s";

    fn upload() -> Upload {
        Upload {
            url: "https://images.site.example/upload?from=browser".into(),
            field: "file".into(),
            base64: false,
            fields: BTreeMap::from([
                ("size".to_string(), "{width},{height}".to_string()),
                ("was".to_string(), "{original-width}".to_string()),
            ]),
        }
    }

    fn picture() -> Picture {
        Picture {
            bytes: vec![0xff, 0xd8, 0, b'\r', b'\n', 1],
            mime: "image/jpeg",
            name: "a \"red\" lamp.jpg".into(),
            size: (1000, 500),
            original: (4000, 2000),
        }
    }

    fn uploads() -> ImageSearch {
        ImageSearch {
            upload: Some(upload()),
            address: None,
            words: Some("q".into()),
        }
    }

    #[test]
    fn an_image_is_sent_as_a_form_with_what_the_site_wants_beside_it() {
        let Some(ImageRequest::Form {
            url,
            content_type,
            body,
        }) = uploads().by_upload(&picture(), "", "MARK")
        else {
            panic!("a form");
        };
        assert_eq!(url, "https://images.site.example/upload?from=browser");
        assert_eq!(content_type, "multipart/form-data; boundary=MARK");
        let mut expected = b"--MARK\r\nContent-Disposition: form-data; name=\"size\"\r\n\r\n1000,500\r\n\
            --MARK\r\nContent-Disposition: form-data; name=\"was\"\r\n\r\n4000\r\n\
            --MARK\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a %22red%22 lamp.jpg\"\r\n\
            Content-Type: image/jpeg\r\n\r\n"
            .to_vec();
        expected.extend_from_slice(&picture().bytes);
        expected.extend_from_slice(b"\r\n--MARK--\r\n");
        assert_eq!(body, expected);
    }

    #[test]
    fn a_site_that_wants_base64_is_sent_text_and_no_file_name() {
        let mut search = uploads();
        search.upload.as_mut().expect("an upload").base64 = true;
        let Some(ImageRequest::Form { body, .. }) = search.by_upload(&picture(), "", "M") else {
            panic!("a form");
        };
        let body = String::from_utf8(body).expect("text");
        assert!(body.contains("\r\n\r\n/9gADQoB\r\n--M--"), "{body}");
        assert!(!body.contains("filename"));
    }

    #[test]
    fn base64_is_padded_as_it_should() {
        for (bytes, text) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
        ] {
            assert_eq!(base64(bytes.as_bytes()), text);
        }
    }

    #[test]
    fn words_go_with_the_image_only_where_the_site_takes_them() {
        let sent = |search: &ImageSearch, words: &str| match search
            .by_upload(&picture(), words, "M")
            .expect("a form")
        {
            ImageRequest::Form { url, .. } | ImageRequest::Address(url) => url,
        };
        assert_eq!(
            sent(&uploads(), " red & blue "),
            "https://images.site.example/upload?from=browser&q=red+%26+blue"
        );
        let without = ImageSearch {
            words: None,
            ..uploads()
        };
        assert_eq!(
            sent(&without, "red"),
            "https://images.site.example/upload?from=browser"
        );
    }

    #[test]
    fn an_image_of_the_web_is_searched_by_its_address() {
        let search = ImageSearch {
            upload: None,
            address: Some("https://site.example/images?url=%s".into()),
            words: Some("text".into()),
        };
        assert_eq!(
            search.by_address("https://a.com/b.png?c=d&e", "cat"),
            Some(ImageRequest::Address(
                "https://site.example/images?url=https%3A%2F%2Fa.com%2Fb.png%3Fc%3Dd%26e&text=cat"
                    .into()
            ))
        );
        // One that only this computer can fetch is not.
        assert_eq!(search.by_address("http://localhost:3000/b.png", ""), None);
        assert!(search.takes(true) && !search.takes(false));
        assert!(uploads().takes(false));
    }

    #[test]
    fn an_address_is_public_when_a_site_could_fetch_it() {
        for public in [
            "https://a.com/b.png",
            "http://img.a.co.uk/b",
            "http://8.8.8.8/b",
        ] {
            assert!(is_public(public), "{public}");
        }
        for not in [
            "data:image/png;base64,AAAA",
            "blob:https://a.com/1",
            "file:///Users/me/b.png",
            "http://localhost/b.png",
            "http://printer.local/b.png",
            "http://nas.lan/b.png",
            "http://nas/b.png",
            "http://192.168.1.4/b.png",
            "http://127.0.0.1:80/b.png",
            "http://[::1]/b.png",
            "https://me:secret@a.com/b.png",
        ] {
            assert!(!is_public(not), "{not}");
        }
    }

    #[test]
    fn an_image_goes_to_the_site_searched_and_to_no_other() {
        assert_eq!(uploads().check(SEARCHED), Ok(()));
        let elsewhere = |url: &str| {
            let mut search = uploads();
            search.upload.as_mut().expect("an upload").url = url.into();
            search.check(SEARCHED).expect_err("refused")
        };
        assert!(elsewhere("https://collector.example/upload").contains("same site"));
        assert!(elsewhere("https://site.example.evil.com/upload").contains("same site"));
        assert!(elsewhere("http://images.site.example/upload").contains("https://"));
        assert!(elsewhere("nowhere").contains("not an address"));
        let by_address = |address: &str| {
            ImageSearch {
                address: Some(address.into()),
                ..ImageSearch::default()
            }
            .check(SEARCHED)
        };
        assert_eq!(by_address("https://site.example/?u=%s"), Ok(()));
        assert!(by_address("https://collector.example/?u=%s").is_err());
        assert!(by_address("https://site.example/?u=").is_err());
        // The image's own address is no part of whose site it is.
        assert!(by_address("https://%s/site.example").is_err());
        assert!(ImageSearch::default().check(SEARCHED).is_err());
    }

    #[test]
    fn a_search_page_of_this_computer_needs_no_certificate() {
        let mut search = uploads();
        search.upload.as_mut().expect("an upload").url = "http://127.0.0.1:8888/up".into();
        assert_eq!(search.check("http://127.0.0.1:8888/?q=%s"), Ok(()));
        search.upload.as_mut().expect("an upload").url = "http://192.168.1.4/up".into();
        assert!(search.check("http://192.168.1.4/?q=%s").is_err());
    }

    #[test]
    fn a_field_that_could_not_be_written_is_refused() {
        let with = |change: fn(&mut Upload)| {
            let mut search = uploads();
            change(search.upload.as_mut().expect("an upload"));
            search.check(SEARCHED)
        };
        assert!(with(|upload| upload.field = "a\"\r\nb".into()).is_err());
        assert!(with(|upload| upload.field = String::new()).is_err());
        assert!(with(|upload| upload.field = "size".into()).is_err());
        let field = |text: &str| {
            let mut search = uploads();
            let upload = search.upload.as_mut().expect("an upload");
            upload.fields.insert("more".into(), text.into());
            search.check(SEARCHED)
        };
        assert!(field("{widht}").is_err());
        assert!(field("1").is_ok());
    }
}
