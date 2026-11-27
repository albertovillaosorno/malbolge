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
//   - VM oracle and bridge proposal proof for a live second guest relocation.
// - Must-Not:
//   - Substitute host output for actual Malbolge execution.
// - Allows:
//   - Inputs: source-independent real guest arithmetic and relocation.
//   - Outputs: independently verified guest bytes and typed layout.
//   - Side effects: bounded normative VM execution only.
// - Split-When:
//   - A general relocation graph synthesizer is available.
// - Merge-When:
//   - A complete guest byte-stream linker owns this proof.
// - Summary:
//   - A second j changes the data path between real output effects.

use super::super::{
    ProfileMachine, RunOutcome, encode_linear_layout, pair_source_cells,
    proposed_output_stream,
};
use super::*;

type UnbalancedGuestEvidence = ([u8; 9], Vec<u8>);
type FirstExpandedWordEvidence = (Vec<LinearOpcode>, [u8; 1]);

fn original_guest() -> Vec<LinearOpcode> {
    let mut instructions = vec![LinearOpcode::NoOperation; 8];
    instructions.extend([
        LinearOpcode::RelocateDataPointer,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::RelocateDataPointer,
        LinearOpcode::RotateData,
        LinearOpcode::OutputByte,
        LinearOpcode::Halt,
    ]);
    instructions
}

fn replay_relocation<const N: usize>(
    source: &[u8],
    input: Vec<u8>,
) -> Result<[u8; N], String> {
    let mut vm =
        ProfileMachine::from_source(malbolge::current_profile(), source, input)
            .map_err(|error| {
                format!("independent relocation VM load: {error:?}")
            })?;
    let outcome = vm
        .run(source.len())
        .map_err(|error| format!("independent relocation VM run: {error:?}"))?;
    if !matches!(outcome, RunOutcome::Terminated { steps, .. }
        if steps == source.len())
        || vm.input_consumed() != 0
    {
        return Err(format!("relocation VM halt or stdin drift: {outcome:?}"));
    }
    vm.output()
        .try_into()
        .map_err(|error| format!("relocation output width: {error:?}"))
}

fn positional_relocation_source(
    operations: &[LinearOpcode],
    cells: &[[u8; 6]],
) -> Result<Vec<u8>, String> {
    operations
        .iter()
        .enumerate()
        .map(|(position, &operation)| {
            cells
                .get(position)
                .and_then(|phase| {
                    phase.get(super::super::pair_opcode_slot(operation)?)
                })
                .copied()
        })
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| "missing independent positional source byte".into())
}

fn source_jump_count(source: &[u8]) -> Result<usize, String> {
    source
        .iter()
        .enumerate()
        .try_fold(0usize, |count, (position, &byte)| {
            let address =
                u32::try_from(position).map_err(|error| error.to_string())?;
            Ok(count.saturating_add(usize::from(
                malbolge::decode_profile_instruction(u32::from(byte), address)
                    == Some(b'j'),
            )))
        })
}

fn replay_recovered_relocation<const N: usize>(
    layout: &LinearLayout,
    expected: [u8; N],
    inputs: [Vec<u8>; 2],
) -> Result<(), String> {
    for input in inputs {
        if replay_relocation::<N>(layout.source(), input)? != expected {
            return Err("recovered relocation guest output drifted".into());
        }
    }
    Ok(())
}

// The source oracle is independent of the search grammar. Check both the
// frozen output and exact execution length through the normative VM.
fn positional_witness<const N: usize>(
    operations: &[LinearOpcode],
    cells: &[[u8; 6]],
    input: Vec<u8>,
    expected: [u8; N],
) -> Result<Vec<u8>, String> {
    let raw = positional_relocation_source(operations, cells)?;
    if replay_relocation::<N>(&raw, input)? != expected {
        return Err("independent positional guest output drifted".into());
    }
    Ok(raw)
}

fn require_original_layout<const N: usize>(
    operations: &[LinearOpcode],
    cells: &[[u8; 6]],
    expected: [u8; N],
) -> Result<LinearLayout, String> {
    verified_output_stream_layout(
        malbolge::current_profile(),
        operations,
        expected,
        cells,
    )
    .ok_or_else(|| "independent positional guest rejected".into())
}

fn refuse_forged_output<const N: usize>(
    operations: &[LinearOpcode],
    cells: &[[u8; 6]],
    mut expected: [u8; N],
    index: usize,
) -> Result<(), String> {
    *expected.get_mut(index).ok_or("missing forged output")? ^= 1;
    if verified_output_stream_layout(
        malbolge::current_profile(),
        operations,
        expected,
        cells,
    )
    .is_some()
    {
        return Err("forged guest transcript admitted".into());
    }
    Ok(())
}

fn require_recovered_geometry(
    recovered: &LinearLayout,
    raw: &[u8],
    relocations: usize,
) -> Result<(), String> {
    if recovered.source().len() > raw.len()
        || recovered.source().first() != raw.first()
        || source_jump_count(recovered.source())? != relocations
    {
        return Err("recovered relocation geometry drifted".into());
    }
    require_disjoint_writes(recovered)
}

fn require_disjoint_writes(layout: &LinearLayout) -> Result<(), String> {
    let length = u32::try_from(layout.source().len())
        .map_err(|error| error.to_string())?;
    if layout
        .data_write_positions()
        .iter()
        .flatten()
        .any(|&address| address < length)
    {
        return Err("guest data write overlaps source".into());
    }
    Ok(())
}

#[test]
fn second_live_relocation_proposal_matches_real_guest_output()
-> Result<(), String> {
    let profile = malbolge::current_profile();
    let cells = pair_source_cells(profile).ok_or("missing decoder phases")?;
    let instructions = original_guest();
    let original = encode_linear_layout(profile, &instructions)
        .map_err(|error| format!("independent original guest: {error:?}"))?;
    let expected = replay_relocation::<2>(original.source(), vec![0x7f, 0x00])?;
    let [first, second] = expected;
    if expected != [0x36, 0x08]
        || verified_output_stream_layout(
            profile,
            &instructions,
            [first, second ^ 1],
            &cells,
        )
        .is_some()
        || proposed_output_stream(&instructions, &cells) != Some(expected)
    {
        return Err("two-j oracle or forged output drifted".into());
    }
    let recovered =
        verified_two_relocation_write_layout(profile, expected, &cells)
            .ok_or("bounded two-relocation proposal missed real guest")?;
    if recovered.data_pointer_positions().len() != recovered.source().len()
        || source_jump_count(recovered.source())? != 2
        || replay_relocation::<2>(recovered.source(), vec![0x80])? != expected
    {
        return Err("recovered two-j guest drifted".into());
    }
    Ok(())
}

