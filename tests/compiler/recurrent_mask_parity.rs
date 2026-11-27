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
//   - Experimental single-fold synthesis of recurrent scratch transitions.
// - Must-Not:
//   - Authorize guest publication or replace the production initializer.
// - Allows:
//   - Inputs: exact N15 scratch words and existing mask-bank geometry.
//   - Outputs: proposed physical instruction sequences.
// - Side effects: isolated emitter and independent guest replay only.
// - Split-When:
//   - Another mask-bank geometry needs a separate cost model.
// - Merge-When:
//   - A verified general bootstrap supersedes this initializer.

use std::iter::once;
use std::sync::OnceLock;

use malbolge::{profile_crazy, profile_rotate};

use super::{
    ALL_TWOS, BuildError, CHUNK_NEXT, CHUNK_TWOS, Emitter, WordDigits,
    adjacent_column_cost, apply_single_column, complement_scratch,
    finish_scratch, frontier_allowed, frontier_next, patch_frontier_scratch,
    rotate_scratch, uniform_scratch_transform, uniform_transform_candidates,
    word_trits,
};

const STATES: usize = 54;
const MAX_FOLDS: usize = 4;
const COMPLEMENT_COST: u32 = 4;

static EDGES: OnceLock<Option<Vec<EdgeRow>>> = OnceLock::new();

type EdgeRow = [Option<Edge>; STATES];
type CostRow = [Option<u32>; STATES];
type DecisionRow = [Option<Decision>; STATES];
type DecisionCost = (Option<u32>, Option<Decision>);
type Transition = (usize, usize);
type TransitionList = Vec<Transition>;

// The high twelve trits of a raw mask are all two. A raw fold toggles
// their complement (1 <-> 2, 0 unchanged). A logical window factors out
// that global parity, so the other twelve logical trits never change.
#[derive(Clone, Copy)]
struct State {
    complemented: bool,
    window: u32,
}

impl State {
    fn fold(self, column: u32) -> Self {
        let raw = logical_window(self.window, self.complemented);
        let changed = profile_crazy(raw, column, 3);
        Self {
            complemented: !self.complemented,
            window: logical_window(changed, !self.complemented),
        }
    }

    fn from_index(index: usize) -> Option<Self> {
        Some(Self {
            complemented: index >= 27,
            window: u32::try_from(index.rem_euclid(27)).ok()?,
        })
    }

