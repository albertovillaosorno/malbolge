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
//   - Repeated physical packed-binary addition with a guest counter.
// - Must-Not:
//   - Authorize source publication or replace the canonical guest.
// - Allows:
//   - Inputs: fixed packed operands and current profile.
//   - Outputs: actual recurrent arithmetic and verified branch state.
//   - Side effects: isolated VM execution.
// - Split-When:
//   - Full live-input and EOF integration requires additional routing.
// - Merge-When:
//   - An admitted compact physical checksum replaces this experiment.

#[path = "recurrent_bitplane_input.rs"]
mod live_input;

#[path = "recurrent_bitplane_expanded.rs"]
mod expanded;

use std::array::from_fn;

use malbolge::{
    ProfileMachine, ProfileStepTrace, RunOutcome, Termination, current_profile,
};

use super::super::super::super::{Emitter, TapeBounds, emit_pair};
use super::super::super::{
    immutable_seed_prefix, relocated_recurrent_chunk_bootstrap as chunk,
};
use super::super::{
    ALL_TWOS, AccessBlock, Blocks, LAYOUT, Route, TargetAnchors, code, crazy,
    go_target, inverse_rotation, plus, previous, route_anchors_bounded,
};
use super::{
    ALL_ONES, BuildError, LinearOpcode, Words, bootstrap, insert, packed,
};

const LEFT_WORD: u32 = 7_175_100;
const RIGHT_WORD: u32 = 7_175_120;
const COUNT: u32 = 7_175_140;
const BOUNDS: TapeBounds = TapeBounds {
    limit: 14_348_905,
    start: 7_177_001,
};
const ROUND: u32 = 7_183_000;
const FINISH: u32 = 7_185_000;
const CODE: u32 = 500_000;
const TERMINAL: u32 = 510_000;
const SOURCE_CELLS: usize = 510_106;
const STEP_LIMIT: usize = 12_000;
const ADD_STEPS: usize = 11_309;
const XOR_STEPS: usize = 3_602;
const PLANNED_WORDS: usize = 1_593;
const BOOT_LIMIT: usize = 230_000;
const COUNT_INITIAL: u32 = ALL_TWOS - 59_049;
const XOR_INITIAL: u32 = ALL_TWOS - 27;
const COUNT_FINAL: u32 = ALL_TWOS - 9;
const HIGH_ZERO: u32 = 7_175_199;
const HIGH_ROOT: u32 = 7_175_201;

struct ArithmeticBlocks {
    branch: AccessBlock,
    folds: [AccessBlock; 6],
    pair_fold: u32,
    pair_jump: u32,
    pair_rotate: u32,
    rotate: AccessBlock,
    rotate_count: AccessBlock,
}

struct Candidate {
    boot_steps: usize,
    sites: [u32; 4],
    source: Vec<u8>,
    words: Words,
}

impl ArithmeticBlocks {
    fn constant(
        &self,
        route: &mut Route<'_>,
        value: u32,
    ) -> Result<(), BuildError> {
        self.uniform(route, ALL_ONES)?;
        let prefix =
            immutable_seed_prefix(value, current_profile().word_trits())?;
        paired_value(route, self.pair_fold, prefix)?;
        paired_value(route, self.pair_fold, value)
    }

    fn fold(
        &self,
        route: &mut Route<'_>,
        address: u32,
        slot: usize,
    ) -> Result<(), BuildError> {
        let block = self.folds.get(slot).ok_or(LAYOUT)?;
        route.call_ready(block, address)
    }

    fn new() -> Result<Self, BuildError> {
        Self::new_at(CODE)
    }

    fn new_at(base: u32) -> Result<Self, BuildError> {
        let profile = current_profile();
        let branch = Blocks::new(profile, base)?.branch;
        let mut folds = Vec::new();
        for after in 0..6u32 {
            folds.push(AccessBlock::offset_return(
                profile,
                code(base, plus(10, after)?, 0)?,
                LinearOpcode::CrazyData,
                after,
            )?);
        }
        let fold_blocks = folds.try_into().map_err(|_error| LAYOUT)?;
        Ok(Self {
            branch,
            folds: fold_blocks,
            pair_fold: code(base, 25, 86)?,
            pair_jump: code(base, 27, 64)?,
            pair_rotate: code(base, 26, 63)?,
            rotate: AccessBlock::offset_return(
                profile,
                code(base, 16, 0)?,
                LinearOpcode::RotateData,
                3,
            )?,
            rotate_count: AccessBlock::offset_return(
                profile,
                code(base, 17, 0)?,
                LinearOpcode::RotateData,
                0,
            )?,
        })
    }

