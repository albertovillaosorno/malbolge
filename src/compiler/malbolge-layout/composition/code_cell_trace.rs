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
//   - Normative guest-origin code-cell phase journals including unchanged
//     writes.
// - Must-Not:
//   - Infer source-C operations or publish code without whole-path proof.
// - Allows:
//   - Inputs: graphical source, binary stream, bounded steps and one code site.
//   - Outputs: authenticated N15/classic site events and final live memory
//     word.
//   - Side effects: isolated normative VM execution only.
// - Split-When:
//   - Whole-source physical linker owns the complete ordered memory journal.
// - Merge-When:
//   - General source-backed CFG execution verifies all code/data alias effects.
// - Summary:
//   - An idempotent guest p or * is still a real data write.

//! Exact bounded source-loaded code-site journaling, not source-C linkage.
//!
//! Changed-cell deltas omit idempotent `p` and `*` writes. Real instruction
//! traces retain the operand read and resulting accumulator even in that case.
//! This verifier uses the normative VM itself, not caller-forged trace events.

use std::collections::BTreeMap;

use malbolge::{
    ProfileDescriptor, ProfileMachine, ProfileStepTrace, RunOutcome,
    StepOutcome, Termination, TraceInput, is_source_whitespace,
};

use super::code_cell_schedule::{
    CodeCellEvent, CodeCellSchedule, CodeCellScheduleError,
    LoadedCodeCellSchedule, admit_code_cell_schedule,
    admit_loaded_code_cell_schedule,
};
use super::{
    CodeVisitRequirement, MAX_REVISIT_SOURCE_CELLS, MAX_REVISIT_STEPS,
};

/// Maximum caller-selected expanded-memory cells per single VM replay.
/// Prevents unbounded event journals without limiting target memory itself.
pub const MAX_EXPANDED_CODE_CELLS: usize = 128;

/// Explicit finite resource classes for complete physical-effect replay.
/// The larger tape class leaves the default short-probe limits unchanged.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SourcePhysicalTraceBudget {
    /// At most 49,152 source cells, 24,576 steps and 1,024 expanded effect
    /// sites.
    ComposedMarkerTape,
    /// At most 8,192 source cells/steps and 512 expanded effect sites.
    MarkerTape,
    /// The original short-revisit limits and 128 expanded effect sites.
    Short,
}

impl SourcePhysicalTraceBudget {
    pub(super) const fn max_expanded_cells(self) -> usize {
        match self {
            Self::ComposedMarkerTape => 1024,
            Self::MarkerTape => 512,
            Self::Short => MAX_EXPANDED_CODE_CELLS,
        }
    }

    pub(super) const fn max_source_cells(self) -> usize {
        match self {
            Self::ComposedMarkerTape => 49_152,
            Self::MarkerTape => 8192,
            Self::Short => MAX_REVISIT_SOURCE_CELLS,
        }
    }

    pub(super) const fn max_steps(self) -> usize {
        match self {
            Self::ComposedMarkerTape => 24_576,
            Self::MarkerTape => 8192,
            Self::Short => MAX_REVISIT_STEPS,
        }
    }
}

/// Bounded code-site verification refusal, distinct from any C23 linkage.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SourceCodeCellTraceError {
    /// The phase journal disagrees with the actual final VM memory word.
    FinalWordMismatch,
    /// The source, requested site or step budget exceeds the bounded check.
    InvalidBound,
    /// The VM trace does not expose a required data-read/write identity.
    InvalidEffect,
    /// The VM failed to execute the declared bounded prefix.
    InvalidExecution,
    /// The original graphical source is not loader-admitted for this profile.
    InvalidSource,
    /// No actual fetched, written or jump-encrypted effect reaches this site.
    MissingEffect,
    /// The exact chronological site events do not match the source byte.
    Schedule(CodeCellScheduleError),
}

/// One independently replayed, input-specific code-cell phase observation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SourceCodeCellTrace {
    /// Observed chronological effects, including idempotent data writes.
    pub events: Vec<CodeCellEvent>,
    /// Exact final source-site word checked against the normative VM.
    pub final_word: u32,
    /// Actual bounded VM termination or step-budget exhaustion.
    pub outcome: RunOutcome,
    /// Source-loaded code-cell plan admitted from actual guest effects.
    pub schedule: CodeCellSchedule,
}

/// One loader-expanded guest cell authenticated by its source-loaded VM.
///
/// A non-graphical initial word can become executable after a guest data
/// write; until that write, no graphical source-byte identity is assumed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SourceExpandedCodeCellTrace {
    /// Reached chronological effects, including unchanged physical writes.
    pub events: Vec<CodeCellEvent>,
    /// Final memory word independently compared against the phase replay.
    pub final_word: u32,
    /// Full-width pre-execution word produced by actual loader expansion.
    pub initial_word: u32,
    /// Normative VM termination or a finite step-budget exhaustion.
    pub outcome: RunOutcome,
    /// Exact resulting schedule for the loader-expanded memory cell.
    pub schedule: LoadedCodeCellSchedule,
    /// Exact expanded-memory position in the guest image.
    pub site: u32,
}

/// Bounded multi-site expanded-memory verification refusal.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SourceExpandedCodeBatchError {
    /// One particular expanded cell failed its actual chronological replay.
    Cell {
        /// Underlying source-loaded per-cell verification failure.
        error: SourceCodeCellTraceError,
        /// Exact loader-expanded memory address.
        site: u32,
    },
    /// No sites, too many sites, unsorted/duplicate sites or invalid bounds.
    InvalidBound,
    /// The normative guest failed within the requested bounded execution.
    InvalidExecution,
    /// The original source is not valid for this physical target profile.
    InvalidSource,
}

/// One source code cell changed, fetched or jump-encrypted by the real guest.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SourceCodeImageCellTrace {
    /// Chronological code/data effects from the single normative replay.
    pub events: Vec<CodeCellEvent>,
    /// Independently checked full-width final word at this code site.
    pub final_word: u32,
    /// Admitted phase transition schedule for this code site.
    pub schedule: CodeCellSchedule,
    /// Code position in loaded, whitespace-stripped source coordinates.
    pub site: u32,
}

