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
// - Owns: complete N15 memory-state comparison at physical reentry.
// - Must-Not: equate two visits or finite EOF streams with an infinite loop.
// - Allows: canonical 132-cell source, three signed reads and VM-only traces.
// - Summary: a reentered code site must restore actual state, not its phase.

//! Physical reentry is not a reusable guest loop without a state contract.

#[path = "../src/compiler/malbolge-layout/composition/lib.rs"]
pub mod layout;

use std::fmt::Debug;

use layout::{
    PhysicalCodeMutation, PhysicalDataOperation, PhysicalEntryState,
    PhysicalIoEffect, PhysicalReentryChainError, PhysicalReentryError,
    PhysicalReentryRequest, PhysicalReentryWindow, PhysicalReplayBlocker,
    PhysicalWordChange,
    build_two_input_class_state_with_guarded_third_read_source,
    observe_physical_reentries, verify_physical_reentry_chain,
};
use malbolge::{
    MemoryLiveIn, ProfileMachine, ProfileMemoryRead, ProfileRegisterSet,
    ProfileRegisters, ProfileStepTrace, RegisterMaskedRegionEffectProgram,
    RunOutcome, StepOutcome, current_profile, decode_profile_instruction,
    profile_crazy, profile_rotate,
};

const ENTRY: u32 = 71;
const STEPS: usize = 190;
const REQUEST: PhysicalReentryRequest = PhysicalReentryRequest {
    entry_code_pointer: ENTRY,
    required_visits: 2,
    step_budget: STEPS,
};

#[derive(Default)]
struct TraceFootprint {
    code_mutations: Vec<PhysicalCodeMutation>,
    operations: Vec<PhysicalDataOperation>,
    reads: Vec<u32>,
    writes: Vec<u32>,
}

impl TraceFootprint {
    fn check(&self, window: &PhysicalReentryWindow) -> Result<(), String> {
        require_equal(
            &window.data_read_addresses,
            &self.reads,
            "data read addresses",
        )?;
        require_equal(
            &window.data_write_addresses,
            &self.writes,
            "data write addresses",
        )?;
        require_equal(
            &window.data_operations,
            &self.operations,
            "data operations",
        )?;
        require_equal(
            &window.code_mutations,
            &self.code_mutations,
            "code mutations",
        )?;
        require_equal(
            &(window.code_mutations.len(), window.code_encryption_changes),
            &(70, 70),
            "code encryption count",
        )?;
        require(
            window
                .code_mutations
                .iter()
                .any(|write| write.execution_site != write.write.address),
            "no indirect target encryption",
        )?;
        for opcode in *b"jip*" {
            require(
                window.data_operations.iter().any(|op| op.opcode == opcode),
                "missing data opcode",
            )?;
        }
        require_equal(
            &(
                window.data_instruction_writes,
                window.data_write_addresses.len(),
            ),
            &(8, 8),
            "data write counts",
        )?;
        require(!window.data_read_addresses.is_empty(), "missing data reads")
    }

    fn record(
        &mut self,
        step: usize,
        observed: &ProfileStepTrace,
    ) -> Result<(), String> {
        if let Some(write) = observed.memory_delta.encryption {
            self.code_mutations.push(PhysicalCodeMutation {
                execution_site: observed.before.registers.code_pointer,
                step,
                write,
            });
        }
        let Some(read) = observed.memory_reads.data else {
            return Ok(());
        };
        let opcode = observed.decoded.ok_or("read without opcode")?;
        self.reads.push(read.address);
        let written_value = match opcode {
            b'p' => Some(profile_crazy(
                read.value,
                observed.before.registers.accumulator,
                current_profile().word_trits(),
            )),
            b'*' => Some(profile_rotate(
                read.value,
                current_profile().word_modulus(),
            )),
            b'i' | b'j' => None,
            _ => return Err("unexpected data opcode".into()),
        };
        if let Some(value) = written_value {
            self.writes.push(read.address);
            require_equal(
                &observed.after.registers.accumulator,
                &value,
                "data accumulator",
            )?;
        }
        self.operations.push(PhysicalDataOperation {
            code_pointer: observed.before.registers.code_pointer,
            opcode,
            read: ProfileMemoryRead {
                address: observed.before.registers.data_pointer,
                value: read.value,
            },
            step,
            written_value,
        });
        Ok(())
    }
}

