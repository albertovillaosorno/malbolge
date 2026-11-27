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
//   - Experimental quotient projection of a raw-byte high-nibble lookup.
// - Must-Not:
//   - Authorize guest publication or replace the admitted source contract.
// - Allows:
//   - Inputs: actual binary streams, packed initial states.
//   - Outputs: finite source-loaded guest arithmetic and cost evidence.
//   - Side effects: isolated normative VM execution.
// - Split-When:
//   - Additional input projections need separate resource experiments.
// - Merge-When:
//   - An admitted recurrent source-frame implementation supersedes this trial.

#[path = "recurrent_bitplane_joined_input.rs"]
mod joined;

use std::collections::BTreeMap;
use std::mem::take;

use malbolge::{
    ProfileMachine, ProfileStepTrace, RunOutcome, Termination, current_profile,
};

use super::super::super::super::super::super::super::factored_carry;
use super::super::super::super::{
    EOF_RECORD, RECORDS, StreamEvidence, selector,
};
use super::super::super::{
    Envelope, FIRST_READ_STEPS, StreamTrace, cleanup_with_extra,
    expected_calls, expected_stream, finish_with_cleanup,
    materialize_stream_with_budget, record,
};
use super::super::{
    COUNTER, EnvelopePair, HALF_MASK, HIGH_RECORDS, HIGH_TABLE_OFFSET, INPUT,
    INPUT_ROUTE, PACK_MASK, RIGHT, ROUND, Route, StreamResult,
    boot_with_geometry, high_seed, low_seed, parity_inverse, plan_with_packing,
    record_extra, records, select_value,
};
use super::{
    ALL_ONES, ALL_TWOS, ANCHORS, ArithmeticBlocks, BuildError, CAPTURE, CODE,
    CompactStream, EOF_STEPS, ExpandedStream, InputBlocks, LAYOUT, Words,
    check_terminal, crazy, insert, plus, previous, terminal,
};

const PROJECTION: u32 = CAPTURE + 100;
const EXCEPTION_RECORD: u32 = EOF_RECORD + 100;
const EXCEPTION_ROUTE: u32 = INPUT_ROUTE + 1_500;
const MASK_BASE: u32 = ALL_TWOS - 2 * HIGH_TABLE_OFFSET;
const PROJECTION_INITIAL: u32 = ALL_ONES - 1;
const PROJECTION_MASK: u32 = MASK_BASE - 1;
const PLANNED_WORDS: usize = 1_594;
const BOOT_STEPS: usize = 254_662;
const EVEN_STEPS: usize = 6_034;
const ODD_STEPS: usize = 4_305;
const EXCEPTION_STEPS: usize = 86;

type WordEffects = Vec<(u32, u32)>;

#[derive(Clone, Copy, Eq, PartialEq)]
enum ReplayMode {
    ExpandedCapture,
    Joined,
    Projected,
}

impl ReplayMode {
    const fn intervals(self) -> (usize, usize, usize, usize) {
        match self {
            Self::Projected => {
                (EVEN_STEPS, ODD_STEPS, EXCEPTION_STEPS, EOF_STEPS)
            },
            Self::ExpandedCapture => {
                (5_436, 3_719, joined::EXCEPTION_STEPS, 152)
            },
            Self::Joined => (
                joined::EVEN_STEPS,
                joined::ODD_STEPS,
                joined::EXCEPTION_STEPS,
                joined::EOF_STEPS,
            ),
        }
    }

    const fn joined(self) -> bool {
        matches!(self, Self::Joined | Self::ExpandedCapture)
    }

    const fn right(self) -> u32 {
        match self {
            Self::Projected => ALL_ONES,
            Self::ExpandedCapture | Self::Joined => joined::RIGHT_READY,
        }
    }
}

fn projected_address(byte: u8) -> Result<u32, BuildError> {
    let profile = current_profile();
    let raw = previous(selector(u32::from(byte))?)?;
    let copy =
        crazy(profile, PROJECTION_INITIAL, crazy(profile, raw, ALL_TWOS));
    let projected = crazy(profile, copy, PROJECTION_MASK);
    plus(projected, 1)
}

fn exception_group(byte: u8) -> bool {
    let first = byte.div_euclid(3).saturating_mul(3);
    let last = first.saturating_add(2);
    first.div_euclid(16) != last.div_euclid(16)
}

