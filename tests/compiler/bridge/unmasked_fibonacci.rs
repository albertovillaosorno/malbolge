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
//   - Independent original-C Fibonacci prefix and guest loopback evidence.
// - Must-Not:
//   - Substitute host output for guest computation or weaken layout admission.
// - Allows:
//   - Inputs: source-proven unsigned C recurrence and graphical source cells.
//   - Outputs: independently admitted and VM-checked real guest output bytes.
//   - Side effects: bounded normative VM execution only.
// - Split-When:
//   - General source-scratch synthesis subsumes data-write/relocation search.
// - Merge-When:
//   - Complete unmasked C Fibonacci reaches the production guest compiler.
// - Summary:
//   - A real write and live j escape the pristine graphical byte restriction.

use super::super::{ProfileMachine, RunOutcome, encode_linear_layout};
use super::*;

/// Independently evaluate the complete C recurrence, without host output.
fn original_fibonacci_bytes() -> [u8; 12] {
    let (mut previous, mut current) = (1u8, 1u8);
    let mut expected = [0u8; 12];
    for output in &mut expected {
        let next = previous.wrapping_add(current);
        *output = if next & 1 == 0 {
            next
        } else {
            next ^ 0x5a
        };
        previous = current;
        current = next;
    }
    expected
}

/// Reconstruct reached operations from the independent positional decoder;
/// the original two-byte source is only a search seed, never a guest oracle.
fn decode_prefix_operations(
    source: &[u8],
    jump_target: usize,
) -> Result<Vec<LinearOpcode>, String> {
    let mut operations = Vec::with_capacity(source.len());
    for (address, &byte) in source.iter().enumerate() {
        let operation = if address == 0 {
            LinearOpcode::JumpForward {
                target: u32::try_from(jump_target)
                    .map_err(|error| error.to_string())?,
            }
        } else if address < jump_target {
            LinearOpcode::SkippedDataByte { byte: u32::from(byte) }
        } else {
            match malbolge::decode_profile_instruction(
                u32::from(byte),
                u32::try_from(address).map_err(|error| error.to_string())?,
            ) {
                Some(b'o') => LinearOpcode::NoOperation,
                Some(b'p') => LinearOpcode::CrazyData,
                Some(b'*') => LinearOpcode::RotateData,
                Some(b'<') => LinearOpcode::OutputByte,
                Some(b'v') => LinearOpcode::Halt,
                other => {
                    return Err(format!(
                        "unproved reached opcode {other:?} at {address}"
                    ));
                },
            }
        };
        operations.push(operation);
    }
    if operations.pop() != Some(LinearOpcode::Halt) {
        return Err(String::from("two-byte source is not terminated"));
    }
    Ok(operations)
}

#[test]
fn dense_revisited_source_frontier_preserves_early_progress_and_high_words() {
    // Old advanced-first truncation filled the entire cap with states
    // at emitted counts 8 through 5, leaving no candidate at count 3.
    let states = (3usize..9)
        .flat_map(|emitted| {
            (0u16..4_096).map(move |high| {
                ((emitted, u32::from(high) * 256 + 3), usize::from(high))
            })
        })
        .collect::<BTreeMap<_, _>>();
    assert!(states.len() > 16_384);
    let bounded = bounded_revisit_states(&states, 3, 9, 16_384);
    assert_eq!(bounded.len(), 16_384);
    for emitted in 3..9 {
        assert!(bounded.contains_key(&(emitted, 3)));
        assert!(bounded.contains_key(&(emitted, 4_095 * 256 + 3)));
    }
    // A smaller exact frontier is not subjected to any heuristic beam.
    let sparse = states
        .iter()
        .take(100)
        .map(|(&key, &index)| (key, index))
        .collect::<BTreeMap<_, _>>();
    assert_eq!(bounded_revisit_states(&sparse, 3, 9, 16_384), sparse);
}

