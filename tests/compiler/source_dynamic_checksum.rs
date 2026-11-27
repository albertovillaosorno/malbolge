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
//   - Full source-authenticated EOF checksum's first dynamic typed-CFG witness.
// - Must-Not:
//   - Mistake typed CFG admission for verified guest program execution.
// - Allows:
//   - Inputs: pinned Clang JSON, original C and controlled forged nodes.
//   - Outputs: exact signed input, CFG, mutable-state and refusal assertions.
//   - Side effects: none.
// - Split-When:
//   - General C CFG translation validation subsumes the source witness.
// - Merge-When:
//   - The P2 complete mutable-checksum guest test can assert every stage.
// - Summary:
//   - Checks dynamic C meaning survives real typed SSA without guest output.
// - Description:
//   - Source and normalized AST must remain bound at every compiler stage.
// - Usage:
//   - Included by the JSON frontend's Rust unit test composition.
// - Defaults:
//   - Unlinked dynamic CFG never counts as published guest code.

//! Source-locked checksum CFG, staged guest state and refusal regression.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Debug;
use std::iter::once;
use std::mem::swap;

use serde_json::{Value, json};

use super::typed::{
    BasicBlock, BinaryOp, CastOp, CompareOp, Instruction, LocatedInstruction,
    Terminator, ValueId, canonical_module,
};
use super::typed_cfg_adapter::state_operations::{
    GuestOperationBinding, GuestOperationBlock,
};
use super::typed_cfg_adapter::state_relocation::{
    GuestAddressedCfgPlan, GuestCodeBlockPlacement, GuestCodeComputation,
    GuestCodeControlAnchor, GuestCodeControlEdge, GuestCodeEdgeKind,
    GuestCodeEdgePadPlacement, GuestCodeEffectAnchor, GuestCodeEffectProposals,
    GuestCodeFunctionEntry, GuestCodeFunctionEntryAnchor,
    GuestCodeFunctionEntryPlacement, GuestCodeInputAnchor,
    GuestCodeInputSemantics, GuestCodeOperationAnchor,
    GuestCodeOperationEffect, GuestCodeOperationEffectSite,
    GuestCodeOperationSite, GuestCodePhiCopyAnchor, GuestCodePhiCopyPlacement,
    GuestCodePhiEntryAnchor, GuestCodePhiExitAnchor, GuestCodePlacementError,
    GuestCodeProposals, GuestCodeReturnSite, GuestCodeSourcePlacement,
    GuestPlacedBlock, GuestPlacedCellCopy, GuestPlacedControl,
    GuestPlacedControlEdge, GuestPlacedInstruction, GuestPlacedOperand,
    GuestPlacedPhiEdge, GuestRelocatedCfgPlan,
    bind_source_locked_cfg_code_targets,
    bind_source_locked_cfg_code_targets_with_operation_anchors,
    bind_source_locked_cfg_code_targets_with_phi_copy_anchors,
    plan_source_locked_cfg_with_function_entry_anchors,
    plan_source_locked_cfg_with_input_anchors,
    plan_source_locked_cfg_with_input_and_effect_anchors,
    plan_source_locked_cfg_with_operation_and_effect_anchors,
    plan_source_locked_cfg_with_operation_effect_and_control_anchors,
    plan_source_locked_cfg_with_operation_effect_control_and_phi_anchors,
    plan_source_locked_cfg_with_phi_boundary_anchors,
    plan_source_locked_cfg_with_phi_exit_anchors,
};
use super::typed_cfg_adapter::state_storage::{
    CURRENT_WORD_COUNT, GuestCellCopy, GuestCellEdge, GuestStateFrame,
    GuestStorageValue, decode_i32_cells, encode_i32_cells, plan_cell_edge,
};
use super::typed_cfg_adapter::ternary::TernaryCfgScalarKind;
use super::typed_cfg_adapter::typed::Instruction as PlacedInstruction;
use super::typed_cfg_adapter::{
    PhiEdgeMove, PhiEdgeTransfers, PrelinkCfgPlan, TypedCfgAdapterError,
    prepare_canonical_dynamic_cfg,
};
use super::{
    FrontendGuestMode, FrontendJsonError, canonical_guest_typed_ir_with_source,
};

macro_rules! checksum_equal {
    ($actual:expr, $expected:expr $(,)?) => {
        check_checksum_eq(&$actual, &$expected, stringify!($actual))
    };
    ($actual:expr, $expected:expr, $($message:tt)+) => {
        check_checksum_eq(&$actual, &$expected, &format!($($message)+))
    };
}

macro_rules! checksum_true {
    ($condition:expr $(,)?) => {
        check_checksum_condition($condition, stringify!($condition))
    };
    ($condition:expr, $($message:tt)+) => {
        check_checksum_condition($condition, &format!($($message)+))
    };
}

macro_rules! checksum_different {
    ($actual:expr, $expected:expr $(,)?) => {
        check_checksum_condition(
            $actual != $expected,
            concat!(stringify!($actual), " must differ"),
        )
    };
}

const NORMALIZED: &[u8] =
    include_bytes!("c-frontend/golden/mutable_eof_checksum_current.json");
const SOURCE: &[u8] =
    include_bytes!("c-frontend/accepted/mutable_eof_checksum.c");

type ChecksumOperationAndEffectAnchors<'sites> = (
    &'sites [GuestCodeOperationAnchor],
    &'sites [GuestCodeEffectAnchor],
);

type ChecksumComputationCounts = (usize, usize, usize);

type ExpandedChecksumPlacements =
    (Vec<GuestCodeBlockPlacement>, Vec<GuestCodeEdgePadPlacement>);

type ChecksumCodeResult =
    Result<GuestAddressedCfgPlan, GuestCodePlacementError>;

type ChecksumPhiPositions<'sites> = (u32, u32, &'sites [u32]);

type ChecksumOperationCoordinate = (u32, u32, u32);
type ChecksumOperandIds = (Vec<u32>, Option<u32>);
type ChecksumPlacementVariant<'label, T> = (usize, T, &'label str);

// This test-only interpreter executes the admitted typed instructions, not a
// second hardcoded checksum. It cannot emit Malbolge or certify guest
// execution.
#[derive(Debug, Eq, PartialEq)]
struct ChecksumOutput {
    byte: u8,
    consumed: usize,
    eof_reads: usize,
}

#[derive(Debug, Default, Eq, PartialEq)]
struct ChecksumReceipt {
    consumed: usize,
    eof_reads: usize,
    output: Vec<ChecksumOutput>,
}

struct TypedChecksumReplay<'input> {
    input: &'input [u8],
    receipt: ChecksumReceipt,
    values: BTreeMap<u32, u32>,
}

impl TypedChecksumReplay<'_> {
    fn execute(&mut self, instruction: &Instruction) -> Result<(), String> {
        match instruction {
            Instruction::ConstantInteger { constant, result, .. } => {
                self.write(*result, checksum_constant(constant)?);
            },
            Instruction::Getchar { result, .. } => {
                let value = self.getchar()?;
                self.write(*result, value);
            },
            Instruction::Binary {
                left,
                operation,
                result,
                right,
                ..
            } => {
                let value = checksum_binary(
                    *operation,
                    self.read(*left)?,
                    self.read(*right)?,
                )?;
                self.write(*result, value);
            },
            Instruction::Compare {
                left,
                operation: CompareOp::NotEqual,
                result,
                right,
                ..
            } => {
                self.write(
                    *result,
                    u32::from(self.read(*left)? != self.read(*right)?),
                );
            },
            Instruction::Cast {
                operation, result, value, ..
            } => {
                self.write(
                    *result,
                    checksum_cast(*operation, self.read(*value)?)?,
                );
            },
            Instruction::ByteOutput { value } => self.output(*value)?,
            Instruction::AddressOffset { .. }
            | Instruction::AutomaticAllocate { .. }
            | Instruction::ByteInput { .. }
            | Instruction::Call { .. }
            | Instruction::Compare { .. }
            | Instruction::FunctionAddress { .. }
            | Instruction::Load { .. }
            | Instruction::Store { .. } => {
                return Err(format!(
                    "unexpected checksum instruction: {instruction:?}"
                ));
            },
        }
        Ok(())
    }

    fn getchar(&mut self) -> Result<u32, String> {
        if let Some(&byte) = self.input.get(self.receipt.consumed) {
            self.receipt.consumed = self
                .receipt
                .consumed
                .checked_add(1)
                .ok_or("typed input cursor overflow")?;
            return Ok(u32::from(byte));
        }
        self.receipt.eof_reads = self
            .receipt
            .eof_reads
            .checked_add(1)
            .ok_or("typed EOF read count overflow")?;
        Ok(u32::MAX)
    }

    fn merge(
        &mut self,
        block: &BasicBlock,
        previous: Option<u32>,
    ) -> Result<(), String> {
        // Collect all predecessor values before writing any phi result.
        let mut merges = Vec::new();
        for phi in block.phis() {
            let edge = phi
                .incoming()
                .iter()
                .find(|edge| Some(edge.block().value()) == previous)
                .ok_or("missing reachable incoming phi edge")?;
            merges.push((phi.result(), self.read(edge.value())?));
        }
        for (result, value) in merges {
            self.write(result, value);
        }
        Ok(())
    }

    fn next_block(
        &self,
        terminator: &Terminator,
    ) -> Result<Option<u32>, String> {
        match terminator {
            Terminator::Jump { target } => Ok(Some(target.value())),
            Terminator::Branch {
                condition,
                false_target,
                true_target,
            } => match self.read(*condition)? {
                0 => Ok(Some(false_target.value())),
                1 => Ok(Some(true_target.value())),
                invalid => Err(format!("non-Boolean typed branch: {invalid}")),
            },
            Terminator::Return { value: None } => Ok(None),
            Terminator::Return { value: Some(_) }
            | Terminator::Switch { .. } => {
                Err(format!("unexpected checksum terminator: {terminator:?}"))
            },
        }
    }

    fn output(&mut self, operand: ValueId) -> Result<(), String> {
        let byte = u8::try_from(self.read(operand)?)
            .map_err(|error| error.to_string())?;
        self.receipt.output.push(ChecksumOutput {
            byte,
            consumed: self.receipt.consumed,
            eof_reads: self.receipt.eof_reads,
        });
        Ok(())
    }

    fn read(&self, operand: ValueId) -> Result<u32, String> {
        self.values
            .get(&operand.value())
            .copied()
            .ok_or_else(|| format!("missing typed operand {}", operand.value()))
    }

    fn write(&mut self, result: ValueId, value: u32) {
        let _prior = self.values.insert(result.value(), value);
    }
}

fn check_checksum_eq<L, R>(
    actual: &L,
    expected: &R,
    label: &str,
) -> Result<(), String>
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

fn first_checksum_element<T>(items: &[T]) -> Result<&T, String> {
    items
        .first()
        .ok_or_else(|| String::from("missing first checksum element"))
}

fn checksum_element<T>(items: &[T], index: usize) -> Result<&T, String> {
    items
        .get(index)
        .ok_or_else(|| format!("missing checksum element {index}"))
}

fn typed_checksum_module(wire: &[u8]) -> Result<super::typed::Module, String> {
    canonical_module(wire).map_err(|error| format!("typed checksum: {error:?}"))
}

fn assert_checksum_phi_predecessors(header: &BasicBlock) -> Result<(), String> {
    for phi in header.phis() {
        let [entry, backedge] = phi.incoming() else {
            return Err(
                "checksum phi must have exactly two incoming edges".to_owned()
            );
        };
        check_checksum_eq(
            &(entry.block().value(), backedge.block().value()),
            &(0, 5),
            "phi predecessors",
        )?;
    }
    Ok(())
}

fn assert_checksum_operation_counts(
    blocks: &[BasicBlock],
) -> Result<(), String> {
    let operations = blocks
        .iter()
        .flat_map(BasicBlock::instructions)
        .map(LocatedInstruction::instruction)
        .collect::<Vec<_>>();
    let count = |predicate: fn(&Instruction) -> bool| {
        operations
            .iter()
            .filter(|operation| predicate(operation))
            .count()
    };
    check_checksum_eq(
        &[
            count(|operation| matches!(operation, Instruction::Getchar { .. })),
            count(|operation| {
                matches!(operation, Instruction::ByteOutput { .. })
            }),
            count(|operation| {
                matches!(operation, Instruction::Binary {
                    operation: BinaryOp::Xor,
                    ..
                })
            }),
            count(|operation| {
                matches!(operation, Instruction::Binary {
                    operation: BinaryOp::Add,
                    ..
                })
            }),
            count(|operation| {
                matches!(operation, Instruction::Binary {
                    operation: BinaryOp::And,
                    ..
                })
            }),
            count(|operation| {
                matches!(operation, Instruction::Compare {
                    operation: CompareOp::NotEqual,
                    ..
                })
            }),
        ],
        &[2, 1, 1, 2, 2, 2],
        "typed checksum effects",
    )
}

#[test]
fn frozen_eof_checksum_reaches_genuine_dynamic_typed_cfg() -> Result<(), String>
{
    let wire = source_locked_checksum_wire()?;
    let module = typed_checksum_module(&wire)?;
    let [function] = module.functions() else {
        return Err("checksum must contain exactly one function".to_owned());
    };
    let [entry, header, parity, _, _, join, _] = function.blocks() else {
        return Err("checksum must contain exactly seven blocks".to_owned());
    };
    check_checksum_eq(
        &[
            matches!(entry.terminator(), Terminator::Jump { .. }),
            matches!(header.terminator(), Terminator::Branch { .. }),
            matches!(parity.terminator(), Terminator::Branch { .. }),
        ],
        &[true; 3],
        "typed checksum control",
    )?;
    check_checksum_eq(
        &(header.phis().len(), join.phis().len()),
        &(2, 1),
        "typed checksum phi counts",
    )?;
    assert_checksum_operation_counts(function.blocks())?;
    assert_checksum_phi_predecessors(header)
}

fn changed_checksum_source() -> Result<Vec<u8>, String> {
    let mut changed = SOURCE.to_vec();
    let index = changed
        .windows(4)
        .position(|word| word == b"255U")
        .ok_or("missing checksum mask")?;
    *changed.get_mut(index).ok_or("missing checksum mask byte")? = b'1';
    Ok(changed)
}

fn assert_symbolic_checksum_shape(
    plan: &super::typed_cfg_adapter::ternary::TernaryCfgPlan,
) -> Result<(), String> {
    use super::typed_cfg_adapter::ternary::{
        TernaryCfgTerminator, TernaryOperation,
    };
    let [function] = plan.functions.as_slice() else {
        return Err("one source-authenticated checksum function".to_owned());
    };
    let [_, header, _, _, _, join, _] = function.blocks.as_slice() else {
        return Err("seven symbolic checksum blocks".to_owned());
    };
    check_checksum_eq(
        &(header.phis.len(), join.phis.len()),
        &(2, 1),
        "symbolic checksum phi counts",
    )?;
    check_checksum_eq(
        &matches!(join.terminator, TernaryCfgTerminator::Jump {
            target: 1,
            ..
        }),
        &true,
        "symbolic checksum backedge",
    )?;
    let operations = function.blocks.iter().flat_map(|block| &block.operations);
    check_checksum_eq(
        &operations
            .clone()
            .filter(|operation| {
                matches!(operation, TernaryOperation::GetcharI32 { .. })
            })
            .count(),
        &2,
        "symbolic getchar effects",
    )?;
    check_checksum_eq(
        &operations
            .filter(|operation| {
                matches!(operation, TernaryOperation::ByteOutput { .. })
            })
            .count(),
        &1,
        "symbolic byte output effects",
    )
}

#[test]
fn original_checksum_crosses_canonical_typed_to_symbolic_cfg_composition()
-> Result<(), String> {
    use super::typed_cfg_adapter::lower_canonical_dynamic_cfg;

    let mut wire = source_locked_checksum_wire()?;
    let plan = lower_canonical_dynamic_cfg(&wire)
        .map_err(|error| format!("symbolic checksum: {error:?}"))?;
    check_checksum_eq(
        &plan.source_sha256,
        typed_checksum_module(&wire)?.source_sha256(),
        "symbolic source identity",
    )?;
    check_checksum_eq(
        &plan.target_profile.as_str(),
        &"malbolge-2026",
        "symbolic target",
    )?;
    assert_symbolic_checksum_shape(&plan)?;
    check_checksum_eq(
        &lower_canonical_dynamic_cfg(&wire),
        &Ok(plan),
        "symbolic determinism",
    )?;

    *wire.first_mut().ok_or("empty typed checksum wire")? ^= 0xff;
    check_checksum_eq(
        &matches!(
            lower_canonical_dynamic_cfg(&wire),
            Err(TypedCfgAdapterError::InvalidTypedIr(_))
        ),
        &true,
        "invalid typed wire refusal",
    )?;
    // A changed source cannot borrow the canonical checksum witness.
    check_checksum_eq(
        &canonical_guest_typed_ir_with_source(
            NORMALIZED,
            Some(&changed_checksum_source()?),
        ),
        &Err(FrontendJsonError::Unsupported),
        "changed checksum source refusal",
    )
}

fn check_checksum_phi_edge(
    edge: &PhiEdgeTransfers,
    destination: &super::typed_cfg_adapter::ternary::TernaryCfgBlock,
) -> Result<(), String> {
    check_checksum_eq(&edge.function, &0, "phi edge function")?;
    check_checksum_eq(
        &destination.id,
        &edge.successor,
        "phi edge destination",
    )?;
    check_checksum_eq(
        &edge.simultaneous.len(),
        &destination.phis.len(),
        "phi edge size",
    )?;
    for (move_op, phi) in edge.simultaneous.iter().zip(&destination.phis) {
        check_checksum_eq(&move_op.result, &phi.result, "phi result")?;
        check_checksum_eq(&move_op.type_kind, &phi.type_kind, "phi type")?;
        check_checksum_eq(
            &phi.incoming
                .iter()
                .find(|(predecessor, _)| *predecessor == edge.predecessor)
                .map(|(_, value)| *value),
            &Some(move_op.source),
            "phi source",
        )?;
    }
    Ok(())
}

#[test]
fn original_checksum_phi_edges_are_unselected_parallel_guest_transfers()
-> Result<(), String> {
    let wire = source_locked_checksum_wire()?;
    let prelink = prepare_canonical_dynamic_cfg(&wire)
        .map_err(|error| format!("checksum phi edges: {error:?}"))?;
    let edges = &prelink.phi_edges;
    let summary = edges
        .iter()
        .map(|edge| (edge.predecessor, edge.successor, edge.simultaneous.len()))
        .collect::<Vec<_>>();
    check_checksum_eq(
        &summary,
        &vec![(0, 1, 2), (3, 5, 1), (4, 5, 1), (5, 1, 2)],
        "phi edge summary",
    )?;
    check_checksum_eq(
        &edges
            .iter()
            .map(|edge| edge.simultaneous.len())
            .sum::<usize>(),
        &6,
        "phi move total",
    )?;
    let [function] = prelink.cfg.functions.as_slice() else {
        return Err("one prelink function required".to_owned());
    };
    for edge in edges {
        let destination = function
            .blocks
            .iter()
            .find(|block| block.id == edge.successor)
            .ok_or("missing phi destination block")?;
        check_checksum_phi_edge(edge, destination)?;
    }
    check_checksum_eq(
        &prepare_canonical_dynamic_cfg(&wire),
        &Ok(prelink),
        "prelink determinism",
    )
}

#[test]
fn original_c23_checksum_reproduces_frozen_dynamic_typed_wire()
-> Result<(), String> {
    use std::fmt::Write as _;

    // Regenerate only from the source-checked pinned Clang tree.
    const FROZEN: &str =
        include_str!("typed-ir/golden/mutable-eof-checksum.hex");
    let wire = source_locked_checksum_wire()?;
    let expected = FROZEN
        .trim_end_matches('\n')
        .strip_prefix("malbolge-typed-ir-v1:")
        .ok_or("frozen typed wire must declare its version")?;
    let mut actual = String::new();
    for byte in wire {
        write!(actual, "{byte:02x}").map_err(|error| error.to_string())?;
    }
    check_checksum_eq(
        &actual.as_str(),
        &expected,
        "source-bound typed wire snapshot drift",
    )
}

#[test]
fn normalized_checksum_without_the_original_source_fails_closed()
-> Result<(), String> {
    check_checksum_eq(
        &canonical_guest_typed_ir_with_source(NORMALIZED, None),
        &Err(FrontendJsonError::Unsupported),
        "missing checksum source refusal",
    )?;
    check_checksum_eq(
        &canonical_guest_typed_ir_with_source(
            NORMALIZED,
            Some(&changed_checksum_source()?),
        ),
        &Err(FrontendJsonError::Unsupported),
        "changed checksum source refusal",
    )
}

fn refuse_checksum_tree(forged: &Value, label: &str) -> Result<(), String> {
    let payload =
        serde_json::to_vec(forged).map_err(|error| error.to_string())?;
    let result = canonical_guest_typed_ir_with_source(&payload, Some(SOURCE));
    if result != Err(FrontendJsonError::Unsupported) {
        return Err(format!("{label}: expected unsupported, got {result:?}"));
    }
    Ok(())
}

fn checksum_nodes(tree: &mut Value) -> Result<&mut Vec<Value>, String> {
    tree.get_mut("nodes")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| "missing checksum AST nodes".to_owned())
}

#[test]
fn forged_dynamic_checksum_nodes_refuse_before_backend() -> Result<(), String> {
    let original: Value = serde_json::from_slice(NORMALIZED)
        .map_err(|error| error.to_string())?;
    let edits = [
        (11, "operation", json!("==")),
        (15, "operation", json!("+")),
        (21, "operation", json!("|")),
        (27, "operation", json!("+=")),
        (33, "operation", json!("^=")),
        (42, "operation", json!("-")),
        (49, "reference", json!("external:putchar")),
        (50, "operation", json!("lvalue-to-rvalue")),
        (52, "reference", json!("external:getchar")),
        (56, "type", json!("i32")),
        (3, "storage_duration", json!("static")),
        (17, "inline_specified", json!(true)),
        (8, "parent", json!(0u32)),
        (8, "id", json!(8u32)),
        (3, "name", json!("current")),
        (4, "constant_integer", json!("1")),
    ];
    for (index, field, value) in edits {
        let mut forged = original.clone();
        let entry = checksum_nodes(&mut forged)?
            .get_mut(index)
            .and_then(Value::as_object_mut)
            .ok_or_else(|| format!("missing node {index}"))?;
        if entry.get(field) == Some(&value) {
            return Err(format!("unchanged node {index}, field {field}"));
        }
        let _prior = entry.insert(field.to_owned(), value);
        refuse_checksum_tree(&forged, &format!("node {index}, field {field}"))?;
    }
    Ok(())
}

#[test]
fn forged_dynamic_checksum_node_sequence_refuses() -> Result<(), String> {
    let original: Value = serde_json::from_slice(NORMALIZED)
        .map_err(|error| error.to_string())?;
    let mut truncated = original.clone();
    let _last = checksum_nodes(&mut truncated)?.pop().ok_or("empty AST")?;
    refuse_checksum_tree(&truncated, "truncated node sequence")?;

    let mut appended = original.clone();
    let nodes = checksum_nodes(&mut appended)?;
    let last = nodes.last().cloned().ok_or("empty AST")?;
    nodes.push(last);
    refuse_checksum_tree(&appended, "duplicated final node")?;

    let mut reordered = original;
    let reordered_nodes = checksum_nodes(&mut reordered)?;
    let [_, left, right, ..] = reordered_nodes.as_mut_slice() else {
        return Err("missing first compound nodes".to_owned());
    };
    swap(left, right);
    refuse_checksum_tree(&reordered, "permuted node sequence")
}

#[test]
fn forged_dynamic_checksum_source_coordinates_refuse() -> Result<(), String> {
    let original: Value = serde_json::from_slice(NORMALIZED)
        .map_err(|error| error.to_string())?;
    for (index, boundary, coordinate, value) in [
        (0, "begin", "byte", u32::MAX),
        (0, "end", "byte", 0),
        (4, "begin", "line", 0),
        (4, "begin", "column", u32::MAX),
        (49, "end", "byte", u32::MAX),
        (49, "end", "line", 0),
        (49, "end", "column", 0),
    ] {
        let mut forged = original.clone();
        let position = checksum_nodes(&mut forged)?
            .get_mut(index)
            .and_then(|node| node.get_mut("span"))
            .and_then(|span| span.get_mut(boundary))
            .and_then(|position| position.get_mut(coordinate))
            .ok_or_else(|| {
                format!("missing coordinate {index}/{boundary}/{coordinate}")
            })?;
        let changed = json!(value);
        if *position == changed {
            return Err(format!(
                "unchanged coordinate {index}/{boundary}/{coordinate}"
            ));
        }
        *position = changed;
        refuse_checksum_tree(
            &forged,
            &format!("node {index} {boundary}.{coordinate}={value}"),
        )?;
    }
    Ok(())
}

fn checksum_constant(
    constant: &super::typed::IntegerConstant,
) -> Result<u32, String> {
    let bytes = <[u8; 4]>::try_from(constant.little_endian())
        .map_err(|error| error.to_string())?;
    if constant.bit_width() != 32 {
        return Err("unexpected checksum constant width".to_owned());
    }
    Ok(u32::from_le_bytes(bytes))
}

fn checksum_binary(
    operation: BinaryOp,
    left: u32,
    right: u32,
) -> Result<u32, String> {
    match operation {
        BinaryOp::Add => Ok(left.wrapping_add(right)),
        BinaryOp::And => Ok(left & right),
        BinaryOp::Xor => Ok(left ^ right),
        BinaryOp::DivideFloat
        | BinaryOp::DivideSigned
        | BinaryOp::DivideUnsigned
        | BinaryOp::Multiply
        | BinaryOp::Or
        | BinaryOp::RemainderSigned
        | BinaryOp::RemainderUnsigned
        | BinaryOp::ShiftLeft
        | BinaryOp::ShiftRightArithmetic
        | BinaryOp::ShiftRightLogical
        | BinaryOp::Subtract => {
            Err(format!("unexpected checksum arithmetic: {operation:?}"))
        },
    }
}

fn checksum_cast(operation: CastOp, value: u32) -> Result<u32, String> {
    match operation {
        CastOp::IntegerBitcast => Ok(value),
        CastOp::Truncate => Ok(value & 255),
        CastOp::Bitcast
        | CastOp::BoolToSigned
        | CastOp::FloatToBool
        | CastOp::FloatToFloat
        | CastOp::FloatToSigned
        | CastOp::FloatToUnsigned
        | CastOp::IntegerToBool
        | CastOp::IntegerToPointer
        | CastOp::PointerToBool
        | CastOp::PointerToInteger
        | CastOp::SignExtend
        | CastOp::SignedToFloat
        | CastOp::UnsignedToFloat
        | CastOp::ZeroExtend => {
            Err(format!("unexpected checksum cast: {operation:?}"))
        },
    }
}

fn execute_typed_checksum(
    module: &super::typed::Module,
    input: &[u8],
) -> Result<ChecksumReceipt, String> {
    let [function] = module.functions() else {
        return Err("one typed checksum function required".to_owned());
    };
    let mut replay = TypedChecksumReplay {
        input,
        receipt: ChecksumReceipt::default(),
        values: BTreeMap::new(),
    };
    let mut current = function.entry().value();
    let mut previous = None;
    // Preserve the existing finite block-visit budget.
    for _visit in 0..100_000u32 {
        let block = function
            .blocks()
            .iter()
            .find(|block| block.id().value() == current)
            .ok_or("missing typed block")?;
        replay.merge(block, previous)?;
        for located in block.instructions() {
            replay.execute(located.instruction())?;
        }
        let Some(next) = replay.next_block(block.terminator())? else {
            return Ok(replay.receipt);
        };
        previous = Some(current);
        current = next;
    }
    Err("typed CFG block-visit budget exhausted".to_owned())
}

fn independent_c23_checksum(input: &[u8]) -> u8 {
    let mut checksum = 0u8;
    for &byte in input {
        if byte & 1 != 0 {
            checksum ^= byte;
        } else {
            checksum = checksum.wrapping_add(byte);
        }
        checksum = checksum.wrapping_add(3);
    }
    checksum
}

fn check_typed_checksum_input(
    module: &super::typed::Module,
    input: &[u8],
) -> Result<(), String> {
    let actual = execute_typed_checksum(module, input)?;
    let expected = ChecksumReceipt {
        consumed: input.len(),
        eof_reads: 1,
        output: vec![ChecksumOutput {
            byte: independent_c23_checksum(input),
            consumed: input.len(),
            eof_reads: 1,
        }],
    };
    check_checksum_eq(&actual, &expected, "typed checksum receipt")
}

