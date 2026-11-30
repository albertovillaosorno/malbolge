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
//   - Bounded state-space proposals for source-proven guest byte streams.
// - Must-Not:
//   - Publish a proposal without independent layout and normative VM proof.
// - Allows:
//   - Inputs: canonical current-profile decoder phases and expected bytes.
//   - Outputs: one optional bounded linear guest proposal.
//   - Side effects: none.
// - Split-When:
//   - General layout synthesis becomes an independently owned algorithm.
// - Merge-When:
//   - The production verifier directly consumes equivalent search proposals.
// - Summary:
//   - Search byte effects by guest accumulator state, not fixture identity.

//! Bounded, deterministic proposals for relocated linear guest byte streams.

use std::array::from_fn;
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};
use std::iter::repeat_n;
use std::slice::from_ref;

use super::{
    HIGH_TRIT_WEIGHT, LinearLayout, LinearOpcode, ProfileDescriptor,
    cached_output_tail, verified_output_stream_layout,
};

// Source address relocation uses a graphical code byte in 33..=126.
// Every data write must be outside the entire source. State and work bounds
// prevent unpredictable negative-case search amplification.
// Decoder phases wrap after 94 code cells. The second partial phase offers
// different loader-tail seeds but costs extra work for every rejected stream.
// Explore the full graphical relocation bound (126 source cells), with
// deterministic caps on the state search for each layout geometry.
const MAX_SOURCE_LENGTH: usize = 126;
const MAX_STATES_PER_POSITION: usize = 16_384;
const MAX_STEPS_PER_GEOMETRY: usize = 700_000;
// A rejected completion may still succeed with later source-cell padding.
// Bound verifier work spent on complete proposals in each source geometry.
const MAX_COMPLETION_CHECKS_PER_GEOMETRY: usize = 4;

/// Every step owns one already-synthesized instruction and its predecessor.
/// A per-position state retains only one path for each output index and exact
/// accumulator word; no source bytes are admitted by this proposal structure.
#[derive(Clone, Copy)]
struct SearchStep {
    operation: LinearOpcode,
    predecessor: usize,
}

/// Source-scratch histories also record the original graphical data byte.
#[derive(Clone, Copy)]
struct ScratchLink {
    operand: Option<u8>,
    operation: LinearOpcode,
    predecessor: usize,
}

impl ScratchLink {
    const ROOT: Self = Self {
        operand: None,
        operation: LinearOpcode::NoOperation,
        predecessor: 0,
    };
}

type ScratchEffect = (LinearOpcode, Option<u8>);
type ScratchPath = Vec<ScratchEffect>;

#[derive(Clone, Copy)]
struct RevisitLimits {
    beam_limit: usize,
    history_budget: usize,
    maximum_emitted: usize,
    minimum_emitted: usize,
}

impl RevisitLimits {
    const fn new(
        minimum_emitted: usize,
        maximum_emitted: usize,
        beam_limit: usize,
        history_budget: usize,
    ) -> Self {
        Self {
            beam_limit,
            history_budget,
            maximum_emitted,
            minimum_emitted,
        }
    }
}

#[derive(Clone, Copy)]
struct ScratchJumpSpec {
    history_budget: usize,
    jump_position: usize,
    prefix_outputs: usize,
}

struct ScratchJumpGeometry {
    scratch_limit: usize,
    spec: ScratchJumpSpec,
    target: usize,
}

struct VariableScratchSearch {
    geometry: ScratchJumpGeometry,
    links: Vec<ScratchLink>,
    operand_cells: Vec<[u8; 8]>,
    profile: &'static ProfileDescriptor,
}

type SplitAddressMap = (Vec<Option<usize>>, Vec<u8>);
type SplitSearchInput<'cells> = (&'static ProfileDescriptor, &'cells [[u8; 6]]);

type ScratchStates = BTreeMap<(usize, u32), usize>;

type SearchStates = BTreeMap<(usize, u32), usize>;
type SuccessorProposals = BTreeMap<(usize, u32), SearchStep>;

struct SearchGeometry<'memory> {
    memory: &'memory [u32],
    prefix: usize,
    prefix_outputs: usize,
    source_length: usize,
}

#[derive(Clone, Copy)]
struct SplitSearchSpec<'geometry, 'memory> {
    additional_relocations: &'geometry [usize],
    geometry: &'geometry SearchGeometry<'memory>,
    step_budget: usize,
    terminal: TerminalSuffix,
}

struct SplitCandidate<'positions> {
    additional_relocations: &'positions [usize],
    prefix: usize,
    source_length: usize,
    step_budget: usize,
    terminal: TerminalSuffix,
}

struct SplitScan<'cells, const N: usize> {
    expected: [u8; N],
    profile: &'static ProfileDescriptor,
    source_cells: &'cells [[u8; 6]],
}

#[derive(Clone, Copy)]
struct TerminalSearchRange {
    length_floor: usize,
    maximum_length: usize,
    maximum_prefix: usize,
    step_budget: usize,
    terminal: TerminalSuffix,
}

struct TerminalSearch<'cells, const N: usize> {
    expected: [u8; N],
    profile: &'static ProfileDescriptor,
    range: TerminalSearchRange,
    source_cells: &'cells [[u8; 6]],
}

#[derive(Clone, Copy)]
struct SearchWord {
    future: [Option<u32>; 4],
    remaining: usize,
    target_emitted: usize,
    value: u32,
}

type ReachablePair = Option<(u32, u32)>;

type PairedWriteSource = (usize, Vec<u8>);
type PairedWritePaths = Vec<(u32, u16)>;
type PairedWriteExpectation<'cells, const N: usize> =
    ([u8; N], &'cells [[u8; 6]]);

struct RelocatedWriteGeometry<'source> {
    first_base: usize,
    memory_words: usize,
    profile: &'static ProfileDescriptor,
    source: &'source [u8],
}

#[derive(Clone, Copy)]
struct StraightSearchSpec<'geometry, 'memory> {
    geometry: &'geometry SearchGeometry<'memory>,
    step_budget: usize,
    terminal: TerminalSuffix,
}

struct SearchFrontier {
    states: SearchStates,
    steps: Vec<SearchStep>,
}

struct DeferredCompletion {
    last_index: usize,
    output: bool,
    position: usize,
}

#[derive(Default)]
struct CompletionBudget {
    deferred: Option<DeferredCompletion>,
    early_checks: usize,
}

struct CompletionTracker<'geometry, 'memory> {
    budget: CompletionBudget,
    geometry: &'geometry SearchGeometry<'memory>,
    target: u8,
    target_emitted: usize,
    terminal: TerminalSuffix,
}

struct BeamRepresentatives {
    largest: u32,
    reachable: [ReachablePair; 4],
    smallest: u32,
}

/// A normative two-output prefix at the exact boundary before its halt.
/// Its skipped cells are loader-valid data, not interchangeable opcodes.
struct RevisitedScratchPrefix {
    data: usize,
    operands: Vec<[u8; 8]>,
    operations: Vec<LinearOpcode>,
    target: usize,
}

struct ScratchTripleRevisit<'prefix> {
    jump_word: u8,
    prefix: &'prefix RevisitedScratchPrefix,
    scratch: usize,
}

type TripleScratchFrontier = BTreeMap<u32, usize>;

type ProgressWordMap<T> = BTreeMap<(usize, u32), T>;
type RevisitByteRanges = BTreeMap<(usize, u8), (u32, u32)>;
type PendingRevisitHistory<'layer> =
    (&'layer ProgressWordMap<ScratchLink>, &'layer [ScratchLink]);

struct InvalidRevisitPath;

// The normative prefix owns the VM words after its real source writes. New
// source operands can be chosen only outside its read/write and encryption
// footprint. Every subsequent guest proposal still receives independent replay.
struct RevisitStreamPrefix {
    initial_accumulator: u32,
    initial_slot: u32,
    last_code: usize,
    operands: Vec<[u8; 8]>,
    operations: Vec<LinearOpcode>,
    profile: &'static ProfileDescriptor,
    sensitive: BTreeSet<u32>,
    target: u32,
    vm: super::ProfileMachine,
    written: BTreeSet<u32>,
}

struct StreamRevisit<'prefix> {
    jump_operand: u8,
    prefix: &'prefix RevisitStreamPrefix,
    start: usize,
    starting_operations: Vec<LinearOpcode>,
}

struct RevisitLayer<'geometry> {
    expected: &'geometry [u8],
    operand: RevisitOperand<'geometry>,
    profile: &'static ProfileDescriptor,
    remaining: usize,
}

#[derive(Clone, Copy)]
enum RevisitOperand<'geometry> {
    Fixed(u32),
    Fresh(&'geometry [u8]),
}

#[derive(Clone, Copy)]
enum TerminalSuffix {
    Crazy,
    Noop,
    Output,
    Relocate,
    Rotate,
}

impl RevisitStreamPrefix {
    fn fresh(&self, slot: u32) -> bool {
        fresh_revisit_operand(slot, self.target, &self.sensitive, &self.written)
    }

    fn jump_operands(&self) -> Option<Vec<u8>> {
        let options = if self.fresh(self.initial_slot) {
            self.operands
                .get(usize::try_from(self.initial_slot).ok()?)?
                .to_vec()
        } else {
            let actual = self.vm.memory_word(self.initial_slot).ok()?;
            u8::try_from(actual)
                .ok()
                .into_iter()
                .filter(|byte| (33..=126).contains(byte))
                .collect()
        };
        Some(
            options
                .into_iter()
                .filter(|&byte| {
                    u32::from(byte).saturating_add(1) < self.initial_slot
                })
                .collect(),
        )
    }

    fn new(
        profile: &'static ProfileDescriptor,
        expected: [u8; 3],
    ) -> Option<Self> {
        let prefix =
            verified_revisited_source_scratch_triple(profile, expected)?;
        let source = prefix.source();
        let target = usize::from(*source.first()?).checked_add(1)?;
        let vm = scratch_prefix_before_halt(profile, &prefix, &expected)?;
        let initial_slot = vm.registers().data_pointer;
        if usize::try_from(initial_slot).ok()? >= target
            || target >= source.len()
        {
            return None;
        }
        let sensitive = scratch_sensitive_reads(&prefix)?;
        let written = prefix
            .data_write_positions()
            .iter()
            .flatten()
            .copied()
            .collect();
        let mut operands = graphical_scratch_operands(profile)?;
        for options in &mut operands {
            options.sort_unstable();
        }
        Some(Self {
            initial_accumulator: vm.registers().accumulator,
            initial_slot,
            last_code: source.len().checked_sub(1)?,
            operands,
            operations: decode_scratch_prefix(source, target)?,
            profile,
            sensitive,
            target: u32::try_from(target).ok()?,
            vm,
            written,
        })
    }
}

impl RevisitLayer<'_> {
    fn insert(
        &self,
        next: &mut ProgressWordMap<ScratchLink>,
        (emitted, accumulator): (usize, u32),
        link: ScratchLink,
    ) {
        let Some(progress) = emitted.checked_add(usize::from(
            link.operation == LinearOpcode::OutputByte,
        )) else {
            return;
        };
        let Some(outputs) = self.expected.get(progress..) else {
            return;
        };
        if can_fit_effects(
            self.remaining,
            malbolge::profile_low_byte(accumulator),
            outputs,
        ) {
            let _previous = next.entry((progress, accumulator)).or_insert(link);
        }
    }

    fn proposals(&self, states: &SearchStates) -> ProgressWordMap<ScratchLink> {
        let mut next = ProgressWordMap::new();
        for (&(emitted, accumulator), &predecessor) in states {
            let mut insert = |operation, value, operand| {
                self.insert(&mut next, (emitted, value), ScratchLink {
                    operand,
                    operation,
                    predecessor,
                });
            };
            insert(LinearOpcode::NoOperation, accumulator, None);
            if self
                .expected
                .get(emitted)
                .is_some_and(|&byte| matches_byte(accumulator, byte))
            {
                insert(LinearOpcode::OutputByte, accumulator, None);
            }
            self.operand.for_each_word(|word, operand| {
                insert(
                    LinearOpcode::CrazyData,
                    malbolge::profile_crazy(
                        word,
                        accumulator,
                        self.profile.word_trits(),
                    ),
                    operand,
                );
                insert(
                    LinearOpcode::RotateData,
                    malbolge::profile_rotate(word, self.profile.memory_words()),
                    operand,
                );
            });
        }
        next
    }
}

impl RevisitOperand<'_> {
    fn accepts(self, (operation, operand): ScratchEffect) -> bool {
        match (operation, operand, self) {
            (LinearOpcode::NoOperation | LinearOpcode::OutputByte, None, _)
            | (
                LinearOpcode::CrazyData | LinearOpcode::RotateData,
                None,
                Self::Fixed(_),
            ) => true,
            (
                LinearOpcode::CrazyData | LinearOpcode::RotateData,
                Some(byte),
                Self::Fresh(options),
            ) => options.contains(&byte),
            _ => false,
        }
    }

    fn for_each_word(self, mut visit: impl FnMut(u32, Option<u8>)) {
        match self {
            Self::Fixed(word) => visit(word, None),
            Self::Fresh(options) => {
                for &byte in options {
                    visit(u32::from(byte), Some(byte));
                }
            },
        }
    }
}

impl<'prefix> StreamRevisit<'prefix> {
    fn complete(
        &self,
        expected: &[u8],
        prior_length: usize,
        history: PendingRevisitHistory<'_>,
    ) -> Result<Option<LinearLayout>, InvalidRevisitPath> {
        let (next, links) = history;
        for (&_, &last) in
            next.range((expected.len(), 0)..=(expected.len(), u32::MAX))
        {
            let mut suffix = reconstruct_scratch_history(
                links,
                last.predecessor,
                prior_length,
            )
            .ok_or(InvalidRevisitPath)?;
            if suffix.len() != prior_length {
                return Err(InvalidRevisitPath);
            }
            suffix.push((last.operation, last.operand));
            let operations =
                self.operations(&suffix).ok_or(InvalidRevisitPath)?;
            if let Some(layout) = verify_scratch_continuation(
                self.prefix.profile,
                expected,
                &operations,
            ) {
                return Ok(Some(layout));
            }
        }
        Ok(None)
    }

    fn new(
        prefix: &'prefix RevisitStreamPrefix,
        jump_operand: u8,
    ) -> Option<Self> {
        if !prefix.jump_operands()?.contains(&jump_operand) {
            return None;
        }
        let mut starting_operations = prefix.operations.clone();
        if prefix.fresh(prefix.initial_slot) {
            *starting_operations
                .get_mut(usize::try_from(prefix.initial_slot).ok()?)? =
                LinearOpcode::SkippedDataByte {
                    byte: u32::from(jump_operand),
                };
        }
        starting_operations.push(LinearOpcode::RelocateDataPointer);
        Some(Self {
            jump_operand,
            prefix,
            start: usize::from(jump_operand).checked_add(1)?,
            starting_operations,
        })
    }

