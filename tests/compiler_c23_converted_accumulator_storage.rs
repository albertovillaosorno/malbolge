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
//   - Normative signed-byte conversion followed by real guest state folding.
// - Must-Not:
//   - Treat an encoded M96 word as signed C32 or an EOF checksum compiler.
// - Allows:
//   - Inputs: all 256 signed byte classes plus true EOF, and unread suffix.
//   - Outputs: converted signed input and adjacent source-loaded C32 writes.
//   - Side effects: isolated, bounded profile VM executions only.
// - Split-When:
//   - A general physical typed-C32 arithmetic linker replaces this probe.
// - Merge-When:
//   - Whole source-C checksum is independently VM-verified.
// - Summary:
//   - Distinguishes full converted state from lossy post-output folding.

//! A reached third physical crazy write after correct signed C23 byte output.

#[path = "../src/compiler/malbolge-layout/composition/lib.rs"]
pub mod layout;

use std::collections::BTreeSet;
use std::iter::once;

use malbolge::{
    ProfileMachine, ProfileRegisters, RunOutcome, Termination, TraceInput,
    current_profile, decode_profile_instruction, historical_profile,
};

const ROTATED: u32 = 7_138_732;
const NEXT_SEED: u32 = 121;
const TRIT_SIX: u32 = 729;
const FOLD_SEED: u32 = 157;
const UNTOUCHED_POINTER: u32 = 7_174_404;
const CONSTANT_WRITER_DATA_BASE: u32 = 100;

