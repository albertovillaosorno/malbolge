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
//   - Physical placement and seed provenance for packed arithmetic.
// - Must-Not:
//   - Admit a general source frame or authorize guest publication.
// - Allows:
//   - Inputs: declared route geometry and normative trace.
//   - Outputs: exact call placements and authenticated seed operations.
//   - Side effects: none.
// - Split-When:
//   - A new tape representation requires its own placement model.
// - Merge-When:
//   - General source operation placement subsumes packed tapes.

use std::collections::VecDeque;

use malbolge::{
    ProfileStepTrace, current_profile, decode_profile_instruction,
    encrypt_profile_cell, profile_crazy,
};

use super::{
    CODE_SHAPES, Error, Frame, SourceAccessTrace,
    SourceRecurrentPackedRouteProbe, Span, Word, capture_mask, encode,
    entry_matches, ones, read_matches, twos,
};

#[derive(Clone, Copy)]
pub(super) struct Placement {
    pub(super) entry: Option<u32>,
    pub(super) preparation: Option<Preparation>,
    pub(super) restoration: Option<Span>,
    shared_return: bool,
    target: Option<(Word, usize)>,
}

#[derive(Clone, Copy)]
pub(in super::super) struct Preparation {
    tape: u32,
    uniform: bool,
    value: u32,
}

pub(super) struct TapeLayout {
    branch_width: u32,
    cleanup: u32,
    finish: u32,
    increment: u32,
    round: u32,
}

impl Placement {
    const fn branch(entry: u32, word: Word) -> Self {
        Self::call(entry, (word, 9))
    }

    const fn call(entry: u32, target: (Word, usize)) -> Self {
        Self {
            entry: Some(entry),
            preparation: None,
            restoration: None,
            shared_return: false,
            target: Some(target),
        }
    }

    fn check(
        self,
        route: &SourceRecurrentPackedRouteProbe,
        frame: &Frame,
        shadow: &SourceAccessTrace,
    ) -> Result<(), Error> {
        let (Some(tape), Some((word, site))) = (self.entry, self.target) else {
            return Ok(());
        };
        if site == 9 {
            return Self::check_branch(
                route,
                shadow,
                tape,
                frame.address(word),
            );
        }
        let (entry, distance, tail) = if site == 8 {
            (route.cleanup_entry, 18, 6)
        } else {
            let &(distance, tail, _) = CODE_SHAPES
                .get(site)
                .ok_or(Error::InvalidTransitionBinding)?;
            let entry = route
                .arithmetic_sites
                .get(site)
                .and_then(|address| address.checked_sub(distance))
                .ok_or(Error::InvalidTransitionBinding)?;
            (entry, distance, tail)
        };
        let operand = frame.address(word);
        let restore = operand.saturating_add(tail).saturating_add(1);
        let continuation = restore
            .saturating_add(distance)
            .saturating_add(tail)
            .saturating_add(1);
        let jump = route.eof_jump_address;
        let return_tape = if self.shared_return {
            route.round_return_tape
        } else {
            tape.saturating_add(2)
        };
        for (address, value) in [
            (tape, entry.saturating_sub(1)),
            (
                tape.saturating_add(1),
                operand
                    .checked_sub(distance)
                    .ok_or(Error::InvalidTransitionBinding)?,
            ),
            (restore, entry),
            (continuation, jump.saturating_sub(1)),
            (
                continuation.saturating_add(1),
                return_tape.saturating_sub(1),
            ),
            (return_tape, jump),
        ] {
            if shadow.word(address)? != value {
                return Err(Error::GuestTransitionMismatch);
            }
        }
        Ok(())
    }

    fn check_branch(
        route: &SourceRecurrentPackedRouteProbe,
        shadow: &SourceAccessTrace,
        tape: u32,
        operand: u32,
    ) -> Result<(), Error> {
        for (address, value) in [
            (
                tape,
                route
                    .branch_address
                    .checked_sub(2)
                    .ok_or(Error::InvalidTransitionBinding)?,
            ),
            (
                tape.saturating_add(1),
                operand
                    .checked_sub(1)
                    .ok_or(Error::InvalidTransitionBinding)?,
            ),
        ] {
            if shadow.word(address)? != value {
                return Err(Error::GuestTransitionMismatch);
            }
        }
        Ok(())
    }

    const fn constant(tape: u32, value: u32, target: (Word, usize)) -> Self {
        Self::seed(tape, value, target, false)
    }

    const fn restore(mut self, width: u32) -> Self {
        let start = if let Some(preparation) = self.preparation {
            preparation.tape.saturating_sub(width)
        } else if let Some(entry) = self.entry {
            entry.saturating_sub(width)
        } else {
            0
        };
        self.restoration = Some((start, width));
        self
    }

