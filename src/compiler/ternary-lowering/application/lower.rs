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
//   - Fail-closed lowering of admitted typed-IR semantic projections.
// - Must-Not:
//   - Parse C, serialize a target wire format, choose layout, or encode
//     Malbolge.
// - Allows:
//   - Inputs: explicit validated typed-IR projection records.
//   - Outputs: provenance-preserving pre-layout ternary programs.
//   - Side effects: returned compiler-value allocation only.
// - Split-When:
//   - Another operation family requires independent lowering policy.
// - Merge-When:
//   - Another application module owns this exact projection-to-ternary
//     boundary.
// - Summary:
//   - Lowers initial scalar and successful byte-effect semantics to target IR.
// - Description:
//   - The implemented slice remains closed and rejects every other shape.
// - Usage:
//   - Called after upstream typed-IR admission and explicit semantic
//     projection.
// - Defaults:
//   - Unsupported valid semantics fail explicitly rather than being
//     approximated.
//

//! Fail-closed typed-IR projection to pre-layout ternary lowering.

use std::collections::{BTreeMap, BTreeSet};

use super::input::{
    InputBlock, InputFunction, InputInstruction, InputOrderedComparison,
    InputScalarType, InputSourceSpan, InputTerminator, TypedIrInput,
};
use super::model::{
    TernaryFunction, TernaryI32Scalar, TernaryOperation, TernaryProgram,
    TernarySourcePosition, TernarySourceSpan, TernaryU8Scalar,
    TernaryU16Scalar,
};

const ABI_ID: &str = "malbolge-c32-v1";
const TARGET_PROFILE: &str = "malbolge-2026";
const TYPED_IR_VERSION: u16 = 1;

