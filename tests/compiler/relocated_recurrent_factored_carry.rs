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
//   - Experimental physical factorization of high checksum and carry.
// - Must-Not:
//   - Change the canonical checksum guest or authorize publication.
// - Allows:
//   - Inputs: current profile and bounded binary streams.
//   - Outputs: actual physical layout and independently checked execution.
//   - Side effects: isolated VM execution.
// - Split-When:
//   - An independently admitted compact layout replaces this trial.
// - Merge-When:
//   - Canonical physical checksum uses the same factorization.

use std::collections::{BTreeMap, BTreeSet};

use malbolge::{ProfileMachine, RunOutcome, Termination, current_profile};

use super::super::super::super::canonical_noop_cell;
use super::super::super::{Emitter, LinearOpcode, emit_pair};
use super::super::{
    INPUT, immutable_seed_prefix,
    relocated_recurrent_chunk_bootstrap as chunk_bootstrap,
};
use super::{
    ALL_ONES, ALL_TWOS, AccessBlock, BOUNDS, BYTE, BYTE_ROUTE,
    BYTE_ROUTE_POINTER, Blocks, BuildError, CAPTURE, CONSTANTS, EOF,
    EOF_HIGH_CONSTANT, EOF_LOW_CONSTANT, EOF_SCRATCH, HIGH, HIGH_TABLE,
    INITIAL, LAYOUT, LOAD_RAW, LOOKUP_CONSTANTS, LOOP_RETURN, LOW, LOW_SEEDS,
    MAIN_ROUTE, Mod4Blocks, OUTPUT_HIGH_WORDS, OUTPUT_LOW_ACCUMULATORS,
    POINTERS, ProfileDescriptor, RAW_RESTORE, RAW_SEEDS, RECOVER_RAW,
    RESET_CONSTANTS, Route, SCRATCH, STATES, Words, bootstrap, carry_selector,
    code, crazy, data_words, go_target, high_update, insert, inverse_rotation,
    low_update, plus, previous, route_anchors_bounded, seed_address, terminal,
    times,
};

const CODE_BASE: u32 = 758_856;
const TERMINAL: u32 = 768_856;
const SOURCE_CELLS: usize = 768_982;
const CAPTURE_MASK: u32 = 7_200_697;
const CAPTURE_TABLES: [u32; 2] = [7_200_333, 7_202_520];
const CARRY_LOOKUP_CONSTANT: u32 = 7_180_932;
const UNWRAPPED_SEEDS: u32 = 7_243_700;
const CARRY_ROW: u32 = 243;
const LOW_NINE: u32 = 19_683;
const BIT_NIBBLE: u32 = 40;
const DIRECT_COMMIT_SEEDS: u32 = 7_244_000;
const LOW_BINARY_TABLE: u32 = 7_269_588;
const LOW_RESULT_SEEDS: u32 = 7_243_400;
const LOW_COMMIT_CONSTANT: u32 = 7_180_940;
const ANCHOR_CAPACITY: usize = 164;
const SEED_PAIR_CAPACITY: usize = 60;
const BOOT_STEPS: usize = 529_961;
const BATCH_BOOT_STEPS: usize = 517_555;
const BYTE_STEPS: usize = 2_620;
const EOF_STEPS: usize = 134;
const PLANNED_WORDS: usize = 3_444;
const NONUNIFORM_VALUES: usize = 554;

type ClassifierRoute = (u32, [u32; 6]);
type CompactAccess<'blocks> = (
    &'blocks Mod4Blocks,
    &'blocks [AccessBlock; 4],
    &'blocks [AccessBlock; 2],
);

struct Candidate {
    boot_steps: usize,
    classifier_words: [u32; 6],
    fold: u32,
    input_site: u32,
    rotate: u32,
    source: Vec<u8>,
    words: Words,
}

fn binary_trits(mut value: u32) -> Result<u32, BuildError> {
    let mut result = 0u32;
    for position in 0..4u32 {
        result = plus(result, times(value & 1, 3u32.pow(position))?)?;
        value >>= 1u32;
    }
    if value != 0 {
        return Err(LAYOUT);
    }
    Ok(result)
}

fn direct_high_mask(state: u32) -> Result<u32, BuildError> {
    // All other digits are one. State bits become zero or two in
    // trits 5..8 so folding against all-twos gives binary trits.
    plus(
        ALL_ONES
            .checked_sub(times(BIT_NIBBLE, CARRY_ROW)?)
            .ok_or(LAYOUT)?,
        times(times(2, binary_trits(state)?)?, CARRY_ROW)?,
    )
}

fn direct_raw_selector(
    profile: &ProfileDescriptor,
    raw: u32,
    parity: u32,
) -> Result<u32, BuildError> {
    let low = plus(binary_trits(raw)?, times(parity, 81)?)?;
    plus(
        crazy(profile, ALL_ONES, plus(HIGH_TABLE, low)?),
        times(BIT_NIBBLE, CARRY_ROW)?,
    )
}