fn require(condition: bool, message: &str) -> Result<(), String> {
    if condition {
        Ok(())
    } else {
        Err(message.to_owned())
    }
}

fn require_equal<T>(
    actual: &T,
    expected: &T,
    context: &str,
) -> Result<(), String>
where
    T: Debug + PartialEq + ?Sized,
{
    if actual == expected {
        Ok(())
    } else {
        Err(format!("{context}: {actual:?} != {expected:?}"))
    }
}

/// The same three explicit physical edits as the source-locked third-read
/// witness; no host-supplied VM memory or post-load modifications.
fn source() -> Result<Vec<u8>, String> {
    let mut source =
        build_two_input_class_state_with_guarded_third_read_source(
            current_profile(),
        )
        .map_err(|error| format!("{error:?}"))?;
    for (position, opcode) in [(71usize, b'<'), (104, b'o'), (112, b'p')] {
        let encoded = (33..=126u8)
            .find(|byte| {
                decode_profile_instruction(
                    u32::from(*byte),
                    u32::try_from(position).unwrap_or(u32::MAX),
                ) == Some(opcode)
            })
            .ok_or_else(|| format!("unencodable {opcode} at {position}"))?;
        *source
            .get_mut(position)
            .ok_or_else(|| format!("missing site {position}"))? = encoded;
    }
    Ok(source)
}

#[test]
fn exact_cycle_predicate_requires_no_io_progress_even_if_core_matches() {
    // A logical boundary predicate test, not a source-loaded cycle witness.
    let from = PhysicalEntryState {
        input_consumed: 0,
        output_len: 0,
        registers: ProfileRegisters::default(),
        step: 0,
    };
    let mut window = PhysicalReentryWindow {
        code_encryption_changes: 0,
        code_mutations: Vec::new(),
        data_instruction_writes: 0,
        data_operations: Vec::new(),
        data_read_addresses: Vec::new(),
        data_write_addresses: Vec::new(),
        from,
        input_events: Vec::new(),
        io_operations: Vec::new(),
        memory_live_ins: Vec::new(),
        net_changed_words: Vec::new(),
        output_bytes: Vec::new(),
        register_live_ins: ProfileRegisterSet {
            accumulator: true,
            code_pointer: true,
            data_pointer: true,
        },
        to: PhysicalEntryState { step: 5, ..from },
    };
    assert!(window.core_state_restored());
    assert!(window.exact_closed_cycle());
    window.to.input_consumed = 1;
    assert!(window.core_state_restored());
    assert!(!window.exact_closed_cycle());
    window.to.input_consumed = 0;
    window.to.output_len = 1;
    assert!(window.core_state_restored());
    assert!(!window.exact_closed_cycle());
    window.to.output_len = 0;
    window.to.registers.data_pointer = 3;
    assert!(!window.core_state_restored());
    assert!(!window.exact_closed_cycle());
}

#[test]
fn dead_memory_changes_do_not_invalidate_observed_replay_preconditions()
-> Result<(), String> {
    // A logical window predicate only; the source-backed negative witness
    // below independently checks real VM entries and live memory.
    let from = PhysicalEntryState {
        input_consumed: 2,
        output_len: 1,
        registers: ProfileRegisters::default(),
        step: 10,
    };
    let mut window = PhysicalReentryWindow {
        code_encryption_changes: 1,
        code_mutations: Vec::new(),
        data_instruction_writes: 1,
        data_operations: Vec::new(),
        data_read_addresses: vec![100],
        data_write_addresses: vec![200],
        from,
        input_events: Vec::new(),
        io_operations: Vec::new(),
        memory_live_ins: vec![MemoryLiveIn { address: 100, value: 42 }],
        net_changed_words: vec![PhysicalWordChange {
            address: 200,
            after: 8,
            before: 7,
        }],
        output_bytes: vec![9],
        register_live_ins: ProfileRegisterSet {
            accumulator: false,
            code_pointer: true,
            data_pointer: false,
        },
        to: PhysicalEntryState {
            output_len: 2,
            step: 14,
            ..from
        },
    };
    check_dead_memory(&window)?;
    window.net_changed_words.push(PhysicalWordChange {
        address: 100,
        after: 43,
        before: 42,
    });
    check_live_memory(&window)?;
    check_cursor_and_registers(window)
}

