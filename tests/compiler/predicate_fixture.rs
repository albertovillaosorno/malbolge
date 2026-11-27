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
//   - Checked assembly of synthetic source-predicate test fixtures.
// - Must-Not:
//   - Substitute synthetic nodes for pinned normalized frontend artifacts.
// - Allows:
//   - Inputs: explicit node identities, source offsets and metadata.
//   - Outputs: deserialized test nodes or explicit fixture errors.
//   - Side effects: none.
// - Split-When:
//   - A distinct source-provenance test needs different fixture semantics.
// - Merge-When:
//   - All synthetic source-proof tests use one checked fixture builder.

use core::fmt::Debug;

use serde_json::json;

use super::Node;

pub(super) type Fixture = (String, Vec<Node>);
pub(super) type NodeMetadata<'text> =
    (Option<&'text str>, Option<&'text str>, Option<&'text str>);

pub(super) fn check_equal<T>(actual: &T, expected: &T) -> Result<(), String>
where
    T: Debug + PartialEq,
{
    if actual == expected {
        Ok(())
    } else {
        Err(format!("actual {actual:?}, expected {expected:?}"))
    }
}

pub(super) fn node(
    (id, parent): (u32, u32),
    kind: &str,
    (start, end): (usize, usize),
    (operation, literal, reference): NodeMetadata<'_>,
) -> Result<Node, String> {
    let begin_column = start.checked_add(1).ok_or("begin column overflow")?;
    let end_column = end.checked_add(1).ok_or("end column overflow")?;
    serde_json::from_value(json!({
        "id": id,
        "parent": parent,
        "kind": kind,
        "type": "i32",
        "span": {
            "begin": {"byte": start, "line": 1, "column": begin_column},
            "end": {"byte": end, "line": 1, "column": end_column}
        },
        "operation": operation,
        "literal": literal,
        "constant_integer": literal,
        "reference": reference
    }))
    .map_err(|error| error.to_string())
}

pub(super) fn literal(
    id: u32,
    parent: u32,
    start: usize,
    spelling: &str,
) -> Result<Node, String> {
    node(
        (id, parent),
        "integer-literal",
        (
            start,
            start
                .checked_add(spelling.len())
                .ok_or("literal end overflow")?,
        ),
        (None, Some(spelling), None),
    )
}

pub(super) fn binary(
    identity: (u32, u32),
    span: (usize, usize),
    operation: &str,
) -> Result<Node, String> {
    node(
        identity,
        "binary-expression",
        span,
        (Some(operation), None, None),
    )
}