// Independent trit table, not the production profile crazy primitive.
#[expect(
    clippy::arithmetic_side_effects,
    clippy::integer_division_remainder_used,
    reason = "independent fixed-width 15-trit arithmetic oracle"
)]
fn scalar_crazy(mut data: u32, mut accumulator: u32) -> u32 {
    let mut result = 0;
    let mut place = 1;
    for _ in 0..15usize {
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

#[test]
#[expect(
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    clippy::panic_in_result_fn,
    reason = "exact guest effect and 257-class state parity assertions"
)]
fn signed_c23_conversion_preserves_state_through_post_output_guest_fold()
-> Result<(), String> {
    let profile = current_profile();
    let source =
        layout::build_c23_signed_output_with_post_conversion_fold_source(
            profile,
        )
        .map_err(|error| format!("{error:?}"))?;
    let original = layout::build_c23_nine_rotated_signed_output_source(profile)
        .map_err(|error| format!("{error:?}"))?;
    assert_eq!(source.len(), 91);
    assert_eq!(source.get(89..), Some(b"Iy".as_slice()));
    assert_eq!(source.get(81), Some(&94));
    assert_eq!(layout::admit_c23_probe_graphical_source(&source), Ok(()));
    assert_eq!(
        layout::build_c23_signed_output_with_post_conversion_fold_source(
            historical_profile(),
        ),
        Err(layout::C23OperandProbeSourceError::UnsupportedProfile)
    );
    assert_eq!(
        source
            .iter()
            .zip(&original)
            .enumerate()
            .filter(|(_, (after, before))| after != before)
            .map(|(index, _)| index)
            .collect::<Vec<_>>(),
        vec![80]
    );
    assert_eq!(
        decode_profile_instruction(
            u32::from(*source.get(80).ok_or("missing conversion opcode")?),
            80
        ),
        Some(b'p')
    );

    let loaded = ProfileMachine::from_source(profile, &source, vec![])
        .map_err(|error| error.to_string())?;
    assert_eq!(loaded.memory_word(96), Ok(NEXT_SEED));
    assert_eq!(loaded.memory_word(98), Ok(FOLD_SEED));
    assert_eq!(loaded.memory_word(97), Ok(UNTOUCHED_POINTER));
    let mut all_converted = BTreeSet::new();
    let mut all_folded = BTreeSet::new();
    let all_inputs = (0u8..=255).map(Some).chain(once(None));
    for second in all_inputs {
        let raw = second.map_or_else(|| profile.eof_word(), u32::from);
        let converted = scalar_crazy(NEXT_SEED, scalar_crazy(ROTATED, raw));
        assert_eq!(converted.rem_euclid(256), u32::from(second.unwrap_or(255)));
        if let Some(byte) = second {
            // Correct full-word successful-byte normalization, not
            // merely output modulo 256.
            assert_eq!(converted, u32::from(byte));
            assert_eq!(converted.div_euclid(TRIT_SIX).rem_euclid(3), 0);
        } else {
            // EOF is a distinct *encoded* word, not C23 -1.
            assert_eq!(converted, 62_207);
            assert_eq!(converted.div_euclid(TRIT_SIX).rem_euclid(3), 1);
        }
        _ = all_converted.insert(converted);
        _ = all_folded.insert(scalar_crazy(FOLD_SEED, converted));
    }
    // Byte 0xff and true EOF emit the same low byte, but require different
    // persistent guest state; a byte-only approximation loses source meaning.
    let high = scalar_crazy(NEXT_SEED, scalar_crazy(ROTATED, 255));
    let eof =
        scalar_crazy(NEXT_SEED, scalar_crazy(ROTATED, profile.eof_word()));
    assert_eq!((high.rem_euclid(256), eof.rem_euclid(256)), (255, 255));
    assert_ne!(high, eof);
    // The seventh ternary digit alone separates all successful bytes
    // from encoded EOF before or after the additional physical crazy.
    assert_eq!(high.div_euclid(TRIT_SIX).rem_euclid(3), 0);
    assert_eq!(eof.div_euclid(TRIT_SIX).rem_euclid(3), 1);
    assert_eq!(
        scalar_crazy(FOLD_SEED, high)
            .div_euclid(TRIT_SIX)
            .rem_euclid(3),
        1
    );
    assert_eq!(
        scalar_crazy(FOLD_SEED, eof)
            .div_euclid(TRIT_SIX)
            .rem_euclid(3),
        0
    );
    let eof_folded = scalar_crazy(FOLD_SEED, eof);
    assert_eq!(eof_folded, 7_112_573);
    assert!((0..=255).all(|byte| {
        let converted = scalar_crazy(NEXT_SEED, scalar_crazy(ROTATED, byte));
        scalar_crazy(FOLD_SEED, converted) != eof_folded
    }));
    // Pin independent algebra for all 257 classes; run a finite set of
    // distinct input/EOF cases on the costly 14M-word normative guest VM.
    for second in [
        None,
        Some(0),
        Some(1),
        Some(2),
        Some(0x7f),
        Some(0x80),
        Some(0xfe),
        Some(0xff),
    ] {
        let mut input = vec![0x5a];
        if let Some(byte) = second {
            input.extend_from_slice(&[byte, 0x39]);
        }
        let raw = second.map_or_else(|| profile.eof_word(), u32::from);
        let after_first = scalar_crazy(ROTATED, raw);
        let converted = scalar_crazy(NEXT_SEED, after_first);
        let folded = scalar_crazy(FOLD_SEED, converted);
        let expected = second.unwrap_or(0xff);
        let mut vm = ProfileMachine::from_state(
            profile,
            loaded.memory().to_vec(),
            input,
            ProfileRegisters::default(),
        )
        .map_err(|error| error.to_string())?;
        let mut trace = Vec::new();
        let outcome = vm
            .run_traced(82, &mut |step| trace.push(*step))
            .map_err(|error| error.to_string())?;
        assert_eq!(outcome, RunOutcome::Terminated {
            reason: Termination::HaltInstruction,
            steps: 82,
        });
        assert_eq!(trace.len(), 82);
        assert_eq!(
            trace.get(37).ok_or("missing trace step 37")?.input,
            Some(TraceInput::Byte(0x5a))
        );
        assert_eq!(
            trace.get(66).ok_or("missing trace step 66")?.input,
            Some(second.map_or(TraceInput::EndOfInput, TraceInput::Byte))
        );
        for (position, address, before, after) in [
            (77, 95, ROTATED, after_first),
            (78, 96, NEXT_SEED, converted),
            (80, 98, FOLD_SEED, folded),
        ] {
            let step = trace.get(position).ok_or("missing guest crazy step")?;
            assert_eq!(step.decoded, Some(b'p'));
            assert_eq!(step.before.registers.data_pointer, address);
            assert_eq!(
                step.memory_reads
                    .data
                    .map(|read| (read.address, read.value)),
                Some((address, before))
            );
            assert_eq!(step.after.registers.accumulator, after);
            assert_eq!(
                step.memory_delta.data.map(|delta| {
                    (delta.address, delta.before, delta.after)
                }),
                (before != after).then_some((address, before, after))
            );
            assert_eq!(vm.memory_word(address), Ok(after));
        }
        assert_eq!(
            trace.get(79).ok_or("missing trace step 79")?.output,
            Some(expected)
        );
        assert_eq!(
            trace
                .get(80)
                .ok_or("missing trace step 80")?
                .before
                .registers
                .accumulator,
            converted
        );
        assert_eq!(
            trace.get(81).ok_or("missing trace step 81")?.decoded,
            Some(b'v')
        );
        assert_eq!(vm.output(), &[expected]);
        assert_eq!(vm.memory_word(97), Ok(UNTOUCHED_POINTER));
        assert_eq!(vm.input_consumed(), 1 + usize::from(second.is_some()));
    }
    // The converted physical word in M96 retains byte-plus-EOF state, but
    // the new M98 crazy fold cannot replace signed C23 scalar storage.
    assert_eq!(all_converted.len(), 257);
    assert_eq!(all_folded.len(), 118);
    Ok(())
}