fn check_dead_memory(window: &PhysicalReentryWindow) -> Result<(), String> {
    require_equal(
        &(
            window.core_state_restored(),
            window.live_memory_restored(),
            window.live_registers_restored(),
            window.live_entry_restored(),
            window.fixed_input_replay_preconditions(),
            window.fixed_input_replay_blockers().is_empty(),
        ),
        &(false, true, true, true, true, true),
        "dead memory preserves live state",
    )
}

fn check_live_memory(window: &PhysicalReentryWindow) -> Result<(), String> {
    require_equal(
        &(
            window.live_memory_restored(),
            window.live_entry_restored(),
            window.fixed_input_replay_preconditions(),
        ),
        &(false, false, false),
        "changed live memory blocks replay",
    )?;
    require_equal(
        window.fixed_input_replay_blockers().as_slice(),
        &[PhysicalReplayBlocker::Memory {
            address: 100,
            required: 42,
            actual: 43,
        }],
        "live memory blocker",
    )
}

fn check_cursor_and_registers(
    mut window: PhysicalReentryWindow,
) -> Result<(), String> {
    let _removed = window.net_changed_words.pop();
    window.to.input_consumed = 3;
    require_equal(
        &(
            window.live_memory_restored(),
            window.fixed_input_replay_preconditions(),
        ),
        &(true, false),
        "cursor blocks fixed replay",
    )?;
    require_equal(
        window.fixed_input_replay_blockers().as_slice(),
        &[PhysicalReplayBlocker::InputCursor { required: 2, actual: 3 }],
        "cursor blocker",
    )?;
    window.to.input_consumed = 2;
    window.to.registers.accumulator = 1;
    // The observed region never reads A before overwriting it.
    require(
        window.live_registers_restored(),
        "dead accumulator must not block replay",
    )?;
    window.register_live_ins.accumulator = true;
    require_equal(
        &(
            window.live_registers_restored(),
            window.live_entry_restored(),
        ),
        &(false, false),
        "changed live accumulator blocks replay",
    )?;
    require_equal(
        window.fixed_input_replay_blockers().as_slice(),
        &[PhysicalReplayBlocker::Accumulator { required: 0, actual: 1 }],
        "accumulator blocker",
    )
}

#[test]
fn genuine_third_input_path_reenters_but_does_not_restore_state()
-> Result<(), String> {
    let source = source()?;
    for input in [vec![3, 4, 5], vec![0, 255, 128], vec![255, 0, 1]] {
        let windows = observe_physical_reentries(
            current_profile(),
            &source,
            &input,
            REQUEST,
        )
        .map_err(|error| format!("{error:?}"))?;
        let [window] = windows.as_slice() else {
            return Err("expected exactly one physical reentry".into());
        };
        check_reentry_geometry(window)?;
        check_reentry_blockers(window)?;
    }
    Ok(())
}

fn check_reentry_geometry(
    window: &PhysicalReentryWindow,
) -> Result<(), String> {
    require_equal(
        &(
            window.from.registers.code_pointer,
            window.to.registers.code_pointer,
            window.from.step,
            window.to.step,
        ),
        &(ENTRY, ENTRY, 71, 141),
        "reentry sites and steps",
    )?;
    require(window.to.step > window.from.step, "reentry must advance")?;
    require(
        window.from.registers.data_pointer != window.to.registers.data_pointer,
        "data pointer unexpectedly restored",
    )?;
    require(
        !window.net_changed_words.is_empty(),
        "memory unexpectedly restored",
    )?;
    require_equal(
        &(
            window.net_changed_words.len(),
            window.data_instruction_writes,
            window.code_encryption_changes,
            window.io_operations.len(),
        ),
        &(78, 8, 70, 2),
        "physical effect counts",
    )?;
    require(
        window.input_events.is_empty(),
        "unexpected intervening input",
    )?;
    require_equal(
        window.output_bytes.as_slice(),
        &[134, 154],
        "intervening output",
    )?;
    require_equal(
        &(
            window.core_state_restored(),
            window.live_entry_restored(),
            window.fixed_input_replay_preconditions(),
        ),
        &(false, false, false),
        "not a reusable loop",
    )
}

