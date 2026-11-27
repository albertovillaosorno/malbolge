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
//   - Pinned unsigned C loop source-to-typed byte I/O admission evidence.
// - Must-Not:
//   - Trust an unsigned Clang integer annotation without original C bytes.
// - Allows:
//   - Inputs: pinned Clang JSON and same-source byte witnesses.
//   - Outputs: verified four-read/four-write typed trace or explicit refusal.
//   - Side effects: none.
// - Split-When:
//   - Generic source-C for-loop parser subsumes this regression.
// - Merge-When:
//   - Full guest C runtime state/control replaces finite source iteration.
// - Summary:
//   - Prove bounded unsigned iteration preserves live stdin provenance.

use super::super::{FrontendJsonError, canonical_guest_typed_ir_with_source};

const ASSIGNED_STRIDE_JSON: &[u8] = include_bytes!(
    "c-frontend/golden/unsigned_assigned_stride_live_input.json"
);
const ASSIGNED_STRIDE_SOURCE: &[u8] =
    include_bytes!("c-frontend/accepted/unsigned_assigned_stride_live_input.c");
const BYTE_ALGEBRA_DYNAMIC_JSON: &[u8] =
    include_bytes!("c-frontend/golden/unsigned_byte_algebra_dynamic.json");
const BYTE_ALGEBRA_DYNAMIC_SOURCE: &[u8] =
    include_bytes!("c-frontend/rejected/unsigned_byte_algebra_dynamic.c");
const BYTE_ALGEBRA_JSON: &[u8] =
    include_bytes!("c-frontend/golden/unsigned_byte_algebra_live_input.json");
const BYTE_ALGEBRA_SOURCE: &[u8] =
    include_bytes!("c-frontend/accepted/unsigned_byte_algebra_live_input.c");
const CONDITIONAL_JSON: &[u8] =
    include_bytes!("c-frontend/golden/unsigned_conditional_live_input.json");
const CONDITIONAL_SOURCE: &[u8] =
    include_bytes!("c-frontend/accepted/unsigned_conditional_live_input.c");
const EARLY_BREAK_JSON: &[u8] = include_bytes!(
    "c-frontend/golden/unsigned_break_before_wrap_live_input.json"
);
const EARLY_BREAK_SOURCE: &[u8] = include_bytes!(
    "c-frontend/accepted/unsigned_break_before_wrap_live_input.c"
);
const INCLUSIVE_ZERO_BREAK_JSON: &[u8] = include_bytes!(
    "c-frontend/golden/unsigned_inclusive_zero_break_live_input.json"
);
const INCLUSIVE_ZERO_BREAK_SOURCE: &[u8] = include_bytes!(
    "c-frontend/accepted/unsigned_inclusive_zero_break_live_input.c"
);
const JSON: &[u8] =
    include_bytes!("c-frontend/golden/input_unsigned_loop.json");
const MODULAR_OUTPUT_JSON: &[u8] =
    include_bytes!("c-frontend/golden/unsigned_modular_output_live_input.json");
const MODULAR_OUTPUT_SOURCE: &[u8] =
    include_bytes!("c-frontend/accepted/unsigned_modular_output_live_input.c");
const NESTED_ALIAS_JSON: &[u8] =
    include_bytes!("c-frontend/golden/unsigned_nested_alias_live_input.json");
const NESTED_ALIAS_SOURCE: &[u8] =
    include_bytes!("c-frontend/accepted/unsigned_nested_alias_live_input.c");
const NESTED_FRESH_JSON: &[u8] =
    include_bytes!("c-frontend/golden/unsigned_nested_fresh_live_input.json");
const NESTED_FRESH_SOURCE: &[u8] =
    include_bytes!("c-frontend/accepted/unsigned_nested_fresh_live_input.c");
const NESTED_MIXED_JSON: &[u8] =
    include_bytes!("c-frontend/golden/nested_mixed_induction_live_input.json");
const NESTED_MIXED_SOURCE: &[u8] =
    include_bytes!("c-frontend/accepted/nested_mixed_induction_live_input.c");
const NESTED_OUTER_JSON: &[u8] =
    include_bytes!("c-frontend/golden/nested_outer_induction_live_input.json");
const NESTED_OUTER_SOURCE: &[u8] =
    include_bytes!("c-frontend/accepted/nested_outer_induction_live_input.c");
const NESTED_STALE_ALIAS_JSON: &[u8] =
    include_bytes!("c-frontend/golden/unsigned_nested_stale_alias.json");
const NESTED_STALE_ALIAS_SOURCE: &[u8] =
    include_bytes!("c-frontend/rejected/unsigned_nested_stale_alias.c");
const NONMODULAR_OUTPUT_JSON: &[u8] = include_bytes!(
    "c-frontend/golden/unsigned_nonmodular_output_live_input.json"
);
const NONMODULAR_OUTPUT_SOURCE: &[u8] = include_bytes!(
    "c-frontend/rejected/unsigned_nonmodular_output_live_input.c"
);
const OVERFLOWING_OUTPUT_JSON: &[u8] = include_bytes!(
    "c-frontend/golden/unsigned_overflowing_output_live_input.json"
);
const OVERFLOWING_OUTPUT_SOURCE: &[u8] = include_bytes!(
    "c-frontend/rejected/unsigned_overflowing_output_live_input.c"
);
const RADIX_JSON: &[u8] =
    include_bytes!("c-frontend/golden/unsigned_radix_live_input.json");
const RADIX_SOURCE: &[u8] =
    include_bytes!("c-frontend/accepted/unsigned_radix_live_input.c");
const REFLEXIVE_DEAD_LITERAL_JSON: &[u8] = include_bytes!(
    "c-frontend/golden/unsigned_reflexive_dead_literal_live_input.json"
);
const REFLEXIVE_DEAD_LITERAL_SOURCE: &[u8] = include_bytes!(
    "c-frontend/accepted/unsigned_reflexive_dead_literal_live_input.c"
);
const REFLEXIVE_DEAD_PURE_JSON: &[u8] = include_bytes!(
    "c-frontend/golden/unsigned_reflexive_dead_pure_live_input.json"
);
const REFLEXIVE_DEAD_PURE_SOURCE: &[u8] = include_bytes!(
    "c-frontend/accepted/unsigned_reflexive_dead_pure_live_input.c"
);
const REFLEXIVE_DYNAMIC_LITERAL_JSON: &[u8] = include_bytes!(
    "c-frontend/golden/unsigned_reflexive_dynamic_literal_live_input.json"
);
const REFLEXIVE_DYNAMIC_LITERAL_SOURCE: &[u8] = include_bytes!(
    "c-frontend/rejected/unsigned_reflexive_dynamic_literal_live_input.c"
);
const REFLEXIVE_DYNAMIC_PURE_JSON: &[u8] = include_bytes!(
    "c-frontend/golden/unsigned_reflexive_dynamic_pure_live_input.json"
);
const REFLEXIVE_DYNAMIC_PURE_SOURCE: &[u8] = include_bytes!(
    "c-frontend/rejected/unsigned_reflexive_dynamic_pure_live_input.c"
);
const REFLEXIVE_SELECTED_LITERAL_JSON: &[u8] = include_bytes!(
    "c-frontend/golden/unsigned_reflexive_selected_literal_live_input.json"
);
const REFLEXIVE_SELECTED_LITERAL_SOURCE: &[u8] = include_bytes!(
    "c-frontend/rejected/unsigned_reflexive_selected_literal_live_input.c"
);
const REFLEXIVE_SELECTED_PURE_JSON: &[u8] = include_bytes!(
    "c-frontend/golden/unsigned_reflexive_selected_pure_live_input.json"
);
const REFLEXIVE_SELECTED_PURE_SOURCE: &[u8] = include_bytes!(
    "c-frontend/rejected/unsigned_reflexive_selected_pure_live_input.c"
);
const SOURCE: &[u8] =
    include_bytes!("c-frontend/accepted/input_unsigned_loop.c");
const STALE_ALIAS_JSON: &[u8] =
    include_bytes!("c-frontend/golden/unsigned_stale_alias_induction.json");
const STALE_ALIAS_SOURCE: &[u8] =
    include_bytes!("c-frontend/rejected/unsigned_stale_alias_induction.c");