    const fn seed(
        tape: u32,
        value: u32,
        target: (Word, usize),
        uniform: bool,
    ) -> Self {
        let preparation = Preparation { tape, uniform, value };
        Self {
            entry: Some(tape.saturating_add(preparation.span().1)),
            preparation: Some(preparation),
            restoration: None,
            shared_return: false,
            target: Some(target),
        }
    }

    const fn shared(mut self) -> Self {
        self.shared_return = true;
        self
    }

    pub(super) const fn span(self) -> Option<Span> {
        let Some(tape) = self.entry else {
            return None;
        };
        // The round and cleanup return cells already have their own roles;
        // the increment restart shares the round return cell.
        let width =
            if matches!(self.target, Some((Word::Right, 0 | 8) | (_, 9))) {
                2
            } else {
                3
            };
        Some((tape, width))
    }

    const fn uniform(tape: u32, value: u32, target: (Word, usize)) -> Self {
        Self::seed(tape, value, target, true)
    }
}

impl Preparation {
    pub(in super::super) fn check(
        self,
        route: &SourceRecurrentPackedRouteProbe,
        shadow: &SourceAccessTrace,
    ) -> Result<(), Error> {
        for (address, (operation, value)) in
            (self.tape..).step_by(3).zip(self.triples(route))
        {
            Self::check_triple(shadow, address, operation, value)?;
        }
        Ok(())
    }

    fn check_triple(
        shadow: &SourceAccessTrace,
        address: u32,
        operation: u32,
        value: u32,
    ) -> Result<(), Error> {
        for (word, expected) in [
            (address, operation.saturating_sub(1)),
            (address.saturating_add(1), value),
            (address.saturating_add(2), operation),
        ] {
            if shadow.word(word)? != expected {
                return Err(Error::GuestTransitionMismatch);
            }
        }
        Ok(())
    }

    pub(in super::super) const fn constant(tape: u32, value: u32) -> Self {
        Self {
            tape,
            uniform: false,
            value,
        }
    }

    pub(in super::super) fn observe(
        self,
        route: &SourceRecurrentPackedRouteProbe,
        step: &ProfileStepTrace,
        index: u8,
    ) -> Result<(), Error> {
        let (operation, value) = self
            .triples(route)
            .nth(usize::from(index.div_euclid(3)))
            .ok_or(Error::GuestTransitionMismatch)?;
        let address = self.tape.saturating_add(u32::from(index));
        let matches = match index.rem_euclid(3) {
            0 => entry_matches(step, address, operation),
            1 => {
                let opcode = if operation == route.zero_rotate_address {
                    b'*'
                } else {
                    b'p'
                };
                step.before.registers.code_pointer == operation
                    && read_matches(step, opcode, address, value)
                    && step.after.registers.accumulator == value
                    && step.memory_delta.data.is_none()
            },
            _ => {
                step.before.registers.code_pointer
                    == operation.saturating_add(1)
                    && entry_matches(step, address, operation.saturating_add(1))
            },
        };
        matches.then_some(()).ok_or(Error::GuestTransitionMismatch)
    }

    pub(in super::super) const fn span(self) -> Span {
        (
            self.tape,
            if self.uniform {
                3
            } else {
                9
            },
        )
    }

    pub(in super::super) const fn steps(self) -> u8 {
        if self.uniform {
            3
        } else {
            9
        }
    }

    fn triples(
        self,
        route: &SourceRecurrentPackedRouteProbe,
    ) -> impl Iterator<Item = (u32, u32)> {
        let rotate = route.zero_rotate_address;
        let fold = route.constant_fold_address;
        [
            (
                rotate,
                if self.uniform {
                    self.value
                } else {
                    ones()
                },
            ),
            (fold, seed_prefix(self.value)),
            (fold, self.value),
        ]
        .into_iter()
        .take(usize::from(self.steps().div_euclid(3)))
    }

    pub(in super::super) const fn uniform(tape: u32, value: u32) -> Self {
        Self {
            tape,
            uniform: true,
            value,
        }
    }
}

impl TapeLayout {
    pub(super) fn check_calls(
        &self,
        route: &SourceRecurrentPackedRouteProbe,
        frame: &Frame,
        shadow: &SourceAccessTrace,
    ) -> Result<(), Error> {
        for placement in self.unique_placements() {
            placement.check(route, frame, shadow)?;
        }
        Ok(())
    }

    pub(super) fn check_restorations(
        &self,
        route: &SourceRecurrentPackedRouteProbe,
        shadow: &SourceAccessTrace,
    ) -> Result<(), Error> {
        let original = branch_words(route, shadow)?;
        for span in self.restoration_spans() {
            check_restoration(route, shadow, span, original)?;
        }
        Ok(())
    }