fn direct_high_index(
    state: u32,
    raw: u32,
    parity: u32,
) -> Result<u32, BuildError> {
    plus(
        plus(HIGH_TABLE, times(binary_trits(state)?, CARRY_ROW)?)?,
        plus(binary_trits(raw)?, times(parity, 81)?)?,
    )
}

fn direct_carry_index(state: u32, carry: u32) -> Result<u32, BuildError> {
    let offset = match carry {
        0 => 0,
        1 => 162,
        2 => 81,
        _ => return Err(LAYOUT),
    };
    // The dirty carry pointer's state-bit trits are one, so the final
    // crazy fold can set each of them to zero or two. Its prefix is
    // disjoint from the raw high table and its terminal records.
    let base =
        plus(plus(HIGH_TABLE, LOW_NINE)?, times(BIT_NIBBLE, CARRY_ROW)?)?;
    plus(base, plus(times(binary_trits(state)?, 2)?, offset)?)
}

fn direct_intermediate(
    profile: &ProfileDescriptor,
    state: u32,
) -> Result<u32, BuildError> {
    // All nine low digits of the old high selector are binary. One
    // selected seed can force each of them to zero or one independent
    // of the old high and raw nibbles. The next carry selector sets
    // the four state-bit trits to one while retaining the interim bits.
    let prefix = crazy(profile, plus(HIGH_TABLE, LOW_NINE)?, ALL_TWOS);
    let mask = plus(plus(prefix, binary_trits(state)?)?, 81)?;
    let upper = inverse_crazy(
        HIGH_TABLE,
        mask.checked_sub(mask.rem_euclid(LOW_NINE)).ok_or(LAYOUT)?,
    )?;
    let low = (LOW_NINE - 1)
        .div_euclid(2)
        .checked_sub(mask.rem_euclid(LOW_NINE))
        .ok_or(LAYOUT)?;
    plus(
        upper
            .checked_sub(upper.rem_euclid(LOW_NINE))
            .ok_or(LAYOUT)?,
        low,
    )
}

fn inverse_crazy(mut data: u32, mut output: u32) -> Result<u32, BuildError> {
    const TABLE: [[u32; 3]; 3] = [[1, 0, 0], [1, 0, 2], [2, 2, 1]];
    let mut value = 0u32;
    for index in 0..15u32 {
        let row = TABLE
            .get(usize::try_from(data.rem_euclid(3)).map_err(|_error| LAYOUT)?)
            .ok_or(LAYOUT)?;
        let desired = output.rem_euclid(3);
        let column = row
            .iter()
            .position(|digit| *digit == desired)
            .ok_or(LAYOUT)?;
        value = plus(
            value,
            times(
                u32::try_from(column).map_err(|_error| LAYOUT)?,
                3u32.pow(index),
            )?,
        )?;
        data = data.div_euclid(3);
        output = output.div_euclid(3);
    }
    Ok(value)
}

fn direct_low_mask(state: u32) -> Result<u32, BuildError> {
    // The low/raw trits are fixed zero. In the fixed prefix, zero
    // remains zero; nonzero dirty trits can both be forced to two and
    // then mapped to one by the final all-two fold.
    let mut prefix = 0u32;
    for digit in 8..15u32 {
        let place = 3u32.pow(digit);
        if LOW_BINARY_TABLE.div_euclid(place).rem_euclid(3) != 0 {
            prefix = plus(prefix, place)?;
        }
    }
    plus(prefix, times(times(2, binary_trits(state)?)?, 81)?)
}

fn direct_low_selector(raw: u32) -> Result<u32, BuildError> {
    let value =
        inverse_crazy(direct_low_mask(0)?, plus(LOW_BINARY_TABLE, raw)?)?;
    // At the four variable state trits, two distinguishes zero from two.
    plus(value, times(BIT_NIBBLE, 81)?)
}

fn direct_low_index(state: u32, raw: u32) -> Result<u32, BuildError> {
    plus(
        plus(LOW_BINARY_TABLE, times(binary_trits(state)?, 81)?)?,
        raw,
    )
}

fn direct_low_seed(
    profile: &ProfileDescriptor,
    state: u32,
) -> Result<u32, BuildError> {
    let intermediate = crazy(profile, direct_low_mask(0)?, ALL_TWOS);
    let upper = inverse_crazy(LOW_BINARY_TABLE, intermediate)?;
    plus(
        upper.checked_sub(upper.rem_euclid(6_561)).ok_or(LAYOUT)?,
        plus(
            BIT_NIBBLE,
            times(
                BIT_NIBBLE.checked_sub(binary_trits(state)?).ok_or(LAYOUT)?,
                81,
            )?,
        )?,
    )
}

fn compact_lookup_record(
    profile: &ProfileDescriptor,
    words: &mut Words,
    (address, value, continuation): (u32, u32, u32),
    loader: &AccessBlock,
) -> Result<(), BuildError> {
    let prefix = immutable_seed_prefix(value, profile.word_trits())?;
    for (offset, word) in [
        (0, previous(loader.start)?),
        (1, prefix),
        (2, value),
        (3, continuation),
    ] {
        insert(words, plus(address, offset)?, word)?;
    }
    Ok(())
}

