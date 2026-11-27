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
//   - Complete input-directory and terminal-table word authentication.
// - Must-Not:
//   - Claim complete control placement or authorize publication.
// - Allows:
//   - Inputs: admitted route geometry and authenticated physical effects.
//   - Outputs: initialized directory and table invariants.
//   - Side effects: none.
// - Split-When:
//   - Another physical directory representation needs distinct rules.
// - Merge-When:
//   - General recurrent control admission covers these directory words.

use std::collections::BTreeMap;

use malbolge::{ProfileStepTrace, current_profile};

use super::packed_terminal::{constant_words, relocation_words, table_words};
use super::{
    Error, RECORD_STRIDE, SourceAccessTrace, SourceRecurrentPackedRouteProbe,
    branch_words, capture, encode, fallback_directory, high_directory,
    is_exception,
};

#[derive(Clone, Copy, Eq, PartialEq)]
enum Access {
    ArithmeticDispatch,
    ArithmeticEntry,
    Dispatch,
    Entry,
    Seed,
    TerminalContinuation,
    TerminalEntry,
    TerminalSeed,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum AccessContext {
    ArithmeticBody,
    ArithmeticBranch,
    Between,
    InputDispatch,
    InputEntry,
    InputIdle,
    InputSeed,
    Terminal,
}

#[derive(Clone, Copy, Eq, PartialEq)]
struct SealedWord {
    access: Access,
    value: u32,
}

pub(super) struct DirectorySeal {
    seed_site: u32,
    words: BTreeMap<u32, SealedWord>,
}

impl Access {
    fn permits(
        self,
        step: &ProfileStepTrace,
        context: AccessContext,
        seed_site: u32,
    ) -> bool {
        match self {
            Self::ArithmeticDispatch => {
                step.decoded == Some(b'j')
                    && context == AccessContext::ArithmeticBranch
            },
            Self::ArithmeticEntry => {
                step.decoded == Some(b'i')
                    && context == AccessContext::ArithmeticBranch
            },
            Self::Dispatch => {
                step.decoded == Some(b'j')
                    && context == AccessContext::InputDispatch
            },
            Self::Entry => {
                step.decoded == Some(b'i')
                    && context == AccessContext::InputEntry
            },
            Self::Seed => {
                step.decoded == Some(b'p')
                    && context == AccessContext::InputSeed
                    && step.before.registers.code_pointer == seed_site
                    && step.before.registers.accumulator == 0
            },
            Self::TerminalContinuation => {
                step.decoded == Some(b'j') && context == AccessContext::Terminal
            },
            Self::TerminalEntry => {
                step.decoded == Some(b'i') && context == AccessContext::Terminal
            },
            Self::TerminalSeed => {
                step.decoded == Some(b'*') && context == AccessContext::Terminal
            },
        }
    }
}

impl DirectorySeal {
    pub(super) fn check_boundary(
        &self,
        shadow: &SourceAccessTrace,
    ) -> Result<(), Error> {
        for (&address, word) in &self.words {
            if shadow.word(address)? != word.value {
                return Err(Error::GuestTransitionMismatch);
            }
        }
        Ok(())
    }

    fn input_entries(
        &mut self,
        route: &SourceRecurrentPackedRouteProbe,
    ) -> Result<(), Error> {
        for byte in 0..=u8::MAX {
            let low = record(route.low_records, byte & 15);
            let high = record(route.high_records, byte >> 4u32);
            self.insert(
                capture(u32::from(byte)).saturating_add(1),
                low,
                Access::Dispatch,
            )?;
            let projected = if is_exception(byte) {
                self.insert(fallback_directory(byte), high, Access::Dispatch)?;
                route.exception_record
            } else {
                high
            };
            self.insert(high_directory(byte), projected, Access::Dispatch)?;
        }
        self.insert(
            capture(current_profile().eof_word()).saturating_add(1),
            route.eof_record,
            Access::Dispatch,
        )
    }

    fn insert(
        &mut self,
        address: u32,
        value: u32,
        access: Access,
    ) -> Result<(), Error> {
        let word = SealedWord { access, value };
        if self
            .words
            .insert(address, word)
            .is_some_and(|old| old != word)
        {
            return Err(Error::InvalidTransitionBinding);
        }
        Ok(())
    }

