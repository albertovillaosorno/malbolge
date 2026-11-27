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
//   - Source-independent, real guest mixed signed input and constant output.
// - Must-Not:
//   - Convert EOF into a successful byte, use a host output, or skip VM replay.
// - Allows:
//   - Inputs: fresh typed-IR and binary stdin including EOF and unread suffix.
//   - Outputs: canonical ternary, actual Malbolge bytes and typed refusal.
//   - Side effects: bounded normative in-memory VM execution only.
// - Split-When:
//   - General source-C mixed I/O compiler subsumes this finite effect slice.
// - Merge-When:
//   - The mutable checksum's guest runtime implements the same semantics.
// - Summary:
//   - A real signed input precedes a guest-computed, unrelated literal byte.

use std::mem::swap;

use ternary::{
    InputBlock, InputFunction, InputInstruction, InputScalarType,
    InputSourcePosition, InputSourceSpan, InputTerminator, TypedIrInput,
    canonical_ternary_bytes, canonical_ternary_program, lower_typed_ir,
};

use super::*;

const OUTPUT: u8 = 11;

type FixtureLiteralPosition = (u32, u32);

const fn position(byte: u32) -> InputSourcePosition {
    InputSourcePosition {
        byte,
        column: byte.saturating_add(1),
        line: 1,
    }
}

const fn span(start: u32, end: u32) -> InputSourceSpan {
    InputSourceSpan {
        begin: position(start),
        end: position(end),
    }
}

fn fixture_literal_position(
    read_count: usize,
) -> Result<FixtureLiteralPosition, String> {
    let literal_id =
        u32::try_from(read_count).map_err(|error| error.to_string())?;
    // Reject a fixture whose complete source span would overflow.
    let literal_start = literal_id
        .checked_mul(2)
        .and_then(|offset| offset.checked_add(1))
        .filter(|offset| offset.checked_add(7).is_some())
        .ok_or("mixed fixture source span overflow")?;
    Ok((literal_id, literal_start))
}

fn admitted_program_with_reads(
    read_count: usize,
    output: u8,
) -> Result<TernaryProgram, String> {
    let (literal_id, literal_start) = fixture_literal_position(read_count)?;
    let mut instructions = Vec::new();
    for id in 0..literal_id {
        let start = id.saturating_mul(2).saturating_add(1);
        instructions.push(InputInstruction::Getchar {
            result: id,
            span: span(start, start.saturating_add(1)),
            type_kind: InputScalarType::I32,
        });
    }
    instructions.extend([
        InputInstruction::ConstantInteger {
            bit_width: 8,
            little_endian: vec![output],
            result: literal_id,
            span: span(literal_start, literal_start.saturating_add(1)),
            type_kind: InputScalarType::U8,
        },
        InputInstruction::ByteOutput {
            span: span(
                literal_start.saturating_add(2),
                literal_start.saturating_add(3),
            ),
            value: literal_id,
        },
    ]);
    let input = TypedIrInput {
        abi_id: String::from("malbolge-c32-v1"),
        functions: vec![InputFunction {
            blocks: vec![InputBlock {
                id: 0,
                instructions,
                phi_count: 0,
                terminator: InputTerminator::Return {
                    span: span(
                        literal_start.saturating_add(4),
                        literal_start.saturating_add(5),
                    ),
                    value: None,
                },
            }],
            entry: 0,
            id: 0,
            name: String::from("mixed_signed_input_literal"),
            parameter_count: 0,
            return_kind: InputScalarType::Void,
            span: span(0, literal_start.saturating_add(6)),
        }],
        global_count: 0,
        input_format_version: 1,
        proof_obligation_count: 0,
        source_id: String::from("fixtures/mixed-signed-input-literal.c"),
        source_sha256: [0x5d; 32],
        target_profile: String::from("malbolge-2026"),
    };
    lower_typed_ir(&input).map_err(|error| format!("lowering: {error:?}"))
}

fn admitted_program() -> Result<TernaryProgram, String> {
    admitted_program_with_reads(1, OUTPUT)
}

