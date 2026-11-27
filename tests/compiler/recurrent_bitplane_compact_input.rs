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
//   - Experimental shared-nibble conversion for a physical recurrent guest.
// - Must-Not:
//   - Authorize publication or replace the independently checked incumbent.
// - Allows:
//   - Inputs: bounded binary streams and packed initial checksum states.
//   - Outputs: actual guest arithmetic, byte and EOF effects and costs.
//   - Side effects: isolated normative VM execution.
// - Split-When:
//   - Output conversion requires an independent resource experiment.
// - Merge-When:
//   - An admitted recurrent source-frame implementation supersedes this trial.

#[path = "recurrent_bitplane_compact_output.rs"]
mod compact_output;

use malbolge::{
    ProfileMachine, ProfileStepTrace, RunOutcome, Termination, current_profile,
};

use super::super::{
    EOF_LANDING, EOF_RECORD, PARITY_RECORDS, RECORDS, parity_inverse,
};
use super::{
    ALL_ONES, ALL_TWOS, ANCHORS, ArithmeticBlocks, BuildError, CAPTURE, CODE,
    COUNT_FINAL, COUNTER, EOF_STEPS, Envelope, ExpandedStream,
    FIRST_READ_STEPS, INPUT, INPUT_ROUTE, InputBlocks, LAYOUT, LEFT,
    OUTPUT_ROUTE, PACK_MASK, RIGHT, ROUND, Route, SOURCE_CELLS, StreamTrace,
    Words, check_memory, check_publication_refusal, expected_calls,
    expected_stream, final_envelope_words, final_stream_words, finish, insert,
    materialize_stream, output_selector, packed, place_envelopes, plus,
    previous, record, round, select_target, selector,
};

const HIGH_TABLE_OFFSET: u32 = 59_049;
const HIGH_RECORDS: u32 = RECORDS + 100;
const HALF_MASK: u32 = 40;
const PLANNED_WORDS: usize = 1_904;
const EVEN_STEPS: usize = 5_985;
const ODD_STEPS: usize = 4_256;

type CompactPlan = (Words, [Envelope; 8], [Envelope; 2]);
type EnvelopePair<'envelopes> = (&'envelopes [Envelope; 8], [Envelope; 2]);
type EnvelopeCounts = ([u32; 8], [u32; 2]);
type FinishPlan =
    fn(&ArithmeticBlocks, &[Envelope; 8], &mut Words) -> Result<(), BuildError>;

type PackingPlan = fn(
    &ArithmeticBlocks,
    &InputBlocks,
    EnvelopePair<'_>,
    &mut Words,
) -> Result<(), BuildError>;

type PackingConfiguration = (FinishPlan, PackingPlan, u32);

struct CompactStream {
    base: ExpandedStream,
    extra: [Envelope; 2],
}

struct StreamResult {
    counts: [u32; 8],
    extra_calls: [u32; 2],
    result: u8,
    trace: StreamTrace,
    vm: ProfileMachine,
}

fn low_seed(byte: u8) -> u32 {
    packed(byte & 15).saturating_add(HALF_MASK)
}

fn high_seed(byte: u8) -> u32 {
    packed(byte & 0xf0)
}

