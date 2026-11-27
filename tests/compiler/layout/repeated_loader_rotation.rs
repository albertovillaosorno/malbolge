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
//   - Guest-executed repeated arithmetic at a loader-expanded memory cell.
// - Must-Not:
//   - Claim repeated writes provide signed EOF conversion or C loop support.
// - Allows:
//   - Inputs: one exact graphical loader tail and bounded N15 guest path.
//   - Outputs: nine independently traced rotations and pointer resets.
//   - Side effects: isolated normative profile VM runs only.
// - Split-When:
//   - A general guest data-operand revisit solver replaces fixed witnesses.
// - Merge-When:
//   - Compiler backend synthesizes verified repeated data-cell mutations.
// - Summary:
//   - Alternating actual * and j revisits one loader cell nine times.

//! An untouched loader word can reset D between nine genuine guest writes.
//! These operands do not implement C23 EOF conversion or source-C storage.

use malbolge::Termination;

use super::*;

const SOURCE_LENGTH: usize = 23;
const ROTATE_DATA: u32 = 41;
const RESET_DATA: u32 = 42;
const ROTATION_STEPS: [(usize, usize); 9] = [
    (1, 2),
    (3, 4),
    (5, 6),
    (7, 8),
    (9, 10),
    (11, 12),
    (13, 14),
    (15, 16),
    (17, 18),
];
const LOADER_SEED: [u8; 2] = [112, 40];

// A longer physical tail preserves the arithmetic operand while permitting
// actual input-dependent guest I/O. Its byte is not C23 putchar(getchar()).
const LIVE_SOURCE_LENGTH: usize = 29;
const LIVE_LOADER_SEED: [u8; 2] = *b"Z(";

fn check(condition: bool, message: &str) -> Result<(), String> {
    if condition {
        Ok(())
    } else {
        Err(message.to_owned())
    }
}

fn set<T>(cells: &mut [T], index: usize, value: T) -> Result<(), String> {
    *cells.get_mut(index).ok_or("missing rotation plan cell")? = value;
    Ok(())
}

fn rotation_operations(length: usize) -> Result<Vec<LinearOpcode>, String> {
    let mut operations = vec![LinearOpcode::NoOperation; length];
    set(&mut operations, 0, LinearOpcode::RelocateDataPointer)?;
    for (rotate, reset) in ROTATION_STEPS {
        set(&mut operations, rotate, LinearOpcode::RotateData)?;
        set(&mut operations, reset, LinearOpcode::RelocateDataPointer)?;
    }
    Ok(operations)
}

fn repeated_rotation_operations() -> Result<Vec<LinearOpcode>, String> {
    let mut operations = rotation_operations(SOURCE_LENGTH)?;
    let [first, second] = LOADER_SEED;
    set(&mut operations, 20, LinearOpcode::Halt)?;
    set(&mut operations, 21, LinearOpcode::SkippedDataByte {
        byte: u32::from(first),
    })?;
    set(&mut operations, 22, LinearOpcode::SkippedDataByte {
        byte: u32::from(second),
    })?;
    Ok(operations)
}

fn live_arithmetic_operations() -> Result<Vec<LinearOpcode>, String> {
    let mut operations = rotation_operations(LIVE_SOURCE_LENGTH)?;
    let [first, second] = LIVE_LOADER_SEED;
    for (position, opcode) in [
        (19, LinearOpcode::InputWord),
        (20, LinearOpcode::CrazyData),
        (21, LinearOpcode::OutputByte),
        (26, LinearOpcode::Halt),
        (27, LinearOpcode::SkippedDataByte { byte: u32::from(first) }),
        (28, LinearOpcode::SkippedDataByte {
            byte: u32::from(second),
        }),
    ] {
        set(&mut operations, position, opcode)?;
    }
    Ok(operations)
}

