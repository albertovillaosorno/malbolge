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
//   - Finite source-bound joined raw-byte and parity dispatch receipts.
// - Must-Not:
//   - Authorize publication or claim complete source-frame placement.
// - Allows:
//   - Inputs: independently projected source effects and physical accesses.
//   - Outputs: ordered actual capture, lookup and branch-entry receipts.
//   - Side effects: none.
// - Split-When:
//   - Additional physical directory representations need distinct witnesses.
// - Merge-When:
//   - General recurrent control admission subsumes the joined directory.

//! Authenticate the joined low-nibble and parity directory on a real trace.

#[path = "source_recurrent_packed_access_restoration.rs"]
mod packed_access_restoration;

#[path = "source_recurrent_packed_arithmetic.rs"]
mod packed_arithmetic;

#[path = "source_recurrent_packed_capture_suffix.rs"]
mod packed_capture_suffix;

#[path = "source_recurrent_packed_cleanup_suffix.rs"]
mod packed_cleanup_suffix;

#[path = "source_recurrent_packed_directory.rs"]
mod packed_directory;

#[path = "source_recurrent_packed_expanded_capture.rs"]
mod packed_expanded_capture;

#[path = "source_recurrent_packed_input_prefix.rs"]
mod packed_input_prefix;

#[path = "source_recurrent_packed_terminal.rs"]
mod packed_terminal;

#[path = "source_recurrent_projected_nibble.rs"]
mod projected_nibble;

use std::collections::{BTreeMap, BTreeSet};

use malbolge::{
    ProfileStepTrace, TraceInput, current_profile, decode_profile_instruction,
    profile_crazy,
};
pub use packed_arithmetic::SourceRecurrentPackedArithmeticCheckpoint;
use packed_arithmetic::{
    ArithmeticTrace, Preparation, branch_words, frame_effect,
};
use packed_capture_suffix::CaptureSuffix;
use packed_cleanup_suffix::CleanupSuffix;
use packed_directory::{AccessContext, DirectorySeal};
use packed_input_prefix::{Envelope, InputEntry, InputEnvelope, InputPrefix};
pub use packed_terminal::SourceRecurrentPackedTerminalCheckpoint;
use packed_terminal::{
    CONSTANT_SPAN, COPY_SPAN, ENTRY_SPAN, STAGE_SPAN, TerminalTrace,
    table_addresses,
};
use projected_nibble::{
    HighRoute, fallback_directory, high_directory, is_exception,
};

use super::super::{Effect, Error, ProjectedIo};
use super::{SourceAccessTrace, SourceRecurrentPackedProbe, encode};

const RECORD_STRIDE: u32 = 5;
const LOW_MASK: u32 = 15;

type DataRoles = Vec<(u32, u32)>;

/// Proposed physical control placement for the joined packed input route.
#[derive(Clone, Copy, Debug)]
pub struct SourceRecurrentPackedRouteProbe {
    /// Ordered physical operations: six folds, right rotate, counter rotate.
    pub arithmetic_sites: [u32; 8],
    /// Actual recurrent counter/phase data-jump instruction.
    pub branch_address: u32,
    /// Crazy instruction that captures the full raw input word.
    pub capture_address: u32,
    /// Route tape cell entering the capture envelope after input restoration.
    pub capture_entry_tape: u32,
    /// Last cell of the capture restoration tape.
    pub capture_restore_tape: u32,
    /// Restored capture word, disjoint from the carried state.
    pub capture_word: u32,
    /// Entry of the final guest-initialized right-word restoration fold.
    pub cleanup_entry: u32,
    /// Paired-jump return tape after the final restoration fold.
    pub cleanup_return_tape: u32,
    /// Data destination for restoration after the increment.
    pub cleanup_route: u32,
    /// Paired crazy instruction used for immutable arithmetic seeds.
    pub constant_fold_address: u32,
    /// Expanded counter word initialized according to source parity.
    pub counter_word: u32,
    /// Indirect code target selected on exhausted input.
    pub eof_entry: u32,
    /// Shared EOF branch data-jump instruction.
    pub eof_jump_address: u32,
    /// EOF directory record base.
    pub eof_record: u32,
    /// Data route selected on exhausted input.
    pub eof_route: u32,
    /// Indirect code target selected on an even input byte.
    pub even_entry: u32,
    /// Data route selected on an even input byte.
    pub even_route: u32,
    /// Indirect code target selected for an ambiguous quotient.
    pub exception_entry: u32,
    /// Physical entry tape for the exact raw fallback capture fold.
    pub exception_fold_tape: u32,
    /// Record reached when a quotient group spans two high nibbles.
    pub exception_record: u32,
    /// Physical route selecting the exact raw fallback directory.
    pub exception_route: u32,
    /// Optional entry for the guest-written two-cycle capture envelope.
    pub expanded_capture_entry: Option<u32>,
    /// Data destination for the completed half-adder rounds.
    pub finish_route: u32,
    /// Shared continuation reached after the high-nibble seed load.
    pub high_continuation: u32,
    /// Indirect code target after the high-nibble seed load.
    pub high_entry: u32,
    /// First of sixteen five-word high-nibble records.
    pub high_records: u32,
    /// Data destination for the second, increment phase.
    pub increment_route: u32,
    /// Base of the recurrent input preparation tape.
    pub input_route: u32,
    /// Physical data pointer at the actual input instruction.
    pub input_word: u32,
    /// Crazy instruction loading an immutable nibble seed.
    pub load_address: u32,
    /// First of sixteen five-word low-nibble records.
    pub low_records: u32,
    /// Indirect code target selected on an odd input byte.
    pub odd_entry: u32,
    /// Data route selected on an odd input byte.
    pub odd_route: u32,
    /// Physical output instruction of the factored EOF routine.
    pub output_address: u32,
    /// First of seven terminal constant words at four-word spacing.
    pub output_constants: u32,
    /// Terminal scratch copy of the packed checksum.
    pub output_copy_word: u32,
    /// First instruction of the contiguous factored terminal conversion.
    pub output_entry: u32,
    /// Terminal contribution staging word.
    pub output_stage_word: u32,
    /// Expanded phase word controlling the increment and cleanup passes.
    pub phase_word: u32,
    /// Physical start of the counter and projection preparation tape.
    pub projection_counter_tape: u32,
    /// Shared data destination after either parity preparation.
    pub projection_join_route: u32,
    /// Expanded word used to project the raw byte onto its ternary quotient.
    pub projection_word: u32,
    /// Expanded right operand containing the two packed nibble contributions.
    pub right_word: u32,
    /// Shared return tape of the first right-word fold in the round.
    pub round_return_tape: u32,
    /// Data destination for another half-adder round.
    pub round_route: u32,
    /// First of the two consecutive raw directory data jumps.
    pub selector_address: u32,
    /// Physical rotate instruction that loads zero before the raw selector.
    pub zero_rotate_address: u32,
}

