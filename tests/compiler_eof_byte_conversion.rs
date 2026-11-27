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
//   - Exhaustive 257-case C23 signed getchar-to-putchar ternary-word proof.
// - Must-Not:
//   - Mistake a scalar conversion plan for executable source-cell placement.
// - Allows:
//   - Inputs: 256 successful byte words and the N15 EOF sentinel.
//   - Outputs: admitted operand plan or precise byte/EOF failure.
//   - Side effects: none; all checks are deterministic pure arithmetic.
// - Split-When:
//   - Layout assigns and replays both real crazy operand data cells.
// - Merge-When:
//   - Guest C stdio realizes and checks signed EOF conversion end to end.
// - Summary:
//   - Separates proof of correct crazy words from real guest implementation.

//! A bounded algebraic prerequisite, not a proof of guest-executable C I/O.

#[path = "../src/compiler/malbolge-layout/composition/lib.rs"]
pub mod layout;

use std::array::from_fn;

use layout::{
    C23SignedOutputWordPlanError, CURRENT_C23_SIGNED_OUTPUT_WORDS,
    admit_c23_signed_output_word_plan,
};
use malbolge::{
    ProfileDescriptor, ProfileMachine, ProfileRegisters, ProfileStepTrace,
    RunOutcome, Termination, TraceInput, current_profile,
    decode_profile_instruction, historical_profile, profile_crazy,
    profile_rotate,
};

fn scalar_crazy(data: u32, accumulator: u32, trits: u8) -> u32 {
    let mut accumulator_word = accumulator;
    let mut data_word = data;
    let mut place = 1u32;
    let mut output = 0u32;
    for _ in 0..trits {
        let value =
            match (data_word.rem_euclid(3), accumulator_word.rem_euclid(3)) {
                (0 | 1, 0) | (2, 2) => 1,
                (1, 2) | (2, 0 | 1) => 2,
                _ => 0,
            };
        output = output.saturating_add(place.saturating_mul(value));
        place = place.saturating_mul(3);
        data_word = data_word.div_euclid(3);
        accumulator_word = accumulator_word.div_euclid(3);
    }
    output
}

#[test]
fn two_real_crazy_operand_words_cover_every_c23_getchar_outcome()
-> Result<(), String> {
    let profile = current_profile();
    let plan = admit_c23_signed_output_word_plan(
        profile,
        CURRENT_C23_SIGNED_OUTPUT_WORDS,
    )
    .map_err(|error| {
        format!("complete C23 signed byte conversion: {error:?}")
    })?;
    check_complete_conversion(plan.operands(), profile);
    Ok(())
}

fn check_complete_conversion(operands: [u32; 2], profile: &ProfileDescriptor) {
    assert_eq!(operands, [87_844, 2_551], "fixed operand pair changed");
    for input in 0..=256u32 {
        let (machine_input, expected) = if input == 256 {
            (profile.eof_word(), 255u32)
        } else {
            (input, input)
        };
        let [first, second] = operands;
        let intermediate = scalar_crazy(first, machine_input, 15);
        let result = scalar_crazy(second, intermediate, 15);
        assert_eq!(
            profile_crazy(first, machine_input, 15),
            intermediate,
            "intermediate VM primitive disagrees with scalar C23 oracle"
        );
        assert_eq!(
            profile_crazy(second, intermediate, 15),
            result,
            "final VM primitive disagrees with scalar C23 oracle"
        );
        assert_eq!(
            result.rem_euclid(256),
            expected,
            "wrong C23 unsigned-char conversion for input {input}"
        );
    }
    assert_ne!(
        profile.eof_word().rem_euclid(256),
        255,
        "raw EOF must require conversion"
    );
}

#[test]
fn wrong_or_unplaceable_operands_do_not_acquire_a_conversion_proof() {
    let profile = current_profile();
    assert_eq!(
        admit_c23_signed_output_word_plan(
            historical_profile(),
            CURRENT_C23_SIGNED_OUTPUT_WORDS,
        ),
        Err(C23SignedOutputWordPlanError::UnsupportedProfile),
    );
    assert_eq!(
        admit_c23_signed_output_word_plan(profile, [
            profile.word_modulus(),
            2_551
        ],),
        Err(C23SignedOutputWordPlanError::InvalidOperand),
    );
    for operands in [[87_844, 2_552], [87_845, 2_551], [2_551, 87_844], [0, 0]]
    {
        assert!(
            admit_c23_signed_output_word_plan(profile, operands).is_err(),
            "mutation unexpectedly preserved all C23 outcomes: {operands:?}"
        );
    }
}

