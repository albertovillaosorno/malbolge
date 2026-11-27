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
//   - Independent guest verification for an alternate terminal search shape.
// - Must-Not:
//   - Treat cached loader tails as proof of emitted machine code.
// - Allows:
//   - Inputs: a source-independent relocated byte-output guest.
//   - Outputs: exact proposed bytes and independently replayed guest source.
//   - Side effects: none.
// - Split-When:
//   - Terminal shape search becomes a separate verified synthesis engine.
// - Merge-When:
//   - The generalized search contract proves all terminal layout shapes.
// - Summary:
//   - A no-op before halt changes expanded memory without changing outputs.

use super::super::{
    ProfileMachine, RunOutcome, encode_linear_layout, pair_source_cells,
    proposed_output_stream,
};
use super::*;

const PREFIX: usize = 8;

type FrontierInput = ([Option<u32>; 4], usize, u32);

struct ReconstructedTerminal {
    expected: [u8; 4],
    operations: Vec<LinearOpcode>,
}

fn seeded_operations(terminal: TerminalSuffix) -> Vec<LinearOpcode> {
    let mut operations = vec![LinearOpcode::NoOperation; PREFIX];
    operations.extend([
        LinearOpcode::RelocateDataPointer,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::RotateData,
        LinearOpcode::OutputByte,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::RotateData,
        LinearOpcode::OutputByte,
        terminal.before_halt().0,
        LinearOpcode::Halt,
    ]);
    operations
}

fn relocation_word(cells: &[[u8; 6]], prefix: usize) -> Result<usize, String> {
    cells
        .get(prefix)
        .and_then(|cell| cell.get(1))
        .copied()
        .map(usize::from)
        .ok_or_else(|| "missing relocation cell".into())
}

// A loader preview is a proposal, not VM evidence. Bind its tail to
// the exact encoded trailer and refuse incomplete positional geometry.
fn terminal_loader_memory(
    cells: &[[u8; 6]],
    (prefix, source_length, trailer_slot): (usize, usize, usize),
) -> Result<Vec<u32>, String> {
    let end = relocation_word(cells, prefix)?
        .checked_add(source_length)
        .ok_or("loader preview extent overflow")?;
    let mut preview = cells.to_vec();
    for cell in &mut preview {
        let byte = *cell.get(trailer_slot).ok_or("missing trailer encoding")?;
        *cell.get_mut(4).ok_or("missing preview output slot")? = byte;
    }
    cached_output_tail(&preview, &mut BTreeMap::new(), source_length, end)
        .map(<[u32]>::to_vec)
        .ok_or_else(|| "missing exact loader memory".into())
}

fn terminal_replay<const N: usize>(
    source: &[u8],
    input: Vec<u8>,
) -> Result<[u8; N], String> {
    let mut vm =
        ProfileMachine::from_source(malbolge::current_profile(), source, input)
            .map_err(|error| format!("terminal VM load: {error:?}"))?;
    let outcome = vm
        .run(source.len())
        .map_err(|error| format!("terminal VM run: {error:?}"))?;
    let halt_steps = match outcome {
        RunOutcome::Terminated { steps, .. } => Some(steps),
        RunOutcome::BudgetExhausted { .. } => None,
    };
    if halt_steps != Some(source.len()) || vm.input_consumed() != 0 {
        return Err(format!(
            "terminal VM halt or input consumption drift: {outcome:?}"
        ));
    }
    vm.output()
        .try_into()
        .map_err(|error| format!("terminal output width: {error:?}"))
}

fn replay_terminal_controls<const N: usize>(
    source: &[u8],
    expected: [u8; N],
    inputs: [Vec<u8>; 2],
) -> Result<(), String> {
    for input in inputs {
        if terminal_replay(source, input)? != expected {
            return Err(format!(
                "independent terminal output differs from {expected:?}"
            ));
        }
    }
    Ok(())
}

fn forged_first_byte_refused<const N: usize>(
    operations: &[LinearOpcode],
    cells: &[[u8; 6]],
    mut expected: [u8; N],
) -> Result<(), String> {
    *expected.first_mut().ok_or("missing first output")? ^= 1;
    if verified_output_stream_layout(
        malbolge::current_profile(),
        operations,
        expected,
        cells,
    )
    .is_some()
    {
        return Err("forged first output passed normative proof".into());
    }
    Ok(())
}

fn reconstructed_terminal(
    terminal: TerminalSuffix,
    cells: &[[u8; 6]],
) -> Result<ReconstructedTerminal, String> {
    let operations = seeded_operations(terminal);
    let expected = proposed_output_stream::<4>(&operations, cells)
        .ok_or_else(|| String::from("seeded guest cannot execute"))?;
    let source_length = operations.len();
    let (_, slot) = terminal.before_halt();
    let memory = terminal_loader_memory(cells, (PREFIX, source_length, slot))?;
    let recovered = proposed_geometry(
        cells,
        &SearchGeometry {
            memory: &memory,
            prefix: PREFIX,
            prefix_outputs: 0,
            source_length,
        },
        expected,
        terminal,
    )
    .ok_or_else(|| format!("trailer search missed real guest {expected:?}"))?;
    Ok(ReconstructedTerminal {
        expected,
        operations: recovered,
    })
}

fn verify_terminal(
    terminal: TerminalSuffix,
    cells: &[[u8; 6]],
) -> Result<[u8; 4], String> {
    let profile = malbolge::current_profile();
    let ReconstructedTerminal {
        expected,
        operations: recovered,
    } = reconstructed_terminal(terminal, cells)?;
    let last = [terminal.before_halt().0, LinearOpcode::Halt];
    if recovered.get(recovered.len().saturating_sub(2)..) != Some(&last) {
        return Err(String::from("terminal geometry differs from proposal"));
    }
    let layout =
        verified_output_stream_layout(profile, &recovered, expected, cells)
            .ok_or_else(|| String::from("independent VM rejected candidate"))?;
    if layout.source().len() != recovered.len() {
        return Err(String::from("source length differs from guest"));
    }
    let writes = recovered
        .iter()
        .filter(|op| {
            matches!(op, LinearOpcode::CrazyData | LinearOpcode::RotateData)
        })
        .count();
    if layout.data_write_positions().iter().flatten().count() != writes {
        return Err(String::from("guest write count differs from proposal"));
    }
    forged_first_byte_refused(&recovered, cells, expected)?;
    Ok(expected)
}

#[test]
fn alternate_noop_terminal_reconstructs_real_guest() -> Result<(), String> {
    let profile = malbolge::current_profile();
    let cells = pair_source_cells(profile)
        .ok_or_else(|| String::from("missing positional encodings"))?;
    let expected = verify_terminal(TerminalSuffix::Noop, &cells)?;
    if expected != [92, 63, 17, 66] {
        return Err(format!("unexpected no-op guest output {expected:?}"));
    }
    let searched =
        verified_state_space_output_layout(profile, expected, &cells)
            .ok_or_else(|| {
                format!("full search missed no-op guest {expected:?}")
            })?;
    if searched.data_write_positions().iter().flatten().count() == 0 {
        return Err(String::from("full search omitted guest arithmetic"));
    }
    Ok(())
}

#[test]
fn post_output_arithmetic_terminals_have_independent_guest_witnesses()
-> Result<(), String> {
    let cells = pair_source_cells(malbolge::current_profile())
        .ok_or_else(|| String::from("missing positional encodings"))?;
    for (terminal, expected) in [
        (TerminalSuffix::Crazy, [89, 62, 9, 65]),
        (TerminalSuffix::Rotate, [84, 181, 249, 181]),
    ] {
        let observed = verify_terminal(terminal, &cells)?;
        if observed != expected {
            return Err(format!("unexpected guest output {observed:?}"));
        }
    }
    Ok(())
}

#[test]
fn completed_source_geometry_retries_after_rejected_layout()
-> Result<(), String> {
    // The first matching output state is only a proposal. It may fail
    // positional admission, while a later padded complete path succeeds.
    let cells = pair_source_cells(malbolge::current_profile())
        .ok_or_else(|| String::from("missing position encodings"))?;
    let memory = vec![0u32; 256];
    let geometry = SearchGeometry {
        memory: &memory,
        prefix: 0,
        prefix_outputs: 0,
        source_length: 12,
    };
    let mut examined = Vec::new();
    let accepted = proposed_geometry_with_budget_checked(
        &cells,
        StraightSearchSpec {
            geometry: &geometry,
            step_budget: MAX_STEPS_PER_GEOMETRY,
            terminal: TerminalSuffix::Noop,
        },
        [0],
        |operations| {
            examined.push(operations.to_vec());
            (examined.len() == 2).then(|| operations.to_vec())
        },
    )
    .ok_or_else(|| String::from("first rejected proposal stopped search"))?;
    let [first, second] = examined.as_slice() else {
        return Err(String::from("admission did not retry exactly once"));
    };
    if first == second || &accepted != second {
        return Err(String::from(
            "admission did not retry a distinct second path",
        ));
    }
    // Four failed independent admission attempts are a hard search budget,
    // not permission to publish a speculative guest transcript.
    let mut rejected = 0;
    let no_guest = proposed_geometry_with_budget_checked(
        &cells,
        StraightSearchSpec {
            geometry: &geometry,
            step_budget: MAX_STEPS_PER_GEOMETRY,
            terminal: TerminalSuffix::Noop,
        },
        [0],
        |_| {
            rejected += 1;
            None::<Vec<LinearOpcode>>
        },
    );
    if no_guest.is_some() || rejected != MAX_COMPLETION_CHECKS_PER_GEOMETRY {
        return Err(format!("rejection budget differed: {rejected}"));
    }
    Ok(())
}

