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
//   - Verify a four-arithmetic-write, three-output proposal against the full
//     model.
// - Must-Not:
//   - Admit source or guest behavior based on the cached preview alone.
// - Allows:
//   - Inputs: bounded source phases, strides and write/output interleavings.
//   - Outputs: deterministic agreement of two independent proposal models.
//   - Side effects: none.
// - Split-When:
//   - A generalized search engine replaces the bounded four-write fallback.
// - Merge-When:
//   - A single verified proposal model subsumes all intermediate caches.
// - Summary:
//   - Prevents cache pruning from dropping valid guest triple candidates.
// - Description:
//   - Checks all four-write operation choices and three output placements.
// - Usage:
//   - cargo test --locked --bin malbolge_layout four_write_preview
// - Defaults:
//   - Current-profile, exact expanded memory and disjoint data writes.

use std::array::from_fn;

use super::*;

// Test-side enumeration deliberately does not reuse the production decoder.
fn test_arithmetic_pattern(bits: usize) -> [LinearOpcode; 4] {
    from_fn(|bit| {
        if bits & (1 << bit) == 0 {
            LinearOpcode::CrazyData
        } else {
            LinearOpcode::RotateData
        }
    })
}

fn compare_four_write_triple(
    cells: &[[u8; 6]],
    cache: &mut BTreeMap<usize, Vec<u32>>,
    geometry: [usize; 5],
    (writes, deferred_output): ([LinearOpcode; 4], usize),
) -> Result<(), String> {
    let operations =
        four_write_triple_operations(geometry, writes, deferred_output);
    let Some(expected) = proposed_output_stream::<3>(&operations, cells) else {
        return Ok(());
    };
    let proposal = FourWriteTripleProposal {
        deferred_output,
        expected,
        geometry,
        writes,
    };
    let preview = preview_four_write_triple(cells, cache, proposal);
    if preview != Some(expected) {
        return Err(format!(
            "four-write preview mismatch: {geometry:?}, {writes:?}, \
             {deferred_output}: fast={preview:?}, expected={expected:?}"
        ));
    }
    let mut wrong = expected;
    wrong[1] ^= 1;
    if preview_four_write_triple(cells, cache, FourWriteTripleProposal {
        expected: wrong,
        ..proposal
    })
    .is_some()
    {
        return Err(String::from("altered output escaped proposal pruning"));
    }
    Ok(())
}

#[test]
fn four_write_preview_matches_full_source_model() -> Result<(), String> {
    let cells = pair_source_cells(current_profile())
        .ok_or_else(|| String::from("missing current-profile encodings"))?;
    let mut cache = BTreeMap::new();
    let strides = [[0, 0, 0, 0], [2, 3, 5, 8], [8, 12, 12, 12]];
    for candidate in 0usize..(12 * 3 * 16 * 3) {
        let padding = candidate.div_euclid(3 * 16 * 3);
        let &[first, second, third, fourth] = strides
            .get(candidate.div_euclid(16 * 3).rem_euclid(3))
            .ok_or_else(|| String::from("missing test strides"))?;
        let geometry = [padding, first, second, third, fourth];
        let writes =
            test_arithmetic_pattern(candidate.div_euclid(3).rem_euclid(16));
        let deferred = candidate.rem_euclid(3);
        compare_four_write_triple(
            &cells,
            &mut cache,
            geometry,
            (writes, deferred),
        )?;
    }
    Ok(())
}

#[test]
fn four_write_fibonacci_branch_variant_executes_in_guest() -> Result<(), String>
{
    let expected = [2, 3 ^ 0x3d, 5 ^ 0x3d];
    let cells = pair_source_cells(current_profile())
        .ok_or_else(|| String::from("missing current-profile encodings"))?;
    let layout =
        verified_four_write_triple_layout(current_profile(), expected, &cells)
            .ok_or_else(|| {
                String::from("missing four-write source-independent guest")
            })?;
    if layout.data_write_positions().iter().flatten().count() != 4 {
        return Err(String::from(
            "this guest must require four real arithmetic writes",
        ));
    }
    Ok(())
}

#[test]
fn four_write_quad_preview_matches_full_source_model() -> Result<(), String> {
    let cells = pair_source_cells(current_profile())
        .ok_or_else(|| String::from("missing current-profile encodings"))?;
    let mut cache = BTreeMap::new();
    let strides = [[0, 0, 0, 0], [2, 3, 5, 8], [6, 5, 8, 7]];
    for candidate in 0usize..(12 * 3 * 16) {
        let padding = candidate.div_euclid(3 * 16);
        let &[first, second, third, fourth] = strides
            .get(candidate.div_euclid(16).rem_euclid(3))
            .ok_or_else(|| String::from("missing test strides"))?;
        let geometry = [padding, first, second, third, fourth];
        let writes = test_arithmetic_pattern(candidate.rem_euclid(16));
        let operations = four_write_quad_operations(geometry, writes);
        let Some(expected) = proposed_output_stream::<4>(&operations, &cells)
        else {
            continue;
        };
        let proposal = FourWriteQuadProposal {
            expected,
            geometry,
            writes,
        };
        if preview_four_write_quad(&cells, &mut cache, proposal)
            != Some(expected)
        {
            return Err(format!(
                "quad preview disagrees: {geometry:?}, {writes:?}"
            ));
        }
        let mut wrong = expected;
        wrong[2] ^= 1;
        if preview_four_write_quad(&cells, &mut cache, FourWriteQuadProposal {
            expected: wrong,
            ..proposal
        })
        .is_some()
        {
            return Err(String::from("altered quad escaped proposal pruning"));
        }
    }
    Ok(())
}

