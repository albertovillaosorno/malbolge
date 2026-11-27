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
//   - Verified, unreachable graphical source tails that seed guest data.
// - Must-Not:
//   - Execute trailing cells or claim complete signed-EOF C conversion.
// - Allows:
//   - Inputs: exact two-cell loader suffix after a reached halt.
//   - Outputs: admitted layout and traced N15 expanded-memory rotation.
//   - Side effects: finite normative profile VM executions.
// - Split-When:
//   - Dynamic guest constants and return-to-operand layout are synthesized.
// - Merge-When:
//   - A general verified linker subsumes dead source loader-data cells.
// - Summary:
//   - Source-loaded operand words can survive an earlier real guest halt.

//! The byte operands come from the actual loader, not an injected VM state.

use malbolge::{ProfileMemoryRead, Termination, profile_crazy, profile_rotate};

use super::*;

fn check(condition: bool, message: &str) -> Result<(), String> {
    if condition {
        Ok(())
    } else {
        Err(message.to_owned())
    }
}

fn set<T>(cells: &mut [T], index: usize, value: T) -> Result<(), String> {
    *cells.get_mut(index).ok_or("missing planned source cell")? = value;
    Ok(())
}

fn graphical(position: u32) -> Result<u8, String> {
    (33..=126u8)
        .find(|&byte| {
            decode_profile_instruction(u32::from(byte), position) == Some(b'o')
        })
        .ok_or_else(|| format!("no graphical no-op at {position}"))
}

fn halted_seed_plan() -> Result<Vec<LinearOpcode>, String> {
    let mut operations = vec![LinearOpcode::NoOperation; 91];
    // The decoder admits I as o at 89 and y as input at 90, but neither
    // instruction executes. Both are loadable source data for N15 expansion.
    for (position, opcode) in [
        (40, LinearOpcode::RelocateDataPointer),
        (41, LinearOpcode::RotateData),
        (42, LinearOpcode::OutputByte),
        (88, LinearOpcode::Halt),
        (89, LinearOpcode::SkippedDataByte { byte: 73 }),
        (90, LinearOpcode::SkippedDataByte { byte: 121 }),
    ] {
        set(&mut operations, position, opcode)?;
    }
    Ok(operations)
}

fn check_seed_layout(layout: &LinearLayout) -> Result<(), String> {
    let source = layout.source();
    check(source.len() == 91, "wrong source length")?;
    check(source.get(89..) == Some(b"Iy"), "wrong source suffix")?;
    // An executed j reads its own canonical cell (^ = 94), selecting
    // expanded address 95; its following * mutates precisely that word.
    check(source.get(40) == Some(&94), "wrong relocation opcode")?;
    check(
        layout.data_pointer_positions().get(41) == Some(&95),
        "wrong pointer",
    )?;
    check(
        layout.data_write_positions().get(41) == Some(&Some(95)),
        "wrong write",
    )?;
    let executed = layout.executed_code_positions();
    check(executed.last() == Some(&88), "wrong terminal code position")?;
    check(!executed.contains(&89), "first seed cell executed")?;
    check(!executed.contains(&90), "second seed cell executed")?;
    check(
        layout.encrypted_code_positions().len() == 88,
        "wrong encryption count",
    )
}

fn check_expanded_seed(
    machine: &ProfileMachine,
    source: &[u8],
) -> Result<[u32; 2], String> {
    let first = machine.memory_word(95).map_err(|error| error.to_string())?;
    let second = machine.memory_word(96).map_err(|error| error.to_string())?;
    let [left, right] = source.get(89..).ok_or("missing loader tail")? else {
        return Err(String::from("wrong loader tail width"));
    };
    let expanded: Vec<u32> = (0u32..6)
        .scan([u32::from(*left), u32::from(*right)], |words, _| {
            let [previous, current] = *words;
            let word = profile_crazy(previous, current, 15);
            *words = [current, word];
            Some(word)
        })
        .collect();
    check(
        expanded.get(4) == Some(&first),
        "first loader recurrence mismatch",
    )?;
    check(
        expanded.get(5) == Some(&second),
        "second loader recurrence mismatch",
    )?;
    check(
        [first, second] == [7_174_404, 121],
        "unexpected expanded seed words",
    )?;
    Ok([first, second])
}

