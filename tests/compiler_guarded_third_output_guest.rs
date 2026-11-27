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
//   - Real-VM rejection witness for a deceptively halted third-byte echo.
// - Must-Not:
//   - Treat a few successful bytes as proof of a general C23 EOF branch.
// - Allows:
//   - Inputs: unchanged source-valid 132-cell N15 physical branch and patches.
//   - Outputs: exact independent EOF/byte IO, code positions and halts.
//   - Side effects: isolated bounded in-memory VM runs only.
// - Split-When:
//   - A genuine general EOF-controlled third-byte output is linked.
// - Merge-When:
//   - The dynamic C23 source checksum reaches the normative guest VM.
// - Summary:
//   - An apparently repaired EOF arm aliases successful byte classes.

//! Reject a tempting false-positive repair of the physical third-byte echo.
//! Two encrypted input/output revisits and a compensating first-pass jump
//! make both observed arms halt, but non-EOF bytes still select the EOF arm.

#[path = "../src/compiler/malbolge-layout/composition/lib.rs"]
pub mod layout;

use std::fmt::Debug;

use malbolge::{
    ProfileMachine, ProfileMachineError, ProfileRegisters, ProfileStepTrace,
    RunOutcome, Termination, TraceInput, current_profile,
    decode_profile_instruction, encrypt_profile_cell,
};

type GuardedCase<'input> = (&'input [u8], &'input [u8], usize, usize, usize);
type RevisitCandidate = (u32, u8, u8);

fn check_eq<L, R>(actual: &L, expected: &R, label: &str) -> Result<(), String>
where
    L: Debug + PartialEq<R>,
    R: Debug,
{
    if actual == expected {
        Ok(())
    } else {
        Err(format!("{label}: actual {actual:?}, expected {expected:?}"))
    }
}

fn require(condition: bool, label: &str) -> Result<(), String> {
    if condition {
        Ok(())
    } else {
        Err(label.to_owned())
    }
}

fn set_source_cell(
    source: &mut [u8],
    position: usize,
    encoded: u8,
) -> Result<(), String> {
    let cell = source
        .get_mut(position)
        .ok_or_else(|| format!("missing physical cell {position}"))?;
    *cell = encoded;
    Ok(())
}

fn changed_positions(source: &[u8], original: &[u8]) -> Vec<usize> {
    source
        .iter()
        .zip(original)
        .enumerate()
        .filter(|(_, (actual, before))| actual != before)
        .map(|(position, _)| position)
        .collect()
}

fn replay_loaded(
    loaded: &ProfileMachine,
    input: &[u8],
) -> Result<ProfileMachine, String> {
    ProfileMachine::from_state(
        loaded.profile(),
        loaded.memory().to_vec(),
        input.to_vec(),
        ProfileRegisters::default(),
    )
    .map_err(|error| error.to_string())
}

fn graphical_revisit(address: usize, first: u8, second: u8) -> Option<u8> {
    (33..=126).find(|candidate| {
        let code_pointer = u32::try_from(address).ok();
        code_pointer.is_some_and(|pointer| {
            decode_profile_instruction(u32::from(*candidate), pointer)
                == Some(first)
                && encrypt_profile_cell(u32::from(*candidate))
                    .and_then(|cell| decode_profile_instruction(cell, pointer))
                    == Some(second)
        })
    })
}

fn graphical_opcode(address: usize, opcode: u8) -> Option<u8> {
    let pointer = u32::try_from(address).ok()?;
    (33..=126).find(|candidate| {
        decode_profile_instruction(u32::from(*candidate), pointer)
            == Some(opcode)
    })
}

// This is the source-level intent the proposed physical linker would have
// claimed: EOF on the second read skips a third read; every successful
// second byte, regardless of its numeric class, performs it.
fn expected_c23_control(input: &[u8]) -> Vec<u8> {
    let first = input.first().copied().unwrap_or(106);
    if input.get(1).is_none() {
        vec![first, 30]
    } else {
        vec![first, 4, input.get(2).copied().unwrap_or(106)]
    }
}

fn patched_third_echo_source() -> Result<Vec<u8>, String> {
    let original = layout::build_second_input_eof_classified_first_echo_source(
        current_profile(),
    )
    .map_err(|error| format!("physical branch: {error:?}"))?;
    let mut source = original.clone();
    set_source_cell(
        &mut source,
        62,
        graphical_revisit(62, b'j', b'/')
            .ok_or("missing C62 j-then-input encoding")?,
    )?;
    set_source_cell(
        &mut source,
        66,
        graphical_revisit(66, b'j', b'<')
            .ok_or("missing C66 j-then-output encoding")?,
    )?;
    set_source_cell(
        &mut source,
        93,
        graphical_opcode(93, b'j').ok_or("missing C93 first-pass jump")?,
    )?;
    check_eq(&source.get(62), &Some(&b'H'), "C62 revisit encoding")?;
    check_eq(&source.get(66), &Some(&b'D'), "C66 revisit encoding")?;
    check_eq(&source.get(130..), &original.get(130..), "unchanged suffix")?;
    check_eq(
        &changed_positions(&source, &original),
        &[62, 66, 93],
        "exact patched positions",
    )?;
    Ok(source)
}

