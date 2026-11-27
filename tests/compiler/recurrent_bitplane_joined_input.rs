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
//   - Experimental joint parity and low-nibble directory dispatch.
// - Must-Not:
//   - Authorize guest publication or replace the canonical source proof.
// - Allows:
//   - Inputs: bounded byte streams and packed initial checksum states.
//   - Outputs: finite normative execution and resource evidence.
//   - Side effects: isolated VM execution.
// - Split-When:
//   - Further projection requires separate route geometry.
// - Merge-When:
//   - Independently admitted source placement supersedes this experiment.

#[path = "recurrent_pointer_route_reencoding.rs"]
mod pointer_route_reencoding;

#[path = "recurrent_pointer_walk_census.rs"]
mod pointer_walk_census;

use std::collections::{BTreeMap, BTreeSet};
use std::iter::repeat_n;

use malbolge::{ProfileMachine, ProfileStepTrace};

use super::super::super::super::super::{
    EOF_LANDING, EOF_RECORD, PARITY_RECORDS, RECORDS, chunk,
};
use super::super::super::super::{StreamInitializer, select_target};
use super::super::super::{FinishPlan, plan_with_packing_tail};
use super::super::{
    SourceRecurrentIoError, SourceRecurrentPackedCheckpoint,
    SourceRecurrentPackedRouteCheckpoint, SourceRecurrentPackedRouteProbe,
    check_packed_receipt, checksum_wire, packed_probe,
    verify_source_recurrent_packed_route,
};
use super::{
    ALL_ONES, ALL_TWOS, ANCHORS, ArithmeticBlocks, BuildError, CAPTURE, CODE,
    COUNTER, CompactStream, EXCEPTION_RECORD, EXCEPTION_ROUTE, Envelope,
    EnvelopePair, ExpandedStream, HALF_MASK, HIGH_RECORDS, INPUT, INPUT_ROUTE,
    InputBlocks, LAYOUT, PACK_MASK, PROJECTION, PROJECTION_INITIAL,
    PROJECTION_MASK, RIGHT, ROUND, ReplayMode, Route, Words,
    boot_with_geometry, check_stream_variant, cleanup_with_extra, enter_high,
    fallback, finish_with_cleanup, insert, low_seed, parity_inverse, plus,
    previous, project_records, read_steps_variant, selector, terminal,
};

const EVEN_ROUTE: u32 = INPUT_ROUTE + 400;
const ODD_ROUTE: u32 = INPUT_ROUTE + 500;
const JOIN_ROUTE: u32 = INPUT_ROUTE + 600;
pub(super) const RIGHT_READY: u32 = ALL_ONES + HALF_MASK;
pub(super) const EVEN_STEPS: usize = 5_679;
pub(super) const ODD_STEPS: usize = 3_962;
pub(super) const EXCEPTION_STEPS: usize = 90;
pub(super) const EOF_STEPS: usize = 395;
const PLANNED_WORDS: usize = 1_395;
const BOOT_STEPS: usize = 234_151;

// These physical addresses are an independent receipt, not values obtained
// from the emitter's mask selection or directory construction.
const HOT_POINTERS: [(u32, u32); 9] = [
    (7_174_451, 7_176_648),
    (7_174_452, 7_176_652),
    (7_174_453, 7_176_680),
    (7_174_454, 7_176_696),
    (7_174_455, 7_176_664),
    (7_174_456, 7_176_672),
    (7_174_457, 7_176_700),
    (7_174_458, 7_176_692),
    (7_174_423, 7_174_436),
];
const CLEAR_WORDS: [(u32, u32); 2] = [(7_174_437, ALL_ONES), (7_174_439, 0)];

// These addresses and values are independent of the construction's
// scratch-bank layout helpers and route selection.
const EARLY_PAGES: [(u32, u32); 7] = [
    (7_176_587, 7_176_600),
    (7_176_589, 7_176_616),
    (7_176_591, 7_176_632),
    (7_176_593, 7_176_648),
    (7_176_595, 7_176_664),
    (7_176_597, 7_176_680),
    (7_176_599, 7_176_696),
];
const EARLY_ONES: u32 = 7_174_427;
const EARLY_RESET: u32 = 7_174_444;

// The two former input/frame cells have a finite constant lifetime. These
// physical words and transitions are independent of the emitter's new mode.
const EARLY_CONSTANT_ONES_WRITES: [(u32, u32); 6] = [
    (37, 7_174_453),
    (7_174_453, 0),
    (0, 7_174_453),
    (7_174_453, 0),
    (0, 7_174_453),
    (7_174_453, 7_174_490),
];
const EARLY_CONSTANT_TWOS_WRITES: [(u32, u32); 8] = [
    (37, 7_174_453),
    (7_174_453, 0),
    (0, 620_014),
    (620_014, 0),
    (0, 7_174_453),
    (7_174_453, 14_348_906),
    (14_348_906, 7_174_453),
    (7_174_453, 7_174_448),
];

// These physical seed-bank bounds are the independent 56-pair geometry.
// Prefix cells do not count as inverse reads, and the even return cells
// are never seed operands. The late directory commit separates synthesis
// writes from the final materialization reads.
const UNIFORM_SEED_START: u32 = 7_174_611;
const UNIFORM_SEED_PAIR_END: u32 = 7_174_835;
const UNIFORM_SEED_END: u32 = 7_174_970;
const UNIFORM_SEED_PHASE: (u32, u32) = (7_174_470, 7_174_476);

type RankedSeedInventory = (Vec<(u32, u32)>, Vec<u32>);
type ResetShortcutReceipt = (ProfileMachine, ResetShortcutTrace);
type UniformSeedReceipt = (ProfileMachine, UniformSeedTrace);

type ConstantBootCounts = (u8, usize, usize, usize, usize, usize);
type DenseRootReceipt = BTreeMap<u32, u32>;

type CompactBootCounts = (usize, [usize; 5], [usize; 2], usize, [usize; 5]);
type ClusterWrite = (u32, u32, u32, u32);
type HotGrid = [([usize; 2], StreamInitializer); 6];

type InputDetour<'code> = (u32, u32, &'code [u8]);

type ExpectedRoute = (u32, u32, u32, Option<u32>, Option<u32>, u32);

#[derive(Clone, Copy)]
struct CaptureProbe {
    address: u32,
    entry_tape: u32,
    expanded_entry: Option<u32>,
    restore_tape: u32,
}

#[derive(Debug, Default, PartialEq, Eq)]
enum ResetShortcutStage {
    Frame,
    #[default]
    Idle,
    Near,
}

#[derive(Debug, Default)]
struct ResetShortcutTrace {
    counts: [usize; 2],
    first: Option<u32>,
    invalid: bool,
    late: bool,
    stage: ResetShortcutStage,
}

impl ResetShortcutTrace {
    fn observe(&mut self, step: &ProfileStepTrace) {
        if !self.late {
            self.late = step.memory_delta.data.is_some_and(|write| {
                (write.address, write.after) == UNIFORM_SEED_PHASE
            });
            return;
        }
        let before = step.before.registers;
        let after = step.after.registers;
        if step.decoded == Some(b'j') {
            let near = self.stage == ResetShortcutStage::Frame
                && (before.data_pointer, after.data_pointer)
                    == (7_174_417, 7_174_469);
            if self.stage == ResetShortcutStage::Near {
                self.observe_shortcut(step);
            }
            self.stage = if near {
                ResetShortcutStage::Near
            } else if after.data_pointer == 7_174_417 {
                ResetShortcutStage::Frame
            } else {
                ResetShortcutStage::Idle
            };
        } else if self.stage != ResetShortcutStage::Near
            || step.decoded != Some(b'o')
        {
            self.stage = ResetShortcutStage::Idle;
        }
    }

    fn observe_shortcut(&mut self, step: &ProfileStepTrace) {
        let before = step.before.registers;
        let after = step.after.registers;
        let (index, landing) = match before.data_pointer {
            7_174_470 => (0usize, 7_174_477),
            7_174_474 => (1usize, 7_174_489),
            _ => return,
        };
        self.invalid |= after.data_pointer != landing
            || before.accumulator != after.accumulator
            || step.memory_delta.data.is_some()
            || step.memory_reads.data.is_none_or(|read| {
                read.address != before.data_pointer
                    || read.value != landing.saturating_sub(1)
            });
        if let Some(count) = self.counts.get_mut(index) {
            *count = count.saturating_add(1);
        }
        let _first = self.first.get_or_insert(before.code_pointer);
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct UniformSeedWitness {
    code: u32,
    expected: u32,
    target: u32,
}

#[derive(Debug, Default)]
struct UniformSeedTrace {
    counts: [usize; 4],
    first: Option<UniformSeedWitness>,
    invalid: bool,
    late: bool,
    pending: Option<(u32, u32)>,
    uniform: Option<u32>,
}

impl UniformSeedTrace {
    fn observe(&mut self, step: &ProfileStepTrace, words: &Words) {
        if !self.late {
            self.late = step.memory_delta.data.is_some_and(|write| {
                (write.address, write.after) == UNIFORM_SEED_PHASE
            });
            return;
        }
        if !matches!(step.decoded, Some(b'p' | b'*')) {
            return;
        }
        let Some(read) = step.memory_reads.data else {
            self.invalid = true;
            return;
        };
        if let Some((code, inverse)) = self.pending.take() {
            self.observe_target(step, words, (code, inverse, read.address));
        }
        let prior = self.uniform.take();
        if step.decoded == Some(b'*') {
            let constant = match read.address {
                7_174_469 => ALL_ONES,
                7_174_471 => 0,
                _ => return,
            };
            self.invalid |= read.value != constant
                || step.after.registers.accumulator != constant
                || step.memory_delta.data.is_some();
            self.uniform = Some(constant);
        } else if let Some((class, constant)) =
            uniform_seed_class(read.address).zip(prior)
            && uniform_preserves_seed(read.value, constant)
        {
            self.observe_seed(
                step,
                (class, constant),
                (read.value, read.address),
            );
        }
    }

    fn observe_seed(
        &mut self,
        step: &ProfileStepTrace,
        (class, constant): (usize, u32),
        (seed, address): (u32, u32),
    ) {
        self.invalid |= step.before.registers.accumulator != constant
            || step.after.registers.accumulator != seed
            || step.after.registers.data_pointer != address.saturating_add(1)
            || step.memory_delta.data.is_some()
            || step
                .memory_delta
                .encryption
                .is_some_and(|write| write.address == address);
        let index = class.saturating_add(usize::from(constant != 0));
        if let Some(count) = self.counts.get_mut(index) {
            *count = count.saturating_add(1);
        } else {
            self.invalid = true;
        }
        self.pending = Some((step.before.registers.code_pointer, seed));
    }

    fn observe_target(
        &mut self,
        step: &ProfileStepTrace,
        words: &Words,
        (code, inverse, target): (u32, u32, u32),
    ) {
        let expected = malbolge::profile_crazy(ALL_ONES, inverse, 15);
        self.invalid |= step.decoded != Some(b'p')
            || step.before.registers.accumulator != inverse
            || step.after.registers.accumulator != expected
            || words.get(&target) != Some(&expected);
        if self.first.is_none() {
            self.first = Some(UniformSeedWitness { code, expected, target });
        }
    }
}

#[derive(Debug, Default)]
struct DenseRootTrace {
    installed: BTreeSet<u32>,
    invalid: bool,
    jumped: BTreeSet<u32>,
    order: Vec<u32>,
}

impl DenseRootTrace {
    fn observe(
        &mut self,
        step: &ProfileStepTrace,
        roots: &BTreeMap<u32, u32>,
        resets: &BTreeSet<u32>,
    ) {
        for write in [step.memory_delta.data, step.memory_delta.encryption]
            .into_iter()
            .flatten()
        {
            self.invalid |= resets.contains(&write.address);
            self.invalid |= self.installed.contains(&write.address);
            if roots.get(&write.address) == Some(&write.after) {
                let _installed: bool = self.installed.insert(write.address);
                self.order.push(write.address);
            }
        }
        if let Some(read) = step
            .memory_reads
            .data
            .filter(|read| resets.contains(&read.address))
        {
            let _jumped: bool = self.jumped.insert(read.address);
            self.invalid |= step.decoded != Some(b'j')
                || read.value != 7_174_416
                || step.after.registers.data_pointer != 7_174_417
                || step.before.registers.accumulator
                    != step.after.registers.accumulator;
        }
    }
}

#[derive(Debug, Default)]
struct EarlyPageTrace {
    installed: [bool; 7],
    invalid: bool,
    local_loads: usize,
    page_jumps: [usize; 7],
    resets: usize,
}

impl EarlyPageTrace {
    fn complete(&self) -> bool {
        !self.invalid
            && self.local_loads != 0
            && self.resets != 0
            && self.installed.iter().all(|installed| *installed)
            && self.page_jumps.iter().all(|count| *count != 0)
    }

    fn observe_local(&mut self, step: &ProfileStepTrace) {
        self.invalid |= [step.memory_delta.data, step.memory_delta.encryption]
            .into_iter()
            .flatten()
            .any(|write| {
                write.address == EARLY_RESET
                    || (self.local_loads != 0
                        && write.address == EARLY_ONES
                        && write.after != ALL_ONES)
            });
        if let Some(read) = step.memory_reads.data {
            if read.address == EARLY_RESET {
                self.resets = self.resets.saturating_add(1);
                self.invalid |= step.decoded != Some(b'j')
                    || read.value != 7_174_416
                    || step.after.registers.data_pointer != 7_174_417;
            }
            if read.address == EARLY_ONES
                && step.decoded == Some(b'*')
                && read.value == ALL_ONES
            {
                self.local_loads = self.local_loads.saturating_add(1);
                self.invalid |= step.after.registers.accumulator != ALL_ONES;
            }
        }
    }

    fn observe_pages(&mut self, step: &ProfileStepTrace) {
        for (((address, value), installed), jumps) in EARLY_PAGES
            .into_iter()
            .zip(&mut self.installed)
            .zip(&mut self.page_jumps)
        {
            if let Some(read) = step
                .memory_reads
                .data
                .filter(|read| read.address == address)
                && *installed
            {
                *jumps = jumps.saturating_add(1);
                self.invalid |= step.decoded != Some(b'j')
                    || read.value != value
                    || step.after.registers.data_pointer
                        != value.saturating_add(1);
            }
            if let Some(write) = step
                .memory_delta
                .data
                .filter(|write| write.address == address)
            {
                self.invalid |= *installed;
                *installed = write.after == value;
            }
        }
    }
}

// Independently observe the original virgin cell, normalization, pointer
// commit, and every subsequent read. The former reset can change roles only
// once, while the target entry must never be read as an early reset.
#[derive(Debug)]
struct ScratchEntryTrace {
    address: u32,
    early_jumps: usize,
    early_landing: Option<u32>,
    invalid: bool,
    landing: u32,
    late_jumps: usize,
    writes: usize,
}

impl ScratchEntryTrace {
    fn complete(&self, early: usize, late: usize) -> bool {
        !self.invalid
            && self.writes == 2
            && self.early_jumps == early
            && self.late_jumps == late
    }

    const fn new(
        address: u32,
        landing: u32,
        early_landing: Option<u32>,
    ) -> Self {
        Self {
            address,
            early_jumps: 0,
            early_landing,
            invalid: false,
            landing,
            late_jumps: 0,
            writes: 0,
        }
    }

    fn observe(&mut self, step: &ProfileStepTrace) {
        if let Some(read) = step
            .memory_reads
            .data
            .filter(|read| read.address == self.address)
        {
            self.observe_read(step, read.value);
        }
        if step
            .memory_delta
            .encryption
            .is_some_and(|write| write.address == self.address)
        {
            self.invalid = true;
        }
        if let Some(write) = step
            .memory_delta
            .data
            .filter(|write| write.address == self.address)
        {
            let expected = match self.writes {
                0 => (7_174_416, ALL_ONES),
                1 => (ALL_ONES, self.landing.saturating_sub(1)),
                _ => {
                    self.invalid = true;
                    return;
                },
            };
            self.invalid |= step.decoded != Some(b'p')
                || (write.before, write.after) != expected
                || step.after.registers.accumulator != expected.1;
            self.writes = self.writes.saturating_add(1);
        }
    }

    fn observe_read(&mut self, step: &ProfileStepTrace, value: u32) {
        if step.decoded == Some(b'p') {
            self.invalid |= match self.writes {
                0 => value != 7_174_416,
                1 => value != ALL_ONES,
                _ => true,
            };
            return;
        }
        let expected = match self.writes {
            0 => {
                self.early_jumps = self.early_jumps.saturating_add(1);
                self.early_landing
            },
            2 => {
                self.late_jumps = self.late_jumps.saturating_add(1);
                Some(self.landing)
            },
            _ => None,
        };
        self.invalid |= step.decoded != Some(b'j')
            || expected != Some(step.after.registers.data_pointer)
            || expected != Some(value.saturating_add(1))
            || step.before.registers.accumulator
                != step.after.registers.accumulator;
    }
}

struct LocalConstantSpec<'words> {
    address: u32,
    constant: u32,
    landing: u32,
    load_after: usize,
    transitions: &'words [(u32, u32)],
}

#[derive(Debug, Default)]
struct LocalConstantTrace {
    invalid: bool,
    jumps: usize,
    loads: usize,
    unchanged_folds: usize,
    writes: usize,
}

impl LocalConstantTrace {
    fn complete(
        &self,
        spec: &LocalConstantSpec<'_>,
        counts: (usize, usize, usize),
    ) -> bool {
        !self.invalid
            && self.writes == spec.transitions.len()
            && (self.loads, self.jumps, self.unchanged_folds) == counts
    }

    fn observe(
        &mut self,
        step: &ProfileStepTrace,
        spec: &LocalConstantSpec<'_>,
    ) {
        self.invalid |= step
            .memory_delta
            .encryption
            .is_some_and(|write| write.address == spec.address);
        if let Some(read) = step
            .memory_reads
            .data
            .filter(|read| read.address == spec.address)
        {
            self.observe_read(step, spec, read.value);
        }
        if let Some(write) = step
            .memory_delta
            .data
            .filter(|write| write.address == spec.address)
        {
            self.invalid |= step.decoded != Some(b'p')
                || spec.transitions.get(self.writes)
                    != Some(&(write.before, write.after))
                || step.after.registers.accumulator != write.after;
            self.writes = self.writes.saturating_add(1);
        }
    }

    fn observe_read(
        &mut self,
        step: &ProfileStepTrace,
        spec: &LocalConstantSpec<'_>,
        value: u32,
    ) {
        match step.decoded {
            Some(b'p') => {
                if let Some(write) = step.memory_delta.data {
                    self.invalid |=
                        write.address != spec.address || write.before != value;
                } else {
                    // The normative delta omits unchanged crazy stores.
                    // Authenticate the exact live value and its result.
                    self.unchanged_folds =
                        self.unchanged_folds.saturating_add(1);
                    self.invalid |= self
                        .writes
                        .checked_sub(1)
                        .and_then(|index| spec.transitions.get(index))
                        .is_none_or(|&(_, current)| current != value)
                        || step.after.registers.accumulator != value;
                }
                self.invalid |= step.after.registers.data_pointer
                    != spec.address.saturating_add(1);
            },
            Some(b'*') => {
                self.loads = self.loads.saturating_add(1);
                self.invalid |= self.writes != spec.load_after
                    || value != spec.constant
                    || step.after.registers.accumulator != spec.constant
                    || step.after.registers.data_pointer
                        != spec.address.saturating_add(1);
            },
            Some(b'j') => {
                self.jumps = self.jumps.saturating_add(1);
                self.invalid |= self.writes != spec.transitions.len()
                    || value.saturating_add(1) != spec.landing
                    || step.after.registers.data_pointer != spec.landing
                    || step.before.registers.accumulator
                        != step.after.registers.accumulator;
            },
            _ => self.invalid = true,
        }
    }
}

// Count committed guest instructions and operand visits, including folds
// which preserve the old word. The emitter's proposed operations are not
// evidence for this census.
#[derive(Debug, Default)]
struct CompactBootCensus {
    hot_walks: usize,
    invalid: bool,
    operations: BTreeMap<u8, usize>,
    run_start: Option<u32>,
    target_visits: BTreeMap<u32, usize>,
    walk_cells: BTreeMap<u32, usize>,
    walk_origins: BTreeMap<u32, usize>,
}

impl CompactBootCensus {
    fn observe(&mut self, step: &ProfileStepTrace, words: &Words) {
        self.invalid |= step.input.is_some() || step.output.is_some();
        self.invalid |= step.result != Ok(malbolge::StepOutcome::Continued);
        let Some(opcode) = step.decoded else {
            self.invalid = true;
            return;
        };
        let count = self.operations.entry(opcode).or_default();
        *count = count.saturating_add(1);
        self.observe_walk(step, opcode);
        if matches!(opcode, b'p' | b'*') {
            let Some(read) = step.memory_reads.data else {
                self.invalid = true;
                return;
            };
            self.invalid |= read.address != step.before.registers.data_pointer;
            if words.contains_key(&read.address) {
                let visits =
                    self.target_visits.entry(read.address).or_default();
                *visits = visits.saturating_add(1);
            }
        }
    }

    fn observe_walk(&mut self, step: &ProfileStepTrace, opcode: u8) {
        let data = step.before.registers.data_pointer;
        if opcode == b'o' {
            let start = *self.run_start.get_or_insert(data);
            let count = self.walk_origins.entry(start).or_default();
            *count = count.saturating_add(1);
            let cell_count = self.walk_cells.entry(data).or_default();
            *cell_count = cell_count.saturating_add(1);
            self.invalid |=
                step.after.registers.data_pointer != data.saturating_add(1);
        } else if let Some(start) = self.run_start.take()
            && (start, data) == (7_174_442, 7_174_449)
        {
            self.hot_walks = self.hot_walks.saturating_add(1);
        }
    }

    fn visit_distribution(&self) -> BTreeMap<usize, usize> {
        let mut distribution = BTreeMap::<usize, usize>::new();
        for &visits in self.target_visits.values() {
            let count = distribution.entry(visits).or_default();
            *count = count.saturating_add(1);
        }
        distribution
    }
}

#[derive(Debug, Default)]
struct OptimizedBootTrace {
    frame_installed: bool,
    frame_reads: usize,
    invalid: bool,
    reset_reads: usize,
}

impl OptimizedBootTrace {
    fn complete(&self) -> bool {
        !self.invalid
            && self.reset_reads != 0
            && self.frame_reads != 0
            && self.frame_installed
    }

    fn observe_frame(&mut self, step: &ProfileStepTrace) {
        const FRAME_ENTRY: u32 = 7_174_421;
        const FRAME_WORD: u32 = 7_174_448;
        if self.frame_installed
            && let Some(read) = step
                .memory_reads
                .data
                .filter(|read| read.address == FRAME_ENTRY)
        {
            self.frame_reads = self.frame_reads.saturating_add(1);
            self.invalid |= step.decoded != Some(b'j')
                || read.value != FRAME_WORD
                || step.after.registers.data_pointer != FRAME_WORD + 1;
        }
        if let Some(write) = step
            .memory_delta
            .data
            .filter(|write| write.address == FRAME_ENTRY)
        {
            self.invalid |= self.frame_installed;
            self.frame_installed = write.after == FRAME_WORD;
        }
    }

    fn observe_reset(&mut self, step: &ProfileStepTrace) {
        const FIRST: u32 = 7_174_428;
        const LAST: u32 = 7_174_438;
        const RESET_WORD: u32 = 7_174_416;
        let local = |address: u32| {
            (FIRST..=LAST).contains(&address) && address.is_multiple_of(2)
        };
        self.invalid |= [step.memory_delta.data, step.memory_delta.encryption]
            .into_iter()
            .flatten()
            .any(|write| local(write.address));
        if let Some(read) =
            step.memory_reads.data.filter(|read| local(read.address))
        {
            self.reset_reads = self.reset_reads.saturating_add(1);
            self.invalid |= step.decoded != Some(b'j')
                || read.value != RESET_WORD
                || step.after.registers.data_pointer != RESET_WORD + 1;
        }
    }
}

#[derive(Debug, Default)]
struct HotPointerTrace {
    installed: [bool; 9],
    invalid: bool,
    jumps: [usize; 9],
    loads: [usize; 2],
}

impl HotPointerTrace {
    fn complete(&self) -> bool {
        !self.invalid
            && self.installed.iter().all(|installed| *installed)
            && self.jumps.iter().all(|count| *count != 0)
            && self.loads.iter().all(|count| *count != 0)
    }