fn prepare_lookup_return(
    route: &mut Route<'_>,
    block: &AccessBlock,
    loader: &AccessBlock,
) -> Result<(), BuildError> {
    route.prepare(loader, false)?;
    route.prepare(block, false)
}

fn low_record(update: u32) -> Result<u32, BuildError> {
    plus(LOW_SEEDS, times(5, update)?)
}

fn paired_index_entry(
    route: &mut Route<'_>,
    block: &AccessBlock,
    pointer: u32,
) -> Result<(), BuildError> {
    let relocate = code(CODE_BASE, 24, 64)?;
    insert(route.words, route.cursor, previous(relocate)?)?;
    route.cursor = plus(route.cursor, 1)?;
    insert(
        route.words,
        route.cursor,
        pointer.checked_sub(3).ok_or(LAYOUT)?,
    )?;
    route.cursor = plus(route.cursor, 1)?;
    insert(route.words, pointer.checked_sub(2).ok_or(LAYOUT)?, relocate)?;
    insert(route.words, previous(pointer)?, previous(block.start)?)
}

fn call_paired_return(
    route: &mut Route<'_>,
    block: &AccessBlock,
    operand: u32,
) -> Result<(), BuildError> {
    let relocate = code(CODE_BASE, 24, 64)?;
    route.enter_ready(block, operand)?;
    let tail = plus(operand, plus(block.after, 1)?)?;
    insert(route.words, tail, previous(relocate)?)?;
    insert(route.words, plus(tail, 1)?, previous(route.cursor)?)?;
    insert(route.words, route.cursor, relocate)?;
    route.cursor = plus(route.cursor, 1)?;
    route.prepare(block, false)
}

fn direct_raw_low_lookup(
    profile: &ProfileDescriptor,
    route: &mut Route<'_>,
    block: &AccessBlock,
    loader: &AccessBlock,
) -> Result<(), BuildError> {
    let [seeds, _] = RAW_SEEDS;
    route.enter_ready(block, CAPTURE)?;
    let continuation = previous(route.cursor)?;
    for value in 0..16u32 {
        compact_lookup_record(
            profile,
            route.words,
            (
                seed_address(seeds, value)?,
                direct_low_selector(binary_trits(value)?)?,
                continuation,
            ),
            loader,
        )?;
    }
    for byte in 0..=255u32 {
        let address = plus(crazy(profile, CAPTURE_MASK, byte), 1)?;
        insert(
            route.words,
            address,
            previous(seed_address(seeds, byte & 15)?)?,
        )?;
    }
    prepare_lookup_return(route, block, loader)
}

fn direct_low_lookup(
    profile: &ProfileDescriptor,
    route: &mut Route<'_>,
    (block, loader): (&AccessBlock, &AccessBlock),
    result: bool,
) -> Result<(), BuildError> {
    if result {
        paired_index_entry(route, block, LOW)?;
    } else {
        route.enter_ready(block, LOW)?;
    }
    let continuation = previous(route.cursor)?;
    if result {
        for nibble in 0..16u32 {
            compact_lookup_record(
                profile,
                route.words,
                (
                    seed_address(LOW_RESULT_SEEDS, nibble)?,
                    direct_low_seed(profile, nibble)?,
                    continuation,
                ),
                loader,
            )?;
        }
    } else {
        for update in 3..=32u32 {
            let seed = low_record(update)?;
            insert(
                route.words,
                seed,
                previous(seed_address(LOW_RESULT_SEEDS, update & 15)?)?,
            )?;
            let selector = carry_selector(update.div_euclid(16))?
                .checked_sub(times(times(2, BIT_NIBBLE)?, CARRY_ROW)?)
                .ok_or(LAYOUT)?;
            compact_lookup_record(
                profile,
                route.words,
                (plus(seed, 1)?, selector, continuation),
                loader,
            )?;
        }
        for state in 0..16u32 {
            for raw in 0..16u32 {
                let update = low_update(state, raw)?;
                let index =
                    plus(direct_low_index(state, binary_trits(raw)?)?, 1)?;
                insert(route.words, index, previous(low_record(update)?)?)?;
            }
        }
    }
    prepare_lookup_return(route, block, loader)
}

fn raw_transform() -> Result<u32, BuildError> {
    let [low, high] = CAPTURE_TABLES;
    let upper = inverse_crazy(low, high)?;
    plus(upper.checked_sub(upper.rem_euclid(729)).ok_or(LAYOUT)?, 728)
}

fn direct_raw_lookup(
    profile: &ProfileDescriptor,
    route: &mut Route<'_>,
    block: &AccessBlock,
    loader: &AccessBlock,
) -> Result<(), BuildError> {
    let [_, seeds] = RAW_SEEDS;
    route.enter_ready(block, CAPTURE)?;
    let continuation = previous(route.cursor)?;
    for value in 0..32u32 {
        compact_lookup_record(
            profile,
            route.words,
            (
                seed_address(seeds, value)?,
                direct_raw_selector(
                    profile,
                    value.div_euclid(2),
                    value.rem_euclid(2),
                )?,
                continuation,
            ),
            loader,
        )?;
    }
    for byte in 0..=255u32 {
        let value = plus(times(byte >> 4u32, 2)?, byte & 1)?;
        let index = crazy(profile, CAPTURE_MASK, byte);
        let address = plus(crazy(profile, index, raw_transform()?), 1)?;
        insert(route.words, address, previous(seed_address(seeds, value)?)?)?;
    }
    prepare_lookup_return(route, block, loader)
}

