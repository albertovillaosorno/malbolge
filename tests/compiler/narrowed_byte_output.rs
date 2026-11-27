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
//   - Exact C unsigned-byte conversion with guarded live input.
// - Must-Not:
//   - Infer guest values or admit source/Clang cast disagreement.
// - Allows:
//   - Inputs: original source and pinned normalized Clang JSON.
//   - Outputs: authenticated byte-preserving typed I/O effects.
//   - Side effects: none.
// - Split-When:
//   - Executable integer conversion subsumes this static equality proof.
// - Merge-When:
//   - All pure byte-domain output proofs share one regression harness.
// - Summary:
//   - Preserve four dynamic guest bytes across plus/minus 256 and u8 cast.

use serde_json::json;

use super::guarded_byte_fixture::{
    FixtureResult, check_guarded_trace, check_refusal, mutate_node,
    replace_source_token, text_field,
};

const SOURCE: &[u8] = include_bytes!(
    "c-frontend/accepted/unsigned_narrowed_guarded_live_input.c"
);
const JSON: &[u8] = include_bytes!(
    "c-frontend/golden/unsigned_narrowed_guarded_live_input.json"
);

#[test]
fn signed_offsets_narrow_to_same_live_guest_byte() -> FixtureResult {
    check_guarded_trace(JSON, SOURCE, 1)
}

#[test]
fn narrowing_requires_source_and_clang_and_exact_identity() -> FixtureResult {
    let changed =
        replace_source_token(SOURCE, b"current - 256", b"current - 556")?;
    check_refusal(JSON, &changed)?;
    let altered = mutate_node(
        JSON,
        (
            |node| {
                text_field(node, "kind") == Some("cast-expression")
                    && text_field(node, "type") == Some("u8")
            },
            0,
        ),
        "/type",
        json!("i8"),
    )?;
    check_refusal(&altered, SOURCE)
}
