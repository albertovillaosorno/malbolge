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
//   - Real repeated same-cell guest rotations with source-bound pointer reset.
// - Must-Not:
//   - Claim rotated 44/72 operands implement signed C23 conversion.
// - Allows:
//   - Inputs: exact N15 target and one through fifteen preparation rounds.
//   - Outputs: real rotate and jump traces, final byte from the actual VM.
//   - Side effects: bounded isolated normative VM execution.
// - Split-When:
//   - General repeated-data-operand synthesis subsumes the fixed reset chain.
// - Merge-When:
//   - P2 compiler can physically prepare C23 operands and link control.
// - Summary:
//   - Sixteen rounds collide with a fixed source pointer cell.

//! Real same-cell guest rotation with a source-validated three-jump reset.

#[path = "../src/compiler/malbolge-layout/composition/lib.rs"]
pub mod layout;

use std::fmt::{Arguments, Debug};
use std::iter::once;

use malbolge::{
    ProfileMachine, ProfileRegisters, ProfileStepTrace, RunOutcome,
    Termination, TraceInput, current_profile, historical_profile,
};

macro_rules! check_eq {
    ($actual:expr, $expected:expr $(,)?) => {
        check_equal(
            &$actual,
            &$expected,
            format_args!("{}", stringify!($actual)),
        )?
    };
    ($actual:expr, $expected:expr, $($context:tt)+) => {
        check_equal(&$actual, &$expected, format_args!($($context)+))?
    };
}

macro_rules! check {
    ($condition:expr $(,)?) => {
        check_eq!($condition, true)
    };
    ($condition:expr, $($context:tt)+) => {
        check_eq!($condition, true, $($context)+)
    };
}

const WORD_MODULUS: u32 = 14_348_907;
const SEED_WORD: u32 = 7_174_457;

type CheckResult = Result<(), String>;
type LoaderTail = ([u8; 2], u32);

fn check_equal<L, R>(
    actual: &L,
    expected: &R,
    context: Arguments<'_>,
) -> Result<(), String>
where
    L: Debug + PartialEq<R> + ?Sized,
    R: Debug + ?Sized,
{
    if actual == expected {
        Ok(())
    } else {
        Err(format!("{context}: expected {expected:?}, got {actual:?}"))
    }
}

fn at<T>(cells: &[T], position: usize) -> Result<T, String>
where
    T: Copy,
{
    cells
        .get(position)
        .copied()
        .ok_or_else(|| format!("missing cell at position {position}"))
}

fn round_start(
    round: usize,
    base: usize,
    stride: usize,
) -> Result<usize, String> {
    round
        .checked_mul(stride)
        .and_then(|offset| base.checked_add(offset))
        .ok_or_else(|| format!("round {round} position overflow"))
}

fn offset_position(start: usize, offset: usize) -> Result<usize, String> {
    start
        .checked_add(offset)
        .ok_or_else(|| format!("offset {offset} at {start} overflows"))
}

fn run_halted(
    vm: &mut ProfileMachine,
    budget: usize,
    steps: usize,
) -> Result<Vec<ProfileStepTrace>, String> {
    let mut trace = vec![];
    let outcome = vm
        .run_traced(budget, &mut |step| trace.push(*step))
        .map_err(|error| error.to_string())?;
    check_eq!(outcome, RunOutcome::Terminated {
        reason: Termination::HaltInstruction,
        steps,
    });
    Ok(trace)
}

fn output_byte(word: u32) -> Result<u8, String> {
    u8::try_from(word & 255).map_err(|error| error.to_string())
}

fn check_jump(
    trace: &[ProfileStepTrace],
    position: usize,
    (pointer, read): (u32, Option<u32>),
) -> Result<(), String> {
    let step = at(trace, position)?;
    check_eq!(step.decoded, Some(b'j'), "C={position}");
    check_eq!(step.before.registers.data_pointer, pointer, "C={position}");
    if let Some(word) = read {
        check_eq!(
            step.memory_reads.data.map(|cell| cell.value),
            Some(word),
            "C={position}"
        );
    }
    Ok(())
}