#[test]
fn second_relocation_after_two_guest_outputs_is_not_count_specific()
-> Result<(), String> {
    let profile = malbolge::current_profile();
    let cells = pair_source_cells(profile).ok_or("missing decoder phases")?;
    let mut operations = vec![LinearOpcode::NoOperation; 8];
    operations.extend([
        LinearOpcode::RelocateDataPointer,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::RotateData,
        LinearOpcode::OutputByte,
        LinearOpcode::RelocateDataPointer,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::Halt,
    ]);
    let layout = encode_linear_layout(profile, &operations)
        .map_err(|error| format!("three-output oracle source: {error:?}"))?;
    let expected = replay_relocation::<3>(layout.source(), vec![0x7f])?;
    let recovered =
        verified_two_relocation_write_layout(profile, expected, &cells)
            .ok_or("two-j grammar failed three-output guest")?;
    if proposed_output_stream(&operations, &cells) != Some(expected)
        || recovered.data_write_positions().iter().flatten().count() != 3
        || replay_relocation::<3>(recovered.source(), vec![255, 0, 128])?
            != expected
    {
        return Err("three-output guest replay drifted".into());
    }
    Ok(())
}

#[test]
fn third_live_relocation_has_an_independent_proposal() -> Result<(), String> {
    let profile = malbolge::current_profile();
    let cells = pair_source_cells(profile).ok_or("missing graphical phases")?;
    let mut operations = vec![LinearOpcode::NoOperation; 8];
    operations.extend([
        LinearOpcode::RelocateDataPointer,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::RelocateDataPointer,
        LinearOpcode::RotateData,
        LinearOpcode::OutputByte,
        LinearOpcode::RelocateDataPointer,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::Halt,
    ]);
    // Encode the independent graphical source from decoder phases.
    let original = positional_relocation_source(&operations, &cells)?;
    let expected = replay_relocation::<3>(&original, vec![255, 0])?;
    let [first, second, third] = expected;
    let recovered =
        verified_three_relocation_write_layout(profile, expected, &cells)
            .ok_or("proposer missed independent live three-j guest")?;
    if expected != [0x51, 0xa2, 0xfe]
        || proposed_output_stream(&operations, &cells) != Some(expected)
        || recovered.data_write_positions().iter().flatten().count() != 3
        || recovered.source() != original
        || verified_output_stream_layout(
            profile,
            &operations,
            [first, second, third ^ 1],
            &cells,
        )
        .is_some()
    {
        return Err(
            "three-j recovered geometry or forged output drifted".into()
        );
    }
    replay_recovered_relocation(&recovered, expected, [Vec::new(), vec![
        0, 255, 1,
    ]])
}

#[test]
fn third_relocation_after_two_effects_is_not_a_fixed_split()
-> Result<(), String> {
    let profile = malbolge::current_profile();
    let cells = pair_source_cells(profile).ok_or("missing graphical phases")?;
    let operations = [
        LinearOpcode::RelocateDataPointer,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::RotateData,
        LinearOpcode::OutputByte,
        LinearOpcode::RelocateDataPointer,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::RotateData,
        LinearOpcode::OutputByte,
        LinearOpcode::RelocateDataPointer,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::Halt,
    ];
    let raw = positional_relocation_source(&operations, &cells)?;
    let expected = replay_relocation::<5>(&raw, Vec::new())?;
    let original =
        verified_output_stream_layout(profile, &operations, expected, &cells)
            .ok_or("five-byte source failed independent layout proof")?;
    let recovered =
        verified_three_relocation_write_layout(profile, expected, &cells)
            .ok_or("three-j grammar missed a later split")?;
    if expected != [0x54, 0x08, 0xa7, 0xb1, 0xbc]
        || original.source() != raw
        || original.data_write_positions().iter().flatten().count() != 5
        || source_jump_count(recovered.source())? != 3
        || recovered.data_write_positions().iter().flatten().count() != 5
    {
        return Err("three-j later split geometry drifted".into());
    }
    replay_recovered_relocation(&recovered, expected, [Vec::new(), vec![
        0, 255,
    ]])
}

#[test]
fn fourth_live_relocation_reconstructs_independent_guest() -> Result<(), String>
{
    let profile = malbolge::current_profile();
    let cells = pair_source_cells(profile).ok_or("missing graphical phases")?;
    let mut operations = Vec::new();
    for index in 0usize..4 {
        operations.extend([
            LinearOpcode::RelocateDataPointer,
            if index.is_multiple_of(2) {
                LinearOpcode::CrazyData
            } else {
                LinearOpcode::RotateData
            },
            LinearOpcode::OutputByte,
        ]);
    }
    operations.push(LinearOpcode::Halt);
    let source = positional_relocation_source(&operations, &cells)?;
    let expected = replay_relocation::<4>(&source, vec![255])?;
    let [first, second, third, fourth] = expected;
    let recovered =
        verified_four_relocation_write_layout(profile, expected, &cells)
            .ok_or("four-j guest missing from multi-region proposal")?;
    if expected != [0x38, 0x17, 0x2a, 0x2a]
        || recovered.source() != source
        || recovered.data_write_positions().iter().flatten().count() != 4
        || source_jump_count(recovered.source())? != 4
        || verified_output_stream_layout(
            profile,
            &operations,
            [first, second, third, fourth ^ 1],
            &cells,
        )
        .is_some()
    {
        return Err("four-j recovered geometry or forged output drifted".into());
    }
    replay_recovered_relocation(&recovered, expected, [Vec::new(), vec![
        255, 0, 128,
    ]])
}

#[test]
fn fourth_relocation_after_multiple_outputs_is_not_a_fixed_split()
-> Result<(), String> {
    let profile = malbolge::current_profile();
    let cells = pair_source_cells(profile).ok_or("missing decoder phases")?;
    let mut operations = vec![LinearOpcode::RelocateDataPointer];
    for index in 0usize..5 {
        if matches!(index, 1 | 2 | 4) {
            operations.push(LinearOpcode::RelocateDataPointer);
        }
        operations.extend([
            if index.is_multiple_of(2) {
                LinearOpcode::CrazyData
            } else {
                LinearOpcode::RotateData
            },
            LinearOpcode::OutputByte,
        ]);
    }
    operations.push(LinearOpcode::Halt);
    let raw = positional_relocation_source(&operations, &cells)?;
    let expected = replay_relocation::<5>(&raw, Vec::new())?;
    let recovered =
        verified_four_relocation_write_layout(profile, expected, &cells)
            .ok_or("four-j later-split grammar missed independent source")?;
    if expected != [0x35, 0x08, 0xdc, 0x08, 0xa3]
        || proposed_output_stream(&operations, &cells) != Some(expected)
        || recovered.source() != raw
        || recovered.data_write_positions().iter().flatten().count() != 5
        || source_jump_count(recovered.source())? != 4
    {
        return Err("four-j later split geometry drifted".into());
    }
    replay_recovered_relocation(&recovered, expected, [Vec::new(), vec![
        0, 128, 255,
    ]])
}

