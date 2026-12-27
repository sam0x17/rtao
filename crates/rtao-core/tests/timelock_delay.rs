//! Exercise the delay checks at the dependency boundary without a network call.
use bittensor_core::timelock::{self, epoch_schedule::EpochScheduleState};

fn rejected<T, E: std::fmt::Display>(result: Result<T, E>, reason: &str) {
    assert!(
        result.is_err_and(|err| err.to_string().contains(reason)),
        "expected rejection containing {reason}"
    );
}

const INVALID: &str = "block_time must be positive and finite";
const BAD_TIMES: [f64; 6] = [
    0.0,
    -1.0,
    f64::NAN,
    f64::NEG_INFINITY,
    f64::INFINITY,
    f64::MAX,
];

#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "check the upstream rejection before the wall clock is used"
)]
fn reject_invalid_weight_commit_times() {
    let state = EpochScheduleState {
        last_epoch_block: 100,
        pending_epoch_at: 0,
        subnet_epoch_index: 1,
        tempo: 10,
        blocks_since_last_step: 0,
        current_block: 100,
    };
    for time in BAD_TIMES {
        rejected(
            timelock::generate_commit_v2(vec![1], vec![2], 1, state.clone(), 1, time, vec![0; 32]),
            INVALID,
        );
    }
}

#[test]
fn reject_invalid_commitment_times() {
    for time in BAD_TIMES {
        rejected(timelock::encrypt_commitment("test", 2, time), INVALID);
    }
}

#[test]
fn reject_invalid_binary_delays() {
    for time in BAD_TIMES {
        rejected(timelock::encrypt_n_blocks(b"test", 2, time), INVALID);
    }
    rejected(timelock::encrypt_n_blocks(b"test", u64::MAX, 1.0), INVALID);
}

#[test]
fn reject_overflow_when_adding_delay_to_the_current_round_time() {
    let below_limit = f64::from_bits((u64::MAX as f64).to_bits() - 1);
    rejected(
        timelock::encrypt_commitment("test", 1, below_limit),
        "reveal time overflows u64",
    );
}
