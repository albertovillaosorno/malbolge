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
//   - Fixed-trace routing cost for the retained compact checksum bootstrap.
// - Must-Not:
//   - Claim a re-encoded guest, universal lower bound, or publication.
// - Allows:
//   - Inputs: two independently booted retained physical candidates.
//   - Outputs: bounded hypothetical route lengths from observed VM words.
//   - Side effects: isolated normative execution only.
// - Split-When:
//   - Route proposals need a separate physical source re-encoding test.
// - Merge-When:
//   - A verified production bootstrap owns this routing evidence.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use malbolge::{ProfileMachine, ProfileStepTrace};

use super::{CompactStream, boot_with_geometry, chunk, local_constant_trial};

// Diagnostic only: fixed-trace route lengths, never modified code.
#[derive(Debug, Default)]
struct ExistingPointerWalks {
    baseline: usize,
    detour_covered: usize,
    detour_runs: usize,
    detour_savings: BTreeMap<u32, usize>,
    eligible: usize,
    improved_runs: usize,
    route: RouteCensus,
    savings: BTreeMap<u32, usize>,
}

#[derive(Default)]
struct ObservedWalk {
    expanded: bool,
    origin: Option<u32>,
    words: Vec<u32>,
}

#[derive(Default)]
struct ReadOnlyRoute {
    expanded: bool,
    origin: Option<u32>,
    steps: usize,
}

#[derive(Debug, Default)]
struct RouteCensus {
    covered: usize,
    improved_runs: usize,
    nodes: usize,
    savings: BTreeMap<u32, usize>,
    steps: usize,
}

impl ObservedWalk {
    fn finish(
        &mut self,
        totals: &mut ExistingPointerWalks,
        vm: &ProfileMachine,
    ) -> Result<(), String> {
        let Some(start) = self.origin.take() else {
            return Ok(());
        };
        let length = self.words.len();
        totals.baseline = totals.baseline.saturating_add(length);
        if self.expanded {
            totals.eligible = totals.eligible.saturating_add(length);
            let shortest = shortest_observed_walk(start, &self.words)?;
            let savings =
                length.checked_sub(shortest).ok_or("walk cost increased")?;
            if savings != 0 {
                totals.improved_runs = totals.improved_runs.saturating_add(1);
                let entry = totals.savings.entry(start).or_default();
                *entry = entry.saturating_add(savings);
            }
        }
        if self.expanded {
            Self::measure_local_detour(start, length, totals, vm)?;
        }
        self.words.clear();
        Ok(())
    }

    fn measure_local_detour(
        start: u32,
        length: usize,
        totals: &mut ExistingPointerWalks,
        vm: &ProfileMachine,
    ) -> Result<(), String> {
        // Encompasses frame, scratch, target roots, the mask and seed bank,
        // and the local directory. No data pointer may leave this window.
        const LOWER: u32 = 7_174_416;
        const UPPER: u32 = 7_176_900;
        let end = vm.registers().data_pointer;
        if !(LOWER..=UPPER).contains(&start) || !(LOWER..=UPPER).contains(&end)
        {
            return Ok(());
        }
        let shortest = shortest_local_walk(
            (start, end),
            |address| (LOWER..=UPPER).contains(&address),
            |address| {
                vm.memory_word(address).map_err(|error| error.to_string())
            },
        )?;
        let saving = length
            .checked_sub(shortest)
            .ok_or("local detour cost increased")?;
        totals.detour_covered = totals.detour_covered.saturating_add(length);
        if saving != 0 {
            totals.detour_runs = totals.detour_runs.saturating_add(1);
            let entry = totals.detour_savings.entry(start).or_default();
            *entry = entry.saturating_add(saving);
        }
        Ok(())
    }

    fn record(
        &mut self,
        step: &ProfileStepTrace,
        word: u32,
        source_end: u32,
    ) -> Result<(), String> {
        let data = step.before.registers.data_pointer;
        let start = *self.origin.get_or_insert(data);
        if self.words.is_empty() {
            self.expanded = true;
        }
        let offset = u32::try_from(self.words.len())
            .map_err(|error| error.to_string())?;
        if start.checked_add(offset) != Some(data)
            || data.checked_add(1) != Some(step.after.registers.data_pointer)
            || step.memory_delta.data.is_some()
            || step.before.registers.accumulator
                != step.after.registers.accumulator
        {
            return Err(
                "no-op walk is not a contiguous read-only D advance".into()
            );
        }
        // Restrict the hypothetical operands to expanded data, with all
        // actual code encryption below that range throughout the walk.
        self.expanded &= data >= source_end
            && step.before.registers.code_pointer < source_end
            && step
                .memory_delta
                .encryption
                .is_none_or(|write| write.address < source_end);
        self.words.push(word);
        Ok(())
    }
}

