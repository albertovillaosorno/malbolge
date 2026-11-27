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
//   - Source-bound proof regressions for lazy C integer predicates.
// - Must-Not:
//   - Claim these hand-built preorder nodes are pinned Clang artifacts.
// - Allows:
//   - Inputs: exact source spans and syntactically valid pure AST trees.
//   - Outputs: finite-byte predicate proofs and conservative refusals.
//   - Side effects: none.
// - Split-When:
//   - The pinned frontend supports an independent whole-C golden fixture.
// - Merge-When:
//   - Source-checked conditional proof gains a dedicated test module.
// - Summary:
//   - Prove only evaluated logical and conditional C operands need values.
// - Description:
//   - Authenticate every subtree, including the skipped expression.
// - Usage:
//   - cargo test -p malbolge-c-frontend-json-adapter --lib lazy_byte_predicate
// - Defaults:
//   - Reachable division by zero rejects the entire predicate.

use super::predicate_fixture::{Fixture, binary, check_equal, literal, node};
use super::{LocalDeclaration, Node, TotalByteIfProof, partition_byte_domains};

type ByteProof = Option<TotalByteIfProof>;

fn check_domain<F>(
    proof: Option<TotalByteIfProof>,
    expected: (usize, Option<bool>),
    mut value: F,
) -> Result<(), String>
where
    F: FnMut(u8) -> i32,
{
    let (width, selected, values) =
        proof.ok_or("missing expected predicate proof")?;
    check_equal(&(width, selected), &expected)?;
    for (byte, actual) in (0u8..=u8::MAX).zip(values.iter()) {
        check_equal(actual, &Some(value(byte)))
            .map_err(|error| format!("predicate byte {byte}: {error}"))?;
    }
    Ok(())
}

fn logical_with_divisor(left: &str, operator: &str) -> Result<Fixture, String> {
    let source = format!("{left} {operator} 1 / 0");
    let right_start = left
        .len()
        .checked_add(operator.len())
        .and_then(|width| width.checked_add(2))
        .ok_or("right start overflow")?;
    let end = source.len();
    let nodes = vec![
        binary((2, 1), (0, end), operator)?,
        literal(3, 2, 0, left)?,
        binary((4, 2), (right_start, end), "/")?,
        literal(5, 4, right_start, "1")?,
        literal(
            6,
            4,
            end.checked_sub(1).ok_or("missing final literal")?,
            "0",
        )?,
    ];
    Ok((source, nodes))
}

fn predicate(source: &str, nodes: &[Node]) -> Result<ByteProof, String> {
    let conditional = node((1, 0), "if-statement", (0, 0), (None, None, None))?;
    let body = node((0, 0), "compound-statement", (0, 0), (None, None, None))?;
    Ok(super::prove_total_byte_if_predicate(
        nodes,
        &body,
        0,
        &conditional,
        None,
        Some(source.as_bytes()),
    ))
}

#[test]
fn lazy_logical_operators_admit_only_the_evaluated_side() -> Result<(), String>
{
    for (left, operator, selected) in [("1", "||", true), ("0", "&&", false)] {
        let (source, nodes) = logical_with_divisor(left, operator)?;
        check_domain(predicate(&source, &nodes)?, (5, Some(selected)), |_| {
            i32::from(selected)
        })?;
        let forged_source = source.replace(" / ", " * ");
        check_equal(&(predicate(&forged_source, &nodes)?), &(None))?;
    }
    Ok(())
}

#[test]
fn evaluated_invalid_logical_operands_still_refuse() -> Result<(), String> {
    for (left, operator) in [("0", "||"), ("1", "&&")] {
        let (source, nodes) = logical_with_divisor(left, operator)?;
        check_equal(&(predicate(&source, &nodes)?), &(None))?;
    }
    Ok(())
}

#[test]
fn ternary_selects_only_its_defined_pure_arm() -> Result<(), String> {
    let source = "1 ? 7 : 1 / 0";
    let nodes = vec![
        node(
            (2, 1),
            "conditional-expression",
            (0, 13),
            (None, None, None),
        )?,
        literal(3, 2, 0, "1")?,
        literal(4, 2, 4, "7")?,
        binary((5, 2), (8, 13), "/")?,
        literal(6, 5, 8, "1")?,
        literal(7, 5, 12, "0")?,
    ];
    check_domain(predicate(source, &nodes)?, (6, Some(true)), |_| 7i32)?;
    check_equal(&(predicate("0 ? 7 : 1 / 0", &nodes)?), &(None))?;
    Ok(())
}

