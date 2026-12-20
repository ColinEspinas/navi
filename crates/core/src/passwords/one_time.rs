//! The one-time codes of the logins kept on this device: the codes of six
//! or eight digits an authenticator app shows, which change every half
//! minute (TOTP, RFC 6238).
//!
//! A site that turns on two-step sign-in gives a key, as a QR code or as
//! text. The text is the key itself, in base 32 (`JBSW Y3DP EHPK 3PXP`), or
//! an address that holds it with how the codes are made:
//! `otpauth://totp/Site:ada?secret=JBSWY3DPEHPK3PXP&issuer=Site&digits=6`.
//! Either is read here, and kept as it was given: [`OneTimeKey::parse`]
//! checks it, and [`OneTimeKey::code_at`] makes the code of a moment.
//!
//! Codes counted by events (HOTP) and Steam's are not read: no password
//! manager's export holds them in a way another can use.

use super::Secret;
use hmac::Hmac;
use zeroize::Zeroizing;

/// How the code is drawn from the key and the time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Algorithm {
    Sha1,
    Sha256,
    Sha512,
}

/// A key of one-time codes, and how its codes are made.
#[derive(Clone, PartialEq, Eq)]
pub struct OneTimeKey {
    secret: Zeroizing<Vec<u8>>,
    pub algorithm: Algorithm,
    /// How many digits a code has: 6, 7 or 8.
    pub digits: u32,
    /// How many seconds a code lasts.
    pub period: u64,
}

impl std::fmt::Debug for OneTimeKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OneTimeKey")
            .field("algorithm", &self.algorithm)
            .field("digits", &self.digits)
            .field("period", &self.period)
            .finish_non_exhaustive()
    }
}

/// Why a text is not a key of one-time codes, as the user reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotAKey(pub &'static str);

impl std::fmt::Display for NotAKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for NotAKey {}

impl OneTimeKey {
    /// Reads `text`: a key in base 32, spaces and dashes allowed, or an
    /// `otpauth://totp/` address.
    pub fn parse(text: &str) -> Result<Self, NotAKey> {
        let text = text.trim();
        if text.is_empty() {
            return Err(NotAKey("The key is empty."));
        }
        let lower = text.to_ascii_lowercase();
        if lower.starts_with("otpauth://") {
            return Self::from_address(text);
        }
        if lower.contains("://") {
            return Err(NotAKey("This kind of key isn't supported."));
        }
        Ok(Self {
            secret: base32(text).ok_or(NotAKey("The key isn't valid."))?,
            algorithm: Algorithm::Sha1,
            digits: 6,
            period: 30,
        })
    }

    fn from_address(text: &str) -> Result<Self, NotAKey> {
        let address = url::Url::parse(text).map_err(|_| NotAKey("The key isn't valid."))?;
        match address.host_str().map(str::to_ascii_lowercase).as_deref() {
            Some("totp") => {}
            Some("hotp") => return Err(NotAKey("Codes counted by use aren't supported.")),
            _ => return Err(NotAKey("The key isn't valid.")),
        }
        let mut key = Self {
            secret: Zeroizing::new(Vec::new()),
            algorithm: Algorithm::Sha1,
            digits: 6,
            period: 30,
        };
        let mut secret = None;
        for (name, value) in address.query_pairs() {
            match name.to_ascii_lowercase().as_str() {
                "secret" => secret = base32(&value),
                "algorithm" => {
                    key.algorithm = match value.to_ascii_uppercase().as_str() {
                        "SHA1" => Algorithm::Sha1,
                        "SHA256" => Algorithm::Sha256,
                        "SHA512" => Algorithm::Sha512,
                        _ => return Err(NotAKey("The key's algorithm isn't supported.")),
                    }
                }
                "digits" => {
                    key.digits = value
                        .parse()
                        .ok()
                        .filter(|digits| (6..=8).contains(digits))
                        .ok_or(NotAKey("The key's number of digits isn't supported."))?
                }
                "period" => {
                    key.period = value
                        .parse()
                        .ok()
                        .filter(|period| (1..=300).contains(period))
                        .ok_or(NotAKey("The key's period isn't supported."))?
                }
                _ => {}
            }
        }
        key.secret = secret.ok_or(NotAKey("The key isn't valid."))?;
        Ok(key)
    }

    /// The code at `unix_seconds`, the seconds since 1970 in UTC.
    pub fn code_at(&self, unix_seconds: u64) -> Secret {
        let counter = (unix_seconds / self.period).to_be_bytes();
        let hash: Zeroizing<Vec<u8>> = Zeroizing::new(match self.algorithm {
            Algorithm::Sha1 => mac::<Hmac<sha1::Sha1>>(&self.secret, &counter),
            Algorithm::Sha256 => mac::<Hmac<sha2::Sha256>>(&self.secret, &counter),
            Algorithm::Sha512 => mac::<Hmac<sha2::Sha512>>(&self.secret, &counter),
        });
        // RFC 4226, 5.3: four bytes from where the last byte's low bits say.
        let at = usize::from(hash[hash.len() - 1] & 0x0f);
        let number =
            u32::from_be_bytes([hash[at] & 0x7f, hash[at + 1], hash[at + 2], hash[at + 3]]);
        let code = number % 10u32.pow(self.digits);
        Secret::new(format!("{code:0width$}", width = self.digits as usize))
    }

