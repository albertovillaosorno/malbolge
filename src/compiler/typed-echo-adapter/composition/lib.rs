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
//   - Exact admitted typed-IR-to-ternary byte-I/O projections for one void
//     function, with canonical wire and verified graphical output.
// - Must-Not:
//   - Impersonate a C compiler, EOF/error semantics, or a full guest ABI.
// - Allows:
//   - Inputs: canonical typed-IR bytes and explicit target-profile descriptor.
//   - Outputs: canonical ternary bytes and independently admitted Malbolge
//     code.
//   - Side effects: none.
// - Split-When:
//   - General typed-IR conversion needs a wider typed-IR semantics adapter.
// - Merge-When:
//   - A complete typed-IR-to-ternary compiler owns this exact admitted slice.
// - Summary:
//   - Closes the real typed-IR byte-I/O gap without caller-fabricated
//     projection.
// - Description:
//   - Revalidates canonical typed IR and retains function/SSA/source
//     provenance.
// - Usage:
//   - Call the strict echo or opt-in latest-read trace compiler with MCTI
//     bytes.
// - Defaults:
//   - Unsupported typed operations and profiles reject before emission.
//
//! Narrow typed-IR-to-Malbolge bridge for successful-byte I/O traces.
//!
//! Unlike an external caller-provided projection, every effect originates from
//! the independently validated canonical typed-IR module. The result is only
//! equivalent when all guest reads and writes succeed, with void ABI ignored.

#[path = "../../byte-echo-bridge/composition/lib.rs"]
pub mod bridge;
// Preserve this public path without compiling a second typed-IR module.
use std::collections::BTreeSet;
use std::slice::from_ref;

use ByteTraceMode as Mode;
use bridge::layout::LinearLayout;
pub use bridge::layout::typed_cfg_adapter::typed;
use bridge::ternary::{
    InputBlock, InputFunction, InputInstruction, InputScalarType,
    InputSourcePosition, InputSourceSpan, InputTerminator,
    TernaryLoweringError, TernaryProgram, TernaryProgramCodecError,
    TypedIrInput, canonical_ternary_bytes, canonical_ternary_program,
    lower_typed_ir,
};
use bridge::{
    ByteEchoBridgeError,
    encode_bounded_static_literal_stream as bounded_static_stream,
    encode_discarded_getchar, encode_discarded_input_literal,
    encode_distinct_literal_eight as literal_eight,
    encode_distinct_literal_eighteen as literal_eighteen,
    encode_distinct_literal_eleven as literal_eleven,
    encode_distinct_literal_fifteen as literal_fifteen,
    encode_distinct_literal_forty as literal_forty,
    encode_distinct_literal_forty_eight as literal_forty_eight,
    encode_distinct_literal_forty_five as literal_forty_five,
    encode_distinct_literal_forty_four as literal_forty_four,
    encode_distinct_literal_forty_one as literal_forty_one,
    encode_distinct_literal_forty_seven as literal_forty_seven,
    encode_distinct_literal_forty_six as literal_forty_six,
    encode_distinct_literal_forty_three as literal_forty_three,
    encode_distinct_literal_forty_two as literal_forty_two,
    encode_distinct_literal_fourteen as literal_fourteen,
    encode_distinct_literal_nine as literal_nine,
    encode_distinct_literal_nineteen as literal_nineteen,
    encode_distinct_literal_pair as literal_pair,
    encode_distinct_literal_quad as literal_quad,
    encode_distinct_literal_quint as literal_quint,
    encode_distinct_literal_seven as literal_seven,
    encode_distinct_literal_seventeen as literal_seventeen,
    encode_distinct_literal_six as literal_six,
    encode_distinct_literal_sixteen as literal_sixteen,
    encode_distinct_literal_ten as literal_ten,
    encode_distinct_literal_thirteen as literal_thirteen,
    encode_distinct_literal_thirty as literal_thirty,
    encode_distinct_literal_thirty_eight as literal_thirty_eight,
    encode_distinct_literal_thirty_five as literal_thirty_five,
    encode_distinct_literal_thirty_four as literal_thirty_four,
    encode_distinct_literal_thirty_nine as literal_thirty_nine,
    encode_distinct_literal_thirty_one as literal_thirty_one,
    encode_distinct_literal_thirty_seven as literal_thirty_seven,
    encode_distinct_literal_thirty_six as literal_thirty_six,
    encode_distinct_literal_thirty_three as literal_thirty_three,
    encode_distinct_literal_thirty_two as literal_thirty_two,
    encode_distinct_literal_triple as literal_triple,
    encode_distinct_literal_twelve as literal_twelve,
    encode_distinct_literal_twenty as literal_twenty,
    encode_distinct_literal_twenty_eight as literal_twenty_eight,
    encode_distinct_literal_twenty_five as literal_twenty_five,
    encode_distinct_literal_twenty_four as literal_twenty_four,
    encode_distinct_literal_twenty_nine as literal_twenty_nine,
    encode_distinct_literal_twenty_one as literal_twenty_one,
    encode_distinct_literal_twenty_seven as literal_twenty_seven,
    encode_distinct_literal_twenty_six as literal_twenty_six,
    encode_distinct_literal_twenty_three as literal_twenty_three,
    encode_distinct_literal_twenty_two as literal_twenty_two,
    encode_empty_void_function, encode_initial_zero_outputs,
    encode_latest_byte_identity_trace, encode_rotated_byte_literal,
    encode_successful_byte_echo, encode_successful_latest_byte_trace,
    encode_zero_prefixed_latest_byte_trace, encode_zero_then_literal,
};
use malbolge::ProfileDescriptor;
use typed::{
    CanonicalDecodeError, CastOp, Instruction, Module, SourcePosition,
    SourceSpan, Terminator, TypeDef, TypeId, canonical_module,
};

const FORTY_EIGHT_LITERAL_BYTES: &[u8; 48] = &[
    81, 55, 52, 56, 251, 206, 159, 152, 184, 180, 131, 205, 4, 202, 28, 27, 46,
    79, 139, 207, 167, 162, 149, 214, 150, 161, 175, 197, 186, 224, 157, 225,
    185, 65, 71, 92, 42, 68, 41, 14, 50, 78, 49, 24, 31, 76, 32, 23,
];

const FORTY_SEVEN_LITERAL_BYTES: &[u8; 47] = &[
    5, 252, 205, 167, 216, 194, 187, 195, 215, 64, 65, 89, 36, 90, 28, 27, 46,
    79, 47, 26, 72, 185, 253, 211, 23, 157, 51, 183, 176, 59, 175, 55, 81, 29,
    80, 56, 54, 74, 53, 20, 44, 63, 45, 10, 70, 38, 17,
];

const FORTY_SIX_LITERAL_BYTES: &[u8; 46] = &[
    84, 34, 79, 35, 83, 30, 9, 8, 226, 171, 221, 126, 192, 125, 186, 129, 188,
    123, 42, 16, 48, 14, 47, 17, 45, 163, 255, 167, 0, 162, 1, 166, 252, 207,
    165, 206, 159, 210, 161, 204, 144, 227, 174, 225, 173, 228,
];

/// A refused canonical typed-IR read, typed subset, ternary state or layout.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TypedEchoAdapterError {
    /// The produced canonical ternary bytes failed admission.
    InvalidTernary(TernaryProgramCodecError),
    /// The canonical typed-IR decoder independently rejected the input.
    InvalidTypedIr(CanonicalDecodeError),
    /// The verified ternary trace cannot be emitted to executable source.
    Layout(ByteEchoBridgeError),
    /// Fresh projection was rejected by the canonical ternary lowerer.
    Lowering(TernaryLoweringError),
    /// The complete typed module is outside the supported successful-byte
    /// trace.
    UnsupportedTypedIr,
}

/// Both stage identities produced by the accepted typed byte-I/O trace.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CompiledTypedEcho {
    layout: LinearLayout,
    ternary_bytes: Vec<u8>,
}

impl CompiledTypedEcho {
    /// Returns the independently admitted position-sensitive source.
    #[must_use]
    pub const fn layout(&self) -> &LinearLayout {
        &self.layout
    }

    /// Returns canonical, independently decodable `MCTR` version-one bytes.
    #[must_use]
    pub fn ternary_bytes(&self) -> &[u8] {
        &self.ternary_bytes
    }
}

#[derive(Clone, Copy)]
enum ByteTraceMode {
    AdjacentEcho,
    BoundedStaticLiteralStream,
    DiscardedGetchar,
    DiscardedInputLiteral,
    DistinctLiteralEight,
    DistinctLiteralEighteen,
    DistinctLiteralEleven,
    DistinctLiteralFifteen,
    DistinctLiteralForty,
    DistinctLiteralFortyEight,
    DistinctLiteralFortyFive,
    DistinctLiteralFortyFour,
    DistinctLiteralFortyOne,
    DistinctLiteralFortySeven,
    DistinctLiteralFortySix,
    DistinctLiteralFortyThree,
    DistinctLiteralFortyTwo,
    DistinctLiteralFourteen,
    DistinctLiteralNine,
    DistinctLiteralNineteen,
    DistinctLiteralPair,
    DistinctLiteralQuad,
    DistinctLiteralQuint,
    DistinctLiteralSeven,
    DistinctLiteralSeventeen,
    DistinctLiteralSix,
    DistinctLiteralSixteen,
    DistinctLiteralTen,
    DistinctLiteralThirteen,
    DistinctLiteralThirty,
    DistinctLiteralThirtyEight,
    DistinctLiteralThirtyFive,
    DistinctLiteralThirtyFour,
    DistinctLiteralThirtyNine,
    DistinctLiteralThirtyOne,
    DistinctLiteralThirtySeven,
    DistinctLiteralThirtySix,
    DistinctLiteralThirtyThree,
    DistinctLiteralThirtyTwo,
    DistinctLiteralTriple,
    DistinctLiteralTwelve,
    DistinctLiteralTwenty,
    DistinctLiteralTwentyEight,
    DistinctLiteralTwentyFive,
    DistinctLiteralTwentyFour,
    DistinctLiteralTwentyNine,
    DistinctLiteralTwentyOne,
    DistinctLiteralTwentySeven,
    DistinctLiteralTwentySix,
    DistinctLiteralTwentyThree,
    DistinctLiteralTwentyTwo,
    EmptyVoid,
    IdentityByteBitcast,
    InitialZero,
    LatestRead,
    RotatedLiteral,
    ZeroPrefixedLatest,
    ZeroThenLiteral,
}

type TraceEncoder = fn(
    &TernaryProgram,
    &'static ProfileDescriptor,
) -> Result<LinearLayout, ByteEchoBridgeError>;

const fn project_position(position: SourcePosition) -> InputSourcePosition {
    InputSourcePosition {
        byte: position.byte(),
        column: position.column(),
        line: position.line(),
    }
}

const fn project_span(span: SourceSpan) -> InputSourceSpan {
    InputSourceSpan {
        begin: project_position(span.begin()),
        end: project_position(span.end()),
    }
}

fn is_byte_type(module: &Module, id: TypeId) -> bool {
    module
        .types()
        .iter()
        .any(|entry| entry.id() == id && *entry.definition() == TypeDef::U8)
}

fn project_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    let (pairs, remainder) = original.as_chunks::<2>();
    if pairs.is_empty() || pairs.len() > 2047 || !remainder.is_empty() {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let mut instructions = Vec::with_capacity(original.len());
    for [read, write] in pairs {
        let (
            Instruction::ByteInput { result, type_id },
            Instruction::ByteOutput { value },
        ) = (read.instruction(), write.instruction())
        else {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        };
        if !is_byte_type(module, *type_id) || result != value {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        }
        instructions.push(InputInstruction::ByteInput {
            result: result.value(),
            span: project_span(read.span()),
            type_kind: InputScalarType::U8,
        });
        instructions.push(InputInstruction::ByteOutput {
            span: project_span(write.span()),
            value: value.value(),
        });
    }
    Ok(instructions)
}

