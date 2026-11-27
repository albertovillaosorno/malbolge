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
//   - Unbraced source-authenticated byte-guard identity regression.
// - Must-Not:
//   - Assume both C output arms preserve arbitrary bytes globally.
// - Allows:
//   - Inputs: original C23 source and normalized pinned-Clang JSON.
//   - Outputs: four guest byte inputs and four corresponding outputs.
//   - Side effects: none.
// - Split-When:
//   - Runtime guest C conditionals replace source proof.
// - Merge-When:
//   - Unbraced and compound statement evidence share one regression matrix.
// - Summary:
//   - Prove odd/even output identities only where each C arm executes.

use serde_json::json;

use super::guarded_byte_fixture::{
    FixtureResult, check_guarded_trace, check_refusal, mutate_node,
    replace_source_token, text_field,
};

const SOURCE: &[u8] = include_bytes!(
    "c-frontend/accepted/unsigned_unbraced_guarded_live_input.c"
);
const JSON: &[u8] = include_bytes!(
    "c-frontend/golden/unsigned_unbraced_guarded_live_input.json"
);
const MULTILINE_SOURCE: &[u8] = include_bytes!(
    "c-frontend/accepted/unsigned_multiline_guarded_live_input.c"
);
const MULTILINE_JSON: &[u8] = include_bytes!(
    "c-frontend/golden/unsigned_multiline_guarded_live_input.json"
);

#[test]
fn unbraced_guarded_calls_emit_one_resident_byte_per_read() -> FixtureResult {
    check_guarded_trace(JSON, SOURCE, 1)?;
    check_guarded_trace(MULTILINE_JSON, MULTILINE_SOURCE, 1)
}

#[test]
fn unbraced_guarded_calls_reject_forged_source_and_clang() -> FixtureResult {
    let changed = replace_source_token(SOURCE, b"current | 1", b"current ^ 1")?;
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