const STRIDE_JSON: &[u8] = include_bytes!(
    "c-frontend/golden/unsigned_stride_conditional_live_input.json"
);
const STRIDE_SOURCE: &[u8] = include_bytes!(
    "c-frontend/accepted/unsigned_stride_conditional_live_input.c"
);
const TRIPLE_CONTROL_JSON: &[u8] =
    include_bytes!("c-frontend/golden/triple_control_live_input.json");
const TRIPLE_CONTROL_SOURCE: &[u8] =
    include_bytes!("c-frontend/accepted/triple_control_live_input.c");
const TRIPLE_INDUCTION_JSON: &[u8] =
    include_bytes!("c-frontend/golden/triple_induction_live_input.json");
const TRIPLE_INDUCTION_SOURCE: &[u8] =
    include_bytes!("c-frontend/accepted/triple_induction_live_input.c");
const UNSIGNED_ALIAS_JSON: &[u8] = include_bytes!(
    "c-frontend/golden/unsigned_alias_induction_live_input.json"
);
const UNSIGNED_ALIAS_SOURCE: &[u8] =
    include_bytes!("c-frontend/accepted/unsigned_alias_induction_live_input.c");
const UNSIGNED_BITWISE_TRUTH_JSON: &[u8] =
    include_bytes!("c-frontend/golden/unsigned_bitwise_truth_live_input.json");
const UNSIGNED_BITWISE_TRUTH_SOURCE: &[u8] =
    include_bytes!("c-frontend/accepted/unsigned_bitwise_truth_live_input.c");
const UNSIGNED_HEX_THRESHOLD_JSON: &[u8] =
    include_bytes!("c-frontend/golden/unsigned_hex_threshold_live_input.json");
const UNSIGNED_HEX_THRESHOLD_SOURCE: &[u8] =
    include_bytes!("c-frontend/accepted/unsigned_hex_threshold_live_input.c");
const UNSIGNED_MODULO_JSON: &[u8] =
    include_bytes!("c-frontend/golden/unsigned_modulo_live_input.json");
const UNSIGNED_MODULO_SOURCE: &[u8] =
    include_bytes!("c-frontend/accepted/unsigned_modulo_live_input.c");
const UNSIGNED_SCALAR_TRUTH_JSON: &[u8] =
    include_bytes!("c-frontend/golden/unsigned_scalar_truth_live_input.json");
const UNSIGNED_SCALAR_TRUTH_SOURCE: &[u8] =
    include_bytes!("c-frontend/accepted/unsigned_scalar_truth_live_input.c");
const UNSIGNED_SKIPPED_DIVISION_JSON: &[u8] = include_bytes!(
    "c-frontend/golden/unsigned_short_circuit_zero_divisor.json"
);
const UNSIGNED_SKIPPED_DIVISION_SOURCE: &[u8] =
    include_bytes!("c-frontend/accepted/unsigned_short_circuit_zero_divisor.c");
const UNSIGNED_WRAP_JSON: &[u8] = include_bytes!(
    "c-frontend/golden/unsigned_wrapping_predicate_live_input.json"
);
const UNSIGNED_WRAP_SOURCE: &[u8] = include_bytes!(
    "c-frontend/accepted/unsigned_wrapping_predicate_live_input.c"
);

#[test]
fn unsigned_loop_refuses_direct_signed_eof_publication() -> Result<(), String> {
    // Four successful inputs are not a whole-C proof. On empty stdin,
    // putchar(getchar()) must write ff, not the guest EOF residue 6a.
    check(matches!(
        canonical_guest_typed_ir_with_source(JSON, Some(SOURCE)),
        Err(FrontendJsonError::Unsupported)
    ))?;
    Ok(())
}

#[test]
fn unsigned_loop_refuses_modified_source_bound_and_counter_type()
-> Result<(), String> {
    let mut changed = SOURCE.to_vec();
    let at = changed
        .windows(2)
        .position(|part| part == b"4U")
        .ok_or("missing fixture token or node")?;
    edit_byte(&mut changed, at, b'5')?;
    check(matches!(
        canonical_guest_typed_ir_with_source(JSON, Some(&changed)),
        Err(FrontendJsonError::Unsupported)
    ))?;
    let mut changed_type = SOURCE.to_vec();
    let type_at = changed_type
        .windows(13)
        .position(|part| part == b"for (unsigned")
        .ok_or("missing fixture token or node")?;
    edit_byte(&mut changed_type, type_at + 5, b'X')?;
    check(matches!(
        canonical_guest_typed_ir_with_source(JSON, Some(&changed_type)),
        Err(FrontendJsonError::Unsupported)
    ))?;
    Ok(())
}

#[test]
fn unsigned_decrement_must_not_treat_wraparound_as_loop_exit()
-> Result<(), String> {
    let json =
        include_bytes!("c-frontend/golden/unsigned_wrapping_down_loop.json");
    let source =
        include_bytes!("c-frontend/rejected/unsigned_wrapping_down_loop.c");
    check(matches!(
        canonical_guest_typed_ir_with_source(json, Some(source)),
        Err(FrontendJsonError::Unsupported)
    ))?;
    Ok(())
}

#[test]
fn signed_loop_local_repeated_in_counter_branch_must_refuse_eof_output()
-> Result<(), String> {
    // The bounded loop really reads four signed getchar results. Its
    // induction-only branch repeats a signed local, so C writes 0xff at
    // EOF while the current byte-only guest would publish 0x6a.
    check(matches!(
        canonical_guest_typed_ir_with_source(
            CONDITIONAL_JSON,
            Some(CONDITIONAL_SOURCE),
        ),
        Err(FrontendJsonError::Unsupported)
    ))?;
    Ok(())
}

#[test]
fn unsigned_branch_requires_original_literal_and_operator_tokens()
-> Result<(), String> {
    let mut source = CONDITIONAL_SOURCE.to_vec();
    let at = source
        .windows(7)
        .position(|text| text == b"i == 2U")
        .ok_or("missing fixture token or node")?;
    edit_byte(&mut source, at + 5, b'3')?;
    check(matches!(
        canonical_guest_typed_ir_with_source(CONDITIONAL_JSON, Some(&source)),
        Err(FrontendJsonError::Unsupported)
    ))?;

    let mut value: serde_json::Value = decode(CONDITIONAL_JSON)?;
    let nodes = nodes_mut(&mut value)?;
    let comparison = nodes
        .iter_mut()
        .find(|node| {
            text_field(node, "kind") == Some("binary-expression")
                && text_field(node, "operation") == Some("==")
        })
        .ok_or("missing fixture token or node")?;
    set_field(comparison, "operation", serde_json::json!("!="))?;
    let forged = encode(&value)?;
    check(forged_ast_refused(&forged, CONDITIONAL_SOURCE))?;
    Ok(())
}

#[test]
fn unsigned_branch_rejects_forged_counter_type_and_identity()
-> Result<(), String> {
    let baseline: serde_json::Value = decode(CONDITIONAL_JSON)?;
    let nodes = nodes(&baseline)?;
    let condition = nodes
        .iter()
        .position(|node| {
            text_field(node, "kind") == Some("binary-expression")
                && text_field(node, "operation") == Some("==")
        })
        .ok_or("missing fixture token or node")?;
    check(
        nodes
            .get(condition + 1)
            .and_then(|node| text_field(node, "kind"))
            == Some("cast-expression"),
    )?;
    check(
        nodes
            .get(condition + 2)
            .and_then(|node| text_field(node, "kind"))
            == Some("declaration-reference-expression"),
    )?;
    check(
        nodes
            .get(condition + 3)
            .and_then(|node| text_field(node, "kind"))
            == Some("integer-literal"),
    )?;
    for (offset, field, replacement) in [
        (1, "type", "i32"),
        (2, "type", "i32"),
        (2, "reference", "other@0"),
        (3, "type", "i32"),
        (3, "literal", "3"),
        (3, "constant_integer", "3"),
    ] {
        let mut changed = baseline.clone();
        set_node_field(
            &mut changed,
            condition + offset,
            field,
            serde_json::json!(replacement),
        )?;
        let forged = encode(&changed)?;
        require(
            forged_ast_refused(&forged, CONDITIONAL_SOURCE),
            format!("forged node {offset} field {field} was admitted"),
        )?;
    }

    Ok(())
}

#[test]
fn unsigned_branch_rejects_forged_source_literal_suffix() -> Result<(), String>
{
    let mut source = CONDITIONAL_SOURCE.to_vec();
    let at = source
        .windows(7)
        .position(|part| part == b"i == 2U")
        .ok_or("missing fixture token or node")?;
    edit_byte(&mut source, at + 6, b'L')?;
    check(matches!(
        canonical_guest_typed_ir_with_source(CONDITIONAL_JSON, Some(&source)),
        Err(FrontendJsonError::Unsupported)
    ))?;
    Ok(())
}