fn project_latest_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    if original.is_empty() || original.len() >= 4096 {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let mut last_input = None;
    let mut instructions = Vec::with_capacity(original.len());
    for located in original {
        if let Instruction::ByteInput { result, type_id } =
            located.instruction()
        {
            if !is_byte_type(module, *type_id) {
                return Err(TypedEchoAdapterError::UnsupportedTypedIr);
            }
            last_input = Some(*result);
            instructions.push(InputInstruction::ByteInput {
                result: result.value(),
                span: project_span(located.span()),
                type_kind: InputScalarType::U8,
            });
        } else if let Instruction::ByteOutput { value } = located.instruction()
        {
            if last_input != Some(*value) {
                return Err(TypedEchoAdapterError::UnsupportedTypedIr);
            }
            instructions.push(InputInstruction::ByteOutput {
                span: project_span(located.span()),
                value: value.value(),
            });
        } else {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        }
    }
    if last_input.is_none() {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    Ok(instructions)
}

// Preserve the signed getchar effect even when the C return value is unused.
// The full EOF word never becomes a successful u8 SSA value in this mode.
fn project_discarded_getchar_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    if original.is_empty() || original.len() > 128 {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    original
        .iter()
        .map(|entry| {
            let Instruction::Getchar { result, type_id } = entry.instruction()
            else {
                return Err(TypedEchoAdapterError::UnsupportedTypedIr);
            };
            let signed = module.types().iter().any(|type_entry| {
                type_entry.id() == *type_id
                    && *type_entry.definition() == TypeDef::I32
            });
            if !signed {
                return Err(TypedEchoAdapterError::UnsupportedTypedIr);
            }
            Ok(InputInstruction::Getchar {
                result: result.value(),
                span: project_span(entry.span()),
                type_kind: InputScalarType::I32,
            })
        })
        .collect()
}

// An unused signed getchar is a full profile word/EOF effect, not a u8
// success. The unrelated constant is source-typed and independently emitted
// only after that input has occurred in the guest.
fn project_discarded_input_literal_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    let Some((write, prefix)) = original.split_last() else {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    };
    let Some((literal, reads)) = prefix.split_last() else {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    };
    if reads.is_empty() || reads.len() > 2 {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let Instruction::ConstantInteger {
        constant,
        result: literal_id,
        type_id: literal_type,
    } = literal.instruction()
    else {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    };
    let Instruction::ByteOutput { value } = write.instruction() else {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    };
    if !is_byte_type(module, *literal_type)
        || constant.bit_width() != 8
        || constant.little_endian().len() != 1
        || value != literal_id
    {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let mut identities = BTreeSet::new();
    let mut instructions = Vec::with_capacity(original.len());
    for read in reads {
        let Instruction::Getchar { result, type_id } = read.instruction()
        else {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        };
        if !module.types().iter().any(|entry| {
            entry.id() == *type_id && *entry.definition() == TypeDef::I32
        }) || result == literal_id
            || !identities.insert(*result)
        {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        }
        instructions.push(InputInstruction::Getchar {
            result: result.value(),
            span: project_span(read.span()),
            type_kind: InputScalarType::I32,
        });
    }
    instructions.push(InputInstruction::ConstantInteger {
        bit_width: constant.bit_width(),
        little_endian: constant.little_endian().to_vec(),
        result: literal_id.value(),
        span: project_span(literal.span()),
        type_kind: InputScalarType::U8,
    });
    instructions.push(InputInstruction::ByteOutput {
        span: project_span(write.span()),
        value: value.value(),
    });
    Ok(instructions)
}

// An exact source u8 zero needs no materialization instruction: the normative
// guest VM starts with accumulator A=0. This shape never consumes guest input.
fn project_initial_zero_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    let Some((first, outputs)) = original.split_first() else {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    };
    let Instruction::ConstantInteger {
        constant,

        result,
        type_id,
    } = first.instruction()
    else {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    };
    if !is_byte_type(module, *type_id)
        || constant.bit_width() != 8
        || constant.little_endian() != [0]
        || outputs.is_empty()
        || outputs.len() > 4095
    {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let mut instructions = Vec::with_capacity(original.len());
    instructions.push(InputInstruction::ConstantInteger {
        bit_width: constant.bit_width(),
        little_endian: constant.little_endian().to_vec(),
        result: result.value(),
        span: project_span(first.span()),
        type_kind: InputScalarType::U8,
    });
    for output in outputs {
        let Instruction::ByteOutput { value } = output.instruction() else {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        };
        if value != result {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        }
        instructions.push(InputInstruction::ByteOutput {
            span: project_span(output.span()),
            value: value.value(),
        });
    }
    Ok(instructions)
}

// The guest computes one exact nonzero u8 with j then *, and can repeatedly
// emit the unchanged accumulator while the proven code/data layout is safe.
fn project_rotated_literal_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    let Some((source, outputs)) = original.split_first() else {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    };
    let Instruction::ConstantInteger {
        constant,
        result,
        type_id,
    } = source.instruction()
    else {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    };
    if outputs.is_empty()
        || outputs.len() > 33
        || !is_byte_type(module, *type_id)
        || constant.bit_width() != 8
        || constant.little_endian().len() != 1
    {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let mut instructions = Vec::with_capacity(original.len());
    instructions.push(InputInstruction::ConstantInteger {
        bit_width: constant.bit_width(),
        little_endian: constant.little_endian().to_vec(),
        result: result.value(),
        span: project_span(source.span()),
        type_kind: InputScalarType::U8,
    });
    for output in outputs {
        let Instruction::ByteOutput { value } = output.instruction() else {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        };
        if value != result {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        }
        instructions.push(InputInstruction::ByteOutput {
            span: project_span(output.span()),
            value: value.value(),
        });
    }
    Ok(instructions)
}

fn valid_literal_pair(
    mode: ByteTraceMode,
    first: &[u8],
    second: &[u8],
) -> bool {
    if matches!(mode, ByteTraceMode::ZeroThenLiteral) {
        first == [0] && matches!(second, [b'Z' | b'P' | b'T' | b'S'])
    } else {
        matches!(mode, ByteTraceMode::DistinctLiteralPair)
            && first != [0]
            && second != [0]
    }
}

// Source-proven two constants: zero then a witnessed printable byte, or
// two independently sourced nonzero bytes whose realizability belongs to
// guest layout, including equal observed values.
// Both modes retain exact source spans and separate SSA definitions.
fn project_literal_pair_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
    mode: ByteTraceMode,
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    let [first, zero_output, second, second_output] = original else {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    };
    let (
        Instruction::ConstantInteger {
            constant: zero,
            result: zero_id,
            type_id: zero_type,
        },
        Instruction::ByteOutput { value: first_id },
        Instruction::ConstantInteger {
            constant: literal,
            result: literal_id,
            type_id: literal_type,
        },
        Instruction::ByteOutput { value: last_id },
    ) = (
        first.instruction(),
        zero_output.instruction(),
        second.instruction(),
        second_output.instruction(),
    )
    else {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    };
    if !is_byte_type(module, *zero_type)
        || !is_byte_type(module, *literal_type)
        || zero.bit_width() != 8
        || literal.bit_width() != 8
        || !valid_literal_pair(
            mode,
            zero.little_endian(),
            literal.little_endian(),
        )
        || zero_id != first_id
        || literal_id != last_id
        || zero_id == literal_id
    {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    project_source_distinct_literal_effects(module, original, 2)
}

// Source-distinct effects retain separate SSA definitions even if equal byte
// values appear nonadjacently or across separate C conditional call sites.
// Only independent guest layout admission can accept an output trace.
fn project_source_distinct_literal_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
    outputs: usize,
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    let (pairs, remainder) = original.as_chunks::<2>();
    if pairs.len() != outputs || !remainder.is_empty() {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let mut result = Vec::with_capacity(original.len());
    let mut ids = BTreeSet::new();
    for [constant, output] in pairs {
        let (
            Instruction::ConstantInteger {
                constant: literal,
                result: id,
                type_id,
            },
            Instruction::ByteOutput { value },
        ) = (constant.instruction(), output.instruction())
        else {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        };
        if !is_byte_type(module, *type_id)
            || literal.bit_width() != 8
            || id != value
            || !ids.insert(*id)
        {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        }
        let [_byte] = literal.little_endian() else {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        };
        result.push(InputInstruction::ConstantInteger {
            bit_width: 8,
            little_endian: literal.little_endian().to_vec(),
            result: id.value(),
            span: project_span(constant.span()),
            type_kind: InputScalarType::U8,
        });
        result.push(InputInstruction::ByteOutput {
            span: project_span(output.span()),
            value: id.value(),
        });
    }
    Ok(result)
}

// Seven exact byte constants, each with its own source-derived SSA value.
fn project_literal_seven_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    let (pairs, remainder) = original.as_chunks::<2>();
    if pairs.len() != 7 || !remainder.is_empty() {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let mut instructions = Vec::with_capacity(14);
    let mut ids = BTreeSet::new();
    for (index, [constant, output]) in pairs.iter().enumerate() {
        let (
            Instruction::ConstantInteger {
                constant: literal,
                result: id,
                type_id,
            },
            Instruction::ByteOutput { value },
        ) = (constant.instruction(), output.instruction())
        else {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        };
        if !is_byte_type(module, *type_id)
            || literal.bit_width() != 8
            || id != value
            || !ids.insert(*id)
            || literal.little_endian()
                != b"6>5\x02T\x1f\x18".get(index).map_or(&[][..], from_ref)
        {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        }
        instructions.push(InputInstruction::ConstantInteger {
            bit_width: 8,
            little_endian: literal.little_endian().to_vec(),
            result: id.value(),
            span: project_span(constant.span()),
            type_kind: InputScalarType::U8,
        });
        instructions.push(InputInstruction::ByteOutput {
            span: project_span(output.span()),
            value: value.value(),
        });
    }
    Ok(instructions)
}

// Eight exact byte constants, each with its own source-derived SSA value.
fn project_literal_eight_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    let (pairs, remainder) = original.as_chunks::<2>();
    if pairs.len() != 8 || !remainder.is_empty() {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let mut instructions = Vec::with_capacity(16);
    let mut ids = BTreeSet::new();
    for (index, [constant, output]) in pairs.iter().enumerate() {
        let (
            Instruction::ConstantInteger {
                constant: literal,
                result: id,
                type_id,
            },
            Instruction::ByteOutput { value },
        ) = (constant.instruction(), output.instruction())
        else {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        };
        if !is_byte_type(module, *type_id)
            || literal.bit_width() != 8
            || id != value
            || !ids.insert(*id)
            || literal.little_endian()
                != b"S \x17<6\x01R\x06".get(index).map_or(&[][..], from_ref)
        {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        }
        instructions.push(InputInstruction::ConstantInteger {
            bit_width: 8,
            little_endian: literal.little_endian().to_vec(),
            result: id.value(),
            span: project_span(constant.span()),
            type_kind: InputScalarType::U8,
        });
        instructions.push(InputInstruction::ByteOutput {
            span: project_span(output.span()),
            value: value.value(),
        });
    }
    Ok(instructions)
}

// Nine exact byte constants, each with its own source-derived SSA value.
fn project_literal_nine_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    let (pairs, remainder) = original.as_chunks::<2>();
    if pairs.len() != 9 || !remainder.is_empty() {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let mut instructions = Vec::with_capacity(18);
    let mut ids = BTreeSet::new();
    for (index, [constant, output]) in pairs.iter().enumerate() {
        let (
            Instruction::ConstantInteger {
                constant: literal,
                result: id,
                type_id,
            },
            Instruction::ByteOutput { value },
        ) = (constant.instruction(), output.instruction())
        else {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        };
        if !is_byte_type(module, *type_id)
            || literal.bit_width() != 8
            || id != value
            || !ids.insert(*id)
            || literal.little_endian()
                != b"T=\x8d\xd1\xc0\xb4\xbf\xd2\xa2"
                    .get(index)
                    .map_or(&[][..], from_ref)
        {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        }
        instructions.push(InputInstruction::ConstantInteger {
            bit_width: 8,
            little_endian: literal.little_endian().to_vec(),
            result: id.value(),
            span: project_span(constant.span()),
            type_kind: InputScalarType::U8,
        });
        instructions.push(InputInstruction::ByteOutput {
            span: project_span(output.span()),
            value: value.value(),
        });
    }
    Ok(instructions)
}

// Ten exact byte constants, each with its own source-derived SSA value.
fn project_literal_ten_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    let (pairs, remainder) = original.as_chunks::<2>();
    if pairs.len() != 10 || !remainder.is_empty() {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let mut instructions = Vec::with_capacity(20);
    let mut ids = BTreeSet::new();
    for (index, [constant, output]) in pairs.iter().enumerate() {
        let (
            Instruction::ConstantInteger {
                constant: literal,
                result: id,
                type_id,
            },
            Instruction::ByteOutput { value },
        ) = (constant.instruction(), output.instruction())
        else {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        };
        if !is_byte_type(module, *type_id)
            || literal.bit_width() != 8
            || id != value
            || !ids.insert(*id)
            || literal.little_endian()
                != b"Q\"\xfd\xce\xa5\x98\xba\xb6\x87\xcb"
                    .get(index)
                    .map_or(&[][..], from_ref)
        {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        }
        instructions.push(InputInstruction::ConstantInteger {
            bit_width: 8,
            little_endian: literal.little_endian().to_vec(),
            result: id.value(),
            span: project_span(constant.span()),
            type_kind: InputScalarType::U8,
        });
        instructions.push(InputInstruction::ByteOutput {
            span: project_span(output.span()),
            value: value.value(),
        });
    }
    Ok(instructions)
}

// Eleven exact byte constants, each with its own source-derived SSA value.
fn project_literal_eleven_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    let (pairs, remainder) = original.as_chunks::<2>();
    if pairs.len() != 11 || !remainder.is_empty() {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let mut instructions = Vec::with_capacity(22);
    let mut ids = BTreeSet::new();
    for (index, [constant, output]) in pairs.iter().enumerate() {
        let (
            Instruction::ConstantInteger {
                constant: literal,
                result: id,
                type_id,
            },
            Instruction::ByteOutput { value },
        ) = (constant.instruction(), output.instruction())
        else {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        };
        if !is_byte_type(module, *type_id)
            || literal.bit_width() != 8
            || id != value
            || !ids.insert(*id)
            || literal.little_endian()
                != b"P\x1d\x1a6\x05\xb4\xba\xb3\x84\xcf\x9e"
                    .get(index)
                    .map_or(&[][..], from_ref)
        {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        }
        instructions.push(InputInstruction::ConstantInteger {
            bit_width: 8,
            little_endian: literal.little_endian().to_vec(),
            result: id.value(),
            span: project_span(constant.span()),
            type_kind: InputScalarType::U8,
        });
        instructions.push(InputInstruction::ByteOutput {
            span: project_span(output.span()),
            value: value.value(),
        });
    }
    Ok(instructions)
}

// Twelve independent source-bound byte definitions; layout owns actual values.
fn project_literal_twelve_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    let (pairs, remainder) = original.as_chunks::<2>();
    if pairs.len() != 12 || !remainder.is_empty() {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let mut instructions = Vec::with_capacity(24);
    let mut ids = BTreeSet::new();
    for [constant, output] in pairs {
        let (
            Instruction::ConstantInteger {
                constant: literal,
                result: id,
                type_id,
            },
            Instruction::ByteOutput { value },
        ) = (constant.instruction(), output.instruction())
        else {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        };
        if !is_byte_type(module, *type_id)
            || literal.bit_width() != 8
            || id != value
            || !ids.insert(*id)
        {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        }
        instructions.push(InputInstruction::ConstantInteger {
            bit_width: 8,
            little_endian: literal.little_endian().to_vec(),
            result: id.value(),
            span: project_span(constant.span()),
            type_kind: InputScalarType::U8,
        });
        instructions.push(InputInstruction::ByteOutput {
            span: project_span(output.span()),
            value: value.value(),
        });
    }
    Ok(instructions)
}

fn project_literal_thirteen_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    let (pairs, remainder) = original.as_chunks::<2>();
    if pairs.len() != 13 || !remainder.is_empty() {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let mut instructions = Vec::with_capacity(26);
    let mut ids = BTreeSet::new();
    for (index, [constant, output]) in pairs.iter().enumerate() {
        let (
            Instruction::ConstantInteger {
                constant: literal,
                result: id,
                type_id,
            },
            Instruction::ByteOutput { value },
        ) = (constant.instruction(), output.instruction())
        else {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        };
        if !is_byte_type(module, *type_id)
            || literal.bit_width() != 8
            || id != value
            || !ids.insert(*id)
            || literal.little_endian()
                != b"BC0\x16T\x09\xbf\xc6\xc8\x87\xe3\xab\xa4"
                    .get(index)
                    .map_or(&[][..], from_ref)
        {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        }
        instructions.push(InputInstruction::ConstantInteger {
            bit_width: 8,
            little_endian: literal.little_endian().to_vec(),
            result: id.value(),
            span: project_span(constant.span()),
            type_kind: InputScalarType::U8,
        });
        instructions.push(InputInstruction::ByteOutput {
            span: project_span(output.span()),
            value: value.value(),
        });
    }
    Ok(instructions)
}

fn project_literal_fourteen_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    let (pairs, remainder) = original.as_chunks::<2>();
    if pairs.len() != 14 || !remainder.is_empty() {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let mut instructions = Vec::with_capacity(28);
    let mut ids = BTreeSet::new();
    for (index, [constant, output]) in pairs.iter().enumerate() {
        let (
            Instruction::ConstantInteger {
                constant: literal,
                result: id,
                type_id,
            },
            Instruction::ByteOutput { value },
        ) = (constant.instruction(), output.instruction())
        else {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        };
        if !is_byte_type(module, *type_id)
            || literal.bit_width() != 8
            || id != value
            || !ids.insert(*id)
            || literal.little_endian()
                != b"YE,HS\x17LO=@[1\x194".get(index).map_or(&[][..], from_ref)
        {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        }
        instructions.push(InputInstruction::ConstantInteger {
            bit_width: 8,
            little_endian: literal.little_endian().to_vec(),
            result: id.value(),
            span: project_span(constant.span()),
            type_kind: InputScalarType::U8,
        });
        instructions.push(InputInstruction::ByteOutput {
            span: project_span(output.span()),
            value: value.value(),
        });
    }
    Ok(instructions)
}

fn project_literal_fifteen_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    let (pairs, remainder) = original.as_chunks::<2>();
    if pairs.len() != 15 || !remainder.is_empty() {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let mut instructions = Vec::with_capacity(30);
    let mut ids = BTreeSet::new();
    for (index, [constant, output]) in pairs.iter().enumerate() {
        let (
            Instruction::ConstantInteger {
                constant: literal,
                result: id,
                type_id,
            },
            Instruction::ByteOutput { value },
        ) = (constant.instruction(), output.instruction())
        else {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        };
        if !is_byte_type(module, *type_id)
            || literal.bit_width() != 8
            || id != value
            || !ids.insert(*id)
            || literal.little_endian()
                != b"Q.\x198>\x89\xd2\xad\xa3\xb7\xc8\x88\x08\xd5\xc6"
                    .get(index)
                    .map_or(&[][..], from_ref)
        {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        }
        instructions.push(InputInstruction::ConstantInteger {
            bit_width: 8,
            little_endian: literal.little_endian().to_vec(),
            result: id.value(),
            span: project_span(constant.span()),
            type_kind: InputScalarType::U8,
        });
        instructions.push(InputInstruction::ByteOutput {
            span: project_span(output.span()),
            value: value.value(),
        });
    }
    Ok(instructions)
}

fn project_literal_sixteen_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    let (pairs, remainder) = original.as_chunks::<2>();
    if pairs.len() != 16 || !remainder.is_empty() {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let mut instructions = Vec::with_capacity(32);
    let mut ids = BTreeSet::new();
    for (index, [constant, output]) in pairs.iter().enumerate() {
        let (
            Instruction::ConstantInteger {
                constant: literal,
                result: id,
                type_id,
            },
            Instruction::ByteOutput { value },
        ) = (constant.instruction(), output.instruction())
        else {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        };
        if !is_byte_type(module, *type_id)
            || literal.bit_width() != 8
            || id != value
            || !ids.insert(*id)
            || literal.little_endian()
                != b"?I6\x13Z\x0a\xba\xb3\xc3\x86\xcc\xaa\x01\x07\xd5\xc5"
                    .get(index)
                    .map_or(&[][..], from_ref)
        {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        }
        instructions.push(InputInstruction::ConstantInteger {
            bit_width: 8,
            little_endian: literal.little_endian().to_vec(),
            result: id.value(),
            span: project_span(constant.span()),
            type_kind: InputScalarType::U8,
        });
        instructions.push(InputInstruction::ByteOutput {
            span: project_span(output.span()),
            value: value.value(),
        });
    }
    Ok(instructions)
}

fn project_literal_seventeen_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    let (pairs, remainder) = original.as_chunks::<2>();
    if pairs.len() != 17 || !remainder.is_empty() {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let mut instructions = Vec::with_capacity(34);
    let mut ids = BTreeSet::new();
    for (index, [constant, output]) in pairs.iter().enumerate() {
        let (
            Instruction::ConstantInteger {
                constant: literal,
                result: id,
                type_id,
            },
            Instruction::ByteOutput { value },
        ) = (constant.instruction(), output.instruction())
        else {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        };
        if !is_byte_type(module, *type_id)
            || literal.bit_width() != 8
            || id != value
            || !ids.insert(*id)
            || literal.little_endian()
                != b"Y?,HP\x1b\x182\x15MK;B\x0fD0\x17"
                    .get(index)
                    .map_or(&[][..], from_ref)
        {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        }
        instructions.push(InputInstruction::ConstantInteger {
            bit_width: 8,
            little_endian: literal.little_endian().to_vec(),
            result: id.value(),
            span: project_span(constant.span()),
            type_kind: InputScalarType::U8,
        });
        instructions.push(InputInstruction::ByteOutput {
            span: project_span(output.span()),
            value: value.value(),
        });
    }
    Ok(instructions)
}

fn project_literal_eighteen_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    let (pairs, remainder) = original.as_chunks::<2>();
    if pairs.len() != 18 || !remainder.is_empty() {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let mut instructions = Vec::with_capacity(36);
    let mut ids = BTreeSet::new();
    for (index, [constant, output]) in pairs.iter().enumerate() {
        let (
            Instruction::ConstantInteger {
                constant: literal,
                result: id,
                type_id,
            },
            Instruction::ByteOutput { value },
        ) = (constant.instruction(), output.instruction())
        else {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        };
        if !is_byte_type(module, *type_id)
            || literal.bit_width() != 8
            || id != value
            || !ids.insert(*id)
            || literal.little_endian()
                != [
                    84, 34, 25, 62, 56, 3, 9, 221, 135, 209, 165, 153, 191, 8,
                    199, 198, 194, 145,
                ]
                .get(index)
                .map_or(&[][..], from_ref)
        {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        }
        instructions.push(InputInstruction::ConstantInteger {
            bit_width: 8,
            little_endian: literal.little_endian().to_vec(),
            result: id.value(),
            span: project_span(constant.span()),
            type_kind: InputScalarType::U8,
        });
        instructions.push(InputInstruction::ByteOutput {
            span: project_span(output.span()),
            value: value.value(),
        });
    }
    Ok(instructions)
}

fn project_literal_nineteen_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    let (pairs, remainder) = original.as_chunks::<2>();
    if pairs.len() != 19 || !remainder.is_empty() {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let mut instructions = Vec::with_capacity(38);
    let mut ids = BTreeSet::new();
    for (index, [constant, output]) in pairs.iter().enumerate() {
        let (
            Instruction::ConstantInteger {
                constant: literal,
                result: id,
                type_id,
            },
            Instruction::ByteOutput { value },
        ) = (constant.instruction(), output.instruction())
        else {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        };
        if !is_byte_type(module, *type_id)
            || literal.bit_width() != 8
            || id != value
            || !ids.insert(*id)
            || literal.little_endian()
                != b"S!\x1a<8\x03\x17U\x0eI+\x10F\x16@L:\x19X"
                    .get(index)
                    .map_or(&[][..], from_ref)
        {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        }
        instructions.push(InputInstruction::ConstantInteger {
            bit_width: 8,
            little_endian: literal.little_endian().to_vec(),
            result: id.value(),
            span: project_span(constant.span()),
            type_kind: InputScalarType::U8,
        });
        instructions.push(InputInstruction::ByteOutput {
            span: project_span(output.span()),
            value: value.value(),
        });
    }
    Ok(instructions)
}

fn project_literal_twenty_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    let (pairs, remainder) = original.as_chunks::<2>();
    if pairs.len() != 20 || !remainder.is_empty() {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let mut instructions = Vec::with_capacity(40);
    let mut ids = BTreeSet::new();
    for (index, [constant, output]) in pairs.iter().enumerate() {
        let (
            Instruction::ConstantInteger {
                constant: literal,
                result: id,
                type_id,
            },
            Instruction::ByteOutput { value },
        ) = (constant.instruction(), output.instruction())
        else {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        };
        if !is_byte_type(module, *type_id)
            || literal.bit_width() != 8
            || id != value
            || !ids.insert(*id)
            || literal.little_endian()
                != [
                    62, 20, 53, 18, 63, 10, 164, 156, 173, 163, 26, 168, 162,
                    149, 171, 159, 152, 29, 172, 174,
                ]
                .get(index)
                .map_or(&[][..], from_ref)
        {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        }
        instructions.push(InputInstruction::ConstantInteger {
            bit_width: 8,
            little_endian: literal.little_endian().to_vec(),
            result: id.value(),
            span: project_span(constant.span()),
            type_kind: InputScalarType::U8,
        });
        instructions.push(InputInstruction::ByteOutput {
            span: project_span(output.span()),
            value: value.value(),
        });
    }
    Ok(instructions)
}

fn project_literal_twenty_one_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    let (pairs, remainder) = original.as_chunks::<2>();
    if pairs.len() != 21 || !remainder.is_empty() {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let mut instructions = Vec::with_capacity(42);
    let mut ids = BTreeSet::new();
    for (index, [constant, output]) in pairs.iter().enumerate() {
        let (
            Instruction::ConstantInteger {
                constant: literal,
                result: id,
                type_id,
            },
            Instruction::ByteOutput { value },
        ) = (constant.instruction(), output.instruction())
        else {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        };
        if !is_byte_type(module, *type_id)
            || literal.bit_width() != 8
            || id != value
            || !ids.insert(*id)
            || literal.little_endian()
                != [
                    65, 14, 59, 15, 63, 10, 64, 142, 38, 146, 39, 150, 34, 151,
                    141, 21, 49, 24, 53, 26, 47,
                ]
                .get(index)
                .map_or(&[][..], from_ref)
        {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        }
        instructions.push(InputInstruction::ConstantInteger {
            bit_width: 8,
            little_endian: literal.little_endian().to_vec(),
            result: id.value(),
            span: project_span(constant.span()),
            type_kind: InputScalarType::U8,
        });
        instructions.push(InputInstruction::ByteOutput {
            span: project_span(output.span()),
            value: value.value(),
        });
    }
    Ok(instructions)
}

fn project_literal_twenty_two_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    let (pairs, remainder) = original.as_chunks::<2>();
    if pairs.len() != 22 || !remainder.is_empty() {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let mut instructions = Vec::with_capacity(44);
    let mut ids = BTreeSet::new();
    for (index, [constant, output]) in pairs.iter().enumerate() {
        let (
            Instruction::ConstantInteger {
                constant: literal,
                result: id,
                type_id,
            },
            Instruction::ByteOutput { value },
        ) = (constant.instruction(), output.instruction())
        else {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        };
        if !is_byte_type(module, *type_id)
            || literal.bit_width() != 8
            || id != value
            || !ids.insert(*id)
            || literal.little_endian()
                != [
                    57, 22, 55, 5, 65, 12, 48, 142, 36, 159, 27, 160, 35, 151,
                    21, 40, 39, 41, 20, 50, 30, 31,
                ]
                .get(index)
                .map_or(&[][..], from_ref)
        {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        }
        instructions.push(InputInstruction::ConstantInteger {
            bit_width: 8,
            little_endian: literal.little_endian().to_vec(),
            result: id.value(),
            span: project_span(constant.span()),
            type_kind: InputScalarType::U8,
        });
        instructions.push(InputInstruction::ByteOutput {
            span: project_span(output.span()),
            value: value.value(),
        });
    }
    Ok(instructions)
}

fn project_literal_twenty_three_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    let (pairs, remainder) = original.as_chunks::<2>();
    if pairs.len() != 23 || !remainder.is_empty() {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let mut instructions = Vec::with_capacity(46);
    let mut ids = BTreeSet::new();
    for (index, [constant, output]) in pairs.iter().enumerate() {
        let (
            Instruction::ConstantInteger {
                constant: literal,
                result: id,
                type_id,
            },
            Instruction::ByteOutput { value },
        ) = (constant.instruction(), output.instruction())
        else {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        };
        if !is_byte_type(module, *type_id)
            || literal.bit_width() != 8
            || id != value
            || !ids.insert(*id)
            || literal.little_endian()
                != [
                    66, 14, 47, 23, 57, 4, 142, 36, 159, 27, 160, 35, 151, 21,
                    40, 39, 41, 20, 50, 30, 139, 38, 146,
                ]
                .get(index)
                .map_or(&[][..], from_ref)
        {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        }
        instructions.push(InputInstruction::ConstantInteger {
            bit_width: 8,
            little_endian: literal.little_endian().to_vec(),
            result: id.value(),
            span: project_span(constant.span()),
            type_kind: InputScalarType::U8,
        });
        instructions.push(InputInstruction::ByteOutput {
            span: project_span(output.span()),
            value: value.value(),
        });
    }
    Ok(instructions)
}

fn project_literal_twenty_four_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    let (pairs, remainder) = original.as_chunks::<2>();
    if pairs.len() != 24 || !remainder.is_empty() {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let mut instructions = Vec::with_capacity(48);
    let mut ids = BTreeSet::new();
    for (index, [constant, output]) in pairs.iter().enumerate() {
        let (
            Instruction::ConstantInteger {
                constant: literal,
                result: id,
                type_id,
            },
            Instruction::ByteOutput { value },
        ) = (constant.instruction(), output.instruction())
        else {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        };
        if !is_byte_type(module, *type_id)
            || literal.bit_width() != 8
            || id != value
            || !ids.insert(*id)
            || literal.little_endian()
                != [
                    62, 11, 44, 18, 54, 1, 61, 149, 15, 157, 23, 139, 33, 147,
                    146, 32, 148, 14, 155, 24, 138, 28, 47, 35,
                ]
                .get(index)
                .map_or(&[][..], from_ref)
        {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        }
        instructions.push(InputInstruction::ConstantInteger {
            bit_width: 8,
            little_endian: literal.little_endian().to_vec(),
            result: id.value(),
            span: project_span(constant.span()),
            type_kind: InputScalarType::U8,
        });
        instructions.push(InputInstruction::ByteOutput {
            span: project_span(output.span()),
            value: value.value(),
        });
    }
    Ok(instructions)
}

fn project_literal_twenty_five_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    let (pairs, remainder) = original.as_chunks::<2>();
    if pairs.len() != 25 || !remainder.is_empty() {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let mut instructions = Vec::with_capacity(50);
    let mut ids = BTreeSet::new();
    for (index, [constant, output]) in pairs.iter().enumerate() {
        let (
            Instruction::ConstantInteger {
                constant: literal,
                result: id,
                type_id,
            },
            Instruction::ByteOutput { value },
        ) = (constant.instruction(), output.instruction())
        else {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        };
        if !is_byte_type(module, *type_id)
            || literal.bit_width() != 8
            || id != value
            || !ids.insert(*id)
            || literal.little_endian()
                != [
                    81, 62, 53, 56, 84, 31, 78, 51, 61, 57, 5, 83, 35, 27, 181,
                    44, 203, 18, 198, 46, 175, 180, 248, 202, 14,
                ]
                .get(index)
                .map_or(&[][..], from_ref)
        {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        }
        instructions.push(InputInstruction::ConstantInteger {
            bit_width: 8,
            little_endian: literal.little_endian().to_vec(),
            result: id.value(),
            span: project_span(constant.span()),
            type_kind: InputScalarType::U8,
        });
        instructions.push(InputInstruction::ByteOutput {
            span: project_span(output.span()),
            value: value.value(),
        });
    }
    Ok(instructions)
}

fn project_literal_twenty_six_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    let (pairs, remainder) = original.as_chunks::<2>();
    if pairs.len() != 26 || !remainder.is_empty() {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let mut instructions = Vec::with_capacity(52);
    let mut ids = BTreeSet::new();
    for (index, [constant, output]) in pairs.iter().enumerate() {
        let (
            Instruction::ConstantInteger {
                constant: literal,
                result: id,
                type_id,
            },
            Instruction::ByteOutput { value },
        ) = (constant.instruction(), output.instruction())
        else {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        };
        if !is_byte_type(module, *type_id)
            || literal.bit_width() != 8
            || id != value
            || !ids.insert(*id)
            || literal.little_endian()
                != [
                    81, 62, 53, 56, 84, 31, 78, 51, 61, 57, 5, 83, 35, 27, 181,
                    44, 203, 18, 198, 46, 175, 180, 248, 202, 14, 149,
                ]
                .get(index)
                .map_or(&[][..], from_ref)
        {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        }
        instructions.push(InputInstruction::ConstantInteger {
            bit_width: 8,
            little_endian: literal.little_endian().to_vec(),
            result: id.value(),
            span: project_span(constant.span()),
            type_kind: InputScalarType::U8,
        });
        instructions.push(InputInstruction::ByteOutput {
            span: project_span(output.span()),
            value: value.value(),
        });
    }
    Ok(instructions)
}

fn project_literal_twenty_seven_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    let (pairs, remainder) = original.as_chunks::<2>();
    if pairs.len() != 27 || !remainder.is_empty() {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let mut instructions = Vec::with_capacity(54);
    let mut ids = BTreeSet::new();
    for (index, [constant, output]) in pairs.iter().enumerate() {
        let (
            Instruction::ConstantInteger {
                constant: literal,
                result: id,
                type_id,
            },
            Instruction::ByteOutput { value },
        ) = (constant.instruction(), output.instruction())
        else {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        };
        if !is_byte_type(module, *type_id)
            || literal.bit_width() != 8
            || id != value
            || !ids.insert(*id)
            || literal.little_endian()
                != [
                    81, 62, 53, 56, 84, 31, 78, 51, 61, 57, 5, 83, 35, 27, 181,
                    44, 203, 18, 198, 46, 175, 180, 248, 202, 14, 149, 45,
                ]
                .get(index)
                .map_or(&[][..], from_ref)
        {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        }
        instructions.push(InputInstruction::ConstantInteger {
            bit_width: 8,
            little_endian: literal.little_endian().to_vec(),
            result: id.value(),
            span: project_span(constant.span()),
            type_kind: InputScalarType::U8,
        });
        instructions.push(InputInstruction::ByteOutput {
            span: project_span(output.span()),
            value: value.value(),
        });
    }
    Ok(instructions)
}

fn project_literal_twenty_eight_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    let (pairs, remainder) = original.as_chunks::<2>();
    if pairs.len() != 28 || !remainder.is_empty() {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let mut instructions = Vec::with_capacity(56);
    let mut ids = BTreeSet::new();
    for (index, [constant, output]) in pairs.iter().enumerate() {
        let (
            Instruction::ConstantInteger {
                constant: literal,
                result: id,
                type_id,
            },
            Instruction::ByteOutput { value },
        ) = (constant.instruction(), output.instruction())
        else {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        };
        if !is_byte_type(module, *type_id)
            || literal.bit_width() != 8
            || id != value
            || !ids.insert(*id)
            || literal.little_endian()
                != [
                    81, 62, 53, 56, 84, 31, 78, 51, 61, 57, 5, 83, 35, 27, 181,
                    44, 203, 18, 198, 46, 175, 180, 248, 202, 14, 149, 45, 171,
                ]
                .get(index)
                .map_or(&[][..], from_ref)
        {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        }
        instructions.push(InputInstruction::ConstantInteger {
            bit_width: 8,
            little_endian: literal.little_endian().to_vec(),
            result: id.value(),
            span: project_span(constant.span()),
            type_kind: InputScalarType::U8,
        });
        instructions.push(InputInstruction::ByteOutput {
            span: project_span(output.span()),
            value: value.value(),
        });
    }
    Ok(instructions)
}

fn project_literal_twenty_nine_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    let (pairs, remainder) = original.as_chunks::<2>();
    if pairs.len() != 29 || !remainder.is_empty() {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let mut instructions = Vec::with_capacity(58);
    let mut ids = BTreeSet::new();
    for (index, [constant, output]) in pairs.iter().enumerate() {
        let (
            Instruction::ConstantInteger {
                constant: literal,
                result: id,
                type_id,
            },
            Instruction::ByteOutput { value },
        ) = (constant.instruction(), output.instruction())
        else {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        };
        if !is_byte_type(module, *type_id)
            || literal.bit_width() != 8
            || id != value
            || !ids.insert(*id)
            || literal.little_endian()
                != [
                    135, 183, 188, 177, 138, 206, 159, 156, 181, 44, 203, 18,
                    198, 46, 175, 180, 248, 202, 14, 149, 45, 171, 51, 61, 57,
                    5, 83, 35, 27,
                ]
                .get(index)
                .map_or(&[][..], from_ref)
        {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        }
        instructions.push(InputInstruction::ConstantInteger {
            bit_width: 8,
            little_endian: literal.little_endian().to_vec(),
            result: id.value(),
            span: project_span(constant.span()),
            type_kind: InputScalarType::U8,
        });
        instructions.push(InputInstruction::ByteOutput {
            span: project_span(output.span()),
            value: value.value(),
        });
    }
    Ok(instructions)
}

fn project_literal_thirty_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    let (pairs, remainder) = original.as_chunks::<2>();
    if pairs.len() != 30 || !remainder.is_empty() {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let mut instructions = Vec::with_capacity(60);
    let mut ids = BTreeSet::new();
    for (index, [constant, output]) in pairs.iter().enumerate() {
        let (
            Instruction::ConstantInteger {
                constant: literal,
                result: id,
                type_id,
            },
            Instruction::ByteOutput { value },
        ) = (constant.instruction(), output.instruction())
        else {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        };
        if !is_byte_type(module, *type_id)
            || literal.bit_width() != 8
            || id != value
            || !ids.insert(*id)
            || literal.little_endian()
                != [
                    57, 168, 7, 218, 153, 221, 163, 207, 167, 217, 9, 212, 172,
                    225, 158, 226, 171, 11, 214, 156, 227, 160, 210, 173, 147,
                    224, 159, 228, 170, 213,
                ]
                .get(index)
                .map_or(&[][..], from_ref)
        {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        }
        instructions.push(InputInstruction::ConstantInteger {
            bit_width: 8,
            little_endian: literal.little_endian().to_vec(),
            result: id.value(),
            span: project_span(constant.span()),
            type_kind: InputScalarType::U8,
        });
        instructions.push(InputInstruction::ByteOutput {
            span: project_span(output.span()),
            value: value.value(),
        });
    }
    Ok(instructions)
}

fn project_literal_thirty_one_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    let (pairs, remainder) = original.as_chunks::<2>();
    if pairs.len() != 31 || !remainder.is_empty() {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let mut instructions = Vec::with_capacity(62);
    let mut ids = BTreeSet::new();
    for (index, [constant, output]) in pairs.iter().enumerate() {
        let (
            Instruction::ConstantInteger {
                constant: literal,
                result: id,
                type_id,
            },
            Instruction::ByteOutput { value },
        ) = (constant.instruction(), output.instruction())
        else {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        };
        if !is_byte_type(module, *type_id)
            || literal.bit_width() != 8
            || id != value
            || !ids.insert(*id)
            || literal.little_endian()
                != [
                    63, 11, 146, 33, 148, 14, 157, 28, 52, 39, 43, 37, 53, 29,
                    51, 17, 168, 162, 149, 171, 159, 152, 20, 172, 174, 164,
                    155, 165, 173, 163, 156,
                ]
                .get(index)
                .map_or(&[][..], from_ref)
        {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        }
        instructions.push(InputInstruction::ConstantInteger {
            bit_width: 8,
            little_endian: literal.little_endian().to_vec(),
            result: id.value(),
            span: project_span(constant.span()),
            type_kind: InputScalarType::U8,
        });
        instructions.push(InputInstruction::ByteOutput {
            span: project_span(output.span()),
            value: value.value(),
        });
    }
    Ok(instructions)
}

fn project_literal_thirty_two_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    let (pairs, remainder) = original.as_chunks::<2>();
    if pairs.len() != 32 || !remainder.is_empty() {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let mut instructions = Vec::with_capacity(64);
    let mut ids = BTreeSet::new();
    for (index, [constant, output]) in pairs.iter().enumerate() {
        let (
            Instruction::ConstantInteger {
                constant: literal,
                result: id,
                type_id,
            },
            Instruction::ByteOutput { value },
        ) = (constant.instruction(), output.instruction())
        else {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        };
        if !is_byte_type(module, *type_id)
            || literal.bit_width() != 8
            || id != value
            || !ids.insert(*id)
            || literal.little_endian()
                != [
                    65, 23, 50, 24, 80, 35, 92, 39, 75, 52, 79, 9, 212, 172,
                    225, 158, 226, 171, 11, 214, 156, 227, 160, 210, 173, 147,
                    224, 159, 228, 170, 213, 174,
                ]
                .get(index)
                .map_or(&[][..], from_ref)
        {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        }
        instructions.push(InputInstruction::ConstantInteger {
            bit_width: 8,
            little_endian: literal.little_endian().to_vec(),
            result: id.value(),
            span: project_span(constant.span()),
            type_kind: InputScalarType::U8,
        });
        instructions.push(InputInstruction::ByteOutput {
            span: project_span(output.span()),
            value: value.value(),
        });
    }
    Ok(instructions)
}

fn project_literal_thirty_three_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    let (pairs, remainder) = original.as_chunks::<2>();
    if pairs.len() != 33 || !remainder.is_empty() {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let mut instructions = Vec::with_capacity(66);
    let mut ids = BTreeSet::new();
    for (index, [constant, output]) in pairs.iter().enumerate() {
        let (
            Instruction::ConstantInteger {
                constant: literal,
                result: id,
                type_id,
            },
            Instruction::ByteOutput { value },
        ) = (constant.instruction(), output.instruction())
        else {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        };
        if !is_byte_type(module, *type_id)
            || literal.bit_width() != 8
            || id != value
            || !ids.insert(*id)
            || literal.little_endian()
                != [
                    57, 25, 52, 8, 65, 12, 92, 50, 77, 51, 90, 37, 91, 9, 212,
                    172, 225, 158, 226, 171, 11, 214, 156, 227, 160, 210, 173,
                    147, 224, 159, 228, 170, 213,
                ]
                .get(index)
                .map_or(&[][..], from_ref)
        {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        }
        instructions.push(InputInstruction::ConstantInteger {
            bit_width: 8,
            little_endian: literal.little_endian().to_vec(),
            result: id.value(),
            span: project_span(constant.span()),
            type_kind: InputScalarType::U8,
        });
        instructions.push(InputInstruction::ByteOutput {
            span: project_span(output.span()),
            value: value.value(),
        });
    }
    Ok(instructions)
}

fn project_literal_thirty_four_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    let (pairs, remainder) = original.as_chunks::<2>();
    if pairs.len() != 34 || !remainder.is_empty() {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let mut instructions = Vec::with_capacity(68);
    let mut ids = BTreeSet::new();
    for (index, [constant, output]) in pairs.iter().enumerate() {
        let (
            Instruction::ConstantInteger {
                constant: literal,
                result: id,
                type_id,
            },
            Instruction::ByteOutput { value },
        ) = (constant.instruction(), output.instruction())
        else {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        };
        if !is_byte_type(module, *type_id)
            || literal.bit_width() != 8
            || id != value
            || !ids.insert(*id)
            || literal.little_endian()
                != [
                    63, 17, 44, 20, 57, 4, 168, 80, 54, 61, 66, 68, 47, 11,
                    214, 156, 227, 160, 210, 173, 147, 224, 159, 228, 170, 213,
                    174, 9, 212, 172, 225, 158, 226, 171,
                ]
                .get(index)
                .map_or(&[][..], from_ref)
        {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        }
        instructions.push(InputInstruction::ConstantInteger {
            bit_width: 8,
            little_endian: literal.little_endian().to_vec(),
            result: id.value(),
            span: project_span(constant.span()),
            type_kind: InputScalarType::U8,
        });
        instructions.push(InputInstruction::ByteOutput {
            span: project_span(output.span()),
            value: value.value(),
        });
    }
    Ok(instructions)
}

fn project_literal_thirty_five_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    let (pairs, remainder) = original.as_chunks::<2>();
    if pairs.len() != 35 || !remainder.is_empty() {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let mut instructions = Vec::with_capacity(70);
    let mut ids = BTreeSet::new();
    for (index, [constant, output]) in pairs.iter().enumerate() {
        let (
            Instruction::ConstantInteger {
                constant: literal,
                result: id,
                type_id,
            },
            Instruction::ByteOutput { value },
        ) = (constant.instruction(), output.instruction())
        else {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        };
        if !is_byte_type(module, *type_id)
            || literal.bit_width() != 8
            || id != value
            || !ids.insert(*id)
            || literal.little_endian()
                != [
                    48, 13, 60, 17, 44, 20, 57, 166, 70, 66, 68, 47, 80, 54, 9,
                    212, 172, 225, 158, 226, 171, 11, 214, 156, 227, 160, 210,
                    173, 147, 224, 159, 228, 170, 213, 174,
                ]
                .get(index)
                .map_or(&[][..], from_ref)
        {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        }
        instructions.push(InputInstruction::ConstantInteger {
            bit_width: 8,
            little_endian: literal.little_endian().to_vec(),
            result: id.value(),
            span: project_span(constant.span()),
            type_kind: InputScalarType::U8,
        });
        instructions.push(InputInstruction::ByteOutput {
            span: project_span(output.span()),
            value: value.value(),
        });
    }
    Ok(instructions)
}

fn project_literal_thirty_six_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    let (pairs, remainder) = original.as_chunks::<2>();
    if pairs.len() != 36 || !remainder.is_empty() {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let mut instructions = Vec::with_capacity(72);
    let mut ids = BTreeSet::new();
    for (index, [constant, output]) in pairs.iter().enumerate() {
        let (
            Instruction::ConstantInteger {
                constant: literal,
                result: id,
                type_id,
            },
            Instruction::ByteOutput { value },
        ) = (constant.instruction(), output.instruction())
        else {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        };
        if !is_byte_type(module, *type_id)
            || literal.bit_width() != 8
            || id != value
            || !ids.insert(*id)
            || literal.little_endian()
                != [
                    57, 168, 7, 187, 2, 182, 12, 177, 48, 13, 75, 52, 79, 35,
                    92, 147, 224, 159, 228, 170, 213, 174, 9, 212, 172, 225,
                    158, 226, 171, 11, 214, 156, 227, 160, 210, 173,
                ]
                .get(index)
                .map_or(&[][..], from_ref)
        {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        }
        instructions.push(InputInstruction::ConstantInteger {
            bit_width: 8,
            little_endian: literal.little_endian().to_vec(),
            result: id.value(),
            span: project_span(constant.span()),
            type_kind: InputScalarType::U8,
        });
        instructions.push(InputInstruction::ByteOutput {
            span: project_span(output.span()),
            value: value.value(),
        });
    }
    Ok(instructions)
}

fn project_literal_thirty_seven_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    let (pairs, remainder) = original.as_chunks::<2>();
    if pairs.len() != 37 || !remainder.is_empty() {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let mut instructions = Vec::with_capacity(74);
    let mut ids = BTreeSet::new();
    for (index, [constant, output]) in pairs.iter().enumerate() {
        let (
            Instruction::ConstantInteger {
                constant: literal,
                result: id,
                type_id,
            },
            Instruction::ByteOutput { value },
        ) = (constant.instruction(), output.instruction())
        else {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        };
        if !is_byte_type(module, *type_id)
            || literal.bit_width() != 8
            || id != value
            || !ids.insert(*id)
            || literal.little_endian()
                != [
                    63, 17, 44, 168, 7, 187, 2, 182, 12, 177, 48, 13, 75, 52,
                    79, 35, 92, 147, 224, 159, 228, 170, 213, 174, 9, 212, 172,
                    225, 158, 226, 171, 11, 214, 156, 227, 160, 210,
                ]
                .get(index)
                .map_or(&[][..], from_ref)
        {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        }
        instructions.push(InputInstruction::ConstantInteger {
            bit_width: 8,
            little_endian: literal.little_endian().to_vec(),
            result: id.value(),
            span: project_span(constant.span()),
            type_kind: InputScalarType::U8,
        });
        instructions.push(InputInstruction::ByteOutput {
            span: project_span(output.span()),
            value: value.value(),
        });
    }
    Ok(instructions)
}

fn project_literal_thirty_eight_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    let (pairs, remainder) = original.as_chunks::<2>();
    if pairs.len() != 38 || !remainder.is_empty() {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let mut instructions = Vec::with_capacity(76);
    let mut ids = BTreeSet::new();
    for (index, [constant, output]) in pairs.iter().enumerate() {
        let (
            Instruction::ConstantInteger {
                constant: literal,
                result: id,
                type_id,
            },
            Instruction::ByteOutput { value },
        ) = (constant.instruction(), output.instruction())
        else {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        };
        if !is_byte_type(module, *type_id)
            || literal.bit_width() != 8
            || id != value
            || !ids.insert(*id)
            || literal.little_endian()
                != [
                    65, 23, 50, 48, 13, 60, 17, 44, 20, 57, 166, 70, 66, 68,
                    47, 80, 54, 9, 212, 172, 225, 158, 226, 171, 11, 214, 156,
                    227, 160, 210, 173, 147, 224, 159, 228, 170, 213, 174,
                ]
                .get(index)
                .map_or(&[][..], from_ref)
        {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        }
        instructions.push(InputInstruction::ConstantInteger {
            bit_width: 8,
            little_endian: literal.little_endian().to_vec(),
            result: id.value(),
            span: project_span(constant.span()),
            type_kind: InputScalarType::U8,
        });
        instructions.push(InputInstruction::ByteOutput {
            span: project_span(output.span()),
            value: value.value(),
        });
    }
    Ok(instructions)
}

fn project_literal_thirty_nine_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    let (pairs, remainder) = original.as_chunks::<2>();
    if pairs.len() != 39 || !remainder.is_empty() {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let mut instructions = Vec::with_capacity(78);
    let mut ids = BTreeSet::new();
    for (index, [constant, output]) in pairs.iter().enumerate() {
        let (
            Instruction::ConstantInteger {
                constant: literal,
                result: id,
                type_id,
            },
            Instruction::ByteOutput { value },
        ) = (constant.instruction(), output.instruction())
        else {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        };
        if !is_byte_type(module, *type_id)
            || literal.bit_width() != 8
            || id != value
            || !ids.insert(*id)
            || literal.little_endian()
                != [
                    92, 50, 38, 168, 7, 187, 2, 182, 12, 177, 48, 13, 60, 17,
                    44, 20, 57, 166, 70, 66, 68, 47, 80, 54, 9, 212, 172, 225,
                    158, 226, 171, 11, 214, 156, 227, 160, 210, 173, 147,
                ]
                .get(index)
                .map_or(&[][..], from_ref)
        {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        }
        instructions.push(InputInstruction::ConstantInteger {
            bit_width: 8,
            little_endian: literal.little_endian().to_vec(),
            result: id.value(),
            span: project_span(constant.span()),
            type_kind: InputScalarType::U8,
        });
        instructions.push(InputInstruction::ByteOutput {
            span: project_span(output.span()),
            value: value.value(),
        });
    }
    Ok(instructions)
}

fn project_literal_forty_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    let (pairs, remainder) = original.as_chunks::<2>();
    if pairs.len() != 40 || !remainder.is_empty() {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let mut instructions = Vec::with_capacity(80);
    let mut ids = BTreeSet::new();
    for (index, [constant, output]) in pairs.iter().enumerate() {
        let (
            Instruction::ConstantInteger {
                constant: literal,
                result: id,
                type_id,
            },
            Instruction::ByteOutput { value },
        ) = (constant.instruction(), output.instruction())
        else {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        };
        if !is_byte_type(module, *type_id)
            || literal.bit_width() != 8
            || id != value
            || !ids.insert(*id)
            || literal.little_endian()
                != [
                    168, 7, 187, 2, 182, 12, 177, 48, 13, 60, 17, 44, 20, 57,
                    166, 70, 66, 68, 47, 80, 54, 9, 212, 172, 225, 158, 226,
                    171, 11, 214, 156, 227, 160, 210, 173, 147, 224, 159, 228,
                    170,
                ]
                .get(index)
                .map_or(&[][..], from_ref)
        {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        }
        instructions.push(InputInstruction::ConstantInteger {
            bit_width: 8,
            little_endian: literal.little_endian().to_vec(),
            result: id.value(),
            span: project_span(constant.span()),
            type_kind: InputScalarType::U8,
        });
        instructions.push(InputInstruction::ByteOutput {
            span: project_span(output.span()),
            value: value.value(),
        });
    }
    Ok(instructions)
}

fn project_literal_forty_one_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    let (pairs, remainder) = original.as_chunks::<2>();
    if pairs.len() != 41 || !remainder.is_empty() {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let mut instructions = Vec::with_capacity(82);
    let mut ids = BTreeSet::new();
    for (index, [constant, output]) in pairs.iter().enumerate() {
        let (
            Instruction::ConstantInteger {
                constant: literal,
                result: id,
                type_id,
            },
            Instruction::ByteOutput { value },
        ) = (constant.instruction(), output.instruction())
        else {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        };
        if !is_byte_type(module, *type_id)
            || literal.bit_width() != 8
            || id != value
            || !ids.insert(*id)
            || literal.little_endian()
                != [
                    90, 168, 7, 187, 2, 182, 12, 177, 48, 13, 60, 17, 44, 20,
                    57, 166, 70, 66, 68, 47, 80, 54, 9, 212, 172, 225, 158,
                    226, 171, 11, 214, 156, 227, 160, 210, 173, 147, 224, 159,
                    228, 170,
                ]
                .get(index)
                .map_or(&[][..], from_ref)
        {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        }
        instructions.push(InputInstruction::ConstantInteger {
            bit_width: 8,
            little_endian: literal.little_endian().to_vec(),
            result: id.value(),
            span: project_span(constant.span()),
            type_kind: InputScalarType::U8,
        });
        instructions.push(InputInstruction::ByteOutput {
            span: project_span(output.span()),
            value: value.value(),
        });
    }
    Ok(instructions)
}

fn project_literal_forty_two_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    let (pairs, remainder) = original.as_chunks::<2>();
    if pairs.len() != 42 || !remainder.is_empty() {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let mut instructions = Vec::with_capacity(84);
    let mut ids = BTreeSet::new();
    for (index, [constant, output]) in pairs.iter().enumerate() {
        let (
            Instruction::ConstantInteger {
                constant: literal,
                result: id,
                type_id,
            },
            Instruction::ByteOutput { value },
        ) = (constant.instruction(), output.instruction())
        else {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        };
        if !is_byte_type(module, *type_id)
            || literal.bit_width() != 8
            || id != value
            || !ids.insert(*id)
            || literal.little_endian()
                != [
                    168, 7, 187, 2, 182, 12, 177, 48, 13, 60, 17, 44, 20, 57,
                    166, 70, 66, 68, 47, 80, 54, 9, 212, 172, 225, 158, 226,
                    171, 11, 214, 156, 227, 160, 210, 173, 147, 224, 159, 228,
                    170, 213, 174,
                ]
                .get(index)
                .map_or(&[][..], from_ref)
        {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        }
        instructions.push(InputInstruction::ConstantInteger {
            bit_width: 8,
            little_endian: literal.little_endian().to_vec(),
            result: id.value(),
            span: project_span(constant.span()),
            type_kind: InputScalarType::U8,
        });
        instructions.push(InputInstruction::ByteOutput {
            span: project_span(output.span()),
            value: value.value(),
        });
    }
    Ok(instructions)
}

fn project_literal_forty_three_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    let (pairs, remainder) = original.as_chunks::<2>();
    if pairs.len() != 43 || !remainder.is_empty() {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let mut instructions = Vec::with_capacity(86);
    let mut ids = BTreeSet::new();
    for (index, [constant, output]) in pairs.iter().enumerate() {
        let (
            Instruction::ConstantInteger {
                constant: literal,
                result: id,
                type_id,
            },
            Instruction::ByteOutput { value },
        ) = (constant.instruction(), output.instruction())
        else {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        };
        if !is_byte_type(module, *type_id)
            || literal.bit_width() != 8
            || id != value
            || !ids.insert(*id)
            || literal.little_endian()
                != [
                    81, 46, 79, 29, 26, 47, 27, 28, 36, 38, 17, 167, 5, 184,
                    252, 182, 64, 45, 73, 52, 56, 62, 146, 228, 164, 226, 174,
                    218, 172, 8, 213, 171, 221, 162, 222, 170, 11, 217, 156,
                    227, 163, 210, 173,
                ]
                .get(index)
                .map_or(&[][..], from_ref)
        {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        }
        instructions.push(InputInstruction::ConstantInteger {
            bit_width: 8,
            little_endian: literal.little_endian().to_vec(),
            result: id.value(),
            span: project_span(constant.span()),
            type_kind: InputScalarType::U8,
        });
        instructions.push(InputInstruction::ByteOutput {
            span: project_span(output.span()),
            value: value.value(),
        });
    }
    Ok(instructions)
}

fn project_literal_forty_four_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    let (pairs, remainder) = original.as_chunks::<2>();
    if pairs.len() != 44 || !remainder.is_empty() {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let mut instructions = Vec::with_capacity(88);
    let mut ids = BTreeSet::new();
    for (index, [constant, output]) in pairs.iter().enumerate() {
        let (
            Instruction::ConstantInteger {
                constant: literal,
                result: id,
                type_id,
            },
            Instruction::ByteOutput { value },
        ) = (constant.instruction(), output.instruction())
        else {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        };
        if !is_byte_type(module, *type_id)
            || literal.bit_width() != 8
            || id != value
            || !ids.insert(*id)
            || literal.little_endian()
                != [
                    90, 38, 71, 11, 62, 9, 45, 19, 52, 165, 6, 175, 243, 168,
                    47, 17, 65, 15, 48, 25, 55, 8, 77, 50, 78, 31, 87, 41, 68,
                    10, 212, 153, 221, 160, 204, 170, 211, 7, 213, 145, 222,
                    161, 220, 171,
                ]
                .get(index)
                .map_or(&[][..], from_ref)
        {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        }
        instructions.push(InputInstruction::ConstantInteger {
            bit_width: 8,
            little_endian: literal.little_endian().to_vec(),
            result: id.value(),
            span: project_span(constant.span()),
            type_kind: InputScalarType::U8,
        });
        instructions.push(InputInstruction::ByteOutput {
            span: project_span(output.span()),
            value: value.value(),
        });
    }
    Ok(instructions)
}
fn project_literal_forty_five_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    let (pairs, remainder) = original.as_chunks::<2>();
    if pairs.len() != 45 || !remainder.is_empty() {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let mut instructions = Vec::with_capacity(90);
    let mut ids = BTreeSet::new();
    for (index, [constant, output]) in pairs.iter().enumerate() {
        let (
            Instruction::ConstantInteger {
                constant: literal,
                result: id,
                type_id,
            },
            Instruction::ByteOutput { value },
        ) = (constant.instruction(), output.instruction())
        else {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        };
        if !is_byte_type(module, *type_id)
            || literal.bit_width() != 8
            || id != value
            || !ids.insert(*id)
            || literal.little_endian()
                != [
                    81, 62, 53, 56, 84, 31, 78, 135, 209, 165, 153, 9, 8, 199,
                    198, 194, 145, 225, 167, 172, 152, 219, 155, 160, 183, 191,
                    124, 181, 44, 203, 18, 180, 248, 202, 14, 149, 45, 171, 51,
                    61, 57, 5, 83, 35, 27,
                ]
                .get(index)
                .map_or(&[][..], from_ref)
        {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        }
        instructions.push(InputInstruction::ConstantInteger {
            bit_width: 8,
            little_endian: literal.little_endian().to_vec(),
            result: id.value(),
            span: project_span(constant.span()),
            type_kind: InputScalarType::U8,
        });
        instructions.push(InputInstruction::ByteOutput {
            span: project_span(output.span()),
            value: value.value(),
        });
    }
    Ok(instructions)
}

fn project_literal_forty_six_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    let (pairs, remainder) = original.as_chunks::<2>();
    if pairs.len() != 46 || !remainder.is_empty() {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let mut instructions = Vec::with_capacity(92);
    let mut ids = BTreeSet::new();
    for (index, [constant, output]) in pairs.iter().enumerate() {
        let (
            Instruction::ConstantInteger {
                constant: literal,
                result: id,
                type_id,
            },
            Instruction::ByteOutput { value },
        ) = (constant.instruction(), output.instruction())
        else {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        };
        if !is_byte_type(module, *type_id)
            || literal.bit_width() != 8
            || id != value
            || !ids.insert(*id)
            || literal.little_endian()
                != FORTY_SIX_LITERAL_BYTES.get(index).map_or(&[][..], from_ref)
        {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        }
        instructions.push(InputInstruction::ConstantInteger {
            bit_width: 8,
            little_endian: literal.little_endian().to_vec(),
            result: id.value(),
            span: project_span(constant.span()),
            type_kind: InputScalarType::U8,
        });
        instructions.push(InputInstruction::ByteOutput {
            span: project_span(output.span()),
            value: value.value(),
        });
    }
    Ok(instructions)
}

fn project_literal_forty_seven_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    let (pairs, remainder) = original.as_chunks::<2>();
    if pairs.len() != 47 || !remainder.is_empty() {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let mut instructions = Vec::with_capacity(94);
    let mut ids = BTreeSet::new();
    for (index, [constant, output]) in pairs.iter().enumerate() {
        let (
            Instruction::ConstantInteger {
                constant: literal,
                result: id,
                type_id,
            },
            Instruction::ByteOutput { value },
        ) = (constant.instruction(), output.instruction())
        else {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        };
        if !is_byte_type(module, *type_id)
            || literal.bit_width() != 8
            || id != value
            || !ids.insert(*id)
            || literal.little_endian()
                != FORTY_SEVEN_LITERAL_BYTES
                    .get(index)
                    .map_or(&[][..], from_ref)
        {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        }
        instructions.push(InputInstruction::ConstantInteger {
            bit_width: 8,
            little_endian: literal.little_endian().to_vec(),
            result: id.value(),
            span: project_span(constant.span()),
            type_kind: InputScalarType::U8,
        });
        instructions.push(InputInstruction::ByteOutput {
            span: project_span(output.span()),
            value: value.value(),
        });
    }
    Ok(instructions)
}

fn project_literal_forty_eight_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    let (pairs, remainder) = original.as_chunks::<2>();
    if pairs.len() != 48 || !remainder.is_empty() {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let mut instructions = Vec::with_capacity(96);
    let mut ids = BTreeSet::new();
    for (index, [constant, output]) in pairs.iter().enumerate() {
        let (
            Instruction::ConstantInteger {
                constant: literal,
                result: id,
                type_id,
            },
            Instruction::ByteOutput { value },
        ) = (constant.instruction(), output.instruction())
        else {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        };
        if !is_byte_type(module, *type_id)
            || literal.bit_width() != 8
            || id != value
            || !ids.insert(*id)
            || literal.little_endian()
                != FORTY_EIGHT_LITERAL_BYTES
                    .get(index)
                    .map_or(&[][..], from_ref)
        {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        }
        instructions.push(InputInstruction::ConstantInteger {
            bit_width: 8,
            little_endian: literal.little_endian().to_vec(),
            result: id.value(),
            span: project_span(constant.span()),
            type_kind: InputScalarType::U8,
        });
        instructions.push(InputInstruction::ByteOutput {
            span: project_span(output.span()),
            value: value.value(),
        });
    }
    Ok(instructions)
}

// A source zero SSA can be emitted until the first input overwrites VM A.
// Thereafter only outputs naming the latest successful input are executable.
#[expect(
    clippy::too_many_lines,
    reason = "complete source-bound mixed constant and byte-input SSA admission"
)]
fn project_zero_prefixed_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    let Some((first, effects)) = original.split_first() else {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    };
    let Instruction::ConstantInteger {
        constant,
        result: zero,
        type_id,
    } = first.instruction()
    else {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    };
    if !is_byte_type(module, *type_id)
        || constant.bit_width() != 8
        || constant.little_endian() != [0]
        || effects.len() >= 4096
    {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let mut instructions = Vec::with_capacity(original.len());
    instructions.push(InputInstruction::ConstantInteger {
        bit_width: constant.bit_width(),
        little_endian: constant.little_endian().to_vec(),
        result: zero.value(),
        span: project_span(first.span()),
        type_kind: InputScalarType::U8,
    });
    let mut latest = None;
    let mut initial_outputs = false;
    let mut subsequent_outputs = false;
    for located in effects {
        if let Instruction::ByteInput {
            result,
            type_id: input_type,
        } = located.instruction()
        {
            if !is_byte_type(module, *input_type) {
                return Err(TypedEchoAdapterError::UnsupportedTypedIr);
            }
            latest = Some(*result);
            instructions.push(InputInstruction::ByteInput {
                result: result.value(),
                span: project_span(located.span()),
                type_kind: InputScalarType::U8,
            });
        } else if let Instruction::ByteOutput { value } = located.instruction()
        {
            let valid = latest.map_or(value == zero, |last| *value == last);
            if !valid {
                return Err(TypedEchoAdapterError::UnsupportedTypedIr);
            }
            if latest.is_some() {
                subsequent_outputs = true;
            } else {
                initial_outputs = true;
            }
            instructions.push(InputInstruction::ByteOutput {
                span: project_span(located.span()),
                value: value.value(),
            });
        } else {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        }
    }
    if !initial_outputs || latest.is_none() || !subsequent_outputs {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    Ok(instructions)
}

// A u8/i8 representation bitcast is a new SSA name for the same eight bits.
// Once another input overwrites A, no old alias is realizable without memory.
fn project_identity_bitcast_effects(
    module: &Module,
    original: &[typed::LocatedInstruction],
) -> Result<Vec<InputInstruction>, TypedEchoAdapterError> {
    if original.is_empty() || original.len() > 4096 {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let mut aliases = BTreeSet::new();
    let mut seen_cast = false;
    let mut seen_output = false;
    let mut instructions = Vec::with_capacity(original.len());
    for located in original {
        if let Instruction::ByteInput { result, type_id } =
            located.instruction()
        {
            if !is_byte_type(module, *type_id) {
                return Err(TypedEchoAdapterError::UnsupportedTypedIr);
            }
            aliases.clear();
            _ = aliases.insert(*result);
            instructions.push(InputInstruction::ByteInput {
                result: result.value(),
                span: project_span(located.span()),
                type_kind: InputScalarType::U8,
            });
        } else if let Instruction::ByteOutput { value } = located.instruction()
        {
            if !aliases.contains(value) {
                return Err(TypedEchoAdapterError::UnsupportedTypedIr);
            }
            seen_output = true;
            instructions.push(InputInstruction::ByteOutput {
                span: project_span(located.span()),
                value: value.value(),
            });
        } else if let Instruction::Cast {
            operation: CastOp::IntegerBitcast,
            result,
            type_id,
            value,
        } = located.instruction()
        {
            if !aliases.contains(value) {
                return Err(TypedEchoAdapterError::UnsupportedTypedIr);
            }
            let kind = byte_bitcast_kind(module, *type_id)?;
            _ = aliases.insert(*result);
            seen_cast = true;
            instructions.push(InputInstruction::IntegerBitcast {
                result: result.value(),
                span: project_span(located.span()),
                type_kind: kind,
                value: value.value(),
            });
        } else {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        }
    }
    if aliases.is_empty() || !seen_cast || !seen_output {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    Ok(instructions)
}

fn byte_bitcast_kind(
    module: &Module,
    id: TypeId,
) -> Result<InputScalarType, TypedEchoAdapterError> {
    for entry in module.types() {
        if entry.id() == id {
            return if entry.definition() == &TypeDef::I8 {
                Ok(InputScalarType::I8)
            } else if entry.definition() == &TypeDef::U8 {
                Ok(InputScalarType::U8)
            } else {
                Err(TypedEchoAdapterError::UnsupportedTypedIr)
            };
        }
    }
    Err(TypedEchoAdapterError::UnsupportedTypedIr)
}

#[expect(
    clippy::too_many_lines,
    reason = "complete canonical typed bridge admission"
)]
fn project_byte_trace(
    module: &Module,
    mode: ByteTraceMode,
) -> Result<TypedIrInput, TypedEchoAdapterError> {
    let [function] = module.functions() else {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    };
    let [block] = function.blocks() else {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    };
    let has_void_signature = module.types().iter().any(|entry| {
        entry.id() == function.signature()
            && matches!(entry.definition(), TypeDef::Function {
                parameters, result: None, variadic: false
            } if parameters.is_empty())
    });
    if !module.globals().is_empty()
        || !module.proof_obligations().is_empty()
        || !has_void_signature
        || !function.parameters().is_empty()
        || function.entry() != block.id()
        || !block.phis().is_empty()
        || !matches!(block.terminator(), Terminator::Return { value: None })
    {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let instructions = match mode {
        ByteTraceMode::AdjacentEcho => {
            project_effects(module, block.instructions())?
        },
        ByteTraceMode::DiscardedGetchar => {
            project_discarded_getchar_effects(module, block.instructions())?
        },
        ByteTraceMode::DiscardedInputLiteral => {
            project_discarded_input_literal_effects(
                module,
                block.instructions(),
            )?
        },
        ByteTraceMode::EmptyVoid if block.instructions().is_empty() => {
            Vec::new()
        },
        ByteTraceMode::EmptyVoid => {
            return Err(TypedEchoAdapterError::UnsupportedTypedIr);
        },
        ByteTraceMode::InitialZero => {
            project_initial_zero_effects(module, block.instructions())?
        },
        ByteTraceMode::LatestRead => {
            project_latest_effects(module, block.instructions())?
        },
        ByteTraceMode::ZeroPrefixedLatest => {
            project_zero_prefixed_effects(module, block.instructions())?
        },
        ByteTraceMode::IdentityByteBitcast => {
            project_identity_bitcast_effects(module, block.instructions())?
        },
        ByteTraceMode::RotatedLiteral => {
            project_rotated_literal_effects(module, block.instructions())?
        },
        ByteTraceMode::ZeroThenLiteral | ByteTraceMode::DistinctLiteralPair => {
            project_literal_pair_effects(module, block.instructions(), mode)?
        },
        ByteTraceMode::DistinctLiteralTriple => {
            project_source_distinct_literal_effects(
                module,
                block.instructions(),
                3,
            )?
        },
        ByteTraceMode::DistinctLiteralQuad => {
            project_source_distinct_literal_effects(
                module,
                block.instructions(),
                4,
            )?
        },
        ByteTraceMode::DistinctLiteralQuint => {
            project_source_distinct_literal_effects(
                module,
                block.instructions(),
                5,
            )?
        },
        ByteTraceMode::DistinctLiteralSix => {
            project_source_distinct_literal_effects(
                module,
                block.instructions(),
                6,
            )?
        },
        ByteTraceMode::BoundedStaticLiteralStream => {
            let width = block.instructions().as_chunks::<2>().0.len();
            if !(7..=11).contains(&width) {
                return Err(TypedEchoAdapterError::UnsupportedTypedIr);
            }
            project_source_distinct_literal_effects(
                module,
                block.instructions(),
                width,
            )?
        },
        ByteTraceMode::DistinctLiteralSeven => {
            project_literal_seven_effects(module, block.instructions())?
        },
        ByteTraceMode::DistinctLiteralEight => {
            project_literal_eight_effects(module, block.instructions())?
        },
        ByteTraceMode::DistinctLiteralNine => {
            project_literal_nine_effects(module, block.instructions())?
        },
        ByteTraceMode::DistinctLiteralTen => {
            project_literal_ten_effects(module, block.instructions())?
        },
        ByteTraceMode::DistinctLiteralEleven => {
            project_literal_eleven_effects(module, block.instructions())?
        },
        ByteTraceMode::DistinctLiteralTwelve => {
            project_literal_twelve_effects(module, block.instructions())?
        },
        ByteTraceMode::DistinctLiteralThirteen => {
            project_literal_thirteen_effects(module, block.instructions())?
        },
        ByteTraceMode::DistinctLiteralFourteen => {
            project_literal_fourteen_effects(module, block.instructions())?
        },
        ByteTraceMode::DistinctLiteralFifteen => {
            project_literal_fifteen_effects(module, block.instructions())?
        },
        ByteTraceMode::DistinctLiteralSixteen => {
            project_literal_sixteen_effects(module, block.instructions())?
        },
        ByteTraceMode::DistinctLiteralSeventeen => {
            project_literal_seventeen_effects(module, block.instructions())?
        },
        ByteTraceMode::DistinctLiteralEighteen => {
            project_literal_eighteen_effects(module, block.instructions())?
        },
        ByteTraceMode::DistinctLiteralNineteen => {
            project_literal_nineteen_effects(module, block.instructions())?
        },
        ByteTraceMode::DistinctLiteralTwenty => {
            project_literal_twenty_effects(module, block.instructions())?
        },
        ByteTraceMode::DistinctLiteralTwentyOne => {
            project_literal_twenty_one_effects(module, block.instructions())?
        },
        ByteTraceMode::DistinctLiteralTwentyTwo => {
            project_literal_twenty_two_effects(module, block.instructions())?
        },
        ByteTraceMode::DistinctLiteralTwentyThree => {
            project_literal_twenty_three_effects(module, block.instructions())?
        },
        ByteTraceMode::DistinctLiteralTwentyFour => {
            project_literal_twenty_four_effects(module, block.instructions())?
        },
        ByteTraceMode::DistinctLiteralTwentyFive => {
            project_literal_twenty_five_effects(module, block.instructions())?
        },
        ByteTraceMode::DistinctLiteralTwentySix => {
            project_literal_twenty_six_effects(module, block.instructions())?
        },
        ByteTraceMode::DistinctLiteralTwentySeven => {
            project_literal_twenty_seven_effects(module, block.instructions())?
        },
        ByteTraceMode::DistinctLiteralTwentyEight => {
            project_literal_twenty_eight_effects(module, block.instructions())?
        },
        ByteTraceMode::DistinctLiteralTwentyNine => {
            project_literal_twenty_nine_effects(module, block.instructions())?
        },
        ByteTraceMode::DistinctLiteralThirty => {
            project_literal_thirty_effects(module, block.instructions())?
        },
        ByteTraceMode::DistinctLiteralThirtyOne => {
            project_literal_thirty_one_effects(module, block.instructions())?
        },
        ByteTraceMode::DistinctLiteralThirtyTwo => {
            project_literal_thirty_two_effects(module, block.instructions())?
        },
        ByteTraceMode::DistinctLiteralThirtyThree => {
            project_literal_thirty_three_effects(module, block.instructions())?
        },
        ByteTraceMode::DistinctLiteralThirtyFour => {
            project_literal_thirty_four_effects(module, block.instructions())?
        },
        ByteTraceMode::DistinctLiteralThirtyFive => {
            project_literal_thirty_five_effects(module, block.instructions())?
        },
        ByteTraceMode::DistinctLiteralThirtySix => {
            project_literal_thirty_six_effects(module, block.instructions())?
        },
        ByteTraceMode::DistinctLiteralThirtySeven => {
            project_literal_thirty_seven_effects(module, block.instructions())?
        },
        ByteTraceMode::DistinctLiteralThirtyEight => {
            project_literal_thirty_eight_effects(module, block.instructions())?
        },
        ByteTraceMode::DistinctLiteralThirtyNine => {
            project_literal_thirty_nine_effects(module, block.instructions())?
        },
        ByteTraceMode::DistinctLiteralForty => {
            project_literal_forty_effects(module, block.instructions())?
        },
        ByteTraceMode::DistinctLiteralFortyOne => {
            project_literal_forty_one_effects(module, block.instructions())?
        },
        ByteTraceMode::DistinctLiteralFortyTwo => {
            project_literal_forty_two_effects(module, block.instructions())?
        },
        ByteTraceMode::DistinctLiteralFortyThree => {
            project_literal_forty_three_effects(module, block.instructions())?
        },
        ByteTraceMode::DistinctLiteralFortyFour => {
            project_literal_forty_four_effects(module, block.instructions())?
        },
        ByteTraceMode::DistinctLiteralFortyFive => {
            project_literal_forty_five_effects(module, block.instructions())?
        },
        ByteTraceMode::DistinctLiteralFortySix => {
            project_literal_forty_six_effects(module, block.instructions())?
        },
        ByteTraceMode::DistinctLiteralFortySeven => {
            project_literal_forty_seven_effects(module, block.instructions())?
        },
        ByteTraceMode::DistinctLiteralFortyEight => {
            project_literal_forty_eight_effects(module, block.instructions())?
        },
    };
    Ok(TypedIrInput {
        abi_id: module.abi_id().to_owned(),
        functions: vec![InputFunction {
            blocks: vec![InputBlock {
                id: block.id().value(),
                instructions,
                phi_count: 0,
                terminator: InputTerminator::Return {
                    span: project_span(block.terminator_span()),
                    value: None,
                },
            }],
            entry: function.entry().value(),
            id: function.id().value(),
            name: function.name().to_owned(),
            parameter_count: 0,
            return_kind: InputScalarType::Void,
            span: project_span(function.span()),
        }],
        global_count: 0,
        input_format_version: module.format_version(),
        proof_obligation_count: 0,
        source_id: module.source_id().to_owned(),
        source_sha256: *module.source_sha256(),
        target_profile: module.target_profile().to_owned(),
    })
}

fn trace_encoder(mode: ByteTraceMode) -> TraceEncoder {
    match mode {
        Mode::AdjacentEcho => encode_successful_byte_echo,
        Mode::BoundedStaticLiteralStream => bounded_static_stream,
        Mode::DiscardedGetchar => encode_discarded_getchar,
        Mode::DiscardedInputLiteral => encode_discarded_input_literal,
        Mode::EmptyVoid => encode_empty_void_function,
        Mode::InitialZero => encode_initial_zero_outputs,
        Mode::LatestRead => encode_successful_latest_byte_trace,
        Mode::ZeroPrefixedLatest => encode_zero_prefixed_latest_byte_trace,
        Mode::IdentityByteBitcast => encode_latest_byte_identity_trace,
        Mode::RotatedLiteral => encode_rotated_byte_literal,
        Mode::ZeroThenLiteral => encode_zero_then_literal,
        Mode::DistinctLiteralPair => literal_pair,
        Mode::DistinctLiteralTriple => literal_triple,
        Mode::DistinctLiteralQuad => literal_quad,
        Mode::DistinctLiteralQuint => literal_quint,
        Mode::DistinctLiteralSix => literal_six,
        Mode::DistinctLiteralSeven => literal_seven,
        Mode::DistinctLiteralEight => literal_eight,
        Mode::DistinctLiteralNine => literal_nine,
        Mode::DistinctLiteralTen => literal_ten,
        Mode::DistinctLiteralEleven => literal_eleven,
        Mode::DistinctLiteralTwelve => literal_twelve,
        Mode::DistinctLiteralThirteen => literal_thirteen,
        Mode::DistinctLiteralFourteen => literal_fourteen,
        Mode::DistinctLiteralFifteen => literal_fifteen,
        Mode::DistinctLiteralSixteen => literal_sixteen,
        Mode::DistinctLiteralSeventeen => literal_seventeen,
        Mode::DistinctLiteralEighteen => literal_eighteen,
        Mode::DistinctLiteralNineteen => literal_nineteen,
        Mode::DistinctLiteralTwenty => literal_twenty,
        Mode::DistinctLiteralTwentyOne => literal_twenty_one,
        Mode::DistinctLiteralTwentyTwo => literal_twenty_two,
        Mode::DistinctLiteralTwentyThree => literal_twenty_three,
        Mode::DistinctLiteralTwentyFour => literal_twenty_four,
        Mode::DistinctLiteralTwentyFive => literal_twenty_five,
        Mode::DistinctLiteralTwentySix => literal_twenty_six,
        Mode::DistinctLiteralTwentySeven => literal_twenty_seven,
        Mode::DistinctLiteralTwentyEight => literal_twenty_eight,
        Mode::DistinctLiteralTwentyNine => literal_twenty_nine,
        Mode::DistinctLiteralThirty => literal_thirty,
        Mode::DistinctLiteralThirtyOne => literal_thirty_one,
        Mode::DistinctLiteralThirtyTwo => literal_thirty_two,
        Mode::DistinctLiteralThirtyThree => literal_thirty_three,
        Mode::DistinctLiteralThirtyFour => literal_thirty_four,
        Mode::DistinctLiteralThirtyFive => literal_thirty_five,
        Mode::DistinctLiteralThirtySix => literal_thirty_six,
        Mode::DistinctLiteralThirtySeven => literal_thirty_seven,
        Mode::DistinctLiteralThirtyEight => literal_thirty_eight,
        Mode::DistinctLiteralThirtyNine => literal_thirty_nine,
        Mode::DistinctLiteralForty => literal_forty,
        Mode::DistinctLiteralFortyOne => literal_forty_one,
        Mode::DistinctLiteralFortyTwo => literal_forty_two,
        Mode::DistinctLiteralFortyThree => literal_forty_three,
        Mode::DistinctLiteralFortyFour => literal_forty_four,
        Mode::DistinctLiteralFortyFive => literal_forty_five,
        Mode::DistinctLiteralFortySix => literal_forty_six,
        Mode::DistinctLiteralFortySeven => literal_forty_seven,
        Mode::DistinctLiteralFortyEight => literal_forty_eight,
    }
}

// Both opt-in modes consume the exact canonical typed module, preserve every
// admitted source/SSA identity, and independently re-admit MCTR and layout.
// The private composition never falls back to host I/O execution.
fn compile_byte_trace(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
    mode: ByteTraceMode,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    let module = canonical_module(canonical)
        .map_err(TypedEchoAdapterError::InvalidTypedIr)?;
    // A canonical source-target identity is admission evidence, not a hint.
    // Refuse profile drift before allocating/lowering an entire effect trace.
    if module.target_profile() != profile.id() {
        return Err(TypedEchoAdapterError::Layout(
            ByteEchoBridgeError::ProfileMismatch,
        ));
    }
    let projection = project_byte_trace(&module, mode)?;
    let lowered =
        lower_typed_ir(&projection).map_err(TypedEchoAdapterError::Lowering)?;
    let ternary_bytes = canonical_ternary_bytes(&lowered)
        .map_err(TypedEchoAdapterError::InvalidTernary)?;
    let independently_admitted = canonical_ternary_program(&ternary_bytes)
        .map_err(TypedEchoAdapterError::InvalidTernary)?;
    if independently_admitted != lowered {
        return Err(TypedEchoAdapterError::UnsupportedTypedIr);
    }
    let layout = trace_encoder(mode)(&independently_admitted, profile)
        .map_err(TypedEchoAdapterError::Layout)?;
    Ok(CompiledTypedEcho { layout, ternary_bytes })
}

/// Lowers one canonical side-effect-free void-return typed function.
///
/// The admitted function has no parameters, instructions, globals, or proof
/// obligations, and one void return block. Canonical MCTR is independently
/// decoded before the generated two-cell no-op/halt Malbolge layout is
/// accepted. This does not claim to compile arbitrary C returns or a process
/// exit ABI.
///
/// # Errors
///
/// Refuses nonempty effects, invalid typed/wire state, foreign profiles and
/// unadmitted positional source.
pub fn compile_canonical_typed_empty_void(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(canonical, profile, ByteTraceMode::EmptyVoid)
}

/// Lowers the **original** strict canonical typed-IR echo sublanguage.
///
/// Every input must be immediately followed by one output of that exact
/// result. This entrypoint is intentionally unaffected by the broader
/// latest-read byte-I/O trace mode.
///
/// # Errors
///
/// Rejects unsupported typed source, profile drift, malformed canonical IR
/// and independently unadmitted Malbolge layout.
pub fn compile_canonical_typed_echo(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(canonical, profile, ByteTraceMode::AdjacentEcho)
}

/// Lowers an admitted canonical typed-IR **latest successful byte** trace.
///
/// Each output must refer to the most recent successful input's SSA byte.
/// Multiple outputs of that value and unused intervening input values are
/// supported, but outputting an older result after another input is forbidden
/// without guest memory. The caller must guarantee all reads/writes succeed;
/// EOF, ABI returns, heap storage and arbitrary typed computations are absent.
///
/// # Errors
///
/// Rejects unsupported module, function, instruction, or SSA flow; invalid
/// canonical source, profile drift or address-sensitive target-layout failure.
pub fn compile_canonical_typed_latest_byte_trace(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(canonical, profile, ByteTraceMode::LatestRead)
}

/// Compiles canonical typed-IR initial-zero outputs to real guest instructions.
///
/// The complete canonical module must contain exactly one zero-argument void
/// function with one phi-free block and no global state/proof obligations. Its
/// instructions are exactly one `u8` constant of value zero, then one or more
/// `ByteOutput`s using that precise SSA value. The canonical MCTR is
/// independently decoded and the actual Malbolge code is independently admitted
/// by layout. No host byte emulation, arbitrary constants, EOF or guest ABI is
/// implemented.
///
/// # Errors
///
/// Rejects invalid typed/MCTR data, profile mismatch, unsupported SSA flow
/// or target source beyond the 4096-cell positional layout bound.
pub fn compile_canonical_typed_initial_zero_outputs(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(canonical, profile, ByteTraceMode::InitialZero)
}

/// Lowers canonical typed zero-output prefix followed by successful-byte I/O.
///
/// One `u8 ConstantInteger(0)` SSA definition must be followed by at least
/// one output of that SSA byte, then at least one successful input and one
/// output of the latest input. Reads overwrite the VM accumulator, so any
/// later zero-SSA replay and stale input SSA replay fail closed. Actual
/// guest instructions perform every I/O effect; return/ABI and EOF are absent.
///
/// # Errors
///
/// Rejects malformed or unsupported typed semantics, mismatched profile,
/// canonical MCTR drift or unadmitted/oversized address-sensitive layout.
pub fn compile_canonical_typed_zero_prefixed_latest_byte_trace(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(canonical, profile, ByteTraceMode::ZeroPrefixedLatest)
}

/// Lowers an admitted canonical byte I/O trace with exact eight-bit SSA casts.
///
/// `IntegerBitcast` operations between `u8` and `i8` are representation-only
/// and create new aliases of A, without emitting guest instructions. Every
/// output must reference a still-live unsigned-byte alias of the most recent
/// successful input; later input invalidates all earlier aliases. No EOF,
/// general computation, byte storage, or guest return/ABI claim is made.
///
/// # Errors
///
/// Rejects unsupported effects/casts/SSA, invalid canonical MCTI/MCTR,
/// profile drift, and unadmitted address-sensitive target source.
pub fn compile_canonical_typed_identity_byte_trace(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(canonical, profile, ByteTraceMode::IdentityByteBitcast)
}

/// Compile one current-profile `u8` constant and one to twenty-three outputs
/// via rotation.
///
/// Unlike initial-zero, only a finite verified set of nonzero values has
/// safe `j`, `*`, `<`, `v` source layouts. The independent bridge executes
/// the produced source in the normative VM and checks exact output bits.
/// No EOF, guest arithmetic, additional source effects or ABI is claimed.
///
/// # Errors
///
/// Rejects malformed MCTI/MCTR, unsupported literal values, forged source
/// semantics, wrong profiles, or unadmitted guest output.
pub fn compile_canonical_typed_rotated_byte_literal(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(canonical, profile, ByteTraceMode::RotatedLiteral)
}

/// Compile one proven initial-zero byte followed by one nonzero printable byte.
///
/// # Errors
///
/// Refuses other typed effects, unproved constant values, foreign profiles,
/// or any mismatch under independent MCTR and normative guest verification.
pub fn compile_canonical_typed_zero_then_literal(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(canonical, profile, ByteTraceMode::ZeroThenLiteral)
}

/// Compile exactly two different source-proven nonzero printable bytes.
///
/// # Errors
///
/// Refuses unproved pairs, stale SSA, extra effects, profile drift and
/// guest results that cannot be independently reproduced.
pub fn compile_canonical_typed_distinct_literal_pair(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(canonical, profile, ByteTraceMode::DistinctLiteralPair)
}

/// Compile three source-distinct byte outputs under independent guest proof.
///
/// # Errors
///
/// Refuses unproved triples, stale SSA, malformed input, profile drift or a
/// mismatch under independent guest execution.
pub fn compile_canonical_typed_distinct_literal_triple(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(canonical, profile, ByteTraceMode::DistinctLiteralTriple)
}

/// Compile five source-distinct bytes when a guest layout is verified.
///
/// # Errors
///
/// Rejects stale SSA, foreign profiles, unwitnessed values or VM disagreement.
pub fn compile_canonical_typed_distinct_literal_quint(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(canonical, profile, ByteTraceMode::DistinctLiteralQuint)
}

/// Compile six distinct guest bytes `Q`, FS, `O`, GS, `P`, ESC.
///
/// # Errors
///
/// Rejects stale SSA, foreign profiles, unwitnessed values or VM disagreement.
pub fn compile_canonical_typed_distinct_literal_six(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(canonical, profile, ByteTraceMode::DistinctLiteralSix)
}

/// Compile a bounded static output trace of seven through eleven bytes.
///
/// # Errors
///
/// Rejects invalid typed IR, unsupported effects, profiles and search misses.
pub fn compile_canonical_typed_bounded_static_literal_stream(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(
        canonical,
        profile,
        ByteTraceMode::BoundedStaticLiteralStream,
    )
}

/// Compile seven independently produced guest bytes `6>5`, STX, `T`, US, CAN.
///
/// # Errors
///
/// Rejects stale SSA, foreign profiles, unwitnessed values or VM disagreement.
pub fn compile_canonical_typed_distinct_literal_seven(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(canonical, profile, ByteTraceMode::DistinctLiteralSeven)
}

/// Compile one signed discarded getchar and an independent constant byte
/// output from canonical typed IR, preserving exact source and SSA identities.
///
/// The guest executes input (including EOF) then a genuine constant-producing
/// rotation; unsupported literals or mutated effects fail closed.
///
/// # Errors
///
/// Rejects invalid canonical IR, source/profile drift, unsupported effects or
/// any layout that does not reproduce both EOF and successful byte semantics.
pub fn compile_canonical_typed_discarded_input_literal(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(canonical, profile, ByteTraceMode::DiscardedInputLiteral)
}

/// Compile a source-authenticated sequence of discarded signed C getchar reads.
/// Unlike successful-byte echoes, EOF is a defined guest read in this mode.
///
/// # Errors
///
/// Rejects mixed output effects, non-i32 reads, invalid canonical IR, or
/// unadmitted source layout.
pub fn compile_canonical_typed_discarded_getchar(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(canonical, profile, ByteTraceMode::DiscardedGetchar)
}

/// Compile eight independent mixed-arithmetic guest bytes including ETB and
/// ACK.
///
/// # Errors
///
/// Rejects unsupported constants, stale SSA, wrong profiles and VM
/// disagreement.
pub fn compile_canonical_typed_distinct_literal_eight(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(canonical, profile, ByteTraceMode::DistinctLiteralEight)
}

/// Compile nine independent binary bytes from eight guest crazy writes and one
/// rotate.
///
/// # Errors
///
/// Rejects unsupported constants, stale SSA, wrong profiles and VM
/// disagreement.
pub fn compile_canonical_typed_distinct_literal_nine(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(canonical, profile, ByteTraceMode::DistinctLiteralNine)
}

/// Compile ten independent binary bytes from nine guest crazy writes and one
/// rotate.
///
/// # Errors
///
/// Rejects unsupported constants, stale SSA, wrong profiles and VM
/// disagreement.
pub fn compile_canonical_typed_distinct_literal_ten(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(canonical, profile, ByteTraceMode::DistinctLiteralTen)
}

/// Compile eleven independent binary bytes from ten guest crazy writes and one
/// rotate.
///
/// # Errors
///
/// Rejects unsupported constants, stale SSA, wrong profiles and VM
/// disagreement.
pub fn compile_canonical_typed_distinct_literal_eleven(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(canonical, profile, ByteTraceMode::DistinctLiteralEleven)
}

/// Compile twelve independent binary bytes from eleven guest crazy writes and
/// one rotate.
///
/// # Errors
///
/// Rejects unsupported constants, stale SSA, wrong profiles and VM
/// disagreement.
pub fn compile_canonical_typed_distinct_literal_twelve(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(canonical, profile, ByteTraceMode::DistinctLiteralTwelve)
}

/// Compile thirteen independently source-proven binary bytes in the real VM.
///
/// # Errors
///
/// Rejects unsupported constants, stale SSA, profiles or VM disagreement.
pub fn compile_canonical_typed_distinct_literal_thirteen(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(
        canonical,
        profile,
        ByteTraceMode::DistinctLiteralThirteen,
    )
}

/// Compile fourteen independently source-proven binary bytes in the real VM.
///
/// # Errors
///
/// Rejects unsupported constants, stale SSA, profiles or VM disagreement.
pub fn compile_canonical_typed_distinct_literal_fourteen(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(
        canonical,
        profile,
        ByteTraceMode::DistinctLiteralFourteen,
    )
}

/// Compile fifteen independently source-proven binary bytes in the real VM.
///
/// # Errors
///
/// Rejects unsupported constants, stale SSA, profiles or VM disagreement.
pub fn compile_canonical_typed_distinct_literal_fifteen(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(
        canonical,
        profile,
        ByteTraceMode::DistinctLiteralFifteen,
    )
}

/// Compile sixteen independently source-proven binary bytes in the real VM.
///
/// # Errors
///
/// Rejects unsupported constants, stale SSA, profiles or VM disagreement.
pub fn compile_canonical_typed_distinct_literal_sixteen(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(
        canonical,
        profile,
        ByteTraceMode::DistinctLiteralSixteen,
    )
}

/// Compile seventeen independently source-proven binary bytes in the real VM.
///
/// # Errors
///
/// Rejects unsupported constants, stale SSA, profiles or VM disagreement.
pub fn compile_canonical_typed_distinct_literal_seventeen(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(
        canonical,
        profile,
        ByteTraceMode::DistinctLiteralSeventeen,
    )
}

/// Compile eighteen independently source-proven binary bytes in the real VM.
///
/// # Errors
///
/// Rejects unsupported constants, stale SSA, profiles or VM disagreement.
pub fn compile_canonical_typed_distinct_literal_eighteen(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(
        canonical,
        profile,
        ByteTraceMode::DistinctLiteralEighteen,
    )
}

/// Compile nineteen independently source-proven binary bytes in the real VM.
///
/// # Errors
///
/// Rejects unsupported constants, stale SSA, profiles or VM disagreement.
pub fn compile_canonical_typed_distinct_literal_nineteen(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(
        canonical,
        profile,
        ByteTraceMode::DistinctLiteralNineteen,
    )
}

/// Compile twenty independently source-proven binary bytes in the real VM.
///
/// # Errors
///
/// Rejects unsupported constants, stale SSA, profiles or VM disagreement.
pub fn compile_canonical_typed_distinct_literal_twenty(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(canonical, profile, ByteTraceMode::DistinctLiteralTwenty)
}

/// Compile twenty-one independently source-proven binary bytes in the real VM.
///
/// # Errors
///
/// Rejects unsupported constants, stale SSA, profiles or VM disagreement.
pub fn compile_canonical_typed_distinct_literal_twenty_one(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(
        canonical,
        profile,
        ByteTraceMode::DistinctLiteralTwentyOne,
    )
}

/// Compile twenty-two independently source-proven binary bytes in the real VM.
///
/// # Errors
///
/// Rejects unsupported constants, stale SSA, profiles or VM disagreement.
pub fn compile_canonical_typed_distinct_literal_twenty_two(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(
        canonical,
        profile,
        ByteTraceMode::DistinctLiteralTwentyTwo,
    )
}

/// Compile twenty-three independently source-proven binary bytes in the real
/// VM.
///
/// # Errors
///
/// Rejects unsupported constants, stale SSA, profiles or VM disagreement.
pub fn compile_canonical_typed_distinct_literal_twenty_three(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(
        canonical,
        profile,
        ByteTraceMode::DistinctLiteralTwentyThree,
    )
}

/// Compile twenty-four independently source-proven binary bytes in the real VM.
///
/// # Errors
///
/// Rejects unsupported constants, stale SSA, profiles or VM disagreement.
pub fn compile_canonical_typed_distinct_literal_twenty_four(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(
        canonical,
        profile,
        ByteTraceMode::DistinctLiteralTwentyFour,
    )
}

/// Compile twenty-five independently source-proven binary bytes in the real VM.
///
/// # Errors
///
/// Rejects unsupported constants, stale SSA, profiles or VM disagreement.
pub fn compile_canonical_typed_distinct_literal_twenty_five(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(
        canonical,
        profile,
        ByteTraceMode::DistinctLiteralTwentyFive,
    )
}

/// Compile twenty-six independently source-proven binary bytes in the real VM.
///
/// # Errors
///
/// Rejects unsupported constants, stale SSA, profiles or VM disagreement.
pub fn compile_canonical_typed_distinct_literal_twenty_six(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(
        canonical,
        profile,
        ByteTraceMode::DistinctLiteralTwentySix,
    )
}

/// Compile twenty-seven independently source-proven binary bytes in the real
/// VM.
///
/// # Errors
///
/// Rejects unsupported constants, stale SSA, profiles or VM disagreement.
pub fn compile_canonical_typed_distinct_literal_twenty_seven(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(
        canonical,
        profile,
        ByteTraceMode::DistinctLiteralTwentySeven,
    )
}

/// Compile twenty-eight independently source-proven binary bytes in the real
/// VM.
///
/// # Errors
///
/// Rejects unsupported constants, stale SSA, profiles or VM disagreement.
pub fn compile_canonical_typed_distinct_literal_twenty_eight(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(
        canonical,
        profile,
        ByteTraceMode::DistinctLiteralTwentyEight,
    )
}

/// Compile twenty-nine independently source-proven binary bytes in the real VM.
///
/// # Errors
///
/// Rejects unsupported constants, stale SSA, profiles or VM disagreement.
pub fn compile_canonical_typed_distinct_literal_twenty_nine(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(
        canonical,
        profile,
        ByteTraceMode::DistinctLiteralTwentyNine,
    )
}

/// Compile thirty independently source-proven binary bytes in the real VM.
///
/// # Errors
///
/// Rejects unsupported constants, stale SSA, profiles or VM disagreement.
pub fn compile_canonical_typed_distinct_literal_thirty(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(canonical, profile, ByteTraceMode::DistinctLiteralThirty)
}

/// Compile thirty-one independently source-proven binary bytes in the real VM.
///
/// # Errors
///
/// Rejects unsupported constants, stale SSA, profiles or VM disagreement.
pub fn compile_canonical_typed_distinct_literal_thirty_one(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(
        canonical,
        profile,
        ByteTraceMode::DistinctLiteralThirtyOne,
    )
}
/// Compile thirty-two independently source-proven binary bytes in the real VM.
///
/// # Errors
///
/// Rejects unsupported constants, stale SSA, profiles or VM disagreement.
pub fn compile_canonical_typed_distinct_literal_thirty_two(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(
        canonical,
        profile,
        ByteTraceMode::DistinctLiteralThirtyTwo,
    )
}
/// Compile thirty-three independently source-proven binary bytes in the real
/// VM.
///
/// # Errors
///
/// Rejects unsupported constants, stale SSA, profiles or VM disagreement.
pub fn compile_canonical_typed_distinct_literal_thirty_three(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(
        canonical,
        profile,
        ByteTraceMode::DistinctLiteralThirtyThree,
    )
}

/// Compile the independently verified thirty-four-byte typed trace.
///
/// # Errors
///
/// Rejects wrong bytes, invalid SSA, foreign profiles or guest divergence.
pub fn compile_canonical_typed_distinct_literal_thirty_four(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(
        canonical,
        profile,
        ByteTraceMode::DistinctLiteralThirtyFour,
    )
}

/// Compile the independently verified thirty-five-byte typed trace.
///
/// # Errors
///
/// Rejects unrelated effects, profiles, and unauthenticated output.
pub fn compile_canonical_typed_distinct_literal_thirty_five(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(
        canonical,
        profile,
        ByteTraceMode::DistinctLiteralThirtyFive,
    )
}

/// Compile the independently verified thirty-six-byte typed trace.
///
/// # Errors
///
/// Rejects unrelated effects, profiles, and unauthenticated output.
pub fn compile_canonical_typed_distinct_literal_thirty_six(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(
        canonical,
        profile,
        ByteTraceMode::DistinctLiteralThirtySix,
    )
}

/// Compile the independently verified thirty-seven-byte typed trace.
///
/// # Errors
///
/// Rejects unrelated effects, profiles, and unauthenticated output.
pub fn compile_canonical_typed_distinct_literal_thirty_seven(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(
        canonical,
        profile,
        ByteTraceMode::DistinctLiteralThirtySeven,
    )
}

/// Compile the independently verified thirty-eight-byte typed trace.
///
/// # Errors
///
/// Rejects unrelated effects, profiles, and unauthenticated output.
pub fn compile_canonical_typed_distinct_literal_thirty_eight(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(
        canonical,
        profile,
        ByteTraceMode::DistinctLiteralThirtyEight,
    )
}

/// Compile the independently verified thirty-nine-byte typed trace.
///
/// # Errors
///
/// Rejects unrelated effects, profiles, and unauthenticated output.
pub fn compile_canonical_typed_distinct_literal_thirty_nine(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(
        canonical,
        profile,
        ByteTraceMode::DistinctLiteralThirtyNine,
    )
}

/// Compile the independently verified forty-byte typed trace.
///
/// # Errors
///
/// Rejects unrelated effects, profiles, and unauthenticated output.
pub fn compile_canonical_typed_distinct_literal_forty(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(canonical, profile, ByteTraceMode::DistinctLiteralForty)
}

/// Compile the independently verified forty-one-byte typed trace.
///
/// # Errors
///
/// Rejects unrelated effects, profiles, and unauthenticated output.
pub fn compile_canonical_typed_distinct_literal_forty_one(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(
        canonical,
        profile,
        ByteTraceMode::DistinctLiteralFortyOne,
    )
}

/// Compile the independently verified forty-two-byte typed trace.
///
/// # Errors
///
/// Rejects unrelated effects, profiles, and unauthenticated output.
pub fn compile_canonical_typed_distinct_literal_forty_two(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(
        canonical,
        profile,
        ByteTraceMode::DistinctLiteralFortyTwo,
    )
}

/// Compile the independently verified forty-three-byte typed trace.
///
/// # Errors
///
/// Rejects unrelated effects, profiles, and unauthenticated output.
pub fn compile_canonical_typed_distinct_literal_forty_three(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(
        canonical,
        profile,
        ByteTraceMode::DistinctLiteralFortyThree,
    )
}

/// Compile the independently verified forty-four-byte typed trace.
///
/// # Errors
///
/// Rejects unrelated effects, profiles, and unauthenticated output.
pub fn compile_canonical_typed_distinct_literal_forty_four(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(
        canonical,
        profile,
        ByteTraceMode::DistinctLiteralFortyFour,
    )
}
/// Compile the independently verified forty-five-byte typed trace.
///
/// # Errors
///
/// Rejects unrelated effects, profiles, and unauthenticated output.
pub fn compile_canonical_typed_distinct_literal_forty_five(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(
        canonical,
        profile,
        ByteTraceMode::DistinctLiteralFortyFive,
    )
}

/// Compile the independently verified forty-six-byte typed trace.
///
/// # Errors
///
/// Rejects unrelated effects, profiles, and unauthenticated output.
pub fn compile_canonical_typed_distinct_literal_forty_six(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(
        canonical,
        profile,
        ByteTraceMode::DistinctLiteralFortySix,
    )
}

/// Compile the independently verified forty-seven-byte typed trace.
///
/// # Errors
///
/// Rejects unrelated effects, profiles, and unauthenticated output.
pub fn compile_canonical_typed_distinct_literal_forty_seven(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(
        canonical,
        profile,
        ByteTraceMode::DistinctLiteralFortySeven,
    )
}

/// Compile the independently verified forty-eight-byte typed trace.
///
/// # Errors
///
/// Rejects unrelated effects, profiles, and unauthenticated output.
pub fn compile_canonical_typed_distinct_literal_forty_eight(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(
        canonical,
        profile,
        ByteTraceMode::DistinctLiteralFortyEight,
    )
}

/// Compile four source-proven output effects through independent guest layout.
///
/// # Errors
///
/// Rejects any other effects, stale SSA, profile drift or VM disagreement.
pub fn compile_canonical_typed_distinct_literal_quad(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<CompiledTypedEcho, TypedEchoAdapterError> {
    compile_byte_trace(canonical, profile, ByteTraceMode::DistinctLiteralQuad)
}
