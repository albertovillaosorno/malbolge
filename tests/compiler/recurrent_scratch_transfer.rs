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
//   - Test-only whole-scratch transfer using already materialized operands.
// - Must-Not:
//   - Authorize publication or trust a proposed arithmetic trace.
// - Allows:
//   - Inputs: observed linear bootstrap and expanded-memory route domain.
//   - Outputs: shorter proposed code with exact physical replay.
//   - Side effects: isolated candidate source mutation and VM execution.

#[path = "recurrent_readonly_transfer.rs"]
mod readonly_transfer;

use std::cmp::Reverse;
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

use malbolge::{
    ProfileMachine, ProfileStepTrace, profile_crazy, profile_rotate,
};

use super::{
    CompactStream, PREFIX_STEPS, boot_with_geometry,
    check_partial_parity_streams, check_rewrite_memory, checksum_wire, chunk,
    collect_elided_ops_with_witness, install_route, local_constant_trial,
    route_domain,
};

const SCRATCH: u32 = 7_174_441;
const NEXT: u32 = SCRATCH + 1;
const CAPACITY: u32 = 14_348_907;
const ROTATIONS: usize = 15;
const DOUBLE_ROTATIONS: usize = 8;
const TRIPLE_CANDIDATES: usize = 16;

type Path = Vec<u8>;
type Edges = BTreeMap<u32, Vec<(u32, u8)>>;
type Tree = BTreeMap<u32, (u32, u8)>;
type Memory = BTreeMap<u32, u32>;
type Operands = BTreeMap<u32, Vec<u32>>;
type Uniforms = Vec<(u32, u32)>;
type Orientations = BTreeMap<u32, usize>;
type FirstFold = ((u32, u32), u32);
type MaskSearch = (Operands, Uniforms, Orientations);
type SecondMask<'addresses> = (u32, &'addresses [u32], usize);
type UniformLimit<'uniforms> = (&'uniforms [(u32, u32)], usize);
type Census = (usize, usize, usize);
type ChainedTransferCensus = (Census, Census);
type RewriteReceipt = (Path, usize, usize);
type ScratchTrial = (CompactStream, ProfileMachine, Memory);
type ScratchTrialWithCensus = (ScratchTrial, Census);

// Routes never jump through the mutable scratch word. The rest of the
// observed expanded memory is unchanged throughout a selected run.
// Bounded three-fold search over physically present operand values. This
// remains a test-only probe; no production emitter or publication gate uses it.
#[derive(Clone, Copy)]
struct TripleSearchError;

struct TripleSearch<'search> {
    limit: usize,
    operands: &'search Operands,
    state: (u32, u32),
    targets: &'search Orientations,
    transition: (u32, u32),
    uniforms: &'search Uniforms,
}

struct TripleFirst {
    after_first: u32,
    first_load: Path,
    prefix: Path,
}

struct TripleMiddle<'first> {
    first: &'first TripleFirst,
    intermediate: u32,
    middle_path: Path,
    seconds: Vec<(u32, Path)>,
}

struct TriplePrefix {
    first_load: Path,
    intermediate: u32,
    middle_path: Path,
    prefix: Path,
    second_load: Path,
}

struct TripleThird<'candidate> {
    addresses: &'candidate [u32],
    after_second: u32,
    prefix: &'candidate TriplePrefix,
    third: u32,
}

struct Graph {
    backwards: Tree,
    forward: Edges,
    trees: BTreeMap<u32, Tree>,
    words: Memory,
}

#[derive(Clone, Copy, Debug)]
struct ScratchRun {
    end: usize,
    goal: u32,
    start: usize,
}

#[derive(Default)]
struct RunScan {
    last: Option<(usize, u32)>,
    runs: Vec<ScratchRun>,
    start: usize,
}

impl RunScan {
    fn finish(&mut self) {
        if let Some((end, goal)) = self.last.take()
            && end.saturating_sub(self.start) >= 8
        {
            self.runs.push(ScratchRun {
                end,
                goal,
                start: self.start,
            });
        }
    }

    fn observe(&mut self, index: usize, trace: &ProfileStepTrace) {
        if index < PREFIX_STEPS {
            self.start = PREFIX_STEPS;
            return;
        }
        let decoded = trace.decoded;
        if matches!(decoded, Some(b'o' | b'j')) {
            return;
        }
        let external = trace.memory_delta.data.is_some_and(|write| {
            write.address != SCRATCH && write.before != write.after
        });
        if !matches!(decoded, Some(b'p' | b'*')) || external {
            self.finish();
            self.start = index.saturating_add(1);
        } else if trace.before.registers.data_pointer == SCRATCH {
            self.last = Some((
                index.saturating_add(1),
                trace.after.registers.accumulator,
            ));
        }
    }
}