    fn index(self) -> Option<usize> {
        usize::try_from(self.window)
            .ok()?
            .checked_add(if self.complemented {
                27
            } else {
                0
            })
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct Edge {
    cost: u32,
    masks: [Option<u32>; MAX_FOLDS],
}

impl Edge {
    const EMPTY: Self = Self {
        cost: 0,
        masks: [None; MAX_FOLDS],
    };

    fn append(mut self, position: usize, column: u32) -> Option<Self> {
        self.cost = self.cost.checked_add(column_cost(column))?;
        *self.masks.get_mut(position)? = Some(column);
        Some(self)
    }
}

#[derive(Clone, Copy)]
struct Decision {
    edge: Edge,
    next: usize,
}

struct Plan {
    cost: u32,
    phases: [Edge; 15],
    rotations: usize,
}

impl Plan {
    fn phase_count(&self) -> usize {
        self.rotations.saturating_add(1).min(15)
    }

    fn steps(&self) -> Option<usize> {
        usize::try_from(self.cost)
            .ok()?
            .checked_add(self.rotations.checked_mul(2)?)
    }
}

fn logical_window(raw: u32, complemented: bool) -> u32 {
    if complemented {
        profile_crazy(raw, 26, 3)
    } else {
        raw
    }
}

fn column_cost(column: u32) -> u32 {
    if column == 26 {
        COMPLEMENT_COST
    } else {
        adjacent_column_cost(column).saturating_sub(COMPLEMENT_COST)
    }
}

fn retain_edge(slot: &mut Option<Edge>, candidate: Edge) {
    if slot.is_none_or(|previous| candidate < previous) {
        *slot = Some(candidate);
    }
}

fn advance_edges(current: &EdgeRow, position: usize) -> Option<EdgeRow> {
    let mut next = [None; STATES];
    for (index, entry) in current.iter().enumerate() {
        let Some(prefix) = entry else {
            continue;
        };
        let state = State::from_index(index)?;
        for column in 0..27u32 {
            let candidate = prefix.append(position, column)?;
            let destination = state.fold(column).index()?;
            retain_edge(next.get_mut(destination)?, candidate);
        }
    }
    Some(next)
}

fn edge_row(start: usize) -> Option<EdgeRow> {
    let mut current = [None; STATES];
    *current.get_mut(start)? = Some(Edge::EMPTY);
    let mut best = current;
    for position in 0..MAX_FOLDS {
        current = advance_edges(&current, position)?;
        for (slot, entry) in best.iter_mut().zip(current) {
            if let Some(candidate) = entry {
                retain_edge(slot, candidate);
            }
        }
    }
    Some(best)
}

fn edges() -> Option<&'static [EdgeRow]> {
    EDGES
        .get_or_init(|| (0..STATES).map(edge_row).collect())
        .as_deref()
}

fn phase_destinations(
    digits: (&WordDigits, &WordDigits),
    phase: usize,
) -> Option<TransitionList> {
    let mut transitions = Vec::new();
    for index in 0..STATES {
        let state = State::from_index(index)?;
        if frontier_allowed(digits.1, phase, state.window) {
            let next = State {
                window: frontier_next(digits, phase, state.window)?,
                ..state
            };
            transitions.push((index, next.index()?));
        }
    }
    Some(transitions)
}

fn best_decision(
    edges: &EdgeRow,
    destinations: &[Transition],
    suffix: &CostRow,
) -> Option<DecisionCost> {
    let mut cost = None;
    let mut decision = None;
    for &(target, next) in destinations {
        let (Some(edge), Some(tail)) =
            (*edges.get(target)?, *suffix.get(next)?)
        else {
            continue;
        };
        let candidate = edge.cost.checked_add(tail)?;
        if cost.is_none_or(|previous| candidate < previous) {
            cost = Some(candidate);
            decision = Some(Decision { edge, next });
        }
    }
    Some((cost, decision))
}

fn phase_row(
    destinations: &[Transition],
    suffix: &CostRow,
) -> Option<(CostRow, DecisionRow)> {
    let mut costs = [None; STATES];
    let mut decisions = [None; STATES];
    for ((edges, cost), decision) in
        edges()?.iter().zip(&mut costs).zip(&mut decisions)
    {
        (*cost, *decision) = best_decision(edges, destinations, suffix)?;
    }
    Some((costs, decisions))
}

// A partial rotation cycle can only alter the trits that pass through
// the three-trit window. Undo the final orientation before solving it.
fn logical_goal(
    mut after: u32,
    (complemented, rotations): (bool, usize),
) -> Option<u32> {
    let capacity = ALL_TWOS.checked_add(1)?;
    for _ in 0..15usize.checked_sub(rotations)?.rem_euclid(15) {
        after = profile_rotate(after, capacity);
    }
    Some(if complemented {
        profile_crazy(after, ALL_TWOS, 15)
    } else {
        after
    })
}

fn final_window(digits: &WordDigits, phase: usize) -> Option<u32> {
    let mut value = 0u32;
    for (offset, place) in [1u32, 3, 9].into_iter().enumerate() {
        let position = phase.checked_add(offset)?.rem_euclid(15);
        value = value.checked_add(digits.get(position)?.checked_mul(place)?)?;
    }
    Some(value)
}

fn rotation_destinations(
    digits: (&WordDigits, &WordDigits),
    phase: usize,
    (complemented, rotations): (bool, usize),
) -> Option<TransitionList> {
    if phase < rotations {
        return phase_destinations(digits, phase);
    }
    // The last partial-cycle window is not rotated. All three of its
    // trits must already equal the target, including wrapped positions.
    let target = State {
        complemented,
        window: final_window(digits.1, phase)?,
    }
    .index()?;
    Some(vec![(target, target)])
}

fn initial_suffix(complemented: bool) -> Option<CostRow> {
    let mut costs = [None; STATES];
    for (index, cost) in costs.iter_mut().enumerate() {
        if State::from_index(index)?.complemented == complemented {
            *cost = Some(0);
        }
    }
    Some(costs)
}

fn read_plan(
    rows: &[DecisionRow],
    before: u32,
    costs: &CostRow,
    rotations: usize,
) -> Option<Plan> {
    let mut index = usize::try_from(before.rem_euclid(27)).ok()?;
    let cost = (*costs.get(index)?)?;
    let mut phases = [Edge::EMPTY; 15];
    for (row, edge) in rows.iter().zip(&mut phases) {
        let decision = (*row.get(index)?)?;
        *edge = decision.edge;
        index = decision.next;
    }
    Some(Plan { cost, phases, rotations })
}

fn plan_with_parity(
    before: u32,
    after: u32,
    (complemented, rotations): (bool, usize),
) -> Option<Plan> {
    let goal = logical_goal(after, (complemented, rotations))?;
    let digits = (&word_trits(before), &word_trits(goal));
    let untouched = rotations.checked_add(3)?;
    if !digits
        .0
        .iter()
        .zip(digits.1)
        .skip(untouched)
        .all(|(initial, target)| initial == target)
    {
        return None;
    }
    let mut costs = initial_suffix(complemented)?;
    let mut rows = vec![[None; STATES]; rotations.checked_add(1)?.min(15)];
    for (phase, row) in rows.iter_mut().enumerate().rev() {
        let destinations =
            rotation_destinations(digits, phase, (complemented, rotations))?;
        (costs, *row) = phase_row(&destinations, &costs)?;
    }
    read_plan(&rows, before, &costs, rotations)
}

fn plan(before: u32, after: u32) -> Option<Plan> {
    let even = plan_with_parity(before, after, (false, 15))?;
    let odd = plan_with_parity(before, after, (true, 15))?;
    Some(if odd.cost < even.cost {
        odd
    } else {
        even
    })
}

fn emit_raw(emitter: &mut Emitter<'_>, column: u32) -> Result<(), BuildError> {
    if column == 26 {
        if emitter.data != CHUNK_NEXT {
            emitter.go(CHUNK_TWOS)?;
        }
        complement_scratch(emitter)
    } else {
        apply_single_column(emitter, column)
    }
}

fn emit_plan(emitter: &mut Emitter<'_>, plan: &Plan) -> Result<(), BuildError> {
    for (phase, edge) in plan.phases.iter().take(plan.phase_count()).enumerate()
    {
        for column in edge.masks.into_iter().flatten() {
            emit_raw(emitter, column)?;
        }
        if phase < plan.rotations {
            rotate_scratch(emitter)?;
        }
    }
    finish_scratch(emitter, true)
}

pub(in super::super) fn patch_parity_scratch(
    emitter: &mut Emitter<'_>,
    before: u32,
    after: u32,
) -> Result<(), BuildError> {
    let start = emitter.source.len();
    let data = emitter.data;
    patch_frontier_scratch(emitter, before, after)?;
    let mut best_end = emitter.data;
    let mut best = emitter.source.split_off(start);
    if let Some(plan) = plan(before, after) {
        emitter.data = data;
        let result = emit_plan(emitter, &plan);
        let alternative = emitter.source.split_off(start);
        if result.is_ok() && alternative.len() < best.len() {
            best = alternative;
            best_end = emitter.data;
        }
    }
    emitter.source.extend(best);
    emitter.data = best_end;
    Ok(())
}

fn partial_plans(before: u32, after: u32) -> impl Iterator<Item = Plan> {
    (0..15usize).flat_map(move |rotations| {
        [false, true].into_iter().filter_map(move |complemented| {
            let candidate =
                plan_with_parity(before, after, (complemented, rotations))?;
            // A zero-operation plan leaves A unknown; it is never emitted.
            let _steps = candidate.steps().filter(|&steps| steps > 0)?;
            Some(candidate)
        })
    })
}

pub(in super::super) fn patch_partial_parity_scratch(
    emitter: &mut Emitter<'_>,
    before: u32,
    after: u32,
) -> Result<(), BuildError> {
    let start = emitter.source.len();
    let data = emitter.data;
    patch_parity_scratch(emitter, before, after)?;
    let mut best_end = emitter.data;
    let mut best = emitter.source.split_off(start);
    for plan in partial_plans(before, after) {
        if plan.steps().is_none_or(|steps| steps >= best.len()) {
            continue;
        }
        emitter.data = data;
        let result = emit_plan(emitter, &plan);
        let alternative = emitter.source.split_off(start);
        if result.is_ok() && alternative.len() < best.len() {
            best = alternative;
            best_end = emitter.data;
        }
    }
    emitter.source.extend(best);
    emitter.data = best_end;
    Ok(())
}

// A uniform zero/one fold is non-invertible and cannot be represented by
// the parity frontier. Try it as a separate prelude, then solve the exact
// remaining orientation with the same bounded parity state machine.
fn best_parity_plan(before: u32, after: u32) -> Option<Plan> {
    let full = plan(before, after)?;
    once(full)
        .chain(partial_plans(before, after))
        .min_by_key(Plan::steps)
}

fn patch_best_parity(
    emitter: &mut Emitter<'_>,
    before: u32,
    after: u32,
) -> Result<(), BuildError> {
    let candidate = best_parity_plan(before, after).ok_or(super::LAYOUT)?;
    emit_plan(emitter, &candidate)
}

pub(in super::super) fn patch_uniform_parity_scratch(
    emitter: &mut Emitter<'_>,
    before: u32,
    after: u32,
) -> Result<(), BuildError> {
    let start = emitter.source.len();
    let data = emitter.data;
    patch_partial_parity_scratch(emitter, before, after)?;
    let mut best_end = emitter.data;
    let mut best = emitter.source.split_off(start);
    for (_, operand, rotations) in
        uniform_transform_candidates::<8>(before, after)
    {
        emitter.data = data;
        let result = uniform_scratch_transform(
            emitter,
            (before, after),
            (operand, rotations),
            patch_best_parity,
        );
        let alternative = emitter.source.split_off(start);
        if result.is_ok() && alternative.len() < best.len() {
            best = alternative;
            best_end = emitter.data;
        }
    }
    emitter.source.extend(best);
    emitter.data = best_end;
    Ok(())
}

fn replay(before: u32, plan: &Plan) -> Option<u32> {
    let mut word = before;
    let capacity = ALL_TWOS.checked_add(1)?;
    for (phase, edge) in plan.phases.iter().take(plan.phase_count()).enumerate()
    {
        for column in edge.masks.into_iter().flatten() {
            let mask = ALL_TWOS.checked_sub(26)?.checked_add(column)?;
            word = profile_crazy(word, mask, 15);
        }
        if phase < plan.rotations {
            word = profile_rotate(word, capacity);
        }
    }
    Some(word)
}

#[test]
fn parity_frontier_replays_full_words() -> Result<(), String> {
    let values = [0u32, 1, 2, 26, 27, 243, 7_174_453, 14_348_906, 3_712_085];
    let mut improved = false;
    for before in values {
        for after in values {
            let candidate = plan(before, after).ok_or("parity plan")?;
            let baseline =
                super::frontier_plan(before, after).ok_or("paired frontier")?;
            if replay(before, &candidate) != Some(after)
                || candidate.cost > baseline.cost
            {
                return Err(format!("parity {before} -> {after}"));
            }
            improved |= candidate.cost < baseline.cost;
        }
    }
    if !improved {
        return Err("no single-fold improvement".into());
    }
    Ok(())
}

#[test]
fn parity_frontier_preserves_low_window_with_mixed_high_trits()
-> Result<(), String> {
    for before in 0..27u32 {
        for after in 0..27u32 {
            let input = 4_782_969u32.saturating_add(before);
            let output = 9_565_938u32.saturating_add(after);
            let candidate = plan(input, output).ok_or("parity window plan")?;
            let baseline = super::frontier_plan(input, output)
                .ok_or("paired window plan")?;
            if replay(input, &candidate) != Some(output)
                || candidate.cost > baseline.cost
            {
                return Err(format!("parity window {input} -> {output}"));
            }
        }
    }
    Ok(())
}

fn count_shorter_orientations(
    before: u32,
    after: u32,
) -> Result<usize, String> {
    let baseline = plan(before, after).ok_or("full parity plan")?;
    let mut shorter = 0usize;
    for candidate in partial_plans(before, after) {
        if replay(before, &candidate) != Some(after) {
            return Err(format!("partial parity {before} -> {after}"));
        }
        if candidate.steps() < baseline.steps() {
            shorter = shorter.saturating_add(1);
        }
    }
    Ok(shorter)
}

#[test]
fn partial_parity_plans_replay_orientations() -> Result<(), String> {
    let values = [0u32, 1, 2, 26, 27, 243, 7_174_453, 14_348_906, 3_712_085];
    let mut shorter = 0usize;
    for before in values {
        for after in values {
            shorter = shorter
                .saturating_add(count_shorter_orientations(before, after)?);
        }
    }
    if shorter == 0 {
        return Err("no shorter partial parity plan".into());
    }
    Ok(())
}

fn replay_uniform_prelude(
    before: u32,
    after: u32,
    operand: u32,
    rotations: u32,
) -> Option<u32> {
    let capacity = ALL_TWOS.checked_add(1)?;
    let mut value = profile_crazy(before, operand, 15);
    for _ in 0..rotations {
        value = profile_rotate(value, capacity);
    }
    if value == after {
        Some(value)
    } else {
        replay(value, &best_parity_plan(value, after)?)
    }
}

fn check_uniform_prelude_pair(before: u32, after: u32) -> Result<(), String> {
    for (_, operand, rotations) in
        uniform_transform_candidates::<8>(before, after)
    {
        if replay_uniform_prelude(before, after, operand, rotations)
            != Some(after)
        {
            return Err(format!("uniform prelude {before} -> {after}"));
        }
    }
    Ok(())
}

#[test]
fn uniform_prelude_plans_replay_full_words() -> Result<(), String> {
    let values = [0u32, 1, 2, 26, 27, 243, 7_174_453, 14_348_906, 3_712_085];
    for before in values {
        for after in values {
            check_uniform_prelude_pair(before, after)?;
        }
    }
    Ok(())
}

#[test]
fn raw_fold_cost_matches_emission() -> Result<(), String> {
    use super::super::super::super::super::TapeBounds;
    for column in 0..27u32 {
        let mut emitter = Emitter {
            data: CHUNK_NEXT,
            profile: malbolge::current_profile(),
            source: Vec::new(),
            source_cells: 256,
            tape_bounds: TapeBounds {
                limit: 7_176_900,
                start: 7_174_417,
            },
        };
        emit_raw(&mut emitter, column)
            .map_err(|error| format!("raw fold {column}: {error:?}"))?;
        if emitter.data != CHUNK_NEXT
            || u32::try_from(emitter.source.len()).ok()
                != Some(column_cost(column))
        {
            return Err(format!(
                "raw fold cost {column}: {}",
                emitter.source.len()
            ));
        }
    }
    Ok(())
}