#[test]
fn last_source_cell_completion_gets_a_bounded_verification_slot()
-> Result<(), String> {
    // A real output may occur at the last available body cell. Checking
    // four earlier output-complete paths must not prevent that alternate
    // source phase from reaching the independent admission callback.
    let cells = pair_source_cells(malbolge::current_profile())
        .ok_or_else(|| String::from("missing position encodings"))?;
    let memory = vec![0u32; 256];
    let geometry = SearchGeometry {
        memory: &memory,
        prefix: 0,
        prefix_outputs: 0,
        source_length: 12,
    };
    let last_body = geometry.source_length - 3;
    let mut examined = Vec::new();
    let accepted = proposed_geometry_with_budget_checked(
        &cells,
        StraightSearchSpec {
            geometry: &geometry,
            step_budget: MAX_STEPS_PER_GEOMETRY,
            terminal: TerminalSuffix::Noop,
        },
        [0],
        |operations| {
            examined.push(operations.to_vec());
            (operations.get(last_body) == Some(&LinearOpcode::OutputByte))
                .then(|| operations.to_vec())
        },
    )
    .ok_or_else(|| {
        String::from("early verification slots starved final body output")
    })?;
    let Some((_, early)) = examined.split_last() else {
        return Err(String::from("missing verification callbacks"));
    };
    if examined.len() != MAX_COMPLETION_CHECKS_PER_GEOMETRY
        || accepted.get(last_body) != Some(&LinearOpcode::OutputByte)
        || early.iter().any(|operations| {
            operations.get(last_body) == Some(&LinearOpcode::OutputByte)
        })
    {
        return Err(String::from(
            "final output did not receive the reserved callback",
        ));
    }
    Ok(())
}

#[test]
fn final_body_output_is_admitted_by_the_normative_guest_vm()
-> Result<(), String> {
    let profile = malbolge::current_profile();
    let cells = pair_source_cells(profile)
        .ok_or_else(|| String::from("missing graphical source cells"))?;
    let mut original = vec![LinearOpcode::NoOperation; PREFIX];
    original.push(LinearOpcode::RelocateDataPointer);
    original.extend([LinearOpcode::NoOperation; 4]);
    original.extend([
        LinearOpcode::OutputByte,
        LinearOpcode::NoOperation,
        LinearOpcode::Halt,
    ]);
    let expected = [0];
    let original_layout =
        verified_output_stream_layout(profile, &original, expected, &cells)
            .ok_or_else(|| String::from("last-body zero guest is not real"))?;
    let memory = terminal_loader_memory(&cells, (PREFIX, original.len(), 0))?;
    let geometry = SearchGeometry {
        memory: &memory,
        prefix: PREFIX,
        prefix_outputs: 0,
        source_length: original.len(),
    };
    let last_body = original.len() - 3;
    let mut checks = 0usize;
    let recovered = proposed_geometry_with_budget_checked(
        &cells,
        StraightSearchSpec {
            geometry: &geometry,
            step_budget: MAX_STEPS_PER_GEOMETRY,
            terminal: TerminalSuffix::Noop,
        },
        expected,
        |proposal| {
            checks += 1;
            (proposal.get(last_body) == Some(&LinearOpcode::OutputByte))
                .then(|| {
                    verified_output_stream_layout(
                        profile, proposal, expected, &cells,
                    )
                })
                .flatten()
        },
    )
    .ok_or_else(|| String::from("last-source-byte guest was not verified"))?;
    if checks != MAX_COMPLETION_CHECKS_PER_GEOMETRY
        || recovered.source().len() != original.len()
        || recovered.source() != original_layout.source()
    {
        return Err(String::from("normative final-body witness changed"));
    }
    Ok(())
}

#[test]
fn early_completion_can_pad_before_terminal() -> Result<(), String> {
    let steps = [
        SearchStep {
            operation: LinearOpcode::NoOperation,
            predecessor: 0,
        },
        SearchStep {
            operation: LinearOpcode::OutputByte,
            predecessor: 0,
        },
    ];
    let geometry = SearchGeometry {
        memory: &[],
        prefix: PREFIX,
        prefix_outputs: 0,
        source_length: PREFIX + 6,
    };
    let operations =
        reconstruct_path(&steps, 1, &geometry, TerminalSuffix::Noop)
            .ok_or_else(|| {
                String::from("completed output cannot pad to terminal")
            })?;
    if operations.get(PREFIX + 1..PREFIX + 4)
        != Some(&[
            LinearOpcode::OutputByte,
            LinearOpcode::NoOperation,
            LinearOpcode::NoOperation,
        ])
        || operations.last() != Some(&LinearOpcode::Halt)
    {
        return Err(String::from("early completion changed the output path"));
    }
    Ok(())
}

#[test]
#[ignore = "full current-profile VM replay is expensive; run explicitly"]
fn padded_terminal_guest_replays_after_early_completion() -> Result<(), String>
{
    let profile = malbolge::current_profile();
    let cells = pair_source_cells(profile)
        .ok_or_else(|| String::from("missing positional encodings"))?;
    let mut original = vec![LinearOpcode::NoOperation; PREFIX];
    original.extend([
        LinearOpcode::RelocateDataPointer,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::NoOperation,
        LinearOpcode::NoOperation,
        LinearOpcode::NoOperation,
        LinearOpcode::NoOperation,
        LinearOpcode::Halt,
    ]);
    let expected = proposed_output_stream::<1>(&original, &cells)
        .ok_or_else(|| String::from("padded source has no guest trace"))?;
    let _original =
        verified_output_stream_layout(profile, &original, expected, &cells)
            .ok_or_else(|| String::from("padded guest failed VM replay"))?;
    let memory = terminal_loader_memory(&cells, (PREFIX, original.len(), 0))?;
    let reconstructed = proposed_geometry(
        &cells,
        &SearchGeometry {
            memory: &memory,
            prefix: PREFIX,
            prefix_outputs: 0,
            source_length: original.len(),
        },
        expected,
        TerminalSuffix::Noop,
    )
    .ok_or_else(|| String::from("search missed padded guest"))?;
    let last_output = reconstructed
        .iter()
        .rposition(|operation| *operation == LinearOpcode::OutputByte)
        .ok_or_else(|| String::from("reconstructed guest emits no bytes"))?;
    let padding = reconstructed
        .get(
            last_output.saturating_add(1)
                ..reconstructed.len().saturating_sub(2),
        )
        .ok_or("invalid reconstructed padding")?;
    if padding.is_empty()
        || !padding
            .iter()
            .all(|operation| *operation == LinearOpcode::NoOperation)
    {
        return Err(String::from("search did not complete before terminal"));
    }
    let _verified = verified_output_stream_layout(
        profile,
        &reconstructed,
        expected,
        &cells,
    )
    .ok_or_else(|| String::from("reconstructed guest failed VM replay"))?;
    Ok(())
}

#[test]
fn zero_prefix_before_relocation_reconstructs_guest_output()
-> Result<(), String> {
    let profile = malbolge::current_profile();
    let cells = pair_source_cells(profile)
        .ok_or_else(|| String::from("missing positional encodings"))?;
    let mut seeded = vec![LinearOpcode::OutputByte];
    seeded.resize(PREFIX, LinearOpcode::NoOperation);
    seeded.extend([
        LinearOpcode::RelocateDataPointer,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::RotateData,
        LinearOpcode::OutputByte,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::NoOperation,
        LinearOpcode::Halt,
    ]);
    let guest = encode_linear_layout(profile, &seeded)
        .map_err(|error| format!("seeded layout failed: {error:?}"))?;
    let mut vm =
        ProfileMachine::from_source(profile, guest.source(), Vec::new())
            .map_err(|error| format!("seeded VM failed: {error:?}"))?;
    if !matches!(vm.run(seeded.len()),
        Ok(RunOutcome::Terminated { steps, .. }) if steps == seeded.len())
    {
        return Err(String::from("seeded guest did not halt"));
    }
    let expected: [u8; 4] = vm
        .output()
        .try_into()
        .map_err(|_error| String::from("seeded VM output length differs"))?;
    if expected[0] != 0 || expected[1..].iter().all(|&byte| byte == 0) {
        return Err(format!(
            "seeded guest lacks distinct output: {expected:?}"
        ));
    }
    if proposed_output_stream::<4>(&seeded, &cells) != Some(expected) {
        return Err(String::from("proposal omitted initial guest zero output"));
    }
    let mut forged = expected;
    forged[0] = 1;
    if verified_output_stream_layout(profile, &seeded, forged, &cells).is_some()
    {
        return Err(String::from("forged initial byte passed guest proof"));
    }
    let recovered =
        verified_state_space_output_layout(profile, expected, &cells)
            .ok_or_else(|| {
                format!("search missed zero-prefixed guest {expected:?}")
            })?;
    let first_output = cells
        .first()
        .and_then(|source_cell| source_cell.get(4))
        .ok_or_else(|| String::from("missing output source encoding"))?;
    if recovered.source().first() != Some(first_output)
        || recovered.source().len() > 94
    {
        return Err(String::from("search missed pre-relocation output"));
    }
    Ok(())
}

