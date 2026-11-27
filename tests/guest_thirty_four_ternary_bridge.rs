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
//   - Independent exact ternary-to-layout admission for 34 binary literals.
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
//   - Exact byte-constant SSA effects lower to the proven 34-byte guest.
// - Description:
//   - Positive wire/VM proof, foreign-profile and malformed trace refusal.
// - Usage:
//   - cargo test --locked --test guest_thirty_four_ternary_bridge -- --skip
//     inspector_transport
// - Defaults:
//   - Other output sequences do not have this witness.

//! Exact 34-byte ternary-to-layout guest execution with fail-closed admission.

#[path = "../src/compiler/byte-echo-bridge/composition/lib.rs"]
pub mod bridge;

use std::collections::BTreeSet;

use bridge::ternary::{
    InputBlock, InputFunction, InputInstruction, InputScalarType,
    InputSourcePosition, InputSourceSpan, InputTerminator, TernaryOperation,
    TernaryProgram, TernaryU8Scalar, TypedIrInput, canonical_ternary_bytes,
    canonical_ternary_program, lower_typed_ir,
};
use bridge::{ByteEchoBridgeError, encode_distinct_literal_thirty_four};
use malbolge::{
    ProfileMachine, RunOutcome, current_profile, historical_profile,
};

const EXPECTED: [u8; 34] = [
    63, 17, 44, 20, 57, 4, 168, 80, 54, 61, 66, 68, 47, 11, 214, 156, 227, 160,
    210, 173, 147, 224, 159, 228, 170, 213, 174, 9, 212, 172, 225, 158, 226,
    171,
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
            name: String::from("thirty_four_literals"),
            parameter_count: 0,
            return_kind: InputScalarType::Void,
            span: span(0, end),
        }],
        global_count: 0,
        input_format_version: 1,
        proof_obligation_count: 0,
        source_id: String::from("fixtures/thirty-four-ternary.c"),
        source_sha256: [0x34; 32],
        target_profile: String::from("malbolge-2026"),
    };
    let lowered =
        lower_typed_ir(&input).map_err(|error| format!("lower: {error:?}"))?;
    let canonical = canonical_ternary_bytes(&lowered)
        .map_err(|error| format!("encode: {error:?}"))?;
    let decoded = canonical_ternary_program(&canonical)
        .map_err(|error| format!("decode: {error:?}"))?;
    if decoded != lowered {
        return Err(
            "canonical ternary round trip changed the program".to_owned()
        );
    }
    Ok(decoded)
}

#[test]
#[expect(
    clippy::panic_in_result_fn,
    reason = "independent real VM assertions verify exact effect binding"
)]
fn source_bound_ternary_literals_execute_as_real_guest_bytes()
-> Result<(), String> {
    let program = source(&EXPECTED)?;
    let layout =
        encode_distinct_literal_thirty_four(&program, current_profile())
            .map_err(|error| format!("bridge: {error:?}"))?;
    assert_eq!(layout.source().len(), 97);
    let writes: Vec<_> = layout
        .data_write_positions()
        .iter()
        .flatten()
        .copied()
        .collect();
    assert_eq!(writes.len(), 34);
    assert_eq!(writes.iter().copied().collect::<BTreeSet<_>>().len(), 34);
    assert!(writes.iter().all(|&address| address >= 97));
    let mut vm =
        ProfileMachine::from_source(current_profile(), layout.source(), vec![
            0, 128, 255,
        ])
        .map_err(|error| format!("load: {error:?}"))?;
    assert!(matches!(
        vm.run(97),
        Ok(RunOutcome::Terminated { steps: 97, .. })
    ));
    assert_eq!(vm.input_consumed(), 0);
    assert_eq!(vm.output(), EXPECTED);
    Ok(())
}

#[test]
#[expect(
    clippy::panic_in_result_fn,
    reason = "negative admission assertions protect the exact byte witness"
)]
fn foreign_values_profiles_and_effects_refuse_without_publication()
-> Result<(), String> {
    let program = source(&EXPECTED)?;
    assert!(matches!(
        encode_distinct_literal_thirty_four(&program, historical_profile()),
        Err(ByteEchoBridgeError::ProfileMismatch)
    ));
    for index in [0usize, 15, 33] {
        let mut wrong = EXPECTED;
        *wrong
            .get_mut(index)
            .ok_or("fixture lost wrong-byte position")? ^= 1;
        assert!(matches!(
            encode_distinct_literal_thirty_four(
                &source(&wrong)?,
                current_profile()
            ),
            Err(ByteEchoBridgeError::UnsupportedEffectTrace)
        ));
    }
    assert!(matches!(
        encode_distinct_literal_thirty_four(
            &source(
                EXPECTED
                    .get(..33)
                    .ok_or("fixture lost truncated byte sequence")?
            )?,
            current_profile()
        ),
        Err(ByteEchoBridgeError::UnsupportedEffectTrace)
    ));
    Ok(())
}

#[test]
fn foreign_ssa_and_materialization_refuse_without_publication()
-> Result<(), String> {
    let program = source(&EXPECTED)?;
    let mut wrong_ssa = program.clone();
    let output_operation = wrong_ssa
        .functions
        .first_mut()
        .and_then(|function| function.operations.get_mut(1))
        .ok_or("fixture lost first ByteOutput position")?;
    let TernaryOperation::ByteOutput { value, .. } = output_operation else {
        return Err("fixture lost first ByteOutput".to_owned());
    };
    *value = 1;
    if encode_distinct_literal_thirty_four(&wrong_ssa, current_profile())
        .is_ok()
    {
        return Err("foreign SSA effect was admitted".to_owned());
    }
    let mut changed = program;
    let materialization = changed
        .functions
        .first_mut()
        .and_then(|function| function.operations.first_mut())
        .ok_or("fixture lost first byte materialization position")?;
    let TernaryOperation::MaterializeU8 { scalar, .. } = materialization else {
        return Err("fixture lost first byte materialization".to_owned());
    };
    *scalar = TernaryU8Scalar::from_bits(0);
    if !matches!(
        encode_distinct_literal_thirty_four(&changed, current_profile()),
        Err(ByteEchoBridgeError::UnsupportedEffectTrace)
    ) {
        return Err("foreign materialization did not refuse".to_owned());
    }
    Ok(())
}