#[test]
fn unsigned_compound_stride_refuses_signed_eof_output() -> Result<(), String> {
    // The counted stride is source-proven, but it does not mean each
    // signed getchar call succeeds. On EOF C writes 0xff, not 0x6a.
    check(matches!(
        canonical_guest_typed_ir_with_source(STRIDE_JSON, Some(STRIDE_SOURCE)),
        Err(FrontendJsonError::Unsupported)
    ))?;
    Ok(())
}

#[test]
fn unsigned_compound_stride_must_not_wrap_at_zero() -> Result<(), String> {
    let json = include_bytes!(
        "c-frontend/golden/unsigned_wrapping_stride_down_loop.json"
    );
    let source = include_bytes!(
        "c-frontend/rejected/unsigned_wrapping_stride_down_loop.c"
    );
    check(matches!(
        canonical_guest_typed_ir_with_source(json, Some(source)),
        Err(FrontendJsonError::Unsupported)
    ))?;
    Ok(())
}

#[test]
fn unsigned_compound_stride_authenticates_literal_and_operator()
-> Result<(), String> {
    for replacement in [51u8, 32, 76] {
        let mut source = STRIDE_SOURCE.to_vec();
        let at = source
            .windows(7)
            .position(|text| text == b"i += 2U")
            .ok_or("missing fixture token or node")?;
        edit_byte(&mut source, at + 5, replacement)?;
        check(matches!(
            canonical_guest_typed_ir_with_source(STRIDE_JSON, Some(&source)),
            Err(FrontendJsonError::Unsupported)
        ))?;
    }

    let baseline: serde_json::Value = decode(STRIDE_JSON)?;
    let increment = nodes(&baseline)?
        .iter()
        .position(|node| {
            text_field(node, "kind") == Some("compound-assignment-expression")
        })
        .ok_or("missing fixture token or node")?;
    for (offset, field, value) in [
        (0, "operation", "-="),
        (0, "type", "i32"),
        (1, "reference", "other@0"),
        (2, "literal", "3"),
        (2, "type", "i32"),
    ] {
        let mut forged = baseline.clone();
        set_node_field(
            &mut forged,
            increment + offset,
            field,
            serde_json::json!(value),
        )?;
        check(forged_ast_refused(&encode(&forged)?, STRIDE_SOURCE))?;
    }
    Ok(())
}

// Check the private successful-byte proof, independently of the public
// signed-EOF publication refusal. The four counter values are 0, 2, 4, 6;
// only the third input is observed twice.
#[test]
fn assigned_stride_proves_exact_private_guest_trace() -> Result<(), String> {
    use super::super::typed::{Instruction, ValueId, canonical_module};

    let (wire, mode) = super::canonical_source_byte_echo(
        ASSIGNED_STRIDE_JSON,
        Some(ASSIGNED_STRIDE_SOURCE),
    )
    .map_err(|error| format!("assigned stride: {error:?}"))?;
    if mode != super::FrontendGuestMode::LatestRead {
        return Err(format!("private mode: {mode:?}"));
    }
    let module =
        canonical_module(&wire).map_err(|error| format!("{error:?}"))?;
    let block = module
        .functions()
        .first()
        .and_then(|function| function.blocks().first())
        .ok_or_else(|| "missing private byte trace".to_owned())?;
    let mut trace = Vec::new();
    for entry in block.instructions() {
        if let Instruction::ByteInput { result, .. } = entry.instruction() {
            trace.push((true, *result));
        } else if let Instruction::ByteOutput { value } = entry.instruction() {
            trace.push((false, *value));
        } else {
            return Err("unexpected private instruction".to_owned());
        }
    }
    let expected = [
        (true, 0u32),
        (false, 0),
        (true, 1),
        (false, 1),
        (true, 2),
        (false, 2),
        (false, 2),
        (true, 3),
        (false, 3),
    ]
    .map(|(read, value)| (read, ValueId::new(value)));
    if trace != expected {
        return Err(format!("private trace: {trace:?}"));
    }
    Ok(())
}

#[test]
fn unsigned_assigned_stride_refuses_signed_eof_output() -> Result<(), String> {
    // Source-proven induction does not prove a successful signed getchar.
    // A guest writing the EOF residue violates C23 putchar(-1) = 0xff.
    check(matches!(
        canonical_guest_typed_ir_with_source(
            ASSIGNED_STRIDE_JSON,
            Some(ASSIGNED_STRIDE_SOURCE)
        ),
        Err(FrontendJsonError::Unsupported)
    ))?;
    Ok(())
}

#[test]
fn unsigned_assigned_stride_authenticates_arithmetic_ancestry()
-> Result<(), String> {
    let baseline: serde_json::Value =
        serde_json::from_slice(ASSIGNED_STRIDE_JSON)
            .map_err(|error| error.to_string())?;
    let increment = baseline
        .get("nodes")
        .and_then(serde_json::Value::as_array)
        .and_then(|nodes| {
            nodes.iter().position(|node| {
                text_field(node, "kind") == Some("binary-expression")
                    && text_field(node, "operation") == Some("=")
            })
        })
        .ok_or_else(|| "missing assigned increment".to_owned())?;
    for (offset, field, value) in [
        (0, "type", "i32"),
        (2, "operation", "-"),
        (2, "type", "i32"),
        (3, "type", "i32"),
        (4, "reference", "other@0"),
        (4, "name", "forged"),
        (4, "definition", "definition"),
        (4, "literal", "3"),
        (5, "literal", "3"),
        (5, "type", "i32"),
    ] {
        let mut forged = baseline.clone();
        set_node_field(
            &mut forged,
            increment.saturating_add(offset),
            field,
            serde_json::json!(value),
        )?;
        let wire =
            serde_json::to_vec(&forged).map_err(|error| error.to_string())?;
        if !forged_ast_refused(&wire, ASSIGNED_STRIDE_SOURCE) {
            return Err(format!(
                "accepted forged stride node {offset} {field}"
            ));
        }
    }
    Ok(())
}

#[test]
fn unsigned_descending_stride_refuses_signed_eof_output() -> Result<(), String>
{
    // Source-proven induction does not prove a successful signed getchar.
    // A guest writing the EOF residue violates C23 putchar(-1) = 0xff.
    let json = include_bytes!(
        "c-frontend/golden/unsigned_descending_stride_live_input.json"
    );
    let source = include_bytes!(
        "c-frontend/accepted/unsigned_descending_stride_live_input.c"
    );
    check(matches!(
        canonical_guest_typed_ir_with_source(json, Some(source)),
        Err(FrontendJsonError::Unsupported)
    ))?;
    Ok(())
}

#[test]
fn unsigned_selected_break_refuses_signed_eof_output() -> Result<(), String> {
    // Source-proven induction does not prove a successful signed getchar.
    // A guest writing the EOF residue violates C23 putchar(-1) = 0xff.
    check(matches!(
        canonical_guest_typed_ir_with_source(
            EARLY_BREAK_JSON,
            Some(EARLY_BREAK_SOURCE)
        ),
        Err(FrontendJsonError::Unsupported)
    ))?;
    Ok(())
}

#[test]
fn unsigned_break_exit_requires_original_break_keyword() -> Result<(), String> {
    let mut altered = EARLY_BREAK_SOURCE.to_vec();
    let start = altered
        .windows(6)
        .position(|fragment| fragment == b"break;")
        .ok_or("selected break exists")?;
    edit_span(&mut altered, start, start + 5, b"false")?;
    // C23 `false;` has no exit effect, so the next unsigned decrement wraps.
    // The normalized break metadata alone must never manufacture that exit.
    check(matches!(
        canonical_guest_typed_ir_with_source(EARLY_BREAK_JSON, Some(&altered)),
        Err(FrontendJsonError::Unsupported)
    ))?;
    Ok(())
}

#[test]
fn unsigned_zero_break_refuses_signed_eof_output() -> Result<(), String> {
    // Source-proven induction does not prove a successful signed getchar.
    // A guest writing the EOF residue violates C23 putchar(-1) = 0xff.
    check(matches!(
        canonical_guest_typed_ir_with_source(
            INCLUSIVE_ZERO_BREAK_JSON,
            Some(INCLUSIVE_ZERO_BREAK_SOURCE)
        ),
        Err(FrontendJsonError::Unsupported)
    ))?;
    Ok(())
}