// A candidate only converts C23 signed getchar if *every* successful
// byte and EOF has the exact putchar unsigned-char result.
fn converts_c23_getchar_to_putchar(
    operands: &[u32],
    trits: u8,
    eof: u32,
) -> bool {
    (0..=256u32).all(|input| {
        let word = if input == 256 {
            eof
        } else {
            input
        };
        let result = operands.iter().fold(word, |accumulator, &data| {
            scalar_crazy(data, accumulator, trits)
        });
        result.rem_euclid(256)
            == if input == 256 {
                255
            } else {
                input
            }
    })
}

// Screen every untouched loader phase and 2..12 adjacent operands. The
// sample counter is only a filter; a four-sample pass is checked against
// all 257 possible C23 getchar outcomes before it counts as a solution.
fn passive_loader_candidate_counts(
    memory: &[u32; 26],
    trits: u8,
    eof: u32,
) -> ([usize; 11], usize) {
    let mut sample_counts = [0usize; 11];
    let mut complete_count = 0usize;
    let samples = [0, 1, 255, eof];
    let expected = [0, 1, 255, 255];
    // Every expanded-word phase repeats every 12 transitions. The first
    // phase begins at address 2, and the 12-word witness stays in bounds.
    for window in memory.windows(12).skip(2).take(12) {
        let Some((&first, tail)) = window.split_first() else {
            continue;
        };
        let mut observed = samples.map(|acc| scalar_crazy(first, acc, trits));
        for ((length, count), &operand) in
            (2..=12usize).zip(&mut sample_counts).zip(tail)
        {
            for accumulator in &mut observed {
                *accumulator = scalar_crazy(operand, *accumulator, trits);
            }
            let Some(prefix) = window.get(..length) else {
                continue;
            };
            if observed
                .iter()
                .zip(expected)
                .any(|(&value, wanted)| value.rem_euclid(256) != wanted)
            {
                continue;
            }
            *count = count.saturating_add(1);
            if converts_c23_getchar_to_putchar(prefix, trits, eof) {
                complete_count = complete_count.saturating_add(1);
            }
        }
    }
    (sample_counts, complete_count)
}

fn scalar_loader_words<const N: usize>(
    [first, second]: [u32; 2],
    trits: u8,
) -> [u32; N] {
    let mut previous = [first, second];
    from_fn(|index| match index {
        0 => first,
        1 => second,
        _ => {
            let [left, right] = previous;
            let next = scalar_crazy(left, right, trits);
            previous = [right, next];
            next
        },
    })
}

// The loader's ternary recurrence operates independently on each trit.
// Each ordered pair of trits enters a 2- or 3-cycle after at most one
// transition; the least common period is 6. Exhaust two full periods
// for every graphical seed pair, not just the first expanded cells.
// No guest C output is published by this negative feasibility study.
#[test]
fn passive_loader_words_cannot_convert_signed_eof_in_twelve_crazy_steps() {
    let profile = current_profile();
    let eof = profile.eof_word();
    let mut four_sample_matches = [0usize; 11];
    let mut complete_matches = 0usize;

    for first in 33..=126u32 {
        for second in 33..=126u32 {
            // Positions zero and one are the two graphical source-tail
            // words; all later cells follow the real loader recurrence.
            let memory = scalar_loader_words::<26>(
                [first, second],
                profile.word_trits(),
            );
            assert_eq!(
                memory.get(1..14),
                memory.get(13..26),
                "graphical tail ({first},{second}) violated the 12-cycle"
            );
            let (sample_counts, complete_count) =
                passive_loader_candidate_counts(
                    &memory,
                    profile.word_trits(),
                    eof,
                );
            for (count, subtotal) in
                four_sample_matches.iter_mut().zip(sample_counts)
            {
                *count = count.saturating_add(subtotal);
            }
            complete_matches = complete_matches.saturating_add(complete_count);
        }
    }
    assert_eq!(
        four_sample_matches,
        [0, 0, 16, 0, 16, 0, 0, 0, 16, 0, 16],
        "a different loader candidate population requires renewed review"
    );
    assert_eq!(
        complete_matches, 0,
        "an actual passive-loader conversion would need guest layout proof"
    );
}