fn project_records(
    words: &mut Words,
    blocks: &ArithmeticBlocks,
    input: &InputBlocks,
    continuations: [u32; 3],
) -> Result<(), BuildError> {
    records(words, blocks, input, continuations)?;
    project_high_records(words, blocks)
}

fn project_high_records(
    words: &mut Words,
    blocks: &ArithmeticBlocks,
) -> Result<(), BuildError> {
    for byte in 0..=u8::MAX {
        let high =
            plus(HIGH_RECORDS, u32::from(byte >> 4u32).saturating_mul(5))?;
        let projected = projected_address(byte)?;
        let exception = exception_group(byte);
        let target = if exception {
            EXCEPTION_RECORD
        } else {
            high
        };
        if let Some(&prior) = words.get(&projected) {
            if prior != target {
                return Err(LAYOUT);
            }
        } else {
            insert(words, projected, target)?;
        }
        let raw_high = plus(selector(u32::from(byte))?, HIGH_TABLE_OFFSET)?;
        if words.remove(&raw_high) != Some(previous(high)?) {
            return Err(LAYOUT);
        }
        if exception {
            insert(words, raw_high, high)?;
        }
    }
    insert(
        words,
        plus(EXCEPTION_RECORD, 1)?,
        previous(blocks.pair_jump)?,
    )?;
    insert(
        words,
        plus(EXCEPTION_RECORD, 2)?,
        previous(EXCEPTION_ROUTE)?,
    )?;
    insert(words, EXCEPTION_ROUTE, blocks.pair_jump)
}

fn cleanup(
    blocks: &ArithmeticBlocks,
    envelopes: &[Envelope; 8],
    words: &mut Words,
) -> Result<(), BuildError> {
    let [fold0, fold1, fold2, _, _, _, _, _] = *envelopes;
    cleanup_with_extra(blocks, envelopes, words, |route| {
        for (seed, fold) in [(ALL_ONES, fold0), (ALL_TWOS, fold1)] {
            blocks.uniform(route, seed)?;
            fold.call(route, PROJECTION, blocks.pair_jump)?;
        }
        blocks.constant(route, 1)?;
        fold2.call(route, PROJECTION, blocks.pair_jump)?;
        Ok(())
    })
}

fn finish(
    blocks: &ArithmeticBlocks,
    envelopes: &[Envelope; 8],
    words: &mut Words,
) -> Result<(), BuildError> {
    finish_with_cleanup(blocks, envelopes, words, cleanup)
}

// A two-cycle j handles the first relocation; the remaining two
// relocations use the small source envelope. Its restoration suffix
// is shared by both normal and exception routes.
fn enter_high(
    route: &mut Route<'_>,
    blocks: &ArithmeticBlocks,
    input: &InputBlocks,
    operand: u32,
) -> Result<(), BuildError> {
    let high = input.high.as_ref().ok_or(LAYOUT)?;
    insert(route.words, route.cursor, previous(blocks.pair_jump)?)?;
    insert(
        route.words,
        plus(route.cursor, 1)?,
        operand.checked_sub(3).ok_or(LAYOUT)?,
    )?;
    route.cursor = plus(route.cursor, 2)?;
    insert(
        route.words,
        operand.checked_sub(2).ok_or(LAYOUT)?,
        blocks.pair_jump,
    )?;
    insert(route.words, previous(operand)?, previous(high.start)?)
}

fn fallback(
    blocks: &ArithmeticBlocks,
    input: &InputBlocks,
    fold7: Envelope,
    words: &mut Words,
) -> Result<(), BuildError> {
    let mut route = Route {
        cursor: plus(EXCEPTION_ROUTE, 1)?,
        words,
    };
    route.prepare(input.high.as_ref().ok_or(LAYOUT)?, false)?;
    blocks.constant(&mut route, ALL_TWOS - HIGH_TABLE_OFFSET)?;
    fold7.call(&mut route, CAPTURE, blocks.pair_jump)?;
    blocks.uniform(&mut route, 0)?;
    enter_high(&mut route, blocks, input, CAPTURE)?;
    if route.cursor >= ROUND {
        return Err(LAYOUT);
    }
    Ok(())
}

