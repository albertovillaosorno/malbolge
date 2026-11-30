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
//   - Source-scratch proposal for an actual Fibonacci C output prefix.
// - Must-Not:
//   - Publish a host-computed byte trace without real guest VM output.
// - Allows:
//   - Inputs: independent unsigned recurrence bytes and code phases.
//   - Outputs: a verified forward-jump source and two real guest effects.
//   - Side effects: bounded normative VM replay only.
// - Split-When:
//   - General source-scratch linker work has separate ownership.
// - Merge-When:
//   - A general guest layout synthesizer proves this geometry.
// - Summary:
//   - A forward jump permits scratch writes to past code cells.

use std::mem::take;

use super::super::{ProfileMachine, RunOutcome, pair_source_cells};
use super::*;

type ExpandedScratchState = (usize, u32, u8);
type ExpandedScratchSeed = (usize, u32);
type FreshScratchCensus = (bool, usize);
type GraphicalScratchStates = BTreeSet<(usize, u32)>;
type GraphicalScratchResult = (GraphicalScratchStates, BTreeSet<u8>);

type FreshScratchLayer<'layer> = (
    &'layer mut [BTreeSet<(u32, usize)>],
    u32,
    usize,
    &'layer [u8; 3],
);

fn require_scratch(
    condition: bool,
    message: &'static str,
) -> Result<(), String> {
    if condition {
        Ok(())
    } else {
        Err(String::from(message))
    }
}

fn replay_scratch(
    profile: &'static ProfileDescriptor,
    layout: &LinearLayout,
    expected: &[u8],
    inputs: &[&[u8]],
) -> Result<(), String> {
    let steps = layout.executed_code_positions().len();
    for input in inputs {
        let mut vm = ProfileMachine::from_source(
            profile,
            layout.source(),
            input.to_vec(),
        )
        .map_err(|error| format!("scratch load: {error:?}"))?;
        let outcome = vm.run(steps);
        if !matches!(outcome,
            Ok(RunOutcome::Terminated { steps: executed, .. })
                if executed == steps)
            || vm.output() != expected
            || vm.input_consumed() != 0
        {
            return Err(format!("scratch replay differs for input {input:?}"));
        }
    }
    Ok(())
}

#[test]
fn source_scratch_retries_rejected_completion() -> Result<(), String> {
    // A complete accumulator/output trace is a proposal, not a guest proof.
    // The first terminal geometry can fail positional decoding while a later
    // source length gives a distinct candidate for the checker to admit.
    let cells = pair_source_cells(malbolge::current_profile())
        .ok_or("missing decoder phases")?;
    let mut rejected = None;
    let mut checks = 0usize;
    let accepted = proposed_source_scratch_with_checker(&cells, [0], |ops| {
        checks = checks.saturating_add(1);
        if rejected.is_none() {
            rejected = Some(ops.to_vec());
            None
        } else {
            Some(ops.to_vec())
        }
    })
    .ok_or("second completed source-scratch path was abandoned")?;
    require_scratch(
        checks == 2
            && rejected.ok_or("no rejected candidate")? != accepted
            && matches!(accepted.last(), Some(LinearOpcode::Halt)),
        "checker failed to admit a distinct second completed proposal",
    )
}

#[test]
fn source_scratch_rejects_all_unverified_completions_with_bounded_work()
-> Result<(), String> {
    let cells = pair_source_cells(malbolge::current_profile())
        .ok_or("missing decoder phases")?;
    let mut checks = 0usize;
    let rejected: Option<Vec<LinearOpcode>> =
        proposed_source_scratch_with_checker(&cells, [0], |_| {
            checks = checks.saturating_add(1);
            None
        });
    require_scratch(
        rejected.is_none() && checks == MAX_COMPLETION_CHECKS_PER_GEOMETRY,
        "rejected completions exceeded verifier budget",
    )
}

#[test]
fn source_scratch_reserves_late_completed_output_phase() -> Result<(), String> {
    // Each early candidate can fail positional decoding, but the same
    // source-scratch grammar can emit its final byte at a later code phase.
    // Keep one of the four verifier slots for that later full trace.
    let profile = malbolge::current_profile();
    let cells = pair_source_cells(profile).ok_or("missing decoder phases")?;
    let jump = (33u8..=126)
        .find(|&byte| {
            malbolge::decode_profile_instruction(u32::from(byte), 0)
                == Some(b'i')
        })
        .ok_or("missing graphical jump")?;
    let target = usize::from(jump).saturating_add(1);
    let late_cutoff = target.saturating_add(12);
    let mut checked = Vec::new();
    let accepted = proposed_source_scratch_with_checker(&cells, [0], |ops| {
        let last_output =
            ops.iter().rposition(|op| *op == LinearOpcode::OutputByte);
        checked.push((ops.len(), last_output));
        (ops.len() > late_cutoff && last_output == ops.len().checked_sub(2))
            .then(|| ops.to_vec())
    })
    .ok_or_else(|| format!("late scratch verifier was starved: {checked:?}"))?;
    let (last_check, early) = checked
        .split_last()
        .ok_or("no completed candidates were verified")?;
    if checked.len() != MAX_COMPLETION_CHECKS_PER_GEOMETRY
        || early.iter().any(|&(len, _)| len > late_cutoff)
        || last_check.0 <= late_cutoff
        || last_check.1 != accepted.len().checked_sub(2)
    {
        return Err(format!("wrong late scratch sampling: {checked:?}"));
    }
    let layout = super::super::encode_linear_layout(profile, &accepted)
        .map_err(|error| format!("late scratch layout: {error:?}"))?;
    replay_scratch(profile, &layout, &[0], &[&[], &[0, 255, 128]])
}