impl Graph {
    fn new(vm: &ProfileMachine, nodes: &BTreeSet<u32>) -> Result<Self, String> {
        let words = nodes
            .iter()
            .map(|&address| {
                vm.memory_word(address)
                    .map(|word| (address, word))
                    .map_err(|error| error.to_string())
            })
            .collect::<Result<Memory, _>>()?;
        let (forward, reverse) = graph_edges(&words);
        Ok(Self {
            backwards: tree(SCRATCH, &reverse),
            forward,
            trees: BTreeMap::new(),
            words,
        })
    }

    fn operands(&self) -> Operands {
        let mut values = BTreeMap::<u32, Vec<u32>>::new();
        for (&address, &word) in &self.words {
            if address != SCRATCH
                && self.words.contains_key(&address.saturating_add(1))
            {
                values.entry(word).or_default().push(address);
            }
        }
        values
    }

    fn read_path(&mut self, start: u32, reads: &[(u32, u8)]) -> Option<Path> {
        let mut path = Vec::new();
        let mut data = start;
        for &(address, op) in reads {
            path.extend(self.route(data, address)?);
            path.push(op);
            data = address.checked_add(1)?;
        }
        path.extend(self.route(data, SCRATCH)?);
        Some(path)
    }

    fn route(&mut self, start: u32, end: u32) -> Option<Path> {
        let mut path = Vec::new();
        if end == SCRATCH {
            let mut cursor = start;
            while cursor != end {
                let &(next, op) = self.backwards.get(&cursor)?;
                path.push(op);
                cursor = next;
            }
        } else {
            let search = self
                .trees
                .entry(start)
                .or_insert_with(|| tree(start, &self.forward));
            let mut cursor = end;
            while cursor != start {
                let &(prev, op) = search.get(&cursor)?;
                path.push(op);
                cursor = prev;
            }
            path.reverse();
        }
        Some(path)
    }
}

impl TripleSearch<'_> {
    fn propose_first(
        &self,
        graph: &mut Graph,
        first: &TripleFirst,
    ) -> Result<Option<Path>, TripleSearchError> {
        let mut intermediate = first.after_first;
        let mut best = None;
        for middle in 0..DOUBLE_ROTATIONS {
            let middle_path =
                rotations_path(graph, NEXT, middle).ok_or(TripleSearchError)?;
            let seconds = cheapest_loads(
                graph,
                (NEXT, intermediate),
                self.operands,
                TRIPLE_CANDIDATES,
            );
            let base_len = first
                .prefix
                .len()
                .saturating_add(first.first_load.len())
                .saturating_add(1)
                .saturating_add(middle_path.len());
            if base_len.saturating_add(5) < self.limit {
                retain(
                    &mut best,
                    self.propose_seconds(graph, TripleMiddle {
                        first,
                        intermediate,
                        middle_path,
                        seconds,
                    }),
                );
            }
            intermediate = profile_rotate(intermediate, CAPACITY);
        }
        Ok(best)
    }

    fn propose_prefix(
        &self,
        graph: &mut Graph,
        pre: usize,
        rotated: u32,
    ) -> Result<Option<Path>, TripleSearchError> {
        let prefix = rotations_path(graph, self.state.0, pre)
            .ok_or(TripleSearchError)?;
        let active = if pre == 0 {
            self.state
        } else {
            (NEXT, rotated)
        };
        let firsts =
            cheapest_loads(graph, active, self.operands, TRIPLE_CANDIDATES);
        let mut best = None;
        for (first, first_load) in firsts {
            let candidate = TripleFirst {
                after_first: profile_crazy(rotated, first, 15),
                first_load,
                prefix: prefix.clone(),
            };
            retain(&mut best, self.propose_first(graph, &candidate)?);
        }
        Ok(best)
    }

    fn propose_second(
        &self,
        graph: &mut Graph,
        second: u32,
        prefix: &TriplePrefix,
    ) -> Option<Path> {
        let after_second = profile_crazy(prefix.intermediate, second, 15);
        let mut best = None;
        for (&third, addresses) in self.operands {
            let candidate = TripleThird {
                addresses,
                after_second,
                prefix,
                third,
            };
            retain(&mut best, self.propose_third(graph, &candidate));
        }
        best
    }

    fn propose_seconds(
        &self,
        graph: &mut Graph,
        middle: TripleMiddle<'_>,
    ) -> Option<Path> {
        let mut best = None;
        for (second, second_load) in middle.seconds {
            let prefix = TriplePrefix {
                first_load: middle.first.first_load.clone(),
                intermediate: middle.intermediate,
                middle_path: middle.middle_path.clone(),
                prefix: middle.first.prefix.clone(),
                second_load,
            };
            retain(&mut best, self.propose_second(graph, second, &prefix));
        }
        best
    }

    fn propose_third(
        &self,
        graph: &mut Graph,
        candidate: &TripleThird<'_>,
    ) -> Option<Path> {
        let after_third =
            profile_crazy(candidate.after_second, candidate.third, 15);
        let &post = self.targets.get(&after_third)?;
        let third_load = mask_path(
            graph,
            (NEXT, candidate.after_second),
            (candidate.third, candidate.addresses),
            self.uniforms,
        )?;
        let post_path = rotations_path(graph, NEXT, post)?;
        let mut path = candidate.prefix.prefix.clone();
        path.extend(candidate.prefix.first_load.iter().copied());
        path.push(b'p');
        path.extend(candidate.prefix.middle_path.iter().copied());
        path.extend(candidate.prefix.second_load.iter().copied());
        path.push(b'p');
        path.extend(third_load);
        path.push(b'p');
        path.extend(post_path);
        if path.len() >= self.limit
            || verify(graph, self.state, self.transition, &path).is_err()
        {
            return None;
        }
        Some(shorten_candidate(graph, self.state, self.transition, path))
    }
}