type Binary32Input = (u32, u32, u32, InputSourceSpan, InputScalarType);
type ByteInput = (u32, InputSourceSpan, InputScalarType);
type NarrowConstantInput<'input> =
    (&'input [u8], u32, InputSourceSpan, InputScalarType);
type ConstantI32Input<'input> =
    (u16, &'input [u8], u32, InputSourceSpan, InputScalarType);
type TruncateInput = (u32, InputSourceSpan, InputScalarType, u32);
type SourceCoordinatesByByte = BTreeMap<u32, (u32, u32)>;
// Local proof records, not runtime guest state.
type ProvenWord = (u32, InputScalarType, u32);
type WordOperands = (u32, u32, u32, InputScalarType);
type ProvenBoolean = (u32, bool);
type ProvenWordTable = BTreeMap<u32, (InputScalarType, u32)>;
type LiteralCastIdentity = (u32, u32, InputScalarType, LiteralCastKind);
// Pure, total word operations can prove two distinct SSA results equal.
type PureWordSignature = (InputScalarType, PureWordOperation, u32, u32);

#[derive(Clone, Copy, Eq, PartialEq)]
enum PureWordOperation {
    And,
    Or,
    Xor,
}

#[derive(Clone, Copy)]
enum Bitwise32Kind {
    And,
    Or,
    Xor,
}

#[derive(Clone, Copy)]
enum Arithmetic32Kind {
    Add,
    DivideSigned,
    DivideUnsigned,
    Multiply,
    RemainderSigned,
    RemainderUnsigned,
    ShiftLeft,
    ShiftRightArithmetic,
    ShiftRightLogical,
    Subtract,
}

// This proof-local shape is not an executable cast or target operation.
#[derive(Clone, Copy)]
enum LiteralCastKind {
    Bitcast,
    SignExtend,
    Truncate,
    ZeroExtend,
}

#[derive(Clone, Copy)]
enum ProofComparison {
    Equal,
    NotEqual,
    Ordered(InputOrderedComparison),
}

impl ProofComparison {
    const fn compare_words(self, left: u32, right: u32) -> bool {
        let signed_left = i32::from_le_bytes(left.to_le_bytes());
        let signed_right = i32::from_le_bytes(right.to_le_bytes());
        match self {
            Self::Equal => left == right,
            Self::NotEqual => left != right,
            Self::Ordered(InputOrderedComparison::Signed) => {
                signed_left < signed_right
            },
            Self::Ordered(InputOrderedComparison::SignedEqual) => {
                signed_left <= signed_right
            },
            Self::Ordered(InputOrderedComparison::Unsigned) => left < right,
            Self::Ordered(InputOrderedComparison::UnsignedEqual) => {
                left <= right
            },
        }
    }

    const fn equal_outcome(self) -> bool {
        matches!(
            self,
            Self::Equal
                | Self::Ordered(
                    InputOrderedComparison::SignedEqual
                        | InputOrderedComparison::UnsignedEqual
                )
        )
    }

    const fn required_kind(self) -> Option<InputScalarType> {
        match self {
            Self::Equal | Self::NotEqual => None,
            Self::Ordered(
                InputOrderedComparison::Signed
                | InputOrderedComparison::SignedEqual,
            ) => Some(InputScalarType::I32),
            Self::Ordered(
                InputOrderedComparison::Unsigned
                | InputOrderedComparison::UnsignedEqual,
            ) => Some(InputScalarType::U32),
        }
    }
}

struct ComparisonProof {
    left: u32,
    operation: ProofComparison,
    result: u32,
    right: u32,
}

#[derive(Default)]
struct StaticSelectionProof {
    constants: BTreeMap<u32, bool>,
    defined_bools: BTreeSet<u32>,
    literal_words: ProvenWordTable,
    pure_word_signatures: BTreeMap<u32, PureWordSignature>,
}

#[derive(Default)]
pub(super) struct LoweringState {
    // The unlinked CFG has an independent dense-SSA proof and may visit
    // dominating definitions in an order different from numeric SSA IDs.
    allow_out_of_order_values: bool,
    bools: BTreeSet<u32>,
    bytes: BTreeSet<u32>,
    signed: BTreeSet<u32>,
    signed_bytes: BTreeSet<u32>,
    signed_halves: BTreeSet<u32>,
    unsigned: BTreeSet<u32>,
    unsigned_halves: BTreeSet<u32>,
}

impl LoweringState {
    pub(super) fn define_phi(
        &mut self,
        result: u32,
        kind: InputScalarType,
    ) -> Result<(), TernaryLoweringError> {
        ensure_new_value(self, result)?;
        let inserted = match kind {
            InputScalarType::Bool => self.bools.insert(result),
            InputScalarType::I8 => self.signed_bytes.insert(result),
            InputScalarType::I16 => self.signed_halves.insert(result),
            InputScalarType::I32 => self.signed.insert(result),
            InputScalarType::U8 => self.bytes.insert(result),
            InputScalarType::U16 => self.unsigned_halves.insert(result),
            InputScalarType::U32 => self.unsigned.insert(result),
            InputScalarType::Other | InputScalarType::Void => {
                return Err(TernaryLoweringError::UnsupportedInstruction);
            },
        };
        debug_assert!(inserted, "new phi SSA value already preflighted");
        Ok(())
    }

    pub(super) fn for_dynamic_cfg() -> Self {
        Self {
            allow_out_of_order_values: true,
            ..Self::default()
        }
    }

    pub(super) fn has_kind(&self, value: u32, kind: InputScalarType) -> bool {
        match kind {
            InputScalarType::Bool => self.bools.contains(&value),
            InputScalarType::I32 => self.signed.contains(&value),
            InputScalarType::U32 => self.unsigned.contains(&value),
            InputScalarType::U8 => self.bytes.contains(&value),
            InputScalarType::I8 => self.signed_bytes.contains(&value),
            InputScalarType::I16 => self.signed_halves.contains(&value),
            InputScalarType::U16 => self.unsigned_halves.contains(&value),
            InputScalarType::Other | InputScalarType::Void => false,
        }
    }
}

impl StaticSelectionProof {
    fn observe_instruction(&mut self, instruction: &InputInstruction) {
        if let Some(result) = projected_boolean_definition(instruction) {
            _ = self.defined_bools.insert(result);
        }
        if let InputInstruction::ConstantInteger {
            bit_width: 1,
            little_endian,
            result,
            type_kind: InputScalarType::Bool,
            ..
        } = instruction
            && let &[value @ 0..=1] = little_endian.as_slice()
        {
            _ = self.constants.insert(*result, value == 1);
        }
        self.observe_word(instruction);
        if let Some((result, signature)) = pure_word_signature(instruction) {
            _ = self.pure_word_signatures.insert(result, signature);
        }
        if let Some((result, value)) = proven_reflexive_comparison(instruction)
            .or_else(|| {
                proven_literal_comparison(instruction, &self.literal_words)
            })
            .or_else(|| {
                proven_equal_pure_word_comparison(
                    instruction,
                    &self.pure_word_signatures,
                )
            })
        {
            _ = self.constants.insert(result, value);
        }
        if let Some((result, value)) =
            proven_literal_word_truth(instruction, &self.literal_words)
        {
            _ = self.constants.insert(result, value);
        }
        if let Some((result, kind, bits)) =
            proven_literal_boolean_to_signed(instruction, &self.constants)
        {
            _ = self.literal_words.insert(result, (kind, bits));
        }
    }

    fn observe_word(&mut self, instruction: &InputInstruction) {
        if let Some((result, kind, bits)) = proven_literal_integer(instruction)
        {
            _ = self.literal_words.insert(result, (kind, bits));
        }
        if let Some((result, kind, bits)) =
            proven_literal_word_alu(instruction, &self.literal_words)
        {
            _ = self.literal_words.insert(result, (kind, bits));
        }
        if let Some((result, kind, bits)) =
            proven_self_annihilating_word_alu(instruction)
        {
            _ = self.literal_words.insert(result, (kind, bits));
        }
        if let Some((result, kind, bits)) =
            proven_absorbing_word_alu(instruction, &self.literal_words)
        {
            _ = self.literal_words.insert(result, (kind, bits));
        }
        if let Some((result, kind, bits)) =
            proven_literal_integer_cast(instruction, &self.literal_words)
        {
            _ = self.literal_words.insert(result, (kind, bits));
        }
    }
}

/// Stable failures for the implemented ternary lowering slice.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TernaryLoweringError {
    /// Inbound projection identity or SSA structure is malformed.
    InvalidProjection,
    /// A function shape is outside the implemented lowering slice.
    UnsupportedFunction,
    /// A typed instruction is outside the implemented lowering slice.
    UnsupportedInstruction,
    /// Module-level state is outside the implemented lowering slice.
    UnsupportedModule,
    /// The return terminator is outside the implemented lowering slice.
    UnsupportedTerminator,
}

pub(super) const fn copy_span(span: InputSourceSpan) -> TernarySourceSpan {
    TernarySourceSpan {
        begin: TernarySourcePosition {
            byte: span.begin.byte,
            column: span.begin.column,
            line: span.begin.line,
        },
        end: TernarySourcePosition {
            byte: span.end.byte,
            column: span.end.column,
            line: span.end.line,
        },
    }
}

pub(super) const fn valid_projection_span(span: InputSourceSpan) -> bool {
    let begin = span.begin;
    let end = span.end;
    if begin.line == 0
        || begin.column == 0
        || end.line == 0
        || end.column == 0
        || begin.byte > end.byte
    {
        return false;
    }
    if begin.byte == end.byte {
        return begin.line == end.line && begin.column == end.column;
    }
    begin.line < end.line
        || (begin.line == end.line && begin.column <= end.column)
}

const fn projection_position_precedes(
    before: super::input::InputSourcePosition,
    after: super::input::InputSourcePosition,
) -> bool {
    if before.byte > after.byte {
        return false;
    }
    // One byte offset has exactly one normalized source coordinate.
    if before.byte == after.byte {
        return before.line == after.line && before.column == after.column;
    }
    before.line < after.line
        || (before.line == after.line && before.column <= after.column)
}

pub(super) const fn projection_span_contains(
    parent: InputSourceSpan,
    child: InputSourceSpan,
) -> bool {
    projection_position_precedes(parent.begin, child.begin)
        && projection_position_precedes(child.end, parent.end)
}

pub(super) const fn projected_instruction_span(
    instruction: &InputInstruction,
) -> Option<InputSourceSpan> {
    match instruction {
        InputInstruction::BinaryAdd { span, .. }
        | InputInstruction::BinaryAnd { span, .. }
        | InputInstruction::BinaryDivideSigned { span, .. }
        | InputInstruction::BinaryDivideUnsigned { span, .. }
        | InputInstruction::BinaryMultiply { span, .. }
        | InputInstruction::BinaryOr { span, .. }
        | InputInstruction::BinaryRemainderSigned { span, .. }
        | InputInstruction::BinaryRemainderUnsigned { span, .. }
        | InputInstruction::BinaryShiftLeft { span, .. }
        | InputInstruction::BinaryShiftRightArithmetic { span, .. }
        | InputInstruction::BinaryShiftRightLogical { span, .. }
        | InputInstruction::BinarySubtract { span, .. }
        | InputInstruction::BinaryXor { span, .. }
        | InputInstruction::BoolToSigned { span, .. }
        | InputInstruction::ByteInput { span, .. }
        | InputInstruction::Getchar { span, .. }
        | InputInstruction::ByteOutput { span, .. }
        | InputInstruction::CompareEqual { span, .. }
        | InputInstruction::CompareNotEqual { span, .. }
        | InputInstruction::CompareOrdered { span, .. }
        | InputInstruction::ConstantInteger { span, .. }
        | InputInstruction::IntegerBitcast { span, .. }
        | InputInstruction::IntegerToBool { span, .. }
        | InputInstruction::SignExtendI8ToI32 { span, .. }
        | InputInstruction::TruncateInteger { span, .. }
        | InputInstruction::ZeroExtendInteger { span, .. } => Some(*span),
        InputInstruction::Unsupported => None,
    }
}

fn register_projection_span(
    observed: &mut SourceCoordinatesByByte,
    span: InputSourceSpan,
) -> bool {
    for point in [span.begin, span.end] {
        let coordinate = (point.line, point.column);
        if let Some(previous) = observed.insert(point.byte, coordinate)
            && previous != coordinate
        {
            return false;
        }
    }
    true
}

pub(super) fn validate_projection_spans(
    function: &InputFunction,
) -> Result<(), TernaryLoweringError> {
    let mut observed = BTreeMap::new();
    validate_projection_spans_into(function, &mut observed)
}

fn validate_projection_spans_into(
    function: &InputFunction,
    observed: &mut SourceCoordinatesByByte,
) -> Result<(), TernaryLoweringError> {
    if !valid_projection_span(function.span)
        || !register_projection_span(observed, function.span)
    {
        return Err(TernaryLoweringError::InvalidProjection);
    }
    if function.blocks.is_empty() {
        return Err(TernaryLoweringError::UnsupportedFunction);
    }
    for block in &function.blocks {
        let term_span = match block.terminator {
            InputTerminator::Return { span, .. }
            | InputTerminator::Jump { span, .. }
            | InputTerminator::Branch { span, .. } => Some(span),
            InputTerminator::Unsupported => None,
        };
        if let Some(span) = term_span
            && (!valid_projection_span(span)
                || !projection_span_contains(function.span, span)
                || !register_projection_span(observed, span))
        {
            return Err(TernaryLoweringError::InvalidProjection);
        }
        for instruction in &block.instructions {
            if let Some(span) = projected_instruction_span(instruction)
                && (!valid_projection_span(span)
                    || !projection_span_contains(function.span, span)
                    || !register_projection_span(observed, span))
            {
                return Err(TernaryLoweringError::InvalidProjection);
            }
        }
    }
    Ok(())
}

// Validate the whole projected CFG before selecting a path. Even an untaken
// arm must be structurally valid: no orphan, malformed edge, phi merge, or
// cycle may hide behind a compile-time Boolean. Runtime-dependent choices
// have no lowering in the current target operation model.
fn static_incoming_degrees(
    function: &InputFunction,
) -> Result<Vec<usize>, TernaryLoweringError> {
    let count = function.blocks.len();
    if function.parameter_count != 0 || count == 0 {
        return Err(TernaryLoweringError::UnsupportedFunction);
    }
    let mut incoming = vec![0usize; count];
    let mut reachable = BTreeSet::new();
    let mut pending = vec![function.entry];
    while let Some(id) = pending.pop() {
        let index = usize::try_from(id)
            .map_err(|_error| TernaryLoweringError::UnsupportedFunction)?;
        let block = function
            .blocks
            .get(index)
            .ok_or(TernaryLoweringError::UnsupportedFunction)?;
        if block.id != id || block.phi_count != 0 {
            return Err(TernaryLoweringError::UnsupportedFunction);
        }
        if !reachable.insert(id) {
            continue;
        }
        let targets = projected_successors(block.terminator)?;
        for target in targets {
            let target_index = usize::try_from(target)
                .map_err(|_error| TernaryLoweringError::UnsupportedFunction)?;
            let degree = incoming
                .get_mut(target_index)
                .ok_or(TernaryLoweringError::UnsupportedFunction)?;
            *degree = degree
                .checked_add(1)
                .ok_or(TernaryLoweringError::UnsupportedFunction)?;
            pending.push(target);
        }
    }
    if reachable.len() != count {
        return Err(TernaryLoweringError::UnsupportedFunction);
    }
    Ok(incoming)
}

pub(super) fn projected_successors(
    terminator: InputTerminator,
) -> Result<Vec<u32>, TernaryLoweringError> {
    match terminator {
        InputTerminator::Jump { target, .. } => Ok(vec![target]),
        InputTerminator::Branch {
            false_target,
            true_target,
            ..
        } if false_target == true_target => Ok(vec![true_target]),
        InputTerminator::Branch {
            false_target,
            true_target,
            ..
        } => Ok(vec![false_target, true_target]),
        InputTerminator::Return { .. } => Ok(Vec::new()),
        InputTerminator::Unsupported => {
            Err(TernaryLoweringError::UnsupportedTerminator)
        },
    }
}

fn validate_static_cfg(
    function: &InputFunction,
) -> Result<(), TernaryLoweringError> {
    let mut incoming = static_incoming_degrees(function)?;
    let mut zero_degree = incoming
        .iter()
        .enumerate()
        .filter_map(|(index, degree)| (*degree == 0).then_some(index))
        .collect::<Vec<_>>();
    let mut consumed = 0usize;
    while let Some(index) = zero_degree.pop() {
        consumed = consumed
            .checked_add(1)
            .ok_or(TernaryLoweringError::UnsupportedFunction)?;
        let block = function
            .blocks
            .get(index)
            .ok_or(TernaryLoweringError::UnsupportedFunction)?;
        let targets = projected_successors(block.terminator)?;
        for target in targets {
            let target_index = usize::try_from(target)
                .map_err(|_error| TernaryLoweringError::UnsupportedFunction)?;
            let degree = incoming
                .get_mut(target_index)
                .ok_or(TernaryLoweringError::UnsupportedFunction)?;
            *degree = degree
                .checked_sub(1)
                .ok_or(TernaryLoweringError::UnsupportedFunction)?;
            if *degree == 0 {
                zero_degree.push(target_index);
            }
        }
    }
    if consumed != function.blocks.len() {
        return Err(TernaryLoweringError::UnsupportedFunction);
    }
    Ok(())
}

// A branch with coincident successors needs no Boolean evaluation to choose
// control flow, but its operand must still be a defined Boolean SSA value.
// Later lowering validates its defining instruction and emits any guest work.
const fn projected_boolean_definition(
    instruction: &InputInstruction,
) -> Option<u32> {
    let (InputInstruction::ConstantInteger {
        bit_width: 1,
        result,
        type_kind: InputScalarType::Bool,
        ..
    }
    | InputInstruction::CompareEqual {
        result,
        type_kind: InputScalarType::Bool,
        ..
    }
    | InputInstruction::CompareNotEqual {
        result,
        type_kind: InputScalarType::Bool,
        ..
    }
    | InputInstruction::CompareOrdered {
        result,
        type_kind: InputScalarType::Bool,
        ..
    }
    | InputInstruction::IntegerToBool {
        result,
        type_kind: InputScalarType::Bool,
        ..
    }) = instruction
    else {
        return None;
    };
    Some(*result)
}

// Only typed exact literals can settle comparison-driven CFG choices. Keep
// their complete bit patterns; input-derived SSA and arithmetic are never
// evaluated by this static selector. The ordinary lowerer still validates and
// emits every selected comparison as a guest target operation.
fn proven_literal_integer(
    instruction: &InputInstruction,
) -> Option<ProvenWord> {
    let InputInstruction::ConstantInteger {
        bit_width,
        little_endian,
        result,
        type_kind,
        ..
    } = instruction
    else {
        return None;
    };
    let bits = match (*bit_width, *type_kind, little_endian.as_slice()) {
        (8, InputScalarType::I8 | InputScalarType::U8, &[byte]) => {
            u32::from(byte)
        },
        (16, InputScalarType::I16 | InputScalarType::U16, &[lo, hi]) => {
            u32::from(u16::from_le_bytes([lo, hi]))
        },
        (
            32,
            InputScalarType::I32 | InputScalarType::U32,
            &[first, second, third, fourth],
        ) => u32::from_le_bytes([first, second, third, fourth]),
        _ => return None,
    };
    Some((*result, *type_kind, bits))
}

// Distinct SSA results of identical typed, total bitwise operations are
// equal for every live input. Commutativity lets operands appear in either
// order; the proof includes both operand identities and signedness, and the
// normal lowerer still checks types and retains both guest operations.
fn pure_word_signature(
    instruction: &InputInstruction,
) -> Option<(u32, PureWordSignature)> {
    let (InputInstruction::BinaryAnd {
        left,
        right,
        result,
        type_kind: kind,
        ..
    }
    | InputInstruction::BinaryOr {
        left,
        right,
        result,
        type_kind: kind,
        ..
    }
    | InputInstruction::BinaryXor {
        left,
        right,
        result,
        type_kind: kind,
        ..
    }) = instruction
    else {
        return None;
    };
    let operation = if matches!(instruction, InputInstruction::BinaryAnd { .. })
    {
        PureWordOperation::And
    } else if matches!(instruction, InputInstruction::BinaryOr { .. }) {
        PureWordOperation::Or
    } else {
        PureWordOperation::Xor
    };
    matches!(kind, InputScalarType::I32 | InputScalarType::U32).then_some((
        *result,
        (*kind, operation, (*left).min(*right), (*left).max(*right)),
    ))
}

const fn comparison_proof(
    instruction: &InputInstruction,
) -> Option<ComparisonProof> {
    let (InputInstruction::CompareEqual {
        left,
        result,
        right,
        type_kind: InputScalarType::Bool,
        ..
    }
    | InputInstruction::CompareNotEqual {
        left,
        result,
        right,
        type_kind: InputScalarType::Bool,
        ..
    }
    | InputInstruction::CompareOrdered {
        left,
        result,
        right,
        type_kind: InputScalarType::Bool,
        ..
    }) = instruction
    else {
        return None;
    };
    let operation =
        if let InputInstruction::CompareOrdered { operation, .. } = instruction
        {
            ProofComparison::Ordered(*operation)
        } else if matches!(instruction, InputInstruction::CompareEqual { .. }) {
            ProofComparison::Equal
        } else {
            ProofComparison::NotEqual
        };
    Some(ComparisonProof {
        left: *left,
        operation,
        result: *result,
        right: *right,
    })
}

fn proven_equal_pure_word_comparison(
    instruction: &InputInstruction,
    signatures: &BTreeMap<u32, PureWordSignature>,
) -> Option<ProvenBoolean> {
    let proof = comparison_proof(instruction)?;
    if proof.left == proof.right {
        return None;
    }
    let first = signatures.get(&proof.left)?;
    let second = signatures.get(&proof.right)?;
    (first == second
        && proof
            .operation
            .required_kind()
            .is_none_or(|kind| kind == first.0))
    .then_some((proof.result, proof.operation.equal_outcome()))
}

// Integer comparison is reflexive for an identical SSA word, including a
// live guest value. The ordinary lowerer still checks its exact scalar type
// and emits the original comparison; distinct guest inputs are not equated.
const fn proven_reflexive_comparison(
    instruction: &InputInstruction,
) -> Option<ProvenBoolean> {
    let Some(proof) = comparison_proof(instruction) else {
        return None;
    };
    if proof.left == proof.right {
        Some((proof.result, proof.operation.equal_outcome()))
    } else {
        None
    }
}

fn proven_literal_comparison(
    instruction: &InputInstruction,
    words: &ProvenWordTable,
) -> Option<ProvenBoolean> {
    let proof = comparison_proof(instruction)?;
    let &(left_kind, left_bits) = words.get(&proof.left)?;
    let &(right_kind, right_bits) = words.get(&proof.right)?;
    if left_kind != right_kind
        || !matches!(left_kind, InputScalarType::I32 | InputScalarType::U32)
    {
        return None;
    }
    if proof
        .operation
        .required_kind()
        .is_some_and(|required| required != left_kind)
    {
        return None;
    }
    let chosen = proof.operation.compare_words(left_bits, right_bits);
    Some((proof.result, chosen))
}

// Same-SSA XOR and subtraction are zero for every 32-bit bit pattern.
// Unlike ordinary literal propagation, their operand can be a live guest
// value: the proof uses only a typed identity, never the input's value.
// These operations are total for x ^ x and x - x, even for signed INT_MIN.
// Later instruction lowering still checks the operand's definition/type and
// retains the original guest ALU operation in the emitted target stream.
const fn proven_self_annihilating_word_alu(
    instruction: &InputInstruction,
) -> Option<ProvenWord> {
    let (InputInstruction::BinaryXor {
        left,
        right,
        result,
        type_kind: kind,
        ..
    }
    | InputInstruction::BinarySubtract {
        left,
        right,
        result,
        type_kind: kind,
        ..
    }) = instruction
    else {
        return None;
    };
    if *left == *right
        && matches!(kind, InputScalarType::I32 | InputScalarType::U32)
    {
        Some((*result, *kind, 0))
    } else {
        None
    }
}

// For 32-bit words, zero absorbs AND and multiplication; an all-ones
// word absorbs OR. Only the absorbing operand must be source-proven.
// A live guest input can supply the other operand without host evaluation.
// The ordinary lowerer still emits the ALU operation and validates both SSA
// operands and their exact types before any target state is published.
fn proven_absorbing_word_alu(
    instruction: &InputInstruction,
    words: &ProvenWordTable,
) -> Option<ProvenWord> {
    let (InputInstruction::BinaryAnd {
        left,
        right,
        result,
        type_kind: kind,
        ..
    }
    | InputInstruction::BinaryMultiply {
        left,
        right,
        result,
        type_kind: kind,
        ..
    }
    | InputInstruction::BinaryOr {
        left,
        right,
        result,
        type_kind: kind,
        ..
    }) = instruction
    else {
        return None;
    };
    let absorbing = if matches!(instruction, InputInstruction::BinaryOr { .. })
    {
        u32::MAX
    } else {
        0
    };
    if !matches!(kind, InputScalarType::I32 | InputScalarType::U32) {
        return None;
    }
    let known_absorbing = |value: &u32| {
        words.get(value).is_some_and(|&(word_kind, bits)| {
            word_kind == *kind && bits == absorbing
        })
    };
    if known_absorbing(left) || known_absorbing(right) {
        Some((*result, *kind, absorbing))
    } else {
        None
    }
}

// Preserve exact 32-bit literal arithmetic chains for static CFG selection.
// Signed overflow and zero divisors cannot prove a successor; unsigned
// addition/multiplication wrap, while shift counts must be below 32.
// This is control selection only: the selected path still emits each target
// ALU instruction, and no guest-derived operand is inspected on the host.
fn proven_literal_word_alu(
    instruction: &InputInstruction,
    words: &ProvenWordTable,
) -> Option<ProvenWord> {
    let (left, right, result, kind) = literal_bitwise_operands(instruction)
        .or_else(|| literal_divrem_shift_operands(instruction))?;
    if !matches!(kind, InputScalarType::I32 | InputScalarType::U32) {
        return None;
    }
    let &(left_kind, left_bits) = words.get(&left)?;
    let &(right_kind, right_bits) = words.get(&right)?;
    if left_kind != kind || right_kind != kind {
        return None;
    }
    let bits = literal_alu_bits(instruction, kind, left_bits, right_bits)?;
    Some((result, kind, bits))
}

const fn literal_bitwise_operands(
    instruction: &InputInstruction,
) -> Option<WordOperands> {
    let (InputInstruction::BinaryAnd {
        left,
        right,
        result,
        type_kind,
        ..
    }
    | InputInstruction::BinaryOr {
        left,
        right,
        result,
        type_kind,
        ..
    }
    | InputInstruction::BinaryXor {
        left,
        right,
        result,
        type_kind,
        ..
    }
    | InputInstruction::BinaryAdd {
        left,
        right,
        result,
        type_kind,
        ..
    }
    | InputInstruction::BinarySubtract {
        left,
        right,
        result,
        type_kind,
        ..
    }
    | InputInstruction::BinaryMultiply {
        left,
        right,
        result,
        type_kind,
        ..
    }) = instruction
    else {
        return None;
    };
    Some((*left, *right, *result, *type_kind))
}

const fn literal_divrem_shift_operands(
    instruction: &InputInstruction,
) -> Option<WordOperands> {
    let (InputInstruction::BinaryDivideSigned {
        left,
        right,
        result,
        type_kind,
        ..
    }
    | InputInstruction::BinaryRemainderSigned {
        left,
        right,
        result,
        type_kind,
        ..
    }
    | InputInstruction::BinaryDivideUnsigned {
        left,
        right,
        result,
        type_kind,
        ..
    }
    | InputInstruction::BinaryRemainderUnsigned {
        left,
        right,
        result,
        type_kind,
        ..
    }
    | InputInstruction::BinaryShiftLeft {
        left,
        right,
        result,
        type_kind,
        ..
    }
    | InputInstruction::BinaryShiftRightLogical {
        left,
        right,
        result,
        type_kind,
        ..
    }
    | InputInstruction::BinaryShiftRightArithmetic {
        left,
        right,
        result,
        type_kind,
        ..
    }) = instruction
    else {
        return None;
    };
    Some((*left, *right, *result, *type_kind))
}

fn literal_alu_bits(
    instruction: &InputInstruction,
    kind: InputScalarType,
    left: u32,
    right: u32,
) -> Option<u32> {
    if matches!(instruction, InputInstruction::BinaryAnd { .. }) {
        return Some(left & right);
    }
    if matches!(instruction, InputInstruction::BinaryOr { .. }) {
        return Some(left | right);
    }
    if matches!(instruction, InputInstruction::BinaryXor { .. }) {
        return Some(left ^ right);
    }
    match kind {
        InputScalarType::I32 => signed_literal_alu(instruction, left, right),
        InputScalarType::U32 => unsigned_literal_alu(instruction, left, right),
        InputScalarType::Bool
        | InputScalarType::I8
        | InputScalarType::I16
        | InputScalarType::Other
        | InputScalarType::U8
        | InputScalarType::U16
        | InputScalarType::Void => None,
    }
}

fn signed_literal_alu(
    instruction: &InputInstruction,
    left_bits: u32,
    right_bits: u32,
) -> Option<u32> {
    let left = i32::from_le_bytes(left_bits.to_le_bytes());
    let right = i32::from_le_bytes(right_bits.to_le_bytes());
    let result = signed_basic_arithmetic(instruction, left, right)
        .or_else(|| signed_literal_divrem(instruction, left, right))
        .or_else(|| signed_literal_shift(instruction, left, right_bits))?;
    Some(u32::from_le_bytes(result.to_le_bytes()))
}

const fn signed_basic_arithmetic(
    instruction: &InputInstruction,
    left: i32,
    right: i32,
) -> Option<i32> {
    if matches!(instruction, InputInstruction::BinaryAdd { .. }) {
        left.checked_add(right)
    } else if matches!(instruction, InputInstruction::BinarySubtract { .. }) {
        left.checked_sub(right)
    } else if matches!(instruction, InputInstruction::BinaryMultiply { .. }) {
        left.checked_mul(right)
    } else {
        None
    }
}

const fn signed_literal_divrem(
    instruction: &InputInstruction,
    left: i32,
    right: i32,
) -> Option<i32> {
    if matches!(instruction, InputInstruction::BinaryDivideSigned { .. }) {
        left.checked_div(right)
    } else if matches!(
        instruction,
        InputInstruction::BinaryRemainderSigned { .. }
    ) {
        left.checked_rem(right)
    } else {
        None
    }
}

fn signed_literal_shift(
    instruction: &InputInstruction,
    left: i32,
    right: u32,
) -> Option<i32> {
    if matches!(instruction, InputInstruction::BinaryShiftLeft { .. })
        && left >= 0
        && right < 32
    {
        // Signed left shift is defined only for a representable nonnegative
        // result.
        i32::try_from(i64::from(left) << right).ok()
    } else if matches!(
        instruction,
        InputInstruction::BinaryShiftRightArithmetic { .. }
    ) && left >= 0
    {
        // Negative signed right shift is implementation-defined in C.
        left.checked_shr(right)
    } else {
        None
    }
}

fn unsigned_literal_alu(
    instruction: &InputInstruction,
    left: u32,
    right: u32,
) -> Option<u32> {
    unsigned_basic_arithmetic(instruction, left, right)
        .or_else(|| unsigned_literal_divrem_shift(instruction, left, right))
}

const fn unsigned_basic_arithmetic(
    instruction: &InputInstruction,
    left: u32,
    right: u32,
) -> Option<u32> {
    if matches!(instruction, InputInstruction::BinaryAdd { .. }) {
        Some(left.wrapping_add(right))
    } else if matches!(instruction, InputInstruction::BinarySubtract { .. }) {
        Some(left.wrapping_sub(right))
    } else if matches!(instruction, InputInstruction::BinaryMultiply { .. }) {
        Some(left.wrapping_mul(right))
    } else {
        None
    }
}

const fn unsigned_literal_divrem_shift(
    instruction: &InputInstruction,
    left: u32,
    right: u32,
) -> Option<u32> {
    if matches!(instruction, InputInstruction::BinaryDivideUnsigned { .. }) {
        left.checked_div(right)
    } else if matches!(
        instruction,
        InputInstruction::BinaryRemainderUnsigned { .. }
    ) {
        left.checked_rem(right)
    } else if matches!(instruction, InputInstruction::BinaryShiftLeft { .. }) {
        left.checked_shl(right)
    } else if matches!(
        instruction,
        InputInstruction::BinaryShiftRightLogical { .. }
    ) {
        left.checked_shr(right)
    } else {
        None
    }
}

const fn literal_integer_width(kind: InputScalarType) -> Option<u32> {
    match kind {
        InputScalarType::I8 | InputScalarType::U8 => Some(8u32),
        InputScalarType::I16 | InputScalarType::U16 => Some(16u32),
        InputScalarType::I32 | InputScalarType::U32 => Some(32u32),
        InputScalarType::Bool
        | InputScalarType::Other
        | InputScalarType::Void => None,
    }
}

const fn literal_cast_identity(
    instruction: &InputInstruction,
) -> Option<LiteralCastIdentity> {
    let (value, result, kind, cast) =
        if let InputInstruction::IntegerBitcast {
            value,
            result,
            type_kind,
            ..
        } = instruction
        {
            (value, result, type_kind, LiteralCastKind::Bitcast)
        } else if let InputInstruction::SignExtendI8ToI32 {
            value,
            result,
            type_kind,
            ..
        } = instruction
        {
            (value, result, type_kind, LiteralCastKind::SignExtend)
        } else if let InputInstruction::ZeroExtendInteger {
            value,
            result,
            type_kind,
            ..
        } = instruction
        {
            (value, result, type_kind, LiteralCastKind::ZeroExtend)
        } else if let InputInstruction::TruncateInteger {
            value,
            result,
            type_kind,
            ..
        } = instruction
        {
            (value, result, type_kind, LiteralCastKind::Truncate)
        } else {
            return None;
        };
    Some((*value, *result, *kind, cast))
}

// Only exact, typed constant integral casts may propagate a known bit
// pattern into static CFG selection. Preserve C integer widths and bitcasts;
// narrowing drops high bits, while signed extension copies the sign bit.
// The target operation remains in the guest stream and invalid casts are
// refused by the normal lowerer rather than silently proven here.
fn proven_literal_integer_cast(
    instruction: &InputInstruction,
    words: &ProvenWordTable,
) -> Option<ProvenWord> {
    let (value, result, kind, cast) = literal_cast_identity(instruction)?;
    let &(source_kind, source_bits) = words.get(&value)?;
    let source_width = literal_integer_width(source_kind)?;
    let target_width = literal_integer_width(kind)?;
    let valid = match cast {
        LiteralCastKind::Bitcast => source_width == target_width,
        LiteralCastKind::SignExtend => matches!(
            (source_kind, kind),
            (
                InputScalarType::I8,
                InputScalarType::I16 | InputScalarType::I32
            ) | (InputScalarType::I16, InputScalarType::I32)
        ),
        LiteralCastKind::ZeroExtend => matches!(
            (source_kind, kind),
            (
                InputScalarType::U8,
                InputScalarType::U16 | InputScalarType::U32
            ) | (InputScalarType::U16, InputScalarType::U32)
        ),
        LiteralCastKind::Truncate => source_width > target_width,
    };
    if !valid {
        return None;
    }
    let result_bits = if matches!(cast, LiteralCastKind::SignExtend) {
        let [lo, hi, _, _] = source_bits.to_le_bytes();
        let signed = if source_width == 8u32 {
            i32::from(i8::from_le_bytes([lo]))
        } else {
            i32::from(i16::from_le_bytes([lo, hi]))
        };
        u32::from_le_bytes(signed.to_le_bytes())
    } else {
        match target_width {
            8 => source_bits & 0xffu32,
            16 => source_bits & 0xffffu32,
            32 => source_bits,
            _ => return None,
        }
    };
    Some((result, kind, result_bits))
}

// A cast from an exact, previously defined integer literal has a known
// truth value. This only selects control flow: the symbolic cast is still
// lowered into a target operation, and guest-derived words remain unknown.
fn proven_literal_word_truth(
    instruction: &InputInstruction,
    words: &ProvenWordTable,
) -> Option<(u32, bool)> {
    let InputInstruction::IntegerToBool {
        result,
        type_kind: InputScalarType::Bool,
        value,
        ..
    } = instruction
    else {
        return None;
    };
    let &(kind, bits) = words.get(value)?;
    matches!(
        kind,
        InputScalarType::I8
            | InputScalarType::U8
            | InputScalarType::I16
            | InputScalarType::U16
            | InputScalarType::I32
            | InputScalarType::U32
    )
    .then_some((*result, bits != 0))
}

// A Boolean known from exact literals or their proven integer comparisons
// converts to exactly zero or one at any admitted signed width. Keep the
// conversion symbolic in the emitted target operations; no guest Boolean can
// enter this proof table without an earlier source-constant derivation.
fn proven_literal_boolean_to_signed(
    instruction: &InputInstruction,
    constants: &BTreeMap<u32, bool>,
) -> Option<ProvenWord> {
    let InputInstruction::BoolToSigned {
        result, type_kind, value, ..
    } = instruction
    else {
        return None;
    };
    if !matches!(
        type_kind,
        InputScalarType::I8 | InputScalarType::I16 | InputScalarType::I32
    ) {
        return None;
    }
    let known = *constants.get(value)?;
    Some((*result, *type_kind, u32::from(known)))
}

// Follow all instruction-free control paths until their first observable
// instruction or return. A nested branch is safe to erase only if its Boolean
// has already been defined on the common prefix and every path reaches the
// exact same continuation. Reject even pure-looking skipped instructions:
// a computation may trap, define SSA, or carry guest effects. The whole CFG
// has already passed acyclicity, reachability, and phi checks.
fn empty_control_frontier(
    function: &InputFunction,
    start: u32,
    available_bools: &BTreeSet<u32>,
) -> Option<u32> {
    let mut pending = vec![start];
    let mut visited = BTreeSet::new();
    let mut continuation = None;
    while let Some(current) = pending.pop() {
        if !visited.insert(current) {
            continue;
        }
        let block = function.blocks.get(usize::try_from(current).ok()?)?;
        if !block.instructions.is_empty()
            || matches!(block.terminator, InputTerminator::Return { .. })
        {
            if continuation.is_some_and(|existing| existing != current) {
                return None;
            }
            continuation = Some(current);
            continue;
        }
        match block.terminator {
            InputTerminator::Jump { target, .. } => pending.push(target),
            InputTerminator::Branch {
                condition,
                false_target,
                true_target,
                ..
            } if available_bools.contains(&condition) => {
                pending.push(false_target);
                pending.push(true_target);
            },
            InputTerminator::Branch { .. }
            | InputTerminator::Return { .. }
            | InputTerminator::Unsupported => return None,
        }
    }
    continuation
}

// Runtime-dependent paths are equivalent only when *all* their leaves share
// the same first effectful or returning block. The input-dependent control
// choices themselves then need no guest branch instruction.
fn empty_diamond_join(
    function: &InputFunction,
    false_target: u32,
    true_target: u32,
    available_bools: &BTreeSet<u32>,
) -> Option<u32> {
    if false_target == true_target {
        return None;
    }
    let false_join =
        empty_control_frontier(function, false_target, available_bools)?;
    let true_join =
        empty_control_frontier(function, true_target, available_bools)?;
    (false_join == true_join).then_some(false_join)
}

// Literal Boolean SSA can select a successor; a nonliteral Boolean may only
// skip proven empty equivalent arms. Never evaluate guest values on the host.

pub(super) fn selected_function_blocks(
    function: &InputFunction,
) -> Result<Vec<&InputBlock>, TernaryLoweringError> {
    validate_static_cfg(function)?;
    let mut blocks = Vec::new();
    let mut proof = StaticSelectionProof::default();
    let mut next = function.entry;
    loop {
        let index = usize::try_from(next)
            .map_err(|_error| TernaryLoweringError::UnsupportedFunction)?;
        let block = function
            .blocks
            .get(index)
            .ok_or(TernaryLoweringError::UnsupportedFunction)?;
        blocks.push(block);
        for instruction in &block.instructions {
            proof.observe_instruction(instruction);
        }
        match block.terminator {
            InputTerminator::Jump { target, .. } => next = target,
            InputTerminator::Branch {
                condition,
                false_target,
                true_target,
                ..
            } => {
                if !proof.defined_bools.contains(&condition) {
                    return Err(TernaryLoweringError::UnsupportedTerminator);
                }
                next = match (
                    true_target == false_target,
                    proof.constants.get(&condition),
                ) {
                    (true, _) | (false, Some(true)) => true_target,
                    (false, Some(false)) => false_target,
                    (false, None) => empty_diamond_join(
                        function,
                        false_target,
                        true_target,
                        &proof.defined_bools,
                    )
                    .ok_or(TernaryLoweringError::UnsupportedTerminator)?,
                };
            },
            InputTerminator::Return { .. } => return Ok(blocks),
            InputTerminator::Unsupported => {
                return Err(TernaryLoweringError::UnsupportedTerminator);
            },
        }
    }
}

fn lower_function(
    function: &InputFunction,
) -> Result<TernaryFunction, TernaryLoweringError> {
    validate_projection_spans(function)?;
    let selected = selected_function_blocks(function)?;
    let mut state = LoweringState::default();
    let mut operations = Vec::new();
    for block in &selected {
        for instruction in &block.instructions {
            operations.push(lower_instruction(instruction, &mut state)?);
        }
    }
    let Some(InputTerminator::Return { span, value }) =
        selected.last().map(|block| block.terminator)
    else {
        return Err(TernaryLoweringError::UnsupportedTerminator);
    };
    let return_operation =
        if function.return_kind == InputScalarType::Void && value.is_none() {
            TernaryOperation::ReturnVoid { span: copy_span(span) }
        } else {
            lower_return_operation(
                function.return_kind,
                &state,
                value.ok_or(TernaryLoweringError::UnsupportedTerminator)?,
                copy_span(span),
            )?
        };
    operations.push(return_operation);
    Ok(TernaryFunction {
        id: function.id,
        name: function.name.clone(),
        operations,
        span: copy_span(function.span),
    })
}

pub(super) fn lower_return_operation(
    return_kind: InputScalarType,
    state: &LoweringState,
    return_value: u32,
    span: TernarySourceSpan,
) -> Result<TernaryOperation, TernaryLoweringError> {
    Ok(match return_kind {
        InputScalarType::Bool if state.bools.contains(&return_value) => {
            TernaryOperation::ReturnBool {
                span,
                value: return_value,
            }
        },
        InputScalarType::I16 if state.signed_halves.contains(&return_value) => {
            TernaryOperation::ReturnI16 {
                span,
                value: return_value,
            }
        },
        InputScalarType::I8 if state.signed_bytes.contains(&return_value) => {
            TernaryOperation::ReturnI8 {
                span,
                value: return_value,
            }
        },
        InputScalarType::I32 if state.signed.contains(&return_value) => {
            TernaryOperation::Return {
                span,
                value: return_value,
            }
        },
        InputScalarType::U16
            if state.unsigned_halves.contains(&return_value) =>
        {
            TernaryOperation::ReturnU16 {
                span,
                value: return_value,
            }
        },
        InputScalarType::U32 if state.unsigned.contains(&return_value) => {
            TernaryOperation::ReturnU32 {
                span,
                value: return_value,
            }
        },
        InputScalarType::U8 if state.bytes.contains(&return_value) => {
            TernaryOperation::ReturnU8 {
                span,
                value: return_value,
            }
        },
        InputScalarType::Bool
        | InputScalarType::I16
        | InputScalarType::I32
        | InputScalarType::I8
        | InputScalarType::Other
        | InputScalarType::U16
        | InputScalarType::U32
        | InputScalarType::U8
        | InputScalarType::Void => {
            return Err(TernaryLoweringError::UnsupportedTerminator);
        },
    })
}

pub(super) fn lower_instruction(
    instruction: &InputInstruction,
    state: &mut LoweringState,
) -> Result<TernaryOperation, TernaryLoweringError> {
    match instruction {
        InputInstruction::BinaryAdd { .. }
        | InputInstruction::BinaryMultiply { .. }
        | InputInstruction::BinarySubtract { .. } => {
            lower_arithmetic_instruction(instruction, state)
        },
        InputInstruction::BinaryDivideSigned { .. }
        | InputInstruction::BinaryDivideUnsigned { .. }
        | InputInstruction::BinaryRemainderSigned { .. }
        | InputInstruction::BinaryRemainderUnsigned { .. } => {
            lower_divrem_instruction(instruction, state)
        },
        InputInstruction::BinaryShiftLeft { .. }
        | InputInstruction::BinaryShiftRightArithmetic { .. }
        | InputInstruction::BinaryShiftRightLogical { .. } => {
            lower_shift_instruction(instruction, state)
        },
        InputInstruction::BinaryAnd { .. }
        | InputInstruction::BinaryOr { .. }
        | InputInstruction::BinaryXor { .. } => {
            lower_bitwise_instruction(instruction, state)
        },
        InputInstruction::CompareEqual { .. }
        | InputInstruction::CompareNotEqual { .. } => {
            lower_comparison_instruction(instruction, state)
        },
        InputInstruction::CompareOrdered { .. } => {
            lower_ordered_comparison_instruction(instruction, state)
        },
        InputInstruction::BoolToSigned { .. }
        | InputInstruction::ByteInput { .. }
        | InputInstruction::Getchar { .. }
        | InputInstruction::ByteOutput { .. }
        | InputInstruction::IntegerBitcast { .. }
        | InputInstruction::IntegerToBool { .. }
        | InputInstruction::ConstantInteger { .. }
        | InputInstruction::TruncateInteger { .. }
        | InputInstruction::SignExtendI8ToI32 { .. }
        | InputInstruction::Unsupported
        | InputInstruction::ZeroExtendInteger { .. } => {
            lower_other_instruction(instruction, state)
        },
    }
}

fn lower_comparison_instruction(
    instruction: &InputInstruction,
    state: &mut LoweringState,
) -> Result<TernaryOperation, TernaryLoweringError> {
    let (InputInstruction::CompareEqual {
        left,
        result,
        right,
        span,
        type_kind,
    }
    | InputInstruction::CompareNotEqual {
        left,
        result,
        right,
        span,
        type_kind,
    }) = instruction
    else {
        return Err(TernaryLoweringError::UnsupportedInstruction);
    };
    if *type_kind != InputScalarType::Bool {
        return Err(TernaryLoweringError::UnsupportedInstruction);
    }
    let signed = state.signed.contains(left) && state.signed.contains(right);
    let unsigned =
        state.unsigned.contains(left) && state.unsigned.contains(right);
    if !signed && !unsigned {
        return Err(TernaryLoweringError::UnsupportedInstruction);
    }
    ensure_new_value(state, *result)?;
    let inserted = state.bools.insert(*result);
    debug_assert!(inserted, "new SSA value was already preflighted");
    construct_comparison_operation(
        signed,
        instruction,
        (*left, *result, *right),
        copy_span(*span),
    )
}

const fn construct_comparison_operation(
    signed: bool,
    instruction: &InputInstruction,
    operands: (u32, u32, u32),
    span: TernarySourceSpan,
) -> Result<TernaryOperation, TernaryLoweringError> {
    let (left, result, right) = operands;
    Ok(match (signed, instruction) {
        (true, InputInstruction::CompareEqual { .. }) => {
            TernaryOperation::EqualI32 {
                left,
                result,
                right,
                span,
            }
        },
        (false, InputInstruction::CompareEqual { .. }) => {
            TernaryOperation::EqualU32 {
                left,
                result,
                right,
                span,
            }
        },
        (true, InputInstruction::CompareNotEqual { .. }) => {
            TernaryOperation::NotEqualI32 {
                left,
                result,
                right,
                span,
            }
        },
        (false, InputInstruction::CompareNotEqual { .. }) => {
            TernaryOperation::NotEqualU32 {
                left,
                result,
                right,
                span,
            }
        },
        (_, _) => return Err(TernaryLoweringError::UnsupportedInstruction),
    })
}

fn lower_ordered_comparison_instruction(
    instruction: &InputInstruction,
    state: &mut LoweringState,
) -> Result<TernaryOperation, TernaryLoweringError> {
    let InputInstruction::CompareOrdered {
        left,
        operation,
        result,
        right,
        span,
        type_kind,
    } = instruction
    else {
        return Err(TernaryLoweringError::UnsupportedInstruction);
    };
    if *type_kind != InputScalarType::Bool {
        return Err(TernaryLoweringError::UnsupportedInstruction);
    }
    let uses = match operation {
        InputOrderedComparison::Signed
        | InputOrderedComparison::SignedEqual => &state.signed,
        InputOrderedComparison::Unsigned
        | InputOrderedComparison::UnsignedEqual => &state.unsigned,
    };
    if !uses.contains(left) || !uses.contains(right) {
        return Err(TernaryLoweringError::UnsupportedInstruction);
    }
    ensure_new_value(state, *result)?;
    let inserted = state.bools.insert(*result);
    debug_assert!(inserted, "new SSA value was already preflighted");
    Ok(construct_ordered_comparison(
        *operation,
        (*left, *result, *right),
        copy_span(*span),
    ))
}

const fn construct_ordered_comparison(
    operation: InputOrderedComparison,
    operands: (u32, u32, u32),
    span: TernarySourceSpan,
) -> TernaryOperation {
    let (left, result, right) = operands;
    match operation {
        InputOrderedComparison::Signed => TernaryOperation::LessSignedI32 {
            left,
            result,
            right,
            span,
        },
        InputOrderedComparison::SignedEqual => {
            TernaryOperation::LessSignedEqualI32 {
                left,
                result,
                right,
                span,
            }
        },
        InputOrderedComparison::Unsigned => TernaryOperation::LessUnsignedU32 {
            left,
            result,
            right,
            span,
        },
        InputOrderedComparison::UnsignedEqual => {
            TernaryOperation::LessUnsignedEqualU32 {
                left,
                result,
                right,
                span,
            }
        },
    }
}

fn lower_arithmetic_instruction(
    instruction: &InputInstruction,
    state: &mut LoweringState,
) -> Result<TernaryOperation, TernaryLoweringError> {
    let (InputInstruction::BinaryAdd {
        left,
        result,
        right,
        span,
        type_kind,
    }
    | InputInstruction::BinarySubtract {
        left,
        result,
        right,
        span,
        type_kind,
    }
    | InputInstruction::BinaryMultiply {
        left,
        result,
        right,
        span,
        type_kind,
    }) = instruction
    else {
        return Err(TernaryLoweringError::UnsupportedInstruction);
    };
    let kind = if matches!(instruction, InputInstruction::BinaryAdd { .. }) {
        Arithmetic32Kind::Add
    } else if matches!(instruction, InputInstruction::BinaryMultiply { .. }) {
        Arithmetic32Kind::Multiply
    } else {
        Arithmetic32Kind::Subtract
    };
    lower_arithmetic_word32(
        (*left, *result, *right, *span, *type_kind),
        kind,
        state,
    )
}

const fn divrem_kind(
    instruction: &InputInstruction,
) -> Result<Arithmetic32Kind, TernaryLoweringError> {
    if matches!(instruction, InputInstruction::BinaryDivideSigned { .. }) {
        return Ok(Arithmetic32Kind::DivideSigned);
    }
    if matches!(instruction, InputInstruction::BinaryDivideUnsigned { .. }) {
        return Ok(Arithmetic32Kind::DivideUnsigned);
    }
    if matches!(instruction, InputInstruction::BinaryRemainderSigned { .. }) {
        return Ok(Arithmetic32Kind::RemainderSigned);
    }
    if matches!(
        instruction,
        InputInstruction::BinaryRemainderUnsigned { .. }
    ) {
        return Ok(Arithmetic32Kind::RemainderUnsigned);
    }
    Err(TernaryLoweringError::UnsupportedInstruction)
}

fn lower_divrem_instruction(
    instruction: &InputInstruction,
    state: &mut LoweringState,
) -> Result<TernaryOperation, TernaryLoweringError> {
    let (InputInstruction::BinaryDivideSigned {
        left,
        result,
        right,
        span,
        type_kind,
    }
    | InputInstruction::BinaryDivideUnsigned {
        left,
        result,
        right,
        span,
        type_kind,
    }
    | InputInstruction::BinaryRemainderSigned {
        left,
        result,
        right,
        span,
        type_kind,
    }
    | InputInstruction::BinaryRemainderUnsigned {
        left,
        result,
        right,
        span,
        type_kind,
    }) = instruction
    else {
        return Err(TernaryLoweringError::UnsupportedInstruction);
    };
    let kind = divrem_kind(instruction)?;
    let expected_kind = if matches!(
        kind,
        Arithmetic32Kind::DivideSigned | Arithmetic32Kind::RemainderSigned
    ) {
        InputScalarType::I32
    } else {
        InputScalarType::U32
    };
    if *type_kind != expected_kind {
        return Err(TernaryLoweringError::UnsupportedInstruction);
    }
    lower_arithmetic_word32(
        (*left, *result, *right, *span, *type_kind),
        kind,
        state,
    )
}

fn lower_shift_instruction(
    instruction: &InputInstruction,
    state: &mut LoweringState,
) -> Result<TernaryOperation, TernaryLoweringError> {
    let (InputInstruction::BinaryShiftLeft {
        left,
        result,
        right,
        span,
        type_kind,
    }
    | InputInstruction::BinaryShiftRightArithmetic {
        left,
        result,
        right,
        span,
        type_kind,
    }
    | InputInstruction::BinaryShiftRightLogical {
        left,
        result,
        right,
        span,
        type_kind,
    }) = instruction
    else {
        return Err(TernaryLoweringError::UnsupportedInstruction);
    };
    let kind =
        if matches!(instruction, InputInstruction::BinaryShiftLeft { .. }) {
            Arithmetic32Kind::ShiftLeft
        } else if matches!(
            instruction,
            InputInstruction::BinaryShiftRightArithmetic { .. }
        ) {
            Arithmetic32Kind::ShiftRightArithmetic
        } else {
            Arithmetic32Kind::ShiftRightLogical
        };
    lower_arithmetic_word32(
        (*left, *result, *right, *span, *type_kind),
        kind,
        state,
    )
}

fn lower_bitwise_instruction(
    instruction: &InputInstruction,
    state: &mut LoweringState,
) -> Result<TernaryOperation, TernaryLoweringError> {
    let (InputInstruction::BinaryAnd {
        left,
        result,
        right,
        span,
        type_kind,
    }
    | InputInstruction::BinaryOr {
        left,
        result,
        right,
        span,
        type_kind,
    }
    | InputInstruction::BinaryXor {
        left,
        result,
        right,
        span,
        type_kind,
    }) = instruction
    else {
        return Err(TernaryLoweringError::UnsupportedInstruction);
    };
    let kind = if matches!(instruction, InputInstruction::BinaryAnd { .. }) {
        Bitwise32Kind::And
    } else if matches!(instruction, InputInstruction::BinaryOr { .. }) {
        Bitwise32Kind::Or
    } else {
        Bitwise32Kind::Xor
    };
    lower_binary_word32(
        (*left, *result, *right, *span, *type_kind),
        kind,
        state,
    )
}

fn lower_constant_projection(
    instruction: &InputInstruction,
    state: &mut LoweringState,
) -> Result<TernaryOperation, TernaryLoweringError> {
    let InputInstruction::ConstantInteger {
        bit_width,
        little_endian,
        result,
        span,
        type_kind,
    } = instruction
    else {
        return Err(TernaryLoweringError::UnsupportedInstruction);
    };
    lower_constant_integer(
        (
            *bit_width,
            little_endian.as_slice(),
            *result,
            *span,
            *type_kind,
        ),
        state,
    )
}

fn lower_boolean_cast(
    instruction: &InputInstruction,
    state: &mut LoweringState,
) -> Option<Result<TernaryOperation, TernaryLoweringError>> {
    if let InputInstruction::BoolToSigned {
        result,
        span,
        type_kind,
        value,
    } = instruction
    {
        return Some(lower_bool_to_signed(
            (*result, *span, *type_kind, *value),
            state,
        ));
    }
    if let InputInstruction::IntegerToBool {
        result,
        span,
        type_kind,
        value,
    } = instruction
    {
        return Some(lower_integer_to_bool(
            (*result, *span, *type_kind, *value),
            state,
        ));
    }
    if let InputInstruction::SignExtendI8ToI32 {
        result,
        span,
        type_kind,
        value,
    } = instruction
    {
        return Some(lower_sign_extend_i8_to_i32(
            (*result, *span, *type_kind, *value),
            state,
        ));
    }
    None
}

fn lower_scalar_cast(
    instruction: &InputInstruction,
    state: &mut LoweringState,
) -> Result<TernaryOperation, TernaryLoweringError> {
    let (InputInstruction::TruncateInteger {
        result,
        span,
        type_kind,
        value,
    }
    | InputInstruction::IntegerBitcast {
        result,
        span,
        type_kind,
        value,
    }
    | InputInstruction::ZeroExtendInteger {
        result,
        span,
        type_kind,
        value,
    }) = instruction
    else {
        return Err(TernaryLoweringError::UnsupportedInstruction);
    };
    let input = (*result, *span, *type_kind, *value);
    if matches!(instruction, InputInstruction::TruncateInteger { .. }) {
        lower_truncate_word_to_byte(input, state)
    } else if matches!(instruction, InputInstruction::IntegerBitcast { .. }) {
        lower_integer_bitcast(input, state)
    } else {
        lower_zero_extend_u8_to_u32(input, state)
    }
}

fn lower_other_instruction(
    instruction: &InputInstruction,
    state: &mut LoweringState,
) -> Result<TernaryOperation, TernaryLoweringError> {
    if let Some(result) = lower_boolean_cast(instruction, state) {
        return result;
    }
    match instruction {
        InputInstruction::ByteInput { result, span, type_kind } => {
            lower_byte_input((*result, *span, *type_kind), state)
        },
        InputInstruction::Getchar { result, span, type_kind } => {
            lower_getchar((*result, *span, *type_kind), state)
        },
        InputInstruction::ByteOutput { span, value } => {
            lower_byte_output(*span, *value, state)
        },
        InputInstruction::ConstantInteger { .. } => {
            lower_constant_projection(instruction, state)
        },
        InputInstruction::TruncateInteger { .. }
        | InputInstruction::IntegerBitcast { .. }
        | InputInstruction::ZeroExtendInteger { .. } => {
            lower_scalar_cast(instruction, state)
        },
        InputInstruction::SignExtendI8ToI32 { .. }
        | InputInstruction::BoolToSigned { .. }
        | InputInstruction::IntegerToBool { .. }
        | InputInstruction::Unsupported
        | InputInstruction::CompareEqual { .. }
        | InputInstruction::CompareNotEqual { .. }
        | InputInstruction::CompareOrdered { .. }
        | InputInstruction::BinaryAnd { .. }
        | InputInstruction::BinaryOr { .. }
        | InputInstruction::BinaryXor { .. }
        | InputInstruction::BinaryAdd { .. }
        | InputInstruction::BinarySubtract { .. }
        | InputInstruction::BinaryMultiply { .. }
        | InputInstruction::BinaryDivideSigned { .. }
        | InputInstruction::BinaryDivideUnsigned { .. }
        | InputInstruction::BinaryRemainderSigned { .. }
        | InputInstruction::BinaryRemainderUnsigned { .. }
        | InputInstruction::BinaryShiftLeft { .. }
        | InputInstruction::BinaryShiftRightArithmetic { .. }
        | InputInstruction::BinaryShiftRightLogical { .. } => {
            Err(TernaryLoweringError::UnsupportedInstruction)
        },
    }
}

fn lower_arithmetic_word32(
    input: Binary32Input,
    kind: Arithmetic32Kind,
    state: &mut LoweringState,
) -> Result<TernaryOperation, TernaryLoweringError> {
    let (left, result, right, span, type_kind) = input;
    let uses = match type_kind {
        InputScalarType::I32 => &state.signed,
        InputScalarType::U32 => &state.unsigned,
        InputScalarType::Bool
        | InputScalarType::Other
        | InputScalarType::U8
        | InputScalarType::I8
        | InputScalarType::I16
        | InputScalarType::U16
        | InputScalarType::Void => {
            return Err(TernaryLoweringError::UnsupportedInstruction);
        },
    };
    if !uses.contains(&left) || !uses.contains(&right) {
        return Err(TernaryLoweringError::UnsupportedInstruction);
    }
    ensure_new_value(state, result)?;
    let inserted = match type_kind {
        InputScalarType::I32 => state.signed.insert(result),
        InputScalarType::U32 => state.unsigned.insert(result),
        InputScalarType::Bool
        | InputScalarType::Other
        | InputScalarType::U8
        | InputScalarType::I8
        | InputScalarType::I16
        | InputScalarType::U16
        | InputScalarType::Void => false,
    };
    debug_assert!(inserted, "new SSA value was already preflighted");
    construct_arithmetic_operation(
        kind,
        type_kind,
        (left, result, right),
        copy_span(span),
    )
}

const fn construct_arithmetic_operation(
    kind: Arithmetic32Kind,
    type_kind: InputScalarType,
    operands: (u32, u32, u32),
    span: TernarySourceSpan,
) -> Result<TernaryOperation, TernaryLoweringError> {
    if matches!(
        kind,
        Arithmetic32Kind::DivideSigned
            | Arithmetic32Kind::DivideUnsigned
            | Arithmetic32Kind::RemainderSigned
            | Arithmetic32Kind::RemainderUnsigned
    ) {
        return construct_divrem_operation(kind, type_kind, operands, span);
    }
    if matches!(
        kind,
        Arithmetic32Kind::ShiftLeft
            | Arithmetic32Kind::ShiftRightArithmetic
            | Arithmetic32Kind::ShiftRightLogical
    ) {
        return construct_shift_operation(kind, type_kind, operands, span);
    }
    let (left, result, right) = operands;
    Ok(match (kind, type_kind) {
        (Arithmetic32Kind::Add, _) => {
            return construct_add_operation(type_kind, operands, span);
        },
        (Arithmetic32Kind::Multiply, InputScalarType::I32) => {
            TernaryOperation::MultiplyI32 {
                left,
                result,
                right,
                span,
            }
        },
        (Arithmetic32Kind::Multiply, InputScalarType::U32) => {
            TernaryOperation::MultiplyU32 {
                left,
                result,
                right,
                span,
            }
        },
        (Arithmetic32Kind::Subtract, _) => {
            return construct_subtract_operation(type_kind, operands, span);
        },
        _ => return Err(TernaryLoweringError::UnsupportedInstruction),
    })
}

const fn construct_add_operation(
    type_kind: InputScalarType,
    operands: (u32, u32, u32),
    span: TernarySourceSpan,
) -> Result<TernaryOperation, TernaryLoweringError> {
    let (left, result, right) = operands;
    Ok(match type_kind {
        InputScalarType::I32 => TernaryOperation::AddI32 {
            left,
            result,
            right,
            span,
        },
        InputScalarType::U32 => TernaryOperation::AddU32 {
            left,
            result,
            right,
            span,
        },
        InputScalarType::Bool
        | InputScalarType::Other
        | InputScalarType::U8
        | InputScalarType::I8
        | InputScalarType::I16
        | InputScalarType::U16
        | InputScalarType::Void => {
            return Err(TernaryLoweringError::UnsupportedInstruction);
        },
    })
}

const fn construct_divrem_operation(
    kind: Arithmetic32Kind,
    type_kind: InputScalarType,
    operands: (u32, u32, u32),
    span: TernarySourceSpan,
) -> Result<TernaryOperation, TernaryLoweringError> {
    let (left, result, right) = operands;
    Ok(match (kind, type_kind) {
        (Arithmetic32Kind::DivideSigned, InputScalarType::I32) => {
            TernaryOperation::DivideI32 {
                left,
                result,
                right,
                span,
            }
        },
        (Arithmetic32Kind::DivideUnsigned, InputScalarType::U32) => {
            TernaryOperation::DivideU32 {
                left,
                result,
                right,
                span,
            }
        },
        (Arithmetic32Kind::RemainderSigned, InputScalarType::I32) => {
            TernaryOperation::RemainderI32 {
                left,
                result,
                right,
                span,
            }
        },
        (Arithmetic32Kind::RemainderUnsigned, InputScalarType::U32) => {
            TernaryOperation::RemainderU32 {
                left,
                result,
                right,
                span,
            }
        },
        (_, _) => return Err(TernaryLoweringError::UnsupportedInstruction),
    })
}

const fn construct_subtract_operation(
    type_kind: InputScalarType,
    operands: (u32, u32, u32),
    span: TernarySourceSpan,
) -> Result<TernaryOperation, TernaryLoweringError> {
    let (left, result, right) = operands;
    Ok(match type_kind {
        InputScalarType::I32 => TernaryOperation::SubtractI32 {
            left,
            result,
            right,
            span,
        },
        InputScalarType::U32 => TernaryOperation::SubtractU32 {
            left,
            result,
            right,
            span,
        },
        InputScalarType::Bool
        | InputScalarType::Other
        | InputScalarType::U8
        | InputScalarType::I8
        | InputScalarType::I16
        | InputScalarType::U16
        | InputScalarType::Void => {
            return Err(TernaryLoweringError::UnsupportedInstruction);
        },
    })
}

const fn construct_shift_operation(
    kind: Arithmetic32Kind,
    type_kind: InputScalarType,
    operands: (u32, u32, u32),
    span: TernarySourceSpan,
) -> Result<TernaryOperation, TernaryLoweringError> {
    let (left, result, right) = operands;
    Ok(match (kind, type_kind) {
        (Arithmetic32Kind::ShiftLeft, InputScalarType::I32) => {
            TernaryOperation::ShiftLeftI32 {
                left,
                result,
                right,
                span,
            }
        },
        (Arithmetic32Kind::ShiftLeft, InputScalarType::U32) => {
            TernaryOperation::ShiftLeftU32 {
                left,
                result,
                right,
                span,
            }
        },
        (Arithmetic32Kind::ShiftRightArithmetic, InputScalarType::I32) => {
            TernaryOperation::ShiftRightArithmeticI32 {
                left,
                result,
                right,
                span,
            }
        },
        (Arithmetic32Kind::ShiftRightLogical, InputScalarType::U32) => {
            TernaryOperation::ShiftRightLogicalU32 {
                left,
                result,
                right,
                span,
            }
        },
        (Arithmetic32Kind::ShiftRightArithmetic, InputScalarType::U32)
        | (Arithmetic32Kind::ShiftRightLogical, InputScalarType::I32) => {
            return Err(TernaryLoweringError::UnsupportedInstruction);
        },
        (_, _) => return Err(TernaryLoweringError::UnsupportedInstruction),
    })
}

fn lower_binary_word32(
    input: Binary32Input,
    kind: Bitwise32Kind,
    state: &mut LoweringState,
) -> Result<TernaryOperation, TernaryLoweringError> {
    let (left, result, right, span, type_kind) = input;
    let uses = match type_kind {
        InputScalarType::I32 => &state.signed,
        InputScalarType::U32 => &state.unsigned,
        InputScalarType::Bool
        | InputScalarType::Other
        | InputScalarType::U8
        | InputScalarType::I8
        | InputScalarType::I16
        | InputScalarType::U16
        | InputScalarType::Void => {
            return Err(TernaryLoweringError::UnsupportedInstruction);
        },
    };
    if !uses.contains(&left) || !uses.contains(&right) {
        return Err(TernaryLoweringError::UnsupportedInstruction);
    }
    ensure_new_value(state, result)?;
    let inserted = match type_kind {
        InputScalarType::I32 => state.signed.insert(result),
        InputScalarType::U32 => state.unsigned.insert(result),
        InputScalarType::Bool
        | InputScalarType::Other
        | InputScalarType::U8
        | InputScalarType::I8
        | InputScalarType::I16
        | InputScalarType::U16
        | InputScalarType::Void => false,
    };
    debug_assert!(inserted, "new SSA value was already preflighted");
    construct_bitwise_operation(
        kind,
        type_kind,
        (left, result, right),
        copy_span(span),
    )
}

const fn construct_bitwise_operation(
    kind: Bitwise32Kind,
    type_kind: InputScalarType,
    operands: (u32, u32, u32),
    span: TernarySourceSpan,
) -> Result<TernaryOperation, TernaryLoweringError> {
    let (left, result, right) = operands;
    Ok(match (kind, type_kind) {
        (Bitwise32Kind::And, InputScalarType::I32) => {
            TernaryOperation::AndI32 {
                left,
                result,
                right,
                span,
            }
        },
        (Bitwise32Kind::And, InputScalarType::U32) => {
            TernaryOperation::AndU32 {
                left,
                result,
                right,
                span,
            }
        },
        (Bitwise32Kind::Or, InputScalarType::I32) => TernaryOperation::OrI32 {
            left,
            result,
            right,
            span,
        },
        (Bitwise32Kind::Or, InputScalarType::U32) => TernaryOperation::OrU32 {
            left,
            result,
            right,
            span,
        },
        (Bitwise32Kind::Xor, InputScalarType::I32) => {
            TernaryOperation::XorI32 {
                left,
                result,
                right,
                span,
            }
        },
        (Bitwise32Kind::Xor, InputScalarType::U32) => {
            TernaryOperation::XorU32 {
                left,
                result,
                right,
                span,
            }
        },
        (
            _,
            InputScalarType::Bool
            | InputScalarType::Other
            | InputScalarType::U8
            | InputScalarType::I8
            | InputScalarType::I16
            | InputScalarType::U16
            | InputScalarType::Void,
        ) => {
            return Err(TernaryLoweringError::UnsupportedInstruction);
        },
    })
}

fn lower_getchar(
    input: ByteInput,
    state: &mut LoweringState,
) -> Result<TernaryOperation, TernaryLoweringError> {
    let (result, span, type_kind) = input;
    if type_kind != InputScalarType::I32 {
        return Err(TernaryLoweringError::UnsupportedInstruction);
    }
    ensure_new_value(state, result)?;
    let inserted = state.signed.insert(result);
    debug_assert!(inserted, "new signed getchar SSA already preflighted");
    Ok(TernaryOperation::GetcharI32 {
        result,
        span: copy_span(span),
    })
}

fn lower_byte_input(
    input: ByteInput,
    state: &mut LoweringState,
) -> Result<TernaryOperation, TernaryLoweringError> {
    let (result, span, type_kind) = input;
    if type_kind != InputScalarType::U8 {
        return Err(TernaryLoweringError::UnsupportedInstruction);
    }
    ensure_new_value(state, result)?;
    let inserted = state.bytes.insert(result);
    debug_assert!(inserted, "new SSA value was already preflighted");
    Ok(TernaryOperation::ByteInput {
        result,
        span: copy_span(span),
    })
}

fn lower_byte_output(
    span: InputSourceSpan,
    value: u32,
    state: &LoweringState,
) -> Result<TernaryOperation, TernaryLoweringError> {
    if !state.bytes.contains(&value) {
        return Err(TernaryLoweringError::UnsupportedInstruction);
    }
    Ok(TernaryOperation::ByteOutput {
        span: copy_span(span),
        value,
    })
}

fn lower_boolean_constant(
    little_endian: &[u8],
    result: u32,
    span: InputSourceSpan,
    state: &mut LoweringState,
) -> Result<TernaryOperation, TernaryLoweringError> {
    let &[bit @ 0..=1] = little_endian else {
        return Err(TernaryLoweringError::UnsupportedInstruction);
    };
    ensure_new_value(state, result)?;
    let inserted = state.bools.insert(result);
    debug_assert!(inserted, "new SSA value was already preflighted");
    Ok(TernaryOperation::MaterializeBool {
        result,
        value: bit == 1,
        span: copy_span(span),
    })
}

fn lower_signed_byte_constant(
    little_endian: &[u8],
    result: u32,
    span: InputSourceSpan,
    state: &mut LoweringState,
) -> Result<TernaryOperation, TernaryLoweringError> {
    let &[byte] = little_endian else {
        return Err(TernaryLoweringError::UnsupportedInstruction);
    };
    ensure_new_value(state, result)?;
    let inserted = state.signed_bytes.insert(result);
    debug_assert!(inserted, "new SSA value was already preflighted");
    Ok(TernaryOperation::MaterializeI8 {
        result,
        scalar: TernaryU8Scalar::from_bits(byte),
        span: copy_span(span),
    })
}

fn lower_halfword_constant(
    input: NarrowConstantInput<'_>,
    state: &mut LoweringState,
) -> Result<TernaryOperation, TernaryLoweringError> {
    let (little_endian, result, span, kind) = input;
    let bytes: [u8; 2] = little_endian
        .try_into()
        .map_err(|_error| TernaryLoweringError::UnsupportedInstruction)?;
    if !matches!(kind, InputScalarType::I16 | InputScalarType::U16) {
        return Err(TernaryLoweringError::UnsupportedInstruction);
    }
    ensure_new_value(state, result)?;
    let scalar = TernaryU16Scalar::from_bits(u16::from_le_bytes(bytes));
    let converted_span = copy_span(span);
    Ok(if kind == InputScalarType::I16 {
        let inserted = state.signed_halves.insert(result);
        debug_assert!(inserted, "new SSA value was already preflighted");
        TernaryOperation::MaterializeI16 {
            result,
            scalar,
            span: converted_span,
        }
    } else {
        let inserted = state.unsigned_halves.insert(result);
        debug_assert!(inserted, "new SSA value was already preflighted");
        TernaryOperation::MaterializeU16 {
            result,
            scalar,
            span: converted_span,
        }
    })
}

fn lower_constant_integer(
    input: ConstantI32Input<'_>,
    state: &mut LoweringState,
) -> Result<TernaryOperation, TernaryLoweringError> {
    let (bit_width, little_endian, result, span, type_kind) = input;
    if bit_width == 1 && type_kind == InputScalarType::Bool {
        return lower_boolean_constant(little_endian, result, span, state);
    }
    if bit_width == 16 {
        return lower_halfword_constant(
            (little_endian, result, span, type_kind),
            state,
        );
    }
    if bit_width == 8 && type_kind == InputScalarType::I8 {
        return lower_signed_byte_constant(little_endian, result, span, state);
    }
    if bit_width == 8 && type_kind == InputScalarType::U8 {
        let &[byte] = little_endian else {
            return Err(TernaryLoweringError::UnsupportedInstruction);
        };
        ensure_new_value(state, result)?;
        let inserted = state.bytes.insert(result);
        debug_assert!(inserted, "new SSA value was already preflighted");
        return Ok(TernaryOperation::MaterializeU8 {
            result,
            scalar: TernaryU8Scalar::from_bits(byte),
            span: copy_span(span),
        });
    }
    if bit_width != 32 {
        return Err(TernaryLoweringError::UnsupportedInstruction);
    }
    lower_word_constant((little_endian, result, span, type_kind), state)
}

fn lower_word_constant(
    input: NarrowConstantInput<'_>,
    state: &mut LoweringState,
) -> Result<TernaryOperation, TernaryLoweringError> {
    let (little_endian, result, span, type_kind) = input;
    let bytes: [u8; 4] = little_endian
        .try_into()
        .map_err(|_error| TernaryLoweringError::UnsupportedInstruction)?;
    let scalar = TernaryI32Scalar::from_bits(u32::from_le_bytes(bytes));
    ensure_new_value(state, result)?;
    match type_kind {
        InputScalarType::I32 => {
            let inserted = state.signed.insert(result);
            debug_assert!(inserted, "new SSA value was already preflighted");
            Ok(TernaryOperation::MaterializeI32 {
                result,
                scalar,
                span: copy_span(span),
            })
        },
        InputScalarType::U32 => {
            let inserted = state.unsigned.insert(result);
            debug_assert!(inserted, "new SSA value was already preflighted");
            Ok(TernaryOperation::MaterializeU32 {
                result,
                scalar,
                span: copy_span(span),
            })
        },
        InputScalarType::Bool
        | InputScalarType::Other
        | InputScalarType::U8
        | InputScalarType::I8
        | InputScalarType::I16
        | InputScalarType::U16
        | InputScalarType::Void => {
            Err(TernaryLoweringError::UnsupportedInstruction)
        },
    }
}

fn lower_truncate_halfword_to_byte(
    input: TruncateInput,
    state: &mut LoweringState,
) -> Result<TernaryOperation, TernaryLoweringError> {
    let (result, span, kind, value) = input;
    if !matches!(kind, InputScalarType::I8 | InputScalarType::U8) {
        return Err(TernaryLoweringError::UnsupportedInstruction);
    }
    let signed_source = state.signed_halves.contains(&value);
    if !signed_source && !state.unsigned_halves.contains(&value) {
        return Err(TernaryLoweringError::UnsupportedInstruction);
    }
    ensure_new_value(state, result)?;
    let inserted = if kind == InputScalarType::I8 {
        state.signed_bytes.insert(result)
    } else {
        state.bytes.insert(result)
    };
    debug_assert!(inserted, "new byte SSA was already preflighted");
    let converted_span = copy_span(span);
    Ok(match (signed_source, kind) {
        (true, InputScalarType::I8) => TernaryOperation::TruncateI16ToI8 {
            result,
            span: converted_span,
            value,
        },
        (true, InputScalarType::U8) => TernaryOperation::TruncateI16ToU8 {
            result,
            span: converted_span,
            value,
        },
        (false, InputScalarType::I8) => TernaryOperation::TruncateU16ToI8 {
            result,
            span: converted_span,
            value,
        },
        (false, InputScalarType::U8) => TernaryOperation::TruncateU16ToU8 {
            result,
            span: converted_span,
            value,
        },
        (_, _) => return Err(TernaryLoweringError::UnsupportedInstruction),
    })
}

fn lower_truncate_word_to_halfword(
    input: TruncateInput,
    state: &mut LoweringState,
) -> Result<TernaryOperation, TernaryLoweringError> {
    let (result, span, kind, value) = input;
    if !matches!(kind, InputScalarType::I16 | InputScalarType::U16) {
        return Err(TernaryLoweringError::UnsupportedInstruction);
    }
    let signed_source = state.signed.contains(&value);
    if !signed_source && !state.unsigned.contains(&value) {
        return Err(TernaryLoweringError::UnsupportedInstruction);
    }
    ensure_new_value(state, result)?;
    let inserted = if kind == InputScalarType::I16 {
        state.signed_halves.insert(result)
    } else {
        state.unsigned_halves.insert(result)
    };
    debug_assert!(inserted, "new halfword SSA was already preflighted");
    let converted_span = copy_span(span);
    Ok(match (signed_source, kind) {
        (true, InputScalarType::I16) => TernaryOperation::TruncateI32ToI16 {
            result,
            span: converted_span,
            value,
        },
        (true, InputScalarType::U16) => TernaryOperation::TruncateI32ToU16 {
            result,
            span: converted_span,
            value,
        },
        (false, InputScalarType::I16) => TernaryOperation::TruncateU32ToI16 {
            result,
            span: converted_span,
            value,
        },
        (false, InputScalarType::U16) => TernaryOperation::TruncateU32ToU16 {
            result,
            span: converted_span,
            value,
        },
        (_, _) => return Err(TernaryLoweringError::UnsupportedInstruction),
    })
}

fn lower_truncate_word_to_byte(
    input: TruncateInput,
    state: &mut LoweringState,
) -> Result<TernaryOperation, TernaryLoweringError> {
    let (result, span, type_kind, value) = input;
    if matches!(type_kind, InputScalarType::I16 | InputScalarType::U16) {
        return lower_truncate_word_to_halfword(input, state);
    }
    if state.signed_halves.contains(&value)
        || state.unsigned_halves.contains(&value)
    {
        return lower_truncate_halfword_to_byte(input, state);
    }
    if !matches!(type_kind, InputScalarType::U8 | InputScalarType::I8) {
        return Err(TernaryLoweringError::UnsupportedInstruction);
    }
    let source_signed = state.signed.contains(&value);
    if !source_signed && !state.unsigned.contains(&value) {
        return Err(TernaryLoweringError::UnsupportedInstruction);
    }
    ensure_new_value(state, result)?;
    let inserted = if type_kind == InputScalarType::I8 {
        state.signed_bytes.insert(result)
    } else {
        state.bytes.insert(result)
    };
    debug_assert!(inserted, "new SSA value was already preflighted");
    let target_span = copy_span(span);
    Ok(match (source_signed, type_kind) {
        (true, InputScalarType::I8) => TernaryOperation::TruncateI32ToI8 {
            result,
            span: target_span,
            value,
        },
        (true, InputScalarType::U8) => TernaryOperation::TruncateI32ToU8 {
            result,
            span: target_span,
            value,
        },
        (false, InputScalarType::I8) => TernaryOperation::TruncateU32ToI8 {
            result,
            span: target_span,
            value,
        },
        (false, InputScalarType::U8) => TernaryOperation::TruncateU32ToU8 {
            result,
            span: target_span,
            value,
        },
        (_, _) => return Err(TernaryLoweringError::UnsupportedInstruction),
    })
}

fn lower_halfword_to_bool(
    input: TruncateInput,
    state: &mut LoweringState,
) -> Result<TernaryOperation, TernaryLoweringError> {
    let (result, span, type_kind, value) = input;
    if type_kind != InputScalarType::Bool {
        return Err(TernaryLoweringError::UnsupportedInstruction);
    }
    let signed = state.signed_halves.contains(&value);
    let unsigned = state.unsigned_halves.contains(&value);
    if !signed && !unsigned {
        return Err(TernaryLoweringError::UnsupportedInstruction);
    }
    ensure_new_value(state, result)?;
    let inserted = state.bools.insert(result);
    debug_assert!(inserted, "new SSA value was already preflighted");
    let converted_span = copy_span(span);
    Ok(if signed {
        TernaryOperation::I16ToBool {
            result,
            span: converted_span,
            value,
        }
    } else {
        TernaryOperation::U16ToBool {
            result,
            span: converted_span,
            value,
        }
    })
}

fn lower_integer_to_bool(
    input: TruncateInput,
    state: &mut LoweringState,
) -> Result<TernaryOperation, TernaryLoweringError> {
    let (result, span, type_kind, value) = input;
    if state.signed_halves.contains(&value)
        || state.unsigned_halves.contains(&value)
    {
        return lower_halfword_to_bool(input, state);
    }
    if type_kind != InputScalarType::Bool {
        return Err(TernaryLoweringError::UnsupportedInstruction);
    }
    let signed = state.signed.contains(&value);
    let unsigned = state.unsigned.contains(&value);
    let byte = state.bytes.contains(&value);
    let signed_byte = state.signed_bytes.contains(&value);
    if !signed && !unsigned && !byte && !signed_byte {
        return Err(TernaryLoweringError::UnsupportedInstruction);
    }
    ensure_new_value(state, result)?;
    let inserted = state.bools.insert(result);
    debug_assert!(inserted, "new SSA value was already preflighted");
    let source_span = copy_span(span);
    Ok(if signed {
        TernaryOperation::I32ToBool {
            result,
            span: source_span,
            value,
        }
    } else if unsigned {
        TernaryOperation::U32ToBool {
            result,
            span: source_span,
            value,
        }
    } else if byte {
        TernaryOperation::U8ToBool {
            result,
            span: source_span,
            value,
        }
    } else {
        TernaryOperation::I8ToBool {
            result,
            span: source_span,
            value,
        }
    })
}

fn lower_bool_to_halfword(
    input: TruncateInput,
    state: &mut LoweringState,
) -> Result<TernaryOperation, TernaryLoweringError> {
    let (result, span, kind, value) = input;
    if kind != InputScalarType::I16 || !state.bools.contains(&value) {
        return Err(TernaryLoweringError::UnsupportedInstruction);
    }
    ensure_new_value(state, result)?;
    let inserted = state.signed_halves.insert(result);
    debug_assert!(inserted, "new SSA value was already preflighted");
    Ok(TernaryOperation::BoolToI16 {
        result,
        span: copy_span(span),
        value,
    })
}

fn lower_bool_to_signed(
    input: TruncateInput,
    state: &mut LoweringState,
) -> Result<TernaryOperation, TernaryLoweringError> {
    let (result, span, type_kind, value) = input;
    if type_kind == InputScalarType::I16 {
        return lower_bool_to_halfword(input, state);
    }
    if !matches!(type_kind, InputScalarType::I32 | InputScalarType::I8)
        || !state.bools.contains(&value)
    {
        return Err(TernaryLoweringError::UnsupportedInstruction);
    }
    ensure_new_value(state, result)?;
    let inserted = if type_kind == InputScalarType::I8 {
        state.signed_bytes.insert(result)
    } else {
        state.signed.insert(result)
    };
    debug_assert!(inserted, "new SSA value was already preflighted");
    let converted_span = copy_span(span);
    Ok(if type_kind == InputScalarType::I8 {
        TernaryOperation::BoolToI8 {
            result,
            span: converted_span,
            value,
        }
    } else {
        TernaryOperation::BoolToI32 {
            result,
            span: converted_span,
            value,
        }
    })
}

fn lower_sign_extend_i16_to_i32(
    input: TruncateInput,
    state: &mut LoweringState,
) -> Result<TernaryOperation, TernaryLoweringError> {
    let (result, span, kind, value) = input;
    if kind != InputScalarType::I32 || !state.signed_halves.contains(&value) {
        return Err(TernaryLoweringError::UnsupportedInstruction);
    }
    ensure_new_value(state, result)?;
    let inserted = state.signed.insert(result);
    debug_assert!(inserted, "new SSA was already preflighted");
    Ok(TernaryOperation::SignExtendI16ToI32 {
        result,
        span: copy_span(span),
        value,
    })
}

fn lower_sign_extend_i8_to_i16(
    input: TruncateInput,
    state: &mut LoweringState,
) -> Result<TernaryOperation, TernaryLoweringError> {
    let (result, span, kind, value) = input;
    if kind != InputScalarType::I16 || !state.signed_bytes.contains(&value) {
        return Err(TernaryLoweringError::UnsupportedInstruction);
    }
    ensure_new_value(state, result)?;
    let inserted = state.signed_halves.insert(result);
    debug_assert!(inserted, "new SSA was already preflighted");
    Ok(TernaryOperation::SignExtendI8ToI16 {
        result,
        span: copy_span(span),
        value,
    })
}

fn lower_sign_extend_i8_to_i32(
    input: TruncateInput,
    state: &mut LoweringState,
) -> Result<TernaryOperation, TernaryLoweringError> {
    let (result, span, type_kind, value) = input;
    if state.signed_halves.contains(&value) {
        return lower_sign_extend_i16_to_i32(input, state);
    }
    if type_kind == InputScalarType::I16 {
        return lower_sign_extend_i8_to_i16(input, state);
    }
    if type_kind != InputScalarType::I32 || !state.signed_bytes.contains(&value)
    {
        return Err(TernaryLoweringError::UnsupportedInstruction);
    }
    ensure_new_value(state, result)?;
    let inserted = state.signed.insert(result);
    debug_assert!(inserted, "new SSA value was already preflighted");
    Ok(TernaryOperation::SignExtendI8ToI32 {
        result,
        span: copy_span(span),
        value,
    })
}

fn lower_zero_extend_u16_to_u32(
    input: TruncateInput,
    state: &mut LoweringState,
) -> Result<TernaryOperation, TernaryLoweringError> {
    let (result, span, kind, value) = input;
    if kind != InputScalarType::U32 || !state.unsigned_halves.contains(&value) {
        return Err(TernaryLoweringError::UnsupportedInstruction);
    }
    ensure_new_value(state, result)?;
    let inserted = state.unsigned.insert(result);
    debug_assert!(inserted, "new SSA was already preflighted");
    Ok(TernaryOperation::ZeroExtendU16ToU32 {
        result,
        span: copy_span(span),
        value,
    })
}

fn lower_zero_extend_u8_to_u16(
    input: TruncateInput,
    state: &mut LoweringState,
) -> Result<TernaryOperation, TernaryLoweringError> {
    let (result, span, kind, value) = input;
    if kind != InputScalarType::U16 || !state.bytes.contains(&value) {
        return Err(TernaryLoweringError::UnsupportedInstruction);
    }
    ensure_new_value(state, result)?;
    let inserted = state.unsigned_halves.insert(result);
    debug_assert!(inserted, "new SSA was already preflighted");
    Ok(TernaryOperation::ZeroExtendU8ToU16 {
        result,
        span: copy_span(span),
        value,
    })
}

fn lower_zero_extend_u8_to_u32(
    input: TruncateInput,
    state: &mut LoweringState,
) -> Result<TernaryOperation, TernaryLoweringError> {
    let (result, span, type_kind, value) = input;
    if state.unsigned_halves.contains(&value) {
        return lower_zero_extend_u16_to_u32(input, state);
    }
    if type_kind == InputScalarType::U16 {
        return lower_zero_extend_u8_to_u16(input, state);
    }
    if type_kind != InputScalarType::U32 || !state.bytes.contains(&value) {
        return Err(TernaryLoweringError::UnsupportedInstruction);
    }
    ensure_new_value(state, result)?;
    let inserted = state.unsigned.insert(result);
    debug_assert!(inserted, "new SSA value was already preflighted");
    Ok(TernaryOperation::ZeroExtendU8ToU32 {
        result,
        span: copy_span(span),
        value,
    })
}

fn lower_halfword_bitcast(
    input: TruncateInput,
    state: &mut LoweringState,
) -> Result<TernaryOperation, TernaryLoweringError> {
    let (result, span, type_kind, value) = input;
    let signed_source = state.signed_halves.contains(&value);
    let unsigned_source = state.unsigned_halves.contains(&value);
    if !(signed_source || unsigned_source)
        || !matches!(type_kind, InputScalarType::I16 | InputScalarType::U16)
    {
        return Err(TernaryLoweringError::UnsupportedInstruction);
    }
    ensure_new_value(state, result)?;
    let inserted = if type_kind == InputScalarType::I16 {
        state.signed_halves.insert(result)
    } else {
        state.unsigned_halves.insert(result)
    };
    debug_assert!(inserted, "new halfword SSA was already preflighted");
    let converted_span = copy_span(span);
    Ok(match (signed_source, type_kind) {
        (true, InputScalarType::I16) => TernaryOperation::BitcastI16ToI16 {
            result,
            span: converted_span,
            value,
        },
        (true, InputScalarType::U16) => TernaryOperation::BitcastI16ToU16 {
            result,
            span: converted_span,
            value,
        },
        (false, InputScalarType::I16) => TernaryOperation::BitcastU16ToI16 {
            result,
            span: converted_span,
            value,
        },
        (false, InputScalarType::U16) => TernaryOperation::BitcastU16ToU16 {
            result,
            span: converted_span,
            value,
        },
        (_, _) => return Err(TernaryLoweringError::UnsupportedInstruction),
    })
}

fn lower_byte_bitcast(
    input: TruncateInput,
    state: &mut LoweringState,
) -> Result<TernaryOperation, TernaryLoweringError> {
    let (result, span, type_kind, value) = input;
    let signed_source = state.signed_bytes.contains(&value);
    let unsigned_source = state.bytes.contains(&value);
    if !(signed_source || unsigned_source)
        || !matches!(type_kind, InputScalarType::I8 | InputScalarType::U8)
    {
        return Err(TernaryLoweringError::UnsupportedInstruction);
    }
    ensure_new_value(state, result)?;
    let inserted = if type_kind == InputScalarType::I8 {
        state.signed_bytes.insert(result)
    } else {
        state.bytes.insert(result)
    };
    debug_assert!(inserted, "new SSA value was already preflighted");
    let converted_span = copy_span(span);
    Ok(match (signed_source, type_kind) {
        (true, InputScalarType::I8) => TernaryOperation::BitcastI8ToI8 {
            result,
            span: converted_span,
            value,
        },
        (true, InputScalarType::U8) => TernaryOperation::BitcastI8ToU8 {
            result,
            span: converted_span,
            value,
        },
        (false, InputScalarType::I8) => TernaryOperation::BitcastU8ToI8 {
            result,
            span: converted_span,
            value,
        },
        (false, InputScalarType::U8) => TernaryOperation::BitcastU8ToU8 {
            result,
            span: converted_span,
            value,
        },
        (_, _) => return Err(TernaryLoweringError::UnsupportedInstruction),
    })
}

fn lower_integer_bitcast(
    input: TruncateInput,
    state: &mut LoweringState,
) -> Result<TernaryOperation, TernaryLoweringError> {
    let (_, _, _, value) = input;
    if state.signed_halves.contains(&value)
        || state.unsigned_halves.contains(&value)
    {
        return lower_halfword_bitcast(input, state);
    }
    if state.signed_bytes.contains(&value) || state.bytes.contains(&value) {
        return lower_byte_bitcast(input, state);
    }
    lower_word_bitcast(input, state)
}

fn lower_word_bitcast(
    input: TruncateInput,
    state: &mut LoweringState,
) -> Result<TernaryOperation, TernaryLoweringError> {
    let (result, span, type_kind, value) = input;
    let source_kind = if state.signed.contains(&value) {
        InputScalarType::I32
    } else if state.unsigned.contains(&value) {
        InputScalarType::U32
    } else {
        return Err(TernaryLoweringError::UnsupportedInstruction);
    };
    if !matches!(type_kind, InputScalarType::I32 | InputScalarType::U32) {
        return Err(TernaryLoweringError::UnsupportedInstruction);
    }
    ensure_new_value(state, result)?;
    let inserted = match type_kind {
        InputScalarType::I32 => state.signed.insert(result),
        InputScalarType::U32 => state.unsigned.insert(result),
        InputScalarType::Bool
        | InputScalarType::Other
        | InputScalarType::U8
        | InputScalarType::I8
        | InputScalarType::I16
        | InputScalarType::U16
        | InputScalarType::Void => false,
    };
    debug_assert!(inserted, "new SSA value was already preflighted");
    let target_span = copy_span(span);
    Ok(match (source_kind, type_kind) {
        (InputScalarType::I32, InputScalarType::I32) => {
            TernaryOperation::BitcastI32ToI32 {
                result,
                span: target_span,
                value,
            }
        },
        (InputScalarType::I32, InputScalarType::U32) => {
            TernaryOperation::BitcastI32ToU32 {
                result,
                span: target_span,
                value,
            }
        },
        (InputScalarType::U32, InputScalarType::I32) => {
            TernaryOperation::BitcastU32ToI32 {
                result,
                span: target_span,
                value,
            }
        },
        (InputScalarType::U32, InputScalarType::U32) => {
            TernaryOperation::BitcastU32ToU32 {
                result,
                span: target_span,
                value,
            }
        },
        (_, _) => return Err(TernaryLoweringError::UnsupportedInstruction),
    })
}

fn ensure_new_value(
    state: &LoweringState,
    value: u32,
) -> Result<(), TernaryLoweringError> {
    // Linear MCTR requires definition order to be dense. Dynamic CFGs prove
    // dense SSA separately and use a dominator-first lowering schedule.
    if !state.allow_out_of_order_values {
        // The canonical MCTR validator requires dense, per-function SSA
        // results. Reject forged projections here, before returning an
        // unencodable program.
        let next = [
            state.bools.len(),
            state.bytes.len(),
            state.signed_bytes.len(),
            state.signed_halves.len(),
            state.unsigned_halves.len(),
            state.signed.len(),
            state.unsigned.len(),
        ]
        .into_iter()
        .try_fold(0usize, usize::checked_add)
        .and_then(|count| u32::try_from(count).ok())
        .ok_or(TernaryLoweringError::InvalidProjection)?;
        if value != next {
            return Err(TernaryLoweringError::InvalidProjection);
        }
    }
    if state.bools.contains(&value)
        || state.bytes.contains(&value)
        || state.signed_bytes.contains(&value)
        || state.signed_halves.contains(&value)
        || state.unsigned_halves.contains(&value)
        || state.signed.contains(&value)
        || state.unsigned.contains(&value)
    {
        return Err(TernaryLoweringError::InvalidProjection);
    }
    Ok(())
}

fn valid_projection_source_id(source_id: &str) -> bool {
    !source_id.is_empty()
        && !source_id.starts_with('/')
        && !source_id.contains('\\')
        && !source_id.contains(':')
        && !source_id.contains('\0')
        && !source_id
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
}

fn validate_projection_function_identities(
    input: &TypedIrInput,
) -> Result<(), TernaryLoweringError> {
    let mut names = BTreeSet::new();
    for (index, function) in input.functions.iter().enumerate() {
        let expected = u32::try_from(index)
            .map_err(|_error| TernaryLoweringError::InvalidProjection)?;
        if function.id != expected
            || function.name.is_empty()
            || function.name.contains('\0')
            || !names.insert(function.name.as_str())
        {
            return Err(TernaryLoweringError::InvalidProjection);
        }
    }
    Ok(())
}

pub(super) fn validate_projection(
    input: &TypedIrInput,
) -> Result<(), TernaryLoweringError> {
    if input.abi_id != ABI_ID
        || input.input_format_version != TYPED_IR_VERSION
        || !valid_projection_source_id(&input.source_id)
        || input.target_profile != TARGET_PROFILE
    {
        return Err(TernaryLoweringError::InvalidProjection);
    }
    validate_projection_function_identities(input)
}

pub(super) fn validate_projection_source_positions(
    input: &TypedIrInput,
) -> Result<(), TernaryLoweringError> {
    let mut observed = BTreeMap::new();
    for function in &input.functions {
        validate_projection_spans_into(function, &mut observed)?;
    }
    let mut previous: Option<(u32, u32)> = None;
    for coordinates in observed.values() {
        if previous.is_some_and(|point| {
            point.0 > coordinates.0
                || (point.0 == coordinates.0 && point.1 > coordinates.1)
        }) {
            return Err(TernaryLoweringError::InvalidProjection);
        }
        previous = Some(*coordinates);
    }
    Ok(())
}

/// Lowers one validated typed-IR semantic projection into the initial model.
///
/// # Errors
///
/// Returns [`TernaryLoweringError`] when the projection is malformed or uses
/// semantics outside typed 32-bit constant/bitwise operations, `u8`
/// constants, narrowing to `u8`, return, and byte effects.
pub fn lower_typed_ir(
    input: &TypedIrInput,
) -> Result<TernaryProgram, TernaryLoweringError> {
    validate_projection(input)?;
    if input.global_count != 0 || input.proof_obligation_count != 0 {
        return Err(TernaryLoweringError::UnsupportedModule);
    }
    validate_projection_source_positions(input)?;
    let functions = input
        .functions
        .iter()
        .map(lower_function)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(TernaryProgram {
        abi_id: input.abi_id.clone(),
        functions,
        input_format_version: input.input_format_version,
        source_id: input.source_id.clone(),
        source_sha256: input.source_sha256,
        target_profile: input.target_profile.clone(),
    })
}