#[test]
fn unsigned_continue_at_zero_must_not_skip_wrapping_decrement()
-> Result<(), String> {
    let json = include_bytes!(
        "c-frontend/golden/unsigned_inclusive_zero_continue_live_input.json"
    );
    let source = include_bytes!(
        "c-frontend/rejected/unsigned_inclusive_zero_continue_live_input.c"
    );
    check(matches!(
        canonical_guest_typed_ir_with_source(json, Some(source)),
        Err(FrontendJsonError::Unsupported)
    ))?;
    Ok(())
}

#[test]
fn unsigned_radix_loop_refuses_signed_eof_output() -> Result<(), String> {
    // Source-proven induction does not prove a successful signed getchar.
    // A guest writing the EOF residue violates C23 putchar(-1) = 0xff.
    check(matches!(
        canonical_guest_typed_ir_with_source(RADIX_JSON, Some(RADIX_SOURCE)),
        Err(FrontendJsonError::Unsupported)
    ))?;
    Ok(())
}

#[test]
fn unsigned_radix_counter_refuses_source_token_and_clang_forgeries()
-> Result<(), String> {
    for (original, forged) in [
        (b"0b1U".as_slice(), b"0b0U".as_slice()),
        (b"0X5u".as_slice(), b"0X6u".as_slice()),
        (b"01u".as_slice(), b"00u".as_slice()),
        (b"0x2U".as_slice(), b"0x3U".as_slice()),
        (b"0u".as_slice(), b"1u".as_slice()),
        (b"0x5U".as_slice(), b"0x5L".as_slice()),
        (b"0b1U".as_slice(), b"0y1U".as_slice()),
    ] {
        let mut changed = RADIX_SOURCE.to_vec();
        let at = changed
            .windows(original.len())
            .position(|part| part == original)
            .ok_or("radix token exists")?;
        edit_span(&mut changed, at, at + original.len(), forged)?;
        require(
            matches!(
                canonical_guest_typed_ir_with_source(
                    RADIX_JSON,
                    Some(&changed),
                ),
                Err(FrontendJsonError::Unsupported)
            ),
            format!(
                "forged source token {} was admitted",
                String::from_utf8_lossy(forged)
            ),
        )?;
    }

    let baseline: serde_json::Value = decode(RADIX_JSON)?;
    let literal = nodes(&baseline)?
        .iter()
        .position(|node| text_field(node, "kind") == Some("integer-literal"))
        .ok_or("missing fixture token or node")?;
    for (field, forged_value) in
        [("literal", "2"), ("constant_integer", "2"), ("type", "i32")]
    {
        let mut forged = baseline.clone();
        set_node_field(
            &mut forged,
            literal,
            field,
            serde_json::json!(forged_value),
        )?;
        require(
            forged_ast_refused(&encode(&forged)?, RADIX_SOURCE),
            format!("forged radix AST field {field} was admitted"),
        )?;
    }
    Ok(())
}

#[test]
fn unsigned_remainder_loop_refuses_signed_eof_output() -> Result<(), String> {
    // Source-proven induction does not prove a successful signed getchar.
    // A guest writing the EOF residue violates C23 putchar(-1) = 0xff.
    check(matches!(
        canonical_guest_typed_ir_with_source(
            UNSIGNED_MODULO_JSON,
            Some(UNSIGNED_MODULO_SOURCE)
        ),
        Err(FrontendJsonError::Unsupported)
    ))?;
    Ok(())
}

#[test]
fn unsigned_remainder_proof_refuses_forged_source_and_clang_types()
-> Result<(), String> {
    for (original, replacement) in [
        (b"i % 2U".as_slice(), b"i / 2U".as_slice()),
        (b"i % 2U".as_slice(), b"i % 0U".as_slice()),
        (b"i % 2U".as_slice(), b"i % 3U".as_slice()),
        (b"== 0U".as_slice(), b"!= 0U".as_slice()),
    ] {
        let mut source = UNSIGNED_MODULO_SOURCE.to_vec();
        let start = source
            .windows(original.len())
            .position(|fragment| fragment == original)
            .ok_or("original token in source fixture")?;
        edit_span(&mut source, start, start + replacement.len(), replacement)?;
        check(matches!(
            canonical_guest_typed_ir_with_source(
                UNSIGNED_MODULO_JSON,
                Some(&source)
            ),
            Err(FrontendJsonError::Unsupported)
        ))?;
    }

    let baseline: serde_json::Value = decode(UNSIGNED_MODULO_JSON)?;
    let nodes = nodes(&baseline)?;
    let remainder = nodes
        .iter()
        .position(|node| {
            text_field(node, "kind") == Some("binary-expression")
                && text_field(node, "operation") == Some("%")
        })
        .ok_or("missing fixture token or node")?;
    for (offset, field, replacement) in [
        (0, "type", "i32"),
        (0, "operation", "/"),
        (1, "type", "i32"),
        (2, "reference", "other@0"),
        (3, "type", "i32"),
        (3, "literal", "3"),
        (3, "constant_integer", "3"),
    ] {
        let mut forged = baseline.clone();
        set_node_field(
            &mut forged,
            remainder + offset,
            field,
            serde_json::json!(replacement),
        )?;
        let wire = encode(&forged)?;
        require(
            forged_ast_refused(&wire, UNSIGNED_MODULO_SOURCE),
            format!("forged node {offset} field {field} admitted"),
        )?;
    }
    Ok(())
}

#[test]
fn unsigned_subtraction_wraps_before_counter_branch_selection()
-> Result<(), String> {
    // Successful-byte identities do not implement signed C23 EOF output.
    check(matches!(
        canonical_guest_typed_ir_with_source(
            UNSIGNED_WRAP_JSON,
            Some(UNSIGNED_WRAP_SOURCE)
        ),
        Err(FrontendJsonError::Unsupported)
    ))?;
    Ok(())
}

#[test]
fn unsigned_wrap_guard_authenticates_source_tokens_and_comparison_type()
-> Result<(), String> {
    for (original, replacement) in [
        (b"i - 2U".as_slice(), b"i + 2U".as_slice()),
        (b"i - 2U".as_slice(), b"i - 3U".as_slice()),
        (b"> 99U".as_slice(), b"< 99U".as_slice()),
    ] {
        let mut source = UNSIGNED_WRAP_SOURCE.to_vec();
        let start = source
            .windows(original.len())
            .position(|fragment| fragment == original)
            .ok_or("missing fixture token or node")?;
        edit_span(&mut source, start, start + replacement.len(), replacement)?;
        check(matches!(
            canonical_guest_typed_ir_with_source(
                UNSIGNED_WRAP_JSON,
                Some(&source)
            ),
            Err(FrontendJsonError::Unsupported)
        ))?;
    }
    let baseline: serde_json::Value = decode(UNSIGNED_WRAP_JSON)?;
    let subtraction = nodes(&baseline)?
        .iter()
        .position(|node| {
            text_field(node, "kind") == Some("binary-expression")
                && text_field(node, "operation") == Some("-")
        })
        .ok_or("missing fixture token or node")?;
    for (offset, field, replacement) in [
        (0, "type", "i32"),
        (0, "operation", "+"),
        (1, "type", "i32"),
        (2, "reference", "other@0"),
        (3, "type", "i32"),
        (3, "literal", "3"),
    ] {
        let mut forged = baseline.clone();
        set_node_field(
            &mut forged,
            subtraction + offset,
            field,
            serde_json::json!(replacement),
        )?;
        let wire = encode(&forged)?;
        require(
            forged_ast_refused(&wire, UNSIGNED_WRAP_SOURCE),
            format!("forged node {offset} field {field} admitted"),
        )?;
    }
    Ok(())
}

#[test]
fn unsigned_short_circuit_still_requires_signed_eof_conversion()
-> Result<(), String> {
    // A source-proven break makes division unreachable, but it does not
    // prove getchar succeeds. On empty input the direct putchar writes ff.
    check(matches!(
        canonical_guest_typed_ir_with_source(
            UNSIGNED_SKIPPED_DIVISION_JSON,
            Some(UNSIGNED_SKIPPED_DIVISION_SOURCE),
        ),
        Err(FrontendJsonError::Unsupported)
    ))?;
    Ok(())
}