fn nonpaired_relocation_operations() -> Vec<LinearOpcode> {
    // An independent twelve-effect guest with two live relocations, one
    // repeated output and a no-op stride between guest data writes.
    let prefix = 8;
    let operations = [
        LinearOpcode::RelocateDataPointer,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::OutputByte,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::RotateData,
        LinearOpcode::OutputByte,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::NoOperation,
        LinearOpcode::RelocateDataPointer,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::RotateData,
        LinearOpcode::OutputByte,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::RotateData,
        LinearOpcode::OutputByte,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::NoOperation,
        LinearOpcode::Halt,
    ];
    let mut expanded = vec![LinearOpcode::NoOperation; prefix];
    for (index, &operation) in operations.iter().enumerate() {
        expanded.push(operation);
        if index.is_multiple_of(3)
            && matches!(
                operation,
                LinearOpcode::CrazyData
                    | LinearOpcode::RotateData
                    | LinearOpcode::OutputByte
            )
        {
            expanded.push(LinearOpcode::NoOperation);
        }
    }
    expanded
}

fn decode_positional_relocation_source(
    source: &[u8],
    cells: &[[u8; 6]],
) -> Result<Vec<LinearOpcode>, String> {
    source
        .iter()
        .enumerate()
        .map(|(position, &byte)| {
            [
                LinearOpcode::NoOperation,
                LinearOpcode::RelocateDataPointer,
                LinearOpcode::CrazyData,
                LinearOpcode::RotateData,
                LinearOpcode::OutputByte,
                LinearOpcode::Halt,
            ]
            .into_iter()
            .find(|&op| {
                super::super::pair_opcode_slot(op).and_then(|slot| {
                    cells
                        .get(position)
                        .and_then(|phase| phase.get(slot))
                        .copied()
                }) == Some(byte)
            })
        })
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| "recovered source does not decode".into())
}

#[test]
fn split_relocation_with_nonpaired_effects_reconstructs_guest()
-> Result<(), String> {
    let profile = malbolge::current_profile();
    let cells = pair_source_cells(profile).ok_or("missing source cells")?;
    let operations = nonpaired_relocation_operations();
    let original_source = positional_relocation_source(&operations, &cells)?;
    let expected = replay_relocation::<12>(&original_source, vec![255, 0])?;
    if expected
        != [
            0x36, 0x36, 0x01, 0xfe, 0xa2, 0x0e, 0x28, 0xfe, 0xb1, 0x85, 0xfe,
            0xb1,
        ]
    {
        return Err(format!(
            "independent guest output changed: {expected:02x?}"
        ));
    }
    let end_to_end = verified_short_output_layout(profile, expected, &cells)
        .ok_or("public stream search did not find new guest geometry")?;
    if end_to_end.source().is_empty() {
        return Err("public search returned empty guest".into());
    }
    let extent = u32::try_from(end_to_end.source().len())
        .map_err(|error| error.to_string())?;
    let writes = end_to_end.data_write_positions().iter().flatten();
    if writes.clone().count() < 2
        || writes.clone().any(|&address| address < extent)
    {
        return Err("split search did not prove guest writes".into());
    }
    let decoded =
        decode_positional_relocation_source(end_to_end.source(), &cells)?;
    if decoded
        .iter()
        .filter(|&&op| op == LinearOpcode::RelocateDataPointer)
        .count()
        != 2
    {
        return Err("split search omitted the live second relocation".into());
    }
    let mut forged = expected;
    let first = forged.first_mut().ok_or("missing output to forge")?;
    *first ^= 1;
    if verified_output_stream_layout(profile, &decoded, forged, &cells)
        .is_some()
    {
        return Err("forged guest output admitted".into());
    }
    // Confirm the returned guest independently, not only its search receipt.
    replay_recovered_relocation(&end_to_end, expected, [Vec::new(), vec![
        255, 0,
    ]])
}

#[test]
fn third_live_relocation_between_nonpaired_byte_effects() -> Result<(), String>
{
    let profile = malbolge::current_profile();
    let cells = pair_source_cells(profile).ok_or("missing source cells")?;
    // Source-independent guest: repeated outputs and no-op data strides
    // occur inside three separate live relocation regions.
    let mut operations = vec![LinearOpcode::NoOperation; 8];
    operations.extend([
        LinearOpcode::RelocateDataPointer,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::OutputByte,
        LinearOpcode::RotateData,
        LinearOpcode::OutputByte,
        LinearOpcode::NoOperation,
        LinearOpcode::RelocateDataPointer,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::OutputByte,
        LinearOpcode::NoOperation,
        LinearOpcode::RelocateDataPointer,
        LinearOpcode::RotateData,
        LinearOpcode::OutputByte,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::NoOperation,
        LinearOpcode::Halt,
    ]);

    let expected = [0x41, 0x41, 0x11, 0x30, 0x17, 0x17, 0x2c, 0x18, 0x35];
    let _source =
        positional_witness(&operations, &cells, vec![255, 0], expected)?;
    let recovered = verified_three_split_relocation_output_layout(
        profile, expected, &cells,
    )
    .ok_or("bounded three-region fallback did not recover guest")?;
    let relocations = source_jump_count(recovered.source())?;
    if relocations < 3 {
        return Err(format!(
            "expected three live relocations, recovered {relocations}"
        ));
    }
    refuse_forged_output(&operations, &cells, expected, 0)
}

#[test]
fn three_region_search_recovers_uneven_noop_strides() -> Result<(), String> {
    let profile = malbolge::current_profile();
    let cells = pair_source_cells(profile).ok_or("missing source decoder")?;
    // A complete nine-effect guest with no-op strides concentrated before
    // the first split, rather than the balanced fallback's fixed regions.
    let mut operations = vec![LinearOpcode::NoOperation; 8];
    operations.extend([
        LinearOpcode::RelocateDataPointer,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::OutputByte,
        LinearOpcode::RotateData,
        LinearOpcode::OutputByte,
        LinearOpcode::NoOperation,
        LinearOpcode::NoOperation,
        LinearOpcode::NoOperation,
        LinearOpcode::RelocateDataPointer,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::OutputByte,
        LinearOpcode::NoOperation,
        LinearOpcode::RelocateDataPointer,
        LinearOpcode::RotateData,
        LinearOpcode::OutputByte,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::NoOperation,
        LinearOpcode::Halt,
    ]);

    let expected = [0x35, 0x35, 0x86, 0xaf, 0x8f, 0x8f, 0xb5, 0x83, 0xc4];
    let source =
        positional_witness(&operations, &cells, vec![255, 0], expected)?;
    let original = require_original_layout(&operations, &cells, expected)?;
    let recovered = verified_three_split_relocation_output_layout(
        profile, expected, &cells,
    )
    .ok_or("missed uneven three-region guest")?;
    if source.len() != 33
        || original.source() != source
        || recovered.source().len() != 33
        || source_jump_count(recovered.source())? != 3
    {
        return Err("uneven three-region geometry drifted".into());
    }
    refuse_forged_output(&operations, &cells, expected, 0)?;
    replay_recovered_relocation(&recovered, expected, [Vec::new(), vec![
        0, 255, 1,
    ]])
}