    fn operand(&self, address: usize) -> Option<RevisitOperand<'_>> {
        let slot = u32::try_from(address).ok()?;
        // Revisiting the relocation's own data cell must consume the same
        // word, not a new speculative operand chosen for that address.
        if slot == self.prefix.initial_slot {
            return Some(RevisitOperand::Fixed(u32::from(self.jump_operand)));
        }
        if self.prefix.fresh(slot) {
            return Some(RevisitOperand::Fresh(
                self.prefix.operands.get(address)?,
            ));
        }
        Some(RevisitOperand::Fixed(
            self.prefix.vm.memory_word(slot).ok()?,
        ))
    }

    fn operations(
        &self,
        suffix: &[ScratchEffect],
    ) -> Option<Vec<LinearOpcode>> {
        let mut operations = self.starting_operations.clone();
        for (offset, &effect) in suffix.iter().enumerate() {
            let address = self.start.checked_add(offset)?;
            if address >= self.prefix.last_code
                || !self.operand(address)?.accepts(effect)
            {
                return None;
            }
            let (operation, operand) = effect;
            if let Some(byte) = operand {
                *operations.get_mut(address)? =
                    LinearOpcode::SkippedDataByte { byte: u32::from(byte) };
            }
            operations.push(operation);
        }
        operations.push(LinearOpcode::Halt);
        Some(operations)
    }

    fn search(&self, expected: &[u8]) -> Option<LinearLayout> {
        let mut links = vec![ScratchLink::ROOT];
        let mut states = BTreeMap::from([(
            (3usize, self.prefix.initial_accumulator),
            0usize,
        )]);
        let spec = RevisitLimits::new(
            3,
            expected.len(),
            MAX_STATES_PER_POSITION,
            MAX_STEPS_PER_GEOMETRY,
        );
        for address in self.start..self.prefix.last_code {
            if !history_predecessors_exist(&states, links.len()) {
                return None;
            }
            let layer = RevisitLayer {
                expected,
                operand: self.operand(address)?,
                profile: self.prefix.profile,
                remaining: self
                    .prefix
                    .last_code
                    .saturating_sub(address.saturating_add(1)),
            };
            let next = layer.proposals(&states);
            if !revisit_layer_fits(
                links.len(),
                next.len(),
                spec.beam_limit,
                spec.history_budget,
            ) {
                break;
            }
            if let Some(layout) = self
                .complete(
                    expected,
                    address.checked_sub(self.start)?,
                    (&next, &links),
                )
                .ok()?
            {
                return Some(layout);
            }
            // Exact high words at multiple output counts matter to later
            // crazy writes. Only retained links consume permanent history.
            states = append_revisit_links(&mut links, next, spec);
            if states.is_empty() {
                break;
            }
        }
        None
    }
}

impl RevisitedScratchPrefix {
    fn new(
        profile: &'static ProfileDescriptor,
        expected: [u8; 2],
    ) -> Option<Self> {
        let prefix =
            verified_variable_source_scratch_at_jump(profile, expected, 0, 0)?;
        let source = prefix.source();
        let target = usize::from(*source.first()?).checked_add(1)?;
        let guest = scratch_prefix_before_halt(profile, &prefix, &expected)?;
        let data = usize::try_from(guest.registers().data_pointer).ok()?;
        if data >= target || source.len() <= target {
            return None;
        }
        let mut operands = graphical_scratch_operands(profile)?;
        for options in &mut operands {
            options.sort_unstable();
        }
        Some(Self {
            data,
            operands,
            operations: decode_scratch_prefix(source, target)?,
            target,
        })
    }

    fn scratch_positions(&self) -> Vec<usize> {
        let mut positions = (self.data.max(34)..self.target.saturating_sub(7))
            .collect::<Vec<_>>();
        let middle = self.target.saturating_mul(2).div_euclid(3);
        positions.sort_unstable_by_key(|&at| (at.abs_diff(middle), at));
        positions
    }
}

impl<'prefix> ScratchTripleRevisit<'prefix> {
    fn complete(
        &self,
        (profile, expected): (&'static ProfileDescriptor, [u8; 3]),
        (seed, depth): (u8, usize),
        (frontier, links): (&TripleScratchFrontier, &[ScratchLink]),
    ) -> Result<Option<LinearLayout>, InvalidRevisitPath> {
        let last_byte = *expected.last().ok_or(InvalidRevisitPath)?;
        for (&accumulator, &last) in frontier {
            if !matches_byte(accumulator, last_byte) {
                continue;
            }
            let suffix = reconstruct_scratch_history(links, last, depth)
                .ok_or(InvalidRevisitPath)?;
            if suffix.len() != depth {
                return Err(InvalidRevisitPath);
            }
            let operations =
                self.operations(seed, &suffix).ok_or(InvalidRevisitPath)?;
            if let Some(layout) =
                verify_scratch_continuation(profile, &expected, &operations)
            {
                return Ok(Some(layout));
            }
        }
        Ok(None)
    }

    fn install_suffix_operands(
        &self,
        operations: &mut [LinearOpcode],
        suffix: &[ScratchEffect],
    ) -> Option<()> {
        for (index, &(operation, operand)) in suffix.iter().enumerate() {
            let byte = match (operation, operand) {
                (LinearOpcode::NoOperation, None) => continue,
                (
                    LinearOpcode::CrazyData | LinearOpcode::RotateData,
                    Some(byte),
                ) => byte,
                _ => return None,
            };
            if !self.operands(index)?.contains(&byte) {
                return None;
            }
            let at = self.scratch.checked_add(index)?.checked_add(1)?;
            *operations.get_mut(at)? =
                LinearOpcode::SkippedDataByte { byte: u32::from(byte) };
        }
        Some(())
    }

    fn new(
        prefix: &'prefix RevisitedScratchPrefix,
        scratch: usize,
    ) -> Option<Self> {
        if !(prefix.data.max(34)..prefix.target.saturating_sub(7))
            .contains(&scratch)
        {
            return None;
        }
        let jump_word = u8::try_from(scratch.checked_sub(1)?).ok()?;
        if !prefix
            .operands
            .get(scratch.checked_add(1)?)?
            .contains(&jump_word)
        {
            return None;
        }
        Some(Self {
            jump_word,
            prefix,
            scratch,
        })
    }

    fn next_frontier(
        &self,
        profile: &ProfileDescriptor,
        depth: usize,
        history: (&TripleScratchFrontier, &mut Vec<ScratchLink>),
    ) -> Option<TripleScratchFrontier> {
        let (frontier, links) = history;
        if frontier
            .values()
            .any(|&predecessor| predecessor >= links.len())
        {
            return None;
        }
        let mut next = BTreeMap::new();
        let options = self.operands(depth)?;
        for (&accumulator, &predecessor) in frontier {
            let mut insert = |result, operation, operand| {
                let _retained = next.entry(result).or_insert(ScratchLink {
                    operand,
                    operation,
                    predecessor,
                });
            };
            insert(accumulator, LinearOpcode::NoOperation, None);
            for &byte in options {
                insert(
                    malbolge::profile_crazy(
                        u32::from(byte),
                        accumulator,
                        profile.word_trits(),
                    ),
                    LinearOpcode::CrazyData,
                    Some(byte),
                );
                insert(
                    malbolge::profile_rotate(
                        u32::from(byte),
                        profile.memory_words(),
                    ),
                    LinearOpcode::RotateData,
                    Some(byte),
                );
            }
        }
        if next.is_empty()
            || next.len() > MAX_STATES_PER_POSITION
            || next.len() > MAX_STEPS_PER_GEOMETRY.checked_sub(links.len())?
        {
            return None;
        }
        Some(
            next.into_iter()
                .map(|(word, link)| {
                    let index = links.len();
                    links.push(link);
                    (word, index)
                })
                .collect(),
        )
    }

    fn operands(&self, depth: usize) -> Option<&[u8]> {
        if depth >= 5 {
            return None;
        }
        if depth == 0 {
            return Some(from_ref(&self.jump_word));
        }
        self.prefix
            .operands
            .get(self.scratch.checked_add(depth)?.checked_add(1)?)
            .map(<[u8; 8]>::as_slice)
    }

    fn operations(
        &self,
        seed: u8,
        suffix: &[ScratchEffect],
    ) -> Option<Vec<LinearOpcode>> {
        if suffix.len() > 5
            || !self.prefix.operands.get(self.scratch)?.contains(&seed)
        {
            return None;
        }
        let mut operations = self.prefix.operations.clone();
        *operations.get_mut(self.scratch)? =
            LinearOpcode::SkippedDataByte { byte: u32::from(seed) };
        *operations.get_mut(self.scratch.checked_add(1)?)? =
            LinearOpcode::SkippedDataByte {
                byte: u32::from(self.jump_word),
            };
        self.install_suffix_operands(&mut operations, suffix)?;
        operations.extend(repeat_n(
            LinearOpcode::NoOperation,
            self.scratch.checked_sub(self.prefix.data)?,
        ));
        operations.extend([
            LinearOpcode::RotateData,
            LinearOpcode::RelocateDataPointer,
            LinearOpcode::RotateData,
        ]);
        operations.extend(suffix.iter().map(|(operation, _)| *operation));
        operations.extend([LinearOpcode::OutputByte, LinearOpcode::Halt]);
        Some(operations)
    }

    fn search_seed(
        &self,
        profile: &'static ProfileDescriptor,
        expected: [u8; 3],
        seed: u8,
    ) -> Option<LinearLayout> {
        let rotated =
            malbolge::profile_rotate(u32::from(seed), profile.memory_words());
        let evolved = malbolge::profile_rotate(rotated, profile.memory_words());
        let mut links = vec![ScratchLink::ROOT];
        let mut frontier = TripleScratchFrontier::from([(evolved, 0usize)]);
        for depth in 0..=5 {
            let candidate = self
                .complete(
                    (profile, expected),
                    (seed, depth),
                    (&frontier, &links),
                )
                .ok()?;
            if candidate.is_some() {
                return candidate;
            }
            if depth == 5 {
                break;
            }
            frontier =
                self.next_frontier(profile, depth, (&frontier, &mut links))?;
        }
        None
    }
}

impl ScratchJumpGeometry {
    fn new(
        profile: &'static ProfileDescriptor,
        expected: &[u8],
        spec: ScratchJumpSpec,
    ) -> Option<Self> {
        if spec.prefix_outputs > spec.jump_position
            || expected
                .get(..spec.prefix_outputs)?
                .iter()
                .any(|&byte| byte != 0)
            || expected.is_empty()
            || expected.len() > 12
            || spec.history_budget == 0
            || profile.id() != malbolge::current_profile().id()
        {
            return None;
        }
        let jump_phase = u32::try_from(spec.jump_position).ok()?;
        let jump_cell = (33u8..=126).find(|&byte| {
            malbolge::decode_profile_instruction(u32::from(byte), jump_phase)
                == Some(b'i')
        })?;
        let target = usize::from(jump_cell).checked_add(1)?;
        // A forward jump encrypts target - 1: that cell is not fresh scratch.
        let scratch_limit =
            target.checked_sub(spec.jump_position)?.checked_sub(2)?;
        Some(Self {
            scratch_limit,
            spec,
            target,
        })
    }

    fn reconstruct(
        &self,
        links: &[ScratchLink],
        last: usize,
        length: usize,
    ) -> Option<Vec<LinearOpcode>> {
        if length > self.scratch_limit {
            return None;
        }
        let path = reconstruct_scratch_history(links, last, length)?;
        if path.len() != length {
            return None;
        }
        let mut operations = vec![LinearOpcode::NoOperation; self.target];
        for operation in operations.iter_mut().take(self.spec.prefix_outputs) {
            *operation = LinearOpcode::OutputByte;
        }
        *operations.get_mut(self.spec.jump_position)? =
            LinearOpcode::JumpForward {
                target: u32::try_from(self.target).ok()?,
            };
        for (index, (_, operand)) in path.iter().enumerate() {
            if let Some(byte) = operand {
                let address = self
                    .spec
                    .jump_position
                    .checked_add(index)?
                    .checked_add(1)?;
                *operations.get_mut(address)? =
                    LinearOpcode::SkippedDataByte { byte: u32::from(*byte) };
            }
        }
        operations.extend(path.into_iter().map(|(operation, _)| operation));
        operations.push(LinearOpcode::Halt);
        Some(operations)
    }
}

impl VariableScratchSearch {
    fn complete<T>(
        &self,
        states: &ScratchStates,
        mut admit: impl FnMut(&[LinearOpcode]) -> Option<T>,
    ) -> Option<T> {
        // Three early candidates and the furthest completed source geometry.
        let mut early_checks = 0usize;
        let mut latest = None;
        for (&(length, _), &last) in states {
            if early_checks == MAX_COMPLETION_CHECKS_PER_GEOMETRY - 1 {
                latest = Some((last, length));
                continue;
            }
            let operations =
                self.geometry.reconstruct(&self.links, last, length)?;
            if let Some(accepted) = admit(&operations) {
                return Some(accepted);
            }
            early_checks = early_checks.checked_add(1)?;
        }
        let (last, length) = latest?;
        admit(&self.geometry.reconstruct(&self.links, last, length)?)
    }

    fn extend_state(
        &mut self,
        successors: &mut ScratchStates,
        state: (usize, u32),
        predecessor: usize,
    ) -> Option<()> {
        let (length, accumulator) = state;
        if length.saturating_add(2) > self.geometry.scratch_limit {
            return Some(());
        }
        let address = self
            .geometry
            .spec
            .jump_position
            .checked_add(length)?
            .checked_add(1)?;
        let options = *self.operand_cells.get(address)?;
        let next_length = length.checked_add(1)?;
        self.retain_first(
            successors,
            (next_length, accumulator),
            ScratchLink {
                operand: None,
                operation: LinearOpcode::NoOperation,
                predecessor,
            },
        )?;
        for data in options {
            let operand = u32::from(data);
            for (operation, result) in [
                (
                    LinearOpcode::CrazyData,
                    malbolge::profile_crazy(operand, accumulator, 15),
                ),
                (
                    LinearOpcode::RotateData,
                    malbolge::profile_rotate(
                        operand,
                        self.profile.memory_words(),
                    ),
                ),
            ] {
                self.retain_first(
                    successors,
                    (next_length, result),
                    ScratchLink {
                        operand: Some(data),
                        operation,
                        predecessor,
                    },
                )?;
            }
        }
        Some(())
    }

    fn finish(
        &mut self,
        frontier: &ScratchStates,
        finished: &mut ScratchStates,
        byte: u8,
    ) -> Option<()> {
        for (&(length, accumulator), &predecessor) in frontier {
            if !matches_byte(accumulator, byte)
                || length >= self.geometry.scratch_limit
            {
                continue;
            }
            self.retain_first(
                finished,
                (length.checked_add(1)?, accumulator),
                ScratchLink {
                    operand: None,
                    operation: LinearOpcode::OutputByte,
                    predecessor,
                },
            )?;
        }
        Some(())
    }