#[test]
fn unsigned_reachable_zero_divisor_refuses_without_guest_artifact()
-> Result<(), String> {
    let json = include_bytes!(
        "c-frontend/golden/unsigned_reachable_zero_divisor.json"
    );
    let source =
        include_bytes!("c-frontend/rejected/unsigned_reachable_zero_divisor.c");
    check(matches!(
        canonical_guest_typed_ir_with_source(json, Some(source)),
        Err(FrontendJsonError::Unsupported)
    ))?;
    Ok(())
}

#[test]
fn skipped_unsigned_zero_divisor_still_checks_source_and_clang()
-> Result<(), String> {
    for (original, replacement) in [
        (b"i / 0U".as_slice(), b"i % 0U".as_slice()),
        (b"i / 0U".as_slice(), b"i / 1U".as_slice()),
        (b"i == 1U".as_slice(), b"i == 2U".as_slice()),
        (b"1U ||".as_slice(), b"1U &&".as_slice()),
    ] {
        let mut source = UNSIGNED_SKIPPED_DIVISION_SOURCE.to_vec();
        let start = source
            .windows(original.len())
            .position(|part| part == original)
            .ok_or("missing fixture token or node")?;
        edit_span(&mut source, start, start + replacement.len(), replacement)?;
        check(matches!(
            canonical_guest_typed_ir_with_source(
                UNSIGNED_SKIPPED_DIVISION_JSON,
                Some(&source)
            ),
            Err(FrontendJsonError::Unsupported)
        ))?;
    }
    let baseline: serde_json::Value = decode(UNSIGNED_SKIPPED_DIVISION_JSON)?;
    let division = nodes(&baseline)?
        .iter()
        .position(|node| {
            text_field(node, "kind") == Some("binary-expression")
                && text_field(node, "operation") == Some("/")
        })
        .ok_or("missing fixture token or node")?;
    for (offset, field, replacement) in [
        (0, "type", "i32"),
        (0, "operation", "%"),
        (1, "type", "i32"),
        (2, "reference", "other@0"),
        (3, "type", "i32"),
        (3, "literal", "1"),
    ] {
        let mut forged = baseline.clone();
        set_node_field(
            &mut forged,
            division + offset,
            field,
            serde_json::json!(replacement),
        )?;
        let wire = encode(&forged)?;
        require(
            forged_ast_refused(&wire, UNSIGNED_SKIPPED_DIVISION_SOURCE),
            format!("skipped forged node {offset} field {field} admitted"),
        )?;
    }
    Ok(())
}

#[test]
fn nested_unsigned_loop_can_select_outer_counter_without_folding_input()
-> Result<(), String> {
    // Nested induction cannot prove C's signed getchar avoids EOF.
    check(matches!(
        canonical_guest_typed_ir_with_source(
            NESTED_OUTER_JSON,
            Some(NESTED_OUTER_SOURCE)
        ),
        Err(FrontendJsonError::Unsupported)
    ))?;
    Ok(())
}

#[test]
fn nested_outer_guard_refuses_source_and_clang_counter_forgeries()
-> Result<(), String> {
    // `row` and `col` have the same width. A source-only rewrite of the
    // selected predicate changes C behavior without changing Clang metadata.
    let mut source = NESTED_OUTER_SOURCE.to_vec();
    let at = source
        .windows(11)
        .position(|part| part == b"row == 2U) ")
        .ok_or("missing fixture token or node")?;
    edit_span(&mut source, at, at + 3, b"col")?;
    check(matches!(
        canonical_guest_typed_ir_with_source(NESTED_OUTER_JSON, Some(&source)),
        Err(FrontendJsonError::Unsupported)
    ))?;

    let mut forged: serde_json::Value = decode(NESTED_OUTER_JSON)?;
    let reference = nodes(&forged)?
        .iter()
        .position(|node| {
            text_field(node, "kind") == Some("declaration-reference-expression")
                && text_field(node, "reference")
                    .is_some_and(|value| value.starts_with("row@"))
                && node
                    .pointer("/span/begin/line")
                    .and_then(serde_json::Value::as_u64)
                    == Some(31u64)
        })
        .ok_or("missing fixture token or node")?;
    set_node_field(
        &mut forged,
        reference,
        "reference",
        serde_json::json!("col@0"),
    )?;
    check(forged_ast_refused(&encode(&forged)?, NESTED_OUTER_SOURCE))?;
    Ok(())
}

#[test]
fn nested_unsigned_mixed_counter_guard_uses_two_source_bound_values()
-> Result<(), String> {
    // Nested induction cannot prove C's signed getchar avoids EOF.
    check(matches!(
        canonical_guest_typed_ir_with_source(
            NESTED_MIXED_JSON,
            Some(NESTED_MIXED_SOURCE)
        ),
        Err(FrontendJsonError::Unsupported)
    ))?;
    Ok(())
}

#[test]
fn nested_mixed_counter_guard_refuses_forged_source_and_ast()
-> Result<(), String> {
    let mut source = NESTED_MIXED_SOURCE.to_vec();
    let at = source
        .windows(2)
        .position(|part| part == b"&&")
        .ok_or("missing fixture token or node")?;
    edit_span(&mut source, at, at + 2, b"||")?;
    check(matches!(
        canonical_guest_typed_ir_with_source(NESTED_MIXED_JSON, Some(&source)),
        Err(FrontendJsonError::Unsupported)
    ))?;
    let baseline: serde_json::Value = decode(NESTED_MIXED_JSON)?;
    let nodes = nodes(&baseline)?;
    let combined = nodes
        .iter()
        .position(|node| {
            text_field(node, "kind") == Some("binary-expression")
                && text_field(node, "operation") == Some("&&")
        })
        .ok_or("missing fixture token or node")?;
    let child = nodes
        .iter()
        .position(|node| {
            text_field(node, "kind") == Some("declaration-reference-expression")
                && text_field(node, "reference")
                    .is_some_and(|value| value.starts_with("col@"))
                && node
                    .pointer("/span/begin/line")
                    .and_then(serde_json::Value::as_u64)
                    == Some(31u64)
        })
        .ok_or("missing fixture token or node")?;
    for (index, field, value) in [
        (combined, "operation", "||"),
        (child, "reference", "row@0"),
        (child, "type", "i32"),
    ] {
        let mut forged = baseline.clone();
        set_node_field(&mut forged, index, field, serde_json::json!(value))?;
        check(forged_ast_refused(&encode(&forged)?, NESTED_MIXED_SOURCE))?;
    }
    Ok(())
}

#[test]
fn three_nested_unsigned_counters_select_one_live_guest_byte()
-> Result<(), String> {
    // Nested induction cannot prove C's signed getchar avoids EOF.
    check(matches!(
        canonical_guest_typed_ir_with_source(
            TRIPLE_INDUCTION_JSON,
            Some(TRIPLE_INDUCTION_SOURCE)
        ),
        Err(FrontendJsonError::Unsupported)
    ))?;
    Ok(())
}

#[test]
fn three_nested_unsigned_counters_reject_source_and_clang_forgeries()
-> Result<(), String> {
    // A valid Clang predicate about row would mean a different selection
    // than a forged source predicate about col, even at the same byte width.
    let mut changed = TRIPLE_INDUCTION_SOURCE.to_vec();
    let predicate = changed
        .windows(9)
        .position(|part| part == b"row == 1U")
        .ok_or("missing fixture token or node")?;
    edit_span(&mut changed, predicate, predicate + 3, b"col")?;
    check(matches!(
        canonical_guest_typed_ir_with_source(
            TRIPLE_INDUCTION_JSON,
            Some(&changed),
        ),
        Err(FrontendJsonError::Unsupported)
    ))?;

    let baseline: serde_json::Value = decode(TRIPLE_INDUCTION_JSON)?;
    let nodes = nodes(&baseline)?;
    let ancestor = nodes
        .iter()
        .position(|node| {
            text_field(node, "kind") == Some("declaration-reference-expression")
                && text_field(node, "reference")
                    .is_some_and(|reference| reference.starts_with("plane@"))
                && node
                    .pointer("/span/begin/line")
                    .and_then(serde_json::Value::as_u64)
                    == Some(32u64)
        })
        .ok_or("missing fixture token or node")?;
    for (field, value) in [("reference", "other@0"), ("type", "i32")] {
        let mut forged = baseline.clone();
        set_node_field(&mut forged, ancestor, field, serde_json::json!(value))?;
        check(forged_ast_refused(
            &encode(&forged)?,
            TRIPLE_INDUCTION_SOURCE,
        ))?;
    }
    Ok(())
}

