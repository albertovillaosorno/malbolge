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
//   - Chunked inverse-seed synthesis for recurrent physical layouts.
// - Must-Not:
//   - Admit guest arithmetic or assume proposed writes have executed.
// - Allows:
//   - Inputs: bounded N15 physical data plans.
//   - Outputs: proposed bootstrap operations and route materialization.
//   - Side effects: none; independent VM replay owns acceptance.
// - Split-When:
//   - General physical seed allocation replaces fixed geometry.
// - Merge-When:
//   - Recurrent layouts use a shared compact initializer.
// - Summary:
//   - Synthesize inverse seeds in five reusable three-trit chunks.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use malbolge::profile_crazy;

use super::super::super::super::LinearOpcode;
use super::super::super::{BuildError, Emitter, FRAME, LAYOUT};
use super::super::after_store;
use super::{
    ALL_ONES, ALL_TWOS, ANCHOR_END, ANCHOR_START, CAPTURE, EXTRA_SEED_ANCHOR,
    NEAR_ONES, NEAR_TWOS, NEAR_ZERO, SEED_ANCHOR, SEEDS, SeedAccess, SeedPlan,
    Words, crazy, immutable_seed_prefix, plan_seeds_with_pairs, previous,
    rotate, store_anchored,
};

// A compact seed bootstrap reuses one 27-entry mask bank for the
// five three-trit chunks of each N15 word. Scratch rotations bring each
// chunk into the same low-trit position.
// Reuse the source prefix's single trit marker to bootstrap two local
// immutable columns. All six local words precede the ordinary scratch.
const BOOT_SPIKE: u32 = 7_174_427;
const BOOT_ZERO_PREFIX: u32 = 7_174_429;
const BOOT_ZERO_COLUMN: u32 = 7_174_431;
const BOOT_ONE_PREFIX: u32 = 7_174_433;
const BOOT_ONE_COLUMN: u32 = 7_174_435;
const BOOT_WORD: u32 = 7_174_437;
const CHUNK_SCRATCH: u32 = 7_174_441;
const CHUNK_NEXT: u32 = CHUNK_SCRATCH + 1;
const CHUNK_TWOS: u32 = CHUNK_SCRATCH + 2;
const CHUNK_RETURN: u32 = CHUNK_SCRATCH + 4;
// An initialized shortcut avoids the long forward walk from scratch.
const CHUNK_CONSTANTS: u32 = CHUNK_SCRATCH + 6;
const CHUNK_ANCHOR: u32 = ANCHOR_START;
// Seven immutable pointers cover four mask pairs each. They precede
// the mask bank so the bootstrap can still walk to virgin masks before
// installing the pointers. The fast path uses a two-hop page lookup.
const CHUNK_PAGE_BANK: u32 = 7_176_587;
const CHUNK_PAGE_WIDTH: u32 = 4;
const CHUNK_PAGE_COUNT: u32 = 7;
const CHUNK_BANK: u32 = 7_176_601;
const CHUNK_END: u32 = CHUNK_BANK + 111;
const CHUNK_RESET: u32 = 7_174_468;
// Each elementary mask changes at most one of the three low trits.
// The final mask is the initial scratch-return pointer.
const ELEMENTARY_COLUMNS: [u32; 7] = [8, 17, 20, 23, 24, 25, 27];
// The directory is between the immutable chunk-mask bank and the
// operand tape. Its odd pointers leave each even reset word virgin.
const SEED_DIRECTORY: u32 = ANCHOR_START + 2;
const LATE_SEED_DIRECTORY: u32 = NEAR_TWOS + 1;
const LATE_TARGET_DIRECTORY: u32 = NEAR_ZERO + 1;
const LATE_HOT_SEED: u32 = NEAR_ONES + 1;
const LATE_HOT_LANDING: u32 = 7_174_477;
const LATE_ROOT_RESET: u32 = 7_174_484;
const DIRECTORY_BANK: u32 = 7_176_721;
const DIRECTORY_STRIDE: u32 = 48;
// Eight short direct entries into the paired seed bank. The even roots
// are installed last, after the neighboring odd roots stop using them as
// resets.
const FIRST_HOT_SEED_ROOT: u32 = 7_174_475;
const HOT_SEED_ROOTS: [(u32, u32); 8] = [
    (FIRST_HOT_SEED_ROOT, SEEDS + 36),
    (7_174_476, SEEDS + 72),
    (7_174_477, SEEDS + 108),
    (7_174_478, SEEDS + 144),
    (7_174_479, SEEDS + 180),
    (7_174_480, SEEDS + 216),
    (7_174_481, SEEDS + 252),
    (7_174_482, SEEDS + 288),
];
const DIRECTORY_END: u32 = 7_176_900;
const TARGET_RETURN: u32 = 7_174_491;
// After the recurrent prefix has converged, the former input pair
// is dead. The odd low cell can shorten frame-to-directory walks.
const FRAME_DIRECTORY: u32 = FRAME + 2;
const TARGET_ROOTS: [u32; 12] = [
    TARGET_RETURN,
    7_174_493,
    7_174_495,
    7_174_497,
    7_174_499,
    7_174_501,
    7_174_503,
    7_174_505,
    7_174_507,
    7_174_509,
    7_174_511,
    7_174_513,
];
const TARGET_BANKS: [u32; 12] = [
    7_300_001, 7_300_201, 7_300_401, 7_300_601, 7_300_801, 7_301_001,
    7_301_201, 7_301_401, 7_301_601, 7_301_801, 7_302_001, 7_302_201,
];
const TARGET_PAGE_COUNT: u32 = 24;
const TARGET_DIRECT_START: u32 = 7_174_515;

static PATCH_CHOICES: OnceLock<PatchChoices> = OnceLock::new();

