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
//   - Finite correspondence of packed half-adder frame effects.
// - Must-Not:
//   - Admit a general source frame or authorize guest publication.
// - Allows:
//   - Inputs: independently evaluated source transition and physical trace.
//   - Outputs: authenticated intermediate and final packed stores.
//   - Side effects: none.
// - Split-When:
//   - A different arithmetic representation requires its own effect model.
// - Merge-When:
//   - General source operation placement subsumes packed arithmetic.

#[path = "source_recurrent_packed_arithmetic_tape.rs"]
mod arithmetic_tape;

use std::collections::VecDeque;

pub(super) use arithmetic_tape::Preparation;
use arithmetic_tape::{Placement, TapeLayout, observe_restoration};
use malbolge::{
    ProfileStepTrace, current_profile, profile_crazy, profile_rotate,
};

use super::packed_expanded_capture::{ExpandedEnvelope, ExpandedReturn};
use super::{
    Error, ProjectedIo, SourceAccessTrace, SourceRecurrentPackedRouteProbe,
    capture, capture_mask, encode, entry_matches, fallback_directory,
    high_directory, is_exception, jump_matches, read_matches,
};

// Each declared operation has a distinct entry, padding and indirect
// return. The two rotate envelopes use a shorter entry distance.
const CODE_SHAPES: [CodeShape; 8] = [
    (18, 0, b'p'),
    (18, 1, b'p'),
    (18, 2, b'p'),
    (18, 3, b'p'),
    (18, 4, b'p'),
    (18, 5, b'p'),
    (3, 15, b'*'),
    (3, 0, b'*'),
];

/// Ordered physical arithmetic receipt for one independently evaluated byte.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SourceRecurrentPackedArithmeticCheckpoint {
    /// Trace index of the masked parity-arm store.
    pub arm_index: usize,
    /// Independently evaluated unmasked C arm result.
    pub arm_value: u32,
    /// Count of authenticated counter and phase branch continuations.
    pub branches: u8,
    /// Trace index of the last capture restoration fold.
    pub capture_restore_index: usize,
    /// Number of authenticated frame arithmetic and data-jump effects.
    pub effects: usize,
    /// Actual final frame restoration index, before the next input.
    pub frame_ready_index: usize,
    /// Actual last branch destination entry, before frame restoration.
    pub last_branch_index: usize,
    /// Independently evaluated next carried byte.
    pub next_state: u8,
    /// Trace index of the last projection restoration fold.
    pub projection_restore_index: usize,
    /// Trace index of the final masked checksum store.
    pub result_index: usize,
    /// Number of actual half-adder rounds across both arithmetic phases.
    pub rounds: u8,
}

#[derive(Clone, Copy)]
struct Frame {
    capture: u32,
    counter: u32,
    left: u32,
    phase: u32,
    projection: u32,
    right: u32,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Mark {
    Arm,
    CaptureRestore,
    None,
    ProjectionRestore,
    Restart,
    Result,
}

#[derive(Clone, Copy)]
enum Word {
    Capture,
    Counter,
    Left,
    Phase,
    Projection,
    Right,
}

struct Expected {
    accumulator: Option<u32>,
    address: u32,
    after: u32,
    before: u32,
    mark: Mark,
    opcode: u8,
    site: usize,
}

type BinaryPair = (u16, u16);
type CodeShape = (u32, u32, u8);
type EffectShape = (u8, Option<u32>, u32, usize);
type Span = (u32, u32);

struct Plan {
    addresses: Frame,
    effects: VecDeque<Expected>,
    values: Frame,
}

pub(super) struct ArithmeticTrace {
    branch: Option<BranchContinuation>,
    branch_entry_step: u8,
    call: Option<CallPrefix>,
    expected: VecDeque<Expected>,
    placements: VecDeque<Placement>,
    receipt: SourceRecurrentPackedArithmeticCheckpoint,
    restore_offset: u32,
    returning: Option<CallReturn>,
    seed_step: u8,
}

impl Frame {
    const fn address(&self, word: Word) -> u32 {
        match word {
            Word::Capture => self.capture,
            Word::Counter => self.counter,
            Word::Left => self.left,
            Word::Phase => self.phase,
            Word::Projection => self.projection,
            Word::Right => self.right,
        }
    }

