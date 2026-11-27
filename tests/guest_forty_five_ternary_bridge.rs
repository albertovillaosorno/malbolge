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
//   - Independent exact ternary-to-layout admission for 45 binary literals.
// - Must-Not:
//   - Admit arbitrary guest output or claim source-C compilation.
// - Allows:
//   - Inputs: canonical typed projections and exact current-profile bytes.
//   - Outputs: validated guest layout and normative VM evidence.
//   - Side effects: none.
// - Split-When:
//   - General byte stream compilation replaces finite recipes.
// - Merge-When:
//   - Source-C stage admits this sequence independently.
// - Summary:
//   - Exact byte-constant SSA effects lower to the proven 45-byte guest.
// - Description:
//   - Positive wire/VM proof, foreign-profile and malformed trace refusal.
// - Usage:
//   - cargo test --locked --test guest_forty_five_ternary_bridge
// - Defaults:
//   - Other output sequences do not have this witness.

//! Exact 45-byte ternary-to-layout guest execution with fail-closed admission.

#[path = "../src/compiler/byte-echo-bridge/composition/lib.rs"]
pub mod bridge;

use std::collections::BTreeSet;

use bridge::ternary::{
    InputBlock, InputFunction, InputInstruction, InputScalarType,
    InputSourcePosition, InputSourceSpan, InputTerminator, TernaryOperation,
    TernaryProgram, TernaryU8Scalar, TypedIrInput, canonical_ternary_bytes,
    canonical_ternary_program, lower_typed_ir,
};
use bridge::{ByteEchoBridgeError, encode_distinct_literal_forty_five};
use malbolge::{
    ProfileMachine, RunOutcome, current_profile, historical_profile,
};

const EXPECTED: [u8; 45] = [
    81, 62, 53, 56, 84, 31, 78, 135, 209, 165, 153, 9, 8, 199, 198, 194, 145,
    225, 167, 172, 152, 219, 155, 160, 183, 191, 124, 181, 44, 203, 18, 180,
    248, 202, 14, 149, 45, 171, 51, 61, 57, 5, 83, 35, 27,
];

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

fn source(bytes: &[u8]) -> Result<TernaryProgram, String> {
    let mut instructions = Vec::new();
    for (index, &byte) in bytes.iter().enumerate() {
        let id =
            u32::try_from(index).map_err(|error| format!("ssa: {error}"))?;
        let offset = id.saturating_mul(2);
        instructions.push(InputInstruction::ConstantInteger {
            bit_width: 8,
            little_endian: vec![byte],
            result: id,
            span: span(offset, offset.saturating_add(1)),
            type_kind: InputScalarType::U8,
        });
        instructions.push(InputInstruction::ByteOutput {
            span: span(offset.saturating_add(1), offset.saturating_add(2)),
            value: id,
        });
    }
    let end = u32::try_from(bytes.len().saturating_mul(2).saturating_add(1))
        .map_err(|error| format!("source span: {error}"))?;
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
            name: String::from("forty_five_literals"),
            parameter_count: 0,
            return_kind: InputScalarType::Void,
            span: span(0, end),
        }],
        global_count: 0,
        input_format_version: 1,
        proof_obligation_count: 0,
        source_id: String::from("fixtures/forty-five-ternary.c"),
        source_sha256: [0x45; 32],
        target_profile: String::from("malbolge-2026"),
    };
    let lowered =
        lower_typed_ir(&input).map_err(|error| format!("lower: {error:?}"))?;
    let canonical = canonical_ternary_bytes(&lowered)
        .map_err(|error| format!("encode: {error:?}"))?;
    let decoded = canonical_ternary_program(&canonical)
        .map_err(|error| format!("decode: {error:?}"))?;
    require(decoded == lowered, "canonical ternary round trip")?;
    Ok(decoded)
}

fn require(condition: bool, label: &str) -> Result<(), String> {
    if condition {
        Ok(())
    } else {
        Err(label.to_owned())
    }
}

#[test]
fn source_bound_ternary_literals_execute_as_real_guest_bytes()
-> Result<(), String> {
    let program = source(&EXPECTED)?;
    let layout =
        encode_distinct_literal_forty_five(&program, current_profile())
            .map_err(|error| format!("bridge: {error:?}"))?;
    require(layout.source().len() == 105, "source cell count")?;
    let writes: Vec<_> = layout
        .data_write_positions()
        .iter()
        .flatten()
        .copied()
        .collect();
    require(writes.len() == 45, "literal write count")?;
    require(
        writes.iter().copied().collect::<BTreeSet<_>>().len() == 45,
        "unique write cells",
    )?;
    require(
        writes.iter().all(|&address| address >= 105),
        "writes beyond source",
    )?;
    let mut vm =
        ProfileMachine::from_source(current_profile(), layout.source(), vec![
            0, 128, 255,
        ])
        .map_err(|error| format!("load: {error:?}"))?;
    require(
        matches!(vm.run(105), Ok(RunOutcome::Terminated { steps: 105, .. })),
        "guest exact termination",
    )?;
    require(vm.input_consumed() == 0, "guest consumes no input")?;
    require(vm.output() == EXPECTED, "exact guest byte stream")?;
    Ok(())
}

fn check_foreign_values() -> Result<(), String> {
    for index in [0usize, 20, 44] {
        let mut wrong = EXPECTED;
        let byte = wrong
            .get_mut(index)
            .ok_or("missing foreign byte position")?;
        *byte ^= 1;
        require(
            matches!(
                encode_distinct_literal_forty_five(
                    &source(&wrong)?,
                    current_profile()
                ),
                Err(ByteEchoBridgeError::UnsupportedEffectTrace)
            ),
            &format!("foreign byte position {index}"),
        )?;
    }
    let short = EXPECTED.get(..44).ok_or("missing short prefix")?;
    require(
        matches!(
            encode_distinct_literal_forty_five(
                &source(short)?,
                current_profile()
            ),
            Err(ByteEchoBridgeError::UnsupportedEffectTrace)
        ),
        "foreign prefix",
    )
}

fn check_foreign_effects(program: &TernaryProgram) -> Result<(), String> {
    let mut wrong_ssa = program.clone();
    let output = wrong_ssa
        .functions
        .first_mut()
        .and_then(|function| function.operations.get_mut(1))
        .ok_or("fixture lost first ByteOutput")?;
    let TernaryOperation::ByteOutput { value, .. } = output else {
        return Err(String::from("fixture lost first ByteOutput"));
    };
    *value = 1;
    require(
        encode_distinct_literal_forty_five(&wrong_ssa, current_profile())
            .is_err(),
        "foreign SSA operand",
    )?;

    let mut changed = program.clone();
    let materialization = changed
        .functions
        .first_mut()
        .and_then(|function| function.operations.first_mut())
        .ok_or("fixture lost first byte materialization")?;
    let TernaryOperation::MaterializeU8 { scalar, .. } = materialization else {
        return Err(String::from("fixture lost first byte materialization"));
    };
    *scalar = TernaryU8Scalar::from_bits(0);
    require(
        matches!(
            encode_distinct_literal_forty_five(&changed, current_profile()),
            Err(ByteEchoBridgeError::UnsupportedEffectTrace)
        ),
        "foreign materialization",
    )
}

#[test]
fn foreign_values_profiles_and_effects_refuse_without_publication()
-> Result<(), String> {
    let program = source(&EXPECTED)?;
    require(
        matches!(
            encode_distinct_literal_forty_five(&program, historical_profile()),
            Err(ByteEchoBridgeError::ProfileMismatch)
        ),
        "foreign target profile",
    )?;
    check_foreign_values()?;
    check_foreign_effects(&program)
}
