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
//   - A source-independent forty-seven-distinct-byte guest arithmetic witness.
// - Must-Not:
//   - Synthesize guest output on the host or claim forty-seven-byte C lowering.
// - Allows:
//   - Inputs: canonical current-profile linear guest operations.
//   - Outputs: forty-seven exact VM bytes and disjoint guest data writes.
//   - Side effects: none.
// - Split-When:
//   - General guest byte sequence synthesis replaces bounded witnesses.
// - Merge-When:
//   - A source-to-guest forty-seven-byte compiler owns this physical proof.
// - Summary:
//   - Forty-seven relocated guest arithmetic instructions emit distinct bytes.
// - Description:
//   - Every byte is computed by the real VM, not host output substitution.
// - Usage:
//   - cargo test --locked --test guest_forty_seven_distinct_literal_witness
// - Defaults:
//   - Does not admit any forty-seven-byte source C program to the compiler.

//! Forty-seven disjoint guest arithmetic writes and distinct bytes in the real
//! VM.

#[path = "../src/compiler/malbolge-layout/composition/lib.rs"]
pub mod layout;

use std::collections::BTreeSet;

use layout::{LinearOpcode, encode_linear_layout};
use malbolge::{ProfileMachine, RunOutcome, current_profile};

const EXPECTED: [u8; 47] = [
    5, 252, 205, 167, 216, 194, 187, 195, 215, 64, 65, 89, 36, 90, 28, 27, 46,
    79, 47, 26, 72, 185, 253, 211, 23, 157, 51, 183, 176, 59, 175, 55, 81, 29,
    80, 56, 54, 74, 53, 20, 44, 63, 45, 10, 70, 38, 17,
];

#[test]
#[expect(
    clippy::panic_in_result_fn,
    reason = "assertions bind guest arithmetic to the normative real VM"
)]
#[expect(
    clippy::cognitive_complexity,
    reason = "one physical witness checks writes, exact steps and binary output"
)]
fn forty_seven_distinct_binary_bytes_are_computed_by_guest_arithmetic()
-> Result<(), String> {
    // Sixteen reached no-ops reach a safe relocation at source position 16.
    // Six interleaved no-ops shift the disjoint guest arithmetic data words.
    // Five rotations break repeated low-byte values in the crazy trace.
    let mut operations = vec![LinearOpcode::NoOperation; 16];
    operations.push(LinearOpcode::RelocateDataPointer);
    for index in 0..47usize {
        if [3, 14, 16, 31, 37, 40].contains(&index) {
            operations.push(LinearOpcode::NoOperation);
        }
        operations.extend([
            if [0, 1, 9, 21, 28].contains(&index) {
                LinearOpcode::RotateData
            } else {
                LinearOpcode::CrazyData
            },
            LinearOpcode::OutputByte,
        ]);
    }
    operations.push(LinearOpcode::Halt);
    assert_eq!(operations.len(), 118);
    let layout = encode_linear_layout(current_profile(), &operations)
        .map_err(|error| format!("encode: {error:?}"))?;
    let writes: Vec<_> = layout
        .data_write_positions()
        .iter()
        .flatten()
        .copied()
        .collect();
    let expected_writes = expected_guest_writes()?;
    assert_eq!(writes, expected_writes);
    assert_eq!(writes.iter().copied().collect::<BTreeSet<_>>().len(), 47);
    assert!(writes.iter().all(|address| {
        usize::try_from(*address)
            .is_ok_and(|position| position >= layout.source().len())
    }));
    assert_eq!(EXPECTED.iter().copied().collect::<BTreeSet<_>>().len(), 47);
    for input in [Vec::new(), vec![0, 128, 255]] {
        let mut vm = ProfileMachine::from_source(
            current_profile(),
            layout.source(),
            input,
        )
        .map_err(|error| format!("load: {error:?}"))?;
        let outcome = vm.run(118).map_err(|error| format!("run: {error:?}"))?;
        assert!(matches!(outcome, RunOutcome::Terminated { steps: 118, .. }));
        assert_eq!(vm.input_consumed(), 0);
        assert_eq!(vm.output(), EXPECTED);
    }
    verify_write_boundary(operations)
}

fn expected_guest_writes() -> Result<Vec<u32>, String> {
    (0u32..47)
        .map(|i| {
            let pads = u32::try_from(
                [3, 14, 16, 31, 37, 40]
                    .iter()
                    .filter(|&&pad_at| i >= pad_at)
                    .count(),
            )
            .map_err(|error| format!("padding count: {error}"))?;
            i.checked_mul(2)
                .and_then(|offset| 119u32.checked_add(offset))
                .and_then(|base| base.checked_add(pads))
                .ok_or_else(|| String::from("expected write address overflow"))
        })
        .collect::<Result<Vec<_>, String>>()
}

fn verify_write_boundary(
    mut operations: Vec<LinearOpcode>,
) -> Result<(), String> {
    // The first arithmetic target is M119. A 119-cell source ends at M118.
    let insertion = operations.len().checked_sub(1).ok_or("missing halt")?;
    operations.insert(insertion, LinearOpcode::NoOperation);
    let boundary = encode_linear_layout(current_profile(), &operations)
        .map_err(|error| format!("encode exact boundary: {error:?}"))?;
    if boundary.source().len() != 119
        || boundary
            .data_write_positions()
            .iter()
            .flatten()
            .copied()
            .collect::<Vec<_>>()
            != expected_guest_writes()?
    {
        return Err(String::from(
            "exact boundary changed the guest write geometry",
        ));
    }
    let mut vm = ProfileMachine::from_source(
        current_profile(),
        boundary.source(),
        Vec::new(),
    )
    .map_err(|error| format!("load exact boundary: {error:?}"))?;
    if !matches!(vm.run(119), Ok(RunOutcome::Terminated { steps: 119, .. }))
        || vm.output().len() != EXPECTED.len()
        || vm.input_consumed() != 0
    {
        return Err(String::from(
            "exact boundary did not execute the guest effects",
        ));
    }
    // The next cell would occupy M119 before the first arithmetic write.
    operations.insert(insertion, LinearOpcode::NoOperation);
    if !matches!(
        encode_linear_layout(current_profile(), &operations),
        Err(layout::LinearLayoutError::UnsafeDataPlacement)
    ) {
        return Err(String::from("overlapping source was not refused"));
    }
    Ok(())
}
