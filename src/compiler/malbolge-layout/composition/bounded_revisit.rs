// Copyright:
//   - Copyright © 2026 Alberto Villa Osorno.
// SPDX-License-Identifier:
//   - Apache-2.0
// Confidential:
//   - false
// License-File:
//   - LICENSE
//
// Boundary-Contract:
// - Owns:
//   - Bounded exact-profile path and isolated C-state address admission.
// - Must-Not:
//   - Claim arbitrary input semantics, synthesize C branches, or relax the
//     forward-only layout verifier.
// - Allows:
//   - Inputs: graphical source, one binary input, a complete exact path and
//     independently expected output and input-consumption witnesses.
//   - Outputs: source-bound actual normative guest transition evidence.
//   - Side effects: bounded in-memory VM execution only.
// - Split-When:
//   - A general revisiting layout solver produces independently checked code.
// - Merge-When:
//   - A complete backend admits all nonlinear guest traces under this gate.
// - Summary:
//   - Verifies finite nonlinear paths and unused mutable-state candidates.
// - Description:
//   - Checks a complete finite source path against actual profile VM steps.
// - Usage:
//   - Call `admit_bounded_revisit_layout` with a complete input/path oracle.
// - Defaults:
//   - Rejects unproven paths, profile drift, resource overrun and no revisit.
//

//! Opt-in, input-specific admission of genuine revisiting guest code paths.
//!
//! This is not a source generator, and a successful witness is not a proof
//! for other inputs. The existing linear, forward-only API stays unchanged.

use std::collections::BTreeSet;

use malbolge::{
    ProfileDescriptor, ProfileMachine, ProfileStepTrace, StepOutcome,
    Termination, TraceInput, decode_profile_instruction,
};

use super::LinearProfileIdentity;

/// Hard limit for a source candidate at this independent nonlinear boundary.
pub const MAX_REVISIT_SOURCE_CELLS: usize = 4096;
/// Hard limit for one supplied complete execution-path witness.
pub const MAX_REVISIT_STEPS: usize = 512;
/// Maximum independent, distinct binary streams in one finite guest check.
pub const MAX_REVISIT_CASES: usize = 8;
/// Maximum disjoint reserved data intervals in a finite physical-path proof.
pub const MAX_GUEST_DATA_REGIONS: usize = 8;
/// Maximum total words reserved by a finite physical-path proof.
pub const MAX_GUEST_RESERVED_WORDS: u32 = 4096;

/// One committed guest I/O operation, preserving read/write ordering.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BoundedRevisitIoEffect {
    /// A real VM input instruction, including an attempted read at EOF.
    Input(TraceInput),
    /// An actual output byte committed by the VM.
    Output(u8),
}

/// Zero-based transition index and its committed I/O effect.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BoundedRevisitIoEvent {
    /// Guest effect observed at that transition.
    pub effect: BoundedRevisitIoEffect,
    /// Index into the exact executed code path (including the halt step).
    pub step: u32,
}

/// One instruction-caused guest memory write, excluding XLAT2 encryption.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BoundedRevisitDataWrite {
    /// Exact profile-width data memory address.
    pub address: u32,
    /// Final written word prior to post-instruction code encryption.
    pub after: u32,
    /// Word present before the instruction wrote to guest memory.
    pub before: u32,
    /// Zero-based transition index that committed the data write.
    pub step: u32,
}

/// Every committed physical `p`/`*` store, including unchanged values.
///
/// `after` is the instruction's computed word *before* XLAT2 encryption.
/// When data and encrypted code share an address, the final memory word may
/// instead be the encrypted code word; consumers must retain that distinction.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BoundedRevisitInstructionWrite {
    /// Data-pointer address that the instruction committed to.
    pub address: u32,
    /// Computed instruction result stored before any code encryption.
    pub after: u32,
    /// Operand word read before the instruction's write.
    pub before: u32,
    /// Reached decoded data-writing opcode (`p` or `*`).
    pub opcode: u8,
    /// Actual step in the independently admitted complete guest path.
    pub step: u32,
}

