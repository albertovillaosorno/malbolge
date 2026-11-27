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
//   - Source-backed finite induction short-circuit proof regressions.
// - Must-Not:
//   - Claim synthetic preorder nodes replace pinned frontend guest evidence.
// - Allows:
//   - Inputs: authenticated pure C expression trees and loop counter values.
//   - Outputs: source-time branch decisions or conservative refusals.
//   - Side effects: none.
// - Split-When:
//   - General dynamic C expression evaluation replaces static proof.
// - Merge-When:
//   - Normalized loop regression tests own the same lazy proof contract.
// - Summary:
//   - Unselected pure induction operands need no defined runtime value.
// - Description:
//   - Require source and node identity even for an overflowing skipped arm.
// - Usage:
//   - cargo test -p malbolge-c-frontend-json-adapter --lib induction_lazy
// - Defaults:
//   - Selected signed overflow rejects source-time branch projection.

use super::predicate_fixture::{Fixture, binary, check_equal, literal, node};
use super::{
    MAX_STATIC_PREDICATE_DEPTH, Node, StaticInduction, StaticValueLocation,
    prove_induction_predicate, prove_skipped_induction_shape,
    prove_static_predicate,
};

type InductionProof = Option<(usize, bool)>;

fn counter_cast(id: u32, parent: u32, start: usize) -> Result<Node, String> {
    node(
        (id, parent),
        "cast-expression",
        (
            start,
            start.checked_add(1).ok_or("fixture offset overflow")?,
        ),
        (Some("lvalue-to-rvalue"), None, None),
    )
}

fn counter_reference(
    id: u32,
    parent: u32,
    start: usize,
) -> Result<Node, String> {
    node(
        (id, parent),
        "declaration-reference-expression",
        (
            start,
            start.checked_add(1).ok_or("fixture offset overflow")?,
        ),
        (None, None, Some("i@0")),
    )
}

fn guard(
    source: &str,
    nodes: &[Node],
    counter: i32,
) -> Result<InductionProof, String> {
    let if_node = node(
        (1, 0),
        "if-statement",
        (0, source.len()),
        (None, None, None),
    )?;
    Ok(prove_induction_predicate(
        nodes,
        &if_node,
        &StaticInduction {
            name: "i",
            outer: None,
            outermost: None,
            reference: "i@0",
            source: Some(source.as_bytes()),
            unsigned: false,
            value: counter,
        },
    ))
}

fn logical_guard(lhs: &str, op: &str) -> Result<Fixture, String> {
    let source = format!("if (i {lhs} 0 {op} i + 2147483647 == 2147483647)");
    let left_start = 4;
    let left_end = source
        .find(&format!(" {op} "))
        .ok_or("missing fixture token")?;
    let right_start = left_end
        .checked_add(op.len())
        .and_then(|width| width.checked_add(2))
        .ok_or("right start overflow")?;
    let arithmetic_end = right_start
        .checked_add("i + 2147483647".len())
        .ok_or("arithmetic end overflow")?;
    let right_end = source
        .len()
        .checked_sub(1)
        .ok_or("missing closing delimiter")?;
    let nodes = vec![
        binary((2, 1), (4, right_end), op)?,
        binary((3, 2), (left_start, left_end), lhs)?,
        counter_cast(4, 3, left_start)?,
        counter_reference(5, 4, left_start)?,
        literal(
            6,
            3,
            left_end.checked_sub(1).ok_or("fixture offset underflow")?,
            "0",
        )?,
        binary((7, 2), (right_start, right_end), "==")?,
        binary((8, 7), (right_start, arithmetic_end), "+")?,
        counter_cast(9, 8, right_start)?,
        counter_reference(10, 9, right_start)?,
        literal(
            11,
            8,
            right_start
                .checked_add(4)
                .ok_or("fixture offset overflow")?,
            "2147483647",
        )?,
        literal(
            12,
            7,
            arithmetic_end
                .checked_add(4)
                .ok_or("fixture offset overflow")?,
            "2147483647",
        )?,
    ];
    Ok((source, nodes))
}

#[test]
fn induction_logical_skips_overflow_only_on_unselected_path()
-> Result<(), String> {
    // In the valid C loop i=0,1 the RHS is defined only for i=0.
    // Each path selects it exactly when arithmetic is defined.
    for (lhs, op, second_trip) in [("!=", "||", true), ("==", "&&", false)] {
        let (source, nodes) = logical_guard(lhs, op)?;
        check_equal(&(guard(&source, &nodes, 0)?), &(Some((11, true))))?;
        check_equal(&(guard(&source, &nodes, 1)?), &(Some((11, second_trip))))?;
    }
    Ok(())
}

