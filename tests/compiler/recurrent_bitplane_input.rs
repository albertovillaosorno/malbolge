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
//   - A recurrent physical byte-stream checksum using packed bit planes.
// - Must-Not:
//   - Authorize source publication or claim resource-bound admission.
// - Allows:
//   - Inputs: finite live byte streams and a bounded initial packed state.
//   - Outputs: verified guest reads, packed arithmetic and EOF output.
//   - Side effects: isolated VM execution.
// - Split-When:
//   - Packed input or output needs an independent resource experiment.
// - Merge-When:
//   - An admitted compact physical checksum replaces this experiment.

#[path = "recurrent_bitplane_expanded_input.rs"]
mod expanded;

use malbolge::{
    ProfileMachine, ProfileStepTrace, RunOutcome, Termination, current_profile,
};

use super::super::super::super::INPUT;
use super::{
    ALL_ONES, ALL_TWOS, AccessBlock, ArithmeticBlocks, BOUNDS, Blocks,
    BuildError, COUNT, COUNT_FINAL, COUNT_INITIAL, Emitter, LAYOUT, LEFT_WORD,
    LinearOpcode, RIGHT_WORD, ROUND, Route, Words, XOR_INITIAL,
    arithmetic_sites, bootstrap, check_words, chunk, code, crazy,
    emit_arithmetic_at, expected_rounds, finish_body, go_target, high_seeds,
    insert, inverse_rotation, materialize_high, observe, packed, plus,
    previous, round_route, route_anchors_bounded, select_target,
};

const INPUT_ROUTE: u32 = 7_181_000;
const CAPTURE_WORD: u32 = 7_175_180;
const PACK_MASK: u32 = ALL_ONES + 19_683 + 6_561;
const RECORDS: u32 = 7_208_001;
const EOF_LANDING: u32 = EOF_RECORD + 4;
const PARITY_RECORDS: [u32; 2] = [7_206_001, 7_206_005];
const EOF_RECORD: u32 = 7_206_101;
const CODE: u32 = 900_000;
const TERMINAL: u32 = 910_000;
const SOURCE_CELLS: usize = 910_170;
const BOOT_LIMIT: usize = 720_000;
const PLANNED_WORDS: usize = 4_724;
const FIRST_READ_STEPS: usize = 2;
const EVEN_STEPS: usize = 25_474;
const ODD_STEPS: usize = 17_767;
const EOF_SUFFIX_STEPS: usize = 955;
const PUBLICATION_STEPS: usize = 100_000;
const PHASE_WORD: u32 = 7_175_160;
const PHASE_INITIAL: u32 = ALL_TWOS - 1_594_323;
const PHASE_FINAL: u32 = ALL_TWOS - 177_147;
const INCREMENT_ROUTE: u32 = 7_190_000;
const CLEANUP_ROUTE: u32 = 7_194_000;
const OUTPUT_ROUTE: u32 = 7_197_000;
const RESTART_PHASE_SEED: u32 = ALL_ONES + 177_147 + 1_594_323;
const OUTPUT_CODE: u32 = TERMINAL + 20;
const OUTPUT_MASK: u32 = 59_049 * 2;
const RESTART_COUNT_SEED: u32 = ALL_ONES + 59_049 + 9;

// Track only committed data effects. The next read must see the exact
// restored capture, carry, phase and count, not just the right output.
#[derive(Debug, Eq, PartialEq)]
struct Boundary {
    capture: u32,
    count: u32,
    left: u32,
    phase: u32,
    right: u32,
}

struct InputBlocks {
    capture: AccessBlock,
    high: Option<AccessBlock>,
    input: AccessBlock,
    load: AccessBlock,
    parity: AccessBlock,
    value: AccessBlock,
}

struct InputCandidate {
    boot_steps: usize,
    count_site: u32,
    input: u32,
    load: u32,
    restart_site: u32,
    sites: [u32; 4],
    source: Vec<u8>,
    words: Words,
}

#[derive(Debug, Default, Eq, PartialEq)]
struct StreamEvidence {
    boundaries: Vec<[u32; 5]>,
    counts: Vec<u32>,
    loads: Vec<u32>,
    phases: Vec<u32>,
    reads: Vec<u32>,
    restarts: Vec<u32>,
    rounds: [Vec<u32>; 4],
}