/// Complete, input-specific oracle: code visits, output, byte reads and EOF.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BoundedRevisitExpectation<'input> {
    /// Each executed code address in guest execution order, including halt.
    pub code_positions: &'input [u32],
    /// Exact executed arithmetic data writes, with pre/post word witnesses.
    pub data_writes: &'input [BoundedRevisitDataWrite],
    /// Exact binary guest input, including possible empty input.
    pub input: &'input [u8],
    /// Exact number of successful guest input bytes consumed before halt.
    pub input_consumed: usize,
    /// All committed input instructions, including attempts at EOF.
    pub input_events: &'input [TraceInput],
    /// Exact source-ordered guest I/O effects, anchored to executed steps.
    pub io_events: &'input [BoundedRevisitIoEvent],
    /// Independently expected bytes written by the guest.
    pub output: &'input [u8],
}

/// An admitted, input-specific complete guest path; it may revisit cells.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BoundedRevisitLayout {
    code_positions: Vec<u32>,
    data_positions: Vec<u32>,
    data_read_positions: Vec<Option<u32>>,
    data_writes: Vec<BoundedRevisitDataWrite>,
    encrypted_positions: Vec<Option<u32>>,
    input: Vec<u8>,
    input_consumed: usize,
    input_events: Vec<TraceInput>,
    instruction_writes: Vec<BoundedRevisitInstructionWrite>,
    io_events: Vec<BoundedRevisitIoEvent>,
    memory_words: u32,
    mutation_targets: Vec<u32>,
    output: Vec<u8>,
    profile_fingerprint: &'static str,
    profile_id: &'static str,
    source: Vec<u8>,
}

impl BoundedRevisitLayout {
    /// Actual ordered code addresses, which may repeat.
    #[must_use]
    pub fn code_positions(&self) -> &[u32] {
        &self.code_positions
    }

    /// Actual data-pointer address at entry to each guest transition.
    #[must_use]
    pub fn data_positions(&self) -> &[u32] {
        &self.data_positions
    }

    /// Actual guest data-memory read addresses, absent on steps without a
    /// data-cell read. Unlike the data pointer, these are normative read
    /// events and can establish isolation of a future mutable state frame.
    #[must_use]
    pub fn data_read_positions(&self) -> &[Option<u32>] {
        &self.data_read_positions
    }

    /// Actual guest data writes, distinct from automatic code encryption.
    #[must_use]
    pub fn data_writes(&self) -> &[BoundedRevisitDataWrite] {
        &self.data_writes
    }

    /// Actual code-encryption addresses, or none on the halting step.
    #[must_use]
    pub fn encrypted_positions(&self) -> &[Option<u32>] {
        &self.encrypted_positions
    }

    /// Exact independently admitted binary input, including unread suffixes.
    #[must_use]
    pub fn input(&self) -> &[u8] {
        &self.input
    }

    /// Successful input bytes actually consumed by the guest.
    #[must_use]
    pub const fn input_consumed(&self) -> usize {
        self.input_consumed
    }

    /// Exact committed guest reads, including EOF attempts without a byte.
    #[must_use]
    pub fn input_events(&self) -> &[TraceInput] {
        &self.input_events
    }

    /// Every reached physical data-store effect, retaining the opcode,
    /// complete pre/post word and step even for an idempotent `p`/`*`.
    /// The source and profile were verified by normative guest execution.
    #[must_use]
    pub fn instruction_writes(&self) -> &[BoundedRevisitInstructionWrite] {
        &self.instruction_writes
    }

    /// Exact committed I/O order, including the step of each EOF attempt.
    #[must_use]
    pub fn io_events(&self) -> &[BoundedRevisitIoEvent] {
        &self.io_events
    }

    /// Every reached `p`/`*` destination, even when the guest writes the
    /// word already present and the trace has no changed-value delta.
    #[must_use]
    pub fn mutation_targets(&self) -> &[u32] {
        &self.mutation_targets
    }

    /// Exactly the guest bytes committed before the observed halt.
    #[must_use]
    pub fn output(&self) -> &[u8] {
        &self.output
    }

    /// Exact versioned target-profile fingerprint of the normative path.
    #[must_use]
    pub const fn profile_fingerprint(&self) -> &str {
        self.profile_fingerprint
    }

    /// Exact verified guest target profile ID.
    #[must_use]
    pub const fn profile_id(&self) -> &str {
        self.profile_id
    }

    /// Exact admitted graphical guest source, without a capsule wrapper.
    #[must_use]
    pub fn source(&self) -> &[u8] {
        &self.source
    }
}

/// A physical guest-memory interval reserved exclusively for data writes.
///
/// Ranges are half-open and use absolute target-word addresses. Callers must
/// submit intervals in increasing non-overlapping order; code is never data.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BoundedGuestDataRegion {
    /// First unreserved address immediately after the data interval.
    pub end_exclusive: u32,
    /// Inclusive first reserved guest-memory word.
    pub start: u32,
}