fn machine(trial: &CompactStream) -> Result<ProfileMachine, String> {
    ProfileMachine::from_source(
        malbolge::current_profile(),
        &trial.base.candidate.source,
        Vec::new(),
    )
    .map_err(|error| error.to_string())
}

fn scan(trial: &CompactStream) -> Result<Vec<ScratchRun>, String> {
    let mut vm = machine(trial)?;
    let mut scan = RunScan::default();
    let source_end = u32::try_from(trial.base.candidate.source.len())
        .map_err(|error| error.to_string())?;
    for index in 0..trial.base.candidate.boot_steps {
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
        if index >= PREFIX_STEPS
            && (trace.before.registers.data_pointer < source_end
                || trace
                    .memory_delta
                    .data
                    .is_some_and(|write| write.address < source_end)
                || (index.saturating_add(1) < trial.base.candidate.boot_steps
                    && trace
                        .memory_delta
                        .encryption
                        .is_some_and(|write| write.address >= source_end)))
        {
            return Err("source data dependency".into());
        }
        scan.observe(index, &trace);
    }
    scan.finish();
    Ok(scan.runs)
}

fn graph_edges(words: &Memory) -> (Edges, Edges) {
    let mut forward = Edges::new();
    let mut reverse = Edges::new();
    for (&address, &word) in words {
        for (target, opcode) in [
            (address.checked_add(1), b'o'),
            (word.checked_add(1).filter(|_| address != SCRATCH), b'j'),
        ] {
            if let Some(to) = target.filter(|to| words.contains_key(to)) {
                forward.entry(address).or_default().push((to, opcode));
                reverse.entry(to).or_default().push((address, opcode));
            }
        }
    }
    (forward, reverse)
}

fn tree(start: u32, edges: &Edges) -> Tree {
    let mut result = BTreeMap::from([(start, (start, b'o'))]);
    let mut pending = VecDeque::from([start]);
    while let Some(from) = pending.pop_front() {
        for &(to, op) in edges.get(&from).into_iter().flatten() {
            if let Entry::Vacant(entry) = result.entry(to) {
                let _old = entry.insert((from, op));
                pending.push_back(to);
            }
        }
    }
    result
}

fn idempotent(word: u32, accumulator: u32) -> Option<u8> {
    if profile_rotate(word, CAPACITY) == word {
        Some(b'*')
    } else if profile_crazy(word, accumulator, 15) == word {
        Some(b'p')
    } else {
        None
    }
}

fn retain(best: &mut Option<Path>, proposal: Option<Path>) {
    if let Some(candidate) = proposal
        && best
            .as_ref()
            .is_none_or(|prior| candidate.len() < prior.len())
    {
        *best = Some(candidate);
    }
}

