// Derived from Genoryn Krypton (krypton-wallet-core/src/keys.rs); see NOTICE.

//! The recovery phrase and deterministic key derivation
//! (`docs/spec/wallet-keys.md`).
//!
//! **The phrase is not BIP-39.** It is 24 tokens `word-NN`: an English
//! BIP-39 word (11 bits) and a two-digit number 00 to 63 (6 bits). 24 tokens
//! of 17 bits carry 384 bits of entropy and a 24-bit checksum. The numbers
//! are data: a phrase without them is not a QUBIQOIN phrase and is refused.
//! Ported from upstream's phrase v2 with QUBIQOIN domain tags, so a Genoryn
//! phrase fails the checksum here. Upstream's legacy path for plain 24-word
//! BIP-39 phrases is deliberately not carried over.
//!
//! Derivation is hardened only. Every key bundle is derived from the master
//! seed by a one-way function of its full path; there is no public
//! derivation and no extended public key. A watch-only wallet is given an
//! explicit list of key ids for a range of indexes.
//!
//! Nothing in this module prints, logs or returns a word of a phrase in an
//! error: [`PhraseError`] names positions only.

use crate::domains;
use crate::error::{PhraseError, Result, WalletError};
use qubiqoin_core::{Hash32, Network};
use qubiqoin_crypto::hash::{shake, tagged};
use qubiqoin_crypto::pqdual::{SEED_LEN, SecretBundle};
use rand_core::RngCore;
use zeroize::Zeroizing;

/// Tokens in a phrase.
pub const PHRASE_WORDS: usize = 24;
/// Entropy of a phrase in bytes (384 bits).
pub const ENTROPY_LEN: usize = 48;
/// Checksum bytes (24 bits).
const CHECKSUM_LEN: usize = 3;
/// Entropy followed by the checksum: 408 bits.
const PACKED_LEN: usize = ENTROPY_LEN + CHECKSUM_LEN;
/// Bits per token: 11 for the word, 6 for the number.
const TOKEN_BITS: usize = 17;
const SUFFIX_BITS: u32 = 6;
/// Numbers run from 00 to 63.
const SUFFIX_COUNT: u32 = 1 << SUFFIX_BITS;
/// Longest word of the list.
const MAX_WORD_LEN: usize = 8;

const _: () = assert!(PACKED_LEN * 8 == PHRASE_WORDS * TOKEN_BITS);

fn word_list() -> &'static [&'static str; 2048] {
    bip39::Language::English.word_list()
}

/// Index of `word` in the list, ignoring ASCII case. The copy made to lower
/// the case lives on the stack and is wiped.
fn find_word(word: &str) -> Option<u16> {
    let bytes = word.as_bytes();
    if bytes.is_empty() || bytes.len() > MAX_WORD_LEN || !bytes.iter().all(u8::is_ascii_alphabetic)
    {
        return None;
    }
    let mut lower = Zeroizing::new([0u8; MAX_WORD_LEN]);
    for (d, s) in lower.iter_mut().zip(bytes) {
        *d = s.to_ascii_lowercase();
    }
    let key = lower.get(..bytes.len())?;
    word_list()
        .binary_search_by(|w| w.as_bytes().cmp(key))
        .ok()
        .and_then(|i| u16::try_from(i).ok())
}

/// `H("Qubiqoin/phrase/v1/checksum", entropy)[0..3]`.
fn checksum(entropy: &[u8; ENTROPY_LEN]) -> [u8; CHECKSUM_LEN] {
    let h = tagged(domains::PHRASE_CHECKSUM, entropy);
    [h[0], h[1], h[2]]
}

/// The 17-bit value of token `i` (bits are read most significant first).
fn token_value(packed: &[u8; PACKED_LEN], i: usize) -> u32 {
    let mut v = 0u32;
    for bit in i * TOKEN_BITS..(i + 1) * TOKEN_BITS {
        let byte = packed.get(bit / 8).copied().unwrap_or(0);
        v = (v << 1) | u32::from((byte >> (7 - bit % 8)) & 1);
    }
    v
}

fn set_token(packed: &mut [u8; PACKED_LEN], i: usize, v: u32) {
    for k in 0..TOKEN_BITS {
        let bit = i * TOKEN_BITS + k;
        if (v >> (TOKEN_BITS - 1 - k)) & 1 == 1
            && let Some(byte) = packed.get_mut(bit / 8)
        {
            *byte |= 0x80 >> (bit % 8);
        }
    }
}

/// A position as the wallet shows it: `7.` (one or two digits, no leading
/// zero, a full stop).
fn marker(t: &str) -> Option<usize> {
    let digits = t.strip_suffix('.')?;
    position_number(digits)
}

/// A position written against its word: `7.word-NN`.
fn attached(t: &str) -> Option<(usize, &str)> {
    let (digits, rest) = t.split_once('.')?;
    if rest.is_empty() {
        return None;
    }
    Some((position_number(digits)?, rest))
}

fn position_number(digits: &str) -> Option<usize> {
    let b = digits.as_bytes();
    if b.is_empty() || b.len() > 2 || !b.iter().all(u8::is_ascii_digit) || b.first() == Some(&b'0')
    {
        return None;
    }
    digits.parse().ok()
}

/// One `word-NN` token as its 17-bit value.
fn parse_token(t: &str, position: usize) -> core::result::Result<u32, PhraseError> {
    if !t.is_ascii() {
        return Err(PhraseError::NonAscii { position });
    }
    let Some((word, number)) = t.split_once('-') else {
        return Err(PhraseError::MissingSuffix { position });
    };
    let Some(index) = find_word(word) else {
        return Err(PhraseError::UnknownWord { position });
    };
    let n = match number.as_bytes() {
        [a, b] if a.is_ascii_digit() && b.is_ascii_digit() => {
            u32::from(a - b'0') * 10 + u32::from(b - b'0')
        }
        _ => return Err(PhraseError::BadSuffix { position }),
    };
    if n >= SUFFIX_COUNT {
        return Err(PhraseError::BadSuffix { position });
    }
    Ok((u32::from(index) << SUFFIX_BITS) | n)
}

