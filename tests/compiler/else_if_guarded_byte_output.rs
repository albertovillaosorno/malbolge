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
//   - Multiline else-if C23 guard-domain identity admission regression.
// - Must-Not:
//   - Fold input-dependent outputs with unequal byte values.
// - Allows:
//   - Inputs: original C23 source and normalized pinned-Clang JSON.
//   - Outputs: four real guest reads and their four matching writes.
//   - Side effects: none.
// - Split-When:
//   - General executable guest branches replace path-domain equivalence.
// - Merge-When:
//   - Source branch statement forms share regression coverage.
// - Summary:
//   - Authenticate three byte-preserving low-bit C branch domains.

use serde_json::json;

use super::guarded_byte_fixture::{
    FixtureResult, check_guarded_trace, check_refusal, mutate_node,
    replace_source_token, text_field,
};

const SOURCE: &[u8] =
    include_bytes!("c-frontend/accepted/unsigned_else_if_guarded_live_input.c");
const JSON: &[u8] = include_bytes!(
    "c-frontend/golden/unsigned_else_if_guarded_live_input.json"
);

#[test]
fn else_if_indented_guard_preserves_live_guest_byte() -> FixtureResult {
    check_guarded_trace(JSON, SOURCE, 1)
}

#[test]
fn else_if_guard_refuses_changed_c_and_forged_clang() -> FixtureResult {
    let changed =
        replace_source_token(SOURCE, b"current & -4", b"current | -4")?;
    check_refusal(JSON, &changed)?;
    let altered = mutate_node(
        JSON,
        (
            |node| {
                text_field(node, "kind") == Some("binary-expression")
                    && text_field(node, "operation") == Some("|")
            },
            0,
        ),
        "/operation",
        json!("^"),
    )?;
    check_refusal(&altered, SOURCE)?;

    // The nested if has a different source coordinate from its else.
    let shifted = mutate_node(
        JSON,
        (|node| text_field(node, "kind") == Some("if-statement"), 1),
        "/span/begin/column",
        json!(15u32),
    )?;
    check_refusal(&shifted, SOURCE)
}