fn direct_output_table(
    profile: &ProfileDescriptor,
    words: &mut Words,
) -> Result<(), BuildError> {
    for (index, (high, low)) in OUTPUT_HIGH_WORDS
        .into_iter()
        .zip(OUTPUT_LOW_ACCUMULATORS)
        .enumerate()
    {
        let nibble = u32::try_from(index).map_err(|_error| LAYOUT)?;
        let high_address = plus(direct_high_index(nibble, 0, 2)?, 1)?;
        let low_address = plus(direct_low_index(nibble, 6_561)?, 1)?;
        insert(
            words,
            high_address,
            crazy(profile, crazy(profile, ALL_ONES, high), ALL_TWOS),
        )?;
        insert(words, plus(high_address, 1)?, previous(EOF_SCRATCH)?)?;
        insert(words, low_address, crazy(profile, low, ALL_TWOS))?;
        insert(words, plus(low_address, 1)?, previous(EOF_SCRATCH)?)?;
    }
    Ok(())
}

fn unwrapped_lookup(
    profile: &ProfileDescriptor,
    route: &mut Route<'_>,
    block: &AccessBlock,
    loader: &AccessBlock,
) -> Result<(), BuildError> {
    paired_index_entry(route, block, HIGH)?;
    let continuation = previous(route.cursor)?;
    for state in 0..16u32 {
        compact_lookup_record(
            profile,
            route.words,
            (
                seed_address(UNWRAPPED_SEEDS, state)?,
                direct_intermediate(profile, state)?,
                continuation,
            ),
            loader,
        )?;
        for raw in 0..16u32 {
            for parity in 0..2u32 {
                let next = high_update(state, raw, parity, 0)?;
                insert(
                    route.words,
                    plus(direct_high_index(state, raw, parity)?, 1)?,
                    previous(seed_address(UNWRAPPED_SEEDS, next)?)?,
                )?;
            }
        }
    }
    prepare_lookup_return(route, block, loader)
}

fn carried_lookup(
    profile: &ProfileDescriptor,
    route: &mut Route<'_>,
    block: &AccessBlock,
    loader: &AccessBlock,
) -> Result<(), BuildError> {
    paired_index_entry(route, block, HIGH)?;
    let continuation = previous(route.cursor)?;
    let mut records = BTreeMap::new();
    for state in 0..16u32 {
        for carry in 0..3u32 {
            let next = plus(state, carry)? & 15;
            let index = direct_carry_index(state, carry)?;
            let value = inverse_crazy(index, direct_high_mask(next)?)?;
            let count =
                u32::try_from(records.len()).map_err(|_error| LAYOUT)?;
            let seed = *records
                .entry(value)
                .or_insert(seed_address(DIRECT_COMMIT_SEEDS, count)?);
            compact_lookup_record(
                profile,
                route.words,
                (seed, value, continuation),
                loader,
            )?;
            insert(route.words, plus(index, 1)?, previous(seed)?)?;
        }
    }
    prepare_lookup_return(route, block, loader)
}

fn compact_words(profile: &ProfileDescriptor) -> Result<Words, BuildError> {
    let mut words = data_words(profile)?;
    *words.get_mut(&CAPTURE).ok_or(LAYOUT)? = CAPTURE_MASK;
    *words.get_mut(&HIGH).ok_or(LAYOUT)? = direct_high_mask(0)?;
    *words.get_mut(&LOW).ok_or(LAYOUT)? = direct_low_mask(0)?;
    let _old = words.remove(&plus(HIGH, 1)?).ok_or(LAYOUT)?;
    // HIGH+1 becomes the direct byte-route continuation. The EOF
    // terminal jumps straight to the high selector after two no-ops.
    for landing in EOF {
        *words.get_mut(&plus(landing, 1)?).ok_or(LAYOUT)? = previous(TERMINAL)?;
        *words.get_mut(&plus(landing, 3)?).ok_or(LAYOUT)? =
            previous(EOF_HIGH_CONSTANT.checked_sub(2).ok_or(LAYOUT)?)?;
    }
    *words.get_mut(&EOF_HIGH_CONSTANT).ok_or(LAYOUT)? =
        inverse_rotation(direct_raw_selector(profile, 0, 2)?)?;
    *words.get_mut(&EOF_LOW_CONSTANT).ok_or(LAYOUT)? =
        inverse_rotation(direct_low_selector(6_561)?)?;
    insert(&mut words, LOW_COMMIT_CONSTANT, ALL_TWOS)?;
    for address in SCRATCH
        .into_iter()
        .chain(RESET_CONSTANTS.into_iter().take(4))
    {
        let _removed = words.remove(&address).ok_or(LAYOUT)?;
    }
    for address in POINTERS
        .into_iter()
        .chain(RAW_RESTORE.into_iter().flatten())
        .chain(RESET_CONSTANTS.into_iter().skip(4))
        .chain(RECOVER_RAW)
        .chain([LOAD_RAW])
    {
        let _removed = words.remove(&address).ok_or(LAYOUT)?;
    }
    insert(&mut words, CARRY_LOOKUP_CONSTANT, ALL_ONES)?;
    Ok(words)
}