struct StreamTrace {
    boundary: Boundary,
    evidence: StreamEvidence,
    output: Vec<(usize, u8)>,
    output_writes: Vec<(u32, u32)>,
    read_steps: Vec<usize>,
    steps: usize,
}

impl Boundary {
    fn new(value: u8) -> Self {
        Self {
            capture: PACK_MASK,
            count: COUNT_FINAL,
            left: packed(value),
            phase: PHASE_INITIAL,
            right: ALL_ONES,
        }
    }

    fn record(&mut self, address: u32, value: u32) -> bool {
        let word = match address {
            CAPTURE_WORD => &mut self.capture,
            COUNT => &mut self.count,
            LEFT_WORD => &mut self.left,
            PHASE_WORD => &mut self.phase,
            RIGHT_WORD => &mut self.right,
            _ => return false,
        };
        *word = value;
        true
    }
}

impl InputBlocks {
    fn new() -> Result<Self, BuildError> {
        let profile = current_profile();
        Ok(Self {
            capture: AccessBlock::offset_return(
                profile,
                code(CODE, 4, 0)?,
                LinearOpcode::CrazyData,
                2,
            )?,
            high: None,
            input: Blocks::new(profile, CODE)?.input,
            load: AccessBlock::packed_immutable_load(
                profile,
                code(CODE, 3, 0)?,
            )?,
            parity: AccessBlock::indexed_selection(
                profile,
                code(CODE, 2, 0)?,
                Some(true),
            )?,
            value: AccessBlock::indexed_selection(
                profile,
                code(CODE, 6, 0)?,
                Some(false),
            )?,
        })
    }

    fn new_projected() -> Result<Self, BuildError> {
        let mut blocks = Self::new()?;
        blocks.high = Some(AccessBlock::indexed_selection_tail(
            current_profile(),
            code(CODE, 7, 0)?,
            false,
        )?);
        Ok(blocks)
    }
}

impl StreamEvidence {
    fn read(&mut self, value: u32, boundary: &Boundary) {
        self.reads.push(value);
        self.boundaries.push([
            boundary.capture,
            boundary.count,
            boundary.left,
            boundary.phase,
            boundary.right,
        ]);
    }

    fn round(&mut self, words: [u32; 4]) {
        for (lane, word) in self.rounds.iter_mut().zip(words) {
            lane.push(word);
        }
    }
}

impl StreamTrace {
    fn new(left: u8) -> Self {
        Self {
            boundary: Boundary::new(left),
            evidence: StreamEvidence::default(),
            output: Vec::new(),
            output_writes: Vec::new(),
            read_steps: Vec::new(),
            steps: 0,
        }
    }

    fn record(&mut self, trace: &ProfileStepTrace, candidate: &InputCandidate) {
        self.steps = self.steps.saturating_add(1);
        let before = trace.before.registers;
        let value = trace.after.registers.accumulator;
        match (before.code_pointer, before.data_pointer, trace.decoded) {
            (site, _, Some(b'/')) if site == candidate.input => {
                self.evidence.read(value, &self.boundary);
                self.read_steps.push(self.steps);
            },
            (site, _, Some(b'p')) if site == candidate.load => {
                self.evidence.loads.push(value);
            },
            (site, COUNT, Some(b'p')) if site == candidate.count_site => {
                self.evidence.counts.push(value);
            },
            (site, COUNT, Some(b'p')) if site == candidate.restart_site => {
                self.evidence.restarts.push(value);
            },
            (_, PHASE_WORD, Some(b'*')) => self.evidence.phases.push(value),
            _ => {},
        }
        if let Some(write) = trace.memory_delta.data
            && !self.boundary.record(write.address, write.after)
        {
            self.output_writes.push((write.address, write.after));
        }
        if let Some(byte) = trace.output {
            self.output.push((self.evidence.reads.len(), byte));
        }
        observe(trace, candidate.sites, &mut self.evidence.rounds);
    }
}

fn selector(raw: u32) -> Result<u32, BuildError> {
    plus(crazy(current_profile(), PACK_MASK, raw), 1)
}

