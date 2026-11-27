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
//   - Physical projected high-nibble selection after a joined byte route.
// - Must-Not:
//   - Authorize publication or substitute for full source transition proof.
// - Allows:
//   - Inputs: authenticated trace, actual source byte and proposed geometry.
//   - Outputs: ordered high-nibble selection and load evidence.
//   - Side effects: none.
// - Split-When:
//   - Different physical projection representations require separate rules.
// - Merge-When:
//   - General recurrent control admission covers projected selection.

use malbolge::{ProfileStepTrace, current_profile, profile_crazy};

use super::packed_access_restoration::{Restoration, RestorationLayout};
use super::packed_arithmetic::{
    CallPrefix, CallReturn, Preparation, ones, twos,
};
use super::packed_expanded_capture::ExpandedEnvelope;
use super::{
    AccessContext, Error, RECORD_STRIDE, SourceAccessTrace,
    SourceRecurrentPackedRouteProbe, capture, capture_store, encode,
    entry_matches, jump_matches, read_matches,
};

const HIGH_OFFSET: u32 = 59_049;
const ODD_TAIL: u32 = 9;
const FOLD_DISTANCE: u32 = 18;
const EVEN_TAIL: u32 = 3;

type Span = (u32, u32);
type FoldShape = (u32, u32, u32);
type FoldTape = (u32, u32, u32, u32);

#[derive(Clone, Copy, Eq, PartialEq)]
enum Phase {
    Apply,
    Copy,
    Counter,
    Directory,
    Dispatch,
    Enter,
    ExceptionDispatch,
    ExceptionEnter,
    FallbackCapture,
    Indirect,
    Load,
    LowStore,
    Mask,
    ReadCapture,
    Selector,
}

pub(super) struct HighRoute {
    apply_call: Option<CallPrefix>,
    byte: u8,
    pub(super) counter_store_index: Option<usize>,
    pub(super) directory: u32,
    pub(super) dispatch_index: Option<usize>,
    pub(super) entry_index: Option<usize>,
    pub(super) entry_target: Option<u32>,
    pub(super) exception_entry_index: Option<usize>,
    pub(super) exception_entry_target: Option<u32>,
    pub(super) fallback: Option<u32>,
    fallback_active: bool,
    fold_call: Option<CallPrefix>,
    fold_return: Option<CallReturn>,
    pub(super) load_index: Option<usize>,
    pub(super) low_store_index: Option<usize>,
    phase: Phase,
    record: u32,
    restoration: Option<Restoration>,
    seed_step: u8,
}

struct Selection {
    address: u32,
    directory: u32,
    record: u32,
    target: u32,
}

impl HighRoute {
    pub(super) const fn access_context(&self) -> AccessContext {
        match self.phase {
            Phase::Directory | Phase::Dispatch | Phase::ExceptionDispatch => {
                AccessContext::InputDispatch
            },
            Phase::Enter | Phase::ExceptionEnter | Phase::Indirect => {
                AccessContext::InputEntry
            },
            Phase::Load => AccessContext::InputSeed,
            Phase::Apply
            | Phase::Copy
            | Phase::Counter
            | Phase::FallbackCapture
            | Phase::LowStore
            | Phase::Mask
            | Phase::ReadCapture
            | Phase::Selector => AccessContext::InputIdle,
        }
    }

    fn apply(
        &mut self,
        geometry: &SourceRecurrentPackedRouteProbe,
        step: &ProfileStepTrace,
    ) -> Result<bool, Error> {
        if let Some(call) = &mut self.apply_call {
            if !call.observe(step)? {
                return Ok(false);
            }
            if !Self::store_operand(
                step,
                geometry.right_word,
                (self.low_operand(), encode(self.byte & 0xf0)),
            )? {
                return Err(Error::GuestTransitionMismatch);
            }
            return Ok(true);
        }
        if step.before.registers.code_pointer
            != geometry.selector_address.saturating_add(2)
            || step.before.registers.data_pointer
                != RestorationLayout::new(geometry)?.high_fold(geometry)
        {
            return Err(Error::GuestTransitionMismatch);
        }
        self.apply_call = Some(
            CallPrefix::shared(geometry, step)?
                .ok_or(Error::GuestTransitionMismatch)?,
        );
        Ok(false)
    }

