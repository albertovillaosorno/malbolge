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
//   - Nested guard-domain preservation across source-authenticated C arms.
// - Must-Not:
//   - Assume that an inactive expression preserves an unknown guest byte.
// - Allows:
//   - Inputs: original C23 source and pinned Clang normalized JSON.
//   - Outputs: four source-bound guest input/output effects or refusal.
//   - Side effects: none.
// - Split-When:
//   - Dynamic guest arithmetic and branch lowering are implemented.
// - Merge-When:
//   - Nested guard proof shares complete domain constraints with siblings.
// - Summary:
//   - Prove all 256 C paths, reject a changed reachable byte.

use serde_json::{Value, json};

use super::guarded_byte_fixture::{
    FixtureResult, check_guarded_trace, check_refusal, mutate_node,
    replace_source_token, text_field,
};

const SOURCE: &[u8] =
    include_bytes!("c-frontend/accepted/unsigned_nested_guarded_live_input.c");
const JSON: &[u8] =
    include_bytes!("c-frontend/golden/unsigned_nested_guarded_live_input.json");

#[test]
fn nested_guards_prove_live_byte_identity_on_every_reachable_path()
-> FixtureResult {
    check_guarded_trace(JSON, SOURCE, 1)
}

#[test]
fn nested_guards_refuse_reachable_source_and_clang_mismatches() -> FixtureResult
{
    let changed = replace_source_token(
        SOURCE,
        b"current - (current & 3) + 3",
        b"current - (current & 3) + 2",
    )?;
    check_refusal(JSON, &changed)?;
    let altered = mutate_node(
        JSON,
        (
            |node| {
                text_field(node, "kind") == Some("binary-expression")
                    && text_field(node, "operation") == Some("-")
                    && node.pointer("/span/begin/line").and_then(Value::as_u64)
                        == Some(34)
            },
            0,
        ),
        "/operation",
        json!("+"),
    )?;
    check_refusal(&altered, SOURCE)
}