impl ReadOnlyRoute {
    fn finish(
        &mut self,
        totals: &mut RouteCensus,
        vm: &ProfileMachine,
        nodes: &BTreeSet<u32>,
    ) -> Result<(), String> {
        let Some(start) = self.origin.take() else {
            return Ok(());
        };
        let length = self.steps;
        self.steps = 0;
        totals.steps = totals.steps.saturating_add(length);
        if !self.expanded {
            return Ok(());
        }
        totals.covered = totals.covered.saturating_add(length);
        let end = vm.registers().data_pointer;
        let shortest = shortest_local_walk(
            (start, end),
            |address| nodes.contains(&address),
            |address| {
                vm.memory_word(address).map_err(|error| error.to_string())
            },
        )?;
        let saving =
            length.checked_sub(shortest).ok_or("route cost increased")?;
        if saving != 0 {
            totals.improved_runs = totals.improved_runs.saturating_add(1);
            let entry = totals.savings.entry(start).or_default();
            *entry = entry.saturating_add(saving);
        }
        Ok(())
    }

    fn record(
        &mut self,
        step: &ProfileStepTrace,
        source_end: u32,
    ) -> Result<(), String> {
        let before = step.before.registers;
        let after = step.after.registers;
        if self.origin.is_none() {
            self.origin = Some(before.data_pointer);
            self.expanded = true;
        }
        if before.accumulator != after.accumulator
            || step.memory_delta.data.is_some()
        {
            return Err("route changed A or wrote data".into());
        }
        self.expanded &= before.data_pointer >= source_end
            && after.data_pointer >= source_end
            && before.code_pointer < source_end
            && step
                .memory_delta
                .encryption
                .is_none_or(|write| write.address < source_end);
        self.steps = self.steps.saturating_add(1);
        Ok(())
    }
}

// Reverse DP over the exact observed words. Every edge is one ordinary
// no-op or one forward j whose landing remains inside this same walk.
fn shortest_observed_walk(start: u32, words: &[u32]) -> Result<usize, String> {
    let mut costs = vec![0usize; words.len().saturating_add(1)];
    for (index, &word) in words.iter().enumerate().rev() {
        let next = index.saturating_add(1);
        let mut best = costs
            .get(next)
            .ok_or("walk suffix missing")?
            .saturating_add(1);
        let landing = word
            .checked_add(1)
            .and_then(|address| address.checked_sub(start))
            .and_then(|offset| usize::try_from(offset).ok());
        if let Some(offset) = landing.filter(|&offset| offset > next)
            && let Some(cost) = costs.get(offset)
        {
            best = best.min(cost.saturating_add(1));
        }
        *costs.get_mut(index).ok_or("walk prefix missing")? = best;
    }
    costs
        .first()
        .copied()
        .ok_or_else(|| "walk cost missing".into())
}

// A larger diagnostic graph allows forward and backward j edges anywhere
// within the local scratch/mask/directory window, but never enters source,
// wraps through memory zero, or fabricates a new pointer word.
fn shortest_local_walk(
    (start, end): (u32, u32),
    allowed: impl Fn(u32) -> bool,
    word: impl Fn(u32) -> Result<u32, String>,
) -> Result<usize, String> {
    if !allowed(start) || !allowed(end) {
        return Err("local route endpoint outside window".into());
    }
    let mut pending = VecDeque::from([(start, 0usize)]);
    let mut visited = BTreeSet::from([start]);
    while let Some((address, cost)) = pending.pop_front() {
        if address == end {
            return Ok(cost);
        }
        let landings = [address.checked_add(1), word(address)?.checked_add(1)];
        for landing in landings.into_iter().flatten() {
            if allowed(landing) && visited.insert(landing) {
                pending.push_back((landing, cost.saturating_add(1)));
            }
        }
    }
    Err("no route inside fixed local window".into())
}

pub(super) fn route_domain(
    trial: &CompactStream,
    source_end: u32,
) -> Result<BTreeSet<u32>, String> {
    let candidate = &trial.base.candidate;
    let mut vm = ProfileMachine::from_source(
        malbolge::current_profile(),
        &candidate.source,
        Vec::new(),
    )
    .map_err(|error| error.to_string())?;
    let mut nodes = BTreeSet::new();
    let outcome = vm
        .run_traced(candidate.boot_steps, &mut |step| {
            for address in [
                step.before.registers.data_pointer,
                step.after.registers.data_pointer,
            ] {
                if address >= source_end {
                    let _inserted = nodes.insert(address);
                }
            }
        })
        .map_err(|error| error.to_string())?;
    if outcome
        != (malbolge::RunOutcome::BudgetExhausted {
            steps: candidate.boot_steps,
        })
    {
        return Err("route domain did not complete bootstrap".into());
    }
    Ok(nodes)
}

