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
//   - Experimental factored EOF conversion of a packed checksum.
// - Must-Not:
//   - Authorize publication or replace the independently checked incumbent.
// - Allows:
//   - Inputs: bounded binary streams and packed initial checksum states.
//   - Outputs: actual guest terminal data effects, bytes and costs.
//   - Side effects: isolated normative VM execution.
// - Split-When:
//   - Terminal routing requires independent generalization.
// - Merge-When:
//   - An admitted recurrent source-frame implementation supersedes this trial.

#[path = "recurrent_bitplane_projected_input.rs"]
mod projected;

use malbolge::{
    ProfileMachine, RunOutcome, Termination, TraceInput, current_profile,
};

use super::super::super::super::super::super::{
    SourceAccessTrace, SourceRecurrentIoEffect, SourceRecurrentIoError,
    SourceRecurrentIoProbe, SourceRecurrentIoProof,
    SourceRecurrentPackedCheckpoint, SourceRecurrentPackedProbe,
    SourceRecurrentPackedProof, SourceRecurrentPackedRouteCheckpoint,
    SourceRecurrentPackedRouteProbe, TernaryCfgScalarKind, checksum_wire,
    lower_canonical_dynamic_cfg, verify_source_recurrent_io,
    verify_source_recurrent_packed_route, verify_source_recurrent_packed_state,
};
use super::super::super::{
    InputCandidate, LinearOpcode, OUTPUT_CODE, crazy, inverse_rotation,
};
use super::super::{finish_without_output, materialize_stream_with_budget};
use super::{
    ALL_ONES, ALL_TWOS, ANCHORS, ArithmeticBlocks, BuildError, CAPTURE, CODE,
    CompactStream, ExpandedStream, InputBlocks, LAYOUT, LEFT, OUTPUT_ROUTE,
    StreamResult, Words, boot_with_geometry, check_memory,
    final_envelope_words, insert, packed, plan, plus, previous, read_steps,
    replay_stream, selector,
};

const COPY: u32 = OUTPUT_ROUTE + 500;
const STAGE: u32 = OUTPUT_ROUTE + 550;
const CONSTANTS: u32 = OUTPUT_ROUTE + 100;
const HIGH_MASK: u32 = 40;
const HIGH_PREFIX: u32 = 59_049;
const LOW_PREFIX: u32 = 59_049 + 19_683;
const PLACE: u32 = 2_187;
const VALUES: [u32; 7] = [
    0,
    ALL_TWOS,
    HIGH_MASK * 2,
    HIGH_MASK + 2 * HIGH_PREFIX,
    HIGH_MASK,
    HIGH_MASK * 2,
    2 * LOW_PREFIX,
];
const EOF_STEPS: usize = 394;
const TERMINAL_CELLS: usize = 70;
const OUTPUT_SITE: u32 = OUTPUT_CODE + 8 + 70 - 2;
const PLANNED_WORDS: usize = 1_722;
const OUTPUT_RESIDUE_INVERSE: u32 = 35;

type IoIntervals = (fn(&[u8]) -> Vec<usize>, usize);
type PackedProbe<'source> = (SourceRecurrentPackedProbe<'source>, [u32; 2]);

struct Terminal {
    next: u32,
    ops: Vec<LinearOpcode>,
}

impl Terminal {
    fn constant(
        &mut self,
        words: &mut Words,
        index: usize,
    ) -> Result<(), BuildError> {
        let target = constant_address(index)?;
        insert(
            words,
            target,
            inverse_rotation(*VALUES.get(index).ok_or(LAYOUT)?)?,
        )?;
        self.jump(words, target)?;
        self.fixed(LinearOpcode::RotateData)
    }

    fn fixed(&mut self, op: LinearOpcode) -> Result<(), BuildError> {
        self.ops.push(op);
        self.next = plus(self.next, 1)?;
        Ok(())
    }

    fn fold(
        &mut self,
        words: &mut Words,
        target: u32,
    ) -> Result<(), BuildError> {
        self.jump(words, target)?;
        self.fixed(LinearOpcode::CrazyData)
    }

    fn jump(
        &mut self,
        words: &mut Words,
        target: u32,
    ) -> Result<(), BuildError> {
        while words.contains_key(&self.next) {
            self.fixed(LinearOpcode::NoOperation)?;
        }
        insert(words, self.next, previous(target)?)?;
        self.ops.push(LinearOpcode::RelocateDataPointer);
        self.next = target;
        Ok(())
    }