#[test]
fn induction_logical_rejects_executed_overflow_and_source_forgery()
-> Result<(), String> {
    for (lhs, op) in [("==", "||"), ("!=", "&&")] {
        let (source, nodes) = logical_guard(lhs, op)?;
        check_equal(&(guard(&source, &nodes, 1)?), &(None))?;
    }
    let (source, mut nodes) = logical_guard("!=", "||")?;
    check_equal(&(guard(&source.replace(" + ", " - "), &nodes, 1)?), &(None))?;
    check_equal(
        &(guard(&source.replace(" || ", " && "), &nodes, 1)?),
        &(None),
    )?;
    nodes
        .get_mut(9)
        .ok_or("missing induction reference")?
        .reference = Some(String::from("foreign@0"));
    check_equal(&(guard(&source, &nodes, 1)?), &(None))?;
    Ok(())
}

fn ternary_guard(lhs: &str) -> Result<Fixture, String> {
    let source = format!("if (i {lhs} 0 ? 1 : i + 2147483647 == 2147483647)");
    let condition_end = source.find(" ? ").ok_or("missing fixture token")?;
    let true_start = condition_end
        .checked_add(3)
        .ok_or("fixture offset overflow")?;
    let false_start = source
        .find("i + 2147483647")
        .ok_or("missing fixture token")?;
    let arithmetic_end = false_start
        .checked_add("i + 2147483647".len())
        .ok_or("arithmetic end overflow")?;
    let end = source
        .len()
        .checked_sub(1)
        .ok_or("missing closing delimiter")?;
    let nodes = vec![
        node(
            (2, 1),
            "conditional-expression",
            (4, end),
            (None, None, None),
        )?,
        binary((3, 2), (4, condition_end), lhs)?,
        counter_cast(4, 3, 4)?,
        counter_reference(5, 4, 4)?,
        literal(
            6,
            3,
            condition_end
                .checked_sub(1)
                .ok_or("fixture offset underflow")?,
            "0",
        )?,
        literal(7, 2, true_start, "1")?,
        binary((8, 2), (false_start, end), "==")?,
        binary((9, 8), (false_start, arithmetic_end), "+")?,
        counter_cast(10, 9, false_start)?,
        counter_reference(11, 10, false_start)?,
        literal(
            12,
            9,
            false_start
                .checked_add(4)
                .ok_or("fixture offset overflow")?,
            "2147483647",
        )?,
        literal(
            13,
            8,
            arithmetic_end
                .checked_add(4)
                .ok_or("fixture offset overflow")?,
            "2147483647",
        )?,
    ];
    Ok((source, nodes))
}

#[test]
fn induction_ternary_authenticates_both_arms_but_selects_one_value()
-> Result<(), String> {
    let (source, nodes) = ternary_guard("!=")?;
    check_equal(&(guard(&source, &nodes, 0)?), &(Some((12, true))))?;
    check_equal(&(guard(&source, &nodes, 1)?), &(Some((12, true))))?;
    check_equal(&(guard(&source.replace(" ? ", " + "), &nodes, 1)?), &(None))?;
    check_equal(&(guard(&source.replace(" : ", " + "), &nodes, 1)?), &(None))?;
    let (invalid_source, invalid_nodes) = ternary_guard("==")?;
    check_equal(&(guard(&invalid_source, &invalid_nodes, 1)?), &(None))?;
    Ok(())
}