fn read_options(
    graph: &mut Graph,
    (start, accumulator): (u32, u32),
    (address, word): (u32, u32),
    uniforms: &[(u32, u32)],
) -> Option<Path> {
    let mut best = None;
    if let Some(op) = idempotent(word, accumulator) {
        retain(&mut best, graph.read_path(start, &[(address, op)]));
    }
    for &(uniform_addr, uniform) in uniforms {
        if let Some(op) = idempotent(word, uniform) {
            retain(
                &mut best,
                graph.read_path(start, &[(uniform_addr, b'*'), (address, op)]),
            );
        }
    }
    let prefix_addr = address.checked_sub(2)?;
    if prefix_addr != SCRATCH
        && let Some(&prefix) = graph.words.get(&prefix_addr)
        && profile_crazy(word, prefix, 15) == word
    {
        if let Some(op) = idempotent(prefix, accumulator) {
            retain(
                &mut best,
                graph.read_path(start, &[(prefix_addr, op), (address, b'p')]),
            );
        }
        for &(uniform_addr, uniform) in uniforms {
            if let Some(op) = idempotent(prefix, uniform) {
                retain(
                    &mut best,
                    graph.read_path(start, &[
                        (uniform_addr, b'*'),
                        (prefix_addr, op),
                        (address, b'p'),
                    ]),
                );
            }
        }
    }
    best
}

fn mask_path(
    graph: &mut Graph,
    (start, accumulator): (u32, u32),
    (word, addresses): (u32, &[u32]),
    uniforms: &[(u32, u32)],
) -> Option<Path> {
    let mut best = if word == accumulator {
        graph.route(start, SCRATCH)
    } else {
        None
    };
    for &address in addresses {
        retain(
            &mut best,
            read_options(
                graph,
                (start, accumulator),
                (address, word),
                uniforms,
            ),
        );
    }
    best
}

fn rotate_left(word: u32) -> u32 {
    let place = CAPACITY.div_euclid(3);
    word.rem_euclid(place)
        .saturating_mul(3)
        .saturating_add(word.div_euclid(place))
}

fn target_orientations(goal: u32) -> Orientations {
    let mut value = goal;
    let mut result = BTreeMap::new();
    for rotations in 0..ROTATIONS {
        let _entry = result.entry(value).or_insert(rotations);
        value = rotate_left(value);
    }
    result
}

fn rotations_path(graph: &mut Graph, start: u32, count: usize) -> Option<Path> {
    let mut path = Vec::new();
    let mut data = start;
    for _ in 0..count {
        path.extend(graph.route(data, SCRATCH)?);
        path.push(b'*');
        data = NEXT;
    }
    Some(path)
}

fn uniform_operands(graph: &Graph) -> Uniforms {
    graph
        .words
        .range(7_174_417..=7_174_515)
        .filter_map(|(&address, &word)| {
            (address != SCRATCH
                && profile_rotate(word, CAPACITY) == word
                && graph.words.contains_key(&address.saturating_add(1)))
            .then_some((address, word))
        })
        .collect()
}

fn propose_single(
    graph: &mut Graph,
    (start, accumulator): (u32, u32),
    (before, goal): (u32, u32),
    limit: usize,
) -> Option<Path> {
    let operands = graph.operands();
    let uniforms = uniform_operands(graph);
    let targets = target_orientations(goal);
    let mut best = None;
    let mut rotated = before;
    for pre in 0..ROTATIONS {
        let (data, active) = if pre == 0 {
            (start, accumulator)
        } else {
            (NEXT, rotated)
        };
        if pre != 0 && rotated == goal {
            retain(&mut best, rotations_path(graph, start, pre));
        }
        for (&mask, addresses) in &operands {
            let intermediate = profile_crazy(rotated, mask, 15);
            let Some(&post) = targets.get(&intermediate) else {
                continue;
            };
            let prefix = rotations_path(graph, start, pre)?;
            if prefix
                .len()
                .saturating_add(post.saturating_mul(2))
                .saturating_add(1)
                >= limit
            {
                continue;
            }
            let Some(load) =
                mask_path(graph, (data, active), (mask, addresses), &uniforms)
            else {
                continue;
            };
            let mut candidate = prefix;
            candidate.extend(load);
            candidate.push(b'p');
            candidate.extend(rotations_path(graph, NEXT, post)?);
            retain(&mut best, Some(candidate));
        }
        rotated = profile_rotate(rotated, CAPACITY);
    }
    best.filter(|path| path.len() < limit)
}

fn propose(
    graph: &mut Graph,
    state: (u32, u32),
    transition: (u32, u32),
    limit: usize,
) -> Option<Path> {
    let mut best = propose_single(graph, state, transition, limit);
    let double_limit =
        best.as_ref().map_or(limit, |path| limit.min(path.len()));
    retain(
        &mut best,
        propose_double(graph, state, transition, double_limit),
    );
    best
}