fn automatic_rotation_plan(
    operations: &[LinearOpcode],
    logical_length: usize,
) -> Result<Vec<PaddedForwardStep>, String> {
    let mut logical: Vec<PaddedForwardStep> = operations
        .get(..logical_length)
        .ok_or("missing logical rotation plan")?
        .iter()
        .copied()
        .map(PaddedForwardStep::Instruction)
        .collect();
    set(&mut logical, 0, PaddedForwardStep::AutoRelocate)?;
    for (_, reset) in ROTATION_STEPS {
        set(&mut logical, reset, PaddedForwardStep::AutoRelocate)?;
    }
    Ok(logical)
}

// Independent base-three right rotation: the VM operation is not the oracle.
fn scalar_rotate_right(word: u32, trits: u8) -> Result<u32, String> {
    let exponent = u32::from(trits.checked_sub(1).ok_or("zero trit width")?);
    let high_place = 3u32
        .checked_pow(exponent)
        .ok_or("rotation place overflow")?;
    let high = word
        .checked_rem(3)
        .and_then(|digit| digit.checked_mul(high_place))
        .ok_or("rotation high digit overflow")?;
    word.checked_div(3)
        .and_then(|low| low.checked_add(high))
        .ok_or_else(|| String::from("rotation result overflow"))
}

// An independent per-trit crazy oracle, not the interpreter's own helper.
fn scalar_crazy_word(
    mut data: u32,
    mut accumulator: u32,
    trits: u8,
) -> Result<u32, String> {
    let mut place = 1u32;
    let mut result = 0u32;
    for _trit in 0..trits {
        let data_digit = data.checked_rem(3).ok_or("data remainder")?;
        let acc_digit =
            accumulator.checked_rem(3).ok_or("accumulator remainder")?;
        let trit = match (data_digit, acc_digit) {
            (0 | 1, 0) | (2, 2) => 1u32,
            (1, 2) | (2, 0 | 1) => 2,
            _ => 0,
        };
        result = trit
            .checked_mul(place)
            .and_then(|digit| result.checked_add(digit))
            .ok_or("crazy result overflow")?;
        place = place.checked_mul(3).ok_or("crazy place overflow")?;
        data = data.checked_div(3).ok_or("data quotient")?;
        accumulator =
            accumulator.checked_div(3).ok_or("accumulator quotient")?;
    }
    Ok(result)
}

fn check_rotation_layout(layout: &LinearLayout) -> Result<(), String> {
    check(
        layout.source().len() == SOURCE_LENGTH,
        "wrong rotation source length",
    )?;
    check(
        layout.source().get(21..) == Some(&LOADER_SEED),
        "wrong rotation loader seed",
    )?;
    check(
        layout.data_pointer_positions().first() == Some(&0),
        "wrong initial pointer",
    )?;
    for (rotate, reset) in ROTATION_STEPS {
        let pointers = layout.data_pointer_positions();
        let writes = layout.data_write_positions();
        check(
            pointers.get(rotate) == Some(&ROTATE_DATA),
            "wrong rotation pointer",
        )?;
        check(
            pointers.get(reset) == Some(&RESET_DATA),
            "wrong reset pointer",
        )?;
        check(
            writes.get(rotate) == Some(&Some(ROTATE_DATA)),
            "wrong rotation write",
        )?;
        check(writes.get(reset) == Some(&None), "reset wrote data")?;
    }
    Ok(())
}

fn check_initial_seed(machine: &ProfileMachine) -> Result<u32, String> {
    let initial = machine
        .memory_word(ROTATE_DATA)
        .map_err(|error| error.to_string())?;
    check(initial == 7_174_413, "wrong initial rotation word")?;
    check(
        machine.memory_word(RESET_DATA) == Ok(40),
        "wrong initial reset word",
    )?;
    Ok(initial)
}

fn check_halt(
    machine: &mut ProfileMachine,
    steps: usize,
) -> Result<Vec<malbolge::ProfileStepTrace>, String> {
    let mut traces = Vec::new();
    let outcome = machine
        .run_traced(steps, &mut |trace| traces.push(*trace))
        .map_err(|error| error.to_string())?;
    check(
        outcome
            == RunOutcome::Terminated {
                reason: Termination::HaltInstruction,
                steps,
            },
        "rotation guest did not halt as planned",
    )?;
    Ok(traces)
}