fn ternary_true_arm_guard(lhs: &str) -> Result<Fixture, String> {
    let source = format!("if (i {lhs} 0 ? i + 2147483647 == 2147483647 : 1)");
    let condition_end = source.find(" ? ").ok_or("missing fixture token")?;
    let true_start = condition_end
        .checked_add(3)
        .ok_or("fixture offset overflow")?;
    let arithmetic_end = true_start
        .checked_add("i + 2147483647".len())
        .ok_or("arithmetic end overflow")?;
    let true_end = source.find(" : ").ok_or("missing fixture token")?;
    let false_start =
        true_end.checked_add(3).ok_or("fixture offset overflow")?;
    let end = source
        .len()
        .checked_sub(1)
        .ok_or("missing closing delimiter")?;
    let nodes = vec![
        node(
            (2, 1),
            "conditional-expression",
            (4, end),
            (None, None, None),
        )?,
        binary((3, 2), (4, condition_end), lhs)?,
        counter_cast(4, 3, 4)?,
        counter_reference(5, 4, 4)?,
        literal(
            6,
            3,
            condition_end
                .checked_sub(1)
                .ok_or("fixture offset underflow")?,
            "0",
        )?,
        binary((7, 2), (true_start, true_end), "==")?,
        binary((8, 7), (true_start, arithmetic_end), "+")?,
        counter_cast(9, 8, true_start)?,
        counter_reference(10, 9, true_start)?,
        literal(
            11,
            8,
            true_start.checked_add(4).ok_or("fixture offset overflow")?,
            "2147483647",
        )?,
        literal(
            12,
            7,
            arithmetic_end
                .checked_add(4)
                .ok_or("fixture offset overflow")?,
            "2147483647",
        )?,
        literal(13, 2, false_start, "1")?,
    ];
    Ok((source, nodes))
}

#[test]
fn induction_ternary_can_skip_overflow_in_first_arm_too() -> Result<(), String>
{
    let (source, nodes) = ternary_true_arm_guard("==")?;
    check_equal(&(guard(&source, &nodes, 0)?), &(Some((12, true))))?;
    check_equal(&(guard(&source, &nodes, 1)?), &(Some((12, true))))?;
    let (invalid_source, invalid_nodes) = ternary_true_arm_guard("!=")?;
    check_equal(&(guard(&invalid_source, &invalid_nodes, 1)?), &(None))?;
    Ok(())
}

fn prefix_guard(grouped: bool) -> Result<Fixture, String> {
    let source = if grouped {
        "if ((i))"
    } else {
        "if (!i)"
    };
    let kind = if grouped {
        "parenthesized-expression"
    } else {
        "unary-expression"
    };
    let end = if grouped {
        7
    } else {
        6
    };
    let operation = if grouped {
        None
    } else {
        Some("!")
    };
    let nodes = vec![
        node((2, 1), kind, (4, end), (operation, None, None))?,
        counter_cast(3, 2, 5)?,
        counter_reference(4, 3, 5)?,
    ];
    Ok((String::from(source), nodes))
}

#[test]
fn induction_prefix_proofs_bind_source_punctuation() -> Result<(), String> {
    let (not_source, not_nodes) = prefix_guard(false)?;
    check_equal(&(guard(&not_source, &not_nodes, 0)?), &(Some((3, true))))?;
    check_equal(&(guard(&not_source, &not_nodes, 1)?), &(Some((3, false))))?;
    // A valid same-width C unary plus cannot inherit the Clang ! decision.
    check_equal(
        &(guard(&not_source.replace('!', "+"), &not_nodes, 0)?),
        &(None),
    )?;
    let (group_source, group_nodes) = prefix_guard(true)?;
    check_equal(
        &(guard(&group_source, &group_nodes, 0)?),
        &(Some((3, false))),
    )?;
    check_equal(
        &(guard(&group_source, &group_nodes, 1)?),
        &(Some((3, true))),
    )?;
    check_equal(
        &(guard(&group_source.replace("((", "(["), &group_nodes, 1)?),
        &(None),
    )?;
    check_equal(
        &(guard(&group_source.replace("))", "])"), &group_nodes, 1)?),
        &(None),
    )?;
    Ok(())
}

#[test]
fn induction_constant_subtrees_must_match_original_source_bytes()
-> Result<(), String> {
    let integer = vec![literal(2, 1, 4, "1")?];
    check_equal(&(guard("if (1)", &integer, 0)?), &(Some((1, true))))?;
    check_equal(&(guard("if (0)", &integer, 0)?), &(None))?;

    let mut comparison_node = binary((2, 1), (4, 10), "==")?;
    comparison_node.constant_integer = Some(String::from("1"));
    let comparison_tree = vec![
        comparison_node,
        literal(3, 2, 4, "1")?,
        literal(4, 2, 9, "1")?,
    ];
    check_equal(
        &(guard("if (1 == 1)", &comparison_tree, 0)?),
        &(Some((3, true))),
    )?;
    check_equal(&(guard("if (1 != 1)", &comparison_tree, 0)?), &(None))?;
    check_equal(&(guard("if (0 == 1)", &comparison_tree, 0)?), &(None))?;
    Ok(())
}

