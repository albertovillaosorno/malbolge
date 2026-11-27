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
//   - Exact joined input return and restored input envelope placement.
// - Must-Not:
//   - Authorize publication or prescribe a preparation synthesis algorithm.
// - Allows:
//   - Inputs: loaded source geometry and authenticated VM accesses.
//   - Outputs: confined physical input preparation and capture entry evidence.
//   - Side effects: none.
// - Split-When:
//   - Other input envelope shapes require different restoration contracts.
// - Merge-When:
//   - General source-frame control admission covers these transitions.

use malbolge::{
    ProfileStepTrace, decode_profile_instruction, encrypt_profile_cell,
};

use super::{
    Error, SourceAccessTrace, SourceRecurrentPackedProbe,
    SourceRecurrentPackedRouteProbe, entry_matches, jump_matches,
};

// Independently bound restoration replay, not the producer's jump search.
const MAX_RESTORE_WORDS: u32 = 4096;

#[derive(Clone, Copy)]
pub(super) struct Envelope<const WIDTH: usize> {
    address: u32,
    original: [u8; WIDTH],
}

pub(super) type InputEnvelope = Envelope<4>;

#[derive(Clone, Copy)]
enum Phase {
    Capture,
    Enter,
    Restore,
    Return,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum InputEntry {
    Entered,
    Idle,
    Relocated,
}

impl InputEntry {
    pub(super) fn observe(
        self,
        envelope: InputEnvelope,
        route: &SourceRecurrentPackedRouteProbe,
        step: &ProfileStepTrace,
    ) -> Self {
        let entry = envelope.address.saturating_sub(1);
        if entry_matches(step, route.input_route.saturating_add(1), entry) {
            Self::Entered
        } else if self == Self::Entered
            && step.before.registers.code_pointer == entry
            && jump_matches(
                step,
                route.input_route.saturating_add(2),
                route.input_word,
            )
            && step.after.registers.code_pointer == envelope.address
        {
            Self::Relocated
        } else {
            Self::Idle
        }
    }
}

pub(super) struct InputPrefix {
    envelope: InputEnvelope,
    phase: Phase,
}

impl InputEnvelope {
    pub(super) const fn begin(
        self,
        route: &SourceRecurrentPackedRouteProbe,
        step: &ProfileStepTrace,
    ) -> Result<InputPrefix, Error> {
        if step.before.registers.code_pointer != self.address
            || step.before.registers.data_pointer != route.input_word
        {
            return Err(Error::GuestTransitionMismatch);
        }
        Ok(InputPrefix {
            envelope: self,
            phase: Phase::Return,
        })
    }

    pub(super) fn check_boundary(
        self,
        capture: Option<Envelope<6>>,
        route: &SourceRecurrentPackedRouteProbe,
        shadow: &SourceAccessTrace,
    ) -> Result<(), Error> {
        self.check_input_code(shadow)?;
        let entry = self.address.saturating_sub(1);
        let input_start = route.input_route.saturating_add(3);
        check_words(shadow, &[
            (route.input_route.saturating_add(1), entry.saturating_sub(1)),
            (
                route.input_route.saturating_add(2),
                route.input_word.saturating_sub(1),
            ),
            (
                route.input_word.saturating_add(1),
                input_start.saturating_sub(1),
            ),
        ])?;
        self.check_tape(shadow, (input_start, route.capture_entry_tape))?;
        check_capture(capture, route, shadow)?;
        check_selector(route, shadow)
    }

    fn check_input_code(self, shadow: &SourceAccessTrace) -> Result<(), Error> {
        // The input relocation has just executed. No other cell of the
        // input envelope may have changed before the actual read.
        let entry = self.address.saturating_sub(1);
        for (offset, original) in (0u32..).zip(self.original) {
            let expected = if offset == 0 {
                encrypted(u32::from(original))?
            } else {
                u32::from(original)
            };
            if shadow.word(entry.saturating_add(offset))? != expected {
                return Err(Error::GuestTransitionMismatch);
            }
        }
        Ok(())
    }
}

impl<const WIDTH: usize> Envelope<WIDTH> {
    pub(super) fn check_restored(
        &self,
        shadow: &SourceAccessTrace,
    ) -> Result<(), Error> {
        for (address, original) in
            (self.address.saturating_sub(1)..).zip(self.original)
        {
            if shadow.word(address)? != u32::from(original) {
                return Err(Error::GuestTransitionMismatch);
            }
        }
        Ok(())
    }