// Data-only control placement must not be mistaken for an actual dynamic C23
// EOF branch. The preceding VM test authenticates the input word at M96;
// this test proves a later two-p selector over that exact value space.
#[test]
#[expect(
    clippy::panic_in_result_fn,
    reason = "exact independent finite expected bytes and EOF scalar result"
)]
fn iy_converted_guest_word_has_source_specific_eof_selector()
-> Result<(), String> {
    use layout::{
        CURRENT_IY_CONVERTED_EOF_CONTROL_WORDS,
        CURRENT_IY_CONVERTED_EOF_TARGET_WORDS,
        admit_c23_iy_converted_eof_control_word_plan,
    };

    let profile = current_profile();
    let control = CURRENT_IY_CONVERTED_EOF_CONTROL_WORDS;
    let targets = CURRENT_IY_CONVERTED_EOF_TARGET_WORDS;
    let plan =
        admit_c23_iy_converted_eof_control_word_plan(profile, control, targets)
            .map_err(|error| format!("{error:?}"))?;
    assert_eq!(plan.operands(), [14_348_097, 80]);
    assert_eq!(plan.targets(), [80, 809]);
    assert_eq!(plan.next_code_addresses(), [81, 810]);
    assert_eq!(plan.mandatory_runtime_operand_writes(), [true, false]);
    // The same targets are NOT a valid selector on raw guest input.
    // Skipping the real converter must never be silently authorized.
    assert!(
        layout::admit_c23_eof_control_word_plan(profile, control, targets)
            .is_err()
    );
    assert!(
        admit_c23_iy_converted_eof_control_word_plan(
            profile,
            layout::CURRENT_C23_EOF_CONTROL_WORDS,
            layout::CURRENT_C23_EOF_TARGET_WORDS,
        )
        .is_err()
    );
    for raw in (0..=255).chain(once(profile.eof_word())) {
        let converted = scalar_crazy(NEXT_SEED, scalar_crazy(ROTATED, raw));
        let actual =
            scalar_crazy(control[1], scalar_crazy(control[0], converted));
        assert_eq!(
            actual,
            if raw == profile.eof_word() {
                809
            } else {
                80
            },
            "raw N15 input class {raw}"
        );
    }
    Ok(())
}

#[test]
fn iy_converted_selector_rejects_changed_profiles_operands_and_targets() {
    use layout::{
        C23EofControlWordError, CURRENT_IY_CONVERTED_EOF_CONTROL_WORDS,
        CURRENT_IY_CONVERTED_EOF_TARGET_WORDS,
        admit_c23_iy_converted_eof_control_word_plan,
    };
    let profile = current_profile();
    let control = CURRENT_IY_CONVERTED_EOF_CONTROL_WORDS;
    let targets = CURRENT_IY_CONVERTED_EOF_TARGET_WORDS;
    assert_eq!(
        admit_c23_iy_converted_eof_control_word_plan(
            historical_profile(),
            control,
            targets,
        ),
        Err(C23EofControlWordError::UnsupportedProfile)
    );
    assert_eq!(
        admit_c23_iy_converted_eof_control_word_plan(
            profile,
            [profile.word_modulus(), control[1]],
            targets,
        ),
        Err(C23EofControlWordError::InvalidOperand)
    );
    assert_eq!(
        admit_c23_iy_converted_eof_control_word_plan(profile, control, [
            80, 80
        ],),
        Err(C23EofControlWordError::IndistinguishableTargets)
    );
    assert_eq!(
        admit_c23_iy_converted_eof_control_word_plan(profile, control, [
            80, 810
        ],),
        Err(C23EofControlWordError::EofMismatch { actual: 809 })
    );
    assert!(
        admit_c23_iy_converted_eof_control_word_plan(
            profile,
            [control[0] - 1, control[1]],
            targets,
        )
        .is_err()
    );
    // Hypothetical landing pad C810 lies beyond the physical 91-cell Iy
    // source. A future target linker must actually synthesize the huge
    // first operand, place both p sites, skip C81 and prove the i branch.
}

// For the converted guest representation, every low-six-trit value of EOF
// occurs in a successful byte at that same digit. A ternary crazy cascade
// never moves information between trit columns. Consequently any selector
// that collapses all 256 byte results to one word must preserve the same
// six least-significant target trits for EOF. Distinct jump words must be
// separated by a multiple of 3^6=729, not by one nearby code position.
#[test]
#[expect(
    clippy::integer_division_remainder_used,
    reason = "finite base-three independent local lower-bound proof"
)]
fn converted_eof_trit_local_branch_requires_distant_jump_targets() {
    const EOF_CONVERTED: u32 = 62_207;
    for exponent in 0..6 {
        let place = 3u32.pow(exponent);
        let successful_digits = (0u32..=255)
            .map(|byte| byte.div_euclid(place).rem_euclid(3))
            .collect::<BTreeSet<_>>();
        let eof_digit = EOF_CONVERTED.div_euclid(place).rem_euclid(3);
        assert!(successful_digits.contains(&eof_digit));
        check_digit_collapse(&successful_digits, eof_digit);
    }
    let targets = layout::CURRENT_IY_CONVERTED_EOF_TARGET_WORDS;
    assert_eq!(targets[0] % TRIT_SIX, targets[1] % TRIT_SIX);
    assert_eq!(targets[1] - targets[0], TRIT_SIX);
}

