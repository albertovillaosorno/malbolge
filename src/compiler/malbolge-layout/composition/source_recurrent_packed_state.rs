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
//   - Finite packed source-phi state and physical store correspondence.
// - Must-Not:
//   - Authorize publication or claim complete SSA placement.
// - Allows:
//   - Inputs: admitted typed source, packed state location and actual guest.
//   - Outputs: source-derived read-boundary state and store receipts.
//   - Side effects: isolated normative VM execution.
// - Split-When:
//   - Multiple packed source values require independent tracking.
// - Merge-When:
//   - General source-frame admission covers the packed representation.

//! Check a packed byte-valued source phi at every real input boundary.

#[path = "source_recurrent_packed_route.rs"]
mod source_recurrent_packed_route;

use malbolge::{
    ProfileMachine, ProfileStepTrace, current_profile,
    decode_profile_instruction,
};
use source_recurrent_packed_route::{PackedRouteTrace, validate_route};
pub use source_recurrent_packed_route::{
    SourceRecurrentPackedArithmeticCheckpoint,
    SourceRecurrentPackedRouteCheckpoint, SourceRecurrentPackedRouteProbe,
    SourceRecurrentPackedTerminalCheckpoint,
};

use super::super::super::source_recurrent_access_trace::SourceAccessTrace;
use super::{
    Effect, Error, GuardPlan, ParityPlan, ProjectedIo, ProjectionPlans,
    ReplayJournal, SourceProjection, SourceRecurrentIoProbe,
    SourceRecurrentIoProof, StatePlan, TernaryCfgFunction, admit_probe,
    project_function, project_function_with_plans,
};

/// Proposed physical placement of one packed unsigned source loop phi.
#[derive(Clone, Copy, Debug)]
pub struct SourceRecurrentPackedProbe<'source> {
    /// Coalesced physical input instruction.
    pub input_address: u32,
    /// Independently admitted source and complete physical guest request.
    pub io: SourceRecurrentIoProbe<'source>,
    /// Canonical loop-header block containing the selected phi.
    pub loop_header: u32,
    /// Selected unsigned phi result, not a physical address.
    pub phi_result: u32,
    /// Physical expanded memory word holding the reversed eight-bit plane.
    pub word_address: u32,
}

/// One source-derived state checkpoint before an actual input instruction.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SourceRecurrentPackedCheckpoint {
    /// Source predecessor containing the matched read.
    pub block: u32,
    /// Source read operation ordinal.
    pub ordinal: u32,
    /// Actual source SSA incoming value for the selected phi.
    pub source_value: u32,
    /// Zero-based physical input instruction index.
    pub trace_index: usize,
    /// Independently evaluated source byte value.
    pub value: u8,
    /// Exact packed physical word before the read.
    pub word: u32,
    /// Last actual arithmetic store index since the prior read or load.
    pub write_index: usize,
    /// Code address of that authenticated arithmetic store.
    pub write_site: u32,
}

/// Finite packed state correspondence, not complete translation validation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SourceRecurrentPackedProof {
    /// Exact checkpoints in chronological order, including true EOF.
    pub checkpoints: Vec<SourceRecurrentPackedCheckpoint>,
    /// Complete source/guest I/O and halt correspondence.
    pub io: SourceRecurrentIoProof,
    /// Selected canonical loop header.
    pub loop_header: u32,
    /// Selected source phi result.
    pub phi_result: u32,
    /// Physical packed state word.
    pub word_address: u32,
}

/// Finite state, signed guard, joined dispatch and arithmetic correspondence.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SourceRecurrentPackedRouteProof {
    /// Actual selected branch entries in the same physical I/O trace.
    pub routes: Vec<SourceRecurrentPackedRouteCheckpoint>,
    /// Independently evaluated carried state and I/O receipt.
    pub state: SourceRecurrentPackedProof,
}

struct PackedReplay {
    routes: Option<PackedRouteTrace>,
    state: SourceRecurrentPackedProof,
}

struct PackedTrace {
    address: u32,
    checkpoints: Vec<SourceRecurrentPackedCheckpoint>,
    input_address: u32,
    last_store: Option<(usize, u32)>,
    routes: Option<PackedRouteTrace>,
    shadow: SourceAccessTrace,
}