    // Re-derive the encryption effects of the planned suffix jumps from
    // the loaded code. A jump encrypts its target without fetching it;
    // every subsequently fetched cell before the indirect must be inert.
    // The final indirect exits on the separately checked continuation.
    fn check_tape(
        &self,
        shadow: &SourceAccessTrace,
        (start, end): (u32, u32),
    ) -> Result<(), Error> {
        let width = end
            .checked_sub(start)
            .ok_or(Error::InvalidTransitionBinding)?;
        if !(1..=MAX_RESTORE_WORDS).contains(&width) {
            return Err(Error::InvalidTransitionBinding);
        }
        let code = self.address.saturating_sub(1);
        let clean = self.original.map(u32::from);
        let mut dirty = clean;
        let (_, active) = dirty
            .split_last_mut()
            .ok_or(Error::InvalidTransitionBinding)?;
        for word in &mut *active {
            *word = encrypted(*word)?;
        }
        let mut cursor = start;
        while cursor < end {
            let target = shadow.word(cursor)?;
            let offset = target
                .checked_sub(code)
                .and_then(|value| usize::try_from(value).ok())
                .ok_or(Error::GuestTransitionMismatch)?;
            let suffix = active
                .get_mut(offset..)
                .filter(|words| !words.is_empty())
                .ok_or(Error::GuestTransitionMismatch)?;
            encrypt_suffix(suffix, target)?;
            cursor = cursor
                .checked_add(
                    u32::try_from(suffix.len())
                        .map_err(|_error| Error::InvalidTransitionBinding)?,
                )
                .ok_or(Error::GuestTransitionMismatch)?;
        }
        if cursor != end || dirty != clean {
            return Err(Error::GuestTransitionMismatch);
        }
        Ok(())
    }

    pub(super) fn new(
        state: &SourceRecurrentPackedProbe<'_>,
        address: u32,
    ) -> Result<Self, Error> {
        let start = usize::try_from(address)
            .ok()
            .and_then(|offset| offset.checked_sub(1))
            .ok_or(Error::InvalidTransitionBinding)?;
        let original = state
            .io
            .physical_source
            .get(start..start.saturating_add(WIDTH))
            .and_then(|bytes| bytes.try_into().ok())
            .ok_or(Error::InvalidTransitionBinding)?;
        Ok(Self { address, original })
    }
}

impl InputPrefix {
    fn enter(
        &mut self,
        route: &SourceRecurrentPackedRouteProbe,
        step: &ProfileStepTrace,
    ) -> Result<(), Error> {
        let entry = route.capture_entry();
        let distance = route.capture_address.saturating_sub(entry);
        if step.before.registers.code_pointer != entry
            || !jump_matches(
                step,
                route.capture_entry_tape.saturating_add(1),
                route
                    .capture_word
                    .saturating_sub(distance)
                    .saturating_add(1),
            )
        {
            return Err(Error::GuestGuardMismatch);
        }
        self.phase = Phase::Capture;
        Ok(())
    }

    pub(super) fn observe(
        &mut self,
        route: &SourceRecurrentPackedRouteProbe,
        step: &ProfileStepTrace,
        shadow: &SourceAccessTrace,
    ) -> Result<bool, Error> {
        match self.phase {
            Phase::Capture => {
                let site = step.before.registers.code_pointer;
                if site == route.capture_address {
                    return Ok(true);
                }
                if !(route.capture_entry().saturating_add(1)
                    ..route.capture_address)
                    .contains(&site)
                    || step.before.registers.data_pointer
                        != route.capture_word.saturating_sub(
                            route.capture_address.saturating_sub(site),
                        )
                    || step.decoded.is_none_or(|op| b"ji*p/<v".contains(&op))
                {
                    return Err(Error::GuestGuardMismatch);
                }
                return Ok(false);
            },
            Phase::Enter => self.enter(route, step)?,
            Phase::Restore => self.restore(route, step, shadow)?,
            Phase::Return => self.return_to_tape(route, step)?,
        }
        Ok(false)
    }

    fn restore(
        &mut self,
        route: &SourceRecurrentPackedRouteProbe,
        step: &ProfileStepTrace,
        shadow: &SourceAccessTrace,
    ) -> Result<(), Error> {
        if restore_step(
            step,
            (
                self.envelope.address,
                self.envelope.address.saturating_add(2),
            ),
            (
                route.input_route.saturating_add(3),
                route.capture_entry_tape,
            ),
            route.capture_entry(),
        )? {
            self.envelope.check_restored(shadow)?;
            self.phase = Phase::Enter;
        }
        Ok(())
    }