    fn cleanup(&self) -> [Placement; 9] {
        let tape = self.cleanup;
        [
            Placement::constant(
                tape,
                ones().saturating_add(177_147).saturating_add(1_594_323),
                (Word::Phase, 1),
            )
            .restore(self.branch_width),
            Placement::uniform(
                tape.saturating_add(12),
                ones(),
                (Word::Capture, 0),
            ),
            Placement::uniform(
                tape.saturating_add(18),
                twos(),
                (Word::Capture, 1),
            ),
            Placement::uniform(tape.saturating_add(24), 0, (Word::Capture, 3)),
            Placement::constant(
                tape.saturating_add(30),
                profile_crazy(
                    ones(),
                    capture_mask(),
                    current_profile().word_trits(),
                ),
                (Word::Capture, 4),
            ),
            Placement::uniform(
                tape.saturating_add(42),
                ones(),
                (Word::Projection, 0),
            ),
            Placement::uniform(
                tape.saturating_add(48),
                twos(),
                (Word::Projection, 1),
            ),
            Placement::constant(
                tape.saturating_add(54),
                1,
                (Word::Projection, 2),
            ),
            Placement::constant(tape.saturating_add(66), 80, (Word::Right, 8)),
        ]
    }

    fn finish(&self) -> [Placement; 7] {
        let tape = self.finish;
        [
            Placement::constant(tape, encode(u8::MAX), (Word::Left, 1)),
            Placement::uniform(
                tape.saturating_add(12),
                twos(),
                (Word::Left, 2),
            ),
            Placement::uniform(tape.saturating_add(18), 0, (Word::Left, 3)),
            Placement::uniform(
                tape.saturating_add(24),
                ones(),
                (Word::Right, 4),
            ),
            Placement::call(tape.saturating_add(30), (Word::Right, 5)),
            Placement::call(
                tape.saturating_add(33).saturating_add(self.branch_width),
                (Word::Phase, 7),
            )
            .restore(self.branch_width),
            Placement::branch(
                tape.saturating_add(36).saturating_add(self.branch_width),
                Word::Phase,
            ),
        ]
    }

    pub(super) fn new(
        route: &SourceRecurrentPackedRouteProbe,
    ) -> Result<Self, Error> {
        let round = route
            .round_return_tape
            .checked_sub(5)
            .ok_or(Error::InvalidTransitionBinding)?;
        let branch_width = round
            .checked_sub(route.round_route.saturating_add(1))
            .ok_or(Error::InvalidTransitionBinding)?;
        let finish = route.finish_route.saturating_add(1);
        let increment = route
            .increment_route
            .saturating_add(1)
            .saturating_add(branch_width);
        let cleanup = route
            .cleanup_route
            .saturating_add(1)
            .saturating_add(branch_width);
        if cleanup.saturating_add(77) != route.cleanup_return_tape
            || !(1..=4096).contains(&branch_width)
        {
            return Err(Error::InvalidTransitionBinding);
        }
        Ok(Self {
            branch_width,
            cleanup,
            finish,
            increment,
            round,
        })
    }

    pub(super) fn placements(&self, rounds: u8) -> VecDeque<Placement> {
        let mut placements = VecDeque::new();
        for (phase, count) in [rounds, 8u8].into_iter().enumerate() {
            if phase != 0 {
                placements.extend(self.restart());
            }
            for index in 0..count {
                placements.extend(
                    self.round().into_iter().skip(usize::from(index == 0)),
                );
            }
            placements.extend(self.finish());
        }
        placements.extend(self.cleanup());
        placements
    }

    pub(super) fn preparations(
        &self,
    ) -> impl Iterator<Item = Preparation> + use<> {
        self.unique_placements()
            .filter_map(|placement| placement.preparation)
    }

    fn restart(&self) -> [Placement; 2] {
        let tape = self.increment;
        [
            Placement::constant(
                tape,
                ones().saturating_add(59_049).saturating_add(9),
                (Word::Counter, 2),
            )
            .restore(self.branch_width),
            Placement::constant(
                tape.saturating_add(12),
                encode(3),
                (Word::Right, 0),
            )
            .shared(),
        ]
    }

    pub(super) fn restoration_spans(
        &self,
    ) -> impl Iterator<Item = Span> + use<> {
        self.unique_placements()
            .filter_map(|placement| placement.restoration)
    }

    const fn round(&self) -> [Placement; 7] {
        let tape = self.round;
        [
            Placement::uniform(tape, ones(), (Word::Right, 0))
                .restore(self.branch_width),
            Placement::call(tape.saturating_add(6), (Word::Left, 0)),
            Placement::call(tape.saturating_add(9), (Word::Right, 1)),
            Placement::uniform(tape.saturating_add(12), 0, (Word::Right, 2)),
            Placement::call(tape.saturating_add(18), (Word::Right, 6)),
            Placement::call(tape.saturating_add(21), (Word::Counter, 7)),
            Placement::branch(tape.saturating_add(24), Word::Counter),
        ]
    }