#[test]
fn variable_scratch_retries_rejected_completed_path() -> Result<(), String> {
    // Two distinct full traces can have the same observable output.
    // A failed positional encoding is not a proof against the next trace.
    let profile = malbolge::current_profile();
    let mut first = None;
    let mut attempts = 0usize;
    let second = proposed_variable_source_scratch_at_jump_with_checker(
        profile,
        [0],
        ScratchJumpSpec {
            history_budget: MAX_STEPS_PER_GEOMETRY,
            jump_position: 0,
            prefix_outputs: 0,
        },
        |operations| {
            attempts = attempts.saturating_add(1);
            if first.is_none() {
                first = Some(operations.to_vec());
                None
            } else {
                Some(operations.to_vec())
            }
        },
    )
    .ok_or("lost alternate source-scratch proposal")?;
    require_scratch(
        attempts == 2 && first.ok_or("missing rejected proposal")? != second,
        "variable scratch lost distinct second completion",
    )
}

#[test]
fn variable_scratch_history_budget_precedes_any_admission() {
    let profile = malbolge::current_profile();
    for budget in [0, 1, 2] {
        let mut attempts = 0usize;
        let result = proposed_variable_source_scratch_at_jump_with_checker(
            profile,
            [0],
            ScratchJumpSpec {
                history_budget: budget,
                jump_position: 0,
                prefix_outputs: 0,
            },
            |operations| {
                attempts = attempts.saturating_add(1);
                Some(operations.to_vec())
            },
        );
        assert!(result.is_none());
        assert_eq!(attempts, 0, "budget {budget}");
    }
}

#[test]
fn variable_scratch_all_rejected_completions_are_bounded() {
    let profile = malbolge::current_profile();
    let mut attempts = 0usize;
    let rejected: Option<Vec<LinearOpcode>> =
        proposed_variable_source_scratch_at_jump_with_checker(
            profile,
            [0],
            ScratchJumpSpec {
                history_budget: MAX_STEPS_PER_GEOMETRY,
                jump_position: 0,
                prefix_outputs: 0,
            },
            |_| {
                attempts = attempts.saturating_add(1);
                None
            },
        );
    assert!(rejected.is_none());
    assert_eq!(attempts, MAX_COMPLETION_CHECKS_PER_GEOMETRY);
}

#[test]
fn variable_scratch_reserves_a_late_source_length() -> Result<(), String> {
    // Four checks at the shortest four source lengths miss a later completed
    // guest candidate. Bounded search should sample a late source geometry
    // without increasing the independent verifier's total work allowance.
    let mut examined = Vec::new();
    let accepted = proposed_variable_source_scratch_at_jump_with_checker(
        malbolge::current_profile(),
        [0, 0],
        ScratchJumpSpec {
            history_budget: MAX_STEPS_PER_GEOMETRY,
            jump_position: 0,
            prefix_outputs: 0,
        },
        |operations| {
            examined.push(operations.len());
            (operations.len() > 105).then(|| operations.to_vec())
        },
    )
    .ok_or("no later source-scratch completion received a verifier slot")?;
    let (last, early) =
        examined.split_last().ok_or("missing completion checks")?;
    require_scratch(
        examined.len() == MAX_COMPLETION_CHECKS_PER_GEOMETRY
            && early.iter().all(|&length| length <= 105)
            && *last > 105
            && accepted.len() == *last
            && accepted
                .iter()
                .filter(|op| **op == LinearOpcode::OutputByte)
                .count()
                == 2,
        "later variable scratch completion was not reserved",
    )?;
    let profile = malbolge::current_profile();
    let layout = super::super::encode_linear_layout(profile, &accepted)
        .map_err(|error| format!("late positional layout: {error:?}"))?;
    replay_scratch(profile, &layout, &[0, 0], &[&[255]])
}

#[test]
fn fibonacci_prefix_uses_source_scratch_not_host_output() -> Result<(), String>
{
    let mut previous = 1u32;
    let mut current = 1u32;
    let mut expected = [0u8; 2];
    for byte in &mut expected {
        let next =
            previous.checked_add(current).ok_or("Fibonacci overflow")? & 255;
        *byte = u8::try_from(if next & 1 == 0 {
            next
        } else {
            next ^ 0x5a
        })
        .map_err(|error| error.to_string())?;
        previous = current;
        current = next;
    }
    require_scratch(expected == [0x02, 0x59], "Fibonacci prefix differs")?;
    let profile = malbolge::current_profile();
    let cells = pair_source_cells(profile).ok_or("missing decoder phases")?;
    let layout =
        verified_source_scratch_output_layout(profile, expected, &cells)
            .ok_or("source-scratch prefix proposal missed real C effects")?;
    require_scratch(
        layout.source().len() > 99
            && layout
                .data_write_positions()
                .iter()
                .flatten()
                .any(|&address| {
                    usize::try_from(address)
                        .is_ok_and(|value| value < layout.source().len())
                }),
        "Fibonacci witness lacks a reached scratch write",
    )?;
    replay_scratch(profile, &layout, &expected, &[&[], &[0, 255, 128]])
}

