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
//   - Finite graphical one-cell bound for guarded-third-read continuation.
// - Must-Not:
//   - Treat a halted wrong-output path as a valid third-byte echo or C23.
// - Allows:
//   - Inputs: exact N15 layout, 104 source-valid single-cell candidates.
//   - Outputs: independent real-VM byte/EOF branch counterexamples.
//   - Side effects: isolated in-memory guest executions only.
// - Split-When:
//   - A general encrypted-revisit layout solver replaces this fixed bound.
// - Merge-When:
//   - Verified dynamic source-C guest control subsumes the local rejection.
// - Summary:
//   - Rejects one-cell repairs that fail to emit a guarded third input.

//! The fixed guarded third-input skeleton has no safe one-cell third echo.
//! This is a bound on one *specific* four-patch continuation, not a proof
//! that no larger guest source can emit the conditional third byte.

#[path = "../src/compiler/malbolge-layout/composition/lib.rs"]
pub mod layout;

use malbolge::{
    ProfileMachine, ProfileRegisters, RunOutcome, Termination, TraceInput,
    current_profile, decode_profile_instruction,
};

const THREE_READ_SITES: [(u32, TraceInput); 3] = [
    (53, TraceInput::Byte(3)),
    (63, TraceInput::Byte(4)),
    (101, TraceInput::Byte(5)),
];

struct PathOutcome {
    consumed: usize,
    halted: bool,
    output: Vec<u8>,
    read_sites: Vec<(u32, TraceInput)>,
}

type HaltedCandidate = (u32, u8, Vec<u8>);

#[derive(Default)]
struct SearchOutcome {
    accepted: Vec<(u32, u8)>,
    halted_three_reads: Vec<HaltedCandidate>,
    tried: usize,
}

fn graphical_opcode(position: u32, opcode: u8) -> Option<u8> {
    (33..=126u8).find(|byte| {
        decode_profile_instruction(u32::from(*byte), position) == Some(opcode)
    })
}

fn actual_path(memory: &[u32], input: Vec<u8>) -> Result<PathOutcome, String> {
    let mut vm = ProfileMachine::from_state(
        current_profile(),
        memory.to_vec(),
        input,
        ProfileRegisters::default(),
    )
    .map_err(|error| error.to_string())?;
    let mut read_sites = Vec::new();
    let result = vm.run_traced(220, &mut |step| {
        if let Some(value) = step.input {
            read_sites.push((step.before.registers.code_pointer, value));
        }
    });
    Ok(PathOutcome {
        consumed: vm.input_consumed(),
        halted: matches!(
            result,
            Ok(RunOutcome::Terminated {
                reason: Termination::HaltInstruction,
                ..
            })
        ),
        output: vm.output().to_vec(),
        read_sites,
    })
}

fn baseline_source() -> Result<Vec<u8>, String> {
    let profile = current_profile();
    let mut source =
        layout::build_second_input_guarded_third_read_source(profile)
            .map_err(|error| format!("guarded source: {error:?}"))?;
    // These four published negative-control edits suppress the encrypted
    // C104 halt, avoid C112's unintended indirect jump, then reserve a
    // C115 third-word output and C116 halt. C114 still fails on revisit.
    for (position, opcode) in
        [(104u32, b'o'), (112, b'p'), (115, b'<'), (116, b'v')]
    {
        let index =
            usize::try_from(position).map_err(|error| error.to_string())?;
        *source.get_mut(index).ok_or("missing continuation word")? =
            graphical_opcode(position, opcode)
                .ok_or("missing graphical continuation encoding")?;
    }
    Ok(source)
}

fn observe_candidate(
    memory: &[u32],
    position: u32,
    byte: u8,
    outcome: &mut SearchOutcome,
) -> Result<(), String> {
    outcome.tried = outcome.tried.checked_add(1).ok_or("candidate count")?;
    let path = actual_path(memory, vec![3, 4, 5])?;
    if path.halted && path.consumed == 3 {
        outcome
            .halted_three_reads
            .push((position, byte, path.output.clone()));
    }
    if !path.halted
        || path.output != [3, 154, 5]
        || path.read_sites != THREE_READ_SITES
    {
        return Ok(());
    }
    let eof = actual_path(memory, vec![3])?;
    if eof.halted
        && eof.output == [3, 30]
        && eof.consumed == 1
        && eof.read_sites
            == [(53, TraceInput::Byte(3)), (63, TraceInput::EndOfInput)]
    {
        outcome.accepted.push((position, byte));
    }
    Ok(())
}