impl SourceRecurrentPackedRouteProbe {
    pub(super) fn capture_entry(&self) -> u32 {
        self.expanded_capture_entry
            .unwrap_or_else(|| self.capture_address.saturating_sub(1))
    }

    pub(super) const fn entries(&self) -> [(u32, u32); 5] {
        [
            (self.eof_route, self.eof_entry),
            (self.even_route, self.even_entry),
            (self.exception_route, self.exception_entry),
            (self.high_continuation, self.high_entry),
            (self.odd_route, self.odd_entry),
        ]
    }

    fn entry_target(&self, landing: u32) -> Result<u32, Error> {
        self.entries()
            .into_iter()
            .find_map(|(address, target)| {
                (address == landing).then_some(target)
            })
            .ok_or(Error::InvalidTransitionBinding)
    }
}

/// One actual source guard and optional parity arm with physical dispatch.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SourceRecurrentPackedRouteCheckpoint {
    /// Authenticated physical half-adder frame receipt, absent at EOF.
    pub arithmetic: Option<SourceRecurrentPackedArithmeticCheckpoint>,
    /// Exact completed recurrent backedge, absent at EOF.
    pub backedge_index: Option<usize>,
    /// Actual trace index of the full raw input capture.
    pub capture_index: usize,
    /// Actual final indirect jump restoring the capture envelope.
    pub capture_restore_index: usize,
    /// Actual parity-dependent counter store index, absent at EOF.
    pub counter_store_index: Option<usize>,
    /// Actual raw directory address read by the second selector jump.
    pub directory_address: u32,
    /// Actual physical jump selecting the source arm or EOF route.
    pub dispatch_index: usize,
    /// Actual route-entry indirect code jump.
    pub entry_index: usize,
    /// Actual post-indirect code pointer for the guard/parity route.
    pub entry_target: u32,
    /// Actual fallback indirect entry index, only for ambiguous quotients.
    pub exception_entry_index: Option<usize>,
    /// Actual fallback code pointer, only for ambiguous quotients.
    pub exception_entry_target: Option<u32>,
    /// Canonical signed EOF predicate SSA identity.
    pub guard_condition: u32,
    /// Canonical selected guard successor.
    pub guard_target: u32,
    /// Quotient directory address, absent at EOF.
    pub high_directory: Option<u32>,
    /// Actual data relocation to the shared high continuation, absent at EOF.
    pub high_dispatch_index: Option<usize>,
    /// Actual indirect entry into the shared high continuation, absent at EOF.
    pub high_entry_index: Option<usize>,
    /// Actual post-indirect code pointer for the shared high continuation.
    pub high_entry_target: Option<u32>,
    /// Exact raw fallback directory address, only for ambiguous quotients.
    pub high_fallback_directory: Option<u32>,
    /// Authenticated high-nibble seed load index, absent at EOF.
    pub high_load_index: Option<usize>,
    /// Actual high-nibble operand store index, absent at EOF.
    pub high_store_index: Option<usize>,
    /// Actual preceding input instruction index.
    pub input_index: usize,
    /// Actual indirect jump completing the restored input envelope.
    pub input_restore_index: usize,
    /// Actual data pointer on entry into the selected route.
    pub landing: u32,
    /// Actual low-nibble operand store index, absent at EOF.
    pub low_store_index: Option<usize>,
    /// Canonical parity predicate, absent at EOF.
    pub parity_condition: Option<u32>,
    /// Canonical selected parity arm, absent at EOF.
    pub parity_target: Option<u32>,
    /// Independently evaluated input bits, including signed EOF.
    pub signed_bits: u32,
    /// Canonical predecessor's signed input SSA result.
    pub source_read: u32,
    /// Actual factored output conversion, only present at EOF.
    pub terminal: Option<SourceRecurrentPackedTerminalCheckpoint>,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Phase {
    Arithmetic,
    Capture,
    Cleanup,
    Directory,
    Dispatch,
    Enter,
    High,
    Indirect,
    Load,
    Selector,
    Terminal,
}

struct PendingRoute {
    arithmetic: Option<ArithmeticTrace>,
    checkpoint: SourceRecurrentPackedRouteCheckpoint,
    cleanup: Option<CleanupSuffix>,
    encoded: u32,
    high: Option<HighRoute>,
    phase: Phase,
    prefix: InputPrefix,
    raw: u32,
    record: u32,
    seed: Option<u32>,
    suffix: CaptureSuffix,
    terminal: Option<TerminalTrace>,
}

