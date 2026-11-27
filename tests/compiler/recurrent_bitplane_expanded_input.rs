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
//   - Live byte-stream replay with guest-initialized arithmetic envelopes.
// - Must-Not:
//   - Claim canonical source-frame admission or relax the publication limit.
// - Allows:
//   - Inputs: actual byte streams, bounded packed initial state.
//   - Outputs: independently checked guest reads, arithmetic, EOF and code.
//   - Side effects: isolated normative VM execution.
// - Split-When:
//   - Input/output conversion needs a distinct resource experiment.
// - Merge-When:
//   - An independently admitted compact checksum supersedes this trial.

#[path = "recurrent_bitplane_compact_input.rs"]
mod compact;

use malbolge::{
    ProfileMachine, ProfileStepTrace, RunOutcome, Termination, current_profile,
};

use super::super::super::super::{SourceAccessTrace, SourceRecurrentIoEffect};
use super::super::expanded::{
    COUNTER, Envelope, LEFT, RIGHT, envelope_shadow, final_envelope_words,
    finish_body, observe, place_envelopes, replay_envelope_step, round,
};
use super::{
    ALL_ONES, ALL_TWOS, ArithmeticBlocks, BOUNDS, BuildError, CAPTURE_WORD,
    CLEANUP_ROUTE, CODE, COUNT, COUNT_FINAL, FIRST_READ_STEPS, INCREMENT_ROUTE,
    INPUT, INPUT_ROUTE, InputBlocks, InputCandidate, LAYOUT, LEFT_WORD,
    LinearOpcode, OUTPUT_CODE, OUTPUT_MASK, OUTPUT_ROUTE, PACK_MASK,
    PHASE_INITIAL, PHASE_WORD, RESTART_COUNT_SEED, RESTART_PHASE_SEED,
    RIGHT_WORD, ROUND, Route, SOURCE_CELLS, StreamTrace, Words, bootstrap,
    check_publication_refusal, chunk, crazy, emit_stream, expected_stream,
    go_target, high_seeds, insert, inverse_rotation, materialize_high,
    output_selector, packed, packing_records, plus, previous,
    route_anchors_bounded, select_target, selector,
};

const PHASE: u32 = 7_177_301;
const CAPTURE: u32 = 7_177_401;
const ANCHORS: usize = 100;
const SEED_PAIRS: usize = 48;
const EVEN_STEPS: usize = 5_586;
const ODD_STEPS: usize = 3_857;
const EOF_STEPS: usize = 388;

type StreamPlan = (Words, [Envelope; 8]);
type StreamBootstrap<'terminal> = (usize, usize, &'terminal [LinearOpcode]);
type StreamAnchorAllocator = fn(
    &malbolge::ProfileDescriptor,
    &Words,
    usize,
) -> Result<chunk::TargetAnchors, BuildError>;

type StreamInitializer = fn(
    &mut super::super::super::super::super::Emitter<'_>,
    &Words,
    &[(chunk::TargetSlot, u32)],
    ((u32, u32), usize),
) -> Result<(), BuildError>;

struct ExpandedStream {
    candidate: InputCandidate,
    envelopes: [Envelope; 8],
}

fn packing(
    blocks: &ArithmeticBlocks,
    input: &InputBlocks,
    envelopes: &[Envelope; 8],
    words: &mut Words,
) -> Result<(), BuildError> {
    insert(words, CAPTURE, PACK_MASK)?;
    let [fold0, fold1, _, _, _, _, _, _] = *envelopes;
    let mut route = Route {
        cursor: plus(INPUT_ROUTE, 1)?,
        words,
    };
    route.call_ready(&input.input, INPUT)?;
    route.call_ready(&input.capture, CAPTURE)?;
    blocks.uniform(&mut route, 0)?;
    route.enter_ready(&input.parity, CAPTURE)?;
    let parity_continuation = previous(route.cursor)?;
    route.prepare(&input.load, false)?;
    route.prepare(&input.parity, false)?;
    fold1.call(&mut route, COUNTER, blocks.pair_jump)?;
    blocks.uniform(&mut route, 0)?;
    route.enter_ready(&input.value, CAPTURE)?;
    let value_continuation = previous(route.cursor)?;
    route.prepare(&input.load, false)?;
    route.prepare(&input.value, false)?;
    fold0.enter(&mut route, RIGHT)?;
    if route.cursor >= ROUND {
        return Err(LAYOUT);
    }
    packing_records(route.words, blocks, input, [
        parity_continuation,
        value_continuation,
    ])
}

