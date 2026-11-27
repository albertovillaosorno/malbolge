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
//   - Shared private successful-byte proof checks for guarded C fixtures.
// - Must-Not:
//   - Treat the private typed trace as signed EOF or guest execution proof.
// - Allows:
//   - Inputs: pinned C source, normalized Clang JSON and checked mutations.
//   - Outputs: exact private effects or explicit private and public refusals.
//   - Side effects: none.
// - Split-When:
//   - The dynamic branch compiler replaces the successful-byte projection.
// - Merge-When:
//   - A shared source proof regression harness subsumes these fixtures.
// - Summary:
//   - Check source guard semantics independently of public EOF refusal.

use std::iter::{once, repeat_n};

use serde_json::Value;

use super::super::typed::{Instruction, Terminator, ValueId, canonical_module};
use super::super::{
    FrontendGuestMode, FrontendJsonError, canonical_guest_typed_ir_with_source,
};
use super::canonical_source_byte_echo;

pub(super) type FixtureResult = Result<(), String>;

pub(super) fn check_public_refusal(
    json: &[u8],
    source: Option<&[u8]>,
) -> FixtureResult {
    match canonical_guest_typed_ir_with_source(json, source) {
        Err(FrontendJsonError::Unsupported) => Ok(()),
        Err(error) => Err(format!("unexpected public refusal: {error:?}")),
        Ok((_, mode)) => Err(format!("unexpected public admission: {mode:?}")),
    }
}

pub(super) fn check_refusal(json: &[u8], source: &[u8]) -> FixtureResult {
    match canonical_source_byte_echo(json, Some(source)) {
        Err(FrontendJsonError::Unsupported) => {
            check_public_refusal(json, Some(source))
        },
        Err(error) => Err(format!("unexpected private refusal: {error:?}")),
        Ok((_, mode)) => Err(format!("unexpected private admission: {mode:?}")),
    }
}

pub(super) fn check_guarded_trace(
    json: &[u8],
    source: &[u8],
    writes_per_read: usize,
) -> FixtureResult {
    let (wire, mode) = canonical_source_byte_echo(json, Some(source))
        .map_err(|error| format!("private guard proof: {error:?}"))?;
    if mode != FrontendGuestMode::LatestRead {
        return Err(format!("unexpected private guard mode: {mode:?}"));
    }
    let module = canonical_module(&wire)
        .map_err(|error| format!("typed guard proof: {error:?}"))?;
    let [function] = module.functions() else {
        return Err("expected exactly one typed function".to_owned());
    };
    let [block] = function.blocks() else {
        return Err("expected exactly one typed block".to_owned());
    };
    if !block.phis().is_empty()
        || *block.terminator() != (Terminator::Return { value: None })
    {
        return Err("expected one straight-line void return".to_owned());
    }
    let mut trace = Vec::new();
    for entry in block.instructions() {
        if let Instruction::ByteInput { result, .. } = entry.instruction() {
            trace.push((true, *result));
        } else if let Instruction::ByteOutput { value } = entry.instruction() {
            trace.push((false, *value));
        } else {
            return Err("unexpected typed effect".to_owned());
        }
    }
    let expected = (0u32..4)
        .flat_map(|index| {
            let value = ValueId::new(index);
            once((true, value)).chain(repeat_n((false, value), writes_per_read))
        })
        .collect::<Vec<_>>();
    if trace != expected {
        return Err(format!("unexpected guarded byte trace: {trace:?}"));
    }
    // A successful-byte trace is not a proof for signed getchar at EOF.
    check_public_refusal(json, Some(source))
}

pub(super) fn replace_source_token(
    source: &[u8],
    needle: &[u8],
    replacement: &[u8],
) -> Result<Vec<u8>, String> {
    if needle.is_empty()
        || needle.len() != replacement.len()
        || needle == replacement
    {
        return Err("invalid source mutation width or value".to_owned());
    }
    let start = source
        .windows(needle.len())
        .position(|part| part == needle)
        .ok_or("missing original source token")?;
    let end = start
        .checked_add(needle.len())
        .ok_or("mutation span overflow")?;
    let mut changed = source.to_vec();
    changed
        .get_mut(start..end)
        .ok_or("missing source mutation span")?
        .copy_from_slice(replacement);
    Ok(changed)
}

pub(super) fn text_field<'value>(
    node: &'value Value,
    field: &str,
) -> Option<&'value str> {
    node.get(field).and_then(Value::as_str)
}

pub(super) fn mutate_node<F>(
    json: &[u8],
    (mut predicate, ordinal): (F, usize),
    field: &str,
    replacement: Value,
) -> Result<Vec<u8>, String>
where
    F: FnMut(&Value) -> bool,
{
    let mut parsed: Value =
        serde_json::from_slice(json).map_err(|error| error.to_string())?;
    let node = parsed
        .get_mut("nodes")
        .and_then(Value::as_array_mut)
        .ok_or("missing fixture nodes")?
        .iter_mut()
        .filter(|node| predicate(node))
        .nth(ordinal)
        .ok_or("missing source-bound mutation node")?;
    let target = node.pointer_mut(field).ok_or("missing mutation field")?;
    if *target == replacement {
        return Err("mutation did not change fixture".to_owned());
    }
    *target = replacement;
    serde_json::to_vec(&parsed).map_err(|error| error.to_string())
}