fn check_digit_collapse(successful_digits: &BTreeSet<u32>, eof_digit: u32) {
    let trit = |data: u32, input: u32| -> u32 {
        match (data, input) {
            (0 | 1, 0) | (2, 2) => 1,
            (1, 2) | (2, 0 | 1) => 2,
            _ => 0,
        }
    };
    for first in 0..3 {
        for second in 0..3 {
            let mapped_bytes = successful_digits
                .iter()
                .map(|byte| trit(second, trit(first, *byte)))
                .collect::<BTreeSet<_>>();
            if mapped_bytes.len() == 1 {
                assert!(
                    mapped_bytes
                        .contains(&trit(second, trit(first, eof_digit))),
                    "collapsed successful digit must share EOF digit"
                );
            }
        }
    }
}

// A three-p constant writer can recover the exact two-cell signed C23 EOF
// pattern from *any* accumulator word. These are preinitialized data-operand
// requirements, not yet a loader-realized source-C frame or a branch linker.
// In particular, the byte arm must preserve its converted byte separately.
#[expect(
    clippy::arithmetic_side_effects,
    clippy::integer_division_remainder_used,
    reason = "independent exact fixed-width ternary operand construction"
)]
fn constant_writer_operands(mut target: u32) -> [u32; 3] {
    let mut second = 0;
    let mut final_operand = 0;
    let mut place = 1;
    for _ in 0..15usize {
        let (middle_digit, final_digit) = match target % 3 {
            0 => (2, 0),
            1 => (2, 2),
            _ => (0, 2),
        };
        second += middle_digit * place;
        final_operand += final_digit * place;
        target /= 3;
        place *= 3;
    }
    [0, second, final_operand]
}

fn seeded_constant_writer_source() -> Result<Vec<u8>, String> {
    (0..7u32)
        .map(|address| {
            let opcode = if address == 6 {
                b'v'
            } else {
                b'p'
            };
            (33..=126u8)
                .find(|byte| {
                    decode_profile_instruction(u32::from(*byte), address)
                        == Some(opcode)
                })
                .ok_or_else(|| format!("no graphical {opcode} at C{address}"))
        })
        .collect()
}

#[test]
#[expect(
    clippy::cognitive_complexity,
    clippy::integer_division_remainder_used,
    reason = "all ternary input digits and both canonical C32 EOF cells"
)]
fn three_guest_crazy_operands_can_materialize_both_c32_eof_constants() {
    let targets =
        layout::typed_cfg_adapter::state_storage::encode_i32_cells(u32::MAX);
    assert_eq!(targets, [4_644_102, 299]);
    for target in targets {
        let [first, second, third] = constant_writer_operands(target);
        assert_eq!(first, 0);
        assert!(second < current_profile().word_modulus());
        assert!(third < current_profile().word_modulus());
        // Each of the 15 trits uses precisely the same three-state
        // transition table as scalar_crazy, so all 3^15 inputs are covered
        // by checking all three input digits at every position.
        let mut target_digits = target;
        let mut second_digits = second;
        let mut third_digits = third;
        for _ in 0..15usize {
            for digit in 0..3 {
                let first_result = scalar_crazy(0, digit) % 3;
                let middle_result =
                    scalar_crazy(second_digits % 3, first_result) % 3;
                assert_eq!(
                    scalar_crazy(third_digits % 3, middle_result) % 3,
                    target_digits % 3
                );
            }
            target_digits /= 3;
            second_digits /= 3;
            third_digits /= 3;
        }
        for converted in (0..=255).chain(once(62_207)) {
            let actual = scalar_crazy(
                third,
                scalar_crazy(second, scalar_crazy(first, converted)),
            );
            assert_eq!(actual, target, "converted guest word {converted}");
        }
    }
}

