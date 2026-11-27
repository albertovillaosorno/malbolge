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
//   - Pinned Clang bounded-loop state and AST rejection regression.
// - Must-Not:
//   - Assert dynamic guest loops from folded output or trust mutated ASTs.
// - Allows:
//   - Inputs: source-bound loop AST and controlled JSON mutations.
//   - Outputs: one proven typed byte or typed refusal.
//   - Side effects: none.
// - Split-When:
//   - Guest runtime loop lowering owns source and guest parity.
// - Merge-When:
//   - General loop compilation and verification supersede this projection.
// - Summary:
//   - Exercise lexical local lifetime and loop state carried across iterations.
// - Description:
//   - Reject altered counter, iteration guard, branch and output effects.
// - Usage:
//   - cargo test -p malbolge-c-frontend-json-adapter --test
//     normalized_static_loop_output
// - Defaults:
//   - Source JSON is pinned to the Clang frontend, not inferred from text.

//! Verify a source-proven bounded unsigned C loop through typed byte output.

#[path = "fixture.rs"]
/// Checked normalized fixtures for this integration-test executable.
pub mod normalized_fixture;

use malbolge as _;
use malbolge_c_frontend_json_adapter::{
    FrontendGuestMode, FrontendJsonError, canonical_guest_typed_ir_with_source,
};
use normalized_fixture::{
    check_constant, check_output, check_pair, check_single, instructions,
    nodes_mut, parse, project, refuse, serialize, set_field,
};
use serde as _;
use serde_json::{Value, json};

const LOOP: &[u8] =
    include_bytes!("../c-frontend/golden/local_static_loop_output.json");
const LOOP_OUTPUT: &[u8] =
    include_bytes!("../c-frontend/golden/local_loop_branch_output.json");
const LOOP_DISTINCT: &[u8] =
    include_bytes!("../c-frontend/golden/local_loop_distinct_output.json");
const SHIFT_RECURRENCE: &[u8] =
    include_bytes!("../c-frontend/golden/local_shift_recurrence_output.json");

const UNBRACED_WHILE_FIBONACCI: &[u8] =
    include_bytes!("../c-frontend/golden/local_unbraced_while_fibonacci.json");

// These historical JSON artifacts are deliberately tested at the JSON-only
// projection boundary. The current checked-in C bytes have different digests.
#[test]
fn historical_loop_json_cannot_authenticate_different_source_bytes()
-> Result<(), String> {
    for (json, source) in [
        (
            LOOP,
            include_bytes!("../c-frontend/accepted/local_static_loop_output.c")
                .as_slice(),
        ),
        (
            LOOP_OUTPUT,
            include_bytes!("../c-frontend/accepted/local_loop_branch_output.c")
                .as_slice(),
        ),
        (
            LOOP_DISTINCT,
            include_bytes!(
                "../c-frontend/accepted/local_loop_distinct_output.c"
            )
            .as_slice(),
        ),
        (
            SHIFT_RECURRENCE,
            include_bytes!(
                "../c-frontend/accepted/local_shift_recurrence_output.c"
            )
            .as_slice(),
        ),
        (
            UNBRACED_WHILE_FIBONACCI,
            include_bytes!(
                "../c-frontend/accepted/local_unbraced_while_fibonacci.c"
            )
            .as_slice(),
        ),
    ] {
        if canonical_guest_typed_ir_with_source(json, Some(source))
            != Err(FrontendJsonError::Unsupported)
        {
            return Err(
                "historical JSON unexpectedly authenticated current source"
                    .to_owned(),
            );
        }
    }
    Ok(())
}