#[test]
fn extended_decoder_phase_reconstructs_real_guest() -> Result<(), String> {
    let profile = malbolge::current_profile();
    let cells = pair_source_cells(profile)
        .ok_or_else(|| String::from("missing positional encodings"))?;
    // This complete relocated program crosses the first 94-cell code phase.
    // Its output is obtained from guest operations, not a compiler fixture.
    let mut seeded = vec![LinearOpcode::NoOperation; PREFIX];
    seeded.push(LinearOpcode::RelocateDataPointer);
    for _ in 0usize..4 {
        seeded.extend([LinearOpcode::CrazyData, LinearOpcode::OutputByte]);
    }
    seeded.resize(99, LinearOpcode::NoOperation);
    seeded.push(LinearOpcode::Halt);
    let expected = proposed_output_stream::<4>(&seeded, &cells)
        .ok_or_else(|| String::from("extended seed has no output"))?;
    if expected != [62, 63, 44, 18] {
        return Err(format!("unexpected extended guest bytes {expected:?}"));
    }
    if relocation_word(&cells, PREFIX)? < seeded.len() {
        return Err(String::from("extended source aliases relocated data"));
    }
    let memory = terminal_loader_memory(&cells, (PREFIX, seeded.len(), 0))?;
    let reconstructed = proposed_geometry(
        &cells,
        &SearchGeometry {
            memory: &memory,
            prefix: PREFIX,
            prefix_outputs: 0,
            source_length: seeded.len(),
        },
        expected,
        TerminalSuffix::Noop,
    )
    .ok_or_else(|| String::from("extended source phase was not recovered"))?;
    let guest = verified_output_stream_layout(
        profile,
        &reconstructed,
        expected,
        &cells,
    )
    .ok_or_else(|| {
        String::from("extended guest failed independent VM replay")
    })?;
    if guest.source().len() != 100 || guest.source().len() <= 94 {
        return Err(String::from("extended source phase was not retained"));
    }
    let mut forged = expected;
    forged[0] ^= 1;
    if verified_output_stream_layout(profile, &reconstructed, forged, &cells)
        .is_some()
    {
        return Err(String::from("forged extended output passed verification"));
    }
    Ok(())
}

#[test]
fn maximum_graphical_relocation_reconstructs_guest() -> Result<(), String> {
    let profile = malbolge::current_profile();
    let cells = pair_source_cells(profile)
        .ok_or_else(|| String::from("missing positional encodings"))?;
    // At position eight, j is encoded as ASCII 126. This is the longest
    // possible disjoint source for a relocation that reads its own cell.
    let relocated = relocation_word(&cells, PREFIX)?;
    if relocated != MAX_SOURCE_LENGTH || MAX_SOURCE_LENGTH != 126 {
        return Err(String::from("graphical relocation bound changed"));
    }
    let mut seeded = vec![LinearOpcode::NoOperation; PREFIX];
    seeded.push(LinearOpcode::RelocateDataPointer);
    for _ in 0usize..4 {
        seeded.extend([LinearOpcode::CrazyData, LinearOpcode::OutputByte]);
    }
    seeded.resize(MAX_SOURCE_LENGTH - 1, LinearOpcode::NoOperation);
    seeded.push(LinearOpcode::Halt);
    let canonical = encode_linear_layout(profile, &seeded)
        .map_err(|error| format!("maximal source refused: {error:?}"))?;
    let expected = terminal_replay::<4>(canonical.source(), Vec::new())?;
    if proposed_output_stream::<4>(&seeded, &cells) != Some(expected) {
        return Err(String::from("independent guest and preview disagree"));
    }
    let memory = terminal_loader_memory(&cells, (PREFIX, seeded.len(), 0))?;
    let recovered = proposed_geometry(
        &cells,
        &SearchGeometry {
            memory: &memory,
            prefix: PREFIX,
            prefix_outputs: 0,
            source_length: seeded.len(),
        },
        expected,
        TerminalSuffix::Noop,
    )
    .ok_or_else(|| String::from("maximal geometry not reconstructed"))?;
    let verified =
        verified_output_stream_layout(profile, &recovered, expected, &cells)
            .ok_or_else(|| {
                String::from("independent maximal source proof failed")
            })?;
    if verified.source().len() != MAX_SOURCE_LENGTH
        || verified.data_write_positions().iter().flatten().count() < 4
    {
        return Err(String::from("maximal guest lost real writes"));
    }
    let mut forged = expected;
    forged[3] ^= 1;
    if verified_output_stream_layout(profile, &recovered, forged, &cells)
        .is_some()
    {
        return Err(String::from("forged maximal output passed verification"));
    }
    Ok(())
}

#[test]
fn long_zero_output_prefix_reconstructs_exact_guest_geometry()
-> Result<(), String> {
    let profile = malbolge::current_profile();
    let cells = pair_source_cells(profile)
        .ok_or_else(|| String::from("missing positional encodings"))?;
    // Seven source-side outputs need no data writes. The fixed j/p/< /v
    // suffix is four cells: counting all eight outputs as *body*
    // instructions incorrectly excludes this fully valid relocation.
    let mut operations = vec![LinearOpcode::OutputByte; 7];
    operations.extend([
        LinearOpcode::RelocateDataPointer,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::Halt,
    ]);
    let source = encode_linear_layout(profile, &operations)
        .map_err(|error| format!("zero-prefix seed failed: {error:?}"))?;
    let expected = terminal_replay::<8>(source.source(), vec![7, 255, 0])?;
    let [prefix @ .., last] = expected;
    if prefix != [0; 7] || last == 0 {
        return Err(format!("unexpected zero-prefix guest trace {expected:?}"));
    }
    if proposed_output_stream::<8>(&operations, &cells) != Some(expected) {
        return Err(String::from("proposal disagrees with independent VM"));
    }
    if required_writes(0, &expected) != 1 || operations.len() != 11 {
        return Err(String::from("zero-prefix guest geometry changed"));
    }
    let original = verified_output_stream_layout(
        profile,
        &operations,
        expected,
        &cells,
    )
    .ok_or_else(|| String::from("seed failed independent guest proof"))?;
    if original.source() != source.source() {
        return Err(String::from("independent source bytes differ"));
    }
    // Seven output positions before relocation fit in eleven source
    // cells; the old N+3 prefix cap and N+4 minimum omit this guest.
    let recovered = verified_terminal_layout_range(
        profile,
        expected,
        &cells,
        TerminalSearchRange::new(TerminalSuffix::Output, operations.len(), 7),
    )
    .ok_or_else(|| String::from("search discarded valid zero prefix"))?;
    if recovered.source().len() != operations.len() {
        return Err(String::from("search added unwanted source cells"));
    }
    replay_terminal_controls(recovered.source(), expected, [
        Vec::new(),
        vec![7, 255, 0],
    ])?;
    let mut forged = expected;
    *forged.last_mut().ok_or("missing terminal output")? ^= 1;
    if verified_output_stream_layout(profile, &operations, forged, &cells)
        .is_some()
    {
        return Err(String::from("forged terminal byte passed VM proof"));
    }
    Ok(())
}

#[test]
fn five_source_bytes_with_initial_zero_are_recovered() -> Result<(), String> {
    let profile = malbolge::current_profile();
    let cells = pair_source_cells(profile)
        .ok_or_else(|| String::from("missing positional encodings"))?;
    let mut operations = vec![LinearOpcode::OutputByte];
    operations.resize(11, LinearOpcode::NoOperation);
    operations.push(LinearOpcode::RelocateDataPointer);
    for _ in 0usize..4 {
        operations.extend([LinearOpcode::CrazyData, LinearOpcode::OutputByte]);
    }
    operations.push(LinearOpcode::Halt);
    let independent = encode_linear_layout(profile, &operations)
        .map_err(|error| format!("seeded layout failed: {error:?}"))?;
    let expected = terminal_replay::<5>(independent.source(), Vec::new())?;
    if expected != *b"\0T=4>" {
        return Err(format!("five-source oracle drifted: {expected:?}"));
    }
    let recovered =
        verified_state_space_output_layout(profile, expected, &cells)
            .ok_or_else(|| {
                format!("five-byte search missed guest {expected:?}")
            })?;
    if recovered.data_write_positions().iter().flatten().count() < 4 {
        return Err(String::from("search dropped guest arithmetic effects"));
    }
    replay_terminal_controls(recovered.source(), expected, [
        Vec::new(),
        vec![255, 0, 128],
    ])?;
    Ok(())
}

#[test]
fn straight_write_search_reconstructs_nonfixture_twelve_byte_guest()
-> Result<(), String> {
    let profile = malbolge::current_profile();
    let cells = pair_source_cells(profile)
        .ok_or_else(|| String::from("missing positional encodings"))?;
    let mut operations = vec![LinearOpcode::NoOperation];
    operations.push(LinearOpcode::RelocateDataPointer);
    for index in 0usize..12 {
        operations.extend([
            if index == 5 {
                LinearOpcode::RotateData
            } else {
                LinearOpcode::CrazyData
            },
            LinearOpcode::OutputByte,
        ]);
    }
    operations.push(LinearOpcode::Halt);
    let seeded = encode_linear_layout(profile, &operations)
        .map_err(|error| format!("seeded twelve layout: {error:?}"))?;
    let expected = terminal_replay::<12>(seeded.source(), Vec::new())?;
    if expected == *b"Q748\xfb\xce\x9f\x98\xb8\xb4\x83\xcd" {
        return Err("twelve-output witness matches the fixed fixture".into());
    }
    let searched =
        verified_straight_write_output_layout(profile, expected, &cells)
            .ok_or_else(|| format!("search missed guest {expected:?}"))?;
    replay_terminal_controls(searched.source(), expected, [Vec::new(), vec![
        0, 255, 128,
    ]])?;
    Ok(())
}