    // The outer route already authenticated the parity-specific indirect
    // entry. Hand that same physical step to the fold witness.
    pub(super) fn begin_low(
        &mut self,
        geometry: &SourceRecurrentPackedRouteProbe,
        step: &ProfileStepTrace,
    ) -> Result<(), Error> {
        let shape = self.low_fold(geometry);
        self.fold_call = CallPrefix::fold(shape, step)?;
        if self.fold_call.is_none() {
            return Err(Error::GuestTransitionMismatch);
        }
        Ok(())
    }

    fn check_order(
        &self,
        geometry: &SourceRecurrentPackedRouteProbe,
        step: &ProfileStepTrace,
    ) -> Result<(), Error> {
        let invalid_store = [
            (
                geometry.projection_word,
                matches!(self.phase, Phase::Copy | Phase::Mask),
            ),
            (
                geometry.capture_word,
                matches!(
                    self.phase,
                    Phase::ReadCapture | Phase::FallbackCapture
                ),
            ),
            (
                geometry.right_word,
                matches!(self.phase, Phase::LowStore | Phase::Apply),
            ),
            (geometry.counter_word, self.phase == Phase::Counter),
        ]
        .into_iter()
        .any(|(address, allowed)| !allowed && capture_store(step, address));
        let site = step.before.registers.code_pointer;
        if invalid_store
            || (self.phase != Phase::Load
                && site == geometry.load_address
                && step.decoded == Some(b'p'))
            || (self.phase != Phase::Selector
                && site == geometry.selector_address
                && step.decoded == Some(b'j'))
            || (self.phase != Phase::ExceptionDispatch
                && step.decoded == Some(b'j')
                && step.after.registers.data_pointer
                    == geometry.exception_route)
        {
            return Err(Error::GuestTransitionMismatch);
        }
        Ok(())
    }

    fn copy_or_mask(
        &mut self,
        geometry: &SourceRecurrentPackedRouteProbe,
        step: &ProfileStepTrace,
    ) -> Result<(), Error> {
        if !capture_store(step, geometry.projection_word) {
            return Ok(());
        }
        let (before, accumulator, after, next) = if self.phase == Phase::Copy {
            (
                initial(),
                crazy(
                    capture(u32::from(self.byte)),
                    current_profile().eof_word(),
                ),
                copied(self.byte),
                Phase::Mask,
            )
        } else {
            (
                copied(self.byte),
                mask(),
                self.directory.saturating_sub(1),
                Phase::Selector,
            )
        };
        if !read_matches(step, b'p', geometry.projection_word, before)
            || step.before.registers.accumulator != accumulator
            || step.after.registers.accumulator != after
        {
            return Err(Error::GuestTransitionMismatch);
        }
        self.phase = next;
        self.seed_step = 0;
        Ok(())
    }

    const fn counter_offset(&self) -> u32 {
        if self.byte.is_multiple_of(2) {
            59_049
        } else {
            27
        }
    }

    fn directory(
        &mut self,
        geometry: &SourceRecurrentPackedRouteProbe,
        step: &ProfileStepTrace,
    ) -> Result<(), Error> {
        let selection = self.selection(geometry)?;
        if step.before.registers.code_pointer
            != geometry.selector_address.saturating_add(1)
            || !jump_matches(
                step,
                selection.directory,
                selection.record.saturating_add(1),
            )
        {
            return Err(Error::GuestTransitionMismatch);
        }
        self.phase = Phase::Indirect;
        Ok(())
    }

    fn dispatch(
        &mut self,
        geometry: &SourceRecurrentPackedRouteProbe,
        step: &ProfileStepTrace,
        index: usize,
    ) -> Result<(), Error> {
        if step.before.registers.code_pointer
            != geometry.load_address.saturating_add(1)
            || !jump_matches(
                step,
                self.record.saturating_add(3),
                geometry.high_continuation,
            )
        {
            return Err(Error::GuestTransitionMismatch);
        }
        self.dispatch_index = Some(index);
        self.phase = Phase::Enter;
        Ok(())
    }

    fn enter(
        &mut self,
        geometry: &SourceRecurrentPackedRouteProbe,
        (step, shadow): (&ProfileStepTrace, &SourceAccessTrace),
        index: usize,
    ) -> Result<(), Error> {
        if step.before.registers.code_pointer
            != geometry.load_address.saturating_add(2)
            || !entry_matches(
                step,
                geometry.high_continuation,
                geometry.high_entry,
            )
        {
            return Err(Error::GuestTransitionMismatch);
        }
        self.entry_index = Some(index);
        self.entry_target = Some(step.after.registers.code_pointer);
        self.phase = Phase::Apply;
        let mut restoration = RestorationLayout::new(geometry)?.both(
            geometry,
            (
                geometry.high_continuation,
                geometry.load_address.saturating_add(2),
            ),
        );
        if !restoration.observe(step, shadow)? {
            self.restoration = Some(restoration);
        }
        Ok(())
    }

