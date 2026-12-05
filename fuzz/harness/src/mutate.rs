//! Systematic mutations of a seed, in a fixed order.
//!
//! For every chosen position of the seed:
//!
//! * truncation at the position;
//! * each of the eight bit flips of the byte;
//! * deletion of the byte;
//! * insertion of `0x00`, `0xff` and a copy of the byte before it;
//! * length-field extremes: the 1, 2, 4 and 8 bytes at the position
//!   overwritten with the little-endian values 0, 1, the maximum, the
//!   maximum minus one, the largest positive signed value and that plus one
//!   (every offset is treated as if a length or count started there);
//! * duplicated sections: the 1, 2, 4, 8, 16, 32, 36, 64 and 300 bytes
//!   starting at the position repeated in place.
//!
//! And for the seed as a whole: the empty input, the seed twice, the seed
//! with one more byte (`0x00`, `0xff`), and the seed with its first and
//! second half swapped.
//!
//! A small seed is mutated at every position. For a large seed the
//! positions are the first bytes, the last bytes and evenly spaced ones in
//! between, as many as the budget allows; the choice depends only on the
//! length of the seed and the budget.

const SECTION_LENS: [usize; 9] = [1, 2, 4, 8, 16, 32, 36, 64, 300];
const WIDTHS: [usize; 4] = [1, 2, 4, 8];
/// Inputs produced per position (an upper bound).
pub const PER_POSITION: usize = 1 + 8 + 1 + 3 + 4 * 6 + SECTION_LENS.len();

/// The positions mutated for a seed of `len` bytes within `budget` inputs.
pub fn positions(len: usize, budget: usize) -> Vec<usize> {
    let max = (budget / PER_POSITION).max(1);
    if len <= max {
        return (0..len).collect();
    }
    let head = max / 2;
    let tail = max / 8;
    let middle = max - head - tail;
    let mut out: Vec<usize> = (0..head).collect();
    let span = len - head - tail;
    for i in 0..middle {
        out.push(head + i * span / middle);
    }
    out.extend(len - tail..len);
    out.dedup();
    out
}

fn extremes(width: usize) -> [u64; 6] {
    let max = if width == 8 {
        u64::MAX
    } else {
        (1u64 << (8 * width)) - 1
    };
    let top = 1u64 << (8 * width - 1);
    [0, 1, max, max - 1, top - 1, top]
}

/// Calls `f` with every mutation of `seed`; returns how many there were.
pub fn for_each(seed: &[u8], budget: usize, f: &mut dyn FnMut(&[u8])) -> usize {
    let mut count = 0usize;
    let mut run = |input: &[u8], f: &mut dyn FnMut(&[u8])| {
        f(input);
        count += 1;
    };
    let mut buf: Vec<u8> = Vec::with_capacity(seed.len() * 2 + 512);

    // The seed as a whole.
    run(&[], f);
    buf.clear();
    buf.extend_from_slice(seed);
    buf.extend_from_slice(seed);
    run(&buf, f);
    for extra in [0x00u8, 0xff] {
        buf.clear();
        buf.extend_from_slice(seed);
        buf.push(extra);
        run(&buf, f);
    }
    let (a, b) = seed.split_at(seed.len() / 2);
    buf.clear();
    buf.extend_from_slice(b);
    buf.extend_from_slice(a);
    run(&buf, f);

    for p in positions(seed.len(), budget) {
        let Some(&byte) = seed.get(p) else { continue };
        // Truncation.
        run(seed.get(..p).unwrap_or(&[]), f);
        // Bit flips.
        for bit in 0..8 {
            buf.clear();
            buf.extend_from_slice(seed);
            if let Some(x) = buf.get_mut(p) {
                *x = byte ^ (1 << bit);
            }
            run(&buf, f);
        }
        // Deletion.
        buf.clear();
        buf.extend_from_slice(seed.get(..p).unwrap_or(&[]));
        buf.extend_from_slice(seed.get(p + 1..).unwrap_or(&[]));
        run(&buf, f);
        // Insertions.
        let before = if p == 0 {
            byte
        } else {
            seed.get(p - 1).copied().unwrap_or(byte)
        };
        for ins in [0x00u8, 0xff, before] {
            buf.clear();
            buf.extend_from_slice(seed.get(..p).unwrap_or(&[]));
            buf.push(ins);
            buf.extend_from_slice(seed.get(p..).unwrap_or(&[]));
            run(&buf, f);
        }
        // Length-field extremes.
        for width in WIDTHS {
            if p + width > seed.len() {
                continue;
            }
            for v in extremes(width) {
                buf.clear();
                buf.extend_from_slice(seed);
                let le = v.to_le_bytes();
                if let (Some(dst), Some(src)) = (buf.get_mut(p..p + width), le.get(..width)) {
                    dst.copy_from_slice(src);
                }
                run(&buf, f);
            }
        }
        // Duplicated sections.
        for n in SECTION_LENS {
            let Some(section) = seed.get(p..p + n) else {
                continue;
            };
            buf.clear();
            buf.extend_from_slice(seed.get(..p + n).unwrap_or(&[]));
            buf.extend_from_slice(section);
            buf.extend_from_slice(seed.get(p + n..).unwrap_or(&[]));
            run(&buf, f);
        }
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_seeds_are_mutated_everywhere_and_large_ones_within_budget() {
        assert_eq!(positions(10, 100_000), (0..10).collect::<Vec<_>>());
        let p = positions(40_000, 46_000);
        assert!(p.len() <= 46_000 / PER_POSITION + 1);
        assert_eq!(p.first(), Some(&0));
        assert_eq!(p.last(), Some(&39_999));
        assert!(p.windows(2).all(|w| w[0] < w[1]));
        let mut n = 0;
        let made = for_each(&[1, 2, 3, 4, 5, 6, 7, 8, 9], 1_000_000, &mut |_| n += 1);
        assert_eq!(made, n);
        assert!(made > 9 * 20);
    }

    #[test]
    fn mutations_are_deterministic() {
        let seed: Vec<u8> = (0..200u8).collect();
        let mut a = Vec::new();
        let mut b = Vec::new();
        for_each(&seed, 5_000, &mut |x| a.push(x.to_vec()));
        for_each(&seed, 5_000, &mut |x| b.push(x.to_vec()));
        assert_eq!(a, b);
    }
}
