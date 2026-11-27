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
//   - Dense source-independent output-search beam capacity regression.
// - Must-Not:
//   - Replace independent guest layout and VM admission with beam guesses.
// - Allows:
//   - Inputs: deterministic full-word states and future loader operands.
//   - Outputs: bounded proposal states with retained progress diversity.
//   - Side effects: none.
// - Split-When:
//   - The output beam becomes a standalone proposal algorithm.
// - Merge-When:
//   - The general guest search verifier subsumes bounded frontier tests.
// - Summary:
//   - A dense reachable beam never aborts because its hints exceed budget.

use super::*;

#[test]
fn dense_output_beam_stays_within_its_global_budget() {
    // A single progress/byte group may preserve up to ten different full
    // words. Their sum across twelve progress counts can exceed the global
    // state cap, although a useful smaller proposal beam still exists.
    let states = (0..12usize)
        .flat_map(|emitted| {
            (0u32..=255).flat_map(move |byte| {
                (0u32..180)
                    .map(move |high| ((emitted, high * 256 + byte), 0usize))
            })
        })
        .collect::<SearchStates>();
    let mut history = vec![SearchStep {
        operation: LinearOpcode::NoOperation,
        predecessor: 0,
    }];
    let successors = append_successors(
        &states,
        &mut history,
        SearchWord {
            future: [Some(2), Some(3), Some(4), Some(5)],
            remaining: 20,
            target_emitted: 12,
            value: 1,
        },
        [17; 12],
    );
    assert!(!successors.is_empty());
    assert!(
        successors.len() <= MAX_STATES_PER_POSITION,
        "{} > {MAX_STATES_PER_POSITION} proposal states",
        successors.len(),
    );
    assert_eq!(history.len(), 1 + successors.len());
    for emitted in 0..=12 {
        assert!(
            successors.keys().any(|&(progress, _)| progress == emitted),
            "lost all candidates at output progress {emitted}",
        );
    }
}

#[test]
fn inconsistent_output_frontier_is_rejected_without_indexing() {
    let states = SearchStates::from([((0, 0), 0)]);
    let mut history = vec![SearchStep {
        operation: LinearOpcode::NoOperation,
        predecessor: 0,
    }];
    let candidates = append_successors(
        &states,
        &mut history,
        SearchWord {
            future: [None, None, None, None],
            remaining: 5,
            target_emitted: 2,
            value: 1,
        },
        [0],
    );
    assert!(candidates.is_empty());
    assert_eq!(history.len(), 1);
}

#[test]
fn exhausted_history_budget_never_invokes_admission() -> Result<(), String> {
    let cells = super::super::pair_source_cells(malbolge::current_profile())
        .ok_or("missing source encodings")?;
    let memory = vec![0u32; 256];
    let geometry = SearchGeometry {
        memory: &memory,
        prefix: 0,
        prefix_outputs: 0,
        source_length: 12,
    };
    let mut checks = 0usize;
    let proposal = proposed_geometry_with_budget_checked(
        &cells,
        StraightSearchSpec {
            geometry: &geometry,
            step_budget: 1,
            terminal: TerminalSuffix::Noop,
        },
        [0],
        |operations| {
            checks = checks.saturating_add(1);
            Some(operations.to_vec())
        },
    );
    if proposal.is_some() || checks != 0 {
        return Err(String::from(
            "admission ran after history budget exhaustion",
        ));
    }
    Ok(())
}

#[test]
fn reconstruction_refuses_non_append_only_predecessors() {
    let geometry = SearchGeometry {
        memory: &[],
        prefix: 0,
        prefix_outputs: 0,
        source_length: 8,
    };
    let steps = [
        SearchStep {
            operation: LinearOpcode::NoOperation,
            predecessor: 0,
        },
        SearchStep {
            operation: LinearOpcode::OutputByte,
            predecessor: 2,
        },
        SearchStep {
            operation: LinearOpcode::CrazyData,
            predecessor: 0,
        },
    ];
    assert!(
        reconstruct_path(&steps, 1, &geometry, TerminalSuffix::Noop).is_none()
    );
    assert!(reconstruct_source_scratch_path(&steps, 6, 1, 1).is_none());
    assert!(
        reconstruct_path(&steps, 2, &geometry, TerminalSuffix::Noop).is_some()
    );
    assert!(reconstruct_source_scratch_path(&steps, 6, 2, 1).is_some());
    assert!(reconstruct_source_scratch_path(&steps, 6, 2, 2).is_none());
}

