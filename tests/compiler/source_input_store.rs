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
//   - Source-typed full-width input-store expectations and refusal cases.
// - Must-Not:
//   - Treat synthetic stores as physical guest execution.
// - Allows:
//   - Inputs: source-authenticated input types and fixed observed inputs.
//   - Outputs: canonical C23 scalar cell values and precise errors.
//   - Side effects: none.
// - Split-When:
//   - A full guest state/dataflow verifier subsumes this focused contract.
// - Merge-When:
//   - Physical input-result operation admission owns both real and typed data.
// - Summary:
//   - Pinned EOF full-width store must not be confused with one raw guest word.

//! Full-width typed input-store obligations, separate from physical tests.

use super::super::typed_cfg_adapter::state_relocation::GuestPlacedOperand;
use super::*;

fn input_observation(
    input: TraceInput,
    semantics: GuestCodeInputSemantics,
    words: u32,
) -> SourceInputSiteObservation {
    SourceInputSiteObservation {
        block: 0,
        code_address: 53,
        destination: GuestPlacedOperand {
            address: 256,
            type_kind: if words == 1 {
                TernaryCfgScalarKind::U8
            } else {
                TernaryCfgScalarKind::I32
            },
            value: 2,
            words,
        },
        function: 0,
        input,
        ordinal: 0,
        raw_accumulator: match input {
            TraceInput::Byte(byte) => u32::from(byte),
            TraceInput::EndOfInput => current_profile().eof_word(),
        },
        semantics,
        trace_index: 53,
    }
}

fn signed_c23() -> GuestCodeInputSemantics {
    GuestCodeInputSemantics::SignedC23 {
        raw_eof_word: current_profile().eof_word(),
        c23_eof_cells: encode_i32_cells(u32::MAX),
    }
}

#[test]
#[expect(
    clippy::panic_in_result_fn,
    reason = "source type assertions"
)]
fn signed_input_requires_two_real_stores_even_for_zero_and_ff()
-> Result<(), SourceInputTraceError> {
    for (input, expected) in [
        (TraceInput::Byte(0), vec![0, 0]),
        (TraceInput::Byte(0xff), vec![255, 0]),
        (TraceInput::EndOfInput, vec![4_644_102, 299]),
    ] {
        let pending = pending_store(input_observation(input, signed_c23(), 2))?;
        assert_eq!(pending.expected, expected);
        assert_eq!(pending.writes, vec![None, None]);
        assert!(pending.completed.is_none());
    }
    Ok(())
}

#[test]
#[expect(
    clippy::panic_in_result_fn,
    reason = "source input width assertions"
)]
fn byte_result_refuses_eof_or_width() -> Result<(), SourceInputTraceError> {
    assert_eq!(
        pending_store(input_observation(
            TraceInput::EndOfInput,
            GuestCodeInputSemantics::ByteU8,
            1,
        ))
        .err(),
        Some(SourceInputTraceError::InputResultMismatch),
    );
    assert_eq!(
        pending_store(input_observation(
            TraceInput::Byte(0xff),
            GuestCodeInputSemantics::ByteU8,
            2,
        ))
        .err(),
        Some(SourceInputTraceError::InputResultMismatch),
    );
    assert_eq!(
        pending_store(input_observation(TraceInput::Byte(0), signed_c23(), 1))
            .err(),
        Some(SourceInputTraceError::InputResultMismatch),
    );
    let byte = pending_store(input_observation(
        TraceInput::Byte(0xff),
        GuestCodeInputSemantics::ByteU8,
        1,
    ))?;
    assert_eq!(byte.expected, [255]);
    assert_eq!(byte.writes, [None]);
    Ok(())
}

