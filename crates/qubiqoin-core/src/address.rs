//! Addresses (specification section 7).
//!
//! An address encodes a 32-byte policy commitment with Bech32m (BIP-350
//! checksum constant, BIP-173 character set):
//!
//! ```text
//! address = bech32m( hrp, [0] || convertbits(commitment, 8 -> 5, pad = true) )
//! ```
//!
//! Bech32m is implemented here and checked against every test vector
//! published in BIP-350 (see the tests of this module). Nothing of the
//! upstream address format (shielded addresses with a KEM key) remains.

use crate::params::Network;
use crate::{CoreError, Hash32, Result};

const CHARSET: &[u8; 32] = b"qpzry9x8gf2tvdw0s3jn54khce6mua7l";
const BECH32M_CONST: u32 = 0x2bc8_30a3;
const GENERATOR: [u32; 5] = [
    0x3b6a_57b2,
    0x2650_8e6d,
    0x1ea1_19fa,
    0x3d42_33dd,
    0x2a14_62b3,
];
/// Longest Bech32 string (BIP-173).
const MAX_LEN: usize = 90;
const CHECKSUM_LEN: usize = 6;

/// Program type "policy commitment": the leading 5-bit value of an address.
pub const PROGRAM_POLICY_COMMITMENT: u8 = 0;
/// 5-bit groups of a 32-byte commitment (256 bits, padded to 260).
const COMMITMENT_GROUPS: usize = 52;

fn polymod_step(chk: u32, v: u8) -> u32 {
    let top = chk >> 25;
    let mut chk = ((chk & 0x01ff_ffff) << 5) ^ v as u32;
    for (i, g) in GENERATOR.iter().enumerate() {
        if (top >> i) & 1 == 1 {
            chk ^= g;
        }
    }
    chk
}

/// Checksum state after the expanded human-readable part.
fn polymod_hrp(hrp: &[u8]) -> u32 {
    let mut chk = 1u32;
    for c in hrp {
        chk = polymod_step(chk, c >> 5);
    }
    chk = polymod_step(chk, 0);
    for c in hrp {
        chk = polymod_step(chk, c & 31);
    }
    chk
}

fn hrp_is_valid(hrp: &[u8]) -> bool {
    !hrp.is_empty() && hrp.len() <= 83 && hrp.iter().all(|c| (33..=126).contains(c))
}

/// Encodes `data` (5-bit values) under the lower-case `hrp`.
pub fn bech32m_encode(hrp: &str, data: &[u8]) -> Result<String> {
    let h = hrp.as_bytes();
    if !hrp_is_valid(h) || h.iter().any(|c| c.is_ascii_uppercase()) {
        return Err(CoreError::Invalid("invalid human-readable part"));
    }
    if data.iter().any(|v| *v > 31) {
        return Err(CoreError::Invalid("bech32m data value out of range"));
    }
    if h.len() + 1 + data.len() + CHECKSUM_LEN > MAX_LEN {
        return Err(CoreError::Invalid("bech32m string too long"));
    }
    let mut chk = polymod_hrp(h);
    for v in data {
        chk = polymod_step(chk, *v);
    }
    for _ in 0..CHECKSUM_LEN {
        chk = polymod_step(chk, 0);
    }
    chk ^= BECH32M_CONST;
    let mut out = String::with_capacity(h.len() + 1 + data.len() + CHECKSUM_LEN);
    out.push_str(hrp);
    out.push('1');
    let symbol = |v: u32| CHARSET.get((v & 31) as usize).map_or('q', |c| *c as char);
    for v in data {
        out.push(symbol(*v as u32));
    }
    for i in 0..CHECKSUM_LEN {
        out.push(symbol(chk >> (5 * (CHECKSUM_LEN - 1 - i))));
    }
    Ok(out)
}