#[test]
fn three_regions_recover_zero_output_before_first_relocation()
-> Result<(), String> {
    let profile = malbolge::current_profile();
    let cells =
        pair_source_cells(profile).ok_or("missing positional decoder")?;
    // A full guest emits zero while A is still zero, then uses three live
    // data regions. Source bytes are derived from decoder phases, not search.
    let mut operations = vec![LinearOpcode::OutputByte];
    operations.extend([LinearOpcode::NoOperation; 7]);
    operations.extend([
        LinearOpcode::RelocateDataPointer,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::OutputByte,
        LinearOpcode::RotateData,
        LinearOpcode::OutputByte,
        LinearOpcode::NoOperation,
        LinearOpcode::NoOperation,
        LinearOpcode::RelocateDataPointer,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::OutputByte,
        LinearOpcode::NoOperation,
        LinearOpcode::NoOperation,
        LinearOpcode::RelocateDataPointer,
        LinearOpcode::RotateData,
        LinearOpcode::OutputByte,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::NoOperation,
        LinearOpcode::NoOperation,
        LinearOpcode::Halt,
    ]);

    let expected = [0, 0x3e, 0x3e, 0x2e, 0x0a, 0x3d, 0x3d, 0x10, 0x40, 0x19];
    let original =
        positional_witness(&operations, &cells, vec![1, 255], expected)?;
    if original.len() != 34 {
        return Err("independent zero-prefix source length drifted".into());
    }
    let _proof = require_original_layout(&operations, &cells, expected)?;
    let recovered = verified_three_split_relocation_output_layout(
        profile, expected, &cells,
    )
    .ok_or("missed source-proven zero prefix")?;
    if recovered.source().first() != original.first()
        || source_jump_count(recovered.source())? != 3
    {
        return Err("zero-prefix relocation identity drifted".into());
    }
    require_disjoint_writes(&recovered)?;
    refuse_forged_output(&operations, &cells, expected, 0)?;
    replay_recovered_relocation(&recovered, expected, [Vec::new(), vec![
        0, 255, 1,
    ]])
}

#[test]
fn two_regions_recover_compact_guest_with_early_zero_output()
-> Result<(), String> {
    let profile = malbolge::current_profile();
    let cells = pair_source_cells(profile).ok_or("missing source decoder")?;
    // Independently encode a short real guest: zero output occurs before
    // any relocation, followed by repeated and distinct data-region bytes.
    let mut operations = vec![LinearOpcode::OutputByte];
    operations.extend([LinearOpcode::NoOperation; 7]);
    operations.extend([
        LinearOpcode::RelocateDataPointer,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::OutputByte,
        LinearOpcode::RotateData,
        LinearOpcode::OutputByte,
        LinearOpcode::NoOperation,
        LinearOpcode::RelocateDataPointer,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::NoOperation,
        LinearOpcode::Halt,
    ]);

    let expected = [0, 0x53, 0x53, 0x42, 0x39, 0x38];
    let raw = positional_witness(&operations, &cells, vec![255], expected)?;
    if raw.len() != 22 {
        return Err("independent compact source length drifted".into());
    }
    let _proof = require_original_layout(&operations, &cells, expected)?;
    let recovered =
        verified_split_relocation_output_layout(profile, expected, &cells)
            .ok_or("two-region search missed guest")?;
    require_recovered_geometry(&recovered, &raw, 2)?;
    refuse_forged_output(&operations, &cells, expected, 0)?;
    replay_recovered_relocation(&recovered, expected, [Vec::new(), vec![
        0, 128, 255,
    ]])
}

#[test]
fn three_regions_recover_short_repeated_output_guest() -> Result<(), String> {
    let profile = malbolge::current_profile();
    let cells = pair_source_cells(profile).ok_or("missing source phases")?;
    // Build a source-independent 27-cell guest with three live j moves.
    // An initial zero and repeated outputs remove required arithmetic writes.
    let mut operations = vec![LinearOpcode::OutputByte];
    operations.extend([LinearOpcode::NoOperation; 7]);
    operations.extend([
        LinearOpcode::RelocateDataPointer,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::OutputByte,
        LinearOpcode::RotateData,
        LinearOpcode::OutputByte,
        LinearOpcode::RelocateDataPointer,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::OutputByte,
        LinearOpcode::RotateData,
        LinearOpcode::OutputByte,
        LinearOpcode::RelocateDataPointer,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::RotateData,
        LinearOpcode::OutputByte,
        LinearOpcode::NoOperation,
        LinearOpcode::Halt,
    ]);

    let expected = [0, 0x38, 0x38, 0x82, 0xce, 0xce, 0xc6, 0x7b, 0x8b];
    let raw = positional_witness(&operations, &cells, vec![255], expected)?;
    if raw.len() != 27 {
        return Err("independent short source length drifted".into());
    }
    let _proof = require_original_layout(&operations, &cells, expected)?;
    let recovered = verified_three_split_relocation_output_layout(
        profile, expected, &cells,
    )
    .ok_or("missed short three-region guest")?;
    require_recovered_geometry(&recovered, &raw, 3)?;
    refuse_forged_output(&operations, &cells, expected, 1)?;
    replay_recovered_relocation(&recovered, expected, [Vec::new(), vec![
        0, 255, 128,
    ]])
}

// A compact source-independent guest with three unequal relocation regions.
// Keep its construction separate from the proposal under test.
fn unbalanced_three_region_source() -> Vec<LinearOpcode> {
    let mut operations = vec![LinearOpcode::OutputByte];
    operations.extend([LinearOpcode::NoOperation; 7]);
    operations.extend([
        LinearOpcode::RelocateDataPointer,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::OutputByte,
        LinearOpcode::RotateData,
        LinearOpcode::OutputByte,
        LinearOpcode::RelocateDataPointer,
        LinearOpcode::NoOperation,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::OutputByte,
        LinearOpcode::RotateData,
        LinearOpcode::OutputByte,
        LinearOpcode::RelocateDataPointer,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::RotateData,
        LinearOpcode::OutputByte,
        LinearOpcode::NoOperation,
        LinearOpcode::Halt,
    ]);
    operations
}

