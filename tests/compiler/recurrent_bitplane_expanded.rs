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
//   - Experimental guest-initialized recurrent arithmetic code envelopes.
// - Must-Not:
//   - Authorize publication or weaken the canonical source-frame contract.
// - Allows:
//   - Inputs: fixed packed operands and the current N15 profile.
//   - Outputs: actual recurrent arithmetic and verified code restoration.
//   - Side effects: isolated VM execution.
// - Split-When:
//   - A live-input layout requires separate physical conversion evidence.
// - Merge-When:
//   - Independently admitted compact recurrent control supersedes the trial.

use std::array::from_fn;

use malbolge::{
    ProfileMachine, ProfileMemoryRead, ProfileMemoryWrite, ProfileStepTrace,
    RunOutcome, Termination, current_profile, decode_profile_instruction,
    encrypt_profile_cell,
};

use super::{
    ALL_ONES, ALL_TWOS, ArithmeticBlocks, BOUNDS, BuildError, COUNT_FINAL,
    COUNT_INITIAL, Candidate, FINISH, LAYOUT, ROUND, Route, SOURCE_CELLS,
    TERMINAL, Words, XOR_INITIAL, bootstrap, check_rounds, chunk, code,
    emit_arithmetic, go_target, high_seeds, insert, materialize_high, packed,
    plus, previous, route_anchors_bounded, select_target,
};

pub(super) const LEFT: u32 = 7_175_100;
pub(super) const RIGHT: u32 = 7_177_101;
pub(super) const COUNTER: u32 = 7_177_201;
const EXPANDED_BASE: u32 = 7_178_000;
const ANCHORS: usize = 40;
const SEED_PAIRS: usize = 24;

type ArithmeticPlan = (Words, [Envelope; 8], u32);

#[derive(Clone, Copy)]
pub(super) struct Envelope {
    indirect: u32,
    pub(super) operation: u32,
    pub(super) start: u32,
    tail: u32,
}

struct ExpandedCandidate {
    candidate: Candidate,
    envelopes: [Envelope; 8],
}

impl Envelope {
    pub(super) fn call(
        self,
        route: &mut Route<'_>,
        operand: u32,
        paired_jump: u32,
    ) -> Result<(), BuildError> {
        self.enter(route, operand)?;
        let distance = self.operation.checked_sub(self.start).ok_or(LAYOUT)?;
        let restore = plus(operand, plus(self.tail, 1)?)?;
        insert(route.words, restore, self.start)?;
        // The first indirect jump restores the dirty entry and executes
        // its entirely inert suffix. The second enters the paired j,
        // which restores itself and returns D to the following route.
        let continuation = plus(restore, plus(distance, plus(self.tail, 1)?)?)?;
        insert(route.words, continuation, previous(paired_jump)?)?;
        insert(route.words, plus(continuation, 1)?, previous(route.cursor)?)?;
        insert(route.words, route.cursor, paired_jump)?;
        route.cursor = plus(route.cursor, 1)?;
        Ok(())
    }

    pub(super) fn enter(
        self,
        route: &mut Route<'_>,
        operand: u32,
    ) -> Result<(), BuildError> {
        let distance = self.operation.checked_sub(self.start).ok_or(LAYOUT)?;
        insert(route.words, route.cursor, previous(self.start)?)?;
        insert(
            route.words,
            plus(route.cursor, 1)?,
            operand.checked_sub(distance).ok_or(LAYOUT)?,
        )?;
        route.cursor = plus(route.cursor, 2)?;
        Ok(())
    }

