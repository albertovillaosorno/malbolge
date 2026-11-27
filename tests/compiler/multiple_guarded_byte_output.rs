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
//   - Source-bound ordered guarded byte writes across two C branch arms.
// - Must-Not:
//   - Suppress guest I/O effects or accept changed-byte C outputs.
// - Allows:
//   - Inputs: pinned Clang JSON and exact C23 source bytes.
//   - Outputs: four real reads followed by two matching writes per read.
//   - Side effects: none.
// - Split-When:
//   - General executable C control flow supersedes static arm equality.
// - Merge-When:
//   - All source-level byte-effect proof tests share one harness.
// - Summary:
//   - Authenticate two byte identities per reachable C arm.

use serde_json::json;

use super::guarded_byte_fixture::{
    FixtureResult, check_guarded_trace, check_refusal, mutate_node,
    replace_source_token, text_field,
};

const SOURCE: &[u8] = include_bytes!(
    "c-frontend/accepted/unsigned_multiple_guarded_live_input.c"
);
const JSON: &[u8] = include_bytes!(
    "c-frontend/golden/unsigned_multiple_guarded_live_input.json"
);

#[test]
fn two_guarded_outputs_preserve_each_real_input_byte() -> FixtureResult {
    check_guarded_trace(JSON, SOURCE, 2)
}

#[test]
fn two_guarded_outputs_reject_modified_source_and_clang() -> FixtureResult {
    let changed =
        replace_source_token(SOURCE, b"current & -2", b"current | -2")?;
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
    check_refusal(&altered, SOURCE)
}