#[test]
fn source_checksum_typed_cfg_matches_five_c23_eof_binary_controls()
-> Result<(), String> {
    type ChecksumVector<'input> = (&'input str, &'input [u8]);

    let module = typed_checksum_module(&source_locked_checksum_wire()?)?;
    let inputs: &[ChecksumVector<'_>] = &[
        ("empty", b""),
        ("nul", b"\0"),
        ("high", b"\xff"),
        ("mixed", b"\x01\x00\x80\xfe"),
        ("truncated", b"\x05\x00\x81"),
    ];
    for (name, input) in inputs {
        check_typed_checksum_input(&module, input)
            .map_err(|error| format!("{name}: {error}"))?;
    }
    Ok(())
}

#[test]
fn source_checksum_typed_cfg_covers_every_state_byte_transition()
-> Result<(), String> {
    let module = typed_checksum_module(&source_locked_checksum_wire()?)?;
    // Starting at zero, the first byte yields byte + 3 modulo 256.
    // Consequently the complete two-byte census reaches every possible
    // loop-carried checksum and exercises every subsequent input value.
    for first in 0..=u8::MAX {
        check_typed_checksum_input(&module, &[first])
            .map_err(|error| format!("single {first}: {error}"))?;
        for second in 0..=u8::MAX {
            check_typed_checksum_input(&module, &[first, second])
                .map_err(|error| format!("pair {first}/{second}: {error}"))?;
        }
    }
    Ok(())
}

#[test]
fn source_checksum_typed_cfg_covers_long_repeated_eof_streams()
-> Result<(), String> {
    let module = typed_checksum_module(&source_locked_checksum_wire()?)?;
    let ascending = (0..=u8::MAX).collect::<Vec<_>>();
    let descending = (0..=u8::MAX).rev().collect::<Vec<_>>();
    for bytes in [
        ascending.repeat(16),
        descending.repeat(16),
        vec![0; 4_096],
        vec![u8::MAX; 4_096],
        [0, u8::MAX, 128, 1].repeat(1_024),
    ] {
        check_typed_checksum_input(&module, &bytes)?;
    }
    Ok(())
}

fn checksum_prelink() -> Result<PrelinkCfgPlan, String> {
    let wire = source_locked_checksum_wire()?;
    prepare_canonical_dynamic_cfg(&wire)
        .map_err(|error| format!("checksum prelink: {error:?}"))
}

fn checksum_state_frame(
    plan: &PrelinkCfgPlan,
) -> Result<&GuestStateFrame, String> {
    let [frame] = plan.state_frames.as_slice() else {
        return Err("expected exactly one checksum frame".to_owned());
    };
    Ok(frame)
}

fn check_checksum_condition(
    condition: bool,
    label: &str,
) -> Result<(), String> {
    if condition {
        Ok(())
    } else {
        Err(label.to_owned())
    }
}

fn check_checksum_frame_geometry(
    frame: &GuestStateFrame,
) -> Result<(), String> {
    check_checksum_eq(
        &(
            frame.function,
            frame.values.len(),
            frame.scratch_offset,
            frame.scratch_words,
            frame.total_words,
        ),
        &(0, 21, 39, 4, 43),
        "checksum frame geometry",
    )?;
    let mut next = 0u32;
    for slot in &frame.values {
        check_checksum_eq(&slot.offset, &next, "contiguous live storage")?;
        next = slot.offset.checked_add(slot.words).ok_or("slot overflow")?;
        check_checksum_condition(
            next <= frame.scratch_offset,
            "value overlaps phi scratch",
        )?;
    }
    check_checksum_eq(&next, &frame.scratch_offset, "live storage boundary")
}

fn check_checksum_cell_roundtrip(bits: u32) -> Result<(), String> {
    let cells = encode_i32_cells(bits);
    check_checksum_condition(
        cells.iter().all(|&value| value < CURRENT_WORD_COUNT),
        "C32 encoded cell exceeds N15 profile",
    )?;
    check_checksum_eq(&decode_i32_cells(cells), &Some(bits), "C32 roundtrip")
}

fn check_checksum_copy_geometry(
    frame: &GuestStateFrame,
    edge: &GuestCellEdge,
) -> Result<(), String> {
    check_checksum_eq(
        &edge.snapshots.len(),
        &edge.commits.len(),
        "copy counts",
    )?;
    for (snapshot, commit) in edge.snapshots.iter().zip(&edge.commits) {
        check_checksum_condition(
            snapshot.source < frame.scratch_offset
                && snapshot.destination >= frame.scratch_offset
                && snapshot.destination < frame.total_words
                && commit.source == snapshot.destination
                && commit.destination < frame.scratch_offset,
            "phi snapshot/commit crosses the wrong storage interval",
        )?;
    }
    let distinct = edge
        .snapshots
        .iter()
        .map(|copy| copy.destination)
        .collect::<BTreeSet<_>>();
    check_checksum_eq(
        &distinct.len(),
        &edge.snapshots.len(),
        "distinct scratch cells",
    )
}

#[test]
fn original_checksum_state_frame_preserves_signed_eof_and_parallel_loop_phi()
-> Result<(), String> {
    let plan = checksum_prelink()?;
    let frame = checksum_state_frame(&plan)?;
    check_checksum_frame_geometry(frame)?;
    check_checksum_eq(&plan.cell_edges.len(), &4, "checksum cell edges")?;
    check_checksum_condition(
        frame.values.iter().any(|value| value.words == 2),
        "missing C32 storage",
    )?;
    for bits in [0, 1, 255, 256, 0x8000_0000, 0xffff_ffff] {
        check_checksum_cell_roundtrip(bits)?;
    }
    check_checksum_eq(
        &decode_i32_cells([0, CURRENT_WORD_COUNT - 1]),
        &None,
        "out-of-range C32 high cell",
    )?;
    let backedge = plan
        .cell_edges
        .iter()
        .find(|edge| {
            edge.function == 0 && edge.predecessor == 5 && edge.successor == 1
        })
        .ok_or("missing loop backedge")?;
    check_checksum_eq(&backedge.snapshots.len(), &4, "backedge snapshots")?;
    check_checksum_eq(&backedge.commits.len(), &4, "backedge commits")?;
    check_checksum_copy_geometry(frame, backedge)?;
    check_checksum_eq(&checksum_prelink()?, &plan, "deterministic prelink")
}

fn checksum_i32_slot(value: u32, offset: u32) -> GuestStorageValue {
    GuestStorageValue {
        offset,
        type_kind: TernaryCfgScalarKind::I32,
        value,
        words: 2,
    }
}

fn checksum_two_value_frame(
    function: u32,
    (first, second): (u32, u32),
    scratch_words: u32,
    total_words: u32,
) -> GuestStateFrame {
    GuestStateFrame {
        function,
        scratch_offset: 4,
        scratch_words,
        total_words,
        values: vec![checksum_i32_slot(first, 0), checksum_i32_slot(second, 2)],
    }
}

const fn checksum_i32_move(result: u32, source: u32) -> PhiEdgeMove {
    PhiEdgeMove {
        result,
        source,
        type_kind: TernaryCfgScalarKind::I32,
    }
}

fn checked_checksum_cell_index(offset: u32) -> Result<usize, String> {
    usize::try_from(offset).map_err(|error| error.to_string())
}

fn checksum_cell(bank: &[u32], offset: u32) -> Result<u32, String> {
    bank.get(checked_checksum_cell_index(offset)?)
        .copied()
        .ok_or_else(|| format!("missing checksum cell {offset}"))
}

fn write_checksum_cell(
    bank: &mut [u32],
    offset: u32,
    value: u32,
) -> Result<(), String> {
    let cell = bank
        .get_mut(checked_checksum_cell_index(offset)?)
        .ok_or_else(|| format!("missing checksum cell {offset}"))?;
    *cell = value;
    Ok(())
}

fn replay_checksum_copies(
    bank: &mut [u32],
    copies: &[GuestCellCopy],
) -> Result<(), String> {
    for copy in copies {
        let value = checksum_cell(bank, copy.source)?;
        write_checksum_cell(bank, copy.destination, value)?;
    }
    Ok(())
}

#[test]
fn parallel_cell_copies_preserve_cross_swaps_without_host_branching()
-> Result<(), String> {
    let frame = checksum_two_value_frame(0, (0, 1), 4, 8);
    let edge = PhiEdgeTransfers {
        function: 0,
        predecessor: 1,
        simultaneous: vec![checksum_i32_move(0, 1), checksum_i32_move(1, 0)],
        successor: 0,
    };
    let scheduled = plan_cell_edge(&frame, &edge)
        .map_err(|error| format!("cross swap: {error:?}"))?;
    check_checksum_copy_geometry(&frame, &scheduled)?;
    let mut bank = [12u32, 13, 21, 22, 0, 0, 0, 0];
    replay_checksum_copies(&mut bank, &scheduled.snapshots)?;
    check_checksum_eq(
        &bank,
        &[12, 13, 21, 22, 21, 22, 12, 13],
        "snapshot phase",
    )?;
    replay_checksum_copies(&mut bank, &scheduled.commits)?;
    check_checksum_eq(&bank, &[21, 22, 12, 13, 21, 22, 12, 13], "commit phase")
}

fn check_forged_checksum_edges(
    frame: &GuestStateFrame,
    edge: &PhiEdgeTransfers,
) -> Result<(), String> {
    let mut wrong_function = edge.clone();
    wrong_function.function = 4;
    let mut wrong_source = edge.clone();
    wrong_source
        .simultaneous
        .first_mut()
        .ok_or("missing phi assignment")?
        .source = 99;
    let mut wrong_type = edge.clone();
    wrong_type
        .simultaneous
        .first_mut()
        .ok_or("missing phi assignment")?
        .type_kind = TernaryCfgScalarKind::U32;
    let mut duplicate = edge.clone();
    duplicate
        .simultaneous
        .push(*edge.simultaneous.first().ok_or("missing phi assignment")?);
    let mut wrong_result = edge.clone();
    wrong_result
        .simultaneous
        .first_mut()
        .ok_or("missing phi assignment")?
        .result = 99;
    for forged in [
        wrong_function,
        wrong_source,
        wrong_type,
        duplicate,
        wrong_result,
    ] {
        check_checksum_eq(
            &plan_cell_edge(frame, &forged),
            &Err(TypedCfgAdapterError::GuestStateAllocation),
            "forged phi edge",
        )?;
    }
    Ok(())
}

fn check_forged_checksum_frames(
    frame: &GuestStateFrame,
    edge: &PhiEdgeTransfers,
) -> Result<(), String> {
    let mut overlap = frame.clone();
    overlap
        .values
        .get_mut(1)
        .ok_or("missing second slot")?
        .offset = 1;
    let mut duplicate = frame.clone();
    duplicate
        .values
        .get_mut(1)
        .ok_or("missing second slot")?
        .value = 8;
    let mut wrong_total = frame.clone();
    wrong_total.total_words = 5;
    let mut short_scratch = wrong_total.clone();
    short_scratch.scratch_words = 1;
    let mut wrong_width = frame.clone();
    wrong_width
        .values
        .get_mut(1)
        .ok_or("missing second slot")?
        .words = 1;
    let mut gap = frame.clone();
    gap.values.get_mut(1).ok_or("missing second slot")?.offset = 3;
    for forged in [
        overlap,
        duplicate,
        wrong_total,
        short_scratch,
        wrong_width,
        gap,
    ] {
        check_checksum_eq(
            &plan_cell_edge(&forged, edge),
            &Err(TypedCfgAdapterError::GuestStateAllocation),
            "forged phi frame",
        )?;
    }
    Ok(())
}

#[test]
fn guest_cell_copy_planner_rejects_forged_slots_and_phi_sources()
-> Result<(), String> {
    let frame = checksum_two_value_frame(3, (8, 9), 2, 6);
    let edge = PhiEdgeTransfers {
        function: 3,
        predecessor: 0,
        simultaneous: vec![checksum_i32_move(9, 8)],
        successor: 1,
    };
    let scheduled = plan_cell_edge(&frame, &edge)
        .map_err(|error| format!("valid phi edge: {error:?}"))?;
    check_checksum_copy_geometry(&frame, &scheduled)?;
    check_forged_checksum_edges(&frame, &edge)?;
    check_forged_checksum_frames(&frame, &edge)
}

#[test]
fn frame_placement_proves_no_source_overlap_and_no_memory_wrap()
-> Result<(), String> {
    use super::typed_cfg_adapter::state_storage::{
        placed_cell, validate_frame_placement,
    };

    let plan = checksum_prelink()?;
    let frame = checksum_state_frame(&plan)?;
    let placement = validate_frame_placement(frame, 200, 200)
        .map_err(|error| format!("frame placement: {error:?}"))?;
    check_checksum_eq(
        &(placement.base, placement.end_exclusive),
        &(200, 243),
        "frame range",
    )?;
    check_checksum_eq(
        &placed_cell(placement, frame, 0),
        &Ok(200),
        "first placed cell",
    )?;
    check_checksum_eq(
        &placed_cell(placement, frame, 42),
        &Ok(242),
        "last placed cell",
    )?;
    let rejected = Err(TypedCfgAdapterError::GuestStateAllocation);
    check_checksum_eq(
        &placed_cell(placement, frame, 43),
        &rejected,
        "outside frame",
    )?;
    for (source_cells, base) in
        [(200, 199), (1, 200), (200, CURRENT_WORD_COUNT - 42)]
    {
        check_checksum_eq(
            &validate_frame_placement(frame, source_cells, base).err(),
            &rejected.err(),
            "invalid absolute placement",
        )?;
    }
    let last = validate_frame_placement(frame, 200, CURRENT_WORD_COUNT - 43)
        .map_err(|error| format!("final frame placement: {error:?}"))?;
    check_checksum_eq(
        &last.end_exclusive,
        &CURRENT_WORD_COUNT,
        "memory boundary",
    )?;
    check_checksum_eq(
        &placed_cell(last, frame, 42),
        &Ok(CURRENT_WORD_COUNT - 1),
        "final memory cell",
    )?;
    let mut forged = last;
    forged.end_exclusive = forged
        .end_exclusive
        .checked_sub(1)
        .ok_or("placement end underflow")?;
    check_checksum_eq(&placed_cell(forged, frame, 1), &rejected, "forged range")
}

#[test]
fn c32_guest_cell_encoding_roundtrips_all_signed_input_classes()
-> Result<(), String> {
    for bits in (0u32..=255).chain(once(u32::MAX)) {
        check_checksum_cell_roundtrip(bits)?;
    }
    // Probe the whole 32-bit range, not only values fitting in one N15 cell.
    let mut bits = 0x6d_2b_79_f5u32;
    for _ in 0u32..4_096 {
        bits = bits.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        check_checksum_cell_roundtrip(bits)?;
    }
    check_checksum_eq(
        &decode_i32_cells([CURRENT_WORD_COUNT, 0]),
        &None,
        "invalid low cell",
    )?;
    check_checksum_eq(
        &decode_i32_cells([0, CURRENT_WORD_COUNT]),
        &None,
        "invalid high cell",
    )
}

fn initial_checksum_cells(frame: &GuestStateFrame) -> Result<Vec<u32>, String> {
    let mut initial =
        vec![0u32; checked_checksum_cell_index(frame.total_words)?];
    for slot in &frame.values {
        for digit in 0..slot.words {
            let offset = slot
                .offset
                .checked_add(digit)
                .ok_or("initial cell offset overflow")?;
            write_checksum_cell(
                &mut initial,
                offset,
                slot.value.wrapping_mul(1_001).wrapping_add(digit),
            )?;
        }
    }
    Ok(initial)
}

fn find_checksum_slot(
    frame: &GuestStateFrame,
    value: u32,
) -> Result<&GuestStorageValue, String> {
    frame
        .values
        .iter()
        .find(|slot| slot.value == value)
        .ok_or_else(|| format!("missing slot {value}"))
}

fn expected_checksum_phi(
    frame: &GuestStateFrame,
    edge: &PhiEdgeTransfers,
    initial: &[u32],
) -> Result<Vec<u32>, String> {
    let mut expected = initial.to_vec();
    for assignment in &edge.simultaneous {
        let from = find_checksum_slot(frame, assignment.source)?;
        let to = find_checksum_slot(frame, assignment.result)?;
        check_checksum_eq(&from.words, &to.words, "phi storage width")?;
        for digit in 0..from.words {
            let source = from
                .offset
                .checked_add(digit)
                .ok_or("phi source overflow")?;
            let destination = to
                .offset
                .checked_add(digit)
                .ok_or("phi destination overflow")?;
            write_checksum_cell(
                &mut expected,
                destination,
                checksum_cell(initial, source)?,
            )?;
        }
    }
    Ok(expected)
}

fn checksum_live_cells<'bank>(
    frame: &GuestStateFrame,
    bank: &'bank [u32],
) -> Result<&'bank [u32], String> {
    bank.get(..checked_checksum_cell_index(frame.scratch_offset)?)
        .ok_or_else(|| "live checksum storage missing".to_owned())
}

#[test]
fn all_source_checksum_phi_edges_copy_original_predecessor_values()
-> Result<(), String> {
    let plan = checksum_prelink()?;
    let frame = checksum_state_frame(&plan)?;
    let initial = initial_checksum_cells(frame)?;
    check_checksum_eq(
        &plan.cell_edges.len(),
        &plan.phi_edges.len(),
        "phi edge cardinality",
    )?;
    for cell_edge in &plan.cell_edges {
        let incoming = plan
            .phi_edges
            .iter()
            .find(|edge| {
                edge.function == cell_edge.function
                    && edge.predecessor == cell_edge.predecessor
                    && edge.successor == cell_edge.successor
            })
            .ok_or("missing phi incoming edge")?;
        check_checksum_copy_geometry(frame, cell_edge)?;
        let mut observed = initial.clone();
        replay_checksum_copies(&mut observed, &cell_edge.snapshots)?;
        check_checksum_eq(
            &checksum_live_cells(frame, &observed)?,
            &checksum_live_cells(frame, &initial)?,
            "snapshots leave all SSA cells unchanged",
        )?;
        replay_checksum_copies(&mut observed, &cell_edge.commits)?;
        let expected = expected_checksum_phi(frame, incoming, &initial)?;
        check_checksum_eq(
            &checksum_live_cells(frame, &observed)?,
            &checksum_live_cells(frame, &expected)?,
            &format!(
                "staged phi transfer {} -> {}",
                cell_edge.predecessor, cell_edge.successor
            ),
        )?;
    }
    Ok(())
}

fn checksum_operand_ids(
    instruction: &Instruction,
) -> Result<ChecksumOperandIds, String> {
    match instruction {
        Instruction::Binary { left, right, result, .. }
        | Instruction::Compare { left, right, result, .. } => {
            Ok((vec![left.value(), right.value()], Some(result.value())))
        },
        Instruction::Cast { value, result, .. } => {
            Ok((vec![value.value()], Some(result.value())))
        },
        Instruction::ConstantInteger { result, .. }
        | Instruction::Getchar { result, .. } => {
            Ok((vec![], Some(result.value())))
        },
        Instruction::ByteOutput { value } => Ok((vec![value.value()], None)),
        Instruction::AddressOffset { .. }
        | Instruction::AutomaticAllocate { .. }
        | Instruction::ByteInput { .. }
        | Instruction::Call { .. }
        | Instruction::FunctionAddress { .. }
        | Instruction::Load { .. }
        | Instruction::Store { .. } => Err(format!(
            "unexpected bound checksum operation {instruction:?}"
        )),
    }
}

fn check_bound_checksum_slot(
    frame: &GuestStateFrame,
    slot: &GuestStorageValue,
) -> Result<(), String> {
    check_checksum_condition(
        slot.offset
            .checked_add(slot.words)
            .is_some_and(|end| end <= frame.scratch_offset),
        "bound slot overlaps scratch",
    )?;
    check_checksum_eq(
        slot,
        find_checksum_slot(frame, slot.value)?,
        "bound SSA identity",
    )
}

fn check_bound_checksum_operation(
    frame: &GuestStateFrame,
    binding: &GuestOperationBinding,
    located: &LocatedInstruction,
) -> Result<(), String> {
    check_checksum_eq(
        &binding.instruction,
        located.instruction(),
        "bound instruction",
    )?;
    check_checksum_eq(&binding.span, &located.span(), "bound source span")?;
    let (reads, write) = checksum_operand_ids(located.instruction())?;
    let actual_reads = binding
        .reads
        .iter()
        .map(|slot| slot.value)
        .collect::<Vec<_>>();
    check_checksum_eq(&actual_reads, &reads, "ordered SSA inputs")?;
    check_checksum_eq(
        &binding.write.map(|slot| slot.value),
        &write,
        "SSA output",
    )?;
    for slot in binding.reads.iter().chain(binding.write.as_ref()) {
        check_bound_checksum_slot(frame, slot)?;
    }
    if matches!(binding.instruction, Instruction::Getchar { .. }) {
        let destination = binding.write.ok_or("missing signed input slot")?;
        check_checksum_eq(
            &destination.words,
            &2,
            "signed EOF retains both cells",
        )?;
        check_checksum_eq(
            &destination.type_kind,
            &TernaryCfgScalarKind::I32,
            "signed getchar type",
        )?;
    }
    Ok(())
}

fn check_bound_checksum_control(
    frame: &GuestStateFrame,
    bound: &GuestOperationBlock,
    original: &BasicBlock,
) -> Result<(), String> {
    check_checksum_eq(
        &bound.control.terminator,
        original.terminator(),
        "bound terminator",
    )?;
    let expected = match original.terminator() {
        Terminator::Branch { condition, .. } => {
            let slot = find_checksum_slot(frame, condition.value())?;
            check_checksum_eq(&slot.words, &1, "condition storage width")?;
            check_checksum_eq(
                &slot.type_kind,
                &TernaryCfgScalarKind::Bool,
                "condition type",
            )?;
            Some(*slot)
        },
        Terminator::Jump { .. } | Terminator::Return { value: None } => None,
        Terminator::Return { value: Some(_) } | Terminator::Switch { .. } => {
            return Err("unexpected checksum control".to_owned());
        },
    };
    check_checksum_eq(
        &bound.control.condition,
        &expected,
        "exact branch operand",
    )?;
    check_checksum_eq(
        &bound.control.return_value,
        &None,
        "void checksum return",
    )
}

fn check_bound_checksum_block(
    frame: &GuestStateFrame,
    bound: &GuestOperationBlock,
    original: &BasicBlock,
) -> Result<(), String> {
    check_checksum_eq(
        &(bound.function, bound.block),
        &(0, original.id().value()),
        "bound block identity",
    )?;
    check_checksum_eq(
        &bound.instructions.len(),
        &original.instructions().len(),
        "bound instruction count",
    )?;
    for (binding, located) in
        bound.instructions.iter().zip(original.instructions())
    {
        check_bound_checksum_operation(frame, binding, located)?;
    }
    check_bound_checksum_control(frame, bound, original)
}

#[test]
fn original_checksum_binds_all_dynamic_operations_to_disjoint_guest_cells()
-> Result<(), String> {
    let wire = source_locked_checksum_wire()?;
    let typed = typed_checksum_module(&wire)?;
    let plan = prepare_canonical_dynamic_cfg(&wire)
        .map_err(|error| format!("bound checksum: {error:?}"))?;
    let frame = checksum_state_frame(&plan)?;
    let [function] = typed.functions() else {
        return Err("expected one checksum function".to_owned());
    };
    check_checksum_eq(&plan.operation_blocks.len(), &7, "bound block count")?;
    check_checksum_eq(
        &plan.operation_blocks.len(),
        &function.blocks().len(),
        "all typed blocks bound",
    )?;
    for (bound, original) in plan.operation_blocks.iter().zip(function.blocks())
    {
        check_bound_checksum_block(frame, bound, original)?;
    }
    let operations = plan
        .operation_blocks
        .iter()
        .flat_map(|block| &block.instructions);
    let observed = operations.clone().count();
    let inputs = operations
        .clone()
        .filter(|binding| {
            matches!(binding.instruction, Instruction::Getchar { .. })
        })
        .count();
    let outputs = operations
        .filter(|binding| {
            matches!(binding.instruction, Instruction::ByteOutput { .. })
        })
        .count();
    let branches = plan
        .operation_blocks
        .iter()
        .filter(|block| block.control.condition.is_some())
        .count();
    check_checksum_eq(
        &(observed, inputs, outputs, branches),
        &(19, 2, 1, 2),
        "bound effect counts",
    )?;
    check_checksum_eq(
        &checksum_prelink()?,
        &plan,
        "deterministic runtime bindings",
    )
}

fn check_bound_checksum_literal(
    binding: &GuestOperationBinding,
    expected: u32,
) -> Result<(), String> {
    let slot = binding.write.ok_or("missing literal slot")?;
    check_checksum_eq(&slot.words, &2, "C32 literal slot width")?;
    let [low, high] = binding.constant_cells.as_slice() else {
        return Err("C32 literal must bind exactly two cells".to_owned());
    };
    check_checksum_eq(
        &low.destination,
        &slot.offset,
        "literal low destination",
    )?;
    check_checksum_eq(
        &Some(high.destination),
        &slot.offset.checked_add(1),
        "literal high destination",
    )?;
    check_checksum_condition(
        low.word < CURRENT_WORD_COUNT && high.word < CURRENT_WORD_COUNT,
        "literal outside N15 profile",
    )?;
    check_checksum_eq(
        &decode_i32_cells([low.word, high.word]),
        &Some(expected),
        "literal exact C32 bits",
    )
}

#[test]
fn checksum_literal_cell_bindings_keep_exact_c32_bits_and_source_order()
-> Result<(), String> {
    let wire = source_locked_checksum_wire()?;
    let original = typed_checksum_module(&wire)?;
    let plan = checksum_prelink()?;
    let frame = checksum_state_frame(&plan)?;
    let [function] = original.functions() else {
        return Err("expected one literal-bearing function".to_owned());
    };
    check_checksum_eq(
        &plan.operation_blocks.len(),
        &function.blocks().len(),
        "literal block count",
    )?;
    let mut constants = Vec::new();
    for (bound, typed) in plan.operation_blocks.iter().zip(function.blocks()) {
        check_bound_checksum_block(frame, bound, typed)?;
        for (binding, located) in
            bound.instructions.iter().zip(typed.instructions())
        {
            if let Instruction::ConstantInteger { constant, .. } =
                located.instruction()
            {
                let expected = checksum_constant(constant)?;
                check_bound_checksum_literal(binding, expected)?;
                constants.push(expected);
            } else {
                check_checksum_condition(
                    binding.constant_cells.is_empty(),
                    "nonliteral has constant cells",
                )?;
            }
        }
    }
    check_checksum_eq(
        &constants,
        &vec![0, u32::MAX, 1, 0, 3, 255],
        "source literal order",
    )
}

fn forged_checksum_operand_frames(
    frame: &GuestStateFrame,
) -> Result<Vec<GuestStateFrame>, String> {
    let mut wrong_function = frame.clone();
    wrong_function.function = wrong_function
        .function
        .checked_add(1)
        .ok_or("function overflow")?;
    let mut wrong_value = frame.clone();
    wrong_value.values.first_mut().ok_or("missing slot")?.value = 998;
    let mut wrong_offset = frame.clone();
    let slot = wrong_offset.values.first_mut().ok_or("missing slot")?;
    slot.offset = slot.offset.checked_add(1).ok_or("offset overflow")?;
    let mut wrong_type = frame.clone();
    wrong_type
        .values
        .first_mut()
        .ok_or("missing slot")?
        .type_kind = TernaryCfgScalarKind::Bool;
    let mut wrong_width = frame.clone();
    let width_slot = wrong_width.values.first_mut().ok_or("missing slot")?;
    width_slot.words =
        width_slot.words.checked_add(1).ok_or("width overflow")?;
    let mut missing = frame.clone();
    check_checksum_condition(
        missing.values.pop().is_some(),
        "missing fixture slot",
    )?;
    let mut reordered = frame.clone();
    let [first, second, ..] = reordered.values.as_mut_slice() else {
        return Err("missing two slots for order mutation".to_owned());
    };
    swap(first, second);
    Ok(vec![
        wrong_function,
        wrong_value,
        wrong_offset,
        wrong_type,
        wrong_width,
        missing,
        reordered,
    ])
}

#[test]
fn runtime_operand_binder_rejects_forged_frame_identity_and_cell_geometry()
-> Result<(), String> {
    use super::typed_cfg_adapter::state_operations::bind_function_operations;

    let wire = source_locked_checksum_wire()?;
    let original = typed_checksum_module(&wire)?;
    let [function] = original.functions() else {
        return Err("expected one operand-bearing function".to_owned());
    };
    let plan = checksum_prelink()?;
    let frame = checksum_state_frame(&plan)?;
    check_checksum_eq(
        &bind_function_operations(&original, function, frame),
        &Ok(plan.operation_blocks.clone()),
        "valid runtime binding",
    )?;
    for forged in forged_checksum_operand_frames(frame)? {
        check_checksum_condition(&forged != frame, "unchanged frame mutation")?;
        check_checksum_eq(
            &bind_function_operations(&original, function, &forged),
            &Err(TypedCfgAdapterError::GuestStateAllocation),
            "forged runtime frame",
        )?;
    }
    Ok(())
}