    fn next_byte(
        &mut self,
        states: ScratchStates,
        byte: u8,
    ) -> Option<ScratchStates> {
        let mut frontier = states;
        let mut finished = ScratchStates::new();
        for depth in 0usize..=5 {
            self.finish(&frontier, &mut finished, byte)?;
            if depth == 5 {
                break;
            }
            let mut successors = ScratchStates::new();
            for (&state, &predecessor) in &frontier {
                self.extend_state(&mut successors, state, predecessor)?;
            }
            frontier = successors;
            if frontier.is_empty() || frontier.len() > 50_000 {
                break;
            }
        }
        (!finished.is_empty()).then_some(finished)
    }

    fn retain_first(
        &mut self,
        states: &mut ScratchStates,
        key: (usize, u32),
        link: ScratchLink,
    ) -> Option<()> {
        if link.predecessor >= self.links.len() {
            return None;
        }
        if let Entry::Vacant(entry) = states.entry(key) {
            let index = self.links.len();
            if index >= self.geometry.spec.history_budget {
                return None;
            }
            self.links.push(link);
            let _inserted = entry.insert(index);
        }
        Some(())
    }
}

impl BeamRepresentatives {
    fn record_reachable(&mut self, distance: usize, accumulator: u32) {
        if let Some(slot) = self.reachable.get_mut(distance.saturating_sub(1)) {
            match slot {
                Some((_, largest)) => *largest = accumulator,
                None => *slot = Some((accumulator, accumulator)),
            }
        }
    }

    fn retains(&self, accumulator: u32) -> bool {
        accumulator == self.smallest
            || accumulator == self.largest
            || self.reachable.iter().flatten().any(|&(smallest, largest)| {
                accumulator == smallest || accumulator == largest
            })
    }
}

impl TerminalSuffix {
    const fn before_halt(self) -> (LinearOpcode, usize) {
        match self {
            Self::Output => (LinearOpcode::OutputByte, 4),
            Self::Noop => (LinearOpcode::NoOperation, 0),
            Self::Crazy => (LinearOpcode::CrazyData, 2),
            Self::Rotate => (LinearOpcode::RotateData, 3),
            Self::Relocate => (LinearOpcode::RelocateDataPointer, 1),
        }
    }

    const fn emitted_before_tail(self, total: usize) -> usize {
        match self {
            Self::Output => total.saturating_sub(1),
            Self::Noop | Self::Crazy | Self::Rotate | Self::Relocate => total,
        }
    }
}

impl SearchGeometry<'_> {
    fn valid_source_extent(&self, decoder_cells: usize) -> bool {
        self.source_length <= MAX_SOURCE_LENGTH
            && self.source_length <= decoder_cells
            && self.prefix_outputs <= self.prefix
            && self
                .prefix
                .checked_add(4)
                .is_some_and(|minimum| minimum <= self.source_length)
    }
}

impl SearchFrontier {
    fn new(prefix_outputs: usize) -> Self {
        Self {
            states: SearchStates::from([((prefix_outputs, 0u32), 0usize)]),
            steps: vec![SearchStep {
                operation: LinearOpcode::NoOperation,
                predecessor: 0,
            }],
        }
    }

    fn within_budget(&self, step_budget: usize) -> bool {
        self.states.len() <= MAX_STATES_PER_POSITION
            && self.steps.len() <= step_budget
    }
}

impl CompletionBudget {
    /// Reserve the last independent check for the latest viable completion.
    /// A newly emitted byte wins a tie over padding at that phase.
    fn offer(
        &mut self,
        position: usize,
        steps: &[SearchStep],
        last_index: usize,
    ) -> Option<bool> {
        let output =
            steps.get(last_index)?.operation == LinearOpcode::OutputByte;
        if self.early_checks
            < MAX_COMPLETION_CHECKS_PER_GEOMETRY.saturating_sub(1)
        {
            self.early_checks = self.early_checks.checked_add(1)?;
            return Some(true);
        }
        if self.deferred.as_ref().is_none_or(|latest| {
            position > latest.position
                || (position == latest.position && output && !latest.output)
        }) {
            self.deferred = Some(DeferredCompletion {
                last_index,
                output,
                position,
            });
        }
        Some(false)
    }
}

impl<'geometry, 'memory> CompletionTracker<'geometry, 'memory> {
    // The independent check budget reserves its last slot for a later
    // viable completion, preferring a newly emitted byte at that position.
    fn check_position<T>(
        &mut self,
        position: usize,
        frontier: &SearchFrontier,
        admit: &mut impl FnMut(&[LinearOpcode]) -> Option<T>,
    ) -> Result<Option<T>, ()> {
        for (&(emitted, accumulator), &last_index) in &frontier.states {
            if emitted != self.target_emitted
                || (matches!(self.terminal, TerminalSuffix::Output)
                    && !matches_byte(accumulator, self.target))
            {
                continue;
            }
            if !self
                .budget
                .offer(position, &frontier.steps, last_index)
                .ok_or(())?
            {
                continue;
            }
            let operations = reconstruct_path(
                &frontier.steps,
                last_index,
                self.geometry,
                self.terminal,
            )
            .ok_or(())?;
            if let Some(verified) = admit(&operations) {
                return Ok(Some(verified));
            }
        }
        Ok(None)
    }

    fn finish<T>(
        &self,
        steps: &[SearchStep],
        admit: &mut impl FnMut(&[LinearOpcode]) -> Option<T>,
    ) -> Option<T> {
        let last_index = self.budget.deferred.as_ref()?.last_index;
        let operations =
            reconstruct_path(steps, last_index, self.geometry, self.terminal)?;
        admit(&operations)
    }

    fn new(
        geometry: &'geometry SearchGeometry<'memory>,
        terminal: TerminalSuffix,
        expected: &[u8],
    ) -> Option<Self> {
        let target_emitted = terminal.emitted_before_tail(expected.len());
        let prefix_outputs = geometry.prefix_outputs;
        if prefix_outputs > geometry.prefix
            || prefix_outputs > target_emitted
            || expected
                .get(..prefix_outputs)?
                .iter()
                .any(|&byte| byte != 0)
        {
            return None;
        }
        Some(Self {
            budget: CompletionBudget::default(),
            geometry,
            target: *expected.last()?,
            target_emitted,
            terminal,
        })
    }
}

impl RelocatedWriteGeometry<'_> {
    fn operand_words<const N: usize>(&self, splits: usize) -> Option<Vec<u32>> {
        let mut address = self
            .first_base
            .checked_add(1)?
            .checked_rem(self.memory_words)?;
        let mut written = BTreeSet::new();
        let mut words = Vec::with_capacity(N);
        for effect in 0..N {
            if relocation_before(splits, effect) {
                let relocated = self.virgin_word(address, &written)?;
                address = usize::try_from(relocated)
                    .ok()?
                    .checked_add(1)?
                    .checked_rem(self.memory_words)?;
            }
            words.push(self.virgin_word(address, &written)?);
            let _inserted = written.insert(address);
            // Arithmetic and output each advance D by one position.
            address = address.checked_add(2)?.checked_rem(self.memory_words)?;
        }
        Some(words)
    }

    // An untouched expanded operand is always derived from the final
    // two source cells. A previously written word cannot be treated as
    // virgin loader memory, even if its value happened not to change.
    fn virgin_word(
        &self,
        address: usize,
        written: &BTreeSet<usize>,
    ) -> Option<u32> {
        if written.contains(&address) {
            return None;
        }
        super::layout::unwritten_loader_word(self.source, address, self.profile)
            .ok()
    }
}

impl TerminalSearchRange {
    const fn new(
        terminal: TerminalSuffix,
        maximum_length: usize,
        maximum_prefix: usize,
    ) -> Self {
        Self {
            length_floor: 0,
            maximum_length,
            maximum_prefix,
            step_budget: MAX_STEPS_PER_GEOMETRY,
            terminal,
        }
    }
}

impl<const N: usize> TerminalSearch<'_, N> {
    fn leading_zeros(&self) -> usize {
        self.expected
            .iter()
            .take_while(|&&byte| byte == 0)
            .count()
            .min(self.range.terminal.emitted_before_tail(N))
    }

    fn lengths(&self) -> Vec<usize> {
        // Long zero-prefixed streams may fit in N+3 cells when the final
        // output is the terminal instruction. Preserve the shorter-stream
        // witness order while including that valid long-stream geometry.
        let minimum = N
            .saturating_add(required_writes(0, &self.expected))
            .saturating_add(2)
            .saturating_add(usize::from(!matches!(
                self.range.terminal,
                TerminalSuffix::Output
            )));
        let initial = if N >= 8 {
            minimum
        } else {
            N.saturating_add(4)
        };
        let maximum = self
            .range
            .maximum_length
            .min(MAX_SOURCE_LENGTH)
            .min(self.source_cells.len());
        let mut lengths = (initial.max(self.range.length_floor)..=maximum)
            .collect::<Vec<_>>();
        if self.range.length_floor > 0 {
            lengths.reverse();
        }
        lengths
    }

    fn prefixes(&self, length: usize) -> Option<Vec<usize>> {
        // Prefix zero outputs consume no arithmetic writes. Reserve at
        // least one body cell even when all remaining effects fit in tail.
        let prefixable_zeros = self.leading_zeros();
        let minimum_body = self
            .range
            .terminal
            .emitted_before_tail(N)
            .saturating_sub(prefixable_zeros)
            .saturating_add(required_writes(
                0,
                self.expected.get(prefixable_zeros..)?,
            ))
            .max(1);
        let maximum = length
            .saturating_sub(minimum_body.saturating_add(3))
            .min(self.range.maximum_prefix);
        let mut prefixes = (0..=maximum).collect::<Vec<_>>();
        if self.range.length_floor > 0 {
            prefixes.reverse();
        }
        Some(prefixes)
    }

    fn preview_cells(&self) -> Option<Vec<[u8; 6]>> {
        // Only the last two source cells seed expansion beyond source.
        // Substituted cells are proposal-only; independent admission
        // re-encodes and replays the complete positional source.
        let mut cells = self.source_cells.to_vec();
        let (_, slot) = self.range.terminal.before_halt();
        for cell in &mut cells {
            let encoded = *cell.get(slot)?;
            *cell.get_mut(4)? = encoded;
        }
        Some(cells)
    }

    fn verify_geometry(
        &self,
        geometry: &SearchGeometry<'_>,
    ) -> Option<LinearLayout> {
        let target = self.range.terminal.emitted_before_tail(N);
        let body_slots = geometry
            .source_length
            .checked_sub(geometry.prefix.checked_add(3)?)?;
        if !can_fit_effects(
            body_slots,
            0,
            self.expected.get(geometry.prefix_outputs..target)?,
        ) {
            return None;
        }
        proposed_geometry_with_budget_checked(
            self.source_cells,
            StraightSearchSpec {
                geometry,
                step_budget: self.range.step_budget,
                terminal: self.range.terminal,
            },
            self.expected,
            |operations| {
                verified_output_stream_layout(
                    self.profile,
                    operations,
                    self.expected,
                    self.source_cells,
                )
            },
        )
    }

    fn verify_prefix(
        &self,
        (length, prefix): (usize, usize),
        preview_cells: &[[u8; 6]],
        tails: &mut BTreeMap<usize, Vec<u32>>,
    ) -> Option<LinearLayout> {
        let maximum_outputs = self.leading_zeros().min(prefix);
        let target = self.range.terminal.emitted_before_tail(N);
        let body_slots = length.checked_sub(prefix.checked_add(3)?)?;
        if !can_fit_effects(
            body_slots,
            0,
            self.expected.get(maximum_outputs..target)?,
        ) {
            return None;
        }
        let relocation = usize::from(*self.source_cells.get(prefix)?.get(1)?);
        if !points_into_loader_expansion(relocation, length)
            || relocation.saturating_add(length) >= 4096
        {
            return None;
        }
        let memory = cached_output_tail(
            preview_cells,
            tails,
            length,
            relocation.saturating_add(length),
        )?;
        // Maximal useful zero prefix first, all-no-op prefix last.
        (0..=maximum_outputs).rev().find_map(|prefix_outputs| {
            self.verify_geometry(&SearchGeometry {
                memory,
                prefix,
                prefix_outputs,
                source_length: length,
            })
        })
    }
}

impl SplitSearchSpec<'_, '_> {
    fn loader_seed(&self, source_cells: &[[u8; 6]]) -> Option<Vec<u8>> {
        let length = self.geometry.source_length;
        let (_, tail_slot) = self.terminal.before_halt();
        let mut source = vec![0u8; length];
        let [.., tail, halt] = source.as_mut_slice() else {
            return None;
        };
        *tail = *source_cells.get(length.checked_sub(2)?)?.get(tail_slot)?;
        *halt = *source_cells.get(length.checked_sub(1)?)?.get(5)?;
        Some(source)
    }

    fn search_word<const N: usize>(
        &self,
        map: &SplitAddressMap,
        profile: &ProfileDescriptor,
        position: usize,
    ) -> Option<SearchWord> {
        let (addresses, source) = map;
        let address = (*addresses.get(position)?)?;
        let remaining = self
            .geometry
            .source_length
            .saturating_sub(position.saturating_add(3))
            .saturating_sub(
                self.additional_relocations
                    .iter()
                    .filter(|&&future| future > position)
                    .count(),
            );
        let value =
            super::layout::unwritten_loader_word(source, address, profile)
                .ok()?;
        Some(SearchWord {
            future: future_split_words(addresses, source, profile, position),
            remaining,
            target_emitted: self.terminal.emitted_before_tail(N),
            value,
        })
    }

    fn valid_extent(&self, decoder_cells: usize, expected: &[u8]) -> bool {
        let prefix_outputs = self.geometry.prefix_outputs;
        self.geometry.valid_source_extent(decoder_cells)
            && prefix_outputs
                <= self.terminal.emitted_before_tail(expected.len())
            && expected
                .get(..prefix_outputs)
                .is_some_and(|prefix| prefix.iter().all(|&byte| byte == 0))
            && self.valid_relocations()
    }

    fn valid_relocations(&self) -> bool {
        let relocations = self.additional_relocations;
        (1..=3).contains(&relocations.len())
            && relocations.first().is_some_and(|&position| {
                position > self.geometry.prefix.saturating_add(1)
            })
            && relocations.last().is_some_and(|&position| {
                position < self.geometry.source_length.saturating_sub(3)
            })
            && relocations.windows(2).all(|pair| {
                matches!(
                    pair,
                    [first, second] if first.saturating_add(1) < *second
                )
            })
    }
}