// Immutable uniform rotation operands and immutable crazy seeds
// can live in the route rather than in a separate data frame.
fn paired_constant(
    route: &mut Route<'_>,
    operation: u32,
    address: u32,
) -> Result<(), BuildError> {
    let value = route.words.remove(&address).ok_or(LAYOUT)?;
    paired_value(route, operation, value)
}

fn paired_value(
    route: &mut Route<'_>,
    operation: u32,
    value: u32,
) -> Result<(), BuildError> {
    insert(route.words, route.cursor, previous(operation)?)?;
    insert(route.words, plus(route.cursor, 1)?, value)?;
    insert(route.words, plus(route.cursor, 2)?, operation)?;
    route.cursor = plus(route.cursor, 3)?;
    Ok(())
}

fn paired_finish_byte_route(
    profile: &ProfileDescriptor,
    route: &mut Route<'_>,
    (capture, commit): (&Blocks, &AccessBlock),
    (fold, rotate): (u32, u32),
) -> Result<(), BuildError> {
    let [capture_reset, _, _] = CONSTANTS;
    let [_, second, third] = &capture.reset;
    paired_constant(route, rotate, capture_reset)?;
    route.call_ready(second, CAPTURE)?;
    route.call_ready(third, CAPTURE)?;
    let inverse = crazy(profile, ALL_ONES, CAPTURE_MASK);
    paired_value(
        route,
        fold,
        immutable_seed_prefix(inverse, profile.word_trits())?,
    )?;
    paired_value(route, fold, inverse)?;
    call_paired_return(route, commit, CAPTURE)?;
    route.enter_ready(&capture.branch, LOOP_RETURN)?;
    let [first_table, _] = CAPTURE_TABLES;
    if route.cursor >= first_table {
        return Err(LAYOUT);
    }
    Ok(())
}

fn compact_byte_route(
    profile: &ProfileDescriptor,
    (blocks, lookups, paired): CompactAccess<'_>,
    words: &mut Words,
    (fold, rotate, loader): (u32, u32, &AccessBlock),
) -> Result<(), BuildError> {
    let capture = &blocks.capture;
    let [short, middle] = paired;
    let [raw, carry, unwrapped, low_result] = lookups;
    let [low_first, low_second, third] = &capture.reset;
    let [raw_low_c, carry_c, raw_high_c, high_c, low_c] = LOOKUP_CONSTANTS;
    let mut bridge = Route {
        cursor: plus(BYTE, 1)?,
        words,
    };
    bridge.prepare(&capture.branch, false)?;
    bridge.enter_ready(&capture.branch, BYTE_ROUTE_POINTER)?;
    if bridge.cursor >= BYTE_ROUTE_POINTER {
        return Err(LAYOUT);
    }
    let mut route = Route {
        cursor: BYTE_ROUTE,
        words,
    };
    route.prepare(&capture.branch, false)?;
    paired_constant(&mut route, rotate, raw_low_c)?;
    direct_raw_low_lookup(profile, &mut route, raw, loader)?;
    call_paired_return(&mut route, short, LOW)?;
    paired_constant(&mut route, rotate, raw_high_c)?;
    let transform = raw_transform()?;
    paired_value(
        &mut route,
        fold,
        immutable_seed_prefix(transform, profile.word_trits())?,
    )?;
    paired_value(&mut route, fold, transform)?;
    route.call_ready(low_first, CAPTURE)?;
    paired_value(&mut route, rotate, ALL_ONES)?;
    direct_raw_lookup(profile, &mut route, raw, loader)?;
    route.call_ready(low_first, HIGH)?;
    paired_constant(&mut route, rotate, high_c)?;
    unwrapped_lookup(profile, &mut route, unwrapped, loader)?;
    route.call_ready(&capture.crazy, HIGH)?;
    paired_constant(&mut route, rotate, carry_c)?;
    direct_low_lookup(profile, &mut route, (carry, loader), false)?;
    route.call_ready(low_second, HIGH)?;
    paired_constant(&mut route, rotate, CARRY_LOOKUP_CONSTANT)?;
    carried_lookup(profile, &mut route, unwrapped, loader)?;
    route.call_ready(third, HIGH)?;
    paired_constant(&mut route, rotate, low_c)?;
    direct_low_lookup(profile, &mut route, (low_result, loader), true)?;
    route.call_ready(low_first, LOW)?;
    paired_constant(&mut route, rotate, LOW_COMMIT_CONSTANT)?;
    route.call_ready(low_second, LOW)?;
    paired_finish_byte_route(
        profile,
        &mut route,
        (capture, middle),
        (fold, rotate),
    )
}