    fn return_to_tape(
        &mut self,
        route: &SourceRecurrentPackedRouteProbe,
        step: &ProfileStepTrace,
    ) -> Result<(), Error> {
        if step.before.registers.code_pointer
            != self.envelope.address.saturating_add(1)
            || !jump_matches(
                step,
                route.input_word.saturating_add(1),
                route.input_route.saturating_add(3),
            )
        {
            return Err(Error::GuestTransitionMismatch);
        }
        self.phase = Phase::Restore;
        Ok(())
    }
}

// A restoration tape advances exactly one cell per physical instruction.
// Only the envelope's final indirect jump can redirect control.
pub(super) fn restore_step(
    step: &ProfileStepTrace,
    (first, last): (u32, u32),
    (start, end): (u32, u32),
    exit: u32,
) -> Result<bool, Error> {
    let site = step.before.registers.code_pointer;
    let cursor = step.before.registers.data_pointer;
    let target = step.after.registers.code_pointer;
    if !(first..=last).contains(&site)
        || !(start..=end).contains(&cursor)
        || step.after.registers.data_pointer != cursor.saturating_add(1)
    {
        return Err(Error::GuestTransitionMismatch);
    }
    if cursor == end {
        if site != last || step.decoded != Some(b'i') || target != exit {
            return Err(Error::GuestTransitionMismatch);
        }
        return Ok(true);
    }
    if site == last {
        if step.decoded != Some(b'i') || !(first..=last).contains(&target) {
            return Err(Error::GuestTransitionMismatch);
        }
    } else if step
        .decoded
        .is_none_or(|opcode| b"ji*p/<v".contains(&opcode))
    {
        return Err(Error::GuestTransitionMismatch);
    }
    Ok(false)
}

fn check_capture(
    capture: Option<Envelope<6>>,
    route: &SourceRecurrentPackedRouteProbe,
    shadow: &SourceAccessTrace,
) -> Result<(), Error> {
    let start = route.capture_entry_tape;
    let operand = route.capture_word;
    let entry = route.capture_entry();
    let jump = route.eof_jump_address;
    check_words(shadow, &[
        (start, entry.saturating_sub(1)),
        (
            start.saturating_add(1),
            operand.saturating_sub(route.capture_address.saturating_sub(entry)),
        ),
    ])?;
    if let Some(envelope) = capture {
        envelope.check_restored(shadow)?;
        check_words(shadow, &[(
            operand.saturating_add(3),
            start.saturating_add(1),
        )])?;
        envelope.check_tape(
            shadow,
            (start.saturating_add(2), route.capture_restore_tape),
        )
    } else {
        // An expanded capture has an eighteen-cell prefix, two inert
        // tail cells and a two-cycle return through the paired jump.
        check_words(shadow, &[
            (operand.saturating_add(3), entry),
            (operand.saturating_add(24), jump.saturating_sub(1)),
            (operand.saturating_add(25), start.saturating_add(1)),
            (start.saturating_add(2), jump),
        ])
    }
}

fn check_selector(
    route: &SourceRecurrentPackedRouteProbe,
    shadow: &SourceAccessTrace,
) -> Result<(), Error> {
    let tape = route.capture_restore_tape;
    let operand = route.capture_word;
    let zero = route.zero_rotate_address;
    let jump = route.eof_jump_address;
    check_words(shadow, &[
        (tape, zero.saturating_sub(1)),
        (tape.saturating_add(1), 0),
        (tape.saturating_add(2), zero),
        (tape.saturating_add(3), jump.saturating_sub(1)),
        (tape.saturating_add(4), operand.saturating_sub(3)),
        (operand.saturating_sub(2), jump),
        (
            operand.saturating_sub(1),
            route.selector_address.saturating_sub(1),
        ),
    ])
}

fn check_words(
    shadow: &SourceAccessTrace,
    words: &[(u32, u32)],
) -> Result<(), Error> {
    for &(address, expected) in words {
        if shadow.word(address)? != expected {
            return Err(Error::GuestTransitionMismatch);
        }
    }
    Ok(())
}

fn encrypted(word: u32) -> Result<u32, Error> {
    encrypt_profile_cell(word).ok_or(Error::GuestTransitionMismatch)
}

fn encrypt_suffix(suffix: &mut [u32], target: u32) -> Result<(), Error> {
    for (distance, word) in (0u32..).zip(suffix) {
        if distance != 0 && !inert(*word, target.saturating_add(distance)) {
            return Err(Error::GuestTransitionMismatch);
        }
        *word = encrypted(*word)?;
    }
    Ok(())
}

fn inert(word: u32, site: u32) -> bool {
    decode_profile_instruction(word, site)
        .is_some_and(|opcode| !b"ji*p/<v".contains(&opcode))
}