fn packing(
    blocks: &ArithmeticBlocks,
    input: &InputBlocks,
    (envelopes, [fold6, fold7]): EnvelopePair<'_>,
    words: &mut Words,
) -> Result<(), BuildError> {
    insert(words, CAPTURE, PACK_MASK)?;
    insert(words, PROJECTION, PROJECTION_INITIAL)?;
    let [fold0, fold1, _, fold3, fold4, _, _, _] = *envelopes;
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
    blocks.constant(&mut route, HALF_MASK.saturating_mul(2))?;
    fold6.call(&mut route, RIGHT, blocks.pair_jump)?;
    let low_continuation = select_value(&mut route, blocks, input)?;
    fold3.call(&mut route, RIGHT, blocks.pair_jump)?;

    // Preserve the raw capture for the few quotient groups that cross a
    // binary nibble boundary. A reversible fold transfers its digits to a
    // scratch. Its initial low trit is zero, so one additional mask
    // erases that trit while retaining the other projected raw digits.
    blocks.uniform(&mut route, ALL_TWOS)?;
    fold6.call(&mut route, CAPTURE, blocks.pair_jump)?;
    fold3.call(&mut route, PROJECTION, blocks.pair_jump)?;
    blocks.constant(&mut route, PROJECTION_MASK)?;
    fold4.call(&mut route, PROJECTION, blocks.pair_jump)?;
    blocks.uniform(&mut route, 0)?;
    enter_high(&mut route, blocks, input, PROJECTION)?;
    let high_continuation = previous(route.cursor)?;
    route.prepare(&input.load, false)?;
    route.prepare(input.high.as_ref().ok_or(LAYOUT)?, false)?;
    fold0.enter(&mut route, RIGHT)?;
    if route.cursor >= EXCEPTION_ROUTE {
        return Err(LAYOUT);
    }
    project_records(route.words, blocks, input, [
        parity_continuation,
        low_continuation,
        high_continuation,
    ])?;
    fallback(blocks, input, fold7, route.words)
}

fn build(left: u8) -> Result<CompactStream, String> {
    let blocks = ArithmeticBlocks::new_at(CODE)
        .map_err(|error| format!("arithmetic {error:?}"))?;
    let input = InputBlocks::new_projected()
        .map_err(|error| format!("input {error:?}"))?;
    let (mut words, envelopes, extra) =
        plan_with_packing(left, &blocks, &input, (finish, packing))
            .map_err(|error| format!("projected plan {error:?}"))?;
    let code =
        terminal(&mut words).map_err(|error| format!("terminal {error:?}"))?;
    if code.len() != super::TERMINAL_CELLS {
        return Err("projected terminal geometry changed".to_owned());
    }
    let candidate = materialize_stream_with_budget(
        (&blocks, &input),
        (words, &envelopes),
        (ANCHORS, super::super::super::SEED_PAIRS, &code),
    )?;
    Ok(CompactStream {
        base: ExpandedStream { candidate, envelopes },
        extra,
    })
}

fn read_steps(bytes: &[u8]) -> Vec<usize> {
    read_steps_variant(bytes, ReplayMode::Projected)
}

fn read_steps_variant(bytes: &[u8], mode: ReplayMode) -> Vec<usize> {
    let (even, odd, exception, _) = mode.intervals();
    let mut steps = vec![FIRST_READ_STEPS];
    let mut total = FIRST_READ_STEPS;
    for &byte in bytes {
        let interval = if byte.is_multiple_of(2) {
            even
        } else {
            odd
        };
        total = total.saturating_add(interval);
        if exception_group(byte) {
            total = total.saturating_add(exception);
        }
        steps.push(total);
    }
    steps
}

fn projection_writes(bytes: &[u8]) -> Result<WordEffects, String> {
    let profile = current_profile();
    let mut writes = Vec::new();
    for &byte in bytes {
        let raw = selector(u32::from(byte))
            .and_then(previous)
            .map_err(|error| format!("raw selector: {error:?}"))?;
        let mut state = PROJECTION_INITIAL;
        for seed in [
            crazy(profile, raw, ALL_TWOS),
            PROJECTION_MASK,
            ALL_ONES,
            ALL_TWOS,
            1,
        ] {
            let next = crazy(profile, state, seed);
            if state != next {
                writes.push((PROJECTION, next));
            }
            state = next;
        }
        if state != PROJECTION_INITIAL {
            return Err("projection does not restore".to_owned());
        }
    }
    Ok(writes)
}