#[test]
fn triple_induction_inner_break_and_continue_do_not_exit_outer_loop()
-> Result<(), String> {
    // Nested induction cannot prove C's signed getchar avoids EOF.
    check(matches!(
        canonical_guest_typed_ir_with_source(
            TRIPLE_CONTROL_JSON,
            Some(TRIPLE_CONTROL_SOURCE)
        ),
        Err(FrontendJsonError::Unsupported)
    ))?;
    Ok(())
}

#[test]
fn triple_induction_break_exit_checks_original_c_keyword() -> Result<(), String>
{
    let mut changed = TRIPLE_CONTROL_SOURCE.to_vec();
    let at = changed
        .windows(6)
        .rposition(|word| word == b"break;")
        .ok_or("missing fixture token or node")?;
    edit_span(&mut changed, at, at + 5, b"false")?;
    check(matches!(
        canonical_guest_typed_ir_with_source(
            TRIPLE_CONTROL_JSON,
            Some(&changed),
        ),
        Err(FrontendJsonError::Unsupported)
    ))?;
    Ok(())
}

#[test]
fn unsigned_scalar_truth_preserves_four_live_bytes_and_seven_writes()
-> Result<(), String> {
    // Successful-byte identities do not implement signed C23 EOF output.
    check(matches!(
        canonical_guest_typed_ir_with_source(
            UNSIGNED_SCALAR_TRUTH_JSON,
            Some(UNSIGNED_SCALAR_TRUTH_SOURCE)
        ),
        Err(FrontendJsonError::Unsupported)
    ))?;
    Ok(())
}

#[test]
fn unsigned_scalar_truth_requires_original_counter_and_typed_reference()
-> Result<(), String> {
    for &replacement in b"10" {
        let mut source = UNSIGNED_SCALAR_TRUTH_SOURCE.to_vec();
        let at = source
            .windows(6)
            .position(|part| part == b"if (i)")
            .ok_or("source contains scalar unsigned condition")?;
        edit_byte(&mut source, at + 4, replacement)?;
        check(matches!(
            canonical_guest_typed_ir_with_source(
                UNSIGNED_SCALAR_TRUTH_JSON,
                Some(&source)
            ),
            Err(FrontendJsonError::Unsupported)
        ))?;
    }
    let baseline: serde_json::Value = decode(UNSIGNED_SCALAR_TRUTH_JSON)?;
    let nodes = nodes(&baseline)?;
    let read = nodes
        .iter()
        .position(|node| {
            text_field(node, "kind") == Some("if-statement")
                && node.get("id").and_then(serde_json::Value::as_u64)
                    == Some(19u64)
        })
        .ok_or("missing fixture token or node")?
        + 1;
    check(
        nodes.get(read).and_then(|node| text_field(node, "type"))
            == Some("u32"),
    )?;
    check(
        nodes
            .get(read + 1)
            .and_then(|node| text_field(node, "type"))
            == Some("u32"),
    )?;
    for (offset, key, forged_value) in [
        (0, "type", "i32"),
        (1, "type", "i32"),
        (1, "reference", "other@0"),
    ] {
        let mut forged = baseline.clone();
        set_node_field(
            &mut forged,
            read + offset,
            key,
            serde_json::json!(forged_value),
        )?;
        check(forged_ast_refused(
            &encode(&forged)?,
            UNSIGNED_SCALAR_TRUTH_SOURCE,
        ))?;
    }
    Ok(())
}

#[test]
fn unsigned_bitwise_predicates_refuse_unconverted_signed_eof_output()
-> Result<(), String> {
    // Source-time bitwise induction selects the outputs, but the final
    // direct putchar(current) would publish raw guest EOF as 0x6a.
    check(matches!(
        canonical_guest_typed_ir_with_source(
            UNSIGNED_BITWISE_TRUTH_JSON,
            Some(UNSIGNED_BITWISE_TRUTH_SOURCE),
        ),
        Err(FrontendJsonError::Unsupported)
    ))?;
    Ok(())
}

#[test]
fn unsigned_bitwise_predicates_require_original_source_and_clang_ops()
-> Result<(), String> {
    let baseline: serde_json::Value = decode(UNSIGNED_BITWISE_TRUTH_JSON)?;
    for (operator, forged) in
        [(b"i & 1U", b'|'), (b"i ^ 2U", b'&'), (b"i | 0U", b'^')]
    {
        let mut source = UNSIGNED_BITWISE_TRUTH_SOURCE.to_vec();
        let start = source
            .windows(operator.len())
            .position(|part| part == operator)
            .ok_or("source contains bitwise predicate")?;
        edit_byte(&mut source, start + 2, forged)?;
        check(matches!(
            canonical_guest_typed_ir_with_source(
                UNSIGNED_BITWISE_TRUTH_JSON,
                Some(&source)
            ),
            Err(FrontendJsonError::Unsupported)
        ))?;
    }
    for (id, forged) in [(20, "|"), (31, "&"), (42, "^")] {
        let mut normalized = baseline.clone();
        set_node_field(
            &mut normalized,
            id - 1,
            "operation",
            serde_json::json!(forged),
        )?;
        check(forged_ast_refused(
            &encode(&normalized)?,
            UNSIGNED_BITWISE_TRUTH_SOURCE,
        ))?;
    }
    for (id, forged) in [(21, "i32"), (22, "i32"), (23, "i32")] {
        let mut normalized = baseline.clone();
        set_node_field(
            &mut normalized,
            id - 1,
            "type",
            serde_json::json!(forged),
        )?;
        check(forged_ast_refused(
            &encode(&normalized)?,
            UNSIGNED_BITWISE_TRUTH_SOURCE,
        ))?;
    }
    Ok(())
}

#[test]
fn unsigned_alias_induction_preserves_one_live_guest_byte_across_names()
-> Result<(), String> {
    // Named aliases of a signed getchar do not prove successful input.
    check(matches!(
        canonical_guest_typed_ir_with_source(
            UNSIGNED_ALIAS_JSON,
            Some(UNSIGNED_ALIAS_SOURCE)
        ),
        Err(FrontendJsonError::Unsupported)
    ))?;
    Ok(())
}

#[test]
fn unsigned_alias_induction_refuses_clobbered_earlier_guest_byte()
-> Result<(), String> {
    check(matches!(
        canonical_guest_typed_ir_with_source(
            STALE_ALIAS_JSON,
            Some(STALE_ALIAS_SOURCE)
        ),
        Err(FrontendJsonError::Unsupported)
    ))?;
    Ok(())
}

#[test]
fn nested_unsigned_local_alias_retains_one_live_guest_value()
-> Result<(), String> {
    // Named aliases of a signed getchar do not prove successful input.
    check(matches!(
        canonical_guest_typed_ir_with_source(
            NESTED_ALIAS_JSON,
            Some(NESTED_ALIAS_SOURCE)
        ),
        Err(FrontendJsonError::Unsupported)
    ))?;
    Ok(())
}

#[test]
fn nested_unsigned_alias_refuses_forged_binding_and_stale_guest_state()
-> Result<(), String> {
    let mut edited = NESTED_ALIAS_SOURCE.to_vec();
    let token = b"int localcopy = alias;";
    let offset = edited
        .windows(token.len())
        .position(|bytes| bytes == token)
        .ok_or("source fixture contains inner alias")?;
    edit_byte(&mut edited, offset + 4, b'X')?;
    check(matches!(
        canonical_guest_typed_ir_with_source(NESTED_ALIAS_JSON, Some(&edited)),
        Err(FrontendJsonError::Unsupported)
    ))?;

    let original: serde_json::Value = decode(NESTED_ALIAS_JSON)?;
    // Clang's declaration provenance, nested loop counter, byte output
    // operands and source operator must all remain exactly source-bound.
    for (node, field, replacement) in [
        (26usize, "reference", serde_json::json!("first@905")),
        (41, "reference", serde_json::json!("j@1041")),
        (48, "reference", serde_json::json!("first@905")),
        (54, "reference", serde_json::json!("localcopy@1000")),
        (39, "operation", serde_json::json!("|")),
        (17, "type", serde_json::json!("i32")),
    ] {
        let mut forged = original.clone();
        set_node_field(&mut forged, node - 1, field, replacement)?;
        require(
            forged_ast_refused(&encode(&forged)?, NESTED_ALIAS_SOURCE),
            format!(
                "forged node {node} field {field} escaped source admission"
            ),
        )?;
    }

    // A later getchar inside the nested loop clobbers accumulator state;
    // names bound to the earlier input cannot be silently reinterpreted.
    check(matches!(
        canonical_guest_typed_ir_with_source(
            NESTED_STALE_ALIAS_JSON,
            Some(NESTED_STALE_ALIAS_SOURCE),
        ),
        Err(FrontendJsonError::Unsupported)
    ))?;
    Ok(())
}