// Probe two bounded full-width folds using only values physically present in
// the local expanded operand window; the second fold may be followed by
// rotation.
fn local_operands(graph: &Graph) -> Operands {
    let mut operands = Operands::new();
    for (&address, &word) in graph.words.range(7_174_417..=7_176_900) {
        if address != SCRATCH
            && graph.words.contains_key(&address.saturating_add(1))
        {
            operands.entry(word).or_default().push(address);
        }
    }
    operands
}

fn propose_double(
    graph: &mut Graph,
    state: (u32, u32),
    (before, goal): (u32, u32),
    limit: usize,
) -> Option<Path> {
    if limit < 8 {
        return None;
    }
    let operands = local_operands(graph);
    let uniforms = uniform_operands(graph);
    let search = (operands, uniforms, target_orientations(goal));
    let mut best = None;
    let mut rotated = before;
    for pre in 0..DOUBLE_ROTATIONS {
        let prefix = rotations_path(graph, state.0, pre)?;
        let active = if pre == 0 {
            state
        } else {
            (NEXT, rotated)
        };
        let current_limit = best
            .as_ref()
            .map_or(limit, |path: &Path| limit.min(path.len()));
        let available = current_limit.saturating_sub(prefix.len());
        if let Some(suffix) =
            double_at_orientation(graph, active, rotated, (&search, available))
        {
            let mut candidate = prefix;
            candidate.extend(suffix);
            retain(&mut best, Some(candidate));
        }
        rotated = profile_rotate(rotated, CAPACITY);
    }
    best.filter(|path| path.len() < limit)
}

fn double_at_orientation(
    graph: &mut Graph,
    state: (u32, u32),
    before: u32,
    (search, limit): (&MaskSearch, usize),
) -> Option<Path> {
    let (operands, _, _) = search;
    let mut best = None;
    for (&first, first_addresses) in operands {
        let current_limit = best
            .as_ref()
            .map_or(limit, |path: &Path| limit.min(path.len()));
        retain(
            &mut best,
            double_after_first(
                graph,
                (state, before),
                (first, first_addresses),
                (search, current_limit),
            ),
        );
    }
    best.filter(|path| path.len() < limit)
}

fn double_after_first(
    graph: &mut Graph,
    (state, before): FirstFold,
    (first, first_addresses): (u32, &[u32]),
    (search, limit): (&MaskSearch, usize),
) -> Option<Path> {
    let (operands, uniforms, targets) = search;
    let mut best = None;
    let mut intermediate = profile_crazy(before, first, 15);
    let mut first_path = None;
    for middle in 0..DOUBLE_ROTATIONS {
        let matching = operands
            .iter()
            .filter_map(|(&second, addresses)| {
                let after = profile_crazy(intermediate, second, 15);
                targets
                    .get(&after)
                    .map(|&post| (second, addresses.as_slice(), post))
            })
            .collect::<Vec<_>>();
        if !matching.is_empty() {
            let prefix = first_path.get_or_insert_with(|| {
                mask_path(graph, state, (first, first_addresses), uniforms)
            });
            let current_limit = best
                .as_ref()
                .map_or(limit, |path: &Path| limit.min(path.len()));
            if let Some(path) = prefix {
                retain(
                    &mut best,
                    finish_double(
                        graph,
                        (path, middle),
                        (intermediate, &matching),
                        (uniforms, current_limit),
                    ),
                );
            }
        }
        intermediate = profile_rotate(intermediate, CAPACITY);
    }
    best.filter(|path| path.len() < limit)
}