    /// The code now, and the seconds it is still good for.
    pub fn code_now(&self) -> (Secret, u64) {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        (self.code_at(now), self.period - now % self.period)
    }
}

fn mac<M: hmac::Mac + hmac::KeyInit>(key: &[u8], message: &[u8]) -> Vec<u8> {
    // An HMAC takes a key of any length.
    let mut mac = <M as hmac::KeyInit>::new_from_slice(key).expect("an HMAC takes any key");
    mac.update(message);
    mac.finalize().into_bytes().to_vec()
}

/// Decodes base 32 (RFC 4648), without regard to case, spaces, dashes or
/// padding. `None` for any other letter, or for a key shorter than 80 bits,
/// the least RFC 4226 allows and the shortest sites give (16 letters).
fn base32(text: &str) -> Option<Zeroizing<Vec<u8>>> {
    let mut bytes = Zeroizing::new(Vec::with_capacity(text.len() * 5 / 8));
    let (mut buffer, mut bits) = (0u64, 0u32);
    for letter in text.bytes() {
        let value = match letter.to_ascii_uppercase() {
            b' ' | b'-' | b'=' | b'\t' => continue,
            letter @ b'A'..=b'Z' => letter - b'A',
            digit @ b'2'..=b'7' => digit - b'2' + 26,
            _ => return None,
        };
        buffer = (buffer << 5) | u64::from(value);
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            bytes.push((buffer >> bits) as u8);
            buffer &= (1 << bits) - 1;
        }
    }
    (bytes.len() >= 10).then_some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RFC 6238, appendix B: the keys are ASCII digits, of the length of
    /// each hash.
    fn rfc_key(algorithm: Algorithm, length: usize) -> OneTimeKey {
        OneTimeKey {
            secret: Zeroizing::new(b"1234567890".iter().copied().cycle().take(length).collect()),
            algorithm,
            digits: 8,
            period: 30,
        }
    }

    #[test]
    fn the_codes_of_the_rfc_are_made() {
        let cases = [
            (59, "94287082", "46119246", "90693936"),
            (1111111109, "07081804", "68084774", "25091201"),
            (1111111111, "14050471", "67062674", "99943326"),
            (1234567890, "89005924", "91819424", "93441116"),
            (2000000000, "69279037", "90698825", "38618901"),
            (20000000000, "65353130", "77737706", "47863826"),
        ];
        for (time, sha1, sha256, sha512) in cases {
            assert_eq!(rfc_key(Algorithm::Sha1, 20).code_at(time).expose(), sha1);
            assert_eq!(
                rfc_key(Algorithm::Sha256, 32).code_at(time).expose(),
                sha256
            );
            assert_eq!(
                rfc_key(Algorithm::Sha512, 64).code_at(time).expose(),
                sha512
            );
        }
    }

    #[test]
    fn a_key_in_base_32_is_read_as_sites_give_it() {
        // "Hello!\xde\xad\xbe\xef" in base 32, as authenticators take it.
        let key = OneTimeKey::parse("jbsw y3dp-ehpk 3pxp").expect("a key");
        assert_eq!(&key.secret[..], b"Hello!\xde\xad\xbe\xef");
        assert_eq!(
            (key.algorithm, key.digits, key.period),
            (Algorithm::Sha1, 6, 30)
        );
        assert_eq!(key.code_at(0).expose().len(), 6);
    }

    #[test]
    fn an_address_says_how_the_codes_are_made() {
        let key = OneTimeKey::parse(
            "otpauth://totp/Site:ada%40example.com?secret=JBSWY3DPEHPK3PXP&issuer=Site&algorithm=SHA256&digits=8&period=60",
        )
        .expect("a key");
        assert_eq!(
            (key.algorithm, key.digits, key.period),
            (Algorithm::Sha256, 8, 60)
        );
        assert_eq!(&key.secret[..], b"Hello!\xde\xad\xbe\xef");
    }

    #[test]
    fn what_is_not_a_key_is_refused() {
        for text in [
            "",
            "   ",
            "not base32 1890",
            "JBSWY3DP",
            "otpauth://hotp/Site?secret=JBSWY3DPEHPK3PXP&counter=1",
            "otpauth://totp/Site?issuer=Site",
            "otpauth://totp/Site?secret=JBSWY3DPEHPK3PXP&digits=4",
            "otpauth://totp/Site?secret=JBSWY3DPEHPK3PXP&algorithm=MD5",
            "steam://JBSWY3DPEHPK3PXP",
        ] {
            assert!(OneTimeKey::parse(text).is_err(), "{text:?}");
        }
    }

    #[test]
    fn the_code_now_says_how_long_it_lasts() {
        let key = OneTimeKey::parse("JBSWY3DPEHPK3PXP").expect("a key");
        let (code, left) = key.code_now();
        assert_eq!(code.expose().len(), 6);
        assert!((1..=30).contains(&left));
    }
}