fn unbalanced_guest_oracle(
    profile: &'static ProfileDescriptor,
    operations: &[LinearOpcode],
    cells: &[[u8; 6]],
) -> Result<UnbalancedGuestEvidence, String> {
    let raw = operations
        .iter()
        .enumerate()
        .map(|(position, &operation)| {
            cells
                .get(position)
                .and_then(|phase| {
                    phase.get(super::super::pair_opcode_slot(operation)?)
                })
                .copied()
        })
        .collect::<Option<Vec<_>>>()
        .ok_or("missing independently encoded source")?;
    let mut oracle = ProfileMachine::from_source(profile, &raw, vec![255])
        .map_err(|error| format!("guest VM load: {error:?}"))?;
    if !matches!(oracle.run(raw.len()),
        Ok(RunOutcome::Terminated { steps, .. }) if steps == raw.len())
    {
        return Err(String::from("independent guest did not halt"));
    }
    let expected: [u8; 9] = oracle
        .output()
        .try_into()
        .map_err(|error| format!("independent output: {error:?}"))?;
    if oracle.input_consumed() != 0 {
        return Err(String::from("independent guest consumed stdin"));
    }
    Ok((expected, raw))
}

fn verify_unbalanced_recovery(
    profile: &'static ProfileDescriptor,
    expected: [u8; 9],
    raw: &[u8],
    cells: &[[u8; 6]],
) -> Result<(), String> {
    let recovered =
        verified_three_split_relocation_output_layout(profile, expected, cells)
            .ok_or_else(|| {
                format!("missed unequal-split guest {expected:02x?}")
            })?;
    if recovered.source().len() > raw.len()
        || recovered.source().first() != raw.first()
    {
        return Err(String::from("compact zero-output source not recovered"));
    }
    let source_length = u32::try_from(recovered.source().len())
        .map_err(|error| format!("guest source length: {error:?}"))?;
    let relocations = recovered
        .source()
        .iter()
        .enumerate()
        .filter(|(position, byte)| {
            malbolge::decode_profile_instruction(
                u32::from(**byte),
                u32::try_from(*position).unwrap_or(u32::MAX),
            ) == Some(b'j')
        })
        .count();
    if relocations != 3
        || recovered
            .data_write_positions()
            .iter()
            .flatten()
            .any(|&address| address < source_length)
    {
        return Err(String::from("relocation or guest data overlap"));
    }
    for input in [Vec::new(), vec![0, 255, 128]] {
        let mut replay =
            ProfileMachine::from_source(profile, recovered.source(), input)
                .map_err(|error| format!("recovered VM load: {error:?}"))?;
        let step_limit = recovered.source().len();
        if !matches!(replay.run(step_limit),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == step_limit)
            || replay.output() != expected
            || replay.input_consumed() != 0
        {
            return Err(String::from("normative guest replay mismatch"));
        }
    }
    Ok(())
}

fn validate_unbalanced_guest() -> Result<(), String> {
    let profile = malbolge::current_profile();
    let cells = pair_source_cells(profile).ok_or("missing source phases")?;
    // j at positions 8, 14 and 21; extra no-op before the second write.
    let operations = unbalanced_three_region_source();
    if operations.len() != 28 {
        return Err(String::from("unexpected independent source length"));
    }
    let (expected, raw) =
        unbalanced_guest_oracle(profile, &operations, &cells)?;
    if expected != [0, 0x50, 0x50, 0x3f, 0x36, 0x36, 0x3f, 0, 0x12]
        || proposed_output_stream(&operations, &cells) != Some(expected)
        || verified_output_stream_layout(profile, &operations, expected, &cells)
            .is_none()
    {
        return Err(String::from("source-independent byte proof failed"));
    }
    let mut forged = expected;
    forged[4] ^= 1;
    if verified_output_stream_layout(profile, &operations, forged, &cells)
        .is_some()
    {
        return Err(String::from("forged guest transcript admitted"));
    }
    verify_unbalanced_recovery(profile, expected, &raw, &cells)
}

#[test]
fn three_regions_recover_unbalanced_source_geometry() {
    assert_eq!(validate_unbalanced_guest(), Ok(()));
}

fn verify_four_region_budgeted_proposal(
    profile: &'static ProfileDescriptor,
    cells: &[[u8; 6]],
    expected: [u8; 9],
) -> Result<(), String> {
    let geometry = SearchGeometry {
        memory: &[],
        prefix: 8,
        prefix_outputs: 1,
        source_length: 29,
    };
    let splits = [14, 19, 22];
    let spec = SplitSearchSpec {
        additional_relocations: &splits,
        geometry: &geometry,
        step_budget: 32_768,
        terminal: TerminalSuffix::Noop,
    };
    let recovered =
        proposed_split_geometry_with_budget(profile, cells, spec, expected)
            .ok_or("missed independently valid four-j stream")?;
    let verified = require_original_layout(&recovered, cells, expected)?;
    if recovered
        .iter()
        .filter(|&&op| op == LinearOpcode::RelocateDataPointer)
        .count()
        != 4
        || verified.source().len() != recovered.len()
    {
        return Err("four-j budgeted proposal geometry drifted".into());
    }
    replay_recovered_relocation(&verified, expected, [Vec::new(), vec![
        0, 255, 128,
    ]])
}

#[test]
fn four_regions_recover_nonpaired_guest_outputs() -> Result<(), String> {
    let profile = malbolge::current_profile();
    let cells = pair_source_cells(profile).ok_or("missing source phases")?;
    let mut operations = unbalanced_three_region_source();
    operations.insert(19, LinearOpcode::RelocateDataPointer);
    if operations.len() != 29 {
        return Err("four-region original geometry drifted".into());
    }
    let original = encode_linear_layout(profile, &operations)
        .map_err(|error| format!("independent four-j layout: {error:?}"))?;
    let expected =
        replay_relocation::<9>(original.source(), vec![255, 0, 128])?;
    if proposed_output_stream(&operations, &cells) != Some(expected) {
        return Err(
            "four-region preview disagrees with independent guest".into()
        );
    }
    let _proof = require_original_layout(&operations, &cells, expected)?;
    verify_four_region_budgeted_proposal(profile, &cells, expected)?;
    let published =
        verified_four_split_relocation_output_layout(profile, expected, &cells)
            .ok_or("production four-region fallback missed verified guest")?;
    if source_jump_count(published.source())? != 4 {
        return Err("production four-region relocation count drifted".into());
    }
    refuse_forged_output(&operations, &cells, expected, 4)
}