// Each fold is entered through the immutable indirect dispatcher.
// A single jump to the dirty F/J cell restores it and returns to
// the same dispatcher with D advanced to the next three-word record.

fn paired_main_route(
    blocks: &Blocks,
    fold: u32,
    words: &mut Words,
) -> Result<ClassifierRoute, BuildError> {
    for address in STATES {
        let _removed = words.remove(&address).ok_or(LAYOUT)?;
    }
    let mut route = Route {
        cursor: MAIN_ROUTE,
        words,
    };
    route.prepare(&blocks.branch, false)?;
    let entry = route.cursor;
    route.call_ready(&blocks.input, INPUT)?;
    route.call_ready(&blocks.crazy, CAPTURE)?;
    let mut classifier_sites = Vec::new();
    for seed in INITIAL {
        insert(route.words, route.cursor, previous(fold)?)?;
        let class = plus(route.cursor, 1)?;
        classifier_sites.push(class);
        insert(route.words, class, seed)?;
        insert(route.words, plus(class, 1)?, fold)?;
        route.cursor = plus(class, 2)?;
    }
    let classifier_words: [u32; 6] =
        classifier_sites.try_into().map_err(|_error| LAYOUT)?;
    let [_, _, _, _, _, class] = classifier_words;
    route.enter_ready(&blocks.branch, class)?;
    if route.cursor >= EOF.into_iter().min().ok_or(LAYOUT)? {
        return Err(LAYOUT);
    }
    Ok((entry, classifier_words))
}

fn compact_lookup_blocks(
    profile: &ProfileDescriptor,
) -> Result<[AccessBlock; 4], BuildError> {
    Ok([
        AccessBlock::indexed_selection(profile, code(CODE_BASE, 11, 0)?, None)?,
        AccessBlock::indexed_selection(
            profile,
            code(CODE_BASE, 13, 0)?,
            Some(false),
        )?,
        AccessBlock::indexed_selection_tail(
            profile,
            code(CODE_BASE, 17, 0)?,
            false,
        )?,
        AccessBlock::indexed_selection_tail(
            profile,
            code(CODE_BASE, 19, 0)?,
            true,
        )?,
    ])
}

fn build_compact(
    profile: &ProfileDescriptor,
    batch_direct: bool,
) -> Result<Candidate, BuildError> {
    let mut emitter = bootstrap(profile, SOURCE_CELLS, BOUNDS)?;
    let blocks = Mod4Blocks::new(profile, CODE_BASE)?;
    let lookups = compact_lookup_blocks(profile)?;
    let mut words = compact_words(profile)?;
    let fold = code(CODE_BASE, 25, 86)?;
    let rotate = code(CODE_BASE, 26, 63)?;
    let loader =
        AccessBlock::immutable_pair_return(profile, code(CODE_BASE, 27, 0)?)?;
    let (entry, classifier_words) =
        paired_main_route(&blocks.capture, fold, &mut words)?;
    let paired = [
        AccessBlock::paired_return(profile, code(CODE_BASE, 21, 0)?, 3)?,
        AccessBlock::paired_return(profile, code(CODE_BASE, 22, 0)?, 4)?,
    ];
    compact_byte_route(
        profile,
        (&blocks, &lookups, &paired),
        &mut words,
        (fold, rotate, &loader),
    )?;
    direct_output_table(profile, &mut words)?;
    let anchors = route_anchors_bounded(profile, &words, ANCHOR_CAPACITY)?;
    let initialize = if batch_direct {
        chunk_bootstrap::initialize_batched_local_chunk_seeds
    } else {
        chunk_bootstrap::initialize_local_chunk_seeds
    };
    initialize(
        &mut emitter,
        &words,
        &anchors,
        ((7_175_601, 7_176_586), SEED_PAIR_CAPACITY),
    )?;
    go_target(&mut emitter, entry, &anchors)?;
    let _: u32 = emitter.append_indirect()?;
    // The initial indirect transfer enters the input envelope. Its
    // first relocation advances to the actual read.
    let boot_steps = emitter.source.len().checked_sub(6).ok_or(LAYOUT)?;
    emit_compact(
        profile,
        &mut emitter,
        (&blocks, &lookups, &paired),
        (fold, rotate, &loader),
    )?;
    Ok(Candidate {
        boot_steps,
        classifier_words,
        fold,
        input_site: blocks.capture.input.operation_site()?,
        rotate,
        source: emitter.finish()?,
        words,
    })
}

fn emit_compact(
    profile: &ProfileDescriptor,
    emitter: &mut Emitter<'_>,
    (blocks, lookups, paired): CompactAccess<'_>,
    (fold, rotate, loader): (u32, u32, &AccessBlock),
) -> Result<(), BuildError> {
    for block in blocks
        .capture
        .ordered()
        .into_iter()
        .chain(lookups)
        .chain(paired)
    {
        block.emit(emitter)?;
    }
    emit_pair(
        emitter,
        code(CODE_BASE, 24, 64)?,
        LinearOpcode::RelocateDataPointer,
    )?;
    emit_pair(emitter, fold, LinearOpcode::CrazyData)?;
    emit_pair(emitter, rotate, LinearOpcode::RotateData)?;
    loader.emit(emitter)?;
    let _sites = terminal(emitter, TERMINAL)?;
    // The high selector needs neither the original carry-zero fold
    // nor its following relocation, but keeps both data increments.
    for offset in [2, 3] {
        let site = usize::try_from(plus(TERMINAL, offset)?)
            .map_err(|_error| LAYOUT)?;
        *emitter.source.get_mut(site).ok_or(LAYOUT)? =
            canonical_noop_cell(profile, site)?;
    }
    Ok(())
}