#[test]
fn signed_getchar_then_independent_guest_literal() -> Result<(), String> {
    let program = admitted_program()?;
    let encoded = canonical_ternary_bytes(&program)
        .map_err(|error| format!("canonical encoding: {error:?}"))?;
    let decoded = canonical_ternary_program(&encoded)
        .map_err(|error| format!("canonical decode: {error:?}"))?;
    if decoded != program {
        return Err(String::from(
            "canonical typed/ternary roundtrip changed operations",
        ));
    }
    let profile = current_profile();
    let layout = encode_discarded_input_literal(&decoded, profile)
        .map_err(|error| format!("mixed guest bridge: {error:?}"))?;
    if layout.profile_id() != profile.id()
        || layout.profile_fingerprint() != profile.fingerprint()
        || layout.executed_code_positions().len() != 5
    {
        return Err(String::from("unexpected guest identity or path"));
    }
    // The first instruction is actual guest input; a rotated loader word,
    // not a host literal callback, overwrites the accumulator before output.
    let &first = layout.source().first().ok_or("missing input cell")?;
    if malbolge::decode_profile_instruction(u32::from(first), 0)
        != Some(profile.input_instruction())
    {
        return Err(String::from("guest did not begin with real input"));
    }
    for stream in [vec![], vec![0], vec![128], vec![255], vec![0, 255, 42]] {
        let mut machine = ProfileMachine::from_source(
            profile,
            layout.source(),
            stream.clone(),
        )
        .map_err(|error| format!("machine load: {error:?}"))?;
        let outcome = machine
            .run(5)
            .map_err(|error| format!("machine run: {error:?}"))?;
        if !matches!(outcome, RunOutcome::Terminated { steps: 5, .. })
            || machine.output() != [OUTPUT]
            || machine.input_consumed() != usize::from(!stream.is_empty())
        {
            return Err(format!(
                "guest differs on input={stream:?}: {outcome:?}, output={:?}",
                machine.output()
            ));
        }
    }
    Ok(())
}

fn fixture_operations(
    program: &mut TernaryProgram,
) -> Result<&mut Vec<TernaryOperation>, String> {
    let [function] = program.functions.as_mut_slice() else {
        return Err(String::from("missing unique fixture function"));
    };
    Ok(&mut function.operations)
}

#[test]
fn signed_input_literal_rejects_wrong_effect_shape() -> Result<(), String> {
    let profile = current_profile();
    let original = admitted_program()?;
    if encode_discarded_input_literal(&original, malbolge::historical_profile())
        != Err(ByteEchoBridgeError::ProfileMismatch)
    {
        return Err(String::from("accepted foreign target profile"));
    }
    let mut wrong_output = original.clone();
    let effect = fixture_operations(&mut wrong_output)?
        .get_mut(2)
        .ok_or("missing byte output")?;
    let TernaryOperation::ByteOutput { value, .. } = effect else {
        return Err(String::from("wrong lowered operation"));
    };
    *value = 0;
    if encode_discarded_input_literal(&wrong_output, profile).is_ok() {
        return Err(String::from("accepted signed getchar as byte output"));
    }
    let mut reordered = original.clone();
    let [first, second, ..] =
        fixture_operations(&mut reordered)?.as_mut_slice()
    else {
        return Err(String::from("missing reorderable fixture effects"));
    };
    swap(first, second);
    if encode_discarded_input_literal(&reordered, profile).is_ok() {
        return Err(String::from("accepted changed source effect ordering"));
    }
    let mut no_input = original;
    let operations = fixture_operations(&mut no_input)?;
    if !matches!(
        operations.first(),
        Some(TernaryOperation::GetcharI32 { .. })
    ) {
        return Err(String::from("missing fixture input"));
    }
    let _removed = operations.remove(0);
    if encode_discarded_input_literal(&no_input, profile).is_ok() {
        return Err(String::from("invented an absent guest input"));
    }
    Ok(())
}

#[test]
fn signed_two_getchars_then_independent_guest_literal() -> Result<(), String> {
    let program = admitted_program_with_reads(2, OUTPUT)?;
    let wire = canonical_ternary_bytes(&program)
        .map_err(|error| format!("canonical encoding: {error:?}"))?;
    let decoded = canonical_ternary_program(&wire)
        .map_err(|error| format!("canonical decode: {error:?}"))?;
    if decoded != program {
        return Err(String::from(
            "two reads changed during canonical roundtrip",
        ));
    }
    let profile = current_profile();
    let layout = encode_discarded_input_literal(&decoded, profile)
        .map_err(|error| format!("two-input bridge: {error:?}"))?;
    if layout.executed_code_positions().len() != 6
        || layout.source() != [117, 116, 38, 36, 95, 76]
        || layout.data_pointer_positions() != [0, 1, 2, 39, 40, 41]
    {
        return Err(String::from("unrecognized two-read guest layout"));
    }
    for (index, &source_byte) in layout.source().iter().take(2).enumerate() {
        if malbolge::decode_profile_instruction(
            u32::from(source_byte),
            u32::try_from(index).map_err(|error| error.to_string())?,
        ) != Some(profile.input_instruction())
        {
            return Err(String::from("source skipped a guest input effect"));
        }
    }
    for stream in [vec![], vec![0], vec![255], vec![128, 255], vec![
        0, 128, 255,
    ]] {
        let mut machine = ProfileMachine::from_source(
            profile,
            layout.source(),
            stream.clone(),
        )
        .map_err(|error| format!("machine load: {error:?}"))?;
        let outcome = machine
            .run(6)
            .map_err(|error| format!("machine run: {error:?}"))?;
        if !matches!(outcome, RunOutcome::Terminated { steps: 6, .. })
            || machine.input_consumed() != stream.len().min(2)
            || machine.output() != [OUTPUT]
        {
            return Err(format!(
                "two-read guest {stream:?}: {outcome:?}; {}/{:?}",
                machine.input_consumed(),
                machine.output()
            ));
        }
    }
    Ok(())
}