#[test]
fn twelve_output_interleaved_repeated_guest_is_reconstructed()
-> Result<(), String> {
    let profile = malbolge::current_profile();
    let cells = pair_source_cells(profile)
        .ok_or_else(|| String::from("missing positional encodings"))?;
    let prefix = PREFIX;
    let operations = interleaved_operations(TerminalSuffix::Noop);
    let expected = proposed_output_stream::<12>(&operations, &cells)
        .ok_or_else(|| String::from("seed guest cannot execute"))?;
    let source =
        verified_output_stream_layout(profile, &operations, expected, &cells)
            .ok_or_else(|| String::from("independent guest rejected seed"))?;
    if source.source().len() != 34 {
        return Err(String::from("source-dependent seed length changed"));
    }
    let memory = terminal_loader_memory(&cells, (prefix, operations.len(), 0))?;
    let proposal = proposed_geometry(
        &cells,
        &SearchGeometry {
            memory: &memory,
            prefix,
            prefix_outputs: 0,
            source_length: operations.len(),
        },
        expected,
        TerminalSuffix::Noop,
    )
    .ok_or_else(|| String::from("guest search missed proven repeated trace"))?;
    let verified =
        verified_output_stream_layout(profile, &proposal, expected, &cells)
            .ok_or_else(|| {
                String::from("reconstructed trace fails VM proof")
            })?;
    if verified.source().is_empty() {
        return Err(String::from("verified guest is empty"));
    }
    let searched = verified_short_output_layout(profile, expected, &cells)
        .ok_or_else(|| String::from("bounded search missed guest"))?;
    if searched.source().is_empty() {
        return Err(String::from("bounded search returned no guest"));
    }
    Ok(())
}

#[test]
fn guest_output_write_lower_bound_preserves_repeated_effects() {
    // The accumulator starts at zero; an initial zero needs no write.
    assert_eq!(required_writes(0, &[0, 0, 2, 2, 3]), 2);
    assert_eq!(required_writes(2, &[2, 5, 5, 2]), 2);
    // The compound C acceptance stream changes on every output.
    assert_eq!(required_writes(0, &[2, 89, 95, 8, 87, 79]), 6);
    // One adjacent repeat in the 34-step, 12-output guest.
    let interleaved = [62, 9, 13, 13, 40, 46, 19, 61, 10, 46, 10, 61];
    assert_eq!(required_writes(0, &interleaved), 11);
    // The known 34-cell witness has an eight-cell prefix, j and two
    // terminal cells: exactly 23 body slots for 12 outputs and 11 writes.
    assert!(can_fit_effects(34 - 8 - 3, 0, &interleaved));
    assert!(!can_fit_effects(34 - 9 - 3, 0, &interleaved));
    assert!(!can_fit_effects(4, 0, &[0, 0, 2, 2]));
    assert!(can_fit_effects(5, 0, &[0, 0, 2, 2]));
}

// Keep every future operand and remaining-cell budget explicit while
// deriving the requested completion count from the frozen output oracle.
fn advance_frontier<const N: usize>(
    states: &SearchStates,
    steps: &mut Vec<SearchStep>,
    (future, remaining, value): FrontierInput,
    expected: [u8; N],
) -> SearchStates {
    append_successors(
        states,
        steps,
        SearchWord {
            future,
            remaining,
            target_emitted: N,
            value,
        },
        expected,
    )
}

#[test]
fn guest_output_successor_bound_keeps_just_sufficient_capacity() {
    let states = BTreeMap::from([((0, 0u32), 0usize)]);
    let mut steps = vec![SearchStep {
        operation: LinearOpcode::NoOperation,
        predecessor: 0,
    }];
    // Output zero now; seven later output changes need fourteen body
    // instructions (seven p/* writes and seven outputs).
    let viable = advance_frontier(
        &states,
        &mut steps,
        ([Some(0), Some(0), Some(0), None], 14, 0),
        [0, 1, 2, 3, 4, 5, 6, 7],
    );
    assert!(viable.contains_key(&(1, 0)));
    // Thirteen body positions cannot realize seven further changes.
    let impossible = advance_frontier(
        &states,
        &mut steps,
        ([Some(0), Some(0), Some(0), None], 13, 0),
        [0, 1, 2, 3, 4, 5, 6, 7],
    );
    assert!(!impossible.contains_key(&(1, 0)));
}

#[test]
fn guest_output_search_retains_distinct_high_word_continuations() {
    // Equal output bytes do not imply equivalent guest state: the next
    // crazy operation observes all fifteen trits, not just the low byte.
    let states = BTreeMap::from([((0, 3u32), 0usize), ((0, 259u32), 0usize)]);
    let expected = [3, 53, 53, 53, 53, 53, 53, 53];
    let mut steps = vec![SearchStep {
        operation: LinearOpcode::NoOperation,
        predecessor: 0,
    }];
    let after_first = advance_frontier(
        &states,
        &mut steps,
        ([Some(0), Some(0), Some(0), None], 22, 0),
        expected,
    );
    assert!(after_first.contains_key(&(1, 3)));
    assert!(after_first.contains_key(&(1, 259)));

    // The second state reaches 53; the first reaches 50. Dropping the
    // high-word alternative loses an otherwise admissible output path.
    let after_write = advance_frontier(
        &after_first,
        &mut steps,
        ([Some(0), Some(0), Some(0), None], 21, 0),
        expected,
    );
    let second_word = malbolge::profile_crazy(0, 259, 15);
    assert_eq!(second_word & 255, 53);
    assert_eq!(malbolge::profile_crazy(0, 3, 15) & 255, 50);
    assert!(after_write.contains_key(&(1, second_word)));
    let after_second = advance_frontier(
        &after_write,
        &mut steps,
        ([Some(0), Some(0), Some(0), None], 20, 0),
        expected,
    );
    assert!(after_second.contains_key(&(2, second_word)));
}

#[test]
fn guest_output_search_preserves_middle_word_reaching_next_byte() {
    // Three distinct full words all emit 3. The old min/max beam kept
    // 3 and 515 but discarded 259, the only word whose next p emits 53.
    let states = BTreeMap::from([
        ((0, 3u32), 0usize),
        ((0, 259u32), 0usize),
        ((0, 515u32), 0usize),
    ]);
    let mut steps = vec![SearchStep {
        operation: LinearOpcode::NoOperation,
        predecessor: 0,
    }];
    let expected = [3, 53, 53, 53, 53, 53, 53, 53];
    assert_eq!(malbolge::profile_crazy(0, 3, 15) & 255, 50);
    assert_eq!(malbolge::profile_crazy(0, 259, 15) & 255, 53);
    assert_eq!(malbolge::profile_crazy(0, 515, 15) & 255, 38);
    let after_first = advance_frontier(
        &states,
        &mut steps,
        ([Some(0), Some(0), Some(0), None], 22, 0),
        expected,
    );
    assert!(after_first.contains_key(&(1, 259)));
    // If both next loader words differ, neither immediate nor delayed
    // p reaches 53; crazy(2, 259) emits 55 instead.
    assert_eq!(malbolge::profile_crazy(2, 259, 15) & 255, 55);
    let without_match = advance_frontier(
        &states,
        &mut steps,
        ([Some(2), Some(2), Some(2), None], 22, 0),
        expected,
    );
    assert!(without_match.contains_key(&(1, 259)));
    assert_eq!(reachable_next_byte(259, &[2, 2, 2], 22, 53), None);
    let after_write = advance_frontier(
        &after_first,
        &mut steps,
        ([Some(0), Some(0), Some(0), None], 21, 0),
        expected,
    );
    assert!(
        after_write.contains_key(&(1, malbolge::profile_crazy(0, 259, 15),))
    );
}

#[test]
fn guest_output_beam_records_only_retained_predecessors() {
    let states = (0u32..16)
        .map(|high| ((0usize, high * 256), 0usize))
        .collect::<BTreeMap<_, _>>();
    let mut steps = vec![SearchStep {
        operation: LinearOpcode::NoOperation,
        predecessor: 0,
    }];
    let prior_steps = steps.len();
    let successors = advance_frontier(
        &states,
        &mut steps,
        ([Some(0), Some(0), Some(0), None], 30, 0),
        [0; 8],
    );
    assert!(!successors.is_empty());
    // Discarded high-word proposals must not consume the reconstruction
    // history or prematurely exhaust its bounded memory budget.
    assert_eq!(steps.len() - prior_steps, successors.len());
    assert!(successors.values().all(|&index| index < steps.len()));
}

