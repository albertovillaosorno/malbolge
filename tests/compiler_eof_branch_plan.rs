// Copyright:
//   - Copyright © 2026 Alberto Villa Osorno.
// SPDX-License-Identifier:
//   - Apache-2.0
// Confidential:
//   - false
// License-File:
//   - LICENSE
//
// Boundary-Contract:
// - Owns:
//   - Exhaustive signed-EOF versus successful-input control-word proof.
// - Must-Not:
//   - Claim placed `p` operands, executable jumps or a guest C checksum.
// - Allows:
//   - Inputs: 256 byte words, real N15 EOF, two proposed crazy operands.
//   - Outputs: exact proposed branch words or precise scalar refusal.
//   - Side effects: none; independent 15-trit arithmetic only.
// - Split-When:
//   - A guest linker realizes and verifies actual input-dependent jumps.
// - Merge-When:
//   - The compiler emits source-proven C23 EOF conditionals in the guest.
// - Summary:
//   - Checks target-word discrimination without fabricating guest control.

//! A source-independent arithmetic prerequisite for dynamic EOF branching.

#[path = "../src/compiler/malbolge-layout/composition/lib.rs"]
pub mod layout;

use layout::{
    C23EofControlWordError, CURRENT_C23_EOF_CONTROL_WORDS,
    CURRENT_C23_EOF_TARGET_WORDS, admit_c23_eof_control_word_plan,
};
use malbolge::{current_profile, historical_profile, profile_crazy};

const MODULUS: u32 = 14_348_907;
const SECOND_OPERAND: u32 = 728;

// Independent mathematical truth table, without invoking the VM helper.
#[expect(
    clippy::arithmetic_side_effects,
    clippy::integer_division_remainder_used,
    reason = "fixed-width independent 15-trit mathematical oracle"
)]
fn independent_crazy(mut data: u32, mut accumulator: u32) -> u32 {
    let mut result = 0u32;
    let mut place = 1u32;
    for _ in 0u8..15 {
        let trit = match (data % 3, accumulator % 3) {
            (0 | 1, 0) | (2, 2) => 1,
            (1, 2) | (2, 0 | 1) => 2,
            _ => 0,
        };
        result += trit * place;
        data /= 3;
        accumulator /= 3;
        place *= 3;
    }
    result
}

// Prove an independently calculated result matches both the expected branch
// word and the normative profile arithmetic primitive for this one input.
fn check_input_control(
    profile: &malbolge::ProfileDescriptor,
    operands: [u32; 2],
    word: u32,
    expected: u32,
) {
    let first = independent_crazy(operands[0], word);
    let actual = independent_crazy(operands[1], first);
    assert_eq!(actual, expected, "input word {word}");
    assert_eq!(
        actual,
        profile_crazy(
            operands[1],
            profile_crazy(operands[0], word, profile.word_trits()),
            profile.word_trits(),
        ),
        "trit oracle disagrees with profile for input {word}",
    );
}

#[test]
fn two_crazy_control_words_distinguish_every_c23_getchar_result() {
    let profile = current_profile();
    let checked = admit_c23_eof_control_word_plan(
        profile,
        CURRENT_C23_EOF_CONTROL_WORDS,
        CURRENT_C23_EOF_TARGET_WORDS,
    );
    assert!(checked.is_ok(), "all 257 C23 outcomes: {checked:?}");
    let Ok(plan) = checked else {
        return;
    };
    assert_eq!(plan.operands(), [14_348_906, 486]);
    assert_eq!(plan.targets(), [243, 486]);
    assert_eq!(plan.next_code_addresses(), [244, 487]);
    assert_eq!(plan.mandatory_runtime_operand_writes(), [true, true]);
    // In particular, input 0xff is NOT C's signed EOF sentinel.
    for byte in u8::MIN..=u8::MAX {
        check_input_control(
            profile,
            plan.operands(),
            u32::from(byte),
            plan.targets()[0],
        );
    }
    check_input_control(
        profile,
        plan.operands(),
        profile.eof_word(),
        plan.targets()[1],
    );
}