    fn exception_dispatch(
        &mut self,
        geometry: &SourceRecurrentPackedRouteProbe,
        step: &ProfileStepTrace,
    ) -> Result<(), Error> {
        if step.before.registers.code_pointer != geometry.eof_jump_address
            || !jump_matches(
                step,
                geometry.exception_record.saturating_add(2),
                geometry.exception_route,
            )
        {
            return Err(Error::GuestTransitionMismatch);
        }
        self.phase = Phase::ExceptionEnter;
        Ok(())
    }

    fn exception_enter(
        &mut self,
        geometry: &SourceRecurrentPackedRouteProbe,
        step: &ProfileStepTrace,
        index: usize,
    ) -> Result<(), Error> {
        if step.before.registers.code_pointer
            != geometry.eof_jump_address.saturating_add(1)
            || !entry_matches(
                step,
                geometry.exception_route,
                geometry.exception_entry,
            )
        {
            return Err(Error::GuestTransitionMismatch);
        }
        self.exception_entry_index = Some(index);
        self.exception_entry_target = Some(step.after.registers.code_pointer);
        self.phase = Phase::FallbackCapture;
        self.restoration =
            Some(RestorationLayout::new(geometry)?.fallback(geometry));
        self.seed_step = 0;
        Ok(())
    }

    fn fallback_capture(
        &mut self,
        geometry: &SourceRecurrentPackedRouteProbe,
        step: &ProfileStepTrace,
    ) -> Result<(), Error> {
        let raw =
            crazy(capture(u32::from(self.byte)), current_profile().eof_word());
        let seed = current_profile().eof_word().saturating_sub(HIGH_OFFSET);
        if Self::store_operand(step, geometry.capture_word, (raw, seed))? {
            if step.after.registers.accumulator
                != self
                    .fallback
                    .ok_or(Error::GuestTransitionMismatch)?
                    .saturating_sub(1)
            {
                return Err(Error::GuestTransitionMismatch);
            }
            self.fallback_active = true;
            self.phase = Phase::Selector;
            self.seed_step = 0;
        }
        Ok(())
    }

    pub(super) fn finish_apply(&mut self) -> Result<CallReturn, Error> {
        self.apply_call
            .take()
            .map(CallPrefix::returning)
            .ok_or(Error::GuestTransitionMismatch)
    }

    const fn fold_shape(
        &self,
        geometry: &SourceRecurrentPackedRouteProbe,
    ) -> Option<FoldShape> {
        Some(match self.phase {
            Phase::Counter => {
                (geometry.arithmetic_sites[1], geometry.counter_word, 1)
            },
            Phase::ReadCapture => (
                geometry.cleanup_entry.saturating_add(18),
                geometry.capture_word,
                6,
            ),
            Phase::Copy => {
                (geometry.arithmetic_sites[3], geometry.projection_word, 3)
            },
            Phase::Mask => {
                (geometry.arithmetic_sites[4], geometry.projection_word, 4)
            },
            Phase::LowStore => self.low_fold(geometry),
            Phase::FallbackCapture => (
                geometry.odd_entry.saturating_add(FOLD_DISTANCE),
                geometry.capture_word,
                ODD_TAIL,
            ),
            Phase::Apply
            | Phase::Directory
            | Phase::Dispatch
            | Phase::Enter
            | Phase::ExceptionDispatch
            | Phase::ExceptionEnter
            | Phase::Indirect
            | Phase::Load
            | Phase::Selector => return None,
        })
    }

    fn indirect(
        &mut self,
        geometry: &SourceRecurrentPackedRouteProbe,
        step: &ProfileStepTrace,
    ) -> Result<(), Error> {
        let selection = self.selection(geometry)?;
        if step.before.registers.code_pointer
            != geometry.selector_address.saturating_add(2)
            || !read_matches(
                step,
                b'i',
                selection.record.saturating_add(1),
                selection.target.saturating_sub(1),
            )
            || step.after.registers.code_pointer != selection.target
        {
            return Err(Error::GuestTransitionMismatch);
        }
        self.phase = if selection.target == geometry.eof_jump_address {
            Phase::ExceptionDispatch
        } else {
            Phase::Load
        };
        Ok(())
    }