// These state-accounting unit tests do not claim guest execution. The public
// verifier obtains every word from the actual normative VM, not this helper.
#[test]
fn input_store_rejects_inconsistent_authenticated_input_observations() {
    let mut byte = input_observation(
        TraceInput::Byte(0xff),
        GuestCodeInputSemantics::ByteU8,
        1,
    );
    byte.destination.type_kind = TernaryCfgScalarKind::I32;
    assert_eq!(
        pending_store(byte).err(),
        Some(SourceInputTraceError::InputResultMismatch),
    );
    byte.destination.type_kind = TernaryCfgScalarKind::U8;
    byte.raw_accumulator = 0;
    assert_eq!(
        pending_store(byte).err(),
        Some(SourceInputTraceError::InvalidInputTransition),
    );

    let mut signed = input_observation(TraceInput::EndOfInput, signed_c23(), 2);
    signed.destination.type_kind = TernaryCfgScalarKind::U32;
    assert_eq!(
        pending_store(signed).err(),
        Some(SourceInputTraceError::InputResultMismatch),
    );
    signed.destination.type_kind = TernaryCfgScalarKind::I32;
    signed.raw_accumulator = 0xff;
    assert_eq!(
        pending_store(signed).err(),
        Some(SourceInputTraceError::InvalidInputTransition),
    );
    signed.raw_accumulator = current_profile().eof_word();
    signed.semantics = GuestCodeInputSemantics::SignedC23 {
        raw_eof_word: 0,
        c23_eof_cells: encode_i32_cells(u32::MAX),
    };
    assert_eq!(
        pending_store(signed).err(),
        Some(SourceInputTraceError::InvalidInputTransition),
    );
}

fn synthetic_tracker(
    input: SourceInputSiteObservation,
) -> Result<StoreTracker, SourceInputTraceError> {
    let pending = pending_store(input)?;
    let words = pending
        .expected
        .iter()
        .enumerate()
        .map(|(index, _value)| {
            let offset = u32::try_from(index)
                .map_err(|_error| SourceInputTraceError::InputResultMismatch)?;
            let address = 256u32
                .checked_add(offset)
                .ok_or(SourceInputTraceError::InputResultMismatch)?;
            Ok((address, 0))
        })
        .collect::<Result<_, _>>()?;
    Ok(StoreTracker {
        error: None,
        frame_writes: Vec::new(),
        influence: GuestInfluence::default(),
        next_input: 1,
        pending: vec![pending],
        trace_index: 54,
        words,
    })
}

#[test]
#[expect(
    clippy::panic_in_result_fn,
    reason = "strict physical store tests"
)]
fn physical_store_accounting_refuses_loader_values_and_partial_c32_writes()
-> Result<(), SourceInputTraceError> {
    let input = input_observation(TraceInput::Byte(0), signed_c23(), 2);
    let mut partial = synthetic_tracker(input)?;
    // Even if the loader state happened to be zero, no write occurred there.
    partial.observe_data_write(256, (54, 54), &BTreeSet::from([0]));
    assert_eq!(
        partial
            .pending
            .first()
            .and_then(|store| store.completed.as_ref()),
        None
    );
    assert_eq!(
        partial.complete().err(),
        Some(SourceInputTraceError::MissingInputResultStore),
    );

    let mut complete = synthetic_tracker(input)?;
    complete.observe_data_write(257, (54, 54), &BTreeSet::from([0]));
    complete.observe_data_write(256, (55, 55), &BTreeSet::from([0]));
    let stores = complete.complete()?;
    assert_eq!(stores.len(), 1);
    assert_eq!(
        stores.first().map(|store| store
            .cells
            .iter()
            .map(|cell| cell.address)
            .collect::<Vec<_>>()),
        Some(vec![256, 257]),
    );
    assert_eq!(
        stores.first().map(|store| store
            .cells
            .iter()
            .map(|cell| cell.trace_index)
            .collect::<Vec<_>>()),
        Some(vec![55, 54]),
    );
    Ok(())
}