fn packing_route(
    blocks: &ArithmeticBlocks,
    input: &InputBlocks,
    words: &mut Words,
) -> Result<(), BuildError> {
    insert(words, CAPTURE_WORD, PACK_MASK)?;
    let mut route = Route {
        cursor: plus(INPUT_ROUTE, 1)?,
        words,
    };
    route.call_ready(&input.input, INPUT)?;
    route.call_ready(&input.capture, CAPTURE_WORD)?;
    blocks.uniform(&mut route, 0)?;
    route.enter_ready(&input.parity, CAPTURE_WORD)?;
    let parity_continuation = previous(route.cursor)?;
    route.prepare(&input.load, false)?;
    route.prepare(&input.parity, false)?;
    route.call_ready(blocks.folds.get(1).ok_or(LAYOUT)?, COUNT)?;
    blocks.uniform(&mut route, 0)?;
    route.enter_ready(&input.value, CAPTURE_WORD)?;
    let value_continuation = previous(route.cursor)?;
    route.prepare(&input.load, false)?;
    route.prepare(&input.value, false)?;
    // The first half-adder fold writes the intermediate directly into
    // the initial all-one right operand, then follows its round route.
    route.enter_ready(blocks.folds.first().ok_or(LAYOUT)?, RIGHT_WORD)?;
    if route.cursor >= ROUND {
        return Err(LAYOUT);
    }
    packing_records(route.words, blocks, input, [
        parity_continuation,
        value_continuation,
    ])
}

fn parity_count(byte: u8) -> u32 {
    if byte.is_multiple_of(2) {
        COUNT_INITIAL
    } else {
        XOR_INITIAL
    }
}

fn parity_inverse(byte: u8) -> u32 {
    ALL_ONES
        .saturating_add(9)
        .saturating_add(if byte.is_multiple_of(2) {
            59_049
        } else {
            27
        })
}

fn packing_records(
    words: &mut Words,
    blocks: &ArithmeticBlocks,
    input: &InputBlocks,
    [parity_continuation, value_continuation]: [u32; 2],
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
    for byte in 0..=u8::MAX {
        let record = plus(RECORDS, u32::from(byte).saturating_mul(5))?;
        insert(words, selector(u32::from(byte))?, previous(record)?)?;
        let parity =
            *PARITY_RECORDS.get(usize::from(byte & 1)).ok_or(LAYOUT)?;
        for (offset, value) in [
            (0, previous(parity)?),
            (1, previous(input.load.start)?),
            (2, packed(byte)),
            (3, value_continuation),
        ] {
            insert(words, plus(record, offset)?, value)?;
        }
    }
    insert(words, selector(ALL_TWOS)?, previous(EOF_RECORD)?)?;
    insert(words, EOF_RECORD, previous(EOF_LANDING)?)?;
    select_target(blocks, words, EOF_LANDING, OUTPUT_ROUTE)
}

fn increment_routes(
    blocks: &ArithmeticBlocks,
    words: &mut Words,
) -> Result<(), BuildError> {
    insert(words, PHASE_WORD, PHASE_INITIAL)?;
    for (digit, destination) in [(12u32, INCREMENT_ROUTE), (11, CLEANUP_ROUTE)]
    {
        let landing =
            plus(ALL_TWOS.checked_sub(3u32.pow(digit)).ok_or(LAYOUT)?, 1)?;
        select_target(blocks, words, landing, destination)?;
    }
    output_route(blocks, words)?;
    cleanup_route(blocks, words)?;
    let cursor = finish_body(blocks, words)?;
    let mut finish = Route { cursor, words };
    finish.prepare(&blocks.branch, false)?;
    finish.call_ready(&blocks.rotate_count, PHASE_WORD)?;
    finish.enter_ready(&blocks.branch, PHASE_WORD)?;
    if finish.cursor >= INCREMENT_ROUTE {
        return Err(LAYOUT);
    }
    let mut increment = Route {
        cursor: plus(INCREMENT_ROUTE, 1)?,
        words,
    };
    increment.prepare(&blocks.branch, false)?;
    // COUNT_FINAL contains all twos except its trit-2 one. One crazy
    // fold maps that digit back to two and selects the trit-10 one.
    blocks.constant(&mut increment, RESTART_COUNT_SEED)?;
    blocks.fold(&mut increment, COUNT, 2)?;
    blocks.constant(&mut increment, packed(3))?;
    increment.enter_ready(blocks.folds.first().ok_or(LAYOUT)?, RIGHT_WORD)?;
    if increment.cursor >= CLEANUP_ROUTE {
        return Err(LAYOUT);
    }
    Ok(())
}