#[test]
fn guest_output_beam_preserves_delayed_crazy_match_after_noop() {
    // The next guest word is 2, so no state reaches byte 53 at that
    // position. A no-op advances D to the following word zero: only
    // the middle word 259 then produces 53, not the extremes 3/515.
    let states = BTreeMap::from([
        ((0, 3u32), 0usize),
        ((0, 259u32), 0usize),
        ((0, 515u32), 0usize),
    ]);
    let expected = [3, 53, 53, 53, 53, 53, 53, 53];
    let mut steps = vec![SearchStep {
        operation: LinearOpcode::NoOperation,
        predecessor: 0,
    }];
    let first = advance_frontier(
        &states,
        &mut steps,
        ([Some(2), Some(0), Some(0), None], 22, 0),
        expected,
    );
    assert_eq!(malbolge::profile_crazy(2, 259, 15) & 255, 55);
    assert_eq!(malbolge::profile_crazy(0, 259, 15) & 255, 53);
    assert_eq!(malbolge::profile_crazy(0, 3, 15) & 255, 50);
    assert_eq!(malbolge::profile_crazy(0, 515, 15) & 255, 38);
    assert!(first.contains_key(&(1, 259)), "lost delayed continuation");
    let after_noop = advance_frontier(
        &first,
        &mut steps,
        ([Some(0), Some(0), Some(0), None], 21, 2),
        expected,
    );
    let after_crazy = advance_frontier(
        &after_noop,
        &mut steps,
        ([Some(0), Some(0), Some(0), None], 20, 0),
        expected,
    );
    assert!(
        after_crazy.contains_key(&(1, malbolge::profile_crazy(0, 259, 15)))
    );

    // A changed future data word must not preserve a false match.
    assert_ne!(malbolge::profile_crazy(2, 259, 15) & 255, 53);
    let negative = advance_frontier(
        &states,
        &mut steps,
        ([Some(2), Some(2), Some(2), None], 22, 0),
        expected,
    );
    assert!(negative.contains_key(&(1, 259)));
    assert_eq!(reachable_next_byte(259, &[2, 2, 2], 22, 53), None);
}

#[test]
fn guest_output_beam_preserves_two_consecutive_crazy_writes() {
    // Words 3, 259 and 515 all emit byte 3. The middle full word is
    // needed to reach 255 through p(2, A), p(0, A), then output;
    // neither extreme nor one p after a no-op reaches that byte.
    let states = BTreeMap::from([
        ((0, 3u32), 0usize),
        ((0, 259u32), 0usize),
        ((0, 515u32), 0usize),
    ]);
    let expected = [3, 255, 255, 255, 255, 255, 255, 255];
    let mut steps = vec![SearchStep {
        operation: LinearOpcode::NoOperation,
        predecessor: 0,
    }];
    let first = advance_frontier(
        &states,
        &mut steps,
        ([Some(2), Some(0), Some(0), None], 22, 0),
        expected,
    );
    let first_write = malbolge::profile_crazy(2, 259, 15);
    let second_write = malbolge::profile_crazy(0, first_write, 15);
    assert_eq!(first_write & 255, 55);
    assert_eq!(second_write & 255, 255);
    for other in [3, 515] {
        assert_ne!(
            malbolge::profile_crazy(
                0,
                malbolge::profile_crazy(2, other, 15),
                15,
            ) & 255,
            255,
        );
    }
    assert!(first.contains_key(&(1, 259)), "lost two-write path");
    let after_first_write = advance_frontier(
        &first,
        &mut steps,
        ([Some(0), Some(0), Some(0), None], 21, 2),
        expected,
    );
    let after_second_write = advance_frontier(
        &after_first_write,
        &mut steps,
        ([Some(0), Some(0), Some(0), None], 20, 0),
        expected,
    );
    assert!(after_second_write.contains_key(&(1, second_write)));

    // Changing the second real loader word changes p/p semantics.
    assert_ne!(malbolge::profile_crazy(2, first_write, 15) & 255, 255,);
    let negative = advance_frontier(
        &states,
        &mut steps,
        ([Some(2), Some(2), Some(1), None], 22, 0),
        expected,
    );
    assert!(negative.contains_key(&(1, 259)));
    assert_eq!(reachable_next_byte(259, &[2, 2, 1], 22, 255), None);
}

#[test]
fn guest_output_beam_preserves_three_step_guest_byte_reachability() {
    // Three states with the same current byte can agree on every short
    // continuation but differ after three consecutive real crazy writes.
    // For future loader words [1, 2, 2], only the middle state reaches 54.
    let states = BTreeMap::from([
        ((0, 3u32), 0usize),
        ((0, 259u32), 0usize),
        ((0, 515u32), 0usize),
    ]);
    let mut steps = vec![SearchStep {
        operation: LinearOpcode::NoOperation,
        predecessor: 0,
    }];
    let expected = [3, 54, 54, 54, 54, 54, 54, 54];
    let first = advance_frontier(
        &states,
        &mut steps,
        ([Some(1), Some(2), Some(2), None], 22, 0),
        expected,
    );
    assert!(first.contains_key(&(1, 259)), "lost three-step path");
    let first_write = malbolge::profile_crazy(1, 259, 15);
    let second_write = malbolge::profile_crazy(2, first_write, 15);
    let third_write = malbolge::profile_crazy(2, second_write, 15);
    assert_eq!(third_write & 255, 54);
    let second = advance_frontier(
        &first,
        &mut steps,
        ([Some(2), Some(2), Some(0), None], 21, 1),
        expected,
    );
    assert!(second.contains_key(&(1, first_write)));
    let third = advance_frontier(
        &second,
        &mut steps,
        ([Some(2), Some(0), Some(0), None], 20, 2),
        expected,
    );
    assert!(third.contains_key(&(1, second_write)));
    let fourth = advance_frontier(
        &third,
        &mut steps,
        ([Some(0), Some(0), Some(0), None], 19, 2),
        expected,
    );
    assert!(fourth.contains_key(&(1, third_write)));

    // The changed third loader word has no matching short continuation.
    let negative = advance_frontier(
        &states,
        &mut steps,
        ([Some(1), Some(2), Some(0), None], 22, 0),
        expected,
    );
    assert!(negative.contains_key(&(1, 259)));
    assert_eq!(reachable_next_byte(259, &[1, 2, 0], 22, 54), None);
    // Three writes still need a fourth instruction for the actual output.
    assert_eq!(reachable_next_byte(259, &[1, 2, 2], 4, 54), Some(3));
    assert_eq!(reachable_next_byte(259, &[1, 2, 2], 3, 54), None);
}

#[test]
fn dense_guest_frontier_still_prunes_to_a_bounded_budget() {
    // A large frontier is not eligible for exact retention. The beam must
    // continue to discard redundant proposals before writing history.
    let states = (0u32..8_192)
        .map(|high| ((0usize, high * 256), 0usize))
        .collect::<BTreeMap<_, _>>();
    let mut steps = vec![SearchStep {
        operation: LinearOpcode::NoOperation,
        predecessor: 0,
    }];
    let survivors = advance_frontier(
        &states,
        &mut steps,
        ([Some(0), Some(0), Some(0), None], 30, 0),
        [0; 8],
    );
    assert!(!survivors.is_empty());
    assert!(survivors.len() < MAX_STATES_PER_POSITION);
    assert_eq!(steps.len(), survivors.len() + 1);
}

#[test]
fn seven_output_dense_frontier_retains_full_word_continuations() {
    // A short guest can still have a huge exact accumulator frontier.
    // Rejecting it solely because the beam was reserved for N >= 8
    // misses the real p(0, 259) -> 53 continuation.
    let states = (0u32..8_192)
        .map(|high| ((0usize, high * 256 + 3), 0usize))
        .collect::<BTreeMap<_, _>>();
    let mut steps = vec![SearchStep {
        operation: LinearOpcode::NoOperation,
        predecessor: 0,
    }];
    let expected = [3, 53, 53, 53, 53, 53, 53];
    let survivors = advance_frontier(
        &states,
        &mut steps,
        ([Some(0), Some(0), Some(0), None], 22, 0),
        expected,
    );
    assert!(survivors.len() < MAX_STATES_PER_POSITION);
    assert!(survivors.contains_key(&(1, 259)));
    assert_eq!(steps.len(), survivors.len() + 1);

    // The kept word has a real continuation: p(0, 259) then <.
    let changed = malbolge::profile_crazy(0, 259, 15);
    assert_eq!(changed & 255, 53);
    let mut current = survivors;
    current.retain(|key, _| *key == (1, 259));
    for (index, word) in [0u32, 0].into_iter().enumerate() {
        current = advance_frontier(
            &current,
            &mut steps,
            ([Some(0), Some(0), Some(0), None], 21 - index, word),
            expected,
        );
        assert!(current.contains_key(&(index + 1, changed)));
        // Keep only the path under examination, not alternatives that
        // happen to produce the same output at another accumulator word.
        current.retain(|&(emitted, accumulator), _| {
            emitted == index + 1 && accumulator == changed
        });
    }

    // An unproven loader operand must not create a false beam hint.
    let unknown = advance_frontier(
        &states,
        &mut steps,
        ([None, None, None, None], 22, 0),
        expected,
    );
    assert!(!unknown.contains_key(&(1, 259)));
}

