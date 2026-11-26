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
//   - C expression grouping constraints on the closed source-bound AST.
// - Must-Not:
//   - Treat matching operator tokens alone as a proof of grouping.
// - Allows:
//   - Inputs: source-authenticated expression nodes and direct children.
//   - Outputs: agreement with C23 precedence and associativity.
// - Split-When:
//   - Full expression grammar is independently re-parsed from source.
// - Merge-When:
//   - Source-to-typed verification owns the expression grammar.
// - Summary:
//   - Refuse forged unparenthesized expression associations.

//! C23 operator grouping for source-authenticated normalized expressions.

use std::collections::BTreeMap;

use super::super::Node;

// Discriminants order the grammar levels from weakest (comma) to
// strongest (primary); declaration order is only lexical.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Binding {
    Additive = 11,
    Assignment = 1,
    BitwiseAnd = 7,
    BitwiseOr = 5,
    BitwiseXor = 6,
    Comma = 0,
    Conditional = 2,
    Equality = 8,
    LogicalAnd = 4,
    LogicalOr = 3,
    Multiplicative = 12,
    Postfix = 14,
    Prefix = 13,
    Primary = 15,
    Relational = 9,
    Shift = 10,
}

type Children<'node> = BTreeMap<u32, Vec<&'node Node>>;

fn binary_binding(operator: &str) -> Option<Binding> {
    Some(match operator {
        "," => Binding::Comma,
        "=" | "*=" | "/=" | "%=" | "+=" | "-=" | "<<=" | ">>=" | "&="
        | "^=" | "|=" => Binding::Assignment,
        "||" => Binding::LogicalOr,
        "&&" => Binding::LogicalAnd,
        "|" => Binding::BitwiseOr,
        "^" => Binding::BitwiseXor,
        "&" => Binding::BitwiseAnd,
        "==" | "!=" => Binding::Equality,
        "<" | "<=" | ">" | ">=" => Binding::Relational,
        "<<" | ">>" => Binding::Shift,
        "+" | "-" => Binding::Additive,
        "*" | "/" | "%" => Binding::Multiplicative,
        _ => return None,
    })
}

fn unary_binding(node: &Node, operand: &Node) -> Binding {
    if node.span.begin == operand.span.begin {
        Binding::Postfix
    } else {
        Binding::Prefix
    }
}

fn direct_children<'node, 'map>(
    node: &Node,
    children: &'map Children<'node>,
) -> &'map [&'node Node] {
    children.get(&node.id).map_or(&[][..], Vec::as_slice)
}

// Implicit conversions do not add syntax or parentheses. Follow their
// identical source spans to the underlying operator; strictly increasing
// IDs also make a malformed cyclic chain fail closed rather than recurse.
fn expression_binding<'node>(
    mut node: &'node Node,
    children: &Children<'node>,
) -> Option<Binding> {
    loop {
        let direct = direct_children(node, children);
        return match node.kind.as_str() {
            "binary-expression" | "compound-assignment-expression" => {
                binary_binding(node.operation.as_deref()?)
            },
            "conditional-expression" => Some(Binding::Conditional),
            "unary-expression" => {
                let [operand] = direct else {
                    return None;
                };
                Some(unary_binding(node, operand))
            },
            "cast-expression" => {
                let [operand] = direct else {
                    return None;
                };
                if node.span != operand.span {
                    return Some(Binding::Prefix);
                }
                if operand.id <= node.id {
                    return None;
                }
                node = operand;
                continue;
            },
            "call-expression" => Some(Binding::Postfix),
            "parenthesized-expression"
            | "integer-literal"
            | "character-literal"
            | "declaration-reference-expression" => Some(Binding::Primary),
            _ => None,
        };
    }
}

fn binary_operands_match(
    node: &Node,
    direct: &[&Node],
    children: &Children<'_>,
) -> Option<()> {
    let [left, right] = direct else {
        return None;
    };
    let binding = binary_binding(node.operation.as_deref()?)?;
    let left_binding = expression_binding(left, children)?;
    let right_binding = expression_binding(right, children)?;
    // Binary operators other than assignments associate left-to-right.
    // The assignment grammar has a unary-expression lhs and a recursively
    // nested assignment-expression rhs, hence right association.
    let matches = if binding == Binding::Assignment {
        left_binding >= Binding::Prefix && right_binding >= binding
    } else {
        left_binding >= binding && right_binding > binding
    };
    matches.then_some(())
}

fn unary_operand_matches(
    node: &Node,
    direct: &[&Node],
    children: &Children<'_>,
) -> Option<()> {
    let [operand] = direct else {
        return None;
    };
    let minimum = if node.kind == "cast-expression" {
        if node.span == operand.span {
            return Some(());
        }
        Binding::Prefix
    } else {
        unary_binding(node, operand)
    };
    (expression_binding(operand, children)? >= minimum).then_some(())
}

fn conditional_operands_match(
    direct: &[&Node],
    children: &Children<'_>,
) -> Option<()> {
    let [condition, middle, alternative] = direct else {
        return None;
    };
    // C's middle operand is a full expression (even a comma expression).
    // Its condition is a logical-or-expression; the alternative is another
    // conditional-expression, not a bare assignment or comma expression.
    let _: Binding = expression_binding(middle, children)?;
    (expression_binding(condition, children)? >= Binding::LogicalOr
        && expression_binding(alternative, children)? >= Binding::Conditional)
        .then_some(())
}

fn call_operands_match(
    direct: &[&Node],
    children: &Children<'_>,
) -> Option<()> {
    let (callee, arguments) = direct.split_first()?;
    if expression_binding(callee, children)? < Binding::Postfix {
        return None;
    }
    arguments
        .iter()
        .all(|argument| {
            expression_binding(argument, children)
                .is_some_and(|binding| binding >= Binding::Assignment)
        })
        .then_some(())
}

// Token coverage must already hold for every node. The additional local
// grammar constraints then establish the unparenthesized tree association.
pub(super) fn source_grouping_matches(
    node: &Node,
    direct: &[&Node],
    children: &Children<'_>,
) -> bool {
    match node.kind.as_str() {
        "binary-expression" | "compound-assignment-expression" => {
            binary_operands_match(node, direct, children).is_some()
        },
        "unary-expression" | "cast-expression" => {
            unary_operand_matches(node, direct, children).is_some()
        },
        "conditional-expression" => {
            conditional_operands_match(direct, children).is_some()
        },
        "call-expression" => call_operands_match(direct, children).is_some(),
        "variable-declaration" => match direct {
            [] => true,
            [initializer] => expression_binding(initializer, children)
                .is_some_and(|binding| binding >= Binding::Assignment),
            _ => false,
        },
        _ => true,
    }
}