fn patched_source_matches_loaded_image(
    source: &[u8],
    base: &[u32],
    position: usize,
    byte: u8,
) -> Result<(), String> {
    let mut candidate = source.to_vec();
    *candidate
        .get_mut(position)
        .ok_or("missing loader control word")? = byte;
    let loaded =
        ProfileMachine::from_source(current_profile(), &candidate, vec![])
            .map_err(|error| error.to_string())?;
    let actual = loaded.memory();
    if actual.len() != base.len() {
        return Err("loader control changed memory extent".into());
    }
    for (index, (&before, &after)) in base.iter().zip(actual).enumerate() {
        let expected = if index == position {
            u32::from(byte)
        } else {
            before
        };
        if after != expected {
            return Err(format!(
                "loader control changed word {index}: {after} != {expected}"
            ));
        }
    }
    Ok(())
}

#[test]
fn third_echo_candidate_loader_controls() -> Result<(), String> {
    let source = baseline_source()?;
    let loaded =
        ProfileMachine::from_source(current_profile(), &source, vec![])
            .map_err(|error| error.to_string())?;
    // Every candidate is before the final two recurrence seeds and the
    // byte offsets coincide with the VM's graphical source positions.
    if source.len() <= 116
        || !source.iter().all(|byte| (33..=126).contains(byte))
    {
        return Err(
            "candidate patching requires a contiguous graphical prefix".into(),
        );
    }
    let first = graphical_opcode(102, b'o').ok_or("missing first control")?;
    let last = graphical_opcode(114, b'v').ok_or("missing last control")?;
    for (position, byte) in [(102, first), (104, 123), (114, 97), (114, last)] {
        patched_source_matches_loaded_image(
            &source,
            loaded.memory(),
            position,
            byte,
        )?;
    }
    Ok(())
}

fn search_candidates(base: &[u32]) -> Result<SearchOutcome, String> {
    // Exhaust all loader-valid instruction encodings at C102..C114.
    // Only the final two source bytes seed high-memory expansion; these
    // edits leave it fixed. Patching the loaded source word is therefore
    // equivalent to reloading the same candidate, and avoids 104 complete
    // 15-trit memory expansions inside this bounded VM enumeration.
    let mut outcome = SearchOutcome::default();
    for position in 102..=114u32 {
        for byte in 33..=126u8 {
            let Some(first) =
                decode_profile_instruction(u32::from(byte), position)
            else {
                continue;
            };
            if !b"oijp*/<v".contains(&first) {
                continue;
            }
            let mut memory = base.to_vec();
            let index =
                usize::try_from(position).map_err(|error| error.to_string())?;
            *memory.get_mut(index).ok_or("missing candidate word")? =
                u32::from(byte);
            observe_candidate(&memory, position, byte, &mut outcome)?;
        }
    }
    Ok(outcome)
}

#[test]
fn no_single_cell_fix_restores_third_echo_and_second_eof() -> Result<(), String>
{
    let source = baseline_source()?;
    let loaded =
        ProfileMachine::from_source(current_profile(), &source, vec![])
            .map_err(|error| error.to_string())?;
    let base = loaded.memory();
    let baseline = actual_path(base, vec![3, 4, 5])?;
    if baseline.read_sites != THREE_READ_SITES
        || baseline.halted
        || baseline.output != [3, 154]
    {
        return Err(
            "four-patch baseline no longer reproduces the failed echo".into()
        );
    }
    let outcome = search_candidates(base)?;
    if outcome.tried != 104 {
        return Err(format!("expected 104 candidates, got {}", outcome.tried));
    }
    // These are the two deceptively halted candidates. The first fails
    // to output byte three; the second omits the second-byte marker.
    if outcome.halted_three_reads
        != [(104, 123, vec![3, 154]), (114, 97, vec![3, 5])]
    {
        return Err("three-read halted candidate census changed".into());
    }
    if !outcome.accepted.is_empty() {
        return Err("a legitimate echo needs guest proof".into());
    }
    Ok(())
}