pub(super) struct PackedRouteTrace {
    capture_envelope: Option<Envelope<6>>,
    pub(super) checkpoints: Vec<SourceRecurrentPackedRouteCheckpoint>,
    directory: DirectorySeal,
    geometry: SourceRecurrentPackedRouteProbe,
    input_entry: InputEntry,
    input_envelope: InputEnvelope,
    left_word: u32,
    pending: Option<PendingRoute>,
}

impl PendingRoute {
    fn access_context(&self) -> AccessContext {
        match self.phase {
            Phase::Arithmetic
                if self
                    .arithmetic
                    .as_ref()
                    .is_some_and(ArithmeticTrace::branch_pending) =>
            {
                AccessContext::ArithmeticBranch
            },
            Phase::Arithmetic => AccessContext::ArithmeticBody,
            Phase::Cleanup => AccessContext::Between,
            Phase::Terminal => AccessContext::Terminal,
            Phase::Directory | Phase::Dispatch => AccessContext::InputDispatch,
            Phase::Enter | Phase::Indirect => AccessContext::InputEntry,
            Phase::Load => AccessContext::InputSeed,
            Phase::High => self
                .high
                .as_ref()
                .map_or(AccessContext::InputIdle, HighRoute::access_context),
            Phase::Capture | Phase::Selector => AccessContext::InputIdle,
        }
    }

    fn capture(
        &mut self,
        geometry: &SourceRecurrentPackedRouteProbe,
        (step, shadow): (&ProfileStepTrace, &SourceAccessTrace),
        index: usize,
    ) -> Result<(), Error> {
        if !self.prefix.observe(geometry, step, shadow)? {
            return Ok(());
        }
        if step.before.registers.accumulator != self.raw
            || step.after.registers.accumulator != self.encoded
            || !read_matches(step, b'p', geometry.capture_word, capture_mask())
        {
            return Err(Error::GuestGuardMismatch);
        }
        self.checkpoint.capture_index = index;
        let distance = usize::try_from(
            geometry
                .capture_address
                .saturating_sub(geometry.capture_entry()),
        )
        .map_err(|_error| Error::InvalidTransitionBinding)?;
        self.checkpoint.input_restore_index =
            index.saturating_sub(distance.saturating_add(1));
        self.phase = Phase::Selector;
        Ok(())
    }

    fn check_order(
        &self,
        geometry: &SourceRecurrentPackedRouteProbe,
        step: &ProfileStepTrace,
    ) -> Result<(), Error> {
        // Capture and projection may change only during their input
        // conversion and restoration phases.
        if !matches!(
            self.phase,
            Phase::Capture | Phase::High | Phase::Arithmetic
        ) && capture_store(step, geometry.capture_word)
        {
            return Err(Error::GuestGuardMismatch);
        }
        if !matches!(self.phase, Phase::High | Phase::Arithmetic)
            && capture_store(step, geometry.projection_word)
        {
            return Err(Error::GuestTransitionMismatch);
        }
        if self.phase != Phase::Dispatch && route_jump(step, geometry) {
            return Err(Error::GuestTransitionMismatch);
        }
        if self.phase == Phase::Terminal
            && [
                geometry.counter_word,
                geometry.phase_word,
                geometry.right_word,
            ]
            .into_iter()
            .any(|address| capture_store(step, address))
        {
            return Err(Error::GuestTransitionMismatch);
        }
        Ok(())
    }

    fn checkpoint(
        event: ProjectedIo,
        index: usize,
        (encoded, landing): (u32, u32),
    ) -> Result<SourceRecurrentPackedRouteCheckpoint, Error> {
        let guard = event.guard.ok_or(Error::InvalidGuardBinding)?;
        Ok(SourceRecurrentPackedRouteCheckpoint {
            arithmetic: None,
            backedge_index: None,
            capture_index: 0,
            capture_restore_index: 0,
            counter_store_index: None,
            directory_address: encoded.saturating_add(1),
            dispatch_index: 0,
            entry_index: 0,
            entry_target: 0,
            exception_entry_index: None,
            exception_entry_target: None,
            guard_condition: guard.condition,
            guard_target: guard.target,
            high_directory: None,
            high_dispatch_index: None,
            high_entry_index: None,
            high_entry_target: None,
            high_fallback_directory: None,
            high_load_index: None,
            high_store_index: None,
            input_index: index,
            input_restore_index: 0,
            landing,
            low_store_index: None,
            parity_condition: event.transition.map(|value| value.condition),
            parity_target: event.transition.map(|value| value.source_target),
            signed_bits: guard.signed_bits,
            source_read: guard.read_result,
            terminal: None,
        })
    }