#[test]
#[expect(clippy::panic_in_result_fn, reason = "full-width EOF tests")]
fn physical_store_accounting_rejects_wrong_eof_high_word_until_corrected()
-> Result<(), SourceInputTraceError> {
    let input = input_observation(TraceInput::EndOfInput, signed_c23(), 2);
    let mut corrected = synthetic_tracker(input)?;
    let _previous_low = corrected.words.insert(256, 4_644_102);
    corrected.observe_data_write(256, (54, 54), &BTreeSet::from([0]));
    let _previous_high = corrected.words.insert(257, 298);
    corrected.observe_data_write(257, (55, 55), &BTreeSet::from([0]));
    assert_eq!(
        corrected
            .pending
            .first()
            .map(|store| store.completed.as_ref()),
        Some(None),
    );
    assert_eq!(
        corrected
            .pending
            .first()
            .map(|store| store.writes.as_slice()),
        Some([Some((54, 54)), Some((55, 55))].as_slice()),
    );
    let _previous_corrected_high = corrected.words.insert(257, 299);
    corrected.observe_data_write(257, (56, 56), &BTreeSet::from([0]));
    let stores = corrected.complete()?;
    let result = stores.first();
    assert_eq!(result.map(|store| store.cells.len()), Some(2));
    assert_eq!(
        result.map(|store| store
            .cells
            .iter()
            .map(|cell| cell.value)
            .collect::<Vec<_>>()),
        Some(vec![4_644_102, 299]),
    );
    assert_eq!(
        result.map(|store| store
            .cells
            .iter()
            .map(|cell| cell.trace_index)
            .collect::<Vec<_>>()),
        Some(vec![54, 56]),
    );

    let mut wrong = synthetic_tracker(input)?;
    let _wrong_low = wrong.words.insert(256, 4_644_102);
    wrong.observe_data_write(256, (54, 54), &BTreeSet::from([0]));
    let _wrong_high = wrong.words.insert(257, 298);
    wrong.observe_data_write(257, (55, 55), &BTreeSet::from([0]));
    assert_eq!(
        wrong.complete().err(),
        Some(SourceInputTraceError::InputResultMismatch),
    );
    Ok(())
}

#[test]
#[expect(
    clippy::panic_in_result_fn,
    reason = "source input dependency must be demonstrated independently"
)]
fn matching_constant_writes_are_not_input_stores()
-> Result<(), SourceInputTraceError> {
    let input = input_observation(TraceInput::Byte(0), signed_c23(), 2);
    let mut unrelated = synthetic_tracker(input)?;
    unrelated.observe_data_write(256, (54, 54), &BTreeSet::new());
    unrelated.observe_data_write(257, (55, 55), &BTreeSet::new());
    assert_eq!(
        unrelated.complete().err(),
        Some(SourceInputTraceError::InputResultUnrelatedToInput)
    );

    // C23's successful-byte high word may correctly be fixed zero, but
    // the low word must genuinely depend on this physical read.
    let mut mixed = synthetic_tracker(input)?;
    mixed.observe_data_write(256, (54, 54), &BTreeSet::from([0]));
    mixed.observe_data_write(257, (55, 55), &BTreeSet::new());
    assert_eq!(mixed.complete()?.len(), 1);

    let mut wrong_read = synthetic_tracker(input)?;
    wrong_read.observe_data_write(256, (54, 54), &BTreeSet::from([1]));
    wrong_read.observe_data_write(257, (55, 55), &BTreeSet::from([1]));
    assert_eq!(
        wrong_read.complete().err(),
        Some(SourceInputTraceError::InputResultUnrelatedToInput),
        "a different physical getchar cannot authenticate this SSA store"
    );
    Ok(())
}

#[test]
#[expect(
    clippy::panic_in_result_fn,
    reason = "signed finite getchar must authenticate its low-byte result"
)]
fn c23_finite_low_word_cannot_borrow_high_word_dependence()
-> Result<(), SourceInputTraceError> {
    let input = input_observation(TraceInput::Byte(37), signed_c23(), 2);
    let mut forged = synthetic_tracker(input)?;
    let _low_seed = forged.words.insert(256, 37);
    forged.observe_data_write(256, (54, 54), &BTreeSet::new());
    forged.observe_data_write(257, (55, 55), &BTreeSet::from([0]));
    assert_eq!(
        forged.complete().err(),
        Some(SourceInputTraceError::InputResultUnrelatedToInput),
        "C23 low byte may not borrow an unrelated high-word data path",
    );

    let mut valid = synthetic_tracker(input)?;
    let _valid_low_seed = valid.words.insert(256, 37);
    valid.observe_data_write(256, (54, 54), &BTreeSet::from([0]));
    valid.observe_data_write(257, (55, 55), &BTreeSet::new());
    assert_eq!(valid.complete()?.len(), 1);
    Ok(())
}