#[test]
#[expect(
    clippy::panic_in_result_fn,
    clippy::cognitive_complexity,
    reason = "canonical 32-bit and signed-EOF guest materialization plans"
)]
fn c32_constant_write_plan_matches_independent_three_p_oracle()
-> Result<(), String> {
    let profile = current_profile();
    assert_eq!(
        layout::plan_c32_literal_crazy_writes(historical_profile(), u32::MAX),
        Err(layout::C32LiteralCrazyError::UnsupportedProfile)
    );
    let cases = (0..=255u32).chain([256, 0x8000_0000, u32::MAX]);
    for bits in cases {
        let plan = layout::plan_c32_literal_crazy_writes(profile, bits)
            .map_err(|error| format!("{error:?}"))?;
        let target_cells =
            layout::typed_cfg_adapter::state_storage::encode_i32_cells(bits);
        let independent = [
            constant_writer_operands(target_cells[0]),
            constant_writer_operands(target_cells[1]),
        ]
        .concat();
        assert_eq!(plan.bits, bits);
        assert_eq!(plan.target_cells, target_cells);
        assert_eq!(plan.result_steps, [2, 5]);
        assert_eq!(plan.result_data_offsets, [2, 5]);
        assert_eq!(plan.operands.as_slice(), independent.as_slice());
        assert!(
            plan.operands
                .iter()
                .all(|word| *word < profile.word_modulus())
        );
        // The plan does not depend on the guest register state. For each
        // source C32 literal, verify the two required results starting
        // from a byte, from a different signed byte, and from raw EOF.
        for incoming in [0, 255, profile.eof_word()] {
            let observed = plan
                .operands
                .iter()
                .scan(incoming, |accumulator, operand| {
                    *accumulator = scalar_crazy(*operand, *accumulator);
                    Some(*accumulator)
                })
                .collect::<Vec<_>>();
            assert_eq!(
                observed.get(plan.result_steps[0]),
                Some(&target_cells[0])
            );
            assert_eq!(
                observed.get(plan.result_steps[1]),
                Some(&target_cells[1])
            );
        }
    }
    let successful_ff = layout::plan_c32_literal_crazy_writes(profile, 255)
        .map_err(|error| format!("{error:?}"))?;
    let actual_eof = layout::plan_c32_literal_crazy_writes(profile, u32::MAX)
        .map_err(|error| format!("{error:?}"))?;
    assert_eq!(successful_ff.target_cells, [255, 0]);
    assert_eq!(actual_eof.target_cells, [4_644_102, 299]);
    assert_ne!(successful_ff.operands, actual_eof.operands);
    Ok(())
}

#[test]
#[expect(
    clippy::indexing_slicing,
    clippy::panic_in_result_fn,
    clippy::too_many_lines,
    clippy::cognitive_complexity,
    reason = "bounded manually seeded normative VM trace with exact write cells"
)]
fn six_real_guest_p_steps_write_exact_two_cell_c32_eof_constant()
-> Result<(), String> {
    let profile = current_profile();
    let source = seeded_constant_writer_source()?;
    assert_eq!(source.len(), 7);
    let initial = ProfileMachine::from_source(profile, &source, vec![])
        .map_err(|error| error.to_string())?;
    let plan = layout::plan_c32_literal_crazy_writes(profile, u32::MAX)
        .map_err(|error| format!("{error:?}"))?;
    let targets = plan.target_cells;
    let operands = plan.operands;
    assert_eq!(plan.result_steps, [2, 5]);
    assert_eq!(plan.result_data_offsets, [2, 5]);
    assert_eq!(operands.len(), 6);
    for converted in [0, 1, 2, 127, 128, 255, 62_207] {
        // These seeded operands model the required linker precondition.
        // A source-valid loader/constant allocator must still establish
        // them before this fragment can be embedded in a C23 guest.
        let mut memory = initial.memory().to_vec();
        for (index, word) in operands.iter().enumerate() {
            let address = usize::try_from(CONSTANT_WRITER_DATA_BASE)
                .map_err(|error| error.to_string())?
                + index;
            memory[address] = *word;
        }
        let mut vm = ProfileMachine::from_state(
            profile,
            memory,
            Vec::new(),
            ProfileRegisters {
                accumulator: converted,
                code_pointer: 0,
                data_pointer: CONSTANT_WRITER_DATA_BASE,
            },
        )
        .map_err(|error| error.to_string())?;
        let mut trace = Vec::new();
        let outcome = vm
            .run_traced(7, &mut |step| trace.push(*step))
            .map_err(|error| error.to_string())?;
        assert_eq!(outcome, RunOutcome::Terminated {
            reason: Termination::HaltInstruction,
            steps: 7,
        });
        assert_eq!(trace.len(), 7);
        let mut accumulator = converted;
        for (index, word) in operands.iter().enumerate() {
            let step = &trace[index];
            let address = CONSTANT_WRITER_DATA_BASE
                + u32::try_from(index).map_err(|error| error.to_string())?;
            assert_eq!(step.decoded, Some(b'p'));
            assert_eq!(step.before.registers.data_pointer, address);
            assert_eq!(step.before.registers.accumulator, accumulator);
            assert_eq!(
                step.memory_reads
                    .data
                    .map(|read| (read.address, read.value)),
                Some((address, *word))
            );
            accumulator = scalar_crazy(*word, accumulator);
            assert_eq!(step.after.registers.accumulator, accumulator);
            assert_eq!(vm.memory_word(address), Ok(accumulator));
        }
        assert_eq!(trace[6].decoded, Some(b'v'));
        assert_eq!(
            vm.memory_word(
                CONSTANT_WRITER_DATA_BASE + plan.result_data_offsets[0]
            ),
            Ok(targets[0])
        );
        assert_eq!(
            vm.memory_word(
                CONSTANT_WRITER_DATA_BASE + plan.result_data_offsets[1]
            ),
            Ok(targets[1])
        );
        assert_eq!(vm.output(), &[]);
        assert_eq!(vm.input_consumed(), 0);
    }
    Ok(())
}