#[test]
fn split_completion_cannot_bypass_exhausted_history() -> Result<(), String> {
    let profile = malbolge::current_profile();
    let cells = super::super::pair_source_cells(profile)
        .ok_or("missing source encodings")?;
    let geometry = SearchGeometry {
        memory: &[],
        prefix: 8,
        prefix_outputs: 0,
        source_length: 20,
    };
    let positions = [12];
    let mut checks = 0usize;
    for budget in 0..=4 {
        let proposal = proposed_split_geometry_with_budget_checked(
            (profile, &cells),
            SplitSearchSpec {
                additional_relocations: &positions,
                geometry: &geometry,
                step_budget: budget,
                terminal: TerminalSuffix::Noop,
            },
            [0],
            |operations| {
                checks = checks.saturating_add(1);
                Some(operations.to_vec())
            },
        );
        if proposal.is_some() {
            return Err(format!("history budget {budget} admitted a proposal"));
        }
    }
    if checks != 0 {
        return Err(format!("unexpected admission callbacks: {checks}"));
    }
    let positive = proposed_split_geometry_with_budget_checked(
        (profile, &cells),
        SplitSearchSpec {
            additional_relocations: &positions,
            geometry: &geometry,
            step_budget: 8_192,
            terminal: TerminalSuffix::Noop,
        },
        [0],
        |operations| Some(operations.to_vec()),
    )
    .ok_or("control has no admissible candidate")?;
    if positive.get(12) != Some(&LinearOpcode::RelocateDataPointer) {
        return Err(String::from("positive control omitted second relocation"));
    }
    Ok(())
}

#[test]
fn rejected_frontiers_do_not_partially_record_history() {
    let states = SearchStates::from([((0, 0), 0)]);
    let initial = SearchStep {
        operation: LinearOpcode::NoOperation,
        predecessor: 0,
    };
    let mut history = vec![initial];
    let word = SearchWord {
        future: [None; 4],
        remaining: 5,
        target_emitted: 1,
        value: 1,
    };
    let mut control = history.clone();
    let accepted = append_bounded_successors(
        (&states, &mut control),
        word,
        [0],
        usize::MAX,
    );
    assert!(accepted.is_some_and(|frontier| !frontier.is_empty()));
    let exact_budget = control.len();
    assert!(
        append_bounded_successors(
            (&states, &mut history),
            word,
            [0],
            exact_budget.saturating_sub(1),
        )
        .is_none()
    );
    assert_eq!(history.len(), 1);
    assert!(
        append_bounded_successors(
            (&states, &mut history),
            word,
            [0],
            exact_budget,
        )
        .is_some()
    );
    assert_eq!(history.len(), exact_budget);
    assert!(
        append_relocation_states(&states, &mut history, exact_budget).is_none()
    );
    assert_eq!(history.len(), exact_budget);
    assert!(
        append_relocation_states(
            &states,
            &mut history,
            exact_budget.saturating_add(1),
        )
        .is_some()
    );
    assert_eq!(history.len(), exact_budget.saturating_add(1));
}

#[test]
fn malformed_history_is_bounded_by_source_geometry() {
    let steps = [
        SearchStep {
            operation: LinearOpcode::NoOperation,
            predecessor: 0,
        },
        SearchStep {
            operation: LinearOpcode::OutputByte,
            predecessor: 0,
        },
        SearchStep {
            operation: LinearOpcode::CrazyData,
            predecessor: 1,
        },
        SearchStep {
            operation: LinearOpcode::RotateData,
            predecessor: 3,
        },
    ];
    assert!(reconstruct_history(&steps, 2, 1).is_none());
    assert_eq!(
        reconstruct_history(&steps, 2, 2),
        Some(vec![LinearOpcode::OutputByte, LinearOpcode::CrazyData])
    );
    assert!(reconstruct_history(&steps, 3, 8).is_none());
    assert!(reconstruct_history(&steps, 4, 8).is_none());
}