/// Complete bounded source-code image accounting from one guest execution.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SourceCodeImageTrace {
    /// Normative guest termination or exact step-budget exhaustion.
    pub outcome: RunOutcome,
    /// Count of loader-admitted source cells, excluding raw whitespace.
    pub source_cells: usize,
    /// Physical sites with at least one actual effect, sorted by code address.
    pub touched: Vec<SourceCodeImageCellTrace>,
}

/// Precise bounded whole-source code-image verification refusal.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SourceCodeImageTraceError {
    /// This code site's real effects could not be reconciled with its source.
    Cell {
        /// Loaded source code position with inconsistent effects.
        site: u32,
        /// Exact underlying one-site refusal.
        error: SourceCodeCellTraceError,
    },
    /// Source or step budget exceeds the existing finite trace limits.
    InvalidBound,
    /// The normative guest did not commit the requested bounded execution.
    InvalidExecution,
    /// Source bytes were not admitted by the selected normative loader.
    InvalidSource,
    /// A source cell changed without any observed fetched/write/XLAT2 effect.
    UntouchedChanged {
        /// Loaded source cell with a missing physical effect.
        site: u32,
    },
}

/// The most recent reached guest effect on a physical operand word.
///
/// Even an idempotent write is an effect. A data write followed by XLAT2 in
/// the same step leaves encryption as the latest effect; this is deliberately
/// distinct from the last *data* writer and does not imply source-C ownership.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SourcePhysicalWordEffect {
    /// Reached `p` or `*` store, including one that left the word unchanged.
    DataWrite {
        /// Zero-based guest instruction that physically performed the store.
        trace_index: usize,
    },
    /// Post-instruction XLAT2, including idempotent encryption.
    Encryption {
        /// Zero-based guest instruction that applied the encryption.
        trace_index: usize,
    },
}

/// A real decoded guest instruction's data operand and preceding p/* store.
///
/// `last_data_write_step` is the last reached guest `p` or `*` store at the
/// same address strictly *before* this read. It is not a C23 source variable
/// nor proof the address was not changed by intervening XLAT2 encryption.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SourcePhysicalDataRead {
    /// Code address executing the reached `j`, `i`, `p` or `*` instruction.
    pub code_address: u32,
    /// Exact address read from the guest D register.
    pub data_address: u32,
    /// Earlier write-step index, including idempotent physical stores.
    pub last_data_write_step: Option<usize>,
    /// Last physical effect, which may supersede a prior data store via XLAT2.
    pub last_word_effect: Option<SourcePhysicalWordEffect>,
    /// Reached, position-decoded data-operand opcode.
    pub opcode: u8,
    /// Zero-based executed step index in the finite actual VM prefix.
    pub trace_index: usize,
    /// Actual physical word read by this guest instruction.
    pub value: u32,
}

/// An actual guest `p` or `*` data store and its prior physical version.
///
/// The old word is the exact data operand fetched by the normative VM;
/// the new word is the accumulator it committed to guest memory. A write
/// is present even when both values are equal or when C == D and the later
/// same-step XLAT2 masks its intermediate data mutation in VM deltas.
/// No C-source assignment identity is inferred from this physical write.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SourcePhysicalDataWrite {
    /// Word written by the data operation, before any same-step XLAT2.
    pub after: u32,
    /// Word read by the guest immediately before its data operation.
    pub before: u32,
    /// Reached code address responsible for this guest store.
    pub code_address: u32,
    /// Exact physical address written through the D register.
    pub data_address: u32,
    /// Last effect strictly before this store, including prior XLAT2.
    pub last_word_effect: Option<SourcePhysicalWordEffect>,
    /// Reached position-decoded `p` or `*` opcode.
    pub opcode: u8,
    /// Zero-based normative guest step performing the store.
    pub trace_index: usize,
}

/// One physically fetched guest word and the latest prior writing effect.
///
/// This includes fetched non-graphical cells that terminate modern execution.
/// Its `last_word_effect` precedes this fetch's own XLAT2; an `i` may instead
/// encrypt its *target*, leaving its own fetched word unchanged.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SourcePhysicalCodeFetch {
    /// Executed physical code address (equal to the fetch-read address).
    pub code_address: u32,
    /// Last prior physical `p`/`*` write at this address, if any.
    pub last_data_write_step: Option<usize>,
    /// Last prior data write or XLAT2 effect, including idempotent effects.
    pub last_word_effect: Option<SourcePhysicalWordEffect>,
    /// Zero-based step at which the VM fetched this word.
    pub trace_index: usize,
    /// Exact word read by the VM, before any step-local mutation.
    pub value: u32,
}

/// A reached XLAT2 mutation with its physical pre-encryption word.
///
/// `prior_word` is the memory word before the guest step; `input_word`
/// is what XLAT2 actually encrypts. They differ for a same-step p/* store
/// whose data pointer aliases its post-instruction encryption target.
/// The event exists even when the final word equals the prior word.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SourcePhysicalEncryptionWrite {
    /// Exact memory word after the completed XLAT2 mutation.
    pub after: u32,
    /// Physical instruction that caused this encryption.
    pub code_address: u32,
    /// Exact graphical input word encrypted by XLAT2.
    pub input_word: u32,
    /// Original memory word before this guest instruction began.
    pub prior_word: u32,
    /// Address actually encrypted, possibly different from code address.
    pub target_address: u32,
    /// Zero-based committed instruction index.
    pub trace_index: usize,
}

/// An actually committed guest byte-stream operation in instruction order.
///
/// A genuine EOF read remains distinct from byte 0xff, and repeated EOF
/// attempts are retained as separate reached instructions. Outputs record
/// their exact incoming accumulator, not a source-C `putchar` interpretation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SourcePhysicalIoEvent {
    /// Reached input instruction, including a real EOF attempt.
    Input {
        /// Exact physical input opcode address.
        code_address: u32,
        /// Raw guest accumulator after the completed input.
        raw_word: u32,
        /// Input byte or true EOF from the normative VM.
        read: TraceInput,
        /// Zero-based physical guest instruction index.
        trace_index: usize,
    },
    /// Reached output instruction, with the accumulator before output.
    Output {
        /// Exact physical output opcode address.
        code_address: u32,
        /// Accumulator from which the output byte was emitted.
        accumulator: u32,
        /// Actually emitted guest byte.
        byte: u8,
        /// Zero-based physical guest instruction index.
        trace_index: usize,
    },
}