// A rotate is a bijection on all N15 words. Unlike three-p constant folding,
// two seeded '*' operations write the two C32 target words *adjacently*.
// This is not evidence that a graphical source can initialize their seeds.
#[expect(
    clippy::arithmetic_side_effects,
    clippy::integer_division_remainder_used,
    reason = "independent N15 trit-permutation oracle"
)]
const fn independent_n15_rotate(mut seed: u32) -> u32 {
    let low = seed % 3;
    seed /= 3;
    seed + low * 4_782_969
}

fn seeded_adjacent_rotate_source() -> Result<Vec<u8>, String> {
    b"**v"
        .iter()
        .enumerate()
        .map(|(position, opcode)| {
            let address =
                u32::try_from(position).map_err(|error| error.to_string())?;
            (33..=126u8)
                .find(|byte| {
                    decode_profile_instruction(u32::from(*byte), address)
                        == Some(*opcode)
                })
                .ok_or_else(|| format!("no graphical {opcode} at C{address}"))
        })
        .collect()
}

#[test]
#[expect(
    clippy::panic_in_result_fn,
    clippy::cognitive_complexity,
    reason = "all C32 bit classes and their independent adjacent rotate seeds"
)]
fn c32_literal_rotate_plan_is_exact_and_adjacent() -> Result<(), String> {
    let profile = current_profile();
    assert_eq!(
        layout::plan_c32_literal_rotate_writes(historical_profile(), u32::MAX),
        Err(layout::C32LiteralRotateError::UnsupportedProfile)
    );
    for bits in (0..=255u32).chain([256, 0x8000_0000, u32::MAX]) {
        let plan = layout::plan_c32_literal_rotate_writes(profile, bits)
            .map_err(|error| format!("{error:?}"))?;
        let targets =
            layout::typed_cfg_adapter::state_storage::encode_i32_cells(bits);
        assert_eq!(plan.bits, bits);
        assert_eq!(plan.target_cells, targets);
        assert_eq!(plan.result_steps, [0, 1]);
        assert_eq!(plan.result_data_offsets, [0, 1]);
        for (seed, target) in plan.initial_data_words.into_iter().zip(targets) {
            assert!(seed < profile.word_modulus());
            assert_eq!(independent_n15_rotate(seed), target);
            // A data read is the only operand of '*'; A is irrelevant.
            for incoming in [0, 255, 62_207, profile.eof_word()] {
                assert_eq!(independent_n15_rotate(seed), target);
                assert!(incoming < profile.word_modulus());
            }
        }
        assert_eq!(
            layout::typed_cfg_adapter::state_storage::decode_i32_cells(
                plan.target_cells
            ),
            Some(bits)
        );
    }
    assert_eq!(
        layout::plan_c32_literal_rotate_writes(profile, u32::MAX)
            .map_err(|error| format!("{error:?}"))?
            .initial_data_words,
        [13_932_306, 897]
    );
    assert_eq!(
        layout::plan_c32_literal_rotate_writes(profile, 255)
            .map_err(|error| format!("{error:?}"))?
            .initial_data_words,
        [765, 0]
    );
    Ok(())
}

// The actual data-store effects are proven through both the decoded
// instruction and its data read; a changed-cell delta alone is insufficient
// for a value-preserving rotation such as zero-to-zero.
#[expect(
    clippy::indexing_slicing,
    clippy::panic_in_result_fn,
    reason = "the caller checks the VM trace has exactly three entries"
)]
fn assert_two_adjacent_c32_rotate_steps(
    trace: &[malbolge::ProfileStepTrace],
    plan: &layout::C32LiteralRotatePlan,
    vm: &ProfileMachine,
    data_base: u32,
) -> Result<(), String> {
    for (index, target) in plan.target_cells.iter().enumerate() {
        let step = &trace[index];
        let data_address = data_base
            .checked_add(
                u32::try_from(index).map_err(|error| error.to_string())?,
            )
            .ok_or("guest data-address overflow")?;
        assert_eq!(step.decoded, Some(b'*'), "rotate step {index} opcode");
        assert_eq!(
            step.before.registers.data_pointer, data_address,
            "rotate step {index} data pointer"
        );
        assert_eq!(
            step.after.registers.accumulator, *target,
            "rotate step {index} accumulator"
        );
        assert_eq!(
            step.memory_reads
                .data
                .map(|read| (read.address, read.value)),
            Some((data_address, plan.initial_data_words[index])),
            "rotate step {index} source seed"
        );
        // A physical '*' still stores a word if the rotation is
        // unchanged. The VM delta records *changes*, not writes.
        let changed = plan.initial_data_words[index] != *target;
        assert_eq!(
            step.memory_delta
                .data
                .map(|write| { (write.address, write.before, write.after) }),
            changed.then_some((
                data_address,
                plan.initial_data_words[index],
                *target,
            )),
            "rotate step {index} changed-cell delta"
        );
        assert_eq!(
            vm.memory_word(data_address),
            Ok(*target),
            "rotate step {index} committed word"
        );
        assert!(
            step.memory_delta.encryption.is_some(),
            "rotate step {index} code encryption"
        );
    }
    Ok(())
}

