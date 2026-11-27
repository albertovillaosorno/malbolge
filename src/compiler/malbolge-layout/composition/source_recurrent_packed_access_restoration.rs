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
//   - Source access-envelope restoration tapes and exact runtime traversal.
// - Must-Not:
//   - Authorize publication or substitute for full source transition proof.
// - Allows:
//   - Inputs: authenticated trace, actual source byte and proposed geometry.
//   - Outputs: authenticated restoration and disjoint tape geometry.
//   - Side effects: none.
// - Split-When:
//   - Additional envelope widths require distinct restoration rules.
// - Merge-When:
//   - General recurrent control admission covers source restoration.

use malbolge::{
    ProfileStepTrace, decode_profile_instruction, encrypt_profile_cell,
};

use super::{
    Error, SourceAccessTrace, SourceRecurrentPackedRouteProbe, entry_matches,
};

// Bound the replay of each two-cell restoration independently of the
// guest execution budget. Geometry determines the exact span, not the
// producer's preparation scheduler.
const MAX_WIDTH: u32 = 4096;

type Span = (u32, u32);

pub(super) struct Restoration {
    current: Tape,
    next: Option<Tape>,
    offset: u32,
    origin: u32,
}

#[derive(Clone, Copy)]
pub(super) struct RestorationLayout {
    load_width: u32,
    selector_width: u32,
}

#[derive(Clone, Copy)]
struct Tape {
    code: u32,
    first: u8,
    start: u32,
    width: u32,
}

impl Restoration {
    pub(super) fn observe(
        &mut self,
        step: &ProfileStepTrace,
        shadow: &SourceAccessTrace,
    ) -> Result<bool, Error> {
        self.current
            .observe(step, shadow, (self.offset, self.origin))?;
        self.offset = self.offset.saturating_add(1);
        if self.offset < self.current.width {
            return Ok(false);
        }
        if let Some(next) = self.next.take() {
            self.origin = self.current.code.saturating_add(2);
            self.current = next;
            self.offset = 0;
            return Ok(false);
        }
        Ok(true)
    }
}

impl RestorationLayout {
    pub(super) const fn both(
        self,
        route: &SourceRecurrentPackedRouteProbe,
        (start, origin): (u32, u32),
    ) -> Restoration {
        Restoration {
            current: self.load(route, start),
            next: Some(
                self.selector(route, start.saturating_add(self.load_width)),
            ),
            offset: 0,
            origin,
        }
    }

    pub(super) fn check(
        self,
        route: &SourceRecurrentPackedRouteProbe,
        shadow: &SourceAccessTrace,
    ) -> Result<(), Error> {
        for start in [
            route.projection_join_route.saturating_add(1),
            route.high_continuation,
        ] {
            self.load(route, start).check(shadow)?;
            self.selector(route, start.saturating_add(self.load_width))
                .check(shadow)?;
        }
        self.selector(route, route.exception_route.saturating_add(1))
            .check(shadow)?;
        let end = self.high_fold(route);
        if shadow.word(end)? != route.arithmetic_sites[0].saturating_sub(19)
            || shadow.word(end.saturating_add(1))?
                != route.right_word.saturating_sub(18)
        {
            return Err(Error::GuestTransitionMismatch);
        }
        Ok(())
    }

    pub(super) const fn fallback(
        self,
        route: &SourceRecurrentPackedRouteProbe,
    ) -> Restoration {
        Restoration {
            current: self
                .selector(route, route.exception_route.saturating_add(1)),
            next: None,
            offset: 0,
            origin: route.eof_jump_address.saturating_add(1),
        }
    }

    pub(super) const fn high_fold(
        self,
        route: &SourceRecurrentPackedRouteProbe,
    ) -> u32 {
        route
            .high_continuation
            .saturating_add(self.load_width)
            .saturating_add(self.selector_width)
    }

    const fn load(
        self,
        route: &SourceRecurrentPackedRouteProbe,
        start: u32,
    ) -> Tape {
        Tape {
            code: route.load_address,
            first: b'p',
            start,
            width: self.load_width,
        }
    }

    pub(super) fn new(
        route: &SourceRecurrentPackedRouteProbe,
    ) -> Result<Self, Error> {
        // The exception tape enters its nine-word constant preparation
        // immediately after restoring the selector. The parity join starts
        // its counter call after restoring both load and selector.
        let selector_width = route
            .exception_fold_tape
            .checked_sub(route.exception_route.saturating_add(10))
            .ok_or(Error::InvalidTransitionBinding)?;
        let load_width = route
            .projection_counter_tape
            .checked_sub(
                route
                    .projection_join_route
                    .saturating_add(1)
                    .saturating_add(selector_width),
            )
            .ok_or(Error::InvalidTransitionBinding)?;
        if !(1..=MAX_WIDTH).contains(&selector_width)
            || !(1..=MAX_WIDTH).contains(&load_width)
        {
            return Err(Error::InvalidTransitionBinding);
        }
        Ok(Self {
            load_width,
            selector_width,
        })
    }