fn check_rotation(
    trace: &[ProfileStepTrace],
    position: usize,
    word: u32,
) -> Result<u32, String> {
    let step = at(trace, position)?;
    check_eq!(step.decoded, Some(b'*'), "C={position}");
    check_eq!(
        step.before.registers.code_pointer,
        u32::try_from(position).map_err(|error| error.to_string())?
    );
    check_eq!(step.before.registers.data_pointer, 95);
    check_eq!(
        step.memory_reads
            .data
            .map(|cell| (cell.address, cell.value)),
        Some((95, word))
    );
    let rotated = scalar_rotate(word);
    check_eq!(step.after.registers.accumulator, rotated);
    check_eq!(
        step.memory_delta.data.map(|delta| delta.after),
        Some(rotated)
    );
    Ok(rotated)
}

fn check_loader_memory(
    vm: &ProfileMachine,
    words: &[(u32, u32)],
) -> Result<(), String> {
    for &(address, word) in words {
        check_eq!(vm.memory_word(address), Ok(word), "M[{address}]");
    }
    Ok(())
}

// Independent scalar rotation rather than calling the production helper.
const fn scalar_rotate(word: u32) -> u32 {
    word.div_euclid(3).saturating_add(
        word.rem_euclid(3)
            .saturating_mul(WORD_MODULUS.div_euclid(3)),
    )
}

fn check_reset_rotations(
    trace: &[ProfileStepTrace],
    rounds: usize,
    seed: u32,
) -> Result<u32, String> {
    let mut value = seed;
    for round in 0..rounds {
        let position = round_start(round, 3, 4)?;
        value = check_rotation(trace, position, value)?;
        if offset_position(round, 1)? != rounds {
            for (offset, address, initial) in
                [(1usize, 96u32, 72u32), (2, 73, 61), (3, 62, 94)]
            {
                check_jump(
                    trace,
                    offset_position(position, offset)?,
                    (address, Some(initial)),
                )?;
            }
        }
    }
    Ok(value)
}

#[test]
fn physical_reset_chain_rotates_one_loader_cell_repeatedly()
-> Result<(), String> {
    let profile = current_profile();
    for rotations in 1u8..=15 {
        let source =
            layout::build_repeated_loader_rotation_source(profile, rotations)
                .map_err(|error| format!("{error:?}"))?;
        check_eq!(source.len(), 91);
        check_eq!(source.get(89..), Some(b",H".as_slice()));
        let mut machine = ProfileMachine::from_source(profile, &source, vec![])
            .map_err(|error| error.to_string())?;
        check_eq!(machine.memory_word(95), Ok(SEED_WORD));
        check_eq!(machine.memory_word(96), Ok(72));
        let output_position = if rotations == 10 {
            41usize
        } else {
            round_start(usize::from(rotations), 0, 4)?
        };
        let trace =
            run_halted(&mut machine, 64, offset_position(output_position, 2)?)?;
        check_eq!(trace.len(), offset_position(output_position, 2)?);
        let value =
            check_reset_rotations(&trace, usize::from(rotations), SEED_WORD)?;
        check_eq!(machine.memory_word(95), Ok(value));
        check_eq!(machine.memory_word(97), Ok(7_174_493));
        check_eq!(at(&trace, output_position)?.decoded, Some(b'<'));
        check_eq!(
            at(&trace, output_position)?.output,
            Some(output_byte(value)?)
        );
        check_eq!(machine.output(), &[output_byte(value)?]);
        check_eq!(machine.input_consumed(), 0);
    }
    Ok(())
}

#[test]
fn incorrect_rotation_geometry_refuses_before_guest_publication()
-> Result<(), String> {
    check_eq!(
        layout::build_repeated_loader_rotation_source(current_profile(), 0),
        Err(layout::RepeatedLoaderRotationError::InvalidRotationCount {
            rotations: 0
        }),
    );
    check_eq!(
        layout::build_repeated_loader_rotation_source(current_profile(), 16),
        Err(layout::RepeatedLoaderRotationError::InvalidRotationCount {
            rotations: 16
        }),
    );
    check_eq!(
        layout::build_repeated_loader_rotation_source(historical_profile(), 9),
        Err(layout::RepeatedLoaderRotationError::UnsupportedProfile),
    );
    Ok(())
}

