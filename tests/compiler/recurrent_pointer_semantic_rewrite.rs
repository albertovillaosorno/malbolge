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
//   - Test-only arithmetic rewrite of the retained compact bootstrap.
// - Must-Not:
//   - Authorize publication or claim a canonical compiler construction.
// - Allows:
//   - Inputs: frozen initial states and observed expanded-memory words.
//   - Outputs: normative boot, register, memory, stream, and route receipts.
//   - Side effects: isolated candidate source mutation and VM execution.

#[path = "recurrent_scratch_transfer.rs"]
mod scratch_transfer;

use core::ops::Bound::{Excluded, Unbounded};
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::iter::once;

use malbolge::ProfileMachine;

use super::super::{StreamInitializer, ranked_slot_inventory};
use super::{
    CompactStream, PREFIX_STEPS, ReencodedBoot, ReplayMode, boot_with_geometry,
    check_source_route_variant, check_stream_variant, checksum_wire, chunk,
    install_route, local_constant_trial, proposed_route, route_domain,
};

type NetWord = (u32, u32, u32);
type NetWrites = BTreeMap<u32, (u32, u32)>;
type OperandLoads = BTreeSet<(u32, u8)>;
type RewritePolicy = ((u32, bool), bool);
type PassCounts = (usize, (usize, usize, usize, usize));
type TransferCounts = (usize, usize, usize);
type ChainedCensus = (usize, Vec<PassCounts>, TransferCounts, TransferCounts);
type ParityReplay = (CompactStream, ProfileMachine, BTreeMap<u32, u32>);

#[derive(Clone, Copy)]
enum Replacement {
    Load {
        value: u32,
        opcode: u8,
        target: Option<u32>,
    },
    Pair {
        first: (u32, u8, u32),
        second: (u32, u8),
        load: Option<(u32, u8)>,
    },
    Single(u32, u8),
}

#[derive(Default)]
struct Emission {
    alternate_operands: usize,
    data: u32,
    ops: Vec<u8>,
}

struct EmissionContext<'context> {
    nodes: &'context BTreeSet<u32>,
    plan: &'context RewritePlan,
    retained: &'context BTreeMap<usize, malbolge::ProfileStepTrace>,
    targets: &'context BTreeMap<usize, u32>,
}

#[derive(Clone)]
struct ObservedOperation {
    loads: OperandLoads,
    step: usize,
    trace: malbolge::ProfileStepTrace,
}

#[derive(Clone, Copy, Default)]
struct Rewrite {
    length: usize,
    must_keep_next: bool,
    replacement: Option<Replacement>,
}

struct RewritePlan {
    omitted: BTreeSet<usize>,
    replacements: BTreeMap<usize, Replacement>,
    required_overwrites: BTreeSet<usize>,
}

struct RewriteReceipt {
    boot: ReencodedBoot,
    counts: (usize, usize, usize, usize),
    memory: BTreeMap<u32, u32>,
}

impl Emission {
    fn emit(
        &mut self,
        vm: &ProfileMachine,
        nodes: &BTreeSet<u32>,
        instruction: (u32, u8),
    ) -> Result<(), String> {
        let (address, opcode) = instruction;
        self.ops
            .extend(proposed_route(vm, nodes, self.data, address)?);
        self.ops.push(opcode);
        self.data = address.checked_add(1).ok_or("operand overflow")?;
        Ok(())
    }

    fn replace(
        &mut self,
        vm: &ProfileMachine,
        context: &EmissionContext<'_>,
        rewrite: (usize, Replacement),
    ) -> Result<(), String> {
        let (index, replacement) = rewrite;
        match replacement {
            Replacement::Single(address, opcode) => {
                self.emit(vm, context.nodes, (address, opcode))
            },
            Replacement::Pair { first, second, load } => {
                if let Some((value, opcode)) = load {
                    let address = choose_idempotent_operand(
                        vm,
                        context.nodes,
                        (self.data, first.0),
                        (None, value),
                    )?;
                    self.emit(vm, context.nodes, (address, opcode))?;
                }
                self.emit(vm, context.nodes, (first.0, first.1))?;
                let route = route_after_write(
                    vm,
                    context.nodes,
                    (self.data, second.0),
                    (first.0, first.2),
                )?;
                self.ops.extend(route);
                self.ops.push(second.1);
                self.data =
                    second.0.checked_add(1).ok_or("operand overflow")?;
                Ok(())
            },
            Replacement::Load { value, opcode, target } => {
                let next = target
                    .or_else(|| next_target(context.targets, index))
                    .ok_or("load without continuation")?;
                let address = choose_idempotent_operand(
                    vm,
                    context.nodes,
                    (self.data, next),
                    (None, value),
                )?;
                self.emit(vm, context.nodes, (address, opcode))?;
                if let Some(destination) = target {
                    self.emit(vm, context.nodes, (destination, b'p'))?;
                }
                Ok(())
            },
        }
    }

    fn retained_address(
        &mut self,
        vm: &ProfileMachine,
        context: &EmissionContext<'_>,
        instruction: (usize, u8),
    ) -> Result<u32, String> {
        let (index, decoded) = instruction;
        let original = vm.registers().data_pointer;
        let Some(trace) = context.retained.get(&index) else {
            return Ok(original);
        };
        if !matches!(decoded, b'p' | b'*') || trace.memory_delta.data.is_some()
        {
            return Ok(original);
        }
        let Some(next) = next_target(context.targets, index) else {
            return Ok(original);
        };
        let address = choose_idempotent_operand(
            vm,
            context.nodes,
            (self.data, next),
            (Some(original), trace.after.registers.accumulator),
        )?;
        if address != original {
            self.alternate_operands = self.alternate_operands.saturating_add(1);
        }
        Ok(address)
    }