#[test]
fn scratch_emits_third_byte_after_jump() -> Result<(), String> {
    let expected = [0x02, 0x59, 0x1b];
    let profile = malbolge::current_profile();
    let cells = pair_source_cells(profile).ok_or("missing decoder phases")?;
    let layout =
        verified_source_scratch_output_layout(profile, expected, &cells)
            .ok_or("missing third guest effect")?;
    replay_scratch(profile, &layout, &expected, &[&[], &[0, 255, 128]])
}

#[test]
fn variable_source_scratch_emits_masked_twelve_fibonacci_bytes()
-> Result<(), String> {
    let expected = [
        0x02, 0x19, 0x1f, 0x08, 0x17, 0x0f, 0x02, 0x0d, 0x03, 0x10, 0x13, 0x03,
    ];
    let profile = malbolge::current_profile();
    let layout = verified_variable_source_scratch_layout(profile, expected)
        .ok_or("missing twelve real masked Fibonacci effects")?;
    require_scratch(
        layout.source().len() > layout.executed_code_positions().len()
            && layout
                .data_write_positions()
                .iter()
                .flatten()
                .any(|&write| {
                    usize::try_from(write)
                        .is_ok_and(|value| value < layout.source().len())
                }),
        "twelve-byte guest lacks skipped source scratch",
    )?;
    replay_scratch(profile, &layout, &expected, &[&[], &[255, 0, 128]])
}

// Independent scalar state enumeration for one finite guest grammar, not
// arbitrary byte synthesis: pristine graphical operands behind one jump.
fn advance_graphical_scratch_states(
    frontier: &GraphicalScratchStates,
    operand_words: &[Vec<u32>],
    scratch_limit: usize,
) -> GraphicalScratchStates {
    let mut next = BTreeSet::new();
    for &(length, accumulator) in frontier {
        if length.saturating_add(2) > scratch_limit {
            continue;
        }
        let address = length.saturating_add(1);
        _ = next.insert((address, accumulator));
        let Some(words) = operand_words.get(address) else {
            continue;
        };
        for &word in words {
            let crazy = malbolge::profile_crazy(word, accumulator, 15);
            let rotated = malbolge::profile_rotate(
                word,
                malbolge::current_profile().memory_words(),
            );
            _ = next.insert((address, crazy));
            _ = next.insert((address, rotated));
        }
    }
    next
}

fn bounded_graphical_scratch_reachability(
    initial: GraphicalScratchStates,
    operand_words: &[Vec<u32>],
    scratch_limit: usize,
    target: Option<u8>,
) -> GraphicalScratchResult {
    let mut frontier = initial;
    let mut output_states = BTreeSet::new();
    let mut reachable_bytes = BTreeSet::new();
    for depth in 0usize..=12usize {
        for &(length, accumulator) in &frontier {
            if length >= scratch_limit {
                continue;
            }
            let Some(low_byte) = u8::try_from(accumulator & 255).ok() else {
                continue;
            };
            _ = reachable_bytes.insert(low_byte);
            if target == Some(low_byte) {
                _ = output_states
                    .insert((length.saturating_add(1), accumulator));
            }
        }
        if depth == 12usize {
            break;
        }
        frontier = advance_graphical_scratch_states(
            &frontier,
            operand_words,
            scratch_limit,
        );
    }
    (output_states, reachable_bytes)
}