    fn observe_clear_words(&mut self, step: &ProfileStepTrace) {
        if self.installed.last() != Some(&true) {
            return;
        }
        for ((address, value), loads) in
            CLEAR_WORDS.into_iter().zip(&mut self.loads)
        {
            self.invalid |= step
                .memory_delta
                .data
                .is_some_and(|write| write.address == address);
            if let Some(read) = step
                .memory_reads
                .data
                .filter(|read| read.address == address)
            {
                *loads = loads.saturating_add(1);
                self.invalid |= step.decoded != Some(b'*')
                    || read.value != value
                    || step.after.registers.accumulator != value;
            }
        }
    }

    fn observe_pointers(&mut self, step: &ProfileStepTrace) {
        for (((address, value), installed), jumps) in HOT_POINTERS
            .into_iter()
            .zip(&mut self.installed)
            .zip(&mut self.jumps)
        {
            if let Some(read) = step
                .memory_reads
                .data
                .filter(|read| read.address == address)
                && *installed
            {
                *jumps = jumps.saturating_add(1);
                self.invalid |= step.decoded != Some(b'j')
                    || read.value != value
                    || step.after.registers.data_pointer
                        != value.saturating_add(1);
            }
            if let Some(write) = step
                .memory_delta
                .data
                .filter(|write| write.address == address)
            {
                self.invalid |= *installed;
                *installed = write.after == value;
            }
        }
    }
}

// The consecutive physical writes must alternate the final word and its
// inverse. Counting host-proposed stores would not establish that sweep.
#[derive(Debug, Default)]
struct RepeatTrace {
    consecutive: usize,
    invalid: bool,
    last_value: Option<u32>,
    longest: usize,
}

impl RepeatTrace {
    fn observe(&mut self, words: &Words, step: &ProfileStepTrace) {
        let Some(write) = step
            .memory_delta
            .data
            .filter(|write| words.get(&write.address) == Some(&70))
        else {
            self.consecutive = 0;
            self.last_value = None;
            return;
        };
        self.invalid |= step.decoded != Some(b'p')
            || step.after.registers.accumulator != write.after;
        if !matches!(write.after, 70 | 7_174_473) {
            self.consecutive = 0;
            self.last_value = None;
            return;
        }
        if matches!(
            (self.last_value, write.after),
            (Some(70), 7_174_473) | (Some(7_174_473), 70)
        ) {
            self.consecutive = self.consecutive.saturating_add(1);
        } else {
            self.consecutive = 1;
        }
        self.last_value = Some(write.after);
        self.longest = self.longest.max(self.consecutive);
    }
}

#[derive(Debug, Default)]
struct ClusterTrace {
    gapped_pairs: usize,
    invalid: bool,
    last: Option<ClusterWrite>,
    longest: usize,
    run: usize,
}

impl ClusterTrace {
    fn observe(&mut self, words: &Words, step: &ProfileStepTrace) {
        let Some(write) = step.memory_delta.data else {
            if matches!(
                step.decoded,
                Some(b'j' | b'i' | b'*' | b'p' | b'/' | b'<')
            ) {
                self.last = None;
                self.run = 0;
            }
            return;
        };
        let Some(&value) =
            words.get(&write.address).filter(|&&value| value != 70)
        else {
            self.last = None;
            self.run = 0;
            return;
        };
        if step.decoded != Some(b'p') {
            self.last = None;
            self.run = 0;
            return;
        }
        self.invalid |= step.before.registers.data_pointer != write.address
            || step.after.registers.accumulator != write.after;
        let inverse = scalar_repeat_inverse(value);
        if write.after != value && write.after != inverse {
            self.last = None;
            self.run = 0;
            return;
        }
        let code = step.before.registers.code_pointer;
        let continued = self.last.is_some_and(
            |(address, previous_value, after, previous_code)| {
                let gap = write.address.saturating_sub(address);
                previous_value == value
                    && after != write.after
                    && (1..=16).contains(&gap)
                    && code.checked_sub(previous_code) == Some(gap)
            },
        );
        if continued {
            if self.last.is_some_and(|(address, _, _, _)| {
                write.address.saturating_sub(address) > 1
            }) {
                self.gapped_pairs = self.gapped_pairs.saturating_add(1);
            }
            self.run = self.run.saturating_add(1);
        } else {
            self.run = 1;
        }
        self.longest = self.longest.max(self.run);
        self.last = Some((write.address, value, write.after, code));
    }
}

fn scalar_repeat_inverse(mut value: u32) -> u32 {
    let mut inverse = 0u32;
    let mut place = 1u32;
    for _ in 0..15u32 {
        let digit = match value.rem_euclid(3) {
            0 => 1u32,
            1 => 0u32,
            _ => 2u32,
        };
        inverse = inverse.saturating_add(digit.saturating_mul(place));
        place = place.saturating_mul(3);
        value = value.div_euclid(3);
    }
    inverse
}

fn cleanup(
    blocks: &ArithmeticBlocks,
    envelopes: &[Envelope; 8],
    words: &mut Words,
) -> Result<(), BuildError> {
    cleanup_variant(blocks, envelopes, words, false)
}

fn cleanup_variant(
    blocks: &ArithmeticBlocks,
    envelopes: &[Envelope; 8],
    words: &mut Words,
    alternate: bool,
) -> Result<(), BuildError> {
    let [fold0, fold1, fold2, _, _, _, _, _] = *envelopes;
    let fold6 = Envelope::place(words, 8, false, 6)?;
    cleanup_with_extra(blocks, envelopes, words, |route| {
        if alternate {
            blocks.constant(route, ALL_ONES.saturating_add(1))?;
        } else {
            blocks.uniform(route, ALL_ONES)?;
        }
        fold0.call(route, PROJECTION, blocks.pair_jump)?;
        blocks.uniform(route, ALL_TWOS)?;
        fold1.call(route, PROJECTION, blocks.pair_jump)?;
        blocks.constant(route, 1)?;
        fold2.call(route, PROJECTION, blocks.pair_jump)?;
        // Prepare the high lanes for the next low-seed load before the
        // next read. This is also the harmless terminal RIGHT value.
        blocks.constant(route, HALF_MASK.saturating_mul(2))?;
        fold6.call(route, RIGHT, blocks.pair_jump)
    })
}

fn finish(
    blocks: &ArithmeticBlocks,
    envelopes: &[Envelope; 8],
    words: &mut Words,
) -> Result<(), BuildError> {
    finish_with_cleanup(blocks, envelopes, words, cleanup)
}

fn finish_alternate(
    blocks: &ArithmeticBlocks,
    envelopes: &[Envelope; 8],
    words: &mut Words,
) -> Result<(), BuildError> {
    finish_with_cleanup(blocks, envelopes, words, |arithmetic, frame, plan| {
        cleanup_variant(arithmetic, frame, plan, true)
    })
}

fn parity_route(
    blocks: &ArithmeticBlocks,
    words: &mut Words,
    (start, fold, byte): (u32, Envelope, u8),
) -> Result<(), BuildError> {
    let mut route = Route { cursor: start, words };
    fold.call(&mut route, RIGHT, blocks.pair_jump)?;
    blocks.constant(&mut route, parity_inverse(byte))?;
    if route.cursor >= JOIN_ROUTE {
        return Err(LAYOUT);
    }
    select_target(blocks, route.words, route.cursor, JOIN_ROUTE)
}

fn joined_records(
    words: &mut Words,
    blocks: &ArithmeticBlocks,
    input: &InputBlocks,
    high_continuation: u32,
) -> Result<(), BuildError> {
    // Keep the proven high directory and replace the former low/parity
    // record pair with one low load and a parity-specific continuation.
    project_records(words, blocks, input, [0, 0, high_continuation])?;
    for parity in PARITY_RECORDS {
        for offset in 0..3u32 {
            let _: u32 = words.remove(&plus(parity, offset)?).ok_or(LAYOUT)?;
        }
    }
    for nibble in 0..16u8 {
        let low = plus(RECORDS, u32::from(nibble).saturating_mul(5))?;
        let _: u32 = words.remove(&low).ok_or(LAYOUT)?;
        let continuation = if nibble.is_multiple_of(2) {
            EVEN_ROUTE
        } else {
            ODD_ROUTE
        };
        let target = words.get_mut(&plus(low, 3)?).ok_or(LAYOUT)?;
        *target = previous(continuation)?;
        if words.get(&plus(low, 2)?) != Some(&low_seed(nibble)) {
            return Err(LAYOUT);
        }
    }
    for byte in 0..=u8::MAX {
        let low = plus(RECORDS, u32::from(byte & 15).saturating_mul(5))?;
        let entry = words.get_mut(&selector(u32::from(byte))?).ok_or(LAYOUT)?;
        if *entry != previous(low)? {
            return Err(LAYOUT);
        }
        *entry = low;
    }
    *words.get_mut(&selector(ALL_TWOS)?).ok_or(LAYOUT)? = EOF_RECORD;
    for address in [EOF_RECORD, EOF_LANDING, plus(EOF_LANDING, 1)?] {
        let _: u32 = words.remove(&address).ok_or(LAYOUT)?;
    }
    select_target(
        blocks,
        words,
        plus(EOF_RECORD, 1)?,
        super::super::super::OUTPUT_ROUTE,
    )
}

fn packing(
    blocks: &ArithmeticBlocks,
    input: &InputBlocks,
    (envelopes, [fold6, fold7]): EnvelopePair<'_>,
    words: &mut Words,
) -> Result<(), BuildError> {
    packing_variant(blocks, input, (envelopes, [fold6, fold7]), (words, false))
}

fn packing_expanded_capture(
    blocks: &ArithmeticBlocks,
    input: &InputBlocks,
    envelopes: EnvelopePair<'_>,
    words: &mut Words,
) -> Result<(), BuildError> {
    packing_variant(blocks, input, envelopes, (words, true))
}

fn packing_variant(
    blocks: &ArithmeticBlocks,
    input: &InputBlocks,
    (envelopes, [fold6, fold7]): EnvelopePair<'_>,
    (words, expanded_capture): (&mut Words, bool),
) -> Result<(), BuildError> {
    insert(words, CAPTURE, PACK_MASK)?;
    insert(words, PROJECTION, PROJECTION_INITIAL)?;
    let [fold0, fold1, fold2, fold3, fold4, _, _, _] = *envelopes;
    let mut route = Route {
        cursor: plus(INPUT_ROUTE, 1)?,
        words,
    };
    route.call_ready(&input.input, INPUT)?;
    if expanded_capture {
        fold2.call(&mut route, CAPTURE, blocks.pair_jump)?;
    } else {
        route.call_ready(&input.capture, CAPTURE)?;
    }
    blocks.uniform(&mut route, 0)?;
    enter_high(&mut route, blocks, input, CAPTURE)?;
    if route.cursor >= EVEN_ROUTE {
        return Err(LAYOUT);
    }
    parity_route(blocks, route.words, (EVEN_ROUTE, fold3, 0))?;
    parity_route(blocks, route.words, (ODD_ROUTE, fold7, 1))?;

    route.cursor = plus(JOIN_ROUTE, 1)?;
    route.prepare(&input.load, false)?;
    route.prepare(input.high.as_ref().ok_or(LAYOUT)?, false)?;
    fold1.call(&mut route, COUNTER, blocks.pair_jump)?;
    blocks.uniform(&mut route, ALL_TWOS)?;
    fold6.call(&mut route, CAPTURE, blocks.pair_jump)?;
    fold3.call(&mut route, PROJECTION, blocks.pair_jump)?;
    blocks.constant(&mut route, PROJECTION_MASK)?;
    fold4.call(&mut route, PROJECTION, blocks.pair_jump)?;
    blocks.uniform(&mut route, 0)?;
    enter_high(&mut route, blocks, input, PROJECTION)?;
    let continuation = previous(route.cursor)?;
    route.prepare(&input.load, false)?;
    route.prepare(input.high.as_ref().ok_or(LAYOUT)?, false)?;
    fold0.enter(&mut route, RIGHT)?;
    if route.cursor >= EXCEPTION_ROUTE || EXCEPTION_ROUTE >= ROUND {
        return Err(LAYOUT);
    }
    joined_records(route.words, blocks, input, continuation)?;
    fallback(blocks, input, fold7, route.words)
}

fn build(left: u8) -> Result<CompactStream, String> {
    build_with_budget(left, (ANCHORS, super::super::super::super::SEED_PAIRS))
}

fn build_with_budget(
    left: u8,
    (anchors, pairs): (usize, usize),
) -> Result<CompactStream, String> {
    build_with_finish(left, (anchors, pairs), finish)
}

fn build_with_finish(
    left: u8,
    (anchors, pairs): (usize, usize),
    finish_plan: FinishPlan,
) -> Result<CompactStream, String> {
    build_with_initializer(
        left,
        (anchors, pairs),
        finish_plan,
        chunk::initialize_batched_local_chunk_seeds,
    )
}

fn build_with_initializer(
    left: u8,
    (anchors, pairs): (usize, usize),
    finish_plan: FinishPlan,
    initialize: StreamInitializer,
) -> Result<CompactStream, String> {
    build_with_word_mutation(
        left,
        (anchors, pairs),
        (finish_plan, initialize),
        |_| Ok(()),
    )
}

fn build_with_word_mutation(
    left: u8,
    (anchors, pairs): (usize, usize),
    (finish_plan, initialize): (FinishPlan, StreamInitializer),
    mutate: impl FnOnce(&mut Words) -> Result<(), String>,
) -> Result<CompactStream, String> {
    build_with_allocation(
        left,
        (anchors, pairs),
        (
            finish_plan,
            initialize,
            super::super::super::super::route_anchors_bounded,
        ),
        mutate,
    )
}

fn build_with_allocation(
    left: u8,
    (anchors, pairs): (usize, usize),
    (finish_plan, initialize, allocate): (
        FinishPlan,
        StreamInitializer,
        super::super::super::super::StreamAnchorAllocator,
    ),
    mutate: impl FnOnce(&mut Words) -> Result<(), String>,
) -> Result<CompactStream, String> {
    build_with_packing(
        left,
        (anchors, pairs),
        (finish_plan, initialize, allocate, packing),
        mutate,
    )
}

fn build_with_packing(
    left: u8,
    (anchors, pairs): (usize, usize),
    (finish_plan, initialize, allocate, packing_plan): (
        FinishPlan,
        StreamInitializer,
        super::super::super::super::StreamAnchorAllocator,
        super::super::super::PackingPlan,
    ),
    mutate: impl FnOnce(&mut Words) -> Result<(), String>,
) -> Result<CompactStream, String> {
    let blocks = ArithmeticBlocks::new_at(CODE)
        .map_err(|error| format!("arithmetic {error:?}"))?;
    let input = InputBlocks::new_projected()
        .map_err(|error| format!("input {error:?}"))?;
    let (mut words, envelopes, extra) = plan_with_packing_tail(
        left,
        &blocks,
        &input,
        (finish_plan, packing_plan, 9),
    )
    .map_err(|error| format!("joined plan {error:?}"))?;
    *words.get_mut(&RIGHT).ok_or("right lane")? = RIGHT_READY;
    let code =
        terminal(&mut words).map_err(|error| format!("terminal {error:?}"))?;
    mutate(&mut words)?;
    let candidate =
        super::super::super::super::materialize_stream_with_allocation(
            (&blocks, &input),
            (words, &envelopes),
            (anchors, pairs, &code),
            (initialize, allocate),
        )?;
    Ok(CompactStream {
        base: ExpandedStream { candidate, envelopes },
        extra,
    })
}

fn check_stream(
    base: &ProfileMachine,
    trial: &CompactStream,
    (left, bytes): (u8, &[u8]),
) -> Result<(), String> {
    check_stream_variant(base, trial, (left, bytes), ReplayMode::Joined)
}

fn read_steps(bytes: &[u8]) -> Vec<usize> {
    read_steps_variant(bytes, ReplayMode::Joined)
}

#[test]
fn recurrent_bitplane_joined_input_frozen_streams() -> Result<(), String> {
    for (left, steps) in [(0u8, BOOT_STEPS), (193, 234_536)] {
        let trial = build(left)?;
        let base = boot_with_geometry(&trial, (PLANNED_WORDS, steps))?;
        for bytes in [
            &[][..],
            &[0],
            &[1],
            &[15],
            &[16],
            &[255],
            &[1, 0, 128, 254],
            &[5, 0, 129],
        ] {
            check_stream(&base, &trial, (left, bytes))?;
        }
    }
    Ok(())
}

#[test]
fn recurrent_bitplane_joined_input_all_eof_states() -> Result<(), String> {
    let trial = build(0)?;
    let base = boot_with_geometry(&trial, (PLANNED_WORDS, BOOT_STEPS))?;
    for state in 0..=u8::MAX {
        let first = state.wrapping_sub(3);
        let second = (0..=u8::MAX)
            .find(|&byte| {
                let update = if byte.is_multiple_of(2) {
                    3u8.wrapping_add(byte)
                } else {
                    3u8 ^ byte
                };
                update.wrapping_add(3) == state
            })
            .ok_or("unreachable second state")?;
        check_stream(&base, &trial, (0, &[first]))?;
        check_stream(&base, &trial, (0, &[0, second]))?;
    }
    Ok(())
}

#[test]
fn recurrent_bitplane_joined_input_all_edges() -> Result<(), String> {
    let trial = build(0)?;
    let base = boot_with_geometry(&trial, (PLANNED_WORDS, BOOT_STEPS))?;
    let bytes = super::factored_carry::edge_census()?;
    check_stream(&base, &trial, (0, &bytes))
}

#[test]
fn recurrent_bitplane_joined_input_source_io() -> Result<(), String> {
    super::super::check_source_io(
        &build(0)?,
        &[&[], &[0], &[255], &[15, 16], &[1, 0, 128, 254], &[
            5, 0, 129,
        ]],
        (read_steps, EOF_STEPS),
    )
}

#[test]
fn recurrent_bitplane_joined_input_packed_source_state() -> Result<(), String> {
    super::super::check_packed_state(
        &build(0)?,
        &[
            &[],
            &[0],
            &[255],
            &[15, 16],
            &[1, 0, 128, 254],
            &[5, 0, 129],
            &[253, 253],
        ],
        (read_steps, EOF_STEPS),
    )
}

#[test]
fn recurrent_bitplane_joined_input_refuses_wrong_packed_state()
-> Result<(), String> {
    super::super::reject_packed_state(
        &build(0)?,
        &build(193)?,
        (read_steps, EOF_STEPS),
    )
}

fn capture_probe(
    input: &InputBlocks,
    fold2: Envelope,
    expanded: bool,
) -> Result<CaptureProbe, String> {
    let capture_entry_tape = input
        .input
        .preparation(false)
        .map_err(|error| format!("input preparation {error:?}"))?
        .into_iter()
        .fold(INPUT_ROUTE.saturating_add(3), |cursor, jump| {
            cursor.saturating_add(jump.words)
        });
    let (address, restore_tape, expanded_entry) = if expanded {
        (
            fold2.operation,
            capture_entry_tape.saturating_add(3),
            Some(fold2.start),
        )
    } else {
        let end = input
            .capture
            .preparation(false)
            .map_err(|error| format!("capture preparation {error:?}"))?
            .into_iter()
            .fold(capture_entry_tape.saturating_add(2), |cursor, jump| {
                cursor.saturating_add(jump.words)
            });
        (
            input
                .capture
                .operation_site()
                .map_err(|error| format!("capture {error:?}"))?,
            end,
            None,
        )
    };
    Ok(CaptureProbe {
        address,
        entry_tape: capture_entry_tape,
        expanded_entry,
        restore_tape,
    })
}

fn route_probe() -> Result<SourceRecurrentPackedRouteProbe, String> {
    route_probe_variant(false)
}

fn route_probe_variant(
    expanded: bool,
) -> Result<SourceRecurrentPackedRouteProbe, String> {
    let blocks = ArithmeticBlocks::new_at(CODE)
        .map_err(|error| format!("arithmetic {error:?}"))?;
    let input = InputBlocks::new_projected()
        .map_err(|error| format!("input {error:?}"))?;
    let packing_plan = if expanded {
        packing_expanded_capture
    } else {
        packing
    };
    let (words, envelopes, _) =
        plan_with_packing_tail(0, &blocks, &input, (finish, packing_plan, 9))
            .map_err(|error| format!("route plan {error:?}"))?;
    let [_, _, fold2, _, _, _, _, _] = envelopes;
    let capture = capture_probe(&input, fold2, expanded)?;
    route_geometry(
        &blocks,
        &input,
        &words,
        (capture, envelopes.map(|envelope| envelope.operation)),
    )
}

fn route_entry(words: &Words, landing: u32) -> Result<u32, String> {
    words
        .get(&landing)
        .map(|value| value.saturating_add(1))
        .ok_or_else(|| format!("missing route entry at {landing}"))
}

fn route_geometry(
    blocks: &ArithmeticBlocks,
    input: &InputBlocks,
    words: &Words,
    (capture, arithmetic_sites): (CaptureProbe, [u32; 8]),
) -> Result<SourceRecurrentPackedRouteProbe, String> {
    let entry = |landing| route_entry(words, landing);
    let high_continuation = entry(HIGH_RECORDS.saturating_add(3))?;
    Ok(SourceRecurrentPackedRouteProbe {
        arithmetic_sites,
        branch_address: blocks
            .branch
            .operation_site()
            .map_err(|error| format!("branch {error:?}"))?,
        capture_address: capture.address,
        capture_entry_tape: capture.entry_tape,
        capture_restore_tape: capture.restore_tape,
        capture_word: CAPTURE,
        cleanup_entry: *words
            .get(&RIGHT.saturating_add(7))
            .ok_or("cleanup entry")?,
        cleanup_return_tape: entry(RIGHT.saturating_add(33))?,
        cleanup_route: super::super::super::super::CLEANUP_ROUTE,
        constant_fold_address: blocks.pair_fold,
        counter_word: COUNTER,
        eof_entry: entry(super::super::super::OUTPUT_ROUTE)?,
        eof_jump_address: blocks.pair_jump,
        eof_record: EOF_RECORD,
        eof_route: super::super::super::OUTPUT_ROUTE,
        even_entry: entry(EVEN_ROUTE)?,
        even_route: EVEN_ROUTE,
        exception_entry: entry(EXCEPTION_ROUTE)?,
        exception_fold_tape: entry(CAPTURE.saturating_add(39))?
            .checked_sub(2)
            .ok_or("exception fold tape")?,
        exception_record: EXCEPTION_RECORD,
        exception_route: EXCEPTION_ROUTE,
        expanded_capture_entry: capture.expanded_entry,
        finish_route: super::super::super::super::super::super::FINISH,
        high_continuation,
        high_entry: entry(high_continuation)?,
        high_records: HIGH_RECORDS,
        increment_route: super::super::super::super::INCREMENT_ROUTE,
        input_route: INPUT_ROUTE,
        input_word: INPUT,
        load_address: input.load.start,
        low_records: RECORDS,
        odd_entry: entry(ODD_ROUTE)?,
        odd_route: ODD_ROUTE,
        output_address: super::super::OUTPUT_SITE,
        output_constants: super::super::CONSTANTS,
        output_copy_word: super::super::COPY,
        output_entry: super::super::super::super::super::OUTPUT_CODE + 8,
        output_stage_word: super::super::STAGE,
        phase_word: super::super::super::super::PHASE,
        projection_counter_tape: entry(COUNTER.saturating_add(23))?
            .saturating_sub(2),
        projection_join_route: JOIN_ROUTE,
        projection_word: PROJECTION,
        right_word: RIGHT,
        round_return_tape: entry(RIGHT.saturating_add(21))?,
        round_route: ROUND,
        selector_address: input.high.as_ref().ok_or("missing selector")?.start,
        zero_rotate_address: blocks.pair_rotate,
    })
}

fn expected_route(byte: Option<u8>, eof_route: u32) -> ExpectedRoute {
    byte.map_or((u32::MAX, ALL_TWOS, 6, None, None, eof_route), |value| {
        let (arm, landing) = if value.is_multiple_of(2) {
            (4, EVEN_ROUTE)
        } else {
            (3, ODD_ROUTE)
        };
        (
            u32::from(value),
            u32::from(value),
            2,
            Some(11),
            Some(arm),
            landing,
        )
    })
}

fn check_source_route(
    trial: &CompactStream,
    wire: &[u8],
    bytes: &[u8],
) -> Result<(), String> {
    check_source_route_variant(trial, wire, bytes, false)
}

fn check_source_route_variant(
    trial: &CompactStream,
    wire: &[u8],
    bytes: &[u8],
    expanded: bool,
) -> Result<(), String> {
    let intervals: super::super::IoIntervals = if expanded {
        (expanded_capture_read_steps, 152)
    } else {
        (read_steps, EOF_STEPS)
    };
    let (state, incoming) = packed_probe(trial, wire, bytes, intervals)?;
    let route = route_probe_variant(expanded)?;
    let proof = verify_source_recurrent_packed_route(&state, &route).map_err(
        |error| format!("packed route for {} bytes: {error:?}", bytes.len()),
    )?;
    check_packed_receipt(&proof.state, &state, incoming)?;
    if proof.routes.len() != bytes.len().saturating_add(1) {
        return Err("wrong number of joined route receipts".to_owned());
    }
    for (index, (receipt, checkpoint)) in proof
        .routes
        .iter()
        .zip(&proof.state.checkpoints)
        .enumerate()
    {
        let next = proof
            .state
            .io
            .observations
            .get(index.saturating_add(1))
            .ok_or("missing next I/O")?
            .trace_index;
        check_high_receipt(receipt, bytes.get(index).copied(), (next, &route))?;
        check_arithmetic_receipt(
            receipt,
            checkpoint.value,
            bytes
                .get(index)
                .copied()
                .zip(proof.state.checkpoints.get(index.saturating_add(1))),
        )?;
        check_terminal_receipt(
            receipt,
            bytes.get(index).is_none(),
            (checkpoint.value, next),
        )?;
        check_dispatch_receipt(
            receipt,
            (bytes.get(index).copied(), &route),
            (index, next, checkpoint.trace_index),
        )?;
    }
    Ok(())
}

fn check_dispatch_receipt(
    receipt: &SourceRecurrentPackedRouteCheckpoint,
    (byte, route): (Option<u8>, &SourceRecurrentPackedRouteProbe),
    (index, next, trace_index): (usize, usize, usize),
) -> Result<(), String> {
    let (bits, raw, guard, condition, target, landing) =
        expected_route(byte, route.eof_route);
    let entry = byte.map_or(route.eof_entry, |value| {
        if value.is_multiple_of(2) {
            route.even_entry
        } else {
            route.odd_entry
        }
    });
    let directory =
        selector(raw).map_err(|error| format!("selector {error:?}"))?;
    let (entry_steps, restore_steps) = if route.expanded_capture_entry.is_some()
    {
        (19, 27)
    } else {
        (
            2,
            4usize.saturating_add(
                usize::try_from(route.capture_restore_tape.saturating_sub(
                    route.capture_entry_tape.saturating_add(2),
                ))
                .map_err(|error| format!("capture interval {error}"))?,
            ),
        )
    };
    if receipt.signed_bits != bits
        || receipt.input_index != trace_index
        || receipt.source_read
            != if index == 0 {
                1
            } else {
                19
            }
        || receipt.guard_condition != 9
        || receipt.guard_target != guard
        || receipt.parity_condition != condition
        || receipt.parity_target != target
        || receipt.directory_address != directory
        || receipt.landing != landing
        || receipt.entry_target != entry
        || receipt.input_restore_index
            != receipt.input_index.saturating_add(2).saturating_add(
                usize::try_from(
                    route
                        .capture_entry_tape
                        .saturating_sub(route.input_route.saturating_add(3)),
                )
                .map_err(|error| format!("restore interval {error}"))?,
            )
        || receipt.capture_index
            != receipt.input_restore_index.saturating_add(entry_steps)
        || receipt.capture_restore_index
            != receipt.capture_index.saturating_add(restore_steps)
        || receipt.capture_restore_index >= receipt.dispatch_index
        || receipt.entry_index != receipt.dispatch_index.saturating_add(1)
        || receipt.entry_index >= next
    {
        return Err(format!("wrong source route {index}: {receipt:?}"));
    }
    Ok(())
}

fn check_terminal_receipt(
    receipt: &SourceRecurrentPackedRouteCheckpoint,
    eof: bool,
    (byte, output_index): (u8, usize),
) -> Result<(), String> {
    if !eof {
        return if receipt.terminal.is_none() {
            Ok(())
        } else {
            Err("byte has terminal receipt".to_owned())
        };
    }
    let terminal = receipt.terminal.ok_or("missing terminal receipt")?;
    let high = super::super::high_address(byte >> 4u32)
        .map_err(|error| format!("high {error:?}"))?;
    let low = super::super::low_address(byte & 15)
        .map_err(|error| format!("low {error:?}"))?;
    let full = super::super::high_contribution(byte >> 4u32)
        .saturating_add(u32::from(byte & 15));
    if terminal.byte != byte
        || terminal.constant_loads != 7
        || terminal.entry_index != receipt.entry_index.saturating_add(1)
        || terminal.entry_target
            != super::super::super::super::super::OUTPUT_CODE + 8
        || terminal.full_word != full
        || terminal.high_address != high
        || terminal.low_address != low
        || terminal.store_index.saturating_add(1) != output_index
        || terminal.output_index != terminal.entry_index.saturating_add(69)
        || terminal.output_index != output_index
    {
        return Err(format!("wrong terminal receipt: {terminal:?}"));
    }
    Ok(())
}

fn check_arithmetic_receipt(
    receipt: &SourceRecurrentPackedRouteCheckpoint,
    prior: u8,
    next: Option<(u8, &SourceRecurrentPackedCheckpoint)>,
) -> Result<(), String> {
    let Some((byte, state)) = next else {
        return if receipt.arithmetic.is_none()
            && receipt.backedge_index.is_none()
        {
            Ok(())
        } else {
            Err("EOF has arithmetic receipt".to_owned())
        };
    };
    let arithmetic = receipt.arithmetic.ok_or("missing arithmetic receipt")?;
    let next_input = state.trace_index;
    let (arm, rounds) = if byte.is_multiple_of(2) {
        (u32::from(prior).saturating_add(u32::from(byte)), 16u8)
    } else {
        (u32::from(prior ^ byte), 9u8)
    };
    if arithmetic.arm_value != arm
        || arithmetic.rounds != rounds
        || arithmetic.branches != rounds.saturating_add(2)
        || arithmetic.last_branch_index <= arithmetic.result_index
        || arithmetic.last_branch_index >= arithmetic.capture_restore_index
        || arithmetic.effects
            != usize::from(rounds).saturating_mul(7).saturating_add(23)
        || arithmetic.next_state != state.value
        || receipt
            .high_store_index
            .is_none_or(|high| high >= arithmetic.arm_index)
        || arithmetic.arm_index >= arithmetic.result_index
        || arithmetic.result_index != state.write_index
        || arithmetic.result_index >= arithmetic.capture_restore_index
        || arithmetic.capture_restore_index
            >= arithmetic.projection_restore_index
        || arithmetic.projection_restore_index >= arithmetic.frame_ready_index
        || receipt.backedge_index.is_none_or(|backedge| {
            backedge <= arithmetic.frame_ready_index
                || backedge.saturating_add(3) != next_input
        })
    {
        return Err(format!("incorrect arithmetic receipt: {arithmetic:?}"));
    }
    Ok(())
}

fn check_high_receipt(
    receipt: &SourceRecurrentPackedRouteCheckpoint,
    byte: Option<u8>,
    (next, route): (usize, &SourceRecurrentPackedRouteProbe),
) -> Result<(), String> {
    let indices = [
        receipt.low_store_index,
        receipt.counter_store_index,
        receipt.high_load_index,
        receipt.high_dispatch_index,
        receipt.high_entry_index,
        receipt.high_store_index,
    ];
    if let Some(value) = byte {
        let projected = super::projected_address(value)
            .map_err(|error| format!("projected receipt {error:?}"))?;
        let fallback = if super::exception_group(value) {
            Some(
                selector(u32::from(value))
                    .map_err(|error| format!("fallback receipt {error:?}"))?
                    .saturating_add(super::HIGH_TABLE_OFFSET),
            )
        } else {
            None
        };
        if receipt.high_directory != Some(projected)
            || receipt.high_fallback_directory != fallback
            || receipt.high_entry_target != Some(route.high_entry)
            || receipt.exception_entry_target
                != fallback.map(|_| route.exception_entry)
            || receipt.exception_entry_index.is_some() != fallback.is_some()
            || receipt.exception_entry_index.is_some_and(|index| {
                index <= receipt.counter_store_index.unwrap_or(usize::MAX)
                    || index >= receipt.high_load_index.unwrap_or(0)
            })
            || receipt.high_dispatch_index
                != receipt.high_load_index.map(|index| index.saturating_add(1))
            || receipt.high_entry_index
                != receipt
                    .high_dispatch_index
                    .map(|index| index.saturating_add(1))
        {
            return Err(format!("wrong high directory receipt: {receipt:?}"));
        }
        let mut last = receipt.entry_index;
        for index in indices {
            let actual = index.ok_or("missing operand/counter store")?;
            if !(last..next).contains(&actual) || actual == last {
                return Err(format!("unordered high receipt: {receipt:?}"));
            }
            last = actual;
        }
    } else if receipt.high_directory.is_some()
        || receipt.high_fallback_directory.is_some()
        || receipt.high_entry_target.is_some()
        || receipt.exception_entry_index.is_some()
        || receipt.exception_entry_target.is_some()
        || indices.into_iter().any(|index| index.is_some())
    {
        return Err(format!("EOF has a byte receipt: {receipt:?}"));
    }
    Ok(())
}

#[test]
fn recurrent_bitplane_joined_input_source_routes() -> Result<(), String> {
    let trial = build(0)?;
    let wire = checksum_wire()?;
    let census: Vec<u8> = (0..=u8::MAX).collect();
    for bytes in [
        &[][..],
        &[0],
        &[255],
        &[15, 16],
        &[1, 0, 128, 254],
        &[5, 0, 129],
        &[253, 253],
        &census,
    ] {
        check_source_route(&trial, &wire, bytes)?;
    }
    Ok(())
}

#[test]
fn recurrent_bitplane_joined_input_refuses_alternate_restoration()
-> Result<(), String> {
    // The projected quotient has low trit zero, so a 2 instead of a 1
    // in the first cleanup seed preserves its exact output for every byte.
    let profile = malbolge::current_profile();
    for byte in 0..=u8::MAX {
        let word = super::projected_address(byte)
            .map_err(|error| format!("projection {error:?}"))?
            .saturating_sub(1);
        if malbolge::profile_crazy(word, ALL_ONES, profile.word_trits())
            != malbolge::profile_crazy(
                word,
                ALL_ONES.saturating_add(1),
                profile.word_trits(),
            )
        {
            return Err(format!("non-equivalent restoration seed at {byte}"));
        }
    }
    let trial = build_with_finish(0, (80, 32), finish_alternate)?;
    let wire = checksum_wire()?;
    let route = route_probe()?;
    for bytes in [&[0][..], &[15, 16], &[255, 0, 129, 254]] {
        let (mut state, incoming) =
            packed_probe(&trial, &wire, bytes, (read_steps, EOF_STEPS))?;
        state.io.step_budget = 300_000;
        // Actual source-loaded state and I/O still match; only the frozen
        // operation placement must refuse the alternate physical effect.
        let proof = super::super::verify_source_recurrent_packed_state(&state)
            .map_err(|error| format!("alternate state replay: {error:?}"))?;
        check_packed_receipt(&proof, &state, incoming)?;
        if verify_source_recurrent_packed_route(&state, &route)
            != Err(SourceRecurrentIoError::GuestTransitionMismatch)
        {
            return Err("alternate restoration was admitted".to_owned());
        }
    }
    Ok(())
}

#[test]
fn recurrent_bitplane_joined_input_terminal_census() -> Result<(), String> {
    let trial = build(0)?;
    let wire = checksum_wire()?;
    for byte in 0..=u8::MAX {
        check_source_route(&trial, &wire, &[byte.wrapping_sub(3)])?;
    }
    Ok(())
}

#[test]
fn recurrent_bitplane_joined_input_refuses_wrong_terminal_routes()
-> Result<(), String> {
    let trial = build(0)?;
    let wire = checksum_wire()?;
    let (state, _) =
        packed_probe(&trial, &wire, &[253], (read_steps, EOF_STEPS))?;
    let route = route_probe()?;
    for (name, invalid, expected) in [
        (
            "shifted terminal constants",
            SourceRecurrentPackedRouteProbe {
                output_constants: route.output_constants.saturating_add(1),
                ..route
            },
            SourceRecurrentIoError::GuestTransitionMismatch,
        ),
        (
            "aliased terminal constants",
            SourceRecurrentPackedRouteProbe {
                output_constants: route.output_copy_word,
                ..route
            },
            SourceRecurrentIoError::InvalidTransitionBinding,
        ),
        (
            "shifted terminal copy",
            SourceRecurrentPackedRouteProbe {
                output_copy_word: route.output_copy_word.saturating_add(1),
                ..route
            },
            SourceRecurrentIoError::GuestTransitionMismatch,
        ),
        (
            "shifted terminal stage",
            SourceRecurrentPackedRouteProbe {
                output_stage_word: route.output_stage_word.saturating_add(1),
                ..route
            },
            SourceRecurrentIoError::GuestTransitionMismatch,
        ),
        (
            "aliased terminal scratch",
            SourceRecurrentPackedRouteProbe {
                output_copy_word: route.output_stage_word,
                ..route
            },
            SourceRecurrentIoError::InvalidTransitionBinding,
        ),
        (
            "shifted output code",
            SourceRecurrentPackedRouteProbe {
                output_address: route.output_address.saturating_add(1),
                ..route
            },
            SourceRecurrentIoError::InvalidTransitionBinding,
        ),
    ] {
        check_high_refusal(&state, &invalid, expected, name)?;
    }
    Ok(())
}

#[test]
fn recurrent_bitplane_joined_input_refuses_wrong_terminal_entry()
-> Result<(), String> {
    let trial = build(0)?;
    let wire = checksum_wire()?;
    let (state, _) =
        packed_probe(&trial, &wire, &[253], (read_steps, EOF_STEPS))?;
    let route = route_probe()?;
    for (name, invalid, expected) in [
        (
            "shifted terminal entry",
            SourceRecurrentPackedRouteProbe {
                output_entry: route.output_entry.saturating_add(1),
                ..route
            },
            SourceRecurrentIoError::InvalidTransitionBinding,
        ),
        (
            "terminal entry overlaps output",
            SourceRecurrentPackedRouteProbe {
                output_entry: route.output_address,
                ..route
            },
            SourceRecurrentIoError::InvalidTransitionBinding,
        ),
        (
            "terminal entry overlaps branch",
            SourceRecurrentPackedRouteProbe {
                output_entry: route.branch_address,
                ..route
            },
            SourceRecurrentIoError::InvalidTransitionBinding,
        ),
    ] {
        check_high_refusal(&state, &invalid, expected, name)?;
    }
    Ok(())
}

#[test]
fn recurrent_bitplane_joined_input_refuses_wrong_source_routes()
-> Result<(), String> {
    let trial = build(0)?;
    let wire = checksum_wire()?;
    let (state, _) =
        packed_probe(&trial, &wire, &[0, 1], (read_steps, EOF_STEPS))?;
    let route = route_probe()?;
    for (name, invalid, expected) in [
        (
            "swapped parity arms",
            SourceRecurrentPackedRouteProbe {
                even_route: route.odd_route,
                odd_route: route.even_route,
                ..route
            },
            SourceRecurrentIoError::GuestTransitionMismatch,
        ),
        (
            "incorrect EOF route",
            SourceRecurrentPackedRouteProbe {
                eof_route: route.eof_route.saturating_add(1),
                ..route
            },
            SourceRecurrentIoError::GuestTransitionMismatch,
        ),
        (
            "incorrect capture",
            SourceRecurrentPackedRouteProbe {
                capture_word: route.capture_word.saturating_add(1),
                ..route
            },
            SourceRecurrentIoError::GuestGuardMismatch,
        ),
        (
            "shifted low record",
            SourceRecurrentPackedRouteProbe {
                low_records: route.low_records.saturating_add(5),
                ..route
            },
            SourceRecurrentIoError::GuestTransitionMismatch,
        ),
    ] {
        let actual = verify_source_recurrent_packed_route(&state, &invalid);
        if actual != Err(expected) {
            return Err(format!("wrong route refusal {name}: {actual:?}"));
        }
    }
    reject_aliased_routes(&state, &route)?;
    Ok(())
}

#[test]
fn recurrent_bitplane_joined_input_refuses_wrong_cleanup_geometry()
-> Result<(), String> {
    let trial = build(0)?;
    let wire = checksum_wire()?;
    let (state, _) = packed_probe(&trial, &wire, &[], (read_steps, EOF_STEPS))?;
    let route = route_probe()?;
    for (name, invalid, expected) in [
        (
            "shifted cleanup entry",
            SourceRecurrentPackedRouteProbe {
                cleanup_entry: route.cleanup_entry.saturating_add(1),
                ..route
            },
            SourceRecurrentIoError::GuestTransitionMismatch,
        ),
        (
            "shifted cleanup tape",
            SourceRecurrentPackedRouteProbe {
                cleanup_return_tape: route
                    .cleanup_return_tape
                    .saturating_add(1),
                ..route
            },
            SourceRecurrentIoError::InvalidTransitionBinding,
        ),
        (
            "cleanup code aliases frame",
            SourceRecurrentPackedRouteProbe {
                cleanup_entry: route.right_word,
                ..route
            },
            SourceRecurrentIoError::InvalidTransitionBinding,
        ),
        (
            "cleanup tape aliases terminal scratch",
            SourceRecurrentPackedRouteProbe {
                cleanup_return_tape: route.output_stage_word,
                ..route
            },
            SourceRecurrentIoError::InvalidTransitionBinding,
        ),
    ] {
        check_high_refusal(&state, &invalid, expected, name)?;
    }
    Ok(())
}

#[test]
fn recurrent_bitplane_joined_input_refuses_wrong_high_routes()
-> Result<(), String> {
    let trial = build(0)?;
    let wire = checksum_wire()?;
    let (state, _) =
        packed_probe(&trial, &wire, &[15, 16, 31], (read_steps, EOF_STEPS))?;
    let route = route_probe()?;
    for (name, invalid, expected) in [
        (
            "shifted projection",
            SourceRecurrentPackedRouteProbe {
                projection_word: route.projection_word.saturating_add(1),
                ..route
            },
            SourceRecurrentIoError::GuestTransitionMismatch,
        ),
        (
            "shifted counter",
            SourceRecurrentPackedRouteProbe {
                counter_word: route.counter_word.saturating_add(1),
                ..route
            },
            SourceRecurrentIoError::GuestTransitionMismatch,
        ),
        (
            "shifted right word",
            SourceRecurrentPackedRouteProbe {
                right_word: route.right_word.saturating_add(1),
                ..route
            },
            SourceRecurrentIoError::GuestTransitionMismatch,
        ),
        (
            "shifted high record",
            SourceRecurrentPackedRouteProbe {
                high_records: route.high_records.saturating_add(5),
                ..route
            },
            SourceRecurrentIoError::GuestTransitionMismatch,
        ),
        (
            "shifted exception record",
            SourceRecurrentPackedRouteProbe {
                exception_record: route.exception_record.saturating_add(4),
                ..route
            },
            SourceRecurrentIoError::GuestTransitionMismatch,
        ),
        (
            "shifted exception route",
            SourceRecurrentPackedRouteProbe {
                exception_route: route.exception_route.saturating_add(1),
                ..route
            },
            SourceRecurrentIoError::GuestTransitionMismatch,
        ),
    ] {
        check_high_refusal(&state, &invalid, expected, name)?;
    }
    reject_high_aliases(&state, &route)
}

fn check_high_refusal(
    state: &super::super::SourceRecurrentPackedProbe<'_>,
    invalid: &SourceRecurrentPackedRouteProbe,
    expected: SourceRecurrentIoError,
    name: &str,
) -> Result<(), String> {
    let actual = verify_source_recurrent_packed_route(state, invalid);
    if actual != Err(expected) {
        return Err(format!("wrong high refusal {name}: {actual:?}"));
    }
    Ok(())
}

fn reject_high_aliases(
    state: &super::super::SourceRecurrentPackedProbe<'_>,
    route: &SourceRecurrentPackedRouteProbe,
) -> Result<(), String> {
    for (name, invalid, expected) in [
        (
            "shifted high continuation",
            SourceRecurrentPackedRouteProbe {
                high_continuation: route.high_continuation.saturating_add(1),
                ..*route
            },
            SourceRecurrentIoError::GuestTransitionMismatch,
        ),
        (
            "shifted phase word",
            SourceRecurrentPackedRouteProbe {
                phase_word: route.phase_word.saturating_add(1),
                ..*route
            },
            SourceRecurrentIoError::GuestTransitionMismatch,
        ),
        (
            "aliased phase and counter",
            SourceRecurrentPackedRouteProbe {
                phase_word: route.counter_word,
                ..*route
            },
            SourceRecurrentIoError::InvalidTransitionBinding,
        ),
        (
            "aliased low and high records",
            SourceRecurrentPackedRouteProbe {
                high_records: route.low_records,
                ..*route
            },
            SourceRecurrentIoError::InvalidTransitionBinding,
        ),
        (
            "aliased projection and right",
            SourceRecurrentPackedRouteProbe {
                projection_word: route.right_word,
                ..*route
            },
            SourceRecurrentIoError::InvalidTransitionBinding,
        ),
    ] {
        let actual = verify_source_recurrent_packed_route(state, &invalid);
        if actual != Err(expected) {
            return Err(format!("wrong high refusal {name}: {actual:?}"));
        }
    }
    Ok(())
}

fn reject_aliased_routes(
    state: &super::super::SourceRecurrentPackedProbe<'_>,
    route: &SourceRecurrentPackedRouteProbe,
) -> Result<(), String> {
    for (name, invalid, expected) in [
        (
            "aliased branch",
            SourceRecurrentPackedRouteProbe {
                odd_route: route.even_route,
                ..*route
            },
            SourceRecurrentIoError::InvalidTransitionBinding,
        ),
        (
            "aliased state",
            SourceRecurrentPackedRouteProbe {
                capture_word: state.word_address,
                ..*route
            },
            SourceRecurrentIoError::InvalidTransitionBinding,
        ),
    ] {
        let actual = verify_source_recurrent_packed_route(state, &invalid);
        if actual != Err(expected) {
            return Err(format!("wrong route refusal {name}: {actual:?}"));
        }
    }
    Ok(())
}

#[test]
fn recurrent_bitplane_joined_input_bootstrap_budget_experiment()
-> Result<(), String> {
    // The joined directory changed the seed frequency and target geometry.
    // Re-measure without changing the program or the publication bound.
    let mut results = Vec::new();
    let mut refusals = 0usize;
    for anchors in [48, 80, 100, 128, 160, 192, 224] {
        for pairs in [16, 24, 32, 40, 48, 56, 64, 80, 96, 112] {
            match build_with_budget(0, (anchors, pairs)) {
                Ok(trial) => results.push((
                    trial.base.candidate.boot_steps,
                    anchors,
                    pairs,
                )),
                Err(error)
                    if [96, 112].contains(&pairs)
                        && error == "initialize at 203: NoLoadableZero" =>
                {
                    refusals = refusals.saturating_add(1);
                },
                Err(error) => {
                    return Err(format!("budget {anchors}/{pairs}: {error}"));
                },
            }
        }
    }
    results.sort_unstable();
    let (steps, anchors, pairs) =
        results.first().copied().ok_or("empty joined budget grid")?;
    if results.len() != 56
        || refusals != 14
        || (steps, anchors, pairs) != (231_779, 80, 32)
    {
        return Err(format!(
            "joined grid changed: {results:?}; {refusals} refusals"
        ));
    }
    check_budget_winner((anchors, pairs), steps)?;
    Ok(())
}

fn check_budget_winner(
    budget: (usize, usize),
    steps: usize,
) -> Result<(), String> {
    let wire = checksum_wire()?;
    for (left, expected) in [(0u8, steps), (193, 232_091)] {
        let trial = build_with_budget(left, budget)?;
        let base = boot_with_geometry(&trial, (PLANNED_WORDS, expected))?;
        for bytes in [&[][..], &[0], &[255], &[15, 16], &[1, 0, 128, 254], &[
            5, 0, 129,
        ]] {
            check_stream(&base, &trial, (left, bytes))?;
            if left == 0 {
                check_source_route(&trial, &wire, bytes)?;
            }
        }
        if left == 0 {
            let census: Vec<u8> = (0..=u8::MAX).collect();
            check_source_route(&trial, &wire, &census)?;
        }
    }
    Ok(())
}

#[test]
fn recurrent_bitplane_joined_input_shortcut_bootstrap() -> Result<(), String> {
    let wire = checksum_wire()?;
    for (left, expected) in [(0u8, 224_462), (193, 224_649)] {
        let trial = build_with_initializer(
            left,
            (80, 32),
            finish,
            chunk::initialize_shortcut_chunk_seeds,
        )?;
        let base = boot_with_geometry(&trial, (PLANNED_WORDS, expected))?;
        for (address, expected_word) in chunk::shortcut_words() {
            let actual = base
                .memory_word(address)
                .map_err(|error| error.to_string())?;
            if actual != expected_word {
                return Err(format!(
                    "shortcut word {address}: {actual} != {expected_word}"
                ));
            }
        }
        for bytes in [&[][..], &[0], &[255], &[15, 16], &[1, 0, 128, 254], &[
            5, 0, 129,
        ]] {
            check_stream(&base, &trial, (left, bytes))?;
            if left == 0 {
                check_source_route(&trial, &wire, bytes)?;
            }
        }
        if left == 0 {
            let census: Vec<u8> = (0..=u8::MAX).collect();
            check_source_route(&trial, &wire, &census)?;
        }
    }
    Ok(())
}

#[test]
fn recurrent_bitplane_joined_input_shortlist_bootstrap() -> Result<(), String> {
    let wire = checksum_wire()?;
    for (left, expected) in [(0u8, 219_881), (193, 220_019)] {
        let trial = build_with_initializer(
            left,
            (80, 32),
            finish,
            chunk::initialize_shortlist_chunk_seeds,
        )?;
        let base = boot_with_geometry(&trial, (PLANNED_WORDS, expected))?;
        for (address, expected_word) in chunk::shortcut_words() {
            let actual = base
                .memory_word(address)
                .map_err(|error| error.to_string())?;
            if actual != expected_word {
                return Err(format!(
                    "shortlist control {address}: {actual} != {expected_word}"
                ));
            }
        }
        for bytes in [&[][..], &[0], &[255], &[15, 16], &[1, 0, 128, 254], &[
            5, 0, 129,
        ]] {
            check_stream(&base, &trial, (left, bytes))?;
            if left == 0 {
                check_source_route(&trial, &wire, bytes)?;
            }
        }
        if left == 0 {
            let census: Vec<u8> = (0..=u8::MAX).collect();
            check_source_route(&trial, &wire, &census)?;
        }
    }
    Ok(())
}

#[test]
fn recurrent_bitplane_joined_input_ranked_shortcut_bootstrap()
-> Result<(), String> {
    for (left, expected) in [(0u8, 224_040), (193, 224_219)] {
        let trial = build_with_initializer(
            left,
            (80, 32),
            finish,
            chunk::initialize_ranked_shortcut_chunk_seeds,
        )?;
        let base = boot_with_geometry(&trial, (PLANNED_WORDS, expected))?;
        check_stream(&base, &trial, (left, &[0, 255, 15, 16]))?;
    }
    Ok(())
}

#[test]
fn recurrent_bitplane_joined_input_refuses_unvisited_directory_corruption()
-> Result<(), String> {
    // Empty input does not visit any byte record or nonzero terminal nibble.
    // Materialize each erroneous word in genuine Malbolge source, rather
    // than changing the trace or the verifier's proposed geometry.
    let wire = checksum_wire()?;
    let route = route_probe()?;
    let raw = selector(200).map_err(|error| format!("raw: {error:?}"))?;
    let projected = super::projected_address(200)
        .map_err(|error| format!("quotient: {error:?}"))?;
    let fallback = selector(15)
        .map_err(|error| format!("fallback: {error:?}"))?
        .saturating_add(super::HIGH_TABLE_OFFSET);
    let terminal_high = super::super::high_address(1)
        .map_err(|error| format!("terminal high: {error:?}"))?;
    let terminal_low = super::super::low_address(1)
        .map_err(|error| format!("terminal low: {error:?}"))?;
    check_corrupted_words(&wire, &route, &[
        ("raw directory", raw),
        ("quotient directory", projected),
        ("exact fallback", fallback),
        ("low record seed", RECORDS.saturating_add(2)),
        ("high record seed", HIGH_RECORDS.saturating_add(2)),
        ("high record continuation", HIGH_RECORDS.saturating_add(3)),
        ("terminal high seed", terminal_high),
        ("terminal low continuation", terminal_low.saturating_add(1)),
        ("even indirect entry", route.even_route),
        ("odd indirect entry", route.odd_route),
        ("exception indirect entry", route.exception_route),
        ("high indirect entry", route.high_continuation),
    ])
}

fn check_corrupted_words(
    wire: &[u8],
    route: &SourceRecurrentPackedRouteProbe,
    corruptions: &[(&str, u32)],
) -> Result<(), String> {
    for &(name, address) in corruptions {
        let trial = build_with_word_mutation(
            0,
            (80, 32),
            (finish, chunk::initialize_shortcut_chunk_seeds),
            |words| {
                let value = words
                    .get_mut(&address)
                    .ok_or_else(|| format!("missing {name} at {address}"))?;
                *value = value.saturating_add(1);
                Ok(())
            },
        )?;
        let (state, incoming) =
            packed_probe(&trial, wire, &[], (read_steps, EOF_STEPS))?;
        let proof = super::super::verify_source_recurrent_packed_state(&state)
            .map_err(|error| format!("{name}: state replay {error:?}"))?;
        check_packed_receipt(&proof, &state, incoming)?;
        check_high_refusal(
            &state,
            route,
            SourceRecurrentIoError::GuestTransitionMismatch,
            name,
        )?;
    }
    Ok(())
}

#[test]
fn recurrent_bitplane_joined_input_refuses_unvisited_cleanup_tape()
-> Result<(), String> {
    let wire = checksum_wire()?;
    let route = route_probe()?;
    check_corrupted_words(&wire, &route, &[
        ("cleanup envelope restore", RIGHT.saturating_add(7)),
        ("cleanup paired jump", RIGHT.saturating_add(32)),
        ("cleanup return word", RIGHT.saturating_add(33)),
        ("cleanup paired restore", route.cleanup_return_tape),
        (
            "cleanup backedge entry",
            route.cleanup_return_tape.saturating_add(1),
        ),
        (
            "cleanup backedge target",
            route.cleanup_return_tape.saturating_add(2),
        ),
    ])
}

#[test]
fn recurrent_bitplane_joined_input_refuses_wrong_indirect_targets()
-> Result<(), String> {
    let trial = build(0)?;
    let wire = checksum_wire()?;
    let (state, _) = packed_probe(&trial, &wire, &[], (read_steps, EOF_STEPS))?;
    let route = route_probe()?;
    for (name, invalid) in [
        ("wrong EOF code target", SourceRecurrentPackedRouteProbe {
            eof_entry: route.eof_entry.saturating_add(1),
            ..route
        }),
        ("wrong odd code target", SourceRecurrentPackedRouteProbe {
            odd_entry: route.odd_entry.saturating_add(1),
            ..route
        }),
        (
            "wrong exception code target",
            SourceRecurrentPackedRouteProbe {
                exception_entry: route.exception_entry.saturating_add(1),
                ..route
            },
        ),
        (
            "wrong fallback fold tape",
            SourceRecurrentPackedRouteProbe {
                exception_fold_tape: route
                    .exception_fold_tape
                    .saturating_add(1),
                ..route
            },
        ),
        ("wrong high code target", SourceRecurrentPackedRouteProbe {
            high_entry: route.high_entry.saturating_add(1),
            ..route
        }),
    ] {
        check_high_refusal(
            &state,
            &invalid,
            SourceRecurrentIoError::GuestTransitionMismatch,
            name,
        )?;
    }
    check_invalid_indirect_targets(&state, &route)
}

fn check_invalid_indirect_targets(
    state: &super::super::SourceRecurrentPackedProbe<'_>,
    route: &SourceRecurrentPackedRouteProbe,
) -> Result<(), String> {
    let directory =
        selector(0).map_err(|error| format!("selector {error:?}"))?;
    for (name, invalid) in [
        ("zero code target", SourceRecurrentPackedRouteProbe {
            even_entry: 0,
            ..*route
        }),
        ("wrong even code target", SourceRecurrentPackedRouteProbe {
            even_entry: route.even_entry.saturating_add(1),
            ..*route
        }),
        ("aliased odd fold code", SourceRecurrentPackedRouteProbe {
            odd_entry: route.even_entry,
            ..*route
        }),
        (
            "aliased fallback fold tape",
            SourceRecurrentPackedRouteProbe {
                exception_fold_tape: route.exception_route,
                ..*route
            },
        ),
        ("frame code target", SourceRecurrentPackedRouteProbe {
            high_entry: route.right_word,
            ..*route
        }),
        (
            "sealed directory code target",
            SourceRecurrentPackedRouteProbe {
                odd_entry: directory,
                ..*route
            },
        ),
        (
            "out-of-domain code target",
            SourceRecurrentPackedRouteProbe {
                exception_entry: ALL_TWOS.saturating_add(1),
                ..*route
            },
        ),
    ] {
        check_high_refusal(
            state,
            &invalid,
            SourceRecurrentIoError::InvalidTransitionBinding,
            name,
        )?;
    }
    Ok(())
}

#[test]
fn recurrent_bitplane_joined_input_refuses_unvisited_arithmetic_directory()
-> Result<(), String> {
    let wire = checksum_wire()?;
    let route = route_probe()?;
    let counter_landing =
        ALL_TWOS.saturating_sub(3u32.pow(9)).saturating_add(1);
    let phase_landing = ALL_TWOS.saturating_sub(3u32.pow(12)).saturating_add(1);
    check_corrupted_words(&wire, &route, &[
        ("round indirect entry", counter_landing),
        ("round data destination", counter_landing.saturating_add(1)),
        ("phase indirect entry", phase_landing),
        ("phase data destination", phase_landing.saturating_add(1)),
        ("round continuation", route.round_route),
        ("finish continuation", route.finish_route),
        ("increment continuation", route.increment_route),
        ("cleanup continuation", route.cleanup_route),
    ])
}

#[test]
fn recurrent_bitplane_joined_input_refuses_unvisited_round_return()
-> Result<(), String> {
    let wire = checksum_wire()?;
    let route = route_probe()?;
    check_corrupted_words(&wire, &route, &[
        ("round fold restore", RIGHT.saturating_add(1)),
        ("round fold paired jump", RIGHT.saturating_add(20)),
        ("round fold return word", RIGHT.saturating_add(21)),
        ("round return tape", route.round_return_tape),
    ])
}

#[test]
fn recurrent_bitplane_joined_input_refuses_unvisited_parity_tape()
-> Result<(), String> {
    let wire = checksum_wire()?;
    let route = route_probe()?;
    check_corrupted_words(&wire, &route, &[
        ("even entry operand", route.even_route.saturating_add(1)),
        ("even restore entry", RIGHT.saturating_add(4)),
        ("even paired jump", RIGHT.saturating_add(26)),
        ("even return word", RIGHT.saturating_add(27)),
        ("even return tape", route.even_route.saturating_add(2)),
        ("odd entry operand", route.odd_route.saturating_add(1)),
        ("odd restore entry", RIGHT.saturating_add(10)),
        ("odd paired jump", RIGHT.saturating_add(38)),
        ("odd return word", RIGHT.saturating_add(39)),
        ("odd return tape", route.odd_route.saturating_add(2)),
        ("fallback call entry", route.exception_fold_tape),
        (
            "fallback call operand",
            route.exception_fold_tape.saturating_add(1),
        ),
        (
            "fallback return tape",
            route.exception_fold_tape.saturating_add(2),
        ),
        ("fallback restore entry", CAPTURE.saturating_add(10)),
        ("fallback paired jump", CAPTURE.saturating_add(38)),
        ("fallback return word", CAPTURE.saturating_add(39)),
    ])
}

#[test]
fn recurrent_bitplane_joined_input_refuses_unvisited_projection_tape()
-> Result<(), String> {
    let wire = checksum_wire()?;
    let route = route_probe()?;
    check_corrupted_words(&wire, &route, &[
        ("counter fold restore", COUNTER.saturating_add(2)),
        ("capture read fold restore", CAPTURE.saturating_add(7)),
        ("projection copy fold restore", PROJECTION.saturating_add(4)),
        ("projection mask fold restore", PROJECTION.saturating_add(5)),
    ])
}

#[test]
fn recurrent_bitplane_joined_input_refuses_unvisited_projection_constants()
-> Result<(), String> {
    let wire = checksum_wire()?;
    let route = route_probe()?;
    let counter = route.projection_counter_tape;
    let fallback = route.exception_fold_tape;
    check_corrupted_words(&wire, &route, &[
        ("even parity constant", route.even_route.saturating_add(10)),
        ("odd parity constant", route.odd_route.saturating_add(10)),
        ("capture uniform seed", counter.saturating_add(4)),
        ("projection mask initial seed", counter.saturating_add(13)),
        ("projection mask prefix", counter.saturating_add(16)),
        ("projection mask constant", counter.saturating_add(19)),
        ("projection selector zero", counter.saturating_add(25)),
        ("fallback initial seed", fallback.saturating_sub(8)),
        ("fallback prefix seed", fallback.saturating_sub(5)),
        ("fallback constant", fallback.saturating_sub(2)),
        ("fallback selector zero", fallback.saturating_add(4)),
    ])
}

#[test]
fn recurrent_bitplane_joined_input_refuses_unvisited_selector_transfers()
-> Result<(), String> {
    let wire = checksum_wire()?;
    let route = route_probe()?;
    let counter = route.projection_counter_tape;
    let fallback = route.exception_fold_tape;
    check_corrupted_words(&wire, &route, &[
        ("projection transfer entry", counter.saturating_add(27)),
        ("projection transfer target", counter.saturating_add(28)),
        ("projection transfer return", PROJECTION.saturating_sub(2)),
        ("projection selector entry", PROJECTION.saturating_sub(1)),
        ("fallback transfer entry", fallback.saturating_add(6)),
        ("fallback transfer target", fallback.saturating_add(7)),
    ])
}

#[test]
fn recurrent_bitplane_joined_input_refuses_unvisited_access_restorations()
-> Result<(), String> {
    let wire = checksum_wire()?;
    let route = route_probe()?;
    let input = InputBlocks::new_projected()
        .map_err(|error| format!("input {error:?}"))?;
    let load = input
        .load
        .preparation(false)
        .map_err(|error| format!("load restoration {error:?}"))?;
    let load_width = load.iter().map(|jump| jump.words).sum::<u32>();
    let selector_width = input
        .high
        .as_ref()
        .ok_or("missing selector")?
        .preparation(false)
        .map_err(|error| format!("selector restoration {error:?}"))?
        .iter()
        .map(|jump| jump.words)
        .sum::<u32>();
    let high_fold = route
        .high_continuation
        .saturating_add(load_width)
        .saturating_add(selector_width);
    check_corrupted_words(&wire, &route, &[
        ("joined load restoration", JOIN_ROUTE.saturating_add(1)),
        (
            "joined selector restoration",
            JOIN_ROUTE.saturating_add(1).saturating_add(load_width),
        ),
        (
            "high selector restoration",
            route.high_continuation.saturating_add(load_width),
        ),
        (
            "exception selector restoration",
            EXCEPTION_ROUTE.saturating_add(1),
        ),
        ("high shared fold entry", high_fold),
        ("high shared fold operand", high_fold.saturating_add(1)),
    ])
}

#[test]
fn recurrent_bitplane_joined_input_refuses_unvisited_parity_join()
-> Result<(), String> {
    let wire = checksum_wire()?;
    let route = route_probe()?;
    check_corrupted_words(&wire, &route, &[
        ("even join entry", EVEN_ROUTE.saturating_add(12)),
        ("even join destination", EVEN_ROUTE.saturating_add(13)),
        ("odd join entry", ODD_ROUTE.saturating_add(12)),
        ("odd join destination", ODD_ROUTE.saturating_add(13)),
        ("shared join entry", JOIN_ROUTE),
    ])
}

#[test]
fn recurrent_bitplane_joined_input_refuses_unvisited_arithmetic_constants()
-> Result<(), String> {
    let wire = checksum_wire()?;
    let route = route_probe()?;
    let branch_width = route
        .round_return_tape
        .saturating_sub(route.round_route)
        .saturating_sub(6);
    let increment = route
        .increment_route
        .saturating_add(1)
        .saturating_add(branch_width);
    let cleanup = route
        .cleanup_route
        .saturating_add(1)
        .saturating_add(branch_width);
    check_corrupted_words(&wire, &route, &[
        (
            "round uniform seed",
            route.round_return_tape.saturating_sub(4),
        ),
        ("finish initial seed", route.finish_route.saturating_add(2)),
        ("finish prefix seed", route.finish_route.saturating_add(5)),
        ("finish mask seed", route.finish_route.saturating_add(8)),
        ("round zero seed", route.round_return_tape.saturating_add(8)),
        ("increment prefix seed", increment.saturating_add(4)),
        ("increment restart seed", increment.saturating_add(19)),
        ("cleanup phase seed", cleanup.saturating_add(7)),
        ("cleanup capture prefix", cleanup.saturating_add(34)),
        ("cleanup projection seed", cleanup.saturating_add(61)),
        ("cleanup right seed", cleanup.saturating_add(73)),
        ("finish paired entry", route.finish_route.saturating_add(4)),
        ("increment paired return", increment.saturating_add(8)),
    ])
}

#[test]
fn recurrent_bitplane_joined_input_refuses_unvisited_arithmetic_calls()
-> Result<(), String> {
    let wire = checksum_wire()?;
    let route = route_probe()?;
    let finish = route.finish_route.saturating_add(1);
    let round = route.round_return_tape.saturating_sub(5);
    let cleanup = route.cleanup_return_tape.saturating_sub(77);
    check_corrupted_words(&wire, &route, &[
        ("round left call", round.saturating_add(6)),
        ("round right operand", round.saturating_add(10)),
        ("finish fold return", finish.saturating_add(11)),
        ("cleanup projection call", cleanup.saturating_add(63)),
        ("cleanup projection relocation", cleanup.saturating_add(64)),
        ("projection fold return", PROJECTION.saturating_add(25)),
        ("left fold restore", super::super::LEFT.saturating_add(1)),
    ])
}

#[test]
fn recurrent_bitplane_joined_input_refuses_unvisited_branch_tapes()
-> Result<(), String> {
    let wire = checksum_wire()?;
    let route = route_probe()?;
    let round = route.round_return_tape.saturating_sub(5);
    let finish = route.finish_route.saturating_add(1);
    let width = round.saturating_sub(route.round_route.saturating_add(1));
    check_corrupted_words(&wire, &route, &[
        ("round branch entry", round.saturating_add(24)),
        ("round branch operand", round.saturating_add(25)),
        (
            "phase branch entry",
            finish.saturating_add(36).saturating_add(width),
        ),
        (
            "round branch preparation",
            route.round_route.saturating_add(1),
        ),
        (
            "increment branch preparation",
            route.increment_route.saturating_add(1),
        ),
        (
            "cleanup branch preparation",
            route.cleanup_route.saturating_add(1),
        ),
        ("finish branch preparation", finish.saturating_add(33)),
    ])
}

#[test]
fn recurrent_bitplane_joined_input_refuses_unvisited_arithmetic_code()
-> Result<(), String> {
    let wire = checksum_wire()?;
    let route = route_probe()?;
    let [first, second, _, _, _, _, rotate, count] = route.arithmetic_sites;
    check_corrupted_words(&wire, &route, &[
        ("first fold entry", first.saturating_sub(18)),
        ("second fold operation", second),
        ("right rotate operation", rotate),
        ("counter rotate return", count.saturating_add(1)),
        ("odd fold entry", route.odd_entry),
        ("odd fold operation", route.odd_entry.saturating_add(18)),
        ("odd fold return", route.odd_entry.saturating_add(28)),
    ])
}

#[test]
fn recurrent_bitplane_joined_input_refuses_aliased_arithmetic_code()
-> Result<(), String> {
    let trial = build(0)?;
    let wire = checksum_wire()?;
    let (state, _) = packed_probe(&trial, &wire, &[], (read_steps, EOF_STEPS))?;
    let route = route_probe()?;
    let [_, second, third, fourth, fifth, sixth, rotate, count] =
        route.arithmetic_sites;
    for (name, first) in [
        ("aliased fold", second),
        ("frame as fold", route.right_word),
        ("source as fold", route.branch_address),
        ("out-of-domain fold", ALL_TWOS.saturating_add(1)),
    ] {
        let invalid = SourceRecurrentPackedRouteProbe {
            arithmetic_sites: [
                first, second, third, fourth, fifth, sixth, rotate, count,
            ],
            ..route
        };
        check_high_refusal(
            &state,
            &invalid,
            SourceRecurrentIoError::InvalidTransitionBinding,
            name,
        )?;
    }
    Ok(())
}

#[test]
fn recurrent_bitplane_joined_input_refuses_wrong_arithmetic_geometry()
-> Result<(), String> {
    let trial = build(0)?;
    let wire = checksum_wire()?;
    let (state, _) = packed_probe(&trial, &wire, &[], (read_steps, EOF_STEPS))?;
    let route = route_probe()?;
    for (name, invalid, expected) in [
        (
            "shifted round route",
            SourceRecurrentPackedRouteProbe {
                round_route: route.round_route.saturating_add(1),
                ..route
            },
            SourceRecurrentIoError::InvalidTransitionBinding,
        ),
        (
            "shifted round return tape",
            SourceRecurrentPackedRouteProbe {
                round_return_tape: route.round_return_tape.saturating_add(1),
                ..route
            },
            SourceRecurrentIoError::InvalidTransitionBinding,
        ),
        (
            "shifted finish route",
            SourceRecurrentPackedRouteProbe {
                finish_route: route.finish_route.saturating_add(1),
                ..route
            },
            SourceRecurrentIoError::GuestTransitionMismatch,
        ),
        (
            "shifted increment route",
            SourceRecurrentPackedRouteProbe {
                increment_route: route.increment_route.saturating_add(1),
                ..route
            },
            SourceRecurrentIoError::GuestTransitionMismatch,
        ),
        (
            "shifted cleanup route",
            SourceRecurrentPackedRouteProbe {
                cleanup_route: route.cleanup_route.saturating_add(1),
                ..route
            },
            SourceRecurrentIoError::InvalidTransitionBinding,
        ),
    ] {
        check_high_refusal(&state, &invalid, expected, name)?;
    }
    check_invalid_arithmetic_geometry(&state, &route)
}

fn check_invalid_arithmetic_geometry(
    state: &super::super::SourceRecurrentPackedProbe<'_>,
    route: &SourceRecurrentPackedRouteProbe,
) -> Result<(), String> {
    for (name, invalid) in [
        (
            "aliased branch destination",
            SourceRecurrentPackedRouteProbe {
                round_route: route.finish_route,
                ..*route
            },
        ),
        ("aliased branch frame", SourceRecurrentPackedRouteProbe {
            cleanup_route: route.phase_word,
            ..*route
        }),
        ("shifted branch code", SourceRecurrentPackedRouteProbe {
            branch_address: route.branch_address.saturating_add(1),
            ..*route
        }),
    ] {
        check_high_refusal(
            state,
            &invalid,
            SourceRecurrentIoError::InvalidTransitionBinding,
            name,
        )?;
    }
    Ok(())
}

#[test]
fn recurrent_bitplane_joined_input_dense_page_bootstrap() -> Result<(), String>
{
    use super::super::super::super::super::super::super::super as checksum;
    let wire = checksum_wire()?;
    for (left, steps) in [(0u8, 213_491), (193, 213_629)] {
        let trial = build_with_allocation(
            left,
            (80, 32),
            (
                finish,
                chunk::initialize_shortlist_chunk_seeds,
                checksum::route_anchors_dense_bounded,
            ),
            |_| Ok(()),
        )?;
        let base = boot_with_geometry(&trial, (PLANNED_WORDS, steps))?;
        for bytes in [&[][..], &[0], &[255], &[15, 16], &[1, 0, 128, 254], &[
            5, 0, 129,
        ]] {
            check_stream(&base, &trial, (left, bytes))?;
            if left == 0 {
                check_source_route(&trial, &wire, bytes)?;
            }
        }
        if left == 0 {
            let census = (0..=u8::MAX).collect::<Vec<_>>();
            check_source_route(&trial, &wire, &census)?;
        }
    }
    Ok(())
}

// Inject one additional physical read after the first input but before
// capture. A dedicated data word returns to the original continuation,
// preserving accumulator, output and checksum.
fn build_with_input_detour(
    (operand, return_word, opcodes): InputDetour<'_>,
) -> Result<CompactStream, String> {
    let input = InputBlocks::new_projected()
        .map_err(|error| format!("input {error:?}"))?;
    let continuation =
        INPUT.saturating_add(input.input.after).saturating_add(1);
    build_with_return_detour(continuation, (operand, return_word, opcodes))
}

fn build_with_return_detour(
    continuation: u32,
    (operand, return_word, opcodes): InputDetour<'_>,
) -> Result<CompactStream, String> {
    build_with_return_detour_variant(
        (continuation, false),
        (operand, return_word, opcodes),
    )
}

fn build_with_return_detour_variant(
    (continuation, expanded): (u32, bool),
    (operand, return_word, opcodes): InputDetour<'_>,
) -> Result<CompactStream, String> {
    const DETOUR_CODE: u32 = CODE - 400;
    const DETOUR_TAPE: u32 = INPUT_ROUTE + 350;
    let packing_plan = if expanded {
        packing_expanded_capture
    } else {
        packing
    };
    let mut trial = build_with_packing(
        0,
        (80, 32),
        (
            finish,
            chunk::initialize_shortcut_chunk_seeds,
            super::super::super::super::route_anchors_bounded,
            packing_plan,
        ),
        |words| {
            let target = words.get_mut(&continuation).ok_or("continuation")?;
            let original = *target;
            *target = DETOUR_TAPE.saturating_sub(1);
            for (address, value) in [
                (DETOUR_TAPE, DETOUR_CODE.saturating_sub(1)),
                (DETOUR_TAPE.saturating_add(1), operand.saturating_sub(1)),
                (return_word, original),
            ] {
                insert(words, address, value).map_err(|error| {
                    format!(
                        "detour {address}={value}: {error:?}, prior {:?}",
                        words.get(&address)
                    )
                })?;
            }
            Ok(())
        },
    )?;
    install_detour(&mut trial, DETOUR_CODE, opcodes)?;
    Ok(trial)
}

fn install_detour(
    trial: &mut CompactStream,
    detour_code: u32,
    opcodes: &[u8],
) -> Result<(), String> {
    for (address, &opcode) in (detour_code..).zip(opcodes) {
        let cell = (33..=126u8)
            .find(|&byte| {
                malbolge::decode_profile_instruction(u32::from(byte), address)
                    == Some(opcode)
            })
            .ok_or("detour encoding")?;
        let source = trial
            .base
            .candidate
            .source
            .get_mut(
                usize::try_from(address)
                    .map_err(|error| format!("detour address: {error}"))?,
            )
            .ok_or("detour source")?;
        if malbolge::decode_profile_instruction(u32::from(*source), address)
            != Some(b'o')
        {
            return Err("detour would overwrite non-padding code".to_owned());
        }
        *source = cell;
    }
    Ok(())
}

#[test]
fn recurrent_bitplane_joined_input_refuses_alternate_input_entry()
-> Result<(), String> {
    const DETOUR_CODE: u32 = CODE - 400;
    const DETOUR_TAPE: u32 = INPUT_ROUTE + 350;
    let mut trial = build_with_word_mutation(
        0,
        (80, 32),
        (finish, chunk::initialize_shortcut_chunk_seeds),
        |words| {
            let entry = words
                .get_mut(&INPUT_ROUTE.saturating_add(1))
                .ok_or("input entry")?;
            let original_entry = *entry;
            *entry = DETOUR_CODE.saturating_sub(1);
            let operand = words
                .get_mut(&INPUT_ROUTE.saturating_add(2))
                .ok_or("input operand")?;
            let original_operand = *operand;
            *operand = DETOUR_TAPE.saturating_sub(1);
            insert(words, DETOUR_TAPE, original_entry)
                .map_err(|error| format!("detour entry: {error:?}"))?;
            insert(words, DETOUR_TAPE.saturating_add(1), original_operand)
                .map_err(|error| format!("detour operand: {error:?}"))?;
            Ok(())
        },
    )?;
    install_detour(&mut trial, DETOUR_CODE, b"ji")?;
    check_equivalent_refusal(&trial, "alternate input entry")
}

#[test]
fn recurrent_bitplane_joined_input_refuses_alternate_high_fold()
-> Result<(), String> {
    let trial = build_with_word_mutation(
        0,
        (80, 32),
        (finish, chunk::initialize_shortcut_chunk_seeds),
        |words| {
            let original = *words
                .get(&RIGHT.saturating_add(1))
                .ok_or("high restoration")?;
            let alternate = Envelope::place(words, 12, false, 10)
                .map_err(|error| format!("alternate high fold: {error:?}"))?;
            let entries = words
                .range(JOIN_ROUTE..EXCEPTION_ROUTE)
                .filter_map(|(&address, &value)| {
                    (value == original.saturating_sub(1)
                        && words.get(&address.saturating_add(1))
                            == Some(&RIGHT.saturating_sub(18)))
                    .then_some(address)
                })
                .collect::<Vec<_>>();
            let [entry] = entries.as_slice() else {
                return Err(format!("high fold entry: {entries:?}"));
            };
            *words.get_mut(entry).ok_or("high fold entry")? =
                alternate.start.saturating_sub(1);
            for (address, value) in [
                (RIGHT.saturating_add(11), alternate.start),
                (
                    RIGHT.saturating_add(40),
                    *words.get(&RIGHT.saturating_add(20)).ok_or("high pair")?,
                ),
                (
                    RIGHT.saturating_add(41),
                    *words
                        .get(&RIGHT.saturating_add(21))
                        .ok_or("high return")?,
                ),
            ] {
                insert(words, address, value).map_err(|error| {
                    format!("alternate high return: {error:?}")
                })?;
            }
            Ok(())
        },
    )?;
    let wire = checksum_wire()?;
    let (mut state, incoming) =
        packed_probe(&trial, &wire, &[0], (read_steps, EOF_STEPS))?;
    state.io.step_budget = state.io.step_budget.saturating_add(300);
    let proof = super::super::verify_source_recurrent_packed_state(&state)
        .map_err(|error| {
            format!("alternate high fold state replay: {error:?}")
        })?;
    check_packed_receipt(&proof, &state, incoming)?;
    check_high_refusal(
        &state,
        &route_probe()?,
        SourceRecurrentIoError::GuestTransitionMismatch,
        "alternate high fold",
    )
}

#[test]
fn recurrent_bitplane_joined_input_refuses_alternate_phase_fold()
-> Result<(), String> {
    let trial = build_with_word_mutation(
        0,
        (80, 32),
        (finish, chunk::initialize_shortcut_chunk_seeds),
        |words| {
            let phase = super::super::super::super::PHASE;
            let cleanup = super::super::super::super::CLEANUP_ROUTE;
            let original = *words
                .get(&phase.saturating_add(2))
                .ok_or("phase restoration")?;
            let alternate = Envelope::place(words, 12, false, 1)
                .map_err(|error| format!("alternate phase fold: {error:?}"))?;
            let entries = words
                .range(cleanup..cleanup.saturating_add(100))
                .filter_map(|(&address, &value)| {
                    (value == original.saturating_sub(1)
                        && words.get(&address.saturating_add(1))
                            == Some(&phase.saturating_sub(18)))
                    .then_some(address)
                })
                .collect::<Vec<_>>();
            let [entry] = entries.as_slice() else {
                return Err(format!("phase entry: {entries:?}"));
            };
            *words.get_mut(entry).ok_or("phase entry")? =
                alternate.start.saturating_sub(1);
            *words
                .get_mut(&phase.saturating_add(2))
                .ok_or("phase restoration")? = alternate.start;
            Ok(())
        },
    )?;
    let wire = checksum_wire()?;
    let (state, incoming) =
        packed_probe(&trial, &wire, &[0], (read_steps, EOF_STEPS))?;
    let proof = super::super::verify_source_recurrent_packed_state(&state)
        .map_err(|error| {
            format!("alternate phase fold state replay: {error:?}")
        })?;
    check_packed_receipt(&proof, &state, incoming)?;
    check_high_refusal(
        &state,
        &route_probe()?,
        SourceRecurrentIoError::GuestTransitionMismatch,
        "alternate phase fold",
    )
}

#[test]
fn recurrent_bitplane_joined_input_refuses_alternate_projection_fold()
-> Result<(), String> {
    let trial = build_with_word_mutation(
        0,
        (80, 32),
        (finish, chunk::initialize_shortcut_chunk_seeds),
        |words| {
            let original = *words
                .get(&PROJECTION.saturating_add(4))
                .ok_or("projection restoration")?;
            let alternate =
                Envelope::place(words, 12, false, 3).map_err(|error| {
                    format!("alternate projection fold: {error:?}")
                })?;
            let entries = words
                .range(JOIN_ROUTE..EXCEPTION_ROUTE)
                .filter_map(|(&address, &value)| {
                    (value == original.saturating_sub(1)
                        && words.get(&address.saturating_add(1))
                            == Some(&PROJECTION.saturating_sub(18)))
                    .then_some(address)
                })
                .collect::<Vec<_>>();
            let [entry] = entries.as_slice() else {
                return Err(format!("projection entry: {entries:?}"));
            };
            *words.get_mut(entry).ok_or("projection entry")? =
                alternate.start.saturating_sub(1);
            *words
                .get_mut(&PROJECTION.saturating_add(4))
                .ok_or("projection restoration")? = alternate.start;
            Ok(())
        },
    )?;
    let wire = checksum_wire()?;
    let (state, incoming) =
        packed_probe(&trial, &wire, &[0], (read_steps, EOF_STEPS))?;
    let proof = super::super::verify_source_recurrent_packed_state(&state)
        .map_err(|error| {
            format!("alternate projection fold state replay: {error:?}")
        })?;
    check_packed_receipt(&proof, &state, incoming)?;
    check_high_refusal(
        &state,
        &route_probe()?,
        SourceRecurrentIoError::GuestTransitionMismatch,
        "alternate projection fold",
    )
}

#[test]
fn recurrent_bitplane_joined_input_refuses_low_fold_return_detour()
-> Result<(), String> {
    const DETOUR_TAPE: u32 = INPUT_ROUTE + 350;
    for (byte, operand, tail) in
        [(0u8, RIGHT, 3u32), (1, RIGHT, 9), (15, CAPTURE, 9)]
    {
        let continuation = operand.saturating_add(
            19u32.saturating_add(2u32.saturating_mul(tail.saturating_add(1))),
        );
        let trial = build_with_return_detour(
            continuation,
            (DETOUR_TAPE, DETOUR_TAPE.saturating_add(2), b"oji"),
        )?;
        let wire = checksum_wire()?;
        let bytes = [byte];
        let (mut state, incoming) =
            packed_probe(&trial, &wire, &bytes, (read_steps, EOF_STEPS))?;
        state.io.step_budget = state.io.step_budget.saturating_add(300);
        let proof = super::super::verify_source_recurrent_packed_state(&state)
            .map_err(|error| format!("low detour state replay: {error:?}"))?;
        check_packed_receipt(&proof, &state, incoming)?;
        check_high_refusal(
            &state,
            &route_probe()?,
            SourceRecurrentIoError::GuestTransitionMismatch,
            "low fold return detour",
        )?;
    }
    Ok(())
}

#[test]
fn recurrent_bitplane_joined_input_refuses_alternate_arithmetic_call_tape()
-> Result<(), String> {
    const DETOUR_CODE: u32 = CODE - 400;
    const DETOUR_RETURN: u32 = CODE - 390;
    const ALTERNATE: u32 = INPUT_ROUTE + 350;
    let route = route_probe()?;
    // The final projection fold follows the constant one preparation.
    // Preserve every original seed word, but enter the same fold from a
    // separately materialized call tape and return to the next seed.
    let call = route.cleanup_return_tape.saturating_sub(14);
    let mut trial = build_with_word_mutation(
        0,
        (80, 32),
        (finish, chunk::initialize_shortcut_chunk_seeds),
        |words| {
            let original = (0..3u32)
                .map(|offset| {
                    words
                        .get(&call.saturating_add(offset))
                        .copied()
                        .ok_or_else(|| "original call word".to_owned())
                })
                .collect::<Result<Vec<_>, _>>()?;
            for (address, value) in (ALTERNATE..).zip(original) {
                insert(words, address, value)
                    .map_err(|error| format!("alternate tape: {error:?}"))?;
            }
            *words.get_mut(&call).ok_or("call entry")? =
                DETOUR_CODE.saturating_sub(1);
            *words
                .get_mut(&call.saturating_add(1))
                .ok_or("call operand")? = ALTERNATE.saturating_sub(1);
            *words
                .get_mut(&PROJECTION.saturating_add(25))
                .ok_or("call return")? = ALTERNATE.saturating_add(1);
            insert(
                words,
                ALTERNATE.saturating_add(3),
                DETOUR_RETURN.saturating_sub(1),
            )
            .map_err(|error| format!("alternate return: {error:?}"))?;
            insert(words, ALTERNATE.saturating_add(4), call.saturating_add(2))
                .map_err(|error| format!("alternate destination: {error:?}"))
        },
    )?;
    install_detour(&mut trial, DETOUR_CODE, b"ji")?;
    install_detour(&mut trial, DETOUR_RETURN, b"ji")?;
    let wire = checksum_wire()?;
    let (mut state, incoming) =
        packed_probe(&trial, &wire, &[0], (read_steps, EOF_STEPS))?;
    state.io.step_budget = state.io.step_budget.saturating_add(300);
    let proof = super::super::verify_source_recurrent_packed_state(&state)
        .map_err(|error| format!("alternate call state replay: {error:?}"))?;
    check_packed_receipt(&proof, &state, incoming)?;
    check_high_refusal(
        &state,
        &route,
        SourceRecurrentIoError::GuestTransitionMismatch,
        "alternate arithmetic call tape",
    )
}

#[test]
fn recurrent_bitplane_joined_input_refuses_arithmetic_return_detour()
-> Result<(), String> {
    const DETOUR_TAPE: u32 = INPUT_ROUTE + 350;
    let phase = super::super::super::super::PHASE;
    // The phase restoration is the second expanded fold: distance 18,
    // one inert tail cell and a paired-jump continuation at +23.
    let trial = build_with_return_detour(
        phase.saturating_add(23),
        (DETOUR_TAPE, DETOUR_TAPE.saturating_add(2), b"oji"),
    )?;
    let wire = checksum_wire()?;
    let (mut state, incoming) =
        packed_probe(&trial, &wire, &[0], (read_steps, EOF_STEPS))?;
    state.io.step_budget = state.io.step_budget.saturating_add(300);
    let proof = super::super::verify_source_recurrent_packed_state(&state)
        .map_err(|error| {
            format!("arithmetic detour state replay: {error:?}")
        })?;
    check_packed_receipt(&proof, &state, incoming)?;
    check_high_refusal(
        &state,
        &route_probe()?,
        SourceRecurrentIoError::GuestTransitionMismatch,
        "unmodeled arithmetic return detour",
    )
}

#[test]
fn recurrent_bitplane_joined_input_refuses_unmodeled_cleanup_detour()
-> Result<(), String> {
    const DETOUR_TAPE: u32 = INPUT_ROUTE + 350;
    // The final cleanup fold is 18 cells after entry and has a six-cell
    // inert tail. Its paired-jump continuation is the word at RIGHT + 33.
    let trial = build_with_return_detour(
        RIGHT.saturating_add(33),
        (DETOUR_TAPE, DETOUR_TAPE.saturating_add(2), b"oji"),
    )?;
    let wire = checksum_wire()?;
    let (mut state, incoming) =
        packed_probe(&trial, &wire, &[0], (read_steps, EOF_STEPS))?;
    state.io.step_budget = state.io.step_budget.saturating_add(300);
    let proof = super::super::verify_source_recurrent_packed_state(&state)
        .map_err(|error| format!("cleanup detour state replay: {error:?}"))?;
    check_packed_receipt(&proof, &state, incoming)?;
    check_high_refusal(
        &state,
        &route_probe()?,
        SourceRecurrentIoError::GuestTransitionMismatch,
        "unmodeled cleanup detour",
    )
}

#[test]
fn recurrent_bitplane_joined_input_refuses_unmodeled_input_detour()
-> Result<(), String> {
    const DETOUR_TAPE: u32 = INPUT_ROUTE + 350;
    let trial = build_with_input_detour((
        DETOUR_TAPE,
        DETOUR_TAPE.saturating_add(2),
        b"oji",
    ))?;
    check_equivalent_refusal(&trial, "unmodeled input detour")
}

#[test]
fn recurrent_bitplane_joined_input_refuses_out_of_phase_directory_read()
-> Result<(), String> {
    let raw = selector(0).map_err(|error| format!("directory {error:?}"))?;
    let trial =
        build_with_input_detour((raw, RECORDS.saturating_add(4), b"jjoooji"))?;
    check_equivalent_refusal(&trial, "out-of-phase directory read")
}

#[test]
fn recurrent_bitplane_joined_input_refuses_out_of_phase_frame_read()
-> Result<(), String> {
    // The capture mask points at the start of the raw directory. Walk
    // past its entries without reading any of them before returning.
    const SKIP: u32 = 256;
    let mut opcodes = b"jj".to_vec();
    opcodes.extend(repeat_n(b'o', 256));
    opcodes.extend_from_slice(b"ji");
    let trial = build_with_input_detour((
        CAPTURE,
        PACK_MASK.saturating_add(1).saturating_add(SKIP),
        &opcodes,
    ))?;
    check_equivalent_refusal(&trial, "out-of-phase frame read")
}

fn check_equivalent_refusal(
    trial: &CompactStream,
    name: &str,
) -> Result<(), String> {
    check_equivalent_refusal_variant(trial, name, false)
}

fn check_equivalent_refusal_variant(
    trial: &CompactStream,
    name: &str,
    expanded: bool,
) -> Result<(), String> {
    let wire = checksum_wire()?;
    let intervals: super::super::IoIntervals = if expanded {
        (expanded_capture_read_steps, 152)
    } else {
        (read_steps, EOF_STEPS)
    };
    let (mut state, incoming) = packed_probe(trial, &wire, &[], intervals)?;
    state.io.step_budget = state.io.step_budget.saturating_add(300);
    let proof = super::super::verify_source_recurrent_packed_state(&state)
        .map_err(|error| format!("detour state replay: {error:?}"))?;
    check_packed_receipt(&proof, &state, incoming)?;
    check_high_refusal(
        &state,
        &route_probe_variant(expanded)?,
        SourceRecurrentIoError::GuestTransitionMismatch,
        name,
    )
}

#[test]
fn recurrent_bitplane_joined_input_refuses_alternate_terminal_entry()
-> Result<(), String> {
    const DETOUR_CODE: u32 = CODE - 400;
    let output_route = super::super::super::OUTPUT_ROUTE;
    let constant = super::super::CONSTANTS;
    let mut trial = build_with_word_mutation(
        0,
        (80, 32),
        (finish, chunk::initialize_shortcut_chunk_seeds),
        |words| {
            let entry = words
                .get_mut(&output_route.saturating_add(1))
                .ok_or("terminal entry")?;
            let original = *entry;
            *entry = DETOUR_CODE.saturating_sub(1);
            let operand = words
                .get_mut(&output_route.saturating_add(2))
                .ok_or("unvisited relocation")?;
            if *operand != constant.saturating_sub(1) {
                return Err("unexpected terminal relocation".to_owned());
            }
            *operand = constant.saturating_sub(2);
            insert(
                words,
                constant.saturating_sub(1),
                original.saturating_add(1),
            )
            .map_err(|error| format!("terminal detour: {error:?}"))
        },
    )?;
    // Execute the first relocation via a duplicate tape, then return
    // to the original rotation with exactly the original data pointer.
    install_detour(&mut trial, DETOUR_CODE, b"ji")?;
    check_equivalent_refusal(&trial, "alternate terminal entry")
}

#[test]
fn recurrent_bitplane_joined_input_refuses_alternate_terminal_constant()
-> Result<(), String> {
    let original = super::super::CONSTANTS;
    let alternate = original.saturating_add(100);
    let trial = build_with_word_mutation(
        0,
        (80, 32),
        (finish, chunk::initialize_shortcut_chunk_seeds),
        |words| {
            let seed = *words.get(&original).ok_or("original seed")?;
            let continuation = *words
                .get(&original.saturating_add(1))
                .ok_or("constant continuation")?;
            let dispatch = words
                .get_mut(&super::super::super::OUTPUT_ROUTE.saturating_add(2))
                .ok_or("constant dispatch")?;
            if *dispatch != original.saturating_sub(1) {
                return Err("unexpected constant dispatch".to_owned());
            }
            *dispatch = alternate.saturating_sub(1);
            insert(words, alternate, seed)
                .map_err(|error| format!("alternate seed {error:?}"))?;
            insert(words, alternate.saturating_add(1), continuation)
                .map_err(|error| format!("alternate continuation {error:?}"))
        },
    )?;
    check_equivalent_refusal(&trial, "alternate terminal constant")
}

#[test]
fn recurrent_bitplane_joined_input_refuses_unmodeled_capture_detour()
-> Result<(), String> {
    const DETOUR_TAPE: u32 = INPUT_ROUTE + 350;
    let trial = build_with_return_detour(
        CAPTURE.saturating_add(3),
        (DETOUR_TAPE, DETOUR_TAPE.saturating_add(2), b"oji"),
    )?;
    check_equivalent_refusal(&trial, "unmodeled capture detour")
}

#[test]
fn recurrent_bitplane_joined_input_refuses_wrong_input_tape()
-> Result<(), String> {
    let trial = build(0)?;
    let wire = checksum_wire()?;
    let (state, _) =
        packed_probe(&trial, &wire, &[1], (read_steps, EOF_STEPS))?;
    let route = route_probe()?;
    for (name, invalid, expected) in [
        (
            "shifted input operand",
            SourceRecurrentPackedRouteProbe {
                input_word: route.input_word.saturating_add(2),
                ..route
            },
            SourceRecurrentIoError::GuestTransitionMismatch,
        ),
        (
            "shifted input route",
            SourceRecurrentPackedRouteProbe {
                input_route: route.input_route.saturating_add(1),
                ..route
            },
            SourceRecurrentIoError::GuestTransitionMismatch,
        ),
        (
            "shifted capture entry",
            SourceRecurrentPackedRouteProbe {
                capture_entry_tape: route.capture_entry_tape.saturating_add(1),
                ..route
            },
            SourceRecurrentIoError::GuestTransitionMismatch,
        ),
        (
            "aliased input operand",
            SourceRecurrentPackedRouteProbe {
                input_word: route.capture_word,
                ..route
            },
            SourceRecurrentIoError::InvalidTransitionBinding,
        ),
        (
            "reversed input tape",
            SourceRecurrentPackedRouteProbe {
                capture_entry_tape: route.input_route.saturating_sub(1),
                ..route
            },
            SourceRecurrentIoError::InvalidTransitionBinding,
        ),
    ] {
        check_high_refusal(&state, &invalid, expected, name)?;
    }
    Ok(())
}

fn expanded_capture_read_steps(bytes: &[u8]) -> Vec<usize> {
    read_steps_variant(bytes, ReplayMode::ExpandedCapture)
}

fn expanded_capture_trial(left: u8) -> Result<CompactStream, String> {
    expanded_capture_trial_with(left, chunk::initialize_shortlist_chunk_seeds)
}

fn expanded_capture_trial_with(
    left: u8,
    initialize: StreamInitializer,
) -> Result<CompactStream, String> {
    use super::super::super::super::super::super::super::super as checksum;
    build_with_packing(
        left,
        (80, 32),
        (
            finish,
            initialize,
            checksum::route_anchors_dense_bounded,
            packing_expanded_capture,
        ),
        |_| Ok(()),
    )
}

// Reuse the already materialized two-cycle fold2 envelope. Its capture
// continuation slots are disjoint from the other capture folds.
#[test]
fn recurrent_bitplane_joined_input_expanded_capture_bootstrap()
-> Result<(), String> {
    let wire = checksum_wire()?;
    for (left, steps) in [(0u8, 201_110), (193, 201_237)] {
        let trial = expanded_capture_trial(left)?;
        let base = boot_with_geometry(&trial, (1_263, steps))?;
        for bytes in [&[][..], &[0], &[1], &[15, 16], &[255], &[1, 0, 128, 254]]
        {
            check_stream_variant(
                &base,
                &trial,
                (left, bytes),
                ReplayMode::ExpandedCapture,
            )?;
            if left == 0 {
                check_source_route_variant(&trial, &wire, bytes, true)?;
            }
        }
        if left == 0 {
            let census = (0..=u8::MAX).collect::<Vec<_>>();
            check_stream_variant(
                &base,
                &trial,
                (left, &census),
                ReplayMode::ExpandedCapture,
            )?;
            check_source_route_variant(&trial, &wire, &census, true)?;
        }
    }
    Ok(())
}

#[test]
fn recurrent_bitplane_joined_input_expanded_capture_terminal_census()
-> Result<(), String> {
    let trial = expanded_capture_trial(0)?;
    let wire = checksum_wire()?;
    let base = boot_with_geometry(&trial, (1_263, 201_110))?;
    for state in 0..=u8::MAX {
        let first = state.wrapping_sub(3);
        let second = (0..=u8::MAX)
            .find(|&byte| {
                let update = if byte.is_multiple_of(2) {
                    3u8.wrapping_add(byte)
                } else {
                    3u8 ^ byte
                };
                update.wrapping_add(3) == state
            })
            .ok_or("unreachable second state")?;
        for bytes in [&[first][..], &[0, second]] {
            check_stream_variant(
                &base,
                &trial,
                (0, bytes),
                ReplayMode::ExpandedCapture,
            )?;
        }
        check_source_route_variant(&trial, &wire, &[first], true)?;
    }
    Ok(())
}

#[test]
fn recurrent_bitplane_joined_input_refuses_expanded_capture_detour()
-> Result<(), String> {
    const DETOUR_TAPE: u32 = INPUT_ROUTE + 350;
    let trial = build_with_return_detour_variant(
        (CAPTURE.saturating_add(25), true),
        (DETOUR_TAPE, DETOUR_TAPE.saturating_add(2), b"oji"),
    )?;
    check_equivalent_refusal_variant(&trial, "expanded capture detour", true)
}

#[test]
fn recurrent_bitplane_joined_input_refuses_expanded_capture_geometry()
-> Result<(), String> {
    let trial = expanded_capture_trial(0)?;
    let wire = checksum_wire()?;
    let (state, _) =
        packed_probe(&trial, &wire, &[], (expanded_capture_read_steps, 152))?;
    let route = route_probe_variant(true)?;
    let entry = route.expanded_capture_entry.ok_or("expanded entry")?;
    let relocated = |address: u32| SourceRecurrentPackedRouteProbe {
        capture_address: address.saturating_add(18),
        expanded_capture_entry: Some(address),
        ..route
    };
    for (name, invalid, expected) in [
        (
            "wrong entry distance",
            SourceRecurrentPackedRouteProbe {
                expanded_capture_entry: Some(entry.saturating_add(1)),
                ..route
            },
            SourceRecurrentIoError::InvalidTransitionBinding,
        ),
        (
            "aliased expanded code",
            relocated(route.capture_word),
            SourceRecurrentIoError::InvalidTransitionBinding,
        ),
        (
            "source expanded code",
            relocated(CODE),
            SourceRecurrentIoError::InvalidTransitionBinding,
        ),
        (
            "wrong expanded restore tape",
            SourceRecurrentPackedRouteProbe {
                capture_restore_tape: route
                    .capture_restore_tape
                    .saturating_add(1),
                ..route
            },
            SourceRecurrentIoError::InvalidTransitionBinding,
        ),
        (
            "expanded code aliases route entry",
            relocated(entry.saturating_add(94)),
            SourceRecurrentIoError::InvalidTransitionBinding,
        ),
        (
            "expanded capture aliases another arithmetic envelope",
            relocated(entry.saturating_add(282)),
            SourceRecurrentIoError::InvalidTransitionBinding,
        ),
    ] {
        check_high_refusal(&state, &invalid, expected, name)?;
    }
    Ok(())
}

fn check_optimized_boot_trace(trial: &CompactStream) -> Result<(), String> {
    let candidate = &trial.base.candidate;
    let mut vm = ProfileMachine::from_source(
        malbolge::current_profile(),
        &candidate.source,
        Vec::new(),
    )
    .map_err(|error| error.to_string())?;
    let mut evidence = OptimizedBootTrace::default();
    let outcome = vm
        .run_traced(candidate.boot_steps, &mut |step| {
            evidence.observe_reset(step);
            evidence.observe_frame(step);
        })
        .map_err(|error| error.to_string())?;
    if !evidence.complete()
        || outcome
            != (malbolge::RunOutcome::BudgetExhausted {
                steps: candidate.boot_steps,
            })
    {
        return Err(format!("optimized boot trace: {outcome:?}, {evidence:?}"));
    }
    Ok(())
}

#[test]
fn recurrent_bitplane_joined_input_optimized_bootstrap() -> Result<(), String> {
    let wire = checksum_wire()?;
    for (left, steps) in [(0u8, 182_921), (193, 182_980)] {
        let trial = expanded_capture_trial_with(
            left,
            chunk::initialize_frame_shortcut_chunk_seeds,
        )?;
        let base = boot_with_geometry(&trial, (1_263, steps))?;
        check_optimized_boot_trace(&trial)?;
        for bytes in [&[][..], &[0], &[1], &[15, 16], &[255], &[1, 0, 128, 254]]
        {
            check_stream_variant(
                &base,
                &trial,
                (left, bytes),
                ReplayMode::ExpandedCapture,
            )?;
            if left == 0 {
                check_source_route_variant(&trial, &wire, bytes, true)?;
            }
        }
        if left == 0 {
            let census = (0..=u8::MAX).collect::<Vec<_>>();
            check_stream_variant(
                &base,
                &trial,
                (left, &census),
                ReplayMode::ExpandedCapture,
            )?;
            check_source_route_variant(&trial, &wire, &census, true)?;
        }
    }
    Ok(())
}

#[test]
fn recurrent_bitplane_joined_input_hot_mask_grid() -> Result<(), String> {
    let variants: HotGrid = [
        (
            [182_103, 182_327],
            chunk::initialize_hot_mask_chunk_seeds::<2, false>,
        ),
        (
            [181_144, 181_378],
            chunk::initialize_hot_mask_chunk_seeds::<4, false>,
        ),
        (
            [180_913, 181_039],
            chunk::initialize_hot_mask_chunk_seeds::<6, false>,
        ),
        (
            [180_896, 181_022],
            chunk::initialize_hot_mask_chunk_seeds::<8, false>,
        ),
        (
            [181_023, 181_157],
            chunk::initialize_hot_mask_chunk_seeds::<10, false>,
        ),
        (
            [181_199, 181_132],
            chunk::initialize_hot_mask_chunk_seeds::<12, false>,
        ),
    ];
    for (steps, initializer) in variants {
        for (left, expected) in [0u8, 193].into_iter().zip(steps) {
            let trial = expanded_capture_trial_with(left, initializer)?;
            let _base = boot_with_geometry(&trial, (1_263, expected))?;
        }
    }
    Ok(())
}

fn check_hot_pointer_trace(trial: &CompactStream) -> Result<(), String> {
    let candidate = &trial.base.candidate;
    let mut vm = ProfileMachine::from_source(
        malbolge::current_profile(),
        &candidate.source,
        Vec::new(),
    )
    .map_err(|error| error.to_string())?;
    let mut evidence = HotPointerTrace::default();
    let outcome = vm
        .run_traced(candidate.boot_steps, &mut |step| {
            evidence.observe_clear_words(step);
            evidence.observe_pointers(step);
        })
        .map_err(|error| error.to_string())?;
    if !evidence.complete()
        || outcome
            != (malbolge::RunOutcome::BudgetExhausted {
                steps: candidate.boot_steps,
            })
    {
        return Err(format!("hot pointer trace: {outcome:?}, {evidence:?}"));
    }
    for (address, expected) in HOT_POINTERS.into_iter().chain(CLEAR_WORDS) {
        let actual =
            vm.memory_word(address).map_err(|error| error.to_string())?;
        if actual != expected {
            return Err(format!(
                "hot boot word {address}: {actual} != {expected}"
            ));
        }
    }
    Ok(())
}

#[test]
fn recurrent_bitplane_joined_input_uniform_mask_trial() -> Result<(), String> {
    let wire = checksum_wire()?;
    for (left, steps) in [(0u8, 178_949), (193, 179_024)] {
        let trial = expanded_capture_trial_with(
            left,
            chunk::initialize_hot_mask_chunk_seeds::<8, true>,
        )?;
        let base = boot_with_geometry(&trial, (1_263, steps))?;
        check_optimized_boot_trace(&trial)?;
        check_hot_pointer_trace(&trial)?;
        for bytes in [&[][..], &[0], &[1], &[15, 16], &[255], &[1, 0, 128, 254]]
        {
            check_stream_variant(
                &base,
                &trial,
                (left, bytes),
                ReplayMode::ExpandedCapture,
            )?;
            if left == 0 {
                check_source_route_variant(&trial, &wire, bytes, true)?;
            }
        }
        if left == 0 {
            let census = (0..=u8::MAX).collect::<Vec<_>>();
            check_stream_variant(
                &base,
                &trial,
                (left, &census),
                ReplayMode::ExpandedCapture,
            )?;
            check_source_route_variant(&trial, &wire, &census, true)?;
        }
    }
    Ok(())
}

fn check_repeated_target_trace(trial: &CompactStream) -> Result<(), String> {
    let candidate = &trial.base.candidate;
    let mut vm = ProfileMachine::from_source(
        malbolge::current_profile(),
        &candidate.source,
        Vec::new(),
    )
    .map_err(|error| error.to_string())?;
    let mut trace = RepeatTrace::default();
    let outcome = vm
        .run_traced(candidate.boot_steps, &mut |step| {
            trace.observe(&candidate.words, step);
        })
        .map_err(|error| error.to_string())?;
    if trace.invalid
        || trace.longest < 16
        || outcome
            != (malbolge::RunOutcome::BudgetExhausted {
                steps: candidate.boot_steps,
            })
    {
        return Err(format!("repeated target trace: {outcome:?}, {trace:?}"));
    }
    Ok(())
}

fn observe_cluster_trace(
    trial: &CompactStream,
    words: &Words,
) -> Result<ClusterTrace, String> {
    let candidate = &trial.base.candidate;
    let mut vm = ProfileMachine::from_source(
        malbolge::current_profile(),
        &candidate.source,
        Vec::new(),
    )
    .map_err(|error| error.to_string())?;
    let mut trace = ClusterTrace::default();
    let outcome = vm
        .run_traced(candidate.boot_steps, &mut |step| {
            trace.observe(words, step);
        })
        .map_err(|error| error.to_string())?;
    if trace.invalid
        || outcome
            != (malbolge::RunOutcome::BudgetExhausted {
                steps: candidate.boot_steps,
            })
    {
        return Err(format!("cluster trace: {outcome:?}, {trace:?}"));
    }
    Ok(trace)
}

fn expanded_capture_dense_trial(
    left: u8,
    initialize: StreamInitializer,
) -> Result<CompactStream, String> {
    use super::super::super::super::super::super::super::super as checksum;
    build_with_packing(
        left,
        (104, 56),
        (
            finish,
            initialize,
            checksum::route_anchors_dense_bounded,
            packing_expanded_capture,
        ),
        |_| Ok(()),
    )
}

#[test]
fn recurrent_bitplane_joined_input_repeated_target_bootstrap()
-> Result<(), String> {
    let wire = checksum_wire()?;
    for (left, allocated, steps) in
        [(0u8, 176_570, 175_471), (193, 176_639, 175_540)]
    {
        let reference = expanded_capture_dense_trial(
            left,
            chunk::initialize_hot_mask_chunk_seeds::<8, true>,
        )?;
        let _reference_base =
            boot_with_geometry(&reference, (1_263, allocated))?;
        let trial = expanded_capture_dense_trial(
            left,
            chunk::initialize_repeated_chunk_seeds,
        )?;
        if trial.base.candidate.words != reference.base.candidate.words {
            return Err("repeated target plan changed".to_owned());
        }
        let base = boot_with_geometry(&trial, (1_263, steps))?;
        check_optimized_boot_trace(&trial)?;
        check_hot_pointer_trace(&trial)?;
        check_repeated_target_trace(&trial)?;
        for bytes in [&[][..], &[0], &[1], &[15, 16], &[255], &[1, 0, 128, 254]]
        {
            check_stream_variant(
                &base,
                &trial,
                (left, bytes),
                ReplayMode::ExpandedCapture,
            )?;
            if left == 0 {
                check_source_route_variant(&trial, &wire, bytes, true)?;
            }
        }
        if left == 0 {
            let census = (0..=u8::MAX).collect::<Vec<_>>();
            check_stream_variant(
                &base,
                &trial,
                (left, &census),
                ReplayMode::ExpandedCapture,
            )?;
            check_source_route_variant(&trial, &wire, &census, true)?;
        }
    }
    Ok(())
}

#[test]
fn recurrent_bitplane_joined_input_clustered_target_bootstrap()
-> Result<(), String> {
    let wire = checksum_wire()?;
    for (left, steps) in [(0u8, 172_044), (193, 172_113)] {
        let reference = expanded_capture_dense_trial(
            left,
            chunk::initialize_repeated_chunk_seeds,
        )?;
        let trial = expanded_capture_dense_trial(
            left,
            chunk::initialize_clustered_chunk_seeds::<false>,
        )?;
        if trial.base.candidate.words != reference.base.candidate.words {
            return Err("clustered target plan changed".to_owned());
        }
        let base = boot_with_geometry(&trial, (1_263, steps))?;
        check_optimized_boot_trace(&trial)?;
        check_hot_pointer_trace(&trial)?;
        check_repeated_target_trace(&trial)?;
        let control =
            observe_cluster_trace(&reference, &reference.base.candidate.words)?;
        let cluster =
            observe_cluster_trace(&trial, &trial.base.candidate.words)?;
        if control.gapped_pairs != 0
            || control.longest != 1
            || cluster.gapped_pairs != 29
            || cluster.longest != 9
        {
            return Err("clustered physical writes absent".to_owned());
        }
        for bytes in [&[][..], &[0], &[1], &[15, 16], &[255], &[1, 0, 128, 254]]
        {
            check_stream_variant(
                &base,
                &trial,
                (left, bytes),
                ReplayMode::ExpandedCapture,
            )?;
            if left == 0 {
                check_source_route_variant(&trial, &wire, bytes, true)?;
            }
        }
        if left == 0 {
            let census = (0..=u8::MAX).collect::<Vec<_>>();
            check_stream_variant(
                &base,
                &trial,
                (left, &census),
                ReplayMode::ExpandedCapture,
            )?;
            check_source_route_variant(&trial, &wire, &census, true)?;
        }
    }
    Ok(())
}

// The two return banks use independently frozen physical geometry.
fn check_return_banks(
    reference: &CompactStream,
    trial: &CompactStream,
    base: &ProfileMachine,
) -> Result<(), String> {
    for (start, count, value, pairs, longest) in [
        (7_176_604u32, 27u32, 7_174_440u32, 26, 27),
        (7_174_614u32, 56u32, 7_174_490u32, 65, 55),
    ] {
        let words = (0..count)
            .map(|index| (start.saturating_add(index.saturating_mul(4)), value))
            .collect::<Words>();
        for (&address, &expected) in &words {
            if base
                .memory_word(address)
                .map_err(|error| error.to_string())?
                != expected
            {
                return Err(format!("return bank {address}"));
            }
            // The even cells separating every pair remain virgin reset
            // pointers.
            let reset = address.saturating_sub(2);
            if base.memory_word(reset).map_err(|error| error.to_string())?
                != 7_174_416
            {
                return Err(format!("return reset {reset}"));
            }
        }
        let control = observe_cluster_trace(reference, &words)?;
        let cluster = observe_cluster_trace(trial, &words)?;
        if control.gapped_pairs != 0
            || control.longest != 1
            || cluster.gapped_pairs != pairs
            || cluster.longest != longest
        {
            return Err("batched physical return writes absent".to_owned());
        }
    }
    Ok(())
}

#[test]
fn recurrent_bitplane_joined_input_batched_return_bootstrap()
-> Result<(), String> {
    let wire = checksum_wire()?;
    for (left, steps) in [(0u8, 162_952), (193, 163_149)] {
        let reference = expanded_capture_dense_trial(
            left,
            chunk::initialize_clustered_chunk_seeds::<false>,
        )?;
        let trial = expanded_capture_dense_trial(
            left,
            chunk::initialize_clustered_chunk_seeds::<true>,
        )?;
        if trial.base.candidate.words != reference.base.candidate.words {
            return Err("batched return target plan changed".to_owned());
        }
        let base = boot_with_geometry(&trial, (1_263, steps))?;
        check_optimized_boot_trace(&trial)?;
        check_hot_pointer_trace(&trial)?;
        check_return_banks(&reference, &trial, &base)?;
        for bytes in [&[][..], &[0], &[1], &[15, 16], &[255], &[1, 0, 128, 254]]
        {
            check_stream_variant(
                &base,
                &trial,
                (left, bytes),
                ReplayMode::ExpandedCapture,
            )?;
            if left == 0 {
                check_source_route_variant(&trial, &wire, bytes, true)?;
            }
        }
        if left == 0 {
            let census = (0..=u8::MAX).collect::<Vec<_>>();
            check_stream_variant(
                &base,
                &trial,
                (left, &census),
                ReplayMode::ExpandedCapture,
            )?;
            check_source_route_variant(&trial, &wire, &census, true)?;
        }
    }
    Ok(())
}

fn check_early_page_trace(trial: &CompactStream) -> Result<(), String> {
    let candidate = &trial.base.candidate;
    let mut vm = ProfileMachine::from_source(
        malbolge::current_profile(),
        &candidate.source,
        Vec::new(),
    )
    .map_err(|error| error.to_string())?;
    let mut evidence = EarlyPageTrace::default();
    let outcome = vm
        .run_traced(candidate.boot_steps, &mut |step| {
            evidence.observe_local(step);
            evidence.observe_pages(step);
        })
        .map_err(|error| error.to_string())?;
    if !evidence.complete()
        || outcome
            != (malbolge::RunOutcome::BudgetExhausted {
                steps: candidate.boot_steps,
            })
    {
        return Err(format!("early page trace: {outcome:?}, {evidence:?}"));
    }
    for (address, expected) in EARLY_PAGES
        .into_iter()
        .chain([(EARLY_ONES, ALL_ONES), (EARLY_RESET, 7_174_416)])
    {
        let actual =
            vm.memory_word(address).map_err(|error| error.to_string())?;
        if actual != expected {
            return Err(format!(
                "early page word {address}: {actual} != {expected}"
            ));
        }
    }
    Ok(())
}

#[test]
fn recurrent_bitplane_joined_input_reused_page_bootstrap() -> Result<(), String>
{
    let wire = checksum_wire()?;
    for (left, previous, steps) in
        [(0u8, 162_952, 156_919), (193, 163_149, 157_116)]
    {
        let reference = expanded_capture_dense_trial(
            left,
            chunk::initialize_clustered_chunk_seeds::<true>,
        )?;
        let trial = expanded_capture_dense_trial(
            left,
            chunk::initialize_reused_page_chunk_seeds,
        )?;
        if trial.base.candidate.words != reference.base.candidate.words
            || reference.base.candidate.boot_steps != previous
        {
            return Err("reused page target plan changed".to_owned());
        }
        let base = boot_with_geometry(&trial, (1_263, steps))?;
        check_optimized_boot_trace(&trial)?;
        check_hot_pointer_trace(&trial)?;
        check_early_page_trace(&trial)?;
        for bytes in [&[][..], &[0], &[1], &[15, 16], &[255], &[1, 0, 128, 254]]
        {
            check_stream_variant(
                &base,
                &trial,
                (left, bytes),
                ReplayMode::ExpandedCapture,
            )?;
            if left == 0 {
                check_source_route_variant(&trial, &wire, bytes, true)?;
            }
        }
        if left == 0 {
            let census = (0..=u8::MAX).collect::<Vec<_>>();
            check_stream_variant(
                &base,
                &trial,
                (left, &census),
                ReplayMode::ExpandedCapture,
            )?;
            check_source_route_variant(&trial, &wire, &census, true)?;
        }
    }
    Ok(())
}

fn dense_root_trial(left: u8) -> Result<CompactStream, String> {
    use super::super::super::super::super::super::super::super as checksum;
    build_with_packing(
        left,
        (104, 56),
        (
            finish,
            chunk::initialize_reused_page_chunk_seeds,
            checksum::route_anchors_dense_roots_bounded,
            packing_expanded_capture,
        ),
        |_| Ok(()),
    )
}

fn dense_root_receipt(
    trial: &CompactStream,
) -> Result<DenseRootReceipt, String> {
    use super::super::super::super::super::super::super::super as checksum;
    // The far-word initialization rotates 21 low seed operands. Undo
    // those rotations and exclude the far words before recomputing the
    // original near-anchor plan.
    let mut initial = trial.base.candidate.words.clone();
    let far = initial.split_off(&7_300_001);
    if far.len() != 21 {
        return Err("dense root far-word count changed".to_owned());
    }
    for address in (7_175_203..=7_175_283).step_by(4) {
        let seed = initial.get_mut(&address).ok_or("missing far seed")?;
        *seed = checksum::inverse_rotation(*seed)
            .map_err(|error| format!("{error:?}"))?;
    }
    let anchors = checksum::route_anchors_dense_roots_bounded(
        malbolge::current_profile(),
        &initial,
        104,
    )
    .map_err(|error| format!("{error:?}"))?;
    Ok(anchors
        .into_iter()
        .map(|(slot, landing)| match slot {
            chunk::TargetSlot::Direct(root) => {
                (root, landing.saturating_sub(1))
            },
            chunk::TargetSlot::Page { bank, root, .. } => {
                (root, bank.saturating_sub(1))
            },
        })
        .collect())
}

fn check_dense_root_trace(trial: &CompactStream) -> Result<(), String> {
    let roots = dense_root_receipt(trial)?;
    let resets = roots
        .keys()
        .map(|&root| {
            (root.saturating_add(1)..7_174_601)
                .find(|address| {
                    address.is_multiple_of(2) && !roots.contains_key(address)
                })
                .ok_or_else(|| format!("missing protected reset for {root}"))
        })
        .collect::<Result<BTreeSet<_>, _>>()?;
    if !roots.keys().any(|root| root.is_multiple_of(2)) {
        return Err("no even target roots".to_owned());
    }
    let _order = installation_trace(trial, roots, resets)?;
    Ok(())
}

// Independently inspect boot-time writes, subsequent reads of the
// untouched return cells, and the final contents of both sets.
fn installation_trace(
    trial: &CompactStream,
    roots: BTreeMap<u32, u32>,
    resets: BTreeSet<u32>,
) -> Result<Vec<u32>, String> {
    let candidate = &trial.base.candidate;
    let mut vm = ProfileMachine::from_source(
        malbolge::current_profile(),
        &candidate.source,
        Vec::new(),
    )
    .map_err(|error| error.to_string())?;
    let mut evidence = DenseRootTrace::default();
    let outcome = vm
        .run_traced(candidate.boot_steps, &mut |step| {
            evidence.observe(step, &roots, &resets);
        })
        .map_err(|error| error.to_string())?;
    if evidence.invalid
        || evidence.installed.len() != roots.len()
        || evidence.jumped != resets
        || outcome
            != (malbolge::RunOutcome::BudgetExhausted {
                steps: candidate.boot_steps,
            })
    {
        return Err(format!(
            "installation trace: {outcome:?}, {evidence:?}, resets={resets:?}"
        ));
    }
    for (address, expected) in roots
        .into_iter()
        .chain(resets.into_iter().map(|reset| (reset, 7_174_416)))
    {
        let actual =
            vm.memory_word(address).map_err(|error| error.to_string())?;
        if actual != expected {
            return Err(format!(
                "installed word {address}: {actual} != {expected}"
            ));
        }
    }
    Ok(evidence.order)
}

fn check_ranked_directory_trace(
    reference: &CompactStream,
    trial: &CompactStream,
) -> Result<(), String> {
    // Freeze the two 48-word page banks independently of seed_directory().
    let expected = (7_176_721u32..=7_176_777)
        .step_by(2)
        .zip(
            (7_174_610u32..=7_174_946)
                .step_by(48)
                .chain((7_175_600u32..=7_176_560).step_by(48)),
        )
        .collect::<BTreeMap<_, _>>();
    let resets = (7_176_722u32..=7_176_778)
        .step_by(2)
        .collect::<BTreeSet<_>>();
    let control_order =
        installation_trace(reference, expected.clone(), resets.clone())?;
    let ranked_order = installation_trace(trial, expected, resets)?;
    if control_order.len() != 29
        || ranked_order.len() != 29
        || control_order == ranked_order
    {
        return Err(format!(
            "directory commits unchanged: {control_order:?}, {ranked_order:?}"
        ));
    }
    Ok(())
}

#[test]
fn recurrent_bitplane_joined_input_dense_root_bootstrap() -> Result<(), String>
{
    let wire = checksum_wire()?;
    for (left, previous, steps) in
        [(0u8, 156_919, 153_178), (193, 157_116, 153_236)]
    {
        let reference = expanded_capture_dense_trial(
            left,
            chunk::initialize_reused_page_chunk_seeds,
        )?;
        let trial = dense_root_trial(left)?;
        if trial.base.candidate.words != reference.base.candidate.words
            || reference.base.candidate.boot_steps != previous
        {
            return Err("dense root target plan changed".to_owned());
        }
        let base = boot_with_geometry(&trial, (1_263, steps))?;
        check_dense_root_trace(&trial)?;
        check_optimized_boot_trace(&trial)?;
        check_hot_pointer_trace(&trial)?;
        check_early_page_trace(&trial)?;
        for bytes in [&[][..], &[0], &[1], &[15, 16], &[255], &[1, 0, 128, 254]]
        {
            check_stream_variant(
                &base,
                &trial,
                (left, bytes),
                ReplayMode::ExpandedCapture,
            )?;
            if left == 0 {
                check_source_route_variant(&trial, &wire, bytes, true)?;
            }
        }
        if left == 0 {
            let census = (0..=u8::MAX).collect::<Vec<_>>();
            check_stream_variant(
                &base,
                &trial,
                (left, &census),
                ReplayMode::ExpandedCapture,
            )?;
            check_source_route_variant(&trial, &wire, &census, true)?;
        }
    }
    Ok(())
}

fn ranked_boot_trial(left: u8) -> Result<CompactStream, String> {
    use super::super::super::super::super::super::super::super as checksum;
    build_with_packing(
        left,
        (104, 56),
        (
            finish,
            chunk::initialize_ranked_boot_chunk_seeds,
            checksum::route_anchors_dense_roots_bounded,
            packing_expanded_capture,
        ),
        |_| Ok(()),
    )
}

#[test]
fn recurrent_bitplane_joined_input_ranked_bootstrap() -> Result<(), String> {
    let wire = checksum_wire()?;
    for (left, previous, steps) in
        [(0u8, 153_178, 152_728), (193, 153_236, 152_786)]
    {
        let reference = dense_root_trial(left)?;
        let trial = ranked_boot_trial(left)?;
        if trial.base.candidate.words != reference.base.candidate.words
            || reference.base.candidate.boot_steps != previous
        {
            return Err("ranked bootstrap target plan changed".to_owned());
        }
        let base = boot_with_geometry(&trial, (1_263, steps))?;
        check_dense_root_trace(&trial)?;
        check_ranked_directory_trace(&reference, &trial)?;
        check_optimized_boot_trace(&trial)?;
        check_hot_pointer_trace(&trial)?;
        check_early_page_trace(&trial)?;
        for bytes in [&[][..], &[0], &[1], &[15, 16], &[255], &[1, 0, 128, 254]]
        {
            check_stream_variant(
                &base,
                &trial,
                (left, bytes),
                ReplayMode::ExpandedCapture,
            )?;
            if left == 0 {
                check_source_route_variant(&trial, &wire, bytes, true)?;
            }
        }
        if left == 0 {
            let census = (0..=u8::MAX).collect::<Vec<_>>();
            check_stream_variant(
                &base,
                &trial,
                (left, &census),
                ReplayMode::ExpandedCapture,
            )?;
            check_source_route_variant(&trial, &wire, &census, true)?;
        }
    }
    Ok(())
}

fn check_scratch_entry_trace(
    trial: &CompactStream,
    counts: (usize, usize),
) -> Result<(), String> {
    let candidate = &trial.base.candidate;
    let mut vm = ProfileMachine::from_source(
        malbolge::current_profile(),
        &candidate.source,
        Vec::new(),
    )
    .map_err(|error| error.to_string())?;
    let mut scratch =
        ScratchEntryTrace::new(EARLY_RESET, 7_174_441, Some(7_174_417));
    let mut target = ScratchEntryTrace::new(7_174_448, 7_174_491, None);
    let mut pages = EarlyPageTrace::default();
    let outcome = vm
        .run_traced(candidate.boot_steps, &mut |step| {
            if scratch.writes == 0
                && step
                    .memory_delta
                    .data
                    .is_none_or(|write| write.address != EARLY_RESET)
            {
                pages.observe_local(step);
            }
            pages.observe_pages(step);
            scratch.observe(step);
            target.observe(step);
        })
        .map_err(|error| error.to_string())?;
    if outcome
        != (malbolge::RunOutcome::BudgetExhausted {
            steps: candidate.boot_steps,
        })
        || !scratch.complete(27, counts.0)
        || !target.complete(0, counts.1)
        || !pages.complete()
    {
        return Err(format!(
            "entry trace: {outcome:?}, {scratch:?}, {target:?}, {pages:?}"
        ));
    }
    for (address, expected) in EARLY_PAGES.into_iter().chain([
        (EARLY_ONES, ALL_ONES),
        (EARLY_RESET, 7_174_440),
        (7_174_448, 7_174_490),
    ]) {
        let actual =
            vm.memory_word(address).map_err(|error| error.to_string())?;
        if actual != expected {
            return Err(format!(
                "scratch entry word {address}: {actual} != {expected}"
            ));
        }
    }
    Ok(())
}

#[test]
fn recurrent_bitplane_joined_input_adjacent_target_entry_bootstrap()
-> Result<(), String> {
    use super::super::super::super::super::super::super::super as checksum;
    let wire = checksum_wire()?;
    for (left, previous, steps, returns, entries) in [
        (0u8, 152_728, 146_554, 662, 280),
        (193, 152_786, 146_621, 661, 281),
    ] {
        let reference = ranked_boot_trial(left)?;
        let trial = build_with_packing(
            left,
            (104, 56),
            (
                finish,
                chunk::initialize_adjacent_target_entry_chunk_seeds,
                checksum::route_anchors_dense_roots_bounded,
                packing_expanded_capture,
            ),
            |_| Ok(()),
        )?;
        if trial.base.candidate.words != reference.base.candidate.words
            || reference.base.candidate.boot_steps != previous
        {
            return Err("adjacent return changed planned memory".to_owned());
        }
        let base = boot_with_geometry(&trial, (1_263, steps))?;
        check_scratch_entry_trace(&trial, (returns, entries))?;
        check_dense_root_trace(&trial)?;
        check_optimized_boot_trace(&trial)?;
        check_hot_pointer_trace(&trial)?;
        for bytes in [&[][..], &[0], &[1], &[15, 16], &[255], &[1, 0, 128, 254]]
        {
            check_stream_variant(
                &base,
                &trial,
                (left, bytes),
                ReplayMode::ExpandedCapture,
            )?;
            if left == 0 {
                check_source_route_variant(&trial, &wire, bytes, true)?;
            }
        }
        if left == 0 {
            let census = (0..=u8::MAX).collect::<Vec<_>>();
            check_stream_variant(
                &base,
                &trial,
                (left, &census),
                ReplayMode::ExpandedCapture,
            )?;
            check_source_route_variant(&trial, &wire, &census, true)?;
        }
    }
    Ok(())
}

fn local_constant_trial(
    left: u8,
    initializer: StreamInitializer,
) -> Result<CompactStream, String> {
    use super::super::super::super::super::super::super::super as checksum;
    build_with_packing(
        left,
        (104, 56),
        (
            finish,
            initializer,
            checksum::route_anchors_dense_roots_bounded,
            packing_expanded_capture,
        ),
        |_| Ok(()),
    )
}

fn check_local_constant_trace(
    trial: &CompactStream,
    twos_jumps: usize,
) -> Result<(), String> {
    let specs = [
        LocalConstantSpec {
            address: 7_174_419,
            constant: 7_174_453,
            landing: 7_174_491,
            load_after: 3,
            transitions: &EARLY_CONSTANT_ONES_WRITES,
        },
        LocalConstantSpec {
            address: 7_174_421,
            constant: 14_348_906,
            landing: 7_174_449,
            load_after: 6,
            transitions: &EARLY_CONSTANT_TWOS_WRITES,
        },
    ];
    let candidate = &trial.base.candidate;
    let mut vm = ProfileMachine::from_source(
        malbolge::current_profile(),
        &candidate.source,
        Vec::new(),
    )
    .map_err(|error| error.to_string())?;
    let mut traces =
        [LocalConstantTrace::default(), LocalConstantTrace::default()];
    let outcome = vm
        .run_traced(candidate.boot_steps, &mut |step| {
            for (trace, spec) in traces.iter_mut().zip(&specs) {
                trace.observe(step, spec);
            }
        })
        .map_err(|error| error.to_string())?;
    if outcome
        != (malbolge::RunOutcome::BudgetExhausted {
            steps: candidate.boot_steps,
        })
        || !traces
            .iter()
            .zip(&specs)
            .zip([(50, 227, 2), (47, twos_jumps, 1)])
            .all(|((trace, spec), counts)| trace.complete(spec, counts))
    {
        return Err(format!(
            "local constant lifetime: {outcome:?}, {traces:?}"
        ));
    }
    for spec in specs {
        if vm
            .memory_word(spec.address)
            .map_err(|error| error.to_string())?
            != spec.landing.saturating_sub(1)
        {
            return Err(format!(
                "local constant was not retired at {}",
                spec.address
            ));
        }
    }
    Ok(())
}

fn check_constant_boot_variant(
    (reference_initializer, trial_initializer): (
        StreamInitializer,
        StreamInitializer,
    ),
    cases: [ConstantBootCounts; 2],
    seed_jumps: Option<usize>,
) -> Result<(), String> {
    let wire = checksum_wire()?;
    for (left, previous, steps, returns, entries, twos_jumps) in cases {
        let reference = local_constant_trial(left, reference_initializer)?;
        let trial = local_constant_trial(left, trial_initializer)?;
        if trial.base.candidate.words != reference.base.candidate.words
            || reference.base.candidate.boot_steps != previous
        {
            return Err(
                "local constant changed planned memory or control".to_owned()
            );
        }
        let base = boot_with_geometry(&trial, (1_263, steps))?;
        check_local_constant_trace(&trial, twos_jumps)?;
        check_scratch_entry_trace(&trial, (returns, entries))?;
        if let Some(jumps) = seed_jumps {
            check_seed_entry_trace(&trial, jumps)?;
        }
        check_dense_root_trace(&trial)?;
        check_optimized_boot_trace(&trial)?;
        check_hot_pointer_trace(&trial)?;
        for bytes in [&[][..], &[0], &[1], &[15, 16], &[255], &[1, 0, 128, 254]]
        {
            check_stream_variant(
                &base,
                &trial,
                (left, bytes),
                ReplayMode::ExpandedCapture,
            )?;
            if left == 0 {
                check_source_route_variant(&trial, &wire, bytes, true)?;
            }
        }
        if left == 0 {
            let census = (0..=u8::MAX).collect::<Vec<_>>();
            check_stream_variant(
                &base,
                &trial,
                (left, &census),
                ReplayMode::ExpandedCapture,
            )?;
            check_source_route_variant(&trial, &wire, &census, true)?;
        }
    }
    Ok(())
}

#[test]
fn recurrent_bitplane_joined_input_local_constant_bootstrap()
-> Result<(), String> {
    check_constant_boot_variant(
        (
            chunk::initialize_adjacent_target_entry_chunk_seeds,
            chunk::initialize_local_constant_chunk_seeds,
        ),
        [
            (0u8, 146_554, 143_422, 662, 280, 312),
            (193, 146_621, 143_489, 661, 281, 311),
        ],
        None,
    )
}

#[test]
fn recurrent_joined_combined_uniform_bootstrap() -> Result<(), String> {
    check_constant_boot_variant(
        (
            chunk::initialize_local_constant_chunk_seeds,
            chunk::initialize_combined_uniform_chunk_seeds,
        ),
        [
            (0u8, 143_422, 143_260, 849, 280, 302),
            (193, 143_489, 143_115, 837, 281, 299),
        ],
        None,
    )
}

// The local seed entry is never a loader reset. Observe its two physical
// writes and all subsequent accumulator-preserving jumps independently.
fn check_seed_entry_trace(
    trial: &CompactStream,
    jumps: usize,
) -> Result<(), String> {
    let candidate = &trial.base.candidate;
    let mut vm = ProfileMachine::from_source(
        malbolge::current_profile(),
        &candidate.source,
        Vec::new(),
    )
    .map_err(|error| error.to_string())?;
    let mut trace = ScratchEntryTrace::new(7_174_446, 7_174_475, None);
    let outcome = vm
        .run_traced(candidate.boot_steps, &mut |step| {
            trace.observe(step);
        })
        .map_err(|error| error.to_string())?;
    if outcome
        != (malbolge::RunOutcome::BudgetExhausted {
            steps: candidate.boot_steps,
        })
        || !trace.complete(0, jumps)
        || vm
            .memory_word(7_174_446)
            .map_err(|error| error.to_string())?
            != 7_174_474
    {
        return Err(format!("local seed entry: {outcome:?}, {trace:?}"));
    }
    Ok(())
}

#[test]
fn recurrent_joined_local_seed_entry_bootstrap() -> Result<(), String> {
    check_constant_boot_variant(
        (
            chunk::initialize_combined_uniform_chunk_seeds,
            chunk::initialize_local_seed_entry_chunk_seeds,
        ),
        [
            (0u8, 143_260, 142_100, 851, 280, 304),
            (193, 143_115, 141_955, 839, 281, 301),
        ],
        Some(185),
    )
}

#[test]
fn recurrent_joined_shifted_alignment_bootstrap() -> Result<(), String> {
    check_constant_boot_variant(
        (
            chunk::initialize_local_seed_entry_chunk_seeds,
            chunk::initialize_shifted_alignment_chunk_seeds,
        ),
        [
            // Late returns exclude the independently checked 27 early resets.
            (0u8, 142_100, 141_869, 826, 280, 293),
            (193, 141_955, 141_775, 823, 281, 297),
        ],
        Some(185),
    )
}

#[test]
fn recurrent_joined_variable_group_bootstrap() -> Result<(), String> {
    check_constant_boot_variant(
        (
            chunk::initialize_shifted_alignment_chunk_seeds,
            chunk::initialize_variable_group_chunk_seeds,
        ),
        [
            (0u8, 141_869, 141_389, 830, 280, 303),
            (193, 141_775, 141_455, 830, 281, 302),
        ],
        Some(185),
    )
}

#[test]
fn recurrent_joined_transformed_variable_bootstrap() -> Result<(), String> {
    check_constant_boot_variant(
        (
            chunk::initialize_variable_group_chunk_seeds,
            chunk::initialize_transformed_variable_chunk_seeds,
        ),
        [
            (0u8, 141_389, 140_614, 776, 280, 285),
            (193, 141_455, 140_780, 790, 281, 280),
        ],
        Some(185),
    )
}

#[test]
fn recurrent_joined_frontier_bootstrap() -> Result<(), String> {
    check_constant_boot_variant(
        (
            chunk::initialize_transformed_variable_chunk_seeds,
            chunk::initialize_frontier_chunk_seeds,
        ),
        [
            (0u8, 140_614, 140_508, 788, 280, 296),
            (193, 140_780, 140_574, 788, 281, 295),
        ],
        Some(185),
    )
}

// The terminal's first two LEFT dispatches use adjacent slots. Exchange
// their targets and move one inert instruction from the second visit to
// the first. Arithmetic, I/O, halt and instruction count remain unchanged.
fn terminal_padding_variant() -> Result<CompactStream, String> {
    let route = route_probe()?;
    let left = super::super::LEFT;
    let mut trial = build_with_word_mutation(
        0,
        (80, 32),
        (finish, chunk::initialize_shortcut_chunk_seeds),
        |words| {
            let first = words
                .get_mut(&left.saturating_add(5))
                .ok_or("first terminal left dispatch")?;
            if *first != route.output_copy_word.saturating_sub(1) {
                return Err("unexpected first terminal dispatch".to_owned());
            }
            let original = *first;
            *first = route.output_constants.saturating_add(19);
            let second = words
                .get_mut(&left.saturating_add(6))
                .ok_or("second terminal left dispatch")?;
            if *second != route.output_constants.saturating_add(19) {
                return Err("unexpected second terminal dispatch".to_owned());
            }
            *second = original;
            Ok(())
        },
    )?;
    move_terminal_padding(&mut trial, &route)?;
    Ok(trial)
}

fn move_terminal_padding(
    trial: &mut CompactStream,
    route: &SourceRecurrentPackedRouteProbe,
) -> Result<(), String> {
    let start = route.output_entry.saturating_add(8);
    let end = route.output_entry.saturating_add(38);
    let original = trial
        .base
        .candidate
        .source
        .get(
            usize::try_from(start).map_err(|error| format!("start {error}"))?
                ..usize::try_from(end)
                    .map_err(|error| format!("end {error}"))?,
        )
        .ok_or("terminal code interval")?;
    let mut opcodes = (start..end)
        .zip(original)
        .map(|(address, &cell)| {
            malbolge::decode_profile_instruction(u32::from(cell), address)
                .ok_or_else(|| "terminal opcode".to_owned())
        })
        .collect::<Result<Vec<_>, _>>()?;
    if opcodes.first() != Some(&b'j') || opcodes.last() != Some(&b'o') {
        return Err("unexpected terminal padding shape".to_owned());
    }
    opcodes.rotate_right(1);
    for (address, opcode) in (start..end).zip(opcodes) {
        let cell = (33..=126u8)
            .find(|&byte| {
                malbolge::decode_profile_instruction(u32::from(byte), address)
                    == Some(opcode)
            })
            .ok_or("terminal padding encoding")?;
        *trial
            .base
            .candidate
            .source
            .get_mut(
                usize::try_from(address)
                    .map_err(|error| format!("code {error}"))?,
            )
            .ok_or("terminal padding source")? = cell;
    }
    Ok(())
}

#[test]
fn recurrent_bitplane_joined_input_refuses_alternate_terminal_padding()
-> Result<(), String> {
    let trial = terminal_padding_variant()?;
    let wire = checksum_wire()?;
    let route = route_probe()?;
    for bytes in [&[][..], &[0], &[1], &[255, 0, 128, 254]] {
        let (state, incoming) =
            packed_probe(&trial, &wire, bytes, (read_steps, EOF_STEPS))?;
        let proof = super::super::verify_source_recurrent_packed_state(&state)
            .map_err(|error| format!("padding state replay: {error:?}"))?;
        check_packed_receipt(&proof, &state, incoming)?;
        check_high_refusal(
            &state,
            &route,
            SourceRecurrentIoError::InvalidTransitionBinding,
            "alternate terminal padding",
        )?;
    }
    Ok(())
}

#[test]
fn recurrent_bitplane_joined_input_refuses_unvisited_terminal_relocations()
-> Result<(), String> {
    let wire = checksum_wire()?;
    let route = route_probe()?;
    let left = super::super::LEFT;
    let copy = route.output_copy_word;
    let constants = route.output_constants;
    // Independently list the physical preparation words. Stop immediately
    // after the first real input: none has been read by the terminal yet.
    for address in [
        route.eof_route.saturating_add(2),
        constants.saturating_add(1),
        constants.saturating_add(5),
        constants.saturating_add(9),
        constants.saturating_add(13),
        constants.saturating_add(17),
        constants.saturating_add(21),
        constants.saturating_add(25),
        left.saturating_add(5),
        left.saturating_add(6),
        left.saturating_add(7),
        left.saturating_add(8),
        copy.saturating_add(1),
        copy.saturating_add(2),
        copy.saturating_add(3),
        copy.saturating_add(4),
        route.output_stage_word.saturating_add(1),
    ] {
        check_unvisited_relocation(&wire, &route, address)?;
    }
    Ok(())
}

fn check_unvisited_relocation(
    wire: &[u8],
    route: &SourceRecurrentPackedRouteProbe,
    address: u32,
) -> Result<(), String> {
    check_relocation_offset(wire, route, address, 1)
}

fn check_relocation_offset(
    wire: &[u8],
    route: &SourceRecurrentPackedRouteProbe,
    address: u32,
    offset: u32,
) -> Result<(), String> {
    let (packing_plan, intervals): (
        super::super::super::PackingPlan,
        super::super::IoIntervals,
    ) = if route.expanded_capture_entry.is_some() {
        (packing_expanded_capture, (expanded_capture_read_steps, 152))
    } else {
        (packing, (read_steps, EOF_STEPS))
    };
    let trial = build_with_packing(
        0,
        (80, 32),
        (
            finish,
            chunk::initialize_shortcut_chunk_seeds,
            super::super::super::super::route_anchors_bounded,
            packing_plan,
        ),
        |words| {
            let word = words.get_mut(&address).ok_or("unvisited relocation")?;
            *word = word.saturating_add(offset);
            Ok(())
        },
    )?;
    let (mut state, _) = packed_probe(&trial, wire, &[0], intervals)?;
    state.io.step_budget = trial.base.candidate.boot_steps.saturating_add(2);
    let mut vm = ProfileMachine::from_source(
        malbolge::current_profile(),
        state.io.physical_source,
        vec![0],
    )
    .map_err(|error| error.to_string())?;
    let outcome = vm
        .run(state.io.step_budget)
        .map_err(|error| error.to_string())?;
    if outcome
        != (malbolge::RunOutcome::BudgetExhausted {
            steps: state.io.step_budget,
        })
        || vm.input_consumed() != 1
        || vm.registers().code_pointer != state.input_address.saturating_add(1)
        || vm
            .memory()
            .get(usize::try_from(address).map_err(|error| error.to_string())?)
            != trial.base.candidate.words.get(&address)
    {
        return Err(format!("unvisited relocation boundary {address}"));
    }
    drop(vm);
    let packed = super::super::verify_source_recurrent_packed_state(&state);
    if packed != Err(SourceRecurrentIoError::GuestBudgetExhausted) {
        return Err(format!(
            "wrong truncated state replay at {address}: {packed:?}"
        ));
    }
    check_high_refusal(
        &state,
        route,
        SourceRecurrentIoError::GuestTransitionMismatch,
        &format!("unvisited relocation {address}"),
    )
}

#[test]
fn recurrent_bitplane_joined_input_refuses_unvisited_input_return()
-> Result<(), String> {
    let wire = checksum_wire()?;
    for expanded in [false, true] {
        let route = route_probe_variant(expanded)?;
        let start = route.capture_entry_tape;
        let tape = route.capture_restore_tape;
        let operand = route.capture_word;
        // Each mutation is materialized by the actual bootstrap. Stop
        // exactly after the first read, before either envelope restores.
        for address in [
            route.input_word.saturating_add(1),
            route.input_route.saturating_add(3),
            start,
            start.saturating_add(1),
            start.saturating_add(2),
            tape,
            tape.saturating_add(1),
            tape.saturating_add(2),
            tape.saturating_add(3),
            tape.saturating_add(4),
            operand.saturating_sub(2),
            operand.saturating_sub(1),
            operand.saturating_add(3),
        ] {
            check_unvisited_relocation(&wire, &route, address)?;
        }
        if expanded {
            for address in
                [operand.saturating_add(24), operand.saturating_add(25)]
            {
                check_unvisited_relocation(&wire, &route, address)?;
            }
        }
    }
    Ok(())
}

fn reached_input_restoration_targets(
    trial: &CompactStream,
    route: &SourceRecurrentPackedRouteProbe,
) -> Result<BTreeSet<u32>, String> {
    let candidate = &trial.base.candidate;
    let mut vm = ProfileMachine::from_source(
        malbolge::current_profile(),
        &candidate.source,
        vec![0],
    )
    .map_err(|error| error.to_string())?;
    let boot = vm
        .run(candidate.boot_steps)
        .map_err(|error| error.to_string())?;
    if boot
        != (malbolge::RunOutcome::BudgetExhausted {
            steps: candidate.boot_steps,
        })
        || vm.input_consumed() != 0
    {
        return Err("not at first-input bootstrap boundary".into());
    }
    let input = route.input_route.saturating_add(3)..route.capture_entry_tape;
    let capture =
        route.capture_entry_tape.saturating_add(2)..route.capture_restore_tape;
    let mut targets = BTreeSet::new();
    let outcome = vm
        .run_traced(500, &mut |step| {
            if step.decoded == Some(b'i')
                && let Some(read) = step.memory_reads.data
                && (input.contains(&read.address)
                    || (route.expanded_capture_entry.is_none()
                        && capture.contains(&read.address)))
            {
                let _inserted = targets.insert(read.address);
            }
        })
        .map_err(|error| error.to_string())?;
    if outcome != (malbolge::RunOutcome::BudgetExhausted { steps: 500 })
        || vm.input_consumed() != 1
        || !targets.contains(&input.start)
        || (route.expanded_capture_entry.is_none()
            && !targets.contains(&capture.start))
    {
        return Err("incomplete restoration trace".into());
    }
    Ok(targets)
}

#[test]
fn recurrent_bitplane_joined_input_restoration_target_census()
-> Result<(), String> {
    let wire = checksum_wire()?;
    for (expanded, expected) in [(false, 146), (true, 11)] {
        let route = route_probe_variant(expanded)?;
        let trial = if expanded {
            expanded_capture_trial(0)?
        } else {
            build(0)?
        };
        let targets = reached_input_restoration_targets(&trial, &route)?;
        if targets.len() != expected {
            return Err(format!(
                "restoration target count ({expanded}): {} != {expected}",
                targets.len()
            ));
        }
        drop(trial);
        for address in targets {
            // A target outside either envelope cannot be an equivalent
            // restoration schedule even when its runtime is never reached.
            check_relocation_offset(&wire, &route, address, 64)?;
        }
    }
    Ok(())
}

fn uniform_seed_class(address: u32) -> Option<usize> {
    if !(UNIFORM_SEED_START..UNIFORM_SEED_END).contains(&address)
        || address.is_multiple_of(2)
    {
        return None;
    }
    if address < UNIFORM_SEED_PAIR_END {
        (address.saturating_sub(UNIFORM_SEED_START).rem_euclid(4) == 2)
            .then_some(0)
    } else {
        Some(2)
    }
}

// Scalar ternary fixed-point oracle, not the construction's seed selector:
// A=0 preserves the digits one and two; A=all ones preserves zero and two.
fn uniform_preserves_seed(mut word: u32, uniform: u32) -> bool {
    let forbidden = match uniform {
        0 => 0,
        ALL_ONES => 1,
        _ => return false,
    };
    for _ in 0u32..15 {
        if word.rem_euclid(3) == forbidden {
            return false;
        }
        word = word.div_euclid(3);
    }
    word == 0
}

fn uniform_seed_trace(
    trial: &CompactStream,
) -> Result<UniformSeedReceipt, String> {
    let candidate = &trial.base.candidate;
    let mut vm = ProfileMachine::from_source(
        malbolge::current_profile(),
        &candidate.source,
        Vec::new(),
    )
    .map_err(|error| error.to_string())?;
    let mut evidence = UniformSeedTrace::default();
    let outcome = vm
        .run_traced(candidate.boot_steps, &mut |step| {
            evidence.observe(step, &candidate.words);
        })
        .map_err(|error| error.to_string())?;
    if evidence.invalid
        || !evidence.late
        || evidence.pending.is_some()
        || outcome
            != (malbolge::RunOutcome::BudgetExhausted {
                steps: candidate.boot_steps,
            })
    {
        return Err(format!("uniform seed trace: {outcome:?}, {evidence:?}"));
    }
    Ok((vm, evidence))
}

fn check_uniform_seed_bank(
    reference: &ProfileMachine,
    variant: &ProfileMachine,
) -> Result<(), String> {
    for address in UNIFORM_SEED_START..UNIFORM_SEED_END {
        let before = reference
            .memory_word(address)
            .map_err(|error| error.to_string())?;
        let after = variant
            .memory_word(address)
            .map_err(|error| error.to_string())?;
        if before != after {
            return Err(format!(
                "seed bank changed at M{address}: {before} != {after}"
            ));
        }
    }
    Ok(())
}

fn check_omitted_uniform_seed(
    trial: &CompactStream,
    witness: UniformSeedWitness,
) -> Result<(), String> {
    let candidate = &trial.base.candidate;
    let mut source = candidate.source.clone();
    let cell = source
        .get_mut(
            usize::try_from(witness.code).map_err(|error| error.to_string())?,
        )
        .ok_or("uniform seed code site missing")?;
    if malbolge::decode_profile_instruction(u32::from(*cell), witness.code)
        != Some(b'p')
    {
        return Err(
            "uniform seed witness did not reach a crazy fold".to_owned()
        );
    }
    *cell = (33..=126u8)
        .find(|&byte| {
            malbolge::decode_profile_instruction(u32::from(byte), witness.code)
                == Some(b'o')
        })
        .ok_or("uniform seed omission encoding")?;
    let mut vm = ProfileMachine::from_source(
        malbolge::current_profile(),
        &source,
        Vec::new(),
    )
    .map_err(|error| error.to_string())?;
    let outcome = vm
        .run(candidate.boot_steps)
        .map_err(|error| error.to_string())?;
    let actual = vm
        .memory_word(witness.target)
        .map_err(|error| error.to_string())?;
    if outcome
        != (malbolge::RunOutcome::BudgetExhausted {
            steps: candidate.boot_steps,
        })
        || actual == witness.expected
    {
        return Err(format!(
            "omitted seed fold control: {outcome:?}; M{}={actual} (valid {})",
            witness.target, witness.expected
        ));
    }
    Ok(())
}

#[test]
fn recurrent_joined_uniform_seed_trace() -> Result<(), String> {
    for (left, (previous, steps, code)) in [
        (0u8, (140_508, 139_917, 96_808)),
        (193, (140_574, 139_983, 96_874)),
    ] {
        let reference =
            local_constant_trial(left, chunk::initialize_frontier_chunk_seeds)?;
        let trial = local_constant_trial(
            left,
            chunk::initialize_uniform_seed_chunk_seeds,
        )?;
        if reference.base.candidate.boot_steps != previous
            || trial.base.candidate.boot_steps != steps
            || reference.base.candidate.words != trial.base.candidate.words
        {
            return Err(
                "uniform seed variant changed fixed geometry".to_owned()
            );
        }
        let (before, original_trace) = uniform_seed_trace(&reference)?;
        let (after, trace) = uniform_seed_trace(&trial)?;
        if original_trace.counts != [0; 4]
            || original_trace.first.is_some()
            || trace.counts != [9, 0, 4, 10]
        {
            return Err(format!(
                "uniform seed census: {original_trace:?} -> {trace:?}"
            ));
        }
        let witness = trace.first.ok_or("no uniform seed witness")?;
        if witness
            != (UniformSeedWitness {
                code,
                expected: 14_348_826,
                target: 7_175_265,
            })
        {
            return Err(format!("first uniform seed witness: {witness:?}"));
        }
        check_uniform_seed_bank(&before, &after)?;
        check_omitted_uniform_seed(&trial, witness)?;
    }
    Ok(())
}

#[test]
fn recurrent_joined_uniform_seed_bootstrap() -> Result<(), String> {
    check_constant_boot_variant(
        (
            chunk::initialize_frontier_chunk_seeds,
            chunk::initialize_uniform_seed_chunk_seeds,
        ),
        [
            (0u8, 140_508, 139_917, 788, 280, 296),
            (193, 140_574, 139_983, 788, 281, 295),
        ],
        Some(185),
    )
}

fn reset_shortcut_trace(
    trial: &CompactStream,
) -> Result<ResetShortcutReceipt, String> {
    let candidate = &trial.base.candidate;
    let mut machine = ProfileMachine::from_source(
        malbolge::current_profile(),
        &candidate.source,
        Vec::new(),
    )
    .map_err(|error| error.to_string())?;
    let mut trace = ResetShortcutTrace::default();
    let outcome = machine
        .run_traced(candidate.boot_steps, &mut |step| trace.observe(step))
        .map_err(|error| error.to_string())?;
    if outcome
        != (malbolge::RunOutcome::BudgetExhausted {
            steps: candidate.boot_steps,
        })
        || trace.invalid
        || !trace.late
    {
        return Err(format!("late shortcut trace: {outcome:?}; {trace:?}"));
    }
    Ok((machine, trace))
}

#[test]
fn recurrent_joined_reset_shortcut_trace() -> Result<(), String> {
    for (left, reference_steps, steps, site) in [
        (0u8, 139_917, 139_597, 87_384),
        (193, 139_983, 139_663, 87_471),
    ] {
        let reference = local_constant_trial(
            left,
            chunk::initialize_uniform_seed_chunk_seeds,
        )?;
        let trial = local_constant_trial(
            left,
            chunk::initialize_reset_shortcut_chunk_seeds,
        )?;
        if reference.base.candidate.boot_steps != reference_steps
            || trial.base.candidate.words != reference.base.candidate.words
        {
            return Err("reset shortcut plan drifted".to_owned());
        }
        let _base = boot_with_geometry(&trial, (1_263, steps))?;
        let (before, original) = reset_shortcut_trace(&reference)?;
        let (after, trace) = reset_shortcut_trace(&trial)?;
        check_uniform_seed_bank(&before, &after)?;
        if original.counts != [0; 2]
            || original.first.is_some()
            || trace.counts != [51, 10]
            || trace.first != Some(site)
        {
            return Err(format!(
                "reset shortcut census: {original:?} -> {trace:?}"
            ));
        }
        check_omitted_reset_shortcut(&trial, site)?;
    }
    Ok(())
}

fn check_omitted_reset_shortcut(
    trial: &CompactStream,
    site: u32,
) -> Result<(), String> {
    let candidate = &trial.base.candidate;
    let mut source = candidate.source.clone();
    let cell = source
        .get_mut(usize::try_from(site).map_err(|error| error.to_string())?)
        .ok_or("missing shortcut code cell")?;
    if malbolge::decode_profile_instruction(u32::from(*cell), site)
        != Some(b'j')
    {
        return Err("shortcut site was not a relocation".to_owned());
    }
    *cell = (33..=126u8)
        .find(|&byte| {
            malbolge::decode_profile_instruction(u32::from(byte), site)
                == Some(b'o')
        })
        .ok_or("missing shortcut omission encoding")?;
    let mut machine = ProfileMachine::from_source(
        malbolge::current_profile(),
        &source,
        Vec::new(),
    )
    .map_err(|error| error.to_string())?;
    if machine.run(candidate.boot_steps)
        != Ok(malbolge::RunOutcome::BudgetExhausted {
            steps: candidate.boot_steps,
        })
    {
        return Ok(());
    }
    for (&address, &expected) in &candidate.words {
        if machine
            .memory_word(address)
            .map_err(|error| error.to_string())?
            != expected
        {
            return Ok(());
        }
    }
    Err("omitted shortcut still booted the complete target image".to_owned())
}

#[test]
fn recurrent_joined_reset_shortcut_bootstrap() -> Result<(), String> {
    check_constant_boot_variant(
        (
            chunk::initialize_uniform_seed_chunk_seeds,
            chunk::initialize_reset_shortcut_chunk_seeds,
        ),
        [
            (0u8, 139_917, 139_597, 788, 280, 296),
            (193, 139_983, 139_663, 788, 281, 295),
        ],
        Some(185),
    )
}

#[test]
fn recurrent_joined_ranked_seed_trace() -> Result<(), String> {
    for (left, previous, steps, site) in [
        (0u8, 139_597, 138_912, 87_384),
        (193, 139_663, 138_978, 87_471),
    ] {
        let reference = local_constant_trial(
            left,
            chunk::initialize_reset_shortcut_chunk_seeds,
        )?;
        let trial = local_constant_trial(
            left,
            chunk::initialize_ranked_seed_chunk_seeds,
        )?;
        if reference.base.candidate.boot_steps != previous
            || trial.base.candidate.words != reference.base.candidate.words
        {
            return Err("ranked seed plan drifted".to_owned());
        }
        let _base = boot_with_geometry(&trial, (1_263, steps))?;
        let (before, reference_trace) = reset_shortcut_trace(&reference)?;
        let (after, trial_trace) = reset_shortcut_trace(&trial)?;
        check_uniform_seed_bank(&before, &after)?;
        if reference_trace.counts != [51, 10]
            || trial_trace.counts != [43, 24]
            || reference_trace.first != Some(site)
            || trial_trace.first != Some(site)
        {
            return Err(format!(
                "ranked shortcut census: {reference_trace:?} -> {trial_trace:?}"
            ));
        }
    }
    Ok(())
}

#[test]
fn recurrent_joined_ranked_seed_bootstrap() -> Result<(), String> {
    check_constant_boot_variant(
        (
            chunk::initialize_reset_shortcut_chunk_seeds,
            chunk::initialize_ranked_seed_chunk_seeds,
        ),
        [
            (0u8, 139_597, 138_912, 788, 280, 296),
            (193, 139_663, 138_978, 788, 281, 295),
        ],
        Some(185),
    )
}

// Treat each pair and each reversible slot as a separate inventory item;
// all gap/return cells must remain at their original physical addresses.
fn ranked_slot_inventory(
    vm: &ProfileMachine,
) -> Result<RankedSeedInventory, String> {
    let word =
        |address| vm.memory_word(address).map_err(|error| error.to_string());
    let mut pairs = (UNIFORM_SEED_START..UNIFORM_SEED_PAIR_END)
        .step_by(4)
        .map(|address| {
            if word(address.saturating_add(1))? != 7_174_416
                || word(address.saturating_add(3))? != 7_174_490
            {
                return Err("paired seed return/reset changed".to_owned());
            }
            Ok((word(address)?, word(address.saturating_add(2))?))
        })
        .collect::<Result<Vec<_>, _>>()?;
    pairs.sort_unstable();
    let mut singles = Vec::new();
    for (start, end) in [
        (UNIFORM_SEED_PAIR_END, UNIFORM_SEED_END),
        (7_175_601, 7_176_586),
    ] {
        for address in (start..end).step_by(2) {
            singles.push(word(address)?);
            if word(address.saturating_add(1))? != 7_174_416 {
                return Err(format!(
                    "reversible seed reset changed at {address}"
                ));
            }
        }
    }
    singles.sort_unstable();
    Ok((pairs, singles))
}

fn check_ranked_slot_inventory(
    reference: &ProfileMachine,
    ranked: &ProfileMachine,
) -> Result<(), String> {
    if ranked_slot_inventory(reference)? != ranked_slot_inventory(ranked)? {
        return Err("ranked slot inventory differs from reference".to_owned());
    }
    let mut changed = 0usize;
    for address in (UNIFORM_SEED_START..UNIFORM_SEED_END).step_by(2) {
        let before = reference
            .memory_word(address)
            .map_err(|error| error.to_string())?;
        let after = ranked
            .memory_word(address)
            .map_err(|error| error.to_string())?;
        changed = changed.saturating_add(usize::from(before != after));
    }
    if changed == 0 {
        return Err("ranked slot trial did not change allocation".to_owned());
    }
    Ok(())
}

#[test]
fn recurrent_joined_ranked_slots_bootstrap() -> Result<(), String> {
    let wire = checksum_wire()?;
    for (left, before, steps) in
        [(0u8, 138_912, 138_502), (193, 138_978, 138_568)]
    {
        let reference = local_constant_trial(
            left,
            chunk::initialize_ranked_seed_chunk_seeds,
        )?;
        let trial = local_constant_trial(
            left,
            chunk::initialize_ranked_slots_chunk_seeds,
        )?;
        if trial.base.candidate.words != reference.base.candidate.words
            || reference.base.candidate.boot_steps != before
        {
            return Err("ranked slot trial changed target plan".into());
        }
        let original = boot_with_geometry(&reference, (1_263, before))?;
        let base = boot_with_geometry(&trial, (1_263, steps))?;
        check_ranked_slot_inventory(&original, &base)?;
        check_dense_root_trace(&trial)?;
        check_optimized_boot_trace(&trial)?;
        check_hot_pointer_trace(&trial)?;
        let (_, trace) = uniform_seed_trace(&trial)?;
        let witness = trace
            .first
            .ok_or("ranked slot trial lost uniform seed evidence")?;
        check_omitted_uniform_seed(&trial, witness)?;
        for bytes in [&[][..], &[0], &[1], &[15, 16], &[255], &[1, 0, 128, 254]]
        {
            check_stream_variant(
                &base,
                &trial,
                (left, bytes),
                ReplayMode::ExpandedCapture,
            )?;
            if left == 0 {
                check_source_route_variant(&trial, &wire, bytes, true)?;
            }
        }
        if left == 0 {
            let census = (0..=u8::MAX).collect::<Vec<_>>();
            check_stream_variant(
                &base,
                &trial,
                (left, &census),
                ReplayMode::ExpandedCapture,
            )?;
            check_source_route_variant(&trial, &wire, &census, true)?;
        }
    }
    Ok(())
}

#[test]
fn recurrent_joined_compact_sweep_bootstrap() -> Result<(), String> {
    let wire = checksum_wire()?;
    for (left, before, steps) in
        [(0u8, 138_502, 138_034), (193, 138_568, 138_100)]
    {
        let reference = local_constant_trial(
            left,
            chunk::initialize_ranked_slots_chunk_seeds,
        )?;
        let trial = local_constant_trial(
            left,
            chunk::initialize_compact_sweep_chunk_seeds,
        )?;
        if trial.base.candidate.words != reference.base.candidate.words {
            return Err("compact sweep changed target plan".into());
        }
        let original = boot_with_geometry(&reference, (1_263, before))?;
        let base = boot_with_geometry(&trial, (1_263, steps))?;
        if ranked_slot_inventory(&original)? != ranked_slot_inventory(&base)? {
            return Err("compact sweep changed seed inventory".into());
        }
        check_dense_root_trace(&trial)?;
        check_optimized_boot_trace(&trial)?;
        check_hot_pointer_trace(&trial)?;
        let (_, trace) = uniform_seed_trace(&trial)?;
        let witness = trace
            .first
            .ok_or("compact sweep lost uniform seed evidence")?;
        check_omitted_uniform_seed(&trial, witness)?;
        for bytes in [&[][..], &[0], &[1], &[15, 16], &[255], &[1, 0, 128, 254]]
        {
            check_stream_variant(
                &base,
                &trial,
                (left, bytes),
                ReplayMode::ExpandedCapture,
            )?;
            if left == 0 {
                check_source_route_variant(&trial, &wire, bytes, true)?;
            }
        }
        if left == 0 {
            let census = (0..=u8::MAX).collect::<Vec<_>>();
            check_stream_variant(
                &base,
                &trial,
                (left, &census),
                ReplayMode::ExpandedCapture,
            )?;
            check_source_route_variant(&trial, &wire, &census, true)?;
        }
    }
    Ok(())
}

#[test]
fn recurrent_joined_parity_frontier_bootstrap() -> Result<(), String> {
    let wire = checksum_wire()?;
    for (left, previous, steps) in
        [(0u8, 138_034, 136_237), (193, 138_100, 136_048)]
    {
        let reference = local_constant_trial(
            left,
            chunk::initialize_compact_sweep_chunk_seeds,
        )?;
        let trial = local_constant_trial(
            left,
            chunk::initialize_parity_frontier_chunk_seeds,
        )?;
        if trial.base.candidate.words != reference.base.candidate.words
            || reference.base.candidate.boot_steps != previous
            || trial.base.candidate.boot_steps != steps
        {
            return Err(format!(
                "parity frontier {left}: {steps} vs {previous}"
            ));
        }
        let original = boot_with_geometry(&reference, (1_263, previous))?;
        let base = boot_with_geometry(&trial, (1_263, steps))?;
        if original.registers() != base.registers()
            || ranked_slot_inventory(&original)?
                != ranked_slot_inventory(&base)?
        {
            return Err(
                "parity frontier changed register or seed inventory".into()
            );
        }
        for bytes in [&[][..], &[0], &[1], &[15, 16], &[255], &[1, 0, 128, 254]]
        {
            check_stream_variant(
                &base,
                &trial,
                (left, bytes),
                ReplayMode::ExpandedCapture,
            )?;
            if left == 0 {
                check_source_route_variant(&trial, &wire, bytes, true)?;
            }
        }
        if left == 0 {
            let census = (0..=u8::MAX).collect::<Vec<_>>();
            check_stream_variant(
                &base,
                &trial,
                (left, &census),
                ReplayMode::ExpandedCapture,
            )?;
            check_source_route_variant(&trial, &wire, &census, true)?;
        }
    }
    Ok(())
}

#[test]
fn recurrent_joined_partial_parity_bootstrap() -> Result<(), String> {
    let wire = checksum_wire()?;
    for (left, previous, steps) in
        [(0u8, 136_237, 134_134), (193, 136_048, 134_185)]
    {
        let reference = local_constant_trial(
            left,
            chunk::initialize_parity_frontier_chunk_seeds,
        )?;
        let trial = local_constant_trial(
            left,
            chunk::initialize_partial_parity_chunk_seeds,
        )?;
        if trial.base.candidate.words != reference.base.candidate.words
            || reference.base.candidate.boot_steps != previous
            || trial.base.candidate.boot_steps != steps
        {
            return Err(format!(
                "partial parity {left}: {steps} vs {previous}"
            ));
        }
        let original = boot_with_geometry(&reference, (1_263, previous))?;
        let base = boot_with_geometry(&trial, (1_263, steps))?;
        if original.registers() != base.registers()
            || ranked_slot_inventory(&original)?
                != ranked_slot_inventory(&base)?
        {
            return Err(
                "partial parity changed register or seed inventory".into()
            );
        }
        for bytes in [&[][..], &[0], &[1], &[15, 16], &[255], &[1, 0, 128, 254]]
        {
            check_stream_variant(
                &base,
                &trial,
                (left, bytes),
                ReplayMode::ExpandedCapture,
            )?;
            if left == 0 {
                check_source_route_variant(&trial, &wire, bytes, true)?;
            }
        }
        if left == 0 {
            let census = (0..=u8::MAX).collect::<Vec<_>>();
            check_stream_variant(
                &base,
                &trial,
                (left, &census),
                ReplayMode::ExpandedCapture,
            )?;
            check_source_route_variant(&trial, &wire, &census, true)?;
        }
    }
    Ok(())
}

fn check_compact_boot_census(
    trial: &CompactStream,
    expected_counts: CompactBootCounts,
) -> Result<(), String> {
    let (steps, op_counts, target_counts, hot_walks, hot_origins) =
        expected_counts;
    let _base = boot_with_geometry(trial, (1_263, steps))?;
    let candidate = &trial.base.candidate;
    let mut vm = ProfileMachine::from_source(
        malbolge::current_profile(),
        &candidate.source,
        Vec::new(),
    )
    .map_err(|error| error.to_string())?;
    let mut census = CompactBootCensus::default();
    let outcome = vm
        .run_traced(steps, &mut |step| census.observe(step, &candidate.words))
        .map_err(|error| error.to_string())?;
    let operations =
        BTreeMap::from_iter((*b"*ijop").into_iter().zip(op_counts));
    let [once, twice] = target_counts;
    let distribution = BTreeMap::from([
        (1, once),
        (2, twice),
        (3, 207),
        (4, 102),
        (5, 104),
        (6, 46),
        (7, 20),
        (22, 1),
    ]);
    if census.invalid
        || outcome != (malbolge::RunOutcome::BudgetExhausted { steps })
        || census.operations != operations
        || census.target_visits.len() != candidate.words.len()
        || census.visit_distribution() != distribution
        || census.hot_walks != hot_walks
    {
        return Err(format!(
            "compact boot census differs: {outcome:?}, {census:?}"
        ));
    }
    check_compact_walk_origins(&census, hot_origins)
}

// Rank the costs of *all* no-op runs by their actual origin. Distinct
// endpoints from the same origin must not hide the cumulative work.
fn check_compact_walk_origins(
    census: &CompactBootCensus,
    counts: [usize; 5],
) -> Result<(), String> {
    let origins = [7_174_442u32, 7_174_417, 7_176_587, 7_174_491, 7_174_472];
    let expected = counts.into_iter().zip(origins).collect::<Vec<_>>();
    let mut ranked = census
        .walk_origins
        .iter()
        .map(|(&origin, &cost)| (cost, origin))
        .collect::<Vec<_>>();
    ranked.sort_unstable_by(|left, right| right.cmp(left));
    let no_ops = census
        .operations
        .get(&b'o')
        .copied()
        .ok_or("missing no-op total")?;
    if ranked.get(..expected.len()) != Some(expected.as_slice())
        || census.walk_origins.len() != 1_702
        || census.walk_cells.len() != 2_843
        || census.walk_origins.values().sum::<usize>() != no_ops
        || census.walk_cells.values().sum::<usize>() != no_ops
    {
        return Err(format!(
            "walk origin/cell census mismatch: {:?}",
            ranked.get(..expected.len())
        ));
    }
    Ok(())
}

#[test]
fn compact_sweep_bootstrap_instruction_census() -> Result<(), String> {
    for (left, steps, operations, target_counts, hot_walks, hot_origins) in [
        (
            0u8,
            138_034,
            [8_453, 2, 19_486, 99_640, 10_453],
            [179, 604],
            511,
            [10_827, 10_754, 7_232, 5_462, 3_307],
        ),
        (
            193,
            138_100,
            [8_469, 2, 19_501, 99_672, 10_456],
            [178, 605],
            512,
            [10_840, 10_762, 7_232, 5_453, 3_302],
        ),
    ] {
        let trial = local_constant_trial(
            left,
            chunk::initialize_compact_sweep_chunk_seeds,
        )?;
        check_compact_boot_census(
            &trial,
            (steps, operations, target_counts, hot_walks, hot_origins),
        )?;
    }
    Ok(())
}
