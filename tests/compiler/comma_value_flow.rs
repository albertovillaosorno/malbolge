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
//   - The ordered SSA emission of already-proved comma operands.
// - Must-Not:
//   - Confer source admission or signed EOF execution authority.
// - Allows:
//   - Inputs: source-located call nodes and explicit operand effects.
//   - Outputs: exact typed read/write identity and stale-local refusal.
//   - Side effects: none.
// - Split-When:
//   - General C runtime storage replaces the resident-byte model.
// - Merge-When:
//   - A common expression-effect emitter owns ordered byte SSA.
// - Summary:
//   - Fresh reads invalidate stale C bindings unless explicitly rebound.

use super::{
    Artifact, CommaEffect, CommaValue, Instruction, LocalDeclaration,
    LocatedInstruction, Node, TypeId, ValueId, emit_comma_effects,
    prove_local_declaration, prove_output_return_reassignment, typed_span,
};

const TWO_READS: &[u8] =
    include_bytes!("c-frontend/golden/discarded_getchar_two.json");
const ONE_WRITE: &[u8] =
    include_bytes!("c-frontend/golden/direct_getchar_putchar_eof.json");
const NESTED_RETURN_SOURCE: &[u8] =
    include_bytes!("c-frontend/accepted/nested_return_reassignment.c");
const NESTED_RETURN_JSON: &[u8] =
    include_bytes!("c-frontend/golden/nested_return_reassignment.json");

fn parse(bytes: &[u8]) -> Result<Artifact, String> {
    serde_json::from_slice(bytes).map_err(|error| error.to_string())
}

fn call(artifact: &Artifact, id: u32) -> Result<&Node, String> {
    artifact
        .nodes
        .iter()
        .find(|node| node.id == id && node.kind == "call-expression")
        .ok_or_else(|| format!("missing call {id}"))
}

fn local(input: &Node) -> (LocalDeclaration<'_>, ValueId) {
    (
        LocalDeclaration {
            declaration_end: input.span.end.byte,
            input,
            line: input.span.begin.line,
            name: "current",
            variable_reference: "current@0".to_owned(),
        },
        ValueId::new(0),
    )
}

fn effect<'node>(
    value: CommaValue<'node>,
    extent: &'node Node,
    outputs: Vec<&'node Node>,
) -> CommaEffect<'node> {
    CommaEffect { extent, outputs, value }
}

#[test]
fn fresh_read_and_rebind_selects_new_ssa_without_extra_reads()
-> Result<(), String> {
    let reads = parse(TWO_READS)?;
    let writes = parse(ONE_WRITE)?;
    let first = call(&reads, 3)?;
    let fresh = call(&reads, 6)?;
    let output = call(&writes, 3)?;
    let effects = [
        effect(CommaValue::Resident, first, vec![output]),
        effect(CommaValue::ReadAndRebind(fresh), fresh, vec![output]),
        effect(CommaValue::ResidentAndRebind, fresh, vec![output]),
        effect(CommaValue::Resident, fresh, vec![]),
    ];
    let mut inputs = 1usize;
    let mut outputs = 0usize;
    let mut instructions = Vec::new();
    let result = emit_comma_effects(
        &effects,
        Some(&local(first)),
        (&mut inputs, &mut outputs),
        &mut instructions,
    )
    .ok_or_else(|| "valid resident sequence refused".to_owned())?;
    let initial = ValueId::new(0);
    let rebound = ValueId::new(1);
    if !result.read_new_input
        || !result.retains_local
        || result.selected != rebound
        || (inputs, outputs) != (2, 3)
    {
        return Err("fresh/rebound resident effects changed".to_owned());
    }
    let actual = instructions
        .iter()
        .map(LocatedInstruction::instruction)
        .collect::<Vec<_>>();
    if actual
        != vec![
            &Instruction::ByteOutput { value: initial },
            &Instruction::ByteInput {
                result: rebound,
                type_id: TypeId::new(0),
            },
            &Instruction::ByteOutput { value: rebound },
            &Instruction::ByteOutput { value: rebound },
        ]
        || instructions.get(1).map(LocatedInstruction::span)
            != Some(typed_span(&fresh.span))
    {
        return Err(
            "ordered read/write identity or read span changed".to_owned()
        );
    }
    Ok(())
}

#[test]
fn unbound_or_overwritten_resident_is_not_recoverable() -> Result<(), String> {
    let reads = parse(TWO_READS)?;
    let first = call(&reads, 3)?;
    let fresh = call(&reads, 6)?;
    for resident in [CommaValue::Resident, CommaValue::ResidentAndRebind] {
        let effects = [
            effect(CommaValue::Read(fresh), fresh, vec![]),
            effect(resident, first, vec![]),
        ];
        let mut inputs = 1usize;
        let mut outputs = 0usize;
        let mut instructions = Vec::new();
        if emit_comma_effects(
            &effects,
            Some(&local(first)),
            (&mut inputs, &mut outputs),
            &mut instructions,
        )
        .is_some()
            || (inputs, outputs) != (2, 0)
            || instructions.len() != 1
        {
            return Err("overwritten resident remained available".to_owned());
        }
    }
    for resident in [CommaValue::Resident, CommaValue::ResidentAndRebind] {
        if emit_comma_effects(
            &[effect(resident, first, vec![])],
            None,
            (&mut 0usize, &mut 0usize),
            &mut Vec::new(),
        )
        .is_some()
        {
            return Err("unbound resident remained available".to_owned());
        }
    }
    Ok(())
}

// This is a private successful-byte grammar test, not an assertion that
// the complete C function is executable at signed EOF.
fn nested_return_is_proved(artifact: &Artifact) -> Option<bool> {
    let body = artifact.nodes.get(1)?;
    let local = prove_local_declaration(
        artifact.nodes.get(2..7)?,
        body,
        body.span.begin.byte,
        body.id,
    )?;
    let (width, read, outputs) = prove_output_return_reassignment(
        artifact.nodes.get(7..)?,
        (body, local.declaration_end, body.id),
        &local,
        (NESTED_RETURN_SOURCE, b';'),
    )?;
    Some(
        width == 11
            && read.id == 16
            && outputs.iter().map(|node| node.id).eq([10, 13]),
    )
}

#[test]
fn nested_return_anchors_the_innermost_call_to_its_outer_span()
-> Result<(), String> {
    let artifact = parse(NESTED_RETURN_JSON)?;
    if nested_return_is_proved(&artifact) != Some(true) {
        return Err("the genuine nested source proof failed".to_owned());
    }
    for delta in [-1i32, 1i32] {
        let mut shifted = parse(NESTED_RETURN_JSON)?;
        let nodes = shifted
            .nodes
            .get_mut(12..18)
            .ok_or("missing innermost call and argument")?;
        for node in nodes {
            for edge in [&mut node.span.begin, &mut node.span.end] {
                edge.byte = edge
                    .byte
                    .checked_add_signed(delta)
                    .ok_or("shifted byte")?;
                edge.column = edge
                    .column
                    .checked_add_signed(delta)
                    .ok_or("shifted column")?;
            }
        }
        if nested_return_is_proved(&shifted).is_some() {
            return Err(
                "internally coherent but displaced call admitted".to_owned()
            );
        }
    }
    Ok(())
}