fn check_rotation_trace(
    traces: &[malbolge::ProfileStepTrace],
    initial: u32,
    trits: u8,
) -> Result<u32, String> {
    let mut rotated = initial;
    for (rotate, reset) in ROTATION_STEPS {
        let rotation_step =
            traces.get(rotate).ok_or("missing rotation trace")?;
        let reset_step = traces.get(reset).ok_or("missing reset trace")?;
        check(
            rotation_step.before.registers.data_pointer == ROTATE_DATA,
            "wrong rotation data pointer",
        )?;
        check(rotation_step.decoded == Some(b'*'), "wrong rotation opcode")?;
        let write = rotation_step
            .memory_delta
            .data
            .ok_or("missing guest write")?;
        check(write.address == ROTATE_DATA, "wrong rotation write address")?;
        check(write.before == rotated, "wrong pre-rotation word")?;
        rotated = scalar_rotate_right(rotated, trits)?;
        check(write.after == rotated, "wrong post-rotation word")?;
        check(
            reset_step.before.registers.data_pointer == RESET_DATA,
            "wrong reset data pointer",
        )?;
        check(reset_step.decoded == Some(b'j'), "wrong reset opcode")?;
        check(
            reset_step.memory_reads.data.map(|read| read.value) == Some(40),
            "wrong reset operand",
        )?;
        check(
            reset_step.after.registers.data_pointer == ROTATE_DATA,
            "reset missed rotation cell",
        )?;
    }
    Ok(rotated)
}

fn verify_nine_guest_writes(source: &[u8]) -> Result<(), String> {
    let profile = current_profile();
    for input in [Vec::new(), vec![0, 128, 255]] {
        let mut machine = ProfileMachine::from_source(profile, source, input)
            .map_err(|error| error.to_string())?;
        let initial = check_initial_seed(&machine)?;
        let traces = check_halt(&mut machine, 21)?;
        let rotated =
            check_rotation_trace(&traces, initial, profile.word_trits())?;
        check(
            machine.memory_word(ROTATE_DATA) == Ok(rotated),
            "final rotation word differs",
        )?;
        // This is a data-write witness only, not C23 signed-getchar conversion.
        check(
            rotated != 7_138_732,
            "rotation unexpectedly yields C23 seed",
        )?;
        check(
            machine.memory_word(RESET_DATA) == Ok(40),
            "reset word was modified",
        )?;
        check(
            machine.input_consumed() == 0,
            "rotation guest consumed input",
        )?;
        check(machine.output().is_empty(), "rotation guest emitted output")?;
    }
    Ok(())
}

#[test]
fn nine_real_rotations_revisit_one_loader_word() -> Result<(), String> {
    let operations = repeated_rotation_operations()?;
    let layout = encode_linear_layout(current_profile(), &operations)
        .map_err(|error| format!("nine-rotation layout: {error:?}"))?;
    check_rotation_layout(&layout)?;
    verify_nine_guest_writes(layout.source())
}

#[test]
fn auto_relocation_reuses_fixed_loader_seed_across_nine_writes()
-> Result<(), String> {
    let profile = current_profile();
    let operations = repeated_rotation_operations()?;
    let logical = automatic_rotation_plan(&operations, 21)?;
    let encoded = layout::encode_auto_padded_forward_layout_with_loader_seed(
        profile,
        &logical,
        LOADER_SEED,
    )
    .map_err(|error| format!("repeated auto relocation: {error:?}"))?;
    let manual = encode_linear_layout(profile, &operations)
        .map_err(|error| format!("manual rotations: {error:?}"))?;
    check(
        encoded.layout() == &manual,
        "manual and automatic rotation layouts differ",
    )?;
    check(
        encoded.logical_code_positions().len() == 21,
        "wrong logical rotation count",
    )?;
    verify_bidirectional_source_map(&encoded)?;
    verify_nine_guest_writes(encoded.layout().source())
}