    pub(super) fn unique_placements(
        &self,
    ) -> impl Iterator<Item = Placement> + use<> {
        self.round()
            .into_iter()
            .chain(self.finish())
            .chain(self.restart())
            .chain(self.cleanup())
    }
}

fn branch_words(
    route: &SourceRecurrentPackedRouteProbe,
    shadow: &SourceAccessTrace,
) -> Result<[u32; 2], Error> {
    let address = route.branch_address;
    let first = address
        .checked_sub(1)
        .ok_or(Error::InvalidTransitionBinding)?;
    let words = [shadow.word(first)?, shadow.word(address)?];
    if words.into_iter().zip([first, address]).any(|(word, site)| {
        decode_profile_instruction(word, site) != Some(b'j')
    }) || decode_profile_instruction(
        shadow.word(address.saturating_add(1))?,
        address.saturating_add(1),
    ) != Some(b'i')
    {
        return Err(Error::GuestTransitionMismatch);
    }
    Ok(words)
}

// Validate the candidate's restoration tape against the encrypted source
// envelope, without calling the producer's preparation scheduler.
fn check_restoration(
    route: &SourceRecurrentPackedRouteProbe,
    shadow: &SourceAccessTrace,
    (start, width): Span,
    [first, second]: [u32; 2],
) -> Result<(), Error> {
    let first_site = route
        .branch_address
        .checked_sub(1)
        .ok_or(Error::InvalidTransitionBinding)?;
    let mut state = [
        encrypt_profile_cell(first).ok_or(Error::GuestTransitionMismatch)?,
        encrypt_profile_cell(second).ok_or(Error::GuestTransitionMismatch)?,
    ];
    let end = start
        .checked_add(width)
        .ok_or(Error::InvalidTransitionBinding)?;
    let mut cursor = start;
    while cursor < end {
        let target = shadow.word(cursor)?;
        let offset = target
            .checked_sub(first_site)
            .and_then(|value| usize::try_from(value).ok())
            .ok_or(Error::GuestTransitionMismatch)?;
        let suffix = state
            .get_mut(offset..)
            .filter(|suffix| !suffix.is_empty())
            .ok_or(Error::GuestTransitionMismatch)?;
        for (index, cell) in suffix.iter_mut().enumerate() {
            if index != 0
                && decode_profile_instruction(*cell, route.branch_address)
                    .is_none_or(|op| b"ji*p/<v".contains(&op))
            {
                return Err(Error::GuestTransitionMismatch);
            }
            *cell = encrypt_profile_cell(*cell)
                .ok_or(Error::GuestTransitionMismatch)?;
        }
        cursor = cursor.saturating_add(
            u32::try_from(suffix.len())
                .map_err(|_error| Error::InvalidTransitionBinding)?,
        );
    }
    if cursor != end || state != [first, second] {
        return Err(Error::GuestTransitionMismatch);
    }
    Ok(())
}

pub(super) fn observe_restoration(
    route: &SourceRecurrentPackedRouteProbe,
    step: &ProfileStepTrace,
    shadow: &SourceAccessTrace,
    ((start, width), offset): (Span, u32),
) -> Result<(), Error> {
    let cursor = start.saturating_add(offset);
    let code = step.before.registers.code_pointer;
    let end_code = route.branch_address.saturating_add(1);
    if step.before.registers.data_pointer != cursor
        || step.after.registers.data_pointer != cursor.saturating_add(1)
    {
        return Err(Error::GuestTransitionMismatch);
    }
    let valid = if code == end_code
        || (offset == 0 && code == route.eof_jump_address.saturating_add(1))
    {
        step.memory_reads.data.is_some_and(|read| {
            (route.branch_address.saturating_sub(1)..=route.branch_address)
                .contains(&read.value)
                && entry_matches(step, cursor, read.value.saturating_add(1))
        })
    } else {
        code == route.branch_address
            && step.decoded.is_some_and(|op| !b"ji*p/<v".contains(&op))
            && step.after.registers.code_pointer == end_code
    };
    if !valid {
        return Err(Error::GuestTransitionMismatch);
    }
    if offset.saturating_add(1) == width {
        if step.after.registers.code_pointer != end_code {
            return Err(Error::GuestTransitionMismatch);
        }
        let _restored = branch_words(route, shadow)?;
    }
    Ok(())
}

// Independently construct the immutable prefix used to preserve the seed.
fn seed_prefix(value: u32) -> u32 {
    (0..15u32).fold(0u32, |prefix, digit| {
        let place = 3u32.pow(digit);
        if value.div_euclid(place).rem_euclid(3) == 0 {
            prefix.saturating_add(place.saturating_mul(2))
        } else {
            prefix
        }
    })
}