#[test]
fn dense_guest_frontier_retains_future_change_after_repeated_output() {
    // Every candidate begins with byte 3; the next output repeats it.
    // Accumulator 259 is necessary for a later p(0, A) to emit 53,
    // even though the immediately pending byte already matches 3.
    let states = (0u32..8_192)
        .map(|high| ((0usize, high * 256 + 3), 0usize))
        .collect::<BTreeMap<_, _>>();
    let expected = [3, 3, 53, 53, 53, 53, 53, 53];
    let mut steps = vec![SearchStep {
        operation: LinearOpcode::NoOperation,
        predecessor: 0,
    }];
    assert_eq!(malbolge::profile_crazy(0, 259, 15) & 255, 53);
    let retained = advance_frontier(
        &states,
        &mut steps,
        ([Some(0), Some(0), Some(0), None], 30, 0),
        expected,
    );
    assert!(retained.len() < MAX_STATES_PER_POSITION);
    assert!(
        retained.contains_key(&(1, 259)),
        "lost repeated-byte continuation"
    );
    let repeated = advance_frontier(
        &retained,
        &mut steps,
        ([Some(0), Some(0), Some(0), None], 29, 0),
        expected,
    );
    assert!(repeated.contains_key(&(2, 259)));
    let changed_word = malbolge::profile_crazy(0, 259, 15);
    let written = advance_frontier(
        &repeated,
        &mut steps,
        ([Some(0), Some(0), Some(0), None], 28, 0),
        expected,
    );
    assert!(written.contains_key(&(2, changed_word)));
    let output = advance_frontier(
        &written,
        &mut steps,
        ([Some(0), Some(0), Some(0), None], 27, 0),
        expected,
    );
    assert!(output.contains_key(&(3, changed_word)));

    // The hint must depend on the real following loader word, not a
    // coincidental equality of the current and next output bytes.
    assert_eq!(reachable_next_byte(259, &[2, 2, 2], 30, 53), None);
    let changed = advance_frontier(
        &states,
        &mut steps,
        ([Some(2), Some(2), Some(2), None], 30, 0),
        expected,
    );
    assert!(!changed.contains_key(&(1, 259)));
}

#[test]
fn dense_guest_frontier_preserves_fourth_word_continuation() {
    // All states emit 3, but only a non-extreme full word can reach 1
    // through the fourth future loader cell. A dense frontier must not
    // discard it solely because the three-cell heuristic sees no match.
    let states = (0u32..8_192)
        .map(|high| ((0usize, high * 256 + 3), 0usize))
        .collect::<BTreeMap<_, _>>();
    let mut steps = vec![SearchStep {
        operation: LinearOpcode::NoOperation,
        predecessor: 0,
    }];
    let expected = [3, 1, 1, 1, 1, 1, 1, 1];
    let survivors = advance_frontier(
        &states,
        &mut steps,
        ([Some(0), Some(0), Some(0), Some(2)], 22, 0),
        expected,
    );
    let after_first_write = malbolge::profile_crazy(0, 259, 15);
    let final_word = malbolge::profile_crazy(2, after_first_write, 15);
    assert_eq!(final_word & 255, 1);
    assert_eq!(reachable_next_byte(259, &[0, 0, 0, 2], 22, 1), Some(4));
    assert_eq!(reachable_next_byte(259, &[0, 0, 0, 1], 22, 1), None);
    assert_eq!(reachable_next_byte(259, &[0, 0, 0, 2], 4, 1), None);
    assert!(survivors.len() < MAX_STATES_PER_POSITION);
    assert!(
        survivors.contains_key(&(1, 259)),
        "dense beam dropped the four-cell future byte path"
    );
    // Follow the actual ordered data operations through the chosen full
    // word; the new beam witness must not be a dead-end hint.
    let mut continuation = survivors;
    continuation.retain(|key, _| *key == (1, 259));
    for (index, word) in [0, 0, 0, 2].into_iter().enumerate() {
        continuation = advance_frontier(
            &continuation,
            &mut steps,
            ([Some(0), Some(0), Some(0), None], 21 - index, word),
            expected,
        );
    }
    assert!(continuation.contains_key(&(1, final_word)));
    let output = advance_frontier(
        &continuation,
        &mut steps,
        ([Some(0), Some(0), Some(0), None], 16, 0),
        expected,
    );
    assert!(output.contains_key(&(2, final_word)));

    assert_fourth_word_negative_controls(&states, &mut steps, expected);
}

fn assert_fourth_word_negative_controls(
    states: &SearchStates,
    steps: &mut Vec<SearchStep>,
    expected: [u8; 8],
) {
    // A changed fourth operand does not manufacture a false witness.
    let forged = advance_frontier(
        states,
        steps,
        ([Some(0), Some(0), Some(0), Some(1)], 22, 0),
        expected,
    );
    assert!(!forged.contains_key(&(1, 259)));
    // Keep the pending output-cell capacity check: four writes/no-ops
    // without a fifth cell for < cannot produce the requested byte.
    let insufficient = advance_frontier(
        states,
        steps,
        ([Some(0), Some(0), Some(0), Some(2)], 4, 0),
        expected,
    );
    assert!(insufficient.is_empty());
}

#[test]
fn sparse_guest_frontier_preserves_fourth_word_continuation() {
    // Only the middle full accumulator reaches byte 1 after a later
    // loader word. Three-word lookahead cannot see this legitimate path.
    let states = BTreeMap::from([
        ((0, 3u32), 0usize),
        ((0, 259u32), 0usize),
        ((0, 515u32), 0usize),
    ]);
    let expected = [3, 1, 1, 1, 1, 1, 1, 1];
    let mut steps = vec![SearchStep {
        operation: LinearOpcode::NoOperation,
        predecessor: 0,
    }];
    let first = advance_frontier(
        &states,
        &mut steps,
        ([Some(0), Some(0), Some(0), None], 22, 0),
        expected,
    );
    assert!(
        first.contains_key(&(1, 259)),
        "exact sparse frontier discarded fourth-word continuation"
    );
    let mut current = first;
    for (index, word) in [0, 0, 0, 2].into_iter().enumerate() {
        current = advance_frontier(
            &current,
            &mut steps,
            ([Some(0), Some(0), Some(0), None], 21 - index, word),
            expected,
        );
    }
    let reached =
        malbolge::profile_crazy(2, malbolge::profile_crazy(0, 259, 15), 15);
    assert_eq!(reached & 255, 1);
    assert!(current.contains_key(&(1, reached)));
    let output = advance_frontier(
        &current,
        &mut steps,
        ([Some(0), Some(0), Some(0), None], 16, 0),
        expected,
    );
    assert!(output.contains_key(&(2, reached)));
    // Changing the fourth future loader word to 1 cannot synthesize that
    // byte, although the sparse initial state must still survive.
    let mut altered = BTreeMap::from([((1, 259u32), 0usize)]);
    for (index, word) in [0, 0, 0, 1].into_iter().enumerate() {
        altered = advance_frontier(
            &altered,
            &mut steps,
            ([Some(0), Some(0), Some(0), None], 21 - index, word),
            expected,
        );
    }
    assert!(altered.keys().all(|&(emitted, accumulator)| {
        emitted < 2 && accumulator & 255 != 1
    }));
}

fn require_terminal_cell(
    layout: &LinearLayout,
    cells: &[[u8; 6]],
    terminal: TerminalSuffix,
) -> Result<(), String> {
    let position = layout
        .source()
        .len()
        .checked_sub(2)
        .ok_or("missing terminal cell")?;
    let byte = cells
        .get(position)
        .and_then(|cell| cell.get(terminal.before_halt().1))
        .ok_or("missing terminal encoding")?;
    if layout.source().get(position) != Some(byte) {
        return Err("terminal opcode changed".into());
    }
    Ok(())
}

fn different_tail_refused<const N: usize>(
    operations: &[LinearOpcode],
    cells: &[[u8; 6]],
    expected: [u8; N],
    tail: LinearOpcode,
) -> Result<(), String> {
    let mut changed = operations.to_vec();
    let position = changed.len().checked_sub(2).ok_or("missing trailer")?;
    let last = changed.get_mut(position).ok_or("missing trailer")?;
    if *last == tail {
        return Err("trailer negative control did not change opcode".into());
    }
    *last = tail;
    if proposed_output_stream::<N>(&changed, cells) == Some(expected) {
        return Err("changing source trailer reused its loader seed".into());
    }
    Ok(())
}

fn write_count(layout: &LinearLayout) -> usize {
    layout.data_write_positions().iter().flatten().count()
}

fn interleaved_operations(terminal: TerminalSuffix) -> Vec<LinearOpcode> {
    let mut operations = vec![LinearOpcode::NoOperation; PREFIX];
    operations.push(LinearOpcode::RelocateDataPointer);
    for index in 0usize..12 {
        if index != 3 {
            operations.push(if [2, 5, 9].contains(&index) {
                LinearOpcode::RotateData
            } else {
                LinearOpcode::CrazyData
            });
        }
        operations.push(LinearOpcode::OutputByte);
    }
    operations.extend([terminal.before_halt().0, LinearOpcode::Halt]);
    operations
}