/// A recovery phrase: 384 bits of entropy. The memory is wiped on drop and
/// the type prints nothing about its content.
#[derive(Clone)]
pub struct RecoveryPhrase {
    entropy: Zeroizing<[u8; ENTROPY_LEN]>,
}

impl core::fmt::Debug for RecoveryPhrase {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("RecoveryPhrase(<redacted>)")
    }
}

impl RecoveryPhrase {
    /// A fresh phrase from the operating system's random number generator.
    /// A failure of that generator is an error; there is no other source.
    pub fn generate() -> Result<Self> {
        Self::generate_with(&mut rand_core::OsRng)
    }

    /// A fresh phrase from `rng`, which must be a cryptographic generator.
    pub fn generate_with(rng: &mut impl RngCore) -> Result<Self> {
        let mut entropy = Zeroizing::new([0u8; ENTROPY_LEN]);
        rng.try_fill_bytes(entropy.as_mut())
            .map_err(|_| WalletError::Randomness)?;
        // A generator that hands out nothing but zeros has failed.
        if entropy.iter().all(|b| *b == 0) {
            return Err(WalletError::Randomness);
        }
        Ok(Self { entropy })
    }

    /// The phrase with exactly this entropy.
    pub fn from_entropy(entropy: &[u8; ENTROPY_LEN]) -> Self {
        Self {
            entropy: Zeroizing::new(*entropy),
        }
    }

    /// The 384 bits the phrase encodes.
    pub fn entropy(&self) -> &[u8; ENTROPY_LEN] {
        &self.entropy
    }

    fn packed(&self) -> Zeroizing<[u8; PACKED_LEN]> {
        let mut packed = Zeroizing::new([0u8; PACKED_LEN]);
        let (e, c) = packed.split_at_mut(ENTROPY_LEN);
        e.copy_from_slice(self.entropy.as_ref());
        c.copy_from_slice(&checksum(&self.entropy));
        packed
    }

    /// The 24 tokens `word-NN`, in order.
    pub fn tokens(&self) -> Vec<Zeroizing<String>> {
        let packed = self.packed();
        (0..PHRASE_WORDS)
            .map(|i| {
                let v = token_value(&packed, i);
                let word = word_list()
                    .get((v >> SUFFIX_BITS) as usize)
                    .copied()
                    .unwrap_or_default();
                let mut t = Zeroizing::new(String::with_capacity(MAX_WORD_LEN + 3));
                t.push_str(word);
                t.push('-');
                let n = v & (SUFFIX_COUNT - 1);
                t.push(char::from(b'0' + (n / 10) as u8));
                t.push(char::from(b'0' + (n % 10) as u8));
                t
            })
            .collect()
    }

    /// The canonical text: lower case, one space between tokens.
    pub fn to_text(&self) -> Zeroizing<String> {
        let mut out = Zeroizing::new(String::with_capacity(PHRASE_WORDS * (MAX_WORD_LEN + 4)));
        for (i, t) in self.tokens().iter().enumerate() {
            if i > 0 {
                out.push(' ');
            }
            out.push_str(t);
        }
        out
    }

    /// The text as a wallet shows it for writing down: `1. word-NN`, one
    /// token per line.
    pub fn to_numbered_text(&self) -> Zeroizing<String> {
        let mut out = Zeroizing::new(String::with_capacity(PHRASE_WORDS * (MAX_WORD_LEN + 9)));
        for (i, t) in self.tokens().iter().enumerate() {
            let n = i + 1;
            if n >= 10 {
                out.push(char::from(b'0' + (n / 10) as u8));
            }
            out.push(char::from(b'0' + (n % 10) as u8));
            out.push_str(". ");
            out.push_str(t);
            out.push('\n');
        }
        out
    }

    /// Strict parsing.
    ///
    /// * Tokens are separated by any Unicode white space.
    /// * Either no token carries a position, or all 24 do, as `1.` .. `24.`
    ///   in order: a separate token before each word (`1. word-NN`) or
    ///   written against it (`1.word-NN`). The two styles are not mixed.
    /// * A token is `word-NN`: a word of the list in any ASCII case, a
    ///   hyphen, two digits 00 to 63. Anything that is not ASCII is refused;
    ///   no Unicode normalization is applied.
    /// * The checksum must match under the QUBIQOIN tag.
    pub fn parse(text: &str) -> core::result::Result<Self, PhraseError> {
        let tokens: Vec<&str> = text
            .split(char::is_whitespace)
            .filter(|t| !t.is_empty())
            .collect();
        let Some(first) = tokens.first() else {
            return Err(PhraseError::Empty);
        };
        let mut words: Vec<&str> = Vec::with_capacity(PHRASE_WORDS);
        if marker(first).is_some() {
            let mut it = tokens.iter();
            while let Some(t) = it.next() {
                let position = words.len() + 1;
                if position > PHRASE_WORDS {
                    let found = tokens.iter().filter(|t| marker(t).is_none()).count();
                    return Err(PhraseError::WordCount { found });
                }
                if marker(t) != Some(position) {
                    return Err(PhraseError::Position { position });
                }
                match it.next() {
                    Some(w) if marker(w).is_none() && attached(w).is_none() => words.push(w),
                    Some(_) => return Err(PhraseError::Position { position }),
                    None => return Err(PhraseError::WordCount { found: words.len() }),
                }
            }
        } else if attached(first).is_some() {
            for t in &tokens {
                let position = words.len() + 1;
                if position > PHRASE_WORDS {
                    return Err(PhraseError::WordCount {
                        found: tokens.len(),
                    });
                }
                match attached(t) {
                    Some((n, rest)) if n == position => words.push(rest),
                    Some(_) => return Err(PhraseError::Position { position }),
                    None if marker(t).is_some() => return Err(PhraseError::Position { position }),
                    None => return Err(PhraseError::MixedFormat),
                }
            }
        } else {
            for t in &tokens {
                if words.len() >= PHRASE_WORDS {
                    return Err(PhraseError::WordCount {
                        found: tokens.len(),
                    });
                }
                if t.as_bytes().first().is_some_and(u8::is_ascii_digit) {
                    return Err(PhraseError::MixedFormat);
                }
                words.push(t);
            }
        }
        let mut packed = Zeroizing::new([0u8; PACKED_LEN]);
        for (i, w) in words.iter().enumerate() {
            set_token(&mut packed, i, parse_token(w, i + 1)?);
        }
        if words.len() != PHRASE_WORDS {
            return Err(PhraseError::WordCount { found: words.len() });
        }
        let mut entropy = Zeroizing::new([0u8; ENTROPY_LEN]);
        let (e, c) = packed.split_at(ENTROPY_LEN);
        entropy.copy_from_slice(e);
        if c != checksum(&entropy) {
            return Err(PhraseError::Checksum);
        }
        Ok(Self { entropy })
    }