    const fn new(
        geometry: &SourceRecurrentPackedRouteProbe,
        left_word: u32,
    ) -> Self {
        Self {
            capture: geometry.capture_word,
            counter: geometry.counter_word,
            left: left_word,
            phase: geometry.phase_word,
            projection: geometry.projection_word,
            right: geometry.right_word,
        }
    }

    const fn set(&mut self, word: Word, value: u32) {
        match word {
            Word::Capture => self.capture = value,
            Word::Counter => self.counter = value,
            Word::Left => self.left = value,
            Word::Phase => self.phase = value,
            Word::Projection => self.projection = value,
            Word::Right => self.right = value,
        }
    }

    fn touches(&self, step: &ProfileStepTrace) -> bool {
        matches!(step.decoded, Some(b'p' | b'*' | b'j'))
            && step.memory_reads.data.is_some_and(|read| {
                [
                    self.capture,
                    self.counter,
                    self.left,
                    self.phase,
                    self.projection,
                    self.right,
                ]
                .contains(&read.address)
            })
    }
}

impl Expected {
    fn envelope(
        &self,
        route: &SourceRecurrentPackedRouteProbe,
    ) -> Option<(u32, CodeShape)> {
        match self.site {
            8 => Some((route.cleanup_entry, (18, 6, b'p'))),
            9 => None,
            site => {
                let shape = *CODE_SHAPES.get(site)?;
                let entry =
                    route.arithmetic_sites.get(site)?.checked_sub(shape.0)?;
                Some((entry, shape))
            },
        }
    }

    fn matches(
        &self,
        route: &SourceRecurrentPackedRouteProbe,
        step: &ProfileStepTrace,
    ) -> bool {
        let site = match self.site {
            8 => route.cleanup_entry.saturating_add(18),
            9 => route.branch_address,
            index => route.arithmetic_sites.get(index).copied().unwrap_or(0),
        };
        if step.before.registers.code_pointer != site
            || !read_matches(step, self.opcode, self.address, self.before)
        {
            return false;
        }
        if self.opcode == b'j' {
            return step.after.registers.data_pointer == self.after;
        }
        self.accumulator.is_none_or(|expected| {
            step.before.registers.accumulator == expected
        }) && step.after.registers.accumulator == self.after
    }
}

impl Plan {
    fn effect(
        &mut self,
        word: Word,
        (opcode, accumulator, after, site): EffectShape,
        mark: Mark,
    ) {
        self.effects.push_back(Expected {
            accumulator,
            address: self.addresses.address(word),
            after,
            before: self.values.address(word),
            mark,
            opcode,
            site,
        });
        if opcode != b'j' {
            self.values.set(word, after);
        }
    }

    fn finish_arm(&mut self, expected: u8, mark: Mark) -> Result<(), Error> {
        self.fold(Word::Left, encode(u8::MAX), (Mark::None, 1));
        self.fold(Word::Left, twos(), (Mark::None, 2));
        self.fold(Word::Left, 0, (mark, 3));
        self.fold(Word::Right, ones(), (Mark::None, 4));
        self.fold(Word::Right, self.values.right, (Mark::None, 5));
        if self.values.left != encode(expected) || self.values.right != ones() {
            return Err(Error::InvalidTransitionBinding);
        }
        self.rotate(Word::Phase);
        self.jump(Word::Phase);
        Ok(())
    }

    fn fold(
        &mut self,
        word: Word,
        accumulator: u32,
        (mark, site): (Mark, usize),
    ) {
        let after = profile_crazy(
            self.values.address(word),
            accumulator,
            current_profile().word_trits(),
        );
        self.effect(word, (b'p', Some(accumulator), after, site), mark);
    }

    fn jump(&mut self, word: Word) {
        self.effect(
            word,
            (b'j', None, self.values.address(word).saturating_add(1), 9),
            Mark::None,
        );
    }

    fn new(addresses: Frame, left: u8, right: u8, rounds: u8) -> Self {
        Self {
            addresses,
            effects: VecDeque::new(),
            values: Frame {
                capture: if is_exception(right) {
                    fallback_directory(right).saturating_sub(1)
                } else {
                    profile_crazy(
                        capture(u32::from(right)),
                        twos(),
                        current_profile().word_trits(),
                    )
                },
                counter: counter(rounds),
                left: encode(left),
                phase: twos().saturating_sub(3u32.pow(13)),
                projection: high_directory(right).saturating_sub(1),
                right: profile_crazy(
                    ones(),
                    encode(right),
                    current_profile().word_trits(),
                ),
            },
        }
    }

