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
//   - Experimental local-column-only synthesis of the recurrent mask bank.
// - Must-Not:
//   - Replace the canonical bootstrap or authorize guest publication.
// - Allows:
//   - Inputs: bounded chunk-bank and near-root geometry.
//   - Outputs: proposed initialization instructions for the test guest.
//   - Side effects: none; independent VM execution verifies the result.
// - Split-When:
//   - A distinct scratch geometry needs separate initialization.
// - Merge-When:
//   - A canonical, independently admitted compact initializer supersedes it.

#[path = "recurrent_mask_parity.rs"]
mod parity;

use std::array;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use malbolge::{profile_crazy, profile_rotate};
pub(super) use parity::{
    patch_parity_scratch, patch_partial_parity_scratch,
    patch_uniform_parity_scratch,
};

use super::{
    ALL_ONES, ALL_TWOS, BOOT_WORD, BuildError, CHUNK_ANCHOR, CHUNK_BANK,
    CHUNK_NEXT, CHUNK_PAGE_BANK, CHUNK_RESET, CHUNK_RETURN, CHUNK_SCRATCH,
    CHUNK_TWOS, EarlyBootMode, Emitter, LAYOUT, LinearOpcode, NEAR_TWOS,
    NEAR_ZERO, after_store, apply_chunk_column, boot_access, boot_read_column,
    boot_word, chunk_access, chunk_masks, chunk_page, chunk_word,
    chunk_word_with_columns, finish_chunk_column, finish_scratch,
    initialize_chunk_controls, initialize_chunk_pages, patch_choices_with_cost,
    patch_columns, patch_distance, patch_word, patch_word_with_columns,
    patch_word_with_planner, prepare_elementary_masks,
    prepare_elementary_masks_with, previous, read_local_column, reload_chunk,
    reset_chunk_word, rotate, store_anchored,
};

// The even cell just after the all-two operand has finished serving
// as the early mask-bank reset. Install a local scratch return there
// only after the complete ranked setup; keep the original return alive.
const ADJACENT_RETURN: u32 = CHUNK_TWOS + 1;

// A new scratch-local entry jumps directly to the already-materialized
// target root array. It is entered only by explicit scratch store paths.
pub(super) const TARGET_ENTRY: u32 = super::CHUNK_CONSTANTS + 1;

// The unused even cell between the existing return and uniform shortcut.
pub(super) const SEED_ENTRY: u32 = CHUNK_RETURN + 1;

// These words are in the scratch-control gap below CHUNK_RESET. A
// rotate of the all-one operand leaves D on the bank pointer, so no
// frame reset or walk through the near-root directory is needed.
const LOCAL_ONES: u32 = CHUNK_SCRATCH + 8;
const LOCAL_BANK: u32 = LOCAL_ONES + 1;
const FRAME_SHORTCUT: u32 = super::FRAME + 4;
const FRAME_CONSTANT_ENTRY: u32 = super::FRAME + 6;
const LOCAL_CLEAR_ONES: u32 = BOOT_WORD;
const LOCAL_CLEAR_ZERO: u32 = BOOT_WORD + 2;
// Select only the known repeated instruction of the expanded witness.
const REPEATED_WORD: u32 = 70;
const HOT_MASKS: [u32; 12] = [12, 13, 20, 24, 16, 18, 25, 23, 11, 19, 22, 15];
static HOT_CHOICES: [OnceLock<super::PatchChoices>; 13] =
    [const { OnceLock::new() }; 13];

// Cache the finite 27x27 physical pair cost table. Frontier exploration
// never needs to repeat the ordered map lookup for every DP edge.
static FRONTIER_EDGES: OnceLock<Vec<FrontierCosts>> = OnceLock::new();

static RANKED_CHOICES: OnceLock<super::PatchChoices> = OnceLock::new();
static EARLY_CHOICES: OnceLock<super::PatchChoices> = OnceLock::new();
static ADJACENT_CHOICES: OnceLock<super::PatchChoices> = OnceLock::new();

type FrontierCosts = [u32; 27];
type FrontierRow = [u32; 27];
type FrontierTransition = (u32, u32);

type TargetPage = (u32, u32, u32, u32, u32);
type TransformCandidate = (u32, bool, u32);
type UniformCandidate = (u32, u32, u32);
type PatchDistance = fn(u32, u32) -> u32;
type GroupStep = (usize, [u32; 2]);
type WordDigits = [u32; 15];
type RepeatPlan<'plan, 'directory> = (
    &'plan super::ChunkSeedMap,
    &'plan super::SeedRouting<'directory>,
    &'plan mut BTreeSet<u32>,
);
type RepeatBatch<'addresses> = (u32, &'addresses [u32], RepeatMode);
type RepeatGeometry<'geometry> = (
    &'geometry [(super::TargetSlot, u32)],
    &'geometry BTreeSet<u32>,
    (u32, u32),
);

// Unlike disjoint groups, each rotation may provisionally change the next
// two trits. A 27-state frontier captures exactly the mutable low window;
// all lower positions are already final, and all higher ones are untouched.
struct FrontierPlan {
    columns: [[u32; 2]; 15],
    cost: u32,
}

#[derive(Clone, Copy)]
pub(super) enum RepeatMode {
    BatchedReturns,
    Contiguous,
    Nearby,
}

impl RepeatMode {
    const fn accepts(self, value: u32) -> bool {
        match self {
            Self::Contiguous => value == REPEATED_WORD,
            Self::Nearby | Self::BatchedReturns => true,
        }
    }

    const fn limits(self) -> (u32, usize) {
        match self {
            Self::Contiguous => (1, 16),
            Self::Nearby | Self::BatchedReturns => (16, 4),
        }
    }
}

// All 27 return slots start with the same virgin even word and end
// with the same scratch predecessor. Leave every intervening word alone.
pub(super) fn initialize_batched_chunk_returns(
    emitter: &mut Emitter<'_>,
) -> Result<(), BuildError> {
    let addresses = (0..27u32)
        .map(|index| {
            CHUNK_BANK
                .saturating_add(index.saturating_mul(4))
                .saturating_add(3)
        })
        .collect::<Vec<_>>();
    super::normalize_page_bank(
        emitter,
        (CHUNK_ANCHOR, CHUNK_PAGE_BANK),
        addresses.clone(),
        None,
    )?;
    let value = previous(CHUNK_SCRATCH)?;
    materialize_batched_returns(
        emitter,
        (addresses, value),
        |target| super::read_chunk_mask(target, 27, true),
        sweep_chunk_returns,
    )
}

pub(super) fn initialize_batched_seed_returns(
    emitter: &mut Emitter<'_>,
    addresses: Vec<u32>,
    routing: &super::SeedRouting<'_>,
    scratch: &mut super::ChunkWord,
) -> Result<(), BuildError> {
    super::normalize_seed_returns(emitter, &addresses, routing)?;
    let value = previous(super::TARGET_RETURN)?;
    let inverse = profile_crazy(ALL_ONES, value, 15);
    materialize_batched_returns(
        emitter,
        (addresses, value),
        |target| scratch.synthesize(target, inverse),
        |target, pending| {
            let first = *pending.first().ok_or(LAYOUT)?;
            super::go_seed(target, first, routing)?;
            for &address in pending {
                target.walk(address)?;
                let _: u32 = target.linear(LinearOpcode::CrazyData)?;
            }
            after_store(target)
        },
    )
}

