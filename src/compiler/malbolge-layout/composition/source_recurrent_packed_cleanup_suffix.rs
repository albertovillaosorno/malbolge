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
//   - Exact expanded cleanup restoration and recurrent input backedge.
// - Must-Not:
//   - Authorize publication or claim complete source-frame placement.
// - Allows:
//   - Inputs: declared physical geometry and authenticated VM accesses.
//   - Outputs: final restored-envelope and backedge receipt.
//   - Side effects: none.
// - Split-When:
//   - Other cleanup envelope shapes require distinct continuation rules.
// - Merge-When:
//   - General source-frame control admission covers these transitions.

use malbolge::ProfileStepTrace;

use super::packed_expanded_capture::{ExpandedEnvelope, ExpandedReturn};
use super::{
    Error, SourceAccessTrace, SourceRecurrentPackedRouteProbe, entry_matches,
    jump_matches,
};

const TAIL: u32 = 6;

type Span = (u32, u32);

#[derive(Clone, Copy)]
enum Phase {
    Entry,
    Relocate,
    Restore,
}

pub(super) struct CleanupSuffix {
    expanded: Option<ExpandedReturn>,
    phase: Phase,
}

impl CleanupSuffix {
    pub(super) const fn new(
        route: &SourceRecurrentPackedRouteProbe,
        step: &ProfileStepTrace,
    ) -> Result<Self, Error> {
        if step.before.registers.code_pointer != envelope(route).operation() {
            return Err(Error::GuestTransitionMismatch);
        }
        Ok(Self {
            expanded: Some(ExpandedReturn::new(TAIL)),
            phase: Phase::Entry,
        })
    }

    pub(super) fn observe(
        &mut self,
        route: &SourceRecurrentPackedRouteProbe,
        (step, shadow): (&ProfileStepTrace, &SourceAccessTrace),
    ) -> Result<bool, Error> {
        let jump = route.eof_jump_address;
        let tape = route.cleanup_return_tape;
        if let Some(expanded) = &mut self.expanded {
            if expanded.observe(
                envelope(route),
                (jump, tape),
                (step, shadow),
            )? {
                self.expanded = None;
            }
            return Ok(false);
        }
        let (site, valid, next) = match self.phase {
            Phase::Entry => (
                jump.saturating_add(1),
                entry_matches(step, tape.saturating_add(1), jump),
                Phase::Relocate,
            ),
            Phase::Relocate => (
                jump,
                jump_matches(step, tape.saturating_add(2), route.input_route),
                Phase::Restore,
            ),
            Phase::Restore => (
                jump.saturating_add(1),
                entry_matches(step, route.input_route, jump.saturating_add(1)),
                Phase::Restore,
            ),
        };
        if step.before.registers.code_pointer != site || !valid {
            return Err(Error::GuestTransitionMismatch);
        }
        let finished = matches!(self.phase, Phase::Restore);
        self.phase = next;
        Ok(finished)
    }
}

const fn envelope(route: &SourceRecurrentPackedRouteProbe) -> ExpandedEnvelope {
    ExpandedEnvelope::new(route.cleanup_entry, route.right_word, TAIL)
}

pub(super) fn check_boundary(
    route: &SourceRecurrentPackedRouteProbe,
    shadow: &SourceAccessTrace,
) -> Result<(), Error> {
    envelope(route).check_boundary(shadow)?;
    let jump = route.eof_jump_address;
    let tape = route.cleanup_return_tape;
    for (address, expected) in [
        (
            route.right_word.saturating_add(TAIL + 1),
            route.cleanup_entry,
        ),
        (route.right_word.saturating_add(32), jump.saturating_sub(1)),
        (route.right_word.saturating_add(33), tape.saturating_sub(1)),
        (tape, jump),
        (tape.saturating_add(1), jump.saturating_sub(1)),
        (tape.saturating_add(2), route.input_route.saturating_sub(1)),
        (route.input_route, jump),
    ] {
        if shadow.word(address)? != expected {
            return Err(Error::GuestTransitionMismatch);
        }
    }
    Ok(())
}

pub(super) fn spans(
    route: &SourceRecurrentPackedRouteProbe,
) -> Result<[Span; 3], Error> {
    if route.cleanup_return_tape <= route.cleanup_route {
        return Err(Error::InvalidTransitionBinding);
    }
    let [code, data] = envelope(route).spans()?;
    Ok([code, data, (route.cleanup_return_tape, 3)])
}