fn source_locked_checksum_wire() -> Result<Vec<u8>, String> {
    let (wire, mode) =
        canonical_guest_typed_ir_with_source(NORMALIZED, Some(SOURCE))
            .map_err(|error| {
                format!("frozen checksum source rejected: {error:?}")
            })?;
    if mode != FrontendGuestMode::DynamicEofChecksum {
        return Err(format!("unexpected frozen checksum mode: {mode:?}"));
    }
    Ok(wire)
}

fn relocated_checksum_address(base: u32, offset: u32) -> Result<u32, String> {
    base.checked_add(offset)
        .filter(|&address| address < CURRENT_WORD_COUNT)
        .ok_or_else(|| "checksum address outside N15 memory".to_owned())
}

fn check_placed_checksum_operand(
    base: u32,
    placed: &GuestPlacedOperand,
    original: &GuestStorageValue,
) -> Result<(), String> {
    check_checksum_eq(
        &(placed.address, placed.value, placed.words, placed.type_kind),
        &(
            relocated_checksum_address(base, original.offset)?,
            original.value,
            original.words,
            original.type_kind,
        ),
        "relocated SSA scalar",
    )?;
    for word in 0..original.words {
        let offset = original
            .offset
            .checked_add(word)
            .ok_or("scalar offset overflow")?;
        check_checksum_eq(
            &placed.cell_address(word),
            &Some(relocated_checksum_address(base, offset)?),
            "absolute operand word",
        )?;
    }
    check_checksum_eq(
        &placed.cell_address(original.words),
        &None,
        "operand extent",
    )?;
    check_checksum_condition(
        placed.address >= base
            && placed
                .address
                .checked_add(placed.words)
                .zip(base.checked_add(39))
                .is_some_and(|(end, limit)| end <= limit),
        "placed operand outside checksum frame",
    )
}

fn check_placed_checksum_optional(
    base: u32,
    placed: Option<&GuestPlacedOperand>,
    original: Option<&GuestStorageValue>,
) -> Result<(), String> {
    match (placed, original) {
        (Some(linked), Some(slot)) => {
            check_placed_checksum_operand(base, linked, slot)
        },
        (None, None) => Ok(()),
        (Some(_), None) | (None, Some(_)) => {
            Err("placed operand presence differs from SSA".to_owned())
        },
    }
}

fn check_placed_checksum_instruction(
    base: u32,
    placed: &GuestPlacedInstruction,
    original: &GuestOperationBinding,
) -> Result<(), String> {
    check_checksum_eq(
        &placed.instruction,
        &original.instruction,
        "placed instruction",
    )?;
    check_checksum_eq(&placed.span, &original.span, "placed span")?;
    check_checksum_eq(
        &placed.reads.len(),
        &original.reads.len(),
        "placed read count",
    )?;
    for (linked, slot) in placed.reads.iter().zip(&original.reads) {
        check_placed_checksum_operand(base, linked, slot)?;
    }
    check_placed_checksum_optional(
        base,
        placed.write.as_ref(),
        original.write.as_ref(),
    )?;
    check_checksum_eq(
        &placed.constant_cells.len(),
        &original.constant_cells.len(),
        "placed literal count",
    )?;
    for (word, cell) in
        placed.constant_cells.iter().zip(&original.constant_cells)
    {
        check_checksum_eq(
            &(word.address, word.word),
            &(
                relocated_checksum_address(base, cell.destination)?,
                cell.word,
            ),
            "placed literal",
        )?;
    }
    Ok(())
}

fn check_placed_checksum_block(
    base: u32,
    placed: &GuestPlacedBlock,
    original: &GuestOperationBlock,
) -> Result<(), String> {
    check_checksum_eq(
        &(placed.function, placed.block),
        &(original.function, original.block),
        "placed block identity",
    )?;
    check_checksum_eq(
        &placed.instructions.len(),
        &original.instructions.len(),
        "placed instruction count",
    )?;
    for (linked, bound) in
        placed.instructions.iter().zip(&original.instructions)
    {
        check_placed_checksum_instruction(base, linked, bound)?;
    }
    check_placed_checksum_optional(
        base,
        placed.condition.as_ref(),
        original.control.condition.as_ref(),
    )?;
    check_placed_checksum_optional(
        base,
        placed.return_value.as_ref(),
        original.control.return_value.as_ref(),
    )
}

fn check_placed_checksum_copies(
    base: u32,
    placed: &[GuestPlacedCellCopy],
    original: &[GuestCellCopy],
) -> Result<(), String> {
    check_checksum_eq(&placed.len(), &original.len(), "placed copy count")?;
    for (linked, source) in placed.iter().zip(original) {
        check_checksum_eq(
            &(linked.source, linked.destination),
            &(
                relocated_checksum_address(base, source.source)?,
                relocated_checksum_address(base, source.destination)?,
            ),
            "placed phi copy",
        )?;
    }
    Ok(())
}

fn check_placed_checksum_edge(
    base: u32,
    placed: &GuestPlacedPhiEdge,
    original: &GuestCellEdge,
) -> Result<(), String> {
    check_checksum_eq(
        &(placed.function, placed.predecessor, placed.successor),
        &(original.function, original.predecessor, original.successor),
        "placed phi edge identity",
    )?;
    check_placed_checksum_copies(base, &placed.snapshots, &original.snapshots)?;
    check_placed_checksum_copies(base, &placed.commits, &original.commits)
}

fn check_source_checksum_relocation(
    base: u32,
    relocated: &GuestRelocatedCfgPlan,
    original: &PrelinkCfgPlan,
) -> Result<(), String> {
    check_checksum_eq(
        &relocated.prelink,
        original,
        "original prelink preserved",
    )?;
    let [placement] = relocated.state_placements.as_slice() else {
        return Err("expected one relocated frame".to_owned());
    };
    let end = base.checked_add(43).ok_or("relocated end overflow")?;
    check_checksum_eq(
        &(
            placement.base,
            placement.end_exclusive,
            placement.source_cells,
        ),
        &(base, end, 2048),
        "absolute frame extent",
    )?;
    check_checksum_eq(
        &relocated.operation_blocks.len(),
        &7,
        "placed block count",
    )?;
    check_checksum_eq(
        &relocated.operation_blocks.len(),
        &original.operation_blocks.len(),
        "all operations placed",
    )?;
    check_checksum_eq(&relocated.phi_edges.len(), &4, "placed phi edge count")?;
    check_checksum_eq(
        &relocated.phi_edges.len(),
        &original.cell_edges.len(),
        "all phi edges placed",
    )?;
    for (placed, bound) in relocated
        .operation_blocks
        .iter()
        .zip(&original.operation_blocks)
    {
        check_placed_checksum_block(base, placed, bound)?;
        check_checksum_relocated_control(relocated, placed, bound)?;
    }
    for (placed, bound) in relocated.phi_edges.iter().zip(&original.cell_edges)
    {
        check_placed_checksum_edge(base, placed, bound)?;
    }
    Ok(())
}

fn prove_source_checksum_relocation() -> Result<(), String> {
    use super::typed_cfg_adapter::state_relocation::relocate_source_locked_cfg;

    let wire = source_locked_checksum_wire()?;
    let original = checksum_prelink()?;
    // Exercise exactly adjacent code/data, the historical interior
    // placement, and the last non-wrapping reservation.
    for base in [2048, 4096, CURRENT_WORD_COUNT - 43] {
        let relocated = relocate_source_locked_cfg(&wire, 2048, base)
            .map_err(|error| format!("relocation at {base}: {error:?}"))?;
        check_source_checksum_relocation(base, &relocated, &original)?;
        check_checksum_eq(
            &relocate_source_locked_cfg(&wire, 2048, base),
            &Ok(relocated),
            "deterministic placement",
        )?;
    }
    Ok(())
}

fn expected_checksum_control_edge(
    relocated: &GuestRelocatedCfgPlan,
    block: &GuestPlacedBlock,
    successor: u32,
) -> GuestPlacedControlEdge {
    let phi = relocated.phi_edges.iter().find(|edge| {
        (edge.function, edge.predecessor, edge.successor)
            == (block.function, block.block, successor)
    });
    GuestPlacedControlEdge {
        commits: phi.map_or_else(Vec::new, |edge| edge.commits.clone()),
        snapshots: phi.map_or_else(Vec::new, |edge| edge.snapshots.clone()),
        successor,
    }
}

fn check_checksum_relocated_control(
    relocated: &GuestRelocatedCfgPlan,
    block: &GuestPlacedBlock,
    original: &GuestOperationBlock,
) -> Result<(), String> {
    match (&block.control, &original.control.terminator) {
        (GuestPlacedControl::Jump { edge }, Terminator::Jump { target }) => {
            check_checksum_eq(
                edge,
                &expected_checksum_control_edge(
                    relocated,
                    block,
                    target.value(),
                ),
                "placed jump",
            )
        },
        (
            GuestPlacedControl::Branch { when_false, when_true },
            Terminator::Branch {
                false_target,
                true_target,
                ..
            },
        ) => {
            check_checksum_eq(
                when_false,
                &expected_checksum_control_edge(
                    relocated,
                    block,
                    false_target.value(),
                ),
                "unselected false edge",
            )?;
            check_checksum_eq(
                when_true,
                &expected_checksum_control_edge(
                    relocated,
                    block,
                    true_target.value(),
                ),
                "unselected true edge",
            )
        },
        (GuestPlacedControl::Return, Terminator::Return { value: None }) => {
            Ok(())
        },
        _ => Err("relocation lost canonical control".to_owned()),
    }
}

#[test]
fn source_checksum_control_edges_bind_their_own_phi_copies()
-> Result<(), String> {
    use super::typed_cfg_adapter::state_relocation::relocate_source_locked_cfg;

    let wire = source_locked_checksum_wire()?;
    let relocated = relocate_source_locked_cfg(&wire, 2048, 4096)
        .map_err(|error| format!("control relocation: {error:?}"))?;
    check_checksum_eq(
        &relocated.operation_blocks.len(),
        &relocated.prelink.operation_blocks.len(),
        "all controls placed",
    )?;
    for (block, original) in relocated
        .operation_blocks
        .iter()
        .zip(&relocated.prelink.operation_blocks)
    {
        check_checksum_relocated_control(&relocated, block, original)?;
    }
    let controls = relocated
        .operation_blocks
        .iter()
        .map(|block| &block.control);
    let branches = controls
        .clone()
        .filter(|control| matches!(control, GuestPlacedControl::Branch { .. }))
        .count();
    let jumps = controls
        .clone()
        .filter(|control| matches!(control, GuestPlacedControl::Jump { .. }))
        .count();
    let returns = controls
        .filter(|control| matches!(control, GuestPlacedControl::Return))
        .count();
    check_checksum_eq(
        &(branches, jumps, returns),
        &(2, 4, 1),
        "placed control census",
    )?;
    check_checksum_placed_backedge(&relocated)
}

fn check_checksum_placed_backedge(
    relocated: &GuestRelocatedCfgPlan,
) -> Result<(), String> {
    // Both loop-carried C32 snapshots precede the four commits.
    let backedge = relocated
        .operation_blocks
        .get(5)
        .ok_or("missing block five")?;
    let GuestPlacedControl::Jump { edge } = &backedge.control else {
        return Err("block five does not jump".to_owned());
    };
    check_checksum_eq(
        &(edge.successor, edge.snapshots.len(), edge.commits.len()),
        &(1, 4, 4),
        "placed loop backedge",
    )?;
    check_checksum_condition(
        edge.snapshots.iter().all(|copy| {
            (4096..4135).contains(&copy.source)
                && (4135..4139).contains(&copy.destination)
        }),
        "backedge snapshot crosses wrong placed storage",
    )?;
    check_checksum_condition(
        edge.commits.iter().all(|copy| {
            (4135..4139).contains(&copy.source)
                && (4096..4135).contains(&copy.destination)
        }),
        "backedge commit crosses wrong placed storage",
    )
}

// These are proposed *code* intervals for the original seven C23 blocks.
// No bytes or Malbolge instruction placement are produced by this test.
fn checksum_proposed_code_blocks() -> Vec<GuestCodeBlockPlacement> {
    [
        (0, 64, 79, 80),
        (1, 80, 99, 100),
        (2, 104, 115, 116),
        (3, 128, 143, 144),
        (4, 144, 151, 152),
        (5, 160, 199, 200),
        (6, 224, 239, 240),
    ]
    .into_iter()
    .map(|(block, start, control_start, end_exclusive)| {
        GuestCodeBlockPlacement {
            block,
            control_start,
            end_exclusive,
            function: 0,
            start,
        }
    })
    .collect()
}

// Edge-local phi copies must run before entering a shared successor. These
// unverified intervals reserve separate predecessor-specific landing pads.
fn checksum_proposed_phi_edge_pads() -> Vec<GuestCodeEdgePadPlacement> {
    [
        (0, 1, 256, 280),
        (3, 5, 288, 304),
        (4, 5, 312, 328),
        (5, 1, 336, 376),
    ]
    .into_iter()
    .map(|(predecessor, successor, start, end_exclusive)| {
        GuestCodeEdgePadPlacement {
            end_exclusive,
            function: 0,
            kind: GuestCodeEdgeKind::Jump,
            predecessor,
            start,
            successor,
        }
    })
    .collect()
}

fn checksum_minimum_operation_width(
    operation: &GuestPlacedInstruction,
) -> Result<u32, String> {
    let writes = operation.write.map_or(0, |slot| slot.words);
    let input = u32::from(matches!(
        operation.instruction,
        PlacedInstruction::Getchar { .. } | PlacedInstruction::ByteInput { .. }
    ));
    let effects = writes
        .checked_add(input)
        .ok_or("operation effect count overflow")?;
    let literals = u32::try_from(operation.constant_cells.len())
        .map_err(|error| format!("literal count: {error}"))?;
    Ok(effects.max(literals).max(1))
}

fn check_proposed_checksum_block_sites(
    block: &GuestPlacedBlock,
    proposal: &GuestCodeBlockPlacement,
    sites: &[&GuestCodeOperationSite],
) -> Result<(), String> {
    check_checksum_eq(
        &(block.function, block.block),
        &(proposal.function, proposal.block),
        "source block identity",
    )?;
    check_checksum_eq(
        &sites.len(),
        &block.instructions.len(),
        "one reservation per source operation",
    )?;
    let mut next = proposal.start;
    for (index, (site, operation)) in
        sites.iter().zip(&block.instructions).enumerate()
    {
        let ordinal = u32::try_from(index)
            .map_err(|error| format!("operation ordinal: {error}"))?;
        let end = next
            .checked_add(checksum_minimum_operation_width(operation)?)
            .ok_or("operation reservation overflow")?;
        check_checksum_eq(
            &(site.ordinal, site.start, site.end_exclusive),
            &(ordinal, next, end),
            "ordered minimum reservation",
        )?;
        check_checksum_condition(
            site.end_exclusive <= proposal.control_start,
            "operation overlaps control",
        )?;
        next = end;
    }
    Ok(())
}

fn check_proposed_checksum_operation_sites(
    addressed: &GuestAddressedCfgPlan,
) -> Result<(), String> {
    check_checksum_eq(
        &addressed.relocated.operation_blocks.len(),
        &addressed.code_blocks.len(),
        "one interval per source block",
    )?;
    let mut count = 0usize;
    for (block, proposal) in addressed
        .relocated
        .operation_blocks
        .iter()
        .zip(&addressed.code_blocks)
    {
        let sites = addressed
            .operation_sites
            .iter()
            .filter(|site| {
                (site.function, site.block) == (block.function, block.block)
            })
            .collect::<Vec<_>>();
        check_proposed_checksum_block_sites(block, proposal, &sites)?;
        count = count
            .checked_add(sites.len())
            .ok_or("source operation count overflow")?;
    }
    check_checksum_eq(&count, &19, "source operation census")?;
    check_checksum_eq(
        &addressed.operation_sites.len(),
        &count,
        "no extra operation reservations",
    )
}

fn expected_checksum_code_effects(
    operation: &GuestPlacedInstruction,
) -> Result<Vec<GuestCodeOperationEffect>, String> {
    let mut effects = Vec::new();
    match operation.instruction {
        PlacedInstruction::Getchar { .. } => {
            let destination = operation.write.ok_or("getchar has no result")?;
            check_checksum_eq(&destination.words, &2, "C23 int width")?;
            effects.push(GuestCodeOperationEffect::Input {
                destination,
                semantics: GuestCodeInputSemantics::SignedC23 {
                    c23_eof_cells: [4_644_102, 299],
                    raw_eof_word: 14_348_906,
                },
            });
        },
        PlacedInstruction::ByteOutput { .. } => {
            let [source] = operation.reads.as_slice() else {
                return Err(
                    "byte output does not have exactly one operand".to_owned()
                );
            };
            effects.push(GuestCodeOperationEffect::Output { source: *source });
        },
        PlacedInstruction::AddressOffset { .. }
        | PlacedInstruction::AutomaticAllocate { .. }
        | PlacedInstruction::Binary { .. }
        | PlacedInstruction::ByteInput { .. }
        | PlacedInstruction::Call { .. }
        | PlacedInstruction::Cast { .. }
        | PlacedInstruction::Compare { .. }
        | PlacedInstruction::ConstantInteger { .. }
        | PlacedInstruction::FunctionAddress { .. }
        | PlacedInstruction::Load { .. }
        | PlacedInstruction::Store { .. } => {},
    }
    if let Some(slot) = operation.write {
        let end = slot
            .address
            .checked_add(slot.words)
            .ok_or("physical store range overflow")?;
        for destination in slot.address..end {
            let literal = operation
                .constant_cells
                .iter()
                .find(|word| word.address == destination)
                .map(|word| word.word);
            effects
                .push(GuestCodeOperationEffect::Store { destination, literal });
        }
    }
    if effects.is_empty() {
        effects.push(GuestCodeOperationEffect::Compute);
    }
    Ok(effects)
}

fn reconstruct_checksum_effect_sites(
    addressed: &GuestAddressedCfgPlan,
) -> Result<Vec<GuestCodeOperationEffectSite>, String> {
    let mut expected = Vec::new();
    for site in &addressed.operation_sites {
        let operation = addressed
            .relocated
            .operation_blocks
            .iter()
            .find(|block| {
                (block.function, block.block) == (site.function, site.block)
            })
            .and_then(|block| {
                usize::try_from(site.ordinal)
                    .ok()
                    .and_then(|ordinal| block.instructions.get(ordinal))
            })
            .ok_or("operation site lacks source operation")?;
        let effects = expected_checksum_code_effects(operation)?;
        let code_range = site.start..site.end_exclusive;
        check_checksum_eq(
            &code_range.len(),
            &effects.len(),
            "physical effect width",
        )?;
        expected.extend(code_range.zip(effects).map(
            |(code_address, effect)| GuestCodeOperationEffectSite {
                block: site.block,
                code_address,
                effect,
                function: site.function,
                ordinal: site.ordinal,
            },
        ));
    }
    Ok(expected)
}

fn check_proposed_checksum_effect_sites(
    addressed: &GuestAddressedCfgPlan,
) -> Result<(), String> {
    let expected = reconstruct_checksum_effect_sites(addressed)?;
    check_checksum_eq(
        &addressed.operation_effect_sites,
        &expected,
        "exact source-ordered input, output and store obligations",
    )?;
    check_checksum_eq(&expected.len(), &36, "effect census")?;
    let input_addresses = expected
        .iter()
        .filter_map(|site| {
            matches!(site.effect, GuestCodeOperationEffect::Input { .. })
                .then_some(site.code_address)
        })
        .collect::<BTreeSet<_>>();
    check_checksum_eq(
        &input_addresses.len(),
        &2,
        "distinct signed input sites",
    )?;
    check_checksum_eq(
        &expected
            .iter()
            .filter(|site| {
                matches!(site.effect, GuestCodeOperationEffect::Output { .. })
            })
            .count(),
        &1,
        "one output obligation",
    )?;
    check_checksum_condition(
        expected.iter().any(|site| {
            matches!(site.effect, GuestCodeOperationEffect::Store {
                literal: Some(_),
                ..
            })
        }),
        "missing authenticated literal stores",
    )
}

fn check_checksum_code_edge(
    addressed: &GuestAddressedCfgPlan,
    edge: &GuestCodeControlEdge,
) -> Result<(), String> {
    let predecessor_key = (edge.function, edge.predecessor);
    let successor_key = (edge.function, edge.successor);
    let predecessor = addressed
        .relocated
        .operation_blocks
        .iter()
        .find(|block| (block.function, block.block) == predecessor_key)
        .ok_or("missing source predecessor")?;
    let predecessor_code = addressed
        .code_blocks
        .iter()
        .find(|block| (block.function, block.block) == predecessor_key)
        .ok_or("missing predecessor code")?;
    let target = addressed
        .code_blocks
        .iter()
        .find(|block| (block.function, block.block) == successor_key)
        .ok_or("missing successor code")?;
    let kind = match edge.predecessor {
        1 | 2 if edge.successor == 2 || edge.successor == 3 => {
            GuestCodeEdgeKind::WhenTrue
        },
        1 | 2 => GuestCodeEdgeKind::WhenFalse,
        _ => GuestCodeEdgeKind::Jump,
    };
    check_checksum_eq(
        &(
            edge.function,
            edge.condition,
            edge.control_address,
            edge.kind,
            edge.target_address,
        ),
        &(
            0,
            predecessor.condition,
            predecessor_code.control_start,
            kind,
            target.start,
        ),
        "source control identity",
    )?;
    check_checksum_code_edge_phi(addressed, edge, target.start)
}

fn check_checksum_code_edge_phi(
    addressed: &GuestAddressedCfgPlan,
    edge: &GuestCodeControlEdge,
    target_start: u32,
) -> Result<(), String> {
    let phi = addressed.relocated.phi_edges.iter().find(|candidate| {
        (
            candidate.function,
            candidate.predecessor,
            candidate.successor,
        ) == (edge.function, edge.predecessor, edge.successor)
    });
    let pad = addressed.edge_pads.iter().find(|candidate| {
        (
            candidate.function,
            candidate.predecessor,
            candidate.successor,
            candidate.kind,
        ) == (edge.function, edge.predecessor, edge.successor, edge.kind)
    });
    check_checksum_eq(
        &edge.entry_address,
        &pad.map_or(target_start, |candidate| candidate.start),
        "predecessor-specific phi pad entry",
    )?;
    check_checksum_eq(
        &edge.snapshots.as_slice(),
        &phi.map_or::<&[GuestPlacedCellCopy], _>(&[], |candidate| {
            candidate.snapshots.as_slice()
        }),
        "source snapshots",
    )?;
    check_checksum_eq(
        &edge.commits.as_slice(),
        &phi.map_or::<&[GuestPlacedCellCopy], _>(&[], |candidate| {
            candidate.commits.as_slice()
        }),
        "source commits",
    )?;
    check_checksum_code_copy_sites(edge, pad)
}

fn check_checksum_code_copy_sites(
    edge: &GuestCodeControlEdge,
    pad: Option<&GuestCodeEdgePadPlacement>,
) -> Result<(), String> {
    let snapshot_copies = edge
        .snapshot_sites
        .iter()
        .map(|site| site.copy)
        .collect::<Vec<_>>();
    let commit_copies = edge
        .commit_sites
        .iter()
        .map(|site| site.copy)
        .collect::<Vec<_>>();
    check_checksum_eq(&snapshot_copies, &edge.snapshots, "ordered snapshots")?;
    check_checksum_eq(&commit_copies, &edge.commits, "ordered commits")?;
    let actual = edge
        .snapshot_sites
        .iter()
        .chain(&edge.commit_sites)
        .map(|site| site.code_address)
        .collect::<Vec<_>>();
    if let Some(placement) = pad {
        let exit = placement
            .end_exclusive
            .checked_sub(1)
            .ok_or("invalid pad end")?;
        let width = u32::try_from(actual.len())
            .map_err(|error| format!("phi effect count: {error}"))?;
        let first = exit.checked_sub(width).ok_or("phi pad too short")?;
        check_checksum_condition(
            first >= placement.start,
            "phi copies start outside their pad",
        )?;
        check_checksum_eq(
            &edge.pad_exit_address,
            &Some(exit),
            "reserved phi exit",
        )?;
        check_checksum_eq(
            &actual,
            &(first..exit).collect::<Vec<_>>(),
            "contiguous phi copy suffix",
        )?;
        check_checksum_eq(
            &actual.last().and_then(|cell| cell.checked_add(1)),
            &Some(exit),
            "final phi commit precedes exit",
        )
    } else {
        check_checksum_eq(
            &edge.pad_exit_address,
            &None,
            "no synthetic phi exit",
        )?;
        check_checksum_condition(
            actual.is_empty(),
            "phi-free edge has copy sites",
        )
    }
}

fn check_checksum_code_edges(
    addressed: &GuestAddressedCfgPlan,
) -> Result<(), String> {
    let mut targets = Vec::new();
    let mut suffixes = Vec::new();
    for edge in &addressed.control_edges {
        check_checksum_code_edge(addressed, edge)?;
        targets.push((edge.predecessor, edge.successor, edge.target_address));
        if let (Some(snapshot), Some(commit), Some(exit)) = (
            edge.snapshot_sites.first(),
            edge.commit_sites.first(),
            edge.pad_exit_address,
        ) {
            suffixes.push((
                edge.predecessor,
                edge.successor,
                snapshot.code_address,
                commit.code_address,
                exit,
            ));
        }
    }
    targets.sort_unstable();
    suffixes.sort_unstable();
    check_checksum_eq(
        &targets,
        &vec![
            (0, 1, 80),
            (1, 2, 104),
            (1, 6, 224),
            (2, 3, 128),
            (2, 4, 144),
            (3, 5, 160),
            (4, 5, 160),
            (5, 1, 80),
        ],
        "all eight source control targets",
    )?;
    check_checksum_eq(
        &suffixes,
        &vec![
            (0, 1, 271, 275, 279),
            (3, 5, 299, 301, 303),
            (4, 5, 323, 325, 327),
            (5, 1, 367, 371, 375),
        ],
        "all four ordered phi-copy suffixes",
    )?;
    let backedge = addressed.control_edges.last().ok_or("missing backedge")?;
    check_checksum_eq(
        &(
            backedge.predecessor,
            backedge.successor,
            backedge.snapshots.len(),
            backedge.commits.len(),
            backedge.entry_address,
            backedge.target_address,
        ),
        &(5, 1, 4, 4, 336, 80),
        "canonical loop backedge",
    )
}

#[test]
fn source_checksum_proposed_code_entries_bind_all_unselected_control_edges()
-> Result<(), String> {
    let wire = source_locked_checksum_wire()?;
    let proposed = checksum_proposed_code_blocks();
    let pads = checksum_proposed_phi_edge_pads();
    let mut reordered = proposed.clone();
    reordered.reverse();
    let mut reversed_pads = pads.clone();
    reversed_pads.reverse();
    let addressed = bind_source_locked_cfg_code_targets(
        &wire,
        2048,
        4096,
        GuestCodeProposals {
            code_blocks: &reordered,
            edge_pads: &reversed_pads,
        },
    )
    .map_err(|error| format!("source code obligations: {error:?}"))?;
    check_checksum_eq(&addressed.code_blocks, &proposed, "canonical blocks")?;
    check_checksum_eq(&addressed.edge_pads, &pads, "canonical phi pads")?;
    check_proposed_checksum_operation_sites(&addressed)?;
    check_proposed_checksum_effect_sites(&addressed)?;
    check_checksum_code_edges(&addressed)?;
    check_checksum_eq(
        &addressed.function_entries,
        &vec![GuestCodeFunctionEntry {
            address: 64,
            block: 0,
            function: 0,
        }],
        "function entry",
    )?;
    check_checksum_eq(
        &addressed.return_sites,
        &vec![GuestCodeReturnSite {
            address: 239,
            block: 6,
            function: 0,
            value: None,
        }],
        "function return",
    )?;
    check_checksum_eq(
        &bind_source_locked_cfg_code_targets(
            &wire,
            2048,
            4096,
            GuestCodeProposals {
                code_blocks: &proposed,
                edge_pads: &pads,
            },
        ),
        &Ok(addressed),
        "proposal order independence",
    )
}

fn checksum_code_plan() -> Result<GuestAddressedCfgPlan, String> {
    let wire = source_locked_checksum_wire()?;
    bind_source_locked_cfg_code_targets(&wire, 2048, 4096, GuestCodeProposals {
        code_blocks: &checksum_proposed_code_blocks(),
        edge_pads: &checksum_proposed_phi_edge_pads(),
    })
    .map_err(|error| format!("source code obligations: {error:?}"))
}