    fn restart(&mut self) {
        self.fold(
            Word::Counter,
            ones().saturating_add(59_049).saturating_add(9),
            (Mark::None, 2),
        );
        self.fold(Word::Right, encode(3), (Mark::Restart, 0));
    }

    fn restore(&mut self) -> Result<(), Error> {
        self.fold(
            Word::Phase,
            ones().saturating_add(177_147).saturating_add(1_594_323),
            (Mark::None, 1),
        );
        for (seed, site) in [(ones(), 0), (twos(), 1), (0, 3)] {
            self.fold(Word::Capture, seed, (Mark::None, site));
        }
        self.fold(
            Word::Capture,
            profile_crazy(
                ones(),
                capture_mask(),
                current_profile().word_trits(),
            ),
            (Mark::CaptureRestore, 4),
        );
        for (seed, site) in [(ones(), 0), (twos(), 1)] {
            self.fold(Word::Projection, seed, (Mark::None, site));
        }
        self.fold(Word::Projection, 1, (Mark::ProjectionRestore, 2));
        self.fold(Word::Right, 80, (Mark::None, 8));
        if self.values.capture != capture_mask()
            || self.values.projection != ones().saturating_sub(1)
            || self.values.right != ones().saturating_add(40)
            || self.values.counter != counter(0)
            || self.values.phase != twos().saturating_sub(3u32.pow(13))
        {
            return Err(Error::InvalidTransitionBinding);
        }
        Ok(())
    }

    fn rotate(&mut self, word: Word) {
        let after = profile_rotate(
            self.values.address(word),
            current_profile().memory_words(),
        );
        let site = if matches!(word, Word::Right) {
            6
        } else {
            7
        };
        self.effect(word, (b'*', None, after, site), Mark::None);
    }

    fn round(
        &mut self,
        (left, right): BinaryPair,
        (remaining, first): (u8, bool),
    ) -> Result<BinaryPair, Error> {
        let carry = left & right;
        let sum = left ^ right;
        let shifted = (carry >> 1u32) | ((carry & 1) << 14u32);
        // The input high-seed store and increment restart already produce
        // the first half-adder fold in their respective rounds.
        if !first {
            self.fold(Word::Right, ones(), (Mark::None, 0));
        }
        self.fold(Word::Left, self.values.right, (Mark::None, 0));
        self.fold(Word::Right, self.values.left, (Mark::None, 1));
        self.fold(Word::Right, 0, (Mark::None, 2));
        self.rotate(Word::Right);
        self.rotate(Word::Counter);
        self.jump(Word::Counter);
        if self.values.left != plane(sum)
            || self.values.right != plane(shifted)
            || self.values.counter != counter(remaining)
        {
            return Err(Error::InvalidTransitionBinding);
        }
        Ok((sum, shifted))
    }

    fn rounds(&mut self, left: u8, right: u8, count: u8) -> Result<(), Error> {
        let mut bits = (
            u16::from(left.reverse_bits()),
            u16::from(right.reverse_bits()),
        );
        for remaining in (0..count).rev() {
            bits = self.round(
                bits,
                (remaining, remaining == count.saturating_sub(1)),
            )?;
        }
        Ok(())
    }
}

impl ArithmeticTrace {
    pub(super) const fn begin_shared_return(
        &mut self,
        returning: CallReturn,
    ) -> Result<(), Error> {
        if self.returning.is_some() {
            return Err(Error::GuestTransitionMismatch);
        }
        self.returning = Some(returning);
        Ok(())
    }

    pub(super) const fn branch_pending(&self) -> bool {
        self.branch.is_some()
    }