fn check_live_trace(
    traces: &[malbolge::ProfileStepTrace],
    expected: u32,
) -> Result<(), String> {
    let profile = current_profile();
    let input = traces.get(19).ok_or("missing live input trace")?;
    let crazy = traces.get(20).ok_or("missing live crazy trace")?;
    let output = traces.get(21).ok_or("missing live output trace")?;
    check(
        input.decoded == Some(profile.input_instruction()),
        "wrong live input opcode",
    )?;
    check(crazy.decoded == Some(b'p'), "wrong live crazy opcode")?;
    check(
        crazy.before.registers.data_pointer == RESET_DATA,
        "wrong live crazy pointer",
    )?;
    let write = crazy
        .memory_delta
        .data
        .ok_or("missing input-dependent crazy write")?;
    check(write.address == RESET_DATA, "wrong live write address")?;
    check(write.before == 40, "wrong live pre-write word")?;
    check(write.after == expected, "wrong live post-write word")?;
    check(
        crazy.after.registers.accumulator == expected,
        "wrong live accumulator",
    )?;
    check(
        output.decoded == Some(profile.output_instruction()),
        "wrong live output opcode",
    )
}

fn verify_live_arithmetic_after_repeated_rotations(
    source: &[u8],
    inputs: &[Vec<u8>],
) -> Result<(), String> {
    let profile = current_profile();
    for input in inputs {
        let guest_input = input
            .first()
            .map_or_else(|| profile.eof_word(), |value| u32::from(*value));
        let expected =
            scalar_crazy_word(40, guest_input, profile.word_trits())?;
        let mut machine =
            ProfileMachine::from_source(profile, source, input.clone())
                .map_err(|error| error.to_string())?;
        let initial = check_initial_seed(&machine)?;
        let traces = check_halt(&mut machine, 27)?;
        let rotated =
            check_rotation_trace(&traces, initial, profile.word_trits())?;
        check(
            machine.memory_word(ROTATE_DATA) == Ok(rotated),
            "final live rotation word differs",
        )?;
        check_live_trace(&traces, expected)?;
        let byte =
            u8::try_from(expected & 255).map_err(|error| error.to_string())?;
        check(
            machine.memory_word(RESET_DATA) == Ok(expected),
            "live memory word differs",
        )?;
        check(machine.output() == [byte], "live output differs")?;
        check(
            machine.input_consumed() == usize::from(!input.is_empty()),
            "live input consumption differs",
        )?;
    }
    Ok(())
}

#[test]
fn nine_rotations_feed_real_input_dependent_crazy_output() -> Result<(), String>
{
    let operations = live_arithmetic_operations()?;
    let layout = encode_linear_layout(current_profile(), &operations)
        .map_err(|error| format!("live arithmetic layout: {error:?}"))?;
    check(
        layout.source().len() == LIVE_SOURCE_LENGTH,
        "wrong live source length",
    )?;
    check(
        layout.source().get(27..) == Some(&LIVE_LOADER_SEED),
        "wrong live loader seed",
    )?;
    check(
        layout.data_pointer_positions().get(20) == Some(&RESET_DATA),
        "wrong live data pointer",
    )?;
    check(
        layout.data_write_positions().get(20) == Some(&Some(RESET_DATA)),
        "wrong live write position",
    )?;
    verify_live_arithmetic_after_repeated_rotations(layout.source(), &[
        Vec::new(),
        vec![0],
        vec![1],
        vec![2],
        vec![128],
        vec![255],
    ])
}

#[test]
fn auto_padded_nine_rotations_preserve_live_arithmetic_output()
-> Result<(), String> {
    let profile = current_profile();
    let operations = live_arithmetic_operations()?;
    let logical = automatic_rotation_plan(&operations, 27)?;
    let automatic = layout::encode_auto_padded_forward_layout_with_loader_seed(
        profile,
        &logical,
        LIVE_LOADER_SEED,
    )
    .map_err(|error| format!("automatic live arithmetic: {error:?}"))?;
    let manual = encode_linear_layout(profile, &operations)
        .map_err(|error| format!("manual live arithmetic: {error:?}"))?;
    check(
        automatic.layout() == &manual,
        "manual and automatic live layouts differ",
    )?;
    verify_bidirectional_source_map(&automatic)?;
    verify_live_arithmetic_after_repeated_rotations(
        automatic.layout().source(),
        &[vec![0, 128, 255]],
    )
}