/// One normative bounded replay of all reached source and expanded effects.
///
/// Unlike separately selected expanded sites, this footprint discovers every
/// actual fetched, data-written or jump-encrypted address as the VM executes.
/// Pure data reads do not modify cells; their chronology is retained in
/// the separate operand-read journal.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SourcePhysicalImageTrace {
    /// Every reached instruction fetch, including terminal non-graphical
    /// reads.
    pub code_fetches: Vec<SourcePhysicalCodeFetch>,
    /// Actual data-operand reads, in reached guest execution order.
    pub data_reads: Vec<SourcePhysicalDataRead>,
    /// Every reached `p` or `*` store in chronological order, including
    /// idempotent and same-site code/data writes absent from changed deltas.
    pub data_writes: Vec<SourcePhysicalDataWrite>,
    /// Chronological post-instruction XLAT2, including masked self-aliases.
    pub encryptions: Vec<SourcePhysicalEncryptionWrite>,
    /// All reached loader-expanded physical sites, in increasing order.
    pub expanded: Vec<SourceExpandedCodeCellTrace>,
    /// Actual input/EOF attempts and output bytes in source execution order.
    pub io_events: Vec<SourcePhysicalIoEvent>,
    /// Exact source-code image, including untouched source-cell comparison.
    pub source: SourceCodeImageTrace,
}

/// One-pass complete-prefix physical memory footprint failure.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SourcePhysicalImageTraceError {
    /// One source-loaded expanded site cannot be phase-reconciled.
    ExpandedCell {
        /// Exact independently observed phase or final-word failure.
        error: SourceCodeCellTraceError,
        /// Reached loader-expanded guest memory address.
        site: u32,
    },
    /// More distinct expanded effect sites than the selected class permits.
    ExpandedLimit,
    /// Source loader, prefix bounds or source-site checks refused.
    Source(SourceCodeImageTraceError),
}

/// Loader-expanded site initially discovered through a real VM effect.
struct ExpandedPhysicalJournal {
    events: Vec<CodeCellEvent>,
    initial_word: u32,
}

/// Source and expanded event accumulators for one bounded guest execution.
struct PhysicalImageJournals {
    budget: SourcePhysicalTraceBudget,
    code_fetches: Vec<SourcePhysicalCodeFetch>,
    data_reads: Vec<SourcePhysicalDataRead>,
    data_writes: Vec<SourcePhysicalDataWrite>,
    encryptions: Vec<SourcePhysicalEncryptionWrite>,
    expanded: BTreeMap<u32, ExpandedPhysicalJournal>,
    io_events: Vec<SourcePhysicalIoEvent>,
    last_data_write_steps: BTreeMap<u32, usize>,
    last_word_effects: BTreeMap<u32, SourcePhysicalWordEffect>,
    source: BTreeMap<u32, Vec<CodeCellEvent>>,
    source_cells: usize,
}

const fn is_active(opcode: u8, profile: &ProfileDescriptor) -> bool {
    matches!(opcode, b'o' | b'i' | b'j' | b'p' | b'*' | b'v')
        || opcode == profile.input_instruction()
        || opcode == profile.output_instruction()
}

/// A failed graphical fetch still records its actual code-cell effect.
fn fetched_non_graphical_halt(step: &ProfileStepTrace) -> bool {
    step.result == Ok(StepOutcome::Terminated(Termination::NonGraphicalCell))
        && step
            .fetched_cell
            .is_some_and(|cell| !(33..=126).contains(&cell))
        && step.decoded.is_none()
}

/// Verify the net delta of a same-step p/* and XLAT2 self-alias.
fn checked_self_write(
    site: u32,
    before: u32,
    step: &ProfileStepTrace,
) -> Result<u32, SourceCodeCellTraceError> {
    let after = step.after.registers.accumulator;
    // The VM reports the net encryption delta, not the intermediate write.
    let encrypted = malbolge::encrypt_profile_cell(after)
        .ok_or(SourceCodeCellTraceError::InvalidEffect)?;
    let encryption_matches =
        step.memory_delta
            .encryption
            .map_or(encrypted == before, |delta| {
                (delta.address, delta.before, delta.after)
                    == (site, before, encrypted)
            });
    if step.fetched_cell != Some(before)
        || step.memory_delta.data.is_some()
        || !encryption_matches
    {
        return Err(SourceCodeCellTraceError::InvalidEffect);
    }
    Ok(after)
}

/// Record a regular data write or return its verified self-alias value.
fn append_site_data_write(
    site: u32,
    step: &ProfileStepTrace,
    events: &mut Vec<CodeCellEvent>,
) -> Result<Option<u32>, SourceCodeCellTraceError> {
    if !matches!(step.decoded, Some(b'p' | b'*')) {
        return Ok(None);
    }
    let read = step
        .memory_reads
        .data
        .ok_or(SourceCodeCellTraceError::InvalidEffect)?;
    if read.address != site {
        return Ok(None);
    }
    if step.before.registers.code_pointer == site {
        return checked_self_write(site, read.value, step).map(Some);
    }
    let after = step.after.registers.accumulator;
    if let Some(delta) = step.memory_delta.data {
        if (delta.address, delta.before, delta.after)
            != (site, read.value, after)
        {
            return Err(SourceCodeCellTraceError::InvalidEffect);
        }
    } else if read.value != after {
        return Err(SourceCodeCellTraceError::InvalidEffect);
    }
    events.push(CodeCellEvent::DataWrite {
        before: read.value,
        after,
    });
    Ok(None)
}

/// Reconstruct a fetch event including a verified same-step data write.
fn fetched_site_event(
    profile: &ProfileDescriptor,
    step: &ProfileStepTrace,
    self_write: Option<u32>,
) -> Result<CodeCellEvent, SourceCodeCellTraceError> {
    if fetched_non_graphical_halt(step) {
        // The attempted non-graphical fetch terminates before decode/XLAT2.
        return Ok(CodeCellEvent::FetchNonGraphicalHalt);
    }
    let opcode = step
        .decoded
        .ok_or(SourceCodeCellTraceError::InvalidEffect)?;
    if let Some(after) = self_write {
        return Ok(CodeCellEvent::FetchSelfWrite { opcode, after });
    }
    let requirement = if is_active(opcode, profile) {
        CodeVisitRequirement::Decoded(opcode)
    } else {
        CodeVisitRequirement::Inert
    };
    Ok(CodeCellEvent::Fetch(requirement))
}

