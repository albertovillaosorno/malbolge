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
//   - A placed EOF operand and a separate bounded dynamic guest branch.
// - Must-Not:
//   - Claim a complete EOF branch, arbitrary byte control, or C lowering.
// - Allows:
//   - Inputs: graphical N15 guests and explicitly bounded binary inputs.
//   - Outputs: actual guest memory reads, writes, and VM outcome.
//   - Side effects: bounded independent normative VM execution.
// - Split-When:
//   - A linked two-operand guest EOF branch replaces this placement witness.
// - Merge-When:
//   - The compiler constructs both data operands and branches on EOF.
// - Summary:
//   - Traces real operand writes and selected input-dependent i jumps.

//! Physical operands and a limited input-dependent branch in the N15 VM.

#[path = "../src/compiler/malbolge-layout/composition/lib.rs"]
pub mod layout;

use std::fmt::{Arguments, Debug};

use layout::{
    LinearOpcode, admit_c23_eof_control_word_plan, encode_linear_layout,
};
use malbolge::{
    ProfileMachine, ProfileStepTrace, RunOutcome, Termination, current_profile,
    decode_profile_instruction, encrypt_profile_cell, profile_crazy,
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

const FIRST_DATA_WORD: u32 = 7_174_332;
const LOADER_SEED: [u8; 2] = [81, 125];
const LENGTH: usize = 38;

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

fn write<T>(cells: &mut [T], position: usize, value: T) -> Result<(), String> {
    *cells.get_mut(position).ok_or_else(|| {
        format!("missing destination at position {position}")
    })? = value;
    Ok(())
}

fn encode(opcode: u8, position: usize) -> Result<u8, String> {
    let address = u32::try_from(position).map_err(|error| error.to_string())?;
    (33..=126u8)
        .find(|byte| {
            decode_profile_instruction(u32::from(*byte), address)
                == Some(opcode)
        })
        .ok_or_else(|| format!("no {opcode} encoding at {position}"))
}

fn set_opcode(
    source: &mut [u8],
    position: usize,
    opcode: u8,
) -> Result<(), String> {
    write(source, position, encode(opcode, position)?)
}

fn validate_source(source: &[u8]) -> Result<(), String> {
    for (position, byte) in source.iter().enumerate() {
        let address =
            u32::try_from(position).map_err(|error| error.to_string())?;
        let decoded = decode_profile_instruction(u32::from(*byte), address);
        if !matches!(
            decoded,
            Some(b'j' | b'i' | b'*' | b'p' | b'o' | b'<' | b'/' | b'v')
        ) {
            return Err(format!("invalid source at {position}: {decoded:?}"));
        }
    }
    Ok(())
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

fn rotation_states(initial: u32, rounds: usize) -> Result<Vec<u32>, String> {
    let modulus_third = current_profile()
        .word_modulus()
        .checked_div(3)
        .ok_or("invalid rotation modulus")?;
    let mut rotated = initial;
    let mut states = vec![rotated];
    for _ in 0..rounds {
        let low = rotated.checked_rem(3).ok_or("invalid trit")?;
        let tail = rotated.checked_div(3).ok_or("invalid rotation")?;
        rotated = low
            .checked_mul(modulus_third)
            .and_then(|high| high.checked_add(tail))
            .ok_or("rotation overflow")?;
        states.push(rotated);
    }
    Ok(states)
}

fn read_step(
    trace: &[ProfileStepTrace],
    position: usize,
    opcode: u8,
    expected_read: (u32, u32),
) -> Result<(), String> {
    let step = at(trace, position)?;
    check_eq!(step.decoded, Some(opcode), "C={position}");
    check_eq!(
        step.memory_reads
            .data
            .map(|read| (read.address, read.value)),
        Some(expected_read),
        "C={position}"
    );
    Ok(())
}

fn check_memory(
    vm: &ProfileMachine,
    expected: &[(u32, u32)],
) -> Result<(), String> {
    for &(address, word) in expected {
        check_eq!(vm.memory_word(address), Ok(word), "M[{address}]");
    }
    Ok(())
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

fn source() -> Result<Vec<u8>, String> {
    let mut code = vec![LinearOpcode::NoOperation; LENGTH];
    let [left, right] = LOADER_SEED;
    write(&mut code, 0, LinearOpcode::InputWord)?;
    write(&mut code, 3, LinearOpcode::RelocateDataPointer)?;
    write(&mut code, 4, LinearOpcode::CrazyData)?;
    write(&mut code, 5, LinearOpcode::OutputByte)?;
    write(&mut code, 35, LinearOpcode::Halt)?;
    write(&mut code, 36, LinearOpcode::SkippedDataByte {
        byte: u32::from(left),
    })?;
    write(&mut code, 37, LinearOpcode::SkippedDataByte {
        byte: u32::from(right),
    })?;
    let plan = encode_linear_layout(current_profile(), &code)
        .map_err(|error| format!("first operand placement: {error:?}"))?;
    check_eq!(plan.source().len(), LENGTH);
    check_eq!(
        plan.source().get(36..).ok_or("missing loader tail")?,
        &LOADER_SEED
    );
    check_eq!(at(plan.data_write_positions(), 4)?, Some(38));
    Ok(plan.source().to_vec())
}

#[test]
fn one_eof_discriminator_operand_is_real_guest_loader_data()
-> Result<(), String> {
    let profile = current_profile();
    let reduced =
        admit_c23_eof_control_word_plan(profile, [FIRST_DATA_WORD, 728], [
            728, 485,
        ])
        .map_err(|error| {
            format!("257-case one-write EOF discriminator: {error:?}")
        })?;
    check_eq!(reduced.mandatory_runtime_operand_writes(), [false, true]);
    check_eq!(reduced.next_code_addresses(), [729, 486]);
    let source = source()?;
    check_eq!(
        profile_crazy(81, 125, profile.word_trits()),
        FIRST_DATA_WORD
    );
    for input in [vec![], vec![0], vec![0x80], vec![0xff]] {
        let input_word = input
            .first()
            .map_or_else(|| profile.eof_word(), |byte| u32::from(*byte));
        let expected =
            profile_crazy(FIRST_DATA_WORD, input_word, profile.word_trits());
        let mut machine =
            ProfileMachine::from_source(profile, &source, input.clone())
                .map_err(|error| error.to_string())?;
        check_eq!(machine.memory_word(38), Ok(FIRST_DATA_WORD));
        let trace = run_halted(&mut machine, 36, 36)?;
        check_eq!(at(&trace, 0)?.decoded, Some(profile.input_instruction()));
        read_step(&trace, 4, b'p', (38, FIRST_DATA_WORD))?;
        check_eq!(machine.memory_word(38), Ok(expected));
        check_eq!(machine.input_consumed(), usize::from(!input.is_empty()));
    }
    Ok(())
}

// A distinct, strictly bounded instruction-level bridge: input-dependent
// control flow is real, but only the selected successful bytes are safe.
// It is not the all-257-input C23 EOF discriminator above.
fn binary_branch_source() -> Result<Vec<u8>, String> {
    const LENGTH: usize = 136;
    let mut source = (0..LENGTH)
        .map(|position| encode(b'o', position))
        .collect::<Result<Vec<_>, _>>()?;
    // The first i jumps from C=0 to C=99, encrypting cell 98 on the way.
    set_opcode(&mut source, 0, b'i')?;
    check_eq!(at(&source, 0)?, 98);
    // Branches jump back into the original skipped region. For NUL, C=7
    // outputs A=6 then halts at 8; for byte 1, C=8 halts immediately.
    set_opcode(&mut source, 7, b'<')?;
    set_opcode(&mut source, 8, b'v')?;
    // A deliberate second j at C=116 reads source[18]=50 (skipped) and
    // arranges D=65 at C=131. The source[65]=97 word then places D=98.
    write(&mut source, 18, 50)?;
    write(&mut source, 65, 97)?;
    // Actual operands are in *past* graphical source cells, not the
    // untouched expanded loader. i at C=0 first encrypts 64 to 81;
    // execution at C=99 encrypts 63 to 43. Output at C=100 encrypts 93
    // to 98, later becoming the j operand that revisits mutated cell 99.
    write(&mut source, 98, 64)?;
    set_opcode(&mut source, 99, b'o')?;
    set_opcode(&mut source, 100, b'<')?;
    set_opcode(&mut source, 101, current_profile().input_instruction())?;
    set_opcode(&mut source, 116, b'j')?;
    set_opcode(&mut source, 131, b'j')?;
    set_opcode(&mut source, 132, b'p')?;
    set_opcode(&mut source, 133, b'p')?;
    set_opcode(&mut source, 134, b'j')?;
    set_opcode(&mut source, 135, b'i')?;
    validate_source(&source)?;
    Ok(source)
}

#[test]
fn binary_input_takes_two_real_crazy_and_distinct_guest_jump_paths()
-> Result<(), String> {
    let profile = current_profile();
    let source = binary_branch_source()?;
    check_eq!(encrypt_profile_cell(u32::from(at(&source, 98)?)), Some(81));
    check_eq!(encrypt_profile_cell(u32::from(at(&source, 99)?)), Some(43));
    check_eq!(encrypt_profile_cell(u32::from(at(&source, 100)?)), Some(98));
    for (input, final_word, expected_output, final_path, expected_steps) in [
        (0u8, 6u32, vec![0, 6], vec![7, 8], 40usize),
        (1u8, 7u32, vec![0], vec![8], 39usize),
    ] {
        let mut vm = ProfileMachine::from_source(profile, &source, vec![input])
            .map_err(|error| error.to_string())?;
        let trace = run_halted(&mut vm, 128, expected_steps)?;
        check_eq!(trace.len(), expected_steps);
        let path = trace
            .iter()
            .map(|step| step.before.registers.code_pointer)
            .collect::<Vec<_>>();
        check_eq!(path.first(), Some(&0));
        check_eq!(path.get(1), Some(&99));
        check!(path.ends_with(&final_path));
        for (position, opcode, address, word) in [
            (116u32, b'j', 18u32, 50u32),
            (131, b'j', 65, 97),
            (132, b'p', 98, 81),
            (133, b'p', 99, 43),
            (134, b'j', 100, 98),
            (135, b'i', 99, final_word),
        ] {
            let step = trace
                .iter()
                .find(|step| step.before.registers.code_pointer == position)
                .ok_or_else(|| {
                    format!("missing instruction at C={position}")
                })?;
            check_eq!(step.decoded, Some(opcode));
            let read = step.memory_reads.data.ok_or("missing data read")?;
            check_eq!(
                (read.address, read.value),
                (address, word),
                "C={position}"
            );
        }
        check_eq!(
            trace
                .iter()
                .filter(|step| step.decoded == Some(b'p'))
                .count(),
            2
        );
        check_eq!(vm.memory_word(99), Ok(final_word));
        check_eq!(vm.input_consumed(), 1);
        check_eq!(vm.output(), expected_output);
    }
    Ok(())
}

// A standalone real guest classifier, not yet linked to the C frontend or
// control-flow lowering. It leaves the successful-byte and EOF outcomes in
// distinct accumulator words and emits their low bytes. Both outcomes have
// been checked for *every* C23 getchar value by an independent trit oracle.
fn executable_eof_classifier_source() -> Result<Vec<u8>, String> {
    const LENGTH: usize = 132;
    let mut source = (0..LENGTH)
        .map(|position| encode(b'o', position))
        .collect::<Result<Vec<_>, _>>()?;
    // The first j moves D=8 to D=127. Eight no-ops advance it to 135.
    set_opcode(&mut source, 8, b'j')?;
    check_eq!(at(&source, 8)?, 126);
    // The loader seed '-}' gives M[135]=134, M[136]=7,174,350 and
    // M[7,174,351]=134. The two j instructions per rotation therefore
    // return D to 135 without changing the rotated operand or its neighbor.
    for round in 0..12 {
        set_opcode(&mut source, round_start(round, 17, 3)?, b'*')?;
        set_opcode(&mut source, round_start(round, 18, 3)?, b'j')?;
        set_opcode(&mut source, round_start(round, 19, 3)?, b'j')?;
    }
    set_opcode(&mut source, 53, current_profile().input_instruction())?;
    set_opcode(&mut source, 54, b'j')?;
    set_opcode(&mut source, 55, b'j')?;
    set_opcode(&mut source, 56, b'p')?;
    set_opcode(&mut source, 57, b'p')?;
    set_opcode(&mut source, 58, b'p')?;
    set_opcode(&mut source, 59, b'<')?;
    set_opcode(&mut source, 60, b'v')?;
    write(&mut source, 130, 45)?;
    write(&mut source, 131, 125)?;
    validate_source(&source)?;
    Ok(source)
}

// Separate digitwise table, not an invocation of the normative VM primitive.
fn independent_crazy(
    mut data: u32,
    mut accumulator: u32,
) -> Result<u32, String> {
    const TABLE: [[u32; 3]; 3] = [[1, 0, 0], [1, 0, 2], [2, 2, 1]];
    let mut result = 0u32;
    let mut power = 1u32;
    for _ in 0..15u32 {
        let row = usize::try_from(data.checked_rem(3).ok_or("data trit")?)
            .map_err(|error| error.to_string())?;
        let column = usize::try_from(
            accumulator.checked_rem(3).ok_or("accumulator trit")?,
        )
        .map_err(|error| error.to_string())?;
        let digit = at(&at(&TABLE, row)?, column)?;
        result = digit
            .checked_mul(power)
            .and_then(|term| result.checked_add(term))
            .ok_or("crazy result overflow")?;
        data = data.checked_div(3).ok_or("data trit division")?;
        accumulator = accumulator
            .checked_div(3)
            .ok_or("accumulator trit division")?;
        power = power.checked_mul(3).ok_or("crazy trit power overflow")?;
    }
    Ok(result)
}

fn check_classifier_trace(
    trace: &[ProfileStepTrace],
    states: &[u32],
    rotated: u32,
) -> Result<(), String> {
    read_step(trace, 8, b'j', (8, 126))?;
    for (round, &word) in states.iter().take(12).enumerate() {
        read_step(trace, round_start(round, 17, 3)?, b'*', (135, word))?;
        read_step(trace, round_start(round, 18, 3)?, b'j', (136, 7_174_350))?;
        read_step(trace, round_start(round, 19, 3)?, b'j', (7_174_351, 134))?;
    }
    check_eq!(states.len(), 13);
    check_eq!(
        at(trace, 53)?.decoded,
        Some(current_profile().input_instruction())
    );
    for (position, address, operand) in
        [(56, 135, rotated), (57, 136, 7_174_350), (58, 137, 125)]
    {
        read_step(trace, position, b'p', (address, operand))?;
    }
    Ok(())
}

#[test]
fn physical_guest_distinguishes_every_c23_byte_from_signed_eof()
-> Result<(), String> {
    let profile = current_profile();
    let source = executable_eof_classifier_source()?;
    let rotation_states = rotation_states(134, 12)?;
    let rotated = *rotation_states.last().ok_or("missing rotation states")?;
    check_eq!(rotated, 3_618);
    let classify = |word| {
        independent_crazy(
            125,
            independent_crazy(7_174_350, independent_crazy(rotated, word)?)?,
        )
    };
    // Full 257-case proof; five of these cases also execute the real guest.
    for byte in u8::MIN..=u8::MAX {
        check_eq!(classify(u32::from(byte))?, 7_174_223, "byte {byte}");
    }
    check_eq!(classify(profile.eof_word())?, 377);
    check_eq!((output_byte(7_174_223)?, output_byte(377)?), (79, 121));

    for input in [vec![], vec![0], vec![1], vec![0x80], vec![0xff]] {
        let input_word = input
            .first()
            .map_or_else(|| profile.eof_word(), |byte| u32::from(*byte));
        let first = independent_crazy(rotated, input_word)?;
        let second = independent_crazy(7_174_350, first)?;
        let final_word = independent_crazy(125, second)?;
        let mut vm =
            ProfileMachine::from_source(profile, &source, input.clone())
                .map_err(|error| error.to_string())?;
        check_memory(&vm, &[
            (135, 134),
            (136, 7_174_350),
            (137, 125),
            (7_174_351, 134),
        ])?;
        let trace = run_halted(&mut vm, 96, 61)?;
        check_classifier_trace(&trace, &rotation_states, rotated)?;
        check_memory(&vm, &[(135, first), (136, second), (137, final_word)])?;
        check_eq!(vm.output(), &[output_byte(final_word)?]);
        check_eq!(vm.input_consumed(), usize::from(!input.is_empty()));
    }
    Ok(())
}

// The 728 operand of the reduced EOF pair cannot be obtained from a virgin
// loader cell by rotation alone. This source actually performs the missing
// nonlinear write after eleven rotations; the separately required first
// operand and input-dependent branch are not integrated here.
fn synthesized_second_eof_operand_source() -> Result<Vec<u8>, String> {
    const LENGTH: usize = 91;
    let mut source = (0..LENGTH)
        .map(|position| encode(b'o', position))
        .collect::<Result<Vec<_>, _>>()?;
    // j at C=1 sees M[1]=39 and sets D=40. The next j sees the
    // still-unexecuted M[40]=94 and sets D=95.
    write(&mut source, 1, 39)?;
    set_opcode(&mut source, 2, b'j')?;
    // M[95]=7,174,457, M[96]=72, M[97]=7,174,493 from the
    // graphical 44/72 tail. Between rotations, three j instructions
    // follow 96 -> 73 -> 62 -> 95 using fixed source words.
    for round in 0..10 {
        let start = round_start(round, 3, 4)?;
        set_opcode(&mut source, start, b'*')?;
        for position in offset_position(start, 1)?..=offset_position(start, 3)?
        {
            set_opcode(&mut source, position, b'j')?;
        }
    }
    set_opcode(&mut source, 43, b'*')?;
    set_opcode(&mut source, 44, b'o')?;
    set_opcode(&mut source, 45, b'p')?;
    set_opcode(&mut source, 46, b'<')?;
    set_opcode(&mut source, 47, b'v')?;
    // All three reset cells must be physically loader-valid; source[40]
    // is also *executed* as the j of the tenth rotation.
    write(&mut source, 40, 94)?;
    write(&mut source, 62, 94)?;
    write(&mut source, 73, 61)?;
    write(&mut source, 89, 44)?;
    write(&mut source, 90, 72)?;
    validate_source(&source)?;
    Ok(source)
}

fn check_synthesized_trace(
    trace: &[ProfileStepTrace],
    states: &[u32],
) -> Result<(), String> {
    for (position, address, value) in [(1, 1, 39), (2, 40, 94)] {
        read_step(trace, position, b'j', (address, value))?;
    }
    check_eq!(states.len(), 12);
    for (round, &word) in states.iter().take(11).enumerate() {
        read_step(trace, round_start(round, 3, 4)?, b'*', (95, word))?;
    }
    for round in 0..10 {
        let start = round_start(round, 3, 4)?;
        for (offset, address, value) in [(1, 96, 72), (2, 73, 61), (3, 62, 94)]
        {
            read_step(
                trace,
                offset_position(start, offset)?,
                b'j',
                (address, value),
            )?;
        }
    }
    read_step(trace, 45, b'p', (97, 7_174_493))?;
    Ok(())
}

#[test]
fn physical_guest_synthesizes_728_with_rotations_and_crazy()
-> Result<(), String> {
    let profile = current_profile();
    let source = synthesized_second_eof_operand_source()?;
    let states = rotation_states(7_174_457, 11)?;
    let rotated = *states.last().ok_or("missing rotation states")?;
    check_eq!(rotated, 7_174_777);
    check_eq!(independent_crazy(7_174_493, rotated)?, 728);
    for input in [vec![], vec![0], vec![0xff]] {
        let mut vm = ProfileMachine::from_source(profile, &source, input)
            .map_err(|error| error.to_string())?;
        check_memory(&vm, &[(95, 7_174_457), (96, 72), (97, 7_174_493)])?;
        let trace = run_halted(&mut vm, 64, 48)?;
        check_synthesized_trace(&trace, &states)?;
        check_memory(&vm, &[(95, rotated), (97, 728)])?;
        check_eq!(vm.output(), &[216]);
        check_eq!(vm.input_consumed(), 0);
    }
    Ok(())
}

// A single physical N15 guest prepares both operands of the independently
// admitted reduced EOF discriminator. The two writes occur before any input;
// this is not yet a 257-input classifier or a reached conditional jump.
fn joined_eof_operand_source() -> Result<Vec<u8>, String> {
    const LENGTH: usize = 91;
    let mut code = (0..LENGTH)
        .map(|position| encode(b'o', position))
        .collect::<Result<Vec<_>, _>>()?;
    write(&mut code, 1, 39)?; // D=1 -> D=40.
    set_opcode(&mut code, 2, b'j')?; // M[40]=94 -> D=95.
    for round in 0..10 {
        let start = round_start(round, 3, 4)?;
        set_opcode(&mut code, start, b'*')?;
        for position in offset_position(start, 1)?..=offset_position(start, 3)?
        {
            set_opcode(&mut code, position, b'j')?;
        }
    }
    set_opcode(&mut code, 43, b'*')?;
    set_opcode(&mut code, 45, b'p')?; // M[97] becomes 728.
    for position in [48, 49, 50, 52, 53, 54, 64, 68, 69, 70, 71, 72, 73] {
        set_opcode(&mut code, position, b'j')?;
    }
    set_opcode(&mut code, 51, b'*')?; // M[95] rotated once more.
    set_opcode(&mut code, 55, b'p')?; // M[95]: 7,174,561 -> 108.
    set_opcode(&mut code, 62, b'p')?; // M[102]=72 -> 7,174,408.
    set_opcode(&mut code, 63, b'p')?; // M[103]=7,174,493 -> 125.
    set_opcode(&mut code, 79, b'p')?; // M[95]=108 -> 7,174,332.
    set_opcode(&mut code, 80, b'<')?;
    set_opcode(&mut code, 81, b'v')?;
    // Reset chain: untouched M[73]=61 -> M[62]=94 -> D=95;
    // after C62 encrypts M[62]=57, M[58]'s prior encryption to 89
    // gives the alternate D=90 -> D=95 continuation at C68..C78.
    write(&mut code, 40, 94)?;
    write(&mut code, 62, 94)?;
    write(&mut code, 73, 61)?;
    write(&mut code, 89, 44)?;
    write(&mut code, 90, 72)?;
    validate_source(&code)?;
    Ok(code)
}

fn check_joined_trace(trace: &[ProfileStepTrace]) -> Result<(), String> {
    for (position, opcode, address, operand) in [
        (45, b'p', 97, 7_174_493),
        (51, b'*', 95, 7_174_777),
        (55, b'p', 95, 7_174_561),
        (62, b'p', 102, 72),
        (63, b'p', 103, 7_174_493),
        (79, b'p', 95, 108),
    ] {
        read_step(trace, position, opcode, (address, operand))?;
    }
    for (position, address, operand) in [
        (48, 100, 72),
        (49, 73, 61),
        (50, 62, 94),
        (64, 104, 36),
        (68, 40, 57),
        (69, 58, 89),
        (70, 90, 72),
        (71, 73, 61),
        (72, 62, 57),
        (73, 58, 89),
    ] {
        read_step(trace, position, b'j', (address, operand))?;
    }
    Ok(())
}

#[test]
fn physical_guest_prepares_both_eof_operands_in_one_run() -> Result<(), String>
{
    let profile = current_profile();
    let source = joined_eof_operand_source()?;
    let proved =
        admit_c23_eof_control_word_plan(profile, [7_174_332, 728], [728, 485]);
    check!(proved.is_ok(), "257-case scalar plan: {proved:?}");
    for input in [vec![], vec![0], vec![0x80], vec![0xff]] {
        let mut vm = ProfileMachine::from_source(profile, &source, input)
            .map_err(|error| error.to_string())?;
        check_memory(&vm, &[
            (95, 7_174_457),
            (96, 72),
            (97, 7_174_493),
            (98, 36),
            (99, 7_174_493),
            (100, 72),
            (102, 72),
            (103, 7_174_493),
            (104, 36),
        ])?;
        let trace = run_halted(&mut vm, 100, 82)?;
        check_joined_trace(&trace)?;
        check_memory(&vm, &[(95, 7_174_332), (97, 728), (96, 72)])?;
        check_eq!(vm.output(), &[output_byte(7_174_332)?]);
        check_eq!(vm.input_consumed(), 0);
    }
    Ok(())
}
