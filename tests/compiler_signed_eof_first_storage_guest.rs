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
//   - Normative source-loaded first-input storage through a second live read.
// - Must-Not:
//   - Claim signed C32 conversion, source control, checksum or a guest loop.
// - Allows:
//   - Inputs: bounded byte/EOF cases and reproducible second bytes.
//   - Outputs: exact guest writes, two input/echo effects and physical reentry.
//   - Side effects: isolated bounded current-profile guest VM execution.
// - Split-When:
//   - A source-linked physical guest-state compiler owns this exact proof.
// - Merge-When:
//   - A generic live-SSA guest reentry checker subsumes the witness.
// - Summary:
//   - First live input controls D after a distinct second input overwrites A.

//! Two real guest reads with physically stored first-input reentry; not C23.

#[path = "../src/compiler/malbolge-layout/composition/lib.rs"]
pub mod layout;

use std::fmt::Debug;
use std::iter::once;

use malbolge::{
    ProfileMachine, ProfileRegisters, ProfileStepTrace, RunOutcome,
    Termination, TraceInput, current_profile, decode_profile_instruction,
    historical_profile,
};

const SOURCE_LEN: usize = 63;
const GUEST_STEPS: usize = 61;
const RAW_IDENTITY_SEED: u32 = 7_174_453;
const RESET_LOADER_WORD: u32 = 72;

type Event = (u32, TraceInput);

fn encode(position: u32, opcode: u8) -> Result<u8, String> {
    (33..=126u8)
        .find(|byte| {
            decode_profile_instruction(u32::from(*byte), position)
                == Some(opcode)
        })
        .ok_or_else(|| format!("no graphical {opcode} at C{position}"))
}

fn expected_raw(input: Option<u8>) -> u32 {
    input.map_or(current_profile().eof_word(), u32::from)
}

fn require_equal<T>(
    actual: &T,
    expected: &T,
    detail: &str,
) -> Result<(), String>
where
    T: Debug + PartialEq,
{
    if actual != expected {
        return Err(format!("{detail}: {actual:?} != {expected:?}"));
    }
    Ok(())
}

fn raw_output(word: u32) -> Result<u8, String> {
    u8::try_from(word & 255).map_err(|error| error.to_string())
}

fn verify_two_reads(
    guest: &ProfileMachine,
    trace: &[ProfileStepTrace],
    stream: &[u8],
) -> Result<(), String> {
    let first = expected_raw(stream.first().copied());
    let second = expected_raw(stream.get(1).copied());
    let bytes = [raw_output(first)?, raw_output(second)?];
    require_equal(&trace.len(), &GUEST_STEPS, "trace length")?;
    require_equal(&guest.output(), &bytes.as_slice(), "two echoes")?;
    require_equal(
        &guest.input_consumed(),
        &stream.len().min(2),
        "input count",
    )?;
    require_equal(&guest.memory_word(73), &Ok(first), "stored first input")?;
    require_equal(
        &guest.registers().accumulator,
        &second,
        "second accumulator",
    )?;
    require_equal(&guest.registers().code_pointer, &60, "halt position")?;
    verify_opcodes(trace)?;
    verify_io(trace, stream, bytes)?;
    verify_first_store(trace, first, second)
}

fn verify_opcodes(trace: &[ProfileStepTrace]) -> Result<(), String> {
    for (position, op) in [
        (13, b'/'),
        (15, b'p'),
        (16, b'j'),
        (17, b'p'),
        (22, b'j'),
        (23, b'o'),
        (24, b'<'),
        (25, b'/'),
        (26, b'<'),
        (28, b'j'),
        (29, b'j'),
        (60, b'v'),
    ] {
        let reached = trace.get(position).ok_or("missing trace step")?;
        let code =
            u32::try_from(position).map_err(|error| error.to_string())?;
        require_equal(
            &reached.before.registers.code_pointer,
            &code,
            "code position",
        )?;
        require_equal(&reached.decoded, &Some(op), "decoded opcode")?;
    }
    Ok(())
}

fn verify_io(
    trace: &[ProfileStepTrace],
    stream: &[u8],
    [first, second]: [u8; 2],
) -> Result<(), String> {
    let input_events = trace
        .iter()
        .filter_map(|step| {
            step.input
                .map(|read| (step.before.registers.code_pointer, read))
        })
        .collect::<Vec<_>>();
    let expected_inputs: [Event; 2] = [
        (
            13,
            stream
                .first()
                .copied()
                .map_or(TraceInput::EndOfInput, TraceInput::Byte),
        ),
        (
            25,
            stream
                .get(1)
                .copied()
                .map_or(TraceInput::EndOfInput, TraceInput::Byte),
        ),
    ];
    require_equal(
        &input_events.as_slice(),
        &expected_inputs.as_slice(),
        "read events",
    )?;
    let output_events = trace
        .iter()
        .filter_map(|step| {
            step.output
                .map(|byte| (step.before.registers.code_pointer, byte))
        })
        .collect::<Vec<_>>();
    require_equal(
        &output_events.as_slice(),
        &[(24, first), (26, second)].as_slice(),
        "echo events",
    )
}