#[test]
fn changed_words_or_targets_are_rejected_before_layout() {
    let profile = current_profile();
    assert_eq!(
        admit_c23_eof_control_word_plan(
            historical_profile(),
            CURRENT_C23_EOF_CONTROL_WORDS,
            CURRENT_C23_EOF_TARGET_WORDS,
        ),
        Err(C23EofControlWordError::UnsupportedProfile)
    );
    assert_eq!(
        admit_c23_eof_control_word_plan(
            profile,
            [profile.word_modulus(), 486],
            CURRENT_C23_EOF_TARGET_WORDS,
        ),
        Err(C23EofControlWordError::InvalidOperand)
    );
    assert_eq!(
        admit_c23_eof_control_word_plan(
            profile,
            CURRENT_C23_EOF_CONTROL_WORDS,
            [243, 243],
        ),
        Err(C23EofControlWordError::IndistinguishableTargets)
    );
    assert_eq!(
        admit_c23_eof_control_word_plan(
            profile,
            CURRENT_C23_EOF_CONTROL_WORDS,
            [profile.word_modulus(), 486],
        ),
        Err(C23EofControlWordError::InvalidTarget)
    );
    assert_eq!(
        admit_c23_eof_control_word_plan(
            profile,
            CURRENT_C23_EOF_CONTROL_WORDS,
            [242, 486],
        ),
        Err(C23EofControlWordError::ByteMismatch { byte: 0, actual: 243 })
    );
    assert_eq!(
        admit_c23_eof_control_word_plan(
            profile,
            CURRENT_C23_EOF_CONTROL_WORDS,
            [243, 485],
        ),
        Err(C23EofControlWordError::EofMismatch { actual: 486 })
    );
    for words in [[14_348_905, 486], [14_348_906, 487], [486, 14_348_906]] {
        assert!(
            admit_c23_eof_control_word_plan(
                profile,
                words,
                CURRENT_C23_EOF_TARGET_WORDS,
            )
            .is_err(),
            "mutated operand pair unexpectedly proved an EOF branch: {words:?}"
        );
    }
}

// Independent digitwise recurrence for the 3^5 plane of graphical source
// loader seeds. This is not a substituted VM trace or a guest layout.
const fn independent_trit(data: u32, accumulator: u32) -> u32 {
    match (data, accumulator) {
        (0 | 1, 0) | (2, 2) => 1,
        (1, 2) | (2, 0 | 1) => 2,
        _ => 0,
    }
}

#[test]
fn unmodified_loader_digits_cannot_collapse_two_successful_bytes() {
    // Both 0 and 243 are successful C23 getchar bytes. At exactly trit 5
    // they are 0 and 1; at every other trit they are identical. A two-p
    // cascade without operand trit 2 in this plane cannot collapse them.
    for first in 0..=1 {
        for second in 0..=1 {
            assert_ne!(
                independent_trit(second, independent_trit(first, 0)),
                independent_trit(second, independent_trit(first, 1)),
                "unmodified loader digits cannot collapse bytes 0 and 243"
            );
        }
    }
}

#[test]
fn graphical_loader_recurrence_cannot_create_the_fifth_two_trit() {
    // Source cells are graphical ASCII. All 94^2 initial seed pairs have
    // fifth trit zero; the independent recurrence keeps that trit 0 or 1.
    // This checked finite prefix illustrates the inductive closure
    // (0,0)->(0,1)->(1,0)->(0,1)... for arbitrarily long expansion.
    for left in 33u32..=126 {
        for right in 33u32..=126 {
            let mut older = left.div_euclid(243).rem_euclid(3);
            let mut newer = right.div_euclid(243).rem_euclid(3);
            assert_eq!((older, newer), (0, 0), "graphical source trit");
            for _ in 0..32usize {
                let next = independent_trit(older, newer);
                assert_ne!(next, 2, "loader cannot create trit 2 from 0/1");
                (older, newer) = (newer, next);
            }
        }
    }
}

#[test]
fn a_complete_eof_discriminator_requires_guest_operand_synthesis()
-> Result<(), String> {
    let profile = current_profile();
    let plan = admit_c23_eof_control_word_plan(
        profile,
        CURRENT_C23_EOF_CONTROL_WORDS,
        CURRENT_C23_EOF_TARGET_WORDS,
    )
    .map_err(|error| {
        format!("existing exhaustive EOF discriminator: {error:?}")
    })?;
    if plan.mandatory_runtime_operand_writes() != [true, true] {
        return Err(
            "existing discriminator must synthesize both operands".to_owned()
        );
    }
    // An independently chosen lower-magnitude first operand also proves
    // the same 257-case targets, but cannot bypass operand synthesis.
    let alternative = admit_c23_eof_control_word_plan(
        profile,
        [7_174_817, 486],
        CURRENT_C23_EOF_TARGET_WORDS,
    )
    .map_err(|error| format!("alternative two-p discriminator: {error:?}"))?;
    if alternative.mandatory_runtime_operand_writes() != [true, true] {
        return Err("alternative discriminator must synthesize both operands"
            .to_owned());
    }
    Ok(())
}