    fn uniform(
        &self,
        route: &mut Route<'_>,
        value: u32,
    ) -> Result<(), BuildError> {
        paired_value(route, self.pair_rotate, value)
    }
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

fn select_target(
    blocks: &ArithmeticBlocks,
    words: &mut Words,
    landing: u32,
    destination: u32,
) -> Result<(), BuildError> {
    insert(words, landing, previous(blocks.pair_jump)?)?;
    insert(words, plus(landing, 1)?, previous(destination)?)?;
    insert(words, destination, blocks.pair_jump)
}

fn round_route(
    blocks: &ArithmeticBlocks,
    words: &mut Words,
) -> Result<u32, BuildError> {
    // Every rotated counter word is itself a physical branch pointer.
    // A single one in an all-two word moves from trit 10 to trit 2.
    // All eight landing pairs are disjoint and below the profile limit.
    for digit in 2..10u32 {
        let landing =
            plus(ALL_TWOS.checked_sub(3u32.pow(digit)).ok_or(LAYOUT)?, 1)?;
        select_target(
            blocks,
            words,
            landing,
            if digit == 2 {
                FINISH
            } else {
                ROUND
            },
        )?;
    }
    let mut route = Route { cursor: ROUND + 1, words };
    route.prepare(&blocks.branch, false)?;
    let entry = route.cursor;
    blocks.uniform(&mut route, ALL_ONES)?;
    blocks.fold(&mut route, RIGHT_WORD, 0)?;
    blocks.fold(&mut route, LEFT_WORD, 0)?;
    blocks.fold(&mut route, RIGHT_WORD, 1)?;
    blocks.uniform(&mut route, 0)?;
    blocks.fold(&mut route, RIGHT_WORD, 2)?;
    route.call_ready(&blocks.rotate, RIGHT_WORD)?;
    // The native rotation advances the carry and the direct branch
    // pointer independently. No mask or mutable classifier is needed.
    route.call_ready(&blocks.rotate_count, COUNT)?;
    route.enter_ready(&blocks.branch, COUNT)?;
    if route.cursor >= FINISH {
        return Err(LAYOUT);
    }
    Ok(entry)
}

fn finish_body(
    blocks: &ArithmeticBlocks,
    words: &mut Words,
) -> Result<u32, BuildError> {
    let mut route = Route {
        cursor: FINISH + 1,
        words,
    };
    // AND LEFT_WORD with the active bit mask and clear the carry word.
    blocks.constant(&mut route, packed(u8::MAX))?;
    blocks.fold(&mut route, LEFT_WORD, 1)?;
    blocks.uniform(&mut route, ALL_TWOS)?;
    blocks.fold(&mut route, LEFT_WORD, 2)?;
    blocks.uniform(&mut route, 0)?;
    blocks.fold(&mut route, LEFT_WORD, 3)?;
    blocks.uniform(&mut route, ALL_ONES)?;
    blocks.fold(&mut route, RIGHT_WORD, 4)?;
    blocks.fold(&mut route, RIGHT_WORD, 5)?;
    Ok(route.cursor)
}

fn finish_route(
    blocks: &ArithmeticBlocks,
    words: &mut Words,
) -> Result<(), BuildError> {
    let cursor = finish_body(blocks, words)?;
    insert(words, cursor, previous(TERMINAL)?)
}

// The existing chunk bank owns only the low target region. Materialize
// each far dispatch word through a separately initialized low pointer,
// preserving the far pair's next virgin even reset cell.
fn high_seeds(
    words: &mut Words,
    high: &Words,
    expected: usize,
) -> Result<(), BuildError> {
    if high.len() != expected {
        return Err(LAYOUT);
    }
    insert(words, HIGH_ZERO, 0)?;
    for (index, (&address, &value)) in high.iter().enumerate() {
        let root = plus(
            HIGH_ROOT,
            u32::try_from(index)
                .map_err(|_error| LAYOUT)?
                .checked_mul(4)
                .ok_or(LAYOUT)?,
        )?;
        insert(words, root, previous(address)?)?;
        let inverse = crazy(current_profile(), ALL_ONES, value);
        insert(words, plus(root, 2)?, inverse_rotation(inverse)?)?;
    }
    Ok(())
}

fn materialize_high(
    emitter: &mut Emitter<'_>,
    words: &mut Words,
    high: Words,
    anchors: &TargetAnchors,
) -> Result<(), BuildError> {
    for (index, (address, value)) in high.into_iter().enumerate() {
        let root = plus(
            HIGH_ROOT,
            u32::try_from(index)
                .map_err(|_error| LAYOUT)?
                .checked_mul(4)
                .ok_or(LAYOUT)?,
        )?;
        let reset = if address.is_multiple_of(2) {
            plus(address, 2)?
        } else {
            plus(address, 1)?
        };
        for seed in [HIGH_ZERO, plus(root, 2)?] {
            go_target(emitter, seed, anchors)?;
            let _rotate_site = emitter.linear(LinearOpcode::RotateData)?;
            go_target(emitter, root, anchors)?;
            emitter.jump(address)?;
            let _fold_site = emitter.linear(LinearOpcode::CrazyData)?;
            emitter.walk(reset)?;
        }
        *words.get_mut(&(plus(root, 2)?)).ok_or(LAYOUT)? =
            crazy(current_profile(), ALL_ONES, value);
        insert(words, address, value)?;
    }
    Ok(())
}

fn build(left: u8, right: u8, addition: bool) -> Result<Candidate, String> {
    let profile = current_profile();
    let blocks =
        ArithmeticBlocks::new().map_err(|error| format!("blocks {error:?}"))?;
    let mut emitter = bootstrap(profile, SOURCE_CELLS, BOUNDS)
        .map_err(|error| format!("bootstrap {error:?}"))?;
    let mut words = Words::new();
    for (address, value) in [
        (LEFT_WORD, packed(left)),
        (RIGHT_WORD, packed(right)),
        (
            COUNT,
            if addition {
                COUNT_INITIAL
            } else {
                XOR_INITIAL
            },
        ),
    ] {
        insert(&mut words, address, value)
            .map_err(|error| format!("word {error:?}"))?;
    }
    let entry = round_route(&blocks, &mut words)
        .map_err(|error| format!("round {error:?}"))?;
    finish_route(&blocks, &mut words)
        .map_err(|error| format!("finish route {error:?}"))?;
    let high = words.split_off(&7_300_001);
    high_seeds(&mut words, &high, 16)
        .map_err(|error| format!("high seeds {error:?}"))?;
    let anchors = route_anchors_bounded(profile, &words, 80)
        .map_err(|error| format!("anchors {error:?}"))?;
    chunk::initialize_local_chunk_seeds(
        &mut emitter,
        &words,
        &anchors,
        ((7_175_601, 7_176_586), 32),
    )
    .map_err(|error| format!("init {error:?}"))?;
    materialize_high(&mut emitter, &mut words, high, &anchors)
        .map_err(|error| format!("high targets {error:?}"))?;
    go_target(&mut emitter, entry, &anchors)
        .map_err(|error| format!("target {error:?}"))?;
    let _entry_site = emitter
        .append_indirect()
        .map_err(|error| format!("entry {error:?}"))?;
    // The bootstrap skips seven source cells before executing the entry.
    let boot_steps = emitter.source.len().checked_sub(7).ok_or("prefix")?;
    emit_arithmetic(&blocks, &mut emitter)?;
    let sites = arithmetic_sites(&blocks)?;
    Ok(Candidate {
        boot_steps,
        sites,
        source: emitter
            .finish()
            .map_err(|error| format!("finish {error:?}"))?,
        words,
    })
}

fn emit_arithmetic(
    blocks: &ArithmeticBlocks,
    emitter: &mut Emitter<'_>,
) -> Result<(), String> {
    emit_arithmetic_at(blocks, emitter, TERMINAL)
}

fn emit_arithmetic_at(
    blocks: &ArithmeticBlocks,
    emitter: &mut Emitter<'_>,
    terminal: u32,
) -> Result<(), String> {
    blocks
        .branch
        .emit(emitter)
        .map_err(|error| format!("branch {error:?}"))?;
    for block in &blocks.folds {
        block
            .emit(emitter)
            .map_err(|error| format!("fold {error:?}"))?;
    }
    blocks
        .rotate
        .emit(emitter)
        .map_err(|error| format!("rotate {error:?}"))?;
    blocks
        .rotate_count
        .emit(emitter)
        .map_err(|error| format!("counter rotate {error:?}"))?;
    for (site, op) in [
        (blocks.pair_fold, LinearOpcode::CrazyData),
        (blocks.pair_rotate, LinearOpcode::RotateData),
        (blocks.pair_jump, LinearOpcode::RelocateDataPointer),
    ] {
        emit_pair(emitter, site, op)
            .map_err(|error| format!("pair {error:?}"))?;
    }
    emitter
        .pad_to_entry(
            usize::try_from(terminal).map_err(|error| error.to_string())?,
            0,
        )
        .map_err(|error| format!("terminal {error:?}"))?;
    let _halt_site = emitter
        .append(LinearOpcode::Halt)
        .map_err(|error| format!("halt {error:?}"))?;
    Ok(())
}

fn arithmetic_sites(blocks: &ArithmeticBlocks) -> Result<[u32; 4], String> {
    [
        blocks.folds.first().ok_or("round fold")?.operation_site(),
        blocks.rotate.operation_site(),
        blocks.rotate_count.operation_site(),
        blocks.branch.operation_site(),
    ]
    .into_iter()
    .collect::<Result<Vec<_>, _>>()
    .map_err(|error| format!("sites {error:?}"))?
    .try_into()
    .map_err(|_error| "site count".into())
}

// Independent binary oracle for all fifteen physical trit positions.
// The seven padding positions can receive overflow, but cannot feed an
// active byte position before the eighth XOR has completed.
fn plane(bits: u16) -> u32 {
    (0..15u32).fold(ALL_ONES, |word, digit| {
        word.saturating_add(
            u32::from((bits >> digit) & 1).saturating_mul(3u32.pow(digit)),
        )
    })
}

fn expected_rounds(left: u8, right: u8, rounds: u32) -> Vec<[u32; 4]> {
    let mut left_bits = u16::from(left.reverse_bits());
    let mut right_bits = u16::from(right.reverse_bits());
    let mut expected = Vec::new();
    for round in 0..rounds {
        let carry = left_bits & right_bits;
        left_bits ^= right_bits;
        right_bits = (carry >> 1u32) | ((carry & 1) << 14u32);
        let position = 2u32
            .saturating_add(rounds)
            .saturating_sub(round)
            .saturating_sub(1);
        let counter = ALL_TWOS.saturating_sub(3u32.pow(position));
        expected.push([
            plane(left_bits),
            plane(right_bits),
            counter,
            counter.saturating_add(1),
        ]);
    }
    expected
}

fn observe(
    trace: &ProfileStepTrace,
    [fold, rotate, counter, branch]: [u32; 4],
    observed: &mut [Vec<u32>; 4],
) {
    let before = trace.before.registers;
    let after = trace.after.registers;
    let selected =
        match (before.code_pointer, before.data_pointer, trace.decoded) {
            (site, LEFT_WORD, Some(b'p')) if site == fold => {
                Some((0, after.accumulator))
            },
            (site, RIGHT_WORD, Some(b'*')) if site == rotate => {
                Some((1, after.accumulator))
            },
            (site, COUNT, Some(b'*')) if site == counter => {
                Some((2, after.accumulator))
            },
            (site, COUNT, Some(b'j')) if site == branch => {
                Some((3, after.data_pointer))
            },
            _ => None,
        };
    if let Some((index, value)) = selected
        && let Some(values) = observed.get_mut(index)
    {
        values.push(value);
    }
}

fn check(left: u8, right: u8, addition: bool) -> Result<(), String> {
    let candidate = build(left, right, addition)
        .map_err(|error| format!("build {left}, {right}: {error}"))?;
    if candidate.words.len() != PLANNED_WORDS
        || candidate.source.len() != SOURCE_CELLS
        || candidate.boot_steps > BOOT_LIMIT
    {
        return Err(format!(
            "geometry: {} / {} / {}",
            candidate.words.len(),
            candidate.source.len(),
            candidate.boot_steps
        ));
    }
    let mut vm = ProfileMachine::from_source(
        current_profile(),
        &candidate.source,
        Vec::new(),
    )
    .map_err(|error| error.to_string())?;
    let startup_outcome = vm
        .run(candidate.boot_steps)
        .map_err(|error| error.to_string())?;
    if startup_outcome
        != (RunOutcome::BudgetExhausted {
            steps: candidate.boot_steps,
        })
    {
        return Err(format!("bootstrap: {startup_outcome:?}"));
    }
    check_words(&vm, &candidate.words, false)?;
    let mut observed: [Vec<u32>; 4] = from_fn(|_| Vec::new());
    let outcome = vm
        .run_traced(STEP_LIMIT, &mut |trace| {
            observe(trace, candidate.sites, &mut observed);
        })
        .map_err(|error| error.to_string())?;
    let steps = if addition {
        ADD_STEPS
    } else {
        XOR_STEPS
    };
    if outcome
        != (RunOutcome::Terminated {
            reason: Termination::HaltInstruction,
            steps,
        })
        || vm.input_consumed() != 0
        || !vm.output().is_empty()
    {
        return Err(format!("arithmetic: {outcome:?}"));
    }
    let rounds = if addition {
        8
    } else {
        1
    };
    check_rounds(left, right, rounds, &observed)?;
    check_result(&vm, left, right, addition)?;
    check_words(&vm, &candidate.words, true)
}

fn check_rounds(
    left: u8,
    right: u8,
    rounds: u32,
    observed: &[Vec<u32>; 4],
) -> Result<(), String> {
    let expected = expected_rounds(left, right, rounds);
    for (index, values) in observed.iter().enumerate() {
        let desired = expected
            .iter()
            .filter_map(|round| round.get(index))
            .copied()
            .collect::<Vec<_>>();
        if *values != desired {
            return Err(format!(
                "round lane {index}: {values:?} != {desired:?}"
            ));
        }
    }
    Ok(())
}

fn check_result(
    vm: &ProfileMachine,
    left: u8,
    right: u8,
    addition: bool,
) -> Result<(), String> {
    let result = if addition {
        left.wrapping_add(right)
    } else {
        left ^ right
    };
    for (address, value) in [
        (LEFT_WORD, packed(result)),
        (RIGHT_WORD, ALL_ONES),
        (COUNT, COUNT_FINAL),
    ] {
        let actual =
            vm.memory_word(address).map_err(|error| error.to_string())?;
        if actual != value {
            return Err(format!(
                "result M{address}={actual}, expected {value}"
            ));
        }
    }
    Ok(())
}

fn check_words(
    vm: &ProfileMachine,
    words: &Words,
    finished: bool,
) -> Result<(), String> {
    for (&address, &value) in words {
        if finished && [LEFT_WORD, RIGHT_WORD, COUNT].contains(&address) {
            continue;
        }
        let actual =
            vm.memory_word(address).map_err(|error| error.to_string())?;
        if actual != value {
            return Err(format!(
                "materialization M{address}={actual}, expected {value}"
            ));
        }
    }
    Ok(())
}

#[test]
fn recurrent_bitplane_counter_loop() -> Result<(), String> {
    for (left, right) in [(0, 0), (127, 1), (255, 1), (193, 93)] {
        check(left, right, true)?;
    }
    Ok(())
}

#[test]
fn recurrent_bitplane_counter_xor() -> Result<(), String> {
    for (left, right) in [(0, 0), (127, 1), (255, 1), (193, 93)] {
        check(left, right, false)?;
    }
    Ok(())
}