fn cleanup(
    blocks: &ArithmeticBlocks,
    envelopes: &[Envelope; 8],
    words: &mut Words,
) -> Result<(), BuildError> {
    cleanup_with_extra(blocks, envelopes, words, |_route| Ok(()))
}

fn cleanup_with_extra(
    blocks: &ArithmeticBlocks,
    envelopes: &[Envelope; 8],
    words: &mut Words,
    extra: impl FnOnce(&mut Route<'_>) -> Result<(), BuildError>,
) -> Result<(), BuildError> {
    let [fold0, fold1, _, fold3, fold4, _, _, _] = *envelopes;
    let mut route = Route {
        cursor: plus(CLEANUP_ROUTE, 1)?,
        words,
    };
    route.prepare(&blocks.branch, false)?;
    blocks.constant(&mut route, RESTART_PHASE_SEED)?;
    fold1.call(&mut route, PHASE, blocks.pair_jump)?;
    for (seed, fold) in [(ALL_ONES, fold0), (ALL_TWOS, fold1), (0, fold3)] {
        blocks.uniform(&mut route, seed)?;
        fold.call(&mut route, CAPTURE, blocks.pair_jump)?;
    }
    blocks
        .constant(&mut route, crazy(current_profile(), ALL_ONES, PACK_MASK))?;
    fold4.call(&mut route, CAPTURE, blocks.pair_jump)?;
    extra(&mut route)?;
    if route.cursor >= OUTPUT_ROUTE {
        return Err(LAYOUT);
    }
    select_target(blocks, route.words, route.cursor, INPUT_ROUTE)
}

fn output(
    blocks: &ArithmeticBlocks,
    envelopes: &[Envelope; 8],
    words: &mut Words,
) -> Result<(), BuildError> {
    for value in 0..=u8::MAX {
        insert(
            words,
            output_selector(value)?,
            inverse_rotation(u32::from(value))?,
        )?;
    }
    let [_, _, _, _, fold4, _, _, _] = *envelopes;
    let mut route = Route {
        cursor: plus(OUTPUT_ROUTE, 1)?,
        words,
    };
    blocks.constant(&mut route, OUTPUT_MASK)?;
    fold4.call(&mut route, LEFT, blocks.pair_jump)?;
    insert(route.words, route.cursor, previous(OUTPUT_CODE)?)?;
    insert(route.words, plus(route.cursor, 1)?, previous(LEFT)?)
}

fn finish(
    blocks: &ArithmeticBlocks,
    envelopes: &[Envelope; 8],
    words: &mut Words,
) -> Result<(), BuildError> {
    output(blocks, envelopes, words)?;
    finish_without_output(blocks, envelopes, words)
}

fn finish_without_output(
    blocks: &ArithmeticBlocks,
    envelopes: &[Envelope; 8],
    words: &mut Words,
) -> Result<(), BuildError> {
    finish_with_cleanup(blocks, envelopes, words, cleanup)
}

fn finish_with_cleanup(
    blocks: &ArithmeticBlocks,
    envelopes: &[Envelope; 8],
    words: &mut Words,
    cleanup_plan: impl FnOnce(
        &ArithmeticBlocks,
        &[Envelope; 8],
        &mut Words,
    ) -> Result<(), BuildError>,
) -> Result<(), BuildError> {
    insert(words, PHASE, PHASE_INITIAL)?;
    for (digit, destination) in [(12u32, INCREMENT_ROUTE), (11, CLEANUP_ROUTE)]
    {
        let landing =
            plus(ALL_TWOS.checked_sub(3u32.pow(digit)).ok_or(LAYOUT)?, 1)?;
        select_target(blocks, words, landing, destination)?;
    }
    cleanup_plan(blocks, envelopes, words)?;
    let cursor = finish_body(blocks, envelopes, words)?;
    let [fold0, _, fold2, _, _, _, _, count] = *envelopes;
    let mut finish = Route { cursor, words };
    finish.prepare(&blocks.branch, false)?;
    count.call(&mut finish, PHASE, blocks.pair_jump)?;
    finish.enter_ready(&blocks.branch, PHASE)?;
    if finish.cursor >= INCREMENT_ROUTE {
        return Err(LAYOUT);
    }
    let mut increment = Route {
        cursor: plus(INCREMENT_ROUTE, 1)?,
        words,
    };
    increment.prepare(&blocks.branch, false)?;
    blocks.constant(&mut increment, RESTART_COUNT_SEED)?;
    fold2.call(&mut increment, COUNTER, blocks.pair_jump)?;
    blocks.constant(&mut increment, packed(3))?;
    fold0.enter(&mut increment, RIGHT)?;
    if increment.cursor >= CLEANUP_ROUTE {
        return Err(LAYOUT);
    }
    Ok(())
}

fn plan(
    left: u8,
    blocks: &ArithmeticBlocks,
    input: &InputBlocks,
) -> Result<StreamPlan, BuildError> {
    let mut words = Words::new();
    for (address, value) in [
        (LEFT, packed(left)),
        (RIGHT, ALL_ONES),
        (COUNTER, COUNT_FINAL),
    ] {
        insert(&mut words, address, value)?;
    }
    let envelopes = place_envelopes(&mut words)?;
    let _entry = round(blocks, &envelopes, &mut words)?;
    finish(blocks, &envelopes, &mut words)?;
    packing(blocks, input, &envelopes, &mut words)?;
    Ok((words, envelopes))
}

fn build(left: u8) -> Result<ExpandedStream, String> {
    let blocks = ArithmeticBlocks::new_at(CODE)
        .map_err(|error| format!("arithmetic {error:?}"))?;
    let input =
        InputBlocks::new().map_err(|error| format!("input {error:?}"))?;
    let (words, envelopes) = plan(left, &blocks, &input)
        .map_err(|error| format!("plan {error:?}"))?;
    let candidate = materialize_stream(
        (&blocks, &input),
        (words, &envelopes),
        (ANCHORS, &[]),
    )?;
    Ok(ExpandedStream { candidate, envelopes })
}

fn materialize_stream(
    (blocks, input): (&ArithmeticBlocks, &InputBlocks),
    plan: (Words, &[Envelope; 8]),
    (anchor_budget, terminal): (usize, &[LinearOpcode]),
) -> Result<InputCandidate, String> {
    materialize_stream_with_budget(
        (blocks, input),
        plan,
        (anchor_budget, SEED_PAIRS, terminal),
    )
}

fn materialize_stream_with_budget(
    blocks: (&ArithmeticBlocks, &InputBlocks),
    plan: (Words, &[Envelope; 8]),
    budget: StreamBootstrap<'_>,
) -> Result<InputCandidate, String> {
    materialize_stream_with_initializer(
        blocks,
        plan,
        budget,
        chunk::initialize_batched_local_chunk_seeds,
    )
}

fn materialize_stream_with_initializer(
    (blocks, input): (&ArithmeticBlocks, &InputBlocks),
    (words, envelopes): (Words, &[Envelope; 8]),
    (anchor_budget, seed_pairs, terminal): StreamBootstrap<'_>,
    initialize: StreamInitializer,
) -> Result<InputCandidate, String> {
    materialize_stream_with_allocation(
        (blocks, input),
        (words, envelopes),
        (anchor_budget, seed_pairs, terminal),
        (initialize, route_anchors_bounded),
    )
}

fn materialize_stream_with_allocation(
    (blocks, input): (&ArithmeticBlocks, &InputBlocks),
    (mut words, envelopes): (Words, &[Envelope; 8]),
    (anchor_budget, seed_pairs, terminal): StreamBootstrap<'_>,
    (initialize, allocate): (StreamInitializer, StreamAnchorAllocator),
) -> Result<InputCandidate, String> {
    let profile = current_profile();
    let high = words.split_off(&7_300_001);
    high_seeds(&mut words, &high, 21)
        .map_err(|error| format!("high seeds {error:?}"))?;
    let anchors = allocate(profile, &words, anchor_budget)
        .map_err(|error| format!("anchors {error:?}"))?;
    let mut emitter = bootstrap(profile, SOURCE_CELLS, BOUNDS)
        .map_err(|error| format!("bootstrap {error:?}"))?;
    initialize(
        &mut emitter,
        &words,
        &anchors,
        ((7_175_601, 7_176_586), seed_pairs),
    )
    .map_err(|error| {
        format!("initialize at {}: {error:?}", emitter.source.len())
    })?;
    materialize_high(&mut emitter, &mut words, high, &anchors)
        .map_err(|error| format!("high targets {error:?}"))?;
    go_target(&mut emitter, INPUT_ROUTE + 1, &anchors)
        .map_err(|error| format!("target {error:?}"))?;
    let _entry = emitter
        .append_indirect()
        .map_err(|error| format!("entry {error:?}"))?;
    let boot_steps = emitter.source.len().checked_sub(7).ok_or("prefix")?;
    emit_stream(blocks, input, &mut emitter)?;
    if !terminal.is_empty() {
        emitter
            .pad_to_entry(
                usize::try_from(OUTPUT_CODE + 8)
                    .map_err(|error| error.to_string())?,
                0,
            )
            .map_err(|error| format!("extra terminal entry {error:?}"))?;
        for &op in terminal {
            let _site = emitter
                .append(op)
                .map_err(|error| format!("extra terminal {error:?}"))?;
        }
    }
    let [fold, set_count, restart, _, _, _, rotate, count] = *envelopes;
    let branch = blocks
        .branch
        .operation_site()
        .map_err(|error| format!("branch {error:?}"))?;
    Ok(InputCandidate {
        boot_steps,
        count_site: set_count.operation,
        input: input
            .input
            .operation_site()
            .map_err(|error| format!("input {error:?}"))?,
        load: input.load.start,
        restart_site: restart.operation,
        sites: [fold.operation, rotate.operation, count.operation, branch],
        source: emitter
            .finish()
            .map_err(|error| format!("source {error:?}"))?,
        words,
    })
}

fn record_data(trace: &mut StreamTrace, step: &ProfileStepTrace) {
    if let Some(write) = step.memory_delta.data {
        let address = match write.address {
            CAPTURE => Some(CAPTURE_WORD),
            COUNTER => Some(COUNT),
            LEFT => Some(LEFT_WORD),
            PHASE => Some(PHASE_WORD),
            RIGHT => Some(RIGHT_WORD),
            _ => None,
        };
        if !address.is_some_and(|frame_address| {
            trace.boundary.record(frame_address, write.after)
        }) {
            trace.output_writes.push((write.address, write.after));
        }
    }
}

fn record_calls(
    step: &ProfileStepTrace,
    trial: &ExpandedStream,
    calls: &mut [u32; 8],
) {
    if matches!(step.decoded, Some(b'p' | b'*')) {
        for (envelope, count) in trial.envelopes.iter().zip(calls) {
            if step.before.registers.code_pointer == envelope.operation {
                *count = count.saturating_add(1);
            }
        }
    }
}

fn record(
    trace: &mut StreamTrace,
    step: &ProfileStepTrace,
    trial: &ExpandedStream,
    calls: &mut [u32; 8],
) {
    trace.steps = trace.steps.saturating_add(1);
    let candidate = &trial.candidate;
    let before = step.before.registers;
    let value = step.after.registers.accumulator;
    match (before.code_pointer, before.data_pointer, step.decoded) {
        (site, _, Some(b'/')) if site == candidate.input => {
            trace.evidence.read(value, &trace.boundary);
            trace.read_steps.push(trace.steps);
        },
        (site, _, Some(b'p')) if site == candidate.load => {
            trace.evidence.loads.push(value);
        },
        (site, COUNTER, Some(b'p')) if site == candidate.count_site => {
            trace.evidence.counts.push(value);
        },
        (site, COUNTER, Some(b'p')) if site == candidate.restart_site => {
            trace.evidence.restarts.push(value);
        },
        (_, PHASE, Some(b'*')) => trace.evidence.phases.push(value),
        _ => {},
    }
    record_data(trace, step);
    if let Some(byte) = step.output {
        trace.output.push((trace.evidence.reads.len(), byte));
    }
    observe(step, candidate.sites, &mut trace.evidence.rounds);
    record_calls(step, trial, calls);
}

fn expected_calls(bytes: &[u8]) -> [u32; 8] {
    let count = u32::try_from(bytes.len()).unwrap_or(u32::MAX);
    let rounds = bytes.iter().fold(0u32, |sum, byte| {
        sum.saturating_add(if byte.is_multiple_of(2) {
            16
        } else {
            9
        })
    });
    [
        rounds.saturating_mul(2).saturating_add(count),
        rounds.saturating_add(count.saturating_mul(5)),
        rounds.saturating_add(count.saturating_mul(3)),
        count.saturating_mul(3),
        count.saturating_mul(3).saturating_add(1),
        count.saturating_mul(2),
        rounds,
        rounds.saturating_add(count.saturating_mul(2)),
    ]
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

fn boot(trial: &ExpandedStream) -> Result<ProfileMachine, String> {
    let candidate = &trial.candidate;
    if candidate.source.len() != SOURCE_CELLS || candidate.words.len() != 2_382
    {
        return Err("expanded stream geometry changed".to_owned());
    }
    check_publication_refusal(candidate)?;
    let mut vm = ProfileMachine::from_source(
        current_profile(),
        &candidate.source,
        Vec::new(),
    )
    .map_err(|error| error.to_string())?;
    if vm
        .run(candidate.boot_steps)
        .map_err(|error| error.to_string())?
        != (RunOutcome::BudgetExhausted {
            steps: candidate.boot_steps,
        })
    {
        return Err("bootstrap terminated".to_owned());
    }
    check_memory(&vm, &candidate.words)?;
    Ok(vm)
}

fn check_final(
    vm: &ProfileMachine,
    trial: &ExpandedStream,
    bytes: &[u8],
    (result, output_address): (u8, u32),
) -> Result<(), String> {
    let words = final_stream_words(
        trial,
        expected_calls(bytes),
        (result, output_address),
    )?;
    check_memory(vm, &words)
}

fn final_stream_words(
    trial: &ExpandedStream,
    counts: [u32; 8],
    (result, output_address): (u8, u32),
) -> Result<Words, String> {
    let mut words = trial.candidate.words.clone();
    final_envelope_words(&mut words, &trial.envelopes, counts)?;
    for (address, value) in [
        (
            CAPTURE,
            selector(ALL_TWOS)
                .map_err(|error| format!("EOF {error:?}"))?
                .saturating_sub(1),
        ),
        (LEFT, output_address.saturating_sub(1)),
        (output_address, u32::from(result)),
    ] {
        *words.get_mut(&address).ok_or("final word")? = value;
    }
    Ok(words)
}

fn expected_read_steps(bytes: &[u8]) -> Vec<usize> {
    let mut steps = vec![FIRST_READ_STEPS];
    let mut total = FIRST_READ_STEPS;
    for &byte in bytes {
        total = total.saturating_add(if byte.is_multiple_of(2) {
            EVEN_STEPS
        } else {
            ODD_STEPS
        });
        steps.push(total);
    }
    steps
}

fn check_stream(
    base: &ProfileMachine,
    trial: &ExpandedStream,
    left: u8,
    bytes: &[u8],
) -> Result<(), String> {
    let mut vm = base
        .fork_with_input(bytes.to_vec())
        .map_err(|error| error.to_string())?;
    let (result, expected) = expected_stream(left, bytes);
    let mut trace = StreamTrace::new(left);
    let mut calls = [0u32; 8];
    let read_steps = expected_read_steps(bytes);
    let budget = read_steps
        .last()
        .copied()
        .ok_or("read budget")?
        .saturating_add(EOF_STEPS);
    let outcome = vm
        .run_traced(budget, &mut |step| {
            record(&mut trace, step, trial, &mut calls);
        })
        .map_err(|error| error.to_string())?;
    if outcome
        != (RunOutcome::Terminated {
            reason: Termination::HaltInstruction,
            steps: budget,
        })
        || vm.input_consumed() != bytes.len()
        || vm.output() != [result]
        || trace.read_steps != read_steps
        || trace.steps != budget
        || trace.output != [(bytes.len().saturating_add(1), result)]
    {
        return Err(format!(
            "stream {bytes:?}: {outcome:?}, output {:?}",
            vm.output()
        ));
    }
    if trace.evidence != expected {
        return Err(format!(
            "stream {bytes:?}: {:?} != {expected:?}",
            trace.evidence
        ));
    }
    if calls != expected_calls(bytes) {
        return Err(format!(
            "stream {bytes:?}: calls {calls:?} != {:?}",
            expected_calls(bytes)
        ));
    }
    let output_address =
        output_selector(result).map_err(|error| format!("output {error:?}"))?;
    let expected_writes = if result == 0 {
        Vec::new()
    } else {
        vec![(output_address, u32::from(result))]
    };
    if trace.output_writes != expected_writes {
        return Err(format!(
            "unexpected data effects: {:?}",
            trace.output_writes
        ));
    }
    check_final(&vm, trial, bytes, (result, output_address))
}

#[test]
fn recurrent_bitplane_expanded_live_input() -> Result<(), String> {
    for (left, boot_steps) in [(0u8, 384_660), (193, 384_612)] {
        let trial = build(left)?;
        if trial.candidate.boot_steps != boot_steps {
            return Err("expanded stream startup changed".to_owned());
        }
        let base = boot(&trial)?;
        for bytes in [
            &[][..],
            &[0],
            &[1],
            &[127],
            &[128],
            &[255],
            &[1, 0, 128, 254],
            &[5, 0, 129],
        ] {
            check_stream(&base, &trial, left, bytes)?;
        }
        let all_bytes: Vec<_> = (0..=u8::MAX).collect();
        check_stream(&base, &trial, left, &all_bytes)?;
    }
    Ok(())
}

#[test]
fn recurrent_bitplane_expanded_all_eof_states() -> Result<(), String> {
    let trial = build(0)?;
    let base = boot(&trial)?;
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
        check_stream(&base, &trial, 0, &[first])?;
        check_stream(&base, &trial, 0, &[0, second])?;
    }
    Ok(())
}

#[test]
fn recurrent_bitplane_expanded_all_state_byte_edges() -> Result<(), String> {
    let trial = build(0)?;
    let base = boot(&trial)?;
    let bytes = super::super::super::super::factored_carry::edge_census()?;
    check_stream(&base, &trial, 0, &bytes)
}

#[test]
fn recurrent_bitplane_expanded_code_accesses() -> Result<(), String> {
    let trial = build(0)?;
    let base = boot(&trial)?;
    let bytes = [1, 0, 128, 254];
    let mut vm = base
        .fork_with_input(bytes.to_vec())
        .map_err(|error| error.to_string())?;
    let mut shadow = envelope_shadow(&trial.candidate.words, &trial.envelopes)?;
    check_memory(&vm, &shadow)?;
    let budget = expected_read_steps(&bytes)
        .last()
        .copied()
        .ok_or("read budget")?
        .saturating_add(EOF_STEPS);
    let mut result = Ok(());
    let mut rejected_forgery = false;
    let outcome = vm
        .run_traced(budget, &mut |step| {
            if result.is_err() {
                return;
            }
            if !rejected_forgery
                && shadow.contains_key(&step.before.registers.code_pointer)
            {
                let mut forged = *step;
                forged.fetched_cell = Some(0);
                rejected_forgery =
                    replay_envelope_step(&mut shadow.clone(), &forged).is_err();
            }
            result = replay_envelope_step(&mut shadow, step);
        })
        .map_err(|error| error.to_string())?;
    result?;
    if outcome
        != (RunOutcome::Terminated {
            reason: Termination::HaltInstruction,
            steps: budget,
        })
        || !rejected_forgery
    {
        return Err("expanded code access witness failed".to_owned());
    }
    check_memory(&vm, &shadow)
}

// Replay the complete graphical source, not just a snapshot taken after
// initialization. The independent shadow derives untouched loader words and
// checks every reached operand, register, memory and I/O effect.
fn shadow_effect(step: &ProfileStepTrace) -> Option<SourceRecurrentIoEffect> {
    step.input
        .map(SourceRecurrentIoEffect::Input)
        .or_else(|| step.output.map(SourceRecurrentIoEffect::Output))
}

fn reject_expanded_forgery(
    audit: &mut SourceAccessTrace,
    step: &ProfileStepTrace,
    index: usize,
    (words, rejected): (&Words, &mut [bool; 3]),
) -> Result<(), String> {
    let effect = shadow_effect(step);
    let mut forged = *step;
    if !rejected[0]
        && let Some(write) = forged.memory_delta.data.as_mut()
        && words.contains_key(&write.address)
    {
        write.after = write
            .after
            .saturating_add(1)
            .rem_euclid(current_profile().memory_words());
        rejected[0] = audit.observe(&forged, index, effect).is_err();
        if !rejected[0] {
            return Err("accepted forged expanded initializer".to_owned());
        }
    } else if !rejected[1]
        && let Some(fetch) = forged.memory_reads.fetch.as_mut()
        && words.contains_key(&fetch.address)
    {
        fetch.value = if fetch.value == 33 {
            34
        } else {
            33
        };
        forged.fetched_cell = Some(fetch.value);
        rejected[1] = audit.observe(&forged, index, effect).is_err();
        if !rejected[1] {
            return Err("accepted forged expanded fetch".to_owned());
        }
    } else if !rejected[2]
        && let Some(read) = forged.memory_reads.encryption.as_mut()
        && words.contains_key(&read.address)
    {
        read.value = if read.value == 33 {
            34
        } else {
            33
        };
        rejected[2] = audit.observe(&forged, index, effect).is_err();
        if !rejected[2] {
            return Err("accepted forged expanded encryption".to_owned());
        }
    }
    Ok(())
}

#[test]
fn recurrent_bitplane_expanded_complete_source_replay() -> Result<(), String> {
    let trial = build(0)?;
    let bytes = [1, 0, 128, 254];
    let candidate = &trial.candidate;
    let mut vm = ProfileMachine::from_source(
        current_profile(),
        &candidate.source,
        bytes.to_vec(),
    )
    .map_err(|error| error.to_string())?;
    let mut audit = SourceAccessTrace::new(&candidate.source, &bytes)
        .map_err(|error| format!("source binding: {error:?}"))?;
    let code = envelope_shadow(&candidate.words, &trial.envelopes)?;
    let budget = candidate
        .boot_steps
        .saturating_add(
            *expected_read_steps(&bytes).last().ok_or("read budget")?,
        )
        .saturating_add(EOF_STEPS);
    let mut index = 0usize;
    let mut result = Ok(());
    let mut rejected = [false; 3];
    let outcome = vm
        .run_traced(budget, &mut |step| {
            if result.is_ok() {
                result = reject_expanded_forgery(
                    &mut audit,
                    step,
                    index,
                    (&code, &mut rejected),
                )
                .and_then(|()| {
                    audit.observe(step, index, shadow_effect(step)).map_err(
                        |error| format!("source step {index}: {error:?}"),
                    )
                });
            }
            index = index.saturating_add(1);
        })
        .map_err(|error| error.to_string())?;
    result?;
    let (expected, _) = expected_stream(0, &bytes);
    if outcome
        != (RunOutcome::Terminated {
            reason: Termination::HaltInstruction,
            steps: budget,
        })
        || index != budget
        || rejected != [true; 3]
        || vm.input_consumed() != bytes.len()
        || vm.output() != [expected]
    {
        return Err(format!("full replay: {outcome:?}, rejected {rejected:?}"));
    }
    audit
        .finish(&vm)
        .map_err(|error| format!("final image: {error:?}"))?;
    let address = output_selector(expected)
        .map_err(|error| format!("output {error:?}"))?;
    check_final(&vm, &trial, &bytes, (expected, address))
}