    fn initialize_counter(
        &mut self,
        geometry: &SourceRecurrentPackedRouteProbe,
        step: &ProfileStepTrace,
        index: usize,
    ) -> Result<(), Error> {
        let offset = self.counter_offset();
        let final_word = current_profile().eof_word().saturating_sub(9);
        let seed = encode(0).saturating_add(9).saturating_add(offset);
        if Self::store_operand(step, geometry.counter_word, (final_word, seed))?
        {
            if step.after.registers.accumulator
                != current_profile().eof_word().saturating_sub(offset)
            {
                return Err(Error::GuestTransitionMismatch);
            }
            self.counter_store_index = Some(index);
            self.phase = Phase::ReadCapture;
            self.seed_step = 0;
        }
        Ok(())
    }

    fn load(
        &self,
        geometry: &SourceRecurrentPackedRouteProbe,
        step: &ProfileStepTrace,
    ) -> Result<(), Error> {
        let seed = encode(self.byte & 0xf0);
        if step.before.registers.code_pointer != geometry.load_address
            || step.before.registers.accumulator != 0
            || step.after.registers.accumulator != seed
            || !read_matches(step, b'p', self.record.saturating_add(2), seed)
        {
            return Err(Error::GuestTransitionMismatch);
        }
        Ok(())
    }

    const fn low_fold(
        &self,
        geometry: &SourceRecurrentPackedRouteProbe,
    ) -> FoldShape {
        if self.byte.is_multiple_of(2) {
            (geometry.arithmetic_sites[3], geometry.right_word, EVEN_TAIL)
        } else {
            (
                geometry.odd_entry.saturating_add(FOLD_DISTANCE),
                geometry.right_word,
                ODD_TAIL,
            )
        }
    }

    fn low_operand(&self) -> u32 {
        crazy(encode(0).saturating_add(40), self.low_seed())
    }

    fn low_seed(&self) -> u32 {
        encode(self.byte & 15).saturating_add(40)
    }

    pub(super) fn new(
        byte: u8,
        geometry: &SourceRecurrentPackedRouteProbe,
    ) -> Self {
        Self {
            apply_call: None,
            byte,
            counter_store_index: None,
            directory: high_directory(byte),
            dispatch_index: None,
            entry_index: None,
            entry_target: None,
            exception_entry_index: None,
            exception_entry_target: None,
            fallback: is_exception(byte).then(|| fallback_directory(byte)),
            fallback_active: false,
            fold_call: None,
            fold_return: None,
            load_index: None,
            low_store_index: None,
            phase: Phase::LowStore,
            record: geometry.high_records.saturating_add(
                u32::from(byte >> 4u32).saturating_mul(RECORD_STRIDE),
            ),
            restoration: None,
            seed_step: 0,
        }
    }

    pub(super) fn observe(
        &mut self,
        geometry: &SourceRecurrentPackedRouteProbe,
        (step, shadow): (&ProfileStepTrace, &SourceAccessTrace),
        index: usize,
    ) -> Result<bool, Error> {
        self.check_order(geometry, step)?;
        if !self.observe_preparation(geometry, (step, shadow))? {
            return Ok(false);
        }
        match self.phase {
            Phase::LowStore => self.pack_low(geometry, step, index)?,
            Phase::Counter => self.initialize_counter(geometry, step, index)?,
            Phase::ReadCapture => self.read_capture(geometry, step)?,
            Phase::Copy | Phase::Mask => self.copy_or_mask(geometry, step)?,
            Phase::Selector => self.selector(geometry, step)?,
            Phase::Directory => self.directory(geometry, step)?,
            Phase::Dispatch => self.dispatch(geometry, step, index)?,
            Phase::Enter => self.enter(geometry, (step, shadow), index)?,
            Phase::Indirect => self.indirect(geometry, step)?,
            Phase::ExceptionDispatch => {
                self.exception_dispatch(geometry, step)?;
            },
            Phase::ExceptionEnter => {
                self.exception_enter(geometry, step, index)?;
            },
            Phase::FallbackCapture => self.fallback_capture(geometry, step)?,
            Phase::Load => {
                self.load(geometry, step)?;
                self.load_index = Some(index);
                self.phase = Phase::Dispatch;
            },
            Phase::Apply => return self.apply(geometry, step),
        }
        Ok(false)
    }