    fn directory(
        &mut self,
        geometry: &SourceRecurrentPackedRouteProbe,
        step: &ProfileStepTrace,
    ) -> Result<(), Error> {
        if step.before.registers.code_pointer
            != geometry.selector_address.saturating_add(1)
            || !jump_matches(
                step,
                self.checkpoint.directory_address,
                self.record.saturating_add(1),
            )
        {
            return Err(Error::GuestGuardMismatch);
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
        let (address, field) = if self.seed.is_some() {
            (geometry.load_address.saturating_add(1), 3u32)
        } else {
            (geometry.eof_jump_address, 2u32)
        };
        if step.before.registers.code_pointer != address
            || !jump_matches(
                step,
                self.record.saturating_add(field),
                self.checkpoint.landing,
            )
        {
            return Err(Error::GuestTransitionMismatch);
        }
        self.checkpoint.dispatch_index = index;
        self.phase = Phase::Enter;
        Ok(())
    }

    fn enter(
        &mut self,
        geometry: &SourceRecurrentPackedRouteProbe,
        step: &ProfileStepTrace,
        index: usize,
    ) -> Result<(), Error> {
        let address = if self.seed.is_some() {
            geometry.load_address.saturating_add(2)
        } else {
            geometry.eof_jump_address.saturating_add(1)
        };
        let target = geometry.entry_target(self.checkpoint.landing)?;
        if step.before.registers.code_pointer != address
            || !entry_matches(step, self.checkpoint.landing, target)
        {
            return Err(Error::GuestTransitionMismatch);
        }
        self.checkpoint.entry_index = index;
        self.checkpoint.entry_target = step.after.registers.code_pointer;
        Ok(())
    }

    fn indirect(
        &mut self,
        geometry: &SourceRecurrentPackedRouteProbe,
        step: &ProfileStepTrace,
    ) -> Result<(), Error> {
        let target = if self.seed.is_some() {
            geometry.load_address
        } else {
            geometry.eof_jump_address
        };
        if step.before.registers.code_pointer
            != geometry.selector_address.saturating_add(2)
            || !read_matches(
                step,
                b'i',
                self.record.saturating_add(1),
                target.saturating_sub(1),
            )
            || step.after.registers.code_pointer != target
        {
            return Err(Error::GuestTransitionMismatch);
        }
        self.phase = if self.seed.is_some() {
            Phase::Load
        } else {
            Phase::Dispatch
        };
        Ok(())
    }

    fn load(
        &mut self,
        geometry: &SourceRecurrentPackedRouteProbe,
        step: &ProfileStepTrace,
    ) -> Result<(), Error> {
        let seed = self.seed.ok_or(Error::GuestTransitionMismatch)?;
        if step.before.registers.code_pointer != geometry.load_address
            || step.before.registers.accumulator != 0
            || step.after.registers.accumulator != seed
            || !read_matches(step, b'p', self.record.saturating_add(2), seed)
        {
            return Err(Error::GuestTransitionMismatch);
        }
        self.phase = Phase::Dispatch;
        Ok(())
    }

    fn new(
        geometry: &SourceRecurrentPackedRouteProbe,
        event: ProjectedIo,
        (index, left_word): (usize, u32),
        (prefix, suffix): (InputPrefix, CaptureSuffix),
    ) -> Result<Self, Error> {
        let Effect::Input(input) = event.effect else {
            return Err(Error::InvalidGuardBinding);
        };
        let (raw, record, seed, landing) = match input {
            TraceInput::Byte(byte) => {
                let transition =
                    event.transition.ok_or(Error::InvalidTransitionBinding)?;
                let nibble = u32::from(byte) & LOW_MASK;
                let record = geometry
                    .low_records
                    .saturating_add(nibble.saturating_mul(RECORD_STRIDE));
                let seed = encode(byte & 15).saturating_add(40);
                let landing = match transition.parity {
                    0 => geometry.even_route,
                    1 => geometry.odd_route,
                    _ => return Err(Error::InvalidTransitionBinding),
                };
                (u32::from(byte), record, Some(seed), landing)
            },
            TraceInput::EndOfInput => {
                if event.transition.is_some() {
                    return Err(Error::InvalidTransitionBinding);
                }
                (
                    current_profile().eof_word(),
                    geometry.eof_record,
                    None,
                    geometry.eof_route,
                )
            },
        };
        let encoded = capture(raw);
        Ok(Self {
            arithmetic: match input {
                TraceInput::Byte(_) => {
                    Some(ArithmeticTrace::new(geometry, left_word, event)?)
                },
                TraceInput::EndOfInput => None,
            },
            checkpoint: Self::checkpoint(event, index, (encoded, landing))?,
            cleanup: None,
            encoded,
            high: match input {
                TraceInput::Byte(byte) => Some(HighRoute::new(byte, geometry)),
                TraceInput::EndOfInput => None,
            },
            phase: Phase::Capture,
            prefix,
            raw,
            record,
            seed,
            suffix,
            terminal: match input {
                TraceInput::EndOfInput => {
                    Some(TerminalTrace::new(geometry, left_word, event)?)
                },
                TraceInput::Byte(_) => None,
            },
        })
    }

    fn observe(
        &mut self,
        geometry: &SourceRecurrentPackedRouteProbe,
        (step, shadow): (&ProfileStepTrace, &SourceAccessTrace),
        index: usize,
    ) -> Result<bool, Error> {
        self.check_order(geometry, step)?;
        match self.phase {
            Phase::Arithmetic => {
                let arithmetic = self
                    .arithmetic
                    .as_mut()
                    .ok_or(Error::GuestTransitionMismatch)?;
                if let Some(receipt) =
                    arithmetic.observe(geometry, (step, shadow), index)?
                {
                    self.checkpoint.arithmetic = Some(receipt);
                    self.cleanup = Some(CleanupSuffix::new(geometry, step)?);
                    self.phase = Phase::Cleanup;
                }
            },
            Phase::Capture => {
                self.capture(geometry, (step, shadow), index)?;
            },
            Phase::Cleanup => {
                let cleanup = self
                    .cleanup
                    .as_mut()
                    .ok_or(Error::GuestTransitionMismatch)?;
                if cleanup.observe(geometry, (step, shadow))? {
                    self.checkpoint.backedge_index = Some(index);
                    return Ok(true);
                }
            },
            Phase::Directory => self.directory(geometry, step)?,
            Phase::Dispatch => self.dispatch(geometry, step, index)?,
            Phase::Enter => {
                self.enter(geometry, step, index)?;
                self.phase = if let Some(high) = &mut self.high {
                    high.begin_low(geometry, step)?;
                    Phase::High
                } else {
                    Phase::Terminal
                };
            },
            Phase::High => {
                self.observe_high(geometry, (step, shadow), index)?;
            },
            Phase::Indirect => self.indirect(geometry, step)?,
            Phase::Load => self.load(geometry, step)?,
            Phase::Selector => {
                self.selector(geometry, (step, shadow), index)?;
            },
            Phase::Terminal => self
                .terminal
                .as_mut()
                .ok_or(Error::GuestTransitionMismatch)?
                .observe(geometry, step, index)?,
        }
        Ok(false)
    }

    fn observe_high(
        &mut self,
        geometry: &SourceRecurrentPackedRouteProbe,
        (step, shadow): (&ProfileStepTrace, &SourceAccessTrace),
        index: usize,
    ) -> Result<(), Error> {
        let high = self.high.as_mut().ok_or(Error::GuestTransitionMismatch)?;
        if high.observe(geometry, (step, shadow), index)? {
            self.arithmetic
                .as_mut()
                .ok_or(Error::GuestTransitionMismatch)?
                .begin_shared_return(high.finish_apply()?)?;
            self.checkpoint.high_directory = Some(high.directory);
            self.checkpoint.high_dispatch_index = high.dispatch_index;
            self.checkpoint.high_entry_index = high.entry_index;
            self.checkpoint.high_entry_target = high.entry_target;
            self.checkpoint.exception_entry_index = high.exception_entry_index;
            self.checkpoint.exception_entry_target =
                high.exception_entry_target;
            self.checkpoint.high_fallback_directory = high.fallback;
            self.checkpoint.high_load_index = high.load_index;
            self.checkpoint.low_store_index = high.low_store_index;
            self.checkpoint.counter_store_index = high.counter_store_index;
            self.checkpoint.high_store_index = Some(index);
            self.phase = Phase::Arithmetic;
        }
        Ok(())
    }

    fn permits_frame_read(
        &self,
        geometry: &SourceRecurrentPackedRouteProbe,
        left_word: u32,
        step: &ProfileStepTrace,
    ) -> bool {
        let Some(read) = step.memory_reads.data else {
            return false;
        };
        match self.phase {
            Phase::Arithmetic => {
                self.arithmetic
                    .as_ref()
                    .is_some_and(|arithmetic| !arithmetic.branch_pending())
                    && frame_effect(step, left_word, geometry)
            },
            Phase::Capture => {
                read.address == geometry.capture_word
                    && step.decoded == Some(b'p')
            },
            Phase::High => self
                .high
                .as_ref()
                .is_some_and(|high| high.permits_frame_read(geometry, step)),
            Phase::Selector => {
                read.address == geometry.capture_word
                    && step.decoded == Some(b'j')
                    && step.before.registers.code_pointer
                        == geometry.selector_address
            },
            Phase::Terminal => {
                [
                    left_word,
                    geometry.output_copy_word,
                    geometry.output_stage_word,
                ]
                .contains(&read.address)
                    && matches!(step.decoded, Some(b'p' | b'*' | b'j'))
            },
            Phase::Cleanup
            | Phase::Directory
            | Phase::Dispatch
            | Phase::Enter
            | Phase::Indirect
            | Phase::Load => false,
        }
    }

    fn selector(
        &mut self,
        geometry: &SourceRecurrentPackedRouteProbe,
        (step, shadow): (&ProfileStepTrace, &SourceAccessTrace),
        index: usize,
    ) -> Result<(), Error> {
        if !self.suffix.observe(geometry, step, shadow)? {
            return Ok(());
        }
        if !jump_matches(
            step,
            geometry.capture_word,
            self.checkpoint.directory_address,
        ) {
            return Err(Error::GuestGuardMismatch);
        }
        self.checkpoint.capture_restore_index = index.saturating_sub(7);
        self.phase = Phase::Directory;
        Ok(())
    }
}

impl PackedRouteTrace {
    fn aliases_frame_code(&self, step: &ProfileStepTrace) -> bool {
        let route = &self.geometry;
        let frame = [
            route.capture_word,
            route.counter_word,
            route.output_copy_word,
            route.output_stage_word,
            route.phase_word,
            route.projection_word,
            route.right_word,
        ];
        frame.contains(&step.before.registers.code_pointer)
            || step
                .memory_reads
                .encryption
                .is_some_and(|read| frame.contains(&read.address))
            || step
                .memory_delta
                .encryption
                .is_some_and(|write| frame.contains(&write.address))
    }