    fn lookup(
        &mut self,
        words: &mut Words,
        pointer: u32,
    ) -> Result<(), BuildError> {
        self.jump(words, pointer)?;
        // Dynamic D now selects exactly one initialized nibble table word.
        // Each entry's adjacent word selects the common scratch operand.
        self.ops.extend([
            LinearOpcode::RelocateDataPointer,
            LinearOpcode::RotateData,
            LinearOpcode::RelocateDataPointer,
        ]);
        self.next = STAGE;
        self.fixed(LinearOpcode::CrazyData)
    }
}

fn constant_address(index: usize) -> Result<u32, BuildError> {
    plus(
        CONSTANTS,
        u32::try_from(index)
            .map_err(|_error| LAYOUT)?
            .saturating_mul(4),
    )
}

fn high_address(nibble: u8) -> Result<u32, BuildError> {
    // The high binary nibble occupies the least significant four trits.
    let digits = packed(nibble << 4u32)
        .rem_euclid(81)
        .saturating_sub(HIGH_MASK);
    plus(
        ALL_ONES - HIGH_MASK + HIGH_PREFIX + 1,
        digits.saturating_mul(2),
    )
}

fn low_address(nibble: u8) -> Result<u32, BuildError> {
    plus(packed(nibble), LOW_PREFIX + 1)
}

fn high_contribution(nibble: u8) -> u32 {
    PLACE.saturating_mul(
        u32::from(nibble)
            .saturating_mul(16)
            .saturating_mul(OUTPUT_RESIDUE_INVERSE)
            .rem_euclid(256),
    )
}

fn high_stage(nibble: u8) -> u32 {
    // 35 is the inverse of 3^7 modulo 256. The two contributions
    // occupy disjoint ternary positions and add modulo 256.
    crazy(current_profile(), high_contribution(nibble), ALL_TWOS)
        .saturating_add((PLACE - 1).div_euclid(2))
}

fn high_seed(nibble: u8) -> u32 {
    crazy(current_profile(), ALL_ONES, high_stage(nibble))
}

fn low_seed(nibble: u8) -> u32 {
    let low =
        crazy(current_profile(), ALL_ONES, u32::from(nibble)).rem_euclid(PLACE);
    (ALL_TWOS - (PLACE - 1)).saturating_add(low)
}

fn tables(words: &mut Words) -> Result<(), BuildError> {
    for nibble in 0..16u8 {
        for (address, value) in [
            (high_address(nibble)?, high_seed(nibble)),
            (low_address(nibble)?, low_seed(nibble)),
        ] {
            insert(words, address, inverse_rotation(value)?)?;
            insert(words, plus(address, 1)?, previous(STAGE)?)?;
        }
    }
    Ok(())
}

fn terminal(words: &mut Words) -> Result<Vec<LinearOpcode>, BuildError> {
    insert(words, COPY, ALL_ONES)?;
    insert(words, STAGE, ALL_ONES)?;
    tables(words)?;
    let entry = plus(OUTPUT_ROUTE, 1)?;
    insert(words, entry, previous(OUTPUT_CODE + 8)?)?;
    let mut terminal = Terminal {
        next: plus(entry, 1)?,
        ops: Vec::new(),
    };
    terminal.constant(words, 0)?;
    terminal.fold(words, LEFT)?;
    terminal.fold(words, COPY)?;
    for index in 1..=3usize {
        terminal.constant(words, index)?;
        terminal.fold(words, COPY)?;
    }
    terminal.lookup(words, COPY)?;
    for index in 4..=6usize {
        terminal.constant(words, index)?;
        terminal.fold(words, LEFT)?;
    }
    terminal.lookup(words, LEFT)?;
    terminal
        .ops
        .extend([LinearOpcode::OutputByte, LinearOpcode::Halt]);
    Ok(terminal.ops)
}

fn build(left: u8) -> Result<CompactStream, String> {
    build_with_budget(left, (ANCHORS, super::super::SEED_PAIRS))
}