    fn observe_join(
        &mut self,
        route: &SourceRecurrentPackedRouteProbe,
        step: &ProfileStepTrace,
    ) -> Result<(), Error> {
        let parity = if self.byte.is_multiple_of(2) {
            route.even_route
        } else {
            route.odd_route
        };
        let tape = parity.saturating_add(12);
        let jump = route.eof_jump_address;
        let join = route.projection_join_route;
        let (site, matches) = match self.seed_step {
            9 => (
                route.constant_fold_address.saturating_add(1),
                entry_matches(step, tape, jump),
            ),
            10 => (jump, jump_matches(step, tape.saturating_add(1), join)),
            11 => (
                jump.saturating_add(1),
                entry_matches(step, join, jump.saturating_add(1)),
            ),
            _ => return Err(Error::GuestTransitionMismatch),
        };
        if step.before.registers.code_pointer != site || !matches {
            return Err(Error::GuestTransitionMismatch);
        }
        self.seed_step = self.seed_step.saturating_add(1);
        if self.seed_step == 12 {
            self.restoration =
                Some(RestorationLayout::new(route)?.both(
                    route,
                    (join.saturating_add(1), jump.saturating_add(1)),
                ));
        }
        Ok(())
    }

    fn observe_preparation(
        &mut self,
        geometry: &SourceRecurrentPackedRouteProbe,
        (step, shadow): (&ProfileStepTrace, &SourceAccessTrace),
    ) -> Result<bool, Error> {
        if let Some(returning) = &mut self.fold_return {
            if returning.observe(geometry, step, shadow)? {
                self.fold_return = None;
            }
            return Ok(false);
        }
        if let Some(restoration) = &mut self.restoration {
            if restoration.observe(step, shadow)? {
                self.restoration = None;
            }
            return Ok(false);
        }
        let preparation = self.seed_preparation(geometry);
        if self.observe_seed(geometry, step, preparation)? {
            return Ok(false);
        }
        if self.phase == Phase::Counter && self.seed_step < 12 {
            self.observe_join(geometry, step)?;
            return Ok(false);
        }
        let Some((site, operand, tail)) = self.fold_shape(geometry) else {
            return Ok(true);
        };
        if let Some(call) = &mut self.fold_call {
            if !call.observe(step)? {
                return Ok(false);
            }
            if !capture_store(step, operand) {
                return Err(Error::GuestTransitionMismatch);
            }
            self.fold_return = self.fold_call.take().map(CallPrefix::returning);
            return Ok(true);
        }
        if preparation.is_some_and(|prep| self.seed_step < prep.steps())
            || preparation_tape(self.phase, geometry)
                .is_some_and(|tape| step.before.registers.data_pointer != tape)
        {
            return Err(Error::GuestTransitionMismatch);
        }
        self.fold_call = Some(
            CallPrefix::fold((site, operand, tail), step)?
                .ok_or(Error::GuestTransitionMismatch)?,
        );
        Ok(false)
    }

    fn observe_seed(
        &mut self,
        geometry: &SourceRecurrentPackedRouteProbe,
        step: &ProfileStepTrace,
        preparation: Option<Preparation>,
    ) -> Result<bool, Error> {
        let Some(prep) = preparation else {
            return Ok(false);
        };
        if self.seed_step >= prep.steps() {
            return Ok(false);
        }
        prep.observe(geometry, step, self.seed_step)?;
        self.seed_step = self.seed_step.saturating_add(1);
        Ok(true)
    }

    fn pack_low(
        &mut self,
        geometry: &SourceRecurrentPackedRouteProbe,
        step: &ProfileStepTrace,
        index: usize,
    ) -> Result<(), Error> {
        if Self::store_operand(
            step,
            geometry.right_word,
            (encode(0).saturating_add(40), self.low_seed()),
        )? {
            self.low_store_index = Some(index);
            self.phase = Phase::Counter;
            self.seed_step = 0;
        }
        Ok(())
    }