#[test]
#[expect(
    clippy::indexing_slicing,
    clippy::panic_in_result_fn,
    clippy::cognitive_complexity,
    reason = "three real normative guest steps and two adjacent physical writes"
)]
fn two_real_guest_rotates_materialize_adjacent_c32_cells() -> Result<(), String>
{
    let profile = current_profile();
    let source = seeded_adjacent_rotate_source()?;
    assert_eq!(source.len(), 3);
    assert_eq!(layout::admit_c23_probe_graphical_source(&source), Ok(()));
    let loaded = ProfileMachine::from_source(profile, &source, vec![])
        .map_err(|error| error.to_string())?;
    for bits in [0, 255, 256, 0x8000_0000, u32::MAX] {
        let plan = layout::plan_c32_literal_rotate_writes(profile, bits)
            .map_err(|error| format!("{error:?}"))?;
        for converted in [0, 1, 2, 127, 128, 255, 62_207] {
            let mut memory = loaded.memory().to_vec();
            for (index, seed) in plan.initial_data_words.iter().enumerate() {
                memory[usize::try_from(CONSTANT_WRITER_DATA_BASE)
                    .map_err(|error| error.to_string())?
                    + index] = *seed;
            }
            let mut vm = ProfileMachine::from_state(
                profile,
                memory,
                vec![],
                ProfileRegisters {
                    accumulator: converted,
                    code_pointer: 0,
                    data_pointer: CONSTANT_WRITER_DATA_BASE,
                },
            )
            .map_err(|error| error.to_string())?;
            let mut trace = Vec::new();
            let outcome = vm
                .run_traced(3, &mut |step| trace.push(*step))
                .map_err(|error| error.to_string())?;
            assert_eq!(outcome, RunOutcome::Terminated {
                reason: Termination::HaltInstruction,
                steps: 3,
            });
            assert_eq!(trace.len(), 3);
            assert_two_adjacent_c32_rotate_steps(
                &trace,
                &plan,
                &vm,
                CONSTANT_WRITER_DATA_BASE,
            )?;
            assert_eq!(trace[2].decoded, Some(b'v'));
            assert_eq!(vm.output(), &[]);
            assert_eq!(vm.input_consumed(), 0);
        }
    }
    Ok(())
}