fn check_seed_execution(source: &[u8], input: Vec<u8>) -> Result<(), String> {
    let profile = current_profile();
    let mut machine = ProfileMachine::from_source(profile, source, input)
        .map_err(|error| error.to_string())?;
    let [first, second] = check_expanded_seed(&machine, source)?;
    let mut traces = Vec::new();
    let outcome = machine
        .run_traced(89, &mut |trace| traces.push(*trace))
        .map_err(|error| error.to_string())?;
    check(
        outcome
            == RunOutcome::Terminated {
                reason: Termination::HaltInstruction,
                steps: 89,
            },
        "wrong seed guest termination",
    )?;
    check(traces.len() == 89, "wrong trace length")?;
    let rotation = traces.get(41).ok_or("missing rotation trace")?;
    check(
        rotation.memory_reads.data
            == Some(ProfileMemoryRead {
                address: 95,
                value: first,
            }),
        "wrong rotation operand",
    )?;
    check(rotation.decoded == Some(b'*'), "wrong rotation opcode")?;
    let rotated = profile_rotate(first, profile.word_modulus());
    let byte =
        u8::try_from(rotated & 255).map_err(|error| error.to_string())?;
    check(
        machine.memory_word(95) == Ok(rotated),
        "rotation did not write seed",
    )?;
    check(
        machine.memory_word(96) == Ok(second),
        "adjacent seed modified",
    )?;
    check(machine.output() == [byte], "rotation output differs")?;
    check(machine.input_consumed() == 0, "seed guest consumed input")
}

#[test]
fn halted_source_tail_drives_a_real_loader_expanded_rotation()
-> Result<(), String> {
    let operations = halted_seed_plan()?;
    let layout = encode_linear_layout(current_profile(), &operations)
        .map_err(|error| format!("trailing seed layout: {error:?}"))?;
    check_seed_layout(&layout)?;
    for input in [Vec::new(), vec![0, 128, 255]] {
        check_seed_execution(layout.source(), input)?;
    }
    Ok(())
}

#[test]
fn only_two_loader_data_cells_may_follow_a_reached_halt() -> Result<(), String>
{
    let profile = current_profile();
    let valid = halted_seed_plan()?;
    let encoded = encode_linear_layout(profile, &valid)
        .map_err(|error| format!("valid seed tail: {error:?}"))?
        .source()
        .to_vec();
    let identity = LinearProfileIdentity {
        fingerprint: profile.fingerprint(),
        id: profile.id(),
    };
    let mut forged = encoded;
    set(&mut forged, 90, 120)?;
    check(
        admit_linear_layout(profile, &valid, &forged, identity)
            == Err(LinearLayoutError::DecodeMismatch { position: 90 }),
        "forged tail admitted",
    )?;
    let single = valid.get(..90).ok_or("missing single-tail plan")?;
    check(
        encode_linear_layout(profile, single).is_err(),
        "single seed admitted",
    )?;
    let mut three = valid.clone();
    three.push(LinearOpcode::SkippedDataByte { byte: 73 });
    check(
        encode_linear_layout(profile, &three).is_err(),
        "three seeds admitted",
    )?;
    for (position, opcode, expected) in [
        (
            90,
            LinearOpcode::SkippedDataByte { byte: 127 },
            LinearLayoutError::NoEncoding { position: 90 },
        ),
        (87, LinearOpcode::Halt, LinearLayoutError::EarlyHalt {
            position: 87,
        }),
        (
            50,
            LinearOpcode::SkippedDataByte { byte: 73 },
            LinearLayoutError::JumpPathUnsupported,
        ),
    ] {
        let mut altered = valid.clone();
        set(&mut altered, position, opcode)?;
        check(
            encode_linear_layout(profile, &altered) == Err(expected),
            &format!("wrong rejection for modified position {position}"),
        )?;
    }
    Ok(())
}

fn logical_prefix(
    operations: &[LinearOpcode],
    length: usize,
) -> Result<Vec<PaddedForwardStep>, String> {
    Ok(operations
        .get(..length)
        .ok_or("missing logical source prefix")?
        .iter()
        .copied()
        .map(PaddedForwardStep::Instruction)
        .collect())
}

fn check_padded_seed(
    padded: &layout::PaddedForwardLayout,
    manual: &LinearLayout,
    logical_length: usize,
) -> Result<(), String> {
    check(
        padded.layout() == manual,
        "padded and manual layouts differ",
    )?;
    check(
        padded.logical_code_positions().len() == logical_length,
        "wrong logical length",
    )?;
    check(
        padded.source_cell_origins().get(logical_length..)
            == Some(&[
                PaddedCellOrigin::LoaderSeed,
                PaddedCellOrigin::LoaderSeed,
            ]),
        "wrong loader seed origins",
    )?;
    verify_bidirectional_source_map(padded)
}