#[test]
fn twelve_output_crazy_terminal_requires_its_own_loader_seed()
-> Result<(), String> {
    let profile = malbolge::current_profile();
    let cells = pair_source_cells(profile)
        .ok_or_else(|| String::from("missing positional source cells"))?;
    let operations = interleaved_operations(TerminalSuffix::Crazy);
    let expected = proposed_output_stream::<12>(&operations, &cells)
        .ok_or_else(|| String::from("seeded source cannot emit"))?;
    different_tail_refused(
        &operations,
        &cells,
        expected,
        LinearOpcode::NoOperation,
    )?;
    let seeded =
        verified_output_stream_layout(profile, &operations, expected, &cells)
            .ok_or_else(|| String::from("seeded source lacks VM proof"))?;
    let recovered = verified_terminal_layout_range(
        profile,
        expected,
        &cells,
        TerminalSearchRange::new(TerminalSuffix::Crazy, 34, PREFIX),
    )
    .ok_or_else(|| String::from("search missed valid crazy terminal"))?;
    // The public bounded search previously locked its source tail to a no-op.
    let public = verified_short_output_layout(profile, expected, &cells)
        .ok_or_else(|| String::from("public search omitted crazy terminal"))?;
    if [seeded.source(), recovered.source(), public.source()]
        .iter()
        .any(|source| source.len() != 34)
    {
        return Err("crazy trailer source geometry drifted".into());
    }
    replay_terminal_controls(public.source(), expected, [Vec::new(), vec![
        0, 255, 1,
    ]])
}

#[test]
fn rotated_tail_recovers_independently_proved_twelve_byte_guest()
-> Result<(), String> {
    let profile = malbolge::current_profile();
    let cells = pair_source_cells(profile)
        .ok_or_else(|| String::from("missing positional encodings"))?;
    let mut operations = vec![LinearOpcode::NoOperation; 4];
    operations.push(LinearOpcode::RelocateDataPointer);
    for index in 0usize..12 {
        if index != 0 && index.is_multiple_of(2) {
            operations.push(LinearOpcode::NoOperation);
        }
        operations.extend([
            if index.is_multiple_of(3) {
                LinearOpcode::RotateData
            } else {
                LinearOpcode::CrazyData
            },
            LinearOpcode::OutputByte,
        ]);
    }
    operations.extend([LinearOpcode::RotateData, LinearOpcode::Halt]);
    let expected = [136, 176, 133, 182, 139, 188, 182, 136, 176, 136, 200, 136];
    if operations.len() != 36
        || proposed_output_stream(&operations, &cells) != Some(expected)
    {
        return Err("rotated trailer seed drifted".into());
    }
    let _independent =
        verified_output_stream_layout(profile, &operations, expected, &cells)
            .ok_or_else(|| String::from("original guest failed normative VM"))?;
    let recovered = verified_short_output_layout(profile, expected, &cells)
        .ok_or_else(|| {
            String::from("short search missed valid rotated-tail guest")
        })?;
    if write_count(&recovered) == 0 {
        return Err(String::from("reconstructed guest omitted writes"));
    }
    forged_first_byte_refused(&operations, &cells, expected)
}

fn repeated_crazy_operations(tail: Option<LinearOpcode>) -> Vec<LinearOpcode> {
    let mut operations = vec![LinearOpcode::NoOperation; PREFIX];
    operations.push(LinearOpcode::RelocateDataPointer);
    for _ in 0usize..12 {
        operations.extend([LinearOpcode::CrazyData, LinearOpcode::OutputByte]);
    }
    operations.extend(tail);
    operations.push(LinearOpcode::Halt);
    operations
}

#[test]
fn differing_final_output_can_follow_a_guest_write() -> Result<(), String> {
    let profile = malbolge::current_profile();
    let cells = pair_source_cells(profile)
        .ok_or_else(|| String::from("missing positional encodings"))?;
    let operations = repeated_crazy_operations(None);
    let expected = [89, 63, 44, 72, 80, 27, 89, 63, 44, 72, 80, 27];
    if operations.len() != 34
        || proposed_output_stream(&operations, &cells) != Some(expected)
    {
        return Err("final output seed geometry or transcript drifted".into());
    }
    let original =
        verified_output_stream_layout(profile, &operations, expected, &cells)
            .ok_or_else(|| String::from("independent VM rejected seed"))?;
    let recovered = verified_terminal_layout_range(
        profile,
        expected,
        &cells,
        TerminalSearchRange::new(TerminalSuffix::Output, 34, PREFIX),
    )
    .ok_or_else(|| {
        format!("output terminal missed valid guest {expected:?}")
    })?;
    require_terminal_cell(&recovered, &cells, TerminalSuffix::Output)?;
    let public = verified_short_output_layout(profile, expected, &cells)
        .ok_or_else(|| {
            format!("bounded search missed output-tail guest {expected:?}")
        })?;
    if original.source().len() != 34
        || recovered.source().len() != 34
        || write_count(&recovered) < 12
        || public.source().len() > 36
    {
        return Err("final output search geometry drifted".into());
    }
    Ok(())
}

#[test]
fn final_relocation_loader_seed_admits_independent_guest() -> Result<(), String>
{
    let profile = malbolge::current_profile();
    let cells = pair_source_cells(profile)
        .ok_or_else(|| String::from("missing positional encodings"))?;
    let operations =
        repeated_crazy_operations(Some(LinearOpcode::RelocateDataPointer));
    // Construct source independently of the linear-layout checker, which
    // historically rejected all second data-pointer relocations.
    let source = operations
        .iter()
        .enumerate()
        .map(|(position, &operation)| {
            let slot = super::super::pair_opcode_slot(operation)?;
            cells.get(position).and_then(|cell| cell.get(slot)).copied()
        })
        .collect::<Option<Vec<u8>>>()
        .ok_or_else(|| String::from("missing encoded guest cell"))?;
    let expected = [63, 10, 43, 20, 53, 0, 63, 10, 43, 20, 53, 0];
    if operations.len() != 35
        || terminal_replay::<12>(&source, Vec::new())? != expected
    {
        return Err("independent terminal relocation oracle drifted".into());
    }
    let proved =
        verified_output_stream_layout(profile, &operations, expected, &cells)
            .ok_or_else(|| {
            format!("terminal relocate guest failed proof {expected:?}")
        })?;
    if proved.source() != source || write_count(&proved) != 12 {
        return Err("independent terminal relocation proof drifted".into());
    }
    let reconstructed = verified_terminal_layout_range(
        profile,
        expected,
        &cells,
        TerminalSearchRange::new(TerminalSuffix::Relocate, 35, PREFIX),
    )
    .ok_or_else(|| String::from("terminal j seed missed complete guest"))?;
    require_terminal_cell(&reconstructed, &cells, TerminalSuffix::Relocate)?;
    let public = verified_short_output_layout(profile, expected, &cells)
        .ok_or_else(|| {
            String::from("bounded production missed terminal j guest")
        })?;
    if public.source().len() > 36 {
        return Err("public relocation search geometry drifted".into());
    }
    forged_first_byte_refused(&operations, &cells, expected)
}

fn long_relocated_operations(
    gaps: &[usize],
    terminal: Option<TerminalSuffix>,
) -> Vec<LinearOpcode> {
    let mut operations = vec![LinearOpcode::NoOperation; PREFIX];
    operations.push(LinearOpcode::RelocateDataPointer);
    for index in 0usize..12 {
        if gaps.contains(&index) {
            operations.push(LinearOpcode::NoOperation);
        }
        operations.extend([
            if index.is_multiple_of(4) {
                LinearOpcode::RotateData
            } else {
                LinearOpcode::CrazyData
            },
            LinearOpcode::OutputByte,
        ]);
    }
    operations.extend(terminal.map(|suffix| suffix.before_halt().0));
    operations.push(LinearOpcode::Halt);
    operations
}

#[test]
fn longer_relocated_guest_exposes_wider_source_geometry() -> Result<(), String>
{
    let profile = malbolge::current_profile();
    let cells = pair_source_cells(profile)
        .ok_or_else(|| String::from("missing positional source cells"))?;
    let operations = long_relocated_operations(&[1, 3, 5, 7, 9], None);
    let expected = [181, 79, 66, 61, 51, 8, 80, 35, 180, 77, 93, 49];
    if operations.len() != 39
        || proposed_output_stream(&operations, &cells) != Some(expected)
    {
        return Err("long relocated seed drifted".into());
    }
    let original =
        verified_output_stream_layout(profile, &operations, expected, &cells)
            .ok_or_else(|| {
            String::from("seeded source lacks independent VM proof")
        })?;
    let recovered = verified_short_output_layout(profile, expected, &cells)
        .ok_or_else(|| String::from("bounded search missed long guest"))?;
    if write_count(&original) != 12
        || write_count(&recovered) != 12
        || !(37..=39).contains(&recovered.source().len())
    {
        return Err("long relocated write geometry drifted".into());
    }
    forged_first_byte_refused(&operations, &cells, expected)
}