// Exact source-loaded C32 guest storage. Unlike the isolated pre-seeded
// rotate plan, this five-byte graphical source initializes all memory
// through the normative loader. A physical j shifts D past the code and
// two consecutive reached * steps write adjacent, full-width C32 words.
// It is a constant, not a getchar-dependent source-C checksum.
#[test]
#[expect(
    clippy::indexing_slicing,
    clippy::panic_in_result_fn,
    clippy::too_many_lines,
    clippy::cognitive_complexity,
    reason = "real VM four-step pointer, loader, storage and encryption proof"
)]
fn graphical_loader_reaches_adjacent_c32_rotates_without_host_seeding()
-> Result<(), String> {
    const SOURCE: &[u8; 5] = b"(&%N$";
    const BITS: u32 = 351_548_234;
    const DATA_BASE: u32 = 41;
    const SEED_WORDS: [u32; 2] = [7_174_492, 72];
    const RESULT_WORDS: [u32; 2] = [7_174_466, 24];

    let profile = current_profile();
    for (code_pointer, decoded) in b"j**v".iter().enumerate() {
        let position =
            u32::try_from(code_pointer).map_err(|error| error.to_string())?;
        assert_eq!(
            decode_profile_instruction(
                u32::from(SOURCE[code_pointer]),
                position
            ),
            Some(*decoded),
            "graphical reached code C{code_pointer}"
        );
    }
    // The last source byte is loader data, not an executed j instruction.
    assert_eq!(
        decode_profile_instruction(u32::from(SOURCE[4]), 4),
        Some(b'j')
    );
    assert_eq!(
        scalar_crazy(u32::from(SOURCE[3]), u32::from(SOURCE[4])),
        SEED_WORDS[0]
    );
    assert_eq!(
        scalar_crazy(u32::from(SOURCE[4]), SEED_WORDS[0]),
        SEED_WORDS[1]
    );
    let plan = layout::plan_c32_literal_rotate_writes(profile, BITS)
        .map_err(|error| format!("{error:?}"))?;
    assert_eq!(plan.initial_data_words, SEED_WORDS);
    assert_eq!(
        layout::select_rotated_loader_seed(
            profile,
            layout::RotatedLoaderSeedGeometry {
                first_data_address: DATA_BASE,
                first_rotations: 0,
                source_length: 5
            },
            SEED_WORDS
        ),
        Ok(*b"N$"),
        "the exact source tail must match existing verified seed selector"
    );
    // This only proves a source-loadable *literal* C32. With the same
    // code/control grammar, neither true EOF nor successful 0xff can
    // be initialized from a graphical loader tail at these addresses.
    for bits in [255, u32::MAX] {
        let required = layout::plan_c32_literal_rotate_writes(profile, bits)
            .map_err(|error| format!("{error:?}"))?;
        assert_eq!(
            layout::select_rotated_loader_seed(
                profile,
                layout::RotatedLoaderSeedGeometry {
                    first_data_address: DATA_BASE,
                    first_rotations: 0,
                    source_length: 5,
                },
                required.initial_data_words
            ),
            Err(layout::LoaderSeedSelectionError::NoLoadableSeed),
            "unrealized signed-input literal {bits:#x}"
        );
    }
    assert_eq!(plan.target_cells, RESULT_WORDS);
    assert_eq!(
        layout::typed_cfg_adapter::state_storage::decode_i32_cells(
            plan.target_cells
        ),
        Some(BITS)
    );

    let mut vm = ProfileMachine::from_source(profile, SOURCE, vec![])
        .map_err(|error| error.to_string())?;
    for (offset, word) in SEED_WORDS.iter().enumerate() {
        let address = DATA_BASE
            .checked_add(
                u32::try_from(offset).map_err(|error| error.to_string())?,
            )
            .ok_or("address overflow")?;
        assert_eq!(vm.memory_word(address), Ok(*word));
        // This source's loader period is six: M5,M6 = M41,M42.
        let origin = 5u32
            .checked_add(
                u32::try_from(offset).map_err(|error| error.to_string())?,
            )
            .ok_or("address overflow")?;
        assert_eq!(vm.memory_word(origin), Ok(*word));
    }
    let mut trace = Vec::new();
    let outcome = vm
        .run_traced(4, &mut |step| trace.push(*step))
        .map_err(|error| error.to_string())?;
    assert_eq!(outcome, RunOutcome::Terminated {
        reason: Termination::HaltInstruction,
        steps: 4,
    });
    assert_eq!(trace.len(), 4);
    assert_eq!(trace[0].decoded, Some(b'j'));
    assert_eq!(trace[0].before.registers.data_pointer, 0);
    assert_eq!(trace[0].after.registers.data_pointer, DATA_BASE);
    assert_eq!(trace[0].memory_reads.data.map(|word| word.value), Some(40));
    assert!(trace[0].memory_delta.encryption.is_some());
    assert_two_adjacent_c32_rotate_steps(&trace[1..3], &plan, &vm, DATA_BASE)?;
    assert_eq!(trace[1].before.registers.code_pointer, 1);
    assert_eq!(trace[2].before.registers.code_pointer, 2);
    assert_eq!(trace[3].decoded, Some(b'v'));
    assert_eq!(vm.output(), &[]);
    assert_eq!(vm.input_consumed(), 0);
    Ok(())
}

// Finite obstruction for direct source-tail-derivative C32 EOF storage.
// Given any two printable loader suffix bytes, the six recurrence phases
// enumerate all untouched expanded data words. Allow *any* 0..14 extra
// right-trit rotations of each word, not just the new two-step writer.
// This rules out only loader plus rotations, not guest crazy synthesis,
// alternate source-cell writes, control branching or general C compilation.
#[test]
#[expect(
    clippy::excessive_nesting,
    clippy::panic_in_result_fn,
    reason = "bounded exhaustive independent 94²-by-six-by-fifteen oracle"
)]
fn no_printable_loader_expansion_rotations_supply_c32_eof_seeds()
-> Result<(), String> {
    let profile = current_profile();
    let signed_eof = layout::plan_c32_literal_rotate_writes(profile, u32::MAX)
        .map_err(|error| format!("{error:?}"))?;
    let successful_ff = layout::plan_c32_literal_rotate_writes(profile, 255)
        .map_err(|error| format!("{error:?}"))?;
    let unavailable = [
        signed_eof.initial_data_words[0],
        signed_eof.initial_data_words[1],
        successful_ff.initial_data_words[1],
    ];
    assert_eq!(unavailable, [13_932_306, 897, 0]);
    let mut saw_ff_low_seed = false;
    let mut examined = 0usize;
    for first in 33..=126u8 {
        for second in 33..=126u8 {
            let (mut older, mut previous) =
                (u32::from(first), u32::from(second));
            for phase in 0usize..6 {
                let next = scalar_crazy(older, previous);
                older = previous;
                previous = next;
                let mut rotated = next;
                for turns in 0usize..15 {
                    saw_ff_low_seed |=
                        rotated == successful_ff.initial_data_words[0];
                    assert!(
                        !unavailable.contains(&rotated),
                        "forbidden {rotated}; tail {first},{second}; \
                         {phase}/{turns}"
                    );
                    rotated = independent_n15_rotate(rotated);
                    examined = examined.saturating_add(1);
                }
                assert_eq!(rotated, next, "exact 15-trit rotation cycle");
            }
        }
    }
    assert_eq!(examined, 94 * 94 * 6 * 15);
    assert!(
        saw_ff_low_seed,
        "positive control: byte ff low seed is genuinely reachable"
    );
    Ok(())
}