/// A physical-path data footprint did not fit declared isolated reservations.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BoundedGuestRegionsError {
    /// A reached instruction fetch or post-instruction encryption uses data.
    CodeDataCollision,
    /// Ranges are empty, unordered, overlapping, in code, outside the target,
    /// or exceed the finite interval/word ceilings.
    InvalidRegions,
    /// No full isolated state frame fits the verified target address space.
    NoStateFrameSpace,
    /// A reached helper data read or write touches a reserved state frame.
    StateDataAccessCollision,
    /// A reached mutating instruction targets an unreserved data word.
    UnreservedWrite,
}

/// Stable reason a bounded, input-specific nonlinear witness was not admitted.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BoundedRevisitError {
    /// Runtime guest data mutation differs from the independent oracle.
    DataWritesMismatch,
    /// The normative machine refuses to load this source under the profile.
    GuestLoad,
    /// A guest transition cannot commit successfully.
    GuestStep,
    /// Guest input consumption differs from the independent oracle.
    InputConsumptionMismatch,
    /// Actual byte/EOF input attempts differ from the supplied event sequence.
    InputEventsMismatch,
    /// Complete physical instruction-write effects disagree with a separate
    /// source/guest operation oracle, including unchanged-value stores.
    InstructionWritesMismatch,
    /// A multi-input check needs 2..8 distinct input streams.
    InvalidBatch,
    /// The caller supplied no complete, resource-bounded path oracle.
    InvalidExpectation,
    /// The raw graphical source is invalid or outside its finite bound.
    InvalidSource,
    /// Guest I/O events occur in a different order or at different steps.
    IoEventsMismatch,
    /// The observed path has no repeated code address.
    NotRevisiting,
    /// Guest output differs from the independent output oracle.
    OutputMismatch,
    /// The actual guest path differs from the supplied ordered path oracle.
    PathMismatch,
    /// Exact canonical target-profile identity is inconsistent.
    ProfileMismatch,
    /// Guest halts before the expected last step or fails to halt there.
    TerminationMismatch,
}

/// Compare every reached `p`/`*` against a complete, independent write oracle.
///
/// Includes idempotent stores missing from changed-memory deltas. The source
/// and profile are those admitted by the normative guest, not a host-simulated
/// transition.
///
/// This proves only exact physical instruction effects for one path. It does
/// not translate a C operation or bind this path to any C source by itself.
///
/// # Errors
///
/// Refuses malformed, out-of-order, oversized or non-writing events, or any
/// difference from the reached physical instruction effects.
pub fn verify_bounded_guest_instruction_writes(
    admitted: &BoundedRevisitLayout,
    expected: &[BoundedRevisitInstructionWrite],
) -> Result<(), BoundedRevisitError> {
    if expected.len() > MAX_REVISIT_STEPS
        || expected.windows(2).any(|pair| match pair {
            [earlier, later] => earlier.step >= later.step,
            _ => true,
        })
        || expected.iter().any(|write| {
            !matches!(write.opcode, b'p' | b'*')
                || usize::try_from(write.step).unwrap_or(usize::MAX)
                    >= admitted.code_positions.len()
                || write.address >= admitted.memory_words
                || write.before >= admitted.memory_words
                || write.after >= admitted.memory_words
        })
    {
        return Err(BoundedRevisitError::InvalidExpectation);
    }
    if admitted.instruction_writes != expected {
        return Err(BoundedRevisitError::InstructionWritesMismatch);
    }
    Ok(())
}

// Apply the same finite, source-external address rules to both physical
// helper scratch and the later C-state frame before examining guest traces.
fn validate_guest_regions(
    admitted: &BoundedRevisitLayout,
    regions: &[BoundedGuestDataRegion],
) -> Result<(), BoundedGuestRegionsError> {
    if regions.is_empty() || regions.len() > MAX_GUEST_DATA_REGIONS {
        return Err(BoundedGuestRegionsError::InvalidRegions);
    }
    let source_cells = u32::try_from(admitted.source.len())
        .map_err(|_error| BoundedGuestRegionsError::InvalidRegions)?;
    let mut last_end = source_cells;
    let mut reserved_words = u32::default();
    for region in regions {
        let words = region
            .end_exclusive
            .checked_sub(region.start)
            .filter(|words| *words > 0)
            .ok_or(BoundedGuestRegionsError::InvalidRegions)?;
        reserved_words = reserved_words
            .checked_add(words)
            .filter(|sum| *sum <= MAX_GUEST_RESERVED_WORDS)
            .ok_or(BoundedGuestRegionsError::InvalidRegions)?;
        if region.start < last_end
            || region.end_exclusive > admitted.memory_words
        {
            return Err(BoundedGuestRegionsError::InvalidRegions);
        }
        last_end = region.end_exclusive;
    }
    Ok(())
}