    pub(super) fn place(
        words: &mut Words,
        index: u32,
        rotate: bool,
        tail: u32,
    ) -> Result<Self, BuildError> {
        let (entry_phase, operation_phase, entry_cell, operation_cell, op) =
            if rotate {
                (60, 63, 74, 70, b'*')
            } else {
                (64, 82, 70, 74, b'p')
            };
        let start = code(EXPANDED_BASE, index, entry_phase)?;
        let operation = code(EXPANDED_BASE, index, operation_phase)?;
        let indirect = plus(operation, plus(tail, 1)?)?;
        for (address, cell, active) in
            [(start, entry_cell, b'j'), (operation, operation_cell, op)]
        {
            let dirty = encrypt_profile_cell(cell).ok_or(LAYOUT)?;
            if decode_profile_instruction(cell, address) != Some(active)
                || !inert(dirty, address)
                || encrypt_profile_cell(dirty) != Some(cell)
            {
                return Err(LAYOUT);
            }
            insert(words, address, cell)?;
        }
        for address in start..indirect {
            if address != start && address != operation {
                insert(words, address, inert_cell(address)?)?;
            }
        }
        let jump = (33..=126u32)
            .find(|&cell| {
                decode_profile_instruction(cell, indirect) == Some(b'i')
            })
            .ok_or(LAYOUT)?;
        insert(words, indirect, jump)?;
        Ok(Self {
            indirect,
            operation,
            start,
            tail,
        })
    }
}

fn inert(cell: u32, address: u32) -> bool {
    decode_profile_instruction(cell, address)
        .is_some_and(|op| !b"ji*p/<v".contains(&op))
}

fn inert_orbit(cell: u32, address: u32) -> Option<u32> {
    let mut next = cell;
    for visits in 1..=94u32 {
        if !inert(next, address) {
            return None;
        }
        next = encrypt_profile_cell(next)?;
        if next == cell {
            return Some(visits);
        }
    }
    None
}

fn inert_cell(address: u32) -> Result<u32, BuildError> {
    // The cell is guest-written, not loaded as an invalid source no-op.
    // Every phase in its complete encryption orbit must be inert.
    (33..=126u32)
        .filter_map(|cell| inert_orbit(cell, address).map(|cost| (cost, cell)))
        .min()
        .map(|(_, cell)| cell)
        .ok_or(LAYOUT)
}

pub(super) fn place_envelopes(
    words: &mut Words,
) -> Result<[Envelope; 8], BuildError> {
    let mut envelopes = Vec::new();
    for tail in 0..6u32 {
        envelopes.push(Envelope::place(words, tail, false, tail)?);
    }
    envelopes.push(Envelope::place(words, 6, true, 15)?);
    envelopes.push(Envelope::place(words, 7, true, 0)?);
    envelopes.try_into().map_err(|_error| LAYOUT)
}

pub(super) fn round(
    blocks: &ArithmeticBlocks,
    envelopes: &[Envelope; 8],
    words: &mut Words,
) -> Result<u32, BuildError> {
    for digit in 2..10u32 {
        let landing =
            plus(ALL_TWOS.checked_sub(3u32.pow(digit)).ok_or(LAYOUT)?, 1)?;
        select_target(
            blocks,
            words,
            landing,
            if digit == 2 {
                FINISH
            } else {
                ROUND
            },
        )?;
    }
    let [fold0, fold1, fold2, _, _, _, rotate, count] = *envelopes;
    let mut route = Route { cursor: ROUND + 1, words };
    route.prepare(&blocks.branch, false)?;
    let entry = route.cursor;
    blocks.uniform(&mut route, ALL_ONES)?;
    fold0.call(&mut route, RIGHT, blocks.pair_jump)?;
    fold0.call(&mut route, LEFT, blocks.pair_jump)?;
    fold1.call(&mut route, RIGHT, blocks.pair_jump)?;
    blocks.uniform(&mut route, 0)?;
    fold2.call(&mut route, RIGHT, blocks.pair_jump)?;
    rotate.call(&mut route, RIGHT, blocks.pair_jump)?;
    count.call(&mut route, COUNTER, blocks.pair_jump)?;
    route.enter_ready(&blocks.branch, COUNTER)?;
    if route.cursor >= FINISH {
        return Err(LAYOUT);
    }
    Ok(entry)
}