fn checksum(state: u8, byte: u8) -> u8 {
    if byte.is_multiple_of(2) {
        state.wrapping_add(byte).wrapping_add(3)
    } else {
        (state ^ byte).wrapping_add(3)
    }
}

fn check_boundary(
    vm: &ProfileMachine,
    candidate: &Candidate,
    state: u8,
    consumed: usize,
) -> Result<(), String> {
    let low = direct_low_mask(u32::from(state & 15))
        .map_err(|error| format!("low mask: {error:?}"))?;
    let high = direct_high_mask(u32::from(state >> 4u32))
        .map_err(|error| format!("high mask: {error:?}"))?;
    if vm.registers().code_pointer != candidate.input_site
        || vm.registers().data_pointer != INPUT
        || vm.input_consumed() != consumed
        || !vm.output().is_empty()
    {
        return Err(format!(
            "unexpected input boundary at {consumed}: {:?}",
            vm.registers()
        ));
    }
    for (address, value) in [(LOW, low), (HIGH, high)] {
        let actual =
            vm.memory_word(address).map_err(|error| error.to_string())?;
        if actual != value {
            return Err(format!(
                "state {state} at {consumed}: M{address}={actual} != {value}"
            ));
        }
    }
    let [_, _, _, _, _, class] = candidate.classifier_words;
    let expected_class = if consumed == 0 {
        13_122
    } else {
        BYTE
    };
    for (address, expected) in [
        (CAPTURE, CAPTURE_MASK),
        (candidate.fold, u32::from(b'F')),
        (candidate.rotate, u32::from(b'F')),
        (
            code(CODE_BASE, 24, 64)
                .map_err(|error| format!("relocate: {error:?}"))?,
            u32::from(b'F'),
        ),
        (class, expected_class),
    ] {
        let actual =
            vm.memory_word(address).map_err(|error| error.to_string())?;
        if actual != expected {
            return Err(format!(
                "boundary {consumed}: M{address}={actual}, expected {expected}"
            ));
        }
    }
    let input_cell = vm
        .memory_word(candidate.input_site)
        .map_err(|error| error.to_string())?;
    if malbolge::decode_profile_instruction(input_cell, candidate.input_site)
        != Some(b'/')
    {
        return Err("input cell is not in its active phase".to_owned());
    }
    Ok(())
}

fn check_materialization(
    vm: &ProfileMachine,
    candidate: &Candidate,
    initial: bool,
) -> Result<(), String> {
    for (&address, &expected) in &candidate.words {
        if !initial
            && ([LOW, HIGH].contains(&address)
                || candidate.classifier_words.contains(&address))
        {
            continue;
        }
        let actual =
            vm.memory_word(address).map_err(|error| error.to_string())?;
        if actual != expected {
            return Err(format!("M{address}={actual}, expected {expected}"));
        }
    }
    Ok(())
}

fn build(batch: bool) -> Result<Candidate, String> {
    let candidate = build_compact(current_profile(), batch)
        .map_err(|error| format!("build: {error:?}"))?;
    let distinct = candidate
        .words
        .values()
        .filter(|value| ![&0, &ALL_ONES, &ALL_TWOS].contains(value))
        .collect::<BTreeSet<_>>()
        .len();
    let expected_boot = if batch {
        BATCH_BOOT_STEPS
    } else {
        BOOT_STEPS
    };
    if candidate.boot_steps != expected_boot
        || candidate.source.len() != SOURCE_CELLS
        || candidate.words.len() != PLANNED_WORDS
        || distinct != NONUNIFORM_VALUES
    {
        return Err(format!(
            "candidate geometry {} / {} / {} / {distinct}",
            candidate.boot_steps,
            candidate.source.len(),
            candidate.words.len()
        ));
    }
    Ok(candidate)
}

fn boot(
    candidate: &Candidate,
    input: Vec<u8>,
) -> Result<ProfileMachine, String> {
    let mut vm = ProfileMachine::from_source(
        current_profile(),
        &candidate.source,
        input,
    )
    .map_err(|error| error.to_string())?;
    if vm
        .run(candidate.boot_steps)
        .map_err(|error| error.to_string())?
        != (RunOutcome::BudgetExhausted {
            steps: candidate.boot_steps,
        })
    {
        return Err("bootstrap unexpectedly terminated".to_owned());
    }
    check_boundary(&vm, candidate, 0, 0)?;
    check_materialization(&vm, candidate, true)?;
    Ok(vm)
}