#[test]
fn nested_unsigned_fresh_reads_preserve_current_ssa_without_old_alias()
-> Result<(), String> {
    // Nested induction cannot prove C's signed getchar avoids EOF.
    check(matches!(
        canonical_guest_typed_ir_with_source(
            NESTED_FRESH_JSON,
            Some(NESTED_FRESH_SOURCE)
        ),
        Err(FrontendJsonError::Unsupported)
    ))?;
    Ok(())
}

#[test]
fn signed_c23_hex_threshold_selects_all_live_guest_byte_outputs()
-> Result<(), String> {
    // Successful-byte identities do not implement signed C23 EOF output.
    check(matches!(
        canonical_guest_typed_ir_with_source(
            UNSIGNED_HEX_THRESHOLD_JSON,
            Some(UNSIGNED_HEX_THRESHOLD_SOURCE)
        ),
        Err(FrontendJsonError::Unsupported)
    ))?;
    Ok(())
}

#[test]
fn signed_c23_hex_threshold_rejects_source_and_clang_literal_forgery()
-> Result<(), String> {
    let source = UNSIGNED_HEX_THRESHOLD_SOURCE;
    let start = source
        .windows(5)
        .rposition(|part| part == b"0x100")
        .ok_or("C23 hex predicate token")?;
    for &digit in b"12" {
        let mut forged = source.to_vec();
        edit_byte(&mut forged, start + 4, digit)?;
        let observed = canonical_guest_typed_ir_with_source(
            UNSIGNED_HEX_THRESHOLD_JSON,
            Some(&forged),
        );
        require(
            matches!(observed, Err(FrontendJsonError::Unsupported)),
            format!("forged source final digit {digit}: {observed:?}"),
        )?;
    }
    let baseline: serde_json::Value = decode(UNSIGNED_HEX_THRESHOLD_JSON)?;
    let index = nodes(&baseline)?
        .iter()
        .position(|node| {
            text_field(node, "kind") == Some("integer-literal")
                && text_field(node, "literal") == Some("256")
        })
        .ok_or("Clang records normalized C23 0x100 literal")?;
    for field in ["literal", "constant_integer"] {
        let mut forged = baseline.clone();
        set_node_field(&mut forged, index, field, serde_json::json!("257"))?;
        check(forged_ast_refused(&encode(&forged)?, source))?;
    }
    Ok(())
}

#[test]
fn source_proven_byte_algebra_selects_only_constant_guest_effects()
-> Result<(), String> {
    // Successful-byte identities do not implement signed C23 EOF output.
    check(matches!(
        canonical_guest_typed_ir_with_source(
            BYTE_ALGEBRA_JSON,
            Some(BYTE_ALGEBRA_SOURCE)
        ),
        Err(FrontendJsonError::Unsupported)
    ))?;
    Ok(())
}

#[test]
fn source_proven_byte_algebra_rejects_forged_operator_and_dynamic_branch()
-> Result<(), String> {
    let original: serde_json::Value = decode(BYTE_ALGEBRA_JSON)?;
    let index = nodes(&original)?
        .iter()
        .position(|node| {
            text_field(node, "kind") == Some("binary-expression")
                && text_field(node, "operation") == Some("^")
        })
        .ok_or("Clang retained the first XOR operator")?;
    let mut forged = original;
    set_node_field(&mut forged, index, "operation", serde_json::json!("|"))?;
    check(forged_ast_refused(&encode(&forged)?, BYTE_ALGEBRA_SOURCE))?;
    let mut changed = BYTE_ALGEBRA_SOURCE.to_vec();
    let old = b"(current ^ current) == 0";
    let at = changed
        .windows(old.len())
        .position(|part| part == old)
        .ok_or("missing fixture token or node")?;
    edit_byte(&mut changed, at + 9, b'|')?;
    check(matches!(
        canonical_guest_typed_ir_with_source(BYTE_ALGEBRA_JSON, Some(&changed)),
        Err(FrontendJsonError::Unsupported)
    ))?;
    Ok(())
}

#[test]
fn byte_algebra_never_folds_guest_dependent_parity() -> Result<(), String> {
    check(matches!(
        canonical_guest_typed_ir_with_source(
            BYTE_ALGEBRA_DYNAMIC_JSON,
            Some(BYTE_ALGEBRA_DYNAMIC_SOURCE),
        ),
        Err(FrontendJsonError::Unsupported)
    ))?;
    Ok(())
}

#[test]
fn source_dead_pure_arithmetic_cannot_change_guest_input_or_output_counts()
-> Result<(), String> {
    // Successful-byte identities do not implement signed C23 EOF output.
    check(matches!(
        canonical_guest_typed_ir_with_source(
            REFLEXIVE_DEAD_PURE_JSON,
            Some(REFLEXIVE_DEAD_PURE_SOURCE)
        ),
        Err(FrontendJsonError::Unsupported)
    ))?;
    Ok(())
}

#[test]
fn source_dead_pure_arithmetic_requires_original_source_and_clang_nodes()
-> Result<(), String> {
    let old = b"(current + 1) * 2";
    for (offset, replacement) in [(9, b'-'), (11, b'2'), (16, b'3')] {
        let mut forged = REFLEXIVE_DEAD_PURE_SOURCE.to_vec();
        let at = forged
            .windows(old.len())
            .position(|part| part == old)
            .ok_or("source witness for dead arithmetic")?;
        edit_byte(&mut forged, at + offset, replacement)?;
        check(matches!(
            canonical_guest_typed_ir_with_source(
                REFLEXIVE_DEAD_PURE_JSON,
                Some(&forged)
            ),
            Err(FrontendJsonError::Unsupported)
        ))?;
    }
    let original: serde_json::Value = decode(REFLEXIVE_DEAD_PURE_JSON)?;
    let nodes = nodes(&original)?;
    let multiply = nodes
        .iter()
        .position(|node| {
            text_field(node, "kind") == Some("binary-expression")
                && text_field(node, "operation") == Some("*")
        })
        .ok_or("normalized multiplication in dead C arm")?;
    let literal = nodes
        .iter()
        .position(|node| {
            text_field(node, "kind") == Some("integer-literal")
                && text_field(node, "literal") == Some("2")
        })
        .ok_or("source-anchored dead expression multiplier")?;
    for (index, field, forged_value) in [
        (multiply, "operation", serde_json::json!("+")),
        (multiply, "type", serde_json::json!("u32")),
        (literal, "literal", serde_json::json!("3")),
        (literal, "constant_integer", serde_json::json!("3")),
    ] {
        let mut changed = original.clone();
        set_node_field(&mut changed, index, field, forged_value)?;
        check(forged_ast_refused(
            &encode(&changed)?,
            REFLEXIVE_DEAD_PURE_SOURCE,
        ))?;
    }
    Ok(())
}

#[test]
fn source_dead_pure_arithmetic_refuses_live_or_selected_effects()
-> Result<(), String> {
    for (json, source) in [
        (REFLEXIVE_DYNAMIC_PURE_JSON, REFLEXIVE_DYNAMIC_PURE_SOURCE),
        (REFLEXIVE_SELECTED_PURE_JSON, REFLEXIVE_SELECTED_PURE_SOURCE),
    ] {
        check(matches!(
            canonical_guest_typed_ir_with_source(json, Some(source)),
            Err(FrontendJsonError::Unsupported)
        ))?;
    }
    Ok(())
}

#[test]
fn source_reflexive_guard_authenticates_unreachable_literal_output()
-> Result<(), String> {
    // Successful-byte identities do not implement signed C23 EOF output.
    check(matches!(
        canonical_guest_typed_ir_with_source(
            REFLEXIVE_DEAD_LITERAL_JSON,
            Some(REFLEXIVE_DEAD_LITERAL_SOURCE)
        ),
        Err(FrontendJsonError::Unsupported)
    ))?;
    Ok(())
}