fn finish(
    blocks: &ArithmeticBlocks,
    envelopes: &[Envelope; 8],
    words: &mut Words,
) -> Result<(), BuildError> {
    let cursor = finish_body(blocks, envelopes, words)?;
    insert(words, cursor, previous(TERMINAL)?)
}

pub(super) fn finish_body(
    blocks: &ArithmeticBlocks,
    envelopes: &[Envelope; 8],
    words: &mut Words,
) -> Result<u32, BuildError> {
    let [_, fold1, fold2, fold3, fold4, fold5, _, _] = *envelopes;
    let mut route = Route {
        cursor: FINISH + 1,
        words,
    };
    blocks.constant(&mut route, packed(u8::MAX))?;
    fold1.call(&mut route, LEFT, blocks.pair_jump)?;
    blocks.uniform(&mut route, ALL_TWOS)?;
    fold2.call(&mut route, LEFT, blocks.pair_jump)?;
    blocks.uniform(&mut route, 0)?;
    fold3.call(&mut route, LEFT, blocks.pair_jump)?;
    blocks.uniform(&mut route, ALL_ONES)?;
    fold4.call(&mut route, RIGHT, blocks.pair_jump)?;
    fold5.call(&mut route, RIGHT, blocks.pair_jump)?;
    Ok(route.cursor)
}

fn plan(
    blocks: &ArithmeticBlocks,
    left: u8,
    right: u8,
    addition: bool,
) -> Result<ArithmeticPlan, String> {
    let mut words = Words::new();
    for (address, value) in [
        (LEFT, packed(left)),
        (RIGHT, packed(right)),
        (
            COUNTER,
            if addition {
                COUNT_INITIAL
            } else {
                XOR_INITIAL
            },
        ),
    ] {
        insert(&mut words, address, value)
            .map_err(|error| format!("word {error:?}"))?;
    }
    let envelopes = place_envelopes(&mut words)
        .map_err(|error| format!("envelopes {error:?}"))?;
    let entry = round(blocks, &envelopes, &mut words)
        .map_err(|error| format!("round {error:?}"))?;
    finish(blocks, &envelopes, &mut words)
        .map_err(|error| format!("finish {error:?}"))?;
    Ok((words, envelopes, entry))
}

fn build(
    left: u8,
    right: u8,
    addition: bool,
) -> Result<ExpandedCandidate, String> {
    let profile = current_profile();
    let blocks =
        ArithmeticBlocks::new().map_err(|error| format!("blocks {error:?}"))?;
    let mut emitter = bootstrap(profile, SOURCE_CELLS, BOUNDS)
        .map_err(|error| format!("bootstrap {error:?}"))?;
    let (mut words, envelopes, entry) = plan(&blocks, left, right, addition)?;
    let high = words.split_off(&7_300_001);
    high_seeds(&mut words, &high, 16)
        .map_err(|error| format!("high seeds {error:?}"))?;
    let anchors = route_anchors_bounded(profile, &words, ANCHORS)
        .map_err(|error| format!("anchors {error:?}"))?;
    chunk::initialize_batched_local_chunk_seeds(
        &mut emitter,
        &words,
        &anchors,
        ((7_175_601, 7_176_586), SEED_PAIRS),
    )
    .map_err(|error| format!("init {error:?}"))?;
    materialize_high(&mut emitter, &mut words, high, &anchors)
        .map_err(|error| format!("high targets {error:?}"))?;
    go_target(&mut emitter, entry, &anchors)
        .map_err(|error| format!("target {error:?}"))?;
    let _entry = emitter
        .append_indirect()
        .map_err(|error| format!("entry {error:?}"))?;
    let boot_steps = emitter.source.len().checked_sub(7).ok_or("prefix")?;
    emit_arithmetic(&blocks, &mut emitter)?;
    let [fold, _, _, _, _, _, rotate, count] = envelopes;
    let branch = blocks
        .branch
        .operation_site()
        .map_err(|error| format!("branch {error:?}"))?;
    Ok(ExpandedCandidate {
        candidate: Candidate {
            boot_steps,
            sites: [fold.operation, rotate.operation, count.operation, branch],
            source: emitter
                .finish()
                .map_err(|error| format!("source {error:?}"))?,
            words,
        },
        envelopes,
    })
}