fn duplicate_checksum_store(
    addressed: &mut GuestAddressedCfgPlan,
) -> Result<(), String> {
    let mut stores =
        addressed.operation_effect_sites.iter_mut().filter(|site| {
            matches!(site.effect, GuestCodeOperationEffect::Store { .. })
        });
    let first = stores.next().ok_or("missing first store")?.effect;
    let second = stores.next().ok_or("missing second store")?;
    check_checksum_condition(
        first != second.effect,
        "store fixture is identical",
    )?;
    second.effect = first;
    Ok(())
}

fn erase_checksum_signed_eof(
    addressed: &mut GuestAddressedCfgPlan,
) -> Result<(), String> {
    let site = addressed
        .operation_effect_sites
        .iter_mut()
        .find(|site| {
            matches!(site.effect, GuestCodeOperationEffect::Input { .. })
        })
        .ok_or("missing signed input")?;
    let GuestCodeOperationEffect::Input { destination, semantics } =
        site.effect
    else {
        return Err("missing input effect".to_owned());
    };
    check_checksum_condition(
        matches!(semantics, GuestCodeInputSemantics::SignedC23 { .. }),
        "expected C23 input semantics",
    )?;
    site.effect = GuestCodeOperationEffect::Input {
        destination,
        semantics: GuestCodeInputSemantics::ByteU8,
    };
    Ok(())
}

fn forge_checksum_output_order(
    addressed: &mut GuestAddressedCfgPlan,
) -> Result<(), String> {
    let index = addressed
        .operation_effect_sites
        .iter()
        .position(|site| {
            matches!(site.effect, GuestCodeOperationEffect::Output { .. })
        })
        .ok_or("missing output")?;
    let previous = index.checked_sub(1).ok_or("output is first effect")?;
    addressed.operation_effect_sites.swap(previous, index);
    Ok(())
}

#[test]
fn checksum_code_effect_oracle_rejects_same_count_forged_obligations()
-> Result<(), String> {
    type PlanMutation = fn(&mut GuestAddressedCfgPlan) -> Result<(), String>;

    let original = checksum_code_plan()?;
    check_proposed_checksum_effect_sites(&original)?;
    let mutations: [(&str, PlanMutation); 3] = [
        ("duplicate store", duplicate_checksum_store),
        (
            "raw EOF instead of C23 conversion",
            erase_checksum_signed_eof,
        ),
        ("reordered output", forge_checksum_output_order),
    ];
    for (label, mutation) in mutations {
        let mut forged = original.clone();
        mutation(&mut forged)?;
        check_checksum_eq(
            &forged.operation_effect_sites.len(),
            &original.operation_effect_sites.len(),
            "same-count negative control",
        )?;
        check_checksum_condition(
            forged != original,
            "negative control did not change plan",
        )?;
        check_checksum_condition(
            check_proposed_checksum_effect_sites(&forged).is_err(),
            label,
        )?;
    }
    Ok(())
}

fn check_checksum_minimum_plan(
    planned: &GuestAddressedCfgPlan,
) -> Result<(), String> {
    let block_extents = planned
        .code_blocks
        .iter()
        .map(|block| (block.start, block.control_start, block.end_exclusive))
        .collect::<Vec<_>>();
    check_checksum_eq(
        &block_extents,
        &vec![
            (0, 15, 16),
            (16, 17, 18),
            (18, 21, 22),
            (22, 26, 27),
            (27, 31, 32),
            (32, 39, 40),
            (40, 42, 43),
        ],
        "exact minimum source-block geometry",
    )?;
    let pad_extents = planned
        .edge_pads
        .iter()
        .map(|pad| {
            (pad.predecessor, pad.successor, pad.start, pad.end_exclusive)
        })
        .collect::<Vec<_>>();
    check_checksum_eq(
        &pad_extents,
        &vec![
            (0, 1, 43, 52),
            (3, 5, 52, 57),
            (4, 5, 57, 62),
            (5, 1, 62, 71),
        ],
        "exact minimum phi-pad geometry",
    )?;
    check_checksum_eq(
        &(
            planned.operation_sites.len(),
            planned.operation_effect_sites.len(),
            planned.control_edges.len(),
            planned.return_sites.len(),
        ),
        &(19, 36, 8, 1),
        "minimum code obligations",
    )?;
    let [frame] = planned.relocated.state_placements.as_slice() else {
        return Err("expected exactly one state placement".to_owned());
    };
    let [entry] = planned.function_entries.as_slice() else {
        return Err("expected exactly one function entry".to_owned());
    };
    check_checksum_eq(
        &(frame.base, frame.end_exclusive, entry.address),
        &(128, 171, 0),
        "data and entry geometry",
    )
}

fn check_shifted_checksum_minimum_plan(
    planned: &GuestAddressedCfgPlan,
    shifted: &GuestAddressedCfgPlan,
) -> Result<(), String> {
    check_checksum_eq(
        &shifted.code_blocks.len(),
        &planned.code_blocks.len(),
        "shifted block census",
    )?;
    check_checksum_eq(
        &shifted.edge_pads.len(),
        &planned.edge_pads.len(),
        "shifted pad census",
    )?;
    for (original, moved) in
        planned.code_blocks.iter().zip(&shifted.code_blocks)
    {
        check_checksum_eq(
            &(
                moved.function,
                moved.block,
                moved.start.checked_sub(12),
                moved.control_start.checked_sub(12),
                moved.end_exclusive.checked_sub(12),
            ),
            &(
                original.function,
                original.block,
                Some(original.start),
                Some(original.control_start),
                Some(original.end_exclusive),
            ),
            "all shifted block bounds",
        )?;
    }
    for (original, moved) in planned.edge_pads.iter().zip(&shifted.edge_pads) {
        check_checksum_eq(
            &(
                moved.function,
                moved.predecessor,
                moved.successor,
                moved.kind,
                moved.start.checked_sub(12),
                moved.end_exclusive.checked_sub(12),
            ),
            &(
                original.function,
                original.predecessor,
                original.successor,
                original.kind,
                Some(original.start),
                Some(original.end_exclusive),
            ),
            "all shifted phi-pad bounds",
        )?;
    }
    check_shifted_checksum_frame(planned, shifted)
}

fn check_shifted_checksum_frame(
    planned: &GuestAddressedCfgPlan,
    shifted: &GuestAddressedCfgPlan,
) -> Result<(), String> {
    let [original_frame] = planned.relocated.state_placements.as_slice() else {
        return Err("missing original frame".to_owned());
    };
    let [shifted_frame] = shifted.relocated.state_placements.as_slice() else {
        return Err("missing shifted frame".to_owned());
    };
    check_checksum_eq(
        &(
            shifted_frame.base,
            shifted_frame.end_exclusive,
            shifted_frame.source_cells,
        ),
        &(original_frame.base, original_frame.end_exclusive, 100),
        "code relocation preserves data frame and records new source extent",
    )
}

fn refuse_invalid_minimum_checksum_plans(wire: &[u8]) -> Result<(), String> {
    use super::typed_cfg_adapter::state_relocation::{
        plan_source_locked_cfg_minimum_code_targets,
        source_locked_cfg_minimum_code_cells,
    };
    for (cells, start, label) in [
        (70, 0, "one cell short of minimum extent"),
        (91, 21, "shifted source too small"),
        (91, u32::MAX, "offset arithmetic cannot wrap"),
    ] {
        check_checksum_eq(
            &plan_source_locked_cfg_minimum_code_targets(
                wire, cells, 128, start,
            ),
            &Err(GuestCodePlacementError::InvalidCodePlacement),
            label,
        )?;
    }
    check_checksum_eq(
        &plan_source_locked_cfg_minimum_code_targets(wire, 91, 90, 0),
        &Err(GuestCodePlacementError::TypedCfg(
            TypedCfgAdapterError::GuestStateAllocation,
        )),
        "typed C-state frame may not alias source bytes",
    )?;
    let mut corrupted = wire.to_vec();
    corrupted.push(0);
    check_checksum_condition(
        matches!(
            source_locked_cfg_minimum_code_cells(&corrupted),
            Err(GuestCodePlacementError::TypedCfg(_)),
        ),
        "corrupted typed wire has no code extent",
    )?;
    check_checksum_condition(
        matches!(
            plan_source_locked_cfg_minimum_code_targets(&corrupted, 91, 128, 0),
            Err(GuestCodePlacementError::TypedCfg(_)),
        ),
        "corrupted typed wire has no code plan",
    )
}

#[test]
fn original_checksum_has_source_locked_minimum_code_and_phi_pad_plan()
-> Result<(), String> {
    use super::typed_cfg_adapter::state_relocation::{
        plan_source_locked_cfg_minimum_code_targets,
        source_locked_cfg_minimum_code_cells,
    };
    let wire = source_locked_checksum_wire()?;
    // 43 block cells + 28 edge-local phi-pad cells are a lower bound,
    // never proof that 71 graphical source bytes execute the C program.
    check_checksum_eq(
        &source_locked_cfg_minimum_code_cells(&wire),
        &Ok(71),
        "minimum code extent",
    )?;
    let planned =
        plan_source_locked_cfg_minimum_code_targets(&wire, 91, 128, 0)
            .map_err(|error| format!("minimum checksum plan: {error:?}"))?;
    check_checksum_minimum_plan(&planned)?;
    let repeated =
        plan_source_locked_cfg_minimum_code_targets(&wire, 91, 128, 0)
            .map_err(|error| format!("repeated checksum plan: {error:?}"))?;
    check_checksum_eq(
        &repeated,
        &planned,
        "repeatable minimum code obligations",
    )?;
    let shifted =
        plan_source_locked_cfg_minimum_code_targets(&wire, 100, 128, 12)
            .map_err(|error| format!("shifted checksum plan: {error:?}"))?;
    check_shifted_checksum_minimum_plan(&planned, &shifted)?;
    refuse_invalid_minimum_checksum_plans(&wire)
}

// Two actual byte inputs in the same C basic block require distinct physical
// source sites, but only one reservation for their shared instruction span.
fn two_read_span(start: u32, end: u32) -> super::typed::SourceSpan {
    use super::typed::{SourcePosition, SourceSpan};

    SourceSpan::new(
        SourcePosition::new(start, 1, start.saturating_add(1)),
        SourcePosition::new(end, 1, end.saturating_add(1)),
    )
}

fn same_block_two_input_function() -> super::typed::Function {
    use super::typed::{
        BasicBlockSpec, BlockId, Function, FunctionId, FunctionSpec, TypeId,
    };

    let byte_type = TypeId::new(0);
    Function::new(FunctionSpec {
        blocks: vec![BasicBlock::new(BasicBlockSpec {
            id: BlockId::new(0),
            instructions: vec![
                LocatedInstruction::new(
                    Instruction::ByteInput {
                        result: ValueId::new(0),
                        type_id: byte_type,
                    },
                    two_read_span(0, 1),
                ),
                LocatedInstruction::new(
                    Instruction::ByteInput {
                        result: ValueId::new(1),
                        type_id: byte_type,
                    },
                    two_read_span(1, 2),
                ),
                LocatedInstruction::new(
                    Instruction::ByteOutput { value: ValueId::new(1) },
                    two_read_span(2, 3),
                ),
            ],
            phis: Vec::new(),
            span: two_read_span(0, 4),
            terminator: Terminator::Return { value: None },
            terminator_span: two_read_span(3, 4),
        })],
        entry: BlockId::new(0),
        id: FunctionId::new(0),
        name: String::from("two_source_inputs"),
        parameters: Vec::new(),
        signature: TypeId::new(1),
        span: two_read_span(0, 4),
    })
}

fn same_block_two_input_wire() -> Result<Vec<u8>, String> {
    use super::typed::{
        Module, ModuleSpec, TypeDef, TypeEntry, TypeId, canonical_bytes,
        validate_module,
    };

    let module = Module::new(ModuleSpec {
        abi_id: String::from("malbolge-c32-v1"),
        format_version: super::typed::TYPED_IR_VERSION,
        functions: vec![same_block_two_input_function()],
        globals: Vec::new(),
        proof_obligations: Vec::new(),
        source_id: String::from("fixtures/two-source-inputs.c"),
        source_sha256: [0x45; 32],
        target_profile: String::from("malbolge-2026"),
        types: vec![
            TypeEntry::new(TypeId::new(0), TypeDef::U8),
            TypeEntry::new(
                TypeId::new(1),
                TypeDef::function(Vec::new(), None, false),
            ),
        ],
    });
    validate_module(&module)
        .map_err(|error| format!("two-input module: {error:?}"))?;
    canonical_bytes(&module)
        .map_err(|error| format!("canonical two-input block: {error:?}"))
}

fn two_read_anchors(first: u32, second: u32) -> [GuestCodeInputAnchor; 2] {
    [
        GuestCodeInputAnchor {
            block: 0,
            code_address: first,
            function: 0,
            ordinal: 0,
        },
        GuestCodeInputAnchor {
            block: 0,
            code_address: second,
            function: 0,
            ordinal: 1,
        },
    ]
}

fn check_single_read_block(
    plan: &GuestAddressedCfgPlan,
    geometry: (u32, u32, u32),
) -> Result<(), String> {
    let [block] = plan.code_blocks.as_slice() else {
        return Err("two source reads must share one block".to_owned());
    };
    check_checksum_eq(
        &(block.start, block.control_start, block.end_exclusive),
        &geometry,
        "single read-block geometry",
    )
}

fn read_effect_site(
    ordinal: u32,
    code_address: u32,
    effect: GuestCodeOperationEffect,
) -> GuestCodeOperationEffectSite {
    GuestCodeOperationEffectSite {
        block: 0,
        code_address,
        effect,
        function: 0,
        ordinal,
    }
}

fn discarded_read_slot(ordinal: u32, address: u32) -> GuestPlacedOperand {
    GuestPlacedOperand {
        address,
        type_kind: TernaryCfgScalarKind::I32,
        value: ordinal,
        words: 2,
    }
}

fn two_read_byte_effects(
    first: u32,
    second: u32,
) -> Vec<GuestCodeOperationEffectSite> {
    let slot = |ordinal, address| GuestPlacedOperand {
        address,
        type_kind: TernaryCfgScalarKind::U8,
        value: ordinal,
        words: 1,
    };
    let mut effects = Vec::new();
    for (ordinal, code, address) in [(0, first, 128), (1, second, 129)] {
        effects.push(read_effect_site(
            ordinal,
            code,
            GuestCodeOperationEffect::Input {
                destination: slot(ordinal, address),
                semantics: GuestCodeInputSemantics::ByteU8,
            },
        ));
        effects.push(read_effect_site(
            ordinal,
            code.saturating_add(1),
            GuestCodeOperationEffect::Store {
                destination: address,
                literal: None,
            },
        ));
    }
    effects.push(read_effect_site(
        2,
        second.saturating_add(2),
        GuestCodeOperationEffect::Output { source: slot(1, 129) },
    ));
    effects
}

fn refuse_same_block_byte_anchors(
    wire: &[u8],
    anchors: [GuestCodeInputAnchor; 2],
) -> Result<(), String> {
    let [first, second] = anchors;
    for forged in [
        vec![first, first],
        vec![first, GuestCodeInputAnchor {
            code_address: 38,
            ..second
        }],
        vec![first, GuestCodeInputAnchor {
            code_address: 37,
            ..second
        }],
        vec![first, GuestCodeInputAnchor { ordinal: 2, ..second }],
    ] {
        check_checksum_eq(
            &plan_source_locked_cfg_with_input_anchors(wire, 91, 128, &forged),
            &Err(GuestCodePlacementError::InvalidCodePlacement),
            "forged same-block byte anchors",
        )?;
    }
    check_checksum_condition(
        plan_source_locked_cfg_with_input_anchors(wire, 42, 128, &anchors)
            .is_err(),
        "one-cell-short byte reservation must refuse",
    )
}

#[test]
fn source_input_anchors_share_a_real_basic_block_without_aliasing()
-> Result<(), String> {
    use super::typed_cfg_adapter::state_relocation::{
        plan_source_locked_cfg_with_input_anchors,
        source_locked_cfg_minimum_code_cells,
    };

    let wire = same_block_two_input_wire()?;
    let [first, second] = two_read_anchors(37, 39);
    check_checksum_eq(
        &source_locked_cfg_minimum_code_cells(&wire),
        &Ok(6),
        "two byte-read minimum code cells",
    )?;
    let plan = plan_source_locked_cfg_with_input_anchors(&wire, 91, 128, &[
        first, second,
    ])
    .map_err(|error| format!("same-block byte reads: {error:?}"))?;
    check_single_read_block(&plan, (37, 42, 43))?;
    check_checksum_eq(
        &plan.operation_effect_sites,
        &two_read_byte_effects(37, 39),
        "two byte reads with distinct SSA writes and second-byte output",
    )?;
    let reversed =
        plan_source_locked_cfg_with_input_anchors(&wire, 91, 128, &[
            second, first,
        ]);
    check_checksum_eq(&reversed, &Ok(plan), "anchor enumeration order")?;
    let gapped = GuestCodeInputAnchor {
        code_address: 40,
        ..second
    };
    let with_setup =
        plan_source_locked_cfg_with_input_anchors(&wire, 91, 128, &[
            first, gapped,
        ])
        .map_err(|error| format!("byte-read setup gap: {error:?}"))?;
    check_single_read_block(&with_setup, (37, 43, 44))?;
    check_checksum_eq(
        &with_setup.operation_effect_sites,
        &two_read_byte_effects(37, 40),
        "setup gap retains both byte reads and writes",
    )?;
    refuse_same_block_byte_anchors(&wire, [first, second])
}

fn two_signed_reads_wire() -> Result<Vec<u8>, String> {
    let original =
        include_bytes!("c-frontend/accepted/discarded_getchar_two.c");
    let normalized =
        include_bytes!("c-frontend/golden/discarded_getchar_two.json");
    let (wire, mode) =
        canonical_guest_typed_ir_with_source(normalized, Some(original))
            .map_err(|error| format!("authentic C23 reads: {error:?}"))?;
    check_checksum_eq(
        &mode,
        &FrontendGuestMode::DiscardedGetchar,
        "original discarded signed-read mode",
    )?;
    Ok(wire)
}

fn signed_read_effect_sites(
    identity: (u32, u32),
    destination: GuestPlacedOperand,
    [read, low, high]: [u32; 3],
) -> [GuestCodeOperationEffectSite; 3] {
    let (block, ordinal) = identity;
    let at = |code_address, effect| GuestCodeOperationEffectSite {
        block,
        code_address,
        effect,
        function: 0,
        ordinal,
    };
    [
        at(read, GuestCodeOperationEffect::Input {
            destination,
            semantics: GuestCodeInputSemantics::SignedC23 {
                c23_eof_cells: [4_644_102, 299],
                raw_eof_word: 14_348_906,
            },
        }),
        at(low, GuestCodeOperationEffect::Store {
            destination: destination.address,
            literal: None,
        }),
        at(high, GuestCodeOperationEffect::Store {
            destination: destination.address.saturating_add(1),
            literal: None,
        }),
    ]
}

fn two_signed_read_effects(
    addresses: [[u32; 3]; 2],
) -> Vec<GuestCodeOperationEffectSite> {
    [(0, 128), (1, 130)]
        .into_iter()
        .zip(addresses)
        .flat_map(|((ordinal, address), codes)| {
            signed_read_effect_sites(
                (0, ordinal),
                discarded_read_slot(ordinal, address),
                codes,
            )
        })
        .collect()
}

fn check_two_signed_read_effects(
    plan: &GuestAddressedCfgPlan,
    addresses: [[u32; 3]; 2],
) -> Result<(), String> {
    check_checksum_eq(
        &plan.operation_effect_sites,
        &two_signed_read_effects(addresses),
        "exact signed input and distinct low/high word obligations",
    )
}

fn source_loaded_read_prefix(opcodes: &[u8]) -> Result<Vec<u8>, String> {
    use malbolge::decode_profile_instruction;

    opcodes
        .iter()
        .enumerate()
        .map(|(index, opcode)| {
            let address =
                u32::try_from(index).map_err(|error| error.to_string())?;
            (33u8..=126)
                .find(|byte| {
                    decode_profile_instruction(u32::from(*byte), address)
                        == Some(*opcode)
                })
                .ok_or_else(|| format!("opcode {opcode} at {address}"))
        })
        .collect()
}

fn check_read_prefix_trace(
    physical: &[u8],
    input: &[u8],
    addresses: [u32; 2],
) -> Result<(), String> {
    use malbolge::{
        ProfileMachine, RunOutcome, Termination, TraceInput, current_profile,
    };

    let mut guest = ProfileMachine::from_source(
        current_profile(),
        physical,
        input.to_vec(),
    )
    .map_err(|error| format!("source-loaded read prefix: {error:?}"))?;
    let mut reached = Vec::new();
    let steps = physical.len();
    let outcome = guest
        .run_traced(steps, &mut |step| {
            if let Some(event) = step.input {
                reached.push((
                    step.before.registers.code_pointer,
                    event,
                    step.after.registers.accumulator,
                ));
            }
        })
        .map_err(|error| format!("normative read trace: {error:?}"))?;
    check_checksum_eq(
        &outcome,
        &RunOutcome::Terminated {
            reason: Termination::HaltInstruction,
            steps,
        },
        "read prefix terminates at exact step",
    )?;
    check_checksum_eq(
        &guest.input_consumed(),
        &input.len().min(2),
        "exact physical byte consumption",
    )?;
    check_checksum_condition(
        guest.output().is_empty(),
        "read prefix must not produce output",
    )?;
    let expected = addresses
        .into_iter()
        .enumerate()
        .map(|(ordinal, address)| {
            let byte = input.get(ordinal).copied();
            (
                address,
                byte.map_or(TraceInput::EndOfInput, TraceInput::Byte),
                byte.map_or(current_profile().eof_word(), u32::from),
            )
        })
        .collect::<Vec<_>>();
    check_checksum_eq(&reached, &expected, "exact raw read sites and words")
}

// This is actual source-backed Clang C, not a synthetic typed fixture. The
// two discarded signed getchar calls share one C basic block. The real guest
// performs both / instructions, but it does not implement the two required
// C32 result writes, so this remains input-site *prefix* evidence only.
#[test]
fn original_same_block_c23_getchar_sites_match_two_real_guest_reads()
-> Result<(), String> {
    let wire = two_signed_reads_wire()?;
    let anchors = two_read_anchors(0, 3);
    let plan =
        plan_source_locked_cfg_with_input_anchors(&wire, 7, 128, &anchors)
            .map_err(|error| format!("same-block C23 reads: {error:?}"))?;
    check_single_read_block(&plan, (0, 6, 7))?;
    check_two_signed_read_effects(&plan, [[0, 1, 2], [3, 4, 5]])?;
    let physical = source_loaded_read_prefix(b"/oo/oov")?;
    for input in [&[][..], &[0], &[0xff], &[0x80, 1], &[1, 2, 3]] {
        check_read_prefix_trace(&physical, input, [0, 3])?;
    }
    Ok(())
}

// A source-loaded N15 guest may reserve an inert cell for future pointer
// preparation between its two real reads. Neither C23 signed result has yet
// been written to its reserved frame words.
#[test]
fn original_two_getchars_accept_a_real_guest_setup_gap() -> Result<(), String> {
    let wire = two_signed_reads_wire()?;
    let [first, second] = two_read_anchors(0, 4);
    let plan = plan_source_locked_cfg_with_input_anchors(&wire, 8, 128, &[
        second, first,
    ])
    .map_err(|error| format!("same-block C23 read setup gap: {error:?}"))?;
    check_single_read_block(&plan, (0, 7, 8))?;
    check_two_signed_read_effects(&plan, [[0, 1, 2], [4, 5, 6]])?;
    check_checksum_eq(
        &plan_source_locked_cfg_with_input_anchors(&wire, 8, 128, &[
            first,
            GuestCodeInputAnchor {
                code_address: 2,
                ..second
            },
        ]),
        &Err(GuestCodePlacementError::InvalidCodePlacement),
        "second read cannot overlap first signed result",
    )?;
    let physical = source_loaded_read_prefix(b"/ooo/oov")?;
    for input in [&[][..], &[0], &[255, 128], &[3, 0, 44]] {
        check_read_prefix_trace(&physical, input, [0, 4])?;
    }
    Ok(())
}

fn two_signed_read_word_anchors() -> [GuestCodeEffectAnchor; 4] {
    [(0, 7, 1), (0, 9, 2), (1, 27, 1), (1, 29, 2)].map(
        |(ordinal, code_address, effect_index)| GuestCodeEffectAnchor {
            block: 0,
            code_address,
            effect_index,
            function: 0,
            ordinal,
        },
    )
}

fn refuse_sparse_signed_word_anchors(wire: &[u8]) -> Result<(), String> {
    let inputs = two_read_anchors(0, 20);
    let [first, second, third, fourth] = two_signed_read_word_anchors();
    let sites = [first, second, third, fourth];
    for (source_end, reads, effects) in [
        (30, inputs.to_vec(), sites.to_vec()),
        (36, vec![], sites.to_vec()),
        (36, inputs.to_vec(), vec![
            first,
            GuestCodeEffectAnchor {
                code_address: 6,
                ..second
            },
            third,
            fourth,
        ]),
        (36, inputs.to_vec(), vec![
            first,
            GuestCodeEffectAnchor {
                effect_index: 3,
                ..second
            },
            third,
            fourth,
        ]),
        (36, inputs.to_vec(), vec![
            GuestCodeEffectAnchor { effect_index: 0, ..first },
            second,
            third,
            fourth,
        ]),
        (36, inputs.to_vec(), vec![
            first, second, third, fourth, first,
        ]),
    ] {
        check_checksum_eq(
            &plan_source_locked_cfg_with_input_and_effect_anchors(
                GuestCodeSourcePlacement::new(wire, source_end, 128),
                &reads,
                &effects,
            ),
            &Err(GuestCodePlacementError::InvalidCodePlacement),
            "forged sparse signed-word reservation",
        )?;
    }
    Ok(())
}

// Each signed C23 read requires three exact effects. These are unverified
// code reservations, not claims of an executed signed conversion.
#[test]
fn original_c23_two_reads_reserve_sparse_signed_word_effects()
-> Result<(), String> {
    let wire = two_signed_reads_wire()?;
    let inputs = two_read_anchors(0, 20);
    let sites = two_signed_read_word_anchors();
    let plan = plan_source_locked_cfg_with_input_and_effect_anchors(
        GuestCodeSourcePlacement::new(&wire, 36, 128),
        &inputs,
        &sites,
    )
    .map_err(|error| format!("sparse signed result words: {error:?}"))?;
    check_single_read_block(&plan, (0, 30, 31))?;
    check_two_signed_read_effects(&plan, [[0, 7, 9], [20, 27, 29]])?;
    let mut reversed_sites = sites;
    reversed_sites.reverse();
    let [first, second] = inputs;
    check_checksum_eq(
        &plan_source_locked_cfg_with_input_and_effect_anchors(
            GuestCodeSourcePlacement::new(&wire, 36, 128),
            &[second, first],
            &reversed_sites,
        ),
        &Ok(plan),
        "sparse read and word-anchor enumeration order",
    )?;
    refuse_sparse_signed_word_anchors(&wire)
}

// The input-only API authenticates a particular source read, not every
// other operation that happens to share its basic block. The general
// operation/effect planner deliberately supports those other effects.
fn check_foreign_sparse_effect(
    wire: &[u8],
    expected: GuestCodeOperationEffectSite,
    effect_index: u32,
) -> Result<(), String> {
    let [first, second] = two_read_anchors(0, 10);
    let operation = GuestCodeOperationAnchor {
        block: first.block,
        code_address: first.code_address,
        function: first.function,
        ordinal: first.ordinal,
    };
    let anchor = GuestCodeEffectAnchor {
        block: expected.block,
        code_address: expected.code_address,
        effect_index,
        function: expected.function,
        ordinal: expected.ordinal,
    };
    let source = GuestCodeSourcePlacement::new(wire, 36, 128);
    let general = plan_source_locked_cfg_with_operation_and_effect_anchors(
        source,
        &[operation],
        &[anchor],
    )
    .map_err(|error| format!("general sparse effect: {error:?}"))?;
    check_checksum_condition(
        general.operation_effect_sites.contains(&expected),
        "general planner must preserve the exact independently anchored effect",
    )?;
    check_checksum_eq(
        &plan_source_locked_cfg_with_input_and_effect_anchors(
            source,
            &[first],
            &[anchor],
        ),
        &Err(GuestCodePlacementError::InvalidCodePlacement),
        "input-only planner must not anchor a different operation",
    )?;
    if expected.ordinal == second.ordinal {
        let pinned = plan_source_locked_cfg_with_input_and_effect_anchors(
            source,
            &[first, second],
            &[anchor],
        )
        .map_err(|error| format!("exact input anchor: {error:?}"))?;
        check_checksum_condition(
            pinned.operation_effect_sites.contains(&expected),
            "matching input anchor must admit its own exact effect",
        )?;
    }
    Ok(())
}

