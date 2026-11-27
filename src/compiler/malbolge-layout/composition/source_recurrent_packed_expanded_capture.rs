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
//   - Two-cycle expanded fold envelopes and their physical return.
// - Must-Not:
//   - Authorize publication or prescribe a preparation synthesis algorithm.
// - Allows:
//   - Inputs: loaded source geometry and authenticated VM accesses.
//   - Outputs: authenticated expanded restoration and route continuations.
//   - Side effects: none.
// - Split-When:
//   - Other input envelope shapes require different restoration contracts.
// - Merge-When:
//   - General source-frame control admission covers these transitions.

use malbolge::{
    ProfileStepTrace, decode_profile_instruction, encrypt_profile_cell,
};

use super::{
    Error, SourceAccessTrace, SourceRecurrentPackedRouteProbe, entry_matches,
    jump_matches,
};

const DISTANCE: u32 = 18;
const CAPTURE_TAIL: u32 = 2;

type Span = (u32, u32);

#[derive(Clone, Copy)]
pub(super) struct ExpandedEnvelope {
    entry: u32,
    operand: u32,
    shape: (u32, u32, u8),
}

impl ExpandedEnvelope {
    pub(super) fn check_boundary(
        self,
        shadow: &SourceAccessTrace,
    ) -> Result<(), Error> {
        check_code(self.entry, self.shape, shadow)
    }

    const fn last(self) -> u32 {
        self.shape.0.saturating_add(self.shape.1).saturating_add(1)
    }

    pub(super) const fn new(entry: u32, operand: u32, tail: u32) -> Self {
        Self::with_shape(entry, operand, (DISTANCE, tail, b'p'))
    }

    pub(super) const fn operation(self) -> u32 {
        self.entry.saturating_add(self.shape.0)
    }

    const fn return_offset(self) -> u32 {
        self.shape
            .0
            .saturating_add(self.shape.1.saturating_mul(2))
            .saturating_add(3)
    }

    pub(super) fn spans(self) -> Result<[Span; 2], Error> {
        Ok([
            (
                self.entry
                    .checked_sub(1)
                    .ok_or(Error::InvalidTransitionBinding)?,
                self.last().saturating_add(2),
            ),
            (
                self.operand
                    .checked_sub(self.shape.0)
                    .ok_or(Error::InvalidTransitionBinding)?,
                self.shape
                    .0
                    .saturating_add(self.return_offset())
                    .saturating_add(1),
            ),
        ])
    }

    pub(super) const fn with_shape(
        entry: u32,
        operand: u32,
        shape: (u32, u32, u8),
    ) -> Self {
        Self { entry, operand, shape }
    }
}

#[derive(Clone, Copy)]
enum Phase {
    Jump,
    JumpReturn,
    Padding,
    Restore,
    Return,
}

pub(super) struct ExpandedReturn {
    phase: Phase,
}

impl ExpandedReturn {
    pub(super) const fn new(tail: u32) -> Self {
        let phase = if tail == 0 {
            Phase::Return
        } else {
            Phase::Padding
        };
        Self { phase }
    }

    pub(super) fn observe(
        &mut self,
        envelope: ExpandedEnvelope,
        (jump, tape): (u32, u32),
        (step, shadow): (&ProfileStepTrace, &SourceAccessTrace),
    ) -> Result<bool, Error> {
        let site = step.before.registers.code_pointer;
        let operand = step.before.registers.data_pointer;
        match self.phase {
            Phase::Padding => {
                let offset = site.saturating_sub(envelope.operation());
                if !(1..=envelope.shape.1).contains(&offset)
                    || operand != envelope.operand.saturating_add(offset)
                    || !step.decoded.is_some_and(inert)
                {
                    return Err(Error::GuestTransitionMismatch);
                }
                if offset == envelope.shape.1 {
                    self.phase = Phase::Return;
                }
            },
            Phase::Return => {
                if site != envelope.entry.saturating_add(envelope.last())
                    || !entry_matches(
                        step,
                        envelope
                            .operand
                            .saturating_add(envelope.shape.1)
                            .saturating_add(1),
                        envelope.entry.saturating_add(1),
                    )
                {
                    return Err(Error::GuestTransitionMismatch);
                }
                self.phase = Phase::Restore;
            },
            Phase::Restore => self.restore(envelope, jump, (step, shadow))?,
            Phase::Jump | Phase::JumpReturn => {
                return self.transfer(envelope, (jump, tape), step);
            },
        }
        Ok(false)
    }

    fn restore(
        &mut self,
        envelope: ExpandedEnvelope,
        jump: u32,
        (step, shadow): (&ProfileStepTrace, &SourceAccessTrace),
    ) -> Result<(), Error> {
        let offset = step
            .before
            .registers
            .code_pointer
            .saturating_sub(envelope.entry);
        if !(1..=envelope.last()).contains(&offset)
            || step.before.registers.data_pointer
                != envelope
                    .operand
                    .saturating_add(envelope.shape.1)
                    .saturating_add(1)
                    .saturating_add(offset)
        {
            return Err(Error::GuestTransitionMismatch);
        }
        if offset == envelope.last() {
            if !entry_matches(
                step,
                envelope
                    .operand
                    .saturating_add(envelope.return_offset().saturating_sub(1)),
                jump,
            ) {
                return Err(Error::GuestTransitionMismatch);
            }
            envelope.check_boundary(shadow)?;
            self.phase = Phase::Jump;
        } else if !step.decoded.is_some_and(inert) {
            return Err(Error::GuestTransitionMismatch);
        }
        Ok(())
    }