    pub(super) fn new(
        geometry: &SourceRecurrentPackedRouteProbe,
        left_word: u32,
        event: ProjectedIo,
    ) -> Result<Self, Error> {
        let source = event.transition.ok_or(Error::InvalidTransitionBinding)?;
        let rounds = if source.parity == 0 {
            8
        } else {
            1
        };
        let addresses = Frame::new(geometry, left_word);
        let arm = u8::try_from(source.arm_value & 255)
            .map_err(|_error| Error::InvalidTransitionBinding)?;
        let mut plan =
            Plan::new(addresses, source.prior_state, source.raw_byte, rounds);
        plan.rounds(source.prior_state, source.raw_byte, rounds)?;
        plan.finish_arm(arm, Mark::Arm)?;
        plan.restart();
        plan.rounds(arm, 3, 8)?;
        plan.finish_arm(source.next_state, Mark::Result)?;
        plan.restore()?;
        let effects = plan.effects.len();
        let placements = TapeLayout::new(geometry)?.placements(rounds);
        if placements.len() != effects {
            return Err(Error::InvalidTransitionBinding);
        }
        Ok(Self {
            branch: None,
            branch_entry_step: 0,
            call: None,
            expected: plan.effects,
            placements,
            receipt: SourceRecurrentPackedArithmeticCheckpoint {
                arm_index: 0,
                arm_value: source.arm_value,
                branches: 0,
                capture_restore_index: 0,
                effects,
                frame_ready_index: 0,
                last_branch_index: 0,
                next_state: source.next_state,
                projection_restore_index: 0,
                result_index: 0,
                rounds: rounds.saturating_add(8),
            },
            restore_offset: 0,
            returning: None,
            seed_step: 0,
        })
    }

    pub(super) fn observe(
        &mut self,
        geometry: &SourceRecurrentPackedRouteProbe,
        (step, shadow): (&ProfileStepTrace, &SourceAccessTrace),
        index: usize,
    ) -> Result<Option<SourceRecurrentPackedArithmeticCheckpoint>, Error> {
        if let Some(branch) = &mut self.branch {
            if branch.observe(geometry, step)? {
                self.branch = None;
                self.receipt.branches = self.receipt.branches.saturating_add(1);
                self.receipt.last_branch_index = index;
            }
            return Ok(None);
        }
        if let Some(returning) = &mut self.returning {
            if returning.observe(geometry, step, shadow)? {
                self.returning = None;
            }
            return Ok(None);
        }
        if !self.observe_call(geometry, step, shadow)? {
            return Ok(None);
        }
        let next = self
            .expected
            .pop_front()
            .ok_or(Error::GuestTransitionMismatch)?;
        let _placement = self
            .placements
            .pop_front()
            .ok_or(Error::GuestTransitionMismatch)?;
        self.seed_step = 0;
        self.restore_offset = 0;
        self.branch_entry_step = 0;
        if !next.matches(geometry, step) {
            return Err(Error::GuestTransitionMismatch);
        }
        if next.opcode == b'j' {
            self.branch =
                Some(BranchContinuation::new(geometry, step, next.after)?);
        }
        match next.mark {
            Mark::Arm => self.receipt.arm_index = index,
            Mark::CaptureRestore => self.receipt.capture_restore_index = index,
            Mark::None | Mark::Restart => {},
            Mark::ProjectionRestore => {
                self.receipt.projection_restore_index = index;
            },
            Mark::Result => self.receipt.result_index = index,
        }
        if self.expected.is_empty() {
            self.receipt.frame_ready_index = index;
            return Ok(Some(self.receipt));
        }
        Ok(None)
    }

    fn observe_branch_entry(
        &mut self,
        geometry: &SourceRecurrentPackedRouteProbe,
        step: &ProfileStepTrace,
        (tape, operand): (u32, u32),
    ) -> Result<bool, Error> {
        let entry = geometry
            .branch_address
            .checked_sub(1)
            .ok_or(Error::InvalidTransitionBinding)?;
        let valid = match self.branch_entry_step {
            0 => entry_matches(step, tape, entry),
            1 => {
                step.before.registers.code_pointer == entry
                    && jump_matches(step, tape.saturating_add(1), operand)
                    && step.after.registers.code_pointer
                        == geometry.branch_address
            },
            _ => return Ok(true),
        };
        if !valid {
            return Err(Error::GuestTransitionMismatch);
        }
        self.branch_entry_step = self.branch_entry_step.saturating_add(1);
        Ok(false)
    }