    fn step(
        &mut self,
        vm: &mut ProfileMachine,
        context: &EmissionContext<'_>,
        index: usize,
    ) -> Result<(), String> {
        let before = vm.registers();
        let code = before.code_pointer;
        let word = vm.memory_word(code).map_err(|error| error.to_string())?;
        let decoded =
            malbolge::decode_profile_instruction(word, code).ok_or("decode")?;
        if index == PREFIX_STEPS {
            self.data = before.data_pointer;
        }
        let retain = index >= PREFIX_STEPS
            && !matches!(decoded, b'o' | b'j')
            && !context.plan.omitted.contains(&index);
        if let Some(&replacement) = context.plan.replacements.get(&index) {
            self.replace(vm, context, (index, replacement))?;
        }
        let mut address = before.data_pointer;
        if retain {
            address = self.retained_address(vm, context, (index, decoded))?;
            self.emit(vm, context.nodes, (address, decoded))?;
        }
        let outcome = vm.step().map_err(|error| error.to_string())?;
        if outcome != malbolge::StepOutcome::Continued {
            return Err("unexpected outcome".into());
        }
        if retain && address == before.data_pointer {
            self.data = vm.registers().data_pointer;
        }
        Ok(())
    }
}

impl Replacement {
    fn cost(self) -> usize {
        match self {
            Self::Single(_, _) => 1,
            Self::Pair { load, .. } => {
                2usize.saturating_add(usize::from(load.is_some()))
            },
            Self::Load { target, .. } => {
                1usize.saturating_add(usize::from(target.is_some()))
            },
        }
    }

    fn target(self, fallback: u32) -> u32 {
        match self {
            Self::Single(address, _) => address,
            Self::Pair { first, .. } => first.0,
            Self::Load { target, .. } => target.unwrap_or(fallback),
        }
    }
}

impl Rewrite {
    fn consider(
        &mut self,
        length: usize,
        replacement: Option<Replacement>,
        must_keep_next: bool,
    ) {
        let candidate = Self {
            length,
            must_keep_next,
            replacement,
        };
        if candidate.saving() > self.saving() {
            *self = candidate;
        }
    }

    fn saving(self) -> usize {
        self.length
            .saturating_sub(self.replacement.map_or(0, Replacement::cost))
    }
}

fn check_overwrite_dependencies(
    operations: &[ObservedOperation],
    plan: &RewritePlan,
) -> Result<(), String> {
    if !plan.required_overwrites.is_disjoint(&plan.omitted) {
        return Err("dead accumulator requires a retained overwrite".into());
    }
    for operation in operations
        .iter()
        .filter(|op| plan.required_overwrites.contains(&op.step))
    {
        let trace = operation.trace;
        if trace.decoded != Some(b'*')
            || trace.register_accesses.reads.accumulator
            || !trace.register_accesses.writes.accumulator
        {
            return Err(
                "retained operation does not overwrite the accumulator".into(),
            );
        }
    }
    Ok(())
}

fn reject_dropped_overwrite(
    operations: &[ObservedOperation],
    plan: &RewritePlan,
) -> Result<(), String> {
    let mut rejected = RewritePlan {
        omitted: plan.omitted.clone(),
        replacements: plan.replacements.clone(),
        required_overwrites: plan.required_overwrites.clone(),
    };
    let overwrite = *rejected
        .required_overwrites
        .first()
        .ok_or("missing mandatory overwrite")?;
    let _inserted = rejected.omitted.insert(overwrite);
    if check_overwrite_dependencies(operations, &rejected).is_ok() {
        return Err("dropped mandatory overwrite was accepted".into());
    }
    Ok(())
}

fn collect_elided_ops(
    trial: &CompactStream,
    allow_pair: bool,
) -> Result<RewriteReceipt, String> {
    collect_elided_ops_with_witness(trial, allow_pair, true)
}

// The original two passes must retain their negative-control witness.
// A later fixed-point probe may have no dead-accumulator rewrite at all.
fn collect_elided_ops_with_witness(
    trial: &CompactStream,
    allow_pair: bool,
    require_overwrite: bool,
) -> Result<RewriteReceipt, String> {
    let candidate = &trial.base.candidate;
    let source_end = u32::try_from(candidate.source.len())
        .map_err(|error| error.to_string())?;
    let nodes = route_domain(trial, source_end)?;
    let operations = collect_operations(trial)?;
    let plan = select_rewrites(&operations, allow_pair)?;
    check_overwrite_dependencies(&operations, &plan)?;
    if require_overwrite || !plan.required_overwrites.is_empty() {
        reject_dropped_overwrite(&operations, &plan)?;
    }
    let targets = emission_targets(&operations, &plan);
    let retained = operations
        .iter()
        .map(|op| (op.step, op.trace))
        .collect::<BTreeMap<_, _>>();
    let mut vm = ProfileMachine::from_source(
        malbolge::current_profile(),
        &candidate.source,
        Vec::new(),
    )
    .map_err(|error| error.to_string())?;
    let mut emission = Emission::default();
    let context = EmissionContext {
        nodes: &nodes,
        plan: &plan,
        retained: &retained,
        targets: &targets,
    };
    for index in 0..candidate.boot_steps {
        emission.step(&mut vm, &context, index)?;
    }
    if emission.ops.last() != Some(&b'i') {
        return Err("missing final jump".into());
    }
    let memory = nodes
        .iter()
        .map(|&address| {
            vm.memory_word(address)
                .map(|word| (address, word))
                .map_err(|error| error.to_string())
        })
        .collect::<Result<BTreeMap<_, _>, _>>()?;
    Ok(RewriteReceipt {
        boot: ReencodedBoot {
            ops: emission.ops,
            registers: vm.registers(),
        },
        counts: (
            operations.len(),
            plan.omitted.len(),
            plan.replacements.len(),
            emission.alternate_operands,
        ),
        memory,
    })
}