pub(super) fn observe(
    trace: &ProfileStepTrace,
    [fold, rotate, counter, branch]: [u32; 4],
    observed: &mut [Vec<u32>; 4],
) {
    let before = trace.before.registers;
    let after = trace.after.registers;
    let selected =
        match (before.code_pointer, before.data_pointer, trace.decoded) {
            (site, LEFT, Some(b'p')) if site == fold => {
                Some((0, after.accumulator))
            },
            (site, RIGHT, Some(b'*')) if site == rotate => {
                Some((1, after.accumulator))
            },
            (site, COUNTER, Some(b'*')) if site == counter => {
                Some((2, after.accumulator))
            },
            (site, COUNTER, Some(b'j')) if site == branch => {
                Some((3, after.data_pointer))
            },
            _ => None,
        };
    if let Some((index, value)) = selected
        && let Some(values) = observed.get_mut(index)
    {
        values.push(value);
    }
}

fn check_memory(vm: &ProfileMachine, words: &Words) -> Result<(), String> {
    for (&address, &expected) in words {
        let actual =
            vm.memory_word(address).map_err(|error| error.to_string())?;
        if actual != expected {
            return Err(format!("M{address}={actual}, expected {expected}"));
        }
    }
    Ok(())
}

fn final_words(
    trial: &ExpandedCandidate,
    left: u8,
    right: u8,
    addition: bool,
) -> Result<Words, String> {
    let mut words = trial.candidate.words.clone();
    let rounds = if addition {
        8u32
    } else {
        1u32
    };
    final_envelope_words(&mut words, &trial.envelopes, [
        rounds.saturating_mul(2),
        rounds.saturating_add(1),
        rounds.saturating_add(1),
        1,
        1,
        1,
        rounds,
        rounds,
    ])?;
    for (address, value) in [
        (
            LEFT,
            packed(if addition {
                left.wrapping_add(right)
            } else {
                left ^ right
            }),
        ),
        (RIGHT, ALL_ONES),
        (COUNTER, COUNT_FINAL),
    ] {
        *words.get_mut(&address).ok_or("operand")? = value;
    }
    Ok(words)
}

pub(super) fn final_envelope_words<const N: usize>(
    words: &mut Words,
    envelopes: &[Envelope; N],
    counts: [u32; N],
) -> Result<(), String> {
    for (envelope, calls) in envelopes.iter().zip(counts) {
        for address in envelope.start..envelope.indirect {
            let word = words.get_mut(&address).ok_or("expanded cell")?;
            for _ in 0..calls.saturating_mul(2) {
                *word = encrypt_profile_cell(*word).ok_or("encryption")?;
            }
        }
        let predecessor = previous(envelope.start)
            .map_err(|error| format!("predecessor {error:?}"))?;
        let mut word = 37;
        for _ in 0..calls {
            word =
                encrypt_profile_cell(word).ok_or("predecessor encryption")?;
        }
        let _old = words.insert(predecessor, word);
    }
    Ok(())
}

pub(super) fn envelope_shadow(
    words: &Words,
    envelopes: &[Envelope; 8],
) -> Result<Words, String> {
    let mut shadow = Words::new();
    for envelope in envelopes {
        for address in envelope.start..=envelope.indirect {
            let word = *words.get(&address).ok_or("expanded code word")?;
            let _old = shadow.insert(address, word);
        }
        let predecessor = previous(envelope.start)
            .map_err(|error| format!("predecessor {error:?}"))?;
        let _old = shadow.insert(predecessor, 37);
    }
    Ok(shadow)
}