impl PackedTrace {
    fn checkpoint(
        &mut self,
        event: ProjectedIo,
        trace: &ProfileStepTrace,
        index: usize,
    ) -> Result<(), Error> {
        let expected = event.state.ok_or(Error::InvalidStateBinding)?;
        let word = self.shadow.word(self.address)?;
        if trace.before.registers.code_pointer != self.input_address
            || word != encode(expected.value)
        {
            return Err(Error::GuestStateMismatch);
        }
        if let Some(routes) = &self.routes {
            routes.check_boundary(&self.shadow)?;
        }
        let (write_index, write_site) = self
            .last_store
            .take()
            .ok_or(Error::MissingGuestStateStore)?;
        self.checkpoints.push(SourceRecurrentPackedCheckpoint {
            block: event.block,
            ordinal: event.ordinal,
            source_value: expected.source_value,
            trace_index: index,
            value: expected.value,
            word,
            write_index,
            write_site,
        });
        Ok(())
    }

    fn new(
        probe: &SourceRecurrentPackedProbe<'_>,
        route: Option<&SourceRecurrentPackedRouteProbe>,
    ) -> Result<Self, Error> {
        Ok(Self {
            address: probe.word_address,
            checkpoints: Vec::new(),
            input_address: probe.input_address,
            last_store: None,
            routes: route
                .map(|geometry| PackedRouteTrace::new(geometry, probe))
                .transpose()?,
            shadow: SourceAccessTrace::new(
                probe.io.physical_source,
                probe.io.input,
            )?,
        })
    }

    fn observe(
        &mut self,
        trace: &ProfileStepTrace,
        index: usize,
        event: Option<ProjectedIo>,
    ) -> Result<(), Error> {
        // A carried data word must not also act as executable code.
        if trace.before.registers.code_pointer == self.address
            || trace
                .memory_reads
                .encryption
                .is_some_and(|read| read.address == self.address)
            || trace
                .memory_delta
                .encryption
                .is_some_and(|write| write.address == self.address)
        {
            return Err(Error::GuestStateMismatch);
        }
        if let Some(read) =
            event.filter(|reached| matches!(reached.effect, Effect::Input(_)))
        {
            self.checkpoint(read, trace, index)?;
        }
        self.shadow.observe(
            trace,
            index,
            event.map(|reached| reached.effect),
        )?;
        if let Some(routes) = &mut self.routes {
            routes.observe((trace, &self.shadow), index, event)?;
        }
        if matches!(trace.decoded, Some(b'p' | b'*'))
            && trace
                .memory_reads
                .data
                .is_some_and(|read| read.address == self.address)
        {
            // An identity arithmetic store still has an authenticated
            // physical operand even if there is no changed-word delta.
            self.last_store =
                Some((index, trace.before.registers.code_pointer));
        }
        Ok(())
    }
}

fn encode(value: u8) -> u32 {
    // Fixed representation: unused trits are one, and bit i is encoded
    // by trit 7-i (one for zero, two for one). Do not use candidate tables.
    let mut bits = value;
    let mut plane = 0u32;
    for _ in 0..8u8 {
        plane = plane.saturating_mul(3).saturating_add(u32::from(bits & 1));
        bits >>= 1u32;
    }
    current_profile()
        .eof_word()
        .div_euclid(2)
        .saturating_add(plane)
}

fn project(
    function: &TernaryCfgFunction,
    probe: &SourceRecurrentPackedProbe<'_>,
    route: Option<&SourceRecurrentPackedRouteProbe>,
) -> Result<SourceProjection, Error> {
    let state =
        StatePlan::for_phi(function, probe.loop_header, probe.phi_result)?;
    if let Some(geometry) = route {
        validate_route(probe, geometry)?;
        let guard = GuardPlan::new(function, probe.loop_header)?;
        let parity = ParityPlan::for_phi(
            function,
            probe.loop_header,
            guard.phi,
            probe.phi_result,
        )?;
        project_function_with_plans(
            function,
            probe.io.input,
            &ProjectionPlans {
                guard: Some(&guard),
                state: Some(&state),
                transition: Some(&parity),
            },
        )
    } else {
        project_function(function, probe.io.input, Some(&state))
    }
}

fn validate(probe: &SourceRecurrentPackedProbe<'_>) -> Result<(), Error> {
    let source = probe.io.physical_source;
    let input = usize::try_from(probe.input_address)
        .ok()
        .and_then(|index| source.get(index))
        .copied()
        .ok_or(Error::InvalidStateBinding)?;
    let extent = u32::try_from(source.len())
        .map_err(|_error| Error::InvalidStateBinding)?;
    if probe.word_address < extent
        || probe.word_address >= current_profile().memory_words()
        || decode_profile_instruction(u32::from(input), probe.input_address)
            != Some(current_profile().input_instruction())
    {
        return Err(Error::InvalidStateBinding);
    }
    Ok(())
}