fn collect_operations(
    trial: &CompactStream,
) -> Result<Vec<ObservedOperation>, String> {
    let candidate = &trial.base.candidate;
    let source_end = u32::try_from(candidate.source.len())
        .map_err(|error| error.to_string())?;
    let mut vm = ProfileMachine::from_source(
        malbolge::current_profile(),
        &candidate.source,
        Vec::new(),
    )
    .map_err(|error| error.to_string())?;
    let mut operations = Vec::new();
    for index in 0..candidate.boot_steps {
        let mut captured = None;
        let outcome = vm
            .step_traced(&mut |step| captured = Some(*step))
            .map_err(|error| error.to_string())?;
        let trace = captured.ok_or("missing trace")?;
        if outcome != malbolge::StepOutcome::Continued
            || trace.input.is_some()
            || trace.output.is_some()
        {
            return Err("unexpected outcome".into());
        }
        if index < PREFIX_STEPS {
            continue;
        }
        if trace.before.registers.data_pointer < source_end
            || trace
                .memory_delta
                .data
                .is_some_and(|write| write.address < source_end)
        {
            return Err("source data dependency".into());
        }
        if !matches!(trace.decoded, Some(b'o' | b'j')) {
            let loads = if matches!(trace.decoded, Some(b'p' | b'*')) {
                observed_loads(&vm, &trace)?
            } else {
                BTreeSet::new()
            };
            operations.push(ObservedOperation {
                loads,
                step: index,
                trace,
            });
        }
    }
    Ok(operations)
}

fn next_target(targets: &BTreeMap<usize, u32>, index: usize) -> Option<u32> {
    targets
        .range((Excluded(index), Unbounded))
        .next()
        .map(|(_, &address)| address)
}

// A dead accumulator is safe only when the next retained operation overwrites
// it.
fn no_change_rewrite(
    first: &ObservedOperation,
    length: usize,
    final_a: u32,
    next_overwrites: bool,
) -> Option<Rewrite> {
    let initial_a = first.trace.before.registers.accumulator;
    if final_a == initial_a || next_overwrites {
        return Some(Rewrite {
            length,
            must_keep_next: final_a != initial_a,
            replacement: None,
        });
    }
    let &(value, opcode) =
        first.loads.iter().find(|&&(value, _)| value == final_a)?;
    Some(Rewrite {
        length,
        must_keep_next: false,
        replacement: Some(Replacement::Load {
            value,
            opcode,
            target: None,
        }),
    })
}

fn one_word_rewrite(
    first: &ObservedOperation,
    length: usize,
    word: (u32, u32, u32),
    state: (u32, bool),
) -> Option<Rewrite> {
    let (address, before, after) = word;
    let (final_a, next_overwrites) = state;
    if length <= 1 || (final_a != after && !next_overwrites) {
        return None;
    }
    let initial_a = first.trace.before.registers.accumulator;
    let replacement = if malbolge::profile_rotate(before, 14_348_907) == after {
        Replacement::Single(address, b'*')
    } else if malbolge::profile_crazy(before, initial_a, 15) == after {
        Replacement::Single(address, b'p')
    } else {
        if length <= 2 {
            return None;
        }
        let &(value, opcode) = first.loads.iter().find(|&&(value, _)| {
            malbolge::profile_crazy(before, value, 15) == after
        })?;
        Replacement::Load {
            value,
            opcode,
            target: Some(address),
        }
    };
    Some(Rewrite {
        length,
        must_keep_next: final_a != after,
        replacement: Some(replacement),
    })
}

// Only a direct two-word chain, optionally preceded by one idempotent load.
// A rotation overwrites A; every other link uses the exact prior result.
fn direct_opcode(before: u32, accumulator: u32, after: u32) -> Option<u8> {
    if malbolge::profile_rotate(before, 14_348_907) == after {
        Some(b'*')
    } else if malbolge::profile_crazy(before, accumulator, 15) == after {
        Some(b'p')
    } else {
        None
    }
}