#[test]
fn induction_nested_static_subtrees_refuse_forgery() -> Result<(), String> {
    let mut not_node =
        node((2, 1), "unary-expression", (4, 6), (Some("!"), None, None))?;
    not_node.constant_integer = Some(String::from("0"));
    let not_tree = vec![not_node, literal(3, 2, 5, "1")?];
    check_equal(&(guard("if (!1)", &not_tree, 0)?), &(Some((2, false))))?;
    check_equal(&(guard("if (+1)", &not_tree, 0)?), &(None))?;

    let mut outer_node = binary((2, 1), (4, 15), "==")?;
    outer_node.constant_integer = Some(String::from("1"));
    let mut nested_node = binary((3, 2), (4, 10), "==")?;
    nested_node.constant_integer = Some(String::from("1"));
    let nested_tree = vec![
        outer_node,
        nested_node,
        literal(4, 3, 4, "1")?,
        literal(5, 3, 9, "1")?,
        literal(6, 2, 14, "1")?,
    ];
    check_equal(
        &(guard("if (1 == 1 == 1)", &nested_tree, 0)?),
        &(Some((5, true))),
    )?;
    check_equal(&(guard("if (1 == 1 == 0)", &nested_tree, 0)?), &(None))?;
    check_equal(&(guard("if (1 != 1 == 1)", &nested_tree, 0)?), &(None))?;
    check_equal(&(guard("if (1 == 1 && 1)", &nested_tree, 0)?), &(None))?;
    Ok(())
}

#[test]
fn source_backed_static_if_must_not_fall_back_to_unchecked_ast()
-> Result<(), String> {
    let conditional = node((1, 0), "if-statement", (0, 6), (None, None, None))?;
    let integer = vec![literal(2, 1, 4, "1")?];
    for (source, expected) in [("if (1)", Some((1, true))), ("if (0)", None)] {
        check_equal(
            &(prove_static_predicate(
                &integer,
                &conditional,
                Some(&StaticInduction {
                    name: "i",
                    outer: None,
                    outermost: None,
                    reference: "i@0",
                    source: Some(source.as_bytes()),
                    unsigned: false,
                    value: 0,
                }),
            )),
            &(expected),
        )?;
    }
    Ok(())
}

#[test]
fn source_backed_static_logical_keeps_a_proven_constant_fallback()
-> Result<(), String> {
    let conditional =
        node((1, 0), "if-statement", (0, 11), (None, None, None))?;
    let mut logical = binary((2, 1), (4, 10), "&&")?;
    logical.constant_integer = Some(String::from("1"));
    let nodes = vec![logical, literal(3, 2, 4, "1")?, literal(4, 2, 9, "1")?];
    for (source, expected) in [
        ("if (1 && 1)", Some((3, true))),
        ("if (1 || 1)", None),
        ("if (1 && 0)", None),
    ] {
        check_equal(
            &(prove_static_predicate(
                &nodes,
                &conditional,
                Some(&StaticInduction {
                    name: "i",
                    outer: None,
                    outermost: None,
                    reference: "i@0",
                    source: Some(source.as_bytes()),
                    unsigned: false,
                    value: 0,
                }),
            )),
            &(expected),
        )?;
    }
    Ok(())
}

// Division by zero is undefined only when this pure C operand executes.
// All of the node, token, and loop-local bindings still need authentication.
fn zero_divisor_logical_guard(
    lhs: &str,
    operator: &str,
) -> Result<Fixture, String> {
    let source = format!("if ({lhs} {operator} i / 0)");
    let right_start = 4usize
        .checked_add(lhs.len())
        .and_then(|width| width.checked_add(operator.len()))
        .and_then(|width| width.checked_add(2))
        .ok_or("right start overflow")?;
    let end = source
        .len()
        .checked_sub(1)
        .ok_or("missing closing delimiter")?;
    Ok((source, vec![
        binary((2, 1), (4, end), operator)?,
        literal(3, 2, 4, lhs)?,
        binary((4, 2), (right_start, end), "/")?,
        counter_cast(5, 4, right_start)?,
        counter_reference(6, 5, right_start)?,
        literal(
            7,
            4,
            right_start
                .checked_add(4)
                .ok_or("fixture offset overflow")?,
            "0",
        )?,
    ]))
}