    fn observe_call(
        &mut self,
        geometry: &SourceRecurrentPackedRouteProbe,
        step: &ProfileStepTrace,
        shadow: &SourceAccessTrace,
    ) -> Result<bool, Error> {
        let expected = self
            .expected
            .front()
            .ok_or(Error::GuestTransitionMismatch)?;
        if let Some(call) = &mut self.call {
            if !call.observe(step)? {
                return Ok(false);
            }
            let completed =
                self.call.take().ok_or(Error::GuestTransitionMismatch)?;
            if expected.site != 8 {
                self.returning = Some(completed.returning());
            }
            return Ok(true);
        }
        let placement = *self
            .placements
            .front()
            .ok_or(Error::GuestTransitionMismatch)?;
        if let Some(span) = placement.restoration
            && self.restore_offset < span.1
        {
            observe_restoration(
                geometry,
                step,
                shadow,
                (span, self.restore_offset),
            )?;
            self.restore_offset = self.restore_offset.saturating_add(1);
            return Ok(false);
        }
        if let Some(prep) = placement.preparation
            && self.seed_step < prep.steps()
        {
            return self.observe_seed(geometry, step, prep);
        }
        let tape = placement.entry.ok_or(Error::GuestTransitionMismatch)?;
        if let Some((entry, shape)) = expected.envelope(geometry) {
            let shared = (expected.mark == Mark::Restart)
                .then_some(geometry.round_return_tape);
            let prefix = CallPrefix::new(
                (entry, expected.address, shape),
                shared,
                step,
            )?;
            if prefix.tape != tape
                || (expected.site == 8
                    && prefix.return_tape != geometry.cleanup_return_tape)
            {
                return Err(Error::GuestTransitionMismatch);
            }
            self.call = Some(prefix);
            return Ok(false);
        }
        self.observe_branch_entry(geometry, step, (tape, expected.address))
    }

    fn observe_seed(
        &mut self,
        geometry: &SourceRecurrentPackedRouteProbe,
        step: &ProfileStepTrace,
        prep: Preparation,
    ) -> Result<bool, Error> {
        prep.observe(geometry, step, self.seed_step)?;
        self.seed_step = self.seed_step.saturating_add(1);
        Ok(false)
    }
}

// A call begins with the indirect tape entry, then relocates D to the
// operand and traverses only inert padding before the declared operation.
// Its expanded envelope must subsequently return through the same tape.
pub(super) struct CallPrefix {
    entry: u32,
    offset: u32,
    operand: u32,
    return_tape: u32,
    shape: CodeShape,
    tape: u32,
}

impl CallPrefix {
    pub(super) fn fold(
        (site, operand, tail): (u32, u32, u32),
        step: &ProfileStepTrace,
    ) -> Result<Option<Self>, Error> {
        let entry = site
            .checked_sub(18)
            .ok_or(Error::InvalidTransitionBinding)?;
        if step.after.registers.code_pointer != entry {
            return Ok(None);
        }
        Self::new((entry, operand, (18, tail, b'p')), None, step).map(Some)
    }

    fn new(
        (entry, operand, shape): (u32, u32, CodeShape),
        shared_return: Option<u32>,
        step: &ProfileStepTrace,
    ) -> Result<Self, Error> {
        let tape = step.before.registers.data_pointer;
        if !entry_matches(step, tape, entry) {
            return Err(Error::GuestTransitionMismatch);
        }
        // A direct entry to the first round fold reuses its continuation.
        let return_tape =
            shared_return.unwrap_or_else(|| tape.saturating_add(2));
        Ok(Self {
            entry,
            offset: 0,
            operand,
            return_tape,
            shape,
            tape,
        })
    }

    pub(super) fn observe(
        &mut self,
        step: &ProfileStepTrace,
    ) -> Result<bool, Error> {
        let distance = self.shape.0;
        if step.before.registers.code_pointer
            != self.entry.saturating_add(self.offset)
        {
            return Err(Error::GuestTransitionMismatch);
        }
        if self.offset == 0 {
            let landing = self
                .operand
                .checked_sub(distance.saturating_sub(1))
                .ok_or(Error::InvalidTransitionBinding)?;
            if !jump_matches(step, self.tape.saturating_add(1), landing) {
                return Err(Error::GuestTransitionMismatch);
            }
        } else {
            let operand = self
                .operand
                .checked_sub(distance.saturating_sub(self.offset))
                .ok_or(Error::InvalidTransitionBinding)?;
            if step.before.registers.data_pointer != operand {
                return Err(Error::GuestTransitionMismatch);
            }
            if self.offset == distance {
                return Ok(true);
            }
            if step
                .decoded
                .is_none_or(|opcode| b"ji*p/<v".contains(&opcode))
            {
                return Err(Error::GuestTransitionMismatch);
            }
        }
        self.offset = self.offset.saturating_add(1);
        Ok(false)
    }