#[test]
fn four_regions_recover_nonzero_first_reused_outputs() -> Result<(), String> {
    let profile = malbolge::current_profile();
    let cells = pair_source_cells(profile).ok_or("missing source phases")?;
    // Move the initial zero output into an existing read-only data stride.
    // This preserves nine real guest outputs and four live j instructions,
    // but the first observable byte now comes from a relocated data write.
    let mut operations = unbalanced_three_region_source();
    operations.insert(19, LinearOpcode::RelocateDataPointer);

    if operations.len() != 29
        || operations.first() != Some(&LinearOpcode::OutputByte)
        || operations.get(15) != Some(&LinearOpcode::NoOperation)
    {
        return Err("independent nonzero-first source geometry drifted".into());
    }
    *operations.first_mut().ok_or("missing initial output")? =
        LinearOpcode::NoOperation;
    *operations.get_mut(15).ok_or("missing read-only stride")? =
        LinearOpcode::OutputByte;
    let expected = [0x42, 0x42, 0x03, 0x03, 0xb7, 0xb7, 0xff, 0xb9, 0xa9];
    let raw = positional_witness(&operations, &cells, Vec::new(), expected)?;
    if proposed_output_stream(&operations, &cells) != Some(expected) {
        return Err("independent nonzero-first preview drifted".into());
    }
    let _proof = require_original_layout(&operations, &cells, expected)?;
    let layout =
        verified_four_split_relocation_output_layout(profile, expected, &cells)
            .ok_or("nonzero-first four-region search missed real guest")?;
    if layout.source().len() != raw.len()
        || source_jump_count(layout.source())? != 4
    {
        return Err("nonzero-first four-region geometry drifted".into());
    }
    require_disjoint_writes(&layout)?;
    refuse_forged_output(&operations, &cells, expected, 2)?;
    replay_recovered_relocation(&layout, expected, [Vec::new(), vec![
        255, 0, 128,
    ]])
}

#[test]
fn four_regions_recover_uneven_split_with_extra_early_stride()
-> Result<(), String> {
    let profile = malbolge::current_profile();
    let cells = pair_source_cells(profile).ok_or("missing source phases")?;
    // A source-independent extra no-op after the first j shifts both later
    // data relocations. The existing 3*N+2 fixed geometry cannot express it.
    let mut operations = unbalanced_three_region_source();
    operations.insert(19, LinearOpcode::RelocateDataPointer);
    operations.insert(9, LinearOpcode::NoOperation);

    let expected = [0, 0x41, 0x41, 0x8a, 0xc4, 0xc4, 0x8a, 0xc6, 0x86];
    let raw = positional_witness(&operations, &cells, vec![255], expected)?;
    if raw.len() != 30
        || proposed_output_stream(&operations, &cells) != Some(expected)
    {
        return Err(
            "independent uneven split geometry or preview drifted".into()
        );
    }
    let _proof = require_original_layout(&operations, &cells, expected)?;
    let recovered =
        verified_four_split_relocation_output_layout(profile, expected, &cells)
            .ok_or("four-region search missed uneven live relocations")?;
    if recovered.source().len() != raw.len()
        || source_jump_count(recovered.source())? != 4
    {
        return Err("uneven four-region recovery geometry drifted".into());
    }
    refuse_forged_output(&operations, &cells, expected, 3)?;
    replay_recovered_relocation(&recovered, expected, [Vec::new(), vec![
        255, 0, 128,
    ]])
}

#[test]
fn four_regions_recover_output_at_terminal_source_cell() -> Result<(), String> {
    let profile = malbolge::current_profile();
    let cells = pair_source_cells(profile).ok_or("missing source phases")?;
    // Move one repeated output to the final source cell before halt. This
    // changes the loader tail seed, so the guest is independently re-run.
    let mut operations = unbalanced_three_region_source();
    operations.insert(19, LinearOpcode::RelocateDataPointer);
    operations.insert(9, LinearOpcode::NoOperation);
    if operations.len() != 30
        || operations.get(12) != Some(&LinearOpcode::OutputByte)
        || operations.get(28) != Some(&LinearOpcode::NoOperation)
    {
        return Err(String::from("unexpected independent source geometry"));
    }
    *operations.get_mut(12).ok_or("missing repeated output")? =
        LinearOpcode::NoOperation;
    *operations.get_mut(28).ok_or("missing terminal output")? =
        LinearOpcode::OutputByte;

    let expected = [0x00, 0x41, 0x8a, 0xce, 0xce, 0x0b, 0xbb, 0x09, 0x09];
    let raw = positional_witness(&operations, &cells, vec![255], expected)?;
    if proposed_output_stream(&operations, &cells) != Some(expected) {
        return Err("terminal-output preview drifted".into());
    }
    let _proof = require_original_layout(&operations, &cells, expected)?;
    let recovered =
        verified_four_split_relocation_output_layout(profile, expected, &cells)
            .ok_or("four-region proposal omitted a terminal output seed")?;
    if recovered.source().len() != raw.len() {
        return Err("terminal-output source length drifted".into());
    }
    verify_arithmetic_terminal_replay(profile, &recovered, expected, b'<')?;
    refuse_forged_output(&operations, &cells, expected, 4)
}

// Both independent source shapes must pass the same publisher and VM checks.
fn verify_arithmetic_terminal_replay(
    profile: &'static ProfileDescriptor,
    layout: &LinearLayout,
    expected: [u8; 9],
    terminal: u8,
) -> Result<(), String> {
    let source_length = layout.source().len();
    let decoded = layout
        .source()
        .iter()
        .enumerate()
        .map(|(index, &byte)| {
            malbolge::decode_profile_instruction(
                u32::from(byte),
                u32::try_from(index).unwrap_or(u32::MAX),
            )
        })
        .collect::<Vec<_>>();
    if decoded.iter().filter(|&&op| op == Some(b'j')).count() != 4
        || decoded.get(source_length.saturating_sub(2)) != Some(&Some(terminal))
    {
        return Err(String::from(
            "recovered four-region opcode identity drifted",
        ));
    }
    if layout
        .data_write_positions()
        .iter()
        .flatten()
        .any(|&address| {
            !usize::try_from(address).is_ok_and(|index| index >= source_length)
        })
    {
        return Err(String::from("recovered guest wrote into its source"));
    }
    for input in [Vec::new(), vec![255, 0, 128]] {
        let mut vm =
            ProfileMachine::from_source(profile, layout.source(), input)
                .map_err(|error| format!("recovered VM load: {error:?}"))?;
        if !matches!(vm.run(source_length),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == source_length)
            || vm.output() != expected
            || vm.input_consumed() != 0
        {
            return Err(String::from(
                "arithmetic-terminal guest replay drifted",
            ));
        }
    }
    Ok(())
}