#[test]
fn sparse_revisit_frontier_rejects_foreign_progress_without_history() {
    let mut history = vec![usize::MAX];
    let foreign = BTreeMap::from([((2, 3), 0), ((3, 3), 0), ((10, 3), 0)]);
    let retained = append_revisit_links(
        &mut history,
        foreign,
        RevisitLimits::new(3, 9, 16, 17),
    );
    assert!(retained.is_empty());
    assert_eq!(history, [usize::MAX]);
}

#[test]
fn revisit_history_budget_is_atomic_at_exact_capacity() {
    let mut history = vec![usize::MAX, 0];
    let candidates = BTreeMap::from([((3, 3), 1), ((4, 4), 1)]);
    assert!(
        append_revisit_links(
            &mut history,
            candidates.clone(),
            RevisitLimits::new(3, 9, 16, 3)
        )
        .is_empty()
    );
    assert_eq!(history, [usize::MAX, 0]);
    let retained = append_revisit_links(
        &mut history,
        candidates,
        RevisitLimits::new(3, 9, 16, 4),
    );
    assert_eq!(retained, BTreeMap::from([((3, 3), 2), ((4, 4), 3)]));
    assert_eq!(history, [usize::MAX, 0, 1, 1]);
}

#[test]
fn scratch_history_requires_strict_predecessors_and_bounded_length() {
    let output = ScratchLink {
        operand: None,
        operation: LinearOpcode::OutputByte,
        predecessor: 0,
    };
    let rotate = ScratchLink {
        operand: Some(42),
        operation: LinearOpcode::RotateData,
        predecessor: 1,
    };
    let links = [ScratchLink::ROOT, output, rotate];
    assert_eq!(
        reconstruct_scratch_history(&links, 2, 2),
        Some(vec![
            (LinearOpcode::OutputByte, None),
            (LinearOpcode::RotateData, Some(42)),
        ])
    );
    assert!(reconstruct_scratch_history(&links, 2, 1).is_none());
    assert!(reconstruct_scratch_history(&links, 3, 2).is_none());
    for predecessor in [1, 2] {
        let invalid = [
            ScratchLink::ROOT,
            ScratchLink { predecessor, ..output },
            rotate,
        ];
        assert!(reconstruct_scratch_history(&invalid, 2, 2).is_none());
    }
}

#[test]
fn revisit_operand_requires_untouched_skipped_source() {
    let sensitive = BTreeSet::from([35]);
    let written = BTreeSet::from([36]);
    for slot in [0, 35, 36, 39, 40, 41] {
        assert!(!fresh_revisit_operand(slot, 40, &sensitive, &written));
    }
    for slot in [1, 34, 37, 38] {
        assert!(fresh_revisit_operand(slot, 40, &sensitive, &written));
    }
}

#[test]
fn revisited_frontier_history_keeps_only_surviving_predecessors() {
    // The first speculative layer has more than the 16,384-state beam cap.
    // Discarded candidates must not accumulate permanent history entries,
    // nor may a second layer lose its retained predecessor indices.
    let candidates = (3usize..9)
        .flat_map(|emitted| {
            (0u16..4_096).map(move |high| {
                ((emitted, u32::from(high) * 256 + 3), usize::from(high))
            })
        })
        .collect::<BTreeMap<_, _>>();
    let mut history = vec![usize::MAX];
    let first = append_revisit_links(
        &mut history,
        candidates,
        RevisitLimits::new(3, 9, 16_384, 32_769),
    );
    assert_eq!(first.len(), 16_384);
    assert_eq!(history.len(), 1 + 16_384);
    for (&(_, accumulator), &link) in &first {
        assert_eq!(
            history.get(link).copied(),
            usize::try_from(accumulator >> 8u32).ok()
        );
    }

    let next = first
        .iter()
        .map(|(&key, &predecessor)| (key, predecessor))
        .collect::<BTreeMap<_, _>>();
    let second = append_revisit_links(
        &mut history,
        next,
        RevisitLimits::new(3, 9, 16_384, 32_769),
    );
    assert_eq!(second.len(), 16_384);
    assert_eq!(history.len(), 1 + 2 * 16_384);
    let first_links = first.values().copied().collect::<BTreeSet<_>>();
    for &link in second.values() {
        assert!(
            history
                .get(link)
                .is_some_and(|predecessor| first_links.contains(predecessor))
        );
    }
}