impl<const N: usize> SplitScan<'_, N> {
    fn minimum_length(&self, regions: usize) -> usize {
        N.saturating_add(required_writes(0, &self.expected))
            .saturating_add(regions)
            .saturating_add(2)
    }

    fn prefix_outputs(&self, candidate: &SplitCandidate<'_>) -> usize {
        // Before the first data relocation, initial A is zero.
        self.expected
            .iter()
            .take_while(|&&byte| byte == 0)
            .count()
            .min(candidate.prefix)
            .min(candidate.terminal.emitted_before_tail(N))
    }

    fn verify(
        &self,
        candidate: &SplitCandidate<'_>,
        prefix_outputs: usize,
    ) -> Option<LinearLayout> {
        let geometry = SearchGeometry {
            memory: &[],
            prefix: candidate.prefix,
            prefix_outputs,
            source_length: candidate.source_length,
        };
        proposed_split_geometry_with_budget_checked(
            (self.profile, self.source_cells),
            SplitSearchSpec {
                additional_relocations: candidate.additional_relocations,
                geometry: &geometry,
                step_budget: candidate.step_budget,
                terminal: candidate.terminal,
            },
            self.expected,
            |operations| {
                verified_output_stream_layout(
                    self.profile,
                    operations,
                    self.expected,
                    self.source_cells,
                )
            },
        )
    }

    fn verify_budgeted_prefixes(
        &self,
        candidate: &SplitCandidate<'_>,
        attempts_left: &mut usize,
    ) -> Result<Option<LinearLayout>, ()> {
        for outputs in (0..=self.prefix_outputs(candidate)).rev() {
            *attempts_left = attempts_left.checked_sub(1).ok_or(())?;
            if let Some(layout) = self.verify(candidate, outputs) {
                return Ok(Some(layout));
            }
        }
        Ok(None)
    }

    fn verify_prefixes(
        &self,
        candidate: &SplitCandidate<'_>,
    ) -> Option<LinearLayout> {
        (0..=self.prefix_outputs(candidate))
            .rev()
            .find_map(|outputs| self.verify(candidate, outputs))
    }

    fn verify_two_region_length(
        &self,
        length: usize,
        terminal: TerminalSuffix,
        attempts_left: &mut usize,
    ) -> Result<Option<LinearLayout>, ()> {
        let candidates = [8usize, 0, 4, 12, 16, 24]
            .into_iter()
            .filter(|prefix| prefix.saturating_add(6) < length)
            .flat_map(|prefix| {
                (prefix.saturating_add(2)..length.saturating_sub(3))
                    .map(move |second| (prefix, second))
            });
        for (prefix, second) in candidates {
            let candidate = SplitCandidate {
                additional_relocations: &[second],
                prefix,
                source_length: length,
                step_budget: 16_384,
                terminal,
            };
            if let Some(layout) =
                self.verify_budgeted_prefixes(&candidate, attempts_left)?
            {
                return Ok(Some(layout));
            }
        }
        Ok(None)
    }
}

/// The only instructions that distinguish full accumulator words are p and
/// no-op: * replaces the accumulator with a value independent of its past.
/// Look ahead through real future loader words, bounded to four cells and
/// leaving one cell for the pending output instruction. These are beam hints,
/// not a claim that words with the same low byte are equivalent.
fn reconstruct_scratch_history(
    links: &[ScratchLink],
    mut cursor: usize,
    limit: usize,
) -> Option<ScratchPath> {
    let mut path = Vec::with_capacity(limit.min(links.len()));
    while cursor != 0 {
        let link = links.get(cursor)?;
        if link.predecessor >= cursor || path.len() >= limit {
            return None;
        }
        path.push((link.operation, link.operand));
        cursor = link.predecessor;
    }
    path.reverse();
    Some(path)
}

fn reachable_next_byte(
    accumulator: u32,
    future: &[u32],
    remaining: usize,
    target: u8,
) -> Option<usize> {
    let mut words = [accumulator; 16];
    let mut count = 1usize;
    for (offset, &data) in future
        .iter()
        .take(remaining.saturating_sub(1).min(4))
        .enumerate()
    {
        for index in 0..count {
            let previous = *words.get(index)?;
            let changed = malbolge::profile_crazy(data, previous, 15);
            if matches_byte(changed, target) {
                return Some(offset.saturating_add(1));
            }
            *words.get_mut(count.saturating_add(index))? = changed;
        }
        count = count.saturating_mul(2);
    }
    None
}

fn matches_byte(accumulator: u32, expected: u8) -> bool {
    u8::try_from(accumulator & 255).ok() == Some(expected)
}

// A data-pointer relocation reads the current word and then increments D.
// The operand may be the final graphical source word: the first subsequent
// arithmetic operation will read the first loader-expanded word instead.
fn points_into_loader_expansion(operand: usize, source_length: usize) -> bool {
    operand
        .checked_add(1)
        .is_some_and(|next_data| next_data >= source_length)
}

/// A change of output byte needs at least one genuine guest arithmetic write.
/// Repeated outputs may reuse the accumulator, including its initial zero.
fn required_writes(mut previous: u8, outputs: &[u8]) -> usize {
    let mut writes = 0usize;
    for &byte in outputs {
        if byte != previous {
            writes = writes.saturating_add(1);
            previous = byte;
        }
    }
    writes
}

fn can_fit_effects(available: usize, accumulator: u8, outputs: &[u8]) -> bool {
    outputs
        .len()
        .saturating_add(required_writes(accumulator, outputs))
        <= available
}

fn successor_proposals(
    states: &SearchStates,
    word: SearchWord,
    expected: &[u8],
) -> SuccessorProposals {
    let mut proposals = BTreeMap::new();
    let rotated = word.value.div_euclid(3).saturating_add(
        word.value.rem_euclid(3).saturating_mul(HIGH_TRIT_WEIGHT),
    );
    for (&(emitted, accumulator), &predecessor) in states {
        let crazy = malbolge::profile_crazy(word.value, accumulator, 15);
        for (operation, count, candidate_accumulator) in [
            (LinearOpcode::CrazyData, emitted, crazy),
            (LinearOpcode::RotateData, emitted, rotated),
            (LinearOpcode::NoOperation, emitted, accumulator),
            (
                LinearOpcode::OutputByte,
                emitted.saturating_add(1),
                accumulator,
            ),
        ] {
            if operation == LinearOpcode::OutputByte
                && (emitted >= word.target_emitted
                    || !expected
                        .get(emitted)
                        .is_some_and(|&byte| matches_byte(accumulator, byte)))
            {
                continue;
            }
            // Every remaining output costs one instruction;
            // each byte transition costs an additional p/* write.
            // Invalid progress intervals cannot become proposals.
            let Some(pending) = expected.get(count..word.target_emitted) else {
                continue;
            };
            if !can_fit_effects(
                word.remaining,
                malbolge::profile_low_byte(candidate_accumulator),
                pending,
            ) {
                continue;
            }
            // The first exact-state history wins, including when a later
            // no-op would reach the same state with different data effects.
            let _step = proposals
                .entry((count, candidate_accumulator))
                .or_insert(SearchStep { operation, predecessor });
        }
    }
    proposals
}

fn prune_successor_proposals(
    mut proposals: SuccessorProposals,
    word: SearchWord,
    expected: &[u8],
) -> SuccessorProposals {
    let mut representatives =
        BTreeMap::<(usize, u8), BeamRepresentatives>::new();
    let future = word.future;
    // Missing operands are not zero-valued loader words. Stop at the
    // first unproven address rather than inventing a path.
    let proven_future: Vec<_> =
        future.into_iter().map_while(|value| value).collect();
    for &(emitted, accumulator) in proposals.keys() {
        let byte = malbolge::profile_low_byte(accumulator);
        let group = representatives.entry((emitted, byte)).or_insert(
            BeamRepresentatives {
                largest: accumulator,
                reachable: [None; 4],
                smallest: accumulator,
            },
        );
        group.largest = accumulator;
        // Equal pending outputs do not change the accumulator. Preserve
        // hints for reaching the next different byte, not reachability proofs.
        let Some(target) =
            expected
                .get(emitted..word.target_emitted)
                .and_then(|pending| {
                    pending.iter().copied().find(|&target| target != byte)
                })
        else {
            continue;
        };
        if let Some(distance) = reachable_next_byte(
            accumulator,
            &proven_future,
            word.remaining,
            target,
        ) {
            group.record_reachable(distance, accumulator);
        }
    }
    proposals.retain(|&(emitted, accumulator), _| {
        representatives
            .get(&(emitted, malbolge::profile_low_byte(accumulator)))
            .is_some_and(|group| group.retains(accumulator))
    });
    // The combined progress/byte classes may exceed the global cap.
    // Preserve a bounded, progress-balanced subset rather than aborting.
    if proposals.len() > MAX_STATES_PER_POSITION {
        return bounded_revisit_states(
            &proposals,
            0,
            word.target_emitted,
            MAX_STATES_PER_POSITION,
        );
    }
    proposals
}

#[cfg(test)]
fn append_successors<const N: usize>(
    states: &SearchStates,
    steps: &mut Vec<SearchStep>,
    word: SearchWord,
    expected: [u8; N],
) -> SearchStates {
    append_bounded_successors((states, steps), word, expected, usize::MAX)
        .unwrap_or_default()
}

fn append_bounded_successors<const N: usize>(
    (states, steps): (&SearchStates, &mut Vec<SearchStep>),
    word: SearchWord,
    expected: [u8; N],
    step_budget: usize,
) -> Option<SearchStates> {
    if word.target_emitted > N {
        return Some(SearchStates::new());
    }
    if !history_predecessors_exist(states, steps.len()) {
        return None;
    }
    let mut proposals = successor_proposals(states, word, &expected);
    // Exact frontiers below the cap need no heuristic pruning. The
    // lookahead cannot prove that a byte is unreachable beyond four words.
    if proposals.len() > MAX_STATES_PER_POSITION {
        proposals = prune_successor_proposals(proposals, word, &expected);
    }
    // A complete frontier must fit before recording any retained path.
    // Partial history on a rejected frontier cannot support a completion.
    if proposals.len() > step_budget.checked_sub(steps.len())? {
        return None;
    }
    let mut successors = BTreeMap::new();
    for (key, step) in proposals {
        let index = steps.len();
        steps.push(step);
        let _previous = successors.insert(key, index);
    }
    Some(successors)
}

/// Search histories are append-only. Reject invalid links instead of
/// interpreting a future step (or cycling indefinitely) as a valid path.
fn reconstruct_history(
    steps: &[SearchStep],
    mut cursor: usize,
    body_limit: usize,
) -> Option<Vec<LinearOpcode>> {
    let mut body = Vec::with_capacity(body_limit.min(steps.len()));
    while cursor != 0 {
        let step = steps.get(cursor)?;
        if step.predecessor >= cursor || body.len() >= body_limit {
            return None;
        }
        body.push(step.operation);
        cursor = step.predecessor;
    }
    body.reverse();
    Some(body)
}

fn reconstruct_path(
    steps: &[SearchStep],
    last_index: usize,
    geometry: &SearchGeometry<'_>,
    terminal: TerminalSuffix,
) -> Option<Vec<LinearOpcode>> {
    let body_limit = geometry
        .source_length
        .checked_sub(geometry.prefix.checked_add(3)?)?;
    let suffix = reconstruct_history(steps, last_index, body_limit)?;
    let mut operations =
        vec![LinearOpcode::OutputByte; geometry.prefix_outputs];
    operations.extend(repeat_n(
        LinearOpcode::NoOperation,
        geometry.prefix.checked_sub(geometry.prefix_outputs)?,
    ));
    operations.push(LinearOpcode::RelocateDataPointer);
    operations.extend(suffix);
    // Once every byte is emitted, remaining body cells may be no-ops.
    // The final source cells still fix the loader-expanded memory tail.
    while operations.len() < geometry.source_length.saturating_sub(2) {
        operations.push(LinearOpcode::NoOperation);
    }
    operations.extend([terminal.before_halt().0, LinearOpcode::Halt]);
    (operations.len() == geometry.source_length).then_some(operations)
}

fn proposed_geometry_with_budget_checked<const N: usize, T>(
    source_cells: &[[u8; 6]],
    spec: StraightSearchSpec<'_, '_>,
    expected: [u8; N],
    mut admit: impl FnMut(&[LinearOpcode]) -> Option<T>,
) -> Option<T> {
    let StraightSearchSpec {
        geometry,
        terminal,
        step_budget,
    } = spec;
    if !geometry.valid_source_extent(source_cells.len()) {
        return None;
    }
    let mut completion = CompletionTracker::new(geometry, terminal, &expected)?;
    let SearchGeometry {
        memory,
        prefix,
        prefix_outputs,
        source_length,
    } = *geometry;
    let relocation = usize::from(*source_cells.get(prefix)?.get(1)?);
    if !points_into_loader_expansion(relocation, source_length)
        || relocation.saturating_add(source_length) >= 4096
    {
        return None;
    }
    let mut frontier = SearchFrontier::new(prefix_outputs);
    for position in prefix.saturating_add(1)..source_length.saturating_sub(2) {
        let address =
            relocation.saturating_add(position).saturating_sub(prefix);
        let remaining =
            source_length.saturating_sub(position).saturating_sub(3);
        frontier.states = append_bounded_successors(
            (&frontier.states, &mut frontier.steps),
            SearchWord {
                future: [
                    memory.get(address.checked_add(1)?).copied(),
                    memory.get(address.checked_add(2)?).copied(),
                    memory.get(address.checked_add(3)?).copied(),
                    memory.get(address.checked_add(4)?).copied(),
                ],
                remaining,
                target_emitted: completion.target_emitted,
                value: *memory.get(address)?,
            },
            expected,
            step_budget,
        )?;
        // An admission callback cannot run for a frontier that exceeded
        // its history cap, even if the frontier already matches the bytes.
        if !frontier.within_budget(step_budget) {
            return None;
        }
        if let Some(verified) = completion
            .check_position(position, &frontier, &mut admit)
            .ok()?
        {
            return Some(verified);
        }
        if frontier.states.is_empty() {
            break;
        }
    }
    completion.finish(&frontier.steps, &mut admit)
}

#[cfg(test)]
fn proposed_geometry_with_budget<const N: usize>(
    source_cells: &[[u8; 6]],
    spec: StraightSearchSpec<'_, '_>,
    expected: [u8; N],
) -> Option<Vec<LinearOpcode>> {
    proposed_geometry_with_budget_checked(
        source_cells,
        spec,
        expected,
        |operations| Some(operations.to_vec()),
    )
}

#[cfg(test)]
fn proposed_geometry<const N: usize>(
    source_cells: &[[u8; 6]],
    geometry: &SearchGeometry<'_>,
    expected: [u8; N],
    terminal: TerminalSuffix,
) -> Option<Vec<LinearOpcode>> {
    proposed_geometry_with_budget(
        source_cells,
        StraightSearchSpec {
            geometry,
            step_budget: MAX_STEPS_PER_GEOMETRY,
            terminal,
        },
        expected,
    )
}