fn verify_arithmetic_terminal_source(
    profile: &'static ProfileDescriptor,
    operations: &[LinearOpcode],
    cells: &[[u8; 6]],
    witness: ([u8; 9], u8),
) -> Result<(), String> {
    let (expected, terminal) = witness;
    let (observed, raw) = unbalanced_guest_oracle(profile, operations, cells)?;
    if observed != expected
        || proposed_output_stream(operations, cells) != Some(expected)
    {
        return Err(String::from("independent source oracle mismatch"));
    }
    if verified_output_stream_layout(profile, operations, expected, cells)
        .is_none()
    {
        return Err(String::from("independent publisher rejected source"));
    }
    let recovered =
        verified_four_split_relocation_output_layout(profile, expected, cells)
            .ok_or("four-region arithmetic-terminal search missed source")?;
    if recovered.source().len() != raw.len() {
        return Err(String::from("recovered source length drifted"));
    }
    verify_arithmetic_terminal_replay(profile, &recovered, expected, terminal)?;
    let mut forged = expected;
    *forged.get_mut(3).ok_or("missing forged output")? ^= 1;
    if verified_output_stream_layout(profile, operations, forged, cells)
        .is_some()
    {
        return Err(String::from("forged output unexpectedly accepted"));
    }
    Ok(())
}

#[test]
fn four_regions_recover_arithmetic_terminal_seeds() -> Result<(), String> {
    let profile = malbolge::current_profile();
    let cells = pair_source_cells(profile).ok_or("missing source phases")?;
    // Both terminal writes change the loader seed of the earlier guest data.
    for (terminal, expected, decoded) in [
        (
            LinearOpcode::CrazyData,
            [0x00, 0x38, 0x38, 0x8a, 0xb5, 0xb5, 0xb1, 0x88, 0xb0],
            b'p',
        ),
        (
            LinearOpcode::RotateData,
            [0x00, 0x41, 0x41, 0x8a, 0xb5, 0xb5, 0x8a, 0xc6, 0x8a],
            b'*',
        ),
    ] {
        let mut operations = unbalanced_three_region_source();
        operations.insert(19, LinearOpcode::RelocateDataPointer);
        operations.insert(9, LinearOpcode::NoOperation);
        if operations.len() != 30 {
            return Err(String::from("unexpected shifted split geometry"));
        }
        *operations
            .get_mut(28)
            .ok_or("missing terminal source cell")? = terminal;
        verify_arithmetic_terminal_source(
            profile,
            &operations,
            &cells,
            (expected, decoded),
        )?;
    }
    Ok(())
}

#[test]
fn four_regions_recover_compact_arithmetic_terminal_seed() -> Result<(), String>
{
    let profile = malbolge::current_profile();
    let cells = pair_source_cells(profile).ok_or("missing source phases")?;
    // The compact split has no extra stride; a terminal rotate changes
    // the expansion seed without changing the nine output instructions.
    let mut operations = unbalanced_three_region_source();
    operations.insert(19, LinearOpcode::RelocateDataPointer);
    if operations.len() != 29 {
        return Err(String::from("unexpected compact split geometry"));
    }
    *operations
        .get_mut(27)
        .ok_or("missing terminal source cell")? = LinearOpcode::RotateData;
    verify_arithmetic_terminal_source(
        profile,
        &operations,
        &cells,
        ([0x00, 0x42, 0x42, 0x03, 0xc6, 0xc6, 0xa5, 0x18, 0xff], b'*'),
    )
}

fn verify_relocation_write_proof(
    operations: &[LinearOpcode],
    cells: &[[u8; 6]],
    raw: &[u8],
    witness: ([u8; 12], usize),
) -> Result<(), String> {
    let (expected, count) = witness;
    let original = require_original_layout(operations, cells, expected)?;
    if original.source() != raw
        || original.data_write_positions().iter().flatten().count() != 12
        || operations
            .iter()
            .filter(|&&op| op == LinearOpcode::RelocateDataPointer)
            .count()
            != count
    {
        return Err("independent relocation write proof drifted".into());
    }
    Ok(())
}

#[test]
fn five_relocations_recover_twelve_guest_outputs() -> Result<(), String> {
    let profile = malbolge::current_profile();
    let cells = pair_source_cells(profile).ok_or("missing source phases")?;
    // Twelve genuine outputs span five data regions; this source is built
    // from positional decoder cells, not from the proposed search grammar.
    let mut operations = Vec::new();
    for index in 0usize..12 {
        if index < 5 {
            operations.push(LinearOpcode::RelocateDataPointer);
        }
        operations.extend([LinearOpcode::CrazyData, LinearOpcode::OutputByte]);
    }
    operations.push(LinearOpcode::Halt);

    let expected = [
        0x41, 0x47, 0x5a, 0x25, 0x25, 0x4d, 0x32, 0x18, 0x5a, 0x25, 0x25, 0x4d,
    ];
    let raw = positional_witness(&operations, &cells, Vec::new(), expected)?;
    verify_relocation_write_proof(&operations, &cells, &raw, (expected, 5))?;
    let recovered =
        verified_relocated_write_layout(profile, expected, &cells, 5)
            .ok_or("five-region proposer missed independent guest")?;
    if recovered.source() != raw
        || recovered.data_write_positions().iter().flatten().count() != 12
    {
        return Err("five-region exact write proof drifted".into());
    }
    let published = verified_short_output_layout(profile, expected, &cells)
        .ok_or("production twelve-byte bridge missed a verified guest")?;
    if published.data_write_positions().iter().flatten().count() == 0 {
        return Err("production twelve-byte bridge has no guest writes".into());
    }
    refuse_forged_output(&operations, &cells, expected, 5)?;
    replay_recovered_relocation(&recovered, expected, [Vec::new(), vec![
        0, 255, 128,
    ]])
}

fn first_expanded_word_oracle(
    profile: &'static ProfileDescriptor,
) -> Result<FirstExpandedWordEvidence, String> {
    let mut operations = vec![LinearOpcode::NoOperation; 7];
    operations.extend([
        LinearOpcode::RelocateDataPointer,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
    ]);
    operations.resize(33, LinearOpcode::NoOperation);
    operations.push(LinearOpcode::Halt);
    if operations.len() != 34 {
        return Err(String::from("unexpected first expanded geometry"));
    }
    let oracle = encode_linear_layout(profile, &operations)
        .map_err(|error| format!("independent layout: {error:?}"))?;
    if oracle.source().get(7) != Some(&33) {
        return Err(String::from("unexpected oracle relocation"));
    }
    let word = super::super::layout::unwritten_loader_word(
        oracle.source(),
        oracle.source().len(),
        profile,
    )
    .map_err(|error| format!("independent loader word: {error:?}"))?;
    let expected = [malbolge::profile_low_byte(malbolge::profile_crazy(
        word,
        0,
        profile.word_trits(),
    ))];
    Ok((operations, expected))
}