// Changing the loader tail is not an admissible way to reuse this reset
// chain for the separately proved C23 pair. The VM exposes the real defect.
#[test]
fn c23_seed_does_not_inherit_repeated_rotation_reset() -> Result<(), String> {
    let mut source =
        layout::build_repeated_loader_rotation_source(current_profile(), 2)
            .map_err(|error| format!("{error:?}"))?;
    source
        .get_mut(89..91)
        .ok_or("missing tail")?
        .copy_from_slice(b"Iy");
    let mut machine =
        ProfileMachine::from_source(current_profile(), &source, vec![])
            .map_err(|error| error.to_string())?;
    let mut trace = Vec::new();
    let _: RunOutcome = machine
        .run_traced(9, &mut |step| trace.push(*step))
        .map_err(|error| error.to_string())?;
    check_eq!(at(&trace, 3)?.before.registers.data_pointer, 95);
    check_eq!(at(&trace, 3)?.decoded, Some(b'*'));
    check_eq!(at(&trace, 4)?.before.registers.data_pointer, 96);
    check_eq!(at(&trace, 5)?.before.registers.data_pointer, 122);
    check_eq!(at(&trace, 6)?.before.registers.data_pointer, 158);
    check_eq!(at(&trace, 7)?.before.registers.data_pointer, 158);
    check!(at(&trace, 7)?.before.registers.data_pointer != 95);
    Ok(())
}

// Exhaust the finite source-tail family rather than assuming that the one
// convenient `,H` tail is the only repeatable operand seed. The eight
// admitted tails yield distinct pre-rotation words but the same real M[96]
// pointer reset; this does not make them signed-C23 conversion operands.
#[test]
fn seeded_rotation_admits_exact_loader_tail_family() -> Result<(), String> {
    let expected: [LoaderTail; 8] = [
        ([44, 72], 7_174_457),
        ([45, 72], 7_174_462),
        ([67, 72], 7_174_480),
        ([73, 72], 7_174_489),
        ([86, 72], 7_174_418),
        ([103, 72], 7_174_435),
        ([104, 72], 7_174_436),
        ([122, 72], 7_174_454),
    ];
    let mut admitted = vec![];
    for first in 33u8..=126 {
        for second in 33u8..=126 {
            let tail = [first, second];
            match layout::build_seeded_repeated_loader_rotation_source(
                current_profile(),
                9,
                tail,
            ) {
                Ok(source) => {
                    check_eq!(source.get(89..91).ok_or("missing tail")?, &tail);
                    admitted.push(tail);
                },
                Err(
                    layout::RepeatedLoaderRotationError::InvalidResetSeed {
                        tail: rejected,
                    },
                ) => check_eq!(rejected, tail),
                Err(error) => {
                    return Err(format!("unexpected seed error: {error:?}"));
                },
            }
        }
    }
    check_eq!(
        admitted,
        expected.map(|(tail, _)| tail).to_vec(),
        "only source-valid tails with M[96]=72 may reset D to M[95]",
    );
    Ok(())
}

#[test]
fn seeded_rotation_synthesizes_distinct_loader_words() -> Result<(), String> {
    let expected: [LoaderTail; 8] = [
        ([44, 72], 7_174_457),
        ([45, 72], 7_174_462),
        ([67, 72], 7_174_480),
        ([73, 72], 7_174_489),
        ([86, 72], 7_174_418),
        ([103, 72], 7_174_435),
        ([104, 72], 7_174_436),
        ([122, 72], 7_174_454),
    ];
    for (tail, first_word) in expected {
        let rounds = 9u8;
        let source = layout::build_seeded_repeated_loader_rotation_source(
            current_profile(),
            rounds,
            tail,
        )
        .map_err(|error| format!("{error:?}"))?;
        let mut vm =
            ProfileMachine::from_source(current_profile(), &source, vec![])
                .map_err(|error| error.to_string())?;
        check_eq!(vm.memory_word(95), Ok(first_word));
        check_eq!(vm.memory_word(96), Ok(72));
        let output_at = round_start(usize::from(rounds), 0, 4)?;
        let steps = run_halted(&mut vm, 64, offset_position(output_at, 2)?)?;
        let word =
            check_reset_rotations(&steps, usize::from(rounds), first_word)?;
        check_eq!(vm.memory_word(95), Ok(word));
        check_eq!(vm.memory_word(96), Ok(72));
        check_eq!(vm.output(), &[output_byte(word)?]);
        check_eq!(vm.input_consumed(), 0);
    }
    Ok(())
}