#[test]
fn input_only_sparse_effects_require_their_exact_read_anchor()
-> Result<(), String> {
    let byte_wire = same_block_two_input_wire()?;
    let byte_sites = two_read_byte_effects(0, 10);
    let [_, _, input, store, output] = byte_sites.as_slice() else {
        return Err("expected two byte reads and one output".to_owned());
    };
    for (site, index) in [(*input, 0), (*store, 1), (*output, 0)] {
        check_foreign_sparse_effect(&byte_wire, site, index)?;
    }
    let signed_wire = two_signed_reads_wire()?;
    let [_, _, _, read, low, high] =
        two_signed_read_effects([[0, 7, 9], [10, 12, 14]])
            .try_into()
            .map_err(|_error| "expected six signed effects")?;
    for (site, index) in [(read, 0), (low, 1), (high, 2)] {
        check_foreign_sparse_effect(&signed_wire, site, index)?;
    }
    Ok(())
}

fn checksum_signed_read_anchors() -> [GuestCodeInputAnchor; 2] {
    [
        GuestCodeInputAnchor {
            block: 0,
            code_address: 37,
            function: 0,
            ordinal: 1,
        },
        GuestCodeInputAnchor {
            block: 5,
            code_address: 66,
            function: 0,
            ordinal: 2,
        },
    ]
}

fn checksum_operation_anchors<const N: usize>(
    coordinates: [ChecksumOperationCoordinate; N],
) -> [GuestCodeOperationAnchor; N] {
    coordinates.map(|(block, ordinal, code_address)| GuestCodeOperationAnchor {
        block,
        code_address,
        function: 0,
        ordinal,
    })
}

fn checksum_control_anchors<const N: usize>(
    coordinates: [(u32, u32); N],
) -> [GuestCodeControlAnchor; N] {
    coordinates.map(|(block, code_address)| GuestCodeControlAnchor {
        block,
        code_address,
        function: 0,
    })
}

fn checksum_signed_word_anchors() -> [GuestCodeEffectAnchor; 4] {
    [(0, 1, 40, 1), (0, 1, 42, 2), (5, 2, 69, 1), (5, 2, 71, 2)].map(
        |(block, ordinal, code_address, effect_index)| GuestCodeEffectAnchor {
            block,
            code_address,
            effect_index,
            function: 0,
            ordinal,
        },
    )
}

fn check_checksum_sparse_read_sites(
    plan: &GuestAddressedCfgPlan,
) -> Result<(), String> {
    let original = checksum_prelink()?;
    check_checksum_eq(
        &plan.relocated.prelink,
        &original,
        "sparse effect planning preserves the original typed program",
    )?;
    let frame = checksum_state_frame(&original)?;
    let mut expected = Vec::new();
    for ((block, ordinal, value), codes) in
        [((0, 1, 1), [37, 40, 42]), ((5, 2, 19), [66, 69, 71])]
    {
        let slot = find_checksum_slot(frame, value)?;
        check_checksum_eq(
            &(slot.words, slot.type_kind),
            &(2, TernaryCfgScalarKind::I32),
            "signed source read type and width",
        )?;
        let destination = discarded_read_slot(
            value,
            relocated_checksum_address(128, slot.offset)?,
        );
        check_placed_checksum_operand(128, &destination, slot)?;
        expected.extend(signed_read_effect_sites(
            (block, ordinal),
            destination,
            codes,
        ));
    }
    let actual = plan
        .operation_effect_sites
        .iter()
        .filter(|site| {
            (site.function, site.block, site.ordinal) == (0, 0, 1)
                || (site.function, site.block, site.ordinal) == (0, 5, 2)
        })
        .copied()
        .collect::<Vec<_>>();
    check_checksum_eq(
        &actual,
        &expected,
        "exact original signed input sites and low/high SSA word stores",
    )
}

fn check_checksum_sparse_code_intervals(
    plan: &GuestAddressedCfgPlan,
) -> Result<(), String> {
    check_checksum_eq(&plan.code_blocks.len(), &7, "source blocks")?;
    check_checksum_eq(&plan.edge_pads.len(), &4, "source phi pads")?;
    let mut reservations = plan
        .code_blocks
        .iter()
        .map(|block| (block.start, block.end_exclusive))
        .chain(
            plan.edge_pads
                .iter()
                .map(|pad| (pad.start, pad.end_exclusive)),
        )
        .collect::<Vec<_>>();
    reservations.sort_unstable();
    for &(start, end) in &reservations {
        check_checksum_condition(
            start < end && end <= 91,
            "bounded code interval",
        )?;
    }
    for pair in reservations.windows(2) {
        let [(_, end), (next, _)] = pair else {
            return Err("expected two adjacent intervals".to_owned());
        };
        check_checksum_condition(
            end <= next,
            "source blocks and phi pads must never alias",
        )?;
    }
    let [placement] = plan.relocated.state_placements.as_slice() else {
        return Err("expected one source data frame".to_owned());
    };
    check_checksum_eq(
        &(
            placement.base,
            placement.end_exclusive,
            placement.source_cells,
        ),
        &(128, 171, 91),
        "code intervals cannot alias the relocated source data frame",
    )
}

// Pin both source-C23 signed input results in the actual mutable checksum
// graph. This is still an unlinked proposal: the guest has to *execute*
// all four stores and the phi/control graph before publication.
#[test]
fn original_checksum_sparse_c23_effects_keep_phi_pads_disjoint()
-> Result<(), String> {
    let wire = source_locked_checksum_wire()?;
    let inputs = checksum_signed_read_anchors();
    let effects = checksum_signed_word_anchors();
    let source = GuestCodeSourcePlacement::new(&wire, 91, 128);
    let plan = plan_source_locked_cfg_with_input_and_effect_anchors(
        source, &inputs, &effects,
    )
    .map_err(|error| format!("sparse checksum read anchors: {error:?}"))?;
    check_checksum_sparse_read_sites(&plan)?;
    check_checksum_sparse_code_intervals(&plan)?;
    let mut reversed_inputs = inputs;
    let mut reversed_effects = effects;
    reversed_inputs.reverse();
    reversed_effects.reverse();
    check_checksum_eq(
        &plan_source_locked_cfg_with_input_and_effect_anchors(
            source,
            &reversed_inputs,
            &reversed_effects,
        ),
        &Ok(plan),
        "sparse checksum anchor enumeration order",
    )
}

// Source-authenticated operations before the first real signed input, and in
// unrelated blocks, need independently anchored code positions. These are
// unverified layout proposals, not executable C or guest opcodes.
fn check_non_input_checksum_plan(
    plan: &GuestAddressedCfgPlan,
    operations: [GuestCodeOperationAnchor; 4],
    effects: [GuestCodeEffectAnchor; 4],
) -> Result<(), String> {
    checksum_equal!(plan.code_blocks.len(), 7)?;
    checksum_equal!(plan.edge_pads.len(), 4)?;
    for anchor in operations {
        checksum_equal!(
            plan.operation_sites
                .iter()
                .find(|site| {
                    (site.function, site.block, site.ordinal)
                        == (anchor.function, anchor.block, anchor.ordinal)
                })
                .map(|site| site.start),
            Some(anchor.code_address),
        )?;
    }
    checksum_true!(matches!(
        first_checksum_element(&plan.relocated.operation_blocks)?
            .instructions
            .first()
            .ok_or("missing checksum element")?
            .instruction,
        Instruction::ConstantInteger { .. }
    ))?;
    checksum_true!(
        plan.operation_sites.iter().any(|site| {
            site.block == 3 && site.ordinal == 0 && site.computation.is_some()
        }),
        "source block three must retain its typed arithmetic/cast"
    )?;
    checksum_equal!(
        first_checksum_element(&plan.function_entries)?.address,
        0
    )?;
    checksum_equal!(
        first_checksum_element(&plan.relocated.state_placements)?.base,
        512
    )?;
    for effect in effects {
        checksum_true!(plan.operation_effect_sites.iter().any(|site| {
            (site.function, site.block, site.ordinal, site.code_address)
                == (
                    effect.function,
                    effect.block,
                    effect.ordinal,
                    effect.code_address,
                )
        }))?;
    }
    Ok(())
}

fn check_non_input_checksum_refusals(
    wire: &[u8],
    operations: [GuestCodeOperationAnchor; 4],
    effects: [GuestCodeEffectAnchor; 4],
) -> Result<(), String> {
    let invalid = Err(GuestCodePlacementError::InvalidCodePlacement);
    let mut forged = operations;
    forged[0].code_address = 38;
    checksum_equal!(
        plan_source_locked_cfg_with_operation_and_effect_anchors(
            GuestCodeSourcePlacement::new(wire, 256, 512),
            &forged,
            &effects,
        ),
        invalid,
        "the first source literal cannot execute after the read",
    )?;
    forged = operations;
    forged[3].code_address = 40;
    checksum_equal!(
        plan_source_locked_cfg_with_operation_and_effect_anchors(
            GuestCodeSourcePlacement::new(wire, 256, 512),
            &forged,
            &effects,
        ),
        invalid,
        "different source blocks cannot share a code reservation",
    )?;
    forged = operations;
    forged[3].ordinal = 99;
    checksum_equal!(
        plan_source_locked_cfg_with_operation_and_effect_anchors(
            GuestCodeSourcePlacement::new(wire, 256, 512),
            &forged,
            &effects,
        ),
        invalid,
    )?;
    let mut duplicated = operations.to_vec();
    duplicated.push(operations[0]);
    checksum_equal!(
        plan_source_locked_cfg_with_operation_and_effect_anchors(
            GuestCodeSourcePlacement::new(wire, 256, 512),
            &duplicated,
            &effects,
        ),
        invalid,
    )?;
    Ok(())
}

#[test]
fn original_checksum_anchors_non_input_operations_around_signed_reads()
-> Result<(), String> {
    let wire = source_locked_checksum_wire()
        .map_err(|error| format!("original C23 checksum: {error:?}"))?;
    let operations = checksum_operation_anchors([
        (0, 0, 0),
        (0, 1, 37),
        (5, 2, 66),
        (3, 0, 180),
    ]);
    let effects = checksum_signed_word_anchors();
    let plan = plan_source_locked_cfg_with_operation_and_effect_anchors(
        GuestCodeSourcePlacement::new(&wire, 256, 512),
        &operations,
        &effects,
    )
    .map_err(|error| {
        format!(
            "{}: {error:?}",
            "literal, arithmetic, two reads and four stores reserve code"
        )
    })?;
    check_non_input_checksum_plan(&plan, operations, effects)?;
    check_non_input_checksum_refusals(&wire, operations, effects)?;
    Ok(())
}

// The checked source CFG also needs space for a physical control suffix
// after each block's data effects, including blocks with no input anchor.
// The proposed sites are not yet verified Malbolge branch instructions.
fn check_sparse_checksum_control_sites(
    plan: &GuestAddressedCfgPlan,
    controls: [GuestCodeControlAnchor; 4],
) -> Result<(), String> {
    for anchor in controls {
        checksum_equal!(
            plan.code_blocks
                .iter()
                .find(|block| {
                    (block.function, block.block)
                        == (anchor.function, anchor.block)
                })
                .map(|block| block.control_start),
            Some(anchor.code_address),
        )?;
    }
    checksum_equal!(first_checksum_element(&plan.function_entries)?.block, 0)?;
    checksum_equal!(first_checksum_element(&plan.return_sites)?.address, 224)?;
    checksum_equal!(plan.control_edges.len(), 8)?;
    checksum_equal!(plan.edge_pads.len(), 4)?;
    Ok(())
}

#[test]
fn original_checksum_pins_sparse_control_sites_after_data_effects()
-> Result<(), String> {
    let wire = source_locked_checksum_wire()
        .map_err(|error| format!("original C23 checksum: {error:?}"))?;
    let operations =
        checksum_operation_anchors([(0, 1, 37), (5, 2, 66), (3, 0, 180)]);
    let effects = checksum_signed_word_anchors();
    let controls =
        checksum_control_anchors([(0, 60), (5, 75), (3, 201), (6, 224)]);
    let bind = |candidate: &[GuestCodeControlAnchor]| {
        plan_source_locked_cfg_with_operation_effect_and_control_anchors(
            GuestCodeSourcePlacement::new(&wire, 256, 512),
            &operations,
            &effects,
            candidate,
        )
    };
    let plan = bind(&controls).map_err(|error| {
        format!("source operations and control suffixes fit: {error:?}")
    })?;
    check_sparse_checksum_control_sites(&plan, controls)?;
    let invalid = Err(GuestCodePlacementError::InvalidCodePlacement);
    let mut forged = controls;
    forged[1].code_address = 70;
    checksum_equal!(
        bind(&forged),
        invalid,
        "control cannot precede a signed word store"
    )?;
    forged = controls;
    forged[0].code_address = 67;
    checksum_equal!(
        bind(&forged),
        invalid,
        "overlapping source CFG blocks refuse"
    )?;
    forged = controls;
    forged[3].block = 99;
    checksum_equal!(
        bind(&forged),
        invalid,
        "foreign CFG control site refuses"
    )?;
    let mut duplicate = controls.to_vec();
    duplicate.push(controls[0]);
    checksum_equal!(bind(&duplicate), invalid)?;
    checksum_equal!(
        plan_source_locked_cfg_with_operation_effect_and_control_anchors(
            GuestCodeSourcePlacement::new(&wire, 224, 512),
            &operations,
            &effects,
            &controls,
        ),
        invalid,
        "guest control address must fit within the graphical source",
    )?;
    Ok(())
}

fn checksum_phi_anchors(
    predecessor: u32,
    successor: u32,
    positions: &[u32],
) -> Result<Vec<GuestCodePhiCopyAnchor>, String> {
    positions
        .iter()
        .copied()
        .enumerate()
        .map(|(copy_index, code_address)| {
            Ok(GuestCodePhiCopyAnchor {
                code_address,
                copy_index: u32::try_from(copy_index)
                    .map_err(|error| error.to_string())?,
                function: 0,
                kind: GuestCodeEdgeKind::Jump,
                predecessor,
                successor,
            })
        })
        .collect()
}

fn check_missing_duplicate_phi_anchors(
    anchors: &[GuestCodePhiCopyAnchor],
    bind: &impl Fn(&[GuestCodePhiCopyAnchor]) -> ChecksumCodeResult,
) -> Result<(), String> {
    let refused = Err(GuestCodePlacementError::InvalidCodePlacement);
    let mut missing = anchors.to_vec();
    check_checksum_condition(missing.pop().is_some(), "no phi anchor")?;
    check_checksum_eq(&bind(&missing), &refused, "incomplete copies")?;
    let mut duplicate = anchors.to_vec();
    duplicate.push(*anchors.first().ok_or("no first phi anchor")?);
    check_checksum_eq(&bind(&duplicate), &refused, "duplicate copies")
}

fn check_auto_sparse_backedge(
    plan: &GuestAddressedCfgPlan,
    positions: &[u32],
) -> Result<(), String> {
    let pad = plan
        .edge_pads
        .iter()
        .find(|pad| (pad.function, pad.predecessor, pad.successor) == (0, 5, 1))
        .ok_or("source checksum backedge pad")?;
    check_checksum_eq(&(pad.start, pad.end_exclusive), &(90, 152), "pad")?;
    let edge = plan
        .control_edges
        .iter()
        .find(|edge| {
            (edge.function, edge.predecessor, edge.successor) == (0, 5, 1)
        })
        .ok_or("source checksum backedge")?;
    let sites = edge.snapshot_sites.iter().chain(&edge.commit_sites);
    let copies = edge.snapshots.iter().chain(&edge.commits);
    check_checksum_eq(
        &sites
            .clone()
            .map(|site| site.code_address)
            .collect::<Vec<_>>(),
        &positions.to_vec(),
        "sparse backedge positions",
    )?;
    check_checksum_eq(
        &sites.map(|site| site.copy).collect::<Vec<_>>(),
        &copies.copied().collect::<Vec<_>>(),
        "sparse backedge copy operands",
    )?;
    check_checksum_eq(&edge.pad_exit_address, &Some(151), "pad exit")?;
    check_checksum_eq(
        &(plan.code_blocks.len(), plan.edge_pads.len()),
        &(7, 4),
        "plan counts",
    )?;
    let mut intervals = plan
        .code_blocks
        .iter()
        .map(|block| (block.start, block.end_exclusive))
        .chain(
            plan.edge_pads
                .iter()
                .map(|reserved| (reserved.start, reserved.end_exclusive)),
        )
        .collect::<Vec<_>>();
    intervals.sort_unstable();
    for pair in intervals.windows(2) {
        let [left, right] = pair else {
            return Err("invalid interval pair".to_owned());
        };
        check_checksum_condition(
            left.1 <= right.0,
            "overlapping sparse placement",
        )?;
    }
    Ok(())
}

fn check_auto_sparse_phi_refusals(
    phi: &[GuestCodePhiCopyAnchor],
    bind: &impl Fn(&[GuestCodePhiCopyAnchor]) -> ChecksumCodeResult,
) -> Result<(), String> {
    check_missing_duplicate_phi_anchors(phi, bind)?;
    let first = *phi.first().ok_or("no first phi anchor")?;
    refuse_checksum_placement_variants(
        phi,
        &[
            (
                0,
                GuestCodePhiCopyAnchor { copy_index: 9, ..first },
                "unknown copy",
            ),
            (
                0,
                GuestCodePhiCopyAnchor { predecessor: 4, ..first },
                "foreign predecessor",
            ),
            (
                0,
                GuestCodePhiCopyAnchor {
                    kind: GuestCodeEdgeKind::WhenTrue,
                    ..first
                },
                "foreign arm",
            ),
            (
                0,
                GuestCodePhiCopyAnchor { function: 5, ..first },
                "foreign function",
            ),
            (
                0,
                GuestCodePhiCopyAnchor {
                    code_address: 151,
                    ..first
                },
                "copy after successor copies",
            ),
            (
                0,
                GuestCodePhiCopyAnchor {
                    code_address: 255,
                    ..first
                },
                "last source cell",
            ),
        ],
        bind,
    )
}

// Automatic layout must reserve the witnessed sparse copy sequence before
// placing unrelated blocks. The locations are not executed guest phi writes.
#[test]
fn original_checksum_auto_reserves_sparse_backedge_phi_copy_sites()
-> Result<(), String> {
    let wire =
        source_locked_checksum_wire().map_err(|error| format!("{error:?}"))?;
    let positions = [90, 97, 105, 114, 123, 131, 140, 150];
    let phi = checksum_phi_anchors(5, 1, &positions)?;
    let bind = |anchors: &[GuestCodePhiCopyAnchor]| {
        plan_source_locked_cfg_with_operation_effect_control_and_phi_anchors(
            GuestCodeSourcePlacement::new(&wire, 256, 512),
            GuestCodeEffectProposals::new(&[], &[]),
            &[],
            anchors,
        )
    };
    let plan = bind(&phi).map_err(|error| format!("{error:?}"))?;
    check_auto_sparse_backedge(&plan, &positions)?;
    check_auto_sparse_phi_refusals(&phi, &bind)?;
    let mut shuffled = phi;
    shuffled.reverse();
    check_checksum_eq(
        &bind(&shuffled),
        &Ok(plan),
        "anchor enumeration independence",
    )
}

// Exact source read/store, return and phi-pad reservations must compose:
// reserving one independently observed edge can never alias an input block.
fn check_combined_checksum_phi_plan(
    plan: &GuestAddressedCfgPlan,
    addresses: [u32; 8],
) -> Result<(), String> {
    checksum_equal!(plan.code_blocks.len(), 7)?;
    checksum_equal!(plan.edge_pads.len(), 4)?;
    checksum_equal!(first_checksum_element(&plan.return_sites)?.address, 224)?;
    checksum_equal!(
        plan.operation_effect_sites
            .iter()
            .filter(|effect| {
                [37, 40, 42, 66, 69, 71].contains(&effect.code_address)
            })
            .count(),
        6,
    )?;
    let backedge = plan
        .control_edges
        .iter()
        .find(|edge| {
            (edge.function, edge.predecessor, edge.successor) == (0, 5, 1)
        })
        .ok_or_else(|| String::from("source backedge"))?;
    checksum_equal!(backedge.entry_address, 90)?;
    checksum_equal!(backedge.pad_exit_address, Some(151))?;
    checksum_equal!(
        backedge
            .snapshot_sites
            .iter()
            .chain(&backedge.commit_sites)
            .map(|copy| copy.code_address)
            .collect::<Vec<_>>(),
        addresses,
    )?;
    Ok(())
}

#[test]
fn original_checksum_auto_phi_pad_composes_with_signed_input_and_control_sites()
-> Result<(), String> {
    use super::typed_cfg_adapter::state_relocation::GuestCodePlacementError;

    let wire = source_locked_checksum_wire().map_err(|error| {
        format!("source-authenticated C23 EOF loop: {error:?}")
    })?;
    let operations =
        checksum_operation_anchors([(0, 1, 37), (5, 2, 66), (3, 0, 180)]);
    let effects = checksum_signed_word_anchors();
    let controls =
        checksum_control_anchors([(0, 60), (5, 75), (3, 201), (6, 224)]);
    let addresses = [90, 97, 105, 114, 123, 131, 140, 150];
    let phi = checksum_phi_anchors(5, 1, &addresses)?;
    let plan =
        plan_source_locked_cfg_with_operation_effect_control_and_phi_anchors(
            GuestCodeSourcePlacement::new(&wire, 256, 512),
            GuestCodeEffectProposals::new(&operations, &effects),
            &controls,
            &phi,
        )
        .map_err(|error| {
            format!(
                "{}: {error:?}",
                "all source-locked site classes fit one deterministic geometry"
            )
        })?;
    check_combined_checksum_phi_plan(&plan, addresses)?;
    let mut conflicting = operations;
    conflicting[2].code_address = 120;
    checksum_equal!(
        plan_source_locked_cfg_with_operation_effect_control_and_phi_anchors(
            GuestCodeSourcePlacement::new(&wire, 256, 512),
            GuestCodeEffectProposals::new(&conflicting, &effects),
            &controls,
            &phi,
        ),
        Err(GuestCodePlacementError::InvalidCodePlacement),
        "source block cannot run in the reserved backedge phi pad",
    )?;
    Ok(())
}

// Two independently pinned incoming phi edges for the same loop header
// must keep their own snapshot/commit code pads and predecessor identity.
fn check_both_checksum_phi_copy_sites(
    plan: &GuestAddressedCfgPlan,
    entry: [u32; 8],
    backedge: [u32; 8],
) -> Result<(), String> {
    for (predecessor, addresses) in [(0, entry), (5, backedge)] {
        let edge = plan
            .control_edges
            .iter()
            .find(|edge| {
                (edge.function, edge.predecessor, edge.successor)
                    == (0, predecessor, 1)
            })
            .ok_or_else(|| {
                String::from("source predecessor-specific loop phi edge")
            })?;
        checksum_equal!(edge.entry_address, addresses[0])?;
        checksum_equal!(edge.pad_exit_address, addresses[7].checked_add(1))?;
        checksum_equal!(edge.snapshot_sites.len(), 4)?;
        checksum_equal!(edge.commit_sites.len(), 4)?;
        checksum_equal!(
            edge.snapshot_sites
                .iter()
                .chain(&edge.commit_sites)
                .map(|site| site.code_address)
                .collect::<Vec<_>>(),
            addresses,
        )?;
    }
    checksum_equal!(plan.edge_pads.len(), 4)?;
    Ok(())
}

fn check_both_checksum_phi_copy_plans(
    wire: &[u8],
    anchors: &[GuestCodePhiCopyAnchor],
    entry: [u32; 8],
    backedge: [u32; 8],
) -> Result<(), String> {
    let bind = |candidate: &[GuestCodePhiCopyAnchor]| {
        plan_source_locked_cfg_with_operation_effect_control_and_phi_anchors(
            GuestCodeSourcePlacement::new(wire, 256, 512),
            GuestCodeEffectProposals::new(&[], &[]),
            &[],
            candidate,
        )
    };
    let plan = bind(anchors).map_err(|error| {
        format!("both incoming edges have separate pads: {error:?}")
    })?;
    check_both_checksum_phi_copy_sites(&plan, entry, backedge)?;
    let refused = Err(GuestCodePlacementError::InvalidCodePlacement);
    let mut overlapping = anchors.to_vec();
    for anchor in overlapping
        .iter_mut()
        .filter(|anchor| anchor.predecessor == 5)
    {
        anchor.code_address = anchor
            .code_address
            .checked_sub(35)
            .ok_or("overlap coordinate")?;
    }
    checksum_equal!(
        bind(&overlapping),
        refused,
        "distinct phi edges may not alias"
    )?;
    let mut foreign = anchors.to_vec();
    foreign
        .first_mut()
        .ok_or_else(|| String::from("missing entry phi anchor"))?
        .predecessor = 3;
    checksum_equal!(
        bind(&foreign),
        refused,
        "source copy identities stay bound"
    )?;
    let mut shuffled = anchors.to_vec();
    shuffled.reverse();
    checksum_equal!(bind(&shuffled), Ok(plan))?;

    Ok(())
}

fn check_both_checksum_phi_exits(
    wire: &[u8],
    anchors: &[GuestCodePhiCopyAnchor],
    exits: [GuestCodePhiExitAnchor; 2],
) -> Result<(), String> {
    let with_exits = |candidate: &[GuestCodePhiExitAnchor]| {
        plan_source_locked_cfg_with_phi_exit_anchors(
            wire,
            256,
            512,
            &[],
            &[],
            &[],
            anchors,
            candidate,
        )
    };
    let padded = with_exits(&exits).map_err(|error| {
        format!(
            "{}: {error:?}",
            "each source predecessor has an independent exit and setup"
        )
    })?;
    for (predecessor, first, exit) in [(0, 88, 109), (5, 120, 199)] {
        let edge = padded
            .control_edges
            .iter()
            .find(|edge| {
                (edge.function, edge.predecessor, edge.successor)
                    == (0, predecessor, 1)
            })
            .ok_or_else(|| String::from("source locked predecessor"))?;
        checksum_equal!(
            (edge.entry_address, edge.pad_exit_address),
            (first, Some(exit))
        )?;
    }
    let mut reordered = exits;
    reordered.reverse();
    checksum_equal!(with_exits(&reordered), Ok(padded))?;
    Ok(())
}

fn check_both_checksum_phi_boundary_refusals(
    entries: [GuestCodePhiEntryAnchor; 2],
    exits: [GuestCodePhiExitAnchor; 2],
    with_boundaries: &impl Fn(&[GuestCodePhiEntryAnchor]) -> ChecksumCodeResult,
    with_exits: &impl Fn(&[GuestCodePhiExitAnchor]) -> ChecksumCodeResult,
) -> Result<(), String> {
    let refused = Err(GuestCodePlacementError::InvalidCodePlacement);
    checksum_equal!(
        with_boundaries(&[entries[0], GuestCodePhiEntryAnchor {
            code_address: 105,
            ..entries[1]
        },]),
        refused,
        "one predecessor setup cannot overlap the other pad"
    )?;
    checksum_equal!(
        with_boundaries(&[
            GuestCodePhiEntryAnchor {
                predecessor: 5,
                ..entries[0]
            },
            entries[1],
        ]),
        refused,
        "predecessor identity cannot be borrowed"
    )?;
    checksum_equal!(
        with_exits(&[
            GuestCodePhiExitAnchor {
                code_address: 125,
                ..exits[0]
            },
            exits[1],
        ]),
        refused,
        "one predecessor cannot occupy the next phi pad"
    )?;
    Ok(())
}

fn check_both_checksum_phi_boundary_sites(
    with_entries: &GuestAddressedCfgPlan,
) -> Result<(), String> {
    for (predecessor, start, first, exit) in
        [(0, 80, 88, 109), (5, 112, 120, 199)]
    {
        let edge = with_entries
            .control_edges
            .iter()
            .find(|edge| {
                (edge.function, edge.predecessor, edge.successor)
                    == (0, predecessor, 1)
            })
            .ok_or_else(|| String::from("source predecessor edge"))?;
        checksum_equal!(
            (edge.entry_address, edge.pad_exit_address),
            (start, Some(exit))
        )?;
        checksum_equal!(
            first_checksum_element(&edge.snapshot_sites)?.code_address,
            first
        )?;
    }
    Ok(())
}

fn checksum_phi_entry_anchor(
    predecessor: u32,
    code_address: u32,
) -> GuestCodePhiEntryAnchor {
    GuestCodePhiEntryAnchor {
        code_address,
        function: 0,
        kind: GuestCodeEdgeKind::Jump,
        predecessor,
        successor: 1,
    }
}

fn checksum_phi_exit_anchor(
    predecessor: u32,
    code_address: u32,
) -> GuestCodePhiExitAnchor {
    GuestCodePhiExitAnchor {
        code_address,
        function: 0,
        kind: GuestCodeEdgeKind::Jump,
        predecessor,
        successor: 1,
    }
}

