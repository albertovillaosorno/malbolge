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
//   - Exhaustive finite checks for three-trit scratch patch planning.
// - Must-Not:
//   - Substitute emitter costs for normative guest execution evidence.
// - Allows:
//   - Inputs: all 729 chunk transitions and emitted mask paths.
//   - Outputs: independent scalar transition and route-cost checks.
//   - Side effects: none.
// - Split-When:
//   - A different scratch mask width requires separate checks.
// - Merge-When:
//   - The general scratch transformation planner owns these checks.

use std::collections::BTreeSet;

use malbolge::current_profile;

use super::super::super::super::TapeBounds;
use super::{
    CHUNK_NEXT, Emitter, Words, apply_chunk_column, fast_column_cost,
    fast_patch_columns, plan_nonuniform_seeds,
};

fn scalar_column(mut value: u32, mut column: u32) -> u32 {
    let mut result = 0u32;
    let mut place = 1u32;
    for _ in 0..3u32 {
        // The composition of the mask fold and the all-two fold,
        // independently derived from the scalar ternary truth table.
        let digit: u32 = match (value.rem_euclid(3), column.rem_euclid(3)) {
            (0 | 1, 0) | (2, 2) => 2,
            (2, 0 | 1) | (1, 2) => 1,
            _ => 0,
        };
        result = result.saturating_add(digit.saturating_mul(place));
        value = value.div_euclid(3);
        column = column.div_euclid(3);
        place = place.saturating_mul(3);
    }
    result
}

fn emitted_cost(column: u32) -> Result<u32, String> {
    if column == 26 {
        return Ok(0);
    }
    let mut emitter = Emitter {
        data: CHUNK_NEXT,
        profile: current_profile(),
        source: Vec::new(),
        source_cells: 256,
        tape_bounds: TapeBounds {
            limit: 7_176_900,
            start: 7_174_417,
        },
    };
    apply_chunk_column(&mut emitter, column, true)
        .map_err(|error| format!("column {column}: {error:?}"))?;
    if emitter.data != CHUNK_NEXT {
        return Err(format!("column {column} changes scratch endpoint"));
    }
    u32::try_from(emitter.source.len()).map_err(|error| error.to_string())
}

#[test]
fn recurrent_chunk_patch_costs_match_emission() -> Result<(), String> {
    for column in 0..27u32 {
        let emitted = emitted_cost(column)?;
        if fast_column_cost(column) != emitted {
            return Err(format!("column {column} costs {emitted} steps"));
        }
    }
    Ok(())
}

fn verify_patch(
    (before, after): (u32, u32),
    selected: [u32; 2],
    column_cost: fn(u32) -> u32,
) -> Result<(), String> {
    let [first, second] = selected;
    if scalar_column(scalar_column(before, first), second) != after {
        return Err(format!("invalid patch {before} -> {after}"));
    }
    let selected_cost = column_cost(first).saturating_add(column_cost(second));
    for alternative_first in 0..27u32 {
        let middle = scalar_column(before, alternative_first);
        for alternative_second in 0..27u32 {
            if scalar_column(middle, alternative_second) != after {
                continue;
            }
            let cost = column_cost(alternative_first)
                .saturating_add(column_cost(alternative_second));
            if (cost, [alternative_first, alternative_second])
                < (selected_cost, selected)
            {
                return Err(format!("nonminimal patch {before} -> {after}"));
            }
        }
    }
    Ok(())
}

#[test]
fn recurrent_chunk_patch_minimizes_all_two_mask_transitions()
-> Result<(), String> {
    for before in 0..27u32 {
        for after in 0..27u32 {
            verify_patch(
                (before, after),
                fast_patch_columns(before, after),
                fast_column_cost,
            )?;
        }
    }
    Ok(())
}

#[test]
fn recurrent_chunk_seed_capacity_omits_only_single_use_values()
-> Result<(), String> {
    let emitter = Emitter {
        data: CHUNK_NEXT,
        profile: current_profile(),
        source: Vec::new(),
        source_cells: 256,
        tape_bounds: TapeBounds {
            limit: 7_360_001,
            start: 7_177_001,
        },
    };
    let extra = (7_175_601, 7_176_586);
    // 700 distinct nonuniform values exceed the 593 distinct-value
    // capacity when 80 of them require paired slots. Only 100 values
    // have multiple targets, so omitting the one-use reservations fits.
    let mut words = Words::new();
    for value in 1..=700u32 {
        let _old = words.insert(7_190_000 + value, value);
    }
    for value in 1..=100u32 {
        let _old = words.insert(7_191_000 + value, value);
    }
    let single_use = (101..=700u32).collect::<BTreeSet<_>>();
    let (addresses, stores) =
        plan_nonuniform_seeds(&emitter, &words, (extra, 80), &single_use)
            .map_err(|error| format!("single-use fallback: {error:?}"))?;
    if addresses.keys().copied().ne(1..=100u32) || stores.len() != 180 {
        return Err("fallback changed the repeated seed set".to_owned());
    }
    // The same over-capacity values all become repeated. Direct
    // synthesis is no longer eligible; the original refusal remains.
    for value in 101..=700u32 {
        let _old = words.insert(7_191_000 + value, value);
    }
    if plan_nonuniform_seeds(&emitter, &words, (extra, 80), &BTreeSet::new())
        .is_ok()
    {
        return Err("over-capacity repeated values were admitted".to_owned());
    }
    Ok(())
}

#[test]
fn recurrent_chunk_ranked_shortcut_minimizes_all_two_mask_transitions()
-> Result<(), String> {
    use super::local_mask_bank::{ranked_patch_columns, shortcut_column_cost};

    for before in 0..27u32 {
        for after in 0..27u32 {
            verify_patch(
                (before, after),
                ranked_patch_columns(before, after),
                shortcut_column_cost,
            )?;
        }
    }
    Ok(())
}