#[test]
fn padded_planner_keeps_loader_seeds_outside_reached_logical_steps()
-> Result<(), String> {
    let profile = current_profile();
    let manually_planned = halted_seed_plan()?;
    let logical = logical_prefix(&manually_planned, 89)?;
    let padded = layout::encode_auto_padded_forward_layout_with_loader_seed(
        profile, &logical, *b"Iy",
    )
    .map_err(|error| format!("padded seed plan: {error:?}"))?;
    let manual = encode_linear_layout(profile, &manually_planned)
        .map_err(|error| format!("manual seed plan: {error:?}"))?;
    check_padded_seed(&padded, &manual, 89)?;
    check(
        padded.operations() == manually_planned,
        "padded operation mismatch",
    )?;
    check(
        padded.logical_code_positions().last() == Some(&88),
        "wrong logical halt",
    )?;
    let mut vm =
        ProfileMachine::from_source(profile, padded.layout().source(), vec![
            255,
        ])
        .map_err(|error| error.to_string())?;
    verify_execution_witness(&mut vm, padded.layout())?;
    check(vm.input_consumed() == 0, "padded seed guest consumed input")?;
    // The same fixed loader tail must be available to online relocation.
    let mut auto = logical;
    set(&mut auto, 40, PaddedForwardStep::AutoRelocate)?;
    let automatically_relocated =
        layout::encode_auto_padded_forward_layout_with_loader_seed(
            profile, &auto, *b"Iy",
        )
        .map_err(|error| format!("automatic seed relocation: {error:?}"))?;
    check_padded_seed(&automatically_relocated, &manual, 89)
}

fn check_minimal_padded_seed(
    logical: &[PaddedForwardStep],
    seed: [u8; 2],
) -> Result<(), String> {
    let profile = current_profile();
    let safe = layout::encode_auto_padded_forward_layout_with_loader_seed(
        profile, logical, seed,
    )
    .map_err(|error| format!("minimal loader seed: {error:?}"))?;
    check(
        safe.layout().source().len() == 4,
        "wrong minimal source length",
    )?;
    check(
        safe.logical_code_positions() == [0, 1],
        "wrong minimal logical positions",
    )?;
    check(
        safe.source_cell_origins()
            == [
                PaddedCellOrigin::Logical(0),
                PaddedCellOrigin::Logical(1),
                PaddedCellOrigin::LoaderSeed,
                PaddedCellOrigin::LoaderSeed,
            ],
        "wrong minimal seed origins",
    )?;
    let mut guest =
        ProfileMachine::from_source(profile, safe.layout().source(), vec![])
            .map_err(|error| error.to_string())?;
    check(
        guest.run(2)
            == Ok(RunOutcome::Terminated {
                reason: Termination::HaltInstruction,
                steps: 2,
            }),
        "minimal seed guest did not halt",
    )
}

fn refuse_nonterminal_seed_paths(seed: [u8; 2]) -> Result<(), String> {
    let profile = current_profile();
    let wrong_terminal = [
        PaddedForwardStep::Instruction(LinearOpcode::Halt),
        PaddedForwardStep::Instruction(LinearOpcode::NoOperation),
    ];
    check(
        layout::encode_auto_padded_forward_layout_with_loader_seed(
            profile,
            &wrong_terminal,
            seed,
        ) == Err(LinearLayoutError::MissingHalt),
        "wrong terminal accepted",
    )?;
    let early_halt = [
        PaddedForwardStep::Instruction(LinearOpcode::Halt),
        PaddedForwardStep::Instruction(LinearOpcode::NoOperation),
        PaddedForwardStep::Instruction(LinearOpcode::Halt),
    ];
    check(
        layout::encode_auto_padded_forward_layout_with_loader_seed(
            profile,
            &early_halt,
            [graphical(3)?, graphical(4)?],
        ) == Err(LinearLayoutError::EarlyHalt { position: 0 }),
        "early halt accepted",
    )
}