    const fn selector(
        self,
        route: &SourceRecurrentPackedRouteProbe,
        start: u32,
    ) -> Tape {
        Tape {
            code: route.selector_address,
            first: b'j',
            start,
            width: self.selector_width,
        }
    }

    pub(super) const fn spans(
        self,
        route: &SourceRecurrentPackedRouteProbe,
    ) -> [Span; 3] {
        let width = self.load_width.saturating_add(self.selector_width);
        [
            (route.projection_join_route.saturating_add(1), width),
            (route.high_continuation, width.saturating_add(2)),
            (route.exception_route.saturating_add(1), self.selector_width),
        ]
    }
}

impl Tape {
    // The indirect instruction encrypts the selected cell without fetching
    // it. Only an inert second cell may be traversed before the next jump.
    fn advance(self, words: &mut [u32; 2], target: u32) -> Result<u32, Error> {
        let [first, second] = words;
        let second_site = self.code.saturating_add(1);
        let width = if target == self.code && inert(*second, second_site) {
            *first = encrypt_profile_cell(*first)
                .ok_or(Error::GuestTransitionMismatch)?;
            2
        } else if target == second_site {
            1
        } else {
            return Err(Error::GuestTransitionMismatch);
        };
        *second = encrypt_profile_cell(*second)
            .ok_or(Error::GuestTransitionMismatch)?;
        Ok(width)
    }

    fn check(self, shadow: &SourceAccessTrace) -> Result<(), Error> {
        let clean = self.clean(shadow)?;
        let [first, second] = clean;
        let mut dirty = [
            encrypt_profile_cell(first)
                .ok_or(Error::GuestTransitionMismatch)?,
            encrypt_profile_cell(second)
                .ok_or(Error::GuestTransitionMismatch)?,
        ];
        let mut cursor = self.start;
        let end = self.start.saturating_add(self.width);
        while cursor < end {
            let target = shadow.word(cursor)?;
            let consumed = self.advance(&mut dirty, target)?;
            cursor = cursor.saturating_add(consumed);
        }
        if cursor != end || dirty != clean {
            return Err(Error::GuestTransitionMismatch);
        }
        Ok(())
    }

    fn clean(self, shadow: &SourceAccessTrace) -> Result<[u32; 2], Error> {
        let second = self.code.saturating_add(1);
        let end = self.code.saturating_add(2);
        let words = [shadow.word(self.code)?, shadow.word(second)?];
        let [first, next] = words;
        if decode_profile_instruction(first, self.code) != Some(self.first)
            || decode_profile_instruction(next, second) != Some(b'j')
            || decode_profile_instruction(shadow.word(end)?, end) != Some(b'i')
        {
            return Err(Error::GuestTransitionMismatch);
        }
        Ok(words)
    }

    fn observe(
        self,
        step: &ProfileStepTrace,
        shadow: &SourceAccessTrace,
        (offset, origin): (u32, u32),
    ) -> Result<(), Error> {
        let cursor = self.start.saturating_add(offset);
        let site = step.before.registers.code_pointer;
        let end = self.code.saturating_add(2);
        if step.before.registers.data_pointer != cursor
            || step.after.registers.data_pointer != cursor.saturating_add(1)
        {
            return Err(Error::GuestTransitionMismatch);
        }
        let valid = if site == end || (offset == 0 && site == origin) {
            step.memory_reads.data.is_some_and(|read| {
                (self.code..end).contains(&read.value)
                    && entry_matches(step, cursor, read.value.saturating_add(1))
            })
        } else {
            site == self.code.saturating_add(1)
                && step
                    .decoded
                    .is_some_and(|opcode| !b"ji*p/<v".contains(&opcode))
                && step.after.registers.code_pointer == end
        };
        if !valid {
            return Err(Error::GuestTransitionMismatch);
        }
        if offset.saturating_add(1) == self.width {
            if step.after.registers.code_pointer != end {
                return Err(Error::GuestTransitionMismatch);
            }
            let _: [u32; 2] = self.clean(shadow)?;
        }
        Ok(())
    }
}

fn inert(word: u32, site: u32) -> bool {
    decode_profile_instruction(word, site)
        .is_some_and(|opcode| !b"ji*p/<v".contains(&opcode))
}