    pub(super) fn permits_frame_read(
        &self,
        geometry: &SourceRecurrentPackedRouteProbe,
        step: &ProfileStepTrace,
    ) -> bool {
        let (address, opcode) = match self.phase {
            Phase::Apply | Phase::LowStore => (geometry.right_word, b'p'),
            Phase::Copy | Phase::Mask => (geometry.projection_word, b'p'),
            Phase::Counter => (geometry.counter_word, b'p'),
            Phase::FallbackCapture | Phase::ReadCapture => {
                (geometry.capture_word, b'p')
            },
            Phase::Selector => {
                if step.before.registers.code_pointer
                    != geometry.selector_address
                {
                    return false;
                }
                let address = if self.fallback_active {
                    geometry.capture_word
                } else {
                    geometry.projection_word
                };
                (address, b'j')
            },
            Phase::Directory
            | Phase::Dispatch
            | Phase::Enter
            | Phase::ExceptionDispatch
            | Phase::ExceptionEnter
            | Phase::Indirect
            | Phase::Load => return false,
        };
        step.decoded == Some(opcode)
            && step
                .memory_reads
                .data
                .is_some_and(|read| read.address == address)
    }

    fn read_capture(
        &mut self,
        geometry: &SourceRecurrentPackedRouteProbe,
        step: &ProfileStepTrace,
    ) -> Result<(), Error> {
        if Self::store_operand(
            step,
            geometry.capture_word,
            (capture(u32::from(self.byte)), current_profile().eof_word()),
        )? {
            self.phase = Phase::Copy;
            self.seed_step = 0;
        }
        Ok(())
    }

    const fn seed_preparation(
        &self,
        route: &SourceRecurrentPackedRouteProbe,
    ) -> Option<Preparation> {
        let [even, odd, capture, mask, zero, fallback, fallback_zero] =
            constant_preparations(route);
        match self.phase {
            Phase::Counter => Some(if self.byte.is_multiple_of(2) {
                even
            } else {
                odd
            }),
            Phase::ReadCapture => Some(capture),
            Phase::Mask => Some(mask),
            Phase::FallbackCapture => Some(fallback),
            Phase::Selector => Some(if self.fallback_active {
                fallback_zero
            } else {
                zero
            }),
            Phase::Apply
            | Phase::Copy
            | Phase::Directory
            | Phase::Dispatch
            | Phase::Enter
            | Phase::ExceptionDispatch
            | Phase::ExceptionEnter
            | Phase::Indirect
            | Phase::Load
            | Phase::LowStore => None,
        }
    }

    fn selection(
        &self,
        geometry: &SourceRecurrentPackedRouteProbe,
    ) -> Result<Selection, Error> {
        if self.fallback_active {
            return Ok(Selection {
                address: geometry.capture_word,
                directory: self
                    .fallback
                    .ok_or(Error::GuestTransitionMismatch)?,
                record: self.record,
                target: geometry.load_address,
            });
        }
        let (record, target) = if self.fallback.is_some() {
            (geometry.exception_record, geometry.eof_jump_address)
        } else {
            (self.record, geometry.load_address)
        };
        Ok(Selection {
            address: geometry.projection_word,
            directory: self.directory,
            record,
            target,
        })
    }

    fn selector(
        &mut self,
        geometry: &SourceRecurrentPackedRouteProbe,
        step: &ProfileStepTrace,
    ) -> Result<(), Error> {
        let selection = self.selection(geometry)?;
        let transfer = if self.fallback_active {
            selector_tapes(geometry)[1]
        } else {
            selector_tapes(geometry)[0]
        };
        let jump = geometry.eof_jump_address;
        let operand = selection.address;
        let (site, matches) = match self.seed_step {
            3 => (
                geometry.zero_rotate_address.saturating_add(1),
                entry_matches(step, transfer, jump),
            ),
            4 => (
                jump,
                jump_matches(
                    step,
                    transfer.saturating_add(1),
                    operand.saturating_sub(2),
                ),
            ),
            5 => (
                jump.saturating_add(1),
                entry_matches(
                    step,
                    operand.saturating_sub(2),
                    jump.saturating_add(1),
                ),
            ),
            6 => (
                jump.saturating_add(1),
                entry_matches(
                    step,
                    operand.saturating_sub(1),
                    geometry.selector_address,
                ),
            ),
            7 => (
                geometry.selector_address,
                jump_matches(step, operand, selection.directory),
            ),
            _ => return Err(Error::GuestTransitionMismatch),
        };
        if step.before.registers.code_pointer != site || !matches {
            return Err(Error::GuestTransitionMismatch);
        }
        if self.seed_step == 7 {
            self.phase = Phase::Directory;
        } else {
            self.seed_step = self.seed_step.saturating_add(1);
        }
        Ok(())
    }