#[test]
fn completed_revisit_stream_survives_dense_beam_for_later_halt() {
    // All outputs can precede the first position-encodable final halt.
    // A failed early layout must not discard completed search states.
    let candidates = (3usize..=9)
        .flat_map(|emitted| {
            (0u16..4_096).map(move |high| {
                ((emitted, u32::from(high) * 256 + 3), usize::from(high))
            })
        })
        .collect::<BTreeMap<_, _>>();
    assert!(candidates.len() > 16_384);
    let mut history = vec![usize::MAX];
    let retained = append_revisit_links(
        &mut history,
        candidates,
        RevisitLimits::new(3, 9, 16_384, 32_769),
    );
    assert_eq!(retained.len(), 16_384);
    for accumulator in [3, 259, 4_095 * 256 + 3] {
        assert!(
            retained.contains_key(&(9, accumulator)),
            "lost completed guest accumulator {accumulator}",
        );
    }
    // A padding no-op must retain the completed path and its predecessor.
    let next = retained
        .iter()
        .map(|(&key, &predecessor)| (key, predecessor))
        .collect::<BTreeMap<_, _>>();
    let padded = append_revisit_links(
        &mut history,
        next,
        RevisitLimits::new(3, 9, 16_384, 32_769),
    );
    let predecessor = padded.get(&(9, 259)).and_then(|&link| history.get(link));
    assert!(predecessor.is_some());
    assert_eq!(predecessor, retained.get(&(9, 259)));
}

#[test]
fn dense_revisited_frontier_retains_middle_word_at_earlier_progress() {
    // The real crazy transition from high word 259 to byte 53 remains
    // useful even when other paths have already emitted more bytes.
    // Advanced-first filling formerly left only the extremes at count 3.
    let states = (3usize..9)
        .flat_map(|emitted| {
            (0u16..4_096).map(move |high| {
                ((emitted, u32::from(high) * 256 + 3), usize::from(high))
            })
        })
        .collect::<BTreeMap<_, _>>();
    assert!(states.len() > 16_384);
    let changed = malbolge::profile_crazy(0, 259, 15);
    assert_eq!(changed & 255, 53);
    let bounded = bounded_revisit_states(&states, 3, 9, 16_384);
    assert_eq!(bounded.len(), 16_384);
    for emitted in 3..9 {
        assert!(
            bounded.contains_key(&(emitted, 259)),
            "lost middle full-word continuation at output count {emitted}",
        );
    }
}

fn real_guest_prefix_operations(
    expected: [u8; 2],
) -> Result<Vec<LinearOpcode>, String> {
    let profile = malbolge::current_profile();
    let prefix =
        verified_variable_source_scratch_at_jump(profile, expected, 0, 0)
            .ok_or("no original C two-byte guest prefix")?;
    let mut machine =
        ProfileMachine::from_source(profile, prefix.source(), Vec::new())
            .map_err(|error| format!("prefix load: {error:?}"))?;
    let prefix_steps = prefix
        .executed_code_positions()
        .len()
        .checked_sub(1)
        .ok_or("prefix must have a final halt")?;
    let _prefix_run = machine
        .run(prefix_steps)
        .map_err(|error| format!("prefix execute: {error:?}"))?;
    if machine.output() != expected {
        return Err(String::from("C prefix did not execute on actual VM"));
    }
    // D is 6 before the seed's final halt. A no-op advances D one cell;
    // the continuation intentionally reaches previously skipped source at 67.
    let initial_data_pointer =
        usize::try_from(machine.registers().data_pointer)
            .map_err(|error| error.to_string())?;
    let scratch = 67usize;
    if initial_data_pointer != 6 || prefix.source().len() != 105 {
        return Err(String::from("source-scratch prefix geometry drifted"));
    }
    let mut operations = decode_prefix_operations(prefix.source(), 99)?;
    // The first * writes a full rotated word. The subsequent j returns D
    // to the same source cell, so the second * consumes guest-evolved data.
    for (address, byte) in
        [(67usize, 95u32), (68, 66), (69, 93), (70, 92), (71, 104)]
    {
        let cell = operations
            .get_mut(address)
            .ok_or("missing scratch fixture cell")?;
        if !matches!(cell, LinearOpcode::SkippedDataByte { .. }) {
            return Err("scratch fixture cell is not skipped source".into());
        }
        *cell = LinearOpcode::SkippedDataByte { byte };
    }
    operations.extend(repeat_n(
        LinearOpcode::NoOperation,
        scratch
            .checked_sub(initial_data_pointer)
            .ok_or("scratch precedes D")?,
    ));
    operations.extend([
        LinearOpcode::RotateData,
        LinearOpcode::RelocateDataPointer,
        LinearOpcode::RotateData,
        LinearOpcode::CrazyData,
        LinearOpcode::CrazyData,
        LinearOpcode::CrazyData,
        LinearOpcode::CrazyData,
        LinearOpcode::OutputByte,
        LinearOpcode::Halt,
    ]);
    Ok(operations)
}

