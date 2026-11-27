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
//   - Shared literal-effect extraction and independent guest admission tests.
// - Must-Not:
//   - Treat matching source effects as proof of guest execution.
// - Allows:
//   - Inputs: fresh canonical ternary programs and explicit guest operations.
//   - Outputs: exact byte effects and fail-closed admission assertions.
//   - Side effects: bounded normative in-memory VM execution only.
// - Split-When:
//   - Shared literal proof is replaced by general source-effect verification.
// - Merge-When:
//   - General guest linker independently proves the same effect obligations.
// - Summary:
//   - Guards canonical source identity, output extent and full guest replay.

use ternary::{
    InputBlock, InputFunction, InputInstruction, InputScalarType,
    InputSourcePosition, InputSourceSpan, InputTerminator, TypedIrInput,
    lower_typed_ir,
};

use super::*;

const fn position(byte: u32) -> InputSourcePosition {
    InputSourcePosition {
        byte,
        column: byte.saturating_add(1),
        line: 1,
    }
}

const fn span(begin: u32, end: u32) -> InputSourceSpan {
    InputSourceSpan {
        begin: position(begin),
        end: position(end),
    }
}

fn literal_program(bytes: &[u8]) -> Result<TernaryProgram, String> {
    let mut instructions = Vec::new();
    for (index, &byte) in bytes.iter().enumerate() {
        let id = u32::try_from(index).map_err(|error| error.to_string())?;
        let offset = id.saturating_mul(2);
        instructions.extend([
            InputInstruction::ConstantInteger {
                bit_width: 8,
                little_endian: vec![byte],
                result: id,
                span: span(offset, offset.saturating_add(1)),
                type_kind: InputScalarType::U8,
            },
            InputInstruction::ByteOutput {
                span: span(offset.saturating_add(1), offset.saturating_add(2)),
                value: id,
            },
        ]);
    }
    let end = u32::try_from(bytes.len().saturating_mul(2).saturating_add(1))
        .map_err(|error| error.to_string())?;
    let input = TypedIrInput {
        abi_id: String::from("malbolge-c32-v1"),
        functions: vec![InputFunction {
            blocks: vec![InputBlock {
                id: 0,
                instructions,
                phi_count: 0,
                terminator: InputTerminator::Return {
                    span: span(end.saturating_sub(1), end),
                    value: None,
                },
            }],
            entry: 0,
            id: 0,
            name: String::from("literal_effects"),
            parameter_count: 0,
            return_kind: InputScalarType::Void,
            span: span(0, end),
        }],
        global_count: 0,
        input_format_version: 1,
        proof_obligation_count: 0,
        source_id: String::from("fixtures/literal-effects.c"),
        source_sha256: [0x42; 32],
        target_profile: String::from("malbolge-2026"),
    };
    lower_typed_ir(&input).map_err(|error| format!("lower: {error:?}"))
}

#[test]
fn literal_trace_extraction_preserves_independent_source_effects()
-> Result<(), String> {
    let mut program = literal_program(&[0, 255, 255])?;
    let profile = current_profile();
    if literal_trace_bytes::<3>(&program, profile) != Ok([0, 255, 255])
        || literal_trace_bytes::<2>(&program, profile)
            != Err(ByteEchoBridgeError::UnsupportedEffectTrace)
        || literal_trace_bytes::<4>(&program, profile)
            != Err(ByteEchoBridgeError::UnsupportedEffectTrace)
        || literal_trace_bytes::<3>(&program, malbolge::historical_profile())
            != Err(ByteEchoBridgeError::ProfileMismatch)
    {
        return Err(String::from("literal extraction extent or identity"));
    }
    let [function] = program.functions.as_mut_slice() else {
        return Err(String::from("fixture function missing"));
    };
    let Some(TernaryOperation::ByteOutput { value, .. }) =
        function.operations.get_mut(3)
    else {
        return Err(String::from("fixture output missing"));
    };
    *value = 0;
    if literal_trace_bytes::<3>(&program, profile).is_ok() {
        return Err(String::from("unrelated SSA output admitted"));
    }
    Ok(())
}

#[test]
fn literal_write_admission_requires_real_disjoint_writes() -> Result<(), String>
{
    let profile = current_profile();
    let output = LinearOpcode::OutputByte;
    let halt = LinearOpcode::Halt;
    if admit_literal_write_trace(profile, &[output, halt], &[0]).is_ok() {
        return Err(String::from("unwritten literal admitted"));
    }
    let expected = *b"Q\x1cO\x1dP\x1b";
    let program = literal_program(&expected)?;
    let mut operations = vec![LinearOpcode::NoOperation];
    operations.push(LinearOpcode::RelocateDataPointer);
    for _ in expected {
        operations.extend([LinearOpcode::CrazyData, output]);
    }
    operations.push(halt);
    let direct = admit_literal_write_trace(profile, &operations, &expected)
        .map_err(|error| format!("direct: {error:?}"))?;
    let public = encode_distinct_literal_six(&program, profile)
        .map_err(|error| format!("public: {error:?}"))?;
    if direct.source() != public.source()
        || direct.data_write_positions() != public.data_write_positions()
        || admit_literal_write_trace(profile, &operations, b"R\x1cO\x1dP\x1b")
            .is_ok()
    {
        return Err(String::from("fixed literal witness drift"));
    }
    Ok(())
}

#[test]
fn legacy_triples_replay_exact_published_sources() -> Result<(), String> {
    let profile = current_profile();
    for &(bytes, padding) in DISTINCT_LITERAL_TRIPLE_CRAZY_WITNESSES {
        let program = literal_program(&bytes)?;
        let layout = encode_distinct_literal_triple(&program, profile)
            .map_err(|error| format!("legacy: {error:?}"))?;
        let mut operations = vec![LinearOpcode::NoOperation; padding];
        operations.push(LinearOpcode::RelocateDataPointer);
        for _ in bytes {
            operations
                .extend([LinearOpcode::CrazyData, LinearOpcode::OutputByte]);
        }
        operations.push(LinearOpcode::Halt);
        let original = encode_linear_layout(profile, &operations)
            .map_err(|error| format!("original: {error:?}"))?;
        if original.source() != layout.source()
            || original.data_write_positions() != layout.data_write_positions()
        {
            return Err(String::from("legacy triple layout drift"));
        }
    }
    Ok(())
}

#[test]
fn ordered_geometry_keeps_nested_search_order() -> Result<(), String> {
    let expected = [[0, 0], [0, 1], [0, 2], [1, 0], [1, 1], [1, 2]];
    for (index, geometry) in expected.into_iter().enumerate() {
        if ordered_geometry(index, [2, 3]) != Some(geometry) {
            return Err(String::from("candidate order changed"));
        }
    }
    if ordered_geometry(6, [2, 3]).is_some()
        || ordered_geometry(0, [2, 0]).is_some()
    {
        return Err(String::from("invalid candidate geometry accepted"));
    }
    Ok(())
}