fn expected_lookup(byte: u8) -> Result<WordEffects, String> {
    let lookup = |address| {
        projected_address(address)
            .map_err(|error| format!("projection: {error:?}"))
    };
    let mut reads = vec![(PROJECTION, lookup(byte)?.saturating_sub(1))];
    let high =
        HIGH_RECORDS.saturating_add(u32::from(byte >> 4u32).saturating_mul(5));
    if exception_group(byte) {
        reads.push((lookup(byte)?, EXCEPTION_RECORD));
        let raw = selector(u32::from(byte))
            .and_then(|address| plus(address, HIGH_TABLE_OFFSET))
            .map_err(|error| format!("fallback: {error:?}"))?;
        reads.push((CAPTURE, raw.saturating_sub(1)));
        reads.push((raw, high));
    } else {
        reads.push((lookup(byte)?, high));
    }
    Ok(reads)
}

fn expected_lookups(
    bytes: &[u8],
    mode: ReplayMode,
) -> Result<WordEffects, String> {
    let mut lookups = Vec::new();
    let raw =
        |value| selector(value).map_err(|error| format!("raw: {error:?}"));
    for &byte in bytes {
        if mode.joined() {
            let address = raw(u32::from(byte))?;
            let low =
                RECORDS.saturating_add(u32::from(byte & 15).saturating_mul(5));
            lookups
                .extend([(CAPTURE, address.saturating_sub(1)), (address, low)]);
        }
        lookups.extend(expected_lookup(byte)?);
    }
    if mode.joined() {
        let eof = raw(ALL_TWOS)?;
        lookups.extend([(CAPTURE, eof.saturating_sub(1)), (eof, EOF_RECORD)]);
    }
    Ok(lookups)
}

fn record_lookup(
    step: &ProfileStepTrace,
    high: u32,
    reads: &mut Vec<(u32, u32)>,
) {
    let site = step.before.registers.code_pointer;
    if step.decoded == Some(b'j')
        && (site == high || site == high.saturating_add(1))
        && let Some(read) = step.memory_reads.data
    {
        reads.push((read.address, read.value));
    }
}

fn verify_calls(
    bytes: &[u8],
    calls: [u32; 8],
    extra_calls: [u32; 2],
    mode: ReplayMode,
) -> Result<(), String> {
    let count =
        u32::try_from(bytes.len()).map_err(|error| error.to_string())?;
    let exceptions = u32::try_from(
        bytes.iter().filter(|&&byte| exception_group(byte)).count(),
    )
    .map_err(|error| error.to_string())?;
    let mut expected = expected_calls(bytes);
    for index in [0usize, 1, 2, 4] {
        let entry = expected.get_mut(index).ok_or("expected call index")?;
        *entry = entry.saturating_add(count);
    }
    expected[3] = expected[3].saturating_add(count.saturating_mul(2));
    expected[4] = expected[4].saturating_sub(1);
    let odd = if mode.joined() {
        u32::try_from(
            bytes
                .iter()
                .filter(|&&byte| !byte.is_multiple_of(2))
                .count(),
        )
        .map_err(|error| error.to_string())?
    } else {
        0
    };
    expected[3] = expected[3].saturating_sub(odd);
    if mode == ReplayMode::ExpandedCapture {
        expected[2] = expected[2].saturating_add(count).saturating_add(1);
    }
    if calls != expected
        || extra_calls
            != [count.saturating_mul(2), exceptions.saturating_add(odd)]
    {
        return Err(format!(
            "calls {calls:?}/{extra_calls:?} != {expected:?}/{exceptions}"
        ));
    }
    Ok(())
}

fn check_stream(
    base: &ProfileMachine,
    trial: &CompactStream,
    (left, bytes): (u8, &[u8]),
) -> Result<(), String> {
    check_stream_variant(base, trial, (left, bytes), ReplayMode::Projected)
}

fn expected_evidence(
    left: u8,
    bytes: &[u8],
    mode: ReplayMode,
) -> (u8, StreamEvidence) {
    let (result, mut expected) = expected_stream(left, bytes);
    expected.loads = bytes
        .iter()
        .flat_map(|&byte| {
            let parity =
                (mode == ReplayMode::Projected).then_some(parity_inverse(byte));
            parity.into_iter().chain([low_seed(byte), high_seed(byte)])
        })
        .collect();
    for boundary in &mut expected.boundaries {
        boundary[4] = mode.right();
    }
    (result, expected)
}