// A graphical source tail can supply a signed EOF conversion after nine
// exact rotations of one loader-expanded operand. The linker has not
// generated those nine writes or restored D for a subsequent p/p/output.
// This is a constructive pre-layout witness, not a compiled C guest.
#[test]
fn source_loaded_rotated_operands_admit_signed_eof_conversion()
-> Result<(), String> {
    let profile = current_profile();
    let source = graphical_conversion_source()?;
    let machine = ProfileMachine::from_source(profile, &source, Vec::new())
        .map_err(|error| format!("91 source cells: {error:?}"))?;
    let words = scalar_loader_words::<8>([73, 121], profile.word_trits());
    let [_, _, repeated, _, _, _, first_word, second] = words;
    check_loaded_words(&machine, words);
    if first_word != repeated || second != 121 {
        return Err("the loader phase recurrence changed".to_owned());
    }
    let first = rotate_nine(first_word, profile);
    if [first, second] != [7_138_732, 121] {
        return Err("source-derived rotation changed".to_owned());
    }
    let plan = admit_c23_signed_output_word_plan(profile, [first, second])
        .map_err(|error| format!("source-derived C23 operands: {error:?}"))?;
    if plan.operands() != [first, second]
        || !converts_c23_getchar_to_putchar(
            &[first, second],
            profile.word_trits(),
            profile.eof_word(),
        )
    {
        return Err(
            "source-derived pair failed all-outcome conversion".to_owned()
        );
    }
    let extra_rotation = scalar_rotate(first, profile);
    if extra_rotation == first
        || admit_c23_signed_output_word_plan(profile, [extra_rotation, second])
            .is_ok()
    {
        return Err("extra rotation preserved exact C23 conversion".to_owned());
    }
    Ok(())
}

fn graphical_conversion_source() -> Result<Vec<u8>, String> {
    // Position-dependent XLAT1 admits the tail "Iy" at C=89 and 90.
    // Prepend 89 independently encoded no-ops rather than claiming the
    // graphical loader can start with the invalid source bytes at C=0.
    let mut source = Vec::with_capacity(91);
    for position in 0..89u32 {
        let byte = (33..=126u8)
            .find(|cell| {
                decode_profile_instruction(u32::from(*cell), position)
                    == Some(b'o')
            })
            .ok_or_else(|| format!("missing graphical nop at {position}"))?;
        source.push(byte);
    }
    source.extend_from_slice(b"Iy");
    if decode_profile_instruction(73, 89) != Some(b'o')
        || decode_profile_instruction(121, 90)
            != Some(current_profile().input_instruction())
    {
        return Err("graphical conversion tail changed".to_owned());
    }
    Ok(source)
}

fn check_loaded_words(machine: &ProfileMachine, words: [u32; 8]) {
    // The same loader word recurs at phase four, immediately before
    // phase five. Addresses 95 and 96 can be consumed consecutively.
    for (address, word) in (89..=96u32).zip(words) {
        assert_eq!(
            machine.memory_word(address),
            Ok(word),
            "the normative loader disagrees at address {address}"
        );
    }
}

const fn scalar_rotate(word: u32, profile: &ProfileDescriptor) -> u32 {
    word.div_euclid(3).saturating_add(
        word.rem_euclid(3)
            .saturating_mul(profile.word_modulus().div_euclid(3)),
    )
}

fn rotate_nine(mut word: u32, profile: &ProfileDescriptor) -> u32 {
    for _ in 0..9u32 {
        let independently_rotated = scalar_rotate(word, profile);
        assert_eq!(
            profile_rotate(word, profile.word_modulus()),
            independently_rotated,
            "normative rotation disagrees with independent scalar rotation",
        );
        word = independently_rotated;
    }
    word
}

// An algebraically proven pair of p operands is not itself a code image.
// Execute representative single-read N15 /,p,p,<,v traces with those cells.
// The preceding scalar test already exhausts all 257 algebraic outcomes.
// *explicitly seeded* beyond the graphical source. This isolates the exact
// missing physical constant-placement and data-pointer setup obligations:
// it does not claim that the C frontend can emit those operands or the loop.
#[test]
fn seeded_one_read_c23_output_executes_real_crazy_writes_for_byte_and_eof()
-> Result<(), String> {
    let profile = current_profile();
    let operands = admit_c23_signed_output_word_plan(
        profile,
        CURRENT_C23_SIGNED_OUTPUT_WORDS,
    )
    .map_err(|error| format!("unproved C23 operands: {error:?}"))?
    .operands();
    let seeded = seeded_conversion_memory(profile, operands)?;
    let registers = ProfileRegisters {
        accumulator: profile.eof_word(),
        code_pointer: 0,
        data_pointer: 99,
    };
    for value in [0, 1, 0x7b, 0x80, 0xff, 256u32] {
        let (input, expected, observed_input) = if value == 256 {
            (Vec::new(), 255u8, TraceInput::EndOfInput)
        } else {
            let byte =
                u8::try_from(value).map_err(|error| error.to_string())?;
            (vec![byte], byte, TraceInput::Byte(byte))
        };
        let mut machine = ProfileMachine::from_state(
            profile,
            seeded.clone(),
            input.clone(),
            registers,
        )
        .map_err(|error| format!("seeded VM: {error:?}"))?;
        let mut trace = Vec::new();
        let outcome = machine
            .run_traced(5, &mut |step| trace.push(*step))
            .map_err(|error| format!("VM transition: {error:?}"))?;
        let [read, first, second, output, halt] = trace.as_slice() else {
            return Err(format!("expected five steps for input class {value}"));
        };
        check_conversion_outcome(
            &machine,
            outcome,
            (value, expected),
            input.len(),
        );
        check_conversion_trace(
            &machine,
            [read, first, second, output, halt],
            operands,
            (value, expected, observed_input),
        );
    }
    Ok(())
}