fn replay_original_prefix(
    layout: &LinearLayout,
    expected: &[u8],
    supplied: [u8; 3],
) -> Result<(), String> {
    let profile = malbolge::current_profile();
    for input in [Vec::new(), supplied.to_vec()] {
        let mut machine =
            ProfileMachine::from_source(profile, layout.source(), input)
                .map_err(|error| format!("normative guest load: {error:?}"))?;
        let expected_steps = layout.executed_code_positions().len();
        let outcome = machine
            .run(expected_steps)
            .map_err(|error| format!("normative guest replay: {error:?}"))?;
        if !matches!(outcome, RunOutcome::Terminated { steps, .. }
            if steps == expected_steps)
            || machine.output() != expected
            || machine.input_consumed() != 0
        {
            return Err(format!("real C guest diverged: {outcome:?}"));
        }
    }
    Ok(())
}

#[test]
fn original_fibonacci_third_byte_reaches_real_guest_through_written_source()
-> Result<(), String> {
    let expected = original_fibonacci_bytes();
    if expected != [2, 89, 95, 8, 87, 79, 34, 109, 3, 144, 179, 35] {
        return Err("independent C recurrence drifted".into());
    }
    let [first, second, third, ..] = expected;
    let operations = real_guest_prefix_operations([first, second])?;
    let guest = encode_linear_layout(malbolge::current_profile(), &operations)
        .map_err(|error| {
            format!("independent source/relocation admission: {error:?}")
        })?;
    if guest.source().len() != operations.len()
        || guest.data_write_positions().iter().flatten().count() != 9
    {
        return Err("real guest prefix geometry drifted".into());
    }
    replay_original_prefix(&guest, &[first, second, third], [255, 0, 128])
}

fn decode_layout_cell(layout: &LinearLayout, address: u32) -> Option<u8> {
    let byte = *layout.source().get(usize::try_from(address).ok()?)?;
    malbolge::decode_profile_instruction(u32::from(byte), address)
}

fn decode_layout_step(layout: &LinearLayout, step: usize) -> Option<u8> {
    decode_layout_cell(layout, *layout.executed_code_positions().get(step)?)
}

fn check_single_revisit(layout: &LinearLayout) -> Result<(), String> {
    let writes = layout.data_write_positions();
    if layout.source().len() <= 105
        || writes
            .iter()
            .flatten()
            .copied()
            .collect::<BTreeSet<_>>()
            .len()
            .checked_add(1)
            != Some(writes.iter().flatten().count())
    {
        return Err(
            "one previously written source cell must be revisited".into()
        );
    }
    Ok(())
}