    fn invalid_access(
        &self,
        step: &ProfileStepTrace,
        context: AccessContext,
    ) -> bool {
        step.memory_reads.data.is_some_and(|read| {
            self.words.get(&read.address).is_some_and(|word| {
                !word.access.permits(step, context, self.seed_site)
            })
        }) || step.memory_delta.data.is_some_and(|write| {
            self.words.get(&write.address).is_some_and(|word| {
                !(context == AccessContext::Terminal
                    && word.access == Access::TerminalSeed
                    && step.decoded == Some(b'*'))
            })
        })
    }

    pub(super) fn new(
        route: &SourceRecurrentPackedRouteProbe,
        left: u32,
    ) -> Result<Self, Error> {
        let mut seal = Self {
            seed_site: route.load_address,
            words: BTreeMap::new(),
        };
        seal.input_entries(route)?;
        seal.records(route)?;
        seal.insert(
            route.eof_route.saturating_add(1),
            route.output_entry.saturating_sub(1),
            Access::TerminalEntry,
        )?;
        for (address, value) in constant_words(route.output_constants) {
            seal.insert(address, value, Access::TerminalSeed)?;
        }
        for (address, value) in relocation_words(route, left) {
            seal.insert(address, value, Access::TerminalContinuation)?;
        }
        for (address, value, consumable) in table_words(route.output_stage_word)
        {
            let access = if consumable {
                Access::TerminalSeed
            } else {
                Access::TerminalContinuation
            };
            seal.insert(address, value, access)?;
        }
        for (address, value, dispatch) in branch_words(route) {
            seal.insert(
                address,
                value,
                if dispatch {
                    Access::ArithmeticDispatch
                } else {
                    Access::ArithmeticEntry
                },
            )?;
        }
        for (landing, target) in route.entries() {
            seal.insert(landing, target.saturating_sub(1), Access::Entry)?;
        }
        if route
            .entries()
            .into_iter()
            .any(|(_, target)| seal.words.contains_key(&target))
        {
            return Err(Error::InvalidTransitionBinding);
        }
        Ok(seal)
    }

    pub(super) fn observe(
        &self,
        step: &ProfileStepTrace,
        runtime: Option<AccessContext>,
    ) -> Result<(), Error> {
        let sealed = |address| self.words.contains_key(&address);
        if sealed(step.before.registers.code_pointer)
            || step
                .memory_reads
                .encryption
                .is_some_and(|read| sealed(read.address))
            || step
                .memory_delta
                .encryption
                .is_some_and(|write| sealed(write.address))
            || runtime.is_some_and(|context| self.invalid_access(step, context))
        {
            return Err(Error::GuestTransitionMismatch);
        }
        Ok(())
    }

    fn records(
        &mut self,
        route: &SourceRecurrentPackedRouteProbe,
    ) -> Result<(), Error> {
        for nibble in 0..16u8 {
            let low = record(route.low_records, nibble);
            let high = record(route.high_records, nibble);
            let landing = if nibble.is_multiple_of(2) {
                route.even_route
            } else {
                route.odd_route
            };
            let load = route.load_address.saturating_sub(1);
            for (address, value, access) in [
                (low.saturating_add(1), load, Access::Entry),
                (
                    low.saturating_add(2),
                    encode(nibble).saturating_add(40),
                    Access::Seed,
                ),
                (
                    low.saturating_add(3),
                    landing.saturating_sub(1),
                    Access::Dispatch,
                ),
                (high.saturating_add(1), load, Access::Entry),
                (high.saturating_add(2), encode(nibble << 4u32), Access::Seed),
                (
                    high.saturating_add(3),
                    route.high_continuation.saturating_sub(1),
                    Access::Dispatch,
                ),
            ] {
                self.insert(address, value, access)?;
            }
        }
        for (base, landing) in [
            (route.eof_record, route.eof_route),
            (route.exception_record, route.exception_route),
        ] {
            self.insert(
                base.saturating_add(1),
                route.eof_jump_address.saturating_sub(1),
                Access::Entry,
            )?;
            self.insert(
                base.saturating_add(2),
                landing.saturating_sub(1),
                Access::Dispatch,
            )?;
        }
        Ok(())
    }
}

fn record(base: u32, nibble: u8) -> u32 {
    base.saturating_add(u32::from(nibble).saturating_mul(RECORD_STRIDE))
}