    fn store_operand(
        step: &ProfileStepTrace,
        address: u32,
        (before, accumulator): (u32, u32),
    ) -> Result<bool, Error> {
        if !capture_store(step, address) {
            return Ok(false);
        }
        if !read_matches(step, b'p', address, before)
            || step.before.registers.accumulator != accumulator
            || step.after.registers.accumulator != crazy(before, accumulator)
        {
            return Err(Error::GuestTransitionMismatch);
        }
        Ok(true)
    }
}

fn crazy(data: u32, accumulator: u32) -> u32 {
    profile_crazy(data, accumulator, current_profile().word_trits())
}

const fn initial() -> u32 {
    current_profile().eof_word().div_euclid(2).saturating_sub(1)
}

const fn mask() -> u32 {
    current_profile()
        .eof_word()
        .saturating_sub(2 * HIGH_OFFSET + 1)
}

fn copied(byte: u8) -> u32 {
    crazy(
        initial(),
        crazy(capture(u32::from(byte)), current_profile().eof_word()),
    )
}

// Seal the fixed low-nibble entry/return tapes and the exceptional
// capture call even when a concrete input stream never selects them.
pub(super) fn check_boundary(
    route: &SourceRecurrentPackedRouteProbe,
    shadow: &SourceAccessTrace,
) -> Result<(), Error> {
    ExpandedEnvelope::new(route.odd_entry, route.right_word, ODD_TAIL)
        .check_boundary(shadow)?;
    for (entry, operand, tail, tape) in [
        (
            route.even_entry,
            route.right_word,
            EVEN_TAIL,
            route.even_route,
        ),
        (route.odd_entry, route.right_word, ODD_TAIL, route.odd_route),
        (
            route.odd_entry,
            route.capture_word,
            ODD_TAIL,
            route.exception_fold_tape,
        ),
    ]
    .into_iter()
    .chain(preparation_calls(route))
    {
        let restore = operand.saturating_add(tail).saturating_add(1);
        let continuation = restore
            .saturating_add(FOLD_DISTANCE)
            .saturating_add(tail)
            .saturating_add(1);
        let jump = route.eof_jump_address;
        for (address, value) in [
            (tape, entry.saturating_sub(1)),
            (
                tape.saturating_add(1),
                operand.saturating_sub(FOLD_DISTANCE),
            ),
            (tape.saturating_add(2), jump),
            (restore, entry),
            (continuation, jump.saturating_sub(1)),
            (continuation.saturating_add(1), tape.saturating_add(1)),
        ] {
            if shadow.word(address)? != value {
                return Err(Error::GuestTransitionMismatch);
            }
        }
    }
    for preparation in constant_preparations(route) {
        preparation.check(route, shadow)?;
    }
    check_parity_join(route, shadow)?;
    check_selector_transfers(route, shadow)
}

fn check_parity_join(
    route: &SourceRecurrentPackedRouteProbe,
    shadow: &SourceAccessTrace,
) -> Result<(), Error> {
    let jump = route.eof_jump_address;
    let join = route.projection_join_route;
    for parity in [route.even_route, route.odd_route] {
        if shadow.word(parity.saturating_add(12))? != jump.saturating_sub(1)
            || shadow.word(parity.saturating_add(13))? != join.saturating_sub(1)
        {
            return Err(Error::GuestTransitionMismatch);
        }
    }
    if shadow.word(join)? != jump {
        return Err(Error::GuestTransitionMismatch);
    }
    Ok(())
}

pub(super) const fn parity_join_spans(
    route: &SourceRecurrentPackedRouteProbe,
) -> [Span; 3] {
    [
        (route.even_route.saturating_add(12), 2),
        (route.odd_route.saturating_add(12), 2),
        (route.projection_join_route, 1),
    ]
}

fn check_selector_transfers(
    route: &SourceRecurrentPackedRouteProbe,
    shadow: &SourceAccessTrace,
) -> Result<(), Error> {
    let jump = route.eof_jump_address;
    for (tape, operand) in selector_tapes(route)
        .into_iter()
        .zip([route.projection_word, route.capture_word])
    {
        for (address, value) in [
            (tape, jump.saturating_sub(1)),
            (tape.saturating_add(1), operand.saturating_sub(3)),
            (operand.saturating_sub(2), jump),
            (
                operand.saturating_sub(1),
                route.selector_address.saturating_sub(1),
            ),
        ] {
            if shadow.word(address)? != value {
                return Err(Error::GuestTransitionMismatch);
            }
        }
    }
    Ok(())
}