fn check_shadow_fetch(
    shadow: &Words,
    step: &ProfileStepTrace,
) -> Result<(), String> {
    let address = step.before.registers.code_pointer;
    if let Some(&value) = shadow.get(&address)
        && (step.fetched_cell != Some(value)
            || step.memory_reads.fetch
                != Some(ProfileMemoryRead { address, value })
            || step.decoded != decode_profile_instruction(value, address))
    {
        return Err(format!("expanded fetch mismatch at {address}"));
    }
    Ok(())
}

pub(super) fn replay_envelope_step(
    shadow: &mut Words,
    step: &ProfileStepTrace,
) -> Result<(), String> {
    check_shadow_fetch(shadow, step)?;
    if step
        .memory_delta
        .data
        .is_some_and(|write| shadow.contains_key(&write.address))
    {
        return Err("unexpected expanded code data store".to_owned());
    }
    if step.decoded == Some(b'v') {
        return Ok(());
    }
    let address = if step.decoded == Some(b'i') {
        step.memory_reads.data.ok_or("missing jump target")?.value
    } else {
        step.before.registers.code_pointer
    };
    if let Some(word) = shadow.get_mut(&address) {
        let before = *word;
        let after =
            encrypt_profile_cell(before).ok_or("non-graphical encryption")?;
        let expected = (before != after).then_some(ProfileMemoryWrite {
            address,
            before,
            after,
        });
        if step.memory_reads.encryption
            != Some(ProfileMemoryRead { address, value: before })
            || step.memory_delta.encryption != expected
        {
            return Err(format!("expanded encryption mismatch at {address}"));
        }
        *word = after;
    } else if step
        .memory_delta
        .encryption
        .is_some_and(|write| shadow.contains_key(&write.address))
    {
        return Err("unexpected expanded encryption target".to_owned());
    }
    Ok(())
}

fn check(
    left: u8,
    right: u8,
    addition: bool,
    boot_steps: usize,
) -> Result<(), String> {
    let trial = build(left, right, addition)?;
    let candidate = &trial.candidate;
    if candidate.boot_steps != boot_steps
        || candidate.words.len() != 311
        || candidate.source.len() != SOURCE_CELLS
    {
        return Err("expanded arithmetic geometry changed".to_owned());
    }
    let mut vm = ProfileMachine::from_source(
        current_profile(),
        &candidate.source,
        Vec::new(),
    )
    .map_err(|error| error.to_string())?;
    let startup = vm
        .run(candidate.boot_steps)
        .map_err(|error| error.to_string())?;
    if startup
        != (RunOutcome::BudgetExhausted {
            steps: candidate.boot_steps,
        })
    {
        return Err(format!("startup {startup:?}"));
    }
    check_memory(&vm, &candidate.words)?;
    let mut observed: [Vec<u32>; 4] = from_fn(|_| Vec::new());
    let steps = if addition {
        2_228
    } else {
        499
    };
    let outcome = vm
        .run_traced(steps, &mut |trace| {
            observe(trace, candidate.sites, &mut observed);
        })
        .map_err(|error| error.to_string())?;
    if outcome
        != (RunOutcome::Terminated {
            reason: Termination::HaltInstruction,
            steps,
        })
        || vm.input_consumed() != 0
        || !vm.output().is_empty()
    {
        return Err(format!("arithmetic {outcome:?}"));
    }
    check_rounds(
        left,
        right,
        if addition {
            8
        } else {
            1
        },
        &observed,
    )?;
    check_memory(&vm, &final_words(&trial, left, right, addition)?)
}

#[test]
fn recurrent_bitplane_expanded_envelopes() -> Result<(), String> {
    for (left, right, xor_boot, add_boot) in [
        (0, 0, 100_400, 100_832),
        (127, 1, 100_687, 100_906),
        (255, 1, 100_467, 100_789),
        (193, 93, 100_860, 101_448),
    ] {
        check(left, right, false, xor_boot)?;
        check(left, right, true, add_boot)?;
    }
    Ok(())
}
