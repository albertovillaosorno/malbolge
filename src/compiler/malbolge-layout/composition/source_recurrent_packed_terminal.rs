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
//   - Finite factored EOF conversion and actual full-word output receipt.
// - Must-Not:
//   - Authorize publication or substitute for complete source placement.
// - Allows:
//   - Inputs: independently evaluated EOF phi and actual guest trace.
//   - Outputs: authenticated nibble lookup, scratch stores and output.
//   - Side effects: none.
// - Split-When:
//   - Additional physical terminal representations need distinct models.
// - Merge-When:
//   - General terminal source operation placement subsumes this witness.

use std::collections::VecDeque;
use std::iter::once;

use malbolge::{
    ProfileStepTrace, current_profile, decode_profile_instruction,
    profile_crazy, profile_rotate,
};

use super::{
    Effect, Error, ProjectedIo, SourceRecurrentPackedRouteProbe, encode,
    entry_matches, read_matches,
};

const CONSTANT_STRIDE: u32 = 4;
const PLACE: u32 = 2_187;
const LOW_PREFIX: u32 = 78_732;
const HIGH_PREFIX: u32 = 59_049;
const HIGH_CONSTANTS: [u32; 3] = [twos(), 80, 40 + HIGH_PREFIX * 2];
const LOW_CONSTANTS: [u32; 3] = [40, 80, LOW_PREFIX * 2];
// Each constant has its adjacent immutable return word. The last
// return is part of the occupied span as well.
pub(super) const CONSTANT_SPAN: u32 = 6 * CONSTANT_STRIDE + 2;
pub(super) const COPY_SPAN: u32 = 5;
pub(super) const STAGE_SPAN: u32 = 2;
pub(super) const ENTRY_SPAN: u32 = 3;
const OUTPUT_OFFSET: u32 = 68;
// This bounded route has fixed inert padding and exact operation sites.
// An equivalent decoder with different sites needs a different placement.
const TERMINAL_CODE: &[u8; 70] =
    b"j*jpoooojpj*jpoj*jpooj*jpooojj*jpj*jpoooooj*jpooooooj*jpooooooojj*jp<v";

type Dispatch = (u32, u32, u32);

/// Actual source-bound terminal contribution lookups and output.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SourceRecurrentPackedTerminalCheckpoint {
    /// Final independently evaluated checksum byte.
    pub byte: u8,
    /// Number of authenticated fixed terminal seed rotations.
    pub constant_loads: u8,
    /// Actual indirect jump into the contiguous terminal conversion.
    pub entry_index: usize,
    /// Actual first code address of the terminal conversion.
    pub entry_target: u32,
    /// Exact full word before the output instruction.
    pub full_word: u32,
    /// Actual high-nibble contribution table address.
    pub high_address: u32,
    /// Actual low-nibble contribution table address.
    pub low_address: u32,
    /// Actual output instruction trace index.
    pub output_index: usize,
    /// Actual final contribution store trace index.
    pub store_index: usize,
}

type Expected = (u8, u32, u32, Option<u32>, u32);
type Effects = VecDeque<Expected>;

pub(super) struct TerminalTrace {
    dispatches: [Dispatch; 17],
    expected: Effects,
    next_code: Option<u32>,
    receipt: SourceRecurrentPackedTerminalCheckpoint,
}

impl TerminalTrace {
    pub(super) fn new(
        geometry: &SourceRecurrentPackedRouteProbe,
        left: u32,
        event: ProjectedIo,
    ) -> Result<Self, Error> {
        let byte = event.state.ok_or(Error::InvalidStateBinding)?.value;
        let high = high_address(byte >> 4u32);
        let low = low_address(byte & 15);
        let full_word = high_contribution(byte >> 4u32)
            .saturating_add(u32::from(byte & 15));
        let mut expected = Effects::new();
        let high_stage = high_effects(&mut expected, geometry, (left, byte));
        let result =
            low_effects(&mut expected, geometry, (left, byte), high_stage);
        if result != full_word || full_word.rem_euclid(256) != u32::from(byte) {
            return Err(Error::InvalidTransitionBinding);
        }
        Ok(Self {
            dispatches: dispatches(geometry, left),
            expected,
            next_code: None,
            receipt: SourceRecurrentPackedTerminalCheckpoint {
                byte,
                constant_loads: 0,
                entry_index: 0,
                entry_target: 0,
                full_word,
                high_address: high,
                low_address: low,
                output_index: 0,
                store_index: 0,
            },
        })
    }