fn split_unwritten_addresses<const N: usize>(
    profile: &'static ProfileDescriptor,
    source_cells: &[[u8; 6]],
    spec: &SplitSearchSpec<'_, '_>,
    expected: [u8; N],
) -> Option<SplitAddressMap> {
    if !spec.valid_extent(source_cells.len(), &expected) {
        return None;
    }
    let geometry = spec.geometry;
    let memory_words = usize::try_from(profile.memory_words()).ok()?;
    let first_body = geometry.prefix.checked_add(1)?;
    let mut pointer = usize::from(*source_cells.get(geometry.prefix)?.get(1)?)
        .checked_add(1)?;
    let source = spec.loader_seed(source_cells)?;
    // Track every visited data address to keep future j operands untouched.
    // A no-op/output may revisit an earlier operand after relocation: it
    // does not write memory, and the independent verifier rechecks the
    // complete candidate's write footprint and actual VM trace.
    let mut reserved = BTreeSet::new();
    let mut addresses = vec![None; geometry.source_length];
    for position in first_body..geometry.source_length.saturating_sub(2) {
        if pointer < geometry.source_length || pointer >= memory_words {
            return None;
        }
        let untouched = reserved.insert(pointer);
        if spec.additional_relocations.binary_search(&position).is_ok() {
            if !untouched {
                // This j may read a prior arithmetic write. Without a
                // path-specific memory version its operand is unknowable.
                return None;
            }
            let operand =
                super::layout::unwritten_loader_word(&source, pointer, profile)
                    .ok()?;
            pointer = usize::try_from(operand)
                .ok()?
                .checked_add(1)?
                .rem_euclid(memory_words);
        } else {
            *addresses.get_mut(position)? = Some(pointer);
            pointer = pointer.checked_add(1)?.rem_euclid(memory_words);
        }
    }
    Some((addresses, source))
}

// A later j changes D without changing A. Future crazy writes after that
// instruction consume the *relocated* loader words, not successive words
// from the preceding region. Skip j-only positions when forming beam hints.
// This is proposal guidance: the verifier still checks the complete guest.
fn future_split_words(
    addresses: &[Option<usize>],
    source: &[u8],
    profile: &ProfileDescriptor,
    position: usize,
) -> [Option<u32>; 4] {
    let mut future_addresses =
        addresses.iter().skip(position.saturating_add(1)).flatten();
    from_fn(|_| {
        let address = *future_addresses.next()?;
        super::layout::unwritten_loader_word(source, address, profile).ok()
    })
}

// Validate against the pre-append history, never a growing pending layer.
// Otherwise an invalid predecessor can become an apparently earlier sibling.
fn history_predecessors_exist(states: &SearchStates, history: usize) -> bool {
    states.values().all(|&predecessor| predecessor < history)
}

fn append_relocation_states(
    states: &SearchStates,
    steps: &mut Vec<SearchStep>,
    step_budget: usize,
) -> Option<SearchStates> {
    if !history_predecessors_exist(states, steps.len())
        || states.len() > step_budget.checked_sub(steps.len())?
    {
        return None;
    }
    let mut successors = BTreeMap::new();
    for (&key, &predecessor) in states {
        let index = steps.len();
        steps.push(SearchStep {
            operation: LinearOpcode::RelocateDataPointer,
            predecessor,
        });
        let _previous = successors.insert(key, index);
    }
    Some(successors)
}

// Each extra live relocation re-seeds the next data region from an untouched
// loader word. Regions may contain no-ops, arithmetic and repeated outputs;
// the synthesis grammar does not assume one arithmetic write per byte effect.
fn proposed_split_geometry_with_budget_checked<const N: usize, T>(
    (profile, source_cells): SplitSearchInput<'_>,
    spec: SplitSearchSpec<'_, '_>,
    expected: [u8; N],
    mut admit: impl FnMut(&[LinearOpcode]) -> Option<T>,
) -> Option<T> {
    let SplitSearchSpec {
        geometry,
        additional_relocations,
        terminal,
        step_budget,
    } = spec;
    let map =
        split_unwritten_addresses(profile, source_cells, &spec, expected)?;
    let mut completion = CompletionTracker::new(geometry, terminal, &expected)?;
    let mut frontier = SearchFrontier::new(geometry.prefix_outputs);
    let last_relocation = *additional_relocations.last()?;
    for position in geometry.prefix.checked_add(1)?
        ..geometry.source_length.saturating_sub(2)
    {
        frontier.states =
            if additional_relocations.binary_search(&position).is_ok() {
                append_relocation_states(
                    &frontier.states,
                    &mut frontier.steps,
                    step_budget,
                )?
            } else {
                append_bounded_successors(
                    (&frontier.states, &mut frontier.steps),
                    spec.search_word::<N>(&map, profile, position)?,
                    expected,
                    step_budget,
                )?
            };
        if !frontier.within_budget(step_budget) {
            return None;
        }
        // No padded completion can omit the final required relocation.
        if position > last_relocation
            && let Some(verified) = completion
                .check_position(position, &frontier, &mut admit)
                .ok()?
        {
            return Some(verified);
        }
        if frontier.states.is_empty() {
            break;
        }
    }
    completion.finish(&frontier.steps, &mut admit)
}

#[cfg(test)]
fn proposed_split_geometry_with_budget<const N: usize>(
    profile: &'static ProfileDescriptor,
    source_cells: &[[u8; 6]],
    spec: SplitSearchSpec<'_, '_>,
    expected: [u8; N],
) -> Option<Vec<LinearOpcode>> {
    proposed_split_geometry_with_budget_checked(
        (profile, source_cells),
        spec,
        expected,
        |operations| Some(operations.to_vec()),
    )
}

fn verified_terminal_layout_range<const N: usize>(
    profile: &'static ProfileDescriptor,
    expected: [u8; N],
    source_cells: &[[u8; 6]],
    range: TerminalSearchRange,
) -> Option<LinearLayout> {
    let search = TerminalSearch {
        expected,
        profile,
        range,
        source_cells,
    };
    let mut tails = BTreeMap::new();
    let preview = search.preview_cells()?;
    search.lengths().into_iter().find_map(|length| {
        search.prefixes(length)?.into_iter().find_map(|prefix| {
            search.verify_prefix((length, prefix), &preview, &mut tails)
        })
    })
}

fn straight_write_words<const N: usize>(
    memory: &[u32],
    relocation: usize,
) -> Option<Vec<u32>> {
    (0..N)
        .map(|index| {
            let offset = index.checked_mul(2)?.checked_add(1)?;
            memory.get(relocation.checked_add(offset)?).copied()
        })
        .collect()
}

/// Search a bounded straight-through arithmetic grammar for proven bytes.
///
/// Unlike the state-space search, this finite preview explores at most twelve
/// distinct guest writes with one output immediately after each write. Only
/// the source tail is cached; every successful proposal still goes through
/// independent positional admission and two normative VM executions.
pub(super) fn verified_straight_write_output_layout<const N: usize>(
    profile: &'static ProfileDescriptor,
    expected: [u8; N],
    source_cells: &[[u8; 6]],
) -> Option<LinearLayout> {
    if N == 0 || N > 12 || profile.id() != malbolge::current_profile().id() {
        return None;
    }
    let mut tails = BTreeMap::new();
    let width = N.checked_mul(2)?.checked_add(2)?;
    for prefix in 0usize..94 {
        let length = prefix.checked_add(width)?;
        if length > source_cells.len() {
            break;
        }
        let relocation = usize::from(*source_cells.get(prefix)?.get(1)?);
        if !points_into_loader_expansion(relocation, length)
            || relocation.checked_add(width)? >= 4096
        {
            continue;
        }
        let memory = cached_output_tail(
            source_cells,
            &mut tails,
            length,
            relocation.checked_add(width)?,
        )?;
        let writes = straight_write_words::<N>(memory, relocation)?;
        // Preserve crazy-before-rotate candidate order, exploring all
        // matching prefixes in the established at-most-twelve-write scan.
        if let Some(layout) = write_paths(&writes, &expected, profile, 4096)?
            .into_iter()
            .find_map(|(_, mask)| {
                let operations = paired_write_operations::<N>(prefix, 0, mask)?;
                verified_output_stream_layout(
                    profile,
                    &operations,
                    expected,
                    source_cells,
                )
            })
        {
            return Some(layout);
        }
    }
    None
}

/// Try the existing short terminal-output geometry before wider search.
/// The compact range preserves the earlier candidate order for short guests.
pub(super) fn verified_compact_quad_output_layout(
    profile: &'static ProfileDescriptor,
    expected: [u8; 4],
    source_cells: &[[u8; 6]],
) -> Option<LinearLayout> {
    verified_terminal_layout_range(
        profile,
        expected,
        source_cells,
        TerminalSearchRange::new(TerminalSuffix::Output, 36, 30),
    )
}

/// Try a complete output stream with no count-specific hard-coded bytes.
///
/// This is only a proposal grammar: all accepted code is independently
/// decoded, checked for disjoint writes and replayed in the normative VM.
/// Search exhaustion is not a proof of guest-language impossibility.
pub(super) fn verified_state_space_output_layout<const N: usize>(
    profile: &'static ProfileDescriptor,
    expected: [u8; N],
    source_cells: &[[u8; 6]],
) -> Option<LinearLayout> {
    if N == 0 {
        return None;
    }
    for terminal in [
        TerminalSuffix::Output,
        TerminalSuffix::Noop,
        TerminalSuffix::Crazy,
        TerminalSuffix::Rotate,
        TerminalSuffix::Relocate,
    ] {
        if let Some(layout) = verified_terminal_layout_range(
            profile,
            expected,
            source_cells,
            TerminalSearchRange::new(terminal, MAX_SOURCE_LENGTH, 30),
        ) {
            return Some(layout);
        }
    }
    verified_two_relocation_write_layout(profile, expected, source_cells)
        .or_else(|| {
            verified_three_relocation_write_layout(
                profile,
                expected,
                source_cells,
            )
        })
        .or_else(|| {
            verified_four_relocation_write_layout(
                profile,
                expected,
                source_cells,
            )
        })
}

fn split_positions<const M: usize>(
    length: usize,
    prefix: usize,
    offsets: [usize; M],
) -> Option<[usize; M]> {
    let body = length.checked_sub(prefix)?.checked_sub(3)?;
    let start = prefix.checked_add(1)?;
    let regions = M.checked_add(1)?;
    let mut positions = [0usize; M];
    for (index, (position, offset)) in
        positions.iter_mut().zip(offsets).enumerate()
    {
        let region = index.checked_add(1)?;
        *position = start
            .checked_add(body.checked_mul(region)?.div_euclid(regions))?
            .checked_add(offset)?;
    }
    Some(positions)
}

/// Search two live data regions without assuming one write per output.
/// This finite proposal search never authorizes publication: only independent
/// positional admission and normative VM replay may accept an artifact.
fn verified_split_relocation_output_layout<const N: usize>(
    profile: &'static ProfileDescriptor,
    expected: [u8; N],
    source_cells: &[[u8; 6]],
) -> Option<LinearLayout> {
    if !(2..=12).contains(&N)
        || profile.id() != malbolge::current_profile().id()
    {
        return None;
    }
    let scan = SplitScan {
        expected,
        profile,
        source_cells,
    };
    let minimum = scan.minimum_length(2);
    let maximum = 52.min(source_cells.len());
    let mut established_left = 1_500usize;
    let mut compact_left = 600usize;
    for terminal in [
        TerminalSuffix::Noop,
        TerminalSuffix::Output,
        TerminalSuffix::Crazy,
        TerminalSuffix::Rotate,
    ] {
        // The compact scan has an independent budget. Exhausting it cannot
        // spend the established descending scan's candidate allowance.
        let compact = (minimum..=28.min(maximum)).map(|length| (length, true));
        let established =
            (minimum..=maximum).rev().map(|length| (length, false));
        for (length, compact_pass) in compact.chain(established) {
            let remaining = if compact_pass {
                &mut compact_left
            } else {
                &mut established_left
            };
            match scan.verify_two_region_length(length, terminal, remaining) {
                Ok(Some(layout)) => return Some(layout),
                Err(()) if !compact_pass => return None,
                Ok(None) | Err(()) => {},
            }
        }
    }
    None
}

/// Bounded three-region beam fallback for guest streams with intervening
/// no-ops and repeated outputs. Its fixed geometry budget is a proposal
/// limit, never an assertion that unmatched streams cannot be implemented.
fn verified_three_split_relocation_output_layout<const N: usize>(
    profile: &'static ProfileDescriptor,
    expected: [u8; N],
    source_cells: &[[u8; 6]],
) -> Option<LinearLayout> {
    if !(8..=12).contains(&N)
        || profile.id() != malbolge::current_profile().id()
    {
        return None;
    }
    let scan = SplitScan {
        expected,
        profile,
        source_cells,
    };
    let minimum = scan.minimum_length(3);
    let base = N.checked_mul(3)?;
    let shapes = [
        (base.checked_add(4)?, [0, 0]),
        (base.checked_add(2)?, [0, 0]),
        (base.checked_add(6)?, [1, 1]),
        // Compact unequal splits retain the established shape priority.
        (base, [0, 1]),
        (base.checked_add(1)?, [0, 1]),
    ];
    [TerminalSuffix::Noop, TerminalSuffix::Output]
        .into_iter()
        .find_map(|terminal| {
            shapes.into_iter().find_map(|(length, offsets)| {
                if length < minimum || length > source_cells.len() {
                    return None;
                }
                [8usize, 0, 4]
                    .into_iter()
                    .filter(|prefix| prefix.saturating_add(9) < length)
                    .find_map(|prefix| {
                        let positions =
                            split_positions(length, prefix, offsets)?;
                        scan.verify_prefixes(&SplitCandidate {
                            additional_relocations: &positions,
                            prefix,
                            source_length: length,
                            step_budget: 32_768,
                            terminal,
                        })
                    })
            })
        })
}

/// Explore four live data-pointer regions with outputs that may reuse A.
/// The extra source relocation can revisit an already read data cell as a
/// no-op/output, whereas each later j operand still must be untouched.
/// The prefix may output initial zero bytes or contain only no-ops; nonzero
/// first effects must follow an actual relocated arithmetic write.
/// This is a bounded proposal, never independent admission.
fn verified_four_split_relocation_output_layout<const N: usize>(
    profile: &'static ProfileDescriptor,
    expected: [u8; N],
    source_cells: &[[u8; 6]],
) -> Option<LinearLayout> {
    if !(8..=12).contains(&N)
        || profile.id() != malbolge::current_profile().id()
    {
        return None;
    }
    let scan = SplitScan {
        expected,
        profile,
        source_cells,
    };
    let minimum = scan.minimum_length(4);
    let prefix = 8usize;
    let base = N.checked_mul(3)?;
    let shapes = [
        // Try cheap terminal arithmetic seeds before expensive fallbacks.
        (base.checked_add(2)?, [1, 1, 0], true),
        (base.checked_add(3)?, [2, 2, 0], true),
        (base.checked_add(2)?, [1, 1, 0], false),
        (base.checked_add(3)?, [2, 2, 0], false),
    ];
    shapes
        .into_iter()
        .find_map(|(length, offsets, quick_seed)| {
            if length < minimum || length > source_cells.len() {
                return None;
            }
            let positions = split_positions(length, prefix, offsets)?;
            let terminals = if quick_seed {
                [(TerminalSuffix::Crazy, 64), (TerminalSuffix::Rotate, 64)]
            } else {
                [
                    (TerminalSuffix::Noop, 32_768),
                    (TerminalSuffix::Output, 32_768),
                ]
            };
            terminals.into_iter().find_map(|(terminal, step_budget)| {
                scan.verify_prefixes(&SplitCandidate {
                    additional_relocations: &positions,
                    prefix,
                    source_length: length,
                    step_budget,
                    terminal,
                })
            })
        })
}