fn check_revisit_trace(layout: &LinearLayout) -> Result<(), String> {
    check_single_revisit(layout)?;
    let writes = layout.data_write_positions();
    let repeated = writes
        .iter()
        .flatten()
        .find(|&&address| {
            writes
                .iter()
                .filter(|&&write| write == Some(address))
                .count()
                == 2
        })
        .copied()
        .ok_or("missing repeated guest source write")?;
    let repeated_steps = writes
        .iter()
        .enumerate()
        .filter_map(|(step, &write)| (write == Some(repeated)).then_some(step))
        .collect::<Vec<_>>();
    let [first, second] = repeated_steps.as_slice() else {
        return Err("expected exactly two source-cell writes".into());
    };
    let start = layout
        .source()
        .first()
        .copied()
        .ok_or("missing source entry byte")?;
    if !usize::try_from(repeated)
        .is_ok_and(|at| at < usize::from(start).saturating_add(1))
    {
        return Err("repeated address is not skipped source".into());
    }
    if [*first, *second]
        .into_iter()
        .any(|step| decode_layout_step(layout, step) != Some(b'*'))
    {
        return Err("both source-cell writes must be real rotations".into());
    }
    if second
        .checked_sub(1)
        .and_then(|step| decode_layout_step(layout, step))
        != Some(b'j')
    {
        return Err("second rotation must follow real D relocation".into());
    }
    Ok(())
}

#[test]
fn original_fibonacci_third_byte_is_found_by_bounded_revisit_search()
-> Result<(), String> {
    let profile = malbolge::current_profile();
    let [first, second, third, ..] = original_fibonacci_bytes();
    let triple = [first, second, third];
    let layout = verified_revisited_source_scratch_triple(profile, triple)
        .ok_or("source-scratch revisit search missed full-width guest")?;
    check_revisit_trace(&layout)?;
    replay_original_prefix(&layout, &triple, [0, 255, 128])
}

#[test]
fn original_fibonacci_fourth_byte_follows_a_written_source_revisit()
-> Result<(), String> {
    let [first, second, third, fourth, ..] = original_fibonacci_bytes();
    let four = [first, second, third, fourth];
    let profile = malbolge::current_profile();
    let layout = verified_revisited_source_scratch_quad(profile, four)
        .ok_or("cannot extend source-revisited guest with a fourth byte")?;
    if four != [2, 89, 95, 8] {
        return Err("independent C recurrence drifted".into());
    }
    check_single_revisit(&layout)?;
    replay_original_prefix(&layout, &four, [0, 255, 128])
}

#[test]
fn original_fibonacci_complete_stream_from_relocated_source_scratch()
-> Result<(), String> {
    let expected = original_fibonacci_bytes();
    let profile = malbolge::current_profile();
    let layout = verified_revisited_source_scratch_stream(profile, expected)
        .ok_or("complete original guest stream not found")?;
    let relocations = layout
        .executed_code_positions()
        .iter()
        .filter(|&&position| {
            decode_layout_cell(&layout, position) == Some(b'j')
        })
        .count();
    let writes = layout.data_write_positions();
    if relocations != 2
        || writes.iter().flatten().count()
            <= writes
                .iter()
                .flatten()
                .copied()
                .collect::<BTreeSet<_>>()
                .len()
    {
        return Err(
            "missing two real D relocations or written-source revisit".into()
        );
    }
    replay_original_prefix(&layout, &expected, [255, 0, 128])
}

#[test]
fn dense_revisited_frontier_preserves_middle_words_across_byte_classes() {
    // With many output-byte classes, the per-count quota fills with low
    // accumulator words. A middle full word from a later class can be the
    // only one of its three representatives that reaches the next byte.
    let middle = 32 * 256 + 3;
    assert_eq!(malbolge::profile_crazy(0, 3, 15) & 255, 50);
    assert_eq!(malbolge::profile_crazy(0, middle, 15) & 255, 93);
    assert_eq!(malbolge::profile_crazy(0, 64 * 256 + 3, 15) & 255, 223);
    let states = (3usize..9)
        .flat_map(|emitted| {
            (0u16..=64).flat_map(move |high| {
                (0u32..=255).map(move |byte| {
                    ((emitted, u32::from(high) * 256 + byte), usize::from(high))
                })
            })
        })
        .collect::<BTreeMap<_, _>>();
    assert!(states.len() > 16_384);
    let bounded = bounded_revisit_states(&states, 3, 9, 16_384);
    assert_eq!(bounded.len(), 16_384);
    for emitted in 3..9 {
        assert!(
            bounded.contains_key(&(emitted, middle)),
            "lost full-word crazy continuation at output count {emitted}",
        );
        for byte in 0..=255 {
            assert!(
                bounded.contains_key(&(emitted, 32 * 256 + byte)),
                "lost midpoint for progress/byte {emitted}/{byte}",
            );
        }
    }
}

