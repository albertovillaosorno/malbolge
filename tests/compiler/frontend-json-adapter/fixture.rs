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
//   - Checked mutations and exact typed effects of historical Clang fixtures.
// - Must-Not:
//   - Equate JSON-only admission with original-source authentication.
// - Allows:
//   - Inputs: pinned normalized JSON, explicit node mutations and expectations.
//   - Outputs: exact canonical typed traces or refusal errors.
//   - Side effects: none.
// - Split-When:
//   - Source-backed integration cases need a different fixture contract.
// - Merge-When:
//   - A unified normalized frontend fixture harness owns these assertions.

use malbolge_c_frontend_json_adapter::{
    FrontendGuestMode, FrontendJsonError, canonical_guest_typed_ir, typed,
};
use serde_json::Value;

/// Optional source lines for the constant and output effects.
pub type Lines = (Option<u32>, Option<u32>);

/// Decode a normalized JSON fixture.
///
/// # Errors
/// Returns a diagnostic when the fixture or expectation does not match.
pub fn parse(bytes: &[u8]) -> Result<Value, String> {
    serde_json::from_slice(bytes).map_err(|error| error.to_string())
}

/// Serialize a mutated normalized JSON fixture.
///
/// # Errors
/// Returns a diagnostic when the fixture or expectation does not match.
pub fn serialize(value: &Value) -> Result<Vec<u8>, String> {
    serde_json::to_vec(value).map_err(|error| error.to_string())
}

/// Obtain the mutable normalized node sequence.
///
/// # Errors
/// Returns a diagnostic when the fixture or expectation does not match.
pub fn nodes_mut(value: &mut Value) -> Result<&mut Vec<Value>, String> {
    value
        .get_mut("nodes")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| "missing normalized nodes".to_owned())
}

/// Change a node field and verify the mutation is not a no-op.
///
/// # Errors
/// Returns a diagnostic when the fixture or expectation does not match.
pub fn set_field(
    value: &mut Value,
    index: usize,
    key: &str,
    replacement: Value,
) -> Result<(), String> {
    let node = nodes_mut(value)?
        .get_mut(index)
        .and_then(Value::as_object_mut)
        .ok_or("missing normalized node")?;
    // Some negative controls intentionally add forbidden metadata.
    if node.get(key) == Some(&replacement) {
        return Err(format!("unchanged node {index} field {key}"));
    }
    let _old = node.insert(key.to_owned(), replacement);
    Ok(())
}

/// Require the JSON-only adapter to refuse the fixture.
///
/// # Errors
/// Returns a diagnostic when the fixture or expectation does not match.
pub fn refuse(value: &Value) -> Result<(), String> {
    match canonical_guest_typed_ir(&serialize(value)?) {
        Err(FrontendJsonError::Unsupported) => Ok(()),
        Err(error) => Err(format!("unexpected refusal: {error:?}")),
        Ok((_, mode)) => Err(format!("unexpected projection: {mode:?}")),
    }
}

/// Require the expected mode, source identity, and typed round trip.
///
/// # Errors
/// Returns a diagnostic when the fixture or expectation does not match.
pub fn project(
    json: &[u8],
    (expected_mode, expected_id): (FrontendGuestMode, &str),
) -> Result<typed::Module, String> {
    let (wire, mode) = canonical_guest_typed_ir(json)
        .map_err(|error| format!("normalized projection: {error:?}"))?;
    if mode != expected_mode {
        return Err(format!("mode {mode:?}, expected {expected_mode:?}"));
    }
    let module = typed::canonical_module(&wire)
        .map_err(|error| format!("typed admission: {error:?}"))?;
    if module.source_id() != expected_id
        || typed::canonical_bytes(&module) != Ok(wire)
    {
        return Err("incorrect source identity or typed round trip".to_owned());
    }
    Ok(module)
}

/// Require one straight-line function with a void return.
///
/// # Errors
/// Returns a diagnostic when the fixture or expectation does not match.
pub fn instructions(
    module: &typed::Module,
) -> Result<&[typed::LocatedInstruction], String> {
    let [function] = module.functions() else {
        return Err("expected exactly one function".to_owned());
    };
    let [block] = function.blocks() else {
        return Err("expected exactly one block".to_owned());
    };
    if !block.phis().is_empty()
        || *block.terminator() != (typed::Terminator::Return { value: None })
    {
        return Err("expected straight-line void return".to_owned());
    }
    Ok(block.instructions())
}

/// Check the exact byte constant, type, SSA index, and optional line.
///
/// # Errors
/// Returns a diagnostic when the fixture or expectation does not match.
pub fn check_constant(
    instruction: &typed::LocatedInstruction,
    (index, byte): (usize, u8),
    line: Option<u32>,
) -> Result<(), String> {
    if !matches!(
        instruction.instruction(),
        typed::Instruction::ConstantInteger { constant, result, type_id }
            if constant.bit_width() == 8 && constant.little_endian() == [byte]
                && usize::try_from(result.value()) == Ok(index)
                && type_id.value() == 0
    ) || line
        .is_some_and(|expected| instruction.span().begin().line() != expected)
    {
        return Err(format!("incorrect byte constant at SSA {index}"));
    }
    Ok(())
}

/// Check the exact output SSA index and optional line.
///
/// # Errors
/// Returns a diagnostic when the fixture or expectation does not match.
pub fn check_output(
    instruction: &typed::LocatedInstruction,
    index: usize,
    line: Option<u32>,
) -> Result<(), String> {
    if !matches!(
        instruction.instruction(),
        typed::Instruction::ByteOutput { value }
            if usize::try_from(value.value()) == Ok(index)
    ) || line
        .is_some_and(|expected| instruction.span().begin().line() != expected)
    {
        return Err(format!("incorrect byte output at SSA {index}"));
    }
    Ok(())
}

/// Check an ordered byte-constant and output pair.
///
/// # Errors
/// Returns a diagnostic when the fixture or expectation does not match.
pub fn check_pair(
    instructions: &[typed::LocatedInstruction; 2],
    expected: (usize, u8),
    (constant_line, output_line): Lines,
) -> Result<(), String> {
    let [constant, output] = instructions;
    check_constant(constant, expected, constant_line)?;
    check_output(output, expected.0, output_line)
}

/// Check a module with exactly one byte-constant and output pair.
///
/// # Errors
/// Returns a diagnostic when the fixture or expectation does not match.
pub fn check_single(
    module: &typed::Module,
    byte: u8,
    lines: Lines,
) -> Result<(), String> {
    let pair: &[typed::LocatedInstruction; 2] = instructions(module)?
        .try_into()
        .map_err(|_error| "expected exactly one byte constant and output")?;
    check_pair(pair, (0, byte), lines)
}