fn in_guest_regions(regions: &[BoundedGuestDataRegion], address: u32) -> bool {
    regions
        .iter()
        .any(|region| region.start <= address && address < region.end_exclusive)
}

/// Check isolated guest-data reservations against one *normative* path trace.
///
/// All actual data writes must lie inside the declared intervals (including
/// unchanged-value writes), and no executed/encrypted code may touch them.
/// This does not establish that a separate, future mutable C state frame is
/// safe from the helper's data *reads*: use
/// [`verify_bounded_guest_state_isolation`] for that distinct obligation.
///
/// # Errors
///
/// Refuses malformed/over-budget intervals, observed code/data collisions,
/// and any physical data write without an explicit reservation.
pub fn verify_bounded_guest_data_regions(
    admitted: &BoundedRevisitLayout,
    regions: &[BoundedGuestDataRegion],
) -> Result<(), BoundedGuestRegionsError> {
    validate_guest_regions(admitted, regions)?;
    let in_data = |address| in_guest_regions(regions, address);
    if admitted.code_positions.iter().copied().any(in_data)
        || admitted
            .encrypted_positions
            .iter()
            .flatten()
            .copied()
            .any(in_data)
    {
        return Err(BoundedGuestRegionsError::CodeDataCollision);
    }
    if admitted
        .mutation_targets
        .iter()
        .copied()
        .any(|address| !in_data(address))
        || admitted
            .data_writes
            .iter()
            .any(|write| !in_data(write.address))
    {
        return Err(BoundedGuestRegionsError::UnreservedWrite);
    }
    Ok(())
}

/// Check that a proposed mutable state frame is untouched by an admitted path.
///
/// Unlike the helper's own
/// scratch reservations, state words must not be read *or* written by helper
/// instructions: reading an initially harmless loader word would become a
/// mutable-state dependency once the C program updates that address.
///
/// The check uses real traced data reads, including `i`/`j` pointer reads,
/// not speculative accesses from the data-pointer register. It separately
/// rejects fetched/encrypted code and all mutating `p`/`*` destinations,
/// including idempotent writes. Only this one input/path is covered: a
/// complete compiler must repeat the check for every admitted path and prove
/// any subsequent guest code that intentionally accesses the state frame.
///
/// # Errors
///
/// Rejects invalid intervals, code/encryption collisions and any reached
/// physical helper data read or write inside a proposed mutable state frame.
pub fn verify_bounded_guest_state_isolation(
    admitted: &BoundedRevisitLayout,
    state_regions: &[BoundedGuestDataRegion],
) -> Result<(), BoundedGuestRegionsError> {
    validate_guest_regions(admitted, state_regions)?;
    let in_state = |address| in_guest_regions(state_regions, address);
    if admitted.code_positions.iter().copied().any(in_state)
        || admitted
            .encrypted_positions
            .iter()
            .flatten()
            .copied()
            .any(in_state)
    {
        return Err(BoundedGuestRegionsError::CodeDataCollision);
    }
    if admitted
        .data_read_positions
        .iter()
        .flatten()
        .copied()
        .any(in_state)
        || admitted.mutation_targets.iter().copied().any(in_state)
        || admitted
            .data_writes
            .iter()
            .any(|write| in_state(write.address))
    {
        return Err(BoundedGuestRegionsError::StateDataAccessCollision);
    }
    Ok(())
}