// A short in-place chain may replace a longer scratch transformation.
// Both intermediate and final arithmetic are evaluated exactly.
fn two_step_rewrite(
    first: &ObservedOperation,
    length: usize,
    word: NetWord,
    state: (u32, bool),
) -> Option<Rewrite> {
    let (address, before, after) = word;
    let (final_a, next_overwrites) = state;
    if length <= 2 || (final_a != after && !next_overwrites) {
        return None;
    }
    let initial_a = first.trace.before.registers.accumulator;
    for (accumulator, load) in once((initial_a, None)).chain(
        first
            .loads
            .iter()
            .map(|&(value, opcode)| (value, Some((value, opcode)))),
    ) {
        if length <= 2usize.saturating_add(usize::from(load.is_some())) {
            continue;
        }
        for (mid, opcode) in [
            (malbolge::profile_rotate(before, 14_348_907), b'*'),
            (malbolge::profile_crazy(before, accumulator, 15), b'p'),
        ] {
            let Some(next) = direct_opcode(mid, mid, after) else {
                continue;
            };
            return Some(Rewrite {
                length,
                must_keep_next: final_a != after,
                replacement: Some(Replacement::Pair {
                    first: (address, opcode, mid),
                    second: (address, next),
                    load,
                }),
            });
        }
    }
    None
}

fn pair_order(
    first: &ObservedOperation,
    length: usize,
    words: (NetWord, NetWord),
    state: (u32, bool),
) -> Option<Rewrite> {
    let ((left, left_before, left_after), (right, right_before, right_after)) =
        words;
    let (final_a, next_overwrites) = state;
    if final_a != right_after && !next_overwrites {
        return None;
    }
    let right_opcode = direct_opcode(right_before, left_after, right_after)?;
    let initial_a = first.trace.before.registers.accumulator;
    let (left_opcode, load) = if let Some(opcode) =
        direct_opcode(left_before, initial_a, left_after)
    {
        (opcode, None)
    } else {
        let &(value, opcode) = first.loads.iter().find(|&&(value, _)| {
            malbolge::profile_crazy(left_before, value, 15) == left_after
        })?;
        (b'p', Some((value, opcode)))
    };
    let replacement = Replacement::Pair {
        first: (left, left_opcode, left_after),
        second: (right, right_opcode),
        load,
    };
    if replacement.cost() >= length {
        return None;
    }
    Some(Rewrite {
        length,
        must_keep_next: final_a != right_after,
        replacement: Some(replacement),
    })
}

fn two_word_rewrite(
    first: &ObservedOperation,
    length: usize,
    net: &NetWrites,
    state: (u32, bool),
) -> Option<Rewrite> {
    let mut entries = net
        .iter()
        .map(|(&address, &(before, after))| (address, before, after));
    let first_word = entries.next()?;
    let second_word = entries.next()?;
    let forward = pair_order(first, length, (first_word, second_word), state);
    let reverse = pair_order(first, length, (second_word, first_word), state);
    match (forward, reverse) {
        (Some(left), Some(right)) => Some(if left.saving() >= right.saving() {
            left
        } else {
            right
        }),
        (left, right) => left.or(right),
    }
}

// The original trace does not yet contain the first write while this
// replacement executes. Use its new word for jump edges during the route.
fn route_after_write(
    vm: &ProfileMachine,
    nodes: &BTreeSet<u32>,
    route: (u32, u32),
    write: (u32, u32),
) -> Result<Vec<u8>, String> {
    let (start, end) = route;
    let mut pending = VecDeque::from([start]);
    let mut previous = BTreeMap::from([(start, (start, b'o'))]);
    while let Some(address) = pending.pop_front() {
        if address == end {
            break;
        }
        let word = if address == write.0 {
            write.1
        } else {
            vm.memory_word(address).map_err(|error| error.to_string())?
        };
        for (landing, opcode) in
            [(address.checked_add(1), b'o'), (word.checked_add(1), b'j')]
        {
            if let Some(to) = landing
                && nodes.contains(&to)
                && let Entry::Vacant(entry) = previous.entry(to)
            {
                let _inserted = entry.insert((address, opcode));
                pending.push_back(to);
            }
        }
    }
    let mut result = Vec::new();
    let mut cursor = end;
    while cursor != start {
        let &(from, opcode) =
            previous.get(&cursor).ok_or("no route after write")?;
        result.push(opcode);
        cursor = from;
    }
    result.reverse();
    Ok(result)
}

fn one_or_two_step_rewrite(
    first: &ObservedOperation,
    length: usize,
    word: NetWord,
    (state, allow_pair): RewritePolicy,
) -> Option<Rewrite> {
    let candidate = one_word_rewrite(first, length, word, state);
    if candidate.is_some() || !allow_pair {
        candidate
    } else {
        two_step_rewrite(first, length, word, state)
    }
}

fn rewrite_run(operations: &[ObservedOperation], allow_pair: bool) -> Rewrite {
    let Some(first) = operations.first() else {
        return Rewrite::default();
    };
    let mut net = BTreeMap::<u32, (u32, u32)>::new();
    let mut best = Rewrite::default();
    for (index, operation) in operations.iter().take(64).enumerate() {
        let trace = operation.trace;
        if !matches!(trace.decoded, Some(b'p' | b'*')) {
            break;
        }
        if let Some(write) = trace.memory_delta.data {
            let entry = net
                .entry(write.address)
                .or_insert((write.before, write.after));
            entry.1 = write.after;
            if entry.0 == entry.1 {
                let _removed = net.remove(&write.address);
            }
        }
        let length = index.saturating_add(1);
        let next_overwrites = operations
            .get(length)
            .is_some_and(|next| next.trace.decoded == Some(b'*'));
        let final_a = trace.after.registers.accumulator;
        let candidate = if net.is_empty() {
            no_change_rewrite(first, length, final_a, next_overwrites)
        } else if net.len() == 1 {
            net.first_key_value()
                .and_then(|(&address, &(before, after))| {
                    let word = (address, before, after);
                    let state = (final_a, next_overwrites);
                    one_or_two_step_rewrite(
                        first,
                        length,
                        word,
                        (state, allow_pair),
                    )
                })
        } else if allow_pair && net.len() == 2 {
            two_word_rewrite(first, length, &net, (final_a, next_overwrites))
        } else {
            None
        };
        if let Some(rewrite) = candidate {
            best.consider(
                rewrite.length,
                rewrite.replacement,
                rewrite.must_keep_next,
            );
        }
    }
    best
}