    pub(super) fn check_boundary(
        &self,
        shadow: &SourceAccessTrace,
    ) -> Result<(), Error> {
        let route = &self.geometry;
        let twos = current_profile().eof_word();
        let ones = twos.div_euclid(2);
        if shadow.word(route.capture_word)? != capture_mask() {
            return Err(Error::GuestGuardMismatch);
        }
        for (address, value) in [
            (route.counter_word, twos.saturating_sub(9)),
            (route.output_copy_word, ones),
            (route.output_stage_word, ones),
            (route.phase_word, twos.saturating_sub(3u32.pow(13))),
            (route.projection_word, ones.saturating_sub(1)),
            (route.right_word, ones.saturating_add(40)),
        ] {
            if shadow.word(address)? != value {
                return Err(Error::GuestTransitionMismatch);
            }
        }
        self.input_envelope.check_boundary(
            self.capture_envelope,
            route,
            shadow,
        )?;
        if route.expanded_capture_entry.is_some() {
            packed_expanded_capture::check_boundary(route, shadow)?;
        }
        packed_cleanup_suffix::check_boundary(route, shadow)?;
        packed_arithmetic::check_boundary(route, self.left_word, shadow)?;
        projected_nibble::check_boundary(route, shadow)?;
        packed_access_restoration::RestorationLayout::new(route)?
            .check(route, shadow)?;
        self.directory.check_boundary(shadow)
    }