fn halt(
    vm: &mut ProfileMachine,
    state: u8,
    consumed: usize,
) -> Result<(), String> {
    if vm.run(EOF_STEPS).map_err(|error| error.to_string())?
        != (RunOutcome::Terminated {
            reason: Termination::HaltInstruction,
            steps: EOF_STEPS,
        })
        || vm.input_consumed() != consumed
        || vm.output() != [state]
    {
        return Err(format!(
            "terminal result at {consumed}: {:?}",
            vm.output()
        ));
    }
    Ok(())
}

fn run_stream(
    vm: &mut ProfileMachine,
    candidate: &Candidate,
    stream: &[u8],
) -> Result<(), String> {
    let mut state = 0u8;
    for (index, &byte) in stream.iter().enumerate() {
        state = checksum(state, byte);
        if vm.run(BYTE_STEPS).map_err(|error| error.to_string())?
            != (RunOutcome::BudgetExhausted { steps: BYTE_STEPS })
        {
            return Err(format!("byte {index} terminated"));
        }
        check_boundary(vm, candidate, state, index.saturating_add(1))?;
    }
    check_materialization(vm, candidate, false)?;
    halt(vm, state, stream.len())
}

#[test]
fn recurrent_factored_carry_frozen_vectors() -> Result<(), String> {
    let candidate = build(false)?;
    let mut limited = ProfileMachine::from_source(
        current_profile(),
        &candidate.source,
        Vec::new(),
    )
    .map_err(|error| error.to_string())?;
    if limited.run(100_000).map_err(|error| error.to_string())?
        != (RunOutcome::BudgetExhausted { steps: 100_000 })
        || limited.input_consumed() != 0
        || !limited.output().is_empty()
    {
        return Err(
            "candidate changes the publication-budget refusal".to_owned()
        );
    }
    let vectors: [&[u8]; 5] =
        [&[], &[0], &[255], &[1, 0, 128, 254], &[5, 0, 129]];
    for input in vectors {
        let mut vm = boot(&candidate, input.to_vec())?;
        run_stream(&mut vm, &candidate, input)?;
    }
    Ok(())
}

#[test]
fn recurrent_factored_carry_batch_direct_bootstrap() -> Result<(), String> {
    let candidate = build(true)?;
    let vectors: [&[u8]; 5] =
        [&[], &[0], &[255], &[1, 0, 128, 254], &[5, 0, 129]];
    for input in vectors {
        let mut vm = boot(&candidate, input.to_vec())?;
        run_stream(&mut vm, &candidate, input)?;
    }
    if candidate.boot_steps >= BOOT_STEPS {
        return Err(format!("no improvement: {}", candidate.boot_steps));
    }
    Ok(())
}

// Each byte is a permutation of the checksum state. The resulting directed
// multigraph has 256 incoming and outgoing edges at every state. Construct
// one actual input stream that visits each labelled state/byte edge once.
pub(super) fn edge_census() -> Result<Vec<u8>, String> {
    let mut next = [0u16; 256];
    let mut stack = vec![(0u8, None)];
    let mut reversed = Vec::with_capacity(65_536);
    while let Some(&(state, _)) = stack.last() {
        let cursor = next.get_mut(usize::from(state)).ok_or("state index")?;
        if *cursor < 256 {
            let byte =
                u8::try_from(*cursor).map_err(|error| error.to_string())?;
            *cursor = cursor.saturating_add(1);
            stack.push((checksum(state, byte), Some(byte)));
        } else if let Some((_, Some(byte))) = stack.pop() {
            reversed.push(byte);
        }
    }
    reversed.reverse();
    let mut seen = BTreeSet::new();
    let mut state = 0u8;
    for &byte in &reversed {
        if !seen.insert((state, byte)) {
            return Err("duplicate labelled edge".to_owned());
        }
        state = checksum(state, byte);
    }
    if seen.len() != 65_536 || state != 0 {
        return Err(format!("incomplete census: {} / {state}", seen.len()));
    }
    Ok(reversed)
}

#[test]
fn recurrent_factored_carry_all_state_byte_edges() -> Result<(), String> {
    let candidate = build(true)?;
    let stream = edge_census()?;
    let mut vm = boot(&candidate, stream.clone())?;
    run_stream(&mut vm, &candidate, &stream)
}

// Every byte can be reached after one read from zero. With an initial
// zero byte, search for a second read reaching the same byte on the
// other recurrent input phase. Both EOF arms must decode all states.
#[test]
fn recurrent_factored_carry_all_eof_states() -> Result<(), String> {
    let candidate = build(true)?;
    let initial = boot(&candidate, Vec::new())?;
    for state in 0..=255u8 {
        let odd = [state.wrapping_sub(3)];
        let second = (0..=255u8)
            .find(|&byte| checksum(3, byte) == state)
            .ok_or("unreachable even phase")?;
        let even = [0, second];
        for stream in [odd.as_slice(), even.as_slice()] {
            let mut vm = initial
                .fork_with_input(stream.to_vec())
                .map_err(|error| error.to_string())?;
            run_stream(&mut vm, &candidate, stream)?;
            if vm.output() != [state] {
                return Err(format!("EOF state {state}: {:?}", vm.output()));
            }
        }
    }
    Ok(())
}