fn check_reentry_blockers(
    window: &PhysicalReentryWindow,
) -> Result<(), String> {
    let blockers = window.fixed_input_replay_blockers();
    require(
        blockers.contains(&PhysicalReplayBlocker::Accumulator {
            required: 134,
            actual: 4_783_015,
        }),
        "missing accumulator blocker",
    )?;
    require(
        blockers.contains(&PhysicalReplayBlocker::DataPointer {
            required: 141,
            actual: 7_174_359,
        }),
        "missing data pointer blocker",
    )?;
    require(blockers.iter().any(|blocker| matches!(blocker,PhysicalReplayBlocker::Memory { address, .. } if *address == ENTRY)), "missing entry memory blocker")?;
    require(
        !blockers.iter().any(|blocker| {
            matches!(blocker, PhysicalReplayBlocker::InputCursor { .. })
        }),
        "unexpected input cursor blocker",
    )?;
    require(!window.memory_live_ins.is_empty(), "missing live-ins")?;
    require(
        window.memory_live_ins.windows(2).all(
            |pair| matches!(pair,[left,right] if left.address < right.address),
        ),
        "live-ins not sorted",
    )?;
    require(!window.exact_closed_cycle(), "not an exact closed cycle")
}

#[test]
fn real_guest_data_footprints_match_an_independent_traced_replay()
-> Result<(), String> {
    let source = source()?;
    let input = [3, 4, 5];
    let windows =
        observe_physical_reentries(current_profile(), &source, &input, REQUEST)
            .map_err(|error| format!("{error:?}"))?;
    let window = windows
        .first()
        .ok_or_else(|| "no physical reentry".to_owned())?;
    let mut vm =
        ProfileMachine::from_source(current_profile(), &source, input.to_vec())
            .map_err(|error| error.to_string())?;
    let mut visiting = false;
    let mut actual = TraceFootprint::default();
    for step in 0..STEPS {
        if vm.registers().code_pointer == ENTRY {
            if visiting {
                break;
            }
            visiting = true;
        }
        let mut trace = None;
        let outcome = vm
            .step_traced(&mut |observed| trace = Some(*observed))
            .map_err(|error| error.to_string())?;
        if visiting {
            actual.record(step, &trace.ok_or("missing trace event")?)?;
        }
        require_equal(&outcome, &StepOutcome::Continued, "trace step")?;
    }
    actual.check(window)
}

#[test]
fn physical_live_ins_agree_with_separate_verified_region_projection()
-> Result<(), String> {
    let source = source()?;
    for input in [vec![3, 4, 5], vec![0, 255, 128]] {
        let windows = observe_physical_reentries(
            current_profile(),
            &source,
            &input,
            REQUEST,
        )
        .map_err(|error| format!("{error:?}"))?;
        let window = windows.first().ok_or("no physical reentry")?;
        let mut vm =
            ProfileMachine::from_source(current_profile(), &source, input)
                .map_err(|error| error.to_string())?;
        let mut started = false;
        let mut traces: Vec<ProfileStepTrace> = Vec::new();
        for _ in 0..STEPS {
            if started && vm.registers().code_pointer == ENTRY {
                break;
            }
            started |= vm.registers().code_pointer == ENTRY;
            let mut trace = None;
            let result = vm
                .step_traced(&mut |event| trace = Some(*event))
                .map_err(|error| error.to_string())?;
            require_equal(
                &result,
                &StepOutcome::Continued,
                "live-in trace step",
            )?;
            if started {
                traces.push(trace.ok_or("missing traced instruction")?);
            }
        }
        check_live_in_projection(window, &traces)?;
    }
    Ok(())
}

fn check_live_in_projection(
    window: &PhysicalReentryWindow,
    traces: &[ProfileStepTrace],
) -> Result<(), String> {
    require_equal(
        &traces.len(),
        &window.to.step.saturating_sub(window.from.step),
        "live-in trace length",
    )?;
    let projection =
        RegisterMaskedRegionEffectProgram::from_profile_region_traces(
            current_profile(),
            traces,
            traces.len(),
            RunOutcome::BudgetExhausted { steps: traces.len() },
        )
        .map_err(|error| format!("{error:?}"))?;
    require_equal(
        &window.memory_live_ins,
        &projection.program.memory_live_ins,
        "physical collector and portable region proof disagree",
    )?;
    require_equal(
        &window.register_live_ins,
        &projection.register_live_ins,
        "register live-ins",
    )?;
    require(
        !projection.program.memory_live_ins.is_empty(),
        "no code memory dependencies in a real guest loop is impossible",
    )?;
    Ok(())
}

