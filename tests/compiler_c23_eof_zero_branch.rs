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
//   - Source-loaded EOF-zero predicate's finite physical reentry obstruction.
// - Must-Not:
//   - Claim a general branch impossibility, signed C23 conversion or checksum.
// - Allows:
//   - Inputs: fixed N15 source and six {j,o,*,p} continuation cells.
//   - Outputs: real VM entry state and exhaustive independent scalar search.
//   - Side effects: isolated normative guest run only.
// - Split-When:
//   - A general guest CFG linker supersedes this bounded negative route.
// - Merge-When:
//   - A verified physical predicate-to-i transfer replaces this search.

//! Why the exact C54 EOF-zero word cannot yet drive a short guest code jump.

#[path = "../src/compiler/malbolge-layout/composition/lib.rs"]
pub mod layout;

use std::collections::BTreeMap;

use malbolge::{
    ProfileMachine, ProfileStepTrace, RunOutcome, TraceInput, current_profile,
};

const MODULUS: u32 = 14_348_907;
const EOF_PREDICATE_CELL: u32 = 127;
const RAW_LOW: u32 = 7_174_417;
const RAW_HIGH: u32 = RAW_LOW + 1;

#[derive(Clone)]
struct CandidateState {
    accumulator: u32,
    data: u32,
    writes: BTreeMap<u32, u32>,
}

impl CandidateState {
    fn operand(&self, memory: &[u32]) -> Result<u32, String> {
        if let Some(value) = self.writes.get(&self.data) {
            return Ok(*value);
        }
        memory
            .get(
                usize::try_from(self.data)
                    .map_err(|error| error.to_string())?,
            )
            .copied()
            .ok_or_else(|| "pointer escaped the N15 guest memory".to_owned())
    }

    #[expect(
        clippy::arithmetic_side_effects,
        clippy::integer_division_remainder_used,
        reason = "independent over-approximating finite pointer semantics"
    )]
    fn step(&self, memory: &[u32], instruction: u8) -> Result<Self, String> {
        let operand = self.operand(memory)?;
        let mut next = self.clone();
        match instruction {
            b'j' => next.data = (operand + 1) % MODULUS,
            b'o' => next.data = (next.data + 1) % MODULUS,
            b'*' => {
                let value = operand.div_euclid(3)
                    + (operand % 3) * MODULUS.div_euclid(3);
                _ = next.writes.insert(next.data, value);
                next.accumulator = value;
                next.data = (next.data + 1) % MODULUS;
            },
            b'p' => {
                let value = independent_crazy(operand, next.accumulator);
                _ = next.writes.insert(next.data, value);
                next.accumulator = value;
                next.data = (next.data + 1) % MODULUS;
            },
            _ => {
                return Err(
                    "outside the frozen continuation grammar".to_owned()
                );
            },
        }
        Ok(next)
    }
}

#[expect(
    clippy::arithmetic_side_effects,
    clippy::integer_division_remainder_used,
    reason = "independent finite ternary arithmetic, not the VM implementation"
)]
fn independent_crazy(mut data: u32, mut accumulator: u32) -> u32 {
    const TABLE: [[u32; 3]; 3] = [[1, 0, 0], [1, 0, 2], [2, 2, 1]];
    let mut result = 0;
    let mut place = 1;
    for _ in 0u32..15 {
        let row = usize::try_from(data % 3).unwrap_or_default();
        let column = usize::try_from(accumulator % 3).unwrap_or_default();
        result += TABLE
            .get(row)
            .and_then(|values| values.get(column))
            .copied()
            .unwrap_or_default()
            * place;
        data /= 3;
        accumulator /= 3;
        place *= 3;
    }
    result
}

