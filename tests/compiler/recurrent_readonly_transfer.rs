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
//   - Test-only bounded read-only routes before changing bootstrap stores.
// - Must-Not:
//   - Authorize publication or replace the independent VM replay.
// - Allows:
//   - Inputs: observed expanded-memory domain and concrete store transitions.
//   - Outputs: shorter routes preserving each committed store.
//   - Side effects: isolated candidate source mutation and VM execution.

use core::cmp::Reverse;
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BinaryHeap, VecDeque};

use malbolge::{ProfileStepTrace, profile_crazy, profile_rotate};

use super::{
    CAPACITY, Census, CompactStream, Memory, PREFIX_STEPS, Path, ScratchTrial,
    boot_with_geometry, check_partial_parity_streams, check_rewrite_memory,
    checksum_wire, install_route, machine, route_domain,
};

const SEARCH_LIMIT: usize = 4_096;

type State = (u32, u32);
type Distances = BTreeMap<u32, usize>;
type Parents = BTreeMap<State, (usize, State, u8)>;
type Receipt = (Rewrite, Memory);

#[derive(Default)]
struct Rewrite {
    changed: usize,
    equivalent: usize,
    ops: Path,
    savings: usize,
    segment: Path,
    start: Option<State>,
}

#[derive(Clone, Copy)]
struct Store {
    address: u32,
    after: u32,
    before: u32,
    opcode: u8,
}

impl Rewrite {
    fn observe(
        &mut self,
        memory: &mut Memory,
        trace: &ProfileStepTrace,
    ) -> Result<(), String> {
        let opcode = trace.decoded.ok_or("missing instruction")?;
        if let Some(write) = trace.memory_delta.data {
            if write.address != trace.before.registers.data_pointer
                || !matches!(opcode, b'p' | b'*')
            {
                return Err("unexpected store".into());
            }
            self.store(memory, trace, Store {
                address: write.address,
                after: write.after,
                before: write.before,
                opcode,
            })
        } else if matches!(opcode, b'o' | b'j' | b'p' | b'*') {
            let _prior = self.start.get_or_insert_with(|| state(trace));
            self.segment.push(opcode);
            Ok(())
        } else if opcode == b'i' {
            self.ops.append(&mut self.segment);
            self.ops.push(opcode);
            self.start = None;
            Ok(())
        } else {
            Err("unexpected bootstrap opcode".into())
        }
    }

    fn store(
        &mut self,
        memory: &mut Memory,
        trace: &ProfileStepTrace,
        store: Store,
    ) -> Result<(), String> {
        let start = self.start.take().unwrap_or_else(|| state(trace));
        let original = verify(memory, start, store, &self.segment)?;
        if original != state(trace)
            || trace.after.registers.accumulator != store.after
            || trace.after.registers.data_pointer
                != store
                    .address
                    .checked_add(1)
                    .ok_or("store pointer overflow")?
        {
            return Err("observed store contract mismatch".into());
        }
        let limit = self.segment.len();
        if let Some(path) = propose(memory, start, store, limit) {
            let alternate = verify(memory, start, store, &path)?;
            self.changed = self.changed.saturating_add(1);
            self.equivalent = self
                .equivalent
                .saturating_add(usize::from(alternate != original));
            self.savings = self
                .savings
                .saturating_add(limit.saturating_sub(path.len()));
            self.ops.extend(path);
            self.segment.clear();
        } else {
            self.ops.append(&mut self.segment);
        }
        self.ops.push(store.opcode);
        let _prior = memory.insert(store.address, store.after);
        Ok(())
    }
}

impl Store {
    fn accepts(self, (data, accumulator): State) -> bool {
        data == self.address
            && match self.opcode {
                b'p' => {
                    profile_crazy(self.before, accumulator, 15) == self.after
                },
                b'*' => profile_rotate(self.before, CAPACITY) == self.after,
                _ => false,
            }
    }
}