fn live_local_cast(
    id: u32,
    parent: u32,
    start: usize,
) -> Result<[Node; 2], String> {
    let end = start.checked_add(7).ok_or("reference end overflow")?;
    let cast = node(
        (id, parent),
        "cast-expression",
        (start, end),
        (Some("lvalue-to-rvalue"), None, None),
    )?;
    let reference_id = id.checked_add(1).ok_or("reference id overflow")?;
    let reference = node(
        (reference_id, id),
        "declaration-reference-expression",
        (start, end),
        (None, None, Some("current@0")),
    )?;
    Ok([cast, reference])
}

fn live_division_guard(
    outer_operator: &str,
    left_operator: &str,
) -> Result<Fixture, String> {
    let source = format!(
        "current {left_operator} 0 {outer_operator} current / current == 1"
    );
    let division_start =
        source.find("current / current").ok_or("missing division")?;
    let right_start = division_start;
    let left_end = source
        .find(" 0 ")
        .ok_or("missing zero")?
        .checked_add(2)
        .ok_or("left end overflow")?;
    let division_end = division_start
        .checked_add(17)
        .ok_or("division end overflow")?;
    let denominator_start = division_start
        .checked_add(10)
        .ok_or("denominator start overflow")?;
    let source_end = source.len();
    let mut nodes = vec![
        binary((2, 1), (0, source_end), outer_operator)?,
        binary((3, 2), (0, left_end), left_operator)?,
    ];
    nodes.extend(live_local_cast(4, 3, 0)?);
    nodes.push(literal(
        6,
        3,
        left_end.checked_sub(1).ok_or("missing final literal")?,
        "0",
    )?);
    nodes.push(binary((7, 2), (right_start, source_end), "==")?);
    nodes.push(binary((8, 7), (division_start, division_end), "/")?);
    nodes.extend(live_local_cast(9, 8, division_start)?);
    nodes.extend(live_local_cast(11, 8, denominator_start)?);
    nodes.push(literal(
        13,
        7,
        source_end.checked_sub(1).ok_or("missing final literal")?,
        "1",
    )?);
    Ok((source, nodes))
}

fn live_predicate(source: &str, nodes: &[Node]) -> Result<ByteProof, String> {
    let input = node((100, 0), "call-expression", (0, 0), (None, None, None))?;
    let local = LocalDeclaration {
        declaration_end: 0,
        input: &input,
        line: 1,
        name: "current",
        variable_reference: String::from("current@0"),
    };
    let conditional = node((1, 0), "if-statement", (0, 0), (None, None, None))?;
    let body = node((0, 0), "compound-statement", (0, 0), (None, None, None))?;
    Ok(super::prove_total_byte_if_predicate(
        nodes,
        &body,
        0,
        &conditional,
        Some(&local),
        Some(source.as_bytes()),
    ))
}

#[test]
fn live_byte_short_circuit_proves_all_256_input_cases() -> Result<(), String> {
    for (outer, left, selected) in
        [("||", "==", Some(true)), ("&&", "!=", None)]
    {
        let (source, nodes) = live_division_guard(outer, left)?;
        check_domain(
            live_predicate(&source, &nodes)?,
            (12, selected),
            |byte| i32::from(outer == "||" || byte != 0),
        )?;
        check_equal(
            &(live_predicate(&source.replace(" / ", " * "), &nodes)?),
            &(None),
        )?;
    }
    Ok(())
}

#[test]
fn live_byte_reachable_zero_division_refuses() -> Result<(), String> {
    let (source, nodes) = live_division_guard("&&", "==")?;
    check_equal(&(live_predicate(&source, &nodes)?), &(None))?;
    Ok(())
}

fn live_ternary_guard(condition_operator: &str) -> Result<Fixture, String> {
    let source =
        format!("current {condition_operator} 0 ? 1 : current / current");
    let condition_end = source.find(" ? ").ok_or("missing ternary")?;
    let arm_start = condition_end.checked_add(3).ok_or("arm start overflow")?;
    let division_start =
        source.find("current / current").ok_or("missing division")?;
    let division_end = source.len();
    let mut nodes = vec![
        node(
            (2, 1),
            "conditional-expression",
            (0, division_end),
            (None, None, None),
        )?,
        binary((3, 2), (0, condition_end), condition_operator)?,
    ];
    nodes.extend(live_local_cast(4, 3, 0)?);
    nodes.push(literal(
        6,
        3,
        condition_end
            .checked_sub(1)
            .ok_or("missing final literal")?,
        "0",
    )?);
    nodes.push(literal(7, 2, arm_start, "1")?);
    nodes.push(binary((8, 2), (division_start, division_end), "/")?);
    nodes.extend(live_local_cast(9, 8, division_start)?);
    nodes.extend(live_local_cast(
        11,
        8,
        division_start
            .checked_add(10)
            .ok_or("denominator start overflow")?,
    )?);
    Ok((source, nodes))
}