#[test]
#[expect(
    clippy::panic_in_result_fn,
    reason = "bounded genuine guest entry trace with exhaustive six-cell search"
)]
fn source_loaded_eof_zero_has_no_six_cell_data_pointer_reentry()
-> Result<(), String> {
    let profile = current_profile();
    let plan = layout::build_adjacent_c32_zero_c37_raw_eof_zero_source(profile)
        .map_err(|error| format!("{error:?}"))?;
    let source = plan.raw_pointer.raw_pair.zero_pair.source;
    assert_eq!(source.len(), 62);
    assert_eq!(layout::admit_c23_probe_graphical_source(&source), Ok(()));
    let mut vm = ProfileMachine::from_source(profile, &source, Vec::new())
        .map_err(|error| error.to_string())?;
    let mut trace = Vec::new();
    assert_eq!(
        vm.run_traced(55, &mut |step| trace.push(*step))
            .map_err(|error| error.to_string())?,
        RunOutcome::BudgetExhausted { steps: 55 },
    );
    check_eof_trace(&trace);
    assert_eq!(vm.memory_word(RAW_LOW), Ok(profile.eof_word()));
    assert_eq!(vm.memory_word(RAW_HIGH), Ok(0));
    assert_eq!(vm.memory_word(EOF_PREDICATE_CELL), Ok(0));

    explore_six_cells(vm.memory())
}

#[expect(
    clippy::indexing_slicing,
    reason = "fixed normative trace positions checked after length assertion"
)]
fn check_eof_trace(trace: &[ProfileStepTrace]) {
    assert_eq!(trace.len(), 55, "prefix trace length");
    assert_eq!(
        trace[37].input,
        Some(TraceInput::EndOfInput),
        "actual EOF input"
    );
    assert_eq!(trace[54].decoded, Some(b'p'), "predicate store instruction");
    assert_eq!(
        trace[54]
            .memory_reads
            .data
            .map(|read| (read.address, read.value)),
        Some((EOF_PREDICATE_CELL, 0)),
        "authentic zero predicate operand",
    );
    assert_eq!(
        trace[54]
            .memory_delta
            .data
            .map(|write| (write.address, write.after)),
        None,
        "M127 was already zero; p is a reached idempotent write",
    );
    assert_eq!(
        trace[54].after.registers.accumulator, 0,
        "EOF predicate value"
    );
    assert_eq!(
        trace[54].after.registers.data_pointer, 128,
        "data pointer after predicate store"
    );
}

#[expect(
    clippy::panic_in_result_fn,
    reason = "exhaustive continuation witness assertions"
)]
fn explore_six_cells(memory: &[u32]) -> Result<(), String> {
    // C55..C61 can precede an i at C61 with at most six operations.
    // This over-approximates source encoding and code-cell encryption.
    let mut frontier = vec![CandidateState {
        accumulator: 0,
        data: 128,
        writes: BTreeMap::new(),
    }];
    for depth in 1u32..=6 {
        let next = frontier
            .iter()
            .flat_map(|state| {
                b"jo*p"
                    .iter()
                    .map(move |&instruction| state.step(memory, instruction))
            })
            .collect::<Result<Vec<_>, _>>()?;
        assert!(
            next.iter().all(|state| state.data != EOF_PREDICATE_CELL),
            "a candidate reached C54's authentic EOF predicate cell"
        );
        assert_eq!(
            next.len(),
            4usize.pow(depth),
            "complete continuation census at depth {depth}"
        );
        frontier = next;
    }
    Ok(())
}

fn loader_seeds_at_length(length: u32, tail: [u8; 2]) -> [u32; 4] {
    let mut older = u32::from(tail[0]);
    let mut previous = u32::from(tail[1]);
    let mut selected = [0; 4];
    for address in length..=128 {
        let next = independent_crazy(older, previous);
        for (slot, selected_address) in
            selected.iter_mut().zip([86, 126, 127, 128])
        {
            if address == selected_address {
                *slot = next;
            }
        }
        older = previous;
        previous = next;
    }
    selected
}

