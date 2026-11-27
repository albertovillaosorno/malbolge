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
//   - Historical literal recipe state and proper-prefix regression checks.
// - Must-Not:
//   - Treat mode selection as a physical guest acceptance receipt.
// - Allows:
//   - Inputs: fixed legacy effects and bounded sparse/dense controls.
//   - Outputs: exact historical mode or refusal.
//   - Side effects: none.
// - Split-When:
//   - A separately packaged compatibility boundary owns the recipe state.
// - Merge-When:
//   - Parametric guest emission removes historical recipe dispatch.

use super::{
    FrontendGuestMode, HISTORICAL_RECIPES, LiteralRecipe,
    MAX_LITERAL_OUTPUT_CALLS,
};

fn admit(bytes: &[u8]) -> Option<(u8, FrontendGuestMode)> {
    let mut recipe = LiteralRecipe::default();
    for &byte in bytes {
        recipe.push(byte)?;
    }
    recipe.finish()
}

fn historical(length: usize) -> Option<&'static [u8]> {
    HISTORICAL_RECIPES.iter().find_map(|recipe| {
        (recipe.bytes.len() == length).then_some(recipe.bytes)
    })
}

#[test]
fn literal_recipe_keeps_sparse_first_byte_ordinals() {
    use FrontendGuestMode::{
        DistinctLiteralPair, DistinctLiteralTriple, InitialZeroOutput,
        SeededByteLiteral, ZeroThenLiteral,
    };

    for (stream, expected) in [
        (b"".as_slice(), None),
        (b"\0", Some((0, InitialZeroOutput))),
        (b"AA", Some((b'A', SeededByteLiteral))),
        (b"\0A", Some((0, ZeroThenLiteral))),
        (b"AB", Some((b'A', DistinctLiteralPair))),
        (b"AAB", Some((b'A', DistinctLiteralTriple))),
        (b"AABA", Some((b'A', DistinctLiteralTriple))),
        (b"ABB", Some((b'A', DistinctLiteralTriple))),
        (b"AABB", None),
        (b"ABA", None),
        (b"AAAB", None),
        (b"Z%", None),
        (b"ZZ%", Some((b'Z', DistinctLiteralTriple))),
    ] {
        assert_eq!(admit(stream), expected, "stream {stream:?}");
    }
    let maximum = vec![b'A'; MAX_LITERAL_OUTPUT_CALLS];
    assert_eq!(admit(&maximum), Some((b'A', SeededByteLiteral)));
    let mut excess = maximum;
    excess.push(b'A');
    assert_eq!(admit(&excess), None);
}

#[test]
fn literal_recipe_keeps_parametric_twelve_effect_boundary() {
    use FrontendGuestMode::DistinctLiteralTwelve;

    let mut stream = b"ABCDEFGHIJKL".to_vec();
    assert_eq!(admit(&stream), Some((b'A', DistinctLiteralTwelve)));
    stream.push(b'M');
    assert_eq!(admit(&stream), None);
    assert_eq!(
        admit(b"Q."),
        Some((b'Q', FrontendGuestMode::DistinctLiteralPair))
    );
    assert_eq!(admit(b"Q\"\x1b"), None);
    assert_eq!(
        admit(b"Q\"\x1b79"),
        Some((b'Q', FrontendGuestMode::DistinctLiteralQuint))
    );
}

#[test]
fn literal_recipe_keeps_prefix_exceptions() -> Result<(), String> {
    use FrontendGuestMode::{
        DistinctLiteralForty, DistinctLiteralFortyEight,
        DistinctLiteralFortyTwo, DistinctLiteralTwelve,
        DistinctLiteralTwentyFive, DistinctLiteralTwentySeven,
        DistinctLiteralTwentySix,
    };

    for (length, prefix, mode) in [
        (28, 25, Some(DistinctLiteralTwentyFive)),
        (28, 26, Some(DistinctLiteralTwentySix)),
        (28, 27, Some(DistinctLiteralTwentySeven)),
        (28, 24, None),
        (42, 40, Some(DistinctLiteralForty)),
        (42, 41, None),
        (42, 42, Some(DistinctLiteralFortyTwo)),
        (48, 12, Some(DistinctLiteralTwelve)),
        (48, 47, None),
        (48, 48, Some(DistinctLiteralFortyEight)),
    ] {
        let bytes = historical(length)
            .and_then(|recipe| recipe.get(..prefix))
            .ok_or_else(|| format!("missing recipe {length}/{prefix}"))?;
        let first =
            *bytes.first().ok_or_else(|| String::from("empty recipe"))?;
        let actual = admit(bytes);
        let expected = mode.map(|value| (first, value));
        if actual != expected {
            return Err(format!(
                "recipe {length}/{prefix}: {actual:?} != {expected:?}"
            ));
        }
    }
    Ok(())
}