#[test]
fn invalid_seed_refuses_even_when_rotation_count_is_valid() -> CheckResult {
    check_eq!(
        layout::build_seeded_repeated_loader_rotation_source(
            current_profile(),
            9,
            *b"Iy",
        ),
        Err(layout::RepeatedLoaderRotationError::InvalidResetSeed {
            tail: *b"Iy",
        }),
    );
    check_eq!(
        layout::build_seeded_repeated_loader_rotation_source(
            current_profile(),
            9,
            [0, 72],
        ),
        Err(layout::RepeatedLoaderRotationError::InvalidResetSeed {
            tail: [0, 72],
        }),
    );
    Ok(())
}

// Physical composition proof: nine real rotations, one signed input, and
// two consecutive input-dependent p writes. These are deliberately the
// wrong operands for the C23 byte conversion used by the mutable checksum.
fn scalar_crazy(mut data: u32, mut accumulator: u32) -> u32 {
    let mut result = 0u32;
    let mut place = 1u32;
    for _ in 0..15u32 {
        let trit: u32 = match (data.rem_euclid(3), accumulator.rem_euclid(3)) {
            (0 | 1, 0) | (2, 2) => 1,
            (1, 2) | (2, 0 | 1) => 2,
            _ => 0,
        };
        result = result.saturating_add(trit.saturating_mul(place));
        data = data.div_euclid(3);
        accumulator = accumulator.div_euclid(3);
        place = place.saturating_mul(3);
    }
    result
}

fn check_seeded_input_rotations(
    steps: &[ProfileStepTrace],
    seed: u32,
) -> Result<(), String> {
    let mut word = seed;
    for round in 0..9usize {
        word = check_rotation(steps, round_start(round, 3, 4)?, word)?;
    }
    for (position, data_pointer) in [
        (36usize, 96u32),
        (37, 73),
        (38, 62),
        (40, 96),
        (41, 73),
        (42, 62),
    ] {
        check_jump(steps, position, (data_pointer, None))?;
    }
    Ok(())
}

fn check_seeded_input_effects(
    vm: &ProfileMachine,
    steps: &[ProfileStepTrace],
    (first_byte, output): (Option<u8>, u8),
    (rotated, first_crazy, second_crazy): (u32, u32, u32),
) -> Result<(), String> {
    let profile = current_profile();
    check_eq!(at(steps, 39)?.decoded, Some(profile.input_instruction()));
    check_eq!(at(steps, 39)?.before.registers.data_pointer, 95);
    check_eq!(
        at(steps, 39)?.input,
        Some(first_byte.map_or(TraceInput::EndOfInput, TraceInput::Byte))
    );
    for (position, address, before, after) in
        [(43, 95, rotated, first_crazy), (44, 96, 72, second_crazy)]
    {
        let write = &at(steps, position)?;
        check_eq!(write.decoded, Some(b'p'));
        check_eq!(write.before.registers.data_pointer, address);
        check_eq!(write.memory_reads.data.map(|read| read.value), Some(before));
        check_eq!(write.after.registers.accumulator, after);
        check_eq!(vm.memory_word(address), Ok(after));
    }
    check_eq!(at(steps, 45)?.decoded, Some(profile.output_instruction()));
    check_eq!(at(steps, 45)?.output, Some(output));
    check_eq!(at(steps, 46)?.decoded, Some(b'v'));
    check_eq!(vm.output(), &[output]);
    check_eq!(vm.input_consumed(), usize::from(first_byte.is_some()));
    Ok(())
}