// A helper's declared scratch footprint is an ownership boundary, not just
// the subset of words reached in a finite trace. Check all paths and charge
// helper scratch and prospective C state against one bounded address budget.
fn occupied_bounded_guest_cells(
    admitted: &[BoundedRevisitLayout],
    helper_regions: &[BoundedGuestDataRegion],
    required_words: u32,
) -> Result<BTreeSet<u32>, BoundedGuestRegionsError> {
    for path in admitted {
        verify_bounded_guest_data_regions(path, helper_regions)?;
    }
    let helper_words = helper_regions.iter().try_fold(0u32, |sum, region| {
        region
            .end_exclusive
            .checked_sub(region.start)
            .and_then(|words| sum.checked_add(words))
    });
    if helper_words
        .and_then(|total| total.checked_add(required_words))
        .is_none_or(|total| total > MAX_GUEST_RESERVED_WORDS)
    {
        return Err(BoundedGuestRegionsError::InvalidRegions);
    }
    let mut occupied = BTreeSet::new();
    for region in helper_regions {
        occupied.extend(region.start..region.end_exclusive);
    }
    for path in admitted {
        occupied.extend(path.code_positions.iter().copied());
        occupied.extend(path.encrypted_positions.iter().flatten().copied());
        occupied.extend(path.data_read_positions.iter().flatten().copied());
        occupied.extend(path.mutation_targets.iter().copied());
        occupied.extend(path.data_writes.iter().map(|write| write.address));
    }
    Ok(occupied)
}

/// Find the lowest-addressed candidate frame that avoids the exact memory
/// access footprints of all supplied, independently admitted helper paths.
///
/// The search is finite and source-bound: it excludes every graphical source
/// cell, every *declared helper scratch word* (including words not touched on
/// these paths), and every observed fetch, encryption, data read and
/// `p`/`*` write, including unchanged-value writes. Helper scratch must
/// independently cover all reached mutating targets without code collisions.
/// Only complete traces from the same source and target geometry may be
/// combined. Different inputs can take different paths; the result is safe
/// only for those supplied paths.
///
/// This produces an *uninitialized* frame reservation. It does not initialize
/// C variables, realize phi transfers, authorize new guest instructions, or
/// prove an unbounded EOF loop. A later linker must independently check all
/// executable operations and the final source bytes.
///
/// # Errors
///
/// Refuses absent or excessive path evidence, different source/target
/// identities, invalid/incomplete helper reservations, invalid frame widths,
/// or exhaustion of N15 address space.
pub fn place_bounded_guest_state_frame(
    admitted: &[BoundedRevisitLayout],
    helper_regions: &[BoundedGuestDataRegion],
    required_words: u32,
) -> Result<BoundedGuestDataRegion, BoundedGuestRegionsError> {
    if admitted.is_empty()
        || admitted.len() > MAX_REVISIT_CASES
        || required_words == 0
        || required_words > MAX_GUEST_RESERVED_WORDS
    {
        return Err(BoundedGuestRegionsError::InvalidRegions);
    }
    let first = admitted
        .first()
        .ok_or(BoundedGuestRegionsError::InvalidRegions)?;
    if admitted.iter().skip(1).any(|path| {
        path.source != first.source
            || path.memory_words != first.memory_words
            || path.profile_id != first.profile_id
            || path.profile_fingerprint != first.profile_fingerprint
    }) {
        return Err(BoundedGuestRegionsError::InvalidRegions);
    }
    // Identical stdin witnesses cannot establish independent path coverage.
    // Preserve unread suffixes: they distinguish distinct finite input cases.
    let mut distinct_inputs = BTreeSet::new();
    if admitted
        .iter()
        .any(|path| !distinct_inputs.insert(path.input.as_slice()))
    {
        return Err(BoundedGuestRegionsError::InvalidRegions);
    }
    let occupied =
        occupied_bounded_guest_cells(admitted, helper_regions, required_words)?;
    let source_end = u32::try_from(first.source.len())
        .map_err(|_error| BoundedGuestRegionsError::InvalidRegions)?;
    let end_for = |start: u32| {
        start
            .checked_add(required_words)
            .filter(|end| *end <= first.memory_words)
            .ok_or(BoundedGuestRegionsError::NoStateFrameSpace)
    };
    let mut start = source_end;
    for busy in occupied {
        if busy < start {
            continue;
        }
        if busy >= end_for(start)? {
            break;
        }
        start = busy
            .checked_add(1)
            .ok_or(BoundedGuestRegionsError::NoStateFrameSpace)?;
    }
    let frame = BoundedGuestDataRegion {
        end_exclusive: end_for(start)?,
        start,
    };
    for path in admitted {
        verify_bounded_guest_state_isolation(path, &[frame])?;
    }
    Ok(frame)
}