/// Append one real guest step's effects on a single source code site.
///
/// A same-step code/data alias must be represented as one atomic
/// `FetchSelfWrite`: `p` or `*` writes data *after* fetch and *before* XLAT2.
/// Treating the same step as a standalone `Fetch` would encrypt the wrong word.
fn append_site_effects(
    profile: &ProfileDescriptor,
    site: u32,
    step: &ProfileStepTrace,
    events: &mut Vec<CodeCellEvent>,
) -> Result<(), SourceCodeCellTraceError> {
    if step.result.is_err() {
        return Err(SourceCodeCellTraceError::InvalidExecution);
    }
    let fetched_site = step.before.registers.code_pointer == site;
    let self_write = append_site_data_write(site, step, events)?;
    if fetched_site {
        events.push(fetched_site_event(profile, step, self_write)?);
    }
    if step
        .memory_delta
        .encryption
        .is_some_and(|delta| delta.address == site)
        && (!fetched_site || step.decoded == Some(b'i'))
    {
        events.push(CodeCellEvent::JumpTargetEncryption);
    }
    Ok(())
}

/// Replay real source-loaded VM execution and admit one exact code-site
/// journal.
///
/// An unchanged `p` or `*` still creates a `DataWrite` event, unlike a
/// changed-cell delta-only projection. Source-valid code bytes are checked
/// against chronological guest operations and the final live memory word.
/// Reached same-step `p`/`*` self-aliases are checked in their VM order as
/// one fetch/write/XLAT2 effect. The returned step outcome can be a budget
/// stop and never implies a complete C23 program.
///
/// # Errors
///
/// Rejects oversized sources/budgets, invalid VM code, inconsistent
/// instruction effects and mismatched final physical memory.
#[expect(
    clippy::too_many_arguments,
    reason = "source/profile identity, binary input, budget and physical site"
)]
pub fn verify_source_code_cell_trace(
    profile: &'static ProfileDescriptor,
    source: &[u8],
    input: &[u8],
    steps: usize,
    site: u32,
) -> Result<SourceCodeCellTrace, SourceCodeCellTraceError> {
    let index = usize::try_from(site)
        .ok()
        .ok_or(SourceCodeCellTraceError::InvalidBound)?;
    if steps == 0
        || steps > MAX_REVISIT_STEPS
        || source.len() > MAX_REVISIT_SOURCE_CELLS
    {
        return Err(SourceCodeCellTraceError::InvalidBound);
    }
    // VM source positions count graphical code words, not presentation
    // whitespace. Use the exact shared raw-loader predicate, including VT
    // and FF; annotated-source comment handling does not apply here.
    let initial = source
        .iter()
        .copied()
        .filter(|byte| !is_source_whitespace(*byte))
        .nth(index)
        .ok_or(SourceCodeCellTraceError::InvalidBound)?;
    let mut machine =
        ProfileMachine::from_source(profile, source, input.to_vec())
            .map_err(|_error| SourceCodeCellTraceError::InvalidSource)?;
    let mut events = Vec::new();
    let mut failure = None;
    let outcome = machine
        .run_traced(steps, &mut |step| {
            if failure.is_none()
                && let Err(error) =
                    append_site_effects(profile, site, step, &mut events)
            {
                failure = Some(error);
            }
        })
        .map_err(|_error| SourceCodeCellTraceError::InvalidExecution)?;
    if let Some(error) = failure {
        return Err(error);
    }
    if events.is_empty() {
        return Err(SourceCodeCellTraceError::MissingEffect);
    }
    let schedule = admit_code_cell_schedule(profile, site, initial, &events)
        .map_err(SourceCodeCellTraceError::Schedule)?;
    let final_word = machine
        .memory_word(site)
        .map_err(|_error| SourceCodeCellTraceError::InvalidExecution)?;
    if schedule.final_cell != final_word {
        return Err(SourceCodeCellTraceError::FinalWordMismatch);
    }
    Ok(SourceCodeCellTrace {
        events,
        final_word,
        outcome,
        schedule,
    })
}

/// Find all possible source-code sites touched by this physical step.
///
/// The fetched instruction, guest `p`/`*` data operand and encryption target
/// can alias. The caller deduplicates them before reconstructing effects.
fn affected_code_sites(step: &ProfileStepTrace) -> [Option<u32>; 4] {
    let write = if matches!(step.decoded, Some(b'p' | b'*')) {
        step.memory_reads.data.map(|read| read.address)
    } else {
        None
    };
    [
        step.memory_reads.fetch.map(|read| read.address),
        write,
        step.memory_reads.encryption.map(|read| read.address),
        step.memory_delta.encryption.map(|delta| delta.address),
    ]
}