type PatchChoices = BTreeMap<(u32, u32), [u32; 2]>;
type ChunkMasks = Vec<(u32, u32)>;
type ChunkPage = (u32, u32);
type SeedDirectory = Vec<(u32, u32)>;
type SeedPathCost = (SeedPath, u32);
type ChunkBankBuilder =
    fn(&mut Emitter<'_>, &[(u32, u32)]) -> Result<(), BuildError>;
type SeedPairBudget = ((u32, u32), usize);
type ElementaryMaskPlan = (fn(u32) -> bool, BootWordBuilder, EarlyBootMode);
type DirectProtection<'targets> =
    (&'targets BTreeSet<u32>, &'targets BTreeSet<u32>, (u32, u32));
type BootWordBuilder = fn(
    &mut Emitter<'_>,
    Option<u32>,
    u32,
    EarlyBootMode,
) -> Result<(), BuildError>;
type ScratchPatchBuilder =
    fn(&mut Emitter<'_>, u32, u32) -> Result<(), BuildError>;
type ChunkColumnBuilder =
    fn(&mut Emitter<'_>, u32, bool) -> Result<(), BuildError>;
type ScratchFreshBuilder =
    fn(&mut Emitter<'_>, u32, bool) -> Result<(), BuildError>;
type MaterializationOrder = fn(
    &mut [MaterializationEntry],
    &ChunkWord,
    &Emitter<'_>,
) -> Result<(), BuildError>;
type BootOrder = fn(
    &ChunkWord,
    &Emitter<'_>,
    &[(u32, u32)],
    bool,
) -> Result<SeedDirectory, BuildError>;
type ScratchSetup =
    fn(&mut Emitter<'_>, &mut ChunkWord) -> Result<(), BuildError>;
type TimedScratchSetup = (ScratchSetup, bool);
type ScratchBuilders = (
    ScratchPatchBuilder,
    ScratchFreshBuilder,
    Option<MaterializationOrder>,
    bool,
    Option<TimedScratchSetup>,
);
type ChunkBankPlan =
    (SeedPairBudget, ChunkBankBuilder, Option<ScratchBuilders>);
type ChunkPatchPlanner = fn(u32, u32) -> [u32; 2];
type PatchCost = fn([u32; 2]) -> (u32, [u32; 2]);

// The local constant lifetime is an isolated, test-only extension of the
// deferred bootstrap. Older frozen geometry remains independently replayable.
#[derive(Clone, Copy)]
enum EarlyBootMode {
    #[cfg(test)]
    Deferred,
    #[cfg(test)]
    LocalConstants,
    Original,
}

impl EarlyBootMode {
    const fn deferred(self) -> bool {
        match self {
            Self::Original => false,
            #[cfg(test)]
            Self::Deferred | Self::LocalConstants => true,
        }
    }

    const fn local_constants(self) -> bool {
        match self {
            #[cfg(test)]
            Self::LocalConstants => true,
            _ => false,
        }
    }
}

#[cfg(test)]
#[derive(Clone, Copy, PartialEq, Eq)]
enum ScratchTargetEntry {
    Local,
    LocalAndSeed,
    Ordinary,
}

#[cfg(test)]
#[derive(Clone, Copy, PartialEq, Eq)]
enum UniformSeedLoads {
    Default,
    FixedPoint,
    FixedPointRanked,
    FixedPointRankedSlots,
    FixedPointResetShortcut,
}

#[cfg(test)]
impl ScratchTargetEntry {
    fn enter_seed_directory(
        self,
        emitter: &mut Emitter<'_>,
        root: u32,
    ) -> Result<(), BuildError> {
        if self == Self::LocalAndSeed
            && root >= FIRST_HOT_SEED_ROOT
            && (CHUNK_NEXT..=local_mask_bank::SEED_ENTRY)
                .contains(&emitter.data)
        {
            emitter.walk(local_mask_bank::SEED_ENTRY)?;
            emitter.jump(FIRST_HOT_SEED_ROOT)?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
enum SeedPath {
    Direct { root: u32, base: u32 },
    Page { slot: u32, page: u32 },
}

#[derive(Clone, Copy)]
pub(super) enum TargetSlot {
    Direct(u32),
    Page { bank: u32, root: u32, slot: u32 },
}

impl TargetSlot {
    pub(super) fn cost(self) -> u64 {
        match self {
            Self::Direct(anchor) => u64::from(anchor),
            Self::Page { bank, root, slot, .. } => u64::from(root)
                .saturating_add(u64::from(slot.saturating_sub(bank)))
                .saturating_add(1),
        }
    }
}

pub(super) type TargetAnchors = Vec<(TargetSlot, u32)>;

#[cfg_attr(test, derive(Clone, Copy))]
struct SeedRouting<'directory> {
    cluster_limits: (u32, usize),
    directory: &'directory [(u32, u32)],
    extra: (u32, u32),
    late_directory: bool,
    #[cfg(test)]
    repeat_cluster: Option<local_mask_bank::RepeatMode>,
    #[cfg(test)]
    scratch_entry: ScratchTargetEntry,
    #[cfg(test)]
    uniform_seed_loads: UniformSeedLoads,
}

#[derive(Clone, Copy)]
enum ChunkSeedAccess {
    // A one-use target receives its inverse directly from scratch.
    Direct,
    Shared(SeedAccess),
}

type ChunkSeedMap = BTreeMap<u32, ChunkSeedAccess>;
type ChunkSeedPlan = (ChunkSeedMap, Vec<(u32, u32)>);
#[cfg(test)]
type UniformSeedRequest = ((u32, Option<u32>), u32);
type ClusterPlan = (BTreeSet<u32>, BTreeSet<u32>);
type ClusterSweep<'targets> = (&'targets [u32], &'targets mut BTreeSet<u32>);
type ClusterProtection<'targets> = (&'targets BTreeSet<u32>, (u32, u32), bool);
type ClusterSchedule<'targets> = (ClusterProtection<'targets>, (u32, usize));
type ChunkMaterialization<'seeds> = (
    &'seeds ChunkSeedMap,
    SeedRouting<'seeds>,
    &'seeds BTreeSet<u32>,
);

type InitialMaterialization<'plan, 'scratch> = (
    &'plan ChunkSeedMap,
    &'plan SeedRouting<'plan>,
    Vec<(u32, u32)>,
    &'scratch mut ChunkWord,
    bool,
);

// (address, final word, inverse word). Cache inverses once rather than
// recalculating their fifteen-trit transforms at every selection.
type MaterializationEntry = (u32, u32, u32);

#[derive(Clone, Copy)]
struct ChunkWord {
    batch_roots: bool,
    batch_shared: bool,
    #[cfg(test)]
    chain_materialization: bool,
    cluster_limits: (u32, usize),
    fresh: ScratchFreshBuilder,
    order: Option<MaterializationOrder>,
    patch: ScratchPatchBuilder,
    rank_boot_order: Option<BootOrder>,
    #[cfg(test)]
    repeat_cluster: Option<local_mask_bank::RepeatMode>,
    #[cfg(test)]
    target_entry: ScratchTargetEntry,
    #[cfg(test)]
    uniform_seed_loads: UniformSeedLoads,
    value: u32,
}

impl ChunkWord {
    #[cfg(test)]
    fn enter_target_directory(
        &self,
        emitter: &mut Emitter<'_>,
        root: u32,
    ) -> Result<(), BuildError> {
        if self.target_entry != ScratchTargetEntry::Ordinary
            && root >= TARGET_RETURN
            && (CHUNK_NEXT..=local_mask_bank::TARGET_ENTRY)
                .contains(&emitter.data)
        {
            emitter.walk(local_mask_bank::TARGET_ENTRY)?;
            emitter.jump(TARGET_RETURN)?;
        }
        Ok(())
    }

    fn order_entries(
        &self,
        entries: &mut [MaterializationEntry],
        emitter: &Emitter<'_>,
    ) -> Result<(), BuildError> {
        if let Some(order) = self.order {
            order(entries, self, emitter)
        } else {
            order_materialization(entries, self.value);
            Ok(())
        }
    }

    fn synthesize(
        &mut self,
        emitter: &mut Emitter<'_>,
        value: u32,
    ) -> Result<(), BuildError> {
        // Both candidates append to the same physical address and leave
        // the same scratch value in A. Measure their actual emitted
        // walks, not just the number of masks.
        let start = emitter.source.len();
        let data = emitter.data;
        let patch_result = (self.patch)(emitter, self.value, value);
        let patch_end = emitter.data;
        let patch = emitter.source.split_off(start);
        emitter.data = data;
        let fresh_result = (self.fresh)(emitter, value, true);
        if patch_result.is_ok()
            && (fresh_result.is_err()
                || patch.len() < emitter.source.len().saturating_sub(start))
        {
            emitter.source.truncate(start);
            emitter.source.extend(patch);
            emitter.data = patch_end;
        } else {
            fresh_result?;
        }
        self.value = value;
        Ok(())
    }
}

pub(super) fn target_slots() -> Result<Vec<TargetSlot>, BuildError> {
    target_slots_with_stride(2)
}

#[cfg(test)]
pub(super) fn target_slots_dense() -> Result<Vec<TargetSlot>, BuildError> {
    target_slots_with_stride(1)
}

#[cfg(test)]
pub(super) fn target_slots_dense_roots() -> Result<Vec<TargetSlot>, BuildError>
{
    let roots = [
        7_174_491, 7_174_492, 7_174_493, 7_174_494, 7_174_495, 7_174_496,
        7_174_497, 7_174_499, 7_174_500, 7_174_501, 7_174_502, 7_174_503,
    ];
    // Leave periodic even loader cells untouched for near-root resets.
    let direct = (7_174_505u32..7_174_600)
        .filter(|root| !root.saturating_sub(7_174_490).is_multiple_of(8));
    target_slots_with_roots(1, roots, direct)
}

fn target_slots_with_stride(
    stride: u32,
) -> Result<Vec<TargetSlot>, BuildError> {
    target_slots_with_roots(
        stride,
        TARGET_ROOTS,
        (TARGET_DIRECT_START..ANCHOR_END).step_by(2),
    )
}

fn target_slots_with_roots(
    stride: u32,
    roots: [u32; 12],
    direct: impl Iterator<Item = u32>,
) -> Result<Vec<TargetSlot>, BuildError> {
    let mut slots = direct.map(TargetSlot::Direct).collect::<Vec<_>>();
    for (root, bank) in roots.into_iter().zip(TARGET_BANKS) {
        for offset in 0..TARGET_PAGE_COUNT {
            let slot = bank
                .checked_add(offset.checked_mul(stride).ok_or(LAYOUT)?)
                .ok_or(LAYOUT)?;
            slots.push(TargetSlot::Page { bank, root, slot });
        }
    }
    slots.sort_by_key(|slot| slot.cost());
    Ok(slots)
}

fn chunk_access(
    emitter: &mut Emitter<'_>,
    address: u32,
    operation: LinearOpcode,
) -> Result<(), BuildError> {
    emitter.go(address)?;
    let _: u32 = emitter.linear(operation)?;
    emitter.walk(CHUNK_RESET)
}

fn reset_chunk_word(
    emitter: &mut Emitter<'_>,
    address: u32,
    fast: bool,
) -> Result<(), BuildError> {
    // An all-one accumulator maps each trit to either zero or two.
    // The second fold uses that same result as both operands.
    chunk_rotate(emitter, NEAR_ONES, fast)?;
    chunk_access(emitter, address, LinearOpcode::CrazyData)?;
    chunk_access(emitter, address, LinearOpcode::CrazyData)
}

fn chunk_page(page: u32) -> Result<ChunkPage, BuildError> {
    if page >= CHUNK_PAGE_COUNT {
        return Err(LAYOUT);
    }
    let slot = CHUNK_PAGE_BANK
        .checked_add(page.checked_mul(2).ok_or(LAYOUT)?)
        .ok_or(LAYOUT)?;
    let base = CHUNK_BANK
        .checked_add(
            page.checked_mul(CHUNK_PAGE_WIDTH)
                .and_then(|value| value.checked_mul(4))
                .ok_or(LAYOUT)?,
        )
        .ok_or(LAYOUT)?;
    Ok((slot, base))
}

fn read_chunk_mask(
    emitter: &mut Emitter<'_>,
    index: u32,
    fast: bool,
) -> Result<(), BuildError> {
    let address = CHUNK_BANK
        .checked_add(index.checked_mul(4).ok_or(LAYOUT)?)
        .ok_or(LAYOUT)?;
    chunk_rotate(emitter, NEAR_ONES, fast)?;
    emitter.go(CHUNK_ANCHOR)?;
    emitter.jump(CHUNK_PAGE_BANK)?;
    if fast {
        let (slot, base) = chunk_page(index.div_euclid(CHUNK_PAGE_WIDTH))?;
        emitter.walk(slot)?;
        emitter.jump(base)?;
    }
    emitter.walk(address)?;
    let _: u32 = emitter.linear(LinearOpcode::CrazyData)?;
    emitter.walk(address.checked_add(2).ok_or(LAYOUT)?)?;
    let _: u32 = emitter.linear(LinearOpcode::CrazyData)?;
    after_store(emitter)
}

fn apply_chunk_column(
    emitter: &mut Emitter<'_>,
    column: u32,
    fast: bool,
) -> Result<(), BuildError> {
    // The two local immutable columns already encode masks 24 and 25.
    // After their second fold, a short forward walk reaches the scratch
    // directly rather than taking a page lookup and an indirect return.
    if fast && matches!(column, 24 | 25) {
        read_local_column(emitter, column, true)?;
    } else {
        read_chunk_mask(emitter, column, fast)?;
        if fast {
            emitter.jump(CHUNK_SCRATCH)?;
        } else {
            emitter.go(CHUNK_SCRATCH)?;
        }
    }
    finish_chunk_column(emitter)
}

fn read_local_column(
    emitter: &mut Emitter<'_>,
    column: u32,
    fast: bool,
) -> Result<(), BuildError> {
    let prefix = if column == 24 {
        BOOT_ZERO_PREFIX
    } else {
        BOOT_ONE_PREFIX
    };
    chunk_rotate(emitter, NEAR_ONES, fast)?;
    emitter.go(prefix)?;
    let _: u32 = emitter.linear(LinearOpcode::CrazyData)?;
    emitter.walk(prefix.checked_add(2).ok_or(LAYOUT)?)?;
    let _: u32 = emitter.linear(LinearOpcode::CrazyData)?;
    emitter.walk(CHUNK_SCRATCH)
}

fn finish_chunk_column(emitter: &mut Emitter<'_>) -> Result<(), BuildError> {
    let _: u32 = emitter.linear(LinearOpcode::CrazyData)?;
    emitter.walk(CHUNK_TWOS)?;
    let _: u32 = emitter.linear(LinearOpcode::RotateData)?;
    emitter.walk(CHUNK_RETURN)?;
    emitter.jump(CHUNK_SCRATCH)?;
    let _: u32 = emitter.linear(LinearOpcode::CrazyData)?;
    Ok(())
}

fn advance_chunk(emitter: &mut Emitter<'_>) -> Result<(), BuildError> {
    for _ in 0..3u32 {
        if emitter.data != CHUNK_NEXT {
            emitter.go(CHUNK_RETURN)?;
        }
        emitter.jump(CHUNK_SCRATCH)?;
        let _: u32 = emitter.linear(LinearOpcode::RotateData)?;
    }
    Ok(())
}

fn chunk_word(
    emitter: &mut Emitter<'_>,
    value: u32,
    fast: bool,
) -> Result<(), BuildError> {
    chunk_word_with_columns(emitter, value, fast, (apply_chunk_column, false))
}

fn chunk_word_with_columns(
    emitter: &mut Emitter<'_>,
    mut value: u32,
    fast: bool,
    (apply, short_end): (ChunkColumnBuilder, bool),
) -> Result<(), BuildError> {
    reset_chunk_word(emitter, CHUNK_SCRATCH, fast)?;
    let mut uniform = true;
    for _ in 0..5u32 {
        // On an all-one low chunk, the first mask fold and the all-two
        // fold produce the requested trits. Everywhere else two
        // all-two folds cancel. An already-one chunk needs neither fold.
        let part = value.rem_euclid(27);
        value = value.div_euclid(27);
        if part != 13 {
            let column =
                profile_crazy(ALL_ONES, profile_crazy(part, ALL_TWOS, 15), 15)
                    .rem_euclid(27);
            apply(emitter, column, fast)?;
            uniform = false;
        }
        if uniform {
            continue;
        }
        // Three rotations expose the next chunk. Rotation of the
        // initial uniform scratch would have no effect.
        advance_chunk(emitter)?;
    }
    finish_scratch(emitter, short_end && fast)?;
    if value != 0 {
        return Err(LAYOUT);
    }
    Ok(())
}

// A pair of column folds acts independently on each trit. For the
// two transitions that cannot occur directly, use an intermediate
// trit and a second mask. The remaining trits use column two,
// which is the identity after both folds.
fn patch_columns(mut before: u32, mut after: u32) -> [u32; 2] {
    let mut columns = [0u32; 2];
    let mut place = 1u32;
    for _ in 0..3u32 {
        let digits: [u32; 2] = match (before.rem_euclid(3), after.rem_euclid(3))
        {
            (0, 1) => [0, 0],
            (0 | 1, 2) | (2, 1) => [0, 2],
            (1, 0) => [1, 2],
            (2, 0) => [0, 1],
            _ => [2, 2],
        };
        for (column, digit) in columns.iter_mut().zip(digits) {
            *column = column.saturating_add(digit.saturating_mul(place));
        }
        before = before.div_euclid(3);
        after = after.div_euclid(3);
        place = place.saturating_mul(3);
    }
    columns
}

// The cost from CHUNK_NEXT includes the accumulator reload, the
// mask lookup, and both scratch folds. The first mask of a patch may
// begin elsewhere, but its reload cost changes equally for every mask.
const fn fast_column_cost(column: u32) -> u32 {
    match column {
        26 => 0,
        24 | 25 => 38,
        _ => 36u32
            .saturating_add(
                2u32.saturating_mul(column.div_euclid(CHUNK_PAGE_WIDTH)),
            )
            .saturating_add(
                4u32.saturating_mul(column.rem_euclid(CHUNK_PAGE_WIDTH)),
            ),
    }
}

const fn pair_cost(pair: [u32; 2]) -> (u32, [u32; 2]) {
    let [first, second] = pair;
    (
        fast_column_cost(first).saturating_add(fast_column_cost(second)),
        pair,
    )
}

fn apply_low_column(value: u32, column: u32) -> u32 {
    profile_crazy(profile_crazy(value, column, 3), 26, 3)
}

fn record_patch_choices(
    choices: &mut PatchChoices,
    before: u32,
    first: u32,
    cost: PatchCost,
) {
    let middle = apply_low_column(before, first);
    for second in 0..27u32 {
        let after = apply_low_column(middle, second);
        let pair = [first, second];
        let old = choices.entry((before, after)).or_insert(pair);
        if cost(pair) < cost(*old) {
            *old = pair;
        }
    }
}

fn fast_patch_choices() -> PatchChoices {
    patch_choices_with_cost(pair_cost)
}

fn patch_choices_with_cost(cost: PatchCost) -> PatchChoices {
    let mut choices = BTreeMap::new();
    for before in 0..27u32 {
        for first in 0..27u32 {
            record_patch_choices(&mut choices, before, first, cost);
        }
    }
    choices
}

fn fast_patch_columns(before: u32, after: u32) -> [u32; 2] {
    PATCH_CHOICES
        .get_or_init(fast_patch_choices)
        .get(&(before, after))
        .copied()
        .unwrap_or_else(|| patch_columns(before, after))
}

fn patch_chunk(
    emitter: &mut Emitter<'_>,
    before: u32,
    after: u32,
    (apply, plan): (ChunkColumnBuilder, ChunkPatchPlanner),
) -> Result<(), BuildError> {
    for column in plan(before.rem_euclid(27), after.rem_euclid(27)) {
        if column != 26 {
            apply(emitter, column, true)?;
        }
    }
    Ok(())
}

fn finish_scratch(
    emitter: &mut Emitter<'_>,
    short_end: bool,
) -> Result<(), BuildError> {
    if short_end && emitter.data == CHUNK_NEXT {
        return Ok(());
    }
    emitter.walk(CHUNK_RESET)
}

fn reload_chunk(emitter: &mut Emitter<'_>) -> Result<(), BuildError> {
    reload_chunk_with_end(emitter, false)
}

fn reload_chunk_with_end(
    emitter: &mut Emitter<'_>,
    short_end: bool,
) -> Result<(), BuildError> {
    // Read and restore the unchanged scratch with two local all-two folds.
    for _ in 0..2u32 {
        emitter.go(CHUNK_TWOS)?;
        let _: u32 = emitter.linear(LinearOpcode::RotateData)?;
        emitter.walk(CHUNK_RETURN)?;
        emitter.jump(CHUNK_SCRATCH)?;
        let _: u32 = emitter.linear(LinearOpcode::CrazyData)?;
    }
    finish_scratch(emitter, short_end)
}

fn patch_word(
    emitter: &mut Emitter<'_>,
    before: u32,
    after: u32,
) -> Result<(), BuildError> {
    patch_word_with_columns(emitter, before, after, apply_chunk_column)
}

fn patch_word_with_columns(
    emitter: &mut Emitter<'_>,
    before: u32,
    after: u32,
    apply: ChunkColumnBuilder,
) -> Result<(), BuildError> {
    patch_word_with_planner(
        emitter,
        before,
        after,
        (apply, fast_patch_columns, false),
    )
}

fn patch_word_with_planner(
    emitter: &mut Emitter<'_>,
    mut before: u32,
    mut after: u32,
    (apply, plan, short_end): (ChunkColumnBuilder, ChunkPatchPlanner, bool),
) -> Result<(), BuildError> {
    // A low-only change already leaves the scratch in its canonical
    // orientation. The final mask fold produces the desired accumulator,
    // so rotating through all fifteen trits would merely reload it.
    if before.div_euclid(27) == after.div_euclid(27) {
        if before == after {
            return reload_chunk_with_end(emitter, short_end);
        }
        patch_chunk(emitter, before, after, (apply, plan))?;
        finish_scratch(emitter, short_end)?;
        return Ok(());
    }
    for _ in 0..5u32 {
        patch_chunk(emitter, before, after, (apply, plan))?;
        before = before.div_euclid(27);
        after = after.div_euclid(27);
        advance_chunk(emitter)?;
    }
    finish_scratch(emitter, short_end)?;
    if before != 0 || after != 0 {
        return Err(LAYOUT);
    }
    Ok(())
}

fn chunk_rotate(
    emitter: &mut Emitter<'_>,
    target: u32,
    fast: bool,
) -> Result<(), BuildError> {
    if fast {
        fast_rotate(emitter, target)
    } else {
        rotate(emitter, target)
    }
}

fn fast_go(emitter: &mut Emitter<'_>, target: u32) -> Result<(), BuildError> {
    if emitter.data > target {
        emitter.reset()?;
    }
    if target >= NEAR_ONES {
        if emitter.data == FRAME {
            if target >= TARGET_RETURN {
                emitter.walk(FRAME_DIRECTORY)?;
                emitter.jump(TARGET_RETURN)?;
            } else {
                emitter.jump(NEAR_ONES)?;
            }
        } else if (CHUNK_NEXT..=CHUNK_CONSTANTS).contains(&emitter.data) {
            emitter.walk(CHUNK_CONSTANTS)?;
            emitter.jump(NEAR_ONES)?;
        }
    }
    emitter.walk(target)
}

fn fast_rotate(
    emitter: &mut Emitter<'_>,
    target: u32,
) -> Result<(), BuildError> {
    fast_go(emitter, target)?;
    let _: u32 = emitter.linear(LinearOpcode::RotateData)?;
    Ok(())
}

pub(super) fn go_target(
    emitter: &mut Emitter<'_>,
    address: u32,
    anchors: &[(TargetSlot, u32)],
) -> Result<(), BuildError> {
    go_target_in_phase(emitter, address, anchors, true)
}

fn go_target_in_phase(
    emitter: &mut Emitter<'_>,
    address: u32,
    anchors: &[(TargetSlot, u32)],
    late: bool,
) -> Result<(), BuildError> {
    if late && (LATE_HOT_SEED..=LATE_TARGET_DIRECTORY).contains(&emitter.data) {
        emitter.walk(LATE_TARGET_DIRECTORY)?;
        emitter.jump(TARGET_RETURN)?;
    } else if late && (NEAR_TWOS..=LATE_SEED_DIRECTORY).contains(&emitter.data)
    {
        emitter.walk(LATE_SEED_DIRECTORY)?;
        emitter.jump(SEED_DIRECTORY)?;
    }
    let (path, base) = anchors
        .iter()
        .copied()
        .filter(|&(_, base)| base <= address)
        .min_by_key(|&(slot, base)| {
            slot.cost()
                .saturating_add(u64::from(address.saturating_sub(base)))
        })
        .ok_or(LAYOUT)?;
    match path {
        TargetSlot::Direct(anchor) => fast_go(emitter, anchor)?,
        TargetSlot::Page { bank, root, slot, .. } => {
            fast_go(emitter, root)?;
            emitter.jump(bank)?;
            emitter.walk(slot)?;
        },
    }
    emitter.jump(base)?;
    emitter.walk(address)
}

// Use only after the near-frame shortcuts and the selected root
// have been installed. The page bank itself may still be virgin.
fn fast_store_anchored(
    emitter: &mut Emitter<'_>,
    address: u32,
    (root, base): (u32, u32),
) -> Result<(), BuildError> {
    fast_go(emitter, root)?;
    emitter.jump(base)?;
    emitter.walk(address)?;
    let _: u32 = emitter.linear(LinearOpcode::CrazyData)?;
    after_store(emitter)
}

fn fast_store(
    emitter: &mut Emitter<'_>,
    address: u32,
    anchors: &[(TargetSlot, u32)],
    (reset, late): (u32, bool),
) -> Result<(), BuildError> {
    go_target_in_phase(emitter, address, anchors, late)?;
    let _: u32 = emitter.linear(LinearOpcode::CrazyData)?;
    emitter.walk(reset)
}

// A sorted-by-value materialization may revisit a lower target. Every
// return must skip the even cells that have already become guest data.
fn target_reset(
    address: u32,
    protected: &BTreeSet<u32>,
    extra: (u32, u32),
    limit: u32,
) -> Result<u32, BuildError> {
    let mut reset = address.checked_add(1).ok_or(LAYOUT)?;
    if !reset.is_multiple_of(2) {
        reset = reset.checked_add(1).ok_or(LAYOUT)?;
    }
    while protected.contains(&reset) {
        reset = reset.checked_add(2).ok_or(LAYOUT)?;
    }
    if reset >= limit
        || (extra.0..=DIRECTORY_END).contains(&reset)
        || reset >= TARGET_BANKS[0]
    {
        return Err(LAYOUT);
    }
    Ok(reset)
}

fn seed_directory(extra: (u32, u32)) -> Result<SeedDirectory, BuildError> {
    let mut directory = Vec::new();
    for (start, end) in [(SEEDS, 7_174_970), extra] {
        for base in (start..end).step_by(
            usize::try_from(DIRECTORY_STRIDE).map_err(|_error| LAYOUT)?,
        ) {
            let address = DIRECTORY_BANK
                .checked_add(
                    u32::try_from(directory.len())
                        .map_err(|_error| LAYOUT)?
                        .checked_mul(2)
                        .ok_or(LAYOUT)?,
                )
                .ok_or(LAYOUT)?;
            if address >= DIRECTORY_END {
                return Err(LAYOUT);
            }
            directory.push((address, base));
        }
    }
    Ok(directory)
}

fn seed_path(
    address: u32,
    routing: &SeedRouting<'_>,
) -> Result<SeedPathCost, BuildError> {
    let extra = routing.extra;
    let (mut root, mut base) = if (extra.0..extra.1).contains(&address) {
        (EXTRA_SEED_ANCHOR, extra.0)
    } else {
        (SEED_ANCHOR, SEEDS)
    };
    let (slot, page) = routing
        .directory
        .iter()
        .copied()
        .rev()
        .find(|&(_, page)| page <= address)
        .ok_or(LAYOUT)?;
    let mut direct = root
        .checked_add(address.checked_sub(base).ok_or(LAYOUT)?)
        .ok_or(LAYOUT)?;
    if !(extra.0..extra.1).contains(&address) {
        for (candidate_root, candidate_base) in HOT_SEED_ROOTS {
            if candidate_base > address {
                continue;
            }
            let cost = candidate_root
                .checked_add(address.checked_sub(candidate_base).ok_or(LAYOUT)?)
                .ok_or(LAYOUT)?;
            if cost < direct {
                direct = cost;
                root = candidate_root;
                base = candidate_base;
            }
        }
    }
    let indirect = SEED_DIRECTORY
        .checked_add(slot.checked_sub(DIRECTORY_BANK).ok_or(LAYOUT)?)
        .and_then(|value| value.checked_add(1))
        .and_then(|value| value.checked_add(address.checked_sub(page)?))
        .ok_or(LAYOUT)?;
    if indirect < direct {
        Ok((SeedPath::Page { slot, page }, indirect))
    } else {
        Ok((SeedPath::Direct { root, base }, direct))
    }
}

// The late directory is installed only after the seed-return bank. A
// high virgin reset cell can return through the same shortcut used after
// a uniform constant load, rather than walking from the frame to the root.
#[cfg(test)]
fn enter_late_seed_from_reset(
    emitter: &mut Emitter<'_>,
    root: u32,
    routing: &SeedRouting<'_>,
) -> Result<(), BuildError> {
    if routing.late_directory
        && matches!(
            routing.uniform_seed_loads,
            UniformSeedLoads::FixedPointResetShortcut
                | UniformSeedLoads::FixedPointRanked
                | UniformSeedLoads::FixedPointRankedSlots
        )
        && (emitter.data > root || emitter.data == FRAME)
        && root >= LATE_HOT_LANDING
    {
        if emitter.data > root {
            emitter.reset()?;
        }
        emitter.jump(NEAR_ONES)?;
        if root == SEED_DIRECTORY {
            emitter.walk(LATE_SEED_DIRECTORY)?;
            emitter.jump(SEED_DIRECTORY)?;
        } else {
            emitter.walk(LATE_HOT_SEED)?;
            emitter.jump(LATE_HOT_LANDING)?;
        }
    }
    Ok(())
}

fn go_seed(
    emitter: &mut Emitter<'_>,
    address: u32,
    routing: &SeedRouting<'_>,
) -> Result<(), BuildError> {
    let (path, _) = seed_path(address, routing)?;
    #[cfg(test)]
    if routing.late_directory
        && matches!(
            routing.uniform_seed_loads,
            UniformSeedLoads::FixedPointRanked
                | UniformSeedLoads::FixedPointRankedSlots
        )
    {
        return rank_late_seed_paths(emitter, address, path, routing);
    }
    emit_seed_path(emitter, address, path, routing)
}

fn emit_seed_path(
    emitter: &mut Emitter<'_>,
    address: u32,
    path: SeedPath,
    routing: &SeedRouting<'_>,
) -> Result<(), BuildError> {
    match path {
        SeedPath::Page { slot, page } => {
            #[cfg(test)]
            enter_late_seed_from_reset(emitter, SEED_DIRECTORY, routing)?;
            #[cfg(test)]
            routing
                .scratch_entry
                .enter_seed_directory(emitter, SEED_DIRECTORY)?;
            if routing.late_directory
                && (NEAR_ONES + 1..=LATE_SEED_DIRECTORY).contains(&emitter.data)
            {
                emitter.walk(LATE_SEED_DIRECTORY)?;
                emitter.jump(SEED_DIRECTORY)?;
            } else {
                fast_go(emitter, SEED_DIRECTORY)?;
            }
            emitter.jump(DIRECTORY_BANK)?;
            emitter.walk(slot)?;
            emitter.jump(page)?;
        },
        SeedPath::Direct { root, base } => {
            #[cfg(test)]
            enter_late_seed_from_reset(emitter, root, routing)?;
            #[cfg(test)]
            routing.scratch_entry.enter_seed_directory(emitter, root)?;
            if routing.late_directory
                && emitter.data == LATE_HOT_SEED
                && root >= LATE_HOT_LANDING
            {
                emitter.jump(LATE_HOT_LANDING)?;
            }
            fast_go(emitter, root)?;
            emitter.jump(base)?;
        },
    }
    emitter.walk(address)
}

// Compare complete emitted paths from the actual data pointer. Restrict
// the search to the installed roots of the selected bank, plus its
// nearest installed page. Equal cost preserves the established route.
#[cfg(test)]
fn rank_late_seed_paths(
    emitter: &mut Emitter<'_>,
    address: u32,
    baseline: SeedPath,
    routing: &SeedRouting<'_>,
) -> Result<(), BuildError> {
    let mut candidates = Vec::new();
    if (routing.extra.0..routing.extra.1).contains(&address) {
        candidates.push(SeedPath::Direct {
            root: EXTRA_SEED_ANCHOR,
            base: routing.extra.0,
        });
    } else {
        candidates.push(SeedPath::Direct {
            root: SEED_ANCHOR,
            base: SEEDS,
        });
        candidates.extend(
            HOT_SEED_ROOTS
                .into_iter()
                .filter(|&(_, base)| base <= address)
                .map(|(root, base)| SeedPath::Direct { root, base }),
        );
    }
    if let Some((slot, page)) = routing
        .directory
        .iter()
        .copied()
        .rev()
        .find(|&(_, page)| page <= address)
    {
        candidates.push(SeedPath::Page { slot, page });
    }
    let start = emitter.source.len();
    let data = emitter.data;
    emit_seed_path(emitter, address, baseline, routing)?;
    let mut best = emitter.source.split_off(start);
    for path in candidates {
        emitter.data = data;
        let result = emit_seed_path(emitter, address, path, routing);
        let candidate = emitter.source.split_off(start);
        if result.is_ok() && candidate.len() < best.len() {
            best = candidate;
        }
    }
    emitter.source.extend(best);
    emitter.data = address;
    Ok(())
}

// Score an existing slot by its shortest encoded late route from a
// protected high reset. The paired inverse is two cells after its prefix.
#[cfg(test)]
fn measured_slot_cost(
    emitter: &Emitter<'_>,
    routing: &SeedRouting<'_>,
    (address, paired): (u32, bool),
) -> Result<u32, BuildError> {
    let late = SeedRouting {
        late_directory: true,
        ..*routing
    };
    let operand = if paired {
        address.checked_add(2).ok_or(LAYOUT)?
    } else {
        address
    };
    let mut probe = Emitter {
        data: CAPTURE,
        profile: emitter.profile,
        source: Vec::new(),
        source_cells: emitter.source_cells,
        tape_bounds: emitter.tape_bounds,
    };
    go_seed(&mut probe, operand, &late)?;
    u32::try_from(probe.source.len()).map_err(|_error| LAYOUT)
}

fn slot_cost(
    emitter: &Emitter<'_>,
    routing: &SeedRouting<'_>,
    (address, paired): (u32, bool),
) -> Result<u32, BuildError> {
    #[cfg(test)]
    if routing.uniform_seed_loads == UniformSeedLoads::FixedPointRankedSlots {
        return measured_slot_cost(emitter, routing, (address, paired));
    }
    let _: (&Emitter<'_>, bool) = (emitter, paired);
    seed_path(address, routing).map(|(_, cost)| cost)
}

fn reorder_seed_group(
    (emitter, routing): (&Emitter<'_>, &SeedRouting<'_>),
    entries: &mut [(u32, u32)],
    plan: &mut ChunkSeedPlan,
    (paired, single_use): (bool, &BTreeSet<u32>),
) -> Result<(), BuildError> {
    entries.sort_unstable_by_key(|&(address, _)| address);
    let mut slots = entries
        .iter()
        .map(|&(address, _)| {
            slot_cost(emitter, routing, (address, paired))
                .map(|cost| (cost, address))
        })
        .collect::<Result<Vec<_>, _>>()?;
    slots.sort_unstable();
    for (&(_, value), (_, address)) in entries.iter().zip(slots) {
        let inverse = profile_crazy(ALL_ONES, value, 15);
        let access = if paired {
            plan.1.push((address, immutable_seed_prefix(inverse, 15)?));
            plan.1
                .push((address.checked_add(2).ok_or(LAYOUT)?, inverse));
            ChunkSeedAccess::Shared(SeedAccess::ImmutablePair(address))
        } else if single_use.contains(&value) {
            ChunkSeedAccess::Direct
        } else {
            plan.1.push((address, inverse));
            ChunkSeedAccess::Shared(SeedAccess::Reversible(address))
        };
        let _old = plan.0.insert(value, access);
    }
    Ok(())
}

// The original planner ranks values by frequency, assigning the
// configured leading values to pairs and the remainder to single-word
// slots. Preserve that
// partition but reorder each group by actual minimum route cost.
fn reorder_seed_slots(
    emitter: &Emitter<'_>,
    (addresses, _): SeedPlan,
    routing: &SeedRouting<'_>,
    single_use: &BTreeSet<u32>,
) -> Result<ChunkSeedPlan, BuildError> {
    let mut pairs = Vec::new();
    let mut singles = Vec::new();
    for (value, access) in addresses {
        match access {
            SeedAccess::ImmutablePair(address) => pairs.push((address, value)),
            SeedAccess::Reversible(address) => singles.push((address, value)),
        }
    }
    let mut plan = (BTreeMap::new(), Vec::new());
    reorder_seed_group(
        (emitter, routing),
        &mut pairs,
        &mut plan,
        (true, single_use),
    )?;
    reorder_seed_group(
        (emitter, routing),
        &mut singles,
        &mut plan,
        (false, single_use),
    )?;
    for &value in single_use {
        let _entry = plan.0.entry(value).or_insert(ChunkSeedAccess::Direct);
    }
    Ok(plan)
}

fn store_seed(
    emitter: &mut Emitter<'_>,
    address: u32,
    routing: &SeedRouting<'_>,
) -> Result<(), BuildError> {
    go_seed(emitter, address, routing)?;
    let _: u32 = emitter.linear(LinearOpcode::CrazyData)?;
    after_store(emitter)
}

fn fast_load(
    emitter: &mut Emitter<'_>,
    seed: ChunkSeedAccess,
    (inverse, accumulator): (u32, Option<u32>),
    routing: &SeedRouting<'_>,
) -> Result<(), BuildError> {
    #[cfg(test)]
    if routing.uniform_seed_loads != UniformSeedLoads::Default
        && accumulator
            .is_none_or(|acc| profile_crazy(inverse, acc, 15) != inverse)
        && let Some((_, constant)) = [(0, NEAR_ZERO), (ALL_ONES, NEAR_ONES)]
            .into_iter()
            .find(|&(value, _)| profile_crazy(inverse, value, 15) == inverse)
    {
        return prefer_uniform_seed_load(
            emitter,
            seed,
            ((inverse, accumulator), constant),
            routing,
        );
    }
    fast_load_default(emitter, seed, (inverse, accumulator), routing)
}

#[cfg(test)]
fn uniform_seed_load(
    emitter: &mut Emitter<'_>,
    seed: ChunkSeedAccess,
    routing: &SeedRouting<'_>,
    constant: u32,
) -> Result<(), BuildError> {
    let (address, paired) = match seed {
        ChunkSeedAccess::Shared(SeedAccess::ImmutablePair(prefix)) => {
            (prefix.checked_add(2).ok_or(LAYOUT)?, true)
        },
        ChunkSeedAccess::Shared(SeedAccess::Reversible(address)) => {
            (address, false)
        },
        ChunkSeedAccess::Direct => return Err(LAYOUT),
    };
    fast_rotate(emitter, constant)?;
    go_seed(emitter, address, routing)?;
    let _: u32 = emitter.linear(LinearOpcode::CrazyData)?;
    if paired {
        emitter.jump(TARGET_RETURN)
    } else {
        after_store(emitter)
    }
}

// Compare complete emitted walks. If the existing accumulator already
// preserves the paired prefix, loading it can still be cheaper than a
// uniform rotation. Both alternatives restore the seed and end with A=inverse.
#[cfg(test)]
fn prefer_uniform_seed_load(
    emitter: &mut Emitter<'_>,
    seed: ChunkSeedAccess,
    (state, constant): UniformSeedRequest,
    routing: &SeedRouting<'_>,
) -> Result<(), BuildError> {
    let start = emitter.source.len();
    let data = emitter.data;
    let baseline = fast_load_default(emitter, seed, state, routing);
    let baseline_end = emitter.data;
    let baseline_source = emitter.source.split_off(start);
    emitter.data = data;
    let alternative = uniform_seed_load(emitter, seed, routing, constant);
    if alternative.is_ok()
        && (baseline.is_err()
            || emitter.source.len().saturating_sub(start)
                < baseline_source.len())
    {
        return Ok(());
    }
    emitter.source.truncate(start);
    emitter.source.extend(baseline_source);
    emitter.data = baseline_end;
    baseline
}

fn fast_load_default(
    emitter: &mut Emitter<'_>,
    seed: ChunkSeedAccess,
    (inverse, accumulator): (u32, Option<u32>),
    routing: &SeedRouting<'_>,
) -> Result<(), BuildError> {
    // The preceding target's final store produces its exact value in A.
    // When that value is known, use a fold only if it preserves the
    // selected seed (or its immutable prefix) and produces the inverse.
    if let ChunkSeedAccess::Shared(SeedAccess::ImmutablePair(prefix)) = seed {
        let operand = prefix.checked_add(2).ok_or(LAYOUT)?;
        if accumulator
            .is_some_and(|acc| profile_crazy(inverse, acc, 15) == inverse)
        {
            go_seed(emitter, operand, routing)?;
        } else {
            let prefix_word = immutable_seed_prefix(inverse, 15)?;
            if !accumulator.is_some_and(|acc| {
                profile_crazy(prefix_word, acc, 15) == prefix_word
            }) {
                fast_rotate(emitter, NEAR_ONES)?;
            }
            go_seed(emitter, prefix, routing)?;
            let _: u32 = emitter.linear(LinearOpcode::CrazyData)?;
            emitter.walk(operand)?;
        }
        let _: u32 = emitter.linear(LinearOpcode::CrazyData)?;
        // Every paired seed has a dedicated target-directory return in
        // the following even word. This preserves A and avoids the frame
        // reset and the walk past the uniform constants for each target.
        return emitter.jump(TARGET_RETURN);
    }
    let address = match seed {
        ChunkSeedAccess::Direct => return Err(LAYOUT),
        ChunkSeedAccess::Shared(SeedAccess::Reversible(address)) => address,
        ChunkSeedAccess::Shared(SeedAccess::ImmutablePair(_)) => {
            return Err(LAYOUT);
        },
    };
    if accumulator.is_some_and(|acc| profile_crazy(inverse, acc, 15) == inverse)
    {
        go_seed(emitter, address, routing)?;
        let _: u32 = emitter.linear(LinearOpcode::CrazyData)?;
        return after_store(emitter);
    }
    for pass in 0..2u32 {
        if pass != 0 || accumulator != Some(ALL_TWOS) {
            fast_rotate(emitter, NEAR_TWOS)?;
        }
        go_seed(emitter, address, routing)?;
        let _: u32 = emitter.linear(LinearOpcode::CrazyData)?;
        after_store(emitter)?;
    }
    Ok(())
}

fn chunk_masks() -> Result<ChunkMasks, BuildError> {
    let mut masks = Vec::new();
    for index in 0..28u32 {
        let value = if index == 27 {
            profile_crazy(ALL_ONES, previous(CHUNK_SCRATCH)?, 15)
        } else {
            ALL_TWOS
                .checked_sub(26)
                .and_then(|base| base.checked_add(index))
                .ok_or(LAYOUT)?
        };
        let address = CHUNK_BANK
            .checked_add(index.checked_mul(4).ok_or(LAYOUT)?)
            .ok_or(LAYOUT)?;
        masks.push((address, immutable_seed_prefix(value, 15)?));
        masks.push((address.checked_add(2).ok_or(LAYOUT)?, value));
    }
    Ok(masks)
}

fn elementary_mask(address: u32) -> bool {
    let column = address.saturating_sub(CHUNK_BANK).div_euclid(4);
    ELEMENTARY_COLUMNS.contains(&column)
}

// The six single-trit columns suffice to synthesize every other
// three-trit mask, starting from a uniform high prefix. The local
// one-trit columns need only bootstrap the seven elementary pairs.
fn synthesize_mask_word(
    emitter: &mut Emitter<'_>,
    value: u32,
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
    for mut column in patch_columns(base.rem_euclid(27), value.rem_euclid(27)) {
        for place in [1u32, 3, 9] {
            let digit = column.rem_euclid(3);
            column = column.div_euclid(3);
            if digit == 2 {
                continue;
            }
            let elementary = 26u32
                .checked_sub(
                    2u32.checked_sub(digit)
                        .ok_or(LAYOUT)?
                        .checked_mul(place)
                        .ok_or(LAYOUT)?,
                )
                .ok_or(LAYOUT)?;
            if !ELEMENTARY_COLUMNS.contains(&elementary) {
                return Err(LAYOUT);
            }
            apply_chunk_column(emitter, elementary, false)?;
        }
    }
    Ok(())
}

fn initialize_chunk_masks(
    emitter: &mut Emitter<'_>,
    masks: &[(u32, u32)],
) -> Result<(), BuildError> {
    let anchors = [(CHUNK_ANCHOR, CHUNK_PAGE_BANK)];
    for &(address, value) in masks {
        if elementary_mask(address) {
            continue;
        }
        rotate(emitter, NEAR_ZERO)?;
        store_anchored(emitter, address, &anchors)?;
        synthesize_mask_word(emitter, profile_crazy(ALL_ONES, value, 15))?;
        store_anchored(emitter, address, &anchors)?;
    }
    Ok(())
}

// Install an immutable direct scratch return after each mask pair, only
// after the frame's fast reset has been initialized. The special
// pointer seed at index 27 retains its virgin reset, as do the even
// cells after each prefix.
fn initialize_chunk_returns(
    emitter: &mut Emitter<'_>,
) -> Result<(), BuildError> {
    let anchor = [(CHUNK_ANCHOR, CHUNK_PAGE_BANK)];
    for index in 0..27u32 {
        let address = CHUNK_BANK
            .checked_add(index.checked_mul(4).ok_or(LAYOUT)?)
            .and_then(|base| base.checked_add(3))
            .ok_or(LAYOUT)?;
        fast_rotate(emitter, NEAR_ZERO)?;
        store_anchored(emitter, address, &anchor)?;
        read_chunk_mask(emitter, 27, true)?;
        store_anchored(emitter, address, &anchor)?;
    }
    Ok(())
}

// Experimental ranking is opt-in only; ordinary bootstrap keeps its input
// order.
fn ranked_boot_installation(
    scratch: &ChunkWord,
    emitter: &Emitter<'_>,
    entries: &[(u32, u32)],
    predecessor: bool,
) -> Result<Option<SeedDirectory>, BuildError> {
    scratch
        .rank_boot_order
        .map(|rank| rank(scratch, emitter, entries, predecessor))
        .transpose()
}

fn initialize_seed_directory(
    emitter: &mut Emitter<'_>,
    extra: (u32, u32),
    scratch: &mut ChunkWord,
) -> Result<SeedDirectory, BuildError> {
    let directory = seed_directory(extra)?;
    let directory_anchor = (SEED_DIRECTORY, DIRECTORY_BANK);
    if scratch.batch_shared {
        normalize_page_bank(
            emitter,
            directory_anchor,
            directory.iter().map(|&(address, _)| address).collect(),
            None,
        )?;
    }
    let ranked = ranked_boot_installation(scratch, emitter, &directory, true)?;
    let installation = ranked.as_deref().unwrap_or(&directory);
    for &(address, base) in installation {
        if !scratch.batch_shared {
            fast_rotate(emitter, NEAR_ZERO)?;
            fast_store_anchored(emitter, address, directory_anchor)?;
        }
        scratch.synthesize(
            emitter,
            profile_crazy(ALL_ONES, previous(base)?, 15),
        )?;
        #[cfg(test)]
        scratch
            .target_entry
            .enter_seed_directory(emitter, SEED_DIRECTORY)?;
        fast_store_anchored(emitter, address, directory_anchor)?;
    }
    Ok(directory)
}

// Install these returns only after the seed bank is complete: ordinary
// bootstrap stores still use the virgin even reset words until then.
fn initialize_seed_returns(
    emitter: &mut Emitter<'_>,
    seeds: &ChunkSeedMap,
    routing: &SeedRouting<'_>,
    scratch: &mut ChunkWord,
) -> Result<(), BuildError> {
    let mut returns = seeds
        .values()
        .filter_map(|seed| match seed {
            ChunkSeedAccess::Shared(SeedAccess::ImmutablePair(prefix)) => {
                Some(prefix.checked_add(3).ok_or(LAYOUT))
            },
            ChunkSeedAccess::Shared(SeedAccess::Reversible(_))
            | ChunkSeedAccess::Direct => None,
        })
        .collect::<Result<Vec<_>, _>>()?;
    returns.sort_unstable();
    let value = previous(TARGET_RETURN)?;
    let inverse = profile_crazy(ALL_ONES, value, 15);
    if returns.iter().any(|&address| {
        !address.is_multiple_of(2) || !(SEEDS..7_174_970).contains(&address)
    }) {
        return Err(LAYOUT);
    }
    #[cfg(test)]
    if matches!(
        routing.repeat_cluster,
        Some(local_mask_bank::RepeatMode::BatchedReturns)
    ) {
        return local_mask_bank::initialize_batched_seed_returns(
            emitter, returns, routing, scratch,
        );
    }
    if profile_crazy(7_174_416, inverse, 15) != value {
        normalize_seed_returns(emitter, &returns, routing)?;
    }
    for address in returns {
        scratch.synthesize(emitter, inverse)?;
        store_seed(emitter, address, routing)?;
    }
    Ok(())
}

// Every return cell starts with only zero/one trits. Alternate
// normalization over the still-pending addresses, then revisit the
// zeroed half. Neither a zeroed return nor a prepared return is a reset.
fn normalize_seed_returns(
    emitter: &mut Emitter<'_>,
    returns: &[u32],
    routing: &SeedRouting<'_>,
) -> Result<(), BuildError> {
    let mut pending = returns.to_vec();
    while let Some(&first) = pending.first() {
        fast_rotate(emitter, NEAR_ZERO)?;
        go_seed(emitter, first, routing)?;
        for &address in &pending {
            emitter.walk(address)?;
            let _: u32 = emitter.linear(LinearOpcode::CrazyData)?;
        }
        // The following even cell belongs to the next pair's prefix
        // gap, not to a return slot in this sweep.
        after_store(emitter)?;
        pending = pending.into_iter().skip(1).step_by(2).collect();
    }
    Ok(())
}

fn page_reset(
    bank: u32,
    slot: u32,
    anchors: &[(TargetSlot, u32)],
) -> Result<u32, BuildError> {
    let dense = anchors.iter().any(|&(path, _)| {
        matches!(path, TargetSlot::Page { bank: page, slot: occupied, .. }
            if page == bank && occupied.is_multiple_of(2))
    });
    if dense {
        bank.checked_add(TARGET_PAGE_COUNT)
            .and_then(|end| end.checked_add(1))
            .ok_or(LAYOUT)
    } else {
        slot.checked_add(1).ok_or(LAYOUT)
    }
}

fn initialize_target_pages(
    emitter: &mut Emitter<'_>,
    anchors: &[(TargetSlot, u32)],
    scratch: &mut ChunkWord,
) -> Result<(), BuildError> {
    let mut pages = anchors
        .iter()
        .filter_map(|&(path, base)| {
            if let TargetSlot::Page { bank, root, slot } = path {
                Some(
                    page_reset(bank, slot, anchors)
                        .map(|reset| (slot, bank, root, base, reset)),
                )
            } else {
                None
            }
        })
        .collect::<Result<Vec<_>, _>>()?;
    let active_pages = pages
        .iter()
        .map(|&(_, bank, root, _, _)| (bank, root))
        .collect::<BTreeMap<_, _>>();
    for (bank, root) in active_pages {
        let mut pending = pages
            .iter()
            .filter_map(|&(slot, page, _, _, reset)| {
                (page == bank).then_some((slot, reset))
            })
            .collect::<Vec<_>>();
        pending.sort_unstable();
        let fixed_reset = pending.iter().find_map(|&(slot, reset)| {
            (reset != slot.saturating_add(1)).then_some(reset)
        });
        normalize_page_bank(
            emitter,
            (root, bank),
            pending.into_iter().map(|(slot, _)| slot).collect(),
            fixed_reset,
        )?;
    }
    pages.sort_unstable_by_key(|&(_, _, _, base, _)| base);
    #[cfg(test)]
    if matches!(
        scratch.repeat_cluster,
        Some(local_mask_bank::RepeatMode::BatchedReturns)
    ) {
        pages = local_mask_bank::order_target_pages(pages, scratch, emitter)?;
    }
    for (slot, bank, root, base, reset) in pages {
        scratch.synthesize(
            emitter,
            profile_crazy(ALL_ONES, previous(base)?, 15),
        )?;
        #[cfg(test)]
        scratch.enter_target_directory(emitter, root)?;
        fast_go(emitter, root)?;
        emitter.jump(bank)?;
        emitter.walk(slot)?;
        let _: u32 = emitter.linear(LinearOpcode::CrazyData)?;
        emitter.walk(reset)?;
    }
    Ok(())
}

fn normalize_page_bank(
    emitter: &mut Emitter<'_>,
    (root, bank): (u32, u32),
    mut pending: Vec<u32>,
    fixed_reset: Option<u32>,
) -> Result<(), BuildError> {
    while !pending.is_empty() {
        fast_rotate(emitter, NEAR_ZERO)?;
        fast_go(emitter, root)?;
        emitter.jump(bank)?;
        for &slot in &pending {
            emitter.walk(slot)?;
            let _: u32 = emitter.linear(LinearOpcode::CrazyData)?;
        }
        if let Some(reset) = fixed_reset {
            emitter.walk(reset)?;
        } else {
            after_store(emitter)?;
        }
        pending = pending.into_iter().skip(1).step_by(2).collect();
    }
    Ok(())
}

fn target_roots(
    words: &Words,
    anchors: &[(TargetSlot, u32)],
    limit: u32,
) -> Result<SeedDirectory, BuildError> {
    let mut roots = BTreeMap::new();
    for &(path, base) in anchors {
        if !words.contains_key(&base) {
            return Err(LAYOUT);
        }
        let (root, landing) = match path {
            TargetSlot::Direct(root) => (root, base),
            TargetSlot::Page { bank, root, slot } => {
                let reset = page_reset(bank, slot, anchors)?;
                if reset >= limit
                    || slot < bank
                    || reset <= slot
                    || !reset.is_multiple_of(2)
                    || words.contains_key(&slot)
                    || words.contains_key(&reset)
                    || anchors.iter().any(|&(other, _)| match other {
                        TargetSlot::Page { slot: occupied, .. } => {
                            occupied == reset
                        },
                        TargetSlot::Direct(_) => false,
                    })
                {
                    return Err(LAYOUT);
                }
                (root, bank)
            },
        };
        if root <= SEED_DIRECTORY
            || root >= ANCHOR_END
            || roots
                .insert(root, previous(landing)?)
                .is_some_and(|old| old != landing.saturating_sub(1))
        {
            return Err(LAYOUT);
        }
    }
    Ok(roots.into_iter().collect())
}

// The six early boot scratch cells are odd loader words, each followed
// by an even virgin reset word. Deferred access preserves a short forward
// path and jumps to FRAME only when the next local address is lower.
fn boot_go(
    emitter: &mut Emitter<'_>,
    address: u32,
    deferred: bool,
) -> Result<(), BuildError> {
    if deferred
        && emitter.data > address
        && (BOOT_SPIKE + 1..=BOOT_WORD + 1).contains(&emitter.data)
        && emitter.data.is_multiple_of(2)
    {
        emitter.jump(FRAME)?;
    }
    emitter.go(address)
}

fn boot_access(
    emitter: &mut Emitter<'_>,
    address: u32,
    operation: LinearOpcode,
    deferred: bool,
) -> Result<(), BuildError> {
    if !deferred {
        return chunk_access(emitter, address, operation);
    }
    if !(BOOT_SPIKE..=BOOT_WORD).contains(&address) || address.is_multiple_of(2)
    {
        return Err(LAYOUT);
    }
    boot_go(emitter, address, true)?;
    let _: u32 = emitter.linear(operation)?;
    Ok(())
}

// The prefix finishes with A=0 and a virgin odd loader cell at BOOT_SPIKE.
// One source marker makes a single ternary two; it is never used as code.
fn bootstrap_spike(
    emitter: &mut Emitter<'_>,
    deferred: bool,
) -> Result<(), BuildError> {
    boot_access(emitter, BOOT_SPIKE, LinearOpcode::CrazyData, deferred)?;
    boot_go(emitter, FRAME, deferred)?;
    let _: u32 = emitter.linear(LinearOpcode::RotateData)?;
    emitter.source_marker(LinearOpcode::CrazyData)?;
    boot_access(emitter, BOOT_SPIKE, LinearOpcode::CrazyData, deferred)?;
    // Alternating folds of the two virgin loader phases establish
    // all ones, all zeroes, and an initial all-one target for the spikes.
    boot_go(emitter, FRAME, deferred)?;
    let _: u32 = emitter.linear(LinearOpcode::RotateData)?;
    for target in [NEAR_ONES, NEAR_ZERO, NEAR_TWOS] {
        crazy(emitter, target)?;
    }
    // With zeroes elsewhere, each rotated spike leaves the previously
    // written twos invariant and changes one more one to two.
    for _ in 0..15u32 {
        boot_access(emitter, BOOT_SPIKE, LinearOpcode::RotateData, deferred)?;
        crazy(emitter, NEAR_TWOS)?;
    }
    Ok(())
}

fn bootstrap_columns(
    emitter: &mut Emitter<'_>,
    deferred: bool,
) -> Result<(), BuildError> {
    bootstrap_spike(emitter, deferred)?;
    for address in [
        BOOT_ZERO_PREFIX,
        BOOT_ZERO_COLUMN,
        BOOT_ONE_COLUMN,
        BOOT_WORD,
    ] {
        rotate(emitter, NEAR_ZERO)?;
        boot_access(emitter, address, LinearOpcode::CrazyData, deferred)?;
    }
    rotate(emitter, NEAR_ONES)?;
    boot_access(emitter, BOOT_ONE_PREFIX, LinearOpcode::CrazyData, deferred)?;
    rotate(emitter, NEAR_TWOS)?;
    boot_access(emitter, BOOT_ONE_COLUMN, LinearOpcode::CrazyData, deferred)?;
    // The source marker started in digit three. Move the two to digit zero
    // and turn an all-two word into the all-two-except-one column. Its
    // inverse under the all-one target is the all-two-except-zero column.
    for _ in 0..3u32 {
        boot_access(emitter, BOOT_SPIKE, LinearOpcode::RotateData, deferred)?;
    }
    boot_access(emitter, BOOT_ONE_COLUMN, LinearOpcode::CrazyData, deferred)?;
    boot_access(emitter, BOOT_ZERO_COLUMN, LinearOpcode::CrazyData, deferred)?;
    // The zero column needs a two only in its zero position. Copy the
    // spike through the all-one scratch into its all-one prefix.
    for _ in 0..15u32 {
        boot_access(emitter, BOOT_SPIKE, LinearOpcode::RotateData, deferred)?;
    }
    boot_access(emitter, BOOT_WORD, LinearOpcode::CrazyData, deferred)?;
    boot_access(emitter, BOOT_ZERO_PREFIX, LinearOpcode::CrazyData, deferred)?;
    Ok(())
}

fn boot_constant(
    emitter: &mut Emitter<'_>,
    address: u32,
    mode: EarlyBootMode,
) -> Result<(), BuildError> {
    let target = if mode.local_constants() {
        match address {
            NEAR_ONES => FRAME + 2,
            NEAR_TWOS => FRAME + 4,
            _ => address,
        }
    } else {
        address
    };
    boot_go(emitter, target, mode.deferred())?;
    let _: u32 = emitter.linear(LinearOpcode::RotateData)?;
    Ok(())
}

fn boot_read_column(
    emitter: &mut Emitter<'_>,
    digit: u32,
    mode: EarlyBootMode,
) -> Result<(), BuildError> {
    let (prefix, column) = match digit {
        0 => (BOOT_ONE_PREFIX, BOOT_ONE_COLUMN),
        2 => (BOOT_ZERO_PREFIX, BOOT_ZERO_COLUMN),
        _ => return Err(LAYOUT),
    };
    boot_constant(emitter, NEAR_ONES, mode)?;
    emitter.go(prefix)?;
    let _: u32 = emitter.linear(LinearOpcode::CrazyData)?;
    emitter.walk(column)?;
    let _: u32 = emitter.linear(LinearOpcode::CrazyData)?;
    if mode.deferred() {
        return Ok(());
    }
    emitter.walk(CHUNK_RESET)
}

// Each two-fold column updates one trit, leaving the other fourteen
// unchanged. Fifteen rotations return the word to its original orientation.
fn boot_word(
    emitter: &mut Emitter<'_>,
    mut value: u32,
    mode: EarlyBootMode,
) -> Result<(), BuildError> {
    boot_constant(emitter, NEAR_ONES, mode)?;
    boot_access(emitter, BOOT_WORD, LinearOpcode::CrazyData, mode.deferred())?;
    boot_access(emitter, BOOT_WORD, LinearOpcode::CrazyData, mode.deferred())?;
    for _ in 0..15u32 {
        let digit = value.rem_euclid(3);
        value = value.div_euclid(3);
        if digit != 1 {
            boot_read_column(emitter, digit, mode)?;
            boot_access(
                emitter,
                BOOT_WORD,
                LinearOpcode::CrazyData,
                mode.deferred(),
            )?;
            boot_constant(emitter, NEAR_TWOS, mode)?;
            boot_access(
                emitter,
                BOOT_WORD,
                LinearOpcode::CrazyData,
                mode.deferred(),
            )?;
        }
        boot_access(
            emitter,
            BOOT_WORD,
            LinearOpcode::RotateData,
            mode.deferred(),
        )?;
    }
    if value != 0 {
        return Err(LAYOUT);
    }
    Ok(())
}

fn prepare_elementary_masks(
    emitter: &mut Emitter<'_>,
    near: &[(u32, u32)],
    masks: &[(u32, u32)],
    seed_mask: fn(u32) -> bool,
) -> Result<(), BuildError> {
    prepare_elementary_masks_with(
        emitter,
        near,
        masks,
        (seed_mask, fresh_boot_word, EarlyBootMode::Original),
    )
}

fn fresh_boot_word(
    emitter: &mut Emitter<'_>,
    _prior: Option<u32>,
    value: u32,
    mode: EarlyBootMode,
) -> Result<(), BuildError> {
    boot_word(emitter, value, mode)
}

fn prepare_elementary_masks_with(
    emitter: &mut Emitter<'_>,
    near: &[(u32, u32)],
    masks: &[(u32, u32)],
    (seed_mask, synthesize, mode): ElementaryMaskPlan,
) -> Result<(), BuildError> {
    bootstrap_columns(emitter, mode.deferred())?;
    if mode.local_constants() {
        reset_chunk_word(emitter, FRAME + 2, false)?;
        reset_chunk_word(emitter, FRAME + 4, false)?;
        rotate(emitter, NEAR_TWOS)?;
        chunk_access(emitter, FRAME + 4, LinearOpcode::CrazyData)?;
    }
    let mut prior = None;
    for &(address, value) in near {
        rotate(emitter, NEAR_ZERO)?;
        crazy(emitter, address)?;
        if address >= CHUNK_ANCHOR {
            // The composed prefix writes both following even reset cells.
            emitter.walk(7_174_492)?;
        }
        let inverse = profile_crazy(ALL_ONES, value, 15);
        synthesize(emitter, prior, inverse, mode)?;
        prior = Some(inverse);
        crazy(emitter, address)?;
        if address >= CHUNK_ANCHOR {
            // The composed prefix writes both following even reset cells.
            emitter.walk(7_174_492)?;
        }
    }
    let anchors = [(CHUNK_ANCHOR, CHUNK_PAGE_BANK)];
    for &(address, value) in masks {
        if !seed_mask(address) {
            continue;
        }
        rotate(emitter, NEAR_ZERO)?;
        store_anchored(emitter, address, &anchors)?;
        let inverse = profile_crazy(ALL_ONES, value, 15);
        synthesize(emitter, prior, inverse, mode)?;
        prior = Some(inverse);
        store_anchored(emitter, address, &anchors)?;
    }
    Ok(())
}

fn prepare_chunk_bank(
    emitter: &mut Emitter<'_>,
    near: &[(u32, u32)],
) -> Result<(), BuildError> {
    let masks = chunk_masks()?;
    prepare_elementary_masks(emitter, near, &masks, elementary_mask)?;
    initialize_chunk_controls(emitter)?;
    initialize_chunk_masks(emitter, &masks)?;
    initialize_chunk_pages(emitter)
}

fn initialize_chunk_controls(
    emitter: &mut Emitter<'_>,
) -> Result<(), BuildError> {
    reset_chunk_word(emitter, CHUNK_TWOS, false)?;
    rotate(emitter, NEAR_TWOS)?;
    chunk_access(emitter, CHUNK_TWOS, LinearOpcode::CrazyData)?;
    reset_chunk_word(emitter, CHUNK_RETURN, false)?;
    read_chunk_mask(emitter, 27, false)?;
    chunk_access(emitter, CHUNK_RETURN, LinearOpcode::CrazyData)?;
    // The adjacent even loader word is reserved for direct scratch
    // revisits. Every ordinary reset still uses a different virgin cell.
    rotate(emitter, NEAR_ZERO)?;
    chunk_access(emitter, CHUNK_NEXT, LinearOpcode::CrazyData)?;
    read_chunk_mask(emitter, 27, false)?;
    chunk_access(emitter, CHUNK_NEXT, LinearOpcode::CrazyData)?;
    Ok(())
}

fn initialize_chunk_pages(emitter: &mut Emitter<'_>) -> Result<(), BuildError> {
    let anchors = [(CHUNK_ANCHOR, CHUNK_PAGE_BANK)];
    for page in 0..CHUNK_PAGE_COUNT {
        let (address, landing) = chunk_page(page)?;
        rotate(emitter, NEAR_ZERO)?;
        store_anchored(emitter, address, &anchors)?;
        chunk_word(
            emitter,
            profile_crazy(ALL_ONES, previous(landing)?, 15),
            false,
        )?;
        store_anchored(emitter, address, &anchors)?;
    }
    Ok(())
}

fn near_root_reset(
    address: u32,
    occupied: &BTreeSet<u32>,
) -> Result<u32, BuildError> {
    let mut reset = address.checked_add(1).ok_or(LAYOUT)?;
    if !reset.is_multiple_of(2) {
        reset = reset.checked_add(1).ok_or(LAYOUT)?;
    }
    while occupied.contains(&reset) {
        reset = reset.checked_add(2).ok_or(LAYOUT)?;
    }
    if reset >= ANCHOR_END {
        return Err(LAYOUT);
    }
    Ok(reset)
}

fn initialize_selected_chunk_returns(
    emitter: &mut Emitter<'_>,
    setup: Option<TimedScratchSetup>,
) -> Result<(), BuildError> {
    #[cfg(test)]
    if setup.is_some_and(|(_, early)| early) {
        return local_mask_bank::initialize_batched_chunk_returns(emitter);
    }
    let _: Option<TimedScratchSetup> = setup;
    initialize_chunk_returns(emitter)
}

fn initialize_chunk_roots(
    emitter: &mut Emitter<'_>,
    roots: SeedDirectory,
    (patch, fresh, order, batch_shared, setup): ScratchBuilders,
) -> Result<ChunkWord, BuildError> {
    reset_chunk_word(emitter, FRAME, false)?;
    let frame_seed = profile_crazy(ALL_ONES, previous(NEAR_ONES)?, 15);
    chunk_word(emitter, frame_seed, false)?;
    emitter.go(FRAME)?;
    let _: u32 = emitter.linear(LinearOpcode::CrazyData)?;
    emitter.walk(CHUNK_RESET)?;
    // The frame and the new shortcut share the same predecessor word.
    // The inverse remains in scratch after the frame commit. Reload it
    // without changing scratch and initialize the virgin odd slot.
    rotate(emitter, NEAR_ZERO)?;
    chunk_access(emitter, CHUNK_CONSTANTS, LinearOpcode::CrazyData)?;
    reload_chunk(emitter)?;
    chunk_access(emitter, CHUNK_CONSTANTS, LinearOpcode::CrazyData)?;
    // Install this pointer before enabling any fast directory access.
    // The old prefix operand can be dirty, so normalize both folds.
    reset_chunk_word(emitter, FRAME_DIRECTORY, false)?;
    let directory_seed = profile_crazy(ALL_ONES, previous(TARGET_RETURN)?, 15);
    chunk_word(emitter, directory_seed, false)?;
    chunk_access(emitter, FRAME_DIRECTORY, LinearOpcode::CrazyData)?;
    initialize_selected_chunk_returns(emitter, setup)?;
    let mut scratch = ChunkWord {
        batch_roots: false,
        batch_shared,
        #[cfg(test)]
        chain_materialization: false,
        cluster_limits: (64, 3),
        fresh,
        order,
        patch,
        rank_boot_order: None,
        #[cfg(test)]
        repeat_cluster: None,
        #[cfg(test)]
        target_entry: ScratchTargetEntry::Ordinary,
        #[cfg(test)]
        uniform_seed_loads: UniformSeedLoads::Default,
        value: directory_seed,
    };
    if let Some((install, true)) = setup {
        install(emitter, &mut scratch)?;
    }
    let batch_roots = scratch.batch_roots;
    #[cfg(test)]
    if batch_roots {
        local_mask_bank::normalize_near_roots(emitter, &roots)?;
    }
    materialize_near_roots(emitter, roots, &mut scratch, batch_roots)?;
    if let Some((install, false)) = setup {
        install(emitter, &mut scratch)?;
    }
    Ok(scratch)
}

fn materialize_near_roots(
    emitter: &mut Emitter<'_>,
    roots: SeedDirectory,
    scratch: &mut ChunkWord,
    batch_roots: bool,
) -> Result<(), BuildError> {
    let occupied = roots
        .iter()
        .map(|&(address, _)| address)
        .collect::<BTreeSet<_>>();
    let installation =
        ranked_boot_installation(scratch, emitter, &roots, false)?
            .unwrap_or(roots);
    for (address, value) in installation {
        if !batch_roots {
            fast_rotate(emitter, NEAR_ZERO)?;
            fast_go(emitter, address)?;
            let _: u32 = emitter.linear(LinearOpcode::CrazyData)?;
            emitter.walk(near_root_reset(address, &occupied)?)?;
        }
        scratch.synthesize(emitter, profile_crazy(ALL_ONES, value, 15))?;
        #[cfg(test)]
        scratch.enter_target_directory(emitter, address)?;
        fast_go(emitter, address)?;
        let _: u32 = emitter.linear(LinearOpcode::CrazyData)?;
        emitter.walk(near_root_reset(address, &occupied)?)?;
    }
    Ok(())
}

// Retire the even cells following the uniform operands only after all
// inverse-seed returns are installed. The final shared phase can jump
// into the directories; M7,174,484 remains a virgin near-root reset.
fn initialize_late_directory(
    emitter: &mut Emitter<'_>,
    scratch: &mut ChunkWord,
    (address, landing): (u32, u32),
) -> Result<(), BuildError> {
    fast_rotate(emitter, NEAR_ZERO)?;
    if emitter.data > address {
        emitter.walk(LATE_ROOT_RESET)?;
    }
    fast_go(emitter, address)?;
    let _: u32 = emitter.linear(LinearOpcode::CrazyData)?;
    emitter.walk(LATE_ROOT_RESET)?;
    scratch
        .synthesize(emitter, profile_crazy(ALL_ONES, previous(landing)?, 15))?;
    fast_go(emitter, address)?;
    let _: u32 = emitter.linear(LinearOpcode::CrazyData)?;
    emitter.walk(LATE_ROOT_RESET)
}

fn initialize_late_directories(
    emitter: &mut Emitter<'_>,
    scratch: &mut ChunkWord,
) -> Result<(), BuildError> {
    // Leave the all-one reset until last: scratch synthesis still uses it.
    for route in [
        (LATE_SEED_DIRECTORY, SEED_DIRECTORY),
        (LATE_TARGET_DIRECTORY, TARGET_RETURN),
        (LATE_HOT_SEED, LATE_HOT_LANDING),
    ] {
        initialize_late_directory(emitter, scratch, route)?;
    }
    Ok(())
}

fn initialize_late_seed_roots(
    emitter: &mut Emitter<'_>,
    scratch: &mut ChunkWord,
) -> Result<(), BuildError> {
    for (address, landing) in HOT_SEED_ROOTS {
        if !address.is_multiple_of(2) {
            continue;
        }
        fast_rotate(emitter, NEAR_ZERO)?;
        fast_go(emitter, address)?;
        let _: u32 = emitter.linear(LinearOpcode::CrazyData)?;
        // Do not reset through any of the just-retired near even cells.
        emitter.walk(7_174_484)?;
        scratch.synthesize(
            emitter,
            profile_crazy(ALL_ONES, previous(landing)?, 15),
        )?;
        fast_go(emitter, address)?;
        let _: u32 = emitter.linear(LinearOpcode::CrazyData)?;
        emitter.walk(7_174_484)?;
    }
    Ok(())
}

fn plan_nonuniform_seeds(
    emitter: &Emitter<'_>,
    words: &Words,
    (extra, paired_count): SeedPairBudget,
    single_use: &BTreeSet<u32>,
) -> Result<SeedPlan, BuildError> {
    // Uniform inverses already have immutable rotate operands near the
    // frame. Reserve paired and reversible seed slots for other values.
    let mut seed_words: Words = words
        .iter()
        .filter(|(_, value)| !matches!(**value, 0 | ALL_ONES | ALL_TWOS))
        .map(|(&address, &value)| (address, value))
        .collect();
    let plan = plan_seeds_with_pairs(
        emitter,
        &seed_words,
        (2, &[]),
        (Some(extra), paired_count),
    );
    if plan.is_ok() {
        return plan;
    }
    // One-use values can go straight from scratch to their sole target.
    // Retry with only repeated values before allocating any guest cells.
    seed_words.retain(|_, value| !single_use.contains(value));
    plan_seeds_with_pairs(
        emitter,
        &seed_words,
        (2, &[]),
        (Some(extra), paired_count),
    )
}

fn single_use_values(words: &Words) -> BTreeSet<u32> {
    let mut seen = BTreeSet::new();
    let mut repeated = BTreeSet::new();
    for &value in words.values() {
        if !seen.insert(value) {
            let _inserted = repeated.insert(value);
        }
    }
    seen.difference(&repeated)
        .copied()
        .filter(|value| !matches!(*value, 0 | ALL_ONES | ALL_TWOS))
        .collect()
}

pub(super) fn initialize_chunk_seeds(
    emitter: &mut Emitter<'_>,
    words: &Words,
    anchors: &[(TargetSlot, u32)],
    extra: (u32, u32),
) -> Result<(), BuildError> {
    initialize_chunk_seeds_with_bank(
        emitter,
        words,
        anchors,
        ((extra, 80), prepare_chunk_bank, None),
    )
}

#[cfg(test)]
pub(super) fn initialize_local_chunk_seeds(
    emitter: &mut Emitter<'_>,
    words: &Words,
    anchors: &[(TargetSlot, u32)],
    budget: SeedPairBudget,
) -> Result<(), BuildError> {
    initialize_chunk_seeds_with_bank(
        emitter,
        words,
        anchors,
        (budget, local_mask_bank::prepare_local_chunk_bank, None),
    )
}

#[cfg(test)]
pub(super) fn initialize_batched_local_chunk_seeds(
    emitter: &mut Emitter<'_>,
    words: &Words,
    anchors: &[(TargetSlot, u32)],
    budget: SeedPairBudget,
) -> Result<(), BuildError> {
    initialize_chunk_seeds_with_bank(
        emitter,
        words,
        anchors,
        (
            budget,
            local_mask_bank::prepare_batched_chunk_bank,
            Some((
                local_mask_bank::patch_rotated_scratch,
                chunk_word,
                None,
                false,
                None,
            )),
        ),
    )
}

#[cfg(test)]
pub(super) fn initialize_shortcut_chunk_seeds(
    emitter: &mut Emitter<'_>,
    words: &Words,
    anchors: &[(TargetSlot, u32)],
    budget: SeedPairBudget,
) -> Result<(), BuildError> {
    initialize_chunk_seeds_with_bank(
        emitter,
        words,
        anchors,
        (
            budget,
            local_mask_bank::prepare_shortcut_chunk_bank,
            Some((
                local_mask_bank::patch_shortcut_scratch,
                chunk_word,
                None,
                false,
                None,
            )),
        ),
    )
}

#[cfg(test)]
pub(super) fn initialize_ranked_shortcut_chunk_seeds(
    emitter: &mut Emitter<'_>,
    words: &Words,
    anchors: &[(TargetSlot, u32)],
    budget: SeedPairBudget,
) -> Result<(), BuildError> {
    initialize_chunk_seeds_with_bank(
        emitter,
        words,
        anchors,
        (
            budget,
            local_mask_bank::prepare_shortcut_chunk_bank,
            Some((
                local_mask_bank::patch_ranked_scratch,
                local_mask_bank::fresh_shortcut_word,
                None,
                false,
                None,
            )),
        ),
    )
}

#[cfg(test)]
pub(super) fn initialize_shortlist_chunk_seeds(
    emitter: &mut Emitter<'_>,
    words: &Words,
    anchors: &[(TargetSlot, u32)],
    budget: SeedPairBudget,
) -> Result<(), BuildError> {
    initialize_chunk_seeds_with_bank(
        emitter,
        words,
        anchors,
        (
            budget,
            local_mask_bank::prepare_shortcut_chunk_bank,
            Some((
                local_mask_bank::patch_ranked_scratch,
                local_mask_bank::fresh_shortcut_word,
                Some(local_mask_bank::order_shortlist),
                true,
                None,
            )),
        ),
    )
}

#[cfg(test)]
pub(super) fn initialize_frame_shortcut_chunk_seeds(
    emitter: &mut Emitter<'_>,
    words: &Words,
    anchors: &[(TargetSlot, u32)],
    budget: SeedPairBudget,
) -> Result<(), BuildError> {
    initialize_chunk_seeds_with_bank(
        emitter,
        words,
        anchors,
        (
            budget,
            local_mask_bank::prepare_frame_shortcut_chunk_bank,
            Some((
                local_mask_bank::patch_frame_shortcut_scratch,
                local_mask_bank::fresh_frame_shortcut_word,
                Some(local_mask_bank::order_shortlist),
                true,
                None,
            )),
        ),
    )
}

#[cfg(test)]
pub(super) fn initialize_hot_mask_chunk_seeds<
    const N: usize,
    const UNIFORM: bool,
>(
    emitter: &mut Emitter<'_>,
    words: &Words,
    anchors: &[(TargetSlot, u32)],
    budget: SeedPairBudget,
) -> Result<(), BuildError> {
    initialize_chunk_seeds_with_bank(
        emitter,
        words,
        anchors,
        (
            budget,
            local_mask_bank::prepare_frame_shortcut_chunk_bank,
            Some((
                local_mask_bank::patch_frame_shortcut_scratch,
                local_mask_bank::fresh_frame_shortcut_word,
                Some(local_mask_bank::order_shortlist),
                true,
                Some((
                    if UNIFORM {
                        local_mask_bank::initialize_uniform_mask_roots::<N>
                    } else {
                        local_mask_bank::initialize_hot_mask_roots::<N>
                    },
                    false,
                )),
            )),
        ),
    )
}

#[cfg(test)]
pub(super) fn initialize_repeated_chunk_seeds(
    emitter: &mut Emitter<'_>,
    words: &Words,
    anchors: &[(TargetSlot, u32)],
    budget: SeedPairBudget,
) -> Result<(), BuildError> {
    initialize_repeat_chunk_seeds(
        emitter,
        words,
        anchors,
        (
            budget,
            (local_mask_bank::initialize_repeated_mask_roots, false),
        ),
    )
}

#[cfg(test)]
pub(super) fn initialize_clustered_chunk_seeds<const EARLY: bool>(
    emitter: &mut Emitter<'_>,
    words: &Words,
    anchors: &[(TargetSlot, u32)],
    budget: SeedPairBudget,
) -> Result<(), BuildError> {
    initialize_repeat_chunk_seeds(
        emitter,
        words,
        anchors,
        (
            budget,
            (
                local_mask_bank::initialize_clustered_mask_roots::<EARLY>,
                EARLY,
            ),
        ),
    )
}

#[cfg(test)]
pub(super) fn initialize_reused_page_chunk_seeds(
    emitter: &mut Emitter<'_>,
    words: &Words,
    anchors: &[(TargetSlot, u32)],
    budget: SeedPairBudget,
) -> Result<(), BuildError> {
    initialize_chunk_seeds_with_bank(
        emitter,
        words,
        anchors,
        (
            budget,
            local_mask_bank::prepare_reused_page_chunk_bank,
            Some((
                local_mask_bank::patch_frame_shortcut_scratch,
                local_mask_bank::fresh_frame_shortcut_word,
                Some(local_mask_bank::order_shortlist),
                true,
                Some((
                    local_mask_bank::initialize_batched_root_mask_roots,
                    true,
                )),
            )),
        ),
    )
}

#[cfg(test)]
pub(super) fn initialize_ranked_boot_chunk_seeds(
    emitter: &mut Emitter<'_>,
    words: &Words,
    anchors: &[(TargetSlot, u32)],
    budget: SeedPairBudget,
) -> Result<(), BuildError> {
    fn setup(
        emitter: &mut Emitter<'_>,
        scratch: &mut ChunkWord,
    ) -> Result<(), BuildError> {
        local_mask_bank::initialize_batched_root_mask_roots(emitter, scratch)?;
        scratch.rank_boot_order = Some(local_mask_bank::rank_boot_entries);
        Ok(())
    }
    initialize_chunk_seeds_with_bank(
        emitter,
        words,
        anchors,
        (
            budget,
            local_mask_bank::prepare_reused_page_chunk_bank,
            Some((
                local_mask_bank::patch_frame_shortcut_scratch,
                local_mask_bank::fresh_frame_shortcut_word,
                Some(local_mask_bank::order_shortlist),
                true,
                Some((setup, true)),
            )),
        ),
    )
}

#[cfg(test)]
pub(super) fn initialize_adjacent_target_entry_chunk_seeds(
    emitter: &mut Emitter<'_>,
    words: &Words,
    anchors: &[(TargetSlot, u32)],
    budget: SeedPairBudget,
) -> Result<(), BuildError> {
    initialize_adjacent_entry_with_bank::<false, false, 0>(
        emitter,
        words,
        anchors,
        (budget, local_mask_bank::prepare_reused_page_chunk_bank),
    )
}

#[cfg(test)]
pub(super) fn initialize_local_constant_chunk_seeds(
    emitter: &mut Emitter<'_>,
    words: &Words,
    anchors: &[(TargetSlot, u32)],
    budget: SeedPairBudget,
) -> Result<(), BuildError> {
    initialize_adjacent_entry_with_bank::<false, false, 0>(
        emitter,
        words,
        anchors,
        (budget, local_mask_bank::prepare_local_constant_chunk_bank),
    )
}

#[cfg(test)]
pub(super) fn initialize_combined_uniform_chunk_seeds(
    emitter: &mut Emitter<'_>,
    words: &Words,
    anchors: &[(TargetSlot, u32)],
    budget: SeedPairBudget,
) -> Result<(), BuildError> {
    initialize_adjacent_entry_with_bank::<true, false, 0>(
        emitter,
        words,
        anchors,
        (budget, local_mask_bank::prepare_local_constant_chunk_bank),
    )
}

#[cfg(test)]
pub(super) fn initialize_local_seed_entry_chunk_seeds(
    emitter: &mut Emitter<'_>,
    words: &Words,
    anchors: &[(TargetSlot, u32)],
    budget: SeedPairBudget,
) -> Result<(), BuildError> {
    initialize_adjacent_entry_with_bank::<true, true, 0>(
        emitter,
        words,
        anchors,
        (budget, local_mask_bank::prepare_local_constant_chunk_bank),
    )
}

#[cfg(test)]
pub(super) fn initialize_shifted_alignment_chunk_seeds(
    emitter: &mut Emitter<'_>,
    words: &Words,
    anchors: &[(TargetSlot, u32)],
    budget: SeedPairBudget,
) -> Result<(), BuildError> {
    initialize_adjacent_entry_with_bank::<true, true, 1>(
        emitter,
        words,
        anchors,
        (budget, local_mask_bank::prepare_local_constant_chunk_bank),
    )
}

#[cfg(test)]
pub(super) fn initialize_variable_group_chunk_seeds(
    emitter: &mut Emitter<'_>,
    words: &Words,
    anchors: &[(TargetSlot, u32)],
    budget: SeedPairBudget,
) -> Result<(), BuildError> {
    initialize_adjacent_entry_with_bank::<true, true, 2>(
        emitter,
        words,
        anchors,
        (budget, local_mask_bank::prepare_local_constant_chunk_bank),
    )
}

#[cfg(test)]
pub(super) fn initialize_transformed_variable_chunk_seeds(
    emitter: &mut Emitter<'_>,
    words: &Words,
    anchors: &[(TargetSlot, u32)],
    budget: SeedPairBudget,
) -> Result<(), BuildError> {
    initialize_adjacent_entry_with_bank::<true, true, 3>(
        emitter,
        words,
        anchors,
        (budget, local_mask_bank::prepare_local_constant_chunk_bank),
    )
}

#[cfg(test)]
pub(super) fn initialize_frontier_chunk_seeds(
    emitter: &mut Emitter<'_>,
    words: &Words,
    anchors: &[(TargetSlot, u32)],
    budget: SeedPairBudget,
) -> Result<(), BuildError> {
    initialize_adjacent_entry_with_bank::<true, true, 4>(
        emitter,
        words,
        anchors,
        (budget, local_mask_bank::prepare_local_constant_chunk_bank),
    )
}

#[cfg(test)]
pub(super) fn initialize_uniform_seed_chunk_seeds(
    emitter: &mut Emitter<'_>,
    words: &Words,
    anchors: &[(TargetSlot, u32)],
    budget: SeedPairBudget,
) -> Result<(), BuildError> {
    initialize_adjacent_entry_with_bank::<true, true, 5>(
        emitter,
        words,
        anchors,
        (budget, local_mask_bank::prepare_local_constant_chunk_bank),
    )
}

#[cfg(test)]
pub(super) fn initialize_reset_shortcut_chunk_seeds(
    emitter: &mut Emitter<'_>,
    words: &Words,
    anchors: &[(TargetSlot, u32)],
    budget: SeedPairBudget,
) -> Result<(), BuildError> {
    initialize_adjacent_entry_with_bank::<true, true, 6>(
        emitter,
        words,
        anchors,
        (budget, local_mask_bank::prepare_local_constant_chunk_bank),
    )
}

#[cfg(test)]
pub(super) fn initialize_ranked_seed_chunk_seeds(
    emitter: &mut Emitter<'_>,
    words: &Words,
    anchors: &[(TargetSlot, u32)],
    budget: SeedPairBudget,
) -> Result<(), BuildError> {
    initialize_adjacent_entry_with_bank::<true, true, 7>(
        emitter,
        words,
        anchors,
        (budget, local_mask_bank::prepare_local_constant_chunk_bank),
    )
}

#[cfg(test)]
pub(super) fn initialize_ranked_slots_chunk_seeds(
    emitter: &mut Emitter<'_>,
    words: &Words,
    anchors: &[(TargetSlot, u32)],
    budget: SeedPairBudget,
) -> Result<(), BuildError> {
    initialize_adjacent_entry_with_bank::<true, true, 8>(
        emitter,
        words,
        anchors,
        (budget, local_mask_bank::prepare_local_constant_chunk_bank),
    )
}

#[cfg(test)]
pub(super) fn initialize_compact_sweep_chunk_seeds(
    emitter: &mut Emitter<'_>,
    words: &Words,
    anchors: &[(TargetSlot, u32)],
    budget: SeedPairBudget,
) -> Result<(), BuildError> {
    initialize_adjacent_entry_with_bank::<true, true, 9>(
        emitter,
        words,
        anchors,
        (budget, local_mask_bank::prepare_local_constant_chunk_bank),
    )
}

#[cfg(test)]
pub(super) fn initialize_parity_frontier_chunk_seeds(
    emitter: &mut Emitter<'_>,
    words: &Words,
    anchors: &[(TargetSlot, u32)],
    budget: SeedPairBudget,
) -> Result<(), BuildError> {
    initialize_adjacent_entry_with_bank::<true, true, 10>(
        emitter,
        words,
        anchors,
        (budget, local_mask_bank::prepare_local_constant_chunk_bank),
    )
}

#[cfg(test)]
pub(super) fn initialize_partial_parity_chunk_seeds(
    emitter: &mut Emitter<'_>,
    words: &Words,
    anchors: &[(TargetSlot, u32)],
    budget: SeedPairBudget,
) -> Result<(), BuildError> {
    initialize_adjacent_entry_with_bank::<true, true, 11>(
        emitter,
        words,
        anchors,
        (budget, local_mask_bank::prepare_local_constant_chunk_bank),
    )
}

#[cfg(test)]
pub(super) fn initialize_uniform_parity_chunk_seeds(
    emitter: &mut Emitter<'_>,
    words: &Words,
    anchors: &[(TargetSlot, u32)],
    budget: SeedPairBudget,
) -> Result<(), BuildError> {
    initialize_adjacent_entry_with_bank::<true, true, 12>(
        emitter,
        words,
        anchors,
        (budget, local_mask_bank::prepare_local_constant_chunk_bank),
    )
}

#[cfg(test)]
pub(super) fn initialize_chained_materialization_chunk_seeds(
    emitter: &mut Emitter<'_>,
    words: &Words,
    anchors: &[(TargetSlot, u32)],
    budget: SeedPairBudget,
) -> Result<(), BuildError> {
    initialize_adjacent_entry_with_bank::<true, true, 13>(
        emitter,
        words,
        anchors,
        (budget, local_mask_bank::prepare_local_constant_chunk_bank),
    )
}

#[cfg(test)]
fn configure_frontier_alignment(scratch: &mut ChunkWord, alignment: u8) {
    scratch.patch = match alignment {
        10 => local_mask_bank::patch_parity_scratch,
        11 => local_mask_bank::patch_partial_parity_scratch,
        12 | 13 => local_mask_bank::patch_uniform_parity_scratch,
        _ => local_mask_bank::patch_frontier_scratch,
    };
    scratch.uniform_seed_loads = match alignment {
        5 => UniformSeedLoads::FixedPoint,
        6 => UniformSeedLoads::FixedPointResetShortcut,
        7 => UniformSeedLoads::FixedPointRanked,
        8..=13 => UniformSeedLoads::FixedPointRankedSlots,
        _ => UniformSeedLoads::Default,
    };
    if alignment >= 9 {
        scratch.cluster_limits = (16, 2);
    }
    scratch.chain_materialization = alignment == 13;
}

#[cfg(test)]
fn initialize_adjacent_entry_with_bank<
    const COMBINED: bool,
    const SEED: bool,
    const ALIGNMENT: u8,
>(
    emitter: &mut Emitter<'_>,
    words: &Words,
    anchors: &[(TargetSlot, u32)],
    (budget, prepare_bank): (SeedPairBudget, ChunkBankBuilder),
) -> Result<(), BuildError> {
    fn setup<const COMBINED: bool, const SEED: bool, const ALIGNMENT: u8>(
        emitter: &mut Emitter<'_>,
        scratch: &mut ChunkWord,
    ) -> Result<(), BuildError> {
        local_mask_bank::initialize_batched_root_mask_roots(emitter, scratch)?;
        scratch.rank_boot_order = Some(local_mask_bank::rank_boot_entries);
        local_mask_bank::initialize_adjacent_return(emitter, scratch)?;
        local_mask_bank::initialize_target_entry(emitter, scratch)?;
        if COMBINED {
            scratch.patch = local_mask_bank::patch_combined_uniform_scratch;
        }
        if SEED {
            local_mask_bank::initialize_seed_entry(emitter, scratch)?;
        }
        match ALIGNMENT {
            0 => (),
            1 => scratch.patch = local_mask_bank::patch_shifted_scratch,
            2 => scratch.patch = local_mask_bank::patch_variable_scratch,
            3 => {
                scratch.patch =
                    local_mask_bank::patch_transformed_variable_scratch;
            },
            4..=13 => configure_frontier_alignment(scratch, ALIGNMENT),
            _ => return Err(LAYOUT),
        }
        Ok(())
    }
    initialize_chunk_seeds_with_bank(
        emitter,
        words,
        anchors,
        (
            budget,
            prepare_bank,
            Some((
                local_mask_bank::patch_frame_shortcut_scratch,
                local_mask_bank::fresh_frame_shortcut_word,
                Some(local_mask_bank::order_shortlist),
                true,
                Some((setup::<COMBINED, SEED, ALIGNMENT>, true)),
            )),
        ),
    )
}

#[cfg(test)]
fn initialize_repeat_chunk_seeds(
    emitter: &mut Emitter<'_>,
    words: &Words,
    anchors: &[(TargetSlot, u32)],
    (budget, setup): (SeedPairBudget, TimedScratchSetup),
) -> Result<(), BuildError> {
    initialize_chunk_seeds_with_bank(
        emitter,
        words,
        anchors,
        (
            budget,
            local_mask_bank::prepare_frame_shortcut_chunk_bank,
            Some((
                local_mask_bank::patch_frame_shortcut_scratch,
                local_mask_bank::fresh_frame_shortcut_word,
                Some(local_mask_bank::order_shortlist),
                true,
                Some(setup),
            )),
        ),
    )
}

#[cfg(test)]
pub(super) const fn shortcut_words() -> [(u32, u32); 2] {
    local_mask_bank::shortcut_words()
}

fn validated_roots(
    emitter: &Emitter<'_>,
    words: &Words,
    anchors: &[(TargetSlot, u32)],
    extra: (u32, u32),
) -> Result<SeedDirectory, BuildError> {
    let mut roots = target_roots(words, anchors, emitter.tape_bounds.limit)?;
    for (address, landing) in HOT_SEED_ROOTS {
        if !address.is_multiple_of(2) {
            roots.push((address, previous(landing)?));
        }
    }
    roots.sort_unstable_by_key(|&(_, value)| value);
    if words
        .keys()
        .any(|address| !(CAPTURE..emitter.tape_bounds.limit).contains(address))
        || words.range(extra.0..=extra.1).next().is_some()
        || words.range(CHUNK_PAGE_BANK..=CHUNK_END).next().is_some()
        || words.range(DIRECTORY_BANK..=DIRECTORY_END).next().is_some()
        || extra.1 >= CHUNK_PAGE_BANK
        || DIRECTORY_END >= emitter.tape_bounds.start
    {
        return Err(LAYOUT);
    }
    Ok(roots)
}

fn initialize_chunk_seeds_with_bank(
    emitter: &mut Emitter<'_>,
    words: &Words,
    anchors: &[(TargetSlot, u32)],
    ((extra, paired_count), prepare_bank, experimental_scratch): ChunkBankPlan,
) -> Result<(), BuildError> {
    let near = [
        (SEED_ANCHOR, previous(SEEDS)?),
        (EXTRA_SEED_ANCHOR, previous(extra.0)?),
        (CHUNK_ANCHOR, previous(CHUNK_PAGE_BANK)?),
        (SEED_DIRECTORY, previous(DIRECTORY_BANK)?),
    ];
    let roots = validated_roots(emitter, words, anchors, extra)?;
    let single_use = single_use_values(words);
    let seed_plan = plan_nonuniform_seeds(
        emitter,
        words,
        (extra, paired_count),
        &single_use,
    )?;
    prepare_bank(emitter, &near)?;
    let mut scratch = initialize_chunk_roots(
        emitter,
        roots,
        experimental_scratch
            .unwrap_or((patch_word, chunk_word, None, false, None)),
    )?;
    initialize_late_seed_roots(emitter, &mut scratch)?;
    let directory = initialize_seed_directory(emitter, extra, &mut scratch)?;
    let mut routing = SeedRouting {
        cluster_limits: scratch.cluster_limits,
        directory: &directory,
        extra,
        late_directory: false,
        #[cfg(test)]
        repeat_cluster: scratch.repeat_cluster,
        #[cfg(test)]
        scratch_entry: scratch.target_entry,
        #[cfg(test)]
        uniform_seed_loads: scratch.uniform_seed_loads,
    };
    let (seed_addresses, seeds) =
        reorder_seed_slots(emitter, seed_plan, &routing, &single_use)?;
    initialize_target_pages(emitter, anchors, &mut scratch)?;
    let direct = initialize_materialization(
        emitter,
        words,
        anchors,
        (
            &seed_addresses,
            &routing,
            seeds,
            &mut scratch,
            experimental_scratch.is_some(),
        ),
    )?;
    initialize_seed_returns(emitter, &seed_addresses, &routing, &mut scratch)?;
    initialize_late_directories(emitter, &mut scratch)?;
    routing.late_directory = true;
    materialize_chunk_words(
        emitter,
        words,
        anchors,
        (&seed_addresses, routing, &direct),
    )
}

// Approximate the walk cost of a patch by the actual mask-page distance
// and the full rotation cycle required for changes above the low chunk.
// The fixed fold weight is a heuristic, not an execution bound: scratch
// synthesis still compares the two emitted candidates at every store.
fn patch_distance(mut before: u32, mut after: u32) -> u32 {
    let mut cost: u32 = if before.div_euclid(27) == after.div_euclid(27) {
        0
    } else {
        30
    };
    for _ in 0..5u32 {
        let pair =
            fast_patch_columns(before.rem_euclid(27), after.rem_euclid(27));
        cost = cost.saturating_add(pair_cost(pair).0);
        before = before.div_euclid(27);
        after = after.div_euclid(27);
    }
    cost
}

fn order_materialization(
    mut remaining: &mut [MaterializationEntry],
    mut current: u32,
) {
    // The order changes only scratch synthesis, never the destinations or
    // their protected reset cells. Numeric ties make it reproducible.
    while let Some((offset, &(_, _, inverse))) = remaining
        .iter()
        .enumerate()
        .min_by_key(|&(_, &(address, value, inverse))| {
            (patch_distance(current, inverse), value, address)
        })
    {
        remaining.swap(0, offset);
        current = inverse;
        let Some((_, rest)) = remaining.split_first_mut() else {
            break;
        };
        remaining = rest;
    }
}

// Before installing late seed returns, every shared seed slot is odd
// and each adjacent even word remains an untouched frame reset.
fn normalize_shared_seeds(
    emitter: &mut Emitter<'_>,
    seeds: &[(u32, u32)],
    routing: &SeedRouting<'_>,
) -> Result<BTreeSet<u32>, BuildError> {
    if seeds.iter().any(|&(address, _)| {
        address.is_multiple_of(2)
            || !((SEEDS..7_174_970).contains(&address)
                || (routing.extra.0..routing.extra.1).contains(&address))
    }) {
        return Err(LAYOUT);
    }
    let mut pending = seeds
        .iter()
        .filter_map(|&(address, value)| {
            needs_normalization(
                address,
                profile_crazy(ALL_ONES, value, 15),
                value,
            )
            .then_some(address)
        })
        .collect::<Vec<_>>();
    pending.sort_unstable();
    let normalized = pending.iter().copied().collect();
    while !pending.is_empty() {
        pending = normalize_shared_sweep(emitter, &pending, routing)?;
    }
    Ok(normalized)
}

fn normalize_shared_sweep(
    emitter: &mut Emitter<'_>,
    pending: &[u32],
    routing: &SeedRouting<'_>,
) -> Result<Vec<u32>, BuildError> {
    let mut next = Vec::new();
    for cluster in
        pending.chunk_by(|&left, &right| right.saturating_sub(left) <= 64)
    {
        fast_rotate(emitter, NEAR_ZERO)?;
        go_seed(emitter, *cluster.first().ok_or(LAYOUT)?, routing)?;
        for (index, &address) in cluster.iter().enumerate() {
            emitter.walk(address)?;
            let _: u32 = emitter.linear(LinearOpcode::CrazyData)?;
            if !index.is_multiple_of(2) {
                next.push(address);
            }
        }
        after_store(emitter)?;
    }
    Ok(next)
}

fn materialization_entries(
    mut schedule: Vec<(u32, u32)>,
    words: &Words,
    direct: &BTreeSet<u32>,
) -> Vec<MaterializationEntry> {
    schedule.extend(
        words
            .iter()
            .filter(|(address, _)| direct.contains(address))
            .map(|(&address, &value)| (address, value)),
    );
    schedule
        .into_iter()
        .map(|(address, value)| {
            (address, value, profile_crazy(ALL_ONES, value, 15))
        })
        .collect()
}

fn direct_targets(
    words: &Words,
    seed_addresses: &ChunkSeedMap,
) -> BTreeSet<u32> {
    words
        .iter()
        .filter_map(|(&address, value)| {
            matches!(seed_addresses.get(value), Some(ChunkSeedAccess::Direct))
                .then_some(address)
        })
        .collect()
}

fn initialize_materialization(
    emitter: &mut Emitter<'_>,
    words: &Words,
    anchors: &[(TargetSlot, u32)],
    (seed_addresses, routing, seeds, scratch, batch): InitialMaterialization<
        '_,
        '_,
    >,
) -> Result<BTreeSet<u32>, BuildError> {
    let protected = words.keys().copied().collect::<BTreeSet<_>>();
    let direct = direct_targets(words, seed_addresses);
    let mut normalized = if batch {
        normalize_direct_targets(
            emitter,
            words,
            anchors,
            (&direct, &protected, routing.extra),
        )?
    } else {
        BTreeSet::new()
    };
    if scratch.batch_shared {
        normalized.extend(normalize_shared_seeds(emitter, &seeds, routing)?);
    }
    let mut entries = materialization_entries(seeds, words, &direct);
    scratch.order_entries(&mut entries, emitter)?;
    #[cfg(test)]
    if scratch.chain_materialization {
        let placement = ChainedPlacement {
            anchors,
            direct: &direct,
            normalized: &normalized,
            protected: &protected,
            routing,
        };
        materialize_chained(emitter, scratch, &placement, entries)?;
        return Ok(direct);
    }
    for (address, value, inverse) in entries {
        if direct.contains(&address) {
            let reset = target_reset(
                address,
                &protected,
                routing.extra,
                emitter.tape_bounds.limit,
            )?;
            if needs_normalization(address, inverse, value)
                && !normalized.contains(&address)
            {
                fast_rotate(emitter, NEAR_ZERO)?;
                fast_store(emitter, address, anchors, (reset, false))?;
            }
            scratch.synthesize(emitter, inverse)?;
            #[cfg(test)]
            scratch.enter_target_directory(emitter, TARGET_RETURN)?;
            fast_store(emitter, address, anchors, (reset, false))?;
        } else {
            if needs_normalization(address, inverse, value)
                && !normalized.contains(&address)
            {
                fast_rotate(emitter, NEAR_ZERO)?;
                store_seed(emitter, address, routing)?;
            }
            scratch.synthesize(emitter, inverse)?;
            store_seed(emitter, address, routing)?;
        }
    }
    Ok(direct)
}

// Test-only alternative: every successful store leaves its final word in A.
// Chain another exact store when that word is already a suitable inverse,
// without changing the separate scratch word used by later synthesis.
#[cfg(test)]
struct ChainedPlacement<'placement> {
    anchors: &'placement [(TargetSlot, u32)],
    direct: &'placement BTreeSet<u32>,
    normalized: &'placement BTreeSet<u32>,
    protected: &'placement BTreeSet<u32>,
    routing: &'placement SeedRouting<'placement>,
}

#[cfg(test)]
impl ChainedPlacement<'_> {
    fn before(&self, address: u32) -> u32 {
        if self.normalized.contains(&address) {
            ALL_ONES
        } else if address.is_multiple_of(2) {
            7_174_416
        } else {
            37
        }
    }

    fn store(
        &self,
        emitter: &mut Emitter<'_>,
        scratch: &ChunkWord,
        address: u32,
    ) -> Result<(), BuildError> {
        if self.direct.contains(&address) {
            let reset = target_reset(
                address,
                self.protected,
                self.routing.extra,
                emitter.tape_bounds.limit,
            )?;
            scratch.enter_target_directory(emitter, TARGET_RETURN)?;
            fast_store(emitter, address, self.anchors, (reset, false))
        } else {
            store_seed(emitter, address, self.routing)
        }
    }
}

#[cfg(test)]
fn materialize_chained(
    emitter: &mut Emitter<'_>,
    scratch: &mut ChunkWord,
    placement: &ChainedPlacement<'_>,
    mut entries: Vec<MaterializationEntry>,
) -> Result<(), BuildError> {
    let mut accumulator = None;
    while !entries.is_empty() {
        let next = accumulator.and_then(|acc| {
            entries.iter().position(|&(address, value, _)| {
                profile_crazy(placement.before(address), acc, 15) == value
            })
        });
        let (address, value, inverse) = entries.remove(next.unwrap_or(0));
        if next.is_none() {
            if profile_crazy(placement.before(address), inverse, 15) != value {
                fast_rotate(emitter, NEAR_ZERO)?;
                placement.store(emitter, scratch, address)?;
            }
            scratch.synthesize(emitter, inverse)?;
        }
        placement.store(emitter, scratch, address)?;
        accumulator = Some(value);
    }
    Ok(())
}

// Direct targets have no shared inverse seed and are initialized before
// the late return directory. Normalize their dense groups while every
// proposed target is protected from use as a reset cell.
fn normalize_direct_targets(
    emitter: &mut Emitter<'_>,
    words: &Words,
    anchors: &[(TargetSlot, u32)],
    (direct, protected, extra): DirectProtection<'_>,
) -> Result<BTreeSet<u32>, BuildError> {
    let mut pending = direct
        .iter()
        .copied()
        .filter(|address| {
            words.get(address).is_some_and(|&value| {
                needs_normalization(
                    *address,
                    profile_crazy(ALL_ONES, value, 15),
                    value,
                )
            })
        })
        .collect::<Vec<_>>();
    let mut normalized = BTreeSet::new();
    for _ in 0..5u32 {
        pending = normalize_target_sweep(
            emitter,
            anchors,
            ((protected, extra, false), (64, 3)),
            (&pending, &mut normalized),
        )?;
    }
    // A sweep can leave the last zeroed cells behind. Restore those
    // cells to all ones before any single-store materialization.
    for address in pending {
        fast_rotate(emitter, NEAR_ZERO)?;
        let reset =
            target_reset(address, protected, extra, emitter.tape_bounds.limit)?;
        fast_store(emitter, address, anchors, (reset, false))?;
        let _inserted = normalized.insert(address);
    }
    Ok(normalized)
}

fn needs_normalization(address: u32, inverse: u32, value: u32) -> bool {
    let virgin = if address.is_multiple_of(2) {
        7_174_416
    } else {
        37
    };
    profile_crazy(virgin, inverse, 15) != value
}

// Nearby targets can share one zero reload and one anchor route.
// Virgin words contain only zero/one trits, so alternating crazy stores
// leave every other target normalized. The other targets become zero and
// can participate in another sweep before their ordinary normalization.
// Reserve an even cell after three consecutive protected cells. The
// forward shared commit order can reuse reserved cells until their own
// initialization; never jump through a pre-touched even target.
fn normalize_target_clusters(
    emitter: &mut Emitter<'_>,
    words: &Words,
    anchors: &[(TargetSlot, u32)],
    (protection, limits): ClusterSchedule<'_>,
) -> Result<ClusterPlan, BuildError> {
    let mut candidates = words
        .iter()
        .filter_map(|(&address, &value)| {
            (!protection.0.contains(&address)
                && needs_normalization(
                    address,
                    profile_crazy(ALL_ONES, value, 15),
                    value,
                ))
            .then_some(address)
        })
        .collect::<Vec<_>>();
    let mut protected = protection.0.clone();
    // Select only even targets with a nearby unprotected predecessor.
    // Include direct targets and every selected even candidate in the
    // protection set, even if a short cluster is ultimately skipped.
    candidates.retain(|&address| {
        if !address.is_multiple_of(2) {
            return true;
        }
        if [2u32, 4, 6].into_iter().all(|distance| {
            protected.contains(&address.saturating_sub(distance))
        }) {
            return false;
        }
        let _added = protected.insert(address);
        true
    });
    let mut normalized = BTreeSet::new();
    for _ in 0..5u32 {
        candidates = normalize_target_sweep(
            emitter,
            anchors,
            ((&protected, protection.1, protection.2), limits),
            (&candidates, &mut normalized),
        )?;
    }
    Ok((normalized, protected))
}

fn normalize_target_sweep(
    emitter: &mut Emitter<'_>,
    anchors: &[(TargetSlot, u32)],
    ((protected, extra, late), (gap, minimum)): ClusterSchedule<'_>,
    (candidates, normalized): ClusterSweep<'_>,
) -> Result<Vec<u32>, BuildError> {
    let mut zeroed = Vec::new();
    for cluster in
        candidates.chunk_by(|&left, &right| right.saturating_sub(left) <= gap)
    {
        if cluster.len() < minimum {
            continue;
        }
        let first = *cluster.first().ok_or(LAYOUT)?;
        let last = *cluster.last().ok_or(LAYOUT)?;
        fast_rotate(emitter, NEAR_ZERO)?;
        go_target_in_phase(emitter, first, anchors, late)?;
        for (index, &address) in cluster.iter().enumerate() {
            emitter.walk(address)?;
            let _: u32 = emitter.linear(LinearOpcode::CrazyData)?;
            if index.is_multiple_of(2) {
                let _inserted = normalized.insert(address);
            } else {
                zeroed.push(address);
            }
        }
        let reset =
            target_reset(last, protected, extra, emitter.tape_bounds.limit)?;
        emitter.walk(reset)?;
    }
    Ok(zeroed)
}

fn materialize_chunk_words(
    emitter: &mut Emitter<'_>,
    words: &Words,
    anchors: &[(TargetSlot, u32)],
    (seed_addresses, routing, direct): ChunkMaterialization<'_>,
) -> Result<(), BuildError> {
    #[cfg(test)]
    if let Some(cluster) = routing.repeat_cluster {
        let mut completed = direct.clone();
        local_mask_bank::materialize_repeated_words(
            emitter,
            words,
            anchors,
            ((seed_addresses, &routing, &mut completed), cluster),
        )?;
        return materialize_ordered_words(
            emitter,
            words,
            anchors,
            (seed_addresses, routing, &completed),
        );
    }
    materialize_ordered_words(
        emitter,
        words,
        anchors,
        (seed_addresses, routing, direct),
    )
}

fn materialize_ordered_words(
    emitter: &mut Emitter<'_>,
    words: &Words,
    anchors: &[(TargetSlot, u32)],
    (seed_addresses, routing, direct): ChunkMaterialization<'_>,
) -> Result<(), BuildError> {
    let limits = routing.cluster_limits;
    let (pre_normalized, protected) = normalize_target_clusters(
        emitter,
        words,
        anchors,
        ((direct, routing.extra, true), limits),
    )?;
    // The preceding cluster sweep need not leave a known accumulator.
    // Each subsequent normalization or final store establishes it again.
    let mut accumulator = None;
    for (&address, &value) in words {
        if !(CAPTURE..emitter.tape_bounds.limit).contains(&address) {
            return Err(LAYOUT);
        }
        if direct.contains(&address) {
            continue;
        }
        let reset = target_reset(
            address,
            &protected,
            routing.extra,
            emitter.tape_bounds.limit,
        )?;
        let inverse = profile_crazy(ALL_ONES, value, 15);
        let normalized = needs_normalization(address, inverse, value)
            && !pre_normalized.contains(&address);
        if normalized {
            fast_rotate(emitter, NEAR_ZERO)?;
            fast_store(emitter, address, anchors, (reset, true))?;
            accumulator = Some(ALL_ONES);
        }
        if accumulator != Some(inverse) {
            let constant = match inverse {
                0 => Some(NEAR_ZERO),
                ALL_ONES => Some(NEAR_ONES),
                ALL_TWOS => Some(NEAR_TWOS),
                _ => None,
            };
            if let Some(operand) = constant {
                fast_rotate(emitter, operand)?;
            } else {
                let seed = *seed_addresses.get(&value).ok_or(LAYOUT)?;
                fast_load(emitter, seed, (inverse, accumulator), &routing)?;
            }
        }
        fast_store(emitter, address, anchors, (reset, true))?;
        accumulator = Some(value);
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../../../tests/compiler/recurrent_chunk_patch.rs"]
mod tests;

#[cfg(test)]
#[path = "../../../../tests/compiler/recurrent_local_mask_bank.rs"]
mod local_mask_bank;