/// Admit one complete bounded path with a genuine repeated code address.
///
/// All guest effects and self-encryption run in the
/// normative VM, never a host-simulated substitute. The complete path,
/// output and consumed-input witnesses must agree exactly. A positive result
/// is input-specific and makes no claim about arbitrary stdin, C local state,
/// or general backward-branch synthesis.
///
/// # Errors
///
/// Refuses source/profile drift, malformed/budget-exceeding witnesses,
/// incomplete paths, transition failures, nonrevisiting control flow,
/// and independent output/input-event/input-consumption discrepancies.
pub fn admit_bounded_revisit_layout(
    profile: &'static ProfileDescriptor,
    source: &[u8],
    identity: LinearProfileIdentity<'_>,
    expected: BoundedRevisitExpectation<'_>,
) -> Result<BoundedRevisitLayout, BoundedRevisitError> {
    admit_bounded_guest_path_impl(profile, source, identity, (expected, true))
}

/// Verify one complete finite guest path, including straight-line EOF arms.
///
/// Uses the same normative VM, exact source/profile binding, and independent
/// path, I/O and data-write oracles as the stricter revisiting entrypoint.
/// Unlike `admit_bounded_revisit_layout`, a genuine forward-only terminal
/// path is admitted; the caller must still provide every executed step.
/// This is input-specific evidence, not an arbitrary-input proof or linker.
///
/// # Errors
///
/// Rejects source/profile drift, incomplete or forged witnesses, transition
/// errors and every observable guest mismatch under the same finite budget.
pub fn admit_bounded_guest_path(
    profile: &'static ProfileDescriptor,
    source: &[u8],
    identity: LinearProfileIdentity<'_>,
    expected: BoundedRevisitExpectation<'_>,
) -> Result<BoundedRevisitLayout, BoundedRevisitError> {
    admit_bounded_guest_path_impl(profile, source, identity, (expected, false))
}