/// Verify every loaded source code cell against one complete physical replay.
///
/// All actual fetches, idempotent and changed data writes, and off-site `i`
/// XLAT2 effects are considered in chronological VM order. Each touched code
/// word is independently checked by the phase scheduler. Every untouched
/// source word is also compared with final VM memory, so missing write effects
/// cannot silently leave a mismatched code image. Only the loaded *source*
/// region is claimed, not arbitrary loader-expanded memory or C23 semantics.
///
/// # Errors
///
/// Rejects invalid source/bounds, VM execution failure, per-site phase
/// mismatches and unexplained final changes to source code memory.
#[expect(
    clippy::too_many_lines,
    reason = "one bounded normative replay and full source-image reconciliation"
)]
pub fn verify_source_code_image_trace(
    profile: &'static ProfileDescriptor,
    source: &[u8],
    input: &[u8],
    steps: usize,
) -> Result<SourceCodeImageTrace, SourceCodeImageTraceError> {
    if steps == 0
        || steps > MAX_REVISIT_STEPS
        || source.len() > MAX_REVISIT_SOURCE_CELLS
    {
        return Err(SourceCodeImageTraceError::InvalidBound);
    }
    let initial = source
        .iter()
        .copied()
        .filter(|byte| !is_source_whitespace(*byte))
        .collect::<Vec<_>>();
    let source_cells = initial.len();
    let mut machine =
        ProfileMachine::from_source(profile, source, input.to_vec())
            .map_err(|_error| SourceCodeImageTraceError::InvalidSource)?;
    let mut per_site = BTreeMap::<u32, Vec<CodeCellEvent>>::new();
    let mut failure = None;
    let outcome = machine
        .run_traced(steps, &mut |step| {
            if failure.is_some() {
                return;
            }
            if step.result.is_err() {
                failure = Some(SourceCodeImageTraceError::InvalidExecution);
                return;
            }
            let mut seen = Vec::with_capacity(4);
            for site in affected_code_sites(step).into_iter().flatten() {
                if usize::try_from(site)
                    .ok()
                    .is_none_or(|index| index >= source_cells)
                    || seen.contains(&site)
                {
                    continue;
                }
                seen.push(site);
                if let Err(error) = append_site_effects(
                    profile,
                    site,
                    step,
                    per_site.entry(site).or_default(),
                ) {
                    failure =
                        Some(SourceCodeImageTraceError::Cell { site, error });
                    break;
                }
            }
        })
        .map_err(|_error| SourceCodeImageTraceError::InvalidExecution)?;
    if let Some(error) = failure {
        return Err(error);
    }
    let mut touched = Vec::with_capacity(per_site.len());
    for (index, source_byte) in initial.into_iter().enumerate() {
        let site = u32::try_from(index)
            .map_err(|_error| SourceCodeImageTraceError::InvalidBound)?;
        let final_word = machine
            .memory_word(site)
            .map_err(|_error| SourceCodeImageTraceError::InvalidExecution)?;
        let Some(events) = per_site.remove(&site) else {
            if final_word != u32::from(source_byte) {
                return Err(SourceCodeImageTraceError::UntouchedChanged {
                    site,
                });
            }
            continue;
        };
        let schedule =
            admit_code_cell_schedule(profile, site, source_byte, &events)
                .map_err(|error| SourceCodeImageTraceError::Cell {
                    site,
                    error: SourceCodeCellTraceError::Schedule(error),
                })?;
        if schedule.final_cell != final_word {
            return Err(SourceCodeImageTraceError::Cell {
                site,
                error: SourceCodeCellTraceError::FinalWordMismatch,
            });
        }
        touched.push(SourceCodeImageCellTrace {
            events,
            final_word,
            schedule,
            site,
        });
    }
    Ok(SourceCodeImageTrace {
        outcome,
        source_cells,
        touched,
    })
}

/// Read the first real physical pre-effect version at a touched site.
///
/// The VM trace exposes the live word *before* each reached fetch, operand
/// write or XLAT2. The first such read must equal the source loader's initial
/// word, since all earlier physical effects are included by this collector.
fn initial_effect_word(step: &ProfileStepTrace, site: u32) -> Option<u32> {
    [
        step.memory_reads.fetch,
        step.memory_reads.data,
        step.memory_reads.encryption,
    ]
    .into_iter()
    .flatten()
    .find(|read| read.address == site)
    .map(|read| read.value)
}

/// Read the code word before this step's data write or self-encryption.
fn record_physical_code_fetch(
    step: &ProfileStepTrace,
    trace_index: usize,
    journals: &mut PhysicalImageJournals,
) -> Result<(), SourcePhysicalImageTraceError> {
    use SourceCodeImageTraceError as SourceError;
    use SourcePhysicalImageTraceError as PhysicalError;
    let read = step
        .memory_reads
        .fetch
        .ok_or(PhysicalError::Source(SourceError::InvalidExecution))?;
    journals.code_fetches.push(SourcePhysicalCodeFetch {
        code_address: read.address,
        last_data_write_step: journals
            .last_data_write_steps
            .get(&read.address)
            .copied(),
        last_word_effect: journals
            .last_word_effects
            .get(&read.address)
            .copied(),
        trace_index,
        value: read.value,
    });
    Ok(())
}

/// Record one source-independent data-operand read, before its own write.
fn record_physical_operand_read(
    step: &ProfileStepTrace,
    trace_index: usize,
    journals: &mut PhysicalImageJournals,
) -> Result<(), SourcePhysicalImageTraceError> {
    use SourceCodeImageTraceError as SourceError;
    use SourcePhysicalImageTraceError as PhysicalError;
    if let Some(opcode @ (b'j' | b'i' | b'p' | b'*')) = step.decoded {
        let read = step
            .memory_reads
            .data
            .ok_or(PhysicalError::Source(SourceError::InvalidExecution))?;
        journals.data_reads.push(SourcePhysicalDataRead {
            code_address: step.before.registers.code_pointer,
            data_address: read.address,
            last_data_write_step: journals
                .last_data_write_steps
                .get(&read.address)
                .copied(),
            last_word_effect: journals
                .last_word_effects
                .get(&read.address)
                .copied(),
            opcode,
            trace_index,
            value: read.value,
        });
        if matches!(opcode, b'p' | b'*') {
            journals.data_writes.push(SourcePhysicalDataWrite {
                after: step.after.registers.accumulator,
                before: read.value,
                code_address: step.before.registers.code_pointer,
                data_address: read.address,
                last_word_effect: journals
                    .last_word_effects
                    .get(&read.address)
                    .copied(),
                opcode,
                trace_index,
            });
            let _previous_data_write = journals
                .last_data_write_steps
                .insert(read.address, trace_index);
            let _previous_word_effect = journals
                .last_word_effects
                .insert(read.address, SourcePhysicalWordEffect::DataWrite {
                    trace_index,
                });
        }
    }
    Ok(())
}