fn check_third_echo_reads(
    trace: &[ProfileStepTrace],
    input: &[u8],
    output: &[u8],
    reads: usize,
) -> Result<(), String> {
    let input_steps = trace
        .iter()
        .filter(|step| step.input.is_some())
        .collect::<Vec<_>>();
    check_eq(&input_steps.len(), &reads, "input instruction count")?;
    check_eq(
        &input_steps
            .iter()
            .map(|step| step.before.registers.code_pointer)
            .collect::<Vec<_>>(),
        &if reads == 2 {
            vec![53, 63]
        } else {
            vec![53, 63, 62]
        },
        "input instruction sites",
    )?;
    if reads == 3 {
        let third = input
            .get(2)
            .copied()
            .map_or(TraceInput::EndOfInput, TraceInput::Byte);
        let third_step =
            input_steps.get(2).ok_or("missing third input step")?;
        check_eq(&third_step.input, &Some(third), "third input effect")?;
        let third_output = output
            .get(2)
            .copied()
            .ok_or("missing third expected output")?;
        require(
            trace.iter().any(|step| {
                step.before.registers.code_pointer == 66
                    && step.output == Some(third_output)
            }),
            "third output at C66",
        )?;
    }
    Ok(())
}

fn check_third_echo_case(
    loaded: &ProfileMachine,
    case: &GuardedCase<'_>,
) -> Result<(), String> {
    let &(input, output, steps, consumed, reads) = case;
    let mut vm = replay_loaded(loaded, input)?;
    let mut trace = Vec::new();
    let outcome = vm
        .run_traced(200, &mut |step| trace.push(*step))
        .map_err(|error| error.to_string())?;
    check_eq(
        &outcome,
        &RunOutcome::Terminated {
            reason: Termination::HaltInstruction,
            steps,
        },
        &format!("input={input:?}"),
    )?;
    check_eq(
        &vm.output(),
        &output,
        &format!("output for input={input:?}"),
    )?;
    let oracle = expected_c23_control(input);
    if input
        .get(1)
        .is_some_and(|second| [31, 255].contains(second))
    {
        require(vm.output() != oracle, &format!("false EOF on {input:?}"))?;
    } else {
        check_eq(
            &vm.output(),
            &oracle.as_slice(),
            &format!("actual matching arm on {input:?}"),
        )?;
    }
    check_eq(
        &vm.input_consumed(),
        &consumed,
        &format!("consumed for {input:?}"),
    )?;
    check_third_echo_reads(&trace, input, output, reads)
}

#[test]
fn third_echo_with_extra_jump_still_misclassifies_non_eof_bytes()
-> Result<(), String> {
    let profile = current_profile();
    let source = patched_third_echo_source()?;
    let loaded = ProfileMachine::from_source(profile, &source, Vec::new())
        .map_err(|error| error.to_string())?;
    // Genuine VM executions; successful 31/255 must disprove the apparent
    // general C23 EOF classifier rather than be published as a valid branch.
    let cases: &[GuardedCase<'_>] = &[
        (b"", &[106, 30], 119, 0, 2),
        (b"\x03", &[3, 30], 119, 1, 2),
        (b"\x03\x00\x80", &[3, 4, 128], 172, 3, 3),
        (b"\x03\x04\x05\x99", &[3, 4, 5], 172, 3, 3),
        (b"\x03\xc0\xff", &[3, 4, 255], 172, 3, 3),
        (b"\x03\x07", &[3, 4, 106], 172, 2, 3),
        (b"\x03\x1f\x80", &[3, 30], 119, 2, 2),
        (b"\x03\xff\x80", &[3, 30], 119, 2, 2),
    ];
    for case in cases {
        check_third_echo_case(&loaded, case)?;
    }
    Ok(())
}

fn patched_third_read_source() -> Result<Vec<u8>, String> {
    let original =
        layout::build_second_input_guarded_third_read_source(current_profile())
            .map_err(|error| format!("physical branch: {error:?}"))?;
    let mut source = original.clone();
    // On first pass C104 is inert, C112 writes data, C115/C116 propose
    // output/halt. The unmodified C114 indirect jump remains unsafe.
    for (position, opcode) in
        [(104, b'o'), (112, b'p'), (115, b'<'), (116, b'v')]
    {
        let encoded = graphical_opcode(position, opcode).ok_or_else(|| {
            format!("missing graphical opcode {opcode} at {position}")
        })?;
        set_source_cell(&mut source, position, encoded)?;
    }
    check_eq(
        &changed_positions(&source, &original),
        &[104, 112, 115, 116],
        "exact continuation patches",
    )?;
    check_eq(
        &[
            source.get(104),
            source.get(112),
            source.get(115),
            source.get(116),
        ],
        &[Some(&58), Some(&44), Some(&78), Some(&59)],
        "graphical patch encoding",
    )?;
    Ok(source)
}