#[test]
fn live_ternary_skips_division_exactly_at_zero_byte() -> Result<(), String> {
    let (source, nodes) = live_ternary_guard("==")?;
    check_domain(live_predicate(&source, &nodes)?, (11, Some(true)), |_| 1i32)?;
    let (invalid_source, invalid_nodes) = live_ternary_guard("!=")?;
    check_equal(&(live_predicate(&invalid_source, &invalid_nodes)?), &(None))?;
    check_equal(
        &(live_predicate(
            &invalid_source.replace(" / ", " + "),
            &invalid_nodes,
        )?),
        &(None),
    )?;
    Ok(())
}

#[test]
fn skipped_expression_still_requires_authentic_ast_and_pure_effects()
-> Result<(), String> {
    let (source, mut nodes) = logical_with_divisor("1", "||")?;
    let call = nodes.get_mut(2).ok_or("missing skipped call")?;
    call.kind = String::from("call-expression");
    call.reference = Some(String::from("external:putchar"));
    check_equal(&(predicate(&source, &nodes)?), &(None))?;

    let (operator_source, mut operator_nodes) =
        logical_with_divisor("1", "||")?;
    operator_nodes
        .get_mut(2)
        .ok_or("missing skipped operator")?
        .operation = Some(String::from("*"));
    check_equal(&(predicate(&operator_source, &operator_nodes)?), &(None))?;

    let (span_source, mut span_nodes) = logical_with_divisor("0", "&&")?;
    let begin = &mut span_nodes
        .get_mut(4)
        .ok_or("missing skipped span")?
        .span
        .begin;
    begin.column = begin.column.checked_add(1).ok_or("column overflow")?;
    check_equal(&(predicate(&span_source, &span_nodes)?), &(None))?;
    Ok(())
}

#[test]
fn live_skipped_divisor_must_refer_to_the_authenticated_local()
-> Result<(), String> {
    let (source, mut nodes) = live_division_guard("||", "==")?;
    nodes
        .get_mut(10)
        .ok_or("missing skipped reference")?
        .reference = Some(String::from("foreign@0"));
    check_equal(&(live_predicate(&source, &nodes)?), &(None))?;
    Ok(())
}

#[test]
fn branch_domains_partition() -> Result<(), String> {
    let mut active = [false; 256];
    let mut values = [None; 256];
    for (byte, (enabled, value)) in
        (0u8..=u8::MAX).zip(active.iter_mut().zip(values.iter_mut()))
    {
        *enabled = byte.is_multiple_of(2);
        *value = enabled.then_some(if byte.is_multiple_of(4) {
            0i32
        } else {
            -1i32
        });
    }
    let (then_bytes, else_bytes) =
        partition_byte_domains(Some(&active), Some(&values), None)
            .ok_or("defined reachable domain")?;
    for (byte, ((selected, skipped), enabled)) in (0u8..=u8::MAX)
        .zip(then_bytes.iter().zip(else_bytes.iter()).zip(active.iter()))
    {
        let expected = (
            *enabled && !byte.is_multiple_of(4),
            *enabled && byte.is_multiple_of(4),
        );
        if (*selected, *skipped) != expected {
            return Err(format!("invalid partition for byte {byte}"));
        }
    }
    if partition_byte_domains(None, Some(&values), None).is_some() {
        return Err("undefined reachable byte was accepted".into());
    }
    if partition_byte_domains(Some(&active), None, Some(true))
        != Some((active, [false; 256]))
        || partition_byte_domains(Some(&active), None, Some(false))
            != Some(([false; 256], active))
        || partition_byte_domains(Some(&active), None, None).is_some()
    {
        return Err("invalid static branch partition".into());
    }
    if partition_byte_domains(Some(&[false; 256]), Some(&[None; 256]), None)
        != Some(([false; 256], [false; 256]))
    {
        return Err("empty active domain was not preserved".into());
    }
    Ok(())
}