/// Recover the real post-instruction XLAT2 destination, including cases
/// where encryption was idempotent or was applied to an aliased data store.
fn committed_encryption_site(
    step: &ProfileStepTrace,
) -> Result<Option<u32>, SourcePhysicalImageTraceError> {
    use SourceCodeImageTraceError as SourceError;
    use SourcePhysicalImageTraceError as PhysicalError;
    if step.decoded.is_none()
        || step.decoded == Some(b'v')
        || !matches!(step.result, Ok(StepOutcome::Continued))
    {
        return Ok(None);
    }
    // Changed-value deltas are not a complete effect ledger: the VM omits
    // both idempotent XLAT2 and the encryption read on p/* same-site writes.
    let site = step
        .memory_delta
        .encryption
        .map(|effect| effect.address)
        .or_else(|| step.memory_reads.encryption.map(|read| read.address))
        .or_else(|| {
            matches!(step.decoded, Some(b'p' | b'*'))
                .then_some(step.memory_reads.data)
                .flatten()
                .map(|read| read.address)
        })
        .ok_or(PhysicalError::Source(SourceError::InvalidExecution))?;
    Ok(Some(site))
}

/// Project the normative VM's actual I/O into the physical operation ledger.
/// The selected instruction, raw accumulator and byte effect must agree.
fn record_physical_io(
    profile: &ProfileDescriptor,
    step: &ProfileStepTrace,
    trace_index: usize,
    journals: &mut PhysicalImageJournals,
) -> Result<(), SourcePhysicalImageTraceError> {
    use SourceCodeImageTraceError as SourceError;
    use SourcePhysicalImageTraceError as PhysicalError;
    let invalid = || PhysicalError::Source(SourceError::InvalidExecution);
    let code_address = step.before.registers.code_pointer;
    match (step.input, step.output) {
        (Some(read), None)
            if step.decoded == Some(profile.input_instruction()) =>
        {
            let raw_word = step.after.registers.accumulator;
            let expected = match read {
                TraceInput::Byte(byte) => u32::from(byte),
                TraceInput::EndOfInput => profile.eof_word(),
            };
            if raw_word != expected {
                return Err(invalid());
            }
            journals.io_events.push(SourcePhysicalIoEvent::Input {
                code_address,
                raw_word,
                read,
                trace_index,
            });
        },
        (None, Some(byte))
            if step.decoded == Some(profile.output_instruction()) =>
        {
            let accumulator = step.before.registers.accumulator;
            if accumulator.to_le_bytes().first().copied() != Some(byte) {
                return Err(invalid());
            }
            journals.io_events.push(SourcePhysicalIoEvent::Output {
                code_address,
                accumulator,
                byte,
                trace_index,
            });
        },
        (None, None)
            if step.decoded != Some(profile.input_instruction())
                && step.decoded != Some(profile.output_instruction()) => {},
        _ => return Err(invalid()),
    }
    Ok(())
}

/// Extract the real XLAT2 word, accounting for p/* self-alias write order.
fn record_physical_encryption(
    step: &ProfileStepTrace,
    trace_index: usize,
    journals: &mut PhysicalImageJournals,
) -> Result<(), SourcePhysicalImageTraceError> {
    use SourceCodeImageTraceError as SourceError;
    use SourcePhysicalImageTraceError as PhysicalError;
    let invalid = || PhysicalError::Source(SourceError::InvalidExecution);
    let Some(site) = committed_encryption_site(step)? else {
        return Ok(());
    };
    let aliased_data = matches!(step.decoded, Some(b'p' | b'*'))
        .then_some(step.memory_reads.data)
        .flatten()
        .filter(|read| read.address == site);
    let (prior_word, input_word) = if let Some(read) = aliased_data {
        (read.value, step.after.registers.accumulator)
    } else {
        let read = step.memory_reads.encryption.ok_or_else(invalid)?;
        if read.address != site {
            return Err(invalid());
        }
        (read.value, read.value)
    };
    let after =
        malbolge::encrypt_profile_cell(input_word).ok_or_else(invalid)?;
    match step.memory_delta.encryption {
        Some(delta)
            if (delta.address, delta.before, delta.after)
                == (site, prior_word, after) => {},
        None if prior_word == after => {},
        _ => return Err(invalid()),
    }
    journals.encryptions.push(SourcePhysicalEncryptionWrite {
        after,
        code_address: step.before.registers.code_pointer,
        input_word,
        prior_word,
        target_address: site,
        trace_index,
    });
    let _previous = journals
        .last_word_effects
        .insert(site, SourcePhysicalWordEffect::Encryption { trace_index });
    Ok(())
}

/// Record all distinct physical effects of one reached normative VM step.
fn append_physical_step_effects(
    profile: &ProfileDescriptor,
    step: &ProfileStepTrace,
    trace_index: usize,
    journals: &mut PhysicalImageJournals,
) -> Result<(), SourcePhysicalImageTraceError> {
    use std::collections::btree_map::Entry;

    use SourceCodeImageTraceError as SourceError;
    use SourcePhysicalImageTraceError as PhysicalError;
    if step.result.is_err() {
        return Err(PhysicalError::Source(SourceError::InvalidExecution));
    }
    record_physical_code_fetch(step, trace_index, journals)?;
    record_physical_operand_read(step, trace_index, journals)?;
    record_physical_io(profile, step, trace_index, journals)?;
    let mut seen = Vec::with_capacity(4);
    for site in affected_code_sites(step).into_iter().flatten() {
        if seen.contains(&site) {
            continue;
        }
        seen.push(site);
        if usize::try_from(site)
            .is_ok_and(|index| index < journals.source_cells)
        {
            append_site_effects(
                profile,
                site,
                step,
                journals.source.entry(site).or_default(),
            )
            .map_err(|error| {
                PhysicalError::Source(SourceError::Cell { site, error })
            })?;
            continue;
        }
        let old_count = journals.expanded.len();
        let journal = match journals.expanded.entry(site) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => {
                if old_count >= journals.budget.max_expanded_cells() {
                    return Err(PhysicalError::ExpandedLimit);
                }
                let initial = initial_effect_word(step, site).ok_or(
                    PhysicalError::ExpandedCell {
                        site,
                        error: SourceCodeCellTraceError::InvalidEffect,
                    },
                )?;
                entry.insert(ExpandedPhysicalJournal {
                    events: Vec::new(),
                    initial_word: initial,
                })
            },
        };
        append_site_effects(profile, site, step, &mut journal.events)
            .map_err(|error| PhysicalError::ExpandedCell { site, error })?;
    }
    record_physical_encryption(step, trace_index, journals)?;
    Ok(())
}