#[test]
fn source_reflexive_guard_never_discards_reachable_literal_output()
-> Result<(), String> {
    for (json, source) in [
        (
            REFLEXIVE_SELECTED_LITERAL_JSON,
            REFLEXIVE_SELECTED_LITERAL_SOURCE,
        ),
        (
            REFLEXIVE_DYNAMIC_LITERAL_JSON,
            REFLEXIVE_DYNAMIC_LITERAL_SOURCE,
        ),
    ] {
        check(matches!(
            canonical_guest_typed_ir_with_source(json, Some(source)),
            Err(FrontendJsonError::Unsupported)
        ))?;
    }
    Ok(())
}

#[test]
fn source_reflexive_dead_literal_requires_exact_source_and_clang_proof()
-> Result<(), String> {
    for (needle, offset, replacement) in [
        (b"0xA5".as_slice(), 3, b'6'),
        (b"putchar(0);".as_slice(), 8, b'1'),
        (b"current == current".as_slice(), 9, b'!'),
    ] {
        let mut forged = REFLEXIVE_DEAD_LITERAL_SOURCE.to_vec();
        let at = forged
            .windows(needle.len())
            .position(|bytes| bytes == needle)
            .ok_or("source witness for discarded branch")?;
        edit_byte(&mut forged, at + offset, replacement)?;
        check(matches!(
            canonical_guest_typed_ir_with_source(
                REFLEXIVE_DEAD_LITERAL_JSON,
                Some(&forged),
            ),
            Err(FrontendJsonError::Unsupported)
        ))?;
    }
    Ok(())
}

#[test]
fn source_reflexive_dead_literal_requires_exact_clang_proof()
-> Result<(), String> {
    let original: serde_json::Value = decode(REFLEXIVE_DEAD_LITERAL_JSON)?;
    let nodes = nodes(&original)?;
    let literal_index = nodes
        .iter()
        .position(|node| {
            text_field(node, "kind") == Some("integer-literal")
                && text_field(node, "literal") == Some("165")
        })
        .ok_or("normalized C23 hex integer literal")?;
    for (field, forged_value) in [
        ("literal", serde_json::json!("166")),
        ("constant_integer", serde_json::json!("166")),
        ("type", serde_json::json!("u32")),
    ] {
        let mut altered = original.clone();
        set_node_field(&mut altered, literal_index, field, forged_value)?;
        check(forged_ast_refused(
            &encode(&altered)?,
            REFLEXIVE_DEAD_LITERAL_SOURCE,
        ))?;
    }
    let call_index = nodes
        .iter()
        .position(|node| {
            text_field(node, "kind") == Some("call-expression")
                && node
                    .pointer("/span/begin/line")
                    .and_then(serde_json::Value::as_u64)
                    == Some(35u64)
        })
        .ok_or("unreachable literal call")?;
    let mut altered = original.clone();
    set_node_field(
        &mut altered,
        call_index,
        "reference",
        serde_json::json!("external:getchar"),
    )?;
    check(forged_ast_refused(
        &encode(&altered)?,
        REFLEXIVE_DEAD_LITERAL_SOURCE,
    ))?;
    Ok(())
}

#[test]
fn source_proven_modular_c_output_refuses_signed_eof() -> Result<(), String> {
    // All five expressions preserve a successful byte, but C23 evaluates
    // signed getchar() as -1 at EOF and writes 0xff after conversion.
    // Byte-only guest output would instead leak the target EOF residue.
    check(matches!(
        canonical_guest_typed_ir_with_source(
            MODULAR_OUTPUT_JSON,
            Some(MODULAR_OUTPUT_SOURCE),
        ),
        Err(FrontendJsonError::Unsupported)
    ))?;
    Ok(())
}

#[test]
fn source_proven_modular_output_rejects_nonidentity_and_forged_ast()
-> Result<(), String> {
    for (json, source) in [
        (NONMODULAR_OUTPUT_JSON, NONMODULAR_OUTPUT_SOURCE),
        (OVERFLOWING_OUTPUT_JSON, OVERFLOWING_OUTPUT_SOURCE),
    ] {
        check(matches!(
            canonical_guest_typed_ir_with_source(json, Some(source)),
            Err(FrontendJsonError::Unsupported)
        ))?;
    }

    let baseline: serde_json::Value = decode(MODULAR_OUTPUT_JSON)?;
    let nodes = nodes(&baseline)?;
    let addition = nodes
        .iter()
        .position(|node| {
            text_field(node, "kind") == Some("binary-expression")
                && text_field(node, "operation") == Some("+")
        })
        .ok_or("missing fixture token or node")?;
    let plus_literal = nodes
        .iter()
        .position(|node| {
            text_field(node, "kind") == Some("integer-literal")
                && text_field(node, "literal") == Some("256")
        })
        .ok_or("missing fixture token or node")?;
    let local = nodes
        .iter()
        .position(|node| {
            text_field(node, "kind") == Some("declaration-reference-expression")
                && text_field(node, "reference")
                    .is_some_and(|reference| reference.starts_with("current@"))
        })
        .ok_or("missing fixture token or node")?;
    for (index, field, replacement) in [
        (addition, "operation", "-"),
        (addition, "type", "u32"),
        (plus_literal, "literal", "257"),
        (plus_literal, "constant_integer", "257"),
        (local, "reference", "other@0"),
    ] {
        let mut forged = baseline.clone();
        set_node_field(
            &mut forged,
            index,
            field,
            serde_json::json!(replacement),
        )?;
        let refused =
            forged_ast_refused(&encode(&forged)?, MODULAR_OUTPUT_SOURCE);
        require(
            refused,
            format!("forged {field} at node {index} was admitted"),
        )?;
    }
    Ok(())
}

fn decode(bytes: &[u8]) -> Result<serde_json::Value, String> {
    serde_json::from_slice(bytes).map_err(|error| error.to_string())
}

fn encode(value: &serde_json::Value) -> Result<Vec<u8>, String> {
    serde_json::to_vec(value).map_err(|error| error.to_string())
}

fn nodes(value: &serde_json::Value) -> Result<&Vec<serde_json::Value>, String> {
    value
        .get("nodes")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| "missing fixture nodes".to_owned())
}

fn nodes_mut(
    value: &mut serde_json::Value,
) -> Result<&mut Vec<serde_json::Value>, String> {
    value
        .get_mut("nodes")
        .and_then(serde_json::Value::as_array_mut)
        .ok_or_else(|| "missing mutable fixture nodes".to_owned())
}

fn text_field<'value>(
    node: &'value serde_json::Value,
    field: &str,
) -> Option<&'value str> {
    node.get(field).and_then(serde_json::Value::as_str)
}

fn set_field(
    node: &mut serde_json::Value,
    field: &str,
    replacement: serde_json::Value,
) -> Result<(), String> {
    drop(
        node.as_object_mut()
            .ok_or("fixture node is not an object")?
            .insert(field.to_owned(), replacement),
    );
    Ok(())
}

fn set_node_field(
    value: &mut serde_json::Value,
    index: usize,
    field: &str,
    replacement: serde_json::Value,
) -> Result<(), String> {
    let node = nodes_mut(value)?
        .get_mut(index)
        .ok_or("missing mutation node")?;
    set_field(node, field, replacement)
}

fn edit_byte(
    source: &mut [u8],
    index: usize,
    replacement: u8,
) -> Result<(), String> {
    *source.get_mut(index).ok_or("missing mutation byte")? = replacement;
    Ok(())
}

fn edit_span(
    source: &mut [u8],
    start: usize,
    end: usize,
    replacement: &[u8],
) -> Result<(), String> {
    let region = source.get_mut(start..end).ok_or("missing mutation span")?;
    if region.len() != replacement.len() {
        return Err("mutation span width changed".to_owned());
    }
    region.copy_from_slice(replacement);
    Ok(())
}

fn require(condition: bool, detail: String) -> Result<(), String> {
    if condition {
        Ok(())
    } else {
        Err(detail)
    }
}

#[track_caller]
fn check(condition: bool) -> Result<(), String> {
    if condition {
        Ok(())
    } else {
        Err(format!(
            "fixture assertion failed at {}",
            std::panic::Location::caller()
        ))
    }
}

// A public signed-EOF refusal must not hide a defect in the private proof.
fn forged_ast_refused(bytes: &[u8], source: &[u8]) -> bool {
    matches!(
        super::canonical_source_byte_echo(bytes, Some(source)),
        Err(FrontendJsonError::Unsupported)
    ) && matches!(
        canonical_guest_typed_ir_with_source(bytes, Some(source)),
        Err(FrontendJsonError::Unsupported)
    )
}