#[test]
fn pending_sibling_cannot_become_a_history_predecessor() {
    // The second state points at the first future record. If validation
    // happens during insertion, its predecessor can appear valid by then.
    let invalid = SearchStates::from([((0, 0), 0), ((0, 1), 1)]);
    let valid = SearchStates::from([((0, 0), 0), ((0, 1), 0)]);
    let root = SearchStep {
        operation: LinearOpcode::NoOperation,
        predecessor: 0,
    };
    let word = SearchWord {
        future: [None; 4],
        remaining: 5,
        target_emitted: 1,
        value: 1,
    };
    let mut straight = vec![root];
    let mut relocation = vec![root];
    assert!(
        append_bounded_successors((&invalid, &mut straight), word, [0], 32,)
            .is_none()
    );
    assert_eq!(straight.len(), 1);
    assert!(append_relocation_states(&invalid, &mut relocation, 32).is_none());
    assert_eq!(relocation.len(), 1);
    assert!(
        append_bounded_successors((&valid, &mut straight), word, [0], 32,)
            .is_some()
    );
    assert!(append_relocation_states(&valid, &mut relocation, 32).is_some());
    assert!(straight.iter().skip(1).all(|step| step.predecessor == 0));
    assert!(relocation.iter().skip(1).all(|step| step.predecessor == 0));
}

fn completion_history() -> [SearchStep; 3] {
    [
        SearchStep {
            operation: LinearOpcode::NoOperation,
            predecessor: 0,
        },
        SearchStep {
            operation: LinearOpcode::OutputByte,
            predecessor: 0,
        },
        SearchStep {
            operation: LinearOpcode::NoOperation,
            predecessor: 1,
        },
    ]
}

fn exhausted_early_completion_budget(steps: &[SearchStep]) -> CompletionBudget {
    let mut budget = CompletionBudget::default();
    for _ in 0..MAX_COMPLETION_CHECKS_PER_GEOMETRY.saturating_sub(1) {
        assert_eq!(budget.offer(1, steps, 1), Some(true));
    }
    assert!(budget.deferred.is_none());
    budget
}

#[test]
fn completion_budget_rejects_missing_index_without_mutating() {
    let steps = completion_history();
    let mut budget = CompletionBudget::default();
    assert_eq!(budget.offer(1, &steps, 3), None);
    assert_eq!(budget.early_checks, 0);
    assert!(budget.deferred.is_none());

    let mut exhausted = exhausted_early_completion_budget(&steps);
    assert_eq!(exhausted.offer(3, &steps, 2), Some(false));
    assert_eq!(exhausted.offer(4, &steps, 3), None);
    assert_eq!(
        exhausted
            .deferred
            .as_ref()
            .map(|candidate| (candidate.position, candidate.last_index)),
        Some((3, 2))
    );
}

#[test]
fn completion_budget_preserves_latest_output_tie() {
    let steps = completion_history();
    let mut budget = exhausted_early_completion_budget(&steps);
    assert_eq!(budget.offer(3, &steps, 2), Some(false));
    assert_eq!(budget.offer(3, &steps, 1), Some(false));
    assert_eq!(budget.offer(3, &steps, 2), Some(false));
    assert_eq!(budget.offer(2, &steps, 1), Some(false));
    assert_eq!(
        budget
            .deferred
            .as_ref()
            .map(|candidate| (candidate.position, candidate.last_index)),
        Some((3, 1))
    );
    assert_eq!(budget.offer(4, &steps, 2), Some(false));
    assert_eq!(
        budget
            .deferred
            .as_ref()
            .map(|candidate| (candidate.position, candidate.last_index)),
        Some((4, 2))
    );
    assert_eq!(
        budget.early_checks,
        MAX_COMPLETION_CHECKS_PER_GEOMETRY.saturating_sub(1)
    );
}