fn check_true_second_eof(loaded: &ProfileMachine) -> Result<(), String> {
    for (input, expected_output) in
        [(Vec::new(), vec![106, 30]), (vec![3], vec![3, 30])]
    {
        let mut vm = replay_loaded(loaded, &input)?;
        let mut read_sites = Vec::new();
        let outcome = vm
            .run_traced(200, &mut |step| {
                if step.input.is_some() {
                    read_sites.push(step.before.registers.code_pointer);
                }
            })
            .map_err(|error| error.to_string())?;
        check_eq(
            &outcome,
            &RunOutcome::Terminated {
                reason: Termination::HaltInstruction,
                steps: 119,
            },
            &format!("true second EOF must halt for {input:?}"),
        )?;
        check_eq(&vm.output(), &expected_output.as_slice(), "true EOF output")?;
        check_eq(&vm.input_consumed(), &input.len(), "true EOF consumption")?;
        check_eq(&read_sites, &[53, 63], "true EOF read sites")?;
    }
    Ok(())
}

fn check_unsafe_third_read_continuations(
    loaded: &ProfileMachine,
) -> Result<(), String> {
    // Third read is real (including EOF) but the unchanged C114 i executes
    // again with high D. This continuation cannot be published.
    for input in [vec![3, 4, 5], vec![3, 31, 255], vec![3, 255, 31], vec![
        3, 4,
    ]] {
        let mut vm = replay_loaded(loaded, &input)?;
        let mut read_sites = Vec::new();
        let mut second_pass_indirect = false;
        let result = vm.run_traced(200, &mut |step| {
            if step.input.is_some() {
                read_sites.push(step.before.registers.code_pointer);
            }
            if step.before.registers.code_pointer == 114
                && step.before.registers.data_pointer > 1_000_000
                && step.decoded == Some(b'i')
            {
                second_pass_indirect = true;
            }
        });
        check_eq(
            &result,
            &Err(ProfileMachineError::InvalidEncryptionTarget {
                pointer: 7_174_350,
                value: 7_174_350,
            }),
            &format!("unexpected continuation for input {input:?}"),
        )?;
        require(second_pass_indirect, "missing unsafe C114 revisit")?;
        check_eq(&read_sites, &[53, 63, 101], "third input sites")?;
        check_eq(
            &vm.input_consumed(),
            &input.len().min(3),
            "third input consumption",
        )?;
        require(vm.output() == [3, 154], "unsafe continuation output")?;
        require(
            vm.output() != expected_c23_control(&input),
            "unsafe continuation differs from C23",
        )?;
    }
    Ok(())
}

#[test]
fn third_read_continuation_cannot_reuse_unrelocated_indirect_jump()
-> Result<(), String> {
    let source = patched_third_read_source()?;
    let loaded =
        ProfileMachine::from_source(current_profile(), &source, Vec::new())
            .map_err(|error| error.to_string())?;
    check_true_second_eof(&loaded)?;
    check_unsafe_third_read_continuations(&loaded)
}

fn graphical_output_revisit_candidates() -> Vec<RevisitCandidate> {
    // C102..C113 execute before the C114 branch and are revisited after
    // guarded C101 input. Enumerate every graphical encoding.
    let mut candidates = Vec::new();
    for position in 102..=113u32 {
        for source_byte in 33..=126u8 {
            let Some(first) =
                decode_profile_instruction(u32::from(source_byte), position)
            else {
                continue;
            };
            if !b"oijp*/<v".contains(&first) {
                continue;
            }
            let Some(second) = encrypt_profile_cell(u32::from(source_byte))
                .and_then(|encrypted| {
                    decode_profile_instruction(encrypted, position)
                })
            else {
                continue;
            };
            if second == b'<' {
                candidates.push((position, source_byte, first));
            }
        }
    }
    candidates
}

#[test]
fn third_read_revisit_has_no_first_pass_safe_output_cell() -> Result<(), String>
{
    // C108 v encrypts to <, but its first pass halts before branch revisit.
    check_eq(
        &graphical_output_revisit_candidates(),
        &[(108, b'C', b'v')],
        "exhaustive graphical revisit candidates",
    )?;
    let profile = current_profile();
    let mut source =
        layout::build_second_input_guarded_third_read_source(profile)
            .map_err(|error| format!("guarded source: {error:?}"))?;
    set_source_cell(&mut source, 108, b'C')?;
    let mut vm = ProfileMachine::from_source(profile, &source, vec![3, 4, 5])
        .map_err(|error| error.to_string())?;
    let mut reads = Vec::new();
    let mut halt_site = None;
    let outcome = vm
        .run_traced(200, &mut |step| {
            if step.input.is_some() {
                reads.push(step.before.registers.code_pointer);
            }
            if step.decoded == Some(b'v') {
                halt_site = Some(step.before.registers.code_pointer);
            }
        })
        .map_err(|error| error.to_string())?;
    require(
        matches!(outcome, RunOutcome::Terminated {
            reason: Termination::HaltInstruction,
            ..
        }),
        "premature first-pass halt",
    )?;
    check_eq(&halt_site, &Some(108), "halt site")?;
    check_eq(&reads, &[53, 63], "read sites before premature halt")?;
    check_eq(&vm.input_consumed(), &2, "input consumed before halt")?;
    require(vm.output() == [3], "only first byte reaches output")
}
