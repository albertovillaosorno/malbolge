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
//   - Source-proven, path-sensitive guest byte identity tests.
// - Must-Not:
//   - Accept arithmetic merely because it matches a sampled stdin vector.
// - Allows:
//   - Inputs: original C23 source and normalized pinned-Clang AST.
//   - Outputs: four live byte input/output effects or explicit refusal.
//   - Side effects: none.
// - Split-When:
//   - General runtime C branch lowering takes ownership of these cases.
// - Merge-When:
//   - Input-domain C arithmetic is uniformly proved by the source adapter.
// - Summary:
//   - Conditional output identity follows the authenticated guard truth set.

use serde_json::{Value, json};

use super::guarded_byte_fixture::{
    FixtureResult, check_guarded_trace, check_refusal, mutate_node,
    replace_source_token, text_field,
};

const SOURCE: &[u8] = include_bytes!(
    "c-frontend/accepted/unsigned_guarded_modular_output_live_input.c"
);
const JSON: &[u8] = include_bytes!(
    "c-frontend/golden/unsigned_guarded_modular_output_live_input.json"
);

#[test]
fn conditional_modular_output_refuses_unproved_signed_eof() -> FixtureResult {
    check_guarded_trace(JSON, SOURCE, 1)
}

#[test]
fn conditional_modular_output_refuses_changed_source_and_ast() -> FixtureResult
{
    let changed = replace_source_token(
        SOURCE,
        b"current + (current & 1)",
        b"current - (current & 1)",
    )?;
    check_refusal(JSON, &changed)?;
    let altered = mutate_node(
        JSON,
        (
            |node| {
                text_field(node, "kind") == Some("binary-expression")
                    && text_field(node, "operation") == Some("+")
                    && node.pointer("/span/begin/line").and_then(Value::as_u64)
                        == Some(34)
            },
            0,
        ),
        "/operation",
        json!("-"),
    )?;
    check_refusal(&altered, SOURCE)
}