fn verify_long_terminal(
    terminal: TerminalSuffix,
    expected: [u8; 12],
) -> Result<(), String> {
    let profile = malbolge::current_profile();
    let cells =
        pair_source_cells(profile).ok_or("missing positional source cells")?;
    let operations = long_relocated_operations(&[1, 3, 5, 7], Some(terminal));
    if operations.len() != 39 {
        return Err("long terminal seed geometry drifted".into());
    }
    let original =
        encode_linear_layout(profile, &operations).map_err(|error| {
            format!("independent long terminal encoding: {error:?}")
        })?;
    replay_terminal_controls(original.source(), expected, [Vec::new(), vec![
        0, 255, 1,
    ]])?;
    let proved =
        verified_output_stream_layout(profile, &operations, expected, &cells)
            .ok_or("independent long terminal proof rejected")?;
    if proved.source() != original.source() {
        return Err("long terminal source proof drifted".into());
    }
    let recovered = verified_short_output_layout(profile, expected, &cells)
        .ok_or_else(|| {
            format!("bounded search missed long terminal: {expected:?}")
        })?;
    require_terminal_cell(&recovered, &cells, terminal)?;
    if !(37..=39).contains(&recovered.source().len()) {
        return Err("long terminal search geometry drifted".into());
    }
    match terminal {
        TerminalSuffix::Crazy if write_count(&recovered) >= 13 => {},
        TerminalSuffix::Rotate if write_count(&recovered) == 13 => {
            different_tail_refused(
                &operations,
                &cells,
                expected,
                LinearOpcode::NoOperation,
            )?;
        },
        TerminalSuffix::Noop if write_count(&original) == 12 => {
            different_tail_refused(
                &operations,
                &cells,
                expected,
                LinearOpcode::RotateData,
            )?;
        },
        TerminalSuffix::Crazy
        | TerminalSuffix::Rotate
        | TerminalSuffix::Noop
        | TerminalSuffix::Output
        | TerminalSuffix::Relocate => {
            return Err("long terminal write geometry drifted".into());
        },
    }
    forged_first_byte_refused(&operations, &cells, expected)?;
    replay_terminal_controls(recovered.source(), expected, [Vec::new(), vec![
        0, 255, 1,
    ]])
}

#[test]
fn longer_relocated_guest_with_crazy_terminal_is_recovered()
-> Result<(), String> {
    verify_long_terminal(TerminalSuffix::Crazy, [
        161, 17, 44, 11, 40, 16, 45, 10, 161, 255, 163, 255,
    ])
}

#[test]
fn longer_relocated_guest_with_rotate_terminal_is_recovered()
-> Result<(), String> {
    verify_long_terminal(TerminalSuffix::Rotate, [
        177, 138, 183, 136, 177, 138, 180, 136, 176, 136, 179, 130,
    ])
}

#[test]
fn long_noop_tail_reconstructs_twelve_byte_guest() -> Result<(), String> {
    verify_long_terminal(TerminalSuffix::Noop, [
        163, 16, 48, 16, 42, 17, 44, 17, 162, 1, 166, 252,
    ])
}

#[test]
fn last_split_region_completion_gets_a_verification_slot() -> Result<(), String>
{
    // Two live relocations can produce matching output only after the
    // latest body cell. Early complete traces must not consume all four
    // independent checks before that source phase is explored.
    let profile = malbolge::current_profile();
    let cells = pair_source_cells(profile)
        .ok_or_else(|| String::from("missing graphical source cells"))?;
    let geometry = SearchGeometry {
        memory: &[],
        prefix: 8,
        prefix_outputs: 0,
        source_length: 20,
    };
    let positions = [12];
    let spec = SplitSearchSpec {
        additional_relocations: &positions,
        geometry: &geometry,
        step_budget: 8_192,
        terminal: TerminalSuffix::Noop,
    };
    let last_body = geometry.source_length - 3;
    let mut checked = Vec::new();
    let accepted = proposed_split_geometry_with_budget_checked(
        (profile, &cells),
        spec,
        [0],
        |operations| {
            checked.push(operations.to_vec());
            (operations.get(last_body) == Some(&LinearOpcode::OutputByte))
                .then(|| operations.to_vec())
        },
    )
    .ok_or_else(|| {
        String::from("early split completion starved last body output")
    })?;
    let (last, earlier) =
        checked.split_last().ok_or("missing completion attempts")?;
    if checked.len() != MAX_COMPLETION_CHECKS_PER_GEOMETRY
        || &accepted != last
        || accepted.get(last_body) != Some(&LinearOpcode::OutputByte)
        || earlier.iter().any(|operations| {
            operations
                .get(last_body)
                .is_none_or(|op| *op == LinearOpcode::OutputByte)
        })
    {
        return Err("split completion lost the reserved last-body slot".into());
    }
    Ok(())
}

#[test]
fn completed_split_geometry_retries_rejected_guest_candidates()
-> Result<(), String> {
    // The first full trace after a second live j is only a proposal.
    let profile = malbolge::current_profile();
    let cells = pair_source_cells(profile)
        .ok_or_else(|| String::from("missing positional source cells"))?;
    let geometry = SearchGeometry {
        memory: &[],
        prefix: 8,
        prefix_outputs: 0,
        source_length: 20,
    };
    let positions = [12];
    let spec = SplitSearchSpec {
        additional_relocations: &positions,
        geometry: &geometry,
        step_budget: 8_192,
        terminal: TerminalSuffix::Noop,
    };
    let mut examined = Vec::new();
    let accepted = proposed_split_geometry_with_budget_checked(
        (profile, &cells),
        spec,
        [0],
        |operations| {
            examined.push(operations.to_vec());
            (examined.len() == 2).then(|| operations.to_vec())
        },
    )
    .ok_or_else(|| {
        String::from("first rejected split completion stopped search")
    })?;
    let [first, second] = examined.as_slice() else {
        return Err("split admission did not retry exactly once".into());
    };
    if first == second
        || &accepted != second
        || accepted
            .iter()
            .filter(|&&op| op == LinearOpcode::RelocateDataPointer)
            .count()
            != 2
    {
        return Err(
            "split admission lost its distinct two-relocation retry".into()
        );
    }
    let mut rejected = 0;
    let no_guest = proposed_split_geometry_with_budget_checked(
        (profile, &cells),
        spec,
        [0],
        |_| {
            rejected += 1;
            None::<Vec<LinearOpcode>>
        },
    );
    if no_guest.is_some() || rejected != MAX_COMPLETION_CHECKS_PER_GEOMETRY {
        return Err(format!(
            "split admission rejection budget drifted: {rejected}"
        ));
    }
    Ok(())
}

#[test]
fn split_search_looks_past_live_relocations_for_future_writes()
-> Result<(), String> {
    let profile = malbolge::current_profile();
    let cells = pair_source_cells(profile)
        .ok_or_else(|| String::from("missing positional decoder"))?;
    let geometry = SearchGeometry {
        memory: &[],
        prefix: 8,
        prefix_outputs: 0,
        source_length: 15,
    };
    let spec = SplitSearchSpec {
        additional_relocations: &[11],
        geometry: &geometry,
        step_budget: 1_000,
        terminal: TerminalSuffix::Output,
    };
    let (addresses, source) =
        split_unwritten_addresses(profile, &cells, &spec, [0x36, 0x08])
            .ok_or_else(|| String::from("missing real second-j geometry"))?;
    if addresses.get(11) != Some(&None) {
        return Err("live relocation invented a loader operand".into());
    }
    let first_region = addresses
        .get(9)
        .copied()
        .flatten()
        .ok_or("missing first region")?;
    let second_region = addresses
        .get(12)
        .copied()
        .flatten()
        .ok_or("missing second region")?;
    if Some(second_region) == first_region.checked_add(3) {
        return Err("second relocation did not change region".into());
    }
    let next = future_split_words(&addresses, &source, profile, 9);
    let first = super::super::layout::unwritten_loader_word(
        &source,
        first_region.checked_add(1).ok_or("first region overflow")?,
        profile,
    )
    .map_err(|error| format!("first future word: {error:?}"))?;
    let relocated = super::super::layout::unwritten_loader_word(
        &source,
        second_region,
        profile,
    )
    .map_err(|error| format!("relocated future word: {error:?}"))?;
    if next != [Some(first), Some(relocated), None, None] {
        return Err(format!("split lookahead drifted: {next:?}"));
    }

    Ok(())
}

#[test]
fn dense_split_beam_does_not_invent_missing_loader_words() {
    // A relocation can leave fewer provable future operands than the
    // beam's four-cell lookahead. Unknown cells are not zero data words.
    let profile = malbolge::current_profile();
    let future =
        future_split_words(&[Some(15), None, None, None], &[0; 4], profile, 0);
    assert_eq!(future, [None; 4]);
    let states = (0u32..8_192)
        .map(|high| ((0usize, high * 256 + 3), 0usize))
        .collect::<BTreeMap<_, _>>();
    let mut steps = vec![SearchStep {
        operation: LinearOpcode::NoOperation,
        predecessor: 0,
    }];
    let survivors = append_successors(
        &states,
        &mut steps,
        SearchWord {
            future,
            remaining: 22,
            target_emitted: 8,
            value: 0,
        },
        [3, 53, 53, 53, 53, 53, 53, 53],
    );
    assert!(!survivors.is_empty());
    assert!(
        !survivors.contains_key(&(1, 259)),
        "unknown future word was interpreted as a proven zero operand"
    );

    // With one real future word 2, the middle word needs an additional
    // real zero word to reach 255 through two consecutive guest p writes.
    // A missing second word must not be silently supplied as zero.
    let expected = [3, 255, 255, 255, 255, 255, 255, 255];
    for (second, should_retain) in [(None, false), (Some(0), true)] {
        let control_survivors = advance_frontier(
            &states,
            &mut steps,
            ([Some(2), second, None, None], 22, 0),
            expected,
        );
        assert_eq!(
            control_survivors.contains_key(&(1, 259)),
            should_retain,
            "beam did not distinguish an absent word from an actual zero"
        );
    }
    assert_eq!(malbolge::profile_crazy(0, 259, 15) & 255, 53);
    assert_eq!(
        malbolge::profile_crazy(0, malbolge::profile_crazy(2, 259, 15), 15,)
            & 255,
        255
    );
}