    pub(super) fn observe(
        &mut self,
        geometry: &SourceRecurrentPackedRouteProbe,
        step: &ProfileStepTrace,
        index: usize,
    ) -> Result<(), Error> {
        let Some(code) = self.next_code else {
            if step.before.registers.code_pointer != geometry.eof_entry
                || !entry_matches(
                    step,
                    geometry.eof_route.saturating_add(1),
                    geometry.output_entry,
                )
            {
                return Err(Error::GuestTransitionMismatch);
            }
            self.receipt.entry_index = index;
            self.receipt.entry_target = step.after.registers.code_pointer;
            self.next_code = Some(geometry.output_entry);
            return Ok(());
        };
        if code >= geometry.output_address
            || step.before.registers.code_pointer != code
            || step.after.registers.code_pointer != code.saturating_add(1)
            || step.decoded != opcode_at(geometry, code)
        {
            return Err(Error::GuestTransitionMismatch);
        }
        self.next_code = Some(code.saturating_add(1));
        let next = *self
            .expected
            .front()
            .ok_or(Error::GuestTransitionMismatch)?;
        if !matches_effect(step, next) {
            return if self.preparation_matches(geometry, step, next.1) {
                Ok(())
            } else {
                Err(Error::GuestTransitionMismatch)
            };
        }
        let _: Expected = self
            .expected
            .pop_front()
            .ok_or(Error::GuestTransitionMismatch)?;
        if constant_words(geometry.output_constants)
            .any(|(address, _)| address == next.1)
        {
            self.receipt.constant_loads =
                self.receipt.constant_loads.saturating_add(1);
        }
        if self.expected.is_empty() {
            self.receipt.store_index = index;
        }
        Ok(())
    }

    pub(super) fn output(
        &mut self,
        geometry: &SourceRecurrentPackedRouteProbe,
        step: &ProfileStepTrace,
        (event, index): (ProjectedIo, usize),
    ) -> Result<SourceRecurrentPackedTerminalCheckpoint, Error> {
        if !self.expected.is_empty()
            || self.next_code != Some(geometry.output_address)
            || self.receipt.store_index.saturating_add(1) != index
            || event.effect != Effect::Output(self.receipt.byte)
            || step.before.registers.code_pointer != geometry.output_address
            || step.before.registers.accumulator != self.receipt.full_word
        {
            return Err(Error::GuestTransitionMismatch);
        }
        self.receipt.output_index = index;
        Ok(self.receipt)
    }

    fn preparation_matches(
        &self,
        geometry: &SourceRecurrentPackedRouteProbe,
        step: &ProfileStepTrace,
        next: u32,
    ) -> bool {
        if step.decoded == Some(b'o') {
            return true;
        }
        let Some(offset) = step
            .before
            .registers
            .code_pointer
            .checked_sub(geometry.output_entry)
        else {
            return false;
        };
        self.dispatches.iter().any(|&(site, address, target)| {
            site == offset
                && target == next
                && read_matches(step, b'j', address, target.saturating_sub(1))
                && step.after.registers.data_pointer == target
        })
    }
}

fn opcode_at(
    route: &SourceRecurrentPackedRouteProbe,
    address: u32,
) -> Option<u8> {
    let offset =
        usize::try_from(address.checked_sub(route.output_entry)?).ok()?;
    TERMINAL_CODE.get(offset).copied()
}

// The source-loaded terminal envelope has no role as scratch or code
// before the admitted EOF entry. The final halt belongs to the same span.
pub(super) fn code_access_matches(
    route: &SourceRecurrentPackedRouteProbe,
    step: &ProfileStepTrace,
    active: bool,
) -> bool {
    let code = |address| opcode_at(route, address).is_some();
    let data = step
        .memory_reads
        .data
        .is_some_and(|read| code(read.address))
        || step
            .memory_delta
            .data
            .is_some_and(|write| code(write.address));
    let execution = code(step.before.registers.code_pointer)
        || step
            .memory_reads
            .encryption
            .is_some_and(|read| code(read.address))
        || step
            .memory_delta
            .encryption
            .is_some_and(|write| code(write.address));
    !data && (active || !execution)
}

