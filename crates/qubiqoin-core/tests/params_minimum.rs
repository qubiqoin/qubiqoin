//! The minimum initial difficulty of specification section 2 (audit finding
//! QBQ-C-6), through block validation.
//!
//! Below a block difficulty of 64 the share target is 1 and shares cost no
//! work. Parameters of a network other than devnet whose initial difficulty
//! is below [`MIN_INITIAL_DIFFICULTY`] are not a QUBIQOIN network: no header
//! and no block is valid under them. Devnet is exempt.

use qubiqoin_core::params::{MIN_INITIAL_DIFFICULTY, Network};
use qubiqoin_core::reward::share_difficulty;
use qubiqoin_core::testutil::MemChain;
use qubiqoin_core::{CoreError, consensus};

const REFUSED: CoreError =
    CoreError::Invalid("network parameters: the initial difficulty is below the minimum");

/// A correctly mined first block on a test network whose initial difficulty
/// was set to 40 is refused, by the header check and so by the block check;
/// the same block rules on devnet accept it.
#[test]
fn no_block_is_valid_under_parameters_below_the_minimum() {
    let miner = [0x4d; 32];
    for (network, initial, valid) in [
        (Network::Testnet, 40u128, false),
        (Network::Testnet, 63, false),
        (Network::Devnet, 40, true),
        (Network::Devnet, 200, true),
    ] {
        let mut params = network.params();
        params.initial_difficulty = initial;
        assert_eq!(params.validate().is_ok(), valid, "{network:?} {initial}");
        let chain = MemChain::with_params(params);
        // The block is honest in every other respect: it extends the
        // genesis block of these parameters, carries the difficulty they
        // prescribe and has a valid proof of work.
        let block = chain.mine_block_unchecked(miner, vec![]);
        assert_eq!(block.header.difficulty, initial);
        let verdict = chain.check(&block).map(|_| ());
        let header_verdict = consensus::check_header(
            &chain.params,
            &chain.pow,
            &chain.context().as_ctx(),
            &block.header,
            block.header.timestamp,
        );
        if valid {
            assert_eq!(verdict, Ok(()), "{network:?} {initial}");
            assert_eq!(header_verdict, Ok(()));
        } else {
            assert_eq!(verdict, Err(REFUSED), "{network:?} {initial}");
            assert_eq!(header_verdict, Err(REFUSED));
        }
    }
}

/// What the bound keeps a network with value away from, and what it
/// guarantees at the bound.
#[test]
fn the_share_target_is_sound_at_the_minimum() {
    // Free shares below 64.
    assert_eq!(share_difficulty(63), 1);
    assert_eq!(share_difficulty(64), 2);
    // At the minimum and above, a share needs real work and the ratio
    // between a block and a share is within 0.004 percent of 32.
    for d in [
        MIN_INITIAL_DIFFICULTY,
        MIN_INITIAL_DIFFICULTY + 31,
        20_000_000,
        6_000_000_000,
    ] {
        let s = share_difficulty(d);
        assert!(s >= MIN_INITIAL_DIFFICULTY / 32);
        // 32 * s <= d < 32 * (s + 1): the ratio d / s is in [32, 32 + 32 / s).
        assert!(32 * s <= d && d < 32 * (s + 1));
        // The deviation is below 1 / s: at most 0.004 percent from s = 25,000.
        assert!(s >= 25_000, "more than 0.004 percent at {d}");
    }
}
