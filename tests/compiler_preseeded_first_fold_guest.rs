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
//   - Real guest preseed and live signed first-word fold across second EOF.
// - Must-Not:
//   - Claim lossless C32 storage or executable checksum CFG lowering.
// - Allows:
//   - Inputs: one frozen N15 source and bounded binary/EOF input streams.
//   - Outputs: independent trit oracles, guest state writes and IO traces.
//   - Side effects: isolated, bounded in-memory guest execution only.
// - Split-When:
//   - General full-width scalar guest storage supersedes the folded witness.
// - Merge-When:
//   - Signed EOF guest linker consumes the physical saved-word primitive.
// - Summary:
//   - A real pre-input write increases distinct first-word folded classes.

//! Physically preseed a saved input discriminator before live guest input.
//! The fold remains lossy; the original mutable checksum is still unlinked.

#[path = "../src/compiler/malbolge-layout/composition/lib.rs"]
pub mod layout;

use std::collections::BTreeSet;

use malbolge::{
    ProfileMachine, ProfileMachineError, ProfileRegisters, ProfileStepTrace,
    RunOutcome, Termination, TraceInput, current_profile, historical_profile,
};

const MAX_STEPS: usize = 175;
const ORIGINAL_SEED: u32 = 7_174_350;

type FoldOperation = (u32, Option<u8>, u32, u32);
type FoldWrite = (u32, u32, u32);

#[derive(Default)]
struct ObservedIo {
    outputs: Vec<(u32, u8)>,
    reads: Vec<(u32, TraceInput)>,
}

struct ExpectedIo {
    eof_second: bool,
    first: u32,
    output: [u8; 2],
    steps: usize,
}

#[derive(Default)]
struct SingleFoldTrace {
    first_fold_accumulator: Option<u32>,
    io: ObservedIo,
    visits_at_62: usize,
    writes: Vec<FoldWrite>,
}

#[derive(Default)]
struct DualFoldTrace {
    io: ObservedIo,
    state_ops: Vec<FoldOperation>,
}

impl ObservedIo {
    fn check(&self, input: &[u8], expected: &ExpectedIo) {
        let [first, second] = expected.output;
        assert_eq!(
            self.reads,
            [
                (
                    53,
                    input
                        .first()
                        .copied()
                        .map_or(TraceInput::EndOfInput, TraceInput::Byte)
                ),
                (
                    63,
                    input
                        .get(1)
                        .copied()
                        .map_or(TraceInput::EndOfInput, TraceInput::Byte)
                ),
            ],
            "read trace must match both input events"
        );
        assert_eq!(
            self.outputs,
            [
                (54, first),
                (
                    if expected.eof_second {
                        128
                    } else {
                        57
                    },
                    second
                ),
            ],
            "output trace must match both output events"
        );
    }

    fn record(&mut self, step: &ProfileStepTrace) {
        let code = step.before.registers.code_pointer;
        if let Some(value) = step.input {
            self.reads.push((code, value));
        }
        if let Some(value) = step.output {
            self.outputs.push((code, value));
        }
    }
}

impl ExpectedIo {
    fn check(
        &self,
        vm: &ProfileMachine,
        result: Result<RunOutcome, ProfileMachineError>,
        input: &[u8],
    ) {
        assert_eq!(
            result,
            Ok(RunOutcome::Terminated {
                reason: Termination::HaltInstruction,
                steps: self.steps,
            }),
            "input={input:?}"
        );
        assert_eq!(vm.output(), self.output, "input={input:?}");
        assert_eq!(
            vm.input_consumed(),
            input.len().min(2),
            "must not consume unread suffix"
        );
    }

    fn new(input: &[u8]) -> Self {
        let eof_second = input.len() < 2;
        Self {
            eof_second,
            first: input
                .first()
                .copied()
                .map_or_else(|| current_profile().eof_word(), u32::from),
            output: [
                input.first().copied().unwrap_or(106),
                if eof_second {
                    30
                } else {
                    154
                },
            ],
            steps: if eof_second {
                119
            } else {
                MAX_STEPS
            },
        }
    }
}

impl SingleFoldTrace {
    fn check(
        &self,
        input: &[u8],
        expected: &ExpectedIo,
        (seeded, folded): (u32, u32),
    ) {
        let mut writes = vec![(14, ORIGINAL_SEED, seeded)];
        // A same-value fold has no memory delta; opcode reachability is
        // checked independently of observable cell change.
        if seeded != folded {
            writes.push((62, seeded, folded));
        }
        assert_eq!(self.writes, writes, "exact saved-word writes");
        assert_eq!(
            self.first_fold_accumulator,
            Some(folded),
            "fold must reach expected accumulator"
        );
        assert_eq!(
            self.visits_at_62,
            if expected.eof_second {
                1
            } else {
                2
            },
            "physical fold visit count"
        );
        self.io.check(input, expected);
    }