#[test]
fn padded_loader_seed_api_rejects_unreachable_or_invalid_logical_paths()
-> Result<(), String> {
    let profile = current_profile();
    let logical = [
        PaddedForwardStep::Instruction(LinearOpcode::NoOperation),
        PaddedForwardStep::Instruction(LinearOpcode::Halt),
    ];
    let seed = [graphical(2)?, graphical(3)?];
    check_minimal_padded_seed(&logical, seed)?;
    let bad_byte = (33..=126u8)
        .find(|&byte| {
            !matches!(
                decode_profile_instruction(u32::from(byte), 2),
                Some(b'j' | b'i' | b'*' | b'p' | b'v' | b'o' | b'<' | b'/')
            )
        })
        .ok_or("no invalid graphical byte at position two")?;
    let [left, right] = seed;
    check(
        layout::encode_auto_padded_forward_layout_with_loader_seed(
            profile,
            &logical,
            [bad_byte, right],
        ) == Err(LinearLayoutError::NoEncoding { position: 2 }),
        "invalid graphical seed accepted",
    )?;
    let [first, second] = logical;
    check(
        encode_auto_padded_forward_layout(profile, &[
            first,
            second,
            PaddedForwardStep::Instruction(LinearOpcode::SkippedDataByte {
                byte: u32::from(left),
            }),
            PaddedForwardStep::Instruction(LinearOpcode::SkippedDataByte {
                byte: u32::from(right),
            }),
        ]) == Err(LinearLayoutError::JumpPathUnsupported),
        "logical seed data accepted",
    )?;
    refuse_nonterminal_seed_paths(seed)
}

fn check_jump_origins(
    padded: &layout::PaddedForwardLayout,
    target: u32,
) -> Result<(), String> {
    let position =
        usize::try_from(target).map_err(|error| error.to_string())?;
    let after_target = target.checked_add(1).ok_or("target overflow")?;
    check(
        padded.operations().len()
            == position.checked_add(4).ok_or("length overflow")?,
        "wrong jumped source length",
    )?;
    check(
        padded.logical_code_positions() == [0, target, after_target],
        "wrong jumped logical positions",
    )?;
    let origins = padded.source_cell_origins();
    check(
        origins.first() == Some(&PaddedCellOrigin::Logical(0)),
        "wrong jump origin",
    )?;
    check(
        origins
            .get(1..position)
            .ok_or("missing padding")?
            .iter()
            .all(|origin| *origin == PaddedCellOrigin::SkippedPadding),
        "wrong padding origins",
    )?;
    check(
        origins.get(position..)
            == Some(&[
                PaddedCellOrigin::Logical(1),
                PaddedCellOrigin::Logical(2),
                PaddedCellOrigin::LoaderSeed,
                PaddedCellOrigin::LoaderSeed,
            ]),
        "wrong post-jump origin sequence",
    )?;
    verify_bidirectional_source_map(padded)
}

// A forward-jump gap and a post-halt loader suffix are different kinds
// of unreachable source cells. Both must retain their exact provenance.
#[test]
fn loader_seed_provenance_does_not_confuse_forward_jump_gaps()
-> Result<(), String> {
    let logical = [
        PaddedForwardStep::Jump,
        PaddedForwardStep::Instruction(LinearOpcode::NoOperation),
        PaddedForwardStep::Instruction(LinearOpcode::Halt),
    ];
    let source_byte = (33..=126u32)
        .find(|&byte| decode_profile_instruction(byte, 0) == Some(b'i'))
        .ok_or("no inverse graphical first-instruction jump")?;
    let target = source_byte.checked_add(1).ok_or("jump target overflow")?;
    let first_seed =
        graphical(target.checked_add(2).ok_or("seed address overflow")?)?;
    let second_seed =
        graphical(target.checked_add(3).ok_or("seed address overflow")?)?;
    for profile in [current_profile(), historical_profile()] {
        let padded =
            layout::encode_auto_padded_forward_layout_with_loader_seed(
                profile,
                &logical,
                [first_seed, second_seed],
            )
            .map_err(|error| format!("jumped loader seed: {error:?}"))?;
        check_jump_origins(&padded, target)?;
        let mut vm = ProfileMachine::from_source(
            profile,
            padded.layout().source(),
            vec![0, 255],
        )
        .map_err(|error| format!("jumped guest load: {error:?}"))?;
        verify_execution_witness(&mut vm, padded.layout())?;
        check(vm.input_consumed() == 0, "jumped seed guest consumed input")?;
        check(vm.output().is_empty(), "jumped seed guest emitted output")?;
    }
    Ok(())
}