fn two_count(mut word: u32) -> u32 {
    let mut count = 0u32;
    for _ in 0..15usize {
        count = count.saturating_add(u32::from(word.rem_euclid(3) == 2));
        word = word.div_euclid(3);
    }
    count
}

const fn independent_rotate(word: u32) -> u32 {
    word.div_euclid(3).saturating_add(
        word.rem_euclid(3).saturating_mul(MODULUS.div_euclid(3)),
    )
}

fn check_rotation_orbit(word: u32) {
    let count = two_count(word);
    assert!(count <= 4, "loader word {word} exceeds four two-trits");
    let mut rotated = word;
    for _ in 0..15usize {
        assert_eq!(two_count(rotated), count, "rotation preserves two-trits");
        assert_ne!(
            rotated, SECOND_OPERAND,
            "rotation unexpectedly reaches 728"
        );
        rotated = independent_rotate(rotated);
    }
    assert_eq!(rotated, word, "full N15 rotation cycle");
}

fn check_high_trits(word: u32) {
    let mut high = word.div_euclid(81);
    for _ in 4..15usize {
        assert_ne!(high.rem_euclid(3), 2, "loader creates a high two-trit");
        high = high.div_euclid(3);
    }
}

// Strengthens the one-write candidate's lower bound: the required 728
// contains six 2-trits. Every graphical source word has at most four, and
// the loader cannot create another in any place >= 3^4. Rotation permutes
// trits without changing that population, even after repeated rotations.
#[test]
fn rotations_of_virgin_loader_words_cannot_supply_728() {
    assert_eq!(two_count(SECOND_OPERAND), 6, "six two-trits in 728");
    for left in 33..=126u32 {
        for right in 33..=126u32 {
            let (mut older, mut newer) = (left, right);
            // All loader addresses begin with these two graphical source
            // cells. For each trit >= 4, their 0/1-only state is inductive:
            // independent_crazy(0/1, 0/1) is again 0/1.
            for _ in 0..8usize {
                check_rotation_orbit(older);
                let next = independent_crazy(older, newer);
                check_high_trits(next);
                (older, newer) = (newer, next);
            }
        }
    }
}

// The physically executed three-p EOF classifier leaves control words
// 7,174,223 (successful byte) and 377 (EOF). An additional arbitrary p
// cannot place *both* continuations in a short graphical source: at trit 14,
// its accumulator inputs are 1 and 0, and no crazy data digit maps both to
// zero. This is a necessary extra-control-synthesis lower bound, not a guest.
#[test]
fn one_more_crazy_cannot_turn_physical_eof_outputs_into_near_jumps() {
    const TRIT_14: u32 = 4_782_969;
    const SUCCESS: u32 = 7_174_223;
    const EOF: u32 = 377;
    assert_eq!(
        (SUCCESS.div_euclid(TRIT_14), EOF.div_euclid(TRIT_14)),
        (1, 0)
    );
    for trit in 0..3u32 {
        let candidate = trit.saturating_mul(TRIT_14);
        let success = independent_crazy(candidate, SUCCESS);
        let eof = independent_crazy(candidate, EOF);
        assert!(
            success >= TRIT_14 || eof >= TRIT_14,
            "top operand digit {trit} unexpectedly allows both nearby jumps"
        );
    }
    // Low fourteen operand digits do not affect this top-trit argument.
    for candidate in [0, 1, 2, 125, 3_618, 7_174_350, 14_348_906] {
        let success = independent_crazy(candidate, SUCCESS);
        let eof = independent_crazy(candidate, EOF);
        assert!(success.max(eof) >= TRIT_14);
    }
}

// A mathematical bridge between the two separately executed operand
// preparations. The 44/72 tail supplies untouched words 7,174,493 and 36;
// fourteen rotations of the former, then two p operations, can yield the
// required first EOF operand 7,174,332. None of these operations have been
// scheduled together with the real 728-producing guest: no branch is proved.
#[test]
fn physical_728_seed_also_has_an_algebraic_first_operand_path() {
    let mut first = 7_174_493u32;
    for _ in 0..14usize {
        first = independent_rotate(first);
    }
    assert_eq!(first, 7_174_573);
    let intermediate = independent_crazy(7_174_493, first);
    assert_eq!(intermediate, 203);
    let first_operand = independent_crazy(36, intermediate);
    assert_eq!(first_operand, 7_174_332);
    for byte in u8::MIN..=u8::MAX {
        assert_eq!(
            independent_crazy(
                728,
                independent_crazy(first_operand, u32::from(byte))
            ),
            728,
            "successful C23 byte {byte}",
        );
    }
    assert_eq!(
        independent_crazy(
            728,
            independent_crazy(first_operand, current_profile().eof_word()),
        ),
        485,
    );
}
