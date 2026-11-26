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
//   - Pinned Clang local-initializer source-use and SSA admission regression.
// - Must-Not:
//   - Infer guest behavior from host output or overlook mutations/aliasing.
// - Allows:
//   - Inputs: native frontend golden and deliberately changed node records.
//   - Outputs: canonical MCTI, precise guest mode, or explicit rejection.
//   - Side effects: none.
// - Split-When:
//   - General local-state tests cover this source-backed projection.
// - Merge-When:
//   - Full C compiler SSA lowering owns the local-reference matrix.
// - Summary:
//   - Proves a referenced local is not merely an ignored declaration.
// - Description:
//   - Real VM execution is separately verified by the Python process test.
// - Usage:
//   - cargo test -p malbolge-c-frontend-json-adapter --test
//     normalized_local_output
// - Defaults:
//   - Extra source effects and unsupported state cannot publish MCTI.

//! Re-admit pinned Clang local initialization and ordered assignment ASTs.

#[path = "../../../../tests/compiler/frontend-json-adapter/fixture.rs"]
/// Checked normalized fixtures for this integration-test executable.
pub mod normalized_fixture;

use malbolge as _;
use malbolge_c_frontend_json_adapter::FrontendGuestMode;
use normalized_fixture::{
    Lines, check_single, nodes_mut, parse, project, refuse, serialize,
    set_field,
};
use serde as _;
use serde_json::{Value, json};

const PINNED: &[u8] = include_bytes!(
    "../../../../tests/compiler/c-frontend/golden/local_initialized_output.json"
);
const REASSIGNED: &[u8] = include_bytes!(
    "../../../../tests/compiler/c-frontend/golden/local_reassigned_output.json"
);
const ARITHMETIC: &[u8] = include_bytes!(
    "../../../../tests/compiler/c-frontend/golden/local_arithmetic_output.json"
);
const MULTI_LOCAL: &[u8] = include_bytes!(
    "../../../../tests/compiler/c-frontend/golden/local_multi_output.json"
);
const CONDITIONAL: &[u8] = include_bytes!(
    "../../../../tests/compiler/c-frontend/golden/local_conditional_output.json"
);
const CONDITIONAL_ELSE: &[u8] = include_bytes!(concat!(
    "../../../../tests/compiler/c-frontend/golden/",
    "local_conditional_else_output.json"
));
const EXPRESSION_OUTPUT: &[u8] = include_bytes!(
    "../../../../tests/compiler/c-frontend/golden/local_expression_output.json"
);
const MASKED_SUM: &[u8] = include_bytes!(
    "../../../../tests/compiler/c-frontend/golden/local_masked_sum_output.json"
);