fn records(
    words: &mut Words,
    blocks: &ArithmeticBlocks,
    input: &InputBlocks,
    [parity_continuation, low_continuation, high_continuation]: [u32; 3],
) -> Result<(), BuildError> {
    for (byte, record) in [0u8, 1].into_iter().zip(PARITY_RECORDS) {
        for (offset, value) in [
            (0, previous(input.load.start)?),
            (1, parity_inverse(byte)),
            (2, parity_continuation),
        ] {
            insert(words, plus(record, offset)?, value)?;
        }
    }
    for nibble in 0..16u8 {
        let low = plus(RECORDS, u32::from(nibble).saturating_mul(5))?;
        let high = plus(HIGH_RECORDS, u32::from(nibble).saturating_mul(5))?;
        let parity =
            *PARITY_RECORDS.get(usize::from(nibble & 1)).ok_or(LAYOUT)?;
        for (offset, value) in [
            (0, previous(parity)?),
            (1, previous(input.load.start)?),
            (2, low_seed(nibble)),
            (3, low_continuation),
        ] {
            insert(words, plus(low, offset)?, value)?;
        }
        for (offset, value) in [
            (1, previous(input.load.start)?),
            (2, high_seed(nibble << 4u32)),
            (3, high_continuation),
        ] {
            insert(words, plus(high, offset)?, value)?;
        }
    }
    for byte in 0..=u8::MAX {
        let low = plus(RECORDS, u32::from(byte & 15).saturating_mul(5))?;
        let high =
            plus(HIGH_RECORDS, u32::from(byte >> 4u32).saturating_mul(5))?;
        let index = selector(u32::from(byte))?;
        insert(words, index, previous(low)?)?;
        insert(words, plus(index, HIGH_TABLE_OFFSET)?, previous(high)?)?;
    }
    insert(words, selector(ALL_TWOS)?, previous(EOF_RECORD)?)?;
    insert(words, EOF_RECORD, previous(EOF_LANDING)?)?;
    select_target(blocks, words, EOF_LANDING, OUTPUT_ROUTE)
}

fn select_value(
    route: &mut Route<'_>,
    blocks: &ArithmeticBlocks,
    input: &InputBlocks,
) -> Result<u32, BuildError> {
    blocks.uniform(route, 0)?;
    route.enter_ready(&input.value, CAPTURE)?;
    let continuation = previous(route.cursor)?;
    route.prepare(&input.load, false)?;
    route.prepare(&input.value, false)?;
    Ok(continuation)
}

fn packing(
    blocks: &ArithmeticBlocks,
    input: &InputBlocks,
    (envelopes, [fold6, fold7]): EnvelopePair<'_>,
    words: &mut Words,
) -> Result<(), BuildError> {
    insert(words, CAPTURE, PACK_MASK)?;
    let [fold0, fold1, _, fold3, _, _, _, _] = *envelopes;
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
    // Preset the high nibble lanes to two. The low seed then writes
    // low bits as zero/two and prepares the high lanes as one. A later
    // high-seed fold completes the initial half-adder intermediate.
    blocks.constant(&mut route, HALF_MASK.saturating_mul(2))?;
    fold6.call(&mut route, RIGHT, blocks.pair_jump)?;
    let low_continuation = select_value(&mut route, blocks, input)?;
    fold3.call(&mut route, RIGHT, blocks.pair_jump)?;
    // Two column-two folds preserve each raw trit. Change only the
    // trit-10 column in the second fold to select the shared high table.
    blocks.uniform(&mut route, ALL_TWOS)?;
    fold6.call(&mut route, CAPTURE, blocks.pair_jump)?;
    blocks.constant(&mut route, ALL_TWOS - HIGH_TABLE_OFFSET)?;
    fold7.call(&mut route, CAPTURE, blocks.pair_jump)?;
    let high_continuation = select_value(&mut route, blocks, input)?;
    fold0.enter(&mut route, RIGHT)?;
    if route.cursor >= ROUND {
        return Err(LAYOUT);
    }
    records(route.words, blocks, input, [
        parity_continuation,
        low_continuation,
        high_continuation,
    ])
}

fn build(left: u8) -> Result<CompactStream, String> {
    let blocks = ArithmeticBlocks::new_at(CODE)
        .map_err(|error| format!("arithmetic {error:?}"))?;
    let input =
        InputBlocks::new().map_err(|error| format!("input {error:?}"))?;
    let (words, envelopes, extra) = plan(left, &blocks, &input, finish)
        .map_err(|error| format!("compact plan {error:?}"))?;
    let candidate = materialize_stream(
        (&blocks, &input),
        (words, &envelopes),
        (ANCHORS, &[]),
    )?;
    Ok(CompactStream {
        base: ExpandedStream { candidate, envelopes },
        extra,
    })
}