#[test]
#[expect(
    clippy::panic_in_result_fn,
    reason = "full-width signed EOF provenance regression"
)]
fn c23_eof_high_word_cannot_be_an_unrelated_constant()
-> Result<(), SourceInputTraceError> {
    let input = input_observation(TraceInput::EndOfInput, signed_c23(), 2);
    let mut forged = synthetic_tracker(input)?;
    let _low = forged.words.insert(256, 4_644_102);
    forged.observe_data_write(256, (54, 54), &BTreeSet::from([0]));
    let _high = forged.words.insert(257, 299);
    forged.observe_data_write(257, (55, 55), &BTreeSet::new());
    assert_eq!(
        forged.complete().err(),
        Some(SourceInputTraceError::InputResultUnrelatedToInput),
        "matching high EOF word must not bypass input provenance"
    );

    let mut dependent = synthetic_tracker(input)?;
    let _dependent_low = dependent.words.insert(256, 4_644_102);
    dependent.observe_data_write(256, (54, 54), &BTreeSet::from([0]));
    let _dependent_high = dependent.words.insert(257, 299);
    dependent.observe_data_write(257, (55, 55), &BTreeSet::from([0]));
    assert_eq!(dependent.complete()?.len(), 1);
    Ok(())
}

fn source_cell(position: usize, opcode: u8) -> Result<u8, String> {
    (33..=126u8)
        .find(|byte| {
            malbolge::decode_profile_instruction(
                u32::from(*byte),
                u32::try_from(position).unwrap_or(u32::MAX),
            ) == Some(opcode)
        })
        .ok_or_else(|| format!("missing graphical {opcode} at {position}"))
}

// This deliberately seeds data words for a genuine N15 VM trace. It is a
// checker counterexample, not a published source-C compiler artifact.
#[test]
#[expect(
    clippy::panic_in_result_fn,
    clippy::indexing_slicing,
    clippy::too_many_lines,
    clippy::cognitive_complexity,
    reason = "real signed EOF input and two independently traced frame writes"
)]
fn real_guest_cannot_forge_c23_eof_high_word_with_a_rotate()
-> Result<(), String> {
    let profile = current_profile();
    let source = b"/p*vo"
        .iter()
        .enumerate()
        .map(|(position, opcode)| source_cell(position, *opcode))
        .collect::<Result<Vec<_>, _>>()?;
    let loaded = ProfileMachine::from_source(profile, &source, Vec::new())
        .map_err(|error| error.to_string())?;
    let mut memory = loaded.memory().to_vec();
    // These exact seeds are deliberately chosen so a real EOF /, p, *
    // writes both numerically correct C23 cells without the high word
    // ever receiving data, pointer or control dependence from the read.
    memory[70] = 2_353_200;
    memory[71] = 897;
    let registers = malbolge::ProfileRegisters {
        data_pointer: 69,
        ..malbolge::ProfileRegisters::default()
    };
    let mut vm =
        ProfileMachine::from_state(profile, memory, Vec::new(), registers)
            .map_err(|error| error.to_string())?;
    let mut observation =
        input_observation(TraceInput::EndOfInput, signed_c23(), 2);
    observation.code_address = 0;
    observation.trace_index = 0;
    observation.destination.address = 70;
    let prefix = SourceInputPrefixProof {
        bytes_consumed: 0,
        guest_output: Vec::new(),
        io_events: Vec::new(),
        observations: vec![observation],
        outcome: malbolge::RunOutcome::Terminated {
            reason: malbolge::Termination::HaltInstruction,
            steps: 4,
        },
        output_sites: Vec::new(),
    };
    let mut tracker = StoreTracker::from_machine(&vm, &prefix)
        .map_err(|error| format!("{error:?}"))?;
    let mut trace = Vec::new();
    assert_eq!(
        vm.run_traced(4, &mut |step| trace.push(*step))
            .map_err(|error| error.to_string())?,
        prefix.outcome,
    );
    assert_eq!(trace.len(), 4);
    assert_eq!(trace[0].decoded, Some(b'/'));
    assert_eq!(trace[0].input, Some(TraceInput::EndOfInput));
    assert_eq!(trace[1].decoded, Some(b'p'));
    assert_eq!(
        trace[1]
            .memory_delta
            .data
            .map(|write| (write.address, write.after)),
        Some((70, 4_644_102)),
    );
    assert_eq!(trace[2].decoded, Some(b'*'));
    assert_eq!(
        trace[2]
            .memory_delta
            .data
            .map(|write| (write.address, write.after)),
        Some((71, 299)),
    );
    assert_eq!(trace[3].decoded, Some(b'v'));
    for step in &trace {
        tracker.step(step);
    }
    assert_eq!(
        tracker.complete().err(),
        Some(SourceInputTraceError::InputResultUnrelatedToInput),
        "a correct numeric C23 EOF store needs causal high-word evidence",
    );
    assert_eq!(vm.input_consumed(), 0);
    assert!(vm.output().is_empty());
    Ok(())
}