fn refuse_mutations(
    original: &Value,
    mutations: impl IntoIterator<Item = (usize, &'static str, Value)>,
    one_based: bool,
) -> Result<(), String> {
    for (id, key, replacement) in mutations {
        let index = if one_based {
            id.checked_sub(1).ok_or("invalid node ID")?
        } else {
            id
        };
        let mut changed = original.clone();
        set_field(&mut changed, index, key, replacement)?;
        refuse(&changed)
            .map_err(|error| format!("node {id} field {key}: {error}"))?;
    }
    Ok(())
}

#[test]
fn unbraced_while_updates_local_parity_before_twelve_selected_effects()
-> Result<(), String> {
    let module = project(
        UNBRACED_WHILE_FIBONACCI,
        (
            FrontendGuestMode::DistinctLiteralTwelve,
            "tests/unbraced-while-fibonacci-v1",
        ),
    )?;
    let expected = [
        0x02u8, 0x19, 0x1f, 0x08, 0x17, 0x0f, 0x02, 0x0d, 0x03, 0x10, 0x13,
        0x03,
    ];
    let (pairs, remainder) = instructions(&module)?.as_chunks::<2>();
    if pairs.len() != expected.len() || !remainder.is_empty() {
        return Err("expected exactly twelve constant/output pairs".to_owned());
    }
    for (index, (pair, byte)) in pairs.iter().zip(expected).enumerate() {
        check_pair(pair, (index, byte), (None, None))?;
    }
    Ok(())
}

#[test]
fn unbraced_while_rejects_forged_source_steps() -> Result<(), String> {
    refuse_mutations(
        &parse(UNBRACED_WHILE_FIBONACCI)?,
        [
            (42, "parent", json!(19u32)),
            (43, "reference", json!("foreign@0")),
            (33, "kind", json!("do-statement")),
        ],
        true,
    )
}

#[test]
fn selected_loop_output_calls_preserve_twelve_real_effects()
-> Result<(), String> {
    let module = project(
        LOOP_OUTPUT,
        (
            FrontendGuestMode::InitialZeroOutput,
            "tests/local-loop-branch-output-v1",
        ),
    )?;
    let [constant, outputs @ ..] = instructions(&module)? else {
        return Err("expected one initial byte and outputs".to_owned());
    };
    check_constant(constant, (0, 0), None)?;
    // Independently computed next values: 2, 3, 5, 8, 13, 21,
    // 34, 55, 89, 144, 233, 121. Only four select the even arm.
    let lines = [40u32, 42, 42, 40, 42, 42, 40, 42, 42, 40, 42, 42];
    if outputs.len() != lines.len() {
        return Err("incorrect selected effect count".to_owned());
    }
    for (output, line) in outputs.iter().zip(lines) {
        check_output(output, 0, Some(line))?;
    }
    Ok(())
}

fn check_distinct(json: &[u8], expected: [u8; 2]) -> Result<(), String> {
    let module = project(
        json,
        (
            FrontendGuestMode::DistinctLiteralPair,
            "tests/local-loop-distinct-output-v1",
        ),
    )?;
    let (pairs, remainder) = instructions(&module)?.as_chunks::<2>();
    if pairs.len() != expected.len() || !remainder.is_empty() {
        return Err("expected two independent constant/output pairs".to_owned());
    }
    for (index, (pair, (byte, line))) in pairs
        .iter()
        .zip(expected.into_iter().zip([40u32, 42]))
        .enumerate()
    {
        check_pair(pair, (index, byte), (Some(line), Some(line)))?;
    }
    Ok(())
}

#[test]
fn different_source_derived_loop_outputs_keep_distinct_ssa_and_spans()
-> Result<(), String> {
    check_distinct(LOOP_DISTINCT, [81, 46])
}

#[test]
fn equal_branch_values_still_keep_two_distinct_ssa_effects()
-> Result<(), String> {
    // Two same-width JSON literal substitutions retain pinned Clang ancestry.
    // The independent C pipeline separately checks source SHA and VM parity.
    let mut modified = parse(LOOP_DISTINCT)?;
    for (index, value) in [(46usize, "58"), (56, "59")] {
        set_field(&mut modified, index, "literal", json!(value))?;
        set_field(&mut modified, index, "constant_integer", json!(value))?;
    }
    check_distinct(&serialize(&modified)?, [0x38, 0x38])
}

#[test]
fn distinct_loop_output_must_prove_both_branches_and_all_symbols()
-> Result<(), String> {
    refuse_mutations(
        &parse(LOOP_DISTINCT)?,
        [
            (16, "constant_integer", json!("13")),
            (31, "operation", json!("&&")),
            (39, "reference", json!("external:puts")),
            (44, "operation", json!(">>")),
            (46, "reference", json!("b@1161")),
            (47, "literal", json!("84")),
            (49, "reference", json!("external:puts")),
            (54, "operation", json!(">>")),
            (56, "reference", json!("foreign@0")),
            (57, "literal", json!("46")),
        ],
        true,
    )
}

#[test]
fn unsafe_or_nonzero_loop_effects_refuse_promotion() -> Result<(), String> {
    let mut original = parse(LOOP_OUTPUT)?;
    refuse_mutations(
        &original,
        [
            (31, "operation", json!("&&")),
            (39, "reference", json!("external:puts")),
            (44, "operation", json!(">>")),
            (50, "reference", json!("external:puts")),
            (55, "operation", json!("+")),
            (16, "constant_integer", json!("13")),
        ],
        true,
    )?;
    // Both selected and unselected arms must be checked in full.
    set_field(&mut original, 49, "reference", json!("external:puts"))?;
    refuse(&original)
}

#[test]
fn bounded_loop_yields_one_normalized_guest_byte() -> Result<(), String> {
    let module = project(
        LOOP,
        (
            FrontendGuestMode::SeededByteLiteral,
            "tests/local-static-loop-output-v1",
        ),
    )?;
    check_single(&module, 65, (Some(47), None))
}

#[test]
fn changed_loop_counter_control_and_effects_reject() -> Result<(), String> {
    let mut original = parse(LOOP)?;
    refuse_mutations(
        &original,
        [
            (8, "kind", json!("while-statement")),
            (12, "operation", json!("<=")),
            (14, "reference", json!("b@72")),
            (15, "constant_integer", json!("13")),
            (16, "operation", json!("--")),
            (17, "reference", json!("a@51")),
            (18, "kind", json!("call-expression")),
            (20, "reference", json!("a@51")),
            (30, "operation", json!("&&")),
            (51, "operation", json!("+=")),
            (55, "operation", json!(">>")),
        ],
        false,
    )?;
    // An extra output inside the loop cannot be dropped as a dead effect.
    let nodes = nodes_mut(&mut original)?;
    let span = nodes
        .get(51)
        .and_then(|node| node.get("span"))
        .ok_or("missing original span")?
        .clone();
    if nodes.len() < 52 {
        return Err("missing loop insertion position".to_owned());
    }
    nodes.insert(
        52,
        json!({"id":53u32,"parent":19u32,"kind":"call-expression","span":span,
        "type":"i32","reference":"external:putchar"}),
    );
    // Missing contiguous IDs are also a closed-parse refusal.
    refuse(&original)
}

#[test]
fn unsigned_shift_recurrence_projects_byte() -> Result<(), String> {
    let module = project(
        SHIFT_RECURRENCE,
        (
            FrontendGuestMode::SeededByteLiteral,
            "tests/local-shift-recurrence-v1",
        ),
    )?;
    check_single(&module, 65, (Some(46), None))
}

#[test]
fn unsigned_shift_counts_and_ast_metadata_fail_closed() -> Result<(), String> {
    let original = parse(SHIFT_RECURRENCE)?;
    refuse_mutations(
        &original,
        [
            (24, "operation", json!("<<<")),
            (46, "operation", json!(">>>")),
            (24, "type", json!("i32")),
            (46, "type", json!("i32")),
            (31, "constant_integer", json!("32")),
            (49, "constant_integer", json!("32")),
            (28, "reference", json!("foreign@0")),
            (48, "parent", json!(44u32)),
        ],
        true,
    )?;
    for index in [30usize, 48] {
        let mut changed = original.clone();
        set_field(&mut changed, index, "constant_integer", json!("32"))?;
        set_field(&mut changed, index, "literal", json!("32"))?;
        refuse(&changed).map_err(|error| {
            format!("out-of-width shift at index {index}: {error}")
        })?;
    }
    Ok(())
}