fn build_with_budget(
    left: u8,
    (anchors, pairs): (usize, usize),
) -> Result<CompactStream, String> {
    let blocks = ArithmeticBlocks::new_at(CODE)
        .map_err(|error| format!("arithmetic {error:?}"))?;
    let input =
        InputBlocks::new().map_err(|error| format!("input {error:?}"))?;
    let (mut words, envelopes, extra) =
        plan(left, &blocks, &input, finish_without_output)
            .map_err(|error| format!("compact output plan {error:?}"))?;
    let code =
        terminal(&mut words).map_err(|error| format!("terminal {error:?}"))?;
    if code.len() != TERMINAL_CELLS {
        return Err(format!("terminal length {}", code.len()));
    }
    let candidate = materialize_stream_with_budget(
        (&blocks, &input),
        (words, &envelopes),
        (anchors, pairs, &code),
    )?;
    Ok(CompactStream {
        base: ExpandedStream { candidate, envelopes },
        extra,
    })
}

fn boot(
    trial: &CompactStream,
    boot_steps: usize,
) -> Result<ProfileMachine, String> {
    boot_with_geometry(trial, (PLANNED_WORDS, boot_steps))
}

fn check_stream(
    base: &ProfileMachine,
    trial: &CompactStream,
    left: u8,
    bytes: &[u8],
) -> Result<(), String> {
    let result = replay_stream(base, trial, (left, bytes), (EOF_STEPS, 0))?;
    check_terminal(trial, result)
}

fn check_terminal(
    trial: &CompactStream,
    replay: StreamResult,
) -> Result<(), String> {
    let StreamResult {
        vm,
        trace,
        counts,
        extra_calls,
        result,
    } = replay;
    let mut words = trial.base.candidate.words.clone();
    final_envelope_words(&mut words, &trial.base.envelopes, counts)?;
    final_envelope_words(&mut words, &trial.extra, extra_calls)?;
    let high = high_address(result >> 4u32)
        .map_err(|error| format!("high {error:?}"))?;
    let low =
        low_address(result & 15).map_err(|error| format!("low {error:?}"))?;
    let final_word = high_contribution(result >> 4u32)
        .saturating_add(u32::from(result & 15));
    let mut writes = Vec::new();
    let mut changed = |address, value| -> Result<(), String> {
        let old = words.get_mut(&address).ok_or("terminal word")?;
        if *old != value {
            writes.push((address, value));
            *old = value;
        }
        Ok(())
    };
    let constant = |index| {
        constant_address(index).map_err(|error| format!("constant {error:?}"))
    };
    changed(constant(0)?, VALUES[0])?;
    let mut copy = crazy(current_profile(), ALL_ONES, packed(result));
    changed(COPY, copy)?;
    copy = crazy(current_profile(), copy, VALUES[1]);
    changed(constant(1)?, VALUES[1])?;
    changed(COPY, copy)?;
    copy = crazy(current_profile(), copy, VALUES[2]);
    changed(constant(2)?, VALUES[2])?;
    changed(COPY, copy)?;
    changed(constant(3)?, VALUES[3])?;
    changed(COPY, high.saturating_sub(1))?;
    changed(high, high_seed(result >> 4u32))?;
    changed(STAGE, high_stage(result >> 4u32))?;
    for (index, &value) in VALUES.iter().enumerate().skip(4) {
        changed(constant(index)?, value)?;
    }
    changed(low, low_seed(result & 15))?;
    changed(STAGE, final_word)?;
    if trace.output_writes != writes {
        return Err(format!(
            "terminal writes {:?} != {writes:?}",
            trace.output_writes
        ));
    }
    *words.get_mut(&LEFT).ok_or("left")? = low.saturating_sub(1);
    *words.get_mut(&CAPTURE).ok_or("capture")? = selector(ALL_TWOS)
        .map_err(|error| format!("EOF {error:?}"))?
        .saturating_sub(1);
    check_memory(&vm, &words)
}

#[test]
fn recurrent_bitplane_compact_output_frozen_streams() -> Result<(), String> {
    for (left, steps) in [(0u8, 259_261), (193, 259_521)] {
        let trial = build(left)?;
        let base = boot(&trial, steps)?;
        for bytes in [&[][..], &[0], &[255], &[1, 0, 128, 254], &[5, 0, 129]] {
            check_stream(&base, &trial, left, bytes)?;
        }
    }
    Ok(())
}