/// Verify all guest-touched physical memory sites in one normative VM prefix.
///
/// Unlike a caller-selected expanded-site batch, this checks every source
/// cell and *discovers* every reached loader-expanded fetch, physical `p`/`*`
/// write (including idempotent ones), and `i` target encryption. First-event
/// pre-effect words come directly from the source-loaded VM trace, rather
/// than a caller's guessed loader state. All chronological schedules must
/// agree with the final actual VM memory. A bounded prefix is not a whole-C
/// translation proof or evidence of any unexecuted control path.
///
/// # Errors
///
/// Refuses invalid sources/budgets, physical VM failures, incoherent code
/// phases or more than 128 distinct expanded-memory effect sites.
pub fn verify_source_physical_image_trace(
    profile: &'static ProfileDescriptor,
    source: &[u8],
    input: &[u8],
    steps: usize,
) -> Result<SourcePhysicalImageTrace, SourcePhysicalImageTraceError> {
    verify_source_physical_image_trace_with_budget(
        profile,
        source,
        input,
        steps,
        SourcePhysicalTraceBudget::Short,
    )
}

/// Opt into an explicit bounded complete-image replay resource class.
///
/// No chronological or word reconciliation requirement is relaxed. The
/// per-site event ceiling remains unchanged, and the original short verifier
/// continues to use its original resource limits.
///
/// # Errors
///
/// Refuses invalid bounds, loader/execution failures, inconsistent effects,
/// and exhaustion of the selected finite expanded-site budget.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "one VM pass must reconcile both source and expanded code cells"
)]
pub fn verify_source_physical_image_trace_with_budget(
    profile: &'static ProfileDescriptor,
    source: &[u8],
    input: &[u8],
    steps: usize,
    budget: SourcePhysicalTraceBudget,
) -> Result<SourcePhysicalImageTrace, SourcePhysicalImageTraceError> {
    use SourceCodeImageTraceError as SourceError;
    use SourcePhysicalImageTraceError as PhysicalError;
    if steps == 0
        || steps > budget.max_steps()
        || source.len() > budget.max_source_cells()
    {
        return Err(PhysicalError::Source(SourceError::InvalidBound));
    }
    let initial = source
        .iter()
        .copied()
        .filter(|byte| !is_source_whitespace(*byte))
        .collect::<Vec<_>>();
    let source_cells = initial.len();
    let mut machine =
        ProfileMachine::from_source(profile, source, input.to_vec()).map_err(
            |_error| PhysicalError::Source(SourceError::InvalidSource),
        )?;
    let mut journals = PhysicalImageJournals {
        budget,
        code_fetches: Vec::new(),
        data_reads: Vec::new(),
        data_writes: Vec::new(),
        encryptions: Vec::new(),
        expanded: BTreeMap::new(),
        io_events: Vec::new(),
        last_data_write_steps: BTreeMap::new(),
        last_word_effects: BTreeMap::new(),
        source: BTreeMap::new(),
        source_cells,
    };
    let mut failure = None;
    let mut trace_index = 0usize;
    let outcome = machine
        .run_traced(steps, &mut |step| {
            if failure.is_none() {
                failure = append_physical_step_effects(
                    profile,
                    step,
                    trace_index,
                    &mut journals,
                )
                .err();
            }
            trace_index = trace_index.saturating_add(1);
        })
        .map_err(|_error| {
            PhysicalError::Source(SourceError::InvalidExecution)
        })?;
    if let Some(error) = failure {
        return Err(error);
    }
    // Independent aggregate checks protect the per-step projection from
    // silently losing a reached EOF attempt or emitting a host-only byte.
    let actual_output = journals
        .io_events
        .iter()
        .filter_map(|event| match event {
            SourcePhysicalIoEvent::Output { byte, .. } => Some(*byte),
            SourcePhysicalIoEvent::Input { .. } => None,
        })
        .collect::<Vec<_>>();
    let consumed = journals
        .io_events
        .iter()
        .filter(|event| {
            matches!(event, SourcePhysicalIoEvent::Input {
                read: TraceInput::Byte(_),
                ..
            })
        })
        .count();
    if actual_output != machine.output() || consumed != machine.input_consumed()
    {
        return Err(PhysicalError::Source(SourceError::InvalidExecution));
    }
    let mut source_events = journals.source;
    let expanded_events = journals.expanded;
    let mut touched = Vec::with_capacity(source_events.len());
    for (index, source_byte) in initial.into_iter().enumerate() {
        let site = u32::try_from(index).map_err(|_error| {
            PhysicalError::Source(SourceError::InvalidBound)
        })?;
        let final_word = machine.memory_word(site).map_err(|_error| {
            PhysicalError::Source(SourceError::InvalidExecution)
        })?;
        let Some(events) = source_events.remove(&site) else {
            if final_word != u32::from(source_byte) {
                return Err(PhysicalError::Source(
                    SourceError::UntouchedChanged { site },
                ));
            }
            continue;
        };
        let schedule =
            admit_code_cell_schedule(profile, site, source_byte, &events)
                .map_err(|error| {
                    PhysicalError::Source(SourceError::Cell {
                        site,
                        error: SourceCodeCellTraceError::Schedule(error),
                    })
                })?;
        if schedule.final_cell != final_word {
            return Err(PhysicalError::Source(SourceError::Cell {
                site,
                error: SourceCodeCellTraceError::FinalWordMismatch,
            }));
        }
        touched.push(SourceCodeImageCellTrace {
            events,
            final_word,
            schedule,
            site,
        });
    }
    let expanded = expanded_events
        .into_iter()
        .map(|(site, ExpandedPhysicalJournal { initial_word, events })| {
            let error_at = |error| PhysicalError::ExpandedCell { site, error };
            if events.is_empty() {
                return Err(error_at(SourceCodeCellTraceError::MissingEffect));
            }
            let schedule = admit_loaded_code_cell_schedule(
                profile,
                site,
                initial_word,
                &events,
            )
            .map_err(|error| {
                error_at(SourceCodeCellTraceError::Schedule(error))
            })?;
            let final_word = machine.memory_word(site).map_err(|_error| {
                PhysicalError::Source(SourceError::InvalidExecution)
            })?;
            if schedule.final_cell != final_word {
                return Err(error_at(
                    SourceCodeCellTraceError::FinalWordMismatch,
                ));
            }
            Ok(SourceExpandedCodeCellTrace {
                events,
                final_word,
                initial_word,
                outcome,
                schedule,
                site,
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(SourcePhysicalImageTrace {
        code_fetches: journals.code_fetches,
        data_reads: journals.data_reads,
        data_writes: journals.data_writes,
        encryptions: journals.encryptions,
        expanded,
        io_events: journals.io_events,
        source: SourceCodeImageTrace {
            outcome,
            source_cells,
            touched,
        },
    })
}

/// Verify a strictly increasing set of expanded memory positions in one run.
///
/// Every initial full-width word comes from the original source-loaded VM,
/// before any guest step. Events at each requested site are reconstructed in
/// real chronological order from the *same* bounded normative VM execution,
/// then phase-checked against the final actual word. The caller must provide
/// 1..=128 distinct addresses in increasing order, all strictly beyond the
/// graphical source and within the profile's guest memory. An untouched site
/// or inconsistent effect refuses the entire batch. The result retains the
/// source-independent memory positions, not just their input order.
///
/// This authenticates selected physical effects only, not all guest memory
/// and not arbitrary source-C CFG execution or checksum compilation.
///
/// # Errors
///
/// Refuses invalid site sets, source or step budgets, VM execution failures,
/// missing per-site effects and any failed per-site phase/final-word proof.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "source-loaded profile/input/step proof with exact site selection"
)]
pub fn verify_source_expanded_code_cells_trace(
    profile: &'static ProfileDescriptor,
    source: &[u8],
    input: &[u8],
    steps: usize,
    sites: &[u32],
) -> Result<Vec<SourceExpandedCodeCellTrace>, SourceExpandedCodeBatchError> {
    if steps == 0
        || steps > MAX_REVISIT_STEPS
        || source.len() > MAX_REVISIT_SOURCE_CELLS
        || sites.is_empty()
        || sites.len() > MAX_EXPANDED_CODE_CELLS
        || sites
            .iter()
            .copied()
            .zip(sites.iter().copied().skip(1))
            .any(|(previous, current)| previous >= current)
    {
        return Err(SourceExpandedCodeBatchError::InvalidBound);
    }
    let source_cells = source
        .iter()
        .filter(|byte| !is_source_whitespace(**byte))
        .count();
    if sites.iter().any(|&site| {
        site >= profile.memory_words()
            || usize::try_from(site)
                .ok()
                .is_none_or(|index| index < source_cells)
    }) {
        return Err(SourceExpandedCodeBatchError::InvalidBound);
    }
    let mut machine =
        ProfileMachine::from_source(profile, source, input.to_vec())
            .map_err(|_error| SourceExpandedCodeBatchError::InvalidSource)?;
    let mut cells = sites
        .iter()
        .copied()
        .map(|site| {
            let initial_word = machine
                .memory_word(site)
                .map_err(|_error| SourceExpandedCodeBatchError::InvalidBound)?;
            Ok::<_, SourceExpandedCodeBatchError>((
                site,
                initial_word,
                Vec::<CodeCellEvent>::new(),
            ))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut failure = None;
    let outcome = machine
        .run_traced(steps, &mut |step| {
            if failure.is_some() {
                return;
            }
            for (site, _initial_word, events) in &mut cells {
                if let Err(error) =
                    append_site_effects(profile, *site, step, events)
                {
                    failure = Some(SourceExpandedCodeBatchError::Cell {
                        site: *site,
                        error,
                    });
                    break;
                }
            }
        })
        .map_err(|_error| SourceExpandedCodeBatchError::InvalidExecution)?;
    if let Some(error) = failure {
        return Err(error);
    }
    cells
        .into_iter()
        .map(|(site, initial_word, events)| {
            let report =
                |error| SourceExpandedCodeBatchError::Cell { site, error };
            if events.is_empty() {
                return Err(report(SourceCodeCellTraceError::MissingEffect));
            }
            let schedule = admit_loaded_code_cell_schedule(
                profile,
                site,
                initial_word,
                &events,
            )
            .map_err(|error| {
                report(SourceCodeCellTraceError::Schedule(error))
            })?;
            let final_word = machine.memory_word(site).map_err(|_error| {
                SourceExpandedCodeBatchError::InvalidExecution
            })?;
            if schedule.final_cell != final_word {
                return Err(report(
                    SourceCodeCellTraceError::FinalWordMismatch,
                ));
            }
            Ok(SourceExpandedCodeCellTrace {
                events,
                final_word,
                initial_word,
                outcome,
                schedule,
                site,
            })
        })
        .collect()
}

/// Verify an expanded-memory cell, including a guest-created future opcode.
///
/// This is the one-cell specialization of the source-loaded batch checker.
/// The selected address must be outside the graphical source but inside the
/// profile memory. The normative VM supplies its exact initial full-width
/// word, reached data writes, jump encryptions and final word. An untouched
/// cell refuses. No C23 control or unbounded behavior is inferred.
///
/// # Errors
///
/// Refuses invalid source/geometry/bounds, unsupported execution, a missing
/// physical effect, stale word versions or a different actual final word.
#[expect(
    clippy::too_many_arguments,
    reason = "normative profile, source/input, bounded trace and expanded site"
)]
pub fn verify_source_expanded_code_cell_trace(
    profile: &'static ProfileDescriptor,
    source: &[u8],
    input: &[u8],
    steps: usize,
    site: u32,
) -> Result<SourceExpandedCodeCellTrace, SourceCodeCellTraceError> {
    let traces = verify_source_expanded_code_cells_trace(
        profile,
        source,
        input,
        steps,
        &[site],
    )
    .map_err(|failure| match failure {
        SourceExpandedCodeBatchError::InvalidBound => {
            SourceCodeCellTraceError::InvalidBound
        },
        SourceExpandedCodeBatchError::InvalidExecution => {
            SourceCodeCellTraceError::InvalidExecution
        },
        SourceExpandedCodeBatchError::InvalidSource => {
            SourceCodeCellTraceError::InvalidSource
        },
        SourceExpandedCodeBatchError::Cell { error, .. } => error,
    })?;
    traces
        .into_iter()
        .next()
        .ok_or(SourceCodeCellTraceError::InvalidBound)
}