    pub(super) const fn returning(self) -> CallReturn {
        CallReturn {
            envelope: ExpandedEnvelope::with_shape(
                self.entry,
                self.operand,
                self.shape,
            ),
            returning: ExpandedReturn::new(self.shape.1),
            tape: self.return_tape,
        }
    }

    pub(super) fn shared(
        route: &SourceRecurrentPackedRouteProbe,
        step: &ProfileStepTrace,
    ) -> Result<Option<Self>, Error> {
        let shape = CODE_SHAPES[0];
        let entry = route.arithmetic_sites[0]
            .checked_sub(shape.0)
            .ok_or(Error::InvalidTransitionBinding)?;
        if step.after.registers.code_pointer != entry {
            return Ok(None);
        }
        Self::new(
            (entry, route.right_word, shape),
            Some(route.round_return_tape),
            step,
        )
        .map(Some)
    }
}

pub(super) struct CallReturn {
    envelope: ExpandedEnvelope,
    returning: ExpandedReturn,
    tape: u32,
}

impl CallReturn {
    pub(super) fn observe(
        &mut self,
        route: &SourceRecurrentPackedRouteProbe,
        step: &ProfileStepTrace,
        shadow: &SourceAccessTrace,
    ) -> Result<bool, Error> {
        self.returning.observe(
            self.envelope,
            (route.eof_jump_address, self.tape),
            (step, shadow),
        )
    }
}

#[derive(Clone, Copy)]
enum BranchStage {
    Destination,
    Dispatch,
    Entry,
}

struct BranchContinuation {
    destination: u32,
    landing: u32,
    stage: BranchStage,
}

impl BranchContinuation {
    fn new(
        route: &SourceRecurrentPackedRouteProbe,
        step: &ProfileStepTrace,
        landing: u32,
    ) -> Result<Self, Error> {
        if step.before.registers.code_pointer != route.branch_address {
            return Err(Error::GuestTransitionMismatch);
        }
        let destination = branch_destinations(route)
            .into_iter()
            .find_map(|(address, target)| {
                (address == landing).then_some(target)
            })
            .ok_or(Error::InvalidTransitionBinding)?;
        Ok(Self {
            destination,
            landing,
            stage: BranchStage::Entry,
        })
    }