fn cleanup_route(
    blocks: &ArithmeticBlocks,
    words: &mut Words,
) -> Result<(), BuildError> {
    let mut route = Route {
        cursor: plus(CLEANUP_ROUTE, 1)?,
        words,
    };
    route.prepare(&blocks.branch, false)?;
    blocks.constant(&mut route, RESTART_PHASE_SEED)?;
    blocks.fold(&mut route, PHASE_WORD, 1)?;
    for (seed, slot) in [(ALL_ONES, 0), (ALL_TWOS, 1), (0, 3)] {
        blocks.uniform(&mut route, seed)?;
        blocks.fold(&mut route, CAPTURE_WORD, slot)?;
    }
    blocks
        .constant(&mut route, crazy(current_profile(), ALL_ONES, PACK_MASK))?;
    blocks.fold(&mut route, CAPTURE_WORD, 4)?;
    if route.cursor >= OUTPUT_ROUTE {
        return Err(LAYOUT);
    }
    select_target(blocks, route.words, route.cursor, INPUT_ROUTE)
}

fn output_selector(value: u8) -> Result<u32, BuildError> {
    plus(packed(value), 59_050)
}

fn output_route(
    blocks: &ArithmeticBlocks,
    words: &mut Words,
) -> Result<(), BuildError> {
    for value in 0..=u8::MAX {
        insert(
            words,
            output_selector(value)?,
            inverse_rotation(u32::from(value))?,
        )?;
    }
    let mut route = Route {
        cursor: plus(OUTPUT_ROUTE, 1)?,
        words,
    };
    blocks.constant(&mut route, OUTPUT_MASK)?;
    blocks.fold(&mut route, LEFT_WORD, 4)?;
    insert(route.words, route.cursor, previous(OUTPUT_CODE)?)?;
    insert(route.words, plus(route.cursor, 1)?, previous(LEFT_WORD)?)
}

fn emit_output(emitter: &mut Emitter<'_>) -> Result<(), BuildError> {
    use LinearOpcode::{Halt, OutputByte, RelocateDataPointer, RotateData};
    emitter.pad_to_entry(
        usize::try_from(OUTPUT_CODE).map_err(|_error| LAYOUT)?,
        0,
    )?;
    for op in [
        RelocateDataPointer,
        RelocateDataPointer,
        RotateData,
        OutputByte,
        Halt,
    ] {
        let _site = emitter.append(op)?;
    }
    Ok(())
}

fn build_plan(
    left: u8,
    blocks: &ArithmeticBlocks,
    input: &InputBlocks,
) -> Result<Words, String> {
    let mut words = Words::new();
    for (address, value) in [
        (LEFT_WORD, packed(left)),
        (RIGHT_WORD, ALL_ONES),
        (COUNT, COUNT_FINAL),
    ] {
        insert(&mut words, address, value)
            .map_err(|error| format!("operand: {error:?}"))?;
    }
    let _entry = round_route(blocks, &mut words)
        .map_err(|error| format!("round: {error:?}"))?;
    increment_routes(blocks, &mut words)
        .map_err(|error| format!("finish: {error:?}"))?;
    packing_route(blocks, input, &mut words)
        .map_err(|error| format!("packing: {error:?}"))?;
    Ok(words)
}