#[test]
fn recurrent_bitplane_compact_output_all_eof_states() -> Result<(), String> {
    let trial = build(0)?;
    let base = boot(&trial, 259_261)?;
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
fn recurrent_bitplane_compact_output_all_edges() -> Result<(), String> {
    let trial = build(0)?;
    let base = boot(&trial, 259_261)?;
    let bytes =
        super::super::super::super::super::super::factored_carry::edge_census(
        )?;
    check_stream(&base, &trial, 0, &bytes)
}

fn verify_receipt(
    proof: &SourceRecurrentIoProof,
    candidate: &InputCandidate,
    bytes: &[u8],
    (budget, read_steps): (usize, Vec<usize>),
) -> Result<(), String> {
    if proof.bytes_consumed != bytes.len()
        || proof.source_return_block != 6
        || proof.guest_steps != budget
        || proof.guest_halt_address != OUTPUT_SITE.saturating_add(1)
        || proof.observations.len() != bytes.len().saturating_add(2)
    {
        return Err("wrong typed source I/O receipt".to_owned());
    }
    let expected_inputs = bytes
        .iter()
        .copied()
        .map(TraceInput::Byte)
        .chain([TraceInput::EndOfInput]);
    for (index, ((observation, input), step)) in proof
        .observations
        .iter()
        .zip(expected_inputs)
        .zip(read_steps)
        .enumerate()
    {
        let logical = if index == 0 {
            (0, 1)
        } else {
            (5, 2)
        };
        if observation.effect != SourceRecurrentIoEffect::Input(input)
            || (observation.block, observation.ordinal) != logical
            || observation.function != 0
            || observation.code_address != candidate.input
            || observation.trace_index
                != candidate.boot_steps.saturating_add(step).saturating_sub(1)
        {
            return Err(format!("wrong logical input {index}"));
        }
    }
    let output = proof.observations.last().ok_or("missing source output")?;
    if output.block != 6
        || output.code_address != OUTPUT_SITE
        || output.trace_index != budget.saturating_sub(2)
    {
        return Err("wrong source terminal binding".to_owned());
    }
    Ok(())
}

fn audit_receipt(
    proof: &SourceRecurrentIoProof,
    candidate: &InputCandidate,
    bytes: &[u8],
) -> Result<(), String> {
    let Some(SourceRecurrentIoEffect::Output(expected)) =
        proof.observations.last().map(|event| event.effect)
    else {
        return Err("missing source output effect".to_owned());
    };
    let mut vm = ProfileMachine::from_source(
        current_profile(),
        &candidate.source,
        bytes.to_vec(),
    )
    .map_err(|error| error.to_string())?;
    let mut audit = SourceAccessTrace::new(&candidate.source, bytes)
        .map_err(|error| format!("source binding: {error:?}"))?;
    let mut index = 0usize;
    let mut receipts = proof.observations.iter().peekable();
    let mut result = Ok(());
    let mut rejected = false;
    let outcome = vm
        .run_traced(proof.guest_steps, &mut |step| {
            if result.is_err() {
                return;
            }
            let effect = if receipts
                .peek()
                .is_some_and(|receipt| receipt.trace_index == index)
            {
                receipts.next().map(|receipt| receipt.effect)
            } else {
                None
            };
            if let Some(SourceRecurrentIoEffect::Output(byte)) = effect {
                let forged =
                    SourceRecurrentIoEffect::Output(byte.wrapping_add(1));
                rejected = audit.observe(step, index, Some(forged)).is_err();
            }
            result = audit
                .observe(step, index, effect)
                .map_err(|error| format!("step {index}: {error:?}"));
            index = index.saturating_add(1);
        })
        .map_err(|error| error.to_string())?;
    result?;
    if outcome
        != (RunOutcome::Terminated {
            reason: Termination::HaltInstruction,
            steps: proof.guest_steps,
        })
        || index != proof.guest_steps
        || receipts.next().is_some()
        || !rejected
        || vm.output() != [expected]
    {
        return Err("source-bound physical audit failed".to_owned());
    }
    audit
        .finish(&vm)
        .map_err(|error| format!("final image: {error:?}"))?;
    Ok(())
}

fn check_source_io(
    trial: &CompactStream,
    inputs: &[&[u8]],
    (read_intervals, eof_steps): IoIntervals,
) -> Result<(), String> {
    let wire = checksum_wire()?;
    let candidate = &trial.base.candidate;
    for &bytes in inputs {
        let read_steps = read_intervals(bytes);
        let budget = candidate
            .boot_steps
            .saturating_add(*read_steps.last().ok_or("read budget")?)
            .saturating_add(eof_steps);
        let proof = verify_source_recurrent_io(SourceRecurrentIoProbe {
            canonical: &wire,
            input: bytes,
            physical_source: &candidate.source,
            step_budget: budget,
        })
        .map_err(|error| format!("typed source I/O: {error:?}"))?;
        verify_receipt(&proof, candidate, bytes, (budget, read_steps))?;
        audit_receipt(&proof, candidate, bytes)?;
    }
    Ok(())
}

#[test]
fn recurrent_bitplane_compact_output_source_io() -> Result<(), String> {
    check_source_io(
        &build(0)?,
        &[&[], &[0], &[255], &[1, 0, 128, 254], &[5, 0, 129]],
        (read_steps, EOF_STEPS),
    )
}

#[test]
fn recurrent_bitplane_compact_output_bootstrap_budget_experiment()
-> Result<(), String> {
    // The terminal program, initial packed state and all operands are
    // fixed. Only the allocation of bootstrap route and seed slots
    // varies. A smaller emitted prefix is not itself VM evidence.
    let mut results = Vec::new();
    let mut refusals = 0usize;
    for anchors in [48, 80, 100, 128, 160, 192, 224] {
        for pairs in [24, 48, 80, 112] {
            match build_with_budget(0, (anchors, pairs)) {
                Ok(trial) => results.push((
                    trial.base.candidate.boot_steps,
                    anchors,
                    pairs,
                )),
                Err(error)
                    if pairs == 112
                        && error == "initialize at 203: NoLoadableZero" =>
                {
                    refusals = refusals.saturating_add(1);
                },
                Err(error) => {
                    return Err(format!("budget {anchors}/{pairs}: {error}"));
                },
            }
        }
    }
    results.sort_unstable();
    let (steps, anchors, pairs) =
        results.first().copied().ok_or("empty budget grid")?;
    if results.len() != 21
        || refusals != 7
        || (steps, anchors, pairs) != (259_261, 100, 48)
    {
        return Err(format!(
            "bootstrap grid changed: {results:?}, {refusals} refusals"
        ));
    }
    let trial = build_with_budget(0, (anchors, pairs))?;
    let base = boot(&trial, steps)?;
    for bytes in [&[][..], &[0], &[255], &[1, 0, 128, 254], &[5, 0, 129]] {
        check_stream(&base, &trial, 0, bytes)?;
    }
    Ok(())
}

fn packed_probe<'source>(
    trial: &'source CompactStream,
    wire: &'source [u8],
    bytes: &'source [u8],
    (read_intervals, eof_steps): IoIntervals,
) -> Result<PackedProbe<'source>, String> {
    let cfg = lower_canonical_dynamic_cfg(wire)
        .map_err(|error| format!("canonical source: {error:?}"))?;
    let [function] = cfg.functions.as_slice() else {
        return Err("missing checksum function".to_owned());
    };
    let phi = function
        .blocks
        .get(1)
        .and_then(|header| {
            header
                .phis
                .iter()
                .find(|phi| phi.type_kind == TernaryCfgScalarKind::U32)
        })
        .ok_or("missing checksum phi")?;
    let [initial, recurrent] = phi.incoming.as_slice() else {
        return Err("wrong incoming phi shape".to_owned());
    };
    let candidate = &trial.base.candidate;
    let steps = read_intervals(bytes);
    let budget = candidate
        .boot_steps
        .saturating_add(*steps.last().ok_or("read budget")?)
        .saturating_add(eof_steps);
    Ok((
        SourceRecurrentPackedProbe {
            input_address: candidate.input,
            io: SourceRecurrentIoProbe {
                canonical: wire,
                input: bytes,
                physical_source: &candidate.source,
                step_budget: budget,
            },
            loop_header: 1,
            phi_result: phi.result,
            word_address: LEFT,
        },
        [initial.1, recurrent.1],
    ))
}