// Ignore accumulator restrictions only for the admissible distance bound.
// Each actual search transition still checks the physical operand.
fn distances(memory: &Memory, target: u32) -> Distances {
    let mut reverse = BTreeMap::<u32, Vec<u32>>::new();
    for (&address, &word) in memory {
        for destination in [address.checked_add(1), word.checked_add(1)] {
            if let Some(next) =
                destination.filter(|next| memory.contains_key(next))
            {
                reverse.entry(next).or_default().push(address);
            }
        }
    }
    let mut result = BTreeMap::from([(target, 0usize)]);
    let mut pending = VecDeque::from([target]);
    while let Some(next) = pending.pop_front() {
        let cost = result.get(&next).copied().unwrap_or(0).saturating_add(1);
        for &previous in reverse.get(&next).into_iter().flatten() {
            if let Entry::Vacant(entry) = result.entry(previous) {
                let _value = entry.insert(cost);
                pending.push_back(previous);
            }
        }
    }
    result
}

fn successors(memory: &Memory, (data, accumulator): State) -> Vec<(State, u8)> {
    let Some(&word) = memory.get(&data) else {
        return Vec::new();
    };
    let mut result = Vec::with_capacity(3);
    if let Some(next) =
        data.checked_add(1).filter(|next| memory.contains_key(next))
    {
        result.push(((next, accumulator), b'o'));
        if profile_rotate(word, CAPACITY) == word {
            result.push(((next, word), b'*'));
        } else if profile_crazy(word, accumulator, 15) == word {
            result.push(((next, word), b'p'));
        }
    }
    if let Some(next) =
        word.checked_add(1).filter(|next| memory.contains_key(next))
    {
        result.push(((next, accumulator), b'j'));
    }
    result
}

fn reconstruct(
    parents: &Parents,
    start: State,
    mut state: State,
) -> Option<Path> {
    let mut path = Vec::new();
    while state != start {
        let &(_, previous, opcode) = parents.get(&state)?;
        path.push(opcode);
        state = previous;
    }
    path.reverse();
    Some(path)
}

fn propose(
    memory: &Memory,
    start: State,
    store: Store,
    limit: usize,
) -> Option<Path> {
    if limit == 0 {
        return None;
    }
    if store.accepts(start) {
        return Some(Vec::new());
    }
    if limit <= 2 {
        return (limit == 2)
            .then(|| {
                successors(memory, start)
                    .into_iter()
                    .find_map(|(state, op)| {
                        store.accepts(state).then_some(vec![op])
                    })
            })
            .flatten();
    }
    let lower = distances(memory, store.address);
    let bound = *lower.get(&start.0)?;
    if bound >= limit {
        return None;
    }
    let mut pending = BinaryHeap::from([Reverse((bound, 0usize, start))]);
    let mut parents = BTreeMap::from([(start, (0usize, start, b'o'))]);
    for _ in 0..SEARCH_LIMIT {
        let Reverse((_, cost, state)) = pending.pop()?;
        if parents.get(&state)?.0 != cost {
            continue;
        }
        if store.accepts(state) {
            return reconstruct(&parents, start, state);
        }
        let next_cost = cost.saturating_add(1);
        for (next, opcode) in successors(memory, state) {
            let Some(&remaining) = lower.get(&next.0) else {
                continue;
            };
            let estimate = next_cost.saturating_add(remaining);
            if estimate >= limit
                || parents.get(&next).is_some_and(|prior| prior.0 <= next_cost)
            {
                continue;
            }
            let _previous = parents.insert(next, (next_cost, state, opcode));
            pending.push(Reverse((estimate, next_cost, next)));
        }
    }
    None
}

// Separate checking of each actual proposed operand and the consuming store.
fn verify(
    memory: &Memory,
    start: State,
    store: Store,
    path: &[u8],
) -> Result<State, String> {
    let (mut data, mut accumulator) = start;
    for &opcode in path {
        let word = *memory.get(&data).ok_or("unobserved operand")?;
        match opcode {
            b'o' => (),
            b'j' => data = word,
            b'p' if profile_crazy(word, accumulator, 15) == word => {
                accumulator = word;
            },
            b'*' if profile_rotate(word, CAPACITY) == word => {
                accumulator = word;
            },
            _ => return Err("non-idempotent route".into()),
        }
        data = data.checked_add(1).ok_or("pointer overflow")?;
        if !memory.contains_key(&data) {
            return Err("route outside observed domain".into());
        }
    }
    if memory.get(&data) != Some(&store.before)
        || !store.accepts((data, accumulator))
    {
        return Err("store contract mismatch".into());
    }
    Ok((data, accumulator))
}