#[test]
fn scratch_triple_revisit_keeps_jump_word_and_suffix_roles()
-> Result<(), String> {
    let profile = malbolge::current_profile();
    let [first, second, ..] = original_fibonacci_bytes();
    let prefix = RevisitedScratchPrefix::new(profile, [first, second])
        .ok_or("two-output prefix missing")?;
    let revisit = prefix
        .scratch_positions()
        .into_iter()
        .find_map(|scratch| ScratchTripleRevisit::new(&prefix, scratch))
        .ok_or("no valid revisit geometry")?;
    let seed = *prefix
        .operands
        .get(revisit.scratch)
        .and_then(|options| options.first())
        .ok_or("no graphical seed")?;
    let wrong = if revisit.jump_word == 33 {
        34
    } else {
        33
    };
    for suffix in [
        [(LinearOpcode::CrazyData, Some(wrong))],
        [(LinearOpcode::RotateData, None)],
        [(LinearOpcode::NoOperation, Some(revisit.jump_word))],
        [(LinearOpcode::RelocateDataPointer, Some(revisit.jump_word))],
        [(LinearOpcode::OutputByte, None)],
    ] {
        if revisit.operations(seed, &suffix).is_some() {
            return Err(format!("invalid suffix admitted: {suffix:?}"));
        }
    }
    let admitted = revisit
        .operations(seed, &[(LinearOpcode::CrazyData, Some(revisit.jump_word))])
        .ok_or("valid fixed jump operand refused")?;
    let address = revisit.scratch.checked_add(1).ok_or("address overflow")?;
    if admitted.get(address)
        != Some(&LinearOpcode::SkippedDataByte {
            byte: u32::from(revisit.jump_word),
        })
        || revisit.operands(5).is_some()
        || decode_scratch_prefix(&[33, 34, 35], 2).is_some()
    {
        return Err("fixed jump or geometry guard failed".into());
    }
    Ok(())
}

#[test]
fn scratch_triple_revisit_rejects_pending_sibling() -> Result<(), String> {
    let profile = malbolge::current_profile();
    let [first, second, ..] = original_fibonacci_bytes();
    let prefix = RevisitedScratchPrefix::new(profile, [first, second])
        .ok_or("two-output prefix missing")?;
    let revisit = prefix
        .scratch_positions()
        .into_iter()
        .find_map(|scratch| ScratchTripleRevisit::new(&prefix, scratch))
        .ok_or("no valid revisit geometry")?;
    let mut links = vec![ScratchLink::ROOT];
    let malformed = TripleScratchFrontier::from([(0, 0), (1, 1)]);
    if revisit
        .next_frontier(profile, 0, (&malformed, &mut links))
        .is_some()
        || links.len() != 1
    {
        return Err(
            "pending sibling accepted or rejection modified history".into()
        );
    }
    let valid = TripleScratchFrontier::from([(0, 0), (1, 0)]);
    if revisit
        .next_frontier(profile, 0, (&valid, &mut links))
        .is_none()
        || links.len() <= 1
        || !links.iter().skip(1).all(|link| link.predecessor == 0)
    {
        return Err("valid root predecessors refused".into());
    }
    Ok(())
}