    fn transfer(
        &mut self,
        envelope: ExpandedEnvelope,
        (jump, tape): (u32, u32),
        step: &ProfileStepTrace,
    ) -> Result<bool, Error> {
        let (site, valid) = match self.phase {
            Phase::Jump => (
                jump,
                jump_matches(
                    step,
                    envelope.operand.saturating_add(envelope.return_offset()),
                    tape,
                ),
            ),
            Phase::JumpReturn => (
                jump.saturating_add(1),
                entry_matches(step, tape, jump.saturating_add(1)),
            ),
            Phase::Padding | Phase::Restore | Phase::Return => {
                return Err(Error::GuestTransitionMismatch);
            },
        };
        if step.before.registers.code_pointer != site || !valid {
            return Err(Error::GuestTransitionMismatch);
        }
        let finished = matches!(self.phase, Phase::JumpReturn);
        self.phase = Phase::JumpReturn;
        Ok(finished)
    }
}

pub(super) struct ExpandedCapture {
    expanded: Option<ExpandedReturn>,
}

impl ExpandedCapture {
    pub(super) const fn new() -> Self {
        Self {
            expanded: Some(ExpandedReturn::new(CAPTURE_TAIL)),
        }
    }

    pub(super) fn observe(
        &mut self,
        route: &SourceRecurrentPackedRouteProbe,
        step: &ProfileStepTrace,
        shadow: &SourceAccessTrace,
    ) -> Result<bool, Error> {
        let jump = route.eof_jump_address;
        let tape = route.capture_restore_tape;
        if let Some(expanded) = &mut self.expanded {
            if expanded.observe(
                capture_envelope(route)?,
                (jump, tape.saturating_sub(1)),
                (step, shadow),
            )? {
                self.expanded = None;
            }
            return Ok(false);
        }
        if step.before.registers.code_pointer != jump.saturating_add(1)
            || !entry_matches(step, tape, route.zero_rotate_address)
        {
            return Err(Error::GuestTransitionMismatch);
        }
        Ok(true)
    }
}

fn capture_envelope(
    route: &SourceRecurrentPackedRouteProbe,
) -> Result<ExpandedEnvelope, Error> {
    let entry = route
        .expanded_capture_entry
        .ok_or(Error::InvalidTransitionBinding)?;
    Ok(ExpandedEnvelope::new(
        entry,
        route.capture_word,
        CAPTURE_TAIL,
    ))
}

fn inert(op: u8) -> bool {
    !b"ji*p/<v".contains(&op)
}

pub(super) fn check_code(
    entry: u32,
    (distance, tail, opcode): (u32, u32, u8),
    shadow: &SourceAccessTrace,
) -> Result<(), Error> {
    let last = distance.saturating_add(tail).saturating_add(1);
    for offset in 0..=last {
        let address = entry.saturating_add(offset);
        let word = shadow.word(address)?;
        let valid = match offset {
            0 => active_pair(word, address, b'j'),
            operation if operation == distance => {
                active_pair(word, address, opcode)
            },
            indirect if indirect == last => {
                decode_profile_instruction(word, address) == Some(b'i')
            },
            _ => inert_orbit(word, address),
        };
        if !valid {
            return Err(Error::GuestTransitionMismatch);
        }
    }
    Ok(())
}

fn active_pair(word: u32, address: u32, opcode: u8) -> bool {
    decode_profile_instruction(word, address) == Some(opcode)
        && encrypt_profile_cell(word).is_some_and(|dirty| {
            decode_profile_instruction(dirty, address).is_some_and(inert)
                && encrypt_profile_cell(dirty) == Some(word)
        })
}

fn inert_orbit(word: u32, address: u32) -> bool {
    let mut cell = word;
    for _ in 0..94u32 {
        if !decode_profile_instruction(cell, address).is_some_and(inert) {
            return false;
        }
        let Some(next) = encrypt_profile_cell(cell) else {
            return false;
        };
        if next == word {
            return true;
        }
        cell = next;
    }
    false
}

pub(super) fn check_boundary(
    route: &SourceRecurrentPackedRouteProbe,
    shadow: &SourceAccessTrace,
) -> Result<(), Error> {
    capture_envelope(route)?.check_boundary(shadow)
}

pub(super) fn spans(
    route: &SourceRecurrentPackedRouteProbe,
    entry: u32,
) -> Result<[Span; 2], Error> {
    if route.capture_address.checked_sub(entry) != Some(DISTANCE)
        || route
            .capture_restore_tape
            .checked_sub(route.capture_entry_tape)
            != Some(3)
    {
        return Err(Error::InvalidTransitionBinding);
    }
    capture_envelope(route)?.spans()
}