fn prove_seeded_nine_rotations(
    tail: [u8; 2],
    seed: u32,
    inputs: impl Iterator<Item = Vec<u8>>,
) -> Result<(), String> {
    let profile = current_profile();
    let source = layout::build_seeded_rotated_input_crazy_source(profile, tail)
        .map_err(|error| format!("{error:?}"))?;
    check_eq!(source.len(), 91);
    check_eq!(source.get(89..), Some(tail.as_slice()));
    let loader = ProfileMachine::from_source(profile, &source, vec![])
        .map_err(|error| error.to_string())?;
    check_eq!(loader.memory_word(95), Ok(seed));
    check_eq!(loader.memory_word(96), Ok(72));
    let rotated = (0..9u32).fold(seed, |word, _| scalar_rotate(word));
    for input in inputs {
        let first_byte = input.first().copied();
        let guest_word =
            first_byte.map_or_else(|| profile.eof_word(), u32::from);
        let first_crazy = scalar_crazy(rotated, guest_word);
        let second_crazy = scalar_crazy(72, first_crazy);
        let output = output_byte(second_crazy)?;
        if first_byte.is_none() {
            check!(output != 0xff, "reset seeds do not convert C23 EOF");
        }
        let mut vm = ProfileMachine::from_state(
            profile,
            loader.memory().to_vec(),
            input,
            ProfileRegisters::default(),
        )
        .map_err(|error| error.to_string())?;
        let steps = run_halted(&mut vm, 47, 47)?;
        check_seeded_input_rotations(&steps, seed)?;
        check_seeded_input_effects(
            &vm,
            &steps,
            (first_byte, output),
            (rotated, first_crazy, second_crazy),
        )?;
    }
    Ok(())
}

#[test]
fn seeded_nine_rotation_input_byte_00_3f() -> Result<(), String> {
    // Also exercise true EOF and prove the unread suffix survives the halt.
    let inputs = once(Vec::new())
        .chain((0..=63u8).map(|byte| vec![byte]))
        .chain(once(vec![127, 128, 255]));
    prove_seeded_nine_rotations(*b",H", 7_174_457, inputs)
}

#[test]
fn seeded_nine_rotation_input_byte_40_7f() -> Result<(), String> {
    prove_seeded_nine_rotations(
        *b",H",
        7_174_457,
        (64..=127u8).map(|byte| vec![byte]),
    )
}

#[test]
fn seeded_nine_rotation_input_byte_80_bf() -> Result<(), String> {
    prove_seeded_nine_rotations(
        *b",H",
        7_174_457,
        (128..=191u8).map(|byte| vec![byte]),
    )
}

#[test]
fn seeded_nine_rotation_input_byte_c0_ff() -> Result<(), String> {
    prove_seeded_nine_rotations(
        *b",H",
        7_174_457,
        (192..=255u8).map(|byte| vec![byte]),
    )
}

#[test]
fn seeded_nine_rotation_other_loader_tails() -> Result<(), String> {
    for (tail, seed) in [
        (*b"-H", 7_174_462),
        (*b"CH", 7_174_480),
        (*b"IH", 7_174_489),
        (*b"VH", 7_174_418),
        (*b"gH", 7_174_435),
        (*b"hH", 7_174_436),
        (*b"zH", 7_174_454),
    ] {
        let inputs = once(Vec::new())
            .chain([0u8, 1, 127, 128, 255].map(|byte| vec![byte]))
            .chain(once(vec![127, 128, 255]));
        prove_seeded_nine_rotations(tail, seed, inputs)?;
    }
    Ok(())
}

#[test]
fn signed_crazy_probe_refuses_invalid_seed_or_profile() -> Result<(), String> {
    check_eq!(
        layout::build_seeded_rotated_input_crazy_source(
            current_profile(),
            *b"Iy",
        ),
        Err(layout::RepeatedLoaderRotationError::InvalidResetSeed {
            tail: *b"Iy",
        }),
    );
    check_eq!(
        layout::build_seeded_rotated_input_crazy_source(
            historical_profile(),
            *b",H",
        ),
        Err(layout::RepeatedLoaderRotationError::UnsupportedProfile),
    );
    Ok(())
}

fn check_pointer_repairs(trace: &[ProfileStepTrace]) -> Result<(), String> {
    check_eq!(at(trace, 2)?.decoded, Some(b'p'));
    check_eq!(at(trace, 2)?.before.registers.data_pointer, 94);
    check_eq!(
        at(trace, 2)?.memory_delta.data.map(|delta| delta.after),
        Some(7_174_489)
    );
    check_eq!(at(trace, 6)?.decoded, Some(b'p'));
    check_eq!(at(trace, 6)?.before.registers.data_pointer, 158);
    check_eq!(
        at(trace, 6)?.memory_delta.data.map(|delta| delta.after),
        Some(36)
    );
    for (index, address) in [
        (0usize, 0u32),
        (1, 41),
        (4, 96),
        (5, 122),
        (8, 160),
        (9, 158),
        (10, 37),
        (11, 81),
    ] {
        check_eq!(at(trace, index)?.decoded, Some(b'j'));
        check_eq!(at(trace, index)?.before.registers.data_pointer, address);
    }
    Ok(())
}