#[test]
#[expect(
    clippy::indexing_slicing,
    clippy::panic_in_result_fn,
    clippy::cognitive_complexity,
    clippy::excessive_nesting,
    reason = "bounded original N15 guest instructions and dependency effects"
)]
fn real_guest_input_dependence_survives_crazy_but_not_fresh_rotate()
-> Result<(), String> {
    let profile = current_profile();
    for (first, second, dependent) in [
        (b'p', b'p', [true, true]),
        (b'p', b'*', [true, false]),
        (b'*', b'p', [false, false]),
    ] {
        let mut source = Vec::new();
        for opcode in [b'/', b'j', first, second, b'v'] {
            source.push(source_cell(source.len(), opcode)?);
        }
        let tail = (33..=126u8)
            .find(|byte| {
                malbolge::decode_profile_instruction(u32::from(*byte), 5)
                    .is_some_and(|op| b"ji*pv/o<".contains(&op))
            })
            .ok_or("missing valid graphical loader tail")?;
        source.push(tail);
        let data_base = u32::from(source[1]) + 1;
        assert!(
            data_base
                >= u32::try_from(source.len())
                    .map_err(|error| error.to_string())?
        );
        let loaded = ProfileMachine::from_source(profile, &source, vec![])
            .map_err(|error| error.to_string())?;
        for input in [vec![], vec![2], vec![255]] {
            let mut vm = ProfileMachine::from_state(
                profile,
                loaded.memory().to_vec(),
                input.clone(),
                malbolge::ProfileRegisters::default(),
            )
            .map_err(|error| error.to_string())?;
            let mut trace = Vec::new();
            let outcome = vm
                .run_traced(5, &mut |step| trace.push(*step))
                .map_err(|error| error.to_string())?;
            assert_eq!(outcome, malbolge::RunOutcome::Terminated {
                reason: malbolge::Termination::HaltInstruction,
                steps: 5,
            });
            let mut influence = GuestInfluence::default();
            let mut data_influences = Vec::new();
            for step in &trace {
                let effect = influence.step(step, step.input.map(|_v| 0));
                if matches!(step.decoded, Some(b'p' | b'*')) {
                    data_influences.push(effect.contains(&0));
                    assert!(step.memory_reads.data.is_some());
                }
            }
            assert_eq!(data_influences, dependent);
            assert_eq!(trace[0].decoded, Some(b'/'));
            assert_eq!(trace[1].decoded, Some(b'j'));
            assert_eq!(trace[4].decoded, Some(b'v'));
            assert_eq!(vm.input_consumed(), usize::from(!input.is_empty()));
            assert!(vm.output().is_empty());
        }
    }
    Ok(())
}