    pub(super) fn finish(&self) -> Result<(), Error> {
        if self.pending.is_some()
            || self.checkpoints.last().is_none_or(|last| {
                last.signed_bits != u32::MAX || last.terminal.is_none()
            })
        {
            return Err(Error::GuestGuardMismatch);
        }
        Ok(())
    }

    pub(super) fn new(
        geometry: &SourceRecurrentPackedRouteProbe,
        state: &SourceRecurrentPackedProbe<'_>,
    ) -> Result<Self, Error> {
        Ok(Self {
            capture_envelope: if geometry.expanded_capture_entry.is_some() {
                None
            } else {
                Some(Envelope::new(state, geometry.capture_address)?)
            },
            checkpoints: Vec::new(),
            directory: DirectorySeal::new(geometry, state.word_address)?,
            geometry: *geometry,
            input_entry: InputEntry::Idle,
            input_envelope: InputEnvelope::new(state, state.input_address)?,
            left_word: state.word_address,
            pending: None,
        })
    }

    pub(super) fn observe(
        &mut self,
        (step, shadow): (&ProfileStepTrace, &SourceAccessTrace),
        index: usize,
        event: Option<ProjectedIo>,
    ) -> Result<(), Error> {
        self.observe_frame(step)?;
        let prior_entry = self.input_entry;
        self.input_entry =
            prior_entry.observe(self.input_envelope, &self.geometry, step);
        if event
            .is_some_and(|reached| matches!(reached.effect, Effect::Input(_)))
            && (prior_entry != InputEntry::Relocated
                || self.checkpoints.last().is_some_and(|last| {
                    last.backedge_index
                        .and_then(|backedge| backedge.checked_add(3))
                        != Some(index)
                }))
        {
            return Err(Error::GuestTransitionMismatch);
        }
        if let Some(reached) = event {
            return self.observe_io(step, index, reached);
        }
        if let Some(pending) = &mut self.pending {
            if !matches!(pending.phase, Phase::Arithmetic | Phase::Terminal)
                && (capture_store(step, self.left_word)
                    || capture_store(step, self.geometry.phase_word))
            {
                return Err(Error::GuestTransitionMismatch);
            }
            if pending.observe(&self.geometry, (step, shadow), index)? {
                self.checkpoints.push(pending.checkpoint);
                self.pending = None;
            }
        } else if !self.checkpoints.is_empty()
            && (self
                .checkpoints
                .last()
                .is_some_and(|last| last.arithmetic.is_some())
                && frame_effect(step, self.left_word, &self.geometry)
                || route_jump(step, &self.geometry)
                || (step.decoded == Some(b'j')
                    && step.before.registers.code_pointer
                        == self.geometry.selector_address)
                || (step.decoded == Some(b'p')
                    && step.before.registers.code_pointer
                        == self.geometry.load_address))
        {
            return Err(Error::GuestTransitionMismatch);
        }
        Ok(())
    }

    fn observe_frame(&self, step: &ProfileStepTrace) -> Result<(), Error> {
        if self.aliases_frame_code(step) {
            return Err(Error::GuestTransitionMismatch);
        }
        let runtime = self.pending.as_ref().map_or_else(
            || (!self.checkpoints.is_empty()).then_some(AccessContext::Between),
            |pending| Some(pending.access_context()),
        );
        let terminal_active = runtime == Some(AccessContext::Terminal)
            || (self
                .checkpoints
                .last()
                .is_some_and(|last| last.terminal.is_some())
                && step.decoded == Some(b'v')
                && step.before.registers.code_pointer
                    == self.geometry.output_address.saturating_add(1));
        if !packed_terminal::code_access_matches(
            &self.geometry,
            step,
            terminal_active,
        ) {
            return Err(Error::GuestTransitionMismatch);
        }
        self.directory.observe(step, runtime)?;
        if runtime.is_some()
            && step.memory_reads.data.is_some_and(|read| {
                [
                    self.left_word,
                    self.geometry.capture_word,
                    self.geometry.counter_word,
                    self.geometry.output_copy_word,
                    self.geometry.output_stage_word,
                    self.geometry.phase_word,
                    self.geometry.projection_word,
                    self.geometry.right_word,
                ]
                .contains(&read.address)
            })
            && self.pending.as_ref().is_none_or(|pending| {
                !pending.permits_frame_read(
                    &self.geometry,
                    self.left_word,
                    step,
                )
            })
        {
            return Err(Error::GuestTransitionMismatch);
        }
        Ok(())
    }

    fn observe_io(
        &mut self,
        step: &ProfileStepTrace,
        index: usize,
        reached: ProjectedIo,
    ) -> Result<(), Error> {
        if matches!(reached.effect, Effect::Output(_)) {
            return self.output(step, index, reached);
        }
        if self.pending.is_some() {
            return Err(Error::GuestGuardMismatch);
        }
        if matches!(reached.effect, Effect::Input(_)) {
            self.pending = Some(PendingRoute::new(
                &self.geometry,
                reached,
                (index, self.left_word),
                (
                    self.input_envelope.begin(&self.geometry, step)?,
                    CaptureSuffix::new(self.capture_envelope),
                ),
            )?);
        }
        Ok(())
    }