fn observed_pointer_walks(
    trial: &CompactStream,
) -> Result<ExistingPointerWalks, String> {
    let candidate = &trial.base.candidate;
    let source_end = u32::try_from(candidate.source.len())
        .map_err(|error| error.to_string())?;
    let mut vm = ProfileMachine::from_source(
        malbolge::current_profile(),
        &candidate.source,
        Vec::new(),
    )
    .map_err(|error| error.to_string())?;
    let nodes = route_domain(trial, source_end)?;
    let mut totals = ExistingPointerWalks::default();
    totals.route.nodes = nodes.len();
    let mut walk = ObservedWalk::default();
    let mut route = ReadOnlyRoute::default();
    for _ in 0..candidate.boot_steps {
        let code = vm.registers().code_pointer;
        let code_word =
            vm.memory_word(code).map_err(|error| error.to_string())?;
        let decoded = malbolge::decode_profile_instruction(code_word, code);
        if decoded != Some(b'o') {
            walk.finish(&mut totals, &vm)?;
        }
        if !matches!(decoded, Some(b'o' | b'j')) {
            route.finish(&mut totals.route, &vm, &nodes)?;
        }
        let word = vm
            .memory_word(vm.registers().data_pointer)
            .map_err(|error| error.to_string())?;
        let mut captured = None;
        let outcome = vm
            .step_traced(&mut |step| captured = Some(*step))
            .map_err(|error| error.to_string())?;
        let trace = captured.ok_or("missing boot step")?;
        if outcome != malbolge::StepOutcome::Continued
            || trace.decoded != decoded
            || trace.input.is_some()
            || trace.output.is_some()
        {
            return Err(
                "bootstrap step unexpectedly terminated or performed I/O"
                    .into(),
            );
        }
        if trace.decoded == Some(b'o') {
            walk.record(&trace, word, source_end)?;
        }
        if matches!(trace.decoded, Some(b'o' | b'j')) {
            route.record(&trace, source_end)?;
        }
    }
    walk.finish(&mut totals, &vm)?;
    route.finish(&mut totals.route, &vm, &nodes)?;
    Ok(totals)
}

#[test]
fn compact_sweep_existing_pointer_walk_opportunities() -> Result<(), String> {
    for (left, steps, no_ops, expected) in [
        (0u8, 138_034usize, 99_640usize, [
            99_548, 70_288, 119_126, 118_960, 1_323, 14_863,
        ]),
        (193, 138_100, 99_672, [
            99_580, 70_306, 119_173, 119_007, 1_325, 14_876,
        ]),
    ] {
        let trial = local_constant_trial(
            left,
            chunk::initialize_compact_sweep_chunk_seeds,
        )?;
        let _base = boot_with_geometry(&trial, (1_263, steps))?;
        let measured = observed_pointer_walks(&trial)?;
        check_walk_receipt(&measured, no_ops, expected)?;
    }
    Ok(())
}

fn check_walk_receipt(
    measured: &ExistingPointerWalks,
    no_ops: usize,
    expected: [usize; 6],
) -> Result<(), String> {
    let actual = [
        measured.eligible,
        measured.detour_covered,
        measured.route.steps,
        measured.route.covered,
        measured.route.improved_runs,
        measured.route.savings.values().sum::<usize>(),
    ];
    if measured.baseline != no_ops
        || actual != expected
        || measured.improved_runs != 301
        || measured.savings.values().sum::<usize>() != 4_187
        || measured.detour_runs != 552
        || measured.detour_savings.values().sum::<usize>() != 7_778
        || measured.route.nodes != 2_880
    {
        return Err(format!("walk coverage differs: {measured:?}"));
    }
    check_route_origins(&measured.route)
}

fn check_route_origins(route: &RouteCensus) -> Result<(), String> {
    let mut ranked = route
        .savings
        .iter()
        .map(|(&origin, &saving)| (saving, origin))
        .collect::<Vec<_>>();
    ranked.sort_unstable_by(|lhs, rhs| rhs.cmp(lhs));
    if ranked.get(..5)
        != Some(&[
            (2_186, 7_174_472),
            (1_466, 7_174_470),
            (1_424, 7_174_442),
            (392, 7_174_428),
            (284, 7_176_712),
        ])
    {
        return Err(format!(
            "route hot origins changed: {:?}",
            ranked.get(..5)
        ));
    }
    Ok(())
}

#[test]
fn route_graph_keeps_endpoints_and_rejects_outside_shortcuts()
-> Result<(), String> {
    let words = [12u32, 0, 0, 13];
    if shortest_observed_walk(10, &words)? != 2
        || shortest_observed_walk(10, &[99, 0, 0, 0])? != 4
    {
        return Err("forward walk accepted an outside edge".into());
    }
    let word = |address| {
        Ok(match address {
            12 => 9,
            10 => 15,
            _ => 0,
        })
    };
    if shortest_local_walk(
        (12, 16),
        |address| (10..=16).contains(&address),
        word,
    )? != 2
        || shortest_local_walk(
            (12, 16),
            |address| (12..=16).contains(&address),
            word,
        )? != 4
    {
        return Err("local route did not respect its graph domain".into());
    }
    Ok(())
}