fn reconstruct_source_scratch_path(
    steps: &[SearchStep],
    target: usize,
    last: usize,
    length: usize,
) -> Option<Vec<LinearOpcode>> {
    let body = reconstruct_history(steps, last, target.checked_sub(1)?)?;
    if body.len() != length {
        return None;
    }
    let mut operations = vec![LinearOpcode::NoOperation; target];
    *operations.first_mut()? = LinearOpcode::JumpForward {
        target: u32::try_from(target).ok()?,
    };
    operations.extend(body);
    operations.push(LinearOpcode::Halt);
    Some(operations)
}

fn fixed_scratch_search_word(
    source_cells: &[[u8; 6]],
    body_limit: usize,
    address: usize,
    target_emitted: usize,
) -> Option<SearchWord> {
    let word = |offset: usize| {
        let at = address.checked_add(offset)?;
        let value = u32::from(*source_cells.get(at)?.first()?);
        if at == body_limit {
            malbolge::encrypt_profile_cell(value)
        } else {
            Some(value)
        }
    };
    Some(SearchWord {
        future: [word(1), word(2), word(3), word(4)],
        remaining: body_limit.checked_sub(address)?,
        target_emitted,
        value: word(0)?,
    })
}

fn offer_fixed_scratch_completion<T>(
    frontier: &SearchFrontier,
    budget: &mut CompletionBudget,
    (expected, target, address): (usize, usize, usize),
    admit: &mut impl FnMut(&[LinearOpcode]) -> Option<T>,
) -> Result<Option<T>, ()> {
    for (&(emitted, _), &last) in &frontier.states {
        if emitted != expected
            || !budget.offer(address, &frontier.steps, last).ok_or(())?
        {
            continue;
        }
        let operations = reconstruct_source_scratch_path(
            &frontier.steps,
            target,
            last,
            address,
        )
        .ok_or(())?;
        if let Some(verified) = admit(&operations) {
            return Ok(Some(verified));
        }
    }
    Ok(None)
}

/// Search an acyclic source-scratch geometry after one forward code jump.
///
/// The initial `i` jumps over graphical no-op source cells. Before D reaches
/// the final skipped cell, every arithmetic instruction reads one untouched
/// padding word strictly behind C. The positional inverse decoder fixes each
/// operand, but the guest performs all crazy/rotate arithmetic itself. This
/// remains a bounded proposal; independent layout and VM checks decide.
fn proposed_source_scratch_with_checker<const N: usize, T>(
    source_cells: &[[u8; 6]],
    expected: [u8; N],
    mut admit: impl FnMut(&[LinearOpcode]) -> Option<T>,
) -> Option<T> {
    let jump_cell = (33u8..=126).find(|&byte| {
        malbolge::decode_profile_instruction(u32::from(byte), 0) == Some(b'i')
    })?;
    let target = usize::from(jump_cell).checked_add(1)?;
    // The initial jump encrypts cell `target - 1` once. The guest may read
    // that already-encrypted scratch value; it never executes that cell.
    let body_limit = target.checked_sub(1)?;
    if body_limit < N || target > source_cells.len() {
        return None;
    }
    let mut frontier = SearchFrontier::new(0);
    let mut budget = CompletionBudget::default();
    for index in 0..body_limit {
        let address = index.checked_add(1)?;
        frontier.states = append_bounded_successors(
            (&frontier.states, &mut frontier.steps),
            fixed_scratch_search_word(source_cells, body_limit, address, N)?,
            expected,
            MAX_STEPS_PER_GEOMETRY,
        )?;
        if !frontier.within_budget(MAX_STEPS_PER_GEOMETRY) {
            return None;
        }
        // Full output progress alone does not prove a positional guest.
        // Try other complete full-word paths or later source lengths after
        // the checker refuses one, without unbounded verifier work.
        if let Some(verified) = offer_fixed_scratch_completion(
            &frontier,
            &mut budget,
            (N, target, address),
            &mut admit,
        )
        .ok()?
        {
            return Some(verified);
        }
        if frontier.states.is_empty() {
            return None;
        }
    }
    let deferred = budget.deferred?;
    let operations = reconstruct_source_scratch_path(
        &frontier.steps,
        target,
        deferred.last_index,
        deferred.position,
    )?;
    admit(&operations)
}

pub(super) fn verified_source_scratch_output_layout<const N: usize>(
    profile: &'static ProfileDescriptor,
    expected: [u8; N],
    source_cells: &[[u8; 6]],
) -> Option<LinearLayout> {
    if profile.id() != malbolge::current_profile().id() {
        return None;
    }
    proposed_source_scratch_with_checker(source_cells, expected, |operations| {
        let layout =
            verify_scratch_continuation(profile, &expected, operations)?;
        let source_length = u32::try_from(layout.source().len()).ok()?;
        // Scratch writes must be strictly behind the active code cell.
        for (code, write) in layout
            .executed_code_positions()
            .iter()
            .zip(layout.data_write_positions())
        {
            if write.is_some_and(|address| {
                address >= *code || address >= source_length
            }) {
                return None;
            }
        }
        Some(layout)
    })
}

/// Give skipped forward-jump cells independent graphical data bytes.
///
/// The jump may follow reached no-ops or genuine initial-zero outputs.
/// Unlike fixed no-op padding, skipped data is never fetched as opcodes.
/// The guest reads them through D and really executes crazy/rotation writes
/// before each output. A bounded search retains the exact D phase with the
/// accumulator and tests up to five guest steps per effect. Source cells
/// still require valid loader opcodes even when skipped. Independent source
/// layout and two normative VM replays verify every accepted proposal.
pub(super) fn verified_variable_source_scratch_layout<const N: usize>(
    profile: &'static ProfileDescriptor,
    expected: [u8; N],
) -> Option<LinearLayout> {
    (0..=3).find_map(|jump_position| {
        let leading_zeros = expected
            .iter()
            .take_while(|&&byte| byte == 0)
            .count()
            .min(jump_position);
        (0..=leading_zeros).rev().find_map(|prefix_outputs| {
            verified_variable_source_scratch_at_jump(
                profile,
                expected,
                jump_position,
                prefix_outputs,
            )
        })
    })
}

fn graphical_scratch_operands(
    profile: &'static ProfileDescriptor,
) -> Option<Vec<[u8; 8]>> {
    // The six reached-opcode encodings plus the otherwise skipped jump/input
    // cells exhaust the loader-valid graphical operand choices per phase.
    super::pair_source_cells(profile)?
        .iter()
        .enumerate()
        .map(|(address, &[first, second, third, fourth, fifth, sixth])| {
            let phase = u32::try_from(address).ok()?;
            let encoded = |opcode| {
                (33u8..=126).find(|&byte| {
                    malbolge::decode_profile_instruction(u32::from(byte), phase)
                        == Some(opcode)
                })
            };
            Some([
                first,
                second,
                third,
                fourth,
                fifth,
                sixth,
                encoded(b'i')?,
                encoded(profile.input_instruction())?,
            ])
        })
        .collect()
}

fn proposed_variable_source_scratch_at_jump_with_checker<const N: usize, T>(
    profile: &'static ProfileDescriptor,
    expected: [u8; N],
    spec: ScratchJumpSpec,
    admit: impl FnMut(&[LinearOpcode]) -> Option<T>,
) -> Option<T> {
    let geometry = ScratchJumpGeometry::new(profile, &expected, spec)?;
    let mut search = VariableScratchSearch {
        geometry,
        links: vec![ScratchLink::ROOT],
        operand_cells: graphical_scratch_operands(profile)?,
        profile,
    };
    // D phase and full A together identify future graphical operands.
    let mut states = ScratchStates::from([((0, 0u32), 0usize)]);
    for &byte in expected.get(spec.prefix_outputs..)? {
        states = search.next_byte(states, byte)?;
    }
    search.complete(&states, admit)
}

pub(super) fn verified_variable_source_scratch_at_jump<const N: usize>(
    profile: &'static ProfileDescriptor,
    expected: [u8; N],
    jump_position: usize,
    prefix_outputs: usize,
) -> Option<LinearLayout> {
    proposed_variable_source_scratch_at_jump_with_checker(
        profile,
        expected,
        ScratchJumpSpec {
            history_budget: MAX_STEPS_PER_GEOMETRY,
            jump_position,
            prefix_outputs,
        },
        |operations| {
            let layout =
                super::encode_linear_layout(profile, operations).ok()?;
            let source_length = u32::try_from(layout.source().len()).ok()?;
            if layout
                .data_write_positions()
                .iter()
                .flatten()
                .any(|&write| write >= source_length)
            {
                return None;
            }
            for input in [Vec::new(), vec![255, 0, 128]] {
                let mut vm = super::ProfileMachine::from_source(
                    profile,
                    layout.source(),
                    input,
                )
                .ok()?;
                if !matches!(vm.run(layout.executed_code_positions().len()),
                Ok(super::RunOutcome::Terminated { steps, .. })
                    if steps == layout.executed_code_positions().len())
                    || vm.input_consumed() != 0
                    || vm.output() != expected
                {
                    return None;
                }
            }
            Some(layout)
        },
    )
}

fn decode_scratch_prefix(
    source: &[u8],
    target: usize,
) -> Option<Vec<LinearOpcode>> {
    let first = *source.first()?;
    if malbolge::decode_profile_instruction(u32::from(first), 0) != Some(b'i')
        || usize::from(first).checked_add(1)? != target
    {
        return None;
    }
    let mut operations = vec![LinearOpcode::JumpForward {
        target: u32::try_from(target).ok()?,
    }];
    operations.extend(
        source.get(1..target)?.iter().map(|&byte| {
            LinearOpcode::SkippedDataByte { byte: u32::from(byte) }
        }),
    );
    for (at, &byte) in source.iter().enumerate().skip(target) {
        let op = match malbolge::decode_profile_instruction(
            u32::from(byte),
            u32::try_from(at).ok()?,
        )? {
            b'o' => LinearOpcode::NoOperation,
            b'p' => LinearOpcode::CrazyData,
            b'*' => LinearOpcode::RotateData,
            b'j' => LinearOpcode::RelocateDataPointer,
            b'<' => LinearOpcode::OutputByte,
            b'v' => LinearOpcode::Halt,
            _ => return None,
        };
        operations.push(op);
    }
    if operations.pop()? != LinearOpcode::Halt {
        return None;
    }
    Some(operations)
}

// Run a verified prefix to the precise instruction preceding its terminal
// effect. A continuation must never start from a terminated or early-stopped
// guest, even when the emitted bytes happen to match.
fn scratch_prefix_before_halt(
    profile: &'static ProfileDescriptor,
    prefix: &LinearLayout,
    expected: &[u8],
) -> Option<super::ProfileMachine> {
    let positions = prefix.executed_code_positions();
    let steps = positions.len().checked_sub(1)?;
    let mut guest = super::ProfileMachine::from_source(
        profile,
        prefix.source(),
        Vec::new(),
    )
    .ok()?;
    if guest.run(steps).ok()? != (super::RunOutcome::BudgetExhausted { steps })
        || guest.output() != expected
        || guest.input_consumed() != 0
        || guest.registers().code_pointer != *positions.last()?
        || guest.registers().data_pointer
            != *prefix.data_pointer_positions().last()?
    {
        return None;
    }
    let last = *positions.last()?;
    let code = *prefix.source().get(usize::try_from(last).ok()?)?;
    (malbolge::decode_profile_instruction(u32::from(code), last) == Some(b'v'))
        .then_some(guest)
}

fn verify_scratch_continuation(
    profile: &'static ProfileDescriptor,
    expected: &[u8],
    operations: &[LinearOpcode],
) -> Option<LinearLayout> {
    let layout = super::encode_linear_layout(profile, operations).ok()?;
    let steps = layout.executed_code_positions().len();
    for input in [Vec::new(), vec![255, 0, 128]] {
        let mut guest =
            super::ProfileMachine::from_source(profile, layout.source(), input)
                .ok()?;
        if !matches!(
            guest.run(steps),
            Ok(super::RunOutcome::Terminated { steps: actual, .. })
                if actual == steps
        ) || guest.output() != expected
            || guest.input_consumed() != 0
        {
            return None;
        }
    }
    Some(layout)
}

/// Revisit one previously skipped source word after two real byte effects.
/// The first rotation writes the full word, and the explicit relocation
/// reuses it. A bounded suffix search proposes fresh graphical operands.
/// Only an independent positional layout and normative VM can admit it.
pub(super) fn verified_revisited_source_scratch_triple(
    profile: &'static ProfileDescriptor,
    expected: [u8; 3],
) -> Option<LinearLayout> {
    if profile.id() != malbolge::current_profile().id() {
        return None;
    }
    let [first, second, _third] = expected;
    let prefix = RevisitedScratchPrefix::new(profile, [first, second])?;
    for scratch in prefix.scratch_positions() {
        let Some(revisit) = ScratchTripleRevisit::new(&prefix, scratch) else {
            continue;
        };
        for &seed in prefix.operands.get(scratch)? {
            if let Some(layout) = revisit.search_seed(profile, expected, seed) {
                return Some(layout);
            }
        }
    }
    None
}

// Revisited source operands may vary with the path, so there is no sound
// fixed-word lookahead for this grammar. Before spending the rest of the
// frontier budget on the most advanced output count, retain both extremes
// of every achieved output-progress/low-byte group, including streams
// that already emitted their final byte. A completed stream may need further
// no-op padding before a position-encoded halt passes independent admission.
// The full accumulator remains in the key; guest verification is unchanged.

fn revisit_byte_ranges<T>(
    states: &ProgressWordMap<T>,
    minimum_emitted: usize,
    maximum_emitted: usize,
) -> RevisitByteRanges {
    let mut extremes = RevisitByteRanges::new();
    for &(emitted, accumulator) in states.keys() {
        if !(minimum_emitted..=maximum_emitted).contains(&emitted) {
            continue;
        }
        let group = extremes
            .entry((emitted, malbolge::profile_low_byte(accumulator)))
            .or_insert((accumulator, accumulator));
        group.1 = accumulator;
    }
    extremes
}

fn revisit_class_midpoints<T>(
    states: &ProgressWordMap<T>,
    extremes: &RevisitByteRanges,
) -> RevisitByteRanges {
    // A future crazy write can distinguish full words sharing an output
    // byte. Protect one word near the middle of each class's available
    // full-word range, before the per-progress quota fills with low words.
    let mut middles = extremes
        .iter()
        .map(|(&group, &(smallest, largest))| {
            (group, (smallest.midpoint(largest), smallest))
        })
        .collect::<RevisitByteRanges>();
    for &(emitted, accumulator) in states.keys() {
        let group = (emitted, malbolge::profile_low_byte(accumulator));
        if let Some((target, selected)) = middles.get_mut(&group)
            && accumulator.abs_diff(*target) < selected.abs_diff(*target)
        {
            *selected = accumulator;
        }
    }
    middles
}