fn build(left: u8) -> Result<InputCandidate, String> {
    let profile = current_profile();
    let blocks = ArithmeticBlocks::new_at(CODE)
        .map_err(|error| format!("arithmetic: {error:?}"))?;
    let input =
        InputBlocks::new().map_err(|error| format!("input: {error:?}"))?;
    let mut words = build_plan(left, &blocks, &input)?;
    let high = words.split_off(&7_300_001);
    high_seeds(&mut words, &high, 21)
        .map_err(|error| format!("high seeds: {error:?}"))?;
    let anchors = route_anchors_bounded(profile, &words, 160)
        .map_err(|error| format!("anchors: {error:?}"))?;
    let mut emitter = bootstrap(profile, SOURCE_CELLS, BOUNDS)
        .map_err(|error| format!("bootstrap: {error:?}"))?;
    chunk::initialize_local_chunk_seeds(
        &mut emitter,
        &words,
        &anchors,
        ((7_175_601, 7_176_586), 48),
    )
    .map_err(|error| {
        format!("initialize at {}: {error:?}", emitter.source.len())
    })?;
    materialize_high(&mut emitter, &mut words, high, &anchors)
        .map_err(|error| format!("high: {error:?}"))?;
    go_target(&mut emitter, INPUT_ROUTE + 1, &anchors)
        .map_err(|error| format!("entry: {error:?}"))?;
    let _entry_site = emitter
        .append_indirect()
        .map_err(|error| format!("jump: {error:?}"))?;
    let boot_steps = emitter.source.len().checked_sub(7).ok_or("prefix")?;
    emit_stream(&blocks, &input, &mut emitter)?;
    candidate((&blocks, &input), emitter, words, boot_steps)
}

fn emit_stream(
    blocks: &ArithmeticBlocks,
    input: &InputBlocks,
    emitter: &mut Emitter<'_>,
) -> Result<(), String> {
    for block in [&input.input, &input.parity, &input.load, &input.capture] {
        block
            .emit(emitter)
            .map_err(|error| format!("input code: {error:?}"))?;
    }
    input
        .value
        .emit(emitter)
        .map_err(|error| format!("value code: {error:?}"))?;
    if let Some(high) = &input.high {
        high.emit(emitter)
            .map_err(|error| format!("high value code: {error:?}"))?;
    }
    emit_arithmetic_at(blocks, emitter, TERMINAL)?;
    emit_output(emitter).map_err(|error| format!("output: {error:?}"))?;
    Ok(())
}

fn candidate(
    (blocks, input): (&ArithmeticBlocks, &InputBlocks),
    emitter: Emitter<'_>,
    words: Words,
    boot_steps: usize,
) -> Result<InputCandidate, String> {
    Ok(InputCandidate {
        boot_steps,
        count_site: blocks
            .folds
            .get(1)
            .ok_or("count fold")?
            .operation_site()
            .map_err(|error| format!("count site: {error:?}"))?,
        input: input
            .input
            .operation_site()
            .map_err(|error| format!("input site: {error:?}"))?,
        load: input.load.start,
        restart_site: blocks
            .folds
            .get(2)
            .ok_or("restart fold")?
            .operation_site()
            .map_err(|error| format!("restart site: {error:?}"))?,
        sites: arithmetic_sites(blocks)?,
        source: emitter
            .finish()
            .map_err(|error| format!("source: {error:?}"))?,
        words,
    })
}

fn boot(candidate: &InputCandidate) -> Result<ProfileMachine, String> {
    if candidate.source.len() != SOURCE_CELLS
        || candidate.boot_steps > BOOT_LIMIT
        || candidate.words.len() != PLANNED_WORDS
    {
        return Err(format!(
            "geometry {} / {} / {}",
            candidate.source.len(),
            candidate.boot_steps,
            candidate.words.len()
        ));
    }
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
        return Err("bootstrap terminated".into());
    }
    check_words(&vm, &candidate.words, false)?;
    Ok(vm)
}