#[test]
fn truncated_decoder_geometry_never_invokes_admission() -> Result<(), String> {
    let profile = malbolge::current_profile();
    let cells = super::super::pair_source_cells(profile)
        .ok_or("missing source encodings")?;
    let memory = vec![0u32; 256];
    let geometry = SearchGeometry {
        memory: &memory,
        prefix: 0,
        prefix_outputs: 0,
        source_length: 12,
    };
    let short_cells = cells.get(..11).ok_or("missing truncated cells")?;
    let mut callbacks = 0usize;
    let result = proposed_geometry_with_budget_checked(
        short_cells,
        StraightSearchSpec {
            geometry: &geometry,
            step_budget: MAX_STEPS_PER_GEOMETRY,
            terminal: TerminalSuffix::Noop,
        },
        [0],
        |operations| {
            callbacks = callbacks.saturating_add(1);
            Some(operations.to_vec())
        },
    );
    if result.is_some() || callbacks != 0 {
        return Err(String::from("truncated decoder reached admission"));
    }
    let positive = proposed_geometry_with_budget_checked(
        &cells,
        StraightSearchSpec {
            geometry: &geometry,
            step_budget: MAX_STEPS_PER_GEOMETRY,
            terminal: TerminalSuffix::Noop,
        },
        [0],
        |operations| Some(operations.to_vec()),
    )
    .ok_or("complete decoder geometry refused")?;
    if positive.len() != geometry.source_length {
        return Err(String::from("complete geometry changed length"));
    }
    Ok(())
}

#[test]
fn terminal_scan_preserves_order_and_clips_to_decoder_extent() {
    let profile = malbolge::current_profile();
    let source_cells = [[0u8; 6]; 12];
    let baseline = TerminalSearch {
        expected: [0u8; 8],
        profile,
        range: TerminalSearchRange::new(TerminalSuffix::Output, 36, 3),
        source_cells: &source_cells,
    };
    assert_eq!(baseline.lengths(), vec![10, 11, 12]);
    assert_eq!(baseline.prefixes(10), Some(vec![0, 1, 2, 3]));
    let extended = TerminalSearch {
        range: TerminalSearchRange {
            length_floor: 10,
            ..baseline.range
        },
        ..baseline
    };
    assert_eq!(extended.lengths(), vec![12, 11, 10]);
    assert_eq!(extended.prefixes(10), Some(vec![3, 2, 1, 0]));
}

#[test]
fn split_scan_rejects_invalid_extent_before_admission() -> Result<(), String> {
    let profile = malbolge::current_profile();
    let cells = super::super::pair_source_cells(profile)
        .ok_or("missing source encodings")?;
    let geometry = SearchGeometry {
        memory: &[],
        prefix: 0,
        prefix_outputs: 0,
        source_length: 12,
    };
    let short_cells = cells.get(..11).ok_or("missing truncated cells")?;
    let spec = SplitSearchSpec {
        additional_relocations: &[3],
        geometry: &geometry,
        step_budget: MAX_STEPS_PER_GEOMETRY,
        terminal: TerminalSuffix::Noop,
    };
    if !spec.valid_extent(cells.len(), &[0])
        || spec.valid_extent(short_cells.len(), &[0])
    {
        return Err(String::from("split decoder extent not enforced"));
    }
    let mut callbacks = 0usize;
    let rejected = proposed_split_geometry_with_budget_checked(
        (profile, short_cells),
        spec,
        [0],
        |operations| {
            callbacks = callbacks.saturating_add(1);
            Some(operations.to_vec())
        },
    );
    if rejected.is_some() || callbacks != 0 {
        return Err(String::from("truncated split reached admission"));
    }
    for relocations in [&[][..], &[1][..], &[3, 3], &[3, 4], &[4, 3], &[9]] {
        let invalid = SplitSearchSpec {
            additional_relocations: relocations,
            ..spec
        };
        if invalid.valid_extent(cells.len(), &[0]) {
            return Err(format!(
                "accepted invalid relocations {relocations:?}"
            ));
        }
    }
    Ok(())
}