#[test]
fn stream_revisit_pins_relocation_and_encrypted_predecessor()
-> Result<(), String> {
    let profile = malbolge::current_profile();
    let [first, second, third, ..] = original_fibonacci_bytes();
    let prefix = RevisitStreamPrefix::new(profile, [first, second, third])
        .ok_or("three-output prefix missing")?;
    let jump = prefix
        .jump_operands()
        .and_then(|options| options.first().copied())
        .ok_or("no backward relocation")?;
    let revisit = StreamRevisit::new(&prefix, jump).ok_or("bad geometry")?;
    let slot = usize::try_from(prefix.initial_slot)
        .map_err(|error| error.to_string())?;
    let offset = slot
        .checked_sub(revisit.start)
        .ok_or("not a backward jump")?;
    let mut suffix = vec![(LinearOpcode::NoOperation, None); offset];
    suffix.push((LinearOpcode::RotateData, Some(jump)));
    if revisit.operations(&suffix).is_some() {
        return Err("relocation operand replaced by speculative byte".into());
    }
    *suffix.last_mut().ok_or("empty suffix")? =
        (LinearOpcode::RotateData, None);
    if revisit.operations(&suffix).is_none() {
        return Err("fixed relocation operand refused".into());
    }
    let encrypted = prefix.target.checked_sub(1).ok_or("zero target")?;
    let encrypted_index =
        usize::try_from(encrypted).map_err(|error| error.to_string())?;
    let actual = prefix
        .vm
        .memory_word(encrypted)
        .map_err(|error| format!("{error:?}"))?;
    if !matches!(
        revisit.operand(encrypted_index),
        Some(RevisitOperand::Fixed(word)) if word == actual
    ) {
        return Err(
            "encrypted landing predecessor is not the actual VM word".into()
        );
    }
    for &written in &prefix.written {
        let address =
            usize::try_from(written).map_err(|error| error.to_string())?;
        let written_value = prefix
            .vm
            .memory_word(written)
            .map_err(|error| format!("{error:?}"))?;
        if !matches!(
            revisit.operand(address),
            Some(RevisitOperand::Fixed(word)) if word == written_value
        ) {
            return Err(format!(
                "written source cell {written} was not pinned"
            ));
        }
    }
    Ok(())
}

#[test]
fn revisit_arithmetic_roles_reject_mismatched_reconstruction() {
    let fixed = RevisitOperand::Fixed(42);
    let fresh = RevisitOperand::Fresh(&[34, 42]);
    for operation in [LinearOpcode::CrazyData, LinearOpcode::RotateData] {
        assert!(fixed.accepts((operation, None)));
        assert!(!fixed.accepts((operation, Some(42))));
        assert!(fresh.accepts((operation, Some(42))));
        assert!(!fresh.accepts((operation, Some(35))));
        assert!(!fresh.accepts((operation, None)));
    }
}

#[test]
fn revisit_read_only_operand_roles_reject_source_replacement() {
    let fixed = RevisitOperand::Fixed(42);
    let fresh = RevisitOperand::Fresh(&[34, 42]);
    for operand in [fixed, fresh] {
        assert!(operand.accepts((LinearOpcode::NoOperation, None)));
        assert!(operand.accepts((LinearOpcode::OutputByte, None)));
        assert!(!operand.accepts((LinearOpcode::OutputByte, Some(42))));
        assert!(!operand.accepts((LinearOpcode::RelocateDataPointer, None)));
        assert!(!operand.accepts((LinearOpcode::Halt, None)));
    }
}

#[test]
fn revisit_tiny_beam_is_deterministic_and_progress_bounded() {
    let states = BTreeMap::from([
        ((2, 3), 0usize),
        ((3, 3), 1),
        ((4, 3), 2),
        ((4, 259), 3),
        ((4, 515), 4),
        ((5, 3), 5),
    ]);
    assert!(bounded_revisit_states(&states, 3, 4, 0).is_empty());
    assert_eq!(
        bounded_revisit_states(&states, 3, 4, 1),
        BTreeMap::from([((4, 3), 2)])
    );
    assert_eq!(
        bounded_revisit_states(&states, 3, 4, 2),
        BTreeMap::from([((4, 3), 2), ((4, 259), 3)])
    );
    assert_eq!(
        bounded_revisit_states(&states, 3, 4, 4),
        BTreeMap::from([
            ((3, 3), 1),
            ((4, 3), 2),
            ((4, 259), 3),
            ((4, 515), 4)
        ])
    );
    assert!(bounded_revisit_states(&states, 5, 3, 6).is_empty());
}