fn plan(
    left: u8,
    blocks: &ArithmeticBlocks,
    input: &InputBlocks,
    finish_plan: FinishPlan,
) -> Result<CompactPlan, BuildError> {
    plan_with_packing(left, blocks, input, (finish_plan, packing))
}

fn plan_with_packing(
    left: u8,
    blocks: &ArithmeticBlocks,
    input: &InputBlocks,
    (finish_plan, packing_plan): (FinishPlan, PackingPlan),
) -> Result<CompactPlan, BuildError> {
    plan_with_packing_tail(left, blocks, input, (finish_plan, packing_plan, 7))
}

fn plan_with_packing_tail(
    left: u8,
    blocks: &ArithmeticBlocks,
    input: &InputBlocks,
    (finish_plan, packing_plan, second_tail): PackingConfiguration,
) -> Result<CompactPlan, BuildError> {
    let mut words = Words::new();
    for (address, value) in [
        (LEFT, packed(left)),
        (RIGHT, ALL_ONES),
        (COUNTER, COUNT_FINAL),
    ] {
        insert(&mut words, address, value)?;
    }
    let envelopes = place_envelopes(&mut words)?;
    let extra = [
        Envelope::place(&mut words, 8, false, 6)?,
        Envelope::place(&mut words, 9, false, second_tail)?,
    ];
    let _entry = round(blocks, &envelopes, &mut words)?;
    finish_plan(blocks, &envelopes, &mut words)?;
    packing_plan(blocks, input, (&envelopes, extra), &mut words)?;
    Ok((words, envelopes, extra))
}

fn boot(
    trial: &CompactStream,
    boot_steps: usize,
) -> Result<ProfileMachine, String> {
    boot_with_geometry(trial, (PLANNED_WORDS, boot_steps))
}

fn boot_with_geometry(
    trial: &CompactStream,
    (planned_words, boot_steps): (usize, usize),
) -> Result<ProfileMachine, String> {
    let candidate = &trial.base.candidate;
    if candidate.source.len() != SOURCE_CELLS
        || candidate.words.len() != planned_words
        || candidate.boot_steps != boot_steps
    {
        return Err(format!(
            "geometry {} / {} / {}",
            candidate.source.len(),
            candidate.words.len(),
            candidate.boot_steps
        ));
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
        return Err("compact bootstrap terminated".to_owned());
    }
    check_memory(&vm, &candidate.words)?;
    Ok(vm)
}

fn read_steps(bytes: &[u8]) -> Vec<usize> {
    let mut reads = vec![FIRST_READ_STEPS];
    let mut total = FIRST_READ_STEPS;
    for byte in bytes {
        total = total.saturating_add(if byte.is_multiple_of(2) {
            EVEN_STEPS
        } else {
            ODD_STEPS
        });
        reads.push(total);
    }
    reads
}

fn record_extra(
    step: &ProfileStepTrace,
    envelopes: &[Envelope; 2],
    calls: &mut [u32; 2],
) {
    if step.decoded != Some(b'p') {
        return;
    }
    for (envelope, count) in envelopes.iter().zip(calls) {
        if step.before.registers.code_pointer == envelope.operation {
            *count = count.saturating_add(1);
        }
    }
}

fn check_calls(
    bytes: &[u8],
    fold4_output_calls: u32,
    (calls, extra_calls): EnvelopeCounts,
) -> Result<[u32; 8], String> {
    let count =
        u32::try_from(bytes.len()).map_err(|error| error.to_string())?;
    let mut expected_counts = expected_calls(bytes);
    expected_counts[3] = expected_counts[3].saturating_add(count);
    expected_counts[4] = expected_counts[4]
        .saturating_sub(1)
        .saturating_add(fold4_output_calls);
    if calls != expected_counts
        || extra_calls != [count.saturating_mul(2), count]
    {
        return Err(format!(
            "calls {calls:?}/{extra_calls:?} != {expected_counts:?}"
        ));
    }
    Ok(expected_counts)
}