/// Decodes a Bech32m string into its lower-cased human-readable part and its
/// data (5-bit values, checksum removed).
///
/// Rejects: more than 90 characters, characters outside `33..=126`, mixed
/// case, a missing separator, an empty human-readable part, fewer than six
/// checksum characters, characters outside the character set, and a wrong
/// checksum (including a valid Bech32 checksum).
pub fn bech32m_decode(s: &str) -> Result<(String, Vec<u8>)> {
    let bad = |m| Err(CoreError::Decode(m));
    let b = s.as_bytes();
    if b.len() > MAX_LEN {
        return bad("address too long");
    }
    if b.iter().any(|c| !(33..=126).contains(c)) {
        return bad("address has a character out of range");
    }
    let has_lower = b.iter().any(|c| c.is_ascii_lowercase());
    let has_upper = b.iter().any(|c| c.is_ascii_uppercase());
    if has_lower && has_upper {
        return bad("address mixes upper and lower case");
    }
    let lower: Vec<u8> = b.iter().map(|c| c.to_ascii_lowercase()).collect();
    let Some(sep) = lower.iter().rposition(|c| *c == b'1') else {
        return bad("address has no separator");
    };
    let (hrp, rest) = lower.split_at(sep);
    let data_part = rest.get(1..).unwrap_or(&[]);
    if !hrp_is_valid(hrp) {
        return bad("address has an empty human-readable part");
    }
    if data_part.len() < CHECKSUM_LEN {
        return bad("address checksum too short");
    }
    let mut chk = polymod_hrp(hrp);
    let mut values = Vec::with_capacity(data_part.len());
    for c in data_part {
        let Some(v) = CHARSET.iter().position(|x| x == c) else {
            return bad("address has an invalid character");
        };
        chk = polymod_step(chk, v as u8);
        values.push(v as u8);
    }
    if chk != BECH32M_CONST {
        return bad("address checksum mismatch");
    }
    values.truncate(values.len() - CHECKSUM_LEN);
    let hrp = String::from_utf8(hrp.to_vec())
        .map_err(|_| CoreError::Decode("address has a character out of range"))?;
    Ok((hrp, values))
}

/// Regroups bits: 8 -> 5 with padding when encoding, 5 -> 8 without when
/// decoding. Without padding, leftover bits must be fewer than `from` and
/// all zero.
pub fn convert_bits(data: &[u8], from: u32, to: u32, pad: bool) -> Result<Vec<u8>> {
    if !(1..=8).contains(&from) || !(1..=8).contains(&to) {
        return Err(CoreError::Invalid("unsupported bit group size"));
    }
    let mut acc: u32 = 0;
    let mut bits: u32 = 0;
    let max: u32 = (1 << to) - 1;
    let mut out = Vec::with_capacity(data.len() * from as usize / to as usize + 1);
    for v in data {
        let v = *v as u32;
        if v >> from != 0 {
            return Err(CoreError::Decode("bit group value out of range"));
        }
        acc = ((acc << from) | v) & 0xffff;
        bits += from;
        while bits >= to {
            bits -= to;
            out.push(((acc >> bits) & max) as u8);
        }
    }
    if pad {
        if bits > 0 {
            out.push(((acc << (to - bits)) & max) as u8);
        }
    } else if bits >= from {
        return Err(CoreError::Decode("address has too many padding bits"));
    } else if (acc << (to - bits)) & max != 0 {
        return Err(CoreError::Decode("address has non-zero padding bits"));
    }
    Ok(out)
}

/// A policy commitment on one network.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Address {
    pub network: Network,
    pub commitment: Hash32,
}

impl Address {
    pub fn new(network: Network, commitment: Hash32) -> Self {
        Self {
            network,
            commitment,
        }
    }

    /// The lower-case Bech32m string.
    pub fn encode(&self) -> String {
        let mut data = Vec::with_capacity(1 + COMMITMENT_GROUPS);
        data.push(PROGRAM_POLICY_COMMITMENT);
        // 8 -> 5 with padding cannot fail for byte input.
        data.extend(convert_bits(&self.commitment, 8, 5, true).unwrap_or_default());
        bech32m_encode(self.network.params().address_hrp, &data).unwrap_or_default()
    }