    fn observe(&mut self, step: &ProfileStepTrace, first: u32) {
        let code = step.before.registers.code_pointer;
        if let Some(write) = step.memory_delta.data
            && write.address == 132
        {
            self.writes.push((code, write.before, write.after));
        }
        self.io.record(step);
        if code == 14 {
            assert_eq!(
                step.decoded,
                Some(b'p'),
                "expected physical crazy opcode"
            );
            assert_eq!(
                step.before.registers.accumulator, 0,
                "preseed starts with zero accumulator"
            );
            assert_eq!(
                step.before.registers.data_pointer, 132,
                "fold targets saved state"
            );
        }
        if code == 62 {
            self.observe_fold_visit(step, first);
        }
    }

    fn observe_fold_visit(&mut self, step: &ProfileStepTrace, first: u32) {
        if self.visits_at_62 == 0 {
            assert_eq!(
                step.decoded,
                Some(b'p'),
                "expected physical crazy opcode"
            );
            assert_eq!(
                step.before.registers.data_pointer, 132,
                "fold targets saved state"
            );
            assert_eq!(
                step.before.registers.accumulator, first,
                "fold uses first input word"
            );
            self.first_fold_accumulator =
                Some(step.after.registers.accumulator);
        } else {
            assert_eq!(
                step.decoded,
                Some(b't'),
                "revisited fold must be inert"
            );
            assert!(
                step.memory_delta.data.is_none(),
                "revisited fold must not write"
            );
        }
        self.visits_at_62 = self.visits_at_62.saturating_add(1);
    }
}

impl DualFoldTrace {
    fn check_operations(
        &self,
        eof_second: bool,
        (seeded, first_fold, second_fold): (u32, u32, u32),
    ) {
        let expected_first_ops = [
            (14, Some(b'p'), 132, seeded),
            (61, Some(b'p'), 131, first_fold),
            (62, Some(b'p'), 132, second_fold),
        ];
        assert_eq!(
            self.state_ops.get(..3),
            Some(expected_first_ops.as_slice()),
            "ordered preseed and two folds"
        );
        if eof_second {
            assert_eq!(
                self.state_ops.len(),
                3,
                "EOF arm must not revisit folds"
            );
        } else {
            // Both writes are encrypted to inert opcodes on the byte arm.
            assert_eq!(self.state_ops.len(), 5, "byte arm revisits both folds");
            assert_eq!(
                self.state_ops.get(3).map(|op| (op.0, op.1)),
                Some((61, Some(b'A'))),
                "first fold becomes inert"
            );
            assert_eq!(
                self.state_ops.get(4).map(|op| (op.0, op.1)),
                Some((62, Some(b't'))),
                "second fold becomes inert"
            );
        }
    }

    fn observe(&mut self, step: &ProfileStepTrace) {
        self.io.record(step);
        let code = step.before.registers.code_pointer;
        if [14, 61, 62].contains(&code) {
            self.state_ops.push((
                code,
                step.decoded,
                step.before.registers.data_pointer,
                step.after.registers.accumulator,
            ));
        }
    }
}

// A separate 15-trit truth table; not the VM or builder crazy function.
#[expect(
    clippy::arithmetic_side_effects,
    clippy::integer_division_remainder_used,
    reason = "independent bounded integer trit truth table"
)]
fn independent_crazy(mut data: u32, mut accumulator: u32) -> u32 {
    let mut result = 0;
    let mut place = 1;
    for _ in 0u32..15 {
        let trit = match (data % 3, accumulator % 3) {
            (0 | 1, 0) | (2, 2) => 1,
            (1, 2) | (2, 0 | 1) => 2,
            _ => 0,
        };
        result += trit * place;
        data /= 3;
        accumulator /= 3;
        place *= 3;
    }
    result
}

#[test]
fn preseed_expands_but_does_not_complete_first_word_classes() {
    let profile = current_profile();
    let seed = independent_crazy(ORIGINAL_SEED, 0);
    assert_eq!(seed, 7_174_462);
    let classes = |word| {
        (u8::MIN..=u8::MAX)
            .map(|byte| independent_crazy(word, u32::from(byte)))
            .collect::<BTreeSet<_>>()
    };
    let original = classes(ORIGINAL_SEED);
    let preseeded = classes(seed);
    assert_eq!(original.len(), 36);
    assert_eq!(preseeded.len(), 171);
    assert_ne!(original, preseeded);
    let eof = independent_crazy(seed, profile.eof_word());
    assert_eq!(eof, 14_348_897);
    assert!(!preseeded.contains(&eof));
    assert!(preseeded.len() < 256, "not a lossless C byte local");
}

fn check_single_fold_case(vm: &mut ProfileMachine, input: &[u8], seeded: u32) {
    let expected = ExpectedIo::new(input);
    let folded = independent_crazy(seeded, expected.first);
    let mut trace = SingleFoldTrace::default();
    let outcome = vm.run_traced(expected.steps, &mut |step| {
        trace.observe(step, expected.first);
    });
    expected.check(vm, outcome, input);
    assert_eq!(
        vm.memory().get(132),
        Some(&folded),
        "saved word survives branch"
    );
    trace.check(input, &expected, (seeded, folded));
}

