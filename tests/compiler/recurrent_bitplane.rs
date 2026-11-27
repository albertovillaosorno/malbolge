// Copyright:
//   - Copyright © 2026 Alberto Villa Osorno.
// SPDX-License-Identifier:
//   - Apache-2.0
// Confidential:
//   - false
// License-File:
//   - LICENSE
// Boundary-Contract:
// - Owns:
//   - Physical packed-binary checksum arithmetic experiments.
// - Must-Not:
//   - Authorize source publication or replace the canonical guest.
// - Allows:
//   - Inputs: bounded byte pairs and current profile.
//   - Outputs: actual guest arithmetic and independently checked words.
//   - Side effects: isolated VM execution.
// - Split-When:
//   - Recurrent input and EOF integration requires a distinct witness.
// - Merge-When:
//   - An admitted compact physical checksum replaces this experiment.

#[path = "recurrent_bitplane_loop.rs"]
mod recurrent_loop;

use malbolge::{ProfileMachine, RunOutcome, Termination, current_profile};

use super::super::super::super::LinearOpcode;
use super::super::super::{Emitter, after_store};
use super::super::{
    ANCHOR_START, NEAR_ONES, NEAR_TWOS, NEAR_ZERO, go_anchored, initialize,
};
use super::{ALL_ONES, BOUNDS, BuildError, Words, bootstrap, insert};

const LEFT_WORD: u32 = 7_175_001;
const RIGHT_WORD: u32 = LEFT_WORD + 2;
const MASK: u32 = RIGHT_WORD + 2;
const ANCHORS: [(u32, u32); 1] = [(ANCHOR_START, LEFT_WORD)];
const SOURCE_CELLS: usize = 115_024;
const STEP_LIMIT: usize = 100_000;

type ArithmeticSource = (Vec<u8>, usize);

// False and true are trits one and two. Reverse the eight binary
// positions so the native right rotation advances a binary carry.
fn packed(value: u8) -> u32 {
    (0..8u32).fold(ALL_ONES, |word, bit| {
        word.saturating_add(
            u32::from((value >> bit) & 1)
                .saturating_mul(3u32.pow(7u32.saturating_sub(bit))),
        )
    })
}

fn access(
    emitter: &mut Emitter<'_>,
    address: u32,
    opcode: LinearOpcode,
) -> Result<(), BuildError> {
    if address < LEFT_WORD {
        emitter.go(address)?;
    } else {
        go_anchored(emitter, address, &ANCHORS)?;
    }
    let _site = emitter.linear(opcode)?;
    after_store(emitter)
}

fn load(emitter: &mut Emitter<'_>, address: u32) -> Result<(), BuildError> {
    access(emitter, address, LinearOpcode::RotateData)
}

fn fold(emitter: &mut Emitter<'_>, address: u32) -> Result<(), BuildError> {
    access(emitter, address, LinearOpcode::CrazyData)
}

// Destructively produce XOR in LEFT_WORD and AND in RIGHT_WORD without a table.
fn half_adder(emitter: &mut Emitter<'_>) -> Result<(), BuildError> {
    load(emitter, NEAR_ONES)?;
    fold(emitter, RIGHT_WORD)?;
    fold(emitter, LEFT_WORD)?;
    fold(emitter, RIGHT_WORD)?;
    load(emitter, NEAR_ZERO)?;
    fold(emitter, RIGHT_WORD)
}

fn carry(emitter: &mut Emitter<'_>) -> Result<(), BuildError> {
    load(emitter, RIGHT_WORD)?;
    // AND the rotated carry with the active eight-trit mask.
    load(emitter, NEAR_ZERO)?;
    fold(emitter, MASK)?;
    fold(emitter, RIGHT_WORD)?;
    load(emitter, NEAR_TWOS)?;
    fold(emitter, RIGHT_WORD)?;
    load(emitter, NEAR_ZERO)?;
    fold(emitter, RIGHT_WORD)
}

fn arithmetic_source(
    left: u8,
    right: u8,
    addition: bool,
) -> Result<ArithmeticSource, BuildError> {
    let mut emitter = bootstrap(current_profile(), SOURCE_CELLS, BOUNDS)?;
    let mut words = Words::new();
    for (address, value) in [
        (LEFT_WORD, packed(left)),
        (RIGHT_WORD, packed(right)),
        (MASK, packed(u8::MAX)),
    ] {
        insert(&mut words, address, value)?;
    }
    initialize(&mut emitter, &words, &ANCHORS, 4)?;
    load(&mut emitter, NEAR_ZERO)?;
    fold(&mut emitter, NEAR_ONES)?;
    if addition {
        for _ in 0..8u32 {
            half_adder(&mut emitter)?;
            carry(&mut emitter)?;
        }
    } else {
        half_adder(&mut emitter)?;
    }
    let _halt = emitter.linear(LinearOpcode::Halt)?;
    // Seven source cells in the bootstrap are not executed.
    let steps = emitter.source.len().checked_sub(7).ok_or(super::LAYOUT)?;
    Ok((emitter.finish()?, steps))
}

fn check(left: u8, right: u8, addition: bool) -> Result<(), String> {
    let (source, steps) = arithmetic_source(left, right, addition)
        .map_err(|error| format!("build {left}, {right}: {error:?}"))?;
    let mut vm =
        ProfileMachine::from_source(current_profile(), &source, Vec::new())
            .map_err(|error| error.to_string())?;
    let outcome = vm.run(STEP_LIMIT).map_err(|error| error.to_string())?;
    if !matches!(outcome, RunOutcome::Terminated {
        reason: Termination::HaltInstruction,
        steps: actual,
    } if actual == steps)
    {
        return Err(format!("unexpected outcome: {outcome:?}; {steps}"));
    }
    if vm.input_consumed() != 0 || !vm.output().is_empty() {
        return Err("arithmetic unexpectedly performed I/O".into());
    }
    let expected = if addition {
        [packed(left.wrapping_add(right)), ALL_ONES]
    } else {
        [packed(left ^ right), packed(left & right)]
    };
    for (address, value) in [LEFT_WORD, RIGHT_WORD].into_iter().zip(expected) {
        let actual =
            vm.memory_word(address).map_err(|error| error.to_string())?;
        if actual != value {
            return Err(format!(
                "{left} {right}: M{address}={actual}, expected {value}"
            ));
        }
    }
    Ok(())
}

#[test]
fn recurrent_bitplane_half_adder() -> Result<(), String> {
    check(0b0011_0011, 0b0101_0101, false)
}

#[test]
fn recurrent_bitplane_addition() -> Result<(), String> {
    for (left, right) in [
        (0, 0),
        (0, 255),
        (255, 1),
        (128, 128),
        (127, 1),
        (85, 170),
        (193, 93),
    ] {
        check(left, right, true)?;
    }
    Ok(())
}