fn refuse_overlapping_oracle(
    profile: &'static ProfileDescriptor,
    operations: Vec<LinearOpcode>,
) -> Result<(), String> {
    let mut overlapping_operations = operations;
    if overlapping_operations.pop() != Some(LinearOpcode::Halt) {
        return Err(String::from("missing original halt"));
    }
    overlapping_operations.push(LinearOpcode::NoOperation);
    overlapping_operations.push(LinearOpcode::Halt);
    if encode_linear_layout(profile, &overlapping_operations).is_ok() {
        return Err(String::from("overlapping oracle admitted"));
    }
    Ok(())
}

#[test]
fn first_expanded_word_is_a_valid_state_space_relocation() -> Result<(), String>
{
    let profile = malbolge::current_profile();
    let cells =
        pair_source_cells(profile).ok_or("missing positional encodings")?;
    let (operations, expected) = first_expanded_word_oracle(profile)?;
    let mut preview_cells = cells.clone();
    for cell in &mut preview_cells {
        cell[4] = cell[0];
    }
    let mut tails = BTreeMap::new();
    let memory = cached_output_tail(&preview_cells, &mut tails, 34, 67)
        .ok_or("missing expanded memory preview")?;
    let geometry = SearchGeometry {
        memory,
        prefix: 7,
        prefix_outputs: 0,
        source_length: 34,
    };
    let proposed = proposed_geometry_with_budget(
        &cells,
        StraightSearchSpec {
            geometry: &geometry,
            step_budget: MAX_STEPS_PER_GEOMETRY,
            terminal: TerminalSuffix::Noop,
        },
        expected,
    )
    .ok_or("first expanded word was incorrectly excluded")?;
    let verified =
        verified_output_stream_layout(profile, &proposed, expected, &cells)
            .ok_or("proposed geometry failed independent layout/VM checks")?;
    if verified.source().get(7) != Some(&33) || verified.source().len() != 34 {
        return Err(String::from("verified first expanded word changed"));
    }
    // The same operand may not point into the source when it grows by one.
    let overlapping = SearchGeometry {
        memory,
        prefix: 7,
        prefix_outputs: 0,
        source_length: 35,
    };
    if proposed_geometry_with_budget(
        &cells,
        StraightSearchSpec {
            geometry: &overlapping,
            step_budget: MAX_STEPS_PER_GEOMETRY,
            terminal: TerminalSuffix::Noop,
        },
        expected,
    )
    .is_some()
    {
        return Err(String::from("overlapping source admitted"));
    }
    refuse_overlapping_oracle(profile, operations)
}

#[test]
fn six_live_relocations_recover_twelve_guest_outputs() -> Result<(), String> {
    let profile = malbolge::current_profile();
    let cells = pair_source_cells(profile).ok_or("missing decoder phases")?;
    // Six independently read loader operands change the data path between
    // real arithmetic/output effects. The source geometry was selected
    // separately, without relying on the relocation-count proposer.
    let mut operations = vec![LinearOpcode::NoOperation];
    operations.push(LinearOpcode::RelocateDataPointer);
    let splits = 0x195usize;
    for index in 0usize..12 {
        if index > 0 && splits & (1usize << index.saturating_sub(1)) != 0 {
            operations.push(LinearOpcode::RelocateDataPointer);
        }
        operations.extend([LinearOpcode::CrazyData, LinearOpcode::OutputByte]);
    }
    operations.push(LinearOpcode::Halt);

    let expected = [62, 11, 74, 41, 92, 50, 83, 80, 61, 10, 73, 49];
    let raw = positional_witness(&operations, &cells, Vec::new(), expected)?;
    let independently_encoded = encode_linear_layout(profile, &operations)
        .map_err(|error| format!("independent six-region layout: {error:?}"))?;
    if independently_encoded.source() != raw {
        return Err("independent six-region source encoding drifted".into());
    }
    verify_relocation_write_proof(&operations, &cells, &raw, (expected, 6))?;
    let recovered =
        verified_relocated_write_layout(profile, expected, &cells, 6)
            .ok_or("six-region proposer missed independent guest")?;
    if recovered.source() != raw {
        return Err("six-region exact source identity drifted".into());
    }
    let published = verified_short_output_layout(profile, expected, &cells)
        .ok_or("production bridge missed independently admitted stream")?;
    replay_recovered_relocation(&published, expected, [Vec::new(), vec![
        0, 255, 128,
    ]])?;
    refuse_forged_output(&operations, &cells, expected, 7)?;
    replay_recovered_relocation(&recovered, expected, [Vec::new(), vec![
        0, 255, 128,
    ]])
}

#[test]
fn paired_relocation_rejects_real_repeated_data_address() -> Result<(), String>
{
    let profile = malbolge::current_profile();
    let cells = pair_source_cells(profile).ok_or("missing decoder phases")?;
    let operations = [
        LinearOpcode::RelocateDataPointer,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::RelocateDataPointer,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::RelocateDataPointer,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::Halt,
    ];
    let source = operations
        .iter()
        .enumerate()
        .map(|(position, &op)| {
            cells
                .get(position)?
                .get(super::super::pair_opcode_slot(op)?)
                .copied()
        })
        .collect::<Option<Vec<_>>>()
        .ok_or("missing independent source bytes")?;
    let mut vm = ProfileMachine::from_source(profile, &source, Vec::new())
        .map_err(|error| format!("independent source: {error:?}"))?;
    let mut write_addresses = Vec::new();
    for op in operations {
        if op == LinearOpcode::CrazyData {
            write_addresses.push(vm.registers().data_pointer);
        }
        let _outcome = vm.step().map_err(|error| format!("VM: {error:?}"))?;
    }
    if write_addresses != [41, 73, 73] {
        return Err(format!("unexpected write addresses: {write_addresses:?}"));
    }
    let (first_base, tail) = paired_write_source(0, 3, 3, &cells)
        .ok_or("missing paired geometry")?;
    let geometry = RelocatedWriteGeometry {
        first_base,
        memory_words: usize::try_from(profile.memory_words())
            .map_err(|error| error.to_string())?,
        profile,
        source: &tail,
    };
    if geometry.operand_words::<3>(0b11).is_some()
        || geometry.operand_words::<1>(0).is_none()
    {
        return Err(String::from("virgin loader address guard drifted"));
    }
    Ok(())
}