#[test]
#[expect(
    clippy::panic_in_result_fn,
    reason = "physical two-input state chain from the canonical guest loader"
)]
fn real_guest_second_input_depends_on_both_reads() -> Result<(), String> {
    let profile = current_profile();
    let source = super::super::build_seeded_two_input_state_update_source(
        profile, *b",H",
    )
    .map_err(|error| format!("{error:?}"))?;
    let mut vm =
        ProfileMachine::from_source(profile, &source, vec![0x02, 0xff])
            .map_err(|error| error.to_string())?;
    let mut influence = GuestInfluence::default();
    let mut read_count = 0usize;
    let mut data_events = Vec::new();
    let mut actual_reads = Vec::new();
    let outcome = vm
        .run_traced(54, &mut |step| {
            let id = step.input.map(|read| {
                actual_reads.push(read);
                let index = read_count;
                read_count = read_count.saturating_add(1);
                index
            });
            let dependencies = influence.step(step, id);
            if step.decoded == Some(b'p') {
                data_events.push((
                    step.before.registers.code_pointer,
                    step.before.registers.data_pointer,
                    dependencies,
                ));
            }
        })
        .map_err(|error| error.to_string())?;
    assert_eq!(outcome, malbolge::RunOutcome::Terminated {
        reason: malbolge::Termination::HaltInstruction,
        steps: 54,
    });
    assert_eq!(actual_reads, [TraceInput::Byte(2), TraceInput::Byte(255)]);
    assert_eq!(data_events, [
        (43, 95, BTreeSet::from([0])),
        (51, 95, BTreeSet::from([0, 1])),
    ]);
    assert_eq!(vm.input_consumed(), 2);
    Ok(())
}

#[test]
#[expect(
    clippy::panic_in_result_fn,
    reason = "frame integrity assertions"
)]
fn stored_input_value_must_survive_until_return()
-> Result<(), SourceInputTraceError> {
    let input = input_observation(
        TraceInput::Byte(37),
        GuestCodeInputSemantics::ByteU8,
        1,
    );
    let mut corrupted = synthetic_tracker(input)?;
    let _initial = corrupted.words.insert(256, 37);
    corrupted.observe_data_write(256, (54, 11), &BTreeSet::from([0]));
    assert!(
        corrupted
            .pending
            .first()
            .is_some_and(|store| store.completed.is_some())
    );
    let _overwritten = corrupted.words.insert(256, 38);
    corrupted.observe_data_write(256, (55, 12), &BTreeSet::new());
    assert_eq!(
        corrupted
            .frame_writes
            .iter()
            .map(|write| (write.code_address, write.trace_index, write.value))
            .collect::<Vec<_>>(),
        [(11, 54, 37), (12, 55, 38)],
    );
    assert_eq!(
        corrupted.complete().err(),
        Some(SourceInputTraceError::InputResultMismatch),
    );

    let mut restored = synthetic_tracker(input)?;
    for (step, site, value) in [(54, 11, 37), (55, 12, 38), (56, 13, 37)] {
        let _replaced = restored.words.insert(256, value);
        restored.observe_data_write(256, (step, site), &BTreeSet::from([0]));
    }
    assert_eq!(restored.frame_writes.len(), 3);
    let restored_stores = restored.complete()?;
    assert_eq!(restored_stores.len(), 1);
    let restored_cell = restored_stores
        .first()
        .and_then(|store| store.cells.first());
    assert_eq!(restored_cell.map(|cell| cell.code_address), Some(11));
    assert_eq!(restored_cell.map(|cell| cell.value), Some(37));
    Ok(())
}

// Build a deliberately synthetic proof so no fake trace is ever called a VM
// execution witness. The production gate obtains each word from ProfileMachine.
fn synthetic_completed_proof(
    input: SourceInputSiteObservation,
    tracker: StoreTracker,
) -> Result<SourceInputStoredProof, SourceInputTraceError> {
    let frame_writes = tracker.frame_writes.clone();
    let stores = tracker.complete()?;
    Ok(SourceInputStoredProof {
        frame_writes,
        prefix: SourceInputPrefixProof {
            bytes_consumed: 1,
            guest_output: Vec::new(),
            io_events: Vec::new(),
            observations: vec![input],
            outcome: malbolge::RunOutcome::Terminated {
                reason: malbolge::Termination::HaltInstruction,
                steps: 55,
            },
            output_sites: Vec::new(),
        },
        stores,
    })
}