fn retain_revisit_representatives<T>(
    states: &ProgressWordMap<T>,
    extremes: RevisitByteRanges,
    middles: &RevisitByteRanges,
    limit: usize,
) -> ProgressWordMap<T>
where
    T: Copy,
{
    let mut bounded = ProgressWordMap::new();
    for ((emitted, byte), (smallest, largest)) in extremes.into_iter().rev() {
        let middle = middles
            .get(&(emitted, byte))
            .map_or(smallest, |&(_, value)| value);
        for accumulator in [smallest, middle, largest] {
            if bounded.len() >= limit {
                return bounded;
            }
            if let Some(&index) = states.get(&(emitted, accumulator)) {
                let _prior = bounded.insert((emitted, accumulator), index);
            }
        }
    }
    bounded
}

fn fill_revisit_progress<T>(
    states: &ProgressWordMap<T>,
    active_counts: &BTreeSet<usize>,
    limit: usize,
    bounded: &mut ProgressWordMap<T>,
) where
    T: Copy,
{
    let per_count = limit.div_euclid(active_counts.len().max(1));
    for &emitted in active_counts.iter().rev() {
        let range = (emitted, 0)..=(emitted, u32::MAX);
        let already = bounded.range(range.clone()).count();
        let mut slots = per_count.saturating_sub(already);
        for (&key, &index) in states.range(range) {
            if slots == 0 || bounded.len() >= limit {
                break;
            }
            if let Entry::Vacant(entry) = bounded.entry(key) {
                let _inserted = entry.insert(index);
                slots = slots.saturating_sub(1);
            }
        }
    }
    // Near-complete paths still have first claim on genuinely unused space.
    for &emitted in active_counts.iter().rev() {
        for (&key, &index) in states.range((emitted, 0)..=(emitted, u32::MAX)) {
            if bounded.len() >= limit {
                return;
            }
            let _prior = bounded.entry(key).or_insert(index);
        }
    }
}

fn bounded_revisit_states<T>(
    states: &ProgressWordMap<T>,
    minimum_emitted: usize,
    maximum_emitted: usize,
    limit: usize,
) -> ProgressWordMap<T>
where
    T: Copy,
{
    let extremes =
        revisit_byte_ranges(states, minimum_emitted, maximum_emitted);
    let middles = revisit_class_midpoints(states, &extremes);
    let active_counts = extremes
        .keys()
        .map(|&(emitted, _)| emitted)
        .collect::<BTreeSet<_>>();
    let mut bounded =
        retain_revisit_representatives(states, extremes, &middles, limit);
    // Each active output-progress count may need a different full-word
    // continuation. Reserve a fair share of the remaining beam for middle
    // words at every count; extremes alone cannot represent them. Redistribute
    // unused shares in advanced-first order below, without changing the cap.
    fill_revisit_progress(states, &active_counts, limit, &mut bounded);
    bounded
}

fn revisit_layer_fits(
    history_length: usize,
    candidates: usize,
    limit: usize,
    history_budget: usize,
) -> bool {
    history_budget
        .checked_sub(history_length)
        .is_some_and(|remaining| candidates.min(limit) <= remaining)
}

// Speculative successors are not reconstruction records. Discarded links
// otherwise accumulate at every searched source cell, even after beam pruning.
fn append_revisit_links<T>(
    links: &mut Vec<T>,
    candidates: ProgressWordMap<T>,
    spec: RevisitLimits,
) -> SearchStates
where
    T: Copy,
{
    if spec.minimum_emitted > spec.maximum_emitted
        || !revisit_layer_fits(
            links.len(),
            candidates.len(),
            spec.beam_limit,
            spec.history_budget,
        )
        || candidates.keys().any(|&(emitted, _)| {
            !(spec.minimum_emitted..=spec.maximum_emitted).contains(&emitted)
        })
    {
        return SearchStates::new();
    }
    let retained = if candidates.len() > spec.beam_limit {
        bounded_revisit_states(
            &candidates,
            spec.minimum_emitted,
            spec.maximum_emitted,
            spec.beam_limit,
        )
    } else {
        candidates
    };
    let mut states = SearchStates::new();
    for (key, link) in retained {
        let index = links.len();
        links.push(link);
        let _prior = states.insert(key, index);
    }
    states
}

/// The initial code jump encrypts its landing predecessor. Prior data reads
/// and writes also make skipped bytes unsuitable for speculative replacement.
fn fresh_revisit_operand(
    slot: u32,
    target: u32,
    sensitive: &BTreeSet<u32>,
    written: &BTreeSet<u32>,
) -> bool {
    slot != 0
        && slot < target.saturating_sub(1)
        && !sensitive.contains(&slot)
        && !written.contains(&slot)
}

// Read-only no-ops and outputs are insensitive to the source word at D.
// Every other reached data read pins its operand. Do not silently discard a
// malformed code position while deriving the protected footprint.
fn scratch_sensitive_reads(prefix: &LinearLayout) -> Option<BTreeSet<u32>> {
    let source = prefix.source();
    let code_positions = prefix.executed_code_positions();
    let data_positions = prefix.data_pointer_positions();
    if code_positions.len() != data_positions.len() {
        return None;
    }
    let mut sensitive = BTreeSet::new();
    for (&code, &data) in code_positions
        .iter()
        .zip(data_positions)
        .take(code_positions.len().checked_sub(1)?)
    {
        let byte = *source.get(usize::try_from(code).ok()?)?;
        if !matches!(
            malbolge::decode_profile_instruction(u32::from(byte), code)?,
            b'o' | b'<'
        ) {
            let _inserted = sensitive.insert(data);
        }
    }
    Some(sensitive)
}

/// Explore one acyclic continuation after a proven source-cell revisit.
///
/// Every state carries the complete guest accumulator, rather than only its
/// output byte. Skipped source cells may supply fresh graphical operands;
/// executed and encrypted source cells instead retain their exact VM words.
/// Candidates receive independent positional admission and VM replay.
pub(super) fn verified_revisited_source_scratch_stream<const N: usize>(
    profile: &'static ProfileDescriptor,
    expected: [u8; N],
) -> Option<LinearLayout> {
    if !(4..=12).contains(&N)
        || profile.id() != malbolge::current_profile().id()
    {
        return None;
    }
    let prefix =
        RevisitStreamPrefix::new(profile, expected.get(..3)?.try_into().ok()?)?;
    for jump_operand in prefix.jump_operands()? {
        let revisit = StreamRevisit::new(&prefix, jump_operand)?;
        if let Some(layout) = revisit.search(&expected) {
            return Some(layout);
        }
    }
    None
}

fn quad_revisit_writes_are_safe(layout: &LinearLayout) -> bool {
    let writes = layout
        .data_write_positions()
        .iter()
        .flatten()
        .copied()
        .collect::<Vec<_>>();
    let distinct = writes.iter().copied().collect::<BTreeSet<_>>().len();
    distinct.checked_add(1) == Some(writes.len())
        && !layout
            .executed_code_positions()
            .iter()
            .zip(layout.data_write_positions())
            .any(|(&code, &write)| write.is_some_and(|at| at >= code))
}

fn rotated_scratch_quad(
    profile: &'static ProfileDescriptor,
    operations: &[LinearOpcode],
    (data, stride): (usize, usize),
    expected: [u8; 4],
) -> Option<LinearLayout> {
    let address = u32::try_from(data).ok()?;
    let fourth = *expected.last()?;
    for byte in 33u8..=126 {
        if !matches_byte(
            malbolge::profile_rotate(u32::from(byte), profile.memory_words()),
            fourth,
        ) || !matches!(
            malbolge::decode_profile_instruction(u32::from(byte), address),
            Some(b'o' | b'j' | b'p' | b'*' | b'i' | b'v' | b'<' | b'/')
        ) {
            continue;
        }
        let mut candidate = operations.to_vec();
        *candidate.get_mut(data)? =
            LinearOpcode::SkippedDataByte { byte: u32::from(byte) };
        candidate.extend(repeat_n(LinearOpcode::NoOperation, stride));
        candidate.extend([
            LinearOpcode::RotateData,
            LinearOpcode::OutputByte,
            LinearOpcode::Halt,
        ]);
        if let Some(layout) =
            verify_scratch_continuation(profile, &expected, &candidate)
            && quad_revisit_writes_are_safe(&layout)
        {
            return Some(layout);
        }
    }
    None
}

/// Continue a proven source-revisit stream with one new guest accumulator.
///
/// The third byte has already been computed using the same source cell
/// before and after a real data-pointer relocation. The following guest D
/// address is taken from the verified prefix layout, not inferred from the
/// requested bytes. A fresh skipped graphical source word may be rotated
/// after bounded no-op strides, producing an independently replayed fourth
/// output. Both the revisited write and the new output must remain genuine
/// guest effects; no C-side byte is copied into the emitted transcript.
pub(super) fn verified_revisited_source_scratch_quad(
    profile: &'static ProfileDescriptor,
    expected: [u8; 4],
) -> Option<LinearLayout> {
    if profile.id() != malbolge::current_profile().id() {
        return None;
    }
    let [first, second, third, fourth] = expected;
    let prefix = verified_revisited_source_scratch_triple(profile, [
        first, second, third,
    ])?;
    let source = prefix.source();
    let target = usize::from(*source.first()?).checked_add(1)?;
    let guest =
        scratch_prefix_before_halt(profile, &prefix, &[first, second, third])?;
    let last_data = usize::try_from(guest.registers().data_pointer).ok()?;
    if last_data == 0 || last_data >= target {
        return None;
    }
    let operations = decode_scratch_prefix(source, target)?;
    // The final D position belongs to the removed halt and was not read.
    // A new operand may only occupy unvisited, unmodified skipped source.
    let used_data = prefix
        .data_pointer_positions()
        .iter()
        .take(prefix.data_pointer_positions().len().saturating_sub(1))
        .copied()
        .collect::<BTreeSet<_>>();
    let written_data = prefix
        .data_write_positions()
        .iter()
        .flatten()
        .copied()
        .collect::<BTreeSet<_>>();
    let target_word = u32::try_from(target).ok()?;
    for stride in 0..target.saturating_sub(last_data).min(24) {
        let data = last_data.checked_add(stride)?;
        let address = u32::try_from(data).ok()?;
        if !fresh_revisit_operand(
            address,
            target_word,
            &used_data,
            &written_data,
        ) {
            continue;
        }
        if let Some(layout) =
            rotated_scratch_quad(profile, &operations, (data, stride), [
                first, second, third, fourth,
            ])
        {
            return Some(layout);
        }
    }
    None
}

#[cfg(test)]
type RelocatedScratchKey = (usize, u32, bool);
#[cfg(test)]
type RelocatedScratchStates = BTreeMap<RelocatedScratchKey, usize>;

#[cfg(test)]
#[derive(Clone, Copy)]
struct RelocatedScratchLink {
    opcode: LinearOpcode,
    operand: Option<(usize, u8)>,
    predecessor: usize,
}

#[cfg(test)]
struct RelocatedScratchHistory {
    budget: usize,
    links: Vec<RelocatedScratchLink>,
}

#[cfg(test)]
impl RelocatedScratchHistory {
    const MAX_RECORDS: usize = 100_000;

    fn insert(
        &mut self,
        states: &mut RelocatedScratchStates,
        key: RelocatedScratchKey,
        link: RelocatedScratchLink,
    ) -> Option<()> {
        if link.predecessor >= self.links.len() {
            return None;
        }
        if let Entry::Vacant(entry) = states.entry(key) {
            let id = self.links.len();
            if id >= self.budget {
                return None;
            }
            self.links.push(link);
            let _previous: &mut usize = entry.insert(id);
        }
        Some(())
    }

    fn new(budget: usize) -> Option<Self> {
        if budget == 0 {
            return None;
        }
        Some(Self {
            budget: budget.min(Self::MAX_RECORDS),
            links: vec![RelocatedScratchLink {
                opcode: LinearOpcode::NoOperation,
                operand: None,
                predecessor: 0,
            }],
        })
    }

    fn path(
        &self,
        mut cursor: usize,
        limit: usize,
    ) -> Option<Vec<RelocatedScratchLink>> {
        let mut path = Vec::new();
        while cursor != 0 {
            let link = *self.links.get(cursor)?;
            if link.predecessor >= cursor || path.len() >= limit {
                return None;
            }
            path.push(link);
            cursor = link.predecessor;
        }
        path.reverse();
        Some(path)
    }
}

#[cfg(test)]
struct RelocatedScratchSearch {
    history: RelocatedScratchHistory,
    jump_position: usize,
    operands: Vec<[u8; 8]>,
    profile: &'static ProfileDescriptor,
    scratch_end: usize,
    target: usize,
}

#[cfg(test)]
impl RelocatedScratchSearch {
    fn advance(
        &mut self,
        frontier: &RelocatedScratchStates,
    ) -> Option<RelocatedScratchStates> {
        if !self.valid_frontier(frontier) {
            return None;
        }
        let mut next = RelocatedScratchStates::new();
        for (&key, &predecessor) in frontier {
            let (data_at, accumulator, used) = key;
            if data_at.checked_add(2)? >= self.scratch_end {
                continue;
            }
            self.history.insert(
                &mut next,
                (data_at.checked_add(1)?, accumulator, used),
                RelocatedScratchLink {
                    opcode: LinearOpcode::NoOperation,
                    operand: None,
                    predecessor,
                },
            )?;
            for byte in *self.operands.get(data_at)? {
                self.append_operand(&mut next, key, (byte, predecessor))?;
            }
        }
        Some(next)
    }

    fn append_operand(
        &mut self,
        next: &mut RelocatedScratchStates,
        (data_at, accumulator, used): RelocatedScratchKey,
        (byte, predecessor): (u8, usize),
    ) -> Option<()> {
        let word = u32::from(byte);
        let advanced = data_at.checked_add(1)?;
        for (opcode, result) in [
            (
                LinearOpcode::CrazyData,
                malbolge::profile_crazy(word, accumulator, 15),
            ),
            (
                LinearOpcode::RotateData,
                malbolge::profile_rotate(word, self.profile.memory_words()),
            ),
        ] {
            self.history.insert(
                next,
                (advanced, result, used),
                RelocatedScratchLink {
                    opcode,
                    operand: Some((data_at, byte)),
                    predecessor,
                },
            )?;
        }
        let relocated = usize::from(byte).checked_add(1)?;
        if !used && relocated > advanced && relocated < self.scratch_end {
            self.history.insert(
                next,
                (relocated, accumulator, true),
                RelocatedScratchLink {
                    opcode: LinearOpcode::RelocateDataPointer,
                    operand: Some((data_at, byte)),
                    predecessor,
                },
            )?;
        }
        Some(())
    }

    fn append_outputs(
        &mut self,
        frontier: &RelocatedScratchStates,
        completed: &mut RelocatedScratchStates,
        wanted: u8,
    ) -> Option<()> {
        if !self.valid_frontier(frontier) {
            return None;
        }
        for (&(data_at, accumulator, used), &predecessor) in frontier {
            if data_at >= self.scratch_end || !matches_byte(accumulator, wanted)
            {
                continue;
            }
            self.history.insert(
                completed,
                (data_at.checked_add(1)?, accumulator, used),
                RelocatedScratchLink {
                    opcode: LinearOpcode::OutputByte,
                    operand: None,
                    predecessor,
                },
            )?;
        }
        Some(())
    }