fn equivalent_tails(
    length: u32,
    required: [u32; 4],
) -> impl Iterator<Item = [u8; 2]> {
    (33u8..=126)
        .flat_map(|first| (33u8..=126).map(move |second| [first, second]))
        .filter(move |&tail| loader_seeds_at_length(length, tail) == required)
}

/// The exact 62-byte source's loader recurrence is keyed by C60 and C61.
/// All earlier source cells are fixed. A replacement must preserve the four
/// live loader seeds used by the physical raw/EOF pair and its return path.
#[test]
#[expect(
    clippy::indexing_slicing,
    clippy::panic_in_result_fn,
    reason = "finite 94-squared source-tail and independent N15 loader oracle"
)]
fn only_source_valid_eof_seed_tail_keeps_output_before_code_jump()
-> Result<(), String> {
    let profile = current_profile();
    let source =
        layout::build_adjacent_c32_zero_c37_raw_eof_zero_source(profile)
            .map_err(|error| format!("{error:?}"))?
            .raw_pointer
            .raw_pair
            .zero_pair
            .source;
    assert_eq!(source.len(), 62);
    assert_eq!(&source[60..], b"'%");
    let original = loader_seeds_at_length(62, [source[60], source[61]]);
    assert_eq!(original, [RAW_LOW - 1, RAW_LOW - 1, 37, RAW_LOW - 1]);
    let equivalent = equivalent_tails(62, original).collect::<Vec<_>>();
    let admitted = equivalent
        .iter()
        .copied()
        .filter(|tail| {
            let mut candidate = source.clone();
            candidate[60..].copy_from_slice(tail);
            layout::admit_c23_probe_graphical_source(&candidate).is_ok()
        })
        .collect::<Vec<_>>();
    // There are many arithmetic loader collisions, but the N15 source
    // loader rejects every alternative's invalid C60 decode; preserving
    // C61's i alone does not make the mutated source physically loadable.
    assert_eq!(equivalent.len(), 20);
    assert!(equivalent.contains(&[36, 37]));
    assert_eq!(admitted, vec![[39, 37]]);
    assert_eq!(
        malbolge::decode_profile_instruction(u32::from(source[60]), 60),
        Some(b'<'),
    );
    assert_eq!(
        malbolge::decode_profile_instruction(u32::from(source[61]), 61),
        Some(b'i'),
    );
    Ok(())
}

/// A direct source extension cannot retain the original four loader words
/// simply by moving the two graphical recurrence seed bytes to the new tail.
/// A longer source must redesign the operand/bootstrap geometry instead.
#[test]
#[expect(
    clippy::integer_division_remainder_used,
    reason = "exhaustive 24 source lengths by 94 squared graphical seed pairs"
)]
fn extending_original_eof_source_cannot_preserve_its_loader_seeds() {
    let required = [RAW_LOW - 1, RAW_LOW - 1, 37, RAW_LOW - 1];
    for length in 63u32..=86 {
        let equivalent = equivalent_tails(length, required).collect::<Vec<_>>();
        let admitted = equivalent
            .iter()
            .filter(|&&[first, second]| {
                let tail_one = malbolge::decode_profile_instruction(
                    u32::from(first),
                    length.saturating_sub(2),
                );
                let tail_two = malbolge::decode_profile_instruction(
                    u32::from(second),
                    length.saturating_sub(1),
                );
                tail_one.is_some_and(|op| b"oijp*/<v".contains(&op))
                    && tail_two.is_some_and(|op| b"oijp*/<v".contains(&op))
            })
            .count();
        assert_eq!(
            equivalent.len(),
            if length % 2 == 0 {
                20
            } else {
                0
            },
            "length {length} seed-equivalence classes"
        );
        assert_eq!(admitted, 0, "length {length} graphical source");
    }
    // At lengths 87 and above, M86 itself would be printable source code;
    // it cannot equal the fixed 7,174,416 data pointer needed by this layout.
    assert!(required[0] > u32::from(u8::MAX));
}