// One source Store effect owns one physical p/* event. Even a repeat at the
// exact same effect site with the same value is a foreign guest mutation.
#[test]
#[expect(
    clippy::panic_in_result_fn,
    reason = "source effect cardinality and physical trace order assertions"
)]
fn full_frame_journal_refuses_repeated_authorized_store_site()
-> Result<(), SourceInputTraceError> {
    let input = input_observation(
        TraceInput::Byte(0),
        GuestCodeInputSemantics::ByteU8,
        1,
    );
    let mut tracker = synthetic_tracker(input)?;
    tracker.observe_data_write(256, (54, 55), &BTreeSet::from([0]));
    let proof = synthetic_completed_proof(input, tracker)?;
    assert_eq!(verify_complete_frame_write_journal(&proof), Ok(()));
    let cell = *proof
        .frame_writes
        .first()
        .ok_or(SourceInputTraceError::MissingInputResultStore)?;
    for trace_index in [52, 56] {
        let mut extra = proof.clone();
        extra
            .frame_writes
            .push(SourceInputStoreCell { trace_index, ..cell });
        extra
            .frame_writes
            .sort_unstable_by_key(|write| write.trace_index);
        assert_eq!(
            verify_complete_frame_write_journal(&extra),
            Err(SourceInputTraceError::UnattributedGuestStore),
        );
    }
    // A true loop revisit with a distinct source input and store is valid.
    let mut loop_revisit = proof.clone();
    let mut next_store = proof
        .stores
        .first()
        .ok_or(SourceInputTraceError::MissingInputResultStore)?
        .clone();
    next_store.input.trace_index = 60;
    let next_cell = next_store
        .cells
        .first_mut()
        .ok_or(SourceInputTraceError::MissingInputResultStore)?;
    next_cell.trace_index = 61;
    loop_revisit.frame_writes.push(*next_cell);
    loop_revisit.stores.push(next_store);
    assert_eq!(verify_complete_frame_write_journal(&loop_revisit), Ok(()));
    Ok(())
}

// A signed C23 high-word store may precede its low-word write in the trace.
#[test]
#[expect(
    clippy::panic_in_result_fn,
    reason = "C23 physical word order"
)]
fn complete_frame_journal_accepts_reverse_c23_word_order()
-> Result<(), SourceInputTraceError> {
    let input = input_observation(TraceInput::Byte(0), signed_c23(), 2);
    let mut tracker = synthetic_tracker(input)?;
    tracker.observe_data_write(257, (54, 55), &BTreeSet::from([0]));
    tracker.observe_data_write(256, (55, 56), &BTreeSet::from([0]));
    let proof = synthetic_completed_proof(input, tracker)?;
    assert_eq!(verify_complete_frame_write_journal(&proof), Ok(()));
    Ok(())
}

// Real instruction traces, not synthetic memory deltas: the frame-site gate
// must inspect p/* execution even when the data write is idempotent.
#[test]
#[expect(
    clippy::panic_in_result_fn,
    reason = "real guest frame site assertions"
)]
fn real_frame_write_requires_an_attributed_physical_effect_site()
-> Result<(), String> {
    let encode = |site: usize, opcode: u8| source_cell(site, opcode);
    let mut source = (0..59)
        .map(|site| encode(site, b'o'))
        .collect::<Result<Vec<_>, _>>()?;
    for (site, opcode) in
        [(0, b'j'), (1, b'p'), (2, b'j'), (3, b'p'), (4, b'v')]
    {
        *source.get_mut(site).ok_or("missing opcode source cell")? =
            encode(site, opcode)?;
    }
    for (site, byte) in [(41, 40), (42, 56), (57, 60)] {
        *source.get_mut(site).ok_or("missing seed source cell")? = byte;
    }
    let mut machine =
        ProfileMachine::from_source(current_profile(), &source, vec![])
            .map_err(|error| error.to_string())?;
    let mut steps = Vec::new();
    let outcome = machine
        .run_traced(5, &mut |step| steps.push(*step))
        .map_err(|error| error.to_string())?;
    assert_eq!(outcome, malbolge::RunOutcome::Terminated {
        reason: malbolge::Termination::HaltInstruction,
        steps: 5,
    });
    let idempotent = steps.get(3).ok_or("missing guest p step")?;
    check_idempotent_frame_site(idempotent);
    Ok(())
}