pub(super) fn validate_code(
    route: &SourceRecurrentPackedRouteProbe,
    source: &[u8],
) -> Result<(), Error> {
    let invalid = Error::InvalidTransitionBinding;
    if route.output_entry.checked_add(OUTPUT_OFFSET)
        != Some(route.output_address)
    {
        return Err(invalid);
    }
    let start =
        usize::try_from(route.output_entry).map_err(|_error| invalid)?;
    let end = start.checked_add(TERMINAL_CODE.len()).ok_or(invalid)?;
    let envelope = source.get(start..end).ok_or(invalid)?;
    for (address, (&cell, &opcode)) in
        (route.output_entry..).zip(envelope.iter().zip(TERMINAL_CODE))
    {
        if decode_profile_instruction(u32::from(cell), address) != Some(opcode)
        {
            return Err(invalid);
        }
    }
    Ok(())
}

// Static dispatches are separate from the four dynamically selected
// lookup jumps. Each triple gives the exact code offset, physical tape
// address and next operand, without reading the candidate's word plan.
fn dispatches(
    route: &SourceRecurrentPackedRouteProbe,
    left: u32,
) -> [Dispatch; 17] {
    let constant = |index: u32| {
        route
            .output_constants
            .saturating_add(index.saturating_mul(CONSTANT_STRIDE))
    };
    let returned = |index| constant(index).saturating_add(1);
    let copy = route.output_copy_word;
    [
        (0, route.eof_route.saturating_add(2), constant(0)),
        (2, returned(0), left),
        (8, left.saturating_add(5), copy),
        (10, copy.saturating_add(1), constant(1)),
        (12, returned(1), copy),
        (15, copy.saturating_add(2), constant(2)),
        (17, returned(2), copy),
        (21, copy.saturating_add(3), constant(3)),
        (23, returned(3), copy),
        (28, copy.saturating_add(4), copy),
        (33, route.output_stage_word.saturating_add(1), constant(4)),
        (35, returned(4), left),
        (42, left.saturating_add(6), constant(5)),
        (44, returned(5), left),
        (52, left.saturating_add(7), constant(6)),
        (54, returned(6), left),
        (63, left.saturating_add(8), left),
    ]
}

pub(super) fn relocation_words(
    route: &SourceRecurrentPackedRouteProbe,
    left: u32,
) -> impl Iterator<Item = (u32, u32)> {
    dispatches(route, left)
        .into_iter()
        .map(|(_, address, target)| (address, target.saturating_sub(1)))
}

fn constant(effects: &mut Effects, base: u32, index: u32, value: u32) -> u32 {
    let address = base.saturating_add(index.saturating_mul(CONSTANT_STRIDE));
    effects.push_back((b'*', address, inverse_rotation(value), None, value));
    value
}

pub(super) fn constant_words(base: u32) -> impl Iterator<Item = (u32, u32)> {
    once(0)
        .chain(HIGH_CONSTANTS)
        .chain(LOW_CONSTANTS)
        .zip(0..7u32)
        .map(move |(value, index)| {
            (
                base.saturating_add(index.saturating_mul(CONSTANT_STRIDE)),
                inverse_rotation(value),
            )
        })
}

fn crazy(data: u32, accumulator: u32) -> u32 {
    profile_crazy(data, accumulator, current_profile().word_trits())
}

fn fold(
    effects: &mut Effects,
    (address, before, accumulator): (u32, u32, u32),
) -> u32 {
    let after = crazy(before, accumulator);
    effects.push_back((b'p', address, before, Some(accumulator), after));
    after
}

fn high_address(nibble: u8) -> u32 {
    let digits = encode(nibble << 4u32).rem_euclid(81).saturating_sub(40);
    ones()
        .saturating_sub(40)
        .saturating_add(HIGH_PREFIX)
        .saturating_add(1)
        .saturating_add(digits.saturating_mul(2))
}

fn high_contribution(nibble: u8) -> u32 {
    PLACE.saturating_mul(
        u32::from(nibble)
            .saturating_mul(16)
            .saturating_mul(35)
            .rem_euclid(256),
    )
}

fn high_seed(nibble: u8) -> u32 {
    crazy(
        ones(),
        crazy(high_contribution(nibble), twos())
            .saturating_add((PLACE - 1).div_euclid(2)),
    )
}