fn refuse_mutations(
    original: &Value,
    mutations: impl IntoIterator<Item = (usize, &'static str, Value)>,
) -> Result<(), String> {
    for (index, key, replacement) in mutations {
        let mut changed = original.clone();
        set_field(&mut changed, index, key, replacement)?;
        refuse(&changed)
            .map_err(|error| format!("node {index} field {key}: {error}"))?;
    }
    Ok(())
}

fn check_local(
    json: &[u8],
    (mode, source_id): (FrontendGuestMode, &str),
    byte: u8,
    lines: Lines,
) -> Result<(), String> {
    let module = project(json, (mode, source_id))?;
    check_single(&module, byte, lines)
}

fn set_literal(
    value: &mut Value,
    index: usize,
    spelling: &str,
) -> Result<(), String> {
    set_field(value, index, "constant_integer", json!(spelling))?;
    set_field(value, index, "literal", json!(spelling))
}

#[test]
fn automatic_local_is_typed() -> Result<(), String> {
    check_local(
        PINNED,
        (
            FrontendGuestMode::SeededByteLiteral,
            "tests/local-initialized-output-v1",
        ),
        65,
        (Some(35), Some(36)),
    )
}

#[test]
fn ordered_dead_stores_leave_the_last_clang_definition() -> Result<(), String> {
    check_local(
        REASSIGNED,
        (
            FrontendGuestMode::SeededByteLiteral,
            "tests/local-reassigned-output-v1",
        ),
        65,
        (Some(37), Some(38)),
    )
}

#[test]
fn prior_local_value_drives_checked_arithmetic() -> Result<(), String> {
    check_local(
        ARITHMETIC,
        (
            FrontendGuestMode::SeededByteLiteral,
            "tests/local-arithmetic-output-v1",
        ),
        65,
        (Some(38), Some(39)),
    )
}

#[test]
fn arithmetic_mutations_reject_foreign_reads_and_unsupported_effects()
-> Result<(), String> {
    let original = parse(ARITHMETIC)?;
    refuse_mutations(&original, [
        (7, "operation", json!("*")),
        (7, "type", json!("i32")),
        (8, "operation", json!("integral-cast")),
        (8, "parent", json!(6u32)),
        (9, "reference", json!("other@1175")),
        (9, "type", json!("i32")),
        (10, "constant_integer", json!("256")),
        (10, "literal", json!("7")),
        (13, "operation", json!("&")),
        (15, "reference", json!("other@1175")),
        (19, "operation", json!("*")),
        (21, "reference", json!("other@1175")),
        (22, "constant_integer", json!("-6")),
    ])?;
    // The admitted byte domain excludes C arithmetic above 255 or wrapping
    // unsigned subtraction.
    let mut overflow = original.clone();
    set_literal(&mut overflow, 4, "250")?;
    refuse(&overflow)?;
    let mut underflow = original.clone();
    set_literal(&mut underflow, 22, "72")?;
    refuse(&underflow)?;
    // A valid operand changes the computed SSA value.
    let mut changed = original;
    set_literal(&mut changed, 10, "9")?;
    check_local(
        &serialize(&changed)?,
        (
            FrontendGuestMode::SeededByteLiteral,
            "tests/local-arithmetic-output-v1",
        ),
        64,
        (None, None),
    )
}

#[test]
fn reassignment_mutations_are_not_discarded_or_forged() -> Result<(), String> {
    let original = parse(REASSIGNED)?;
    refuse_mutations(&original, [
        (5, "operation", json!("+=")),
        (5, "type", json!("i32")),
        (5, "reference", json!("value@1184")),
        (5, "parent", json!(4u32)),
        (6, "reference", json!("other@1152")),
        (6, "type", json!("i32")),
        (7, "constant_integer", json!("256")),
        (7, "literal", json!("77")),
        (8, "operation", json!("-")),
        (9, "reference", json!("other@1152")),
        (10, "constant_integer", json!("-1")),
        (10, "name", json!("unexpected")),
        (16, "reference", json!("wrong@1152")),
    ])?;
    let mut extra = original.clone();
    let nodes = nodes_mut(&mut extra)?;
    let span = nodes
        .get(11)
        .and_then(|node| node.get("span"))
        .ok_or("missing assignment span")?
        .clone();
    nodes.push(
        json!({"id":18u32,"parent":2u32,"kind":"if-statement","span":span}),
    );
    refuse(&extra)?;
    // Replacing the final write changes the live value, not the initializer.
    let mut changed = original;
    set_literal(&mut changed, 10, "0")?;
    check_local(
        &serialize(&changed)?,
        (
            FrontendGuestMode::InitialZeroOutput,
            "tests/local-reassigned-output-v1",
        ),
        0,
        (None, None),
    )
}

#[test]
fn zero_initializer_remains_a_guest_zero_output() -> Result<(), String> {
    let mut input = parse(PINNED)?;
    set_literal(&mut input, 4, "0")?;
    check_local(
        &serialize(&input)?,
        (
            FrontendGuestMode::InitialZeroOutput,
            "tests/local-initialized-output-v1",
        ),
        0,
        (None, None),
    )
}

#[test]
fn changed_local_or_undeclared_effects_fail_closed() -> Result<(), String> {
    let original = parse(PINNED)?;
    refuse_mutations(&original, [
        (3, "storage_duration", json!("static")),
        (3, "storage_duration", json!("thread")),
        (3, "type", json!("i32")),
        (3, "reference", json!("other@1152")),
        (3, "reference", Value::Null),
        (3, "name", json!("other")),
        (4, "constant_integer", json!("256")),
        (4, "literal", json!("77")),
        (4, "constant_integer", json!("4294967295")),
        (4, "constant_integer", json!("-1")),
        (5, "reference", json!("external:puts")),
        (5, "definition", json!("definition")),
        (8, "operation", json!("lvalue-to-rvalue")),
        (9, "operation", json!("integral-cast")),
        (10, "reference", json!("other@1152")),
        (10, "reference", json!("value@999")),
        (10, "type", json!("i32")),
    ])?;
    for kind in ["binary-expression", "for-statement", "if-statement"] {
        let mut changed = original.clone();
        set_field(&mut changed, 2, "kind", json!(kind))?;
        refuse(&changed)?;
    }
    let mut extra = original;
    let nodes = nodes_mut(&mut extra)?;
    let span = nodes
        .get(5)
        .and_then(|node| node.get("span"))
        .ok_or("missing declaration span")?
        .clone();
    let additional = json!({
        "id": 12u32, "parent": 2u32, "kind": "binary-expression",
        "span": span, "operation": "="
    });
    nodes.push(additional);
    refuse(&extra)
}

#[test]
fn multiple_local_definitions_drive_guest_byte() -> Result<(), String> {
    check_local(
        MULTI_LOCAL,
        (
            FrontendGuestMode::SeededByteLiteral,
            "tests/local-multi-output-v1",
        ),
        65,
        (Some(39), None),
    )
}

#[test]
fn multi_local_foreign_symbols_and_extra_effects_fail_closed()
-> Result<(), String> {
    let mut original = parse(MULTI_LOCAL)?;
    refuse_mutations(&original, [
        (12, "reference", json!("b@999")),
        (14, "reference", json!("a@999")),
        (13, "operation", json!("integral-cast")),
        (10, "operation", json!(">>")),
        (9, "storage_duration", json!("static")),
        (22, "reference", json!("a@999")),
        (27, "reference", json!("external:puts")),
    ])?;
    set_field(&mut original, 15, "kind", json!("if-statement"))?;
    refuse(&original)
}

#[test]
fn exact_conditional_branches_select_normalized_ssa_values()
-> Result<(), String> {
    for (source, id, definition_line) in [
        (CONDITIONAL, "tests/local-conditional-output-v1", 39u32),
        (
            CONDITIONAL_ELSE,
            "tests/local-conditional-else-output-v1",
            41,
        ),
    ] {
        check_local(
            source,
            (FrontendGuestMode::SeededByteLiteral, id),
            65,
            (Some(definition_line), None),
        )?;
    }
    Ok(())
}

#[test]
fn conditional_foreign_reads_metadata_and_unproven_branches_reject()
-> Result<(), String> {
    let mut original = parse(CONDITIONAL)?;
    refuse_mutations(&original, [
        (15, "kind", json!("for-statement")),
        (16, "operation", json!("&&")),
        (17, "type", json!("i32")),
        (18, "operation", json!("||")),
        (20, "reference", json!("a@999")),
        (22, "type", json!("i32")),
        (23, "reference", json!("result@1194")),
        (24, "parent", json!(2u32)),
        (26, "operation", json!("&&")),
        (30, "kind", json!("call-expression")),
        (33, "operation", json!("&&")),
        (36, "reference", json!("result@999")),
    ])?;
    let nodes = nodes_mut(&mut original)?;
    if nodes.get(30).is_none() {
        return Err("missing conditional branch node".to_owned());
    }
    let _removed = nodes.remove(30);
    refuse(&original)
}

#[test]
fn conditional_expression_argument_preserves_byte() -> Result<(), String> {
    check_local(
        EXPRESSION_OUTPUT,
        (
            FrontendGuestMode::SeededByteLiteral,
            "tests/local-expression-output-v1",
        ),
        65,
        (Some(43), None),
    )
}

#[test]
fn expression_argument_mutations_fail_closed() -> Result<(), String> {
    let mut original = parse(EXPRESSION_OUTPUT)?;
    refuse_mutations(&original, [
        (40, "operation", json!("lvalue-to-rvalue")),
        (41, "parent", json!(38u32)),
        (41, "type", json!("i32")),
        (42, "operation", json!("+=")),
        (42, "type", json!("i32")),
        (43, "operation", json!("integral-cast")),
        (44, "reference", json!("other@1208")),
        (45, "constant_integer", json!("256")),
        (45, "literal", json!("77")),
    ])?;
    let nodes = nodes_mut(&mut original)?;
    let span = nodes
        .get(37)
        .and_then(|node| node.get("span"))
        .ok_or("missing expression call span")?
        .clone();
    nodes.push(
        json!({"id":47u32,"parent":2u32,"kind":"call-expression","span":span,
        "reference":"external:putchar","type":"i32"}),
    );
    refuse(&original)
}

#[test]
fn masked_wide_unsigned_sum_preserves_guest_byte() -> Result<(), String> {
    check_local(
        MASKED_SUM,
        (
            FrontendGuestMode::SeededByteLiteral,
            "tests/local-masked-sum-output-v1",
        ),
        65,
        (Some(41), None),
    )
}

#[test]
fn masked_sum_operator_and_parenthesis_mutations_reject() -> Result<(), String>
{
    refuse_mutations(&parse(MASKED_SUM)?, [
        (10, "operation", json!("+")),
        (11, "parent", json!(10u32)),
        (11, "type", json!("i32")),
        (12, "operation", json!(">>")),
        (12, "parent", json!(10u32)),
        (17, "constant_integer", json!("256")),
        (19, "operation", json!("&&")),
    ])
}