#[test]
fn four_write_quad_masked_fibonacci_executes_in_guest() -> Result<(), String> {
    let expected = [0x02 ^ 0x1a, 0x03 ^ 0x3d, 0x05 ^ 0x3d, 0x08 ^ 0x1a];
    let cells = pair_source_cells(current_profile())
        .ok_or_else(|| String::from("missing current-profile encodings"))?;
    let layout =
        verified_four_write_quad_layout(current_profile(), expected, &cells)
            .ok_or_else(|| String::from("missing four-output real guest"))?;
    if layout.data_write_positions().iter().flatten().count() != 4 {
        return Err(String::from("quad guest did not perform four writes"));
    }
    Ok(())
}

#[test]
fn state_space_search_finds_independent_masked_fibonacci() -> Result<(), String>
{
    let expected = [0x02 ^ 0x1a, 0x03 ^ 0x3d, 0x05 ^ 0x3d, 0x08 ^ 0x1a];
    let cells = pair_source_cells(current_profile())
        .ok_or_else(|| String::from("missing current-profile encodings"))?;
    let layout = search_output_stream::verified_state_space_output_layout(
        current_profile(),
        expected,
        &cells,
    )
    .ok_or_else(|| String::from("state-space search missed known guest"))?;
    if layout.data_write_positions().is_empty() {
        return Err(String::from("state-space guest has no real writes"));
    }
    Ok(())
}

#[test]
fn state_space_admits_five_written_outputs() -> Result<(), String> {
    let profile = current_profile();
    let cells = pair_source_cells(profile)
        .ok_or_else(|| String::from("missing current-profile encodings"))?;
    // A complete real-VM candidate with a write between the first two
    // output effects: not expressible by the older four-write grammar.
    let operations = [
        LinearOpcode::RelocateDataPointer,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::RotateData,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::RotateData,
        LinearOpcode::OutputByte,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::Halt,
    ];
    let expected = proposed_output_stream::<4>(&operations, &cells)
        .ok_or_else(|| String::from("proposal does not fit memory"))?;
    if expected != [0x35, 0xc0, 0x09, 0xe3] {
        return Err(format!("unexpected five-write guest: {expected:?}"));
    }
    let original = verified_output_stream_layout(
        profile,
        &operations,
        expected,
        &cells,
    )
    .ok_or_else(|| String::from("candidate failed normative VM proof"))?;
    if original.data_write_positions().iter().flatten().count() != 5 {
        return Err(String::from("guest performed the wrong write count"));
    }
    if verified_four_write_quad_layout(profile, expected, &cells).is_some() {
        return Err(String::from(
            "old four-write grammar already realizes guest",
        ));
    }
    let recovered = search_output_stream::verified_state_space_output_layout(
        profile, expected, &cells,
    )
    .ok_or_else(|| format!("search missed five-write trace {expected:?}"))?;
    if recovered.data_write_positions().iter().flatten().count() < 4 {
        return Err(String::from("recovered guest omitted required writes"));
    }
    Ok(())
}

#[test]
fn four_write_preview_admits_first_expanded_data_word() -> Result<(), String> {
    let profile = current_profile();
    let cells = pair_source_cells(profile)
        .ok_or_else(|| String::from("missing current-profile encodings"))?;
    let padding = 7;
    let Some(&[_, landing, ..]) = cells.get(padding) else {
        return Err(String::from("missing relocation operand"));
    };
    let relocated = usize::from(landing).saturating_add(1);
    let writes = [LinearOpcode::CrazyData; 4];
    let geometry = [padding, 2, 3, 5, 8];
    let operations = four_write_triple_operations(geometry, writes, 0);
    if relocated != operations.len() {
        return Err(String::from("first triple data word is not post-source"));
    }
    let expected = proposed_output_stream::<3>(&operations, &cells)
        .ok_or_else(|| {
            String::from("first expanded word refused by full model")
        })?;
    let proposal = FourWriteTripleProposal {
        deferred_output: 0,
        expected,
        geometry,
        writes,
    };
    if expected != [63, 44, 18]
        || preview_four_write_triple(&cells, &mut BTreeMap::new(), proposal)
            != Some(expected)
        || verified_output_stream_layout(profile, &operations, expected, &cells)
            .is_none()
    {
        return Err(String::from(
            "first-expanded triple failed independent proof",
        ));
    }
    let quad_geometry = [padding, 2, 3, 5, 7];
    let quad_operations = four_write_quad_operations(quad_geometry, writes);
    if relocated != quad_operations.len() {
        return Err(String::from("first quad data word is not post-source"));
    }
    let quad_expected =
        proposed_output_stream::<4>(&quad_operations, &cells)
            .ok_or_else(|| String::from("first expanded quad word refused"))?;
    if preview_four_write_quad(
        &cells,
        &mut BTreeMap::new(),
        FourWriteQuadProposal {
            expected: quad_expected,
            geometry: quad_geometry,
            writes,
        },
    ) != Some(quad_expected)
    {
        return Err(String::from("first-expanded quad preview mismatch"));
    }
    Ok(())
}