fn seeded_conversion_memory(
    profile: &'static ProfileDescriptor,
    [first, second]: [u32; 2],
) -> Result<Vec<u32>, String> {
    let source = b"/pp<v"
        .iter()
        .enumerate()
        .map(|(at, &opcode)| {
            let position =
                u32::try_from(at).map_err(|error| error.to_string())?;
            (33..=126u8)
                .find(|byte| {
                    decode_profile_instruction(u32::from(*byte), position)
                        == Some(opcode)
                })
                .ok_or_else(|| format!("missing graphical opcode at {at}"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let loaded = ProfileMachine::from_source(profile, &source, Vec::new())
        .map_err(|error| format!("graphical source: {error:?}"))?;
    // No data operand is graphical or derived from the actual loader.
    if first <= 126 || second <= 126 {
        return Err(
            "expected explicitly seeded non-graphical operands".to_owned()
        );
    }
    let mut seeded = loaded.memory().to_vec();
    *seeded.get_mut(100).ok_or("missing first target word")? = first;
    *seeded.get_mut(101).ok_or("missing second target word")? = second;
    Ok(seeded)
}

fn check_conversion_outcome(
    machine: &ProfileMachine,
    outcome: RunOutcome,
    (value, expected): (u32, u8),
    input_len: usize,
) {
    assert_eq!(
        outcome,
        RunOutcome::Terminated {
            reason: Termination::HaltInstruction,
            steps: 5,
        },
        "input class {value}"
    );
    assert_eq!(machine.output(), &[expected], "input class {value}");
    assert_eq!(machine.input_consumed(), input_len, "one real read");
}

fn check_conversion_trace(
    machine: &ProfileMachine,
    [read, first_step, second_step, output, halt]: [&ProfileStepTrace; 5],
    [first, second]: [u32; 2],
    (value, expected, observed_input): (u32, u8, TraceInput),
) {
    let profile = current_profile();
    let input_word = if value == 256 {
        profile.eof_word()
    } else {
        value
    };
    assert_eq!(
        read.input,
        Some(observed_input),
        "wrong input class {value}"
    );
    assert_eq!(
        read.before.registers.data_pointer, 99,
        "read pointer changed"
    );
    assert_eq!(
        read.after.registers.accumulator, input_word,
        "read word changed"
    );
    let intermediate = scalar_crazy(first, input_word, profile.word_trits());
    check_crazy_step(machine, first_step, (100, first, intermediate));
    let converted = scalar_crazy(second, intermediate, profile.word_trits());
    check_crazy_step(machine, second_step, (101, second, converted));
    assert_eq!(output.decoded, Some(b'<'), "output instruction absent");
    assert_eq!(
        output.output,
        Some(expected),
        "wrong guest output for {value}"
    );
    assert_eq!(halt.decoded, Some(b'v'), "explicit halt absent");
}

fn check_crazy_step(
    machine: &ProfileMachine,
    step: &ProfileStepTrace,
    (address, operand, result): (u32, u32, u32),
) {
    assert_eq!(step.decoded, Some(b'p'), "crazy instruction absent");
    assert_eq!(
        step.before.registers.data_pointer, address,
        "crazy pointer changed"
    );
    assert_eq!(
        step.memory_reads.data.map(|read| read.value),
        Some(operand),
        "wrong crazy operand at {address}"
    );
    assert_eq!(
        step.after.registers.accumulator, result,
        "wrong crazy result at {address}"
    );
    assert_eq!(
        machine.memory_word(address),
        Ok(result),
        "wrong final data word at {address}"
    );
    assert_eq!(
        step.memory_delta.data.map(|write| (
            write.address,
            write.before,
            write.after
        )),
        Some((address, operand, result)),
        "wrong physical crazy write at {address}"
    );
}