fn verify_first_store(
    trace: &[ProfileStepTrace],
    first: u32,
    second: u32,
) -> Result<(), String> {
    let first_store = trace.get(15).ok_or("missing first store")?;
    let exact_store = trace.get(17).ok_or("missing exact store")?;
    require_equal(
        &first_store
            .memory_reads
            .data
            .map(|read| (read.address, read.value)),
        &Some((121, RAW_IDENTITY_SEED)),
        "first store seed",
    )?;
    require_equal(
        &exact_store
            .memory_reads
            .data
            .map(|read| (read.address, read.value)),
        &Some((73, RAW_IDENTITY_SEED)),
        "exact store seed",
    )?;
    require_equal(
        &exact_store
            .memory_delta
            .data
            .map(|write| (write.address, write.after)),
        &Some((73, first)),
        "first input storage",
    )?;
    require_equal(
        &trace
            .get(28)
            .and_then(|step| step.memory_reads.data)
            .map(|read| (read.address, read.value)),
        &Some((78, RESET_LOADER_WORD)),
        "reset loader word",
    )?;
    verify_saved_reload(trace, first, second)
}

fn verify_saved_reload(
    trace: &[ProfileStepTrace],
    first: u32,
    second: u32,
) -> Result<(), String> {
    let reload = trace.get(29).ok_or("missing saved input reload")?;
    require_equal(
        &reload
            .memory_reads
            .data
            .map(|read| (read.address, read.value)),
        &Some((73, first)),
        "saved input reload",
    )?;
    let expected_data = first
        .wrapping_add(1)
        .checked_rem(current_profile().memory_words())
        .ok_or("invalid memory size")?;
    require_equal(
        &reload.after.registers.data_pointer,
        &expected_data,
        "data reentry",
    )?;
    require_equal(
        &reload.before.registers.accumulator,
        &second,
        "live second input",
    )?;
    // Exactly one input-derived first-word store and no later overwrite.
    require_equal(
        &trace
            .iter()
            .filter(|step| {
                step.memory_delta
                    .data
                    .is_some_and(|write| write.address == 73)
            })
            .count(),
        &1,
        "first-word writes",
    )
}

#[test]
fn graphical_two_read_source_retains_original_identity_loader_and_geometry()
-> Result<(), String> {
    let profile = current_profile();
    let plan = layout::build_byte_exact_two_input_reentry_source(profile)
        .map_err(|error| format!("{error:?}"))?;
    require_equal(&plan.source.len(), &SOURCE_LEN, "source length")?;
    require_equal(
        &plan.source.get(61..),
        &Some(b"%H".as_slice()),
        "source tail",
    )?;
    require_equal(
        &(
            plan.first_input_data_address,
            plan.second_input_code_address,
            plan.reset_code_address,
            plan.reload_code_address,
            plan.halt_code_address,
        ),
        &(73, 25, 28, 29, 60),
        "source geometry",
    )?;
    let original = layout::build_byte_exact_input_reentry_source(profile)
        .map_err(|error| format!("{error:?}"))?;
    require_equal(
        &plan.source.get(..23),
        &original.store.source.get(..23),
        "original prefix",
    )?;
    for (position, byte) in plan.source.iter().copied().enumerate() {
        let code =
            u32::try_from(position).map_err(|error| error.to_string())?;
        let decoded = decode_profile_instruction(u32::from(byte), code);
        if !matches!(
            decoded,
            Some(b'j' | b'i' | b'*' | b'p' | b'o' | b'<' | b'/' | b'v')
        ) {
            return Err(format!(
                "bad original source encoding C{position}: {decoded:?}"
            ));
        }
    }
    let loaded = ProfileMachine::from_source(profile, &plan.source, Vec::new())
        .map_err(|error| error.to_string())?;
    for (address, value) in [
        (73, RAW_IDENTITY_SEED),
        (78, RESET_LOADER_WORD),
        (121, RAW_IDENTITY_SEED),
    ] {
        require_equal(&loaded.memory_word(address), &Ok(value), "loader seed")?;
    }
    let foreign =
        layout::build_byte_exact_two_input_reentry_source(historical_profile());
    require_equal(
        &foreign,
        &Err(layout::ByteExactInputStoreError::UnsupportedProfile),
        "historical profile refusal",
    )
}