fn check_packed_receipt(
    proof: &SourceRecurrentPackedProof,
    probe: &SourceRecurrentPackedProbe<'_>,
    incoming: [u32; 2],
) -> Result<(), String> {
    if proof.loop_header != probe.loop_header
        || proof.phi_result != probe.phi_result
        || proof.word_address != probe.word_address
        || proof.checkpoints.len() != probe.io.input.len().saturating_add(1)
    {
        return Err("wrong packed source receipt geometry".to_owned());
    }
    let mut state = 0u8;
    let mut previous_read = None;
    for (index, (checkpoint, observation)) in proof
        .checkpoints
        .iter()
        .zip(&proof.io.observations)
        .enumerate()
    {
        let source = if index == 0 {
            incoming[0]
        } else {
            incoming[1]
        };
        if checkpoint.value != state
            || checkpoint.word != packed(state)
            || checkpoint.source_value != source
            || checkpoint.block != observation.block
            || checkpoint.ordinal != observation.ordinal
            || checkpoint.trace_index != observation.trace_index
            || checkpoint.write_index >= checkpoint.trace_index
            || previous_read.is_some_and(|read| checkpoint.write_index <= read)
            || checkpoint.write_site == probe.input_address
        {
            return Err(format!(
                "wrong packed checkpoint {index}: {checkpoint:?}"
            ));
        }
        if let Some(&byte) = probe.io.input.get(index) {
            state = if byte.is_multiple_of(2) {
                state.wrapping_add(byte)
            } else {
                state ^ byte
            };
            state = state.wrapping_add(3);
        }
        previous_read = Some(checkpoint.trace_index);
    }
    if proof.io.observations.last().map(|event| event.effect)
        != Some(SourceRecurrentIoEffect::Output(state))
    {
        return Err("wrong packed state output".to_owned());
    }
    Ok(())
}