    fn new<const N: usize>(
        profile: &'static ProfileDescriptor,
        jump_position: usize,
    ) -> Option<Self> {
        if !(1..=3).contains(&N)
            || profile.id() != malbolge::current_profile().id()
        {
            return None;
        }
        let jump_phase = u32::try_from(jump_position).ok()?;
        let jump_cell = (33u8..=126).find(|&byte| {
            malbolge::decode_profile_instruction(u32::from(byte), jump_phase)
                == Some(b'i')
        })?;
        let target = usize::from(jump_cell).checked_add(1)?;
        let scratch_end = target.checked_sub(1)?;
        if scratch_end <= jump_position.checked_add(N.saturating_mul(2))? {
            return None;
        }
        Some(Self {
            history: RelocatedScratchHistory::new(
                RelocatedScratchHistory::MAX_RECORDS,
            )?,
            jump_position,
            operands: graphical_scratch_operands(profile)?,
            profile,
            scratch_end,
            target,
        })
    }

    fn next_byte(
        &mut self,
        mut frontier: RelocatedScratchStates,
        wanted: u8,
        remaining: usize,
    ) -> Option<RelocatedScratchStates> {
        let mut completed = RelocatedScratchStates::new();
        for depth in 0usize..=5 {
            self.append_outputs(&frontier, &mut completed, wanted)?;
            if depth == 5 {
                break;
            }
            frontier = self.advance(&frontier)?;
            // This is an incomplete proposal search. Rejected paths do not
            // prove that a valid guest layout is impossible.
            if frontier.is_empty() || frontier.len() > 8_192 {
                break;
            }
        }
        completed.retain(|key, _| {
            self.scratch_end.saturating_sub(key.0) >= remaining
        });
        (!completed.is_empty()).then_some(completed)
    }

    fn operations(
        &self,
        cursor: usize,
        maximum_effects: usize,
    ) -> Option<Vec<LinearOpcode>> {
        let path = self.history.path(cursor, maximum_effects)?;
        let mut operations = vec![LinearOpcode::NoOperation; self.target];
        *operations.get_mut(self.jump_position)? = LinearOpcode::JumpForward {
            target: u32::try_from(self.target).ok()?,
        };
        for link in &path {
            if let Some((at, byte)) = link.operand {
                *operations.get_mut(at)? =
                    LinearOpcode::SkippedDataByte { byte: u32::from(byte) };
            }
        }
        operations.extend(path.into_iter().map(|link| link.opcode));
        operations.push(LinearOpcode::Halt);
        Some(operations)
    }

    fn valid_frontier(&self, frontier: &RelocatedScratchStates) -> bool {
        frontier
            .values()
            .all(|&index| index < self.history.links.len())
    }
}

/// Permit one forward data-pointer relocation within skipped graphical source
/// scratch. Each consumed operand is a fresh, previously unread source cell.
/// A relocation may skip ahead but never revisit a guest-written operand or
/// the cell encrypted by the initial jump. Candidate source and effects still
/// need independent positional-layout and normative VM verification.
/// This exploratory grammar is test-only until its negative-case cost and
/// complete-C applicability justify production adoption.
#[cfg(test)]
fn verified_relocated_source_scratch_at_jump<const N: usize>(
    profile: &'static ProfileDescriptor,
    expected: [u8; N],
    jump_position: usize,
) -> Option<LinearLayout> {
    let mut search = RelocatedScratchSearch::new::<N>(profile, jump_position)?;
    let mut states = RelocatedScratchStates::from([(
        (jump_position.checked_add(1)?, 0u32, false),
        0usize,
    )]);
    for (emitted, &wanted) in expected.iter().enumerate() {
        let remaining = N.checked_sub(emitted)?.checked_sub(1)?;
        states = search.next_byte(states, wanted, remaining)?;
    }
    let max_effects = N.checked_mul(6)?;
    for (_, &last) in states.iter().filter(|(key, _)| key.2).take(64) {
        let operations = search.operations(last, max_effects)?;
        if let Some(layout) =
            verify_scratch_continuation(profile, &expected, &operations)
        {
            return Some(layout);
        }
    }
    None
}

fn verified_extended_terminal_layout<const N: usize>(
    profile: &'static ProfileDescriptor,
    expected: [u8; N],
    source_cells: &[[u8; 6]],
) -> Option<LinearLayout> {
    if N != 12 {
        return None;
    }
    // Additional source positions provide distinct loader seeds. Keep
    // this descending extension more tightly bounded than the baseline.
    [
        TerminalSuffix::Output,
        TerminalSuffix::Crazy,
        TerminalSuffix::Rotate,
        TerminalSuffix::Noop,
    ]
    .into_iter()
    .find_map(|terminal| {
        verified_terminal_layout_range(
            profile,
            expected,
            source_cells,
            TerminalSearchRange {
                length_floor: 37,
                maximum_length: 39,
                maximum_prefix: 8,
                step_budget: 2_048,
                terminal,
            },
        )
    })
}

fn verified_short_relocated_write_layout<const N: usize>(
    profile: &'static ProfileDescriptor,
    expected: [u8; N],
    source_cells: &[[u8; 6]],
) -> Option<LinearLayout> {
    verified_two_relocation_write_layout(profile, expected, source_cells)
        .or_else(|| {
            verified_three_relocation_write_layout(
                profile,
                expected,
                source_cells,
            )
        })
        .or_else(|| {
            verified_four_relocation_write_layout(
                profile,
                expected,
                source_cells,
            )
        })
        .or_else(|| {
            // Reserve more fresh loader regions only for longer streams.
            let maximum_relocations = match N {
                12 => 6,
                10 | 11 => 5,
                _ => 4,
            };
            (5..=maximum_relocations).find_map(|relocations| {
                verified_relocated_write_layout(
                    profile,
                    expected,
                    source_cells,
                    relocations,
                )
            })
        })
}

/// Try short multi-effect guest traces without extending hostile-input cost.
///
/// Unlike a fixed `p`/output ladder, this bounded beam admits repeated
/// outputs and intervening arithmetic and no-op strides. The beam may miss
/// valid guests; its proposals never bypass independent positional and VM
/// verification. Longer geometries remain future linker work.
pub(super) fn verified_short_output_layout<const N: usize>(
    profile: &'static ProfileDescriptor,
    expected: [u8; N],
    source_cells: &[[u8; 6]],
) -> Option<LinearLayout> {
    if N == 0 || N > 12 {
        return None;
    }
    // The final source opcode selects the loader seed. A real output can
    // follow a final body write, and need not repeat the preceding byte.
    // Preserve earlier witness order; every seed still needs independent
    // positional decoding and normative VM admission.
    [
        TerminalSuffix::Noop,
        TerminalSuffix::Crazy,
        TerminalSuffix::Rotate,
        TerminalSuffix::Output,
        TerminalSuffix::Relocate,
    ]
    .into_iter()
    .find_map(|terminal| {
        verified_terminal_layout_range(
            profile,
            expected,
            source_cells,
            TerminalSearchRange::new(terminal, 36, 12),
        )
    })
    .or_else(|| {
        verified_extended_terminal_layout(profile, expected, source_cells)
    })
    .or_else(|| {
        verified_short_relocated_write_layout(profile, expected, source_cells)
    })
    .or_else(|| {
        verified_split_relocation_output_layout(profile, expected, source_cells)
    })
    .or_else(|| {
        verified_three_split_relocation_output_layout(
            profile,
            expected,
            source_cells,
        )
    })
    .or_else(|| {
        verified_four_split_relocation_output_layout(
            profile,
            expected,
            source_cells,
        )
    })
}

/// Explore two genuine live data relocations separated by byte effects.
///
/// Each effect has an arithmetic write followed by an output. The second
/// `j` reads a fresh loader-tail operand, so its target is determined by the
/// source's last two cells rather than a host-selected destination. This is
/// only a bounded proposal; full layout/VM admission independently decides.
fn verified_two_relocation_write_layout<const N: usize>(
    profile: &'static ProfileDescriptor,
    expected: [u8; N],
    source_cells: &[[u8; 6]],
) -> Option<LinearLayout> {
    verified_relocated_write_layout(profile, expected, source_cells, 2)
}

#[cfg(test)]
#[path = "../../../../tests/compiler/bridge/source_scratch.rs"]
mod source_scratch_tests;

#[cfg(test)]
#[path = "../../../../tests/compiler/bridge/alternate_terminal.rs"]
mod alternate_terminal_tests;
#[cfg(test)]
#[path = "../../../../tests/compiler/bridge/short_effect_lower_bound.rs"]
mod short_effect_lower_bound_tests;

#[cfg(test)]
#[path = "../../../../tests/compiler/bridge/repeated_relocation.rs"]
mod repeated_relocation_tests;

#[cfg(test)]
#[path = "../../../../tests/compiler/bridge/unmasked_fibonacci.rs"]
mod unmasked_fibonacci_tests;

// A split bit denotes a relocation immediately before the next effect.
// The first relocation is unconditional and not represented in the mask.
fn relocation_before(splits: usize, effect: usize) -> bool {
    effect
        .checked_sub(1)
        .and_then(|bit| u32::try_from(bit).ok())
        .and_then(|bit| 1usize.checked_shl(bit))
        .is_some_and(|bit| splits & bit != 0)
}

fn paired_write_source(
    prefix: usize,
    effects: usize,
    relocations: usize,
    source_cells: &[[u8; 6]],
) -> Option<PairedWriteSource> {
    let length = prefix
        .checked_add(effects.checked_mul(2)?)?
        .checked_add(relocations.checked_add(1)?)?;
    let first_base = usize::from(*source_cells.get(prefix)?.get(1)?);
    if !points_into_loader_expansion(first_base, length) {
        return None;
    }
    let mut source = vec![0u8; length];
    let [.., output, halt] = source.as_mut_slice() else {
        return None;
    };
    *output = *source_cells.get(length.checked_sub(2)?)?.get(4)?;
    *halt = *source_cells.get(length.checked_sub(1)?)?.get(5)?;
    Some((first_base, source))
}

// Keep the deterministic crazy-before-rotate order and the existing
// path limit. Any mask returned at the limit remains merely a proposal:
// the caller independently verifies the complete guest and output.
fn write_paths(
    words: &[u32],
    expected: &[u8],
    profile: &ProfileDescriptor,
    path_limit: usize,
) -> Option<PairedWritePaths> {
    if words.len() != expected.len() {
        return None;
    }
    let mut paths = vec![(0u32, 0u16)];
    for (index, (&word, &target)) in words.iter().zip(expected).enumerate() {
        let bit = 1u16.checked_shl(u32::try_from(index).ok()?)?;
        let rotated = malbolge::profile_rotate(word, profile.memory_words());
        let mut next = Vec::new();
        for (accumulator, mask) in paths {
            let changed = malbolge::profile_crazy(
                word,
                accumulator,
                profile.word_trits(),
            );
            if matches_byte(changed, target) {
                next.push((changed, mask));
            }
            if matches_byte(rotated, target) {
                next.push((rotated, mask | bit));
            }
        }
        paths = next;
        if paths.is_empty() || paths.len() > path_limit {
            break;
        }
    }
    Some(paths)
}

fn paired_write_operations<const N: usize>(
    prefix: usize,
    splits: usize,
    rotation_mask: u16,
) -> Option<Vec<LinearOpcode>> {
    let mut operations = vec![LinearOpcode::NoOperation; prefix];
    operations.push(LinearOpcode::RelocateDataPointer);
    for effect in 0..N {
        if relocation_before(splits, effect) {
            operations.push(LinearOpcode::RelocateDataPointer);
        }
        let bit = 1u16.checked_shl(u32::try_from(effect).ok()?)?;
        operations.extend([
            if rotation_mask & bit == 0 {
                LinearOpcode::CrazyData
            } else {
                LinearOpcode::RotateData
            },
            LinearOpcode::OutputByte,
        ]);
    }
    operations.push(LinearOpcode::Halt);
    Some(operations)
}

fn verify_paired_write_geometry<const N: usize>(
    geometry: &RelocatedWriteGeometry<'_>,
    prefix: usize,
    relocations: usize,
    (expected, source_cells): PairedWriteExpectation<'_, N>,
) -> Option<LinearLayout> {
    let split_limit =
        1usize.checked_shl(u32::try_from(N.checked_sub(1)?).ok()?)?;
    let split_count = u32::try_from(relocations.checked_sub(1)?).ok()?;
    for splits in
        (1..split_limit).filter(|mask| mask.count_ones() == split_count)
    {
        let Some(words) = geometry.operand_words::<N>(splits) else {
            continue;
        };
        for (_, mask) in write_paths(&words, &expected, geometry.profile, 256)?
        {
            let operations =
                paired_write_operations::<N>(prefix, splits, mask)?;
            if let Some(layout) = verified_output_stream_layout(
                geometry.profile,
                &operations,
                expected,
                source_cells,
            ) {
                return Some(layout);
            }
        }
    }
    None
}

/// Explore multiple live relocation regions using untouched loader words.
///
/// A split bit selects an additional `j` before the next arithmetic/output
/// pair. Every region must perform at least one real guest write and output;
/// no host-chosen D destinations, repeated writes, or source operands pass.
/// The proposal remains bounded to twelve effects and six relocation regions.
fn verified_relocated_write_layout<const N: usize>(
    profile: &'static ProfileDescriptor,
    expected: [u8; N],
    source_cells: &[[u8; 6]],
    relocations: usize,
) -> Option<LinearLayout> {
    if !(2..=6).contains(&relocations)
        || !(2..=12).contains(&N)
        || relocations > N
        || profile.id() != malbolge::current_profile().id()
    {
        return None;
    }
    let memory_words = usize::try_from(profile.memory_words()).ok()?;
    for prefix in 0..=32usize {
        let Some((first_base, source)) =
            paired_write_source(prefix, N, relocations, source_cells)
        else {
            continue;
        };
        let geometry = RelocatedWriteGeometry {
            first_base,
            memory_words,
            profile,
            source: &source,
        };
        if let Some(layout) = verify_paired_write_geometry(
            &geometry,
            prefix,
            relocations,
            (expected, source_cells),
        ) {
            return Some(layout);
        }
    }
    None
}

/// Search a bounded three-relocation guest with arbitrary nonempty regions.
pub(super) fn verified_three_relocation_write_layout<const N: usize>(
    profile: &'static ProfileDescriptor,
    expected: [u8; N],
    source_cells: &[[u8; 6]],
) -> Option<LinearLayout> {
    verified_relocated_write_layout(profile, expected, source_cells, 3)
}

/// Search a bounded four-relocation guest with arbitrary nonempty regions.
pub(super) fn verified_four_relocation_write_layout<const N: usize>(
    profile: &'static ProfileDescriptor,
    expected: [u8; N],
    source_cells: &[[u8; 6]],
) -> Option<LinearLayout> {
    verified_relocated_write_layout(profile, expected, source_cells, 4)
}

#[cfg(test)]
#[path = "../../../../tests/compiler/bridge/search_state_budget.rs"]
mod search_state_budget_tests;

#[cfg(test)]
#[path = "../../../../tests/compiler/bridge/search_state_collisions.rs"]
mod search_state_collision_tests;