fn verify_routed_writes(
    trace: &mut StreamTrace,
    lookups: &[(u32, u32)],
    bytes: &[u8],
    mode: ReplayMode,
) -> Result<(), String> {
    let expected_lookups = expected_lookups(bytes, mode)?;
    if lookups != expected_lookups {
        return Err(format!(
            "projected lookup trace mismatch for {} bytes",
            bytes.len()
        ));
    }
    let (projection, terminal): (Vec<_>, Vec<_>) =
        take(&mut trace.output_writes)
            .into_iter()
            .partition(|&(address, _)| address == PROJECTION);
    if projection != projection_writes(bytes)? {
        return Err(format!(
            "projected scratch write trace mismatch for {} bytes",
            bytes.len()
        ));
    }
    trace.output_writes = terminal;
    Ok(())
}

fn check_stream_variant(
    base: &ProfileMachine,
    trial: &CompactStream,
    (left, bytes): (u8, &[u8]),
    mode: ReplayMode,
) -> Result<(), String> {
    let input = InputBlocks::new_projected()
        .map_err(|error| format!("input: {error:?}"))?;
    let high = input.high.as_ref().ok_or("high lookup")?.start;
    let mut vm = base
        .fork_with_input(bytes.to_vec())
        .map_err(|error| error.to_string())?;
    let (result, expected) = expected_evidence(left, bytes, mode);
    let reads = read_steps_variant(bytes, mode);
    let budget = reads
        .last()
        .copied()
        .ok_or("read budget")?
        .saturating_add(mode.intervals().3);
    let mut trace = StreamTrace::new(left);
    trace.boundary.right = mode.right();
    let mut calls = [0u32; 8];
    let mut extra_calls = [0u32; 2];
    let mut lookups = Vec::new();
    let outcome = vm
        .run_traced(budget, &mut |step| {
            record(&mut trace, step, &trial.base, &mut calls);
            record_extra(step, &trial.extra, &mut extra_calls);
            record_lookup(step, high, &mut lookups);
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
        || trace.evidence != expected
    {
        return Err(format!(
            "projected stream {} bytes: {outcome:?}, trace mismatch",
            bytes.len()
        ));
    }
    verify_calls(bytes, calls, extra_calls, mode)?;
    verify_routed_writes(&mut trace, &lookups, bytes, mode)?;
    check_terminal(trial, StreamResult {
        counts: calls,
        extra_calls,
        result,
        trace,
        vm,
    })
}

#[test]
fn recurrent_bitplane_projected_input_directory_census() -> Result<(), String> {
    let mut groups = BTreeMap::new();
    let mut exceptions = 0usize;
    for byte in 0..=u8::MAX {
        let address = projected_address(byte)
            .map_err(|error| format!("projection: {error:?}"))?;
        let quotient = byte.div_euclid(3);
        if let Some(previous) = groups.insert(address, quotient)
            && previous != quotient
        {
            return Err(
                "projection aliases distinct quotient groups".to_owned()
            );
        }
        if exception_group(byte) {
            exceptions = exceptions.saturating_add(1);
        }
    }
    if groups.len() != 86 || exceptions != 30 {
        return Err(format!(
            "directory census: {} groups, {exceptions} exceptions",
            groups.len()
        ));
    }
    Ok(())
}

#[test]
fn recurrent_bitplane_projected_input_frozen_streams() -> Result<(), String> {
    for (left, steps) in [(0u8, BOOT_STEPS), (193, 254_770)] {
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
fn recurrent_bitplane_projected_input_all_eof_states() -> Result<(), String> {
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
fn recurrent_bitplane_projected_input_all_edges() -> Result<(), String> {
    let trial = build(0)?;
    let base = boot_with_geometry(&trial, (PLANNED_WORDS, BOOT_STEPS))?;
    let bytes = factored_carry::edge_census()?;
    check_stream(&base, &trial, (0, &bytes))
}

#[test]
fn recurrent_bitplane_projected_input_source_io() -> Result<(), String> {
    super::check_source_io(
        &build(0)?,
        &[&[], &[0], &[255], &[15, 16], &[1, 0, 128, 254], &[
            5, 0, 129,
        ]],
        (read_steps, EOF_STEPS),
    )
}