fn final_relocation_plan() -> Result<Vec<LinearOpcode>, String> {
    let mut operations = vec![LinearOpcode::NoOperation; 130];
    set(&mut operations, 126, LinearOpcode::RelocateDataPointer)?;
    set(&mut operations, 127, LinearOpcode::Halt)?;
    for position in [128u32, 129] {
        let index =
            usize::try_from(position).map_err(|error| error.to_string())?;
        set(&mut operations, index, LinearOpcode::SkippedDataByte {
            byte: u32::from(graphical(position)?),
        })?;
    }
    Ok(operations)
}

fn check_terminal_relocation_planner(
    profile: &'static malbolge::ProfileDescriptor,
    logical: &[PaddedForwardStep],
    with_seed: &LinearLayout,
) -> Result<(), String> {
    let seed: [u8; 2] = with_seed
        .source()
        .get(128..)
        .ok_or("missing terminal seed")?
        .try_into()
        .map_err(|error| format!("wrong terminal seed width: {error}"))?;
    let planned = layout::encode_auto_padded_forward_layout_with_loader_seed(
        profile, logical, seed,
    )
    .map_err(|error| format!("padded final relocation: {error:?}"))?;
    check_padded_seed(&planned, with_seed, 128)?;
    let mut automatic = logical.to_vec();
    set(&mut automatic, 126, PaddedForwardStep::AutoRelocate)?;
    let auto = layout::encode_auto_padded_forward_layout_with_loader_seed(
        profile, &automatic, seed,
    )
    .map_err(|error| format!("terminal auto relocation: {error:?}"))?;
    check_padded_seed(&auto, with_seed, 128)?;
    // The exemption must not admit a relocation before an actual output.
    automatic.insert(
        127,
        PaddedForwardStep::Instruction(LinearOpcode::OutputByte),
    );
    check(
        layout::encode_auto_padded_forward_layout_with_loader_seed(
            profile,
            &automatic,
            [graphical(129)?, graphical(130)?],
        ) == Err(LinearLayoutError::UnsafeDataPlacement),
        "effectful relocation accepted",
    )
}

fn check_terminal_relocation_layout(
    with_seed: &LinearLayout,
) -> Result<(), String> {
    check(
        with_seed.executed_code_positions().last() == Some(&127),
        "wrong terminal relocation halt",
    )?;
    check(
        with_seed.data_pointer_positions().get(126) == Some(&126),
        "wrong terminal relocation entry",
    )?;
    check(
        with_seed
            .data_pointer_positions()
            .get(127)
            .is_some_and(|&pointer| pointer < 130),
        "wrong terminal pointer",
    )?;
    check(
        with_seed.data_write_positions().iter().flatten().count() == 0,
        "terminal relocation wrote data",
    )
}

fn check_terminal_relocation_run(
    profile: &'static malbolge::ProfileDescriptor,
    source: &[u8],
) -> Result<(), String> {
    let mut machine = ProfileMachine::from_source(profile, source, vec![255])
        .map_err(|error| format!("guest load: {error}"))?;
    check(
        machine.run(128)
            == Ok(RunOutcome::Terminated {
                reason: Termination::HaltInstruction,
                steps: 128,
            }),
        "terminal relocation guest did not halt",
    )?;
    check(
        machine.input_consumed() == 0,
        "terminal relocation guest consumed input",
    )?;
    check(
        machine.output().is_empty(),
        "terminal relocation guest emitted output",
    )
}

#[test]
fn final_relocation_before_halt_remains_safe_with_a_loader_seed()
-> Result<(), String> {
    // A trailing seed changes physical source length, not the last reached
    // instruction: j followed immediately by halt cannot alias a later read.
    let operations = final_relocation_plan()?;
    let prefix = operations
        .get(..128)
        .ok_or("missing terminal relocation prefix")?;
    let logical = logical_prefix(&operations, 128)?;
    for profile in [current_profile(), historical_profile()] {
        let without_seed = encode_linear_layout(profile, prefix)
            .map_err(|error| format!("unseeded final relocation: {error:?}"))?;
        let with_seed = encode_linear_layout(profile, &operations)
            .map_err(|error| format!("seeded final relocation: {error:?}"))?;
        check(
            with_seed.source().get(..128) == Some(without_seed.source()),
            "seed changed source prefix",
        )?;
        check_terminal_relocation_planner(profile, &logical, &with_seed)?;
        check_terminal_relocation_layout(&with_seed)?;
        for source in [without_seed.source(), with_seed.source()] {
            check_terminal_relocation_run(profile, source)?;
        }
    }
    Ok(())
}