    /// The master seed of this phrase with `passphrase` (which may be
    /// empty). The passphrase is used as its exact UTF-8 bytes.
    pub fn master_seed(&self, passphrase: &str) -> MasterSeed {
        let mut ikm = Zeroizing::new(Vec::with_capacity(ENTROPY_LEN + 1 + passphrase.len()));
        ikm.extend_from_slice(self.entropy.as_ref());
        ikm.push(0);
        ikm.extend_from_slice(passphrase.as_bytes());
        let mut seed = Zeroizing::new([0u8; MASTER_SEED_LEN]);
        shake(domains::PHRASE_SEED, &ikm, seed.as_mut());
        MasterSeed { seed }
    }
}

/// What a derived key is for. Each purpose is its own chain of indexes.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum Purpose {
    /// Addresses given to payers.
    Receive,
    /// Change of this wallet's own transactions.
    Change,
    /// The `miner` commitment of headers and shares.
    Mining,
    /// Owners of Q-ID names and of their pre-commitments.
    Name,
    /// Keys of atomic swaps.
    Swap,
    /// Signed login and ownership messages.
    Identity,
}

impl Purpose {
    pub const ALL: [Purpose; 6] = [
        Self::Receive,
        Self::Change,
        Self::Mining,
        Self::Name,
        Self::Swap,
        Self::Identity,
    ];

    /// The word used in the derivation tag.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Receive => "receive",
            Self::Change => "change",
            Self::Mining => "mining",
            Self::Name => "name",
            Self::Swap => "swap",
            Self::Identity => "identity",
        }
    }
    /// The byte used in binary encodings.
    pub fn code(self) -> u8 {
        match self {
            Self::Receive => 0,
            Self::Change => 1,
            Self::Mining => 2,
            Self::Name => 3,
            Self::Swap => 4,
            Self::Identity => 5,
        }
    }
    pub fn from_code(code: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.code() == code)
    }
}

/// The full path of one key bundle below a master seed on one network.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub struct KeyPath {
    pub account: u32,
    pub purpose: Purpose,
    pub index: u32,
}

impl KeyPath {
    pub fn new(account: u32, purpose: Purpose, index: u32) -> Self {
        Self {
            account,
            purpose,
            index,
        }
    }

    /// `Qubiqoin/key/v1/{network}/{account}/{purpose}/{index}`.
    pub fn tag(&self, network: Network) -> String {
        format!(
            "{}{}/{}/{}/{}",
            domains::KEY_PREFIX,
            network.as_str(),
            self.account,
            self.purpose.as_str(),
            self.index
        )
    }
}

impl core::fmt::Display for KeyPath {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            f,
            "{}/{}/{}",
            self.account,
            self.purpose.as_str(),
            self.index
        )
    }
}

/// Length of the master seed.
pub const MASTER_SEED_LEN: usize = 64;

/// The root of every key of one phrase and passphrase. Wiped on drop; prints
/// nothing about its content.
#[derive(Clone)]
pub struct MasterSeed {
    seed: Zeroizing<[u8; MASTER_SEED_LEN]>,
}

impl core::fmt::Debug for MasterSeed {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("MasterSeed(<redacted>)")
    }
}

impl MasterSeed {
    /// The 128 bytes that seed the key bundle at `path`:
    /// `SHAKE256` of the master seed under the path's tag. Bytes 0..32 seed
    /// ML-DSA-87 and bytes 32..128 seed SLH-DSA-SHAKE-256s, so the two
    /// algorithms never share raw key material.
    pub fn key_seed(&self, network: Network, path: &KeyPath) -> Zeroizing<[u8; SEED_LEN]> {
        let mut out = Zeroizing::new([0u8; SEED_LEN]);
        shake(&path.tag(network), self.seed.as_ref(), out.as_mut());
        out
    }

    /// The secret key bundle at `path`. Key generation takes about 150 ms.
    pub fn secret_bundle(&self, network: Network, path: &KeyPath) -> SecretBundle {
        SecretBundle::from_seed(&self.key_seed(network, path))
    }

    /// A public identifier of this seed on `network` and `account`. It
    /// reveals nothing about any key and lets a wallet file notice a wrong
    /// passphrase.
    pub fn wallet_id(&self, network: Network, account: u32) -> Hash32 {
        let mut out = [0u8; 32];
        let tag = format!("{}/{}/{}", domains::WALLET_ID, network.as_str(), account);
        shake(&tag, self.seed.as_ref(), &mut out);
        out
    }

    /// A 32-byte secret for another use of the seed, separated by `tag` and
    /// `context`.
    pub fn derive_secret(&self, tag: &str, context: &[u8]) -> Zeroizing<[u8; 32]> {
        let mut ikm = Zeroizing::new(Vec::with_capacity(MASTER_SEED_LEN + context.len()));
        ikm.extend_from_slice(self.seed.as_ref());
        ikm.extend_from_slice(context);
        let mut out = Zeroizing::new([0u8; 32]);
        shake(tag, &ikm, out.as_mut());
        out
    }
}

