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
//   - A source-loaded zero C32 pair and genuinely input-derived low-cell write.
// - Must-Not:
//   - Claim this lossy write is signed C23 getchar or a linked checksum.
// - Allows:
//   - Inputs: the fixed 62-cell N15 loader and finite byte/EOF streams.
//   - Outputs: exact guest writes with an independent 257-class scalar oracle.
//   - Side effects: isolated bounded normative VM runs only.
// - Split-When:
//   - A real C23 typed SSA store replaces this partial physical continuation.
// - Merge-When:
//   - The original checksum runs its first executable signed source store.

//! First source-loaded P2 zero initializer, read, and revisited data store.

#[path = "../src/compiler/malbolge-layout/composition/lib.rs"]
pub mod layout;

use std::collections::BTreeSet;
use std::fmt::{Arguments, Debug};
use std::str::from_utf8;

use malbolge::{
    ProfileMachine, ProfileMachineError, ProfileRegisters, ProfileStepTrace,
    RunOutcome, Termination, TraceInput, current_profile,
    decode_profile_instruction, historical_profile,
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

// Canonical 62-byte physical zero initializer, not a hand-seeded memory image.
// C14 and C17 make adjacent zero writes before the suffix is patched.
const INITIAL_SOURCE: &str = concat!(
    "44434241403f3e3d3c7d34337a31302f762d3f31302f2e2d2c2b2a292827",
    "2625242322217e7d7c7b7a797877767574737271706f6e6d6c6b6a6968672725",
);
const LOW: u32 = 7_174_417;
const HIGH: u32 = LOW + 1;
const ENCODED: u32 = 7_174_439;
const REENTRY: u32 = ENCODED + 1;
const MODULUS: u32 = 14_348_907;

type CheckResult = Result<(), String>;
type FoldWords = (u32, u32);

fn check_equal<L, R>(
    actual: &L,
    expected: &R,
    context: Arguments<'_>,
) -> CheckResult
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

fn write<T>(cells: &mut [T], position: usize, value: T) -> CheckResult {
    *cells.get_mut(position).ok_or_else(|| {
        format!("missing destination at position {position}")
    })? = value;
    Ok(())
}

fn run_halted(
    vm: &mut ProfileMachine,
    steps: usize,
) -> Result<Vec<ProfileStepTrace>, String> {
    let mut trace = Vec::new();
    let outcome = vm
        .run_traced(steps, &mut |step| trace.push(*step))
        .map_err(|error| error.to_string())?;
    check_eq!(outcome, RunOutcome::Terminated {
        reason: Termination::HaltInstruction,
        steps,
    });
    Ok(trace)
}

fn check_opcodes(
    trace: &[ProfileStepTrace],
    opcodes: &[(usize, u8)],
) -> CheckResult {
    for &(position, opcode) in opcodes {
        check_eq!(at(trace, position)?.decoded, Some(opcode), "C={position}");
    }
    Ok(())
}

fn check_jump(
    trace: &[ProfileStepTrace],
    position: usize,
    (address, word, target): (u32, u32, u32),
) -> CheckResult {
    let step = at(trace, position)?;
    check_eq!(step.decoded, Some(b'j'));
    check_eq!(
        step.memory_reads
            .data
            .map(|read| (read.address, read.value)),
        Some((address, word))
    );
    check_eq!(step.after.registers.data_pointer, target);
    Ok(())
}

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

fn graphical(position: usize, operation: u8) -> Result<u8, String> {
    let address = u32::try_from(position).map_err(|error| error.to_string())?;
    (33..=126u8)
        .find(|byte| {
            decode_profile_instruction(u32::from(*byte), address)
                == Some(operation)
        })
        .ok_or_else(|| format!("no graphical opcode {operation} at {position}"))
}

fn set_opcode(source: &mut [u8], position: usize, opcode: u8) -> CheckResult {
    write(source, position, graphical(position, opcode)?)
}

fn patched_source() -> Result<Vec<u8>, String> {
    let (pairs, remainder) = INITIAL_SOURCE.as_bytes().as_chunks::<2>();
    check!(remainder.is_empty());
    let mut source = pairs
        .iter()
        .map(|pair| {
            let hex = from_utf8(pair).map_err(|error| error.to_string())?;
            u8::from_str_radix(hex, 16).map_err(|error| error.to_string())
        })
        .collect::<Result<Vec<_>, String>>()?;
    check_eq!(source.len(), 62);
    for (index, operation) in [
        (18usize, b'o'),
        (37, b'/'),
        (38, b'o'),
        (39, b'p'),
        (40, b'j'),
        (41, b'p'),
        (42, b'v'),
    ] {
        set_opcode(&mut source, index, operation)?;
    }
    Ok(source)
}

fn check_fold_trace(
    trace: &[ProfileStepTrace],
    input: &[u8],
    raw: u32,
) -> Result<FoldWords, String> {
    check_eq!(trace.len(), 43);
    check_eq!(at(trace, 14)?.decoded, Some(b'p'));
    check_eq!(at(trace, 17)?.decoded, Some(b'p'));
    check_eq!(at(trace, 37)?.decoded, Some(b'/'));
    check_eq!(
        at(trace, 37)?.input,
        Some(
            input
                .first()
                .map_or(TraceInput::EndOfInput, |byte| TraceInput::Byte(*byte))
        )
    );
    check_eq!(at(trace, 38)?.decoded, Some(b'o'));
    check_eq!(at(trace, 39)?.decoded, Some(b'p'));
    check_eq!(at(trace, 39)?.before.registers.data_pointer, ENCODED);
    check_eq!(at(trace, 39)?.before.registers.accumulator, raw);
    check_eq!(
        at(trace, 39)?.memory_reads.data.map(|read| read.value),
        Some(37)
    );
    let intermediate = scalar_crazy(37, raw);
    check_eq!(at(trace, 39)?.after.registers.accumulator, intermediate);
    check_eq!(at(trace, 40)?.decoded, Some(b'j'));
    check_eq!(
        at(trace, 40)?
            .memory_reads
            .data
            .map(|read| (read.address, read.value)),
        Some((REENTRY, LOW - 1))
    );
    check_eq!(at(trace, 40)?.after.registers.data_pointer, LOW);
    check_eq!(at(trace, 41)?.decoded, Some(b'p'));
    check_eq!(
        at(trace, 41)?
            .memory_reads
            .data
            .map(|read| (read.address, read.value)),
        Some((LOW, 0))
    );
    let expected_low = scalar_crazy(0, intermediate);
    check_eq!(at(trace, 41)?.after.registers.accumulator, expected_low);
    Ok((intermediate, expected_low))
}

fn check_lossy_fold_classes() -> CheckResult {
    let all_results = (0..=255u32)
        .chain([MODULUS - 1])
        .map(|raw| scalar_crazy(0, scalar_crazy(37, raw)))
        .collect::<Vec<_>>();
    check_eq!(
        all_results.iter().copied().collect::<BTreeSet<_>>().len(),
        40
    );
    check_eq!(
        (
            at(&all_results, 0)?,
            at(&all_results, 255)?,
            at(&all_results, 256)?
        ),
        (0, 255, 7_174_416)
    );
    check!(
        !all_results
            .get(..256)
            .ok_or("missing byte results")?
            .contains(&at(&all_results, 256)?)
    );
    Ok(())
}

#[test]
fn first_real_c37_read_revisits_zero_low_and_writes_guest_data() -> CheckResult
{
    let profile = current_profile();
    let source = patched_source()?;
    check_eq!(layout::admit_c23_probe_graphical_source(&source), Ok(()));
    let prepared = ProfileMachine::from_source(profile, &source, Vec::new())
        .map_err(|error| error.to_string())?;
    check_eq!(prepared.memory_word(LOW), Ok(37));
    check_eq!(prepared.memory_word(HIGH), Ok(7_174_416));
    check_eq!(prepared.memory_word(ENCODED), Ok(37));
    check_eq!(prepared.memory_word(REENTRY), Ok(7_174_416));
    check_lossy_fold_classes()?;
    // The 40 image classes prove this is NOT a C23 signed/unsigned input
    // representation, even though EOF stays distinguishable from every byte.
    for input in [
        vec![],
        vec![0],
        vec![1],
        vec![2],
        vec![127],
        vec![255],
        vec![255, 4],
    ] {
        let raw = input
            .first()
            .map_or_else(|| profile.eof_word(), |byte| u32::from(*byte));
        let mut vm = ProfileMachine::from_state(
            profile,
            prepared.memory().to_vec(),
            input.clone(),
            ProfileRegisters::default(),
        )
        .map_err(|error| error.to_string())?;
        let trace = run_halted(&mut vm, 43)?;
        let (intermediate, expected_low) =
            check_fold_trace(&trace, &input, raw)?;
        check_eq!(vm.memory_word(LOW), Ok(expected_low));
        check_eq!(vm.memory_word(HIGH), Ok(0));
        check_eq!(vm.memory_word(ENCODED), Ok(intermediate));
        check_eq!(at(&trace, 42)?.decoded, Some(b'v'));
        check_eq!(vm.input_consumed(), usize::from(!input.is_empty()));
        check!(vm.output().is_empty());
    }
    Ok(())
}

#[test]
fn source_loaded_fold_builder_matches_independent_physical_oracle()
-> CheckResult {
    let plan = layout::build_adjacent_c32_zero_c37_input_low_fold_source(
        current_profile(),
    )
    .map_err(|error| {
        format!("bounded N15 loader admits the input low-cell fold: {error:?}")
    })?;
    check_eq!(plan.zero_pair.source, patched_source()?);
    check_eq!(plan.zero_pair.zero_high_code_address, 14);
    check_eq!(plan.zero_pair.zero_low_code_address, 17);
    check_eq!(plan.zero_pair.input_code_address, Some(37));
    check_eq!(plan.zero_pair.zero_low_address, LOW);
    check_eq!(plan.zero_pair.zero_high_address, HIGH);
    check_eq!(plan.encoded_store_code_address, 39);
    check_eq!(plan.encoded_data_address, ENCODED);
    check_eq!(plan.reentry_code_address, 40);
    check_eq!(plan.low_fold_code_address, 41);
    check_eq!(plan.halt_code_address, 42);
    check_eq!(
        layout::build_adjacent_c32_zero_c37_input_low_fold_source(
            historical_profile(),
        ),
        Err(layout::ZeroCellSourceError::UnsupportedProfile),
    );
    Ok(())
}

// The original source-loaded zero initializer writes the trit-wise ones
// word at M126 and a zero return pointer at M127. A real data-path search
// found a route to reuse those existing values rather than accepting the
// lossy M7,174,439 scratch fold above.
fn full_raw_input_pair_source() -> Result<Vec<u8>, String> {
    let mut source = patched_source()?;
    for (site, operation) in [
        (18usize, b'j'),
        (19, b'j'),
        (20, b'j'),
        (21, b'p'),
        (22, b'j'),
        (36, b'j'),
        (37, b'/'),
        (38, b'o'),
        (39, b'p'),
        (40, b'j'),
        (41, b'j'),
        (42, b'j'),
        (43, b'p'),
        (44, b'v'),
    ] {
        set_opcode(&mut source, site, operation)?;
    }
    Ok(source)
}

fn check_raw_pair_trace(
    trace: &[ProfileStepTrace],
    input: &[u8],
    (raw, ones): (u32, u32),
) -> Result<u32, String> {
    check_eq!(trace.len(), 45);
    for (position, address) in [(14usize, HIGH), (17, LOW)] {
        check_eq!(
            at(trace, position)?
                .memory_delta
                .data
                .map(|write| (write.address, write.after)),
            Some((address, 0)),
        );
    }
    check_eq!(at(trace, 21)?.decoded, Some(b'p'));
    check_eq!(at(trace, 21)?.before.registers.data_pointer, LOW);
    check_eq!(
        at(trace, 21)?.memory_reads.data.map(|read| read.value),
        Some(0)
    );
    check_eq!(at(trace, 21)?.after.registers.accumulator, ones);
    check_jump(trace, 36, (14, 123, 124))?;
    check_eq!(at(trace, 37)?.decoded, Some(b'/'));
    check_eq!(
        at(trace, 37)?.input,
        Some(
            input
                .first()
                .map_or(TraceInput::EndOfInput, |byte| TraceInput::Byte(*byte))
        )
    );
    check_eq!(at(trace, 38)?.decoded, Some(b'o'));
    check_eq!(at(trace, 39)?.decoded, Some(b'p'));
    check_eq!(
        at(trace, 39)?
            .memory_reads
            .data
            .map(|read| (read.address, read.value)),
        Some((126, ones))
    );
    let encoded = scalar_crazy(ones, raw);
    check_eq!(at(trace, 39)?.after.registers.accumulator, encoded);
    for (step, operand_address, operand_value, target) in
        [(40, 127, 0, 1), (41, 1, 85, 86), (42, 86, LOW - 1, LOW)]
    {
        check_jump(trace, step, (operand_address, operand_value, target))?;
    }
    check_eq!(at(trace, 43)?.decoded, Some(b'p'));
    check_eq!(
        at(trace, 43)?
            .memory_reads
            .data
            .map(|read| (read.address, read.value)),
        Some((LOW, ones))
    );
    check_eq!(at(trace, 43)?.after.registers.accumulator, raw);
    check_eq!(at(trace, 44)?.decoded, Some(b'v'));
    Ok(encoded)
}

#[test]
fn guest_recovers_every_raw_input_after_original_zero_pair() -> CheckResult {
    let profile = current_profile();
    let source = full_raw_input_pair_source()?;
    check_eq!(layout::admit_c23_probe_graphical_source(&source), Ok(()));
    let ones = 7_174_453u32;
    for raw in (0..=255u32).chain([profile.eof_word()]) {
        check_eq!(scalar_crazy(ones, scalar_crazy(ones, raw)), raw);
    }
    let prepared = ProfileMachine::from_source(profile, &source, Vec::new())
        .map_err(|error| error.to_string())?;
    check_eq!(prepared.memory_word(LOW), Ok(37));
    check_eq!(prepared.memory_word(HIGH), Ok(7_174_416));
    check_eq!(prepared.memory_word(126), Ok(7_174_416));
    for input in [
        vec![],
        vec![0],
        vec![1],
        vec![2],
        vec![127],
        vec![128],
        vec![255],
        vec![255, 4],
    ] {
        let raw = input
            .first()
            .map_or_else(|| profile.eof_word(), |byte| u32::from(*byte));
        let mut vm = ProfileMachine::from_state(
            profile,
            prepared.memory().to_vec(),
            input.clone(),
            ProfileRegisters::default(),
        )
        .map_err(|error| error.to_string())?;
        let trace = run_halted(&mut vm, 45)?;
        let encoded = check_raw_pair_trace(&trace, &input, (raw, ones))?;
        check_eq!(vm.memory_word(LOW), Ok(raw));
        check_eq!(vm.memory_word(HIGH), Ok(0));
        check_eq!(vm.memory_word(126), Ok(encoded));
        check_eq!(vm.input_consumed(), usize::from(!input.is_empty()));
        check!(vm.output().is_empty());
    }
    Ok(())
}

#[test]
fn raw_input_pair_builder_matches_independently_encoded_guest() -> CheckResult {
    let plan = layout::build_adjacent_c32_zero_c37_raw_input_pair_source(
        current_profile(),
    )
    .map_err(|error| format!("reversible raw input: {error:?}"))?;
    check_eq!(plan.zero_pair.source, full_raw_input_pair_source()?);
    check_eq!(plan.zero_pair.source.len(), 62);
    check_eq!(plan.zero_pair.input_code_address, Some(37));
    check_eq!(plan.zero_pair.zero_high_code_address, 14);
    check_eq!(plan.zero_pair.zero_low_code_address, 17);
    check_eq!(plan.zero_pair.zero_low_address, LOW);
    check_eq!(plan.zero_pair.zero_high_address, HIGH);
    check_eq!(plan.low_prime_code_address, 21);
    check_eq!(plan.encoded_store_code_address, 39);
    check_eq!(plan.encoded_data_address, 126);
    check_eq!(plan.return_code_addresses, [40, 41, 42]);
    check_eq!(plan.low_store_code_address, 43);
    check_eq!(plan.halt_code_address, 44);
    check_eq!(
        layout::build_adjacent_c32_zero_c37_raw_input_pair_source(
            historical_profile(),
        ),
        Err(layout::ZeroCellSourceError::UnsupportedProfile),
    );
    Ok(())
}

#[test]
fn skipping_real_preinput_one_priming_loses_raw_byte_two() -> CheckResult {
    let profile = current_profile();
    let source = full_raw_input_pair_source()?;
    let mut removed = source.clone();
    set_opcode(&mut removed, 21, b'o')?;
    for (physical, expected) in [(source, 2u32), (removed, 0)] {
        let mut guest =
            ProfileMachine::from_source(profile, &physical, vec![2])
                .map_err(|error| error.to_string())?;
        check_eq!(
            guest.run(45).map_err(|error| error.to_string())?,
            RunOutcome::Terminated {
                reason: Termination::HaltInstruction,
                steps: 45,
            },
        );
        check_eq!(guest.memory_word(LOW), Ok(expected));
        check_eq!(guest.memory_word(HIGH), Ok(0));
    }
    Ok(())
}

fn raw_input_pointer_select_source() -> Result<Vec<u8>, String> {
    let mut source = full_raw_input_pair_source()?;
    for (site, instruction) in [
        (44usize, b'j'),
        (45, b'j'),
        (46, b'j'),
        (47, b'j'),
        (48, b'v'),
    ] {
        set_opcode(&mut source, site, instruction)?;
    }
    Ok(source)
}

fn check_raw_pointer_trace(
    trace: &[ProfileStepTrace],
    raw: u32,
    expected_pointer: u32,
) -> CheckResult {
    check_eq!(at(trace, 43)?.decoded, Some(b'p'));
    check_eq!(at(trace, 43)?.after.registers.accumulator, raw);
    for (index, read_address, read_value, next_pointer) in [
        (44, HIGH, 0, 1),
        (45, 1, 85, 86),
        (46, 86, LOW - 1, LOW),
        (47, LOW, raw, expected_pointer),
    ] {
        check_jump(trace, index, (read_address, read_value, next_pointer))?;
    }
    check_eq!(at(trace, 48)?.decoded, Some(b'v'));
    Ok(())
}

#[test]
fn guest_uses_saved_raw_input_as_257_class_data_pointer() -> CheckResult {
    let profile = current_profile();
    let source = raw_input_pointer_select_source()?;
    check_eq!(layout::admit_c23_probe_graphical_source(&source), Ok(()));
    for raw in (0..=255u32).chain([profile.eof_word()]) {
        let pointed = raw.saturating_add(1).rem_euclid(profile.memory_words());
        check_eq!(pointed == 0, raw == profile.eof_word());
    }
    let prepared = ProfileMachine::from_source(profile, &source, Vec::new())
        .map_err(|error| error.to_string())?;
    for input in [
        vec![],
        vec![0],
        vec![1],
        vec![2],
        vec![127],
        vec![128],
        vec![255],
        vec![255, 4],
    ] {
        let raw = input
            .first()
            .map_or_else(|| profile.eof_word(), |byte| u32::from(*byte));
        let expected_pointer =
            raw.saturating_add(1).rem_euclid(profile.memory_words());
        let mut guest = ProfileMachine::from_state(
            profile,
            prepared.memory().to_vec(),
            input.clone(),
            ProfileRegisters::default(),
        )
        .map_err(|error| error.to_string())?;
        let trace = run_halted(&mut guest, 49)?;
        check_raw_pointer_trace(&trace, raw, expected_pointer)?;
        check_eq!(guest.memory_word(LOW), Ok(raw));
        check_eq!(guest.memory_word(HIGH), Ok(0));
        check_eq!(guest.input_consumed(), usize::from(!input.is_empty()));
        check!(guest.output().is_empty());
    }
    Ok(())
}

#[test]
fn raw_pointer_builder_matches_independent_guest_and_refuses_old_profile()
-> CheckResult {
    let plan = layout::build_adjacent_c32_zero_c37_raw_pointer_source(
        current_profile(),
    )
    .map_err(|error| {
        format!(
            "current profile has exact raw-input pointer reentry: {error:?}"
        )
    })?;
    check_eq!(
        plan.raw_pair.zero_pair.source,
        raw_input_pointer_select_source()?
    );
    check_eq!(plan.input_pointer_code_address, 47);
    check_eq!(plan.halt_code_address, 48);
    check_eq!(plan.raw_pair.low_store_code_address, 43);
    check_eq!(
        layout::build_adjacent_c32_zero_c37_raw_pointer_source(
            historical_profile(),
        ),
        Err(layout::ZeroCellSourceError::UnsupportedProfile),
    );
    Ok(())
}

fn raw_pointer_eof_marker_source() -> Result<Vec<u8>, String> {
    let mut source = raw_input_pointer_select_source()?;
    for (site, instruction) in [
        (48usize, b'j'),
        (49, b'j'),
        (50, b'o'),
        (51, b'o'),
        (52, b'o'),
        (53, b'*'),
        (54, b'<'),
        (55, b'v'),
    ] {
        set_opcode(&mut source, site, instruction)?;
    }
    Ok(source)
}

#[test]
fn physical_raw_pointer_recovers_eof_only_marker_without_losing_saved_raw()
-> CheckResult {
    let profile = current_profile();
    let source = raw_pointer_eof_marker_source()?;
    check_eq!(layout::admit_c23_probe_graphical_source(&source), Ok(()));
    let prepared = ProfileMachine::from_source(profile, &source, Vec::new())
        .map_err(|error| error.to_string())?;
    for (input, expected_output) in [
        (vec![], 106u8),
        (vec![0], 176),
        (vec![1], 18),
        (vec![2], 36),
        (vec![4], 176),
        (vec![23], 176),
        (vec![24], 176),
        (vec![34], 145),
        (vec![39], 176),
        (vec![47], 18),
        (vec![48], 176),
        (vec![49], 18),
        (vec![106], 132),
        (vec![125], 18),
        (vec![255], 133),
    ] {
        let mut guest = ProfileMachine::from_state(
            profile,
            prepared.memory().to_vec(),
            input.clone(),
            ProfileRegisters::default(),
        )
        .map_err(|error| error.to_string())?;
        let trace = run_halted(&mut guest, 56)
            .map_err(|error| format!("input {input:?}: {error}"))?;
        check_opcodes(&trace, &[
            (48, b'j'),
            (49, b'j'),
            (50, b'o'),
            (51, b'o'),
            (52, b'o'),
            (53, b'*'),
            (54, b'<'),
            (55, b'v'),
        ])?;
        check_eq!(guest.output(), [expected_output]);
        check_eq!(expected_output == 106, input.is_empty());
        let raw = input
            .first()
            .map_or_else(|| profile.eof_word(), |byte| u32::from(*byte));
        check_eq!(guest.memory_word(LOW), Ok(raw));
        check_eq!(guest.memory_word(HIGH), Ok(0));
        check_eq!(guest.input_consumed(), usize::from(!input.is_empty()));
    }
    Ok(())
}

#[test]
fn skipping_selected_rotate_misclassifies_successful_byte_106_as_eof()
-> CheckResult {
    let profile = current_profile();
    let full = raw_pointer_eof_marker_source()?;
    let mut without_rotation = full.clone();
    set_opcode(&mut without_rotation, 53, b'o')?;
    for (source, byte_output) in [(full, 132), (without_rotation, 106)] {
        let mut byte_guest =
            ProfileMachine::from_source(profile, &source, vec![106])
                .map_err(|error| error.to_string())?;
        check_eq!(
            byte_guest.run(56).map_err(|error| error.to_string())?,
            RunOutcome::Terminated {
                reason: Termination::HaltInstruction,
                steps: 56,
            },
        );
        check_eq!(byte_guest.output(), [byte_output]);
        check_eq!(byte_guest.memory_word(LOW), Ok(106));
        check_eq!(byte_guest.memory_word(HIGH), Ok(0));
        let mut eof_guest =
            ProfileMachine::from_source(profile, &source, Vec::new())
                .map_err(|error| error.to_string())?;
        check_eq!(
            eof_guest.run(56).map_err(|error| error.to_string())?,
            RunOutcome::Terminated {
                reason: Termination::HaltInstruction,
                steps: 56,
            },
        );
        check_eq!(eof_guest.output(), [106]);
    }
    Ok(())
}

#[test]
fn eof_marker_builder_matches_independent_layout_and_refuses_old_profile()
-> CheckResult {
    let plan = layout::build_adjacent_c32_zero_c37_raw_eof_marker_source(
        current_profile(),
    )
    .map_err(|error| format!("physical EOF-only marker: {error:?}"))?;
    check_eq!(
        plan.raw_pointer.raw_pair.zero_pair.source,
        raw_pointer_eof_marker_source()?
    );
    check_eq!(plan.raw_pointer.input_pointer_code_address, 47);
    check_eq!(plan.marker_rotate_code_address, 53);
    check_eq!(plan.marker_output_code_address, 54);
    check_eq!(plan.halt_code_address, 55);
    check_eq!(
        layout::build_adjacent_c32_zero_c37_raw_eof_marker_source(
            historical_profile(),
        ),
        Err(layout::ZeroCellSourceError::UnsupportedProfile),
    );
    Ok(())
}

/// Exact acceptance witness for every successful byte and raw N15 EOF.
/// Run explicitly: each source-loaded N15 memory image has 14,348,907 words.
#[test]
#[ignore = "257 N15 images, 56 steps each; opt-in physical acceptance witness"]
fn exhaustive_real_vm_raw_pair_preserved_with_eof_only_marker() -> CheckResult {
    let profile = current_profile();
    let source = raw_pointer_eof_marker_source()?;
    check_eq!(layout::admit_c23_probe_graphical_source(&source), Ok(()));
    let prepared = ProfileMachine::from_source(profile, &source, Vec::new())
        .map_err(|error| error.to_string())?;
    let mut finite_markers = BTreeSet::new();
    for raw in (0..=255u32).chain([profile.eof_word()]) {
        let input = if raw == profile.eof_word() {
            Vec::new()
        } else {
            vec![u8::try_from(raw).map_err(|error| error.to_string())?]
        };
        let mut vm = ProfileMachine::from_state(
            profile,
            prepared.memory().to_vec(),
            input.clone(),
            ProfileRegisters::default(),
        )
        .map_err(|error| error.to_string())?;
        check_eq!(
            vm.run(56).map_err(|error| error.to_string())?,
            RunOutcome::Terminated {
                reason: Termination::HaltInstruction,
                steps: 56,
            },
            "raw {raw}"
        );
        check_eq!(vm.memory_word(LOW), Ok(raw), "raw {raw}");
        check_eq!(vm.memory_word(HIGH), Ok(0), "raw {raw}");
        check_eq!(vm.output().len(), 1, "raw {raw}");
        check_eq!(vm.input_consumed(), input.len(), "raw {raw}");
        let marker = at(vm.output(), 0)?;
        if raw == profile.eof_word() {
            check_eq!(marker, 0x6a, "EOF marker");
        } else {
            check!(marker != 0x6a, "false EOF for raw {raw}");
            _ = finite_markers.insert(marker);
        }
    }
    check!(!finite_markers.is_empty());
    check!(!finite_markers.contains(&0x6a));
    Ok(())
}

fn raw_pointer_eof_zero_source() -> Result<Vec<u8>, String> {
    let mut source = raw_pointer_eof_marker_source()?;
    for (site, opcode) in [(54, b'p'), (55, b'<'), (56, b'v')] {
        set_opcode(&mut source, site, opcode)?;
    }
    Ok(source)
}

fn check_eof_predicate(
    guest: &ProfileMachine,
    trace: &[ProfileStepTrace],
    eof: bool,
) -> Result<u32, String> {
    let fold = at(trace, 54)?;
    check_eq!(fold.decoded, Some(b'p'));
    let predicate = fold.after.registers.accumulator;
    let data_word = fold
        .memory_reads
        .data
        .ok_or("C54 must read a physical data operand")?;
    check_eq!(
        predicate,
        scalar_crazy(
            data_word.value,
            at(trace, 53)?.after.registers.accumulator
        )
    );
    check_eq!(predicate == 0, eof);
    let store_address = fold.before.registers.data_pointer;
    check_eq!(
        fold.memory_reads.data.map(|read| read.address),
        Some(store_address)
    );
    check_eq!(guest.memory_word(store_address), Ok(predicate));
    if !eof {
        check_eq!(
            fold.memory_delta.data.map(|write| write.after),
            Some(predicate)
        );
    }
    Ok(predicate)
}

#[test]
fn physical_raw_pair_produces_true_eof_zero_word_without_destroying_input()
-> CheckResult {
    let profile = current_profile();
    let source = raw_pointer_eof_zero_source()?;
    check_eq!(layout::admit_c23_probe_graphical_source(&source), Ok(()));
    let prepared = ProfileMachine::from_source(profile, &source, Vec::new())
        .map_err(|error| error.to_string())?;
    for input in [
        vec![],
        vec![0],
        vec![1],
        vec![2],
        vec![34],
        vec![37],
        vec![53],
        vec![59],
        vec![123],
        vec![127],
        vec![255],
        vec![255, 9],
    ] {
        let raw = input
            .first()
            .map_or_else(|| profile.eof_word(), |byte| u32::from(*byte));
        let mut guest = ProfileMachine::from_state(
            profile,
            prepared.memory().to_vec(),
            input.clone(),
            ProfileRegisters::default(),
        )
        .map_err(|error| error.to_string())?;
        let trace = run_halted(&mut guest, 57)?;
        check_opcodes(&trace, &[
            (53, b'*'),
            (54, b'p'),
            (55, b'<'),
            (56, b'v'),
        ])?;
        let predicate = check_eof_predicate(&guest, &trace, input.is_empty())?;
        check_eq!(guest.output(), [
            u8::try_from(predicate & 255).map_err(|error| error.to_string())?
        ]);
        check_eq!(at(guest.output(), 0)? == 0, input.is_empty());
        check_eq!(guest.memory_word(LOW), Ok(raw));
        check_eq!(guest.memory_word(HIGH), Ok(0));
        check_eq!(guest.input_consumed(), usize::from(!input.is_empty()));
    }
    Ok(())
}

#[test]
fn eof_zero_builder_matches_independent_source_and_rejects_classic_profile()
-> CheckResult {
    let plan = layout::build_adjacent_c32_zero_c37_raw_eof_zero_source(
        current_profile(),
    )
    .map_err(|error| {
        format!("source-loaded N15 EOF-zero predicate: {error:?}")
    })?;
    check_eq!(
        plan.raw_pointer.raw_pair.zero_pair.source,
        raw_pointer_eof_zero_source()?
    );
    check_eq!(plan.rotate_code_address, 53);
    check_eq!(plan.zero_store_code_address, 54);
    check_eq!(plan.output_code_address, 55);
    check_eq!(plan.halt_code_address, 56);
    check_eq!(
        layout::build_adjacent_c32_zero_c37_raw_eof_zero_source(
            historical_profile(),
        ),
        Err(layout::ZeroCellSourceError::UnsupportedProfile)
    );
    Ok(())
}

#[test]
fn removing_real_eof_zero_store_exposes_raw_eof_low_byte() -> CheckResult {
    let profile = current_profile();
    let source = raw_pointer_eof_zero_source()?;
    let mut missing_store = source.clone();
    set_opcode(&mut missing_store, 54, b'o')?;
    for (candidate, expected) in [(source, 0u8), (missing_store, 106u8)] {
        let mut guest =
            ProfileMachine::from_source(profile, &candidate, Vec::new())
                .map_err(|error| error.to_string())?;
        check_eq!(
            guest.run(57).map_err(|error| error.to_string())?,
            RunOutcome::Terminated {
                reason: Termination::HaltInstruction,
                steps: 57,
            },
        );
        check_eq!(guest.output(), [expected]);
        check_eq!(guest.memory_word(LOW), Ok(profile.eof_word()));
        check_eq!(guest.memory_word(HIGH), Ok(0));
    }
    Ok(())
}

#[test]
#[ignore = "257 N15 images, 57 steps each; opt-in physical acceptance witness"]
fn exhaustive_real_vm_preserves_raw_and_eof_zero() -> CheckResult {
    let profile = current_profile();
    let source = raw_pointer_eof_zero_source()?;
    check_eq!(layout::admit_c23_probe_graphical_source(&source), Ok(()));
    let prepared = ProfileMachine::from_source(profile, &source, Vec::new())
        .map_err(|error| error.to_string())?;
    for raw in (0..=255u32).chain([profile.eof_word()]) {
        let input = if raw == profile.eof_word() {
            Vec::new()
        } else {
            vec![u8::try_from(raw).map_err(|error| error.to_string())?]
        };
        let mut guest = ProfileMachine::from_state(
            profile,
            prepared.memory().to_vec(),
            input.clone(),
            ProfileRegisters::default(),
        )
        .map_err(|error| error.to_string())?;
        let trace = run_halted(&mut guest, 57)?;
        check_eq!(at(&trace, 54)?.decoded, Some(b'p'), "raw {raw}");
        let predicate = at(&trace, 54)?.after.registers.accumulator;
        let data_word = at(&trace, 54)?
            .memory_reads
            .data
            .ok_or("C54 must read a physical data operand")?;
        check_eq!(
            predicate,
            scalar_crazy(
                data_word.value,
                at(&trace, 53)?.after.registers.accumulator
            ),
            "independent ternary oracle for raw {raw}",
        );
        check_eq!(predicate == 0, raw == profile.eof_word(), "raw {raw}");
        check_eq!(guest.output().len(), 1, "raw {raw}");
        check_eq!(
            at(guest.output(), 0)? == 0,
            raw == profile.eof_word(),
            "raw {raw}"
        );
        let store_address = at(&trace, 54)?.before.registers.data_pointer;
        check_eq!(
            at(&trace, 54)?.memory_reads.data.map(|read| read.address),
            Some(store_address),
            "raw {raw}",
        );
        check_eq!(guest.memory_word(store_address), Ok(predicate));
        check_eq!(guest.memory_word(LOW), Ok(raw), "raw {raw}");
        check_eq!(guest.memory_word(HIGH), Ok(0), "raw {raw}");
        check_eq!(guest.input_consumed(), input.len(), "raw {raw}");
    }
    Ok(())
}

#[test]
fn raw_eof_zero_requires_operand_reentry_before_guest_code_jump() -> CheckResult
{
    let profile = current_profile();
    let mut source = raw_pointer_eof_zero_source()?;
    // A reachable `i` alone does not consume the C54 predicate: C55 `j`
    // changes D using a *different* source-loader word, then C56 reads M[D].
    for (site, opcode) in [(55, b'j'), (56, b'i'), (57, b'v')] {
        set_opcode(&mut source, site, opcode)?;
    }
    check_eq!(layout::admit_c23_probe_graphical_source(&source), Ok(()));
    let loaded = ProfileMachine::from_source(profile, &source, Vec::new())
        .map_err(|error| error.to_string())?;
    for (input, expected_target, expected_error) in [
        (vec![], 14_348_906u32, (14_348_906, 7_174_416)),
        (vec![2], 118, (118, 7_174_416)),
    ] {
        let raw = input
            .first()
            .map_or_else(|| profile.eof_word(), |byte| u32::from(*byte));
        let mut vm = ProfileMachine::from_state(
            profile,
            loaded.memory().to_vec(),
            input.clone(),
            ProfileRegisters::default(),
        )
        .map_err(|error| error.to_string())?;
        let mut trace = Vec::new();
        check_eq!(
            vm.run_traced(70, &mut |step| trace.push(*step)),
            Err(ProfileMachineError::InvalidEncryptionTarget {
                pointer: expected_error.0,
                value: expected_error.1,
            }),
            "input {input:?}",
        );
        check_eq!(trace.len(), 57);
        check_eq!(at(&trace, 54)?.decoded, Some(b'p'));
        check_eq!(
            at(&trace, 54)?.after.registers.accumulator == 0,
            input.is_empty(),
        );
        check_eq!(at(&trace, 55)?.decoded, Some(b'j'));
        check_eq!(at(&trace, 56)?.decoded, Some(b'i'));
        check_eq!(
            at(&trace, 56)?.memory_reads.data.map(|read| read.value),
            Some(expected_target),
        );
        check_eq!(vm.memory_word(LOW), Ok(raw));
        check_eq!(vm.memory_word(HIGH), Ok(0));
        check!(vm.output().is_empty());
    }
    Ok(())
}