fn high_effects(
    effects: &mut Effects,
    geometry: &SourceRecurrentPackedRouteProbe,
    (left, byte): (u32, u8),
) -> u32 {
    let zero = constant(effects, geometry.output_constants, 0, 0);
    let copied = fold(effects, (left, encode(byte), zero));
    let copy = geometry.output_copy_word;
    let mut value = fold(effects, (copy, ones(), copied));
    for (index, seed_value) in (1..4u32).zip(HIGH_CONSTANTS) {
        let seed =
            constant(effects, geometry.output_constants, index, seed_value);
        value = fold(effects, (copy, value, seed));
    }
    let high = high_address(byte >> 4u32);
    let seed = high_seed(byte >> 4u32);
    lookup(
        effects,
        (copy, value, high),
        (geometry.output_stage_word, ones(), seed),
    )
}

const fn inverse_rotation(value: u32) -> u32 {
    let modulus = current_profile().memory_words();
    value
        .saturating_mul(3)
        .rem_euclid(modulus)
        .saturating_add(value.div_euclid(modulus.div_euclid(3)))
}

fn lookup(
    effects: &mut Effects,
    (pointer, value, table): (u32, u32, u32),
    (stage, before, seed): (u32, u32, u32),
) -> u32 {
    effects.push_back((b'j', pointer, value, None, table));
    let inverse = inverse_rotation(seed);
    effects.push_back((
        b'*',
        table,
        inverse,
        None,
        profile_rotate(inverse, current_profile().memory_words()),
    ));
    effects.push_back((
        b'j',
        table.saturating_add(1),
        stage.saturating_sub(1),
        None,
        stage,
    ));
    fold(effects, (stage, before, seed))
}

fn low_address(nibble: u8) -> u32 {
    encode(nibble).saturating_add(LOW_PREFIX).saturating_add(1)
}

fn low_seed(nibble: u8) -> u32 {
    twos()
        .saturating_sub(PLACE.saturating_sub(1))
        .saturating_add(crazy(ones(), u32::from(nibble)).rem_euclid(PLACE))
}

fn low_effects(
    effects: &mut Effects,
    geometry: &SourceRecurrentPackedRouteProbe,
    (left, byte): (u32, u8),
    high_stage: u32,
) -> u32 {
    let mut value = encode(byte);
    for (index, seed_value) in (4..7u32).zip(LOW_CONSTANTS) {
        let seed =
            constant(effects, geometry.output_constants, index, seed_value);
        value = fold(effects, (left, value, seed));
    }
    let low = byte & 15;
    let seed = low_seed(low);
    lookup(
        effects,
        (left, value, low_address(low)),
        (geometry.output_stage_word, high_stage, seed),
    )
}

fn matches_effect(
    step: &ProfileStepTrace,
    (opcode, address, before, accumulator, after): Expected,
) -> bool {
    read_matches(step, opcode, address, before)
        && if opcode == b'j' {
            step.after.registers.data_pointer == after
        } else {
            accumulator
                .is_none_or(|value| step.before.registers.accumulator == value)
                && step.after.registers.accumulator == after
        }
}

const fn ones() -> u32 {
    twos().div_euclid(2)
}

// The first word of each terminal pair is consumed by one rotation at EOF;
// the adjacent continuation is immutable.
pub(super) fn table_words(
    stage: u32,
) -> impl Iterator<Item = (u32, u32, bool)> {
    (0..16u8).flat_map(move |nibble| {
        [
            (
                high_address(nibble),
                inverse_rotation(high_seed(nibble)),
                true,
            ),
            (
                high_address(nibble).saturating_add(1),
                stage.saturating_sub(1),
                false,
            ),
            (
                low_address(nibble),
                inverse_rotation(low_seed(nibble)),
                true,
            ),
            (
                low_address(nibble).saturating_add(1),
                stage.saturating_sub(1),
                false,
            ),
        ]
    })
}

pub(super) fn table_addresses() -> impl Iterator<Item = u32> {
    (0..16u8).flat_map(|nibble| {
        let high = high_address(nibble);
        let low = low_address(nibble);
        [high, high.saturating_add(1), low, low.saturating_add(1)]
    })
}

const fn twos() -> u32 {
    current_profile().eof_word()
}