fn check_five_rotations(trace: &[ProfileStepTrace]) -> Result<u32, String> {
    let mut operand = 7_174_404;
    for round in 0..5usize {
        let position = round_start(round, 12, 6)?;
        operand = check_rotation(trace, position, operand)?;
        if round != 4 {
            for (offset, pointer) in
                [(1usize, 96u32), (2, 122), (3, 158), (4, 37), (5, 81)]
            {
                check_jump(
                    trace,
                    offset_position(position, offset)?,
                    (pointer, None),
                )?;
            }
        }
    }
    Ok(operand)
}

// Real source-locked pointer-repair attempt on the correct C23 loader seed.
// At C37 the required pointer byte decodes as `/`, ending preparation after
// five rotations rather than silently substituting host-side nine rotations.
#[test]
fn c23_seed_loader_pointer_repair_rotates_and_reads_signed_input()
-> Result<(), String> {
    let profile = current_profile();
    let source = layout::build_c23_seed_rotated_input_echo_source(profile)
        .map_err(|error| format!("{error:?}"))?;
    check_eq!(source.len(), 91);
    check_eq!(source.get(89..91).ok_or("missing tail")?, b"Iy");
    let loader = ProfileMachine::from_source(profile, &source, vec![])
        .map_err(|error| error.to_string())?;
    check_loader_memory(&loader, &[
        (94, 157),
        (95, 7_174_404),
        (96, 121),
        (158, 157),
    ])?;
    for input in [
        vec![],
        vec![0],
        vec![1],
        vec![127],
        vec![128],
        vec![255],
        vec![1, 0, 128, 254],
        vec![5, 0, 129],
    ] {
        let first = input.first().copied();
        let word = first.map_or_else(|| profile.eof_word(), u32::from);
        let mut vm = ProfileMachine::from_state(
            profile,
            loader.memory().to_vec(),
            input,
            ProfileRegisters::default(),
        )
        .map_err(|error| error.to_string())?;
        let trace = run_halted(&mut vm, 40, 40)?;
        check_pointer_repairs(&trace)?;
        let operand = check_five_rotations(&trace)?;
        check_eq!(operand, 4_281_052);
        check!(operand != 7_138_732, "nine rotations are still missing");
        check_eq!(vm.memory_word(95), Ok(operand));
        check_eq!(vm.memory_word(96), Ok(121));
        check_eq!(vm.memory_word(158), Ok(36));
        check_eq!(at(&trace, 37)?.decoded, Some(profile.input_instruction()));
        check_eq!(at(&trace, 37)?.before.registers.data_pointer, 96);
        check_eq!(
            at(&trace, 37)?.input,
            Some(first.map_or(TraceInput::EndOfInput, TraceInput::Byte)),
        );
        check_eq!(at(&trace, 38)?.decoded, Some(profile.output_instruction()));
        check_eq!(at(&trace, 38)?.output, Some(output_byte(word)?));
        check_eq!(at(&trace, 39)?.decoded, Some(b'v'));
        check_eq!(vm.output(), &[output_byte(word)?]);
        check_eq!(vm.input_consumed(), usize::from(first.is_some()));
    }
    Ok(())
}

#[test]
fn c23_seed_pointer_repair_refuses_historical_profile() -> Result<(), String> {
    check_eq!(
        layout::build_c23_seed_rotated_input_echo_source(historical_profile()),
        Err(layout::RepeatedLoaderRotationError::UnsupportedProfile),
    );
    Ok(())
}

fn check_encrypted_rotations(
    steps: &[ProfileStepTrace],
) -> Result<u32, String> {
    for (index, address, after) in [(2usize, 94u32, 7_174_489u32), (6, 158, 36)]
    {
        let step = at(steps, index)?;
        check_eq!(step.decoded, Some(b'p'));
        check_eq!(step.before.registers.data_pointer, address);
        check_eq!(step.memory_delta.data.map(|delta| delta.after), Some(after));
    }
    let mut operand = 7_174_404;
    for position in [12usize, 18, 24, 30, 36, 44, 51, 58, 65] {
        operand = check_rotation(steps, position, operand)?;
    }
    Ok(operand)
}

