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
//   - Test-only physical re-encoding of the retained compact bootstrap.
// - Must-Not:
//   - Authorize publication or claim a canonical compiler construction.
// - Allows:
//   - Inputs: frozen initial states and observed expanded-memory words.
//   - Outputs: normative boot, register, stream, and route receipts.
//   - Side effects: isolated candidate source mutation and VM execution.

#[path = "recurrent_pointer_semantic_rewrite.rs"]
mod semantic_rewrite;

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use malbolge::{ProfileMachine, ProfileRegisters};

use super::super::super::super::super::super::super::super::super::{
    super::super::super::super::{CodeVisitRequirement, encode_code_visits},
};
use super::pointer_walk_census::route_domain;
use super::{
    CompactStream, ReplayMode, boot_with_geometry, check_source_route_variant,
    check_stream_variant, checksum_wire, chunk, local_constant_trial,
};

const PREFIX_STEPS: usize = 233;
const REENCODE_START: usize = 240;

struct ReencodedBoot {
    ops: Vec<u8>,
    registers: ProfileRegisters,
}

#[derive(Default)]
struct RouteBuilder {
    length: usize,
    ops: Vec<u8>,
    start: Option<u32>,
}

impl RouteBuilder {
    fn observe(
        &mut self,
        vm: &ProfileMachine,
        nodes: &BTreeSet<u32>,
        decoded: u8,
    ) -> Result<(), String> {
        let data = vm.registers().data_pointer;
        if matches!(decoded, b'o' | b'j') {
            let _origin = self.start.get_or_insert(data);
            self.length = self.length.saturating_add(1);
            return Ok(());
        }
        if let Some(origin) = self.start.take() {
            let alternative = proposed_route(vm, nodes, origin, data)?;
            if alternative.len() > self.length {
                return Err("route grew".into());
            }
            self.ops.extend(alternative);
            self.length = 0;
        }
        self.ops.push(decoded);
        Ok(())
    }
}

fn proposed_route(
    vm: &ProfileMachine,
    nodes: &BTreeSet<u32>,
    start: u32,
    end: u32,
) -> Result<Vec<u8>, String> {
    let mut pending = VecDeque::from([start]);
    let mut previous = BTreeMap::from([(start, (start, b'o'))]);
    while let Some(address) = pending.pop_front() {
        if address == end {
            break;
        }
        let word =
            vm.memory_word(address).map_err(|error| error.to_string())?;
        for (landing, opcode) in
            [(address.checked_add(1), b'o'), (word.checked_add(1), b'j')]
        {
            if let Some(to) = landing
                && nodes.contains(&to)
                && !previous.contains_key(&to)
            {
                let _inserted = previous.insert(to, (address, opcode));
                pending.push_back(to);
            }
        }
    }
    let mut result = Vec::new();
    let mut cursor = end;
    while cursor != start {
        let &(from, opcode) = previous.get(&cursor).ok_or("no route")?;
        result.push(opcode);
        cursor = from;
    }
    result.reverse();
    Ok(result)
}

fn collect_reencoded_ops(
    trial: &CompactStream,
) -> Result<ReencodedBoot, String> {
    let candidate = &trial.base.candidate;
    let source_end = u32::try_from(candidate.source.len())
        .map_err(|error| error.to_string())?;
    let nodes = route_domain(trial, source_end)?;
    let mut vm = ProfileMachine::from_source(
        malbolge::current_profile(),
        &candidate.source,
        Vec::new(),
    )
    .map_err(|error| error.to_string())?;
    let mut route = RouteBuilder::default();
    for index in 0..candidate.boot_steps {
        let before = vm.registers();
        let code = before.code_pointer;
        let word = vm.memory_word(code).map_err(|error| error.to_string())?;
        let decoded =
            malbolge::decode_profile_instruction(word, code).ok_or("decode")?;
        if index >= PREFIX_STEPS {
            let expected = u32::try_from(index.saturating_add(7))
                .map_err(|error| error.to_string())?;
            if code != expected {
                return Err(format!("unexpected code {index} {code}"));
            }
            route.observe(&vm, &nodes, decoded)?;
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
            return Err("unexpected outcome".into());
        }
        if index >= PREFIX_STEPS
            && (before.data_pointer < source_end
                || trace
                    .memory_delta
                    .data
                    .is_some_and(|write| write.address < source_end))
        {
            return Err("source data dependency".into());
        }
    }
    if route.start.is_some() || route.ops.last() != Some(&b'i') {
        return Err("unflushed route".into());
    }
    Ok(ReencodedBoot {
        ops: route.ops,
        registers: vm.registers(),
    })
}

fn install_route(
    trial: &mut CompactStream,
    ops: Vec<u8>,
    steps: usize,
) -> Result<(), String> {
    if PREFIX_STEPS.saturating_add(ops.len()) != steps {
        return Err("unexpected re-encoded step count".into());
    }
    for (offset, opcode) in ops.into_iter().enumerate() {
        let position = REENCODE_START.saturating_add(offset);
        let encoded = encode_code_visits(
            malbolge::current_profile(),
            u32::try_from(position).map_err(|error| error.to_string())?,
            &[CodeVisitRequirement::Decoded(opcode)],
        )
        .map_err(|error| format!("{error:?}"))?;
        *trial
            .base
            .candidate
            .source
            .get_mut(position)
            .ok_or("source bound")? = encoded;
    }
    trial.base.candidate.boot_steps = steps;
    Ok(())
}

#[test]
fn compact_sweep_physically_reencoded_routes() -> Result<(), String> {
    let wire = checksum_wire()?;
    for (left, before, steps) in
        [(0u8, 138_034usize, 123_173usize), (193, 138_100, 123_226)]
    {
        let mut trial = local_constant_trial(
            left,
            chunk::initialize_compact_sweep_chunk_seeds,
        )?;
        if trial.base.candidate.boot_steps != before {
            return Err("baseline changed".into());
        }
        let reencoded = collect_reencoded_ops(&trial)?;
        install_route(&mut trial, reencoded.ops, steps)?;
        let base = boot_with_geometry(&trial, (1_263, steps))?;
        if base.registers() != reencoded.registers {
            return Err("register mismatch".into());
        }
        for bytes in [&[][..], &[0], &[1], &[15, 16], &[255], &[1, 0, 128, 254]]
        {
            check_stream_variant(
                &base,
                &trial,
                (left, bytes),
                ReplayMode::ExpandedCapture,
            )?;
            if left == 0 {
                check_source_route_variant(&trial, &wire, bytes, true)?;
            }
        }
    }
    Ok(())
}
