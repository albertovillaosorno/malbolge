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
//   - Exact signed unary putchar source admission and guest byte evidence.
// - Must-Not:
//   - Infer unchecked arithmetic or substitute host output for guest effects.
// - Allows:
//   - Inputs: pinned-Clang unary expression preorder with checked i32 values.
//   - Outputs: canonical typed IR, source spans, guest stdout or rejection.
//   - Side effects: one bounded normative VM run per positive fixture.
// - Split-When:
//   - General expression lowering replaces the exact unary literal admission.
// - Merge-When:
//   - A single source-C regression covers identical guarded behavior.
// - Summary:
//   - A unary C sign remains source-proven across byte output lowering.
// - Description:
//   - Signed negatives use C's putchar low-byte conversion, not host printing.
// - Usage:
//   - cargo test -p malbolge-c-frontend-json-adapter --test
//     normalized_unary_output
// - Defaults:
//   - Pinned Clang source-to-guest execution is separately covered in Python.
//
//! Strict signed unary C literal admission with actual guest execution.

#[path = "../../typed-echo-adapter/composition/lib.rs"]
pub mod adapter;

use std::fmt::Debug;

use malbolge::{ProfileMachine, RunOutcome, target_profile};
use malbolge_c_frontend_json_adapter::{
    FrontendGuestMode, canonical_guest_typed_ir, typed,
};
use serde as _;
use serde_json::{Value, json};

fn span(begin: u32, end: u32) -> Value {
    json!({"begin":{"byte":begin,"line":2,"column":begin.saturating_sub(18)},
           "end":{"byte":end,"line":2,"column":end.saturating_sub(18)}})
}

// Exact one-call node shapes observed with pinned Clang 22.1.8 for
// `#include <stdio.h>\nvoid emit(void) { putchar(+65); }\n` and `-1`.
fn operand_end(digits: &str) -> Result<u32, String> {
    let length =
        u32::try_from(digits.len()).map_err(|error| error.to_string())?;
    46u32
        .checked_add(length)
        .ok_or_else(|| String::from("operand span overflow"))
}

fn input(sign: &str, digits: &str) -> Result<Value, String> {
    let operand_end = operand_end(digits)?;
    let call_end = operand_end.checked_add(1).ok_or("call span overflow")?;
    let body_end = call_end.checked_add(3).ok_or("body span overflow")?;
    let value = if sign == "-" && digits != "0" {
        format!("-{digits}")
    } else {
        String::from(digits)
    };
    Ok(json!({
        "schema_version": 1,
        "artifact_id": "malbolge-c-frontend-v1",
        "clang": {"version":"22.1.8", "target":"wasm32-unknown-unknown",
                  "language":"c23"},
        "profile": {"abi_id":"malbolge-c32-v1",
                    "target_profile":"malbolge-2026"},
        "source": {"id":"unary.c", "sha256":
            "a89c18405bc20022ede681f378721e9ba71298fd250b2841417bfe1a01a43009"},
        "nodes": [
            {"id":1,"parent":0,"kind":"function-declaration",
             "span":span(19,body_end),
             "name":"emit","type":"fn()->void","definition":"definition",
             "inline_specified":false,"linkage":"external",
             "storage_class":"none"},
            {"id":2,"parent":1,"kind":"compound-statement",
             "span":span(35,body_end)},
            {"id":3,"parent":2,"kind":"call-expression",
             "span":span(37,call_end),
             "type":"i32",
             "reference":"external:putchar"},
            {"id":4,"parent":3,"kind":"cast-expression","span":span(37,44),
             "type":"ptr(fn(i32)->i32)","operation":"function-to-pointer"},
            {"id":5,"parent":4,"kind":"declaration-reference-expression",
             "span":span(37,44),"type":"fn(i32)->i32",
             "reference":"external:putchar"},
            {"id":6,"parent":3,"kind":"unary-expression",
             "span":span(45,operand_end),
             "type":"i32","operation":sign,"constant_integer":value},
            {"id":7,"parent":6,"kind":"integer-literal",
             "span":span(46,operand_end),
             "type":"i32","constant_integer":digits,"literal":digits}
        ]
    }))
}

fn encode(value: &Value) -> Result<Vec<u8>, String> {
    serde_json::to_vec(value).map_err(|error| error.to_string())
}

fn check_eq<T>(observed: &T, expected: &T, label: &str) -> Result<(), String>
where
    T: Debug + PartialEq,
{
    if observed == expected {
        Ok(())
    } else {
        Err(format!(
            "{label}: actual {observed:?}, expected {expected:?}"
        ))
    }
}

fn require(condition: bool, label: &str) -> Result<(), String> {
    if condition {
        Ok(())
    } else {
        Err(label.to_owned())
    }
}

fn check_unary_constant(
    instructions: &[typed::LocatedInstruction],
    digits: &str,
    expected: u8,
) -> Result<(), String> {
    let first = instructions
        .first()
        .ok_or("missing first unary instruction")?;
    check_eq(&first.span().begin().byte(), &45, "unary operand start")?;
    check_eq(
        &first.span().end().byte(),
        &operand_end(digits)?,
        "unary operand end",
    )?;
    require(
        matches!(
            first.instruction(),
            typed::Instruction::ConstantInteger { constant, .. }
                if constant.bit_width() == 8
                    && constant.little_endian() == [expected]
        ),
        "unary byte constant",
    )
}