fn state(trace: &ProfileStepTrace) -> State {
    let registers = trace.before.registers;
    (registers.data_pointer, registers.accumulator)
}

fn rewrite(trial: &CompactStream) -> Result<Receipt, String> {
    let candidate = &trial.base.candidate;
    let source_end = u32::try_from(candidate.source.len())
        .map_err(|error| error.to_string())?;
    let nodes = route_domain(trial, source_end)?;
    let mut vm = machine(trial)?;
    let mut memory = Memory::new();
    let mut result = Rewrite::default();
    for index in 0..candidate.boot_steps {
        if index == PREFIX_STEPS {
            for &address in &nodes {
                let word = vm
                    .memory_word(address)
                    .map_err(|error| error.to_string())?;
                let _prior = memory.insert(address, word);
            }
        }
        let mut captured = None;
        let outcome = vm
            .step_traced(&mut |step| captured = Some(*step))
            .map_err(|error| error.to_string())?;
        let trace = captured.ok_or("missing trace")?;
        if outcome != malbolge::StepOutcome::Continued
            || trace.input.is_some()
            || trace.output.is_some()
        {
            return Err("unexpected bootstrap effect".into());
        }
        if index < PREFIX_STEPS {
            continue;
        }
        if trace.before.registers.data_pointer < source_end
            || trace
                .memory_delta
                .data
                .is_some_and(|write| write.address < source_end)
            || (index.saturating_add(1) < candidate.boot_steps
                && trace
                    .memory_delta
                    .encryption
                    .is_some_and(|write| write.address >= source_end))
        {
            return Err("source data dependency".into());
        }
        result.observe(&mut memory, &trace)?;
    }
    if !result.segment.is_empty() || result.start.is_some() {
        return Err("unclosed read-only segment".into());
    }
    check_rewrite_memory(&vm, &memory)?;
    Ok((result, memory))
}

#[test]
fn readonly_transfer_rejects_mutation_and_incompatible_accumulator()
-> Result<(), String> {
    let memory = Memory::from([(10, 0), (11, 8), (12, 2), (13, 7)]);
    let store = Store {
        address: 12,
        after: profile_crazy(2, 0, 15),
        before: 2,
        opcode: b'p',
    };
    let start = (10, 1);
    let path =
        propose(&memory, start, store, 3).ok_or("missing equivalent route")?;
    if path.len() != 2
        || verify(&memory, start, store, b"oo")? != (12, 1)
        || verify(&memory, start, store, b"*o")? != (12, 0)
    {
        return Err("equivalent store routes changed".into());
    }
    let _verified = verify(&memory, start, store, &path)?;
    for (state, invalid) in [
        (start, b"o*".as_slice()),
        (start, b"j"),
        (start, b"o"),
        ((10, 2), b"oo"),
    ] {
        if verify(&memory, state, store, invalid).is_ok() {
            return Err("invalid read-only route accepted".into());
        }
    }
    if propose(&memory, start, store, 2).is_some() {
        return Err("non-improving path admitted".into());
    }
    Ok(())
}

pub(super) fn verify_physical(
    trial: ScratchTrial,
    left: u8,
    expected: Census,
) -> Result<(), String> {
    let actual = measure_physical(trial, left)?;
    if actual != expected {
        return Err(format!("state {left}: read-only census {actual:?}"));
    }
    Ok(())
}

pub(super) fn measure_physical(
    (mut trial, incumbent, memory): ScratchTrial,
    left: u8,
) -> Result<Census, String> {
    let before = trial.base.candidate.boot_steps;
    let (result, observed) = rewrite(&trial)?;
    let steps = PREFIX_STEPS.saturating_add(result.ops.len());
    if steps.saturating_add(result.savings) != before {
        return Err("read-only savings do not match emitted steps".into());
    }
    let census = (result.changed, result.equivalent, steps);
    install_route(&mut trial, result.ops, steps)?;
    let revised = boot_with_geometry(&trial, (1_263, steps))?;
    if revised.registers() != incumbent.registers() {
        return Err("read-only rewrite changed registers".into());
    }
    check_rewrite_memory(&revised, &memory)?;
    check_rewrite_memory(&revised, &observed)?;
    check_partial_parity_streams(&revised, &trial, &checksum_wire()?, left)?;
    Ok(census)
}