#[test]
fn unexecuted_zero_division_is_pure_and_does_not_need_a_value()
-> Result<(), String> {
    for (lhs, operator, expected) in [("1", "||", true), ("0", "&&", false)] {
        let (source, nodes) = zero_divisor_logical_guard(lhs, operator)?;
        for counter in [0i32, 1i32, -1i32, i32::MAX] {
            check_equal(
                &(guard(&source, &nodes, counter)?),
                &(Some((6, expected))),
            )?;
        }
        check_equal(
            &(guard(&source.replace(" / ", " + "), &nodes, 0)?),
            &(None),
        )?;
        check_equal(
            &(guard(&source.replace("i /", "j /"), &nodes, 0)?),
            &(None),
        )?;
        let (_, mut forged) = zero_divisor_logical_guard(lhs, operator)?;
        forged
            .get_mut(4)
            .ok_or("missing skipped reference")?
            .reference = Some(String::from("foreign@0"));
        check_equal(&(guard(&source, &forged, 0)?), &(None))?;
    }
    Ok(())
}

#[test]
fn executed_zero_division_still_refuses_before_selecting_guest_effects()
-> Result<(), String> {
    for (lhs, operator) in [("0", "||"), ("1", "&&")] {
        let (source, nodes) = zero_divisor_logical_guard(lhs, operator)?;
        for counter in [0i32, 1i32, -1i32] {
            check_equal(&(guard(&source, &nodes, counter)?), &(None))?;
        }
    }
    Ok(())
}

fn zero_divisor_ternary_guard(skip_true: bool) -> Result<Fixture, String> {
    let (source, nodes) = if skip_true {
        ("if (0 ? i / 0 : 1)", vec![
            node(
                (2, 1),
                "conditional-expression",
                (4, 17),
                (None, None, None),
            )?,
            literal(3, 2, 4, "0")?,
            binary((4, 2), (8, 13), "/")?,
            counter_cast(5, 4, 8)?,
            counter_reference(6, 5, 8)?,
            literal(7, 4, 12, "0")?,
            literal(8, 2, 16, "1")?,
        ])
    } else {
        ("if (1 ? 1 : i / 0)", vec![
            node(
                (2, 1),
                "conditional-expression",
                (4, 17),
                (None, None, None),
            )?,
            literal(3, 2, 4, "1")?,
            literal(4, 2, 8, "1")?,
            binary((5, 2), (12, 17), "/")?,
            counter_cast(6, 5, 12)?,
            counter_reference(7, 6, 12)?,
            literal(8, 5, 16, "0")?,
        ])
    };
    Ok((String::from(source), nodes))
}

#[test]
fn unselected_ternary_arm_allows_pure_undefined_division() -> Result<(), String>
{
    for skip_true in [true, false] {
        let (source, nodes) = zero_divisor_ternary_guard(skip_true)?;
        check_equal(&(guard(&source, &nodes, 0)?), &(Some((7, true))))?;
        check_equal(&(guard(&source, &nodes, i32::MIN)?), &(Some((7, true))))?;
        check_equal(
            &(guard(&source.replace(" / ", " * "), &nodes, 1)?),
            &(None),
        )?;
        let (_, mut forged) = zero_divisor_ternary_guard(skip_true)?;
        let reference_index = if skip_true {
            4
        } else {
            5
        };
        forged
            .get_mut(reference_index)
            .ok_or("missing skipped reference")?
            .reference = Some(String::from("foreign@0"));
        check_equal(&(guard(&source, &forged, 1)?), &(None))?;
    }
    Ok(())
}

#[test]
fn skipped_comparison_with_zero_divisor_does_not_require_a_value()
-> Result<(), String> {
    let source = "if (1 || i / 0 == 1)";
    let nodes = vec![
        binary((2, 1), (4, 19), "||")?,
        literal(3, 2, 4, "1")?,
        binary((4, 2), (9, 19), "==")?,
        binary((5, 4), (9, 14), "/")?,
        counter_cast(6, 5, 9)?,
        counter_reference(7, 6, 9)?,
        literal(8, 5, 13, "0")?,
        literal(9, 4, 18, "1")?,
    ];
    check_equal(&(guard(source, &nodes, 0)?), &(Some((8, true))))?;
    check_equal(
        &(guard(&source.replace(" || ", " && "), &nodes, 0)?),
        &(None),
    )?;
    check_equal(
        &(guard(&source.replace(" == ", " != "), &nodes, 0)?),
        &(None),
    )?;
    check_equal(
        &(guard(&source.replace(" / 0", " / 1"), &nodes, 0)?),
        &(None),
    )?;
    check_equal(
        &(guard(&source.replace(" == 1", " == 2"), &nodes, 0)?),
        &(None),
    )?;
    Ok(())
}