#[test]
fn chronological_memory_journal_agrees_with_full_vm_memory_images()
-> Result<(), String> {
    let source = source()?;
    let input = [3, 4, 5];
    let windows =
        observe_physical_reentries(current_profile(), &source, &input, REQUEST)
            .map_err(|error| format!("{error:?}"))?;
    let window = windows
        .first()
        .ok_or_else(|| "missing exact physical window".to_owned())?;
    let mut vm =
        ProfileMachine::from_source(current_profile(), &source, input.to_vec())
            .map_err(|error| error.to_string())?;
    let mut first_memory = None;
    let mut second_memory = None;
    let mut boundaries = Vec::new();
    for step in 0..STEPS {
        if vm.registers().code_pointer == ENTRY {
            boundaries.push(PhysicalEntryState {
                input_consumed: vm.input_consumed(),
                output_len: vm.output().len(),
                registers: vm.registers(),
                step,
            });
            if first_memory.is_none() {
                first_memory = Some(vm.memory().to_vec());
            } else {
                second_memory = Some(vm.memory().to_vec());
                break;
            }
        }
        require_equal(
            &vm.step().map_err(|error| error.to_string())?,
            &StepOutcome::Continued,
            "snapshot step",
        )?;
    }
    let first = first_memory.ok_or_else(|| "no first entry".to_owned())?;
    let second = second_memory.ok_or_else(|| "no second entry".to_owned())?;
    let [from, to] = boundaries.as_slice() else {
        return Err("expected two physical boundaries".into());
    };
    require_equal(&window.from, from, "first boundary")?;
    require_equal(&window.to, to, "second boundary")?;
    check_memory_images(window, &first, &second)
}

fn check_memory_images(
    window: &PhysicalReentryWindow,
    first: &[u32],
    second: &[u32],
) -> Result<(), String> {
    let full_diff: Vec<_> = first
        .iter()
        .zip(second)
        .enumerate()
        .filter_map(|(address, (before, after))| {
            (before != after).then_some((
                u32::try_from(address).unwrap_or(u32::MAX),
                *before,
                *after,
            ))
        })
        .collect();
    let journal_diff: Vec<_> = window
        .net_changed_words
        .iter()
        .map(|change| (change.address, change.before, change.after))
        .collect();
    require_equal(&journal_diff, &full_diff, "full image journal")?;
    for dependency in &window.memory_live_ins {
        require_equal(
            &first
                .get(usize::try_from(dependency.address).unwrap_or(usize::MAX)),
            &Some(&dependency.value),
            "live-in value differs from the complete first-entry image",
        )?;
    }
    Ok(())
}

#[test]
fn forged_physical_effect_journals_fail_without_a_second_window()
-> Result<(), String> {
    let windows = observe_physical_reentries(
        current_profile(),
        &source()?,
        &[3, 4, 5],
        REQUEST,
    )
    .map_err(|error| format!("{error:?}"))?;
    require_equal(&windows.len(), &1, "one physical window")?;
    require_equal(
        &verify_physical_reentry_chain(&windows),
        &Ok(()),
        "genuine chain",
    )?;
    let invalid =
        Err(PhysicalReentryChainError::InvalidWindow { window_index: 0 });

    // Boundary-only checking misses invented p/* results, even when no
    // following window exists to expose the false intermediate version.
    let mut false_data = windows.clone();
    let data = false_data
        .first_mut()
        .ok_or("missing data window")?
        .data_operations
        .iter_mut()
        .find(|operation| operation.written_value.is_some())
        .ok_or("missing real guest data write")?;
    data.written_value = data.written_value.map(|value| value ^ 1);
    require_equal(
        &verify_physical_reentry_chain(&false_data),
        &invalid,
        "false_data",
    )?;

    let mut false_code = windows.clone();
    let code = false_code
        .first_mut()
        .ok_or("missing code window")?
        .code_mutations
        .first_mut()
        .ok_or("missing real guest encryption")?;
    code.write.after ^= 1;
    require_equal(
        &verify_physical_reentry_chain(&false_code),
        &invalid,
        "false_code",
    )?;

    let mut false_read = windows.clone();
    let read = false_read
        .first_mut()
        .ok_or("missing read window")?
        .data_operations
        .iter_mut()
        .find(|operation| operation.written_value.is_some())
        .ok_or("missing real guest operand")?;
    read.read.value ^= 1;
    require_equal(
        &verify_physical_reentry_chain(&false_read),
        &invalid,
        "false_read",
    )?;

    check_phantom_journal(windows, invalid)
}