fn check_idempotent_frame_site(idempotent: &ProfileStepTrace) {
    let frame = GuestFramePlacement {
        base: 57,
        end_exclusive: 58,
        source_cells: 59,
    };
    assert_eq!(idempotent.decoded, Some(b'p'));
    assert_eq!(idempotent.before.registers.data_pointer, 57);
    assert!(idempotent.memory_delta.data.is_none());
    assert_eq!(
        verify_source_frame_write_step(idempotent, &[frame], &BTreeMap::new()),
        Err(SourceInputTraceError::UnexpectedGuestStoreSite),
    );
    assert_eq!(
        verify_source_frame_write_step(
            idempotent,
            &[frame],
            &BTreeMap::from([((3, 57), None)]),
        ),
        Ok(()),
    );
    let actual = idempotent.after.registers.accumulator;
    assert_eq!(actual, 60);
    assert_eq!(
        verify_source_frame_write_step(
            idempotent,
            &[frame],
            &BTreeMap::from([((3, 57), Some(actual))]),
        ),
        Ok(()),
    );
    assert_eq!(
        verify_source_frame_write_step(
            idempotent,
            &[frame],
            &BTreeMap::from([((3, 57), Some(61))]),
        ),
        Err(SourceInputTraceError::InputResultMismatch),
    );
    // An address match alone is insufficient: the executing code site is
    // also an authenticated typed operation effect.
    assert_eq!(
        verify_source_frame_write_step(
            idempotent,
            &[frame],
            &BTreeMap::from([((1, 57), None)]),
        ),
        Err(SourceInputTraceError::UnexpectedGuestStoreSite),
    );
}

// A reached indirect jump encrypts its destination even when that cell was
// not fetched as an instruction. A reserved source frame is data-only.
#[test]
#[expect(
    clippy::panic_in_result_fn,
    reason = "real indirect VM target"
)]
fn real_indirect_target_encryption_must_not_enter_source_frame()
-> Result<(), String> {
    let mut source = (0..59)
        .map(|site| source_cell(site, b'o'))
        .collect::<Result<Vec<_>, _>>()?;
    *source
        .get_mut(1)
        .ok_or("missing indirect opcode source cell")? = source_cell(1, b'i')?;
    let loader =
        ProfileMachine::from_source(current_profile(), &source, vec![])
            .map_err(|error| error.to_string())?;
    let mut memory = loader.memory().to_vec();
    *memory.get_mut(57).ok_or("indirect pointer absent")? = 73;
    *memory.get_mut(73).ok_or("expanded target absent")? = 33;
    let registers = malbolge::ProfileRegisters {
        accumulator: 0,
        code_pointer: 1,
        data_pointer: 57,
    };
    let mut machine = ProfileMachine::from_state(
        current_profile(),
        memory,
        vec![],
        registers,
    )
    .map_err(|error| error.to_string())?;
    let mut transition = None;
    let outcome = machine
        .run_traced(1, &mut |step| transition = Some(*step))
        .map_err(|error| error.to_string())?;
    assert_eq!(outcome, malbolge::RunOutcome::BudgetExhausted { steps: 1 });
    let step = transition.ok_or("indirect step missing")?;
    assert_eq!(step.decoded, Some(b'i'));
    assert_eq!(step.before.registers.code_pointer, 1);
    assert_eq!(
        step.memory_reads.encryption.map(|read| read.address),
        Some(73)
    );
    let protected = GuestFramePlacement {
        base: 73,
        end_exclusive: 74,
        source_cells: 59,
    };
    assert_eq!(
        verify_source_frame_write_step(&step, &[protected], &BTreeMap::new()),
        Err(SourceInputTraceError::InputResultMismatch),
    );
    let unrelated = GuestFramePlacement {
        base: 74,
        end_exclusive: 75,
        source_cells: 59,
    };
    assert_eq!(
        verify_source_frame_write_step(&step, &[unrelated], &BTreeMap::new()),
        Ok(()),
    );
    Ok(())
}