fn reject(artifact: &Value, label: &str) -> Result<(), String> {
    require(canonical_guest_typed_ir(&encode(artifact)?).is_err(), label)
}

fn replace_node_field(
    artifact: &mut Value,
    position: usize,
    field: &str,
    replacement: Value,
) -> Result<(), String> {
    let node = artifact
        .get_mut("nodes")
        .and_then(Value::as_array_mut)
        .and_then(|nodes| nodes.get_mut(position))
        .and_then(Value::as_object_mut)
        .ok_or("missing normalized unary node")?;
    let _prior = node.insert(field.to_owned(), replacement);
    Ok(())
}

fn replace_pointer(
    artifact: &mut Value,
    pointer: &str,
    replacement: Value,
) -> Result<(), String> {
    let target = artifact
        .pointer_mut(pointer)
        .ok_or_else(|| format!("missing unary fixture at {pointer}"))?;
    *target = replacement;
    Ok(())
}

#[test]
fn unary_plus_a_reaches_real_malbolge_and_negative_one_preserves_signed_byte()
-> Result<(), String> {
    let profile = target_profile("malbolge-2026")
        .ok_or("missing current target profile")?;
    for (sign, digits, expected) in [("+", "65", 65u8), ("-", "1", 255)] {
        let artifact = input(sign, digits)?;
        let (wire, mode) = canonical_guest_typed_ir(&encode(&artifact)?)
            .map_err(|error| {
                format!("{sign}{digits} frontend failed: {error:?}")
            })?;
        check_eq(
            &mode,
            &FrontendGuestMode::SeededByteLiteral,
            "seeded byte mode",
        )?;
        let module = typed::canonical_module(&wire)
            .map_err(|error| format!("canonical typed IR: {error:?}"))?;
        let instructions = module
            .functions()
            .first()
            .and_then(|function| function.blocks().first())
            .ok_or("missing compiled instruction block")?
            .instructions();
        check_unary_constant(instructions, digits, expected)?;
        if expected == 65 {
            let compiled =
                adapter::compile_canonical_typed_rotated_byte_literal(
                    &wire, profile,
                )
                .map_err(|error| format!("guest A compilation: {error:?}"))?;
            let mut vm = ProfileMachine::from_source(
                profile,
                compiled.layout().source(),
                Vec::new(),
            )
            .map_err(|error| format!("guest A load: {error:?}"))?;
            require(
                matches!(
                    vm.run(compiled.layout().executed_code_positions().len()),
                    Ok(RunOutcome::Terminated { .. })
                ),
                "guest A termination",
            )?;
            require(vm.output() == [65u8], "guest A output")?;
        }
    }
    Ok(())
}

#[test]
fn signed_unary_zero_preserves_guest_zero_output() -> Result<(), String> {
    let profile = target_profile("malbolge-2026")
        .ok_or("missing current target profile")?;
    for sign in ["+", "-"] {
        let (wire, mode) =
            canonical_guest_typed_ir(&encode(&input(sign, "0")?)?)
                .map_err(|error| format!("{sign}0 frontend: {error:?}"))?;
        check_eq(
            &mode,
            &FrontendGuestMode::InitialZeroOutput,
            "initial zero mode",
        )?;
        let compiled = adapter::compile_canonical_typed_initial_zero_outputs(
            &wire, profile,
        )
        .map_err(|error| format!("{sign}0 compiler: {error:?}"))?;
        let mut vm = ProfileMachine::from_source(
            profile,
            compiled.layout().source(),
            Vec::new(),
        )
        .map_err(|error| format!("{sign}0 VM: {error:?}"))?;
        require(
            matches!(vm.run(2), Ok(RunOutcome::Terminated { steps: 2, .. })),
            "signed zero termination",
        )?;
        require(vm.output() == [0u8], "signed zero output")?;
    }
    Ok(())
}

#[test]
fn unary_metadata_mutations_reject_before_guest_effects() -> Result<(), String>
{
    for (field, replacement) in [
        ("operation", json!("~")),
        ("type", json!("u32")),
        ("constant_integer", json!("66")),
        ("literal", json!("1")),
        ("reference", json!("external:other")),
    ] {
        let mut artifact = input("+", "65")?;
        replace_node_field(&mut artifact, 5, field, replacement)?;
        reject(&artifact, field)?;
    }
    let mut forged = input("-", "1")?;
    replace_pointer(&mut forged, "/nodes/5/span/begin/byte", json!(46u32))?;
    reject(&forged, "forged unary span")?;
    forged = input("-", "1")?;
    replace_pointer(&mut forged, "/nodes/6/parent", json!(3u32))?;
    reject(&forged, "forged unary parent")?;
    forged = input("-", "2147483648")?;
    replace_pointer(&mut forged, "/nodes/6/type", json!("i64"))?;
    reject(&forged, "forged overflowing unary operand")?;
    Ok(())
}