fn observe(
    audit: &mut PackedTrace,
    journal: &mut ReplayJournal,
    projected: &SourceProjection,
    step: &ProfileStepTrace,
) -> Result<(), Error> {
    let index = journal.trace_index;
    let event = if step.input.is_some() || step.output.is_some() {
        projected.events.get(journal.observations.len()).copied()
    } else {
        None
    };
    journal.observe(step, projected);
    if let Some(error) = journal.failed {
        return Err(error);
    }
    audit.observe(step, index, event)
}

/// Verify one byte-valued source phi in a fixed reversed ternary bit plane.
///
/// The source evaluator independently selects the incoming SSA values. A
/// fresh normative VM supplies actual I/O and arithmetic stores; a separate
/// source-loaded shadow authenticates every reached memory/register effect
/// and final memory image. No source-projected value is supplied to the VM.
///
/// # Errors
///
/// Refuses invalid source/geometry, resource exhaustion, incorrect I/O,
/// mismatched packed state, missing stores and inconsistent physical replay.
/// This finite witness does not authorize compilation or publication.
pub fn verify_source_recurrent_packed_state(
    probe: &SourceRecurrentPackedProbe<'_>,
) -> Result<SourceRecurrentPackedProof, Error> {
    verify_packed(probe, None).map(|replay| replay.state)
}

/// Verify the same packed state plus exact joined raw input dispatch.
///
/// The canonical signed guard and add/XOR parity arm are independently
/// selected. The guest must capture the raw input, use its directory entry,
/// load the exact low-nibble seed and enter the selected parity route.
/// The verifier also checks its counter initialization, quotient directory
/// and exact fallback, high seed load and both operand stores. Each byte
/// must execute both source-bound packed arithmetic phases and restore the
/// arithmetic frame. At EOF, both factored contribution lookups and the
/// full output word must agree with the final source phi. This is finite
/// evidence, not full source-frame admission or permission to publish.
///
/// # Errors
///
/// Refuses invalid source or control geometry, resource exhaustion,
/// incorrect state/I/O, and any inconsistent or missing physical dispatch.
pub fn verify_source_recurrent_packed_route(
    state: &SourceRecurrentPackedProbe<'_>,
    route: &SourceRecurrentPackedRouteProbe,
) -> Result<SourceRecurrentPackedRouteProof, Error> {
    let replay = verify_packed(state, Some(route))?;
    let routes = replay.routes.ok_or(Error::GuestGuardMismatch)?;
    let terminal = routes
        .checkpoints
        .last()
        .and_then(|entry| entry.terminal)
        .ok_or(Error::GuestTransitionMismatch)?;
    if replay.state.io.guest_halt_address
        != route.output_address.saturating_add(1)
        || terminal.output_index.saturating_add(2)
            != replay.state.io.guest_steps
    {
        return Err(Error::GuestTerminationMismatch);
    }
    Ok(SourceRecurrentPackedRouteProof {
        routes: routes.checkpoints,
        state: replay.state,
    })
}

fn verify_packed(
    probe: &SourceRecurrentPackedProbe<'_>,
    route: Option<&SourceRecurrentPackedRouteProbe>,
) -> Result<PackedReplay, Error> {
    let cfg = admit_probe(probe.io)?;
    validate(probe)?;
    let [function] = cfg.functions.as_slice() else {
        return Err(Error::UnsupportedSourceExecution);
    };
    let projected = project(function, probe, route)?;
    let mut vm = ProfileMachine::from_source(
        current_profile(),
        probe.io.physical_source,
        probe.io.input.to_vec(),
    )
    .map_err(|_error| Error::InvalidGuestExecution)?;
    let mut audit = PackedTrace::new(probe, route)?;
    let mut journal = ReplayJournal::new(None, None, cfg.source_sha256, None);
    let mut failure = None;
    let outcome = vm
        .run_traced(probe.io.step_budget, &mut |step| {
            if failure.is_none() {
                failure =
                    observe(&mut audit, &mut journal, &projected, step).err();
            }
        })
        .map_err(|_error| Error::InvalidGuestExecution)?;
    if let Some(error) = failure {
        return Err(error);
    }
    let proof = journal.finish(outcome, &projected, &vm)?;
    audit.shadow.finish(&vm)?;
    if let Some(routes) = &audit.routes {
        routes.finish()?;
        if routes.checkpoints.len() != audit.checkpoints.len() {
            return Err(Error::GuestGuardMismatch);
        }
    }
    Ok(PackedReplay {
        routes: audit.routes,
        state: SourceRecurrentPackedProof {
            checkpoints: audit.checkpoints,
            io: proof.io,
            loop_header: probe.loop_header,
            phi_result: probe.phi_result,
            word_address: probe.word_address,
        },
    })
}