    /// Decodes an address of any network; the network is the one whose
    /// human-readable part the address carries.
    pub fn decode(s: &str) -> Result<Self> {
        let (hrp, data) = bech32m_decode(s)?;
        let Some(network) = Network::ALL
            .into_iter()
            .find(|n| n.params().address_hrp == hrp)
        else {
            return Err(CoreError::Decode("address is for an unknown network"));
        };
        let Some((program, groups)) = data.split_first() else {
            return Err(CoreError::Decode("address has no data"));
        };
        if *program != PROGRAM_POLICY_COMMITMENT {
            return Err(CoreError::Decode("unknown address program type"));
        }
        if groups.len() != COMMITMENT_GROUPS {
            return Err(CoreError::Decode("address payload must be 32 bytes"));
        }
        let commitment: Hash32 = convert_bits(groups, 5, 8, false)?
            .try_into()
            .map_err(|_| CoreError::Decode("address payload must be 32 bytes"))?;
        Ok(Self {
            network,
            commitment,
        })
    }

    /// Decodes an address that must belong to `network`.
    pub fn decode_for(network: Network, s: &str) -> Result<Self> {
        let a = Self::decode(s)?;
        if a.network != network {
            return Err(CoreError::Decode("address is for another network"));
        }
        Ok(a)
    }
}

impl core::fmt::Display for Address {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(&self.encode())
    }
}

impl core::str::FromStr for Address {
    type Err = CoreError;
    fn from_str(s: &str) -> Result<Self> {
        Self::decode(s)
    }
}

/// The displayed form of a Q-ID name: `name.q`. Fails for anything that is
/// not a well-formed name (section 9.1).
pub fn qid_display(name: &[u8]) -> Result<String> {
    if !crate::names::is_valid_name(name) {
        return Err(CoreError::Invalid("malformed name"));
    }
    let mut s =
        String::from_utf8(name.to_vec()).map_err(|_| CoreError::Invalid("malformed name"))?;
    s.push_str(".q");
    Ok(s)
}