fn check_both_checksum_phi_boundaries(
    wire: &[u8],
    anchors: &[GuestCodePhiCopyAnchor],
    exits: [GuestCodePhiExitAnchor; 2],
) -> Result<(), String> {
    // Both distinct loop-header phi predecessors may reserve setup before
    // *their own* first copy, without relocating one another's word sites.
    let entries = [
        checksum_phi_entry_anchor(0, 80),
        checksum_phi_entry_anchor(5, 112),
    ];
    let with_exits = |candidate: &[GuestCodePhiExitAnchor]| {
        plan_source_locked_cfg_with_phi_exit_anchors(
            wire,
            256,
            512,
            &[],
            &[],
            &[],
            anchors,
            candidate,
        )
    };
    let with_boundaries = |candidate: &[GuestCodePhiEntryAnchor]| {
        plan_source_locked_cfg_with_phi_boundary_anchors(
            wire,
            256,
            512,
            &[],
            &[],
            &[],
            anchors,
            candidate,
            &exits,
        )
    };
    let with_entries = with_boundaries(&entries).map_err(|error| {
        format!(
            "both original checksum predecessors keep private setup: {error:?}"
        )
    })?;
    check_both_checksum_phi_boundary_sites(&with_entries)?;
    let mut entry_order = entries;
    entry_order.reverse();
    checksum_equal!(with_boundaries(&entry_order), Ok(with_entries))?;
    check_both_checksum_phi_boundary_refusals(
        entries,
        exits,
        &with_boundaries,
        &with_exits,
    )?;
    Ok(())
}

#[test]
fn original_checksum_auto_phi_pads_keep_both_header_predecessors_disjoint()
-> Result<(), String> {
    let wire = source_locked_checksum_wire()
        .map_err(|error| format!("C23 loop backedge and entry: {error:?}"))?;
    let entry = [88, 89, 91, 93, 95, 97, 99, 101];
    let backedge = [120, 127, 135, 144, 153, 161, 170, 181];
    let mut anchors = checksum_phi_anchors(0, 1, &entry)?;
    anchors.extend(checksum_phi_anchors(5, 1, &backedge)?);
    check_both_checksum_phi_copy_plans(&wire, &anchors, entry, backedge)?;
    // Each predecessor may need its *own* post-commit pointer setup, and
    // neither exit may consume code reserved for the other phi landing pad.
    let exits = [
        checksum_phi_exit_anchor(0, 109),
        checksum_phi_exit_anchor(5, 199),
    ];
    check_both_checksum_phi_exits(&wire, &anchors, exits)?;
    check_both_checksum_phi_boundaries(&wire, &anchors, exits)?;
    Ok(())
}

fn check_checksum_input_geometry(
    proposed: &GuestAddressedCfgPlan,
) -> Result<(), String> {
    checksum_equal!(
        proposed
            .code_blocks
            .iter()
            .map(|block| (block.block, block.start, block.end_exclusive,))
            .collect::<Vec<_>>(),
        [
            (0, 35, 51),
            (1, 0, 2),
            (2, 2, 6),
            (3, 6, 11),
            (4, 11, 16),
            (5, 62, 70),
            (6, 16, 19)
        ],
    )?;
    checksum_equal!(
        proposed
            .edge_pads
            .iter()
            .map(|pad| (
                pad.predecessor,
                pad.successor,
                pad.start,
                pad.end_exclusive,
            ))
            .collect::<Vec<_>>(),
        [
            (0, 1, 19, 28),
            (3, 5, 28, 33),
            (4, 5, 51, 56),
            (5, 1, 70, 79)
        ],
    )?;
    let inputs = proposed
        .operation_effect_sites
        .iter()
        .filter_map(|site| {
            matches!(site.effect, GuestCodeOperationEffect::Input { .. })
                .then_some((site.block, site.ordinal, site.code_address))
        })
        .collect::<Vec<_>>();
    checksum_equal!(inputs, [(0, 1, 37), (5, 2, 66)])?;
    checksum_equal!(
        first_checksum_element(&proposed.function_entries)?.address,
        35
    )?;
    Ok(())
}

fn check_checksum_input_legacy_and_forged_wire(
    wire: &[u8],
    first: GuestCodeInputAnchor,
    second: GuestCodeInputAnchor,
) -> Result<(), String> {
    checksum_equal!(
        plan_source_locked_cfg_with_input_anchors(wire, 91, 128, &[]),
        super::typed_cfg_adapter::state_relocation::
            plan_source_locked_cfg_minimum_code_targets(wire, 91, 128, 0),
        "unconstrained first-fit must recover the source-ordered plan",
    )?;
    let mut forged = wire.to_vec();
    forged.push(0);
    checksum_true!(matches!(
        plan_source_locked_cfg_with_input_anchors(&forged, 91, 128, &[
            first, second
        ],),
        Err(GuestCodePlacementError::TypedCfg(_)),
    ))?;
    Ok(())
}

fn check_checksum_input_anchor_refusals(
    wire: &[u8],
    first: GuestCodeInputAnchor,
    second: GuestCodeInputAnchor,
) -> Result<(), String> {
    let refuses = Err(GuestCodePlacementError::InvalidCodePlacement);
    checksum_equal!(
        plan_source_locked_cfg_with_input_anchors(wire, 91, 128, &[
            first, first
        ],),
        refuses,
        "duplicate physical input anchors must refuse",
    )?;
    checksum_equal!(
        plan_source_locked_cfg_with_input_anchors(wire, 91, 128, &[
            GuestCodeInputAnchor { ordinal: 0, ..first }
        ],),
        refuses,
        "constants are not signed guest input effects",
    )?;
    checksum_equal!(
        plan_source_locked_cfg_with_input_anchors(wire, 91, 128, &[
            GuestCodeInputAnchor { code_address: 1, ..first }
        ],),
        refuses,
        "anchor address cannot precede the required entry prefix",
    )?;
    checksum_equal!(
        plan_source_locked_cfg_with_input_anchors(wire, 70, 128, &[
            first, second
        ],),
        refuses,
        "71 minimum code cells cannot fit into a 70-cell source",
    )?;
    checksum_equal!(
        plan_source_locked_cfg_with_input_anchors(wire, 91, 128, &[
            first,
            GuestCodeInputAnchor {
                code_address: 37,
                ..second
            }
        ],),
        refuses,
        "two pinned source blocks cannot overlap the same guest code",
    )?;
    checksum_equal!(
        plan_source_locked_cfg_with_input_anchors(wire, 91, 128, &[
            GuestCodeInputAnchor { block: 99, ..first }
        ],),
        refuses,
        "input anchors cannot invent an unseen source block",
    )?;
    check_checksum_input_legacy_and_forged_wire(wire, first, second)?;
    Ok(())
}

#[test]
fn source_checksum_input_anchors_reserve_disjoint_unselected_phi_paths()
-> Result<(), String> {
    let wire = source_locked_checksum_wire()
        .map_err(|error| format!("original C23 source: {error:?}"))?;
    // The independent physical converter executes signed '/' at C37 and
    // C66. These are *candidate coordinates*, not a claim that its bytes
    // implement the source-C checksum or its parallel phi transfers.
    let [first, second] = checksum_signed_read_anchors();
    let proposed =
        plan_source_locked_cfg_with_input_anchors(&wire, 91, 128, &[
            first, second,
        ])
        .map_err(|error| {
            format!(
                "{}: {error:?}",
                "source-backed non-overlapping physical input coordinates"
            )
        })?;
    check_checksum_input_geometry(&proposed)?;
    checksum_equal!(
        plan_source_locked_cfg_with_input_anchors(&wire, 91, 128, &[
            second, first
        ],),
        Ok(proposed),
        "candidate anchors are source identities, not argument order",
    )?;
    check_checksum_input_anchor_refusals(&wire, first, second)?;
    Ok(())
}

fn check_expanded_checksum_sites(
    anchored: &GuestAddressedCfgPlan,
    previous: &GuestAddressedCfgPlan,
    anchors: [GuestCodeOperationAnchor; 3],
) -> Result<(), String> {
    checksum_equal!(anchored.relocated, previous.relocated)?;
    checksum_equal!(anchored.control_edges, previous.control_edges)?;
    checksum_equal!(anchored.code_blocks, previous.code_blocks)?;
    checksum_equal!(anchored.edge_pads, previous.edge_pads)?;
    checksum_equal!(anchored.operation_sites.len(), 19)?;
    checksum_different!(anchored.operation_sites, previous.operation_sites)?;
    for anchor in anchors {
        let selected = anchored.operation_sites.iter().find(|site| {
            (site.function, site.block, site.ordinal)
                == (anchor.function, anchor.block, anchor.ordinal)
        });
        checksum_equal!(
            selected.map(|site| site.start),
            Some(anchor.code_address)
        )?;
    }
    let input_sites = anchored
        .operation_effect_sites
        .iter()
        .filter_map(|site| {
            matches!(site.effect, GuestCodeOperationEffect::Input { .. })
                .then_some((site.block, site.ordinal, site.code_address))
        })
        .collect::<Vec<_>>();
    checksum_equal!(input_sites, [(0, 1, 83), (5, 2, 226)])?;
    Ok(())
}

fn check_expanded_checksum_anchor_refusals(
    wire: &[u8],
    proposals: GuestCodeProposals<'_>,
    first: GuestCodeOperationAnchor,
    second: GuestCodeOperationAnchor,
) -> Result<(), String> {
    let refuses = Err(GuestCodePlacementError::InvalidCodePlacement);
    for forged in [
        vec![first, first],
        vec![GuestCodeOperationAnchor { ordinal: 99, ..first }],
        vec![GuestCodeOperationAnchor { block: 99, ..first }],
        vec![GuestCodeOperationAnchor { function: 1, ..first }],
        vec![GuestCodeOperationAnchor {
            code_address: 64,
            ..first
        }],
        vec![GuestCodeOperationAnchor {
            code_address: 111,
            ..first
        }],
        vec![first, GuestCodeOperationAnchor {
            block: 0,
            code_address: 84,
            ordinal: 0,
            ..first
        }],
        vec![GuestCodeOperationAnchor {
            code_address: u32::MAX,
            ..second
        }],
    ] {
        checksum_equal!(
            bind_source_locked_cfg_code_targets_with_operation_anchors(
                GuestCodeSourcePlacement::new(wire, 512, 4096),
                proposals,
                &forged,
            ),
            refuses,
            "unmapped, overlapping or out-of-order effect anchors refuse",
        )?;
    }
    Ok(())
}

fn expanded_checksum_placements() -> Result<ExpandedChecksumPlacements, String>
{
    let mut blocks = checksum_proposed_code_blocks();
    let starts = [64, 120, 140, 160, 184, 208, 252];
    let ends = [112, 132, 156, 180, 204, 248, 268];
    check_checksum_eq(&blocks.len(), &starts.len(), "expanded block count")?;
    for (block, (start, end)) in
        blocks.iter_mut().zip(starts.into_iter().zip(ends))
    {
        block.start = start;
        block.end_exclusive = end;
        block.control_start =
            end.checked_sub(1).ok_or("expanded control site")?;
    }
    let mut pads = checksum_proposed_phi_edge_pads();
    for (pad, (start, end_exclusive)) in
        pads.iter_mut()
            .zip([(300, 324), (328, 344), (348, 364), (368, 408)])
    {
        pad.start = start;
        pad.end_exclusive = end_exclusive;
    }
    Ok((blocks, pads))
}

#[test]
fn source_checksum_effect_anchors_allow_checked_runtime_setup_gaps()
-> Result<(), String> {
    let wire = source_locked_checksum_wire()
        .map_err(|error| format!("original C23 source: {error:?}"))?;
    let (blocks, pads) = expanded_checksum_placements()?;
    let proposals = GuestCodeProposals {
        code_blocks: &blocks,
        edge_pads: &pads,
    };
    let anchors =
        checksum_operation_anchors([(0, 1, 83), (5, 2, 226), (2, 0, 147)]);
    let [first, second, middle] = anchors;
    let anchored = bind_source_locked_cfg_code_targets_with_operation_anchors(
        GuestCodeSourcePlacement::new(&wire, 512, 4096),
        proposals,
        &anchors,
    )
    .map_err(|error| {
        format!(
            "{}: {error:?}",
            "source-authenticated effects may follow unverified setup space"
        )
    })?;
    let previous =
        bind_source_locked_cfg_code_targets(&wire, 512, 4096, proposals)
            .map_err(|error| {
                format!(
                    "{}: {error:?}",
                    "original minimum effects still fit inside expanded blocks"
                )
            })?;
    check_expanded_checksum_sites(&anchored, &previous, anchors)?;
    checksum_equal!(
        bind_source_locked_cfg_code_targets_with_operation_anchors(
            GuestCodeSourcePlacement::new(&wire, 512, 4096),
            proposals,
            &[middle, first, second],
        ),
        Ok(anchored),
        "anchors must be identified by source operation, not input order",
    )?;
    check_expanded_checksum_anchor_refusals(&wire, proposals, first, second)?;
    Ok(())
}

fn changed_checksum_placement<T>(
    original: &[T],
    index: usize,
    replacement: T,
) -> Result<Vec<T>, String>
where
    T: Copy + PartialEq,
{
    let mut candidate = original.to_vec();
    let selected = candidate.get_mut(index).ok_or("missing placement")?;
    check_checksum_condition(
        *selected != replacement,
        "placement mutation did not change its selected entry",
    )?;
    *selected = replacement;
    Ok(candidate)
}

fn check_placement_cardinality<T>(
    original: &[T],
    check: &impl Fn(&[T]) -> ChecksumCodeResult,
) -> Result<(), String>
where
    T: Copy,
{
    let refusal = Err(GuestCodePlacementError::InvalidCodePlacement);
    check_checksum_eq(&check(&[]), &refusal, "empty placement plan")?;
    let mut missing = original.to_vec();
    check_checksum_condition(
        missing.pop().is_some(),
        "missing original placement",
    )?;
    check_checksum_eq(&check(&missing), &refusal, "one missing placement")?;
    let mut duplicate = original.to_vec();
    duplicate.push(*original.first().ok_or("missing first placement")?);
    check_checksum_eq(&check(&duplicate), &refusal, "duplicate placement")
}