pub(super) const fn selector_tapes(
    route: &SourceRecurrentPackedRouteProbe,
) -> [u32; 2] {
    [
        route.projection_counter_tape.saturating_add(27),
        route.exception_fold_tape.saturating_add(6),
    ]
}

pub(super) const fn constant_preparations(
    route: &SourceRecurrentPackedRouteProbe,
) -> [Preparation; 7] {
    let counter = route.projection_counter_tape;
    let fallback = route.exception_fold_tape;
    [
        Preparation::constant(
            route.even_route.saturating_add(3),
            ones().saturating_add(59_049 + 9),
        ),
        Preparation::constant(
            route.odd_route.saturating_add(3),
            ones().saturating_add(27 + 9),
        ),
        Preparation::uniform(counter.saturating_add(3), twos()),
        Preparation::constant(counter.saturating_add(12), mask()),
        Preparation::uniform(counter.saturating_add(24), 0),
        Preparation::constant(
            fallback.saturating_sub(9),
            twos().saturating_sub(HIGH_OFFSET),
        ),
        Preparation::uniform(fallback.saturating_add(3), 0),
    ]
}

pub(super) fn spans(
    route: &SourceRecurrentPackedRouteProbe,
) -> Result<[Span; 5], Error> {
    let [code, right] =
        ExpandedEnvelope::new(route.odd_entry, route.right_word, ODD_TAIL)
            .spans()?;
    let [_, capture] =
        ExpandedEnvelope::new(route.odd_entry, route.capture_word, ODD_TAIL)
            .spans()?;
    let [_, counter] = ExpandedEnvelope::new(
        route.arithmetic_sites[2].saturating_sub(18),
        route.counter_word,
        2,
    )
    .spans()?;
    let [_, projection] = ExpandedEnvelope::new(
        route.arithmetic_sites[4].saturating_sub(18),
        route.projection_word,
        4,
    )
    .spans()?;
    Ok([code, right, capture, counter, projection])
}

pub(super) fn high_directory(byte: u8) -> u32 {
    crazy(copied(byte), mask()).saturating_add(1)
}

pub(super) fn fallback_directory(byte: u8) -> u32 {
    capture(u32::from(byte)).saturating_add(HIGH_OFFSET + 1)
}

pub(super) fn is_exception(byte: u8) -> bool {
    let first = u32::from(byte).div_euclid(3).saturating_mul(3);
    first.div_euclid(16) != first.saturating_add(2).min(255).div_euclid(16)
}

fn preparation_tape(
    phase: Phase,
    route: &SourceRecurrentPackedRouteProbe,
) -> Option<u32> {
    let [counter, capture, copy, mask] = preparation_tapes(route);
    match phase {
        Phase::Counter => Some(counter),
        Phase::ReadCapture => Some(capture),
        Phase::Copy => Some(copy),
        Phase::Mask => Some(mask),
        Phase::FallbackCapture => Some(route.exception_fold_tape),
        Phase::Apply
        | Phase::Directory
        | Phase::Dispatch
        | Phase::Enter
        | Phase::ExceptionDispatch
        | Phase::ExceptionEnter
        | Phase::Indirect
        | Phase::Load
        | Phase::LowStore
        | Phase::Selector => None,
    }
}

pub(super) fn preparation_tapes(
    route: &SourceRecurrentPackedRouteProbe,
) -> [u32; 4] {
    [0, 6, 9, 21]
        .map(|offset| route.projection_counter_tape.saturating_add(offset))
}

fn preparation_calls(route: &SourceRecurrentPackedRouteProbe) -> [FoldTape; 4] {
    let [counter, capture, copy, mask] = preparation_tapes(route);
    [
        (
            route.arithmetic_sites[1].saturating_sub(18),
            route.counter_word,
            1,
            counter,
        ),
        (route.cleanup_entry, route.capture_word, 6, capture),
        (
            route.arithmetic_sites[3].saturating_sub(18),
            route.projection_word,
            3,
            copy,
        ),
        (
            route.arithmetic_sites[4].saturating_sub(18),
            route.projection_word,
            4,
            mask,
        ),
    ]
}