fn finish_double(
    graph: &mut Graph,
    (prefix, middle): (&Path, usize),
    (intermediate, matching): (u32, &[SecondMask<'_>]),
    (uniforms, limit): UniformLimit<'_>,
) -> Option<Path> {
    let mut base = prefix.clone();
    base.push(b'p');
    base.extend(rotations_path(graph, NEXT, middle)?);
    let mut best = None;
    for &(second, addresses, post) in matching {
        let current_limit = best
            .as_ref()
            .map_or(limit, |path: &Path| limit.min(path.len()));
        if base
            .len()
            .saturating_add(post.saturating_mul(2))
            .saturating_add(1)
            >= current_limit
        {
            continue;
        }
        let Some(load) = mask_path(
            graph,
            (NEXT, intermediate),
            (second, addresses),
            uniforms,
        ) else {
            continue;
        };
        let mut candidate = base.clone();
        candidate.extend(load);
        candidate.push(b'p');
        candidate.extend(rotations_path(graph, NEXT, post)?);
        retain(&mut best, Some(candidate));
    }
    best.filter(|path| path.len() < limit)
}

fn direct_mask_path(
    graph: &mut Graph,
    (start, accumulator): (u32, u32),
    (word, addresses): (u32, &[u32]),
) -> Option<Path> {
    if word == accumulator {
        return graph.route(start, SCRATCH);
    }
    let op = idempotent(word, accumulator)?;
    let mut best = None;
    for &address in addresses {
        retain(&mut best, graph.read_path(start, &[(address, op)]));
    }
    best
}

fn cheapest_loads(
    graph: &mut Graph,
    state: (u32, u32),
    operands: &Operands,
    count: usize,
) -> Vec<(u32, Path)> {
    let mut candidates = operands
        .iter()
        .filter_map(|(&word, addresses)| {
            direct_mask_path(graph, state, (word, addresses))
                .map(|path| (word, path))
        })
        .collect::<Vec<_>>();
    candidates.sort_by_key(|(_, path)| path.len());
    candidates.truncate(count);
    candidates
}

fn propose_triple(
    graph: &mut Graph,
    state: (u32, u32),
    transition: (u32, u32),
    limit: usize,
) -> Option<Path> {
    if limit < 12 {
        return None;
    }
    let operands = local_operands(graph);
    let uniforms = uniform_operands(graph);
    let targets = target_orientations(transition.1);
    let search = TripleSearch {
        limit,
        operands: &operands,
        state,
        targets: &targets,
        transition,
        uniforms: &uniforms,
    };
    let mut best = None;
    let mut rotated = transition.0;
    for pre in 0..DOUBLE_ROTATIONS {
        let proposal = match search.propose_prefix(graph, pre, rotated) {
            Ok(proposal) => proposal,
            Err(TripleSearchError) => return None,
        };
        retain(&mut best, proposal);
        rotated = profile_rotate(rotated, CAPACITY);
    }
    best
}

fn shorten_candidate(
    graph: &Graph,
    state: (u32, u32),
    transition: (u32, u32),
    mut candidate: Path,
) -> Path {
    while candidate.len() > 1 {
        let mut truncated = candidate.clone();
        let _last = truncated.pop();
        if verify(graph, state, transition, &truncated).is_ok() {
            candidate = truncated;
        } else {
            break;
        }
    }
    candidate
}

fn verify(
    graph: &Graph,
    (mut data, mut accumulator): (u32, u32),
    (mut scratch, goal): (u32, u32),
    path: &[u8],
) -> Result<(), String> {
    for &op in path {
        let word = if data == SCRATCH {
            scratch
        } else {
            *graph
                .words
                .get(&data)
                .ok_or("operand outside route domain")?
        };
        match op {
            b'o' => (),
            b'j' if data != SCRATCH => data = word,
            b'p' | b'*' => {
                let result = if op == b'p' {
                    profile_crazy(word, accumulator, 15)
                } else {
                    profile_rotate(word, CAPACITY)
                };
                if data == SCRATCH {
                    scratch = result;
                } else if result != word {
                    return Err("candidate mutates an external operand".into());
                }
                accumulator = result;
            },
            _ => return Err("invalid scratch route opcode".into()),
        }
        data = data.checked_add(1).ok_or("data overflow")?;
        if !graph.words.contains_key(&data) {
            return Err("route left observed domain".into());
        }
    }
    if data != NEXT || scratch != goal || accumulator != goal {
        return Err("candidate did not establish scratch/A/D contract".into());
    }
    Ok(())
}

fn decoded(vm: &ProfileMachine) -> Result<u8, String> {
    let code = vm.registers().code_pointer;
    let word = vm.memory_word(code).map_err(|error| error.to_string())?;
    malbolge::decode_profile_instruction(word, code)
        .ok_or_else(|| "decode".into())
}

fn replace_run(
    vm: &mut ProfileMachine,
    nodes: &BTreeSet<u32>,
    run: &ScratchRun,
    try_triple: bool,
) -> Result<Option<Path>, String> {
    let regs = vm.registers();
    let state = (regs.data_pointer, regs.accumulator);
    let before = vm.memory_word(SCRATCH).map_err(|error| error.to_string())?;
    let transition = (before, run.goal);
    let limit = run.end.saturating_sub(run.start);
    let mut graph = Graph::new(vm, nodes)?;
    let mut proposed_path = propose(&mut graph, state, transition, limit);
    if try_triple {
        let triple = propose_triple(&mut graph, state, transition, limit);
        if triple.as_ref().is_some_and(|candidate| {
            proposed_path
                .as_ref()
                .is_none_or(|prior| candidate.len() < prior.len())
        }) {
            proposed_path = triple;
        }
    }
    let Some(replacement) = proposed_path else {
        return Ok(None);
    };
    verify(&graph, state, transition, &replacement)?;
    let mut altered = replacement.clone();
    let _last = altered.pop().ok_or("empty replacement")?;
    if verify(&graph, state, transition, &altered).is_ok() {
        return Err("accepted truncated replacement".into());
    }
    for _ in run.start..run.end {
        if vm.step().map_err(|error| error.to_string())?
            != malbolge::StepOutcome::Continued
        {
            return Err("unexpected run outcome".into());
        }
    }
    if vm.registers().data_pointer != NEXT
        || vm.registers().accumulator != run.goal
        || vm.memory_word(SCRATCH).map_err(|error| error.to_string())?
            != run.goal
    {
        return Err("observed run did not establish contract".into());
    }
    Ok(Some(replacement))
}

fn rewrite_with_triple(
    trial: &CompactStream,
    triple_runs: &BTreeSet<usize>,
) -> Result<RewriteReceipt, String> {
    let candidate = &trial.base.candidate;
    let source_end = u32::try_from(candidate.source.len())
        .map_err(|error| error.to_string())?;
    let nodes = route_domain(trial, source_end)?;
    let runs = scan(trial)?;
    let mut remaining = runs.iter().enumerate().peekable();
    let mut vm = machine(trial)?;
    let mut result = Vec::new();
    let mut index = 0usize;
    let mut replaced = 0usize;
    while index < candidate.boot_steps {
        if remaining.peek().is_some_and(|(_, run)| run.start == index) {
            let (run_index, run) = remaining.next().ok_or("missing run")?;
            if let Some(path) = replace_run(
                &mut vm,
                &nodes,
                run,
                triple_runs.contains(&run_index),
            )? {
                result.extend(path);
                replaced = replaced.saturating_add(1);
                index = run.end;
                continue;
            }
        }
        if index >= PREFIX_STEPS {
            result.push(decoded(&vm)?);
        }
        if vm.step().map_err(|error| error.to_string())?
            != malbolge::StepOutcome::Continued
        {
            return Err("unexpected original outcome".into());
        }
        index = index.saturating_add(1);
    }
    Ok((result, runs.len(), replaced))
}

fn rewrite(trial: &CompactStream) -> Result<RewriteReceipt, String> {
    rewrite_with_triple(trial, &BTreeSet::new())
}

fn scratch_transfer_trial_with_triple(
    left: u8,
    passes: [usize; 3],
    selected_count: usize,
) -> Result<ScratchTrialWithCensus, String> {
    let mut trial = local_constant_trial(
        left,
        chunk::initialize_uniform_parity_chunk_seeds,
    )?;
    let mut memory = Memory::new();
    let mut incumbent =
        boot_with_geometry(&trial, (1_263, trial.base.candidate.boot_steps))?;
    for (steps, (pair, overwrite)) in
        passes
            .into_iter()
            .zip([(false, true), (true, true), (true, false)])
    {
        let receipt = collect_elided_ops_with_witness(&trial, pair, overwrite)?;
        if receipt.boot.registers != incumbent.registers() {
            return Err("incumbent register mismatch".into());
        }
        check_rewrite_memory(&incumbent, &receipt.memory)?;
        memory.extend(receipt.memory);
        install_route(&mut trial, receipt.boot.ops, steps)?;
        incumbent = boot_with_geometry(&trial, (1_263, steps))?;
        check_rewrite_memory(&incumbent, &memory)?;
    }
    if memory.len() != 2_880 {
        return Err("incumbent route domain changed".into());
    }
    let runs = scan(&trial)?;
    let mut selected_runs = runs
        .iter()
        .enumerate()
        .map(|(index, run)| (index, run.end.saturating_sub(run.start)))
        .collect::<Vec<_>>();
    selected_runs.sort_by_key(|(_, length)| Reverse(*length));
    selected_runs.truncate(selected_count);
    let selected = selected_runs
        .into_iter()
        .map(|(index, _)| index)
        .collect::<BTreeSet<_>>();
    let (ops, run_count, replaced) = rewrite_with_triple(&trial, &selected)?;
    let steps = PREFIX_STEPS.saturating_add(ops.len());
    install_route(&mut trial, ops, steps)?;
    let revised = boot_with_geometry(&trial, (1_263, steps))?;
    if revised.registers() != incumbent.registers() {
        return Err("scratch rewrite changed registers".into());
    }
    check_rewrite_memory(&revised, &memory)?;
    Ok(((trial, revised, memory), (run_count, replaced, steps)))
}

#[test]
fn scratch_transfer_triple_non_adoption() -> Result<(), String> {
    let ((trial, revised, _memory), census) =
        scratch_transfer_trial_with_triple(0, [111_015, 110_423, 110_373], 5)?;
    // The frozen 107,088-step hypothesis did not reproduce. Require the
    // measured negative result, not a successful optimization claim.
    if census != (542, 196, 107_600) {
        return Err(format!("triple non-adoption census: {census:?}"));
    }
    // This is slower than the retained two-fold plus read-only route
    // witness (107,294 steps). Still check the actual guest semantics.
    check_partial_parity_streams(&revised, &trial, &checksum_wire()?, 0)?;
    Ok(())
}

#[test]
fn scratch_transfer_zero_state() -> Result<(), String> {
    scratch_transfer_probe(
        0,
        [111_015, 110_423, 110_373],
        (542, 196, 107_601),
        (66, 50, 107_294),
    )
}

#[test]
fn scratch_transfer_nonzero_state() -> Result<(), String> {
    scratch_transfer_probe(
        193,
        [111_004, 110_412, 110_362],
        (543, 196, 107_588),
        (67, 51, 107_279),
    )
}

fn scratch_transfer_probe(
    left: u8,
    passes: [usize; 3],
    expected: Census,
    readonly_expected: Census,
) -> Result<(), String> {
    let (trial, revised, memory) =
        scratch_transfer_trial(left, passes, expected)?;
    check_partial_parity_streams(&revised, &trial, &checksum_wire()?, left)?;
    readonly_transfer::verify_physical(
        (trial, revised, memory),
        left,
        readonly_expected,
    )
}

fn scratch_transfer_trial(
    left: u8,
    passes: [usize; 3],
    expected: Census,
) -> Result<ScratchTrial, String> {
    let mut trial = local_constant_trial(
        left,
        chunk::initialize_uniform_parity_chunk_seeds,
    )?;
    let mut memory = Memory::new();
    let mut incumbent =
        boot_with_geometry(&trial, (1_263, trial.base.candidate.boot_steps))?;
    for (steps, (pair, overwrite)) in
        passes
            .into_iter()
            .zip([(false, true), (true, true), (true, false)])
    {
        let receipt = collect_elided_ops_with_witness(&trial, pair, overwrite)?;
        if receipt.boot.registers != incumbent.registers() {
            return Err("incumbent register mismatch".into());
        }
        check_rewrite_memory(&incumbent, &receipt.memory)?;
        memory.extend(receipt.memory);
        install_route(&mut trial, receipt.boot.ops, steps)?;
        incumbent = boot_with_geometry(&trial, (1_263, steps))?;
        check_rewrite_memory(&incumbent, &memory)?;
    }
    if memory.len() != 2_880 {
        return Err("incumbent route domain changed".into());
    }
    let (ops, runs, replaced) = rewrite(&trial)?;
    let steps = PREFIX_STEPS.saturating_add(ops.len());
    install_route(&mut trial, ops, steps)?;
    let revised = boot_with_geometry(&trial, (1_263, steps))?;
    if revised.registers() != incumbent.registers() {
        return Err("scratch rewrite changed registers".into());
    }
    check_rewrite_memory(&revised, &memory)?;
    if expected != (runs, replaced, steps) {
        return Err(format!(
            "state {left}: {runs} runs, {replaced} replaced, {steps} steps"
        ));
    }
    Ok((trial, revised, memory))
}

// Apply the same final two passes to an independently replayed candidate.
pub(super) fn measure_chained(
    (mut trial, incumbent, memory): ScratchTrial,
    left: u8,
) -> Result<ChainedTransferCensus, String> {
    let (ops, runs, replaced) = rewrite(&trial)?;
    let steps = PREFIX_STEPS.saturating_add(ops.len());
    install_route(&mut trial, ops, steps)?;
    let revised = boot_with_geometry(&trial, (1_263, steps))?;
    if revised.registers() != incumbent.registers() {
        return Err("chained scratch rewrite changed registers".into());
    }
    check_rewrite_memory(&revised, &memory)?;
    let readonly =
        readonly_transfer::measure_physical((trial, revised, memory), left)?;
    Ok(((runs, replaced, steps), readonly))
}