fn graphical_operand_words(
    profile: &ProfileDescriptor,
    target: usize,
) -> Vec<Vec<u32>> {
    (0..target)
        .map(|address| {
            (33u8..=126)
                .filter(|&word| {
                    matches!(
                        u32::try_from(address).ok().and_then(|phase| {
                            malbolge::decode_profile_instruction(
                                u32::from(word), phase,
                            )
                        }),
                        Some(opcode) if [
                            b'o', b'j', b'p', b'*', b'i', b'v',
                            profile.input_instruction(),
                            profile.output_instruction(),
                        ].contains(&opcode)
                    )
                })
                .map(u32::from)
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>()
}

#[test]
fn original_fibonacci_third_byte_exceeds_graphical_scratch_grammar()
-> Result<(), String> {
    let profile = malbolge::current_profile();
    let first = (33u8..=126)
        .find(|&word| {
            malbolge::decode_profile_instruction(u32::from(word), 0)
                == Some(b'i')
        })
        .ok_or("no first jump")?;
    let target = usize::from(first).checked_add(1).ok_or("jump overflow")?;
    let scratch_limit = target.checked_sub(2).ok_or("short scratch")?;
    let operand_words = graphical_operand_words(profile, target);
    let mut states = BTreeSet::from([(0, 0u32)]);
    for byte in [0x02, 0x59] {
        let (completed, _) = bounded_graphical_scratch_reachability(
            states,
            &operand_words,
            scratch_limit,
            Some(byte),
        );
        if completed.is_empty() {
            return Err(format!("source-scratch prefix stopped at {byte:02x}"));
        }
        states = completed;
    }
    let (_, third_bytes) = bounded_graphical_scratch_reachability(
        states,
        &operand_words,
        scratch_limit,
        None,
    );
    require_scratch(
        third_bytes.len() == 205 && !third_bytes.contains(&0x5f),
        "finite arithmetic frontier differs",
    )?;
    // The exact finite grammar below includes every forward relocation,
    // not just twelve arithmetic steps after the prior two output effects.
    let (complete, census) = fresh_graphical_scratch_reachability(
        profile,
        &operand_words,
        scratch_limit,
        [2, 89, 95],
    )?;
    require_scratch(
        census == 96_732 && !complete,
        "fresh grammar census differs",
    )?;
    // A positive control is independently executed as an 11-step guest in
    // relocated_scratch_guest_executes_three_distinct_bytes.
    let (reachable_control, _) = fresh_graphical_scratch_reachability(
        profile,
        &operand_words,
        scratch_limit,
        [2, 89, 93],
    )?;
    require_scratch(
        reachable_control
            && third_bytes.contains(&0x5d)
            && third_bytes.contains(&0x79),
        "fresh grammar lost independent positive controls",
    )
}

/// Exhaust the fresh graphical scratch gap after a phase-zero code jump.
///
/// The exact accumulator and next output index are keyed by the data pointer.
/// Source cells are independently selected from all eight loader-valid bytes
/// for their decoder phases. Any number of strictly forward `j` relocations
/// may skip untouched operands; D always increases, so the graph is acyclic.
/// Writes to past cells do occur, but no rewritten operand can be revisited.
/// Backward relocation, a different jump geometry and expanded memory remain
/// excluded. This is a complete result only for that finite guest grammar.
fn fresh_graphical_scratch_reachability(
    profile: &ProfileDescriptor,
    operands: &[Vec<u32>],
    scratch_limit: usize,
    expected: [u8; 3],
) -> Result<FreshScratchCensus, String> {
    let capacity = scratch_limit
        .checked_add(2)
        .ok_or("scratch capacity overflow")?;
    let mut layers = vec![BTreeSet::<(u32, usize)>::new(); capacity];
    let _inserted = layers
        .get_mut(1)
        .ok_or("missing initial layer")?
        .insert((0, 0));
    let mut explored = 0usize;
    let mut completed = false;
    for at in 1..=scratch_limit {
        let states = take(layers.get_mut(at).ok_or("missing scratch layer")?);
        explored = explored
            .checked_add(states.len())
            .ok_or("census overflow")?;
        for (accumulator, emitted) in states {
            if emitted == expected.len() {
                completed = true;
                continue;
            }
            advance_fresh_scratch(
                profile,
                operands,
                (at, scratch_limit),
                (&mut layers, accumulator, emitted, &expected),
            )?;
        }
    }
    completed |= layers
        .last()
        .ok_or("missing terminal layer")?
        .iter()
        .any(|&(_, emitted)| emitted == expected.len());
    Ok((completed, explored))
}

fn advance_fresh_scratch(
    profile: &ProfileDescriptor,
    operands: &[Vec<u32>],
    (at, scratch_limit): (usize, usize),
    (layers, accumulator, emitted, expected): FreshScratchLayer<'_>,
) -> Result<(), String> {
    let next = at.checked_add(1).ok_or("next scratch layer overflow")?;
    let next_layer =
        layers.get_mut(next).ok_or("missing next scratch layer")?;
    let target = expected.get(emitted).ok_or("invalid output progress")?;
    if u8::try_from(accumulator & 255).ok() == Some(*target) {
        let emitted_next =
            emitted.checked_add(1).ok_or("output count overflow")?;
        _ = next_layer.insert((accumulator, emitted_next));
    }
    if at == scratch_limit {
        return Ok(());
    }
    _ = next_layer.insert((accumulator, emitted));
    for &word in operands.get(at).ok_or("missing graphical operands")? {
        let layer = layers.get_mut(next).ok_or("missing arithmetic layer")?;
        _ = layer.insert((
            malbolge::profile_crazy(word, accumulator, profile.word_trits()),
            emitted,
        ));
        _ = layer.insert((
            malbolge::profile_rotate(word, profile.memory_words()),
            emitted,
        ));
        let destination = usize::try_from(word)
            .map_err(|error| error.to_string())?
            .checked_add(1)
            .ok_or("relocation overflow")?;
        if destination > next && destination <= scratch_limit {
            _ = layers
                .get_mut(destination)
                .ok_or("missing relocation layer")?
                .insert((accumulator, emitted));
        }
    }
    Ok(())
}

fn graphical_opcode(phase: u32, opcode: u8) -> Result<u8, String> {
    (33u8..=126)
        .find(|&byte| {
            malbolge::decode_profile_instruction(u32::from(byte), phase)
                == Some(opcode)
        })
        .ok_or_else(|| format!("missing opcode {opcode} at phase {phase}"))
}

fn writes_inside_source(layout: &LinearLayout) -> bool {
    layout
        .data_write_positions()
        .iter()
        .flatten()
        .all(|&write| {
            usize::try_from(write)
                .is_ok_and(|address| address < layout.source().len())
        })
}

fn replay_delayed_scratch(
    profile: &'static ProfileDescriptor,
    layout: &LinearLayout,
) -> Result<(), String> {
    let mut vm =
        ProfileMachine::from_source(profile, layout.source(), Vec::new())
            .map_err(|error| format!("delayed guest load: {error:?}"))?;
    let steps = layout.executed_code_positions().len();
    let outcome = vm.run(steps);
    let exact_halt = matches!(
        outcome,
        Ok(RunOutcome::Terminated { steps: executed, .. })
            if executed == steps
    );
    require_scratch(
        exact_halt && vm.input_consumed() == 0 && vm.output().len() == 2,
        "initial delayed replay did not establish two output bytes",
    )?;
    replay_scratch(profile, layout, vm.output(), &[&[255, 0, 128]])
}

#[test]
fn delayed_forward_jump_keeps_scratch_writes_behind_code() -> Result<(), String>
{
    let profile = malbolge::current_profile();
    // An initial no-op advances C and D before the source-backed jump. The
    // jump target depends on its actual decoder phase, not phase zero.
    for jump_position in [1usize, 2, 3] {
        let phase =
            u32::try_from(jump_position).map_err(|error| error.to_string())?;
        let target = usize::from(graphical_opcode(phase, b'i')?)
            .checked_add(1)
            .ok_or("jump target overflow")?;
        let target_word =
            u32::try_from(target).map_err(|error| error.to_string())?;
        let mut operations = vec![LinearOpcode::NoOperation; target];
        *operations
            .get_mut(jump_position)
            .ok_or("missing jump position")? =
            LinearOpcode::JumpForward { target: target_word };
        operations.extend([
            LinearOpcode::CrazyData,
            LinearOpcode::OutputByte,
            LinearOpcode::RotateData,
            LinearOpcode::OutputByte,
            LinearOpcode::Halt,
        ]);
        let layout =
            super::super::encode_linear_layout(profile, &operations)
                .map_err(|error| format!("delayed jump layout: {error:?}"))?;
        let reached = layout.executed_code_positions();
        let next = jump_position
            .checked_add(1)
            .ok_or("jump position overflow")?;
        require_scratch(
            reached.get(jump_position) == Some(&phase)
                && reached.get(next) == Some(&target_word),
            "delayed jump reached unexpected code positions",
        )?;
        let writes: Vec<_> = reached
            .iter()
            .zip(layout.data_write_positions())
            .filter_map(|(&code, write)| write.map(|address| (code, address)))
            .collect();
        require_scratch(
            writes.len() == 2
                && writes_inside_source(&layout)
                && writes.iter().all(|&(code, address)| address < code),
            "scratch writes do not stay behind executing code",
        )?;
        replay_delayed_scratch(profile, &layout)?;
    }
    Ok(())
}

#[test]
fn skipped_jump_and_input_codes_are_inert_guest_data() -> Result<(), String> {
    let profile = malbolge::current_profile();
    let target = u32::from(graphical_opcode(0, b'i')?)
        .checked_add(1)
        .ok_or("jump target overflow")?;
    let target_index =
        usize::try_from(target).map_err(|error| error.to_string())?;
    for opcode in [b'i', profile.input_instruction()] {
        let operand = graphical_opcode(1, opcode)?;
        let mut operations = vec![LinearOpcode::NoOperation; target_index];
        *operations.first_mut().ok_or("missing jump operation")? =
            LinearOpcode::JumpForward { target };
        *operations.get_mut(1).ok_or("missing scratch operand")? =
            LinearOpcode::SkippedDataByte { byte: u32::from(operand) };
        operations.extend([
            LinearOpcode::CrazyData,
            LinearOpcode::OutputByte,
            LinearOpcode::Halt,
        ]);
        let layout = super::super::encode_linear_layout(profile, &operations)
            .map_err(|error| format!("scratch layout: {error:?}"))?;
        require_scratch(
            layout
                .data_write_positions()
                .iter()
                .flatten()
                .copied()
                .eq([1]),
            "skipped opcodes were not treated as inert scratch data",
        )?;
        let word = malbolge::profile_crazy(
            u32::from(operand),
            0,
            profile.word_trits(),
        );
        let result =
            u8::try_from(word & 255).map_err(|error| error.to_string())?;
        replay_scratch(profile, &layout, &[result], &[&[], &[255, 0, 128]])?;
    }
    Ok(())
}

#[test]
fn delayed_jump_replays_complete_source_fibonacci() -> Result<(), String> {
    // This unsigned-C recurrence is independent of the guest proposal.
    let mut previous = 1u32;
    let mut current = 1u32;
    let mut expected = [0u8; 12];
    for output in &mut expected {
        let next = previous.wrapping_add(current) & 255;
        *output = u8::try_from(
            (if next & 1 == 0 {
                next
            } else {
                next ^ 0x1a
            }) & 31,
        )
        .map_err(|error| error.to_string())?;
        previous = current;
        current = next;
    }
    require_scratch(
        expected
            == [
                0x02, 0x19, 0x1f, 0x08, 0x17, 0x0f, 0x02, 0x0d, 0x03, 0x10,
                0x13, 0x03,
            ],
        "independent Fibonacci reference changed",
    )?;
    let profile = malbolge::current_profile();
    let layout =
        verified_variable_source_scratch_at_jump(profile, expected, 1, 0)
            .ok_or("missing delayed guest scratch proof")?;
    let reached = layout.executed_code_positions();
    require_scratch(
        reached.get(..2) == Some(&[0, 1][..])
            && reached.get(2).is_some_and(|&code| code > 2)
            && reached.len() == 47
            && writes_inside_source(&layout),
        "delayed Fibonacci guest geometry differs",
    )?;
    replay_scratch(profile, &layout, &expected, &[&[], &[255, 0, 128]])?;
    require_scratch(
        verified_variable_source_scratch_at_jump(profile, [2, 89, 95], 1, 0)
            .is_none(),
        "fresh delayed scratch accepted an out-of-grammar byte",
    )
}

#[test]
fn leading_zero_outputs_precede_real_scratch_jump() -> Result<(), String> {
    // A source statement can emit an initial NUL before a bounded C loop.
    // It is an actual reached guest output instruction, not a host prefix.
    let expected = [0, 0, 2, 25, 31, 8, 23, 15, 2, 13, 3, 16];
    let profile = malbolge::current_profile();
    let layout =
        verified_variable_source_scratch_at_jump(profile, expected, 2, 2)
            .ok_or("missing two source-proven NUL effects")?;
    let reached = layout.executed_code_positions();
    require_scratch(
        reached.get(..3) == Some(&[0, 1, 2][..])
            && reached.get(3).is_some_and(|&code| code > 3),
        "zero effects do not precede the real jump",
    )?;
    replay_scratch(profile, &layout, &expected, &[&[], &[0, 255, 128]])?;
    require_scratch(
        verified_variable_source_scratch_at_jump(profile, expected, 2, 3)
            .is_none()
            && verified_variable_source_scratch_at_jump(
                profile,
                [2, 0, 2],
                2,
                1,
            )
            .is_none(),
        "invalid prefix output count was accepted",
    )
}

#[test]
fn relocated_scratch_guest_executes_three_distinct_bytes() -> Result<(), String>
{
    let profile = malbolge::current_profile();
    let expected = [0x02, 0x59, 0x5d];
    let layout =
        verified_relocated_source_scratch_at_jump(profile, expected, 0)
            .ok_or("missing relocated scratch guest witness")?;
    let relocated = layout.data_pointer_positions().windows(2).any(|pair| {
        matches!(pair, [first, second]
            if *second > first.saturating_add(1))
    });
    require_scratch(
        layout.source().len() == 109
            && layout.executed_code_positions().len() == 11
            && relocated
            && writes_inside_source(&layout),
        "relocated scratch witness lost its exact geometry",
    )?;
    replay_scratch(profile, &layout, &expected, &[&[], &[255, 0, 128]])
}

fn source_scratch_relocation_prefix(
    profile: &'static ProfileDescriptor,
) -> Result<Vec<LinearOpcode>, String> {
    let cells = pair_source_cells(profile).ok_or("missing decoder cells")?;
    let prefix =
        verified_source_scratch_output_layout(profile, [2, 89], &cells)
            .ok_or("missing source-proven Fibonacci prefix")?;
    let reached = prefix.executed_code_positions();
    let target_word = *reached.get(1).ok_or("missing reached jump target")?;
    let target =
        usize::try_from(target_word).map_err(|error| error.to_string())?;
    let mut operations = vec![LinearOpcode::NoOperation; target];
    *operations.first_mut().ok_or("missing jump operation")? =
        LinearOpcode::JumpForward { target: target_word };
    for (operation, &source_byte) in
        operations.iter_mut().zip(prefix.source()).skip(1)
    {
        *operation = LinearOpcode::SkippedDataByte {
            byte: u32::from(source_byte),
        };
    }
    let end = reached.len().checked_sub(1).ok_or("missing halt")?;
    for &code in reached.get(1..end).ok_or("missing reached prefix")? {
        let address =
            usize::try_from(code).map_err(|error| error.to_string())?;
        let source_byte =
            *prefix.source().get(address).ok_or("missing reached byte")?;
        let decoded =
            malbolge::decode_profile_instruction(u32::from(source_byte), code)
                .ok_or("missing reached decoder")?;
        operations.push(match decoded {
            b'o' => LinearOpcode::NoOperation,
            b'p' => LinearOpcode::CrazyData,
            b'*' => LinearOpcode::RotateData,
            output if output == profile.output_instruction() => {
                LinearOpcode::OutputByte
            },
            _ => return Err(format!("unexpected reached opcode {decoded}")),
        });
    }
    // The final original output leaves D=84. A genuine rotate at D=85
    // writes a 15-trit value into skipped graphical source memory. The
    // source-backed j at D=91 reads graphical 84 and moves back to D=85;
    // a second j reads the *changed* word and enters expanded memory.
    require_scratch(
        prefix.data_pointer_positions().last() == Some(&84),
        "original scratch prefix did not leave D at 84",
    )?;
    *operations
        .get_mut(91)
        .ok_or("missing graphical pointer operand")? =
        LinearOpcode::SkippedDataByte { byte: 84 };
    for at in 84usize..91 {
        operations.push(if at == 85 {
            LinearOpcode::RotateData
        } else {
            LinearOpcode::NoOperation
        });
    }
    operations.extend([
        LinearOpcode::RelocateDataPointer,
        LinearOpcode::RelocateDataPointer,
    ]);
    Ok(operations)
}

fn scratch_write_addresses(layout: &LinearLayout) -> BTreeSet<u32> {
    layout
        .data_write_positions()
        .iter()
        .flatten()
        .copied()
        .collect()
}

fn prove_expanded_scratch_writes(
    expanded: &LinearLayout,
    earlier_writes: &BTreeSet<u32>,
    (first, second): (u32, u32),
) -> Result<(), String> {
    let writes = scratch_write_addresses(expanded);
    require_scratch(
        earlier_writes.len().checked_add(2) == Some(writes.len())
            && earlier_writes.is_subset(&writes)
            && writes.contains(&85)
            && writes.contains(&first)
            && writes.contains(&second),
        "expanded scratch write set differs",
    )
}

fn prove_expanded_scratch_arithmetic(
    profile: &'static ProfileDescriptor,
    expanded: &LinearLayout,
    earlier_writes: &BTreeSet<u32>,
) -> Result<ExpandedScratchSeed, String> {
    let pointers = expanded.data_pointer_positions();
    let tail = pointers
        .len()
        .checked_sub(5)
        .ok_or("missing expanded pointers")?;
    let [first, _, second, _, _] = pointers
        .get(tail..)
        .ok_or("missing expanded pointer tail")?
    else {
        return Err("unexpected expanded pointer tail".into());
    };
    let first_index =
        usize::try_from(*first).map_err(|error| error.to_string())?;
    let second_index =
        usize::try_from(*second).map_err(|error| error.to_string())?;
    require_scratch(
        first.checked_add(2) == Some(*second)
            && first_index > expanded.source().len(),
        "expanded scratch arithmetic did not address disjoint loader words",
    )?;
    prove_expanded_scratch_writes(expanded, earlier_writes, (*first, *second))?;
    let first_word = super::super::layout::unwritten_loader_word(
        expanded.source(),
        first_index,
        profile,
    )
    .map_err(|error| format!("first loader word: {error:?}"))?;
    let second_word = super::super::layout::unwritten_loader_word(
        expanded.source(),
        second_index,
        profile,
    )
    .map_err(|error| format!("second loader word: {error:?}"))?;
    let seed = malbolge::profile_rotate(
        u32::from(
            *expanded
                .source()
                .get(85)
                .ok_or("missing rotated scratch operand")?,
        ),
        profile.memory_words(),
    );
    let third = u8::try_from(
        malbolge::profile_crazy(first_word, seed, profile.word_trits()) & 255,
    )
    .map_err(|error| error.to_string())?;
    let fourth = u8::try_from(
        malbolge::profile_rotate(second_word, profile.memory_words()) & 255,
    )
    .map_err(|error| error.to_string())?;
    let expected = [2, 89, third, fourth];
    require_scratch(
        third != 11
            && expected == [2, 89, 185, 182]
            && expanded.executed_code_positions().len() == 98,
        "expanded arithmetic oracle or execution length differs",
    )?;
    replay_scratch(profile, expanded, &expected, &[&[], &[255, 0, 128]])?;
    Ok((first_index, seed))
}

fn expanded_scratch_choices(
    profile: &ProfileDescriptor,
    tail: [u8; 2],
    source_length: usize,
    state: ExpandedScratchState,
) -> Result<Vec<ExpandedScratchState>, String> {
    let (pointer, accumulator, relocations) = state;
    let memory_words = usize::try_from(profile.memory_words())
        .map_err(|error| error.to_string())?;
    if pointer < source_length || pointer >= memory_words {
        return Ok(Vec::new());
    }
    let offset = pointer
        .checked_sub(source_length)
        .ok_or("loader offset underflow")?;
    let index = 2usize
        .checked_add(offset.checked_rem(6).ok_or("loader remainder failed")?)
        .ok_or("loader index overflow")?;
    let word =
        super::super::layout::unwritten_loader_word(&tail, index, profile)
            .map_err(|error| format!("loader recurrence: {error:?}"))?;
    let next = pointer.checked_add(1).ok_or("data pointer overflow")?;
    let mut choices = vec![
        (next, accumulator, relocations),
        (
            next,
            malbolge::profile_crazy(word, accumulator, profile.word_trits()),
            relocations,
        ),
        (
            next,
            malbolge::profile_rotate(word, profile.memory_words()),
            relocations,
        ),
    ];
    if relocations < 2 {
        let relocated = usize::try_from(word)
            .map_err(|error| error.to_string())?
            .checked_add(1)
            .ok_or("relocated pointer overflow")?
            .checked_rem(memory_words)
            .ok_or("invalid memory extent")?;
        choices.push((
            relocated,
            accumulator,
            relocations
                .checked_add(1)
                .ok_or("relocation count overflow")?,
        ));
    }
    choices.retain(|&(address, _, _)| address >= source_length);
    Ok(choices)
}

fn expanded_scratch_frontier(
    profile: &ProfileDescriptor,
    (terminal, length): (u8, usize),
    base_length: usize,
    (data_start, seed): ExpandedScratchSeed,
) -> Result<BTreeSet<ExpandedScratchState>, String> {
    let source_length = base_length
        .checked_add(length)
        .and_then(|sum| sum.checked_add(3))
        .ok_or("source length overflow")?;
    let phase =
        u32::try_from(source_length).map_err(|error| error.to_string())?;
    let tail = [
        graphical_opcode(
            phase.checked_sub(2).ok_or("terminal phase underflow")?,
            terminal,
        )?,
        graphical_opcode(
            phase.checked_sub(1).ok_or("halt phase underflow")?,
            b'v',
        )?,
    ];
    let mut frontier = BTreeSet::from([(data_start, seed, 0u8)]);
    for _ in 0..length {
        let mut next = BTreeSet::new();
        for state in frontier {
            next.extend(expanded_scratch_choices(
                profile,
                tail,
                source_length,
                state,
            )?);
        }
        frontier = next;
    }
    Ok(frontier)
}

fn expanded_scratch_reachable_bytes(
    profile: &ProfileDescriptor,
    base_length: usize,
    data_start: usize,
    seed: u32,
) -> Result<BTreeSet<u8>, String> {
    let mut reachable_bytes = BTreeSet::new();
    for &terminal in b"op*j" {
        for length in 0..=12usize {
            let frontier = expanded_scratch_frontier(
                profile,
                (terminal, length),
                base_length,
                (data_start, seed),
            )?;
            for (_, accumulator, _) in frontier {
                _ = reachable_bytes.insert(
                    u8::try_from(accumulator & 255)
                        .map_err(|error| error.to_string())?,
                );
            }
        }
    }
    Ok(reachable_bytes)
}

#[test]
fn scratch_written_pointer_reaches_loader_expansion() -> Result<(), String> {
    let profile = malbolge::current_profile();
    let operations = source_scratch_relocation_prefix(profile)?;
    let mut short = operations.clone();
    short.extend([LinearOpcode::OutputByte, LinearOpcode::Halt]);
    let layout = super::super::encode_linear_layout(profile, &short)
        .map_err(|error| format!("scratch relocation: {error:?}"))?;
    require_scratch(
        layout.source().len() == 193
            && layout
                .data_pointer_positions()
                .ends_with(&[91, 85, 9_565_964, 9_565_965])
            && 9_565_964 > layout.source().len()
            && layout.executed_code_positions().len() == 95,
        "scratch relocation witness geometry changed",
    )?;
    let earlier_writes = scratch_write_addresses(&layout);
    require_scratch(
        earlier_writes.contains(&85),
        "missing pointer-producing scratch write",
    )?;
    replay_scratch(profile, &layout, &[2, 89, 11], &[&[], &[255, 0, 128]])?;

    // An output immediately after the second j only observes A left by
    // the scratch write. Prove genuine arithmetic *after* that relocation:
    // p writes a loader-expanded operand and * reads another disjoint word.
    let base_length = operations.len();
    let mut expanded_operations = operations;
    expanded_operations.extend([
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::RotateData,
        LinearOpcode::OutputByte,
        LinearOpcode::Halt,
    ]);
    let expanded =
        super::super::encode_linear_layout(profile, &expanded_operations)
            .map_err(|error| {
                format!("expanded scratch arithmetic: {error:?}")
            })?;
    let (data_start, seed) =
        prove_expanded_scratch_arithmetic(profile, &expanded, &earlier_writes)?;

    // The scalar graph deliberately overapproximates admission: it permits
    // rereading written cells and unsafe final operations. Absence below
    // rules out only this bounded fresh-word grammar, not arbitrary source
    // mutation or general Malbolge execution.
    let reachable = expanded_scratch_reachable_bytes(
        profile,
        base_length,
        data_start,
        seed,
    )?;
    require_scratch(
        reachable.len() > 20 && !reachable.contains(&0x5f),
        "expanded bounded fresh-word reachability changed",
    )
}

#[test]
fn relocated_scratch_history_rejects_exhaustion_and_bad_predecessors()
-> Result<(), String> {
    require_scratch(
        RelocatedScratchHistory::new(0).is_none(),
        "zero budget admitted root",
    )?;
    let mut history =
        RelocatedScratchHistory::new(3).ok_or("missing history root")?;
    let mut states = RelocatedScratchStates::new();
    let link = RelocatedScratchLink {
        opcode: LinearOpcode::NoOperation,
        operand: None,
        predecessor: 0,
    };
    let first = (1, 0, false);
    let second = (2, 0, false);
    history
        .insert(&mut states, first, link)
        .ok_or("first record refused")?;
    let invalid = RelocatedScratchLink { predecessor: 2, ..link };
    require_scratch(
        history.insert(&mut states, second, invalid).is_none()
            && history.links.len() == 2
            && !states.contains_key(&second),
        "invalid predecessor changed frontier/history",
    )?;
    let valid = RelocatedScratchLink { predecessor: 1, ..link };
    history
        .insert(&mut states, second, valid)
        .ok_or("last record refused")?;
    history
        .insert(&mut states, second, valid)
        .ok_or("duplicate record refused")?;
    require_scratch(
        history.insert(&mut states, (3, 0, false), valid).is_none()
            && states.len() == 2
            && history.links.len() == 3,
        "budget exhaustion changed frontier/history",
    )?;
    require_scratch(
        history.path(2, 2).is_some_and(|path| path.len() == 2)
            && history.path(2, 1).is_none()
            && history.path(3, 3).is_none(),
        "path exceeded bounds or rejected exact control",
    )?;
    history.links.get_mut(2).ok_or("missing link")?.predecessor = 2;
    require_scratch(
        history.path(2, 3).is_none(),
        "cycle in history reconstructed a candidate",
    )
}

#[test]
fn relocated_scratch_rejects_pending_sibling() -> Result<(), String> {
    let profile = malbolge::current_profile();
    let mut search = RelocatedScratchSearch::new::<2>(profile, 0)
        .ok_or("missing scratch geometry")?;
    let frontier =
        RelocatedScratchStates::from([((1, 0, false), 0), ((2, 0, false), 1)]);
    let mut completed = RelocatedScratchStates::new();
    require_scratch(
        search
            .append_outputs(&frontier, &mut completed, 0)
            .is_none()
            && completed.is_empty()
            && search.history.links.len() == 1,
        "output append accepted a pending sibling",
    )?;
    require_scratch(
        search.advance(&frontier).is_none() && search.history.links.len() == 1,
        "arithmetic append accepted a pending sibling",
    )
}

#[test]
fn early_exit_recurrence_scratch_probe() -> Result<(), String> {
    let profile = malbolge::current_profile();
    let expected = [2, 25, 31, 8, 23, 15, 2];
    let layout =
        verified_variable_source_scratch_at_jump(profile, expected, 0, 0)
            .ok_or("bounded variable scratch failed for complete early exit")?;
    require_scratch(
        layout.source().len() == 124
            && layout.executed_code_positions().len() == 26,
        "early exit scratch geometry differs",
    )?;
    replay_scratch(profile, &layout, &expected, &[&[], &[0, 255, 128]])
}