fn expected_stream(left: u8, bytes: &[u8]) -> (u8, StreamEvidence) {
    let mut result = left;
    let mut evidence = StreamEvidence::default();
    for &byte in bytes {
        evidence.read(u32::from(byte), &Boundary::new(result));
        evidence.loads.extend([parity_inverse(byte), packed(byte)]);
        evidence.counts.push(parity_count(byte));
        evidence.restarts.push(COUNT_INITIAL);
        evidence.phases.extend([ALL_TWOS - 531_441, PHASE_FINAL]);
        let addition = byte.is_multiple_of(2);
        for round in expected_rounds(
            result,
            byte,
            if addition {
                8
            } else {
                1
            },
        ) {
            evidence.round(round);
        }
        result = if addition {
            result.wrapping_add(byte)
        } else {
            result ^ byte
        };
        for round in expected_rounds(result, 3, 8) {
            evidence.round(round);
        }
        result = result.wrapping_add(3);
    }
    evidence.read(ALL_TWOS, &Boundary::new(result));
    (result, evidence)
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
    candidate: &InputCandidate,
    left: u8,
    bytes: &[u8],
) -> Result<(), String> {
    let mut vm = base
        .fork_with_input(bytes.to_vec())
        .map_err(|error| error.to_string())?;
    let (result, expected) = expected_stream(left, bytes);
    let mut trace = StreamTrace::new(left);
    let read_steps = expected_read_steps(bytes);
    let budget = read_steps
        .last()
        .ok_or("EOF read")?
        .saturating_add(EOF_SUFFIX_STEPS);
    let outcome = vm
        .run_traced(budget, &mut |step| trace.record(step, candidate))
        .map_err(|error| error.to_string())?;
    if outcome
        != (RunOutcome::Terminated {
            reason: Termination::HaltInstruction,
            steps: budget,
        })
        || vm.input_consumed() != bytes.len()
        || vm.output() != [result]
        || trace.steps != budget
        || trace.read_steps != read_steps
        || trace.output != [(bytes.len().saturating_add(1), result)]
    {
        return Err(format!(
            "{bytes:?}: {outcome:?}, got {:?}, want {result}, trace {:?}",
            vm.output(),
            trace.output
        ));
    }
    if trace.evidence != expected {
        return Err(format!(
            "input {bytes:?}: {:?} != {expected:?}",
            trace.evidence
        ));
    }
    let output_address = output_selector(result)
        .map_err(|error| format!("output selector: {error:?}"))?;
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
    check_final(&vm, candidate, result, output_address)
}

fn check_final(
    vm: &ProfileMachine,
    candidate: &InputCandidate,
    result: u8,
    output_address: u32,
) -> Result<(), String> {
    for (&address, &initial) in &candidate.words {
        let desired = if address == CAPTURE_WORD {
            selector(ALL_TWOS)
                .map_err(|error| format!("EOF selector: {error:?}"))?
                .saturating_sub(1)
        } else if address == LEFT_WORD {
            output_address.saturating_sub(1)
        } else if address == output_address {
            u32::from(result)
        } else {
            initial
        };
        let actual =
            vm.memory_word(address).map_err(|error| error.to_string())?;
        if actual != desired {
            return Err(format!("M{address}: {actual} != {desired}"));
        }
    }
    Ok(())
}

fn check_publication_refusal(candidate: &InputCandidate) -> Result<(), String> {
    let mut vm = ProfileMachine::from_source(
        current_profile(),
        &candidate.source,
        vec![0],
    )
    .map_err(|error| error.to_string())?;
    if vm
        .run(PUBLICATION_STEPS)
        .map_err(|error| error.to_string())?
        != (RunOutcome::BudgetExhausted { steps: PUBLICATION_STEPS })
        || vm.input_consumed() != 0
        || !vm.output().is_empty()
    {
        return Err(
            "packed witness changes the publication-budget refusal".into()
        );
    }
    Ok(())
}

#[test]
fn recurrent_bitplane_live_input() -> Result<(), String> {
    for (left, boot_steps) in [(0u8, 708_641), (193, 708_763)] {
        let candidate = build(left)?;
        if candidate.boot_steps != boot_steps {
            return Err(format!(
                "startup {} != {boot_steps}",
                candidate.boot_steps
            ));
        }
        check_publication_refusal(&candidate)?;
        let base = boot(&candidate)?;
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
            check_stream(&base, &candidate, left, bytes)?;
        }
        let all_bytes: Vec<_> = (0..=u8::MAX).collect();
        check_stream(&base, &candidate, left, &all_bytes)?;
    }
    Ok(())
}

#[test]
fn recurrent_bitplane_all_eof_states() -> Result<(), String> {
    let candidate = build(0)?;
    let base = boot(&candidate)?;
    // The first update from zero maps byte b to b + 3 modulo 256.
    // A second update from state three is also a permutation when
    // parity is fixed (addition of even, XOR of odd). Enumerate the
    // actual predecessor independently and require both EOF lengths.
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
        check_stream(&base, &candidate, 0, &[first])?;
        check_stream(&base, &candidate, 0, &[0, second])?;
    }
    Ok(())
}