/// Fills `buf` from the operating system's random number generator.
pub(crate) fn os_random(buf: &mut [u8]) -> Result<()> {
    rand_core::OsRng
        .try_fill_bytes(buf)
        .map_err(|_| WalletError::Randomness)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use qubiqoin_crypto::pqdual::KeyBundle;

    /// TEST entropy: publicly known, derived from a fixed seed. Never use a
    /// phrase made from it for anything but tests.
    pub(crate) fn test_entropy(i: u8) -> [u8; ENTROPY_LEN] {
        let mut e = [0u8; ENTROPY_LEN];
        shake("Qubiqoin/test/phrase-entropy/TEST", &[i], &mut e);
        e
    }

    /// TEST phrase number `i`.
    pub(crate) fn test_phrase(i: u8) -> RecoveryPhrase {
        RecoveryPhrase::from_entropy(&test_entropy(i))
    }

    /// A phrase for `entropy` made by upstream's rule: the same layout, the
    /// checksum under upstream's tag. (An inline copy of
    /// `krypton-wallet-core/src/keys.rs::encode_v2`.)
    fn upstream_phrase(entropy: &[u8; ENTROPY_LEN]) -> String {
        let h = tagged("Krypton/phrase/v2/checksum", entropy);
        let sum = u32::from_be_bytes([0, h[0], h[1], h[2]]);
        let mut bits: Vec<u8> = Vec::with_capacity(408);
        let mut push = |v: u32, n: usize| {
            for i in (0..n).rev() {
                bits.push(((v >> i) & 1) as u8);
            }
        };
        for b in entropy {
            push(*b as u32, 8);
        }
        push(sum, 24);
        bits.chunks(17)
            .map(|c| {
                let v = c.iter().fold(0u32, |a, b| (a << 1) | *b as u32);
                format!("{}-{:02}", word_list()[(v >> 6) as usize], v & 63)
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Asserts that `rendered` contains no token of `phrase` and not its
    /// entropy or master seed in hexadecimal.
    pub(crate) fn assert_no_secret(rendered: &str, phrase: &RecoveryPhrase) {
        let lower = rendered.to_lowercase();
        for t in phrase.tokens() {
            assert!(!lower.contains(t.as_str()), "a token leaked: {rendered}");
        }
        let entropy = hex::encode(phrase.entropy());
        assert!(!lower.contains(&entropy[..16]), "entropy leaked");
        let seed = hex::encode(*phrase.master_seed("").seed);
        assert!(!lower.contains(&seed[..16]), "master seed leaked");
    }

    /// Every fixed error text, rendered with positions that say nothing.
    fn fixed_vocabulary() -> String {
        let fixed = [
            PhraseError::Empty,
            PhraseError::WordCount { found: 0 },
            PhraseError::NonAscii { position: 0 },
            PhraseError::MissingSuffix { position: 0 },
            PhraseError::UnknownWord { position: 0 },
            PhraseError::BadSuffix { position: 0 },
            PhraseError::Position { position: 0 },
            PhraseError::MixedFormat,
            PhraseError::Checksum,
        ];
        let mut out = String::new();
        for e in fixed {
            let w = WalletError::from(e);
            out.push_str(&format!("{e} {e:?} {w} {w:?} ").to_lowercase());
        }
        out
    }

    #[test]
    fn word_list_is_sorted_unique_and_short() {
        let w = word_list();
        assert_eq!(w.len(), 2048);
        assert!(w.windows(2).all(|p| p[0] < p[1]));
        assert!(w.iter().all(|x| !x.is_empty() && x.len() <= MAX_WORD_LEN));
        assert!(w.iter().all(|x| x.bytes().all(|b| b.is_ascii_lowercase())));
        for (i, x) in w.iter().enumerate() {
            assert_eq!(find_word(x), Some(i as u16));
            assert_eq!(find_word(&x.to_uppercase()), Some(i as u16));
        }
        assert_eq!(find_word(""), None);
        assert_eq!(find_word("abandonx"), None);
        assert_eq!(find_word("notaword"), None);
        assert_eq!(find_word("abandonabandon"), None);
    }

    #[test]
    fn round_trip_and_canonical_form() {
        for i in 0..40u8 {
            let p = test_phrase(i);
            let text = p.to_text();
            let tokens: Vec<&str> = text.split(' ').collect();
            assert_eq!(tokens.len(), PHRASE_WORDS);
            for t in &tokens {
                let (w, n) = t.split_once('-').unwrap();
                assert!(word_list().contains(&w));
                assert_eq!(n.len(), 2);
                assert!(n.parse::<u32>().unwrap() < 64);
            }
            let back = RecoveryPhrase::parse(&text).unwrap();
            assert_eq!(back.entropy(), p.entropy());
            assert_eq!(*back.to_text(), *text);
            // Upper case and the numbered layouts parse to the same phrase.
            let upper = text.to_uppercase();
            assert_eq!(
                RecoveryPhrase::parse(&upper).unwrap().entropy(),
                p.entropy()
            );
            let numbered = p.to_numbered_text();
            assert!(numbered.starts_with("1. "));
            assert!(numbered.contains("\n24. "));
            assert_eq!(
                RecoveryPhrase::parse(&numbered).unwrap().entropy(),
                p.entropy()
            );
            let attached: String = tokens
                .iter()
                .enumerate()
                .map(|(i, t)| format!("{}.{t}\t", i + 1))
                .collect();
            assert_eq!(
                RecoveryPhrase::parse(&attached).unwrap().entropy(),
                p.entropy()
            );
        }
    }

    #[test]
    fn layout_is_entropy_then_checksum_in_17_bit_groups() {
        // All-zero entropy: every token before the checksum is word 0, 00.
        let p = RecoveryPhrase::from_entropy(&[0u8; ENTROPY_LEN]);
        let tokens = p.tokens();
        for t in &tokens[..22] {
            assert_eq!(t.as_str(), "abandon-00");
        }
        // 384 = 22 * 17 + 10: token 22 holds ten entropy bits and the first
        // seven checksum bits; token 23 holds the last seventeen.
        let c = checksum(&[0u8; ENTROPY_LEN]);
        let sum = u32::from_be_bytes([0, c[0], c[1], c[2]]);
        let t22 = sum >> 17;
        let t23 = sum & 0x1ffff;
        assert_eq!(
            tokens[22].as_str(),
            format!("{}-{:02}", word_list()[(t22 >> 6) as usize], t22 & 63)
        );
        assert_eq!(
            tokens[23].as_str(),
            format!("{}-{:02}", word_list()[(t23 >> 6) as usize], t23 & 63)
        );
        // The checksum tag is the QUBIQOIN one.
        assert_eq!(
            c,
            tagged("Qubiqoin/phrase/v1/checksum", &[0u8; ENTROPY_LEN])[..3]
        );
    }

    #[test]
    fn white_space_of_any_kind_separates() {
        let p = test_phrase(1);
        let tokens = p.tokens();
        let seps = [
            " ", "\n", "\t", "\r\n", "  ", "\u{a0}", "\u{2003}", "\u{3000}",
        ];
        let mut text = String::from("\u{2003} ");
        for (i, t) in tokens.iter().enumerate() {
            text.push_str(t);
            text.push_str(seps[i % seps.len()]);
        }
        assert_eq!(RecoveryPhrase::parse(&text).unwrap().entropy(), p.entropy());
        // Commas and other punctuation are not separators.
        let commas = p.to_text().replace(' ', ", ");
        assert!(RecoveryPhrase::parse(&commas).is_err());
        // A zero-width space is not white space: it is a non-ASCII character
        // inside a token.
        let zw = p.to_text().replacen(' ', "\u{200b} ", 1);
        assert_eq!(
            RecoveryPhrase::parse(&zw).unwrap_err(),
            PhraseError::NonAscii { position: 1 }
        );
    }

    #[test]
    fn every_single_token_corruption_is_detected() {
        let p = test_phrase(2);
        let tokens: Vec<String> = p.tokens().iter().map(|t| t.to_string()).collect();
        let mut tried = 0u32;
        for i in 0..PHRASE_WORDS {
            let (w, n) = tokens[i].split_once('-').unwrap();
            let n: u32 = n.parse().unwrap();
            // Every other number.
            for other in (0..64).filter(|o| *o != n) {
                let mut t = tokens.clone();
                t[i] = format!("{w}-{other:02}");
                assert_eq!(
                    RecoveryPhrase::parse(&t.join(" ")).unwrap_err(),
                    PhraseError::Checksum,
                    "token {i} number {other}"
                );
                tried += 1;
            }
            // Thirty-two other words, spread over the list.
            let idx = find_word(w).unwrap() as usize;
            for k in 1..=32usize {
                let other = word_list()[(idx + k * 61) % 2048];
                let mut t = tokens.clone();
                t[i] = format!("{other}-{n:02}");
                assert_eq!(
                    RecoveryPhrase::parse(&t.join(" ")).unwrap_err(),
                    PhraseError::Checksum,
                    "token {i} word {k}"
                );
                tried += 1;
            }
        }
        assert_eq!(tried, 24 * (63 + 32));
        // Two tokens exchanged.
        let mut t = tokens.clone();
        t.swap(0, 1);
        if t[0] != t[1] {
            assert_eq!(
                RecoveryPhrase::parse(&t.join(" ")).unwrap_err(),
                PhraseError::Checksum
            );
        }
    }

    #[test]
    fn a_phrase_without_numbers_is_refused() {
        let p = test_phrase(3);
        let tokens: Vec<String> = p.tokens().iter().map(|t| t.to_string()).collect();
        // The words alone, as a BIP-39 phrase would look.
        let words: Vec<&str> = tokens
            .iter()
            .map(|t| t.split('-').next().unwrap())
            .collect();
        assert_eq!(
            RecoveryPhrase::parse(&words.join(" ")).unwrap_err(),
            PhraseError::MissingSuffix { position: 1 }
        );
        // A real BIP-39 test phrase (all-zero entropy) has no numbers either.
        let bip39 = "abandon abandon abandon abandon abandon abandon abandon abandon abandon \
                     abandon abandon abandon abandon abandon abandon abandon abandon abandon \
                     abandon abandon abandon abandon abandon art";
        assert_eq!(
            RecoveryPhrase::parse(bip39).unwrap_err(),
            PhraseError::MissingSuffix { position: 1 }
        );
        // One token without its number, at each position.
        for i in 0..PHRASE_WORDS {
            let mut t = tokens.clone();
            t[i] = words[i].to_string();
            assert_eq!(
                RecoveryPhrase::parse(&t.join(" ")).unwrap_err(),
                PhraseError::MissingSuffix { position: i + 1 }
            );
            // Upstream also accepted `word42` without the hyphen. Not here.
            let mut t = tokens.clone();
            t[i] = tokens[i].replace('-', "");
            assert_eq!(
                RecoveryPhrase::parse(&t.join(" ")).unwrap_err(),
                PhraseError::MissingSuffix { position: i + 1 }
            );
        }
        // Numbers out of range or malformed.
        for bad in ["64", "99", "7", "007", "", "0x", "-1", "1 "] {
            let mut t = tokens.clone();
            t[4] = format!("{}-{bad}", words[4]);
            let err = RecoveryPhrase::parse(&t.join(" ")).unwrap_err();
            assert!(
                matches!(
                    err,
                    PhraseError::BadSuffix { position: 5 } | PhraseError::WordCount { .. }
                ),
                "{bad:?}: {err:?}"
            );
        }
        // A word that is not in the list.
        let mut t = tokens.clone();
        t[9] = "qubiqoin-07".into();
        assert_eq!(
            RecoveryPhrase::parse(&t.join(" ")).unwrap_err(),
            PhraseError::UnknownWord { position: 10 }
        );
    }

    #[test]
    fn upstream_phrases_are_refused() {
        for i in 0..64u8 {
            let e = test_entropy(i);
            let theirs = upstream_phrase(&e);
            // Same words and numbers for the entropy part, another checksum.
            let ours = RecoveryPhrase::from_entropy(&e).to_text();
            assert_ne!(theirs, *ours);
            assert_eq!(
                theirs.split(' ').take(22).collect::<Vec<_>>(),
                ours.split(' ').take(22).collect::<Vec<_>>()
            );
            assert_eq!(
                RecoveryPhrase::parse(&theirs).unwrap_err(),
                PhraseError::Checksum,
                "an upstream phrase was accepted"
            );
        }
    }

    #[test]
    fn unicode_and_mixed_formats_are_refused() {
        let p = test_phrase(4);
        let tokens: Vec<String> = p.tokens().iter().map(|t| t.to_string()).collect();
        let with = |i: usize, s: String| {
            let mut t = tokens.clone();
            t[i] = s;
            t.join(" ")
        };
        // A Cyrillic letter that looks like a Latin one, a full-width digit,
        // a non-ASCII hyphen, a combining mark.
        let first = tokens[0].clone();
        let look_alike = first.replacen(&first[..1], "\u{430}", 1);
        assert_eq!(
            RecoveryPhrase::parse(&with(0, look_alike)).unwrap_err(),
            PhraseError::NonAscii { position: 1 }
        );
        let wide_digit = format!("{}\u{ff11}", &tokens[6][..tokens[6].len() - 1]);
        assert_eq!(
            RecoveryPhrase::parse(&with(6, wide_digit)).unwrap_err(),
            PhraseError::NonAscii { position: 7 }
        );
        let dash = tokens[11].replace('-', "\u{2010}");
        assert_eq!(
            RecoveryPhrase::parse(&with(11, dash)).unwrap_err(),
            PhraseError::NonAscii { position: 12 }
        );
        let combining = format!("{}\u{301}", tokens[23]);
        assert_eq!(
            RecoveryPhrase::parse(&with(23, combining)).unwrap_err(),
            PhraseError::NonAscii { position: 24 }
        );
        // Positions on some tokens only.
        let mut t = tokens.clone();
        t[5] = format!("6.{}", tokens[5]);
        assert_eq!(
            RecoveryPhrase::parse(&t.join(" ")).unwrap_err(),
            PhraseError::MixedFormat
        );
        let mut t: Vec<String> = tokens
            .iter()
            .enumerate()
            .map(|(i, t)| format!("{}.{t}", i + 1))
            .collect();
        t[7] = tokens[7].clone();
        assert_eq!(
            RecoveryPhrase::parse(&t.join(" ")).unwrap_err(),
            PhraseError::MixedFormat
        );
        // Positions out of order, repeated, missing, or with a leading zero.
        let numbered = |f: &dyn Fn(usize) -> String| -> String {
            tokens
                .iter()
                .enumerate()
                .map(|(i, t)| format!("{} {t}", f(i + 1)))
                .collect::<Vec<_>>()
                .join("\n")
        };
        assert!(RecoveryPhrase::parse(&numbered(&|i| format!("{i}."))).is_ok());
        let swapped = numbered(&|i| match i {
            3 => "4.".into(),
            4 => "3.".into(),
            _ => format!("{i}."),
        });
        assert_eq!(
            RecoveryPhrase::parse(&swapped).unwrap_err(),
            PhraseError::Position { position: 3 }
        );
        let repeated = numbered(&|i| if i == 9 { "8.".into() } else { format!("{i}.") });
        assert_eq!(
            RecoveryPhrase::parse(&repeated).unwrap_err(),
            PhraseError::Position { position: 9 }
        );
        let zero = numbered(&|i| format!("{i:02}."));
        assert!(RecoveryPhrase::parse(&zero).is_err());
        let other_style = numbered(&|i| format!("{i})"));
        assert!(RecoveryPhrase::parse(&other_style).is_err());
        let missing_marker = numbered(&|i| format!("{i}.")).replacen("\n17. ", "\n", 1);
        assert_eq!(
            RecoveryPhrase::parse(&missing_marker).unwrap_err(),
            PhraseError::Position { position: 17 }
        );
        // Wrong counts.
        assert_eq!(RecoveryPhrase::parse("").unwrap_err(), PhraseError::Empty);
        assert_eq!(
            RecoveryPhrase::parse(" \n\t ").unwrap_err(),
            PhraseError::Empty
        );
        assert_eq!(
            RecoveryPhrase::parse(&tokens[..23].join(" ")).unwrap_err(),
            PhraseError::WordCount { found: 23 }
        );
        let mut long = tokens.clone();
        long.push(tokens[0].clone());
        assert_eq!(
            RecoveryPhrase::parse(&long.join(" ")).unwrap_err(),
            PhraseError::WordCount { found: 25 }
        );
    }

    #[test]
    fn errors_never_echo_the_phrase() {
        let p = test_phrase(5);
        let tokens: Vec<String> = p.tokens().iter().map(|t| t.to_string()).collect();
        let mut cases: Vec<String> = Vec::new();
        for i in [0usize, 7, 23] {
            let (w, n) = tokens[i].split_once('-').unwrap();
            let mut put = |s: String| {
                let mut t = tokens.clone();
                t[i] = s;
                cases.push(t.join(" "));
            };
            put(w.to_string());
            put(format!("{w}-64"));
            put(format!("{w}x-{n}"));
            put(format!("{w}\u{e9}-{n}"));
            put(format!("{}-{n}", if w == "zoo" { "zone" } else { "zoo" }));
            put(format!("9.{w}-{n}"));
        }
        cases.push(tokens[..10].join(" "));
        cases.push(format!("{} {}", tokens.join(" "), tokens[3]));
        cases.push(upstream_phrase(p.entropy()));
        assert!(cases.len() >= 20);
        // A word of the phrase may appear in an error only if it is part of
        // the fixed text of the errors (which contain a few list words, such
        // as "word" and "number", whatever the phrase is).
        let vocabulary = fixed_vocabulary();
        let phrase_words: Vec<String> = tokens
            .iter()
            .map(|t| t.split('-').next().unwrap().to_string())
            .collect();
        let mut kinds = std::collections::HashSet::new();
        for text in &cases {
            let err = RecoveryPhrase::parse(text).unwrap_err();
            kinds.insert(std::mem::discriminant(&err));
            let wallet_err = WalletError::from(err);
            for rendered in [
                format!("{err}"),
                format!("{err:?}"),
                format!("{wallet_err}"),
                format!("{wallet_err:?}"),
            ] {
                assert_no_secret(&rendered, &p);
                let lower = rendered.to_lowercase();
                for w in phrase_words.iter().filter(|w| w.len() >= 4) {
                    if !vocabulary.contains(w.as_str()) {
                        assert!(!lower.contains(w.as_str()), "a word leaked: {rendered}");
                    }
                }
                // The numbers of the phrase do not appear as `-NN` either.
                assert!(!lower.contains('-'), "{rendered}");
            }
        }
        assert!(kinds.len() >= 6, "the cases cover few error kinds");
    }

    #[test]
    fn secret_types_print_nothing() {
        let p = test_phrase(6);
        let seed = p.master_seed("TEST passphrase");
        let key_seed = seed.key_seed(Network::Devnet, &KeyPath::new(0, Purpose::Receive, 0));
        for rendered in [format!("{p:?}"), format!("{seed:?}")] {
            assert_no_secret(&rendered, &p);
            assert!(rendered.contains("redacted"));
            assert!(!rendered.contains("TEST passphrase"));
            assert!(!rendered.contains(&hex::encode(&key_seed[..8])));
            assert!(!rendered.contains(&hex::encode(&seed.seed[..8])));
        }
    }

    struct FailingRng;
    impl RngCore for FailingRng {
        fn next_u32(&mut self) -> u32 {
            0
        }
        fn next_u64(&mut self) -> u64 {
            0
        }
        fn fill_bytes(&mut self, dest: &mut [u8]) {
            dest.fill(0);
        }
        fn try_fill_bytes(
            &mut self,
            _dest: &mut [u8],
        ) -> core::result::Result<(), rand_core::Error> {
            Err(rand_core::Error::from(
                core::num::NonZeroU32::new(rand_core::Error::CUSTOM_START + 1).unwrap(),
            ))
        }
    }

    struct ZeroRng;
    impl RngCore for ZeroRng {
        fn next_u32(&mut self) -> u32 {
            0
        }
        fn next_u64(&mut self) -> u64 {
            0
        }
        fn fill_bytes(&mut self, dest: &mut [u8]) {
            dest.fill(0);
        }
        fn try_fill_bytes(
            &mut self,
            dest: &mut [u8],
        ) -> core::result::Result<(), rand_core::Error> {
            dest.fill(0);
            Ok(())
        }
    }

    #[test]
    fn a_failing_random_number_generator_is_a_hard_error() {
        assert_eq!(
            RecoveryPhrase::generate_with(&mut FailingRng).unwrap_err(),
            WalletError::Randomness
        );
        assert_eq!(
            RecoveryPhrase::generate_with(&mut ZeroRng).unwrap_err(),
            WalletError::Randomness
        );
        // The operating system's generator works and gives different phrases.
        let a = RecoveryPhrase::generate().unwrap();
        let b = RecoveryPhrase::generate().unwrap();
        assert_ne!(a.entropy(), b.entropy());
        assert_eq!(
            RecoveryPhrase::parse(&a.to_text()).unwrap().entropy(),
            a.entropy()
        );
    }

    #[test]
    fn derivation_is_the_documented_construction() {
        let p = test_phrase(7);
        let seed = p.master_seed("");
        // master = SHAKE256(tag-prefix || entropy || 0x00 || passphrase).
        let mut ikm = p.entropy().to_vec();
        ikm.push(0);
        let mut want = [0u8; 64];
        shake("Qubiqoin/phrase/v1/seed", &ikm, &mut want);
        assert_eq!(*seed.seed, want);
        let with_pass = p.master_seed("correct horse");
        ikm.extend_from_slice(b"correct horse");
        shake("Qubiqoin/phrase/v1/seed", &ikm, &mut want);
        assert_eq!(*with_pass.seed, want);
        assert_ne!(*seed.seed, *with_pass.seed);

        // key seed = SHAKE256(tag-prefix(path tag) || master)[0..128].
        let path = KeyPath::new(3, Purpose::Change, 17);
        assert_eq!(
            path.tag(Network::Testnet),
            "Qubiqoin/key/v1/testnet/3/change/17"
        );
        assert_eq!(path.to_string(), "3/change/17");
        let mut want = [0u8; 128];
        shake(
            "Qubiqoin/key/v1/testnet/3/change/17",
            &*seed.seed,
            &mut want,
        );
        assert_eq!(*seed.key_seed(Network::Testnet, &path), want);
        let tags: Vec<String> = Purpose::ALL
            .iter()
            .map(|p| KeyPath::new(0, *p, 0).tag(Network::Mainnet))
            .collect();
        assert_eq!(
            tags,
            [
                "Qubiqoin/key/v1/mainnet/0/receive/0",
                "Qubiqoin/key/v1/mainnet/0/change/0",
                "Qubiqoin/key/v1/mainnet/0/mining/0",
                "Qubiqoin/key/v1/mainnet/0/name/0",
                "Qubiqoin/key/v1/mainnet/0/swap/0",
                "Qubiqoin/key/v1/mainnet/0/identity/0",
            ]
        );
        for p in Purpose::ALL {
            assert_eq!(Purpose::from_code(p.code()), Some(p));
        }
        assert_eq!(Purpose::from_code(6), None);
    }

    /// Expected values computed independently with Python's hashlib for the
    /// TEST entropy `00 01 .. 2f`:
    ///
    /// ```text
    /// H(tag, data)      = sha3_256(struct.pack('<H', len(tag)) + tag + data)
    /// XOF(tag, data, n) = shake_256(struct.pack('<H', len(tag)) + tag + data).digest(n)
    /// ```
    ///
    /// The same values are in `docs/spec/wallet-keys.md`, section 7.
    #[test]
    fn known_answers_from_an_independent_implementation() {
        let entropy: [u8; ENTROPY_LEN] = core::array::from_fn(|i| i as u8);
        let p = RecoveryPhrase::from_entropy(&entropy);
        assert_eq!(hex::encode(checksum(&entropy)), "06c8bb");
        // (index of the word in the list, number) of the 24 tokens.
        let want: [(u16, u32); PHRASE_WORDS] = [
            (0, 2),
            (32, 12),
            (128, 40),
            (385, 48),
            (1028, 33),
            (523, 3),
            (26, 7),
            (60, 16),
            (136, 36),
            (305, 16),
            (674, 48),
            (1478, 1),
            (1165, 3),
            (796, 7),
            (572, 15),
            (1152, 33),
            (273, 6),
            (578, 20),
            (1220, 57),
            (522, 18),
            (1301, 37),
            (1069, 11),
            (1118, 3),
            (802, 59),
        ];
        let tokens = p.tokens();
        assert_eq!(tokens.len(), PHRASE_WORDS);
        for (t, (word, number)) in tokens.iter().zip(want) {
            let (w, n) = t.split_once('-').unwrap();
            assert_eq!(find_word(w), Some(word));
            assert_eq!(n.parse::<u32>().unwrap(), number);
        }
        assert_eq!(tokens[0].as_str(), "abandon-02");
        assert_eq!(
            RecoveryPhrase::parse(&p.to_text()).unwrap().entropy(),
            &entropy
        );
        let master = p.master_seed("");
        assert_eq!(
            hex::encode(*master.seed),
            "aa12b944bd1166217a401e8f286caa3f8410f36fced8f4354926c50076c08bfa\
             13626c6fcd35e3765fb9c3d1a9c81e4257c225ade2997664321078aee90ce936"
        );
        let with_pass = p.master_seed("TEST passphrase");
        assert_eq!(
            hex::encode(*with_pass.seed),
            "73391e9c8f498ec33e04426337229900606b70a05393d93c04495a730bf6c08f\
             712b42d6a5ca35b10fd610ad53ce53da2573d9621fb9036c46004cf36f3f6884"
        );
        assert_eq!(
            hex::encode(*master.key_seed(Network::Devnet, &KeyPath::new(0, Purpose::Receive, 0))),
            "fa5931c817473d955f43a6a6d2eb543721cf1f8a4f9cd95aff2ed9d6d463ef52\
             b53a2fa899b08b1bb68908e44ba69931d9faaa00329efa7fd1a1cbe1f4cf3491\
             438a21e460a55a2689070a79df9d48289f24c03357ea25e74c19de83b07a83a3\
             0087c192deb04b9d164400ba5178ef0872aaf9f4347633dff86d5e78a12a8b78"
        );
        assert_eq!(
            hex::encode(*with_pass.key_seed(
                Network::Mainnet,
                &KeyPath::new(7, Purpose::Identity, u32::MAX)
            )),
            "4d3c185df70f63833b334106e261ebc7d516a0d00045684ce8767a63defb5586\
             1e510a39ce7503ee1cbf7ef7656150387a064e236a773365f78cdf8ef7c0d620\
             89de44a8e6e2e65608caa1bfa28f82b8a239433ca109ab29f4cd477ce7c8bc95\
             8ccc9b082bd3cd2820192c6d1e5f43ead69db72999e3c6d9f4807763fc9821e4"
        );
        assert_eq!(
            hex::encode(master.wallet_id(Network::Devnet, 0)),
            "f1eda4294ea378adadb7948c770e25bed7df22957cf9ef322454208918b24e21"
        );
    }

    #[test]
    fn derivation_separates_everything() {
        let seed = test_phrase(8).master_seed("");
        let base = KeyPath::new(0, Purpose::Receive, 0);
        let s = |seed: &MasterSeed, n: Network, p: KeyPath| seed.key_seed(n, &p).to_vec();
        let reference = s(&seed, Network::Devnet, base);
        let mut all = vec![reference.clone()];
        all.push(s(&seed, Network::Testnet, base));
        all.push(s(&seed, Network::Mainnet, base));
        all.push(s(
            &seed,
            Network::Devnet,
            KeyPath::new(1, Purpose::Receive, 0),
        ));
        all.push(s(
            &seed,
            Network::Devnet,
            KeyPath::new(0, Purpose::Receive, 1),
        ));
        for p in Purpose::ALL.into_iter().skip(1) {
            all.push(s(&seed, Network::Devnet, KeyPath::new(0, p, 0)));
        }
        all.push(s(&test_phrase(8).master_seed("x"), Network::Devnet, base));
        all.push(s(&test_phrase(9).master_seed(""), Network::Devnet, base));
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                assert_ne!(a, b);
                // No 32-byte part is shared either.
                for part in a.chunks(32) {
                    assert!(!b.chunks(32).any(|q| q == part));
                }
            }
        }
        // The ML-DSA part and the three SLH-DSA parts of one seed differ.
        let parts: Vec<&[u8]> = reference.chunks(32).collect();
        assert_eq!(parts.len(), 4);
        for (i, a) in parts.iter().enumerate() {
            for b in &parts[i + 1..] {
                assert_ne!(a, b);
            }
        }
        assert_ne!(
            seed.wallet_id(Network::Devnet, 0),
            seed.wallet_id(Network::Testnet, 0)
        );
        assert_ne!(
            seed.wallet_id(Network::Devnet, 0),
            seed.wallet_id(Network::Devnet, 1)
        );
        assert_ne!(
            *seed.derive_secret("Qubiqoin/test/a", b"x"),
            *seed.derive_secret("Qubiqoin/test/b", b"x")
        );
    }

    #[test]
    fn key_bundles_are_a_function_of_phrase_and_path() {
        let seed = test_phrase(10).master_seed("");
        let path = KeyPath::new(0, Purpose::Receive, 2);
        let a = seed.secret_bundle(Network::Devnet, &path).public();
        let b = test_phrase(10)
            .master_seed("")
            .secret_bundle(Network::Devnet, &path)
            .public();
        assert_eq!(a, b);
        assert_eq!(a.key_id(), b.key_id());
        // Exactly the bundle of the documented seed bytes.
        let direct = SecretBundle::from_seed(&seed.key_seed(Network::Devnet, &path)).public();
        assert_eq!(a, direct);
        assert_eq!(KeyBundle::from_bytes(&a.to_bytes()).unwrap(), a);
        let other = seed
            .secret_bundle(Network::Devnet, &KeyPath::new(0, Purpose::Change, 2))
            .public();
        assert_ne!(a.key_id(), other.key_id());
        assert_ne!(a.ml_pk(), other.ml_pk());
        assert_ne!(a.slh_pk(), other.slh_pk());
    }
}