#[test]
fn skipped_grouped_comparison_still_authenticates_parentheses()
-> Result<(), String> {
    let source = "if (1 || (i / 0 == 1))";
    let nodes = vec![
        binary((2, 1), (4, 21), "||")?,
        literal(3, 2, 4, "1")?,
        node(
            (4, 2),
            "parenthesized-expression",
            (9, 21),
            (None, None, None),
        )?,
        binary((5, 4), (10, 20), "==")?,
        binary((6, 5), (10, 15), "/")?,
        counter_cast(7, 6, 10)?,
        counter_reference(8, 7, 10)?,
        literal(9, 6, 14, "0")?,
        literal(10, 5, 19, "1")?,
    ];
    check_equal(&(guard(source, &nodes, 0)?), &(Some((9, true))))?;
    check_equal(
        &(guard(&source.replace("(i /", "[i /"), &nodes, 0)?),
        &(None),
    )?;
    check_equal(&(guard(&source.replace("1))", "1])"), &nodes, 0)?), &(None))?;
    check_equal(
        &(guard(&source.replace(" || ", " && "), &nodes, 0)?),
        &(None),
    )?;
    Ok(())
}

#[test]
fn skipped_negation_and_grouping_validate_both_source_delimiters()
-> Result<(), String> {
    let source = "if (1 || !(i / 0 == 1))";
    let nodes = vec![
        binary((2, 1), (4, 22), "||")?,
        literal(3, 2, 4, "1")?,
        node((4, 2), "unary-expression", (9, 22), (Some("!"), None, None))?,
        node(
            (5, 4),
            "parenthesized-expression",
            (10, 22),
            (None, None, None),
        )?,
        binary((6, 5), (11, 21), "==")?,
        binary((7, 6), (11, 16), "/")?,
        counter_cast(8, 7, 11)?,
        counter_reference(9, 8, 11)?,
        literal(10, 7, 15, "0")?,
        literal(11, 6, 20, "1")?,
    ];
    check_equal(&(guard(source, &nodes, 0)?), &(Some((10, true))))?;
    check_equal(&(guard(&source.replace("!(i", "+(i"), &nodes, 0)?), &(None))?;
    check_equal(&(guard(&source.replace("1))", "1])"), &nodes, 0)?), &(None))?;
    check_equal(
        &(guard(&source.replace(" || ", " && "), &nodes, 0)?),
        &(None),
    )?;
    Ok(())
}

#[test]
fn skipped_shape_keeps_the_induction_expression_depth_budget()
-> Result<(), String> {
    let (source, nodes) = zero_divisor_logical_guard("1", "||")?;
    let location = StaticValueLocation {
        column: 10,
        depth: MAX_STATIC_PREDICATE_DEPTH,
        id: 4,
        line: 1,
        parent: 2,
        start: 9,
    };
    let induction = StaticInduction {
        name: "i",
        outer: None,
        outermost: None,
        reference: "i@0",
        source: Some(source.as_bytes()),
        unsigned: false,
        value: 0,
    };
    check_equal(
        &(prove_skipped_induction_shape(
            nodes.get(2..).ok_or("missing skipped subtree")?,
            location,
            &induction,
        )),
        &(None),
    )?;
    Ok(())
}

#[test]
fn induction_literal_operands_bind_original_source_bytes() -> Result<(), String>
{
    let comparison = vec![
        binary((2, 1), (4, 10), "==")?,
        counter_cast(3, 2, 4)?,
        counter_reference(4, 3, 4)?,
        literal(5, 2, 9, "1")?,
    ];
    check_equal(&(guard("if (i == 1)", &comparison, 1)?), &(Some((4, true))))?;
    check_equal(&(guard("if (i == 2)", &comparison, 1)?), &(None))?;

    let arithmetic = vec![
        binary((2, 1), (4, 9), "+")?,
        counter_cast(3, 2, 4)?,
        counter_reference(4, 3, 4)?,
        literal(5, 2, 8, "1")?,
    ];
    check_equal(&(guard("if (i + 1)", &arithmetic, 0)?), &(Some((4, true))))?;
    check_equal(&(guard("if (i + 0)", &arithmetic, 0)?), &(None))?;
    Ok(())
}
