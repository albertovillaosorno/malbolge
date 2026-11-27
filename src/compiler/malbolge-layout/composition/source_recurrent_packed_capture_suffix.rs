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
//   - Exact capture return, restoration and selector entry.
// - Must-Not:
//   - Authorize publication or prescribe a preparation synthesis algorithm.
// - Allows:
//   - Inputs: loaded source geometry and authenticated VM accesses.
//   - Outputs: confined capture preparation and selector entry evidence.
//   - Side effects: none.
// - Split-When:
//   - Other input envelope shapes require different restoration contracts.
// - Merge-When:
//   - General source-frame control admission covers these transitions.

use malbolge::ProfileStepTrace;

use super::packed_expanded_capture::ExpandedCapture;
use super::packed_input_prefix::{Envelope, restore_step};
use super::{
    Error, SourceAccessTrace, SourceRecurrentPackedRouteProbe, entry_matches,
    jump_matches, read_matches,
};

#[derive(Clone, Copy)]
enum Phase {
    JumpEntry,
    JumpReturn,
    Padding,
    Relocate,
    Restore,
    Return,
    Selector,
    SelectorEntry,
    Zero,
    ZeroReturn,
}

type Transfer = (u32, bool, Phase);

pub(super) struct CaptureSuffix {
    envelope: Option<Envelope<6>>,
    expanded: Option<ExpandedCapture>,
    phase: Phase,
}

impl CaptureSuffix {
    fn expected(
        &self,
        route: &SourceRecurrentPackedRouteProbe,
        step: &ProfileStepTrace,
    ) -> Result<Transfer, Error> {
        let tape = route.capture_restore_tape;
        let jump = route.eof_jump_address;
        let zero = route.zero_rotate_address;
        let capture = route.capture_word;
        Ok(match self.phase {
            Phase::Return | Phase::Zero | Phase::ZeroReturn => {
                return self.expected_initial(route, step);
            },
            Phase::JumpEntry => (
                zero.saturating_add(1),
                entry_matches(step, tape.saturating_add(3), jump),
                Phase::Relocate,
            ),
            Phase::Relocate => (
                jump,
                jump_matches(
                    step,
                    tape.saturating_add(4),
                    capture.saturating_sub(2),
                ),
                Phase::JumpReturn,
            ),
            Phase::JumpReturn => (
                jump.saturating_add(1),
                entry_matches(
                    step,
                    capture.saturating_sub(2),
                    jump.saturating_add(1),
                ),
                Phase::SelectorEntry,
            ),
            Phase::SelectorEntry => (
                jump.saturating_add(1),
                entry_matches(
                    step,
                    capture.saturating_sub(1),
                    route.selector_address,
                ),
                Phase::Selector,
            ),
            Phase::Selector => (route.selector_address, true, Phase::Selector),
            Phase::Padding | Phase::Restore => {
                return Err(Error::GuestTransitionMismatch);
            },
        })
    }

    fn expected_initial(
        &self,
        route: &SourceRecurrentPackedRouteProbe,
        step: &ProfileStepTrace,
    ) -> Result<Transfer, Error> {
        let tape = route.capture_restore_tape;
        let zero = route.zero_rotate_address;
        let capture = route.capture_word;
        Ok(match self.phase {
            Phase::Return => (
                route.capture_address.saturating_add(3),
                jump_matches(
                    step,
                    capture.saturating_add(3),
                    route.capture_entry_tape.saturating_add(2),
                ),
                Phase::Restore,
            ),
            Phase::Zero => (
                zero,
                read_matches(step, b'*', tape.saturating_add(1), 0)
                    && step.after.registers.accumulator == 0,
                Phase::ZeroReturn,
            ),
            Phase::ZeroReturn => (
                zero.saturating_add(1),
                entry_matches(
                    step,
                    tape.saturating_add(2),
                    zero.saturating_add(1),
                ),
                Phase::JumpEntry,
            ),
            Phase::JumpEntry
            | Phase::JumpReturn
            | Phase::Padding
            | Phase::Relocate
            | Phase::Restore
            | Phase::Selector
            | Phase::SelectorEntry => {
                return Err(Error::GuestTransitionMismatch);
            },
        })
    }

    pub(super) fn new(envelope: Option<Envelope<6>>) -> Self {
        Self {
            envelope,
            expanded: envelope.is_none().then(ExpandedCapture::new),
            phase: Phase::Padding,
        }
    }

    pub(super) fn observe(
        &mut self,
        route: &SourceRecurrentPackedRouteProbe,
        step: &ProfileStepTrace,
        shadow: &SourceAccessTrace,
    ) -> Result<bool, Error> {
        if let Some(expanded) = &mut self.expanded {
            if expanded.observe(route, step, shadow)? {
                self.expanded = None;
                self.phase = Phase::Zero;
            }
            return Ok(false);
        }
        if matches!(self.phase, Phase::Restore) {
            if restore_step(
                step,
                (
                    route.capture_address,
                    route.capture_address.saturating_add(4),
                ),
                (
                    route.capture_entry_tape.saturating_add(2),
                    route.capture_restore_tape,
                ),
                route.zero_rotate_address,
            )? {
                self.envelope
                    .as_ref()
                    .ok_or(Error::InvalidTransitionBinding)?
                    .check_restored(shadow)?;
                self.phase = Phase::Zero;
            }
            return Ok(false);
        }
        if matches!(self.phase, Phase::Padding) {
            self.padding(route, step)?;
            return Ok(false);
        }
        self.transfer(route, step)
    }

    fn padding(
        &mut self,
        route: &SourceRecurrentPackedRouteProbe,
        step: &ProfileStepTrace,
    ) -> Result<(), Error> {
        let offset = step
            .before
            .registers
            .code_pointer
            .saturating_sub(route.capture_address);
        if !(1..=2).contains(&offset)
            || step.before.registers.data_pointer
                != route.capture_word.saturating_add(offset)
            || step.decoded != Some(b'o')
        {
            return Err(Error::GuestTransitionMismatch);
        }
        if offset == 2 {
            self.phase = Phase::Return;
        }
        Ok(())
    }

    fn transfer(
        &mut self,
        route: &SourceRecurrentPackedRouteProbe,
        step: &ProfileStepTrace,
    ) -> Result<bool, Error> {
        let (site, valid, next) = self.expected(route, step)?;
        if step.before.registers.code_pointer != site || !valid {
            return Err(Error::GuestTransitionMismatch);
        }
        if matches!(self.phase, Phase::Selector) {
            return Ok(true);
        }
        self.phase = next;
        Ok(false)
    }
}