#[test]
#[expect(
    clippy::expect_used,
    reason = "frozen physical source and isolated VM"
)]
fn real_guest_preseed_and_input_fold_survive_both_eof_arms() {
    let profile = current_profile();
    let source =
        layout::build_second_input_branch_with_preseeded_first_fold_source(
            profile,
        )
        .expect("physical N15 preseed source");
    let old =
        layout::build_second_input_branch_with_first_eof_fold_source(profile)
            .expect("original physical fold source");
    assert_eq!(source.len(), 132);
    assert_eq!(source.get(130..), Some(b"-}".as_slice()));
    assert_eq!(source.get(14), Some(&48));
    assert_eq!(
        source
            .iter()
            .zip(&old)
            .enumerate()
            .filter(|(_, (left, right))| left != right)
            .map(|(position, _)| position)
            .collect::<Vec<_>>(),
        [14]
    );
    assert_eq!(
        layout::build_second_input_branch_with_preseeded_first_fold_source(
            historical_profile()
        ),
        Err(layout::SignedEofBranchSourceError::UnsupportedProfile)
    );
    let initial = ProfileMachine::from_source(profile, &source, Vec::new())
        .expect("loader must accept preseed source");
    assert_eq!(initial.memory().get(132), Some(&ORIGINAL_SEED));
    let seeded = independent_crazy(ORIGINAL_SEED, 0);
    // EOF, binary bytes, both second-EOF/byte branches, and unread suffix.
    let vectors: &[&[u8]] = &[
        &[],
        &[0],
        &[3],
        &[255],
        &[0, 0],
        &[3, 4, 5],
        &[3, 31, 255],
        &[3, 255, 31],
        &[255, 0, 128],
        &[255, 255, 31, 17],
    ];
    for &input in vectors {
        let mut vm = ProfileMachine::from_state(
            profile,
            initial.memory().to_vec(),
            input.to_vec(),
            ProfileRegisters::default(),
        )
        .expect("isolated guest state");
        check_single_fold_case(&mut vm, input, seeded);
    }
}

fn check_dual_fold_case(vm: &mut ProfileMachine, input: &[u8], seeded: u32) {
    let expected = ExpectedIo::new(input);
    let first_fold = independent_crazy(125, expected.first);
    let second_fold = independent_crazy(seeded, first_fold);
    let mut trace = DualFoldTrace::default();
    let outcome =
        vm.run_traced(expected.steps, &mut |step| trace.observe(step));
    expected.check(vm, outcome, input);
    assert_eq!(
        vm.memory().get(131),
        Some(&first_fold),
        "first saved word survives branch"
    );
    assert_eq!(
        vm.memory().get(132),
        Some(&second_fold),
        "second saved word survives branch"
    );
    trace.io.check(input, &expected);
    trace.check_operations(
        expected.eof_second,
        (seeded, first_fold, second_fold),
    );
}

#[test]
#[expect(
    clippy::expect_used,
    reason = "frozen two-cell guest and isolated VM"
)]
fn consecutive_physical_first_word_stores_keep_eof_control() {
    let profile = current_profile();
    let source =
        layout::build_second_input_branch_with_dual_first_fold_source(profile)
            .expect("two-cell guest fold source");
    let preseed =
        layout::build_second_input_branch_with_preseeded_first_fold_source(
            profile,
        )
        .expect("one-cell preseed source");
    assert_eq!(source.len(), 132);
    assert_eq!(source.get(61), Some(&95));
    assert_eq!(source.get(130..), Some(b"-}".as_slice()));
    assert_eq!(
        source
            .iter()
            .zip(&preseed)
            .enumerate()
            .filter(|(_, (left, right))| left != right)
            .map(|(position, _)| position)
            .collect::<Vec<_>>(),
        [61]
    );
    assert_eq!(
        layout::build_second_input_branch_with_dual_first_fold_source(
            historical_profile()
        ),
        Err(layout::SignedEofBranchSourceError::UnsupportedProfile)
    );
    check_dual_fold_loss();
    let initial = ProfileMachine::from_source(profile, &source, Vec::new())
        .expect("loader admits both guest-state cells");
    assert_eq!(initial.memory().get(131), Some(&125));
    assert_eq!(initial.memory().get(132), Some(&ORIGINAL_SEED));
    let seeded = independent_crazy(ORIGINAL_SEED, 0);
    for input in [
        &[][..],
        &[0][..],
        &[1, 4][..],
        &[2, 255, 99][..],
        &[31, 31, 8][..],
        &[255, 0, 7][..],
    ] {
        let mut vm = ProfileMachine::from_state(
            profile,
            initial.memory().to_vec(),
            input.to_vec(),
            ProfileRegisters::default(),
        )
        .expect("isolated state");
        check_dual_fold_case(&mut vm, input, seeded);
    }
}

fn check_dual_fold_loss() {
    // The second cell depends on the already-folded first; it does not
    // magically restore distinctions the first 15-trit crazy lost.
    let first_classes = (u8::MIN..=u8::MAX)
        .map(|byte| independent_crazy(125, u32::from(byte)))
        .collect::<BTreeSet<_>>();
    assert!(first_classes.len() < 256, "first fold remains lossy");
    let input_zero = independent_crazy(125, 0);
    assert_eq!(
        input_zero,
        independent_crazy(125, 1),
        "first fold collides on zero and one"
    );
}
