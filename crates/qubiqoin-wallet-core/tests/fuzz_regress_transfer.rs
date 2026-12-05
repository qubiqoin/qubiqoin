//! Regression tests for findings of the fuzzing of 2026-12-04
//! (`docs/audit/2026-12-04-fuzzing.md`, harness in `fuzz/`).
//!
//! QBQ-F-3 is about how much memory `ChunkAssembler` reserves for what one
//! small chunk announces. The reservation is not visible through the API,
//! and this crate's tests have no counting allocator (writing one needs
//! `unsafe`), so the amount is asserted by the fuzzing harness:
//!
//! ```text
//! cd fuzz
//! QBQ_FUZZ_STRICT=1 cargo test --release -p qbq-fuzz-stable -- wallet_transfer
//! ```
//!
//! What is visible is kept here: the minimised inputs, and what the
//! assembler says about them. These tests pass before and after a fix.

use qubiqoin_crypto::hash::tagged;
use qubiqoin_wallet_core::transfer::{CHUNK_MAGIC, CHUNK_VERSION, ChunkAssembler};

/// A chunk with the given header fields and one byte of data, with the
/// checksum of the format (a hash anyone can compute).
fn chunk(index: u16, count: u16, total_len: u32) -> Vec<u8> {
    let mut c = CHUNK_MAGIC.to_vec();
    c.push(CHUNK_VERSION);
    c.push(1); // object kind: PSQT
    c.extend_from_slice(&[0x5a; 16]); // object id
    c.extend_from_slice(&index.to_le_bytes());
    c.extend_from_slice(&count.to_le_bytes());
    c.extend_from_slice(&total_len.to_le_bytes());
    c.extend_from_slice(&1u16.to_le_bytes());
    c.push(0xaa);
    let sum = tagged(qubiqoin_wallet_core::domains::CHUNK_CHECKSUM, &c);
    c.extend_from_slice(&sum[..4]);
    c
}

/// QBQ-F-3, first half. One chunk of 37 bytes that announces 65,535 chunks
/// is accepted, and the assembler then holds one slot per announced chunk
/// (24 bytes each: about 1.5 MB for 37 bytes of input).
#[test]
fn fuzz_regress_qbq_f_3_one_chunk_announcing_65535_chunks() {
    let c = chunk(0, u16::MAX, 16 * 1024 * 1024);
    assert_eq!(c.len(), 37);
    let mut asm = ChunkAssembler::new();
    assert_eq!(asm.add(&c).unwrap(), (1, usize::from(u16::MAX)));
    assert!(!asm.is_complete());
    // The object can never be finished from this one chunk.
    assert!(asm.finish().is_err());
}

/// QBQ-F-3, second half. One chunk that claims to be the whole of a 16 MiB
/// object is complete by count, and `finish` reserves the announced 16 MiB
/// before it compares the length of what it holds (one byte) with it.
#[test]
fn fuzz_regress_qbq_f_3_one_chunk_announcing_a_16_mib_object() {
    let c = chunk(0, 1, 16 * 1024 * 1024);
    let mut asm = ChunkAssembler::new();
    assert_eq!(asm.add(&c).unwrap(), (1, 1));
    assert!(asm.is_complete());
    assert!(asm.finish().is_err());
}