fn check_packed_state(
    trial: &CompactStream,
    inputs: &[&[u8]],
    intervals: IoIntervals,
) -> Result<(), String> {
    let wire = checksum_wire()?;
    for &bytes in inputs {
        let (probe, incoming) = packed_probe(trial, &wire, bytes, intervals)?;
        let proof = verify_source_recurrent_packed_state(&probe)
            .map_err(|error| format!("packed state {bytes:?}: {error:?}"))?;
        verify_receipt(
            &proof.io,
            &trial.base.candidate,
            bytes,
            (probe.io.step_budget, intervals.0(bytes)),
        )?;
        check_packed_receipt(&proof, &probe, incoming)?;
    }
    Ok(())
}

fn reject_packed_state(
    actual: &CompactStream,
    nonzero: &CompactStream,
    intervals: IoIntervals,
) -> Result<(), String> {
    let wire = checksum_wire()?;
    let bytes = &[1, 0, 128, 254];
    let (probe, _) = packed_probe(actual, &wire, bytes, intervals)?;
    let (wrong_initial, _) = packed_probe(nonzero, &wire, bytes, intervals)?;
    for (name, invalid, expected) in [
        (
            "wrong state word",
            SourceRecurrentPackedProbe {
                word_address: LEFT.saturating_add(1),
                ..probe
            },
            SourceRecurrentIoError::GuestStateMismatch,
        ),
        (
            "wrong initial state",
            wrong_initial,
            SourceRecurrentIoError::GuestStateMismatch,
        ),
        (
            "output instead of input",
            SourceRecurrentPackedProbe {
                input_address: OUTPUT_SITE,
                ..probe
            },
            SourceRecurrentIoError::InvalidStateBinding,
        ),
        (
            "unbound phi",
            SourceRecurrentPackedProbe {
                phi_result: u32::MAX,
                ..probe
            },
            SourceRecurrentIoError::InvalidStateBinding,
        ),
        (
            "code as state",
            SourceRecurrentPackedProbe { word_address: 0, ..probe },
            SourceRecurrentIoError::InvalidStateBinding,
        ),
    ] {
        let result = verify_source_recurrent_packed_state(&invalid);
        if result != Err(expected) {
            return Err(format!("wrong refusal for {name}: {result:?}"));
        }
    }
    // Byte 253 preserves zero under XOR then +3 modulo 256. A constant
    // all-ones word matches both states, but must not stand in for a
    // carried source phi that requires an actual store each interval.
    let (unchanged_state, _) = packed_probe(actual, &wire, &[253], intervals)?;
    let immutable_word =
        super::super::super::super::super::super::super::NEAR_ONES;
    let proposal = SourceRecurrentPackedProbe {
        word_address: immutable_word,
        ..unchanged_state
    };
    let refused = verify_source_recurrent_packed_state(&proposal);
    if refused != Err(SourceRecurrentIoError::MissingGuestStateStore) {
        return Err(format!("immutable state refusal: {refused:?}"));
    }
    Ok(())
}