fn check_phantom_journal(
    windows: Vec<PhysicalReentryWindow>,
    invalid: Result<(), PhysicalReentryChainError>,
) -> Result<(), String> {
    let mut phantom_net = windows.clone();
    let unused = current_profile().memory_words().saturating_sub(1);
    let window = phantom_net.first_mut().ok_or("missing phantom window")?;
    require(
        window.net_changed_words.iter().all(|w| w.address != unused),
        "phantom address is not unused",
    )?;
    window.net_changed_words.push(PhysicalWordChange {
        address: unused,
        after: 135,
        before: 134,
    });
    require_equal(
        &verify_physical_reentry_chain(&phantom_net),
        &invalid,
        "phantom net",
    )?;
    let mut false_output = windows;
    false_output
        .first_mut()
        .and_then(|w| w.io_operations.first_mut())
        .ok_or("missing output event")?
        .effect = PhysicalIoEffect::Output(0);
    require_equal(
        &verify_physical_reentry_chain(&false_output),
        &invalid,
        "false output",
    )
}

#[test]
fn eof_only_path_does_not_fabricate_a_second_entry() -> Result<(), String> {
    let source = source()?;
    for input in [vec![], vec![3]] {
        require_equal(
            &observe_physical_reentries(
                current_profile(),
                &source,
                &input,
                REQUEST,
            ),
            &Err(PhysicalReentryError::MissingReentry),
            "EOF reentry",
        )?;
    }
    Ok(())
}

#[test]
fn rejected_steps_and_finite_bounds_fail_closed() -> Result<(), String> {
    let source = source()?;
    let profile = current_profile();
    let invalid = [
        (0, 2, STEPS),
        (ENTRY, 1, STEPS),
        (ENTRY, 5, STEPS),
        (ENTRY, 2, 0),
        (ENTRY, 2, 2049),
        (profile.memory_words(), 2, STEPS),
    ];
    for (entry, visits, steps) in invalid {
        let expected = if entry == 0 {
            // C0 is valid, but this path fails before the full budget.
            PhysicalReentryError::GuestStep
        } else {
            PhysicalReentryError::InvalidRequest
        };
        require_equal(
            &observe_physical_reentries(
                profile,
                &source,
                &[3, 4, 5],
                PhysicalReentryRequest {
                    entry_code_pointer: entry,
                    required_visits: visits,
                    step_budget: steps,
                },
            ),
            &Err(expected),
            "request bounds",
        )?;
    }
    check_payload_bounds(&source)?;
    require_equal(
        &observe_physical_reentries(
            profile,
            &source,
            &[3, 4, 5],
            PhysicalReentryRequest {
                required_visits: 3,
                ..REQUEST
            },
        ),
        &Err(PhysicalReentryError::GuestStep),
        "third entry",
    )
}

fn check_payload_bounds(source: &[u8]) -> Result<(), String> {
    let profile = current_profile();
    let long_input = vec![0; 2049];
    let long_source = vec![b'o'; 4097];
    for (cells, input, error) in [
        (&[][..], &[][..], PhysicalReentryError::InvalidRequest),
        (
            source,
            long_input.as_slice(),
            PhysicalReentryError::InvalidRequest,
        ),
        (
            long_source.as_slice(),
            &[][..],
            PhysicalReentryError::InvalidRequest,
        ),
        (&[0, 0][..], &[][..], PhysicalReentryError::GuestLoad),
    ] {
        require_equal(
            &observe_physical_reentries(profile, cells, input, REQUEST),
            &Err(error),
            "payload bounds",
        )?;
    }
    Ok(())
}
