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
//   - Authenticated C switch case/default byte-domain identity.
// - Must-Not:
//   - Execute host-computed branches or trust forged Clang case metadata.
// - Allows:
//   - Inputs: pinned C23 source and its normalized Clang proof.
//   - Outputs: four real typed reads and four byte-identical guest writes.
//   - Side effects: none.
// - Split-When:
//   - General guest C switch execution supersedes this finite proof.
// - Merge-When:
//   - Source-proven byte guard tests cover the same conditional topology.
// - Summary:
//   - Refuse changed case labels, hidden effects and output divergence.

use serde_json::json;

use super::guarded_byte_fixture::{
    FixtureResult, check_guarded_trace, check_public_refusal, check_refusal,
    mutate_node, replace_source_token, text_field,
};

const SOURCE: &[u8] =
    include_bytes!("c-frontend/accepted/unsigned_switch_guarded_live_input.c");
const JSON: &[u8] =
    include_bytes!("c-frontend/golden/unsigned_switch_guarded_live_input.json");

#[test]
fn source_proven_switch_preserves_four_real_guest_bytes() -> FixtureResult {
    check_guarded_trace(JSON, SOURCE, 1)
}

#[test]
fn switch_requires_source_and_complete_clang_evidence() -> FixtureResult {
    let changed = replace_source_token(SOURCE, b"current | 1", b"current | 2")?;
    check_refusal(JSON, &changed)?;
    check_public_refusal(JSON, None)?;
    for (kind, field, replacement) in [
        ("case-statement", "/parent", json!(2u32)),
        ("constant-expression", "/constant_integer", json!("1")),
        ("default-statement", "/kind", json!("break-statement")),
        ("break-statement", "/kind", json!("return-statement")),
    ] {
        let altered = mutate_node(
            JSON,
            (|node| text_field(node, "kind") == Some(kind), 0),
            field,
            replacement,
        )?;
        check_refusal(&altered, SOURCE)
            .map_err(|error| format!("{kind} {field}: {error}"))?;
    }
    Ok(())
}