/// The name written as `name.q`. Nothing else is accepted: no upper case, no
/// surrounding space, no other suffix.
pub fn qid_parse(s: &str) -> Result<Vec<u8>> {
    let Some(name) = s.strip_suffix(".q") else {
        return Err(CoreError::Decode("a Q-ID name ends with .q"));
    };
    if !crate::names::is_valid_name(name.as_bytes()) {
        return Err(CoreError::Decode("malformed name"));
    }
    Ok(name.as_bytes().to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    // ---- The test vectors published in BIP-350 ----

    const VALID_BECH32M: &[&str] = &[
        "A1LQFN3A",
        "a1lqfn3a",
        "an83characterlonghumanreadablepartthatcontainsthetheexcludedcharactersbioandnumber11sg7hg6",
        "abcdef1l7aum6echk45nj3s0wdvt2fg8x9yrzpqzd3ryx",
        "11llllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllludsr8",
        "split1checkupstagehandshakeupstreamerranterredcaperredlc445v",
        "?1v759aa",
    ];

    const INVALID_BECH32M: &[&str] = &[
        "\u{20}1xj0phk",
        "\u{7f}1g6xzxy",
        "\u{80}1vctc34",
        "an84characterslonghumanreadablepartthatcontainsthetheexcludedcharactersbioandnumber11d6pts4",
        "qyrz8wqd2c9m",
        "1qyrz8wqd2c9m",
        "y1b0jsk6g",
        "lt1igcx5c0",
        "in1muywd",
        "mm1crxm3i",
        "au1s5cgom",
        "M1VUXWEZ",
        "16plkw9",
        "1p2gdwpf",
    ];

    /// (address, scriptPubKey hex): witness version and program.
    const VALID_SEGWIT: &[(&str, &str)] = &[
        (
            "BC1QW508D6QEJXTDG4Y5R3ZARVARY0C5XW7KV8F3T4",
            "0014751e76e8199196d454941c45d1b3a323f1433bd6",
        ),
        (
            "tb1qrp33g0q5c5txsp9arysrx4k6zdkfs4nce4xj0gdcccefvpysxf3q0sl5k7",
            "00201863143c14c5166804bd19203356da136c985678cd4d27a1b8c6329604903262",
        ),
        (
            "bc1pw508d6qejxtdg4y5r3zarvary0c5xw7kw508d6qejxtdg4y5r3zarvary0c5xw7kt5nd6y",
            "5128751e76e8199196d454941c45d1b3a323f1433bd6751e76e8199196d454941c45d1b3a323f1433bd6",
        ),
        ("BC1SW50QGDZ25J", "6002751e"),
        (
            "bc1zw508d6qejxtdg4y5r3zarvaryvaxxpcs",
            "5210751e76e8199196d454941c45d1b3a323",
        ),
        (
            "tb1qqqqqp399et2xygdj5xreqhjjvcmzhxw4aywxecjdzew6hylgvsesrxh6hy",
            "0020000000c4a5cad46221b2a187905e5266362b99d5e91c6ce24d165dab93e86433",
        ),
        (
            "tb1pqqqqp399et2xygdj5xreqhjjvcmzhxw4aywxecjdzew6hylgvsesf3hn0c",
            "5120000000c4a5cad46221b2a187905e5266362b99d5e91c6ce24d165dab93e86433",
        ),
        (
            "bc1p0xlxvlhemja6c4dqv22uapctqupfhlxm9h8z3k2e72q4k9hcz7vqzk5jj0",
            "512079be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798",
        ),
    ];

    const INVALID_SEGWIT: &[&str] = &[
        "tc1p0xlxvlhemja6c4dqv22uapctqupfhlxm9h8z3k2e72q4k9hcz7vq5zuyut",
        "bc1p0xlxvlhemja6c4dqv22uapctqupfhlxm9h8z3k2e72q4k9hcz7vqh2y7hd",
        "tb1z0xlxvlhemja6c4dqv22uapctqupfhlxm9h8z3k2e72q4k9hcz7vqglt7rf",
        "BC1S0XLXVLHEMJA6C4DQV22UAPCTQUPFHLXM9H8Z3K2E72Q4K9HCZ7VQ54WELL",
        "bc1qw508d6qejxtdg4y5r3zarvary0c5xw7kemeawh",
        "tb1q0xlxvlhemja6c4dqv22uapctqupfhlxm9h8z3k2e72q4k9hcz7vq24jc47",
        "bc1p38j9r5y49hruaue7wxjce0updqjuyyx0kh56v8s25huc6995vvpql3jow4",
        "BC130XLXVLHEMJA6C4DQV22UAPCTQUPFHLXM9H8Z3K2E72Q4K9HCZ7VQ7ZWS8R",
        "bc1pw5dgrnzv",
        "bc1p0xlxvlhemja6c4dqv22uapctqupfhlxm9h8z3k2e72q4k9hcz7v8n0nx0muaewav253zgeav",
        "BC1QR508D6QEJXTDG4Y5R3ZARVARYV98GJ9P",
        "tb1p0xlxvlhemja6c4dqv22uapctqupfhlxm9h8z3k2e72q4k9hcz7vq47Zagq",
        "bc1p0xlxvlhemja6c4dqv22uapctqupfhlxm9h8z3k2e72q4k9hcz7v07qwwzcrf",
        "tb1p0xlxvlhemja6c4dqv22uapctqupfhlxm9h8z3k2e72q4k9hcz7vpggkg4j",
        "bc1gmk9yu",
    ];

    /// Bech32 (BIP-173, constant 1) checksum check, only to tell the two
    /// checksums apart in the segwit vectors.
    fn bech32_original_valid(s: &str) -> bool {
        let lower = s.to_ascii_lowercase();
        let Some(sep) = lower.rfind('1') else {
            return false;
        };
        let (hrp, data) = (&lower.as_bytes()[..sep], &lower.as_bytes()[sep + 1..]);
        let mut chk = polymod_hrp(hrp);
        for c in data {
            let Some(v) = CHARSET.iter().position(|x| x == c) else {
                return false;
            };
            chk = polymod_step(chk, v as u8);
        }
        chk == 1
    }

    /// A segwit address decoder (BIP-350 rules) built on the functions of
    /// this module, to run the published address vectors through
    /// `bech32m_decode` and `convert_bits`.
    fn segwit_decode(s: &str) -> Option<(u8, Vec<u8>)> {
        let (hrp, data) = bech32m_decode(s).ok()?;
        if hrp != "bc" && hrp != "tb" {
            return None;
        }
        let (version, groups) = data.split_first()?;
        if *version == 0 || *version > 16 {
            // Version 0 uses Bech32, which this module does not accept.
            return None;
        }
        let program = convert_bits(groups, 5, 8, false).ok()?;
        if program.len() < 2 || program.len() > 40 {
            return None;
        }
        Some((*version, program))
    }

    #[test]
    fn bip350_valid_bech32m_strings() {
        for s in VALID_BECH32M {
            let (hrp, data) = bech32m_decode(s).unwrap_or_else(|e| panic!("{s}: {e}"));
            // Re-encoding gives the lower-case form of the same string.
            assert_eq!(bech32m_encode(&hrp, &data).unwrap(), s.to_ascii_lowercase());
            // No string is valid under both checksums.
            assert!(!bech32_original_valid(s));
        }
    }

    #[test]
    fn bip350_invalid_bech32m_strings() {
        for s in INVALID_BECH32M {
            assert!(bech32m_decode(s).is_err(), "{s:?} must be rejected");
        }
        // The stated reasons, where this decoder distinguishes them.
        let reason = |s: &str| match bech32m_decode(s) {
            Err(CoreError::Decode(m)) => m,
            other => panic!("{s:?}: {other:?}"),
        };
        assert_eq!(
            reason("\u{20}1xj0phk"),
            "address has a character out of range"
        );
        assert_eq!(
            reason("\u{7f}1g6xzxy"),
            "address has a character out of range"
        );
        assert_eq!(
            reason("\u{80}1vctc34"),
            "address has a character out of range"
        );
        assert_eq!(reason(INVALID_BECH32M[3]), "address too long");
        assert_eq!(reason("qyrz8wqd2c9m"), "address has no separator");
        assert_eq!(
            reason("1qyrz8wqd2c9m"),
            "address has an empty human-readable part"
        );
        assert_eq!(reason("y1b0jsk6g"), "address has an invalid character");
        assert_eq!(reason("lt1igcx5c0"), "address has an invalid character");
        assert_eq!(reason("in1muywd"), "address checksum too short");
        assert_eq!(reason("mm1crxm3i"), "address has an invalid character");
        assert_eq!(reason("au1s5cgom"), "address has an invalid character");
        assert_eq!(reason("M1VUXWEZ"), "address checksum mismatch");
        assert_eq!(
            reason("16plkw9"),
            "address has an empty human-readable part"
        );
        assert_eq!(
            reason("1p2gdwpf"),
            "address has an empty human-readable part"
        );
    }

    #[test]
    fn bip350_valid_segwit_addresses() {
        for (addr, spk) in VALID_SEGWIT {
            let spk = hex::decode(spk).unwrap();
            let version = if spk[0] == 0 { 0 } else { spk[0] - 0x50 };
            let program = &spk[2..];
            assert_eq!(spk[1] as usize, program.len());
            if version == 0 {
                // Version 0 addresses carry the Bech32 checksum: not Bech32m.
                assert!(bech32_original_valid(addr));
                assert_eq!(
                    bech32m_decode(addr),
                    Err(CoreError::Decode("address checksum mismatch"))
                );
                continue;
            }
            let (v, p) = segwit_decode(addr).unwrap_or_else(|| panic!("{addr}"));
            assert_eq!((v, p.as_slice()), (version, program), "{addr}");
            // And the other way: version || convertbits(program) encodes back.
            let hrp = addr[..2].to_ascii_lowercase();
            let mut data = vec![version];
            data.extend(convert_bits(program, 8, 5, true).unwrap());
            assert_eq!(
                bech32m_encode(&hrp, &data).unwrap(),
                addr.to_ascii_lowercase()
            );
        }
    }

    #[test]
    fn bip350_invalid_segwit_addresses() {
        for s in INVALID_SEGWIT {
            assert!(segwit_decode(s).is_none(), "{s} must be rejected");
        }
        let low = |s: &str| bech32m_decode(s);
        // Mixed case is rejected by the Bech32m layer itself.
        assert_eq!(
            low("tb1p0xlxvlhemja6c4dqv22uapctqupfhlxm9h8z3k2e72q4k9hcz7vq47Zagq"),
            Err(CoreError::Decode("address mixes upper and lower case"))
        );
        // Bech32 checksum where Bech32m is required.
        for s in [
            "bc1p0xlxvlhemja6c4dqv22uapctqupfhlxm9h8z3k2e72q4k9hcz7vqh2y7hd",
            "tb1z0xlxvlhemja6c4dqv22uapctqupfhlxm9h8z3k2e72q4k9hcz7vqglt7rf",
            "BC1S0XLXVLHEMJA6C4DQV22UAPCTQUPFHLXM9H8Z3K2E72Q4K9HCZ7VQ54WELL",
        ] {
            assert!(bech32_original_valid(s));
            assert_eq!(
                low(s),
                Err(CoreError::Decode("address checksum mismatch")),
                "{s}"
            );
        }
        // Padding: the checksum is fine, the 5 -> 8 conversion refuses.
        let (_, data) =
            low("bc1p0xlxvlhemja6c4dqv22uapctqupfhlxm9h8z3k2e72q4k9hcz7v07qwwzcrf").unwrap();
        assert_eq!(
            convert_bits(&data[1..], 5, 8, false),
            Err(CoreError::Decode("address has too many padding bits"))
        );
        let (_, data) =
            low("tb1p0xlxvlhemja6c4dqv22uapctqupfhlxm9h8z3k2e72q4k9hcz7vpggkg4j").unwrap();
        assert_eq!(
            convert_bits(&data[1..], 5, 8, false),
            Err(CoreError::Decode("address has non-zero padding bits"))
        );
        // Empty data section. The published string carries the Bech32
        // checksum (it is taken over from BIP-173), so it already fails the
        // Bech32m checksum; the same empty data under a Bech32m checksum
        // decodes at the Bech32m layer and has no witness version.
        assert!(bech32_original_valid("bc1gmk9yu"));
        assert_eq!(
            low("bc1gmk9yu"),
            Err(CoreError::Decode("address checksum mismatch"))
        );
        let empty = bech32m_encode("bc", &[]).unwrap();
        assert_eq!(low(&empty).unwrap(), ("bc".to_string(), vec![]));
        assert!(segwit_decode(&empty).is_none());
    }

    // ---- QUBIQOIN addresses ----

    fn sample() -> Hash32 {
        let mut c = [0u8; 32];
        for (i, b) in c.iter_mut().enumerate() {
            *b = (i as u8).wrapping_mul(7).wrapping_add(3);
        }
        c
    }

    #[test]
    fn roundtrip_on_every_network() {
        for (net, hrp) in [
            (Network::Mainnet, "qbq"),
            (Network::Testnet, "tqbq"),
            (Network::Devnet, "dqbq"),
        ] {
            for commitment in [[0u8; 32], [0xff; 32], sample()] {
                let a = Address::new(net, commitment);
                let s = a.encode();
                assert!(s.starts_with(&format!("{hrp}1q")), "{s}");
                assert_eq!(s.len(), hrp.len() + 1 + 1 + 52 + 6);
                assert_eq!(s, s.to_ascii_lowercase());
                assert_eq!(Address::decode(&s).unwrap(), a);
                assert_eq!(s.parse::<Address>().unwrap(), a);
                assert_eq!(a.to_string(), s);
                assert_eq!(Address::decode_for(net, &s).unwrap(), a);
                // Upper case is the same address; mixed case is not an address.
                let upper = s.to_ascii_uppercase();
                assert_eq!(Address::decode(&upper).unwrap(), a);
                let mut mixed = s.clone().into_bytes();
                let i = mixed.iter().rposition(|c| c.is_ascii_lowercase()).unwrap();
                mixed[i] = mixed[i].to_ascii_uppercase();
                assert_eq!(
                    Address::decode(std::str::from_utf8(&mixed).unwrap()),
                    Err(CoreError::Decode("address mixes upper and lower case"))
                );
                // The expected network is enforced.
                for other in Network::ALL {
                    if other != net {
                        assert_eq!(
                            Address::decode_for(other, &s),
                            Err(CoreError::Decode("address is for another network"))
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn known_layout() {
        // All-zero commitment: type 0 and 52 zero groups are 53 'q' characters.
        let s = Address::new(Network::Mainnet, [0; 32]).encode();
        assert_eq!(&s[..4 + 53], format!("qbq1{}", "q".repeat(53)));
        // The data is [0] || convertbits(commitment), written out by hand.
        let c = sample();
        let mut bits = Vec::new();
        for byte in c {
            for i in (0..8).rev() {
                bits.push((byte >> i) & 1);
            }
        }
        bits.extend_from_slice(&[0, 0, 0, 0]);
        let mut data = vec![0u8];
        for g in bits.chunks(5) {
            data.push(g.iter().fold(0, |acc, b| (acc << 1) | b));
        }
        assert_eq!(data.len(), 53);
        assert_eq!(
            Address::new(Network::Devnet, c).encode(),
            bech32m_encode("dqbq", &data).unwrap()
        );
    }

    #[test]
    fn every_single_character_substitution_is_rejected() {
        let a = Address::new(Network::Testnet, sample());
        let s = a.encode();
        for i in 0..s.len() {
            for c in CHARSET.iter().chain(b"1bio".iter()) {
                let mut bytes = s.clone().into_bytes();
                if bytes[i] == *c {
                    continue;
                }
                bytes[i] = *c;
                let t = String::from_utf8(bytes).unwrap();
                assert!(Address::decode(&t).is_err(), "{t}");
            }
        }
        // Deletions, insertions and swaps of neighbours.
        for i in 0..s.len() {
            let mut t = s.clone();
            t.remove(i);
            assert!(Address::decode(&t).is_err(), "{t}");
            let mut t = s.clone();
            t.insert(i, 'q');
            assert!(Address::decode(&t).is_err(), "{t}");
            if i + 1 < s.len() && s.as_bytes()[i] != s.as_bytes()[i + 1] {
                let mut bytes = s.clone().into_bytes();
                bytes.swap(i, i + 1);
                let t = String::from_utf8(bytes).unwrap();
                assert!(Address::decode(&t).is_err(), "{t}");
            }
        }
    }

    #[test]
    fn structural_rejections() {
        let c = sample();
        let groups = convert_bits(&c, 8, 5, true).unwrap();
        assert_eq!(groups.len(), 52);
        let with = |hrp: &str, data: &[u8]| bech32m_encode(hrp, data).unwrap();
        let mut data = vec![0u8];
        data.extend_from_slice(&groups);
        assert!(Address::decode(&with("qbq", &data)).is_ok());
        // Unknown human-readable part (valid checksum).
        assert_eq!(
            Address::decode(&with("bc", &data)),
            Err(CoreError::Decode("address is for an unknown network"))
        );
        assert_eq!(
            Address::decode(&with("qbqx", &data)),
            Err(CoreError::Decode("address is for an unknown network"))
        );
        // Program types 1..=31.
        for t in 1u8..32 {
            let mut d = data.clone();
            d[0] = t;
            assert_eq!(
                Address::decode(&with("qbq", &d)),
                Err(CoreError::Decode("unknown address program type")),
                "type {t}"
            );
        }
        // Payload lengths other than 32 bytes.
        for len in [0usize, 1, 20, 31, 33, 40] {
            let mut d = vec![0u8];
            d.extend(convert_bits(&vec![0x5a; len], 8, 5, true).unwrap());
            assert_eq!(
                Address::decode(&with("qbq", &d)),
                Err(CoreError::Decode("address payload must be 32 bytes")),
                "{len} bytes"
            );
        }
        // No data at all.
        assert_eq!(
            Address::decode(&with("qbq", &[])),
            Err(CoreError::Decode("address has no data"))
        );
        // Non-zero padding: each of the four padding bits set.
        for bit in 0..4 {
            let mut d = data.clone();
            *d.last_mut().unwrap() |= 1 << bit;
            assert_eq!(
                Address::decode(&with("qbq", &d)),
                Err(CoreError::Decode("address has non-zero padding bits")),
                "padding bit {bit}"
            );
        }
        // A Bech32 (not Bech32m) checksum over the right data.
        let mut chk = polymod_hrp(b"qbq");
        for v in &data {
            chk = polymod_step(chk, *v);
        }
        for _ in 0..6 {
            chk = polymod_step(chk, 0);
        }
        chk ^= 1;
        let mut s = String::from("qbq1");
        for v in &data {
            s.push(CHARSET[*v as usize] as char);
        }
        for i in 0..6 {
            s.push(CHARSET[((chk >> (5 * (5 - i))) & 31) as usize] as char);
        }
        assert!(bech32_original_valid(&s));
        assert_eq!(
            Address::decode(&s),
            Err(CoreError::Decode("address checksum mismatch"))
        );
        // Surrounding space and an empty string.
        let good = with("qbq", &data);
        assert!(Address::decode(&format!(" {good}")).is_err());
        assert!(Address::decode(&format!("{good}\n")).is_err());
        assert!(Address::decode("").is_err());
        // The encoder refuses what the decoder would refuse.
        assert!(bech32m_encode("QBQ", &data).is_err());
        assert!(bech32m_encode("", &data).is_err());
        assert!(bech32m_encode("qbq", &[32]).is_err());
        assert!(bech32m_encode("qbq", &[0; 81]).is_err());
    }

    #[test]
    fn convert_bits_rules() {
        assert_eq!(convert_bits(&[0xff], 8, 5, true).unwrap(), vec![31, 28]);
        assert_eq!(convert_bits(&[31, 28], 5, 8, false).unwrap(), vec![0xff]);
        assert!(convert_bits(&[31, 29], 5, 8, false).is_err());
        assert!(convert_bits(&[32], 5, 8, false).is_err());
        assert!(convert_bits(&[0], 5, 8, false).is_err());
        assert!(convert_bits(&[], 5, 8, false).unwrap().is_empty());
        assert!(convert_bits(&[1], 0, 8, false).is_err());
        assert!(convert_bits(&[1], 8, 9, false).is_err());
    }

    #[test]
    fn qid_names() {
        assert_eq!(qid_display(b"alice").unwrap(), "alice.q");
        assert_eq!(qid_parse("alice.q").unwrap(), b"alice".to_vec());
        assert_eq!(qid_parse("a-1.q").unwrap(), b"a-1".to_vec());
        for bad in [
            "alice",
            "alice.Q",
            "Alice.q",
            "al.q",
            ".q",
            "alice.q ",
            " alice.q",
            "alice.qq",
            "ali ce.q",
            "-abc.q",
            "abc-.q",
            "a--b.q",
            "a.b.q",
            "alice.q.q",
        ] {
            assert!(qid_parse(bad).is_err(), "{bad:?}");
        }
        assert!(qid_display(b"Al").is_err());
        assert!(qid_display(b"ALICE").is_err());
        assert!(qid_display(&[0xc3, 0xa9, b'a', b'b']).is_err());
    }
}