fn select_rewrites(
    operations: &[ObservedOperation],
    allow_pair: bool,
) -> Result<RewritePlan, String> {
    let mut omitted = BTreeSet::new();
    let mut replacements = BTreeMap::new();
    let mut required_overwrites = BTreeSet::new();
    let mut remaining = operations;
    while let Some((first, rest)) = remaining.split_first() {
        let rewrite = rewrite_run(remaining, allow_pair);
        if rewrite.length == 0 {
            remaining = rest;
            continue;
        }
        let (selected, suffix) = remaining
            .split_at_checked(rewrite.length)
            .ok_or("rewrite exceeds observed operations")?;
        omitted.extend(selected.iter().map(|op| op.step));
        if let Some(replacement) = rewrite.replacement {
            let _prior = replacements.insert(first.step, replacement);
        }
        remaining = if rewrite.must_keep_next {
            let (overwrite, tail) =
                suffix.split_first().ok_or("missing mandatory overwrite")?;
            let _inserted = required_overwrites.insert(overwrite.step);
            tail
        } else {
            suffix
        };
    }
    Ok(RewritePlan {
        omitted,
        replacements,
        required_overwrites,
    })
}

fn emission_targets(
    operations: &[ObservedOperation],
    plan: &RewritePlan,
) -> BTreeMap<usize, u32> {
    operations
        .iter()
        .filter_map(|operation| {
            let index = operation.step;
            if let Some(&replacement) = plan.replacements.get(&index) {
                Some((
                    index,
                    replacement
                        .target(operation.trace.before.registers.data_pointer),
                ))
            } else if !plan.omitted.contains(&index) {
                Some((index, operation.trace.before.registers.data_pointer))
            } else {
                None
            }
        })
        .collect()
}

fn route_distances(
    start: u32,
    edges: &BTreeMap<u32, Vec<u32>>,
) -> BTreeMap<u32, usize> {
    let mut distances = BTreeMap::from([(start, 0usize)]);
    let mut pending = VecDeque::from([(start, 0usize)]);
    while let Some((origin, cost)) = pending.pop_front() {
        for &target in edges.get(&origin).into_iter().flatten() {
            if let Entry::Vacant(entry) = distances.entry(target) {
                let next_cost = cost.saturating_add(1);
                let _inserted = entry.insert(next_cost);
                pending.push_back((target, next_cost));
            }
        }
    }
    distances
}

fn choose_idempotent_operand(
    vm: &ProfileMachine,
    nodes: &BTreeSet<u32>,
    route: (u32, u32),
    operand: (Option<u32>, u32),
) -> Result<u32, String> {
    let (start, next) = route;
    let (original, desired) = operand;
    let mut candidates = Vec::new();
    let mut forward = BTreeMap::<u32, Vec<u32>>::new();
    let mut reverse = BTreeMap::<u32, Vec<u32>>::new();
    for &address in nodes {
        let word =
            vm.memory_word(address).map_err(|error| error.to_string())?;
        let after = address.checked_add(1).ok_or("operand overflow")?;
        if word == desired && nodes.contains(&after) {
            candidates.push(address);
        }
        for target in [Some(after), word.checked_add(1)].into_iter().flatten() {
            if nodes.contains(&target) {
                forward.entry(address).or_default().push(target);
                reverse.entry(target).or_default().push(address);
            }
        }
    }
    if candidates.len() < 2
        && let Some(address) = original
    {
        return Ok(address);
    }
    let from = route_distances(start, &forward);
    let to = route_distances(next, &reverse);
    let mut best = None;
    for address in candidates {
        let after = address.checked_add(1).ok_or("operand overflow")?;
        if let (Some(&before_cost), Some(&after_cost)) =
            (from.get(&address), to.get(&after))
        {
            let candidate = (
                before_cost.saturating_add(after_cost),
                Some(address) != original,
                address,
            );
            best =
                Some(best.map_or(candidate, |current: (usize, bool, u32)| {
                    current.min(candidate)
                }));
        }
    }
    best.map(|choice| choice.2)
        .ok_or_else(|| "no reachable idempotent operand".into())
}

fn observed_loads(
    vm: &ProfileMachine,
    trace: &malbolge::ProfileStepTrace,
) -> Result<OperandLoads, String> {
    let mut loads = BTreeSet::new();
    for address in 7_174_417..=7_174_515 {
        let word = if let Some(write) = trace
            .memory_delta
            .data
            .filter(|write| write.address == address)
        {
            write.before
        } else {
            vm.memory_word(address).map_err(|error| error.to_string())?
        };
        if malbolge::profile_rotate(word, 14_348_907) == word {
            let _inserted = loads.insert((word, b'*'));
        } else if malbolge::profile_crazy(
            word,
            trace.before.registers.accumulator,
            15,
        ) == word
        {
            let _inserted = loads.insert((word, b'p'));
        }
    }
    Ok(loads)
}