    fn output(
        &mut self,
        step: &ProfileStepTrace,
        index: usize,
        event: ProjectedIo,
    ) -> Result<(), Error> {
        let mut pending =
            self.pending.take().ok_or(Error::GuestTransitionMismatch)?;
        if pending.phase != Phase::Terminal {
            return Err(Error::GuestTransitionMismatch);
        }
        let terminal = pending
            .terminal
            .as_mut()
            .ok_or(Error::GuestTransitionMismatch)?;
        pending.checkpoint.terminal =
            Some(terminal.output(&self.geometry, step, (event, index))?);
        self.checkpoints.push(pending.checkpoint);
        Ok(())
    }
}

fn capture(raw: u32) -> u32 {
    profile_crazy(capture_mask(), raw, current_profile().word_trits())
}

const fn capture_mask() -> u32 {
    current_profile()
        .eof_word()
        .div_euclid(2)
        .saturating_add(26_244)
}

fn capture_store(step: &ProfileStepTrace, address: u32) -> bool {
    matches!(step.decoded, Some(b'p' | b'*'))
        && step
            .memory_reads
            .data
            .is_some_and(|read| read.address == address)
}

fn entry_matches(step: &ProfileStepTrace, address: u32, target: u32) -> bool {
    read_matches(step, b'i', address, target.saturating_sub(1))
        && step.after.registers.code_pointer == target
}

fn jump_matches(step: &ProfileStepTrace, address: u32, landing: u32) -> bool {
    read_matches(step, b'j', address, landing.saturating_sub(1))
        && step.after.registers.data_pointer == landing
}

fn read_matches(
    step: &ProfileStepTrace,
    opcode: u8,
    address: u32,
    value: u32,
) -> bool {
    step.decoded == Some(opcode)
        && step.before.registers.data_pointer == address
        && step
            .memory_reads
            .data
            .is_some_and(|read| read.address == address && read.value == value)
}

fn route_jump(
    step: &ProfileStepTrace,
    route: &SourceRecurrentPackedRouteProbe,
) -> bool {
    step.decoded == Some(b'j')
        && [route.even_route, route.odd_route, route.eof_route]
            .contains(&step.after.registers.data_pointer)
}

fn validate_code(
    state: &SourceRecurrentPackedProbe<'_>,
    route: &SourceRecurrentPackedRouteProbe,
) -> Result<(), Error> {
    let source = state.io.physical_source;
    packed_terminal::validate_code(route, source)?;
    let mut code = vec![
        (route.branch_address.saturating_sub(1), b'j'),
        (route.branch_address, b'j'),
        (route.branch_address.saturating_add(1), b'i'),
        (state.input_address.saturating_sub(1), b'j'),
        (state.input_address, b'/'),
        (state.input_address.saturating_add(1), b'j'),
        (state.input_address.saturating_add(2), b'i'),
        (route.constant_fold_address, b'p'),
        (route.constant_fold_address.saturating_add(1), b'i'),
        (route.eof_jump_address, b'j'),
        (route.eof_jump_address.saturating_add(1), b'i'),
        (route.load_address, b'p'),
        (route.load_address.saturating_add(1), b'j'),
        (route.load_address.saturating_add(2), b'i'),
        (route.selector_address, b'j'),
        (route.selector_address.saturating_add(1), b'j'),
        (route.selector_address.saturating_add(2), b'i'),
        (route.output_entry, b'j'),
        (route.output_address, b'<'),
        (route.output_address.saturating_add(1), b'v'),
        (route.zero_rotate_address, b'*'),
        (route.zero_rotate_address.saturating_add(1), b'i'),
    ];
    if route.expanded_capture_entry.is_none() {
        code.extend([
            (route.capture_address.saturating_sub(1), b'j'),
            (route.capture_address, b'p'),
            (route.capture_address.saturating_add(1), b'o'),
            (route.capture_address.saturating_add(2), b'o'),
            (route.capture_address.saturating_add(3), b'j'),
            (route.capture_address.saturating_add(4), b'i'),
        ]);
    }
    for (index, (address, opcode)) in code.iter().copied().enumerate() {
        if address != route.output_entry
            && (route.output_entry..route.output_address).contains(&address)
        {
            return Err(Error::InvalidTransitionBinding);
        }
        let value = usize::try_from(address)
            .ok()
            .and_then(|site| source.get(site))
            .copied()
            .ok_or(Error::InvalidTransitionBinding)?;
        if decode_profile_instruction(u32::from(value), address) != Some(opcode)
            || code.get(..index).is_none_or(|prefix| {
                prefix.iter().any(|&(prior, _)| prior == address)
            })
        {
            return Err(Error::InvalidTransitionBinding);
        }
    }
    Ok(())
}

fn input_tape_width(
    route: &SourceRecurrentPackedRouteProbe,
) -> Result<u32, Error> {
    if route.capture_entry_tape < route.input_route.saturating_add(3)
        || route.capture_restore_tape
            < route.capture_entry_tape.saturating_add(2)
    {
        return Err(Error::InvalidTransitionBinding);
    }
    route
        .capture_restore_tape
        .checked_sub(route.input_route)
        .and_then(|width| width.checked_add(5))
        .ok_or(Error::InvalidTransitionBinding)
}

fn data_roles(
    route: &SourceRecurrentPackedRouteProbe,
) -> Result<DataRoles, Error> {
    let tape_width = input_tape_width(route)?;
    Ok(vec![
        (route.eof_record, 3),
        (route.eof_route, ENTRY_SPAN),
        (route.even_route, 3),
        (route.exception_fold_tape, 3),
        (route.exception_record, 3),
        (route.exception_route, 1),
        (route.high_records, 16 * RECORD_STRIDE),
        (route.input_route, tape_width),
        (route.input_word, 2),
        (route.low_records, 16 * RECORD_STRIDE),
        (route.odd_route, 3),
        (route.output_constants, CONSTANT_SPAN),
        (route.output_copy_word, COPY_SPAN),
        (route.output_stage_word, STAGE_SPAN),
        (route.round_return_tape, 1),
    ])
}

fn validate_data(
    state: &SourceRecurrentPackedProbe<'_>,
    route: &SourceRecurrentPackedRouteProbe,
) -> Result<(), Error> {
    let extent = u32::try_from(state.io.physical_source.len())
        .map_err(|_error| Error::InvalidTransitionBinding)?;
    let limit = current_profile().memory_words();
    let mut roles = data_roles(route)?;
    let [cleanup_code, _, cleanup_tape] = packed_cleanup_suffix::spans(route)?;
    let [odd_code, right, capture, counter, projection] =
        projected_nibble::spans(route)?;
    // Both low-nibble arms and the cleanup share the right operand;
    // both ordinary and exceptional capture share the capture operand.
    // Reserve each union once, using the widest proven envelope.
    roles.extend([
        cleanup_code,
        cleanup_tape,
        right,
        capture,
        counter,
        projection,
    ]);
    roles.extend(
        projected_nibble::preparation_tapes(route).map(|tape| (tape, 3)),
    );
    roles.extend(
        projected_nibble::constant_preparations(route).map(Preparation::span),
    );
    roles.extend(projected_nibble::selector_tapes(route).map(|tape| (tape, 2)));
    roles.extend(projected_nibble::parity_join_spans(route));
    roles.extend(
        packed_access_restoration::RestorationLayout::new(route)?.spans(route),
    );
    if let Some(entry) = route.expanded_capture_entry {
        let [code, _] = packed_expanded_capture::spans(route, entry)?;
        roles.push(code);
    }
    roles.extend(packed_arithmetic::frame_spans(route, state.word_address)?);
    roles.extend(packed_arithmetic::tape_spans(route)?);
    for (_, target) in route.entries() {
        if target == 0
            || target >= limit
            || roles.iter().any(|&(start, width)| {
                (start..start.saturating_add(width)).contains(&target)
            })
        {
            return Err(Error::InvalidTransitionBinding);
        }
    }
    roles.extend(packed_arithmetic::code_spans(route)?);
    roles.push(odd_code);
    roles.sort_unstable();
    let mut end = extent;
    for (start, width) in roles.iter().copied() {
        if start < end {
            return Err(Error::InvalidTransitionBinding);
        }
        end = start
            .checked_add(width)
            .ok_or(Error::InvalidTransitionBinding)?;
        if end > limit {
            return Err(Error::InvalidTransitionBinding);
        }
    }
    validate_directory(extent, limit, &roles, route)
}

fn in_directory_range(
    address: u32,
    (extent, limit): (u32, u32),
    roles: &[(u32, u32)],
) -> bool {
    (extent..limit).contains(&address)
        && !roles.iter().any(|&(start, width)| {
            (start..start.saturating_add(width)).contains(&address)
        })
}

// Raw, projected and fallback directories must be disjoint. Quotient
// aliases are permitted only when they select the same high record or
// the shared exact-fallback record.
fn validate_directory(
    extent: u32,
    limit: u32,
    roles: &[(u32, u32)],
    route: &SourceRecurrentPackedRouteProbe,
) -> Result<(), Error> {
    let valid = |address| in_directory_range(address, (extent, limit), roles);
    let mut exact = BTreeSet::new();
    for raw in (0..=u32::from(u8::MAX)).chain([current_profile().eof_word()]) {
        let address = capture(raw).saturating_add(1);
        if !valid(address) || !exact.insert(address) {
            return Err(Error::InvalidTransitionBinding);
        }
    }
    for address in table_addresses()
        .chain(branch_words(route).map(|(address, _, _)| address))
    {
        if !valid(address) || !exact.insert(address) {
            return Err(Error::InvalidTransitionBinding);
        }
    }
    let mut projected = BTreeMap::new();
    for byte in 0..=u8::MAX {
        let address = high_directory(byte);
        let record = if is_exception(byte) {
            let fallback = fallback_directory(byte);
            if !valid(fallback) || !exact.insert(fallback) {
                return Err(Error::InvalidTransitionBinding);
            }
            route.exception_record
        } else {
            route.high_records.saturating_add(
                u32::from(byte >> 4u32).saturating_mul(RECORD_STRIDE),
            )
        };
        if !valid(address)
            || projected
                .insert(address, record)
                .is_some_and(|prior| prior != record)
        {
            return Err(Error::InvalidTransitionBinding);
        }
    }
    if projected.keys().any(|address| exact.contains(address)) {
        return Err(Error::InvalidTransitionBinding);
    }
    Ok(())
}

pub(super) fn validate_route(
    state: &SourceRecurrentPackedProbe<'_>,
    route: &SourceRecurrentPackedRouteProbe,
) -> Result<(), Error> {
    if route.round_return_tape <= route.round_route
        || route.round_return_tape >= route.finish_route
        || route.arithmetic_sites[3].checked_sub(18) != Some(route.even_entry)
        || route.projection_join_route <= route.odd_route.saturating_add(13)
        || route.projection_counter_tape <= route.projection_join_route
        || route.projection_counter_tape.saturating_add(28)
            >= route.exception_route
        || route.exception_fold_tape.saturating_sub(9) <= route.exception_route
        || route.exception_fold_tape.saturating_add(7) >= route.round_route
    {
        return Err(Error::InvalidTransitionBinding);
    }
    validate_data(state, route)?;
    validate_code(state, route)
}