fn admit_bounded_guest_path_impl(
    profile: &'static ProfileDescriptor,
    source: &[u8],
    identity: LinearProfileIdentity<'_>,
    request: (BoundedRevisitExpectation<'_>, bool),
) -> Result<BoundedRevisitLayout, BoundedRevisitError> {
    let (expected, require_revisit) = request;
    validate_revisit_source(profile, source, identity)?;
    validate_revisit_expectation(expected)?;
    let mut machine =
        ProfileMachine::from_source(profile, source, expected.input.to_vec())
            .map_err(|_error| BoundedRevisitError::GuestLoad)?;
    let mut layout = empty_revisit_layout(profile, source, expected);
    let revisited = replay_revisit_path(
        &mut machine,
        expected.code_positions,
        &mut layout,
    )?;
    if require_revisit && !revisited {
        return Err(BoundedRevisitError::NotRevisiting);
    }
    layout.output = machine.output().to_vec();
    layout.input_consumed = machine.input_consumed();
    verify_revisit_effects(&layout, expected)?;
    Ok(layout)
}

fn validate_revisit_source(
    profile: &'static ProfileDescriptor,
    source: &[u8],
    identity: LinearProfileIdentity<'_>,
) -> Result<(), BoundedRevisitError> {
    if identity.id != profile.id()
        || identity.fingerprint != profile.fingerprint()
    {
        return Err(BoundedRevisitError::ProfileMismatch);
    }
    if !(2..=MAX_REVISIT_SOURCE_CELLS).contains(&source.len())
        || source.iter().enumerate().any(|(position, &cell)| {
            !matches!(
                decode_profile_instruction(
                    u32::from(cell),
                    u32::try_from(position).unwrap_or(u32::MAX),
                ),
                Some(b'j' | b'i' | b'*' | b'p' | b'<' | b'/' | b'v' | b'o')
            )
        })
    {
        return Err(BoundedRevisitError::InvalidSource);
    }
    Ok(())
}

fn strict_step_order(steps: impl Iterator<Item = u32> + Clone) -> bool {
    steps
        .clone()
        .zip(steps.skip(1))
        .all(|(prior, next)| prior < next)
}

fn validate_revisit_expectation(
    expected: BoundedRevisitExpectation<'_>,
) -> Result<(), BoundedRevisitError> {
    if expected.input.len() > MAX_REVISIT_STEPS
        || expected.code_positions.is_empty()
        || expected.code_positions.len() > MAX_REVISIT_STEPS
        || expected.output.len() > MAX_REVISIT_STEPS
        || expected.input_consumed > expected.input.len()
        || expected.input_events.len() > MAX_REVISIT_STEPS
        || expected.io_events.len() > expected.code_positions.len()
        || expected.data_writes.len() > expected.code_positions.len()
        || !strict_step_order(expected.io_events.iter().map(|event| event.step))
        || expected.io_events.last().is_some_and(|event| {
            usize::try_from(event.step).unwrap_or(usize::MAX)
                >= expected.code_positions.len()
        })
        || !strict_step_order(
            expected.data_writes.iter().map(|event| event.step),
        )
        || expected.data_writes.last().is_some_and(|event| {
            usize::try_from(event.step).unwrap_or(usize::MAX)
                >= expected.code_positions.len()
        })
    {
        return Err(BoundedRevisitError::InvalidExpectation);
    }
    Ok(())
}

fn empty_revisit_layout(
    profile: &'static ProfileDescriptor,
    source: &[u8],
    expected: BoundedRevisitExpectation<'_>,
) -> BoundedRevisitLayout {
    BoundedRevisitLayout {
        code_positions: Vec::with_capacity(expected.code_positions.len()),
        data_positions: Vec::with_capacity(expected.code_positions.len()),
        data_read_positions: Vec::with_capacity(expected.code_positions.len()),
        data_writes: Vec::with_capacity(expected.data_writes.len()),
        encrypted_positions: Vec::with_capacity(expected.code_positions.len()),
        input: expected.input.to_vec(),
        input_consumed: 0,
        input_events: Vec::with_capacity(expected.input_events.len()),
        instruction_writes: Vec::new(),
        io_events: Vec::with_capacity(expected.io_events.len()),
        memory_words: profile.memory_words(),
        mutation_targets: Vec::new(),
        output: Vec::new(),
        profile_fingerprint: profile.fingerprint(),
        profile_id: profile.id(),
        source: source.to_vec(),
    }
}

fn replay_revisit_path(
    machine: &mut ProfileMachine,
    path: &[u32],
    layout: &mut BoundedRevisitLayout,
) -> Result<bool, BoundedRevisitError> {
    let mut visited = BTreeSet::new();
    let mut revisited = false;
    let mut codes = path.iter().enumerate().peekable();
    while let Some((index, &code)) = codes.next() {
        let before = machine.registers();
        if before.code_pointer != code {
            return Err(BoundedRevisitError::PathMismatch);
        }
        if !visited.insert(code) {
            revisited = true;
        }
        let mut trace = None;
        let outcome = machine
            .step_traced(&mut |observed| trace = Some(*observed))
            .map_err(|_error| BoundedRevisitError::GuestStep)?;
        let observed = trace.ok_or(BoundedRevisitError::GuestStep)?;
        if observed.before.registers != before
            || observed.memory_reads.fetch.map(|read| read.address)
                != Some(code)
        {
            return Err(BoundedRevisitError::GuestStep);
        }
        record_revisit_step(
            layout,
            &observed,
            u32::try_from(index)
                .map_err(|_error| BoundedRevisitError::InvalidExpectation)?,
        )?;
        let is_last = codes.peek().is_none();
        match outcome {
            StepOutcome::Continued if !is_last => {},
            StepOutcome::Terminated(Termination::HaltInstruction)
                if is_last => {},
            StepOutcome::Continued | StepOutcome::Terminated(_) => {
                return Err(BoundedRevisitError::TerminationMismatch);
            },
        }
    }
    Ok(revisited)
}

fn record_revisit_step(
    layout: &mut BoundedRevisitLayout,
    observed: &ProfileStepTrace,
    step: u32,
) -> Result<(), BoundedRevisitError> {
    if let Some(input_event) = observed.input {
        layout.input_events.push(input_event);
        layout.io_events.push(BoundedRevisitIoEvent {
            effect: BoundedRevisitIoEffect::Input(input_event),
            step,
        });
    }
    if let Some(output_byte) = observed.output {
        layout.io_events.push(BoundedRevisitIoEvent {
            effect: BoundedRevisitIoEffect::Output(output_byte),
            step,
        });
    }
    // Changed-memory deltas omit idempotent data stores and stores
    // followed by encryption of the *same* target. Capture the complete
    // committed instruction effect from the normative data read and
    // resulting accumulator, prior to XLAT2 encryption.
    if let Some(opcode @ (b'p' | b'*')) = observed.decoded {
        let read = observed
            .memory_reads
            .data
            .ok_or(BoundedRevisitError::GuestStep)?;
        if read.address != observed.before.registers.data_pointer {
            return Err(BoundedRevisitError::GuestStep);
        }
        layout
            .instruction_writes
            .push(BoundedRevisitInstructionWrite {
                address: read.address,
                after: observed.after.registers.accumulator,
                before: read.value,
                opcode,
                step,
            });
        layout.mutation_targets.push(read.address);
    }
    if let Some(data) = observed.memory_delta.data {
        layout.data_writes.push(BoundedRevisitDataWrite {
            address: data.address,
            after: data.after,
            before: data.before,
            step,
        });
    }
    layout
        .code_positions
        .push(observed.before.registers.code_pointer);
    layout
        .data_positions
        .push(observed.before.registers.data_pointer);
    layout
        .data_read_positions
        .push(observed.memory_reads.data.map(|read| read.address));
    layout.encrypted_positions.push(
        observed
            .memory_delta
            .encryption
            .map(|change| change.address),
    );
    Ok(())
}

fn verify_revisit_effects(
    layout: &BoundedRevisitLayout,
    expected: BoundedRevisitExpectation<'_>,
) -> Result<(), BoundedRevisitError> {
    if layout.output != expected.output {
        return Err(BoundedRevisitError::OutputMismatch);
    }
    if layout.input_consumed != expected.input_consumed {
        return Err(BoundedRevisitError::InputConsumptionMismatch);
    }
    if layout.input_events != expected.input_events {
        return Err(BoundedRevisitError::InputEventsMismatch);
    }
    if layout.io_events != expected.io_events {
        return Err(BoundedRevisitError::IoEventsMismatch);
    }
    if layout.data_writes != expected.data_writes {
        return Err(BoundedRevisitError::DataWritesMismatch);
    }
    Ok(())
}

/// Recheck one graphical source against distinct binary input/path oracles.
///
/// Each input reinitializes and
/// executes the real profile VM. No case inherits output or control evidence
/// from another; this finite matrix makes no claim about all possible inputs.
///
/// # Errors
///
/// Refuses an empty, singleton, oversized or repeated-input matrix, or the
/// first individually unsupported execution. No partial matrix is returned.
pub fn admit_bounded_revisit_batch(
    profile: &'static ProfileDescriptor,
    source: &[u8],
    identity: LinearProfileIdentity<'_>,
    expected: &[BoundedRevisitExpectation<'_>],
) -> Result<Vec<BoundedRevisitLayout>, BoundedRevisitError> {
    admit_bounded_batch_impl(profile, source, identity, expected, true)
}

/// Admit a finite set of distinct binary streams with complete guest oracles.
///
/// Unlike the revisiting-only batch, this also admits a forward-only EOF arm
/// alongside revisiting byte paths.
///
/// Each path is executed independently under the same source/profile with a
/// fresh normative guest machine.
///
/// A successful batch proves only the supplied finite streams, not arbitrary
/// input, general branching or source-C parity.
///
/// # Errors
///
/// Refuses a singleton, duplicate or over-budget matrix and propagates the
/// first failing individual normative guest path admission without publishing
/// partial results.
pub fn admit_bounded_guest_path_batch(
    profile: &'static ProfileDescriptor,
    source: &[u8],
    identity: LinearProfileIdentity<'_>,
    expected: &[BoundedRevisitExpectation<'_>],
) -> Result<Vec<BoundedRevisitLayout>, BoundedRevisitError> {
    admit_bounded_batch_impl(profile, source, identity, expected, false)
}

#[expect(
    clippy::too_many_arguments,
    reason = "shared internal gate retains the public batch inputs and mode"
)]
fn admit_bounded_batch_impl(
    profile: &'static ProfileDescriptor,
    source: &[u8],
    identity: LinearProfileIdentity<'_>,
    expected: &[BoundedRevisitExpectation<'_>],
    require_revisit: bool,
) -> Result<Vec<BoundedRevisitLayout>, BoundedRevisitError> {
    if !(2..=MAX_REVISIT_CASES).contains(&expected.len()) {
        return Err(BoundedRevisitError::InvalidBatch);
    }
    let mut inputs = BTreeSet::new();
    if expected.iter().any(|case| !inputs.insert(case.input)) {
        return Err(BoundedRevisitError::InvalidBatch);
    }
    let mut admitted = Vec::with_capacity(expected.len());
    for case in expected {
        admitted.push(admit_bounded_guest_path_impl(
            profile,
            source,
            identity,
            (*case, require_revisit),
        )?);
    }
    Ok(admitted)
}