    fn observe(
        &mut self,
        route: &SourceRecurrentPackedRouteProbe,
        step: &ProfileStepTrace,
    ) -> Result<bool, Error> {
        let code = step.before.registers.code_pointer;
        match self.stage {
            BranchStage::Entry => {
                if code != route.branch_address.saturating_add(1)
                    || !entry_matches(
                        step,
                        self.landing,
                        route.eof_jump_address,
                    )
                {
                    return Err(Error::GuestTransitionMismatch);
                }
                self.stage = BranchStage::Dispatch;
            },
            BranchStage::Dispatch => {
                if code != route.eof_jump_address
                    || !jump_matches(
                        step,
                        self.landing.saturating_add(1),
                        self.destination,
                    )
                {
                    return Err(Error::GuestTransitionMismatch);
                }
                self.stage = BranchStage::Destination;
            },
            BranchStage::Destination => {
                let target = route.eof_jump_address.saturating_add(1);
                if code != target
                    || !entry_matches(step, self.destination, target)
                {
                    return Err(Error::GuestTransitionMismatch);
                }
                return Ok(true);
            },
        }
        Ok(false)
    }
}

const fn branch_destinations(
    route: &SourceRecurrentPackedRouteProbe,
) -> [(u32, u32); 10] {
    [
        (branch_landing(2), route.finish_route),
        (branch_landing(3), route.round_route),
        (branch_landing(4), route.round_route),
        (branch_landing(5), route.round_route),
        (branch_landing(6), route.round_route),
        (branch_landing(7), route.round_route),
        (branch_landing(8), route.round_route),
        (branch_landing(9), route.round_route),
        (branch_landing(11), route.cleanup_route),
        (branch_landing(12), route.increment_route),
    ]
}

const fn branch_landing(digit: u32) -> u32 {
    twos().saturating_sub(3u32.pow(digit)).saturating_add(1)
}

// The bool distinguishes a physical data relocation from an indirect
// code-entry word. All twenty landing words and four destinations are
// checked before any input, including paths not visited by that stream.
pub(super) fn branch_words(
    route: &SourceRecurrentPackedRouteProbe,
) -> impl Iterator<Item = (u32, u32, bool)> {
    let destinations = [
        route.round_route,
        route.finish_route,
        route.increment_route,
        route.cleanup_route,
    ];
    branch_destinations(route)
        .into_iter()
        .flat_map(|(landing, target)| {
            [
                (landing, route.eof_jump_address.saturating_sub(1), false),
                (landing.saturating_add(1), target.saturating_sub(1), true),
            ]
        })
        .chain(
            destinations
                .into_iter()
                .map(|address| (address, route.eof_jump_address, false)),
        )
}

fn counter(remaining: u8) -> u32 {
    twos().saturating_sub(3u32.pow(u32::from(remaining).saturating_add(2)))
}

pub(super) const fn ones() -> u32 {
    twos().div_euclid(2)
}

fn plane(bits: u16) -> u32 {
    (0..15u32).fold(ones(), |word, digit| {
        word.saturating_add(
            u32::from((bits >> digit) & 1).saturating_mul(3u32.pow(digit)),
        )
    })
}

pub(super) const fn twos() -> u32 {
    current_profile().eof_word()
}

pub(super) fn tape_spans(
    route: &SourceRecurrentPackedRouteProbe,
) -> Result<impl Iterator<Item = Span>, Error> {
    let layout = TapeLayout::new(route)?;
    Ok(layout
        .preparations()
        .map(Preparation::span)
        .chain(layout.unique_placements().filter_map(Placement::span))
        .chain(layout.restoration_spans()))
}

pub(super) fn frame_spans(
    route: &SourceRecurrentPackedRouteProbe,
    left: u32,
) -> Result<[Span; 2], Error> {
    let [_, left_span] = ExpandedEnvelope::new(
        route.arithmetic_sites[3]
            .checked_sub(18)
            .ok_or(Error::InvalidTransitionBinding)?,
        left,
        3,
    )
    .spans()?;
    let [_, phase_span] = ExpandedEnvelope::new(
        route.arithmetic_sites[1]
            .checked_sub(18)
            .ok_or(Error::InvalidTransitionBinding)?,
        route.phase_word,
        1,
    )
    .spans()?;
    Ok([left_span, phase_span])
}

pub(super) fn check_boundary(
    route: &SourceRecurrentPackedRouteProbe,
    left_word: u32,
    shadow: &SourceAccessTrace,
) -> Result<(), Error> {
    let layout = TapeLayout::new(route)?;
    layout.check_calls(route, &Frame::new(route, left_word), shadow)?;
    layout.check_restorations(route, shadow)?;
    for preparation in layout.preparations() {
        preparation.check(route, shadow)?;
    }
    for (site, shape) in route.arithmetic_sites.into_iter().zip(CODE_SHAPES) {
        let entry = site
            .checked_sub(shape.0)
            .ok_or(Error::InvalidTransitionBinding)?;
        super::packed_expanded_capture::check_code(entry, shape, shadow)?;
    }
    Ok(())
}

pub(super) fn code_spans(
    route: &SourceRecurrentPackedRouteProbe,
) -> Result<Vec<Span>, Error> {
    let mut spans = Vec::new();
    for (index, (site, (distance, tail, _))) in route
        .arithmetic_sites
        .into_iter()
        .zip(CODE_SHAPES)
        .enumerate()
    {
        let entry = site
            .checked_sub(distance)
            .ok_or(Error::InvalidTransitionBinding)?;
        // Expanded capture deliberately shares the third fold envelope.
        if index == 2 && route.expanded_capture_entry == Some(entry) {
            continue;
        }
        spans.push((
            entry
                .checked_sub(1)
                .ok_or(Error::InvalidTransitionBinding)?,
            distance.saturating_add(tail).saturating_add(3),
        ));
    }
    Ok(spans)
}

pub(super) fn frame_effect(
    step: &ProfileStepTrace,
    left: u32,
    geometry: &SourceRecurrentPackedRouteProbe,
) -> bool {
    Frame {
        capture: geometry.capture_word,
        counter: geometry.counter_word,
        left,
        phase: geometry.phase_word,
        projection: geometry.projection_word,
        right: geometry.right_word,
    }
    .touches(step)
}