fn check_encrypted_jumps(steps: &[ProfileStepTrace]) -> Result<(), String> {
    for (position, address, value) in [
        (39usize, 98u32, 157u32),
        (40, 158, 36),
        (41, 37, 66),
        (42, 67, 67),
        (43, 68, 94),
        (45, 96, 121),
        (46, 122, 157),
        (47, 158, 36),
        (48, 37, 66),
        (49, 67, 67),
        (50, 68, 94),
    ] {
        check_eq!(at(steps, position)?.decoded, Some(b'j'));
        check_eq!(at(steps, position)?.before.registers.data_pointer, address);
        check_eq!(
            at(steps, position)?
                .memory_reads
                .data
                .map(|read| read.value),
            Some(value)
        );
    }
    Ok(())
}

// Correct Iy loader operand: nine real rotations with a *different* pointer
// chain after the source's forced C37 input self-encrypts from 80 into 66.
// The final byte is a rotated loader operand probe, not converted input.
#[test]
fn c23_seed_nine_rotations_follow_encrypted_pointer_path() -> Result<(), String>
{
    let profile = current_profile();
    let source = layout::build_c23_seed_nine_rotated_operand_source(profile)
        .map_err(|error| format!("{error:?}"))?;
    check_eq!(source.len(), 91);
    check_eq!(source.get(89..).ok_or("missing tail")?, b"Iy");
    check_eq!(at(&source, 37)?, 80);
    check_eq!(at(&source, 67)?, 67);
    check_eq!(at(&source, 68)?, 94);
    let loader = ProfileMachine::from_source(profile, &source, vec![])
        .map_err(|error| error.to_string())?;
    for (address, value) in
        [(94, 157), (95, 7_174_404), (96, 121), (98, 157), (158, 157)]
    {
        check_eq!(loader.memory_word(address), Ok(value));
    }
    for input in [
        vec![],
        vec![0],
        vec![1],
        vec![127],
        vec![128],
        vec![255],
        vec![5, 0, 128, 254],
        vec![1, 255, 0],
    ] {
        let first = input.first().copied();
        let mut vm = ProfileMachine::from_state(
            profile,
            loader.memory().to_vec(),
            input,
            ProfileRegisters::default(),
        )
        .map_err(|error| error.to_string())?;
        let steps = run_halted(&mut vm, 70, 70)?;
        let operand = check_encrypted_rotations(&steps)?;
        check_eq!(operand, 7_138_732);
        check_eq!(vm.memory_word(95), Ok(operand));
        check_eq!(vm.memory_word(96), Ok(121));
        check_eq!(vm.memory_word(37), Ok(66));
        check_encrypted_jumps(&steps)?;
        check_eq!(at(&steps, 37)?.decoded, Some(profile.input_instruction()));
        check_eq!(
            at(&steps, 37)?.input,
            Some(first.map_or(TraceInput::EndOfInput, TraceInput::Byte))
        );
        check_eq!(at(&steps, 38)?.decoded, Some(b'o'));
        check_eq!(at(&steps, 66)?.decoded, Some(profile.output_instruction()));
        check_eq!(at(&steps, 66)?.output, Some(output_byte(operand)?));
        check_eq!(at(&steps, 67)?.decoded, Some(b'j'));
        check_eq!(at(&steps, 68)?.decoded, Some(b'o'));
        check_eq!(at(&steps, 69)?.decoded, Some(b'v'));
        check_eq!(vm.output(), &[output_byte(operand)?]);
        check_eq!(vm.input_consumed(), usize::from(first.is_some()));
    }
    Ok(())
}

#[test]
fn c23_seed_nine_rotation_probe_refuses_historical_profile()
-> Result<(), String> {
    let actual = layout::build_c23_seed_nine_rotated_operand_source(
        historical_profile(),
    );
    check_eq!(
        actual,
        Err(layout::RepeatedLoaderRotationError::UnsupportedProfile),
    );
    Ok(())
}