#[test]
fn compact_sweep_physically_rewrites_arithmetic() -> Result<(), String> {
    let wire = checksum_wire()?;
    for (left, before, steps, counts) in [
        (0u8, 138_034usize, 114_883usize, (18_881, 2_246, 680, 560)),
        (193, 138_100, 114_910, (18_900, 2_250, 681, 559)),
    ] {
        let mut trial = local_constant_trial(
            left,
            chunk::initialize_compact_sweep_chunk_seeds,
        )?;
        if trial.base.candidate.boot_steps != before {
            return Err("baseline changed".into());
        }
        let receipt = collect_elided_ops(&trial, false)?;
        if receipt.memory.len() != 2_880 {
            return Err("observed route domain changed".into());
        }
        if receipt.counts != counts {
            return Err(format!("rewrite census {:?}", receipt.counts));
        }
        install_route(&mut trial, receipt.boot.ops, steps)?;
        let base = boot_with_geometry(&trial, (1_263, steps))?;
        if base.registers() != receipt.boot.registers {
            return Err("register mismatch".into());
        }
        for (address, expected) in receipt.memory {
            let actual = base
                .memory_word(address)
                .map_err(|error| error.to_string())?;
            if actual != expected {
                return Err(format!(
                    "route-domain word {address}: {actual} != {expected}"
                ));
            }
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
    }
    Ok(())
}

// A second pass operates on the actual emitted one-word candidate, not a
// fabricated arithmetic trace. Retain the first pass as an independent control.
#[test]
fn compact_sweep_physically_rewrites_arithmetic_twice() -> Result<(), String> {
    let wire = checksum_wire()?;
    for (left, before, previous, steps, counts) in [
        (
            0u8,
            138_034usize,
            114_883usize,
            114_114usize,
            (17_593, 174, 24, 56),
        ),
        (193, 138_100, 114_910, 114_141, (17_609, 174, 24, 56)),
    ] {
        let mut trial = local_constant_trial(
            left,
            chunk::initialize_compact_sweep_chunk_seeds,
        )?;
        if trial.base.candidate.boot_steps != before {
            return Err("baseline changed".into());
        }
        let first = collect_elided_ops(&trial, false)?;
        install_route(&mut trial, first.boot.ops, previous)?;
        let base = boot_with_geometry(&trial, (1_263, previous))?;
        if base.registers() != first.boot.registers
            || first.memory.len() != 2_880
        {
            return Err("first pass geometry changed".into());
        }
        check_rewrite_memory(&base, &first.memory)?;
        let second = collect_elided_ops(&trial, true)?;
        if second.memory.len() != 2_629
            || second.counts != counts
            || second.boot.registers != first.boot.registers
        {
            return Err(format!("second pass census {:?}", second.counts));
        }
        install_route(&mut trial, second.boot.ops, steps)?;
        let revised = boot_with_geometry(&trial, (1_263, steps))?;
        if revised.registers() != first.boot.registers {
            return Err("register mismatch".into());
        }
        check_rewrite_memory(&revised, &first.memory)?;
        check_rewrite_memory(&revised, &second.memory)?;
        for bytes in [&[][..], &[0], &[1], &[15, 16], &[255], &[1, 0, 128, 254]]
        {
            check_stream_variant(
                &revised,
                &trial,
                (left, bytes),
                ReplayMode::ExpandedCapture,
            )?;
            if left == 0 {
                check_source_route_variant(&trial, &wire, bytes, true)?;
            }
        }
    }
    Ok(())
}

// Combine two independently observed rewrites with the single-fold
// initializer. Retain the original compact-sweep control separately.
#[test]
fn parity_frontier_physically_rewrites_arithmetic_twice() -> Result<(), String>
{
    let wire = checksum_wire()?;
    for (left, before, first, second) in [
        (
            0u8,
            136_237usize,
            (113_073, (18_083, 2_048, 644, 535)),
            (112_461, (16_927, 106, 18, 37)),
        ),
        (
            193,
            136_048,
            (112_952, (18_008, 2_029, 632, 537)),
            (112_318, (16_859, 116, 20, 36)),
        ),
    ] {
        let (trial, revised, _) = parity_rewrite(
            left,
            (before, chunk::initialize_parity_frontier_chunk_seeds),
            first,
            second,
        )?;
        for bytes in [&[][..], &[0], &[1], &[15, 16], &[255], &[1, 0, 128, 254]]
        {
            check_stream_variant(
                &revised,
                &trial,
                (left, bytes),
                ReplayMode::ExpandedCapture,
            )?;
            if left == 0 {
                check_source_route_variant(&trial, &wire, bytes, true)?;
            }
        }
    }
    Ok(())
}

#[test]
fn partial_parity_physically_rewrites_arithmetic_twice() -> Result<(), String> {
    let wire = checksum_wire()?;
    for (left, before, first, second) in [
        (
            0u8,
            134_134usize,
            (111_500, (17_267, 1_916, 629, 545)),
            (110_933, (16_221, 107, 17, 29)),
        ),
        (
            193,
            134_185,
            (111_522, (17_284, 1_913, 628, 546)),
            (110_961, (16_239, 107, 17, 28)),
        ),
    ] {
        let (trial, revised, _) = parity_rewrite(
            left,
            (before, chunk::initialize_partial_parity_chunk_seeds),
            first,
            second,
        )?;
        check_partial_parity_streams(&revised, &trial, &wire, left)?;
    }
    Ok(())
}

// Probe one additional bounded pass over the physically verified incumbent.
#[test]
fn partial_parity_third_pass_probe() -> Result<(), String> {
    let wire = checksum_wire()?;
    for (left, before, first, second, (steps, counts)) in [
        (
            0u8,
            134_134usize,
            (111_500, (17_267, 1_916, 629, 545)),
            (110_933, (16_221, 107, 17, 29)),
            (110_886, (16_156, 3, 1, 4)),
        ),
        (
            193,
            134_185,
            (111_522, (17_284, 1_913, 628, 546)),
            (110_961, (16_239, 107, 17, 28)),
            (110_914, (16_174, 3, 1, 4)),
        ),
    ] {
        let (mut trial, incumbent, prior_memory) = parity_rewrite(
            left,
            (before, chunk::initialize_partial_parity_chunk_seeds),
            first,
            second,
        )?;
        let receipt = collect_elided_ops_with_witness(&trial, true, false)?;
        if receipt.counts != counts || receipt.memory.len() != 2_627 {
            return Err("third pass census changed".into());
        }
        if receipt.boot.registers != incumbent.registers() {
            return Err("third pass registers changed".into());
        }
        check_rewrite_memory(&incumbent, &receipt.memory)?;
        install_route(&mut trial, receipt.boot.ops, steps)?;
        let revised = boot_with_geometry(&trial, (1_263, steps))?;
        if revised.registers() != incumbent.registers() {
            return Err("third pass physical registers changed".into());
        }
        check_rewrite_memory(&revised, &prior_memory)?;
        check_rewrite_memory(&revised, &receipt.memory)?;
        check_partial_parity_streams(&revised, &trial, &wire, left)?;
    }
    Ok(())
}

#[test]
fn chained_materialization_zero_state() -> Result<(), String> {
    let actual = chained_materialization(0, 133_408)?;
    let expected = (
        133_246,
        vec![
            (110_899, (17_082, 1_884, 625, 557)),
            (110_314, (16_061, 134, 25, 29)),
            (110_264, (15_988, 0, 0, 3)),
        ],
        (536, 197, 107_470),
        (66, 50, 107_163),
    );
    if actual != expected {
        return Err(format!("chained state-zero census changed: {actual:?}"));
    }
    Ok(())
}

#[test]
fn chained_materialization_nonzero_state() -> Result<(), String> {
    let actual = chained_materialization(193, 133_430)?;
    let expected = (
        133_268,
        vec![
            (110_888, (17_084, 1_885, 625, 559)),
            (110_303, (16_062, 134, 25, 29)),
            (110_253, (15_989, 0, 0, 3)),
        ],
        (537, 197, 107_470),
        (67, 51, 107_161),
    );
    if actual != expected {
        return Err(format!("chained state-193 census changed: {actual:?}"));
    }
    Ok(())
}

fn chained_materialization(
    left: u8,
    reference_steps: usize,
) -> Result<ChainedCensus, String> {
    let reference = local_constant_trial(
        left,
        chunk::initialize_uniform_parity_chunk_seeds,
    )?;
    let mut trial = local_constant_trial(
        left,
        chunk::initialize_chained_materialization_chunk_seeds,
    )?;
    if trial.base.candidate.words != reference.base.candidate.words {
        return Err("chained materialization changed target plan".into());
    }
    let original = boot_with_geometry(&reference, (1_263, reference_steps))?;
    let raw_steps = trial.base.candidate.boot_steps;
    let mut incumbent = boot_with_geometry(&trial, (1_263, raw_steps))?;
    if incumbent.registers() != original.registers()
        || ranked_slot_inventory(&incumbent)?
            != ranked_slot_inventory(&original)?
    {
        return Err("chained materialization changed raw state".into());
    }
    let mut passes = Vec::new();
    let mut memory = BTreeMap::new();
    for (later, overwrite) in [(false, true), (true, true), (true, false)] {
        let receipt =
            collect_elided_ops_with_witness(&trial, later, overwrite)?;
        if receipt.boot.registers != incumbent.registers() {
            return Err("chained rewrite changed registers".into());
        }
        check_rewrite_memory(&incumbent, &receipt.memory)?;
        let steps = PREFIX_STEPS.saturating_add(receipt.boot.ops.len());
        passes.push((steps, receipt.counts));
        install_route(&mut trial, receipt.boot.ops, steps)?;
        incumbent = boot_with_geometry(&trial, (1_263, steps))?;
        check_rewrite_memory(&incumbent, &memory)?;
        check_rewrite_memory(&incumbent, &receipt.memory)?;
        memory.extend(receipt.memory);
        if incumbent.registers() != original.registers() {
            return Err("chained physical state changed".into());
        }
    }
    check_partial_parity_streams(&incumbent, &trial, &checksum_wire()?, left)?;
    let (scratch, readonly) =
        scratch_transfer::measure_chained((trial, incumbent, memory), left)?;
    Ok((raw_steps, passes, scratch, readonly))
}

#[test]
fn uniform_prelude_zero_state() -> Result<(), String> {
    check_uniform_prelude_parity(0, (134_134, 133_408), [
        (111_015, (17_124, 1_918, 635, 559)),
        (110_423, (16_080, 138, 26, 29)),
        (110_373, (16_006, 0, 0, 3)),
    ])
}

#[test]
fn uniform_prelude_nonzero_state() -> Result<(), String> {
    check_uniform_prelude_parity(193, (134_185, 133_430), [
        (111_004, (17_126, 1_919, 635, 561)),
        (110_412, (16_081, 138, 26, 29)),
        (110_362, (16_007, 0, 0, 3)),
    ])
}

fn check_uniform_prelude_parity(
    left: u8,
    (reference_steps, raw_steps): (usize, usize),
    passes: [PassCounts; 3],
) -> Result<(), String> {
    let reference = local_constant_trial(
        left,
        chunk::initialize_partial_parity_chunk_seeds,
    )?;
    let mut trial = local_constant_trial(
        left,
        chunk::initialize_uniform_parity_chunk_seeds,
    )?;
    if trial.base.candidate.words != reference.base.candidate.words {
        return Err("uniform prelude changed target plan".into());
    }
    let original = boot_with_geometry(&reference, (1_263, reference_steps))?;
    let mut incumbent = boot_with_geometry(&trial, (1_263, raw_steps))?;
    if incumbent.registers() != original.registers()
        || ranked_slot_inventory(&incumbent)?
            != ranked_slot_inventory(&original)?
    {
        return Err("uniform prelude changed raw state".into());
    }
    let mut memory = BTreeMap::new();
    for ((steps, counts), (later, overwrite)) in
        passes
            .into_iter()
            .zip([(false, true), (true, true), (true, false)])
    {
        let receipt =
            collect_elided_ops_with_witness(&trial, later, overwrite)?;
        if receipt.counts != counts
            || receipt.boot.registers != original.registers()
        {
            return Err(
                "uniform prelude rewrite census or registers changed".into()
            );
        }
        check_rewrite_memory(&incumbent, &receipt.memory)?;
        install_route(&mut trial, receipt.boot.ops, steps)?;
        incumbent = boot_with_geometry(&trial, (1_263, steps))?;
        check_rewrite_memory(&incumbent, &memory)?;
        check_rewrite_memory(&incumbent, &receipt.memory)?;
        memory.extend(receipt.memory);
        if incumbent.registers() != original.registers()
            || memory.len() != 2_880
        {
            return Err("uniform prelude physical state changed".into());
        }
    }
    check_partial_parity_streams(&incumbent, &trial, &checksum_wire()?, left)
}

fn check_partial_parity_streams(
    revised: &ProfileMachine,
    trial: &CompactStream,
    wire: &[u8],
    left: u8,
) -> Result<(), String> {
    for bytes in [&[][..], &[0], &[1], &[15, 16], &[255], &[1, 0, 128, 254]] {
        check_stream_variant(
            revised,
            trial,
            (left, bytes),
            ReplayMode::ExpandedCapture,
        )?;
        if left == 0 {
            check_source_route_variant(trial, wire, bytes, true)?;
        }
    }
    if left == 0 {
        let census = (0..=u8::MAX).collect::<Vec<_>>();
        check_stream_variant(
            revised,
            trial,
            (left, &census),
            ReplayMode::ExpandedCapture,
        )?;
        check_source_route_variant(trial, wire, &census, true)?;
    }
    Ok(())
}

fn parity_rewrite(
    left: u8,
    (before, initializer): (usize, StreamInitializer),
    (first_steps, first_counts): PassCounts,
    (second_steps, second_counts): PassCounts,
) -> Result<ParityReplay, String> {
    let mut trial = local_constant_trial(left, initializer)?;
    if trial.base.candidate.boot_steps != before {
        return Err("parity baseline changed".into());
    }
    let first = collect_elided_ops(&trial, false)?;
    if first.counts != first_counts || first.memory.len() != 2_880 {
        return Err("parity first pass census changed".into());
    }
    install_route(&mut trial, first.boot.ops, first_steps)?;
    let base = boot_with_geometry(&trial, (1_263, first_steps))?;
    if base.registers() != first.boot.registers {
        return Err("parity first pass registers changed".into());
    }
    check_rewrite_memory(&base, &first.memory)?;
    let second = collect_elided_ops(&trial, true)?;
    if second.counts != second_counts || second.memory.len() != 2_627 {
        return Err("parity second pass census changed".into());
    }
    install_route(&mut trial, second.boot.ops, second_steps)?;
    let revised = boot_with_geometry(&trial, (1_263, second_steps))?;
    if revised.registers() != first.boot.registers
        || second.boot.registers != first.boot.registers
    {
        return Err("parity second pass registers changed".into());
    }
    check_rewrite_memory(&revised, &first.memory)?;
    check_rewrite_memory(&revised, &second.memory)?;
    let mut memory = first.memory;
    memory.extend(second.memory);
    Ok((trial, revised, memory))
}

fn check_rewrite_memory(
    vm: &ProfileMachine,
    memory: &BTreeMap<u32, u32>,
) -> Result<(), String> {
    for (&address, &expected) in memory {
        let actual =
            vm.memory_word(address).map_err(|error| error.to_string())?;
        if actual != expected {
            return Err(format!(
                "route-domain word {address}: {actual} != {expected}"
            ));
        }
    }
    Ok(())
}
