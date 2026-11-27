// Copyright:
//   - Copyright © 2026 Alberto Villa Osorno.
// SPDX-License-Identifier:
//   - Apache-2.0
// Confidential:
//   - false
// License-File:
//   - LICENSE
// Boundary-Contract:
// - Owns:
//   - Frozen canonical SSA and malformed source-tree refusal evidence.
// - Must-Not:
//   - Treat typed admission as executable guest publication.
// - Allows:
//   - Inputs: three pinned C23 sources and normalized Clang trees.
//   - Outputs: byte digest equality and exact rejection assertions.
// - Side effects: none.
// - Split-When:
//   - General source-locked conditional CFG validation supersedes this proof.
// - Merge-When:
//   - Generic signed-input conditional tests cover all three branch effects.

//! Frozen source and tree evidence for the three signed-EOF branches.

use std::mem::swap;

use serde_json::{Value, json};

use super::super::source_sha256::sha256;
use super::super::{
    FrontendGuestMode, FrontendJsonError, canonical_guest_typed_ir_with_source,
    source_digest,
};
use super::canonical_two_read_eof_branch;

const FIXTURES: [Fixture; 3] = [
    Fixture {
        digest: concat!(
            "63a1c3a80a160f52a8dd44f976c867b4",
            "a27242a153dccfd1746fe472815ec732"
        ),
        name: "marker",
        nodes: 42,
        normalized: include_bytes!(
            "c-frontend/golden/two_read_eof_branch_current.json"
        ),
        source: include_bytes!("c-frontend/accepted/two_read_eof_branch.c"),
        suffix: (41, "literal", "153"),
    },
    Fixture {
        digest: concat!(
            "c9300eb7f7ee48b9cb87c3c813692f93",
            "6173629fac996eeb4c84369a854a1ff8"
        ),
        name: "guarded",
        nodes: 45,
        normalized: include_bytes!(
            "c-frontend/golden/guarded_third_read_current.json"
        ),
        source: include_bytes!("c-frontend/accepted/guarded_third_read.c"),
        suffix: (42, "reference", "external:putchar"),
    },
    Fixture {
        digest: concat!(
            "42d87e44fe3a71c2955bacd8420cebd9",
            "e20dc424c634257fc1c17644739073b3"
        ),
        name: "echo",
        nodes: 51,
        normalized: include_bytes!(
            "c-frontend/golden/second_echo_eof_branch_current.json"
        ),
        source: include_bytes!("c-frontend/accepted/second_echo_eof_branch.c"),
        suffix: (46, "reference", "first@904"),
    },
];

struct Fixture {
    digest: &'static str,
    name: &'static str,
    nodes: usize,
    normalized: &'static [u8],
    source: &'static [u8],
    suffix: (usize, &'static str, &'static str),
}

fn nodes(tree: &mut Value) -> Result<&mut Vec<Value>, String> {
    tree.get_mut("nodes")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| "missing source AST nodes".to_owned())
}

fn parse(fixture: &Fixture) -> Result<Value, String> {
    serde_json::from_slice(fixture.normalized)
        .map_err(|error| error.to_string())
}

fn refuse(fixture: &Fixture, tree: &Value, label: &str) -> Result<(), String> {
    let payload =
        serde_json::to_vec(tree).map_err(|error| error.to_string())?;
    let direct = canonical_two_read_eof_branch(&payload, fixture.source);
    let outer =
        canonical_guest_typed_ir_with_source(&payload, Some(fixture.source));
    if direct != Err(FrontendJsonError::Unsupported)
        || outer != Err(FrontendJsonError::Unsupported)
    {
        return Err(format!(
            "{} {label}: direct={direct:?}, outer={outer:?}",
            fixture.name
        ));
    }
    Ok(())
}

#[test]
fn frozen_two_read_branch_wires_are_byte_identical() -> Result<(), String> {
    for fixture in &FIXTURES {
        let mut tree = parse(fixture)?;
        let (wire, mode) = canonical_guest_typed_ir_with_source(
            fixture.normalized,
            Some(fixture.source),
        )
        .map_err(|error| format!("{}: {error:?}", fixture.name))?;
        let expected = source_digest(fixture.digest)
            .map_err(|error| format!("{error:?}"))?;
        if mode != FrontendGuestMode::TwoReadEofBranch
            || nodes(&mut tree)?.len() != fixture.nodes
            || sha256(&wire) != expected
        {
            return Err(format!("{}: frozen typed wire changed", fixture.name));
        }
    }
    Ok(())
}

#[test]
fn branch_rejects_forged_effects_and_node_sequence() -> Result<(), String> {
    for fixture in &FIXTURES {
        let original = parse(fixture)?;
        let (index, field, replacement) = fixture.suffix;
        for (site, attribute, value) in [
            (0, "inline_specified", json!(true)),
            (3, "storage_duration", json!("static")),
            (4, "reference", json!("external:putchar")),
            (11, "operation", json!("!=")),
            (15, "constant_integer", json!("-2")),
            (22, "reference", json!("external:putchar")),
            (26, "operation", json!("!=")),
            (27, "parent", json!(2i32)),
            (27, "id", json!(27i32)),
            (index, field, json!(replacement)),
        ] {
            let mut forged = original.clone();
            let entry = nodes(&mut forged)?
                .get_mut(site)
                .and_then(Value::as_object_mut)
                .ok_or("missing node")?;
            let _prior = entry.insert(attribute.to_owned(), value);
            refuse(fixture, &forged, attribute)?;
        }
        refuse_sequence(fixture, &original)?;
    }
    Ok(())
}

fn refuse_sequence(fixture: &Fixture, original: &Value) -> Result<(), String> {
    let mut truncated = original.clone();
    let _last = nodes(&mut truncated)?.pop().ok_or("empty AST")?;
    refuse(fixture, &truncated, "truncated")?;
    let mut appended = original.clone();
    let appended_nodes = nodes(&mut appended)?;
    let last = appended_nodes.last().cloned().ok_or("empty AST")?;
    appended_nodes.push(last);
    refuse(fixture, &appended, "duplicated final node")?;
    let mut reordered = original.clone();
    let [_, left, right, ..] = nodes(&mut reordered)?.as_mut_slice() else {
        return Err("missing first compound nodes".to_owned());
    };
    swap(left, right);
    refuse(fixture, &reordered, "permuted nodes")
}

#[test]
fn branch_rejects_malformed_source_positions() -> Result<(), String> {
    for fixture in &FIXTURES {
        let original = parse(fixture)?;
        let last = fixture.nodes.checked_sub(1).ok_or("empty fixture")?;
        for (index, boundary, coordinate, replacement) in [
            (0, "begin", "byte", u32::MAX),
            (0, "end", "byte", 0),
            (4, "begin", "line", 0),
            (4, "begin", "column", u32::MAX),
            (last, "end", "byte", u32::MAX),
            (last, "end", "line", 0),
            (last, "end", "column", 0),
        ] {
            let mut forged = original.clone();
            let actual = nodes(&mut forged)?
                .get_mut(index)
                .and_then(|node| node.get_mut("span"))
                .and_then(|span| span.get_mut(boundary))
                .and_then(|position| position.get_mut(coordinate))
                .ok_or("missing source coordinate")?;
            *actual = json!(replacement);
            refuse(fixture, &forged, coordinate)?;
        }
    }
    Ok(())
}