fn materialize_batched_returns(
    emitter: &mut Emitter<'_>,
    (mut addresses, value): (Vec<u32>, u32),
    mut load: impl FnMut(&mut Emitter<'_>) -> Result<(), BuildError>,
    mut sweep: impl FnMut(&mut Emitter<'_>, &[u32]) -> Result<(), BuildError>,
) -> Result<(), BuildError> {
    let inverse = profile_crazy(ALL_ONES, value, 15);
    if addresses.is_empty() {
        return Ok(());
    }
    let mut remainder = Vec::new();
    if addresses.len().is_multiple_of(2) {
        remainder.push((addresses.pop().ok_or(LAYOUT)?, ALL_ONES));
    }
    load(emitter)?;
    sweep(emitter, &addresses)?;
    let mut pending =
        addresses.into_iter().skip(1).step_by(2).collect::<Vec<_>>();
    let mut current = inverse;
    while pending.len() >= 2 {
        if !pending.len().is_multiple_of(2) {
            remainder.push((pending.pop().ok_or(LAYOUT)?, current));
        }
        let intermediate = profile_crazy(current, value, 15);
        if profile_crazy(current, intermediate, 15) != value {
            return Err(LAYOUT);
        }
        sweep(emitter, &pending)?;
        pending = pending.into_iter().step_by(2).collect();
        current = intermediate;
    }
    remainder.extend(pending.into_iter().map(|address| (address, current)));
    for (address, word) in remainder {
        let first = profile_crazy(word, inverse, 15);
        if first != value && profile_crazy(first, inverse, 15) != value {
            return Err(LAYOUT);
        }
        load(emitter)?;
        sweep(emitter, &[address])?;
        if first != value {
            load(emitter)?;
            sweep(emitter, &[address])?;
        }
    }
    Ok(())
}

fn sweep_chunk_returns(
    emitter: &mut Emitter<'_>,
    addresses: &[u32],
) -> Result<(), BuildError> {
    super::fast_go(emitter, CHUNK_ANCHOR)?;
    emitter.jump(CHUNK_PAGE_BANK)?;
    for &address in addresses {
        emitter.walk(address)?;
        let _: u32 = emitter.linear(LinearOpcode::CrazyData)?;
    }
    after_store(emitter)
}

fn return_mask(address: u32) -> bool {
    address.saturating_sub(CHUNK_BANK).div_euclid(4) == 27
}

fn normalize_mask_bank(
    emitter: &mut Emitter<'_>,
    mut pending: Vec<u32>,
) -> Result<(), BuildError> {
    // Virgin odd words need not be normalized one by one. From A=0,
    // alternating stores create all ones and zero, respectively.
    while !pending.is_empty() {
        rotate(emitter, NEAR_ZERO)?;
        emitter.go(CHUNK_ANCHOR)?;
        emitter.jump(CHUNK_PAGE_BANK)?;
        for &address in &pending {
            emitter.walk(address)?;
            let _: u32 = emitter.linear(LinearOpcode::CrazyData)?;
        }
        after_store(emitter)?;
        pending = pending.into_iter().skip(1).step_by(2).collect();
    }
    Ok(())
}

fn rotate_scratch(emitter: &mut Emitter<'_>) -> Result<(), BuildError> {
    if emitter.data != CHUNK_NEXT {
        emitter.go(CHUNK_RETURN)?;
    }
    emitter.jump(CHUNK_SCRATCH)?;
    let _: u32 = emitter.linear(LinearOpcode::RotateData)?;
    Ok(())
}

fn patch_local(
    emitter: &mut Emitter<'_>,
    before: u32,
    after: u32,
) -> Result<(), BuildError> {
    patch_local_with(emitter, before, after, read_local_column)
}

fn patch_local_with(
    emitter: &mut Emitter<'_>,
    before: u32,
    after: u32,
    read: super::ChunkColumnBuilder,
) -> Result<(), BuildError> {
    let mut columns =
        patch_columns(before.rem_euclid(27), after.rem_euclid(27));
    // Each column changes just the low digit. Shift the next digit into
    // that position, then complete all fifteen rotations. Trailing
    // identities preserve the other twelve trits.
    let high_changes = columns.iter().any(|column| column.div_euclid(3) != 8);
    for _ in 0..if high_changes {
        15u32
    } else {
        1u32
    } {
        for column in &mut columns {
            let digit = column.rem_euclid(3);
            *column = column.div_euclid(3).saturating_add(18);
            if digit != 2 {
                read(emitter, 24u32.saturating_add(digit), false)?;
                finish_chunk_column(emitter)?;
            }
        }
        if high_changes {
            rotate_scratch(emitter)?;
        }
    }
    Ok(())
}

fn synthesize_local(
    emitter: &mut Emitter<'_>,
    value: u32,
    patch: super::ScratchPatchBuilder,
) -> Result<(), BuildError> {
    let base = if value.div_euclid(27) == ALL_ONES.div_euclid(27) {
        ALL_ONES
    } else if value.div_euclid(27) == ALL_TWOS.div_euclid(27) {
        ALL_TWOS
    } else {
        return Err(LAYOUT);
    };
    reset_chunk_word(emitter, CHUNK_SCRATCH, false)?;
    if base == ALL_TWOS {
        rotate(emitter, NEAR_TWOS)?;
        chunk_access(emitter, CHUNK_SCRATCH, LinearOpcode::CrazyData)?;
    }
    patch(emitter, base, value)
}

fn digit_changes(mut mask: u32) -> u32 {
    let mut total = 0u32;
    for _ in 0..3u32 {
        total = total.saturating_add(u32::from(mask.rem_euclid(3) != 2));
        mask = mask.div_euclid(3);
    }
    total
}

fn patch_cost(before: u32, after: u32) -> u32 {
    // This is only an ordering heuristic, not a resource estimate.
    let prefix = if before.div_euclid(27) == after.div_euclid(27) {
        0
    } else {
        10
    };
    let [first, second] =
        patch_columns(before.rem_euclid(27), after.rem_euclid(27));
    digit_changes(first)
        .saturating_add(digit_changes(second))
        .saturating_add(prefix)
}

fn materialize_masks(
    emitter: &mut Emitter<'_>,
    mut remaining: Vec<(u32, u32)>,
    patch: super::ScratchPatchBuilder,
) -> Result<Option<u32>, BuildError> {
    let anchors = [(CHUNK_ANCHOR, CHUNK_PAGE_BANK)];
    let mut prior = None;
    while let Some((offset, _)) =
        remaining
            .iter()
            .enumerate()
            .min_by_key(|&(_, &(address, value))| {
                (
                    prior.map_or(0, |before| patch_cost(before, value)),
                    value,
                    address,
                )
            })
    {
        let (address, value) = remaining.swap_remove(offset);
        if let Some(before) = prior.filter(|before: &u32| {
            before.div_euclid(27) == value.div_euclid(27)
        }) {
            if before == value {
                reload_chunk(emitter)?;
            } else {
                patch(emitter, before, value)?;
                emitter.walk(CHUNK_RESET)?;
            }
        } else {
            synthesize_local(emitter, value, patch)?;
        }
        store_anchored(emitter, address, &anchors)?;
        prior = Some(value);
    }
    Ok(prior)
}

pub(super) fn prepare_local_chunk_bank(
    emitter: &mut Emitter<'_>,
    near: &[(u32, u32)],
) -> Result<(), BuildError> {
    let masks = chunk_masks()?;
    // The return-pointer pair is the only bank seed we need to
    // synthesize with the original slow fifteen-trit boot routine.
    prepare_elementary_masks(emitter, near, &masks, return_mask)?;
    finish_local_chunk_bank(emitter, masks)
}

fn apply_boot_column(
    emitter: &mut Emitter<'_>,
    column: u32,
    mode: EarlyBootMode,
) -> Result<(), BuildError> {
    let digit = column.rem_euclid(3);
    if digit != 2 {
        boot_read_column(
            emitter,
            if digit == 0 {
                2
            } else {
                0
            },
            mode,
        )?;
        boot_access(
            emitter,
            BOOT_WORD,
            LinearOpcode::CrazyData,
            mode.deferred(),
        )?;
        super::boot_constant(emitter, NEAR_TWOS, mode)?;
        boot_access(
            emitter,
            BOOT_WORD,
            LinearOpcode::CrazyData,
            mode.deferred(),
        )?;
    }
    Ok(())
}

fn patch_boot_word(
    emitter: &mut Emitter<'_>,
    mut before: u32,
    mut after: u32,
    mode: EarlyBootMode,
) -> Result<(), BuildError> {
    for _ in 0..15u32 {
        for column in patch_columns(before.rem_euclid(3), after.rem_euclid(3)) {
            apply_boot_column(emitter, column, mode)?;
        }
        before = before.div_euclid(3);
        after = after.div_euclid(3);
        boot_access(
            emitter,
            BOOT_WORD,
            LinearOpcode::RotateData,
            mode.deferred(),
        )?;
    }
    if before != 0 || after != 0 {
        return Err(LAYOUT);
    }
    Ok(())
}

fn synthesize_boot_word(
    emitter: &mut Emitter<'_>,
    prior: Option<u32>,
    value: u32,
    mode: EarlyBootMode,
) -> Result<(), BuildError> {
    let Some(previous_value) = prior else {
        return boot_word(emitter, value, mode);
    };
    let start = emitter.source.len();
    let data = emitter.data;
    let result = patch_boot_word(emitter, previous_value, value, mode);
    let patch_end = emitter.data;
    let patch = emitter.source.split_off(start);
    emitter.data = data;
    let fresh = boot_word(emitter, value, mode);
    if result.is_ok()
        && (fresh.is_err()
            || patch.len() < emitter.source.len().saturating_sub(start))
    {
        emitter.source.truncate(start);
        emitter.source.extend(patch);
        emitter.data = patch_end;
        Ok(())
    } else {
        fresh
    }
}

pub(super) fn prepare_batched_chunk_bank(
    emitter: &mut Emitter<'_>,
    near: &[(u32, u32)],
) -> Result<(), BuildError> {
    prepare_batched_chunk_bank_with(emitter, near, EarlyBootMode::Original)
}

fn prepare_batched_chunk_bank_with(
    emitter: &mut Emitter<'_>,
    near: &[(u32, u32)],
    mode: EarlyBootMode,
) -> Result<(), BuildError> {
    let masks = chunk_masks()?;
    prepare_elementary_masks_with(
        emitter,
        near,
        &masks,
        (return_mask, synthesize_boot_word, mode),
    )?;
    finish_local_chunk_bank(emitter, masks)
}

fn finish_local_chunk_bank(
    emitter: &mut Emitter<'_>,
    masks: Vec<(u32, u32)>,
) -> Result<(), BuildError> {
    initialize_chunk_controls(emitter)?;
    let remaining = masks
        .into_iter()
        .filter(|&(address, _)| !return_mask(address))
        .map(|(address, value)| (address, profile_crazy(ALL_ONES, value, 15)))
        .collect::<Vec<_>>();
    normalize_mask_bank(
        emitter,
        remaining.iter().map(|&(address, _)| address).collect(),
    )?;
    let _last = materialize_masks(emitter, remaining, patch_local)?;
    initialize_chunk_pages(emitter)
}

// The all-two fold exchanges trits one and two in place. The native
// rotate then changes the alignment without synthesizing another mask.
// These operations modify only the ordinary scratch; the selected patch
// still restores the exact target orientation before the caller stores A.
fn transformed_scratch(
    emitter: &mut Emitter<'_>,
    (before, after): (u32, u32),
    (complement, rotations): (bool, u32),
    (patch, short_end): (super::ScratchPatchBuilder, bool),
) -> Result<(), BuildError> {
    let mut value = before;
    if complement {
        emitter.go(CHUNK_TWOS)?;
        let _: u32 = emitter.linear(LinearOpcode::RotateData)?;
        emitter.walk(CHUNK_RETURN)?;
        emitter.jump(CHUNK_SCRATCH)?;
        let _: u32 = emitter.linear(LinearOpcode::CrazyData)?;
        value = profile_crazy(value, ALL_TWOS, 15);
    }
    for _ in 0..rotations {
        rotate_scratch(emitter)?;
        value = profile_rotate(value, ALL_TWOS.saturating_add(1));
    }
    if value == after {
        finish_scratch(emitter, short_end)
    } else {
        patch(emitter, value, after)
    }
}

fn transform_cost(
    value: u32,
    after: u32,
    rotations: u32,
    complement: bool,
) -> u32 {
    let complement_cost = if complement {
        8
    } else {
        0
    };
    patch_distance(value, after)
        .saturating_add(rotations.saturating_mul(2))
        .saturating_add(complement_cost)
}

fn transform_candidates(before: u32, after: u32) -> Vec<TransformCandidate> {
    let mut candidates = Vec::new();
    for complement in [false, true] {
        let mut value = if complement {
            profile_crazy(before, ALL_TWOS, 15)
        } else {
            before
        };
        for rotations in 0..15u32 {
            if complement || rotations != 0 {
                let cost = transform_cost(value, after, rotations, complement);
                candidates.push((cost, complement, rotations));
            }
            value = profile_rotate(value, ALL_TWOS.saturating_add(1));
        }
    }
    candidates.sort_unstable();
    candidates.truncate(4);
    candidates
}

pub(super) fn patch_rotated_scratch(
    emitter: &mut Emitter<'_>,
    before: u32,
    after: u32,
) -> Result<(), BuildError> {
    patch_transformed_scratch(emitter, before, after, (patch_word, false))
}

fn patch_transformed_scratch(
    emitter: &mut Emitter<'_>,
    before: u32,
    after: u32,
    (patch, short_end): (super::ScratchPatchBuilder, bool),
) -> Result<(), BuildError> {
    let start = emitter.source.len();
    let data = emitter.data;
    patch(emitter, before, after)?;
    let mut best_end = emitter.data;
    let mut best = emitter.source.split_off(start);
    for (_, complement, rotations) in transform_candidates(before, after) {
        emitter.data = data;
        let result = transformed_scratch(
            emitter,
            (before, after),
            (complement, rotations),
            (patch, short_end),
        );
        let alternative = emitter.source.split_off(start);
        if result.is_ok() && alternative.len() < best.len() {
            best = alternative;
            best_end = emitter.data;
        }
    }
    emitter.source.extend(best);
    emitter.data = best_end;
    Ok(())
}

pub(super) fn prepare_shortcut_chunk_bank(
    emitter: &mut Emitter<'_>,
    near: &[(u32, u32)],
) -> Result<(), BuildError> {
    prepare_batched_chunk_bank(emitter, near)?;
    finish_shortcut_chunk_bank(emitter)
}

pub(super) fn prepare_deferred_chunk_bank(
    emitter: &mut Emitter<'_>,
    near: &[(u32, u32)],
) -> Result<(), BuildError> {
    prepare_batched_chunk_bank_with(emitter, near, EarlyBootMode::Deferred)?;
    finish_shortcut_chunk_bank(emitter)
}

pub(super) fn prepare_frame_shortcut_chunk_bank(
    emitter: &mut Emitter<'_>,
    near: &[(u32, u32)],
) -> Result<(), BuildError> {
    prepare_deferred_chunk_bank(emitter, near)?;
    reset_chunk_word(emitter, FRAME_SHORTCUT, false)?;
    chunk_word(
        emitter,
        profile_crazy(ALL_ONES, previous(LOCAL_ONES)?, 15),
        false,
    )?;
    chunk_access(emitter, FRAME_SHORTCUT, LinearOpcode::CrazyData)
}

// These early paths cannot depend on the page directory or any of the
// fast returns that this bank is in the process of installing.
fn apply_early_column(
    emitter: &mut Emitter<'_>,
    column: u32,
    _fast: bool,
) -> Result<(), BuildError> {
    if matches!(column, 24 | 25) {
        read_early_local_column(emitter, column, false)?;
        finish_chunk_column(emitter)
    } else {
        apply_chunk_column(emitter, column, false)
    }
}

// The unpaged path has a full linear mask walk; local columns avoid
// both that walk and the distant uniform reload. Rank the finite pair
// table by these costs before comparing complete emitted alternatives.
const fn early_column_cost(column: u32) -> u32 {
    match column {
        26 => 0,
        24 | 25 => 32,
        _ => 140u32.saturating_add(4u32.saturating_mul(column)),
    }
}

fn early_pair_cost(pair: [u32; 2]) -> (u32, [u32; 2]) {
    let [first, second] = pair;
    (
        early_column_cost(first).saturating_add(early_column_cost(second)),
        pair,
    )
}

fn early_patch_columns(before: u32, after: u32) -> [u32; 2] {
    EARLY_CHOICES
        .get_or_init(|| patch_choices_with_cost(early_pair_cost))
        .get(&(before, after))
        .copied()
        .unwrap_or_else(|| patch_columns(before, after))
}

fn reuse_early_scratch(
    emitter: &mut Emitter<'_>,
    before: u32,
    after: u32,
) -> Result<(), BuildError> {
    let start = emitter.source.len();
    let data = emitter.data;
    let patched = patch_word_with_planner(
        emitter,
        before,
        after,
        (apply_early_column, early_patch_columns, false),
    );
    let patch_end = emitter.data;
    let patch = emitter.source.split_off(start);
    emitter.data = data;
    let fresh = chunk_word_with_columns(
        emitter,
        after,
        false,
        (apply_early_column, false),
    );
    if patched.is_ok()
        && (fresh.is_err()
            || patch.len() < emitter.source.len().saturating_sub(start))
    {
        emitter.source.truncate(start);
        emitter.source.extend(patch);
        emitter.data = patch_end;
        Ok(())
    } else {
        fresh
    }
}

fn initialize_reused_pages(
    emitter: &mut Emitter<'_>,
    mut prior: u32,
) -> Result<u32, BuildError> {
    let pages = (0..super::CHUNK_PAGE_COUNT)
        .map(chunk_page)
        .collect::<Result<Vec<_>, _>>()?;
    normalize_mask_bank(
        emitter,
        pages.iter().map(|&(slot, _)| slot).collect(),
    )?;
    let anchors = [(CHUNK_ANCHOR, CHUNK_PAGE_BANK)];
    for (address, base) in pages {
        let value = profile_crazy(ALL_ONES, previous(base)?, 15);
        reuse_early_scratch(emitter, prior, value)?;
        store_anchored(emitter, address, &anchors)?;
        prior = value;
    }
    Ok(prior)
}

// The spike is dead after the elementary columns are installed. Its
// replacement all-one word and the untouched even cell between the
// scratch controls let the local reads avoid the distant uniform bank.
fn read_early_local_column(
    emitter: &mut Emitter<'_>,
    column: u32,
    _fast: bool,
) -> Result<(), BuildError> {
    let reset = CHUNK_TWOS.saturating_add(1);
    if (CHUNK_NEXT..=reset).contains(&emitter.data) {
        emitter.walk(reset)?;
        emitter.jump(super::FRAME)?;
    }
    emitter.go(super::BOOT_SPIKE)?;
    let _: u32 = emitter.linear(LinearOpcode::RotateData)?;
    let prefix = if column == 24 {
        super::BOOT_ZERO_PREFIX
    } else {
        super::BOOT_ONE_PREFIX
    };
    emitter.walk(prefix)?;
    let _: u32 = emitter.linear(LinearOpcode::CrazyData)?;
    emitter.walk(prefix.checked_add(2).ok_or(LAYOUT)?)?;
    let _: u32 = emitter.linear(LinearOpcode::CrazyData)?;
    emitter.walk(CHUNK_SCRATCH)
}

fn patch_early_local(
    emitter: &mut Emitter<'_>,
    before: u32,
    after: u32,
) -> Result<(), BuildError> {
    patch_local_with(emitter, before, after, read_early_local_column)
}

pub(super) fn prepare_reused_page_chunk_bank(
    emitter: &mut Emitter<'_>,
    near: &[(u32, u32)],
) -> Result<(), BuildError> {
    prepare_reused_page_chunk_bank_with(emitter, near, EarlyBootMode::Deferred)
}

pub(super) fn prepare_local_constant_chunk_bank(
    emitter: &mut Emitter<'_>,
    near: &[(u32, u32)],
) -> Result<(), BuildError> {
    prepare_reused_page_chunk_bank_with(
        emitter,
        near,
        EarlyBootMode::LocalConstants,
    )
}

fn prepare_reused_page_chunk_bank_with(
    emitter: &mut Emitter<'_>,
    near: &[(u32, u32)],
    mode: EarlyBootMode,
) -> Result<(), BuildError> {
    let masks = chunk_masks()?;
    prepare_elementary_masks_with(
        emitter,
        near,
        &masks,
        (return_mask, synthesize_boot_word, mode),
    )?;
    initialize_chunk_controls(emitter)?;
    let remaining = masks
        .into_iter()
        .filter(|&(address, _)| !return_mask(address))
        .map(|(address, value)| (address, profile_crazy(ALL_ONES, value, 15)))
        .collect::<Vec<_>>();
    normalize_mask_bank(
        emitter,
        remaining.iter().map(|&(address, _)| address).collect(),
    )?;
    reset_chunk_word(emitter, super::BOOT_SPIKE, false)?;
    let prior = materialize_masks(emitter, remaining, patch_early_local)?
        .ok_or(LAYOUT)?;
    let page_value = initialize_reused_pages(emitter, prior)?;
    for address in [LOCAL_ONES, LOCAL_BANK] {
        rotate(emitter, NEAR_ZERO)?;
        chunk_access(emitter, address, LinearOpcode::CrazyData)?;
    }
    let bank_value = profile_crazy(ALL_ONES, previous(CHUNK_PAGE_BANK)?, 15);
    reuse_early_scratch(emitter, page_value, bank_value)?;
    chunk_access(emitter, LOCAL_BANK, LinearOpcode::CrazyData)?;
    reset_chunk_word(emitter, FRAME_SHORTCUT, false)?;
    let frame_value = profile_crazy(ALL_ONES, previous(LOCAL_ONES)?, 15);
    reuse_early_scratch(emitter, bank_value, frame_value)?;
    chunk_access(emitter, FRAME_SHORTCUT, LinearOpcode::CrazyData)
}

fn finish_shortcut_chunk_bank(
    emitter: &mut Emitter<'_>,
) -> Result<(), BuildError> {
    // Normalize both virgin cells and synthesize the exact immutable
    // pointer through the already initialized baseline bank.
    for address in [LOCAL_ONES, LOCAL_BANK] {
        rotate(emitter, NEAR_ZERO)?;
        chunk_access(emitter, address, LinearOpcode::CrazyData)?;
    }
    chunk_word(
        emitter,
        profile_crazy(ALL_ONES, previous(CHUNK_PAGE_BANK)?, 15),
        false,
    )?;
    chunk_access(emitter, LOCAL_BANK, LinearOpcode::CrazyData)
}

fn apply_shortcut_column(
    emitter: &mut Emitter<'_>,
    column: u32,
    fast: bool,
) -> Result<(), BuildError> {
    // Only enter the new path from the canonical scratch endpoint.
    // Other initial pointer positions retain the original access route.
    if !fast || emitter.data != CHUNK_NEXT {
        return apply_chunk_column(emitter, column, fast);
    }
    read_shortcut_column(emitter, column)
}

fn apply_frame_shortcut_column(
    emitter: &mut Emitter<'_>,
    column: u32,
    fast: bool,
) -> Result<(), BuildError> {
    if !fast {
        return apply_chunk_column(emitter, column, false);
    }
    if emitter.data != CHUNK_NEXT {
        emitter.go(FRAME_SHORTCUT)?;
        emitter.jump(LOCAL_ONES)?;
    }
    read_shortcut_column(emitter, column)
}

fn read_shortcut_column(
    emitter: &mut Emitter<'_>,
    column: u32,
) -> Result<(), BuildError> {
    emitter.walk(LOCAL_ONES)?;
    let _: u32 = emitter.linear(LinearOpcode::RotateData)?;
    emitter.jump(CHUNK_PAGE_BANK)?;
    let (slot, base) = chunk_page(column.div_euclid(4))?;
    emitter.walk(slot)?;
    emitter.jump(base)?;
    let address = CHUNK_BANK
        .checked_add(column.checked_mul(4).ok_or(LAYOUT)?)
        .ok_or(LAYOUT)?;
    finish_shortcut_mask(emitter, address)
}

fn finish_shortcut_mask(
    emitter: &mut Emitter<'_>,
    address: u32,
) -> Result<(), BuildError> {
    emitter.walk(address)?;
    let _: u32 = emitter.linear(LinearOpcode::CrazyData)?;
    emitter.walk(address.checked_add(2).ok_or(LAYOUT)?)?;
    let _: u32 = emitter.linear(LinearOpcode::CrazyData)?;
    emitter.jump(CHUNK_SCRATCH)?;
    finish_chunk_column(emitter)
}

fn hot_mask_address(index: usize) -> Result<u32, BuildError> {
    LOCAL_BANK
        .checked_add(u32::try_from(index).map_err(|_error| LAYOUT)?)
        .and_then(|address| address.checked_add(1))
        .ok_or(LAYOUT)
}

fn mask_address(column: u32) -> Result<u32, BuildError> {
    CHUNK_BANK
        .checked_add(column.checked_mul(4).ok_or(LAYOUT)?)
        .ok_or(LAYOUT)
}

pub(super) fn initialize_hot_mask_roots<const N: usize>(
    emitter: &mut Emitter<'_>,
    scratch: &mut super::ChunkWord,
) -> Result<(), BuildError> {
    let columns = HOT_MASKS.get(..N).ok_or(LAYOUT)?;
    let mut pending = (0..N)
        .map(hot_mask_address)
        .collect::<Result<Vec<_>, _>>()?;
    while let Some(&first) = pending.first() {
        rotate(emitter, NEAR_ZERO)?;
        emitter.go(first)?;
        for &address in &pending {
            emitter.walk(address)?;
            let _: u32 = emitter.linear(LinearOpcode::CrazyData)?;
        }
        emitter.walk(CHUNK_RESET)?;
        pending = pending.into_iter().skip(1).step_by(2).collect();
    }
    let mut entries = columns
        .iter()
        .copied()
        .enumerate()
        .map(|(index, column)| {
            let address = hot_mask_address(index)?;
            let value = previous(mask_address(column)?)?;
            Ok((value, address))
        })
        .collect::<Result<Vec<_>, BuildError>>()?;
    entries.sort_unstable();
    for (value, address) in entries {
        scratch.synthesize(emitter, profile_crazy(ALL_ONES, value, 15))?;
        chunk_access(emitter, address, LinearOpcode::CrazyData)?;
    }
    scratch.patch = patch_hot_mask_scratch::<N>;
    scratch.fresh = fresh_hot_mask_word::<N>;
    scratch.order = Some(order_hot_shortlist::<N>);
    Ok(())
}

pub(super) fn initialize_uniform_mask_roots<const N: usize>(
    emitter: &mut Emitter<'_>,
    scratch: &mut super::ChunkWord,
) -> Result<(), BuildError> {
    initialize_hot_mask_roots::<N>(emitter, scratch)?;
    // The slow boot scratch has finished its lifetime; reuse its odd cell.
    reset_chunk_word(emitter, LOCAL_CLEAR_ONES, false)?;
    rotate(emitter, super::NEAR_ONES)?;
    chunk_access(emitter, LOCAL_CLEAR_ZERO, LinearOpcode::CrazyData)?;
    reset_chunk_word(emitter, FRAME_CONSTANT_ENTRY, false)?;
    scratch.synthesize(
        emitter,
        profile_crazy(ALL_ONES, previous(LOCAL_CLEAR_ONES)?, 15),
    )?;
    emitter.walk(CHUNK_RESET)?;
    chunk_access(emitter, FRAME_CONSTANT_ENTRY, LinearOpcode::CrazyData)?;
    scratch.patch = patch_uniform_scratch::<N>;
    Ok(())
}

pub(super) fn initialize_repeated_mask_roots(
    emitter: &mut Emitter<'_>,
    scratch: &mut super::ChunkWord,
) -> Result<(), BuildError> {
    initialize_repeat_mask_roots(emitter, scratch, RepeatMode::Contiguous)
}

pub(super) fn initialize_clustered_mask_roots<const EARLY: bool>(
    emitter: &mut Emitter<'_>,
    scratch: &mut super::ChunkWord,
) -> Result<(), BuildError> {
    initialize_repeat_mask_roots(
        emitter,
        scratch,
        if EARLY {
            RepeatMode::BatchedReturns
        } else {
            RepeatMode::Nearby
        },
    )
}

// Reuse the same zero accumulator across alternating virgin near roots.
pub(super) fn initialize_batched_root_mask_roots(
    emitter: &mut Emitter<'_>,
    scratch: &mut super::ChunkWord,
) -> Result<(), BuildError> {
    initialize_clustered_mask_roots::<true>(emitter, scratch)?;
    scratch.batch_roots = true;
    Ok(())
}

pub(super) fn normalize_near_roots(
    emitter: &mut Emitter<'_>,
    roots: &[(u32, u32)],
) -> Result<(), BuildError> {
    let mut pending = roots
        .iter()
        .map(|&(address, _)| address)
        .collect::<Vec<_>>();
    let occupied = pending.iter().copied().collect::<BTreeSet<_>>();
    pending.sort_unstable();
    while let Some(&first) = pending.first() {
        super::fast_rotate(emitter, NEAR_ZERO)?;
        super::fast_go(emitter, first)?;
        for &address in &pending {
            emitter.walk(address)?;
            let _: u32 = emitter.linear(LinearOpcode::CrazyData)?;
        }
        emitter.walk(super::near_root_reset(
            *pending.last().ok_or(LAYOUT)?,
            &occupied,
        )?)?;
        pending = pending.into_iter().skip(1).step_by(2).collect();
    }
    Ok(())
}

fn initialize_repeat_mask_roots(
    emitter: &mut Emitter<'_>,
    scratch: &mut super::ChunkWord,
    mode: RepeatMode,
) -> Result<(), BuildError> {
    initialize_uniform_mask_roots::<8>(emitter, scratch)?;
    scratch.repeat_cluster = Some(mode);
    if matches!(mode, RepeatMode::BatchedReturns) {
        scratch.order = Some(order_wide_shortlist);
    }
    Ok(())
}

fn repeat_sweep(
    emitter: &mut Emitter<'_>,
    geometry: RepeatGeometry<'_>,
    addresses: &[u32],
) -> Result<(), BuildError> {
    let (anchors, protected, extra) = geometry;
    let first = *addresses.first().ok_or(LAYOUT)?;
    let last = *addresses.last().ok_or(LAYOUT)?;
    super::go_target_in_phase(emitter, first, anchors, true)?;
    for &address in addresses {
        emitter.walk(address)?;
        let _: u32 = emitter.linear(LinearOpcode::CrazyData)?;
    }
    let reset =
        super::target_reset(last, protected, extra, emitter.tape_bounds.limit)?;
    emitter.walk(reset)
}

fn normalize_repeat(
    emitter: &mut Emitter<'_>,
    geometry: RepeatGeometry<'_>,
    addresses: &[u32],
) -> Result<(), BuildError> {
    let mut pending = addresses.to_vec();
    while !pending.is_empty() {
        super::fast_rotate(emitter, NEAR_ZERO)?;
        repeat_sweep(emitter, geometry, &pending)?;
        pending = pending.into_iter().skip(1).step_by(2).collect();
    }
    Ok(())
}

fn repeat_finish(
    emitter: &mut Emitter<'_>,
    geometry: RepeatGeometry<'_>,
    (seed, routing): (super::ChunkSeedAccess, &super::SeedRouting<'_>),
    (value, address, current): (u32, u32, u32),
) -> Result<(), BuildError> {
    let (anchors, protected, extra) = geometry;
    let reset = super::target_reset(
        address,
        protected,
        extra,
        emitter.tape_bounds.limit,
    )?;
    let inverse = profile_crazy(ALL_ONES, value, 15);
    // Every tail's intermediate word is known from the preceding sweep.
    // It is either all ones or an exact alternation of the inverse.
    let first = profile_crazy(current, inverse, 15);
    if first != value && profile_crazy(first, inverse, 15) != value {
        return Err(LAYOUT);
    }
    super::fast_load(emitter, seed, (inverse, None), routing)?;
    super::fast_store(emitter, address, anchors, (reset, true))?;
    if first != value {
        super::fast_load(emitter, seed, (inverse, Some(first)), routing)?;
        super::fast_store(emitter, address, anchors, (reset, true))?;
    }
    Ok(())
}

fn repeat_finish_legacy(
    emitter: &mut Emitter<'_>,
    geometry: RepeatGeometry<'_>,
    (seed, routing): (super::ChunkSeedAccess, &super::SeedRouting<'_>),
    (inverse, address): (u32, u32),
) -> Result<(), BuildError> {
    let (anchors, protected, extra) = geometry;
    let reset = super::target_reset(
        address,
        protected,
        extra,
        emitter.tape_bounds.limit,
    )?;
    super::fast_rotate(emitter, super::NEAR_ONES)?;
    super::fast_store(emitter, address, anchors, (reset, true))?;
    super::fast_store(emitter, address, anchors, (reset, true))?;
    super::fast_load(emitter, seed, (inverse, None), routing)?;
    super::fast_store(emitter, address, anchors, (reset, true))
}

fn materialize_repeat(
    emitter: &mut Emitter<'_>,
    geometry: RepeatGeometry<'_>,
    (seed, routing): (super::ChunkSeedAccess, &super::SeedRouting<'_>),
    (value, addresses, mode): RepeatBatch<'_>,
) -> Result<(), BuildError> {
    // Normalize only existing proposed targets; no spare tape words are
    // reserved or changed. The first odd-length sweep ends with A=value.
    normalize_repeat(emitter, geometry, addresses)?;
    let inverse = profile_crazy(ALL_ONES, value, 15);
    let mut pending = addresses.to_vec();
    let mut remainder = Vec::new();
    if pending.len().is_multiple_of(2) {
        remainder.push((pending.pop().ok_or(LAYOUT)?, ALL_ONES));
    }
    super::fast_load(emitter, seed, (inverse, None), routing)?;
    repeat_sweep(emitter, geometry, &pending)?;
    pending = pending.into_iter().skip(1).step_by(2).collect();
    let mut current = inverse;
    // Every later even-length sweep starts and ends with A=value. Its
    // unfinished positions share the exact same intermediate word.
    while pending.len() >= 2 {
        if !pending.len().is_multiple_of(2) {
            remainder.push((pending.pop().ok_or(LAYOUT)?, current));
        }
        let intermediate = profile_crazy(current, value, 15);
        if profile_crazy(current, intermediate, 15) != value {
            return Err(LAYOUT);
        }
        repeat_sweep(emitter, geometry, &pending)?;
        pending = pending.into_iter().step_by(2).collect();
        current = intermediate;
    }
    // Dropped odd tails can have different intermediate words. Their
    // exact current values determine whether one or two folds suffice.
    remainder.extend(pending.into_iter().map(|address| (address, current)));
    for (address, word) in remainder {
        if matches!(mode, RepeatMode::Nearby | RepeatMode::BatchedReturns) {
            repeat_finish(
                emitter,
                geometry,
                (seed, routing),
                (value, address, word),
            )?;
        } else {
            repeat_finish_legacy(
                emitter,
                geometry,
                (seed, routing),
                (inverse, address),
            )?;
        }
    }
    Ok(())
}

fn individual_repeat_cost(
    emitter: &mut Emitter<'_>,
    (anchors, protected, extra): RepeatGeometry<'_>,
    (seed, routing): (super::ChunkSeedAccess, &super::SeedRouting<'_>),
    (value, addresses): (u32, &[u32]),
) -> Result<usize, BuildError> {
    // Compare with an optimistic individual schedule: every target
    // is already normalized and A is already the first inverse.
    let start = emitter.source.len();
    let data = emitter.data;
    let inverse = profile_crazy(ALL_ONES, value, 15);
    let result = (|| {
        let mut accumulator = Some(inverse);
        for &address in addresses {
            if accumulator != Some(inverse) {
                super::fast_load(
                    emitter,
                    seed,
                    (inverse, accumulator),
                    routing,
                )?;
            }
            let reset = super::target_reset(
                address,
                protected,
                extra,
                emitter.tape_bounds.limit,
            )?;
            super::fast_store(emitter, address, anchors, (reset, true))?;
            accumulator = Some(value);
        }
        Ok(emitter.source.len().saturating_sub(start))
    })();
    emitter.source.truncate(start);
    emitter.data = data;
    result
}

fn materialize_ranked_repeat(
    emitter: &mut Emitter<'_>,
    geometry: RepeatGeometry<'_>,
    (seed, routing): (super::ChunkSeedAccess, &super::SeedRouting<'_>),
    (value, addresses): (u32, &[u32]),
) -> Result<bool, BuildError> {
    let individual = individual_repeat_cost(
        emitter,
        geometry,
        (seed, routing),
        (value, addresses),
    )?;
    let start = emitter.source.len();
    let data = emitter.data;
    materialize_repeat(
        emitter,
        geometry,
        (seed, routing),
        (value, addresses, RepeatMode::Nearby),
    )?;
    if emitter.source.len().saturating_sub(start) < individual {
        Ok(true)
    } else {
        emitter.source.truncate(start);
        emitter.data = data;
        Ok(false)
    }
}

pub(super) fn materialize_repeated_words(
    emitter: &mut Emitter<'_>,
    words: &super::Words,
    anchors: &[(super::TargetSlot, u32)],
    ((seeds, routing, completed), mode): (RepeatPlan<'_, '_>, RepeatMode),
) -> Result<(), BuildError> {
    let (gap, minimum) = mode.limits();
    let protected = words.keys().copied().collect::<BTreeSet<_>>();
    let mut by_value = BTreeMap::<u32, Vec<u32>>::new();
    for (&address, &value) in words {
        if !completed.contains(&address)
            && mode.accepts(value)
            && matches!(
                seeds.get(&value),
                Some(super::ChunkSeedAccess::Shared(_))
            )
        {
            by_value.entry(value).or_default().push(address);
        }
    }
    for (value, candidates) in by_value {
        let seed = *seeds.get(&value).ok_or(LAYOUT)?;
        for group in candidates
            .chunk_by(|left, right| right.saturating_sub(*left) <= gap)
        {
            if group.len() < minimum {
                continue;
            }
            let geometry = (anchors, &protected, routing.extra);
            let selected = if matches!(
                mode,
                RepeatMode::Nearby | RepeatMode::BatchedReturns
            ) {
                materialize_ranked_repeat(
                    emitter,
                    geometry,
                    (seed, routing),
                    (value, group),
                )?
            } else {
                materialize_repeat(
                    emitter,
                    geometry,
                    (seed, routing),
                    (value, group, mode),
                )?;
                true
            };
            if selected {
                completed.extend(group.iter().copied());
            }
        }
    }
    Ok(())
}

fn uniform_scratch_transform(
    emitter: &mut Emitter<'_>,
    (before, after): (u32, u32),
    (operand, rotations): (u32, u32),
    patch: super::ScratchPatchBuilder,
) -> Result<(), BuildError> {
    emitter.go(FRAME_CONSTANT_ENTRY)?;
    emitter.jump(LOCAL_CLEAR_ONES)?;
    if operand == 0 {
        emitter.walk(LOCAL_CLEAR_ZERO)?;
    }
    let _: u32 = emitter.linear(LinearOpcode::RotateData)?;
    emitter.walk(CHUNK_SCRATCH)?;
    let _: u32 = emitter.linear(LinearOpcode::CrazyData)?;
    let mut value = profile_crazy(before, operand, 15);
    for _ in 0..rotations {
        rotate_scratch(emitter)?;
        value = profile_rotate(value, ALL_TWOS.saturating_add(1));
    }
    if value == after {
        finish_scratch(emitter, true)
    } else {
        patch(emitter, value, after)
    }
}

fn uniform_transform_candidates<const N: usize>(
    before: u32,
    after: u32,
) -> Vec<UniformCandidate> {
    let mut candidates = Vec::new();
    for operand in [0, ALL_ONES] {
        let mut value = profile_crazy(before, operand, 15);
        for rotations in 0..15u32 {
            let cost = hot_patch_distance::<N>(value, after)
                .saturating_add(rotations.saturating_mul(2))
                .saturating_add(13);
            candidates.push((cost, operand, rotations));
            value = profile_rotate(value, ALL_TWOS.saturating_add(1));
        }
    }
    candidates.sort_unstable();
    candidates.truncate(4);
    candidates
}

fn patch_uniform_scratch<const N: usize>(
    emitter: &mut Emitter<'_>,
    before: u32,
    after: u32,
) -> Result<(), BuildError> {
    let start = emitter.source.len();
    let data = emitter.data;
    patch_hot_mask_scratch::<N>(emitter, before, after)?;
    let mut best_end = emitter.data;
    let mut best = emitter.source.split_off(start);
    for (_, operand, rotations) in
        uniform_transform_candidates::<N>(before, after)
    {
        emitter.data = data;
        let result = uniform_scratch_transform(
            emitter,
            (before, after),
            (operand, rotations),
            patch_hot_mask_word::<N>,
        );
        let alternative = emitter.source.split_off(start);
        if result.is_ok() && alternative.len() < best.len() {
            best = alternative;
            best_end = emitter.data;
        }
    }
    emitter.source.extend(best);
    emitter.data = best_end;
    Ok(())
}

fn apply_hot_mask_column<const N: usize>(
    emitter: &mut Emitter<'_>,
    column: u32,
    fast: bool,
) -> Result<(), BuildError> {
    let Some(index) = HOT_MASKS.iter().take(N).position(|&mask| mask == column)
    else {
        return apply_frame_shortcut_column(emitter, column, fast);
    };
    if !fast {
        return apply_chunk_column(emitter, column, false);
    }
    if emitter.data != CHUNK_NEXT {
        emitter.go(FRAME_SHORTCUT)?;
        emitter.jump(LOCAL_ONES)?;
    }
    emitter.walk(LOCAL_ONES)?;
    let _: u32 = emitter.linear(LinearOpcode::RotateData)?;
    emitter.walk(hot_mask_address(index)?)?;
    let address = mask_address(column)?;
    emitter.jump(address)?;
    finish_shortcut_mask(emitter, address)
}

fn hot_column_cost<const N: usize>(column: u32) -> u32 {
    HOT_MASKS
        .iter()
        .take(N)
        .position(|&mask| mask == column)
        .and_then(|index| u32::try_from(index).ok())
        .map_or_else(
            || shortcut_column_cost(column),
            |index| 20u32.saturating_add(index),
        )
}

fn hot_pair_cost<const N: usize>(pair: [u32; 2]) -> (u32, [u32; 2]) {
    let [first, second] = pair;
    (
        hot_column_cost::<N>(first)
            .saturating_add(hot_column_cost::<N>(second)),
        pair,
    )
}

fn hot_patch_columns<const N: usize>(before: u32, after: u32) -> [u32; 2] {
    HOT_CHOICES
        .get(N)
        .and_then(|choices| {
            choices
                .get_or_init(|| patch_choices_with_cost(hot_pair_cost::<N>))
                .get(&(before, after))
        })
        .copied()
        .unwrap_or_else(|| patch_columns(before, after))
}

pub(super) fn initialize_adjacent_return(
    emitter: &mut Emitter<'_>,
    scratch: &mut super::ChunkWord,
) -> Result<(), BuildError> {
    super::fast_rotate(emitter, NEAR_ZERO)?;
    chunk_access(emitter, ADJACENT_RETURN, LinearOpcode::CrazyData)?;
    scratch.synthesize(
        emitter,
        profile_crazy(ALL_ONES, previous(CHUNK_SCRATCH)?, 15),
    )?;
    chunk_access(emitter, ADJACENT_RETURN, LinearOpcode::CrazyData)?;
    scratch.patch = patch_adjacent_return_scratch;
    scratch.fresh = fresh_adjacent_return_word;
    Ok(())
}

pub(super) fn initialize_target_entry(
    emitter: &mut Emitter<'_>,
    scratch: &mut super::ChunkWord,
) -> Result<(), BuildError> {
    super::fast_rotate(emitter, NEAR_ZERO)?;
    chunk_access(emitter, TARGET_ENTRY, LinearOpcode::CrazyData)?;
    scratch.synthesize(
        emitter,
        profile_crazy(ALL_ONES, previous(super::TARGET_RETURN)?, 15),
    )?;
    chunk_access(emitter, TARGET_ENTRY, LinearOpcode::CrazyData)?;
    scratch.target_entry = super::ScratchTargetEntry::Local;
    Ok(())
}

pub(super) fn initialize_seed_entry(
    emitter: &mut Emitter<'_>,
    scratch: &mut super::ChunkWord,
) -> Result<(), BuildError> {
    super::fast_rotate(emitter, NEAR_ZERO)?;
    chunk_access(emitter, SEED_ENTRY, LinearOpcode::CrazyData)?;
    scratch.synthesize(
        emitter,
        profile_crazy(ALL_ONES, previous(super::FIRST_HOT_SEED_ROOT)?, 15),
    )?;
    chunk_access(emitter, SEED_ENTRY, LinearOpcode::CrazyData)?;
    scratch.target_entry = super::ScratchTargetEntry::LocalAndSeed;
    Ok(())
}

fn load_adjacent_mask(
    emitter: &mut Emitter<'_>,
    address: u32,
) -> Result<(), BuildError> {
    emitter.walk(address)?;
    let _: u32 = emitter.linear(LinearOpcode::CrazyData)?;
    emitter.walk(address.checked_add(2).ok_or(LAYOUT)?)?;
    let _: u32 = emitter.linear(LinearOpcode::CrazyData)?;
    emitter.jump(CHUNK_SCRATCH)?;
    let _: u32 = emitter.linear(LinearOpcode::CrazyData)?;
    Ok(())
}

fn complement_scratch(emitter: &mut Emitter<'_>) -> Result<(), BuildError> {
    emitter.walk(CHUNK_TWOS)?;
    let _: u32 = emitter.linear(LinearOpcode::RotateData)?;
    if emitter.data != ADJACENT_RETURN {
        return Err(LAYOUT);
    }
    emitter.jump(CHUNK_SCRATCH)?;
    let _: u32 = emitter.linear(LinearOpcode::CrazyData)?;
    Ok(())
}

fn apply_adjacent_return_column(
    emitter: &mut Emitter<'_>,
    column: u32,
    fast: bool,
) -> Result<(), BuildError> {
    if !fast {
        return apply_chunk_column(emitter, column, false);
    }
    apply_single_column(emitter, column)?;
    complement_scratch(emitter)
}

fn apply_single_column(
    emitter: &mut Emitter<'_>,
    column: u32,
) -> Result<(), BuildError> {
    if emitter.data != CHUNK_NEXT {
        emitter.go(FRAME_SHORTCUT)?;
        emitter.jump(LOCAL_ONES)?;
    }
    emitter.walk(LOCAL_ONES)?;
    let _: u32 = emitter.linear(LinearOpcode::RotateData)?;
    let address = mask_address(column)?;
    if let Some(index) =
        HOT_MASKS.iter().take(8).position(|&mask| mask == column)
    {
        emitter.walk(hot_mask_address(index)?)?;
        emitter.jump(address)?;
    } else {
        emitter.jump(CHUNK_PAGE_BANK)?;
        let (slot, base) = chunk_page(column.div_euclid(4))?;
        emitter.walk(slot)?;
        emitter.jump(base)?;
    }
    load_adjacent_mask(emitter, address)
}

fn patch_adjacent_return_word(
    emitter: &mut Emitter<'_>,
    before: u32,
    after: u32,
) -> Result<(), BuildError> {
    patch_word_with_planner(
        emitter,
        before,
        after,
        (apply_adjacent_return_column, hot_patch_columns::<8>, true),
    )
}

fn patch_adjacent_return_scratch(
    emitter: &mut Emitter<'_>,
    before: u32,
    after: u32,
) -> Result<(), BuildError> {
    // Compare the original full uniform/rotation search with the shortened
    // physical mask-return search, from the same source offset and D.
    let start = emitter.source.len();
    let data = emitter.data;
    patch_uniform_scratch::<8>(emitter, before, after)?;
    let mut best_end = emitter.data;
    let mut best = emitter.source.split_off(start);
    emitter.data = data;
    let result = patch_transformed_scratch(
        emitter,
        before,
        after,
        (patch_adjacent_return_word, true),
    );
    let alternative = emitter.source.split_off(start);
    if result.is_ok() && alternative.len() < best.len() {
        best = alternative;
        best_end = emitter.data;
    }
    emitter.source.extend(best);
    emitter.data = best_end;
    Ok(())
}

// Compare the same physical uniform operands with the shorter adjacent
// return enabled for the remaining column patches.
pub(super) fn patch_combined_uniform_scratch(
    emitter: &mut Emitter<'_>,
    before: u32,
    after: u32,
) -> Result<(), BuildError> {
    let start = emitter.source.len();
    let data = emitter.data;
    patch_adjacent_return_scratch(emitter, before, after)?;
    let mut best_end = emitter.data;
    let mut best = emitter.source.split_off(start);
    for (_, operand, rotations) in
        uniform_transform_candidates::<8>(before, after)
    {
        emitter.data = data;
        let result = uniform_scratch_transform(
            emitter,
            (before, after),
            (operand, rotations),
            patch_adjacent_return_word,
        );
        let alternative = emitter.source.split_off(start);
        if result.is_ok() && alternative.len() < best.len() {
            best = alternative;
            best_end = emitter.data;
        }
    }
    emitter.source.extend(best);
    emitter.data = best_end;
    Ok(())
}

// Rotate both the scratch and its desired value to a different chunk
// boundary. Five low-three-trit patches then restore the original
// orientation with exactly one complete rotation cycle.
fn patch_shifted_alignment(
    emitter: &mut Emitter<'_>,
    (mut before, mut after): (u32, u32),
    phase: u32,
) -> Result<(), BuildError> {
    let capacity = ALL_TWOS.checked_add(1).ok_or(LAYOUT)?;
    for _ in 0..phase {
        rotate_scratch(emitter)?;
        before = profile_rotate(before, capacity);
        after = profile_rotate(after, capacity);
    }
    for chunk in 0..5u32 {
        for column in
            hot_patch_columns::<8>(before.rem_euclid(27), after.rem_euclid(27))
        {
            if column != 26 {
                apply_adjacent_return_column(emitter, column, true)?;
            }
        }
        before = before.div_euclid(27);
        after = after.div_euclid(27);
        let rotations = if chunk == 4 {
            3u32.checked_sub(phase).ok_or(LAYOUT)?
        } else {
            3
        };
        for _ in 0..rotations {
            rotate_scratch(emitter)?;
        }
    }
    finish_scratch(emitter, true)
}

pub(super) fn patch_shifted_scratch(
    emitter: &mut Emitter<'_>,
    before: u32,
    after: u32,
) -> Result<(), BuildError> {
    let start = emitter.source.len();
    let data = emitter.data;
    patch_combined_uniform_scratch(emitter, before, after)?;
    let mut best_end = emitter.data;
    let mut best = emitter.source.split_off(start);
    for phase in [1u32, 2] {
        emitter.data = data;
        let result = patch_shifted_alignment(emitter, (before, after), phase);
        let alternative = emitter.source.split_off(start);
        if result.is_ok() && alternative.len() < best.len() {
            best = alternative;
            best_end = emitter.data;
        }
    }
    emitter.source.extend(best);
    emitter.data = best_end;
    Ok(())
}

// Each return omits the old one-cell walk. The identity mask is
// not emitted, so its cost remains exactly zero.
fn adjacent_column_cost(column: u32) -> u32 {
    if column == 26 {
        0
    } else {
        hot_column_cost::<8>(column).saturating_sub(1)
    }
}

fn adjacent_pair_cost(pair: [u32; 2]) -> (u32, [u32; 2]) {
    let [first, second] = pair;
    (
        adjacent_column_cost(first)
            .saturating_add(adjacent_column_cost(second)),
        pair,
    )
}

fn adjacent_patch_columns(before: u32, after: u32) -> [u32; 2] {
    ADJACENT_CHOICES
        .get_or_init(|| patch_choices_with_cost(adjacent_pair_cost))
        .get(&(before, after))
        .copied()
        .unwrap_or_else(|| patch_columns(before, after))
}

fn word_trits(mut value: u32) -> WordDigits {
    array::from_fn(|_| {
        let digit = value.rem_euclid(3);
        value = value.div_euclid(3);
        digit
    })
}

// The low three trits may straddle the end of the word. Wrapped
// digits have already been transformed and must remain unchanged.
// The selected group can be one, two or three digits wide.
fn variable_group(
    (before, after): (&WordDigits, &WordDigits),
    start: usize,
    width: usize,
) -> Option<[u32; 2]> {
    let mut current = 0u32;
    let mut target = 0u32;
    for (offset, place) in [1u32, 3, 9].into_iter().enumerate() {
        let position = start.checked_add(offset)?;
        let index = position.rem_euclid(15);
        let desired = *after.get(index)?;
        let digit = if position >= 15 {
            desired
        } else {
            *before.get(index)?
        };
        current = current.checked_add(digit.checked_mul(place)?)?;
        let output = if offset < width {
            desired
        } else {
            digit
        };
        target = target.checked_add(output.checked_mul(place)?)?;
    }
    Some(adjacent_patch_columns(current, target))
}

// All partitions use one full rotation cycle. Dynamic programming
// chooses the lowest physical mask-column cost across arbitrary cuts,
// including one- and two-trit groups. The emitted candidate is still
// compared against the prior exact-length shifted-alignment control.
fn variable_groups(before: u32, after: u32) -> Option<[GroupStep; 15]> {
    let before_digits = word_trits(before);
    let after_digits = word_trits(after);
    let mut costs = [u32::MAX; 16];
    let mut groups = [(0usize, [26u32; 2]); 15];
    *costs.get_mut(15)? = 0;
    for start in (0..15usize).rev() {
        let mut best = (u32::MAX, 0usize, [26u32; 2]);
        for width in 1..=3usize.min(15usize.checked_sub(start)?) {
            let pair =
                variable_group((&before_digits, &after_digits), start, width)?;
            let cost = adjacent_pair_cost(pair)
                .0
                .checked_add(*costs.get(start.checked_add(width)?)?)?;
            if cost < best.0 || (cost == best.0 && width > best.1) {
                best = (cost, width, pair);
            }
        }
        *costs.get_mut(start)? = best.0;
        *groups.get_mut(start)? = (best.1, best.2);
    }
    Some(groups)
}

fn patch_variable_groups(
    emitter: &mut Emitter<'_>,
    before: u32,
    after: u32,
) -> Result<(), BuildError> {
    let groups = variable_groups(before, after).ok_or(LAYOUT)?;
    let mut cursor = 0usize;
    while cursor < groups.len() {
        let (width, pair) = *groups.get(cursor).ok_or(LAYOUT)?;
        for column in pair {
            if column != 26 {
                apply_adjacent_return_column(emitter, column, true)?;
            }
        }
        for _ in 0..width {
            rotate_scratch(emitter)?;
        }
        cursor = cursor
            .checked_add(width)
            .filter(|_| width > 0)
            .ok_or(LAYOUT)?;
    }
    finish_scratch(emitter, true)
}

pub(super) fn patch_variable_scratch(
    emitter: &mut Emitter<'_>,
    before: u32,
    after: u32,
) -> Result<(), BuildError> {
    let start = emitter.source.len();
    let data = emitter.data;
    patch_shifted_scratch(emitter, before, after)?;
    let mut best_end = emitter.data;
    let mut best = emitter.source.split_off(start);
    emitter.data = data;
    let result = patch_variable_groups(emitter, before, after);
    let alternative = emitter.source.split_off(start);
    if result.is_ok() && alternative.len() < best.len() {
        best = alternative;
        best_end = emitter.data;
    }
    emitter.source.extend(best);
    emitter.data = best_end;
    Ok(())
}

// The canonical variable partition is also a candidate after a
// real emitted rotation or uniform fold. Compare complete source
// fragments, not the optimistic algebraic transition cost.
pub(super) fn patch_transformed_variable_scratch(
    emitter: &mut Emitter<'_>,
    before: u32,
    after: u32,
) -> Result<(), BuildError> {
    let start = emitter.source.len();
    let data = emitter.data;
    patch_variable_scratch(emitter, before, after)?;
    let mut best_end = emitter.data;
    let mut best = emitter.source.split_off(start);
    emitter.data = data;
    let rotation_result = patch_transformed_scratch(
        emitter,
        before,
        after,
        (patch_variable_groups, true),
    );
    let rotation_source = emitter.source.split_off(start);
    if rotation_result.is_ok() && rotation_source.len() < best.len() {
        best = rotation_source;
        best_end = emitter.data;
    }
    for (_, operand, rotations) in
        uniform_transform_candidates::<8>(before, after)
    {
        emitter.data = data;
        let result = uniform_scratch_transform(
            emitter,
            (before, after),
            (operand, rotations),
            patch_variable_groups,
        );
        let alternative = emitter.source.split_off(start);
        if result.is_ok() && alternative.len() < best.len() {
            best = alternative;
            best_end = emitter.data;
        }
    }
    emitter.source.extend(best);
    emitter.data = best_end;
    Ok(())
}

fn frontier_edges() -> &'static [FrontierCosts] {
    FRONTIER_EDGES.get_or_init(|| {
        (0..27u32)
            .map(|current| {
                let mut row = [0u32; 27];
                for (target, cost) in (0..27u32).zip(&mut row) {
                    *cost = adjacent_pair_cost(adjacent_patch_columns(
                        current, target,
                    ))
                    .0;
                }
                row
            })
            .collect()
    })
}

fn frontier_next(
    digits: (&WordDigits, &WordDigits),
    phase: usize,
    target: u32,
) -> Option<u32> {
    let (before, after) = digits;
    let entering = phase.checked_add(3)?;
    let fresh = if entering < 15 {
        *before.get(entering)?
    } else {
        *after.get(entering.rem_euclid(15))?
    };
    target.div_euclid(3).checked_add(fresh.checked_mul(9)?)
}

fn frontier_allowed(after: &WordDigits, phase: usize, mut target: u32) -> bool {
    // The current low digit leaves the window. Already finalized digits
    // re-entering from the top of the word must also be preserved.
    (0..3usize).all(|offset| {
        let position = phase.saturating_add(offset);
        let digit = target.rem_euclid(3);
        target = target.div_euclid(3);
        (offset != 0 && position < 15)
            || after.get(position.rem_euclid(15)) == Some(&digit)
    })
}

fn frontier_row(
    transitions: &[FrontierTransition],
    suffix_costs: &FrontierCosts,
) -> Option<(FrontierCosts, FrontierRow)> {
    let mut costs = [u32::MAX; 27];
    let mut targets = [0u32; 27];
    for (edges, (cost, selected)) in frontier_edges()
        .iter()
        .zip(costs.iter_mut().zip(targets.iter_mut()))
    {
        let mut best = (u32::MAX, 0u32);
        for &(target, next) in transitions {
            let edge = edges.get(usize::try_from(target).ok()?)?;
            let suffix = suffix_costs.get(usize::try_from(next).ok()?)?;
            best = best.min((edge.checked_add(*suffix)?, target));
        }
        (*cost, *selected) = best;
    }
    Some((costs, targets))
}

fn frontier_plan(before: u32, after: u32) -> Option<FrontierPlan> {
    let digits = (&word_trits(before), &word_trits(after));
    let mut costs = [0u32; 27];
    let mut rows = [[0u32; 27]; 15];
    for (phase, row) in rows.iter_mut().enumerate().rev() {
        let transitions = (0..27u32)
            .filter(|&target| frontier_allowed(digits.1, phase, target))
            .map(|target| Some((target, frontier_next(digits, phase, target)?)))
            .collect::<Option<Vec<_>>>()?;
        (costs, *row) = frontier_row(&transitions, &costs)?;
    }
    let mut current = before.rem_euclid(27);
    let cost = *costs.get(usize::try_from(current).ok()?)?;
    let mut columns = [[26u32; 2]; 15];
    for (phase, (row, pair)) in rows.iter().zip(columns.iter_mut()).enumerate()
    {
        let target = *row.get(usize::try_from(current).ok()?)?;
        *pair = adjacent_patch_columns(current, target);
        current = frontier_next(digits, phase, target)?;
    }
    Some(FrontierPlan { columns, cost })
}

fn emit_frontier(
    emitter: &mut Emitter<'_>,
    plan: &FrontierPlan,
) -> Result<(), BuildError> {
    for pair in plan.columns {
        for column in pair {
            if column != 26 {
                apply_adjacent_return_column(emitter, column, true)?;
            }
        }
        rotate_scratch(emitter)?;
    }
    finish_scratch(emitter, true)
}

pub(super) fn patch_frontier_scratch(
    emitter: &mut Emitter<'_>,
    before: u32,
    after: u32,
) -> Result<(), BuildError> {
    let start = emitter.source.len();
    let data = emitter.data;
    patch_transformed_variable_scratch(emitter, before, after)?;
    let mut best_end = emitter.data;
    let mut best = emitter.source.split_off(start);
    emitter.data = data;
    let plan = frontier_plan(before, after).ok_or(LAYOUT)?;
    // The frontier cost excludes rotations and the first entry walk.
    let result = emit_frontier(emitter, &plan);
    let alternative = emitter.source.split_off(start);
    if result.is_ok() && alternative.len() < best.len() {
        best = alternative;
        best_end = emitter.data;
    }
    emitter.source.extend(best);
    emitter.data = best_end;
    Ok(())
}

fn replay_frontier(before: u32, plan: &FrontierPlan) -> Option<(u32, u32)> {
    let mut value = before;
    let mut cost = 0u32;
    for pair in plan.columns {
        cost = cost.checked_add(adjacent_pair_cost(pair).0)?;
        for column in pair {
            let mask = ALL_TWOS.checked_sub(26)?.checked_add(column)?;
            value = profile_crazy(profile_crazy(value, mask, 15), ALL_TWOS, 15);
        }
        value = profile_rotate(value, ALL_TWOS.checked_add(1)?);
    }
    Some((value, cost))
}

fn disjoint_group_cost(before: u32, after: u32) -> Option<u32> {
    let groups = variable_groups(before, after)?;
    let mut cursor = 0usize;
    let mut cost = 0u32;
    while cursor < groups.len() {
        let (width, pair) = *groups.get(cursor)?;
        cost = cost.checked_add(adjacent_pair_cost(pair).0)?;
        cursor = cursor.checked_add(width).filter(|_| width > 0)?;
    }
    Some(cost)
}

fn check_frontier_transition(before: u32, after: u32) -> Result<bool, String> {
    let plan = frontier_plan(before, after).ok_or("frontier plan")?;
    let baseline =
        disjoint_group_cost(before, after).ok_or("disjoint groups")?;
    if replay_frontier(before, &plan) != Some((after, plan.cost))
        || plan.cost > baseline
    {
        return Err(format!(
            "frontier {before} -> {after}: {baseline} vs {}",
            plan.cost
        ));
    }
    Ok(plan.cost < baseline)
}

#[test]
fn overlapping_frontier_preserves_all_trits() -> Result<(), String> {
    let values = [0u32, 1, 2, 26, 27, 243, 7_174_453, 14_348_906, 3_712_085];
    let mut improvements = 0usize;
    for before in values {
        for after in values {
            improvements = improvements.saturating_add(usize::from(
                check_frontier_transition(before, after)?,
            ));
        }
    }
    for before in 0..27u32 {
        for after in 0..27u32 {
            let current = 4_782_969u32.saturating_add(before);
            let desired = 4_782_969u32.saturating_add(after);
            improvements = improvements.saturating_add(usize::from(
                check_frontier_transition(current, desired)?,
            ));
        }
    }
    if improvements == 0 {
        return Err(
            "overlapping frontier never improved the disjoint partition"
                .to_owned(),
        );
    }
    Ok(())
}

#[test]
fn overlapping_frontier_cost_matches_full_emission() -> Result<(), String> {
    use super::super::super::super::TapeBounds;
    for (before, after) in [
        (0, 0),
        (0, 14_348_906),
        (14_348_906, 0),
        (7_174_453, 3_712_085),
        (12_345, 987_654),
        (137_004, 7_174_461),
        (4_782_972, 4_782_982),
    ] {
        let plan = frontier_plan(before, after).ok_or("frontier plan")?;
        let mut emitter = Emitter {
            data: CHUNK_NEXT,
            profile: malbolge::current_profile(),
            source: Vec::new(),
            source_cells: 4096,
            tape_bounds: TapeBounds {
                limit: 7_176_900,
                start: 7_174_417,
            },
        };
        emit_frontier(&mut emitter, &plan)
            .map_err(|error| format!("frontier emission: {error:?}"))?;
        let expected = usize::try_from(plan.cost.saturating_add(30))
            .map_err(|error| error.to_string())?;
        if emitter.data != CHUNK_NEXT || emitter.source.len() != expected {
            return Err(format!("frontier {before} -> {after}: {expected}"));
        }
    }
    Ok(())
}

#[test]
fn recurrent_adjacent_column_cost_matches_emitted_walk() -> Result<(), String> {
    use super::super::super::super::TapeBounds;
    for column in 0..26u32 {
        let mut emitter = Emitter {
            data: CHUNK_NEXT,
            profile: malbolge::current_profile(),
            source: Vec::new(),
            source_cells: 256,
            tape_bounds: TapeBounds {
                limit: 7_176_900,
                start: 7_174_417,
            },
        };
        apply_adjacent_return_column(&mut emitter, column, true)
            .map_err(|error| format!("adjacent column {column}: {error:?}"))?;
        let expected = usize::try_from(adjacent_column_cost(column))
            .map_err(|error| error.to_string())?;
        if emitter.data != CHUNK_NEXT || emitter.source.len() != expected {
            return Err(format!(
                "adjacent column {column}: expected {expected}"
            ));
        }
    }
    Ok(())
}

fn replay_group_plan(before: u32, after: u32) -> Option<u32> {
    let groups = variable_groups(before, after)?;
    let mut word = before;
    let mut cursor = 0usize;
    let capacity = ALL_TWOS.checked_add(1)?;
    while cursor < groups.len() {
        let (width, pair) = *groups.get(cursor)?;
        for column in pair {
            let mask = ALL_TWOS.checked_sub(26)?.checked_add(column)?;
            word = profile_crazy(profile_crazy(word, mask, 15), ALL_TWOS, 15);
        }
        for _ in 0..width {
            word = profile_rotate(word, capacity);
        }
        cursor = cursor.checked_add(width).filter(|_| width > 0)?;
    }
    (cursor == groups.len()).then_some(word)
}

#[test]
fn variable_group_plan_preserves_wrapped_digits() -> Result<(), String> {
    let values = [0u32, 1, 2, 26, 27, 243, 7_174_453, 14_348_906, 3_712_085];
    for before in values {
        for after in values {
            if replay_group_plan(before, after) != Some(after) {
                return Err(format!("variable group plan {before} -> {after}"));
            }
        }
    }
    // Exercise every low-three-trit transition with distinct high
    // digits, plus two differing digits at the end of the word.
    for before in 0..27u32 {
        for after in 0..27u32 {
            let current = 4_782_969u32.saturating_add(before);
            let target = 9_565_938u32.saturating_add(after);
            if replay_group_plan(current, target) != Some(target) {
                return Err(format!("wrapped group {current} -> {target}"));
            }
        }
    }
    Ok(())
}

fn fresh_adjacent_return_word(
    emitter: &mut Emitter<'_>,
    value: u32,
    fast: bool,
) -> Result<(), BuildError> {
    chunk_word_with_columns(
        emitter,
        value,
        fast,
        (apply_adjacent_return_column, true),
    )
}

fn patch_hot_mask_word<const N: usize>(
    emitter: &mut Emitter<'_>,
    before: u32,
    after: u32,
) -> Result<(), BuildError> {
    patch_word_with_planner(
        emitter,
        before,
        after,
        (apply_hot_mask_column::<N>, hot_patch_columns::<N>, true),
    )
}

fn patch_hot_mask_scratch<const N: usize>(
    emitter: &mut Emitter<'_>,
    before: u32,
    after: u32,
) -> Result<(), BuildError> {
    patch_transformed_scratch(
        emitter,
        before,
        after,
        (patch_hot_mask_word::<N>, true),
    )
}

fn fresh_hot_mask_word<const N: usize>(
    emitter: &mut Emitter<'_>,
    value: u32,
    fast: bool,
) -> Result<(), BuildError> {
    chunk_word_with_columns(
        emitter,
        value,
        fast,
        (apply_hot_mask_column::<N>, true),
    )
}

fn patch_shortcut_word(
    emitter: &mut Emitter<'_>,
    before: u32,
    after: u32,
) -> Result<(), BuildError> {
    patch_word_with_columns(emitter, before, after, apply_shortcut_column)
}

pub(super) fn patch_shortcut_scratch(
    emitter: &mut Emitter<'_>,
    before: u32,
    after: u32,
) -> Result<(), BuildError> {
    patch_transformed_scratch(
        emitter,
        before,
        after,
        (patch_shortcut_word, false),
    )
}

pub(super) const fn shortcut_column_cost(column: u32) -> u32 {
    if column == 26 {
        return 0;
    }
    20u32
        .saturating_add(column.div_euclid(4).saturating_mul(2))
        .saturating_add(column.rem_euclid(4).saturating_mul(4))
}

fn shortcut_pair_cost(pair: [u32; 2]) -> (u32, [u32; 2]) {
    let [first, second] = pair;
    (
        shortcut_column_cost(first)
            .saturating_add(shortcut_column_cost(second)),
        pair,
    )
}

pub(super) fn ranked_patch_columns(before: u32, after: u32) -> [u32; 2] {
    RANKED_CHOICES
        .get_or_init(|| patch_choices_with_cost(shortcut_pair_cost))
        .get(&(before, after))
        .copied()
        .unwrap_or_else(|| patch_columns(before, after))
}

fn patch_ranked_word(
    emitter: &mut Emitter<'_>,
    before: u32,
    after: u32,
) -> Result<(), BuildError> {
    patch_word_with_planner(
        emitter,
        before,
        after,
        (apply_shortcut_column, ranked_patch_columns, false),
    )
}

pub(super) fn patch_ranked_scratch(
    emitter: &mut Emitter<'_>,
    before: u32,
    after: u32,
) -> Result<(), BuildError> {
    patch_transformed_scratch(
        emitter,
        before,
        after,
        (patch_ranked_word, false),
    )
}

pub(super) fn fresh_shortcut_word(
    emitter: &mut Emitter<'_>,
    value: u32,
    fast: bool,
) -> Result<(), BuildError> {
    chunk_word_with_columns(
        emitter,
        value,
        fast,
        (apply_shortcut_column, false),
    )
}

fn patch_frame_shortcut_word(
    emitter: &mut Emitter<'_>,
    before: u32,
    after: u32,
) -> Result<(), BuildError> {
    patch_word_with_planner(
        emitter,
        before,
        after,
        (apply_frame_shortcut_column, ranked_patch_columns, true),
    )
}

pub(super) fn patch_frame_shortcut_scratch(
    emitter: &mut Emitter<'_>,
    before: u32,
    after: u32,
) -> Result<(), BuildError> {
    patch_transformed_scratch(
        emitter,
        before,
        after,
        (patch_frame_shortcut_word, true),
    )
}

pub(super) fn fresh_frame_shortcut_word(
    emitter: &mut Emitter<'_>,
    value: u32,
    fast: bool,
) -> Result<(), BuildError> {
    chunk_word_with_columns(
        emitter,
        value,
        fast,
        (apply_frame_shortcut_column, true),
    )
}

fn ranked_patch_distance(before: u32, after: u32) -> u32 {
    patch_distance_with(before, after, ranked_patch_columns, shortcut_pair_cost)
}

fn hot_patch_distance<const N: usize>(before: u32, after: u32) -> u32 {
    patch_distance_with(
        before,
        after,
        hot_patch_columns::<N>,
        hot_pair_cost::<N>,
    )
}

fn patch_distance_with(
    mut before: u32,
    mut after: u32,
    columns: super::ChunkPatchPlanner,
    pair_cost: super::PatchCost,
) -> u32 {
    let mut cost = if before.div_euclid(27) == after.div_euclid(27) {
        0u32
    } else {
        30u32
    };
    for _ in 0..5u32 {
        let pair = columns(before.rem_euclid(27), after.rem_euclid(27));
        cost = cost.saturating_add(pair_cost(pair).0);
        before = before.div_euclid(27);
        after = after.div_euclid(27);
    }
    cost
}

fn emitted_transition(
    source: &Emitter<'_>,
    scratch: super::ChunkWord,
    value: u32,
) -> Result<usize, BuildError> {
    // All materialization stores end at high virgin reset cells. Use a
    // representative high even endpoint; the same one-hop frame reset
    // makes the emitted walk length independent of that exact address.
    let mut emitter = Emitter {
        data: 7_175_000,
        profile: source.profile,
        source: Vec::new(),
        source_cells: 4096,
        tape_bounds: source.tape_bounds,
    };
    let mut trial = scratch;
    trial.synthesize(&mut emitter, value)?;
    Ok(emitter.source.len())
}

pub(super) fn order_shortlist(
    remaining: &mut [super::MaterializationEntry],
    scratch: &super::ChunkWord,
    source: &Emitter<'_>,
) -> Result<(), BuildError> {
    order_shortlist_with(remaining, scratch, source, (ranked_patch_distance, 8))
}

fn order_hot_shortlist<const N: usize>(
    remaining: &mut [super::MaterializationEntry],
    scratch: &super::ChunkWord,
    source: &Emitter<'_>,
) -> Result<(), BuildError> {
    order_shortlist_with(
        remaining,
        scratch,
        source,
        (hot_patch_distance::<N>, 8),
    )
}

pub(super) fn order_target_pages(
    pages: Vec<TargetPage>,
    scratch: &super::ChunkWord,
    emitter: &Emitter<'_>,
) -> Result<Vec<TargetPage>, BuildError> {
    let mut entries = pages
        .iter()
        .map(|&(slot, _, _, base, _)| {
            previous(base)
                .map(|value| (slot, value, profile_crazy(ALL_ONES, value, 15)))
        })
        .collect::<Result<Vec<_>, _>>()?;
    scratch.order_entries(&mut entries, emitter)?;
    let mut by_slot = pages
        .into_iter()
        .map(|page| (page.0, page))
        .collect::<BTreeMap<_, _>>();
    entries
        .into_iter()
        .map(|(slot, _, _)| by_slot.remove(&slot).ok_or(LAYOUT))
        .collect()
}

fn order_wide_shortlist(
    remaining: &mut [super::MaterializationEntry],
    scratch: &super::ChunkWord,
    source: &Emitter<'_>,
) -> Result<(), BuildError> {
    order_shortlist_with(
        remaining,
        scratch,
        source,
        (hot_patch_distance::<8>, 24),
    )
}

fn order_shortlist_with(
    mut remaining: &mut [super::MaterializationEntry],
    scratch: &super::ChunkWord,
    source: &Emitter<'_>,
    (distance, width): (PatchDistance, usize),
) -> Result<(), BuildError> {
    let mut state = *scratch;
    while !remaining.is_empty() {
        let mut candidates = remaining
            .iter()
            .enumerate()
            .map(|(offset, &(address, value, inverse))| {
                (
                    distance(state.value, inverse),
                    value,
                    address,
                    offset,
                    inverse,
                )
            })
            .collect::<Vec<_>>();
        candidates.sort_unstable();
        let mut seen = BTreeSet::new();
        let mut best = None;
        for (heuristic, value, address, offset, inverse) in candidates
            .into_iter()
            .filter(|&(_, _, _, _, inverse)| seen.insert(inverse))
            .take(width)
        {
            let cost = emitted_transition(source, state, inverse)?;
            let key = (cost, heuristic, value, address, offset, inverse);
            if best.is_none_or(|prior| key < prior) {
                best = Some(key);
            }
        }
        let (_, _, _, _, offset, inverse) = best.ok_or(LAYOUT)?;
        remaining.swap(0, offset);
        state.value = inverse;
        let (_, rest) = remaining.split_first_mut().ok_or(LAYOUT)?;
        remaining = rest;
    }
    Ok(())
}

pub(super) const fn shortcut_words() -> [(u32, u32); 2] {
    [(LOCAL_ONES, ALL_ONES), (LOCAL_BANK, CHUNK_PAGE_BANK - 1)]
}

#[test]
fn recurrent_chunk_shortcut_reduces_every_nonidentity_column()
-> Result<(), String> {
    use super::super::super::super::TapeBounds;
    use super::fast_column_cost;

    for column in 0..26u32 {
        let mut emitter = Emitter {
            data: CHUNK_NEXT,
            profile: malbolge::current_profile(),
            source: Vec::new(),
            source_cells: 256,
            tape_bounds: TapeBounds {
                limit: 7_176_900,
                start: 7_174_417,
            },
        };
        apply_shortcut_column(&mut emitter, column, true)
            .map_err(|error| format!("shortcut column {column}: {error:?}"))?;
        let actual = u32::try_from(emitter.source.len())
            .map_err(|error| error.to_string())?;
        let expected = 20u32
            .saturating_add(column.div_euclid(4).saturating_mul(2))
            .saturating_add(column.rem_euclid(4).saturating_mul(4));
        if emitter.data != CHUNK_NEXT
            || actual != expected
            || actual >= fast_column_cost(column)
        {
            return Err(format!(
                "shortcut column {column}: {actual}, expected {expected}"
            ));
        }
    }
    Ok(())
}

// Both root and seed-directory stores already have virgin reset routes.
// Change only the order of their prepared destinations, keeping the
// directory's lookup order and every predecessor value unchanged.
pub(super) fn rank_boot_entries(
    scratch: &super::ChunkWord,
    emitter: &Emitter<'_>,
    entries: &[(u32, u32)],
    predecessor: bool,
) -> Result<super::SeedDirectory, BuildError> {
    let mut ranked = entries
        .iter()
        .map(|&(address, value)| {
            let stored = if predecessor {
                previous(value)?
            } else {
                value
            };
            Ok((address, value, profile_crazy(ALL_ONES, stored, 15)))
        })
        .collect::<Result<Vec<_>, BuildError>>()?;
    scratch.order_entries(&mut ranked, emitter)?;
    Ok(ranked
        .into_iter()
        .map(|(address, value, _)| (address, value))
        .collect())
}