fn replay_stream(
    base: &ProfileMachine,
    trial: &CompactStream,
    (left, bytes): (u8, &[u8]),
    (eof_steps, fold4_output_calls): (usize, u32),
) -> Result<StreamResult, String> {
    let mut vm = base
        .fork_with_input(bytes.to_vec())
        .map_err(|error| error.to_string())?;
    let (result, mut expected) = expected_stream(left, bytes);
    expected.loads = bytes
        .iter()
        .flat_map(|&byte| {
            [parity_inverse(byte), low_seed(byte), high_seed(byte)]
        })
        .collect();
    let mut trace = StreamTrace::new(left);
    let mut calls = [0u32; 8];
    let mut extra_calls = [0u32; 2];
    let reads = read_steps(bytes);
    let budget = reads
        .last()
        .copied()
        .ok_or("read steps")?
        .saturating_add(eof_steps);
    let outcome = vm
        .run_traced(budget, &mut |step| {
            record(&mut trace, step, &trial.base, &mut calls);
            record_extra(step, &trial.extra, &mut extra_calls);
        })
        .map_err(|error| error.to_string())?;
    if outcome
        != (RunOutcome::Terminated {
            reason: Termination::HaltInstruction,
            steps: budget,
        })
        || trace.steps != budget
        || trace.read_steps != reads
        || vm.input_consumed() != bytes.len()
        || vm.output() != [result]
        || trace.output != [(bytes.len().saturating_add(1), result)]
    {
        return Err(format!(
            "{} bytes: {outcome:?}, output {:?}",
            bytes.len(),
            vm.output()
        ));
    }
    if trace.evidence != expected {
        return Err(format!("{} bytes: stream evidence mismatch", bytes.len()));
    }
    let expected_counts =
        check_calls(bytes, fold4_output_calls, (calls, extra_calls))?;
    Ok(StreamResult {
        counts: expected_counts,
        extra_calls,
        result,
        trace,
        vm,
    })
}

fn check_stream(
    base: &ProfileMachine,
    trial: &CompactStream,
    left: u8,
    bytes: &[u8],
) -> Result<(), String> {
    let StreamResult {
        vm,
        trace,
        counts,
        extra_calls,
        result,
    } = replay_stream(base, trial, (left, bytes), (EOF_STEPS, 1))?;
    let output_address =
        output_selector(result).map_err(|error| format!("output {error:?}"))?;
    let expected_writes = if result == 0 {
        Vec::new()
    } else {
        vec![(output_address, u32::from(result))]
    };
    if trace.output_writes != expected_writes {
        return Err(format!("unexpected writes {:?}", trace.output_writes));
    }
    let mut words =
        final_stream_words(&trial.base, counts, (result, output_address))?;
    final_envelope_words(&mut words, &trial.extra, extra_calls)?;
    check_memory(&vm, &words)
}

#[test]
fn recurrent_bitplane_compact_input_frozen_streams() -> Result<(), String> {
    for (left, steps) in [(0u8, 287_479), (193, 287_789)] {
        let trial = build(left)?;
        let base = boot(&trial, steps)?;
        for bytes in [&[][..], &[0], &[255], &[1, 0, 128, 254], &[5, 0, 129]] {
            check_stream(&base, &trial, left, bytes)?;
        }
    }
    Ok(())
}

#[test]
fn recurrent_bitplane_compact_input_all_eof_states() -> Result<(), String> {
    let trial = build(0)?;
    let base = boot(&trial, 287_479)?;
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
fn recurrent_bitplane_compact_input_all_state_byte_edges() -> Result<(), String>
{
    let trial = build(0)?;
    let base = boot(&trial, 287_479)?;
    let bytes =
        super::super::super::super::super::factored_carry::edge_census()?;
    check_stream(&base, &trial, 0, &bytes)
}