#[test]
fn signed_two_getchars_refuses_unproved_output_and_third_read()
-> Result<(), String> {
    let profile = current_profile();
    let unsupported = admitted_program_with_reads(2, 223)?;
    if encode_discarded_input_literal(&unsupported, profile).is_ok() {
        return Err(String::from("published unwitnessed two-read byte 223"));
    }
    let third = admitted_program_with_reads(3, OUTPUT)?;
    if encode_discarded_input_literal(&third, profile).is_ok() {
        return Err(String::from("published unsupported third signed input"));
    }
    let mut duplicate = admitted_program_with_reads(2, OUTPUT)?;
    let Some(TernaryOperation::GetcharI32 { result, .. }) =
        fixture_operations(&mut duplicate)?.get_mut(1)
    else {
        return Err(String::from("missing second input"));
    };
    *result = 0;
    if encode_discarded_input_literal(&duplicate, profile).is_ok() {
        return Err(String::from("published duplicate signed input SSA"));
    }
    Ok(())
}

#[test]
fn signed_two_reads_exhaust_graphical_padding_witnesses() -> Result<(), String>
{
    use std::iter::repeat_n;

    let profile = current_profile();
    let mut possible = BTreeMap::<u8, usize>::new();
    for padding in 0..94 {
        let mut operations = vec![LinearOpcode::InputWord; 2];
        operations.extend(repeat_n(LinearOpcode::NoOperation, padding));
        operations.extend([
            LinearOpcode::RelocateDataPointer,
            LinearOpcode::RotateData,
            LinearOpcode::OutputByte,
            LinearOpcode::Halt,
        ]);
        let Ok(layout) = encode_linear_layout(profile, &operations) else {
            continue;
        };
        let rotate_index = padding.saturating_add(3);
        let &rotate_address = layout
            .data_pointer_positions()
            .get(rotate_index)
            .ok_or("missing layout rotation pointer")?;
        let data_address = usize::try_from(rotate_address)
            .map_err(|error| error.to_string())?;
        if data_address <= layout.source().len() || data_address > 4096 {
            continue;
        }
        let mut words: Vec<u32> = layout
            .source()
            .iter()
            .map(|value| u32::from(*value))
            .collect();
        while words.len() <= data_address {
            let &[prior, current] = words
                .last_chunk::<2>()
                .ok_or("missing loader recurrence seed")?;
            words.push(malbolge::profile_crazy(
                prior,
                current,
                profile.word_trits(),
            ));
        }
        let &word = words.get(data_address).ok_or("missing loader operand")?;
        let [byte, ..] = malbolge::profile_rotate(word, profile.word_modulus())
            .to_le_bytes();
        let _first = possible.entry(byte).or_insert(padding);
    }
    // This is a finite graphical source search, not an arbitrary constant
    // writer. The first admissible phase for each byte is deterministic.
    if possible.len() != 36
        || possible.get(&11) != Some(&0)
        || possible.get(&4) != Some(&21)
        || possible.get(&25) != Some(&51)
        || possible.get(&157) != Some(&61)
        || possible.get(&253) != Some(&17)
        || possible.contains_key(&223)
    {
        return Err(format!(
            "two-read loader candidate set drifted: {possible:?}"
        ));
    }
    Ok(())
}

#[test]
fn signed_two_reads_emit_distinct_source_independent_literals()
-> Result<(), String> {
    let profile = current_profile();
    for (byte, padding) in [(4u8, 21usize), (157, 61)] {
        let program = admitted_program_with_reads(2, byte)?;
        // The bridge independently replays the exact guest on EOF and
        // successful inputs including a longer unread suffix.
        let layout = encode_discarded_input_literal(&program, profile)
            .map_err(|error| format!("two-read literal {byte}: {error:?}"))?;
        if layout.executed_code_positions().len() != padding.saturating_add(6) {
            return Err(format!("two-read literal {byte}: wrong padding"));
        }
    }
    Ok(())
}