fn refuse_checksum_placement_variants<T>(
    original: &[T],
    variants: &[ChecksumPlacementVariant<'_, T>],
    check: &impl Fn(&[T]) -> ChecksumCodeResult,
) -> Result<(), String>
where
    T: Copy + PartialEq,
{
    let refusal = Err(GuestCodePlacementError::InvalidCodePlacement);
    for &(index, replacement, label) in variants {
        let candidate =
            changed_checksum_placement(original, index, replacement)?;
        check_checksum_eq(&check(&candidate), &refusal, label)?;
    }
    Ok(())
}

fn check_foreign_block_placements(
    blocks: &[GuestCodeBlockPlacement],
    check: &impl Fn(&[GuestCodeBlockPlacement]) -> ChecksumCodeResult,
    first: GuestCodeBlockPlacement,
) -> Result<(), String> {
    refuse_checksum_placement_variants(
        blocks,
        &[
            (
                0,
                GuestCodeBlockPlacement { block: 100, ..first },
                "foreign block",
            ),
            (
                0,
                GuestCodeBlockPlacement { function: 1, ..first },
                "foreign function",
            ),
        ],
        check,
    )
}

fn check_invalid_block_placements(
    blocks: &[GuestCodeBlockPlacement],
    check: &impl Fn(&[GuestCodeBlockPlacement]) -> ChecksumCodeResult,
) -> Result<(), String> {
    let [first, _, third, _, _, _, _] = blocks else {
        return Err("expected exactly seven code blocks".to_owned());
    };
    check_foreign_block_placements(blocks, check, *first)?;
    let reversed_end = first.start.checked_sub(1).ok_or("block start")?;
    let before_control = third.start.checked_sub(1).ok_or("block start")?;
    refuse_checksum_placement_variants(
        blocks,
        &[
            (
                0,
                GuestCodeBlockPlacement {
                    end_exclusive: first.start,
                    ..*first
                },
                "empty interval",
            ),
            (
                0,
                GuestCodeBlockPlacement {
                    end_exclusive: reversed_end,
                    ..*first
                },
                "reversed interval",
            ),
            (
                2,
                GuestCodeBlockPlacement {
                    control_start: third.start,
                    ..*third
                },
                "control at block start",
            ),
            (
                2,
                GuestCodeBlockPlacement {
                    control_start: before_control,
                    ..*third
                },
                "control before block",
            ),
            (
                2,
                GuestCodeBlockPlacement {
                    control_start: third.end_exclusive,
                    ..*third
                },
                "control after block",
            ),
        ],
        check,
    )?;
    check_overlapping_block_placements(blocks, check)
}

fn check_overlapping_block_placements(
    blocks: &[GuestCodeBlockPlacement],
    check: &impl Fn(&[GuestCodeBlockPlacement]) -> ChecksumCodeResult,
) -> Result<(), String> {
    let [first, second, _, _, _, _, last] = blocks else {
        return Err("expected exactly seven code blocks".to_owned());
    };
    refuse_checksum_placement_variants(
        blocks,
        &[
            (
                1,
                GuestCodeBlockPlacement {
                    start: first.start,
                    ..*second
                },
                "same block start",
            ),
            (
                1,
                GuestCodeBlockPlacement {
                    start: first
                        .end_exclusive
                        .checked_sub(1)
                        .ok_or("block end")?,
                    ..*second
                },
                "one-cell overlap",
            ),
            (
                6,
                GuestCodeBlockPlacement {
                    end_exclusive: 2049,
                    ..*last
                },
                "outside source",
            ),
            (
                6,
                GuestCodeBlockPlacement {
                    end_exclusive: 2049,
                    start: 2048,
                    ..*last
                },
                "at source end",
            ),
        ],
        check,
    )
}

fn checksum_block_effect_width(
    block: &GuestOperationBlock,
) -> Result<u32, String> {
    block
        .instructions
        .iter()
        .try_fold(0u32, |total, instruction| {
            let writes = instruction.write.map_or(0, |slot| slot.words);
            let input = u32::from(matches!(
                instruction.instruction,
                PlacedInstruction::Getchar { .. }
                    | PlacedInstruction::ByteInput { .. }
            ));
            let effects =
                writes.checked_add(input).ok_or("effect count overflow")?;
            let literal_count = u32::try_from(instruction.constant_cells.len())
                .map_err(|error| format!("literal count: {error}"))?;
            total
                .checked_add(effects.max(literal_count).max(1))
                .ok_or_else(|| "block effect count overflow".to_owned())
        })
}

fn check_block_capacity(
    wire: &[u8],
    blocks: &[GuestCodeBlockPlacement],
    check: &impl Fn(&[GuestCodeBlockPlacement]) -> ChecksumCodeResult,
) -> Result<(), String> {
    let plan = prepare_canonical_dynamic_cfg(wire)
        .map_err(|error| format!("verified typed operations: {error:?}"))?;
    let widths = [15, 1, 3, 4, 4, 7, 2];
    check_checksum_eq(
        &plan.operation_blocks.len(),
        &widths.len(),
        "block census",
    )?;
    for operation_block in &plan.operation_blocks {
        let id = usize::try_from(operation_block.block)
            .map_err(|error| format!("block identity: {error}"))?;
        let minimum = checksum_block_effect_width(operation_block)?;
        let width = *widths.get(id).ok_or("unknown block width")?;
        check_checksum_eq(&minimum, &width, "minimum block effects")?;
        let block = *blocks.get(id).ok_or("unknown proposed block")?;
        let control_start =
            block.start.checked_add(minimum).ok_or("exact block end")?;
        let short =
            changed_checksum_placement(blocks, id, GuestCodeBlockPlacement {
                control_start: control_start
                    .checked_sub(1)
                    .ok_or("short block end")?,
                ..block
            })?;
        check_checksum_eq(
            &check(&short),
            &Err(GuestCodePlacementError::InvalidCodePlacement),
            "one cell short of required effects",
        )?;
        // The original proposal may already have exactly this width.
        let mut exact = blocks.to_vec();
        exact
            .get_mut(id)
            .ok_or("missing exact block")?
            .control_start = control_start;
        check_checksum_condition(
            check(&exact).is_ok(),
            "exact capacity refused",
        )?;
    }
    Ok(())
}

fn check_code_data_and_wire_refusals(
    wire: &[u8],
    proposals: GuestCodeProposals<'_>,
) -> Result<(), String> {
    check_checksum_eq(
        &bind_source_locked_cfg_code_targets(wire, 2048, 2047, proposals),
        &Err(GuestCodePlacementError::TypedCfg(
            TypedCfgAdapterError::GuestStateAllocation,
        )),
        "code and data overlap",
    )?;
    let mut forged_wire = wire.to_vec();
    forged_wire.push(0);
    check_checksum_condition(
        matches!(
            bind_source_locked_cfg_code_targets(
                &forged_wire,
                2048,
                4096,
                proposals
            ),
            Err(GuestCodePlacementError::TypedCfg(_))
        ),
        "forged canonical wire accepted",
    )
}

#[test]
fn source_checksum_code_entry_bindings_fail_closed_on_invalid_code_layout()
-> Result<(), String> {
    let wire = source_locked_checksum_wire()?;
    let proposed = checksum_proposed_code_blocks();
    let pads = checksum_proposed_phi_edge_pads();
    let check = |blocks: &[_]| {
        bind_source_locked_cfg_code_targets(
            &wire,
            2048,
            4096,
            GuestCodeProposals {
                code_blocks: blocks,
                edge_pads: &pads,
            },
        )
    };
    check_placement_cardinality(&proposed, &check)?;
    check_invalid_block_placements(&proposed, &check)?;
    check_block_capacity(&wire, &proposed, &check)?;
    check_code_data_and_wire_refusals(&wire, GuestCodeProposals {
        code_blocks: &proposed,
        edge_pads: &pads,
    })
}

fn check_invalid_pad_identities(
    pads: &[GuestCodeEdgePadPlacement],
    check: &impl Fn(&[GuestCodeEdgePadPlacement]) -> ChecksumCodeResult,
) -> Result<(), String> {
    let first = *pads.first().ok_or("missing first pad")?;
    let refusal = Err(GuestCodePlacementError::InvalidCodePlacement);
    let spurious = GuestCodeEdgePadPlacement {
        end_exclusive: 416,
        kind: GuestCodeEdgeKind::WhenTrue,
        predecessor: 1,
        start: 400,
        successor: 2,
        ..first
    };
    for (replacement, label) in [
        (
            GuestCodeEdgePadPlacement { predecessor: 2, ..first },
            "foreign predecessor",
        ),
        (
            GuestCodeEdgePadPlacement { function: 100, ..first },
            "foreign function",
        ),
        (
            GuestCodeEdgePadPlacement { successor: 2, ..first },
            "foreign successor",
        ),
        (
            GuestCodeEdgePadPlacement {
                kind: GuestCodeEdgeKind::WhenTrue,
                ..first
            },
            "wrong branch arm",
        ),
        (
            GuestCodeEdgePadPlacement {
                end_exclusive: first.end_exclusive,
                start: first.start,
                ..spurious
            },
            "phi-free branch pad",
        ),
    ] {
        let candidate = changed_checksum_placement(pads, 0, replacement)?;
        check_checksum_eq(&check(&candidate), &refusal, label)?;
    }
    let mut extra_pad = pads.to_vec();
    extra_pad.push(spurious);
    check_checksum_eq(
        &check(&extra_pad),
        &refusal,
        "spurious phi-free branch pad",
    )
}

fn check_phi_pad_capacity(
    pads: &[GuestCodeEdgePadPlacement],
    check: &impl Fn(&[GuestCodeEdgePadPlacement]) -> ChecksumCodeResult,
) -> Result<(), String> {
    // Eight distinct writes and an executable transfer require nine cells.
    for index in [0, 3] {
        let pad = *pads.get(index).ok_or("missing phi-pad placement")?;
        for (width, accepted) in [(8, false), (9, true)] {
            let end_exclusive =
                pad.start.checked_add(width).ok_or("phi-pad end")?;
            let candidate = changed_checksum_placement(
                pads,
                index,
                GuestCodeEdgePadPlacement { end_exclusive, ..pad },
            )?;
            if accepted {
                check_checksum_condition(
                    check(&candidate).is_ok(),
                    "exact phi-pad capacity refused",
                )?;
            } else {
                check_checksum_eq(
                    &check(&candidate),
                    &Err(GuestCodePlacementError::InvalidCodePlacement),
                    "missing physical transfer after phi writes",
                )?;
            }
        }
    }
    Ok(())
}

fn check_invalid_pad_geometry(
    blocks: &[GuestCodeBlockPlacement],
    pads: &[GuestCodeEdgePadPlacement],
    check: &impl Fn(&[GuestCodeEdgePadPlacement]) -> ChecksumCodeResult,
) -> Result<(), String> {
    let [first, second, _, _] = pads else {
        return Err("expected exactly four phi pads".to_owned());
    };
    let overlap = blocks.get(3).ok_or("missing block three")?.start;
    refuse_checksum_placement_variants(
        pads,
        &[
            (
                0,
                GuestCodeEdgePadPlacement {
                    end_exclusive: first.start,
                    ..*first
                },
                "empty pad",
            ),
            (
                0,
                GuestCodeEdgePadPlacement {
                    end_exclusive: first
                        .start
                        .checked_sub(1)
                        .ok_or("pad start")?,
                    ..*first
                },
                "reversed pad",
            ),
            (
                1,
                GuestCodeEdgePadPlacement {
                    start: first
                        .end_exclusive
                        .checked_sub(1)
                        .ok_or("pad end")?,
                    ..*second
                },
                "one-cell pad overlap",
            ),
            (
                1,
                GuestCodeEdgePadPlacement {
                    start: overlap,
                    ..*second
                },
                "overlap code block",
            ),
        ],
        check,
    )?;
    check_pad_source_boundary(pads, check)
}

fn check_pad_source_boundary(
    pads: &[GuestCodeEdgePadPlacement],
    check: &impl Fn(&[GuestCodeEdgePadPlacement]) -> ChecksumCodeResult,
) -> Result<(), String> {
    let [first, _, _, last] = pads else {
        return Err("expected exactly four phi pads".to_owned());
    };
    refuse_checksum_placement_variants(
        pads,
        &[
            (
                3,
                GuestCodeEdgePadPlacement {
                    end_exclusive: 2049,
                    ..*last
                },
                "pad outside source",
            ),
            (
                3,
                GuestCodeEdgePadPlacement {
                    end_exclusive: 2049,
                    start: 2048,
                    ..*last
                },
                "pad starts at source end",
            ),
        ],
        check,
    )?;
    // Touching code and pad intervals do not overlap.
    let touching =
        changed_checksum_placement(pads, 0, GuestCodeEdgePadPlacement {
            end_exclusive: 256,
            start: 240,
            ..*first
        })?;
    check_checksum_condition(
        check(&touching).is_ok(),
        "touching code and pad refused",
    )
}

#[test]
fn source_checksum_phi_edge_pads_reject_missing_forged_or_aliasing_entries()
-> Result<(), String> {
    let wire = source_locked_checksum_wire()?;
    let blocks = checksum_proposed_code_blocks();
    let pads = checksum_proposed_phi_edge_pads();
    let check = |candidate: &[_]| {
        bind_source_locked_cfg_code_targets(
            &wire,
            2048,
            4096,
            GuestCodeProposals {
                code_blocks: &blocks,
                edge_pads: candidate,
            },
        )
    };
    check_placement_cardinality(&pads, &check)?;
    check_invalid_pad_identities(&pads, &check)?;
    check_phi_pad_capacity(&pads, &check)?;
    check_invalid_pad_geometry(&blocks, &pads, &check)
}

#[test]
fn source_checksum_relocates_operation_control_and_phi_cells()
-> Result<(), String> {
    prove_source_checksum_relocation()
}

#[test]
fn source_checksum_relocation_refuses_code_collision_and_memory_wrap()
-> Result<(), String> {
    use super::typed_cfg_adapter::state_relocation::relocate_source_locked_cfg;

    let mut wire = source_locked_checksum_wire()?;
    for (source_cells, base) in [
        (2048, 2047),
        (0, 4096),
        (1, 4096),
        (CURRENT_WORD_COUNT, 4096),
        (2048, CURRENT_WORD_COUNT - 42),
        (2048, u32::MAX),
    ] {
        check_checksum_eq(
            &relocate_source_locked_cfg(&wire, source_cells, base),
            &Err(TypedCfgAdapterError::GuestStateAllocation),
            "invalid placement",
        )?;
    }
    wire.push(0);
    check_checksum_condition(
        relocate_source_locked_cfg(&wire, 2048, 4096).is_err(),
        "altered canonical wire was relocated",
    )
}

// A narrow local can cross a real CFG merge without widening its original
// C type or claiming that a physical guest branch has been linked.
fn narrow_join_literal(
    width: u16,
    result: u32,
    value: u16,
    at: u32,
) -> Result<LocatedInstruction, String> {
    use super::typed::{IntegerConstant, TypeId};

    let [low, high] = value.to_le_bytes();
    let bytes = match width {
        8 => vec![low],
        16 => vec![low, high],
        _ => return Err(format!("unsupported fixture width {width}")),
    };
    Ok(LocatedInstruction::new(
        Instruction::ConstantInteger {
            constant: IntegerConstant::new(width, bytes),
            result: ValueId::new(result),
            type_id: TypeId::new(1),
        },
        two_read_span(at, at.saturating_add(1)),
    ))
}

fn narrow_join_block(
    id: u32,
    instructions: Vec<LocatedInstruction>,
    phis: Vec<super::typed::Phi>,
    terminator: Terminator,
) -> BasicBlock {
    use super::typed::{BasicBlockSpec, BlockId};
    let start = id.saturating_mul(2);
    BasicBlock::new(BasicBlockSpec {
        id: BlockId::new(id),
        instructions,
        phis,
        span: two_read_span(start, start.saturating_add(2)),
        terminator,
        terminator_span: two_read_span(
            start.saturating_add(1),
            start.saturating_add(2),
        ),
    })
}

fn narrow_join_blocks(
    width: u16,
    alternatives: [u16; 2],
) -> Result<Vec<BasicBlock>, String> {
    use super::typed::{BlockId, IntegerConstant, Phi, PhiIncoming, TypeId};
    Ok(vec![
        narrow_join_block(
            0,
            vec![LocatedInstruction::new(
                Instruction::ConstantInteger {
                    constant: IntegerConstant::new(1, vec![1]),
                    result: ValueId::new(0),
                    type_id: TypeId::new(0),
                },
                two_read_span(0, 1),
            )],
            Vec::new(),
            Terminator::Branch {
                condition: ValueId::new(0),
                false_target: BlockId::new(2),
                true_target: BlockId::new(1),
            },
        ),
        narrow_join_block(
            1,
            vec![narrow_join_literal(width, 1, alternatives[0], 2)?],
            Vec::new(),
            Terminator::Jump { target: BlockId::new(3) },
        ),
        narrow_join_block(
            2,
            vec![narrow_join_literal(width, 2, alternatives[1], 4)?],
            Vec::new(),
            Terminator::Jump { target: BlockId::new(3) },
        ),
        narrow_join_block(
            3,
            Vec::new(),
            vec![Phi::new(
                ValueId::new(3),
                TypeId::new(1),
                vec![
                    PhiIncoming::new(BlockId::new(1), ValueId::new(1)),
                    PhiIncoming::new(BlockId::new(2), ValueId::new(2)),
                ],
                two_read_span(6, 7),
            )],
            Terminator::Return {
                value: Some(ValueId::new(3)),
            },
        ),
    ])
}

fn narrow_join_typed_module(
    kind: super::typed::TypeDef,
    width: u16,
    alternatives: [u16; 2],
) -> Result<super::typed::Module, String> {
    use super::typed::{
        BlockId, Function, FunctionId, FunctionSpec, Module, ModuleSpec,
        TypeDef, TypeEntry, TypeId,
    };

    Ok(Module::new(ModuleSpec {
        abi_id: String::from("malbolge-c32-v1"),
        format_version: super::typed::TYPED_IR_VERSION,
        functions: vec![Function::new(FunctionSpec {
            blocks: narrow_join_blocks(width, alternatives)?,

            entry: BlockId::new(0),
            id: FunctionId::new(0),
            name: String::from("narrow_join"),
            parameters: Vec::new(),
            signature: TypeId::new(2),
            span: two_read_span(0, 8),
        })],
        globals: Vec::new(),
        proof_obligations: Vec::new(),
        source_id: String::from("fixtures/narrow-join.c"),
        source_sha256: [0x53; 32],
        target_profile: String::from("malbolge-2026"),
        types: vec![
            TypeEntry::new(TypeId::new(0), TypeDef::Bool),
            TypeEntry::new(TypeId::new(1), kind),
            TypeEntry::new(
                TypeId::new(2),
                TypeDef::function(Vec::new(), Some(TypeId::new(1)), false),
            ),
        ],
    }))
}

fn check_narrow_checksum_minimum(wire: &[u8]) -> Result<(), String> {
    use super::typed_cfg_adapter::state_relocation::{
        plan_source_locked_cfg_minimum_code_targets,
        source_locked_cfg_minimum_code_cells,
    };
    // Narrow scalar source branches need seven minimum block cells and
    // two three-cell phi pads. Do not widen them to C32 reservations.
    checksum_equal!(source_locked_cfg_minimum_code_cells(wire), Ok(13))?;
    let compact = plan_source_locked_cfg_minimum_code_targets(wire, 20, 64, 0)
        .map_err(|error| {
            format!(
                "narrow source-linked minimum physical obligations: {error:?}"
            )
        })?;
    checksum_equal!(compact.operation_effect_sites.len(), 3)?;
    checksum_equal!(compact.code_blocks.len(), 4)?;
    checksum_equal!(compact.edge_pads.len(), 2)?;
    checksum_equal!(first_checksum_element(&compact.edge_pads)?.start, 7)?;
    checksum_equal!(
        checksum_element(&compact.edge_pads, 1)?.end_exclusive,
        13
    )?;
    checksum_true!(
        compact
            .edge_pads
            .iter()
            .all(|pad| { pad.end_exclusive.checked_sub(pad.start) == Some(3) })
    )?;
    Ok(())
}

fn check_narrow_checksum_prelink(
    wire: &[u8],
    target: TernaryCfgScalarKind,
    alternatives: [u16; 2],
) -> Result<(), String> {
    let prepared = prepare_canonical_dynamic_cfg(wire).map_err(|error| {
        format!("narrow phi must preserve original width: {error:?}")
    })?;
    let [frame] = prepared.state_frames.as_slice() else {
        return Err(String::from("one source CFG frame"));
    };
    checksum_equal!(frame.values.len(), 4)?;
    checksum_equal!(checksum_element(&frame.values, 3)?.type_kind, target)?;
    checksum_true!(frame.values.iter().all(|slot| slot.words == 1))?;
    checksum_equal!(
        (frame.scratch_offset, frame.scratch_words, frame.total_words),
        (4, 1, 5)
    )?;
    checksum_equal!(prepared.phi_edges.len(), 2)?;
    checksum_equal!(prepared.cell_edges.len(), 2)?;
    for edge in &prepared.cell_edges {
        checksum_equal!(edge.snapshots.len(), 1)?;
        checksum_equal!(edge.commits.len(), 1)?;
        checksum_equal!(first_checksum_element(&edge.commits)?.destination, 3)?;
    }
    let literal_words = prepared
        .operation_blocks
        .iter()
        .flat_map(|block| &block.instructions)
        .flat_map(|instruction| &instruction.constant_cells)
        .map(|cell| cell.word)
        .collect::<Vec<_>>();
    checksum_equal!(literal_words, vec![
        1,
        u32::from(alternatives[0]),
        u32::from(alternatives[1])
    ])?;
    checksum_equal!(prepare_canonical_dynamic_cfg(wire), Ok(prepared))?;
    Ok(())
}

fn check_narrow_checksum_placed_values(
    relocated: &GuestRelocatedCfgPlan,
    target: TernaryCfgScalarKind,
) -> Result<(), String> {
    // Signed and unsigned narrow values are one *typed* guest word,
    // while the Boolean condition stays separate from the phi result.
    let [entry, first, second, joined] = relocated.operation_blocks.as_slice()
    else {
        return Err(String::from("narrow diamond has four placed blocks"));
    };
    let boolean = entry
        .condition
        .ok_or_else(|| String::from("actual Boolean branch"))?;
    checksum_equal!(
        (boolean.address, boolean.words, boolean.value),
        (128, 1, 0)
    )?;
    checksum_equal!(boolean.type_kind, TernaryCfgScalarKind::Bool)?;
    checksum_equal!(boolean.cell_address(1), None)?;
    for (block, address, value) in [(first, 129, 1), (second, 130, 2)] {
        let literal = first_checksum_element(&block.instructions)?;
        let slot = literal
            .write
            .ok_or_else(|| String::from("one narrow literal"))?;
        checksum_equal!(
            (slot.address, slot.words, slot.value),
            (address, 1, value)
        )?;
        checksum_equal!(slot.type_kind, target)?;
        checksum_equal!(slot.cell_address(0), Some(address))?;
        checksum_equal!(slot.cell_address(1), None)?;
    }
    let result = joined
        .return_value
        .ok_or_else(|| String::from("narrow phi return"))?;
    checksum_equal!((result.address, result.words, result.value), (131, 1, 3))?;
    checksum_equal!(result.type_kind, target)?;
    Ok(())
}

fn check_narrow_checksum_relocation(
    wire: &[u8],
    target: TernaryCfgScalarKind,
    alternatives: [u16; 2],
) -> Result<(), String> {
    use super::typed_cfg_adapter::state_relocation::relocate_source_locked_cfg;
    // These are exact data obligations, never guest instructions.
    let relocated =
        relocate_source_locked_cfg(wire, 91, 128).map_err(|error| {
            format!(
                "{}: {error:?}",
                "narrow phi can be placed beyond the guest source"
            )
        })?;
    checksum_equal!(relocated.state_placements.len(), 1)?;
    checksum_equal!(
        first_checksum_element(&relocated.state_placements)?.base,
        128
    )?;
    checksum_equal!(
        first_checksum_element(&relocated.state_placements)?.end_exclusive,
        133
    )?;
    checksum_equal!(relocated.phi_edges.len(), 2)?;
    for edge in &relocated.phi_edges {
        checksum_equal!(edge.snapshots.len(), 1)?;
        checksum_equal!(edge.commits.len(), 1)?;
        checksum_equal!(
            first_checksum_element(&edge.snapshots)?.destination,
            132
        )?;
        checksum_equal!(first_checksum_element(&edge.commits)?.source, 132)?;
        checksum_equal!(
            first_checksum_element(&edge.commits)?.destination,
            131
        )?;
    }
    let physical_literals = relocated
        .operation_blocks
        .iter()
        .flat_map(|block| &block.instructions)
        .flat_map(|instruction| &instruction.constant_cells)
        .map(|cell| (cell.address, cell.word))
        .collect::<Vec<_>>();
    checksum_equal!(physical_literals, vec![
        (128, 1),
        (129, u32::from(alternatives[0])),
        (130, u32::from(alternatives[1])),
    ])?;
    check_narrow_checksum_placed_values(&relocated, target)?;
    checksum_equal!(relocate_source_locked_cfg(wire, 91, 128), Ok(relocated))?;
    Ok(())
}

#[test]
fn narrow_signed_and_unsigned_phi_joins_preserve_guest_storage_widths()
-> Result<(), String> {
    use super::typed::{TypeDef, canonical_bytes, validate_module};

    for (kind, width, alternatives, target) in [
        (TypeDef::I8, 8, [0x80, 0x7f], TernaryCfgScalarKind::I8),
        (
            TypeDef::I16,
            16,
            [0x8000, 0x7fff],
            TernaryCfgScalarKind::I16,
        ),
        (TypeDef::U16, 16, [0xffff, 0x100], TernaryCfgScalarKind::U16),
    ] {
        let module = narrow_join_typed_module(kind, width, alternatives)?;
        validate_module(&module)
            .map_err(|error| format!("valid narrow typed CFG: {error:?}"))?;
        let wire = canonical_bytes(&module)
            .map_err(|error| format!("canonical typed CFG: {error:?}"))?;
        checksum_equal!(canonical_module(&wire), Ok(module))?;
        check_narrow_checksum_minimum(&wire)?;
        check_narrow_checksum_prelink(&wire, target, alternatives)?;
        check_narrow_checksum_relocation(&wire, target, alternatives)?;
    }
    Ok(())
}

#[test]
fn narrow_phi_rejects_invalid_constant_width_and_storage_overlap()
-> Result<(), String> {
    use super::typed::{TypeDef, canonical_bytes, validate_module};
    use super::typed_cfg_adapter::state_relocation::relocate_source_locked_cfg;

    for (kind, wrong_width) in
        [(TypeDef::I8, 16), (TypeDef::I16, 8), (TypeDef::U16, 8)]
    {
        let mismatched = narrow_join_typed_module(kind, wrong_width, [1, 2])?;
        checksum_true!(validate_module(&mismatched).is_err())?;
        checksum_true!(canonical_bytes(&mismatched).is_err())?;
    }
    let valid = narrow_join_typed_module(TypeDef::I16, 16, [0x8000, 0x7fff])?;
    let wire = canonical_bytes(&valid).map_err(|error| {
        format!("valid source-based typed witness: {error:?}")
    })?;
    let rejected = Err(TypedCfgAdapterError::GuestStateAllocation);
    checksum_equal!(relocate_source_locked_cfg(&wire, 91, 90), rejected)?;
    let touching =
        relocate_source_locked_cfg(&wire, 91, 91).map_err(|error| {
            format!(
                "a frame may begin immediately after the full source: {error:?}"
            )
        })?;
    checksum_equal!(
        first_checksum_element(&touching.state_placements)?.end_exclusive,
        96
    )?;
    checksum_equal!(
        relocate_source_locked_cfg(&wire, 91, 92)
            .map_err(|error| format!(
                "adjacent non-overlapping data placement: {error:?}"
            ))?
            .state_placements
            .first()
            .ok_or("missing checksum element")?
            .base,
        92,
    )?;
    Ok(())
}

fn check_checksum_binary_operands(
    original: &GuestPlacedInstruction,
    ids: (u32, u32),
    bound: (GuestPlacedOperand, GuestPlacedOperand),
    result: GuestPlacedOperand,
) -> Result<(), String> {
    let (bound_left, bound_right) = bound;
    checksum_equal!(original.reads, vec![bound_left, bound_right])?;
    checksum_equal!(original.write, Some(result))?;
    checksum_equal!(ids, (bound_left.value, bound_right.value))?;
    Ok(())
}

fn check_checksum_other_computation(
    original: &GuestPlacedInstruction,
    computation: Option<GuestCodeComputation>,
) -> Result<ChecksumComputationCounts, String> {
    match (&original.instruction, computation) {
        (
            PlacedInstruction::Cast { operation, value, .. },
            Some(GuestCodeComputation::Cast {
                operation: bound_operation,
                source,
                result,
            }),
        ) => {
            checksum_equal!(*operation, bound_operation)?;
            checksum_equal!(original.reads, vec![source])?;
            checksum_equal!(original.write, Some(result))?;
            checksum_equal!(value.value(), source.value)?;
            Ok((0, 0, 1))
        },
        (
            PlacedInstruction::Binary { .. }
            | PlacedInstruction::Compare { .. }
            | PlacedInstruction::Cast { .. },
            _,
        ) => Err(String::from("guest computation lost source operands")),
        (_, None) => Ok((0, 0, 0)),
        (_, Some(_)) => {
            Err(String::from("unrelated operation has computation"))
        },
    }
}

fn check_checksum_computation(
    original: &GuestPlacedInstruction,
    computation: Option<GuestCodeComputation>,
) -> Result<ChecksumComputationCounts, String> {
    match (&original.instruction, computation) {
        (
            PlacedInstruction::Binary {
                left, operation, right, ..
            },
            Some(GuestCodeComputation::Binary {
                operation: bound_operation,
                left: bound_left,
                right: bound_right,
                result,
            }),
        ) => {
            checksum_equal!(*operation, bound_operation)?;
            check_checksum_binary_operands(
                original,
                (left.value(), right.value()),
                (bound_left, bound_right),
                result,
            )?;
            Ok((1, 0, 0))
        },
        (
            PlacedInstruction::Compare {
                left, operation, right, ..
            },
            Some(GuestCodeComputation::Compare {
                operation: bound_operation,
                left: bound_left,
                right: bound_right,
                result,
            }),
        ) => {
            checksum_equal!(*operation, bound_operation)?;
            check_checksum_binary_operands(
                original,
                (left.value(), right.value()),
                (bound_left, bound_right),
                result,
            )?;
            checksum_equal!(result.words, 1)?;
            Ok((0, 1, 0))
        },
        _ => check_checksum_other_computation(original, computation),
    }
}

#[test]
fn source_checksum_code_sites_bind_real_arithmetic_operands()
-> Result<(), String> {
    let wire = source_locked_checksum_wire()
        .map_err(|error| format!("original C23 source: {error:?}"))?;
    let blocks = checksum_proposed_code_blocks();
    let pads = checksum_proposed_phi_edge_pads();
    let plan = bind_source_locked_cfg_code_targets(
        &wire,
        2048,
        4096,
        GuestCodeProposals {
            code_blocks: &blocks,
            edge_pads: &pads,
        },
    )
    .map_err(|error| {
        format!("source-authenticated operation and code placements: {error:?}")
    })?;
    let mut arithmetic = 0usize;
    let mut comparisons = 0usize;
    let mut conversions = 0usize;
    for block in &plan.relocated.operation_blocks {
        for (ordinal, original) in block.instructions.iter().enumerate() {
            let source_ordinal =
                u32::try_from(ordinal).map_err(|error| error.to_string())?;
            let site = plan
                .operation_sites
                .iter()
                .find(|site| {
                    (site.function, site.block, site.ordinal)
                        == (block.function, block.block, source_ordinal)
                })
                .ok_or_else(|| {
                    String::from("source operation has code site")
                })?;
            let (add_arithmetic, add_comparison, add_conversion) =
                check_checksum_computation(original, site.computation)?;
            arithmetic = arithmetic
                .checked_add(add_arithmetic)
                .ok_or("arithmetic count")?;
            comparisons = comparisons
                .checked_add(add_comparison)
                .ok_or("comparison count")?;
            conversions = conversions
                .checked_add(add_conversion)
                .ok_or("conversion count")?;
        }
    }
    checksum_equal!(
        arithmetic,
        5,
        "xor/add/and all require guest computation"
    )?;
    checksum_equal!(
        comparisons,
        2,
        "both C23 guards require guest comparison"
    )?;
    checksum_true!(conversions > 0, "source casts cannot be pre-evaluated")?;
    Ok(())
}

fn bind_checksum_fixed_phi(
    wire: &[u8],
    proposals: GuestCodeProposals<'_>,
    anchors: &[GuestCodePhiCopyAnchor],
) -> ChecksumCodeResult {
    bind_source_locked_cfg_code_targets_with_phi_copy_anchors(
        GuestCodePhiCopyPlacement {
            canonical: wire,
            effect_anchors: &[],
            frame_base: 4096,
            operation_anchors: &[],
            phi_anchors: anchors,
            proposals,
            source_cells: 2048,
        },
    )
}

fn expected_sparse_phi_sites(
    plan: &mut GuestAddressedCfgPlan,
    predecessor: u32,
    successor: u32,
    positions: &[u32],
) -> Result<(), String> {
    let edge = plan
        .control_edges
        .iter_mut()
        .find(|edge| {
            (edge.function, edge.predecessor, edge.successor)
                == (0, predecessor, successor)
        })
        .ok_or("missing checksum phi edge")?;
    let sites = edge.snapshot_sites.iter_mut().chain(&mut edge.commit_sites);
    let copies = edge.snapshots.iter().chain(&edge.commits);
    check_checksum_eq(
        &sites.size_hint(),
        &(positions.len(), Some(positions.len())),
        "copy count",
    )?;
    check_checksum_eq(
        &copies.size_hint(),
        &(positions.len(), Some(positions.len())),
        "operand count",
    )?;
    for ((site, copy), code_address) in sites.zip(copies).zip(positions) {
        check_checksum_eq(&site.copy, copy, "phi copy operand")?;
        site.code_address = *code_address;
    }
    Ok(())
}

fn check_fixed_sparse_phi_refusals(
    anchors: &[GuestCodePhiCopyAnchor],
    bind: &impl Fn(&[GuestCodePhiCopyAnchor]) -> ChecksumCodeResult,
) -> Result<(), String> {
    check_missing_duplicate_phi_anchors(anchors, bind)?;
    let [first, second, ..] = anchors else {
        return Err("missing backedge anchors".to_owned());
    };
    refuse_checksum_placement_variants(
        anchors,
        &[
            (
                0,
                GuestCodePhiCopyAnchor { copy_index: 8, ..*first },
                "unknown copy",
            ),
            (
                0,
                GuestCodePhiCopyAnchor { function: 1, ..*first },
                "foreign function",
            ),
            (
                0,
                GuestCodePhiCopyAnchor { predecessor: 4, ..*first },
                "foreign predecessor",
            ),
            (
                0,
                GuestCodePhiCopyAnchor { successor: 5, ..*first },
                "foreign successor",
            ),
            (
                0,
                GuestCodePhiCopyAnchor {
                    kind: GuestCodeEdgeKind::WhenTrue,
                    ..*first
                },
                "foreign arm",
            ),
        ],
        bind,
    )?;
    check_fixed_sparse_phi_addresses(anchors, bind, *first, *second)
}

fn check_fixed_sparse_phi_addresses(
    anchors: &[GuestCodePhiCopyAnchor],
    bind: &impl Fn(&[GuestCodePhiCopyAnchor]) -> ChecksumCodeResult,
    first: GuestCodePhiCopyAnchor,
    second: GuestCodePhiCopyAnchor,
) -> Result<(), String> {
    refuse_checksum_placement_variants(
        anchors,
        &[
            (
                0,
                GuestCodePhiCopyAnchor {
                    code_address: 335,
                    ..first
                },
                "before pad",
            ),
            (
                0,
                GuestCodePhiCopyAnchor {
                    code_address: 375,
                    ..first
                },
                "exit cell",
            ),
            (
                0,
                GuestCodePhiCopyAnchor {
                    code_address: 271,
                    ..first
                },
                "other pad",
            ),
            (
                1,
                GuestCodePhiCopyAnchor {
                    code_address: first.code_address,
                    ..second
                },
                "aliased copy",
            ),
            (
                1,
                GuestCodePhiCopyAnchor {
                    code_address: 337,
                    ..second
                },
                "reversed copies",
            ),
        ],
        bind,
    )
}

#[test]
fn source_checksum_sparse_phi_copy_anchors_preserve_exact_two_phase_edges()
-> Result<(), String> {
    let wire =
        source_locked_checksum_wire().map_err(|error| format!("{error:?}"))?;
    let blocks = checksum_proposed_code_blocks();
    let pads = checksum_proposed_phi_edge_pads();
    let proposals = GuestCodeProposals {
        code_blocks: &blocks,
        edge_pads: &pads,
    };
    let locations = [338, 341, 344, 349, 354, 359, 363, 371];
    let anchors = checksum_phi_anchors(5, 1, &locations)?;
    let bind = |candidate: &[GuestCodePhiCopyAnchor]| {
        bind_checksum_fixed_phi(&wire, proposals, candidate)
    };
    let mut expected = bind(&[]).map_err(|error| format!("{error:?}"))?;
    expected_sparse_phi_sites(&mut expected, 5, 1, &locations)?;
    let edge = expected
        .control_edges
        .iter()
        .find(|edge| (edge.predecessor, edge.successor) == (5, 1))
        .ok_or("missing source backedge")?;
    check_checksum_eq(&edge.pad_exit_address, &Some(375), "backedge exit")?;
    check_checksum_eq(
        &bind(&anchors),
        &Ok(expected.clone()),
        "only phi addresses change",
    )?;
    check_fixed_sparse_phi_refusals(&anchors, &bind)?;
    let mut shuffled = anchors;
    shuffled.reverse();
    check_checksum_eq(
        &bind(&shuffled),
        &Ok(expected),
        "anchor enumeration independence",
    )
}

fn check_phi_phase_swap(
    anchors: &[GuestCodePhiCopyAnchor],
    offset: usize,
    snapshot_count: usize,
    bind: &impl Fn(&[GuestCodePhiCopyAnchor]) -> ChecksumCodeResult,
) -> Result<(), String> {
    let commit = offset
        .checked_add(snapshot_count)
        .ok_or("phi index overflow")?;
    let snapshot = commit.checked_sub(1).ok_or("missing snapshot")?;
    let left = *anchors.get(snapshot).ok_or("missing last snapshot")?;
    let right = *anchors.get(commit).ok_or("missing first commit")?;
    check_checksum_eq(
        &(left.predecessor, left.successor),
        &(right.predecessor, right.successor),
        "same edge",
    )?;
    check_checksum_condition(
        left.code_address < right.code_address,
        "original phase order",
    )?;
    let changed = changed_checksum_placement(
        anchors,
        snapshot,
        GuestCodePhiCopyAnchor {
            code_address: right.code_address,
            ..left
        },
    )?;
    let reversed =
        changed_checksum_placement(&changed, commit, GuestCodePhiCopyAnchor {
            code_address: left.code_address,
            ..right
        })?;
    check_checksum_eq(
        &bind(&reversed),
        &Err(GuestCodePlacementError::InvalidCodePlacement),
        "commit before final snapshot",
    )
}

#[test]
fn source_checksum_all_sparse_phi_edges_preserve_copy_identity_and_phase()
-> Result<(), String> {
    let wire =
        source_locked_checksum_wire().map_err(|error| format!("{error:?}"))?;
    let blocks = checksum_proposed_code_blocks();
    let pads = checksum_proposed_phi_edge_pads();
    let proposals = GuestCodeProposals {
        code_blocks: &blocks,
        edge_pads: &pads,
    };
    let bind = |candidate: &[GuestCodePhiCopyAnchor]| {
        bind_checksum_fixed_phi(&wire, proposals, candidate)
    };
    let mut expected = bind(&[]).map_err(|error| format!("{error:?}"))?;
    let mut anchors = Vec::new();
    let positions: [ChecksumPhiPositions<'_>; 4] = [
        (0, 1, &[257, 259, 263, 266, 269, 272, 275, 277]),
        (3, 5, &[289, 293, 297, 301]),
        (4, 5, &[313, 317, 321, 325]),
        (5, 1, &[338, 341, 344, 349, 354, 359, 363, 371]),
    ];
    for (predecessor, successor, sites) in positions {
        expected_sparse_phi_sites(
            &mut expected,
            predecessor,
            successor,
            sites,
        )?;
        anchors.extend(checksum_phi_anchors(predecessor, successor, sites)?);
    }
    check_checksum_eq(&anchors.len(), &24, "all four phi-copy counts")?;
    check_checksum_eq(
        &bind(&anchors),
        &Ok(expected.clone()),
        "all four sparse edge identities",
    )?;
    for (offset, snapshot_count) in [(0, 4), (8, 2), (12, 2), (16, 4)] {
        check_phi_phase_swap(&anchors, offset, snapshot_count, &bind)?;
    }
    let mut shuffled = anchors;
    shuffled.reverse();
    check_checksum_eq(
        &bind(&shuffled),
        &Ok(expected),
        "all edge enumeration independence",
    )
}

// A physical trace can reveal the first signed result-store positions before
// its earlier input opcode has been linked. General source-CFG placement must
// honor those complete, source-typed effects without inventing an input site.
// The narrower input-only planner still demands the explicit input anchor.
fn check_checksum_auto_placed_stores(
    plan: &GuestAddressedCfgPlan,
    effects: [GuestCodeEffectAnchor; 6],
) -> Result<(), String> {
    checksum_equal!(plan.code_blocks.len(), 7)?;
    checksum_equal!(plan.edge_pads.len(), 4)?;
    for anchor in effects {
        checksum_true!(plan.operation_effect_sites.iter().any(|site| {
            (site.function, site.block, site.ordinal, site.code_address)
                == (
                    anchor.function,
                    anchor.block,
                    anchor.ordinal,
                    anchor.code_address,
                )
                && matches!(site.effect, GuestCodeOperationEffect::Store { .. })
        }))?;
    }
    let first = plan
        .operation_effect_sites
        .iter()
        .find(|site| {
            site.block == 0
                && site.ordinal == 1
                && matches!(site.effect, GuestCodeOperationEffect::Input { .. })
        })
        .ok_or_else(|| {
            String::from("unanchored earlier signed input effect")
        })?;
    checksum_true!(first.code_address < 40)?;
    checksum_equal!(
        first_checksum_element(&plan.function_entries)?.address,
        first_checksum_element(&plan.code_blocks)?.start
    )?;

    let arithmetic = plan.operation_sites.iter().find(|site| {
        site.block == 3 && site.ordinal == 0 && site.computation.is_some()
    });
    checksum_equal!(arithmetic.map(|site| site.start), Some(180))?;

    Ok(())
}

fn check_checksum_auto_placed_store_refusals(
    wire: &[u8],
    effects: [GuestCodeEffectAnchor; 6],
) -> Result<(), String> {
    let invalid = Err(GuestCodePlacementError::InvalidCodePlacement);
    let mut unknown = effects;
    unknown[0].effect_index = 3;
    checksum_equal!(
        plan_source_locked_cfg_with_operation_and_effect_anchors(
            GuestCodeSourcePlacement::new(wire, 256, 512),
            &[],
            &unknown,
        ),
        invalid,
        "a source read has exactly three effects",
    )?;
    unknown = effects;
    unknown[1].code_address = 39;
    checksum_equal!(
        plan_source_locked_cfg_with_operation_and_effect_anchors(
            GuestCodeSourcePlacement::new(wire, 256, 512),
            &[],
            &unknown,
        ),
        invalid,
        "signed store effects retain physical source order",
    )?;
    Ok(())
}

#[test]
fn original_checksum_auto_places_signed_stores_without_input_op_anchors()
-> Result<(), String> {
    let wire = source_locked_checksum_wire()
        .map_err(|error| format!("original C23 checksum: {error:?}"))?;
    let [first_low, first_high, second_low, second_high] =
        checksum_signed_word_anchors();
    let effects = [
        first_low,
        first_high,
        second_low,
        second_high,
        GuestCodeEffectAnchor {
            block: 3,
            code_address: 180,
            effect_index: 0,
            function: 0,
            ordinal: 0,
        },
        GuestCodeEffectAnchor {
            block: 3,
            code_address: 190,
            effect_index: 1,
            function: 0,
            ordinal: 0,
        },
    ];
    let plan = plan_source_locked_cfg_with_operation_and_effect_anchors(
        GuestCodeSourcePlacement::new(&wire, 256, 512),
        &[],
        &effects,
    )
    .map_err(|error| {
        format!(
            "{}: {error:?}",
            "typed stores alone should reserve earlier source read effects"
        )
    })?;
    check_checksum_auto_placed_stores(&plan, effects)?;
    check_checksum_auto_placed_store_refusals(&wire, effects)?;
    Ok(())
}

// A reached source phi pad may require real pointer-setup instructions after
// its final p/* memory copy and before its successor i. Pinning the transfer
// site must not force that setup interval into another source block or pad.
// All sites remain code reservations, never executable C23 guest claims.
fn check_checksum_phi_exit_geometry(
    placed: &GuestAddressedCfgPlan,
    positions: [u32; 8],
) -> Result<(), String> {
    let pad = placed
        .edge_pads
        .iter()
        .find(|pad| (pad.function, pad.predecessor, pad.successor) == (0, 5, 1))
        .ok_or_else(|| String::from("one original checksum backedge pad"))?;
    checksum_equal!((pad.start, pad.end_exclusive), (90, 171))?;
    let edge = placed
        .control_edges
        .iter()
        .find(|edge| {
            (edge.function, edge.predecessor, edge.successor) == (0, 5, 1)
        })
        .ok_or_else(|| String::from("source C23 backedge"))?;
    checksum_equal!(edge.pad_exit_address, Some(170))?;
    checksum_equal!(
        edge.snapshot_sites
            .iter()
            .chain(&edge.commit_sites)
            .map(|copy| copy.code_address)
            .collect::<Vec<_>>(),
        positions
    )?;
    checksum_equal!(placed.code_blocks.len(), 7)?;
    checksum_equal!(placed.edge_pads.len(), 4)?;

    Ok(())
}

fn check_checksum_legacy_compact_exit(
    wire: &[u8],
    copies: &[GuestCodePhiCopyAnchor],
) -> Result<(), String> {
    let compact =
        plan_source_locked_cfg_with_operation_effect_control_and_phi_anchors(
            GuestCodeSourcePlacement::new(wire, 256, 512),
            GuestCodeEffectProposals::new(&[], &[]),
            &[],
            copies,
        )
        .map_err(|error| {
            format!(
                "existing compact source-backedge API still works: {error:?}"
            )
        })?;
    checksum_equal!(
        compact
            .control_edges
            .iter()
            .find(|edge| {
                (edge.function, edge.predecessor, edge.successor) == (0, 5, 1)
            })
            .and_then(|edge| edge.pad_exit_address),
        Some(151)
    )?;
    Ok(())
}

fn check_checksum_phi_exit_refusals(
    wire: &[u8],
    exits: [GuestCodePhiExitAnchor; 1],
    bind: &impl Fn(
        &[GuestCodeOperationAnchor],
        &[GuestCodePhiExitAnchor],
    ) -> ChecksumCodeResult,
) -> Result<(), String> {
    let refusal = Err(GuestCodePlacementError::InvalidCodePlacement);
    for wrong in [
        GuestCodePhiExitAnchor {
            code_address: 150,
            ..exits[0]
        },
        GuestCodePhiExitAnchor {
            code_address: 149,
            ..exits[0]
        },
        GuestCodePhiExitAnchor {
            code_address: 256,
            ..exits[0]
        },
        GuestCodePhiExitAnchor {
            predecessor: 4,
            ..exits[0]
        },
        GuestCodePhiExitAnchor {
            kind: GuestCodeEdgeKind::WhenTrue,
            ..exits[0]
        },
        GuestCodePhiExitAnchor { successor: 2, ..exits[0] },
    ] {
        checksum_equal!(
            bind(&[], &[wrong]),
            refusal,
            "invalid exit: {wrong:?}"
        )?;
    }
    checksum_equal!(bind(&[], &[exits[0], exits[0]]), refusal)?;
    checksum_equal!(
        plan_source_locked_cfg_with_phi_exit_anchors(
            wire,
            256,
            512,
            &[],
            &[],
            &[],
            &[],
            &exits,
        ),
        refusal,
        "exit-only pad without all anchored copy sites must refuse",
    )?;
    let block = [GuestCodeOperationAnchor {
        block: 3,
        code_address: 180,
        function: 0,
        ordinal: 0,
    }];
    checksum_equal!(
        bind(&block, &[GuestCodePhiExitAnchor {
            code_address: 190,
            ..exits[0]
        }]),
        refusal,
        "guest setup may not overlap another source block"
    )?;
    Ok(())
}

#[test]
fn original_checksum_phi_exit_anchor_reserves_post_commit_guest_setup()
-> Result<(), String> {
    let wire = source_locked_checksum_wire()
        .map_err(|error| format!("original C23 EOF checksum: {error:?}"))?;
    let positions = [90, 97, 105, 114, 123, 131, 140, 150];
    let copies = checksum_phi_anchors(5, 1, &positions)?;
    let exits = [checksum_phi_exit_anchor(5, 170)];
    let bind = |operation: &[GuestCodeOperationAnchor],
                candidate: &[GuestCodePhiExitAnchor]| {
        plan_source_locked_cfg_with_phi_exit_anchors(
            &wire,
            256,
            512,
            operation,
            &[],
            &[],
            &copies,
            candidate,
        )
    };
    let placed = bind(&[], &exits).map_err(|error| {
        format!(
            "source-authenticated post-commit setup and exit fit: {error:?}"
        )
    })?;
    check_checksum_phi_exit_geometry(&placed, positions)?;
    check_checksum_legacy_compact_exit(&wire, &copies)?;
    check_checksum_phi_exit_refusals(&wire, exits, &bind)?;
    Ok(())
}

// Before a phi snapshot can physically execute p/*, its predecessor-owned pad
// may need guest pointer setup. The predecessor must land at the setup entry,
// not skip directly to the first copy. These are address obligations only.
fn check_checksum_phi_entry_geometry(
    plan: &GuestAddressedCfgPlan,
    positions: [u32; 8],
) -> Result<(), String> {
    let pad = plan
        .edge_pads
        .iter()
        .find(|pad| (pad.function, pad.predecessor, pad.successor) == (0, 5, 1))
        .ok_or_else(|| String::from("checked loop backedge pad"))?;
    checksum_equal!((pad.start, pad.end_exclusive), (80, 171))?;
    let edge = plan
        .control_edges
        .iter()
        .find(|edge| {
            (edge.function, edge.predecessor, edge.successor) == (0, 5, 1)
        })
        .ok_or_else(|| String::from("checked source control edge"))?;
    checksum_equal!(
        (edge.entry_address, edge.pad_exit_address),
        (80, Some(170))
    )?;
    checksum_equal!(
        edge.snapshot_sites
            .iter()
            .chain(&edge.commit_sites)
            .map(|copy| copy.code_address)
            .collect::<Vec<_>>(),
        positions,
    )?;
    checksum_equal!(plan.code_blocks.len(), 7)?;
    checksum_equal!(plan.edge_pads.len(), 4)?;
    Ok(())
}

fn check_checksum_phi_entry_only_geometry(
    entry_only: &GuestAddressedCfgPlan,
    positions: [u32; 8],
) -> Result<(), String> {
    let compact_pad = entry_only
        .edge_pads
        .iter()
        .find(|pad| (pad.function, pad.predecessor, pad.successor) == (0, 5, 1))
        .ok_or_else(|| {
            String::from("same source backedge without an exit override")
        })?;
    checksum_equal!((compact_pad.start, compact_pad.end_exclusive), (80, 152))?;
    let compact_edge = entry_only
        .control_edges
        .iter()
        .find(|edge| {
            (edge.function, edge.predecessor, edge.successor) == (0, 5, 1)
        })
        .ok_or_else(|| {
            String::from("same source control edge without an exit override")
        })?;
    checksum_equal!(
        (compact_edge.entry_address, compact_edge.pad_exit_address),
        (80, Some(151))
    )?;
    checksum_equal!(
        compact_edge
            .snapshot_sites
            .iter()
            .chain(&compact_edge.commit_sites)
            .map(|copy| copy.code_address)
            .collect::<Vec<_>>(),
        positions,
    )?;
    Ok(())
}

fn check_checksum_phi_boundary_compatibility(
    wire: &[u8],
    copies: &[GuestCodePhiCopyAnchor],
    boundary: (GuestCodePhiEntryAnchor, GuestCodePhiExitAnchor),
    bind: &impl Fn(
        &[GuestCodeOperationAnchor],
        &[GuestCodePhiCopyAnchor],
        &[GuestCodePhiEntryAnchor],
        &[GuestCodePhiExitAnchor],
    ) -> ChecksumCodeResult,
) -> Result<(), String> {
    let (entry, exit) = boundary;
    checksum_equal!(
        bind(&[], copies, &[], &[exit])
            .map_err(|error| format!(
                "old exit-only boundary remains supported: {error:?}"
            ))?
            .edge_pads,
        plan_source_locked_cfg_with_phi_exit_anchors(
            wire,
            256,
            512,
            &[],
            &[],
            &[],
            copies,
            &[exit],
        )
        .map_err(|error| format!(
            "legacy exit-only API remains supported: {error:?}"
        ))?
        .edge_pads,
    )?;
    checksum_equal!(
        bind(
            &[],
            copies,
            &[GuestCodePhiEntryAnchor {
                code_address: 90,
                ..entry
            }],
            &[exit]
        )
        .map(|candidate| candidate.edge_pads),
        plan_source_locked_cfg_with_phi_exit_anchors(
            wire,
            256,
            512,
            &[],
            &[],
            &[],
            copies,
            &[exit],
        )
        .map(|candidate| candidate.edge_pads),
        "an entry exactly at the first copy preserves old reservations",
    )?;
    Ok(())
}

fn check_checksum_phi_entry_refusals(
    copies: &[GuestCodePhiCopyAnchor],
    entry: GuestCodePhiEntryAnchor,
    exit: GuestCodePhiExitAnchor,
    bind: &impl Fn(
        &[GuestCodeOperationAnchor],
        &[GuestCodePhiCopyAnchor],
        &[GuestCodePhiEntryAnchor],
        &[GuestCodePhiExitAnchor],
    ) -> ChecksumCodeResult,
) -> Result<(), String> {
    let refusal = Err(GuestCodePlacementError::InvalidCodePlacement);
    for wrong in [
        GuestCodePhiEntryAnchor {
            code_address: 91,
            ..entry
        },
        GuestCodePhiEntryAnchor {
            code_address: 171,
            ..entry
        },
        GuestCodePhiEntryAnchor {
            code_address: 256,
            ..entry
        },
        GuestCodePhiEntryAnchor { predecessor: 4, ..entry },
        GuestCodePhiEntryAnchor {
            kind: GuestCodeEdgeKind::WhenFalse,
            ..entry
        },
        GuestCodePhiEntryAnchor { successor: 2, ..entry },
    ] {
        checksum_equal!(bind(&[], copies, &[wrong], &[exit]), refusal)?;
    }
    checksum_equal!(bind(&[], copies, &[entry, entry], &[exit]), refusal)?;
    checksum_equal!(bind(&[], &[], &[entry], &[exit]), refusal)?;
    let occupied = [GuestCodeOperationAnchor {
        block: 3,
        code_address: 83,
        function: 0,
        ordinal: 0,
    }];
    checksum_equal!(bind(&occupied, copies, &[entry], &[exit]), refusal)?;
    Ok(())
}

#[test]
fn original_checksum_phi_entry_anchor_reserves_pre_snapshot_guest_setup()
-> Result<(), String> {
    let wire = source_locked_checksum_wire()
        .map_err(|error| format!("original C23 EOF checksum: {error:?}"))?;
    let positions = [90, 97, 105, 114, 123, 131, 140, 150];
    let copies = checksum_phi_anchors(5, 1, &positions)?;
    let entry = checksum_phi_entry_anchor(5, 80);
    let exit = checksum_phi_exit_anchor(5, 170);
    let bind = |operations: &[GuestCodeOperationAnchor],
                candidate_copies: &[GuestCodePhiCopyAnchor],
                entries: &[GuestCodePhiEntryAnchor],
                exits: &[GuestCodePhiExitAnchor]| {
        plan_source_locked_cfg_with_phi_boundary_anchors(
            &wire,
            256,
            512,
            operations,
            &[],
            &[],
            candidate_copies,
            entries,
            exits,
        )
    };
    let plan = bind(&[], &copies, &[entry], &[exit]).map_err(|error| {
        format!(
            "the source-owned pad retains pointer setup at both ends: {error:?}"
        )
    })?;
    check_checksum_phi_entry_geometry(&plan, positions)?;
    let entry_only = bind(&[], &copies, &[entry], &[]).map_err(|error| {
        format!(
            "{}: {error:?}",
            "an explicit entry also permits the ordinary compact exit"
        )
    })?;
    check_checksum_phi_entry_only_geometry(&entry_only, positions)?;
    check_checksum_phi_boundary_compatibility(
        &wire,
        &copies,
        (entry, exit),
        &bind,
    )?;
    check_checksum_phi_entry_refusals(&copies, entry, exit, &bind)?;
    Ok(())
}

// Real Malbolge execution starts at C0. Sparse input/effect anchors alone
// must not silently move the canonical C function entry to a later cell.
// This remains a code reservation, never evidence of a reached C23 loop.
fn check_checksum_pinned_entry_geometry(
    plan: &GuestAddressedCfgPlan,
) -> Result<(), String> {
    checksum_equal!(
        first_checksum_element(&plan.function_entries)?.address,
        0
    )?;
    let first = &first_checksum_element(&plan.code_blocks)?;
    checksum_equal!((first.start, first.control_start), (0, 60))?;
    checksum_true!(plan.operation_effect_sites.iter().any(|effect| {
        (effect.block, effect.ordinal, effect.code_address) == (0, 0, 34)
    }))?;
    checksum_equal!(plan.operation_effect_sites
        .iter()
        .filter(|site| [37, 40, 42, 66, 69, 71].contains(&site.code_address))
        .count(), 6)?;
    checksum_equal!(plan.edge_pads.len(), 4)?;
    checksum_equal!(plan.control_edges.len(), 8)?;
    Ok(())
}

fn check_checksum_complete_entry_geometry(
    complete: &GuestAddressedCfgPlan,
    positions: [u32; 8],
) -> Result<(), String> {
    checksum_equal!(
        first_checksum_element(&complete.function_entries)?.address,
        0
    )?;
    let backedge = complete
        .control_edges
        .iter()
        .find(|edge| {
            (edge.function, edge.predecessor, edge.successor) == (0, 5, 1)
        })
        .ok_or_else(|| String::from("canonical checksum loop header"))?;
    checksum_equal!(
        (backedge.entry_address, backedge.pad_exit_address),
        (80, Some(170))
    )?;
    checksum_equal!(
        backedge
            .snapshot_sites
            .iter()
            .chain(&backedge.commit_sites)
            .map(|site| site.code_address)
            .collect::<Vec<_>>(),
        positions,
    )?;
    checksum_equal!(complete.edge_pads.len(), 4)?;
    checksum_equal!(complete.control_edges.len(), 8)?;
    let mut intervals = complete
        .code_blocks
        .iter()
        .map(|block| (block.start, block.end_exclusive))
        .chain(
            complete
                .edge_pads
                .iter()
                .map(|pad| (pad.start, pad.end_exclusive)),
        )
        .collect::<Vec<_>>();
    intervals.sort_unstable();
    checksum_true!(
        intervals
            .windows(2)
            .all(|pair| matches!(pair, [left, right] if left.1 <= right.0))
    )?;
    Ok(())
}

fn check_checksum_entry_and_backedge(
    wire: &[u8],
    proposals: ChecksumOperationAndEffectAnchors<'_>,
    controls: &[GuestCodeControlAnchor],
    entry: GuestCodeFunctionEntryAnchor,
) -> Result<(), String> {
    let (operations, effects) = proposals;
    // The C0 function entry also composes with an independently placed,
    // predecessor-owned loop backedge. No fake source branch is selected.
    let positions = [90, 97, 105, 114, 123, 131, 140, 150];
    let phi = checksum_phi_anchors(5, 1, &positions)?;
    let phi_entry = checksum_phi_entry_anchor(5, 80);
    let phi_exit = checksum_phi_exit_anchor(5, 170);
    let complete = plan_source_locked_cfg_with_function_entry_anchors(
        &GuestCodeFunctionEntryPlacement {
            canonical: wire,
            control_anchors: controls,
            effect_anchors: effects,
            frame_base: 512,
            function_entries: &[entry],
            operation_anchors: operations,
            phi_anchors: &phi,
            phi_entries: &[phi_entry],
            phi_exits: &[phi_exit],
            source_cells: 256,
        },
    )
    .map_err(|error| {
        format!(
            "{}: {error:?}",
            "entry, reads, stores and loop backedge fit disjoint code"
        )
    })?;
    check_checksum_complete_entry_geometry(&complete, positions)?;
    Ok(())
}

fn check_checksum_entry_refusals(
    entry: GuestCodeFunctionEntryAnchor,
    bind: &impl Fn(&[GuestCodeFunctionEntryAnchor]) -> ChecksumCodeResult,
) -> Result<(), String> {
    let rejected = Err(GuestCodePlacementError::InvalidCodePlacement);
    checksum_equal!(bind(&[entry, entry]), rejected)?;
    for bad in [
        GuestCodeFunctionEntryAnchor { block: 5, ..entry },
        GuestCodeFunctionEntryAnchor { function: 3, ..entry },
        GuestCodeFunctionEntryAnchor {
            code_address: 38,
            ..entry
        },
        GuestCodeFunctionEntryAnchor {
            code_address: 256,
            ..entry
        },
    ] {
        checksum_equal!(
            bind(&[bad]),
            rejected,
            "invalid function entry {bad:?}"
        )?;
    }
    let mut reversed = [entry, entry];
    reversed[1].function = 17;
    checksum_equal!(bind(&reversed), rejected)?;
    Ok(())
}

#[test]
fn original_checksum_can_pin_function_entry_before_sparse_input_setup()
-> Result<(), String> {
    let wire = source_locked_checksum_wire()
        .map_err(|error| format!("unchanged C23 checksum: {error:?}"))?;
    let operations =
        checksum_operation_anchors([(0, 0, 34), (0, 1, 37), (5, 2, 66)]);
    let effects = checksum_signed_word_anchors();
    let controls = checksum_control_anchors([(0, 60), (5, 75)]);
    let entry = GuestCodeFunctionEntryAnchor {
        block: 0,
        code_address: 0,
        function: 0,
    };
    let bind = |entries: &[GuestCodeFunctionEntryAnchor]| {
        plan_source_locked_cfg_with_function_entry_anchors(
            &GuestCodeFunctionEntryPlacement {
                canonical: &wire,
                control_anchors: &controls,
                effect_anchors: &effects,
                frame_base: 512,
                function_entries: entries,
                operation_anchors: &operations,
                phi_anchors: &[],
                phi_entries: &[],
                phi_exits: &[],
                source_cells: 256,
            },
        )
    };
    let unpinned =
        plan_source_locked_cfg_with_operation_effect_control_and_phi_anchors(
            GuestCodeSourcePlacement::new(&wire, 256, 512),
            GuestCodeEffectProposals::new(&operations, &effects),
            &controls,
            &[],
        )
        .map_err(|error| {
            format!(
                "existing sparse sites preserve their legacy start: {error:?}"
            )
        })?;
    checksum_different!(
        first_checksum_element(&unpinned.function_entries)?.address,
        0
    )?;

    let plan = bind(&[entry]).map_err(|error| {
        format!("real C0 source entry precedes C37 input: {error:?}")
    })?;
    check_checksum_pinned_entry_geometry(&plan)?;
    check_checksum_entry_and_backedge(
        &wire,
        (&operations, &effects),
        &controls,
        entry,
    )?;
    checksum_equal!(bind(&[]), Ok(unpinned))?;
    check_checksum_entry_refusals(entry, &bind)?;
    Ok(())
}

// The real source-loaded adjacent-zero N15 primitive writes its high C32
// word at C14, then revisits and writes the low word at C17. These two
// constant stores have no intervening C-visible effect and may be scheduled
// in physical order, unlike signed getchar or a computed C32 result.
// This reserves addresses only: the 62-cell primitive is not a linked
// seven-block checksum and cannot be published as one.
fn check_checksum_reverse_zero_geometry(
    plan: &GuestAddressedCfgPlan,
) -> Result<(), String> {
    let written = plan
        .operation_effect_sites
        .iter()
        .filter(|site| (site.block, site.ordinal) == (0, 0))
        .map(|site| (site.code_address, site.effect))
        .collect::<Vec<_>>();
    let [
        (
            14,
            GuestCodeOperationEffect::Store {
                destination: first,
                literal: Some(0),
            },
        ),
        (
            17,
            GuestCodeOperationEffect::Store {
                destination: second,
                literal: Some(0),
            },
        ),
    ] = written.as_slice()
    else {
        return Err(format!("literal writes: {written:?}"));
    };
    checksum_equal!(
        *first,
        second.saturating_add(1),
        "the high word must write first"
    )?;
    checksum_equal!(first_checksum_element(&plan.code_blocks)?.start, 0)?;
    checksum_equal!(first_checksum_element(&plan.operation_sites)?.start, 14)?;
    checksum_equal!(
        first_checksum_element(&plan.operation_sites)?.end_exclusive,
        18
    )?;
    checksum_equal!(plan.edge_pads.len(), 4)?;
    Ok(())
}

fn check_checksum_reverse_nonzero_geometry(
    zero_low: GuestCodeEffectAnchor,
    zero_high: GuestCodeEffectAnchor,
    bind: &impl Fn(&[GuestCodeEffectAnchor]) -> ChecksumCodeResult,
) -> Result<(), String> {
    // A second independent source literal has *different* high/low word
    // values. Preserve its source identity rather than comparing only two
    // coincidentally equal zero words from the first initializer.
    let three_low = GuestCodeEffectAnchor {
        block: 0,
        code_address: 72,
        effect_index: 0,
        function: 0,
        ordinal: 5,
    };
    let three_high = GuestCodeEffectAnchor {
        code_address: 69,
        effect_index: 1,
        ..three_low
    };
    let double = bind(&[three_high, zero_low, three_low, zero_high]).map_err(
        |error| {
            format!(
                "{}: {error:?}",
                "source literal three keeps its distinct high and low cells"
            )
        },
    )?;
    let other_words = double
        .operation_effect_sites
        .iter()
        .filter(|site| (site.block, site.ordinal) == (0, 5))
        .map(|site| (site.code_address, site.effect))
        .collect::<Vec<_>>();
    checksum_true!(matches!(other_words.as_slice(), [
        (69, GuestCodeOperationEffect::Store {
            destination: 523,
            literal: Some(0)
        }),
        (72, GuestCodeOperationEffect::Store {
            destination: 522,
            literal: Some(3)
        }),
    ]))?;
    checksum_equal!(first_checksum_element(&double.code_blocks)?.start, 0)?;
    checksum_equal!(double.edge_pads.len(), 4)?;
    Ok(())
}

fn check_checksum_signed_reorder_refusals(
    zero_low: GuestCodeEffectAnchor,
    zero_high: GuestCodeEffectAnchor,
    bind: &impl Fn(&[GuestCodeEffectAnchor]) -> ChecksumCodeResult,
) -> Result<(), String> {
    let refuses = Err(GuestCodePlacementError::InvalidCodePlacement);
    let signed_low = GuestCodeEffectAnchor {
        block: 0,
        code_address: 25,
        effect_index: 1,
        function: 0,
        ordinal: 1,
    };
    let signed_high = GuestCodeEffectAnchor {
        code_address: 22,
        effect_index: 2,
        ..signed_low
    };
    checksum_equal!(
        bind(&[zero_low, zero_high, signed_low, signed_high]),
        refuses,
        "signed getchar cannot borrow a literal's reorder rule",
    )?;
    checksum_equal!(
        bind(&[zero_low, GuestCodeEffectAnchor {
            effect_index: 2,
            ..zero_high
        }]),
        refuses,
        "only source-defined literal word effects may be reordered",
    )?;
    Ok(())
}

fn check_checksum_reverse_operation_anchor(
    wire: &[u8],
    entry: GuestCodeFunctionEntryAnchor,
    words: [GuestCodeEffectAnchor; 2],
    plan: GuestAddressedCfgPlan,
) -> Result<(), String> {
    // Index-zero operation anchors identify the first *physical* effect,
    // even when its canonical source index is the high literal word.
    let physical_first = GuestCodeOperationAnchor {
        block: 0,
        code_address: 14,
        function: 0,
        ordinal: 0,
    };
    let with_operation = plan_source_locked_cfg_with_function_entry_anchors(
        &GuestCodeFunctionEntryPlacement {
            canonical: wire,
            control_anchors: &[],
            effect_anchors: &words,
            frame_base: 512,
            function_entries: &[entry],
            operation_anchors: &[physical_first],
            phi_anchors: &[],
            phi_entries: &[],
            phi_exits: &[],
            source_cells: 256,
        },
    );
    checksum_equal!(with_operation, Ok(plan))?;
    let refuses = Err(GuestCodePlacementError::InvalidCodePlacement);
    checksum_equal!(
        plan_source_locked_cfg_with_function_entry_anchors(
            &GuestCodeFunctionEntryPlacement {
                canonical: wire,
                control_anchors: &[],
                effect_anchors: &words,
                frame_base: 512,
                function_entries: &[entry],
                operation_anchors: &[GuestCodeOperationAnchor {
                    code_address: 17,
                    ..physical_first
                }],
                phi_anchors: &[],
                phi_entries: &[],
                phi_exits: &[],
                source_cells: 256,
            },
        ),
        refuses,
        "physical operation anchor cannot point past the first literal store",
    )?;
    Ok(())
}

#[test]
fn source_checksum_initial_zero_can_reserve_reverse_physical_word_writes()
-> Result<(), String> {
    let wire = source_locked_checksum_wire()
        .map_err(|error| format!("original C23 checksum: {error:?}"))?;
    let zero_low = GuestCodeEffectAnchor {
        block: 0,
        code_address: 17,
        effect_index: 0,
        function: 0,
        ordinal: 0,
    };
    let zero_high = GuestCodeEffectAnchor {
        code_address: 14,
        effect_index: 1,
        ..zero_low
    };
    let entry = GuestCodeFunctionEntryAnchor {
        block: 0,
        code_address: 0,
        function: 0,
    };
    let bind = |effects: &[GuestCodeEffectAnchor]| {
        plan_source_locked_cfg_with_function_entry_anchors(
            &GuestCodeFunctionEntryPlacement {
                canonical: &wire,
                control_anchors: &[],
                effect_anchors: effects,
                frame_base: 512,
                function_entries: &[entry],
                operation_anchors: &[],
                phi_anchors: &[],
                phi_entries: &[],
                phi_exits: &[],
                source_cells: 256,
            },
        )
    };
    let plan = bind(&[zero_low, zero_high]).map_err(|error| {
        format!(
            "{}: {error:?}",
            "independent literal C32 stores can write high before low"
        )
    })?;
    check_checksum_reverse_zero_geometry(&plan)?;
    check_checksum_reverse_nonzero_geometry(zero_low, zero_high, &bind)?;
    check_checksum_reverse_operation_anchor(
        &wire,
        entry,
        [zero_low, zero_high],
        plan,
    )?;
    checksum_equal!(
        bind(&[zero_low, zero_low]),
        Err(GuestCodePlacementError::InvalidCodePlacement)
    )?;
    check_checksum_signed_reorder_refusals(zero_low, zero_high, &bind)?;
    Ok(())
}