#[test]
#[expect(
    clippy::panic_in_result_fn,
    reason = "bounded representative input and EOF checks"
)]
fn first_input_state_reenters_after_two_real_reads() -> Result<(), String> {
    let profile = current_profile();
    let source = layout::build_byte_exact_two_input_reentry_source(profile)
        .map_err(|error| format!("{error:?}"))?
        .source;
    // One fresh real source loader is reused unchanged. Every trial starts
    // from its actual virgin memory; no input-dependent host injection.
    let loaded = ProfileMachine::from_source(profile, &source, Vec::new())
        .map_err(|error| error.to_string())?;
    let streams = once(Vec::new())
        .chain(
            [0u8, 1, 2, 3, 10, 29, 30, 31, 61, 83, 128, 255]
                .into_iter()
                .map(|byte| vec![byte, byte.wrapping_mul(73).wrapping_add(19)]),
        )
        .chain([vec![0], vec![1], vec![61], vec![83], vec![128], vec![255]])
        .chain(
            [vec![0, 255, 128], vec![255, 0, 13], vec![61, 83, 99], vec![
                83, 61, 0,
            ]],
        );
    let mut cases = 0usize;
    for stream in streams {
        let mut guest = ProfileMachine::from_state(
            profile,
            loaded.memory().to_vec(),
            stream.clone(),
            ProfileRegisters::default(),
        )
        .map_err(|error| error.to_string())?;
        let mut trace = Vec::new();
        let outcome = guest
            .run_traced(GUEST_STEPS, &mut |step| trace.push(*step))
            .map_err(|error| format!("stream {stream:?}: {error}"))?;
        assert_eq!(
            outcome,
            RunOutcome::Terminated {
                reason: Termination::HaltInstruction,
                steps: GUEST_STEPS,
            },
            "stream {stream:?}"
        );
        verify_two_reads(&guest, &trace, &stream)?;
        cases += 1;
    }
    assert_eq!(cases, 23, "representative input case count");
    Ok(())
}

#[test]
#[expect(
    clippy::panic_in_result_fn,
    reason = "physical source mutations are negative oracles"
)]
fn exact_first_store_and_later_reload_are_both_necessary() -> Result<(), String>
{
    let profile = current_profile();
    let plan = layout::build_byte_exact_two_input_reentry_source(profile)
        .map_err(|error| format!("{error:?}"))?;
    for (mutation_position, original_opcode, replacement) in
        [(17usize, b'p', b'o'), (28, b'j', b'o'), (29, b'j', b'o')]
    {
        let mut mutated = plan.source.clone();
        let code = u32::try_from(mutation_position)
            .map_err(|error| error.to_string())?;
        assert_eq!(
            decode_profile_instruction(
                u32::from(
                    *mutated.get(mutation_position).ok_or("missing cell")?
                ),
                code,
            ),
            Some(original_opcode),
            "mutation C{mutation_position} opcode"
        );
        *mutated.get_mut(mutation_position).ok_or("missing cell")? =
            encode(code, replacement)?;
        let mut vm =
            ProfileMachine::from_source(profile, &mutated, vec![61, 83])
                .map_err(|error| error.to_string())?;
        let mut trace = Vec::new();
        let outcome = vm
            .run_traced(GUEST_STEPS, &mut |step| trace.push(*step))
            .map_err(|error| error.to_string())?;
        assert_eq!(
            outcome,
            RunOutcome::Terminated {
                reason: Termination::HaltInstruction,
                steps: GUEST_STEPS,
            },
            "mutation C{mutation_position} halt"
        );
        verify_mutation(&vm, &trace, mutation_position)?;
    }
    Ok(())
}

fn verify_mutation(
    vm: &ProfileMachine,
    trace: &[ProfileStepTrace],
    mutation_position: usize,
) -> Result<(), String> {
    // Removing the exact p changes the first echo. Removing either
    // reload j leaves both echoes intact but loses stateful reentry.
    let (output, stored) = if mutation_position == 17 {
        ([82, 83], RAW_IDENTITY_SEED)
    } else {
        ([61, 83], 61)
    };
    require_equal(&vm.output(), &output.as_slice(), "mutated echo")?;
    require_equal(&vm.input_consumed(), &2, "mutated input count")?;
    let observed = trace
        .get(29)
        .and_then(|step| step.memory_reads.data)
        .map(|read| (read.address, read.value));
    if observed == Some((73, 61)) {
        return Err(String::from("mutation retained exact saved-input reload"));
    }
    require_equal(&vm.memory_word(73), &Ok(stored), "mutated first store")
}
