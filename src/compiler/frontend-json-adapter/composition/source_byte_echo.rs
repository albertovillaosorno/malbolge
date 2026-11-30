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
//   - Source-authenticated straight-line C input-to-output lowering.
// - Must-Not:
//   - Fold runtime input, claim EOF behavior or accept hidden C effects.
// - Allows:
//   - Inputs: exact pinned Clang call ancestry and source locations.
//   - Outputs: validated typed SSA byte input/output effect pairs.
//   - Side effects: none.
// - Split-When:
//   - General source-C guest runtime I/O replaces this bounded grammar.
// - Merge-When:
//   - Source control-flow lowering proves the same call composition.
// - Summary:
//   - Retains live successful guest input instead of host-time projection.
// - Description:
//   - Authenticates pinned Clang and C byte-input/output expressions.
// - Usage:
//   - Invoked by the normalized JSON-to-typed projection gate.
// - Defaults:
//   - Rejects unrecognized source effects and stale C byte values.

//! Closed dynamic-byte input provenance from normalized source C to typed IR.

#[cfg(test)]
#[path = "../../../../tests/compiler/comma_value_flow.rs"]
mod comma_value_flow_tests;

#[cfg(test)]
#[path = "../../../../tests/compiler/discarded_getchar.rs"]
mod discarded_getchar_tests;

#[cfg(test)]
#[path = "../../../../tests/compiler/guarded_byte_fixture.rs"]
mod guarded_byte_fixture;

#[cfg(test)]
#[path = "../../../../tests/compiler/guarded_byte_output.rs"]
mod guarded_byte_output_tests;

#[cfg(test)]
#[path = "../../../../tests/compiler/nested_guarded_byte_output.rs"]
mod nested_guarded_byte_output_tests;

#[cfg(test)]
#[path = "../../../../tests/compiler/unbraced_guarded_byte_output.rs"]
mod unbraced_guarded_byte_output_tests;

#[cfg(test)]
#[path = "../../../../tests/compiler/else_if_guarded_byte_output.rs"]
mod else_if_guarded_byte_output_tests;

#[cfg(test)]
#[path = "../../../../tests/compiler/multiple_guarded_byte_output.rs"]
mod multiple_guarded_byte_output_tests;

#[cfg(test)]
#[path = "../../../../tests/compiler/narrowed_byte_output.rs"]
mod narrowed_byte_output_tests;

#[cfg(test)]
#[path = "../../../../tests/compiler/switch_guarded_byte_output.rs"]
mod switch_guarded_byte_output_tests;

#[cfg(test)]
#[path = "../../../../tests/compiler/unsigned_input_loop.rs"]
mod unsigned_input_loop_tests;

#[cfg(test)]
#[path = "../../../../tests/compiler/predicate_fixture.rs"]
mod predicate_fixture;

#[cfg(test)]
#[path = "../../../../tests/compiler/lazy_byte_predicate.rs"]
mod lazy_byte_predicate_tests;

#[cfg(test)]
#[path = "../../../../tests/compiler/induction_lazy_predicate.rs"]
mod induction_lazy_predicate_tests;

use std::array::from_fn;
use std::collections::{HashMap, HashSet};
use std::iter::{once, successors};
use std::mem::take;

use super::signed_input_literal::SavedSignedLocalEffect;
use super::typed::{
    BasicBlock, BasicBlockSpec, FrontendArtifact, FrontendArtifactSpec,
    FrontendFallthroughVoidFunctionSpec, FrontendReturnVoidFunction, Function,
    FunctionSpec, Instruction, LocatedInstruction, Module, ModuleSpec, TypeDef,
    TypeEntry, TypeId, ValueId,
};
use super::{
    Artifact, FrontendGuestMode, FrontendJsonError, Node, canonical_bytes,
    canonical_module, lower_frontend_artifact, source_digest,
    source_integer_token_value, span, typed_span,
};

const MAX_ECHO_CALLS: usize = 128;
const CALL_NODE_COUNT: usize = 6;
const MAX_SOURCE_OUTPUTS: usize = 256;
const MAX_BYTE_IDENTITY_DEPTH: usize = 12;
const MAX_BYTE_IDENTITY_LENGTH: usize = 160;
const MAX_NESTED_LOCAL_DEPTH: usize = 16;
const MAX_SIGNED_CLUSTERS: usize = 8;
const MAX_STATIC_IF_DEPTH: usize = 4;
const MAX_STATIC_FOR_DEPTH: usize = 3;
const MAX_STATIC_PREDICATE_DEPTH: usize = 8;
const MAX_STATIC_PREDICATE_NODES: usize = 31;

/// The exact source-local input initializer, with no intervening effects.
#[derive(Clone)]
struct LocalDeclaration<'node> {
    declaration_end: u32,
    input: &'node Node,
    line: u32,
    name: &'node str,
    variable_reference: String,
}

type SignedDirectChain<'node> = (usize, &'node Node, Vec<&'node Node>);
type SignedEchoStart<'node> = (SignedLocalEcho<'node>, &'node [Node]);
type SignedLocalCluster<'node> = (&'node Node, Vec<&'node Node>);
type SavedSignedOutput<'node> = (u8, usize, Vec<&'node Node>);

struct SavedSignedLocals<'node> {
    effects: Vec<SavedSignedLocalEffect<'node>>,
    leading: usize,
    between: usize,
    locals: Vec<LocalDeclaration<'node>>,
    outputs: usize,
    retained: bool,
    used: HashSet<u8>,
}

impl<'node> SavedSignedLocals<'node> {
    fn finish(self) -> Option<Vec<SavedSignedLocalEffect<'node>>> {
        (self.retained && self.locals.len() == self.used.len())
            .then_some(self.effects)
    }

    fn output(&mut self, index: u8, calls: Vec<&'node Node>) -> Option<()> {
        self.outputs = self.outputs.checked_add(calls.len())?;
        if self.outputs > 16
            || (self.locals.len() == 1
                && (self.outputs > 3 || self.between != 0))
        {
            return None;
        }
        self.retained |=
            usize::from(index).saturating_add(1) < self.locals.len();
        let _: bool = self.used.insert(index);
        self.effects.extend(
            calls
                .into_iter()
                .rev()
                .map(|call| SavedSignedLocalEffect::Output(index, call)),
        );
        Some(())
    }

    fn discard(&mut self, call: &'node Node) -> Option<()> {
        match self.locals.len() {
            0 if self.leading < 10 => self.leading += 1,
            1 if self.between < 6 => self.between += 1,
            _ => return None,
        }
        self.effects.push(SavedSignedLocalEffect::Discard(call));
        Some(())
    }

    fn read(&mut self, local: LocalDeclaration<'node>) -> Option<()> {
        if self.locals.len() >= MAX_SIGNED_CLUSTERS
            || self.locals.iter().any(|prior| prior.name == local.name)
        {
            return None;
        }
        self.effects.push(SavedSignedLocalEffect::Read(local.input));
        self.locals.push(local);
        Some(())
    }
}

// A local binding records its exact input node even after another local is
// rebound. A completed first cluster may never become live again.
struct SignedLocalEcho<'node> {
    bindings: Vec<LocalDeclaration<'node>>,
    clusters: Vec<SignedLocalCluster<'node>>,
    discards: [Vec<&'node Node>; MAX_SIGNED_CLUSTERS + 1],
    outputs: Vec<&'node Node>,
    previous: u32,
    read: &'node Node,
}

impl<'node> SignedLocalEcho<'node> {
    // Earlier input effects become discarded only when no output has used
    // them. A completed first output cluster may instead select the separate
    // two-read layout. Stale aliases keep their original input identity.
    fn advance_read(&mut self, read: &'node Node, end: u32) -> Option<()> {
        self.complete_read()?;
        self.read = read;
        self.previous = end;
        Some(())
    }

    fn alias(
        &mut self,
        body: &Node,
        nodes: &'node [Node],
        source: &[u8],
    ) -> Option<usize> {
        if self.bindings.len() >= MAX_NESTED_LOCAL_DEPTH {
            return None;
        }
        let declaration = nodes.get(..4)?;
        let alias = self.bindings.iter().find_map(|binding| {
            prove_local_alias(
                declaration,
                (body, self.previous, body.id),
                binding,
                source,
            )
        })?;
        if self
            .bindings
            .iter()
            .any(|binding| binding.name == alias.name)
        {
            return None;
        }
        self.previous = alias.declaration_end;
        self.bindings.push(alias);
        Some(declaration.len())
    }

    // Do not decide whether a dead read follows the final cluster or sits
    // between two clusters until a later output actually uses a new input.
    fn complete_read(&mut self) -> Option<()> {
        if self.outputs.is_empty() {
            let index = self.clusters.len();
            let discarded = self.discards.get_mut(index)?;
            let limit = if index == 0 {
                10
            } else {
                16
            };
            if discarded.len() >= limit {
                return None;
            }
            discarded.push(self.read);
        } else {
            if self.clusters.len() >= MAX_SIGNED_CLUSTERS {
                return None;
            }
            self.clusters.push((self.read, take(&mut self.outputs)));
        }
        Some(())
    }

    fn consume(
        &mut self,
        body: &Node,
        nodes: &'node [Node],
        source: &[u8],
    ) -> Option<usize> {
        let first = nodes.first()?;
        match first.kind.as_str() {
            "call-expression"
                if first.reference.as_deref() == Some("external:getchar") =>
            {
                self.discard(body, nodes, source)
            },
            "declaration-statement" => self.declare(body, nodes, source),
            "binary-expression" => self.reassign(body, nodes, source),
            _ => self.output(body, nodes, source),
        }
    }

    fn copy_assignment(
        &mut self,
        body: &Node,
        nodes: &'node [Node],
        source: &[u8],
    ) -> Option<usize> {
        let assignment = nodes.get(..4)?;
        let (destination_index, read) =
            self.bindings.iter().enumerate().find_map(
                |(index, destination)| {
                    self.bindings.iter().find_map(|origin| {
                        prove_local_copy_assignment(
                            assignment,
                            (body, self.previous, body.id),
                            (destination, origin),
                            source,
                        )?;
                        Some((index, origin.input))
                    })
                },
            )?;
        self.bindings.get_mut(destination_index)?.input = read;
        self.previous = assignment.first()?.span.end.byte;
        Some(assignment.len())
    }

    fn declare(
        &mut self,
        body: &Node,
        nodes: &'node [Node],
        source: &[u8],
    ) -> Option<usize> {
        if let Some(local) = nodes.get(..5).and_then(|declaration| {
            prove_signed_read_local(declaration, body, self.previous, source)
        }) {
            if self.bindings.len() >= MAX_NESTED_LOCAL_DEPTH
                || self
                    .bindings
                    .iter()
                    .any(|binding| binding.name == local.name)
            {
                return None;
            }
            self.advance_read(local.input, local.declaration_end)?;
            self.bindings.push(local);
            return Some(5);
        }
        self.alias(body, nodes, source)
    }

    fn discard(
        &mut self,
        body: &Node,
        nodes: &'node [Node],
        source: &[u8],
    ) -> Option<usize> {
        let head = nodes.first_chunk::<3>()?;
        let call = prove_signed_discard(body, head, source, self.previous)?;
        // There is no local binding for this read. A subsequent bound read
        // can replace it, but an output of any earlier binding must refuse.
        self.advance_read(call, call.span.end.byte)?;
        Some(head.len())
    }

    fn finish(mut self) -> Option<SignedLocalEchoEffects<'node>> {
        self.complete_read()?;
        let count = self.clusters.len();
        let (_, outputs) = self.clusters.first()?;
        let discards = self
            .discards
            .into_iter()
            .take(count.checked_add(1)?)
            .collect::<Vec<_>>();
        let total = discards
            .iter()
            .try_fold(0usize, |sum, reads| sum.checked_add(reads.len()))?;
        let limit = if count == 1 {
            total.checked_add(outputs.len())?
        } else {
            let between = discards.get(1..count)?;
            if outputs.len() > 3 || between.iter().any(|reads| reads.len() > 6)
            {
                return None;
            }
            total
        };
        if limit > 16 {
            return None;
        }
        Some(SignedLocalEchoEffects {
            clusters: self.clusters,
            discards,
        })
    }

    fn new(
        read: &'node Node,
        previous: u32,
        leading: Vec<&'node Node>,
    ) -> Self {
        let mut discards = from_fn(|_| Vec::new());
        discards[0] = leading;
        Self {
            bindings: Vec::new(),
            clusters: Vec::new(),
            discards,
            outputs: Vec::new(),
            previous,
            read,
        }
    }

    fn output(
        &mut self,
        body: &Node,
        nodes: &'node [Node],
        source: &[u8],
    ) -> Option<usize> {
        let first = nodes.first()?;
        if let Some((width, read, calls)) =
            prove_signed_direct_chain(body, nodes, source, self.previous)
        {
            self.advance_read(read, first.span.end.byte)?;
            self.outputs.extend(calls.into_iter().rev());
            return Some(width);
        }
        let scope = (body, self.previous, first.id, body.id);
        let (width, calls) = self.bindings.iter().find_map(|binding| {
            if binding.input.id != self.read.id {
                return None;
            }
            if let Some(call) = nodes
                .get(..5)
                .and_then(|prefix| prove_local_output(prefix, scope, binding))
            {
                return Some((5, vec![call]));
            }
            prove_nested_local_output(nodes, scope, binding).or_else(|| {
                prove_signed_cast_output_chain(nodes, scope, binding, source)
            })
        })?;
        if self.outputs.len().checked_add(calls.len())? > 16 {
            return None;
        }
        self.previous = first.span.end.byte;
        // Clang visits outer calls first; C evaluates the inner call first.
        self.outputs.extend(calls.into_iter().rev());
        Some(width)
    }

    fn reassign(
        &mut self,
        body: &Node,
        nodes: &'node [Node],
        source: &[u8],
    ) -> Option<usize> {
        if let Some(assignment) = nodes.get(..5)
            && let Some((binding, read)) =
                self.bindings.iter_mut().find_map(|binding| {
                    let read = prove_local_input_reassignment(
                        assignment,
                        (body, self.previous, body.id),
                        binding,
                        (source, b';'),
                    )?;
                    Some((binding, read))
                })
        {
            binding.input = read;
            self.advance_read(read, assignment.first()?.span.end.byte)?;
            return Some(assignment.len());
        }
        self.copy_assignment(body, nodes, source)
    }
}

struct SignedLocalDiscardProof<'node> {
    calls: Vec<&'node Node>,
    previous: u32,
    remaining: &'node [Node],
}

struct SignedLocalEchoEffects<'node> {
    clusters: Vec<SignedLocalCluster<'node>>,
    discards: Vec<Vec<&'node Node>>,
}

// Fresh input and resident reuse have different guest effects. A resident
// use must never carry a spurious read site, even for a local assignment.
enum CommaValue<'node> {
    Read(&'node Node),
    ReadAndRebind(&'node Node),
    Resident,
    ResidentAndRebind,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StaticLoopExit {
    Break,
    Continue,
    Return,
}

// The source extent is distinct from the input when an operand reuses a
// live guest byte. Outputs are in outer-to-inner Clang preorder.
struct CommaEffect<'node> {
    extent: &'node Node,
    outputs: Vec<&'node Node>,
    value: CommaValue<'node>,
}

struct CommaEmission {
    read_new_input: bool,
    retains_local: bool,
    selected: ValueId,
}

// All coordinates are relative to the same authenticated comma subtree.
struct CommaOperand<'node, 'scope> {
    body: &'scope Node,
    expected_id: u32,
    last: bool,
    local: Option<&'scope LocalDeclaration<'node>>,
    local_is_live: bool,
    nodes: &'node [Node],
    parent: u32,
    previous: u32,
    source: Option<&'scope [u8]>,
}

// A constant arm can contain several ordered, independently authenticated
// byte effects. A successful read invalidates any preceding guest-local alias.
#[derive(Clone, Copy)]
struct StaticCounter<'name> {
    name: &'name str,
    reference: &'name str,
    unsigned: bool,
    value: i32,
}

#[derive(Clone, Copy)]
struct StaticInduction<'name> {
    name: &'name str,
    // Source-proven enclosing scopes, nearest first, never guest stdin.
    outer: Option<StaticCounter<'name>>,
    outermost: Option<StaticCounter<'name>>,
    reference: &'name str,
    source: Option<&'name [u8]>,
    unsigned: bool,
    value: i32,
}

#[derive(Clone)]
struct StaticIfEffect<'node> {
    // A proven assignment targets this source C local. A call or a scoped
    // declaration has no outer-scope identity after the enclosing branch.
    assigned_local: Option<String>,
    input: Option<&'node Node>,
    // Return propagates to the function; break/continue stop at the inner
    // loop.
    loop_exit: Option<StaticLoopExit>,
    // Outer-to-inner Clang preorder; reverse to emit successful call returns.
    outputs: Vec<&'node Node>,
}

struct StaticEffectEmission<'state, 'node> {
    equivalent_locals: &'state mut Vec<LocalDeclaration<'node>>,
    inputs: &'state mut usize,
    instructions: &'state mut Vec<LocatedInstruction>,
    latest_local: &'state mut Option<(LocalDeclaration<'node>, ValueId)>,
    outputs: &'state mut usize,
    requires_latest: &'state mut bool,
    terminated: &'state mut bool,
}

struct StaticIfArm<'node> {
    begin: u32,
    begin_column: u32,
    begin_line: u32,
    braced: bool,
    effects: Vec<StaticIfEffect<'node>>,
    end: u32,
    end_column: u32,
    end_line: u32,
    width: usize,
}

// Progress belongs to one authenticated compound arm. Source aliases
// share only the resident byte; a new guest input invalidates old aliases.
struct StaticArmProgress<'node> {
    cursor: usize,
    declared_local: Option<LocalDeclaration<'node>>,
    effect_end: u32,
    effects: Vec<StaticIfEffect<'node>>,
    equivalent_locals: Vec<LocalDeclaration<'node>>,
    expected_line: u32,
    local_is_live: bool,
    outer_aliases_live: bool,
    previous_includes_terminator: bool,
    statement_count: usize,
}

// The induction value is statically proven for a canonical finite C loop.
// Only the loop body effects are repeated: guest input and output still run
// at execution time, with no host-side byte computation or replay.
struct StaticForProof<'node> {
    effects: Vec<StaticIfEffect<'node>>,
    end: u32,
    width: usize,
}

// Exact Clang preorder, before the optional stride children and body.
struct StaticForNodes<'node> {
    bound: &'node Node,
    condition: &'node Node,
    declaration: &'node Node,
    increment: &'node Node,
    increment_variable: &'node Node,
    initial: &'node Node,
    loop_node: &'node Node,
    read_cast: &'node Node,
    read_variable: &'node Node,
    rest: &'node [Node],
    variable: &'node Node,
}

struct StaticForCounter<'node> {
    condition_column: u32,
    condition_start: u32,
    counter_type: &'static str,
    declaration_end: u32,
    declaration_start: u32,
    initial_start: u32,
    name: &'node str,
    name_width: u32,
    reference: String,
    unsigned: bool,
    variable_end: u32,
}

struct StaticForComparison {
    ascending: bool,
    bound_start: u32,
    inclusive: bool,
    inequality: bool,
    operator_width: u32,
}

struct StaticForStep<'node> {
    arm_start: u32,
    assigned: bool,
    compound: bool,
    end: u32,
    leaf: Option<&'node Node>,
    length: u32,
    start: u32,
}

struct StaticForHeader<'node> {
    arm_id_offset: u32,
    arm_nodes: &'node [Node],
    comparison: StaticForComparison,
    counter: StaticForCounter<'node>,
    initial_value: i32,
    iterations: usize,
    nodes: StaticForNodes<'node>,
    step: StaticForStep<'node>,
    stride: i32,
}

struct StaticIfProof<'node> {
    effects: Vec<StaticIfEffect<'node>>,
    end: u32,
    selected: bool,
    width: usize,
}

struct SwitchCaseHeader<'node> {
    call_index: usize,
    label: &'node Node,
    literal: &'node Node,
    scope: &'node Node,
    token: String,
    value: i32,
}

struct SwitchArm<'node> {
    call: &'node Node,
    jump: &'node Node,
    label: &'node Node,
    next_index: usize,
}

#[derive(Clone, Copy)]
struct SwitchArmLocation<'node> {
    call_index: usize,
    label: &'node Node,
    scope: &'node Node,
    switch: &'node Node,
}

#[derive(Clone, Copy)]
struct SwitchArmOffsets {
    call: usize,
    jump: usize,
    label: usize,
}

// The statement root must agree with all four physical/Clang coordinates.
#[derive(Clone, Copy)]
struct StatementLocation<'scope> {
    body: &'scope Node,
    expected_id: u32,
    parent: u32,
    previous: u32,
}

// Only source-authenticated resident aliases and induction scopes may
// cross a nested statement boundary.
#[derive(Clone, Copy)]
struct StaticBindings<'scope, 'node> {
    induction: Option<&'scope StaticInduction<'scope>>,
    local: Option<&'scope LocalDeclaration<'node>>,
    outer_aliases: &'scope [LocalDeclaration<'node>],
    source: Option<&'scope [u8]>,
}

#[derive(Clone, Copy)]
struct StatementTraversal {
    allow_new_local: bool,
    depth: usize,
    for_depth: usize,
}

#[derive(Clone, Copy)]
struct StaticIfSelection<'scope> {
    active_domain: Option<&'scope [bool; 256]>,
    traversal: StatementTraversal,
}

#[derive(Clone, Copy)]
struct StaticArmSelection<'scope> {
    active_domain: Option<&'scope [bool; 256]>,
    allow_unreachable_pure: bool,
    conditional_column: u32,
    traversal: StatementTraversal,
}

// A recursive C predicate is bound to both its Clang ancestry and exact
// source coordinates. No interpreter reads source bytes or guest input.
#[derive(Clone, Copy)]
struct StaticValueLocation {
    column: u32,
    depth: usize,
    id: u32,
    line: u32,
    parent: u32,
    start: u32,
}

#[derive(Clone, Copy)]
struct EchoStatement<'scope, 'node> {
    body: &'node Node,
    first: &'node Node,
    rest: &'node [Node],
    source: Option<&'scope [u8]>,
}

// A new input invalidates all C names sharing the former accumulator.
struct EchoState<'node> {
    consumed: usize,
    declared_locals: Vec<LocalDeclaration<'node>>,
    equivalent_locals: Vec<LocalDeclaration<'node>>,
    inputs: usize,
    instructions: Vec<LocatedInstruction>,
    latest_local: Option<(LocalDeclaration<'node>, ValueId)>,
    local_names: HashSet<&'node str>,
    next_id: u32,
    outputs: usize,
    previous: u32,
    requires_latest: bool,
    terminated: bool,
}

#[derive(Clone, Copy)]
struct IfBranchContext<'scope> {
    alignment_column: u32,
    condition_true: Option<bool>,
    conditional: &'scope Node,
    else_domain: Option<&'scope ByteTruthDomain>,
    location: StatementLocation<'scope>,
    traversal: StatementTraversal,
    width: usize,
}

// Exact signed C values for every successful resident guest byte, 0..=255.
// Keeping values rather than truthiness is essential for integer XOR/AND:
// distinct nonzero masks may cancel or have no bits in common.
// None marks undefined arithmetic for one candidate byte; lazy C operators
// may discard it, but an observed None always refuses final admission.
// Heap storage keeps recursive source proofs below the bounded C compiler's
// stack-frame budget, even when nested conditional subtrees overlap.
type BytePredicateArray = [Option<i32>; 256];
type ByteTruthDomain = [bool; 256];
type BytePredicateValues = Box<BytePredicateArray>;
type ByteDomainPartition = (ByteTruthDomain, ByteTruthDomain);
type ByteIdentityProof<'node> =
    (usize, String, Option<&'node Node>, Vec<&'node Node>);
type IdentityOutputProof<'node> =
    (usize, &'node Node, Option<&'node Node>, Vec<&'node Node>);
type IfPredicateProof = (usize, Option<bool>, Option<BytePredicateValues>);
type TotalByteIfProof = (usize, Option<bool>, BytePredicateValues);
type CommaEffectsProof<'node> = (usize, Vec<CommaEffect<'node>>, u32);
type CommaOutputProof<'node> = (usize, Vec<CommaEffect<'node>>, &'node Node);
type InductionComparison = fn(i64, i64) -> bool;
type InductionArithmeticProof = (usize, i64, u32);
type InductionArithmeticShape = (usize, Option<i64>, u32);
type InductionArmProof = (usize, Option<bool>, u32);
type InductionPredicateProof = (usize, bool, u32);
type NodeIndex<'node> = HashMap<u32, &'node Node>;
type NestedAssignmentExtent = ((u32, u32, u32), u32);
type FollowingOutputNodes<'node> = ([&'node Node; 2], (u32, u32, u32));
type OutputCallProof<'node> = (usize, Vec<&'node Node>);
type PureTernaryArmProof = (usize, String, String);
type ForCounterPrefix = (bool, &'static str, &'static [u8]);
type ForStepLeaf<'node> = (Option<&'node Node>, u32);
type ForStrideProof<'node> = (&'node [Node], u32, i32);
type ForStrideContext<'source> = (u32, bool, Option<&'source [u8]>);
type ForSourceContext<'source> = (u32, Option<&'source [u8]>);
type ForStepSourceContext<'source> = (bool, i32, Option<&'source [u8]>);
type StaticBinaryRhsProof = (usize, usize, i32);
type StaticExpressionProof = (usize, i32, u32);
type SignedBindings<'node> = HashSet<(u32, &'node str)>;
type LocalOutputProof<'node> =
    (LocalDeclaration<'node>, usize, Vec<&'node Node>);
type LocalCommaProof<'node> =
    (LocalDeclaration<'node>, usize, Vec<CommaEffect<'node>>);
type WrappedInputProof<'node> = (
    LocalDeclaration<'node>,
    usize,
    &'node Node,
    Vec<&'node Node>,
);
type InputOutputProof<'node> = (usize, &'node Node, Vec<&'node Node>);
type ByteZeroGuardProof = (usize, String, bool);
type StaticAliasSet<'scope, 'node> = (
    Option<&'scope LocalDeclaration<'node>>,
    &'scope [LocalDeclaration<'node>],
);
type StaticEffectValue<'node> = (Option<&'node Node>, Vec<&'node Node>);
type StaticEffectsProof<'node> = (usize, Vec<StaticIfEffect<'node>>, u32);
type TotalByteGuardProof = (usize, String, BytePredicateValues);

struct TotalByteScope<'proof, 'node> {
    body: &'proof Node,
    local: Option<&'proof LocalDeclaration<'node>>,
    previous: u32,
    source: &'proof [u8],
}

#[derive(Clone, Copy)]
struct GuardPosition {
    depth: usize,
    expected_id: u32,
    parent: u32,
}

impl<'node> EchoState<'node> {
    fn adjacent_echo(
        &mut self,
        context: EchoStatement<'_, 'node>,
        id: ValueId,
    ) -> Result<(), FrontendJsonError> {
        let EchoStatement { body, rest, .. } = context;
        let nodes = rest
            .get(self.consumed..)
            .ok_or(FrontendJsonError::Unsupported)?;
        let (width, input_call, output_calls) = if let Some((read, write)) =
            nodes.get(..CALL_NODE_COUNT).and_then(|slice| {
                prove_call(slice, body, self.previous, body.id)
            }) {
            (CALL_NODE_COUNT, read, vec![write])
        } else {
            super::nested_byte_echo::nested_call(
                nodes,
                body,
                self.previous,
                self.next_id,
            )
            .ok_or(FrontendJsonError::Unsupported)?
        };
        // A newer input destroys the previous live accumulator value.
        self.latest_local = None;
        self.equivalent_locals.clear();
        if self
            .outputs
            .checked_add(output_calls.len())
            .is_none_or(|total| total > MAX_SOURCE_OUTPUTS)
        {
            return Err(FrontendJsonError::Unsupported);
        }
        self.emit_input(id, input_call);
        for call in output_calls.iter().rev() {
            self.instructions.push(LocatedInstruction::new(
                Instruction::ByteOutput { value: id },
                typed_span(&call.span),
            ));
        }
        self.requires_latest |= output_calls.len() > 1;
        self.previous = output_calls
            .first()
            .ok_or(FrontendJsonError::Unsupported)?
            .span
            .end
            .byte;
        self.consumed = self.consumed.saturating_add(width);
        self.next_id = self
            .next_id
            .checked_add(
                u32::try_from(width)
                    .map_err(|_error| FrontendJsonError::Unsupported)?,
            )
            .ok_or(FrontendJsonError::Unsupported)?;
        self.inputs = self.inputs.saturating_add(1);
        self.count_outputs(output_calls.len())?;
        Ok(())
    }

    fn advance(&mut self, width: usize) -> Result<(), FrontendJsonError> {
        self.consumed = self
            .consumed
            .checked_add(width)
            .ok_or(FrontendJsonError::Unsupported)?;
        self.next_id = self
            .next_id
            .checked_add(
                u32::try_from(width)
                    .map_err(|_error| FrontendJsonError::Unsupported)?,
            )
            .ok_or(FrontendJsonError::Unsupported)?;
        Ok(())
    }

    fn apply_comma_residency(
        &mut self,
        read_new_input: bool,
        retains_local: bool,
        selected: ValueId,
    ) {
        if read_new_input {
            self.latest_local = if retains_local {
                self.latest_local.take().map(|(local, _)| (local, selected))
            } else {
                None
            };
            self.equivalent_locals.clear();
        }
    }

    fn assignment(
        &mut self,
        context: EchoStatement<'_, 'node>,
    ) -> Result<bool, FrontendJsonError> {
        Ok(self.comma_reassignment(context)?
            || self.output_reassignment(context)?
            || self.local_copy(context)?
            || self.input_reassignment(context)?
            || self.discarded_comma(context)?)
    }

    fn comma_assigned_output(
        &mut self,
        context: EchoStatement<'_, 'node>,
    ) -> Result<bool, FrontendJsonError> {
        let EchoStatement {
            body,
            first,
            rest,
            source,
        } = context;
        if first.kind == "call-expression"
            && first.reference.as_deref() == Some("external:putchar")
            && let Some((destination, read, output)) =
                source.and_then(|witness| {
                    self.declared_locals.iter().find_map(|candidate| {
                        let (read, output) = prove_comma_assigned_output(
                            rest.get(self.consumed..)?,
                            (body, self.previous, body.id),
                            candidate,
                            witness,
                        )?;
                        Some((candidate.clone(), read, output))
                    })
                })
        {
            if self.inputs == MAX_ECHO_CALLS
                || self.outputs == MAX_SOURCE_OUTPUTS
            {
                return Err(FrontendJsonError::Unsupported);
            }
            let value = self.input_id()?;
            self.emit_input(value, read);
            self.instructions.push(LocatedInstruction::new(
                Instruction::ByteOutput { value },
                typed_span(&output.span),
            ));
            self.latest_local = Some((destination, value));
            self.equivalent_locals.clear();
            self.count_input()?;
            self.count_outputs(1)?;
            self.previous = output.span.end.byte;
            self.advance(12)?;
            self.requires_latest = true;
            return Ok(true);
        }
        Ok(false)
    }

    fn comma_declaration(
        &mut self,
        context: EchoStatement<'_, 'node>,
    ) -> Result<bool, FrontendJsonError> {
        let EchoStatement {
            body,
            first,
            rest,
            source,
        } = context;
        if first.kind == "declaration-statement"
            && let Some((local, width, effects)) = source.and_then(|witness| {
                prove_comma_local_declaration(
                    rest.get(self.consumed..)?,
                    (body, self.previous, body.id),
                    witness,
                )
            })
        {
            let new_reads = effects.len();
            let new_writes = effects
                .iter()
                .map(|effect| effect.outputs.len())
                .sum::<usize>();
            if self
                .inputs
                .checked_add(new_reads)
                .is_none_or(|total| total > MAX_ECHO_CALLS)
                || self
                    .outputs
                    .checked_add(new_writes)
                    .is_none_or(|total| total > MAX_SOURCE_OUTPUTS)
                || self.declared_locals.len() >= MAX_SOURCE_OUTPUTS
                || !self.local_names.insert(local.name)
            {
                return Err(FrontendJsonError::Unsupported);
            }
            let CommaEmission {
                selected: value,
                read_new_input,
                ..
            } = emit_comma_effects(
                &effects,
                None,
                (&mut self.inputs, &mut self.outputs),
                &mut self.instructions,
            )
            .ok_or(FrontendJsonError::Unsupported)?;
            if !read_new_input {
                return Err(FrontendJsonError::Unsupported);
            }
            self.previous = local.declaration_end;
            self.declared_locals.push(local.clone());
            self.latest_local = Some((local, value));
            self.equivalent_locals.clear();
            self.advance(width)?;
            self.requires_latest = true;
            return Ok(true);
        }
        Ok(false)
    }

    fn comma_output(
        &mut self,
        context: EchoStatement<'_, 'node>,
    ) -> Result<bool, FrontendJsonError> {
        let EchoStatement {
            body,
            first,
            rest,
            source,
        } = context;
        if first.kind == "call-expression"
            && first.reference.as_deref() == Some("external:putchar")
            && let Some((width, effects, output)) = prove_comma_output_effects(
                rest.get(self.consumed..)
                    .ok_or(FrontendJsonError::Unsupported)?,
                (body, self.previous, self.next_id, body.id),
                self.latest_local.as_ref().map(|(local, _value)| local),
                source,
            )
        {
            let inner_outputs = effects
                .iter()
                .map(|effect| effect.outputs.len())
                .sum::<usize>();
            if self
                .inputs
                .checked_add(effects.len())
                .is_none_or(|count| count > MAX_ECHO_CALLS)
                || self
                    .outputs
                    .checked_add(inner_outputs)
                    .and_then(|count| count.checked_add(1))
                    .is_none_or(|count| count > MAX_SOURCE_OUTPUTS)
            {
                return Err(FrontendJsonError::Unsupported);
            }
            let CommaEmission {
                selected,
                read_new_input,
                retains_local,
            } = emit_comma_effects(
                &effects,
                self.latest_local.as_ref(),
                (&mut self.inputs, &mut self.outputs),
                &mut self.instructions,
            )
            .ok_or(FrontendJsonError::Unsupported)?;
            self.instructions.push(LocatedInstruction::new(
                Instruction::ByteOutput { value: selected },
                typed_span(&output.span),
            ));
            self.apply_comma_residency(read_new_input, retains_local, selected);
            self.previous = output.span.end.byte;
            self.advance(width)?;
            self.count_outputs(1)?;
            self.requires_latest = true;
            return Ok(true);
        }
        Ok(false)
    }

    fn comma_reassignment(
        &mut self,
        context: EchoStatement<'_, 'node>,
    ) -> Result<bool, FrontendJsonError> {
        let EchoStatement {
            body,
            first,
            rest,
            source,
        } = context;
        if first.kind == "binary-expression"
            && first.operation.as_deref() == Some("=")
            && let Some((destination, width, effects, end)) =
                source.and_then(|witness| {
                    let nodes = rest.get(self.consumed..)?;
                    self.declared_locals.iter().find_map(|candidate| {
                        let (width, effects, end) =
                            prove_comma_local_reassignment(
                                nodes,
                                (body, self.previous, body.id),
                                candidate,
                                witness,
                            )?;
                        Some((candidate.clone(), width, effects, end))
                    })
                })
        {
            let CommaEmission {
                selected: value,
                read_new_input,
                ..
            } = emit_comma_effects(
                &effects,
                None,
                (&mut self.inputs, &mut self.outputs),
                &mut self.instructions,
            )
            .ok_or(FrontendJsonError::Unsupported)?;
            if !read_new_input {
                return Err(FrontendJsonError::Unsupported);
            }
            self.latest_local = Some((destination, value));
            self.equivalent_locals.clear();
            self.previous = end;
            self.advance(width)?;
            self.requires_latest = true;
            return Ok(true);
        }
        Ok(false)
    }

    fn control(
        &mut self,
        context: EchoStatement<'_, 'node>,
    ) -> Result<bool, FrontendJsonError> {
        Ok(self.terminated(context)?
            || self.for_statement(context)?
            || self.if_statement(context)?)
    }

    fn count_input(&mut self) -> Result<(), FrontendJsonError> {
        self.inputs = self
            .inputs
            .checked_add(1)
            .ok_or(FrontendJsonError::Unsupported)?;
        Ok(())
    }

    fn count_outputs(&mut self, count: usize) -> Result<(), FrontendJsonError> {
        self.outputs = self
            .outputs
            .checked_add(count)
            .ok_or(FrontendJsonError::Unsupported)?;
        Ok(())
    }

    fn declaration(
        &mut self,
        context: EchoStatement<'_, 'node>,
    ) -> Result<bool, FrontendJsonError> {
        Ok(self.local_alias(context)?
            || self.comma_declaration(context)?
            || self.output_declaration(context)?)
    }

    fn discarded_comma(
        &mut self,
        context: EchoStatement<'_, 'node>,
    ) -> Result<bool, FrontendJsonError> {
        let EchoStatement {
            body,
            first,
            rest,
            source,
        } = context;
        if first.kind == "binary-expression"
            && let Some((width, effects, end)) = prove_discarded_comma_effects(
                rest.get(self.consumed..)
                    .ok_or(FrontendJsonError::Unsupported)?,
                (body, self.previous, self.next_id, body.id),
                self.latest_local.as_ref().map(|(local, _value)| local),
                source,
            )
        {
            if self
                .inputs
                .checked_add(effects.len())
                .is_none_or(|count| count > MAX_ECHO_CALLS)
                || self
                    .outputs
                    .checked_add(
                        effects
                            .iter()
                            .map(|effect| effect.outputs.len())
                            .sum::<usize>(),
                    )
                    .is_none_or(|count| count > MAX_SOURCE_OUTPUTS)
            {
                return Err(FrontendJsonError::Unsupported);
            }
            let CommaEmission {
                selected,
                read_new_input,
                retains_local,
            } = emit_comma_effects(
                &effects,
                self.latest_local.as_ref(),
                (&mut self.inputs, &mut self.outputs),
                &mut self.instructions,
            )
            .ok_or(FrontendJsonError::Unsupported)?;
            // Only a fresh input clobbers the live accumulator-local value.
            self.apply_comma_residency(read_new_input, retains_local, selected);
            self.previous = end;
            self.advance(width)?;
            self.requires_latest = true;
            return Ok(true);
        }
        Ok(false)
    }

    fn discarded_read(
        &mut self,
        context: EchoStatement<'_, 'node>,
        id: ValueId,
    ) -> Result<bool, FrontendJsonError> {
        let EchoStatement { body, first, rest, .. } = context;
        if first.kind == "call-expression"
            && first.reference.as_deref() == Some("external:getchar")
            && let Some(read) = rest
                .get(self.consumed..self.consumed.saturating_add(3))
                .and_then(|nodes| {
                    prove_input_call(
                        nodes,
                        body,
                        self.previous,
                        (self.next_id, body.id),
                    )
                })
        {
            self.emit_input(id, read);
            // This input overwrites the accumulator, so any preceding
            // local can no longer be materialized by the guest.
            self.latest_local = None;
            self.equivalent_locals.clear();
            self.previous = read.span.end.byte;
            self.advance(3)?;
            self.count_input()?;
            // Adjacent echo cannot represent an input without output.
            self.requires_latest = true;
            return Ok(true);
        }
        Ok(false)
    }

    // A declaration is an input effect; keep its byte until a newer read.

    fn emit_input(&mut self, value: ValueId, node: &Node) {
        self.instructions.push(LocatedInstruction::new(
            Instruction::ByteInput {
                result: value,
                type_id: TypeId::new(0),
            },
            typed_span(&node.span),
        ));
    }

    fn emit_static(
        &mut self,
        effects: &[StaticIfEffect<'node>],
    ) -> Result<(), FrontendJsonError> {
        StaticEffectEmission {
            equivalent_locals: &mut self.equivalent_locals,
            inputs: &mut self.inputs,
            instructions: &mut self.instructions,
            latest_local: &mut self.latest_local,
            outputs: &mut self.outputs,
            requires_latest: &mut self.requires_latest,
            terminated: &mut self.terminated,
        }
        .emit(effects, &self.declared_locals)
    }

    fn for_statement(
        &mut self,
        context: EchoStatement<'_, 'node>,
    ) -> Result<bool, FrontendJsonError> {
        let EchoStatement {
            body,
            first,
            rest,
            source,
        } = context;
        if first.kind == "for-statement" {
            let remaining = rest
                .get(self.consumed..)
                .ok_or(FrontendJsonError::Unsupported)?;
            let proof = prove_static_for(
                remaining,
                StatementLocation {
                    body,
                    expected_id: self.next_id,
                    parent: body.id,
                    previous: self.previous,
                },
                StaticBindings {
                    induction: None,
                    local: None,
                    outer_aliases: &[],
                    source,
                },
                1,
            )
            .or_else(|| self.prove_outer_loop(remaining, body, source))
            .ok_or(FrontendJsonError::Unsupported)?;
            // Unrolled trips emit runtime guest effects, never host bytes.
            self.emit_static(&proof.effects)?;
            self.previous = proof.end;
            self.advance(proof.width)?;
            return Ok(true);
        }
        Ok(false)
    }

    fn identity_output(
        &mut self,
        context: EchoStatement<'_, 'node>,
    ) -> Result<bool, FrontendJsonError> {
        let EchoStatement {
            body,
            first,
            rest,
            source,
        } = context;
        if first.kind == "call-expression"
            && first.reference.as_deref() == Some("external:putchar")
            && let Some((width, outer, Some(read), inner)) =
                source.and_then(|witness| {
                    prove_identity_byte_output(
                        rest.get(self.consumed..)?,
                        body,
                        None,
                        self.next_id,
                        self.previous,
                        body.id,
                        witness,
                        None,
                    )
                })
        {
            if self.inputs == MAX_ECHO_CALLS
                || self
                    .outputs
                    .checked_add(inner.len())
                    .and_then(|count| count.checked_add(1))
                    .is_none_or(|count| count > MAX_SOURCE_OUTPUTS)
            {
                return Err(FrontendJsonError::Unsupported);
            }
            let value = self.input_id()?;
            self.emit_input(value, read);
            for call in inner.iter().rev().chain(once(&outer)) {
                self.instructions.push(LocatedInstruction::new(
                    Instruction::ByteOutput { value },
                    typed_span(&call.span),
                ));
            }
            // The new read invalidates every preceding source-C local.
            self.latest_local = None;
            self.equivalent_locals.clear();
            self.previous = outer.span.end.byte;
            self.advance(width)?;
            self.count_input()?;
            self.count_outputs(
                inner
                    .len()
                    .checked_add(1)
                    .ok_or(FrontendJsonError::Unsupported)?,
            )?;
            self.requires_latest = true;
            return Ok(true);
        }
        Ok(false)
    }

    fn if_statement(
        &mut self,
        context: EchoStatement<'_, 'node>,
    ) -> Result<bool, FrontendJsonError> {
        let EchoStatement {
            body,
            first,
            rest,
            source,
        } = context;
        if first.kind == "if-statement" {
            let proof = prove_static_if(
                rest.get(self.consumed..)
                    .ok_or(FrontendJsonError::Unsupported)?,
                StatementLocation {
                    body,
                    expected_id: self.next_id,
                    parent: body.id,
                    previous: self.previous,
                },
                StaticBindings {
                    induction: None,
                    local: self.latest_local.as_ref().map(|(local, _)| local),
                    outer_aliases: &self.equivalent_locals,
                    source,
                },
                StaticIfSelection {
                    active_domain: None,
                    traversal: StatementTraversal {
                        // Block-local identity aliases cannot leave this C arm.
                        // Each declaration is still bound to source-proven live
                        // SSA.
                        allow_new_local: true,
                        depth: 0,
                        for_depth: 0,
                    },
                },
            )
            .ok_or(FrontendJsonError::Unsupported)?;
            if proof.selected {
                // The selected arm retains the same runtime effect order.
                self.emit_static(&proof.effects)?;
            }
            self.previous = proof.end;
            self.advance(proof.width)?;
            return Ok(true);
        }
        Ok(false)
    }

    fn input_declaration(
        &mut self,
        context: EchoStatement<'_, 'node>,
        id: ValueId,
    ) -> Result<bool, FrontendJsonError> {
        let EchoStatement { body, first, rest, .. } = context;
        if first.kind == "declaration-statement" {
            let declaration_nodes = rest
                .get(self.consumed..self.consumed.saturating_add(5))
                .ok_or(FrontendJsonError::Unsupported)?;
            let local = prove_local_declaration(
                declaration_nodes,
                body,
                self.previous,
                body.id,
            )
            .ok_or(FrontendJsonError::Unsupported)?;
            if self.declared_locals.len() >= MAX_SOURCE_OUTPUTS
                || !self.local_names.insert(local.name)
            {
                return Err(FrontendJsonError::Unsupported);
            }
            self.emit_input(id, local.input);
            self.previous = local.declaration_end;
            self.declared_locals.push(local.clone());
            self.equivalent_locals.clear();
            self.latest_local = Some((local, id));
            self.advance(5)?;
            self.count_input()?;
            self.requires_latest = true;
            return Ok(true);
        }
        Ok(false)
    }

    fn input_id(&self) -> Result<ValueId, FrontendJsonError> {
        Ok(ValueId::new(
            u32::try_from(self.inputs)
                .map_err(|_error| FrontendJsonError::Unsupported)?,
        ))
    }

    fn input_reassignment(
        &mut self,
        context: EchoStatement<'_, 'node>,
    ) -> Result<bool, FrontendJsonError> {
        let EchoStatement {
            body,
            first,
            rest,
            source,
        } = context;
        if first.kind == "binary-expression"
            && first.operation.as_deref() == Some("=")
            && let Some((destination, read)) = source.and_then(|witness| {
                let nodes =
                    rest.get(self.consumed..self.consumed.saturating_add(5))?;
                self.declared_locals.iter().find_map(|candidate| {
                    prove_local_input_reassignment(
                        nodes,
                        (body, self.previous, body.id),
                        candidate,
                        (witness, b';'),
                    )
                    .map(|read| (candidate.clone(), read))
                })
            })
        {
            if self.inputs == MAX_ECHO_CALLS {
                return Err(FrontendJsonError::Unsupported);
            }
            let id = self.input_id()?;
            self.emit_input(id, read);
            // This fresh read makes its verified destination resident even
            // when it previously held a stale byte. All other C names keep
            // their old values, which this accumulator backend cannot recall.
            self.latest_local = Some((destination, id));
            self.equivalent_locals.clear();
            self.count_input()?;
            self.previous = first.span.end.byte;
            self.advance(5)?;
            self.requires_latest = true;
            return Ok(true);
        }
        Ok(false)
    }

    fn local_alias(
        &mut self,
        context: EchoStatement<'_, 'node>,
    ) -> Result<bool, FrontendJsonError> {
        let EchoStatement {
            body,
            first,
            rest,
            source,
        } = context;
        if first.kind == "declaration-statement"
            && let Some((live, value)) = self.latest_local.as_ref()
            && let Some(alias) = source.and_then(|witness| {
                let nodes =
                    rest.get(self.consumed..self.consumed.saturating_add(4))?;
                once(live).chain(self.equivalent_locals.iter()).find_map(
                    |candidate| {
                        prove_local_alias(
                            nodes,
                            (body, self.previous, body.id),
                            candidate,
                            witness,
                        )
                    },
                )
            })
        {
            if self.declared_locals.len() >= MAX_SOURCE_OUTPUTS
                || !self.local_names.insert(alias.name)
            {
                return Err(FrontendJsonError::Unsupported);
            }
            self.previous = alias.declaration_end;
            self.declared_locals.push(alias.clone());
            self.equivalent_locals.push(live.clone());
            self.latest_local = Some((alias, *value));
            self.advance(4)?;
            return Ok(true);
        }
        Ok(false)
    }

    fn local_copy(
        &mut self,
        context: EchoStatement<'_, 'node>,
    ) -> Result<bool, FrontendJsonError> {
        let EchoStatement { first, source, .. } = context;
        if first.kind == "binary-expression"
            && first.operation.as_deref() == Some("=")
            && let Some((live, value)) = self.latest_local.as_ref()
            && let Some(destination) = source.and_then(|witness| {
                self.prove_local_copy_destination(context, live, witness)
            })
        {
            let copied_destination = destination.clone();
            let resident_value = *value;
            let previous_latest = live.clone();
            self.equivalent_locals.retain(|candidate| {
                candidate.variable_reference
                    != copied_destination.variable_reference
            });
            if previous_latest.variable_reference
                != copied_destination.variable_reference
                && !self.equivalent_locals.iter().any(|candidate| {
                    candidate.variable_reference
                        == previous_latest.variable_reference
                })
            {
                self.equivalent_locals.push(previous_latest);
            }
            self.latest_local = Some((copied_destination, resident_value));
            self.previous = first.span.end.byte;
            self.advance(4)?;
            return Ok(true);
        }
        Ok(false)
    }

    fn local_output(
        &mut self,
        context: EchoStatement<'_, 'node>,
    ) -> Result<bool, FrontendJsonError> {
        let EchoStatement {
            body,
            first,
            rest,
            source,
        } = context;
        if first.kind == "call-expression"
            && let Some((local, value)) = self.latest_local.as_ref()
            && let Some((width, calls)) = once(local)
                .chain(self.equivalent_locals.iter())
                .find_map(|candidate| {
                    prove_local_output_chain(
                        rest.get(self.consumed..)?,
                        (body, self.previous, self.next_id, body.id),
                        candidate,
                        source,
                    )
                })
        {
            if self
                .outputs
                .checked_add(calls.len())
                .is_none_or(|total| total > MAX_SOURCE_OUTPUTS)
            {
                return Err(FrontendJsonError::Unsupported);
            }
            // Reuse the same live input SSA, with no new guest read.
            for call in calls.iter().rev() {
                self.instructions.push(LocatedInstruction::new(
                    Instruction::ByteOutput { value: *value },
                    typed_span(&call.span),
                ));
            }
            self.requires_latest = true;
            self.count_outputs(calls.len())?;
            self.previous = calls
                .first()
                .ok_or(FrontendJsonError::Unsupported)?
                .span
                .end
                .byte;
            self.advance(width)?;
            return Ok(true);
        }
        Ok(false)
    }

    fn new(body: &Node) -> Self {
        Self {
            consumed: 0,
            declared_locals: Vec::new(),
            equivalent_locals: Vec::new(),
            inputs: 0,
            instructions: Vec::new(),
            latest_local: None,
            local_names: HashSet::new(),
            next_id: 3,
            outputs: 0,
            previous: body.span.begin.byte,
            requires_latest: false,
            terminated: false,
        }
    }

    fn output(
        &mut self,
        context: EchoStatement<'_, 'node>,
    ) -> Result<bool, FrontendJsonError> {
        Ok(self.wrapped_reassignment(context)?
            || self.comma_assigned_output(context)?
            || self.identity_output(context)?
            || self.local_output(context)?
            || self.comma_output(context)?)
    }

    fn output_declaration(
        &mut self,
        context: EchoStatement<'_, 'node>,
    ) -> Result<bool, FrontendJsonError> {
        let EchoStatement {
            body,
            first,
            rest,
            source,
        } = context;
        if first.kind == "declaration-statement"
            && let Some((local, width, calls)) = source.and_then(|witness| {
                prove_output_return_declaration(
                    rest.get(self.consumed..)?,
                    (body, self.previous, body.id),
                    witness,
                )
            })
        {
            if self.inputs == MAX_ECHO_CALLS
                || self.declared_locals.len() >= MAX_SOURCE_OUTPUTS
                || self
                    .outputs
                    .checked_add(calls.len())
                    .is_none_or(|total| total > MAX_SOURCE_OUTPUTS)
                || !self.local_names.insert(local.name)
            {
                return Err(FrontendJsonError::Unsupported);
            }
            let value = self.input_id()?;
            self.emit_input(value, local.input);
            for call in calls.iter().rev() {
                self.instructions.push(LocatedInstruction::new(
                    Instruction::ByteOutput { value },
                    typed_span(&call.span),
                ));
            }
            self.previous = local.declaration_end;
            self.declared_locals.push(local.clone());
            self.latest_local = Some((local, value));
            self.equivalent_locals.clear();
            self.advance(width)?;
            self.count_input()?;
            self.count_outputs(calls.len())?;
            self.requires_latest = true;
            return Ok(true);
        }
        Ok(false)
    }

    fn output_reassignment(
        &mut self,
        context: EchoStatement<'_, 'node>,
    ) -> Result<bool, FrontendJsonError> {
        let EchoStatement {
            body,
            first,
            rest,
            source,
        } = context;
        if first.kind == "binary-expression"
            && first.operation.as_deref() == Some("=")
            && let Some((destination, width, read, calls)) =
                source.and_then(|witness| {
                    let nodes = rest.get(self.consumed..)?;
                    self.declared_locals.iter().find_map(|candidate| {
                        let (width, read, calls) =
                            prove_output_return_reassignment(
                                nodes,
                                (body, self.previous, body.id),
                                candidate,
                                (witness, b';'),
                            )?;
                        Some((candidate.clone(), width, read, calls))
                    })
                })
        {
            if self.inputs == MAX_ECHO_CALLS
                || self
                    .outputs
                    .checked_add(calls.len())
                    .is_none_or(|count| count > MAX_SOURCE_OUTPUTS)
            {
                return Err(FrontendJsonError::Unsupported);
            }
            let value = self.input_id()?;
            self.emit_input(value, read);
            for call in calls.iter().rev() {
                self.instructions.push(LocatedInstruction::new(
                    Instruction::ByteOutput { value },
                    typed_span(&call.span),
                ));
            }
            self.latest_local = Some((destination, value));
            self.equivalent_locals.clear();
            self.count_input()?;
            self.count_outputs(calls.len())?;
            self.previous = first.span.end.byte;
            self.advance(width)?;
            self.requires_latest = true;
            return Ok(true);
        }
        Ok(false)
    }

    fn prove_local_copy_destination(
        &self,
        context: EchoStatement<'_, 'node>,
        live: &LocalDeclaration<'node>,
        witness: &[u8],
    ) -> Option<&LocalDeclaration<'node>> {
        let EchoStatement { body, rest, .. } = context;
        let nodes = rest.get(self.consumed..self.consumed.saturating_add(4))?;
        self.declared_locals.iter().find(|destination| {
            once(live)
                .chain(self.equivalent_locals.iter())
                .any(|candidate| {
                    prove_local_copy_assignment(
                        nodes,
                        (body, self.previous, body.id),
                        (destination, candidate),
                        witness,
                    )
                    .is_some()
                })
        })
    }

    fn prove_outer_loop(
        &self,
        remaining: &'node [Node],
        body: &Node,
        source: Option<&[u8]>,
    ) -> Option<StaticForProof<'node>> {
        // The selected trace may discard inputs, but the outer local must be
        // rebound before its next observed use.
        let (live, _) = self.latest_local.as_ref()?;
        let witness = source?;
        once(live)
            .chain(self.equivalent_locals.iter())
            .find_map(|candidate| {
                self.prove_outer_loop_candidate(
                    remaining,
                    body,
                    (candidate, witness),
                )
            })
    }

    fn prove_outer_loop_candidate(
        &self,
        remaining: &'node [Node],
        body: &Node,
        (candidate, witness): (&LocalDeclaration<'node>, &[u8]),
    ) -> Option<StaticForProof<'node>> {
        let proof = prove_static_for(
            remaining,
            StatementLocation {
                body,
                expected_id: self.next_id,
                parent: body.id,
                previous: self.previous,
            },
            StaticBindings {
                induction: None,
                local: Some(candidate),
                outer_aliases: &self.equivalent_locals,
                source: Some(witness),
            },
            1,
        )?;
        (outer_loop_byte_after_effects(
            &proof.effects,
            &candidate.variable_reference,
            true,
        )
        .is_some()
            && source_identifiers_match(remaining.get(..proof.width)?, witness))
        .then_some(proof)
    }

    fn prove_wrapped_candidate(
        &self,
        nodes: &'node [Node],
        body: &Node,
        (candidate, witness): (&LocalDeclaration<'node>, &[u8]),
    ) -> Option<WrappedInputProof<'node>> {
        let proof = prove_wrapped_output_return_reassignment(
            nodes,
            (body, self.previous, body.id),
            candidate,
            witness,
        )
        .or_else(|| {
            prove_nested_output_input_assignment(
                nodes,
                (body, self.previous, body.id),
                candidate,
                witness,
            )
        })
        .or_else(|| {
            prove_output_input_assignment(
                nodes.get(..8)?,
                (body, self.previous, body.id),
                candidate,
                (witness, b';'),
            )
            .map(|(read, output)| (8, read, vec![output]))
        })?;
        Some((candidate.clone(), proof.0, proof.1, proof.2))
    }

    fn statement(
        &mut self,
        context: EchoStatement<'_, 'node>,
    ) -> Result<(), FrontendJsonError> {
        if self.outputs == MAX_SOURCE_OUTPUTS
            || context.first.id != self.next_id
        {
            return Err(FrontendJsonError::Unsupported);
        }
        if self.control(context)?
            || self.output(context)?
            || self.assignment(context)?
            || self.declaration(context)?
        {
            return Ok(());
        }
        if self.inputs == MAX_ECHO_CALLS {
            return Err(FrontendJsonError::Unsupported);
        }
        let id = self.input_id()?;
        if self.discarded_read(context, id)?
            || self.input_declaration(context, id)?
        {
            return Ok(());
        }
        self.adjacent_echo(context, id)
    }

    fn terminated(
        &mut self,
        context: EchoStatement<'_, 'node>,
    ) -> Result<bool, FrontendJsonError> {
        let EchoStatement {
            body,
            first,
            rest,
            source,
        } = context;
        if self.terminated || first.kind == "return-statement" {
            // Still authenticate every dead suffix node. Do not publish its
            // guest effects or treat an unverified effect as harmless.
            let (width, effects, end) = prove_static_if_statement(
                rest.get(self.consumed..)
                    .ok_or(FrontendJsonError::Unsupported)?,
                StatementLocation {
                    body,
                    expected_id: self.next_id,
                    parent: body.id,
                    previous: self.previous,
                },
                StaticBindings {
                    induction: None,
                    local: None,
                    outer_aliases: &[],
                    source,
                },
                StatementTraversal {
                    allow_new_local: false,
                    depth: 0,
                    for_depth: 0,
                },
            )
            .ok_or(FrontendJsonError::Unsupported)?;
            if !self.terminated
                && !matches!(effects.as_slice(), [effect]
                    if effect.loop_exit == Some(StaticLoopExit::Return))
            {
                return Err(FrontendJsonError::Unsupported);
            }
            self.terminated = true;
            self.previous = end;
            self.advance(width)?;
            return Ok(true);
        }
        Ok(false)
    }

    fn wrapped_reassignment(
        &mut self,
        context: EchoStatement<'_, 'node>,
    ) -> Result<bool, FrontendJsonError> {
        let EchoStatement {
            body,
            first,
            rest,
            source,
        } = context;
        if first.kind == "call-expression"
            && first.reference.as_deref() == Some("external:putchar")
            && let Some((destination, width, read, calls)) =
                source.and_then(|witness| {
                    let nodes = rest.get(self.consumed..)?;
                    self.declared_locals.iter().find_map(|candidate| {
                        self.prove_wrapped_candidate(
                            nodes,
                            body,
                            (candidate, witness),
                        )
                    })
                })
        {
            if self.inputs == MAX_ECHO_CALLS
                || self
                    .outputs
                    .checked_add(calls.len())
                    .is_none_or(|count| count > MAX_SOURCE_OUTPUTS)
            {
                return Err(FrontendJsonError::Unsupported);
            }
            let value = self.input_id()?;
            self.emit_input(value, read);
            for output in calls.iter().rev() {
                self.instructions.push(LocatedInstruction::new(
                    Instruction::ByteOutput { value },
                    typed_span(&output.span),
                ));
            }
            self.latest_local = Some((destination, value));
            self.equivalent_locals.clear();
            self.count_input()?;
            self.count_outputs(calls.len())?;
            self.previous = calls
                .first()
                .ok_or(FrontendJsonError::Unsupported)?
                .span
                .end
                .byte;
            self.advance(width)?;
            self.requires_latest = true;
            return Ok(true);
        }
        Ok(false)
    }
}

impl<'node> StaticEffectEmission<'_, 'node> {
    fn emit(
        &mut self,
        effects: &[StaticIfEffect<'node>],
        declared_locals: &[LocalDeclaration<'node>],
    ) -> Result<(), FrontendJsonError> {
        let mut resident = self.latest_local.as_ref().map(|(_, value)| *value);
        for effect in effects {
            match effect.loop_exit {
                Some(StaticLoopExit::Return) => {
                    *self.terminated = true;
                    break;
                },
                Some(_) => return Err(FrontendJsonError::Unsupported),
                None => (),
            }
            let next_inputs = self
                .inputs
                .checked_add(usize::from(effect.input.is_some()))
                .filter(|count| *count <= MAX_ECHO_CALLS)
                .ok_or(FrontendJsonError::Unsupported)?;
            let next_outputs = self
                .outputs
                .checked_add(effect.outputs.len())
                .filter(|count| *count <= MAX_SOURCE_OUTPUTS)
                .ok_or(FrontendJsonError::Unsupported)?;
            if let Some(input) = effect.input {
                resident = Some(self.read(
                    input,
                    effect.assigned_local.as_ref(),
                    declared_locals,
                )?);
            }
            let value = resident.ok_or(FrontendJsonError::Unsupported)?;
            for output in effect.outputs.iter().rev() {
                self.instructions.push(LocatedInstruction::new(
                    Instruction::ByteOutput { value },
                    typed_span(&output.span),
                ));
            }
            *self.inputs = next_inputs;
            *self.outputs = next_outputs;
            *self.requires_latest = true;
        }
        Ok(())
    }

    fn read(
        &mut self,
        input: &Node,
        assigned_local: Option<&String>,
        declared_locals: &[LocalDeclaration<'node>],
    ) -> Result<ValueId, FrontendJsonError> {
        let value = ValueId::new(
            u32::try_from(*self.inputs)
                .map_err(|_error| FrontendJsonError::Unsupported)?,
        );
        self.instructions.push(LocatedInstruction::new(
            Instruction::ByteInput {
                result: value,
                type_id: TypeId::new(0),
            },
            typed_span(&input.span),
        ));
        // A new read invalidates all old identities. Only a proven
        // assignment to an enclosing declaration can export the byte.
        *self.latest_local = assigned_local.and_then(|reference| {
            declared_locals
                .iter()
                .find(|local| &local.variable_reference == reference)
                .cloned()
                .map(|local| (local, value))
        });
        self.equivalent_locals.clear();
        Ok(value)
    }
}

impl GuardPosition {
    fn child(self, root: &Node, offset: usize) -> Option<Self> {
        Some(Self {
            depth: self.depth.checked_add(1)?,
            expected_id: root.id.checked_add(u32::try_from(offset).ok()?)?,
            parent: root.id,
        })
    }

    fn prove_child(
        self,
        nodes: &[Node],
        scope: &TotalByteScope<'_, '_>,
        (root, offset): (&Node, usize),
    ) -> Option<TotalByteGuardProof> {
        prove_total_byte_guard(
            nodes.get(offset..)?,
            scope,
            self.child(root, offset)?,
        )
    }

    const fn root(parent: u32, expected_id: u32) -> Self {
        Self {
            depth: 0,
            expected_id,
            parent,
        }
    }
}

impl<'node> CommaValue<'node> {
    const fn assigns_local(&self) -> bool {
        matches!(self, Self::ReadAndRebind(_) | Self::ResidentAndRebind)
    }

    const fn input(&self) -> Option<&'node Node> {
        match self {
            Self::Read(input) | Self::ReadAndRebind(input) => Some(input),
            Self::Resident | Self::ResidentAndRebind => None,
        }
    }
}

impl StaticValueLocation {
    fn child(self, id: u32, start: u32, column: u32) -> Option<Self> {
        Some(Self {
            column,
            depth: self.depth.checked_add(1)?,
            id,
            parent: self.id,
            start,
            ..self
        })
    }

    fn child_at(self, index: usize, start: u32) -> Option<Self> {
        let column = self.column.checked_add(start.checked_sub(self.start)?)?;
        self.child_index(index, start, column)
    }

    fn child_index(
        self,
        index: usize,
        start: u32,
        column: u32,
    ) -> Option<Self> {
        self.child(
            self.id.checked_add(u32::try_from(index).ok()?)?,
            start,
            column,
        )
    }

    fn literal_after(self, index: usize, end: u32, gap: u32) -> Option<Self> {
        Some(Self {
            column: self
                .column
                .checked_add(end.checked_sub(self.start)?)?
                .checked_add(gap)?,
            depth: 0,
            id: self.id.checked_add(u32::try_from(index).ok()?)?,
            line: self.line,
            parent: self.id,
            start: end.checked_add(gap)?,
        })
    }

    const fn valid_extent(self, node: &Node, width: usize, end: u32) -> bool {
        width <= MAX_STATIC_PREDICATE_NODES
            && source_word(node, self.start, end, self.line, self.column)
    }
}

// The nested successful-byte return is not recomputed: every write uses the
// same already-read guest SSA identity, in innermost-first C evaluation order.
fn emit_comma_outputs(
    effect: &CommaEffect<'_>,
    value: ValueId,
    instructions: &mut Vec<LocatedInstruction>,
) {
    for write in effect.outputs.iter().rev() {
        instructions.push(LocatedInstruction::new(
            Instruction::ByteOutput { value },
            typed_span(&write.span),
        ));
    }
}

// A comma operand proven to read the current local is a reuse of its live
// guest SSA byte, not a second input. Once any operand reads new stdin, that
// old local can no longer be materialized by this accumulator-only backend.
fn emit_comma_effects(
    effects: &[CommaEffect<'_>],
    local: Option<&(LocalDeclaration<'_>, ValueId)>,
    counts: (&mut usize, &mut usize),
    instructions: &mut Vec<LocatedInstruction>,
) -> Option<CommaEmission> {
    let (inputs, outputs) = counts;
    let mut selected = None;
    let mut resident = local.map(|(_, value)| *value);
    let mut read_new_input = false;
    for effect in effects {
        let value = if let Some(input) = effect.value.input() {
            if *inputs == MAX_ECHO_CALLS {
                return None;
            }
            let value = ValueId::new(u32::try_from(*inputs).ok()?);
            instructions.push(LocatedInstruction::new(
                Instruction::ByteInput {
                    result: value,
                    type_id: TypeId::new(0),
                },
                typed_span(&input.span),
            ));
            *inputs = inputs.checked_add(1)?;
            read_new_input = true;
            // A fresh read clobbers the accumulator's old byte. Only an
            // authenticated assignment makes that new byte a C local value.
            resident = effect.value.assigns_local().then_some(value);
            value
        } else {
            resident?
        };
        *outputs = outputs.checked_add(effect.outputs.len())?;
        if *outputs > MAX_SOURCE_OUTPUTS {
            return None;
        }
        emit_comma_outputs(effect, value, instructions);
        selected = Some(value);
    }
    Some(CommaEmission {
        read_new_input,
        retains_local: resident.is_some(),
        selected: selected?,
    })
}

const fn metadata_except_integer_constant_empty(node: &Node) -> bool {
    node.name.is_none()
        && node.definition.is_none()
        && node.inline_specified.is_none()
        && node.linkage.is_none()
        && node.storage_class.is_none()
        && node.storage_duration.is_none()
        && node.literal.is_none()
}

const fn metadata_empty(node: &Node) -> bool {
    metadata_except_integer_constant_empty(node)
        && node.constant_integer.is_none()
}

// Exact spelling boundaries of `putchar(getchar())` as Clang 22.1.8
// normalizes it, with no wrappers, alternate evaluation or hidden calls.
#[expect(
    clippy::too_many_arguments,
    reason = "a source word has four independent checked Clang coordinates"
)]
const fn source_word(
    node: &Node,
    start: u32,
    end: u32,
    line: u32,
    column: u32,
) -> bool {
    node.span.begin.byte == start
        && node.span.end.byte == end
        && node.span.begin.line == line
        && node.span.end.line == line
        && node.span.begin.column == column
        && node.span.end.column
            == column.saturating_add(end.saturating_sub(start))
}

#[expect(
    clippy::too_many_lines,
    reason = "full six-node Clang call ancestry is checked as one closed unit"
)]
fn prove_call<'node>(
    nodes: &'node [Node],
    body: &Node,
    previous: u32,
    parent: u32,
) -> Option<(&'node Node, &'node Node)> {
    let [
        output,
        output_cast,
        output_callee,
        input,
        input_cast,
        input_callee,
    ] = nodes
    else {
        return None;
    };
    let base = output.id;
    let start = output.span.begin.byte;
    let line = output.span.begin.line;
    let column = output.span.begin.column;
    let well_formed = start > previous
        && start > body.span.begin.byte
        && start.checked_add(18)? < body.span.end.byte
        && line > 0
        && column > 0
        && output.parent == parent
        && output.kind == "call-expression"
        && output.type_name.as_deref() == Some("i32")
        && output.reference.as_deref() == Some("external:putchar")
        && output.operation.is_none()
        && source_word(output, start, start.checked_add(18)?, line, column)
        && output_cast.id == base.checked_add(1)?
        && output_cast.parent == base
        && output_cast.kind == "cast-expression"
        && output_cast.type_name.as_deref() == Some("ptr(fn(i32)->i32)")
        && output_cast.operation.as_deref() == Some("function-to-pointer")
        && output_cast.reference.is_none()
        && source_word(output_cast, start, start.checked_add(7)?, line, column)
        && output_callee.id == base.checked_add(2)?
        && output_callee.parent == output_cast.id
        && output_callee.kind == "declaration-reference-expression"
        && output_callee.type_name.as_deref() == Some("fn(i32)->i32")
        && output_callee.reference.as_deref() == Some("external:putchar")
        && output_callee.operation.is_none()
        && source_word(
            output_callee,
            start,
            start.checked_add(7)?,
            line,
            column,
        )
        && input.id == base.checked_add(3)?
        && input.parent == base
        && input.kind == "call-expression"
        && input.type_name.as_deref() == Some("i32")
        && input.reference.as_deref() == Some("external:getchar")
        && input.operation.is_none()
        && source_word(
            input,
            start.checked_add(8)?,
            start.checked_add(17)?,
            line,
            column.checked_add(8)?,
        )
        && input_cast.id == base.checked_add(4)?
        && input_cast.parent == input.id
        && input_cast.kind == "cast-expression"
        && input_cast.type_name.as_deref() == Some("ptr(fn()->i32)")
        && input_cast.operation.as_deref() == Some("function-to-pointer")
        && input_cast.reference.is_none()
        && source_word(
            input_cast,
            start.checked_add(8)?,
            start.checked_add(15)?,
            line,
            column.checked_add(8)?,
        )
        && input_callee.id == base.checked_add(5)?
        && input_callee.parent == input_cast.id
        && input_callee.kind == "declaration-reference-expression"
        && input_callee.type_name.as_deref() == Some("fn()->i32")
        && input_callee.reference.as_deref() == Some("external:getchar")
        && input_callee.operation.is_none()
        && source_word(
            input_callee,
            start.checked_add(8)?,
            start.checked_add(15)?,
            line,
            column.checked_add(8)?,
        )
        && [
            output,
            output_cast,
            output_callee,
            input,
            input_cast,
            input_callee,
        ]
        .iter()
        .all(|node| metadata_empty(node));
    well_formed.then_some((input, output))
}

// A whole-function direct putchar(getchar()) has an observable EOF output.
// The successful-u8 bridge would emit the profile EOF accumulator's low byte
// instead of C's unsigned-char conversion of -1 (0xff). This exact standalone
// source cannot be published until a signed-EOF output projection is real.
// Test *before* trying other frontend projection grammars: otherwise a
// fallback could accidentally re-admit this unsupported operation.
// A straight-line output of a signed getchar result is unsafe at EOF even
// after pure arithmetic, parentheses, discarded reads or a trailing return.
// This gate bounds discarded reads to 128 and never treats exhaustion as a
// byte. Reject a direct top-level putchar whose argument contains a signed
// getchar call, regardless of pure parentheses/arithmetic around that input.
// The successful-byte backend only knows the 0..255 input domain; it cannot
// reproduce putchar's defined EOF conversion from C's -1 result. Find the
// complete preorder subtree by parent identity, without assuming its width
// or its expression spelling. This only *rejects* a source shape; it never
// authorizes lowering from unauthenticated nodes.
fn unchecked_direct_signed_output_width(
    nodes: &[Node],
    body: &Node,
    previous: u32,
) -> Option<usize> {
    let output = nodes.first()?;
    if output.kind != "call-expression"
        || output.reference.as_deref() != Some("external:putchar")
        || output.parent != body.id
        || output.span.begin.byte <= previous
    {
        return None;
    }
    let mut descendants = HashSet::from([output.id]);
    let mut width = 1usize;
    let mut signed_input = false;
    for child in nodes.iter().skip(1) {
        if !descendants.contains(&child.parent) {
            break;
        }
        if child.span.begin.byte < output.span.begin.byte
            || child.span.end.byte > output.span.end.byte
        {
            return None;
        }
        signed_input |= child.kind == "call-expression"
            && child.reference.as_deref() == Some("external:getchar");
        if !descendants.insert(child.id) {
            return None;
        }
        width = width.checked_add(1)?;
    }
    signed_input.then_some(width)
}

fn is_unchecked_direct_eof_echo(artifact: &Artifact) -> bool {
    let [function, body, nodes @ ..] = artifact.nodes.as_slice() else {
        return false;
    };
    if function.kind != "function-declaration"
        || body.kind != "compound-statement"
        || body.parent != function.id
    {
        return false;
    }
    let mut remaining = nodes;
    let mut previous = body.span.begin.byte;
    let mut discarded_reads = 0usize;
    let mut signed_outputs = 0usize;
    // Every independent signed getchar-to-putchar output observes C's EOF
    // conversion. A finite series of such calls is no safer than one call:
    // after input exhaustion every additional output must be 0xff, not the
    // guest profile EOF word's low byte. Discarded reads may occur anywhere.
    while !remaining.is_empty() {
        if signed_outputs < MAX_ECHO_CALLS
            && let Some(width) =
                unchecked_direct_signed_output_width(remaining, body, previous)
        {
            let Some((prefix, rest)) = remaining.split_at_checked(width) else {
                return false;
            };
            let Some(output) = prefix.first() else {
                return false;
            };
            previous = output.span.end.byte;
            remaining = rest;
            signed_outputs = signed_outputs.saturating_add(1);
            continue;
        }
        // A trailing `return;` changes neither the signed getchar result
        // nor putchar's EOF conversion. Without this explicit refusal the
        // successful-byte backend can publish 0x6a instead of C's 0xff.
        // Only reject the proven direct-echo prefix; a return by itself is
        // not evidence of an observable EOF output.
        if signed_outputs > 0
            && let [last] = remaining
            && last.kind == "return-statement"
            && last.parent == body.id
            && last.span.begin.byte > previous
        {
            return true;
        }
        if discarded_reads == MAX_ECHO_CALLS {
            return false;
        }
        let Some((head, tail)) = remaining.split_first_chunk::<3>() else {
            return false;
        };
        let input = &head[0];
        if prove_input_call(head, body, previous, (input.id, body.id)).is_none()
        {
            return false;
        }
        previous = input.span.end.byte;
        remaining = tail;
        discarded_reads = discarded_reads.saturating_add(1);
    }
    signed_outputs > 0
}

// Keep the existing depth bounds even for malformed cycles or missing
// parents. These walks are only used to refuse unsupported EOF behavior.
fn parent_ids(
    index: &NodeIndex<'_>,
    start: u32,
    limit: usize,
) -> impl Iterator<Item = u32> {
    successors(Some(start), move |id| index.get(id).map(|node| node.parent))
        .take(limit)
}

fn is_signed_input(node: &Node) -> bool {
    node.kind == "call-expression"
        && node.reference.as_deref() == Some("external:getchar")
        && node.type_name.as_deref() == Some("i32")
}

fn is_output_call(node: &Node) -> bool {
    node.kind == "call-expression"
        && node.reference.as_deref() == Some("external:putchar")
}

const fn within_span(node: &Node, container: &Node) -> bool {
    node.span.begin.byte >= container.span.begin.byte
        && node.span.end.byte <= container.span.end.byte
}

fn is_loop(node: &Node) -> bool {
    matches!(
        node.kind.as_str(),
        "for-statement" | "while-statement" | "do-statement"
    )
}

fn input_inside_output(
    index: &NodeIndex<'_>,
    input: &Node,
    output: &Node,
) -> bool {
    if !is_signed_input(input) || !within_span(input, output) {
        return false;
    }
    for id in parent_ids(index, input.parent, MAX_BYTE_IDENTITY_DEPTH) {
        if id == output.id {
            return true;
        }
        if !index.get(&id).is_some_and(|node| within_span(node, output)) {
            return false;
        }
    }
    false
}

// A fresh signed getchar inside putchar can reach EOF whether the call
// stands alone, initializes or reassigns a local, or is nested in control
// flow. The successful-byte projection cannot prove C's EOF conversion.
// Conservatively refuse even in an unselected arm. Source-locked signed
// EOF specializations precede this gate.
fn is_unchecked_direct_signed_output(
    nodes: &[Node],
    index: &NodeIndex<'_>,
) -> bool {
    nodes
        .iter()
        .filter(|node| is_output_call(node))
        .any(|output| {
            nodes
                .iter()
                .any(|input| input_inside_output(index, input, output))
        })
}

fn signed_local_scope<'node>(
    index: &NodeIndex<'node>,
    local: &Node,
) -> Option<&'node Node> {
    let declaration = index.get(&local.parent)?;
    let scope = index.get(&declaration.parent).copied()?;
    (local.kind == "variable-declaration"
        && local.type_name.as_deref() == Some("i32")
        && declaration.kind == "declaration-statement"
        && scope.kind == "compound-statement")
        .then_some(scope)
}

fn is_signed_local_read(node: &Node) -> bool {
    node.kind == "declaration-reference-expression"
        && node.type_name.as_deref() == Some("i32")
}

fn alias_reads_signed_binding(
    read: &Node,
    local: &Node,
    scope: &Node,
    evidence: (&NodeIndex<'_>, &SignedBindings<'_>),
) -> bool {
    let (index, signed_inputs) = evidence;
    if !is_signed_local_read(read) || !within_span(read, local) {
        return false;
    }
    let Some(reference) = read.reference.as_deref() else {
        return false;
    };
    parent_ids(index, read.parent, MAX_NESTED_LOCAL_DEPTH)
        .any(|id| id == local.id)
        && parent_ids(index, scope.id, MAX_NESTED_LOCAL_DEPTH)
            .any(|id| signed_inputs.contains(&(id, reference)))
}

// A signed -1 result can pass through aliases and nested expressions.
// Follow Clang parent identities and spans, not adjacent node order. The
// bounded propagation only adds refusals; it never authorizes lowering.
fn propagate_signed_getchar_aliases<'node>(
    nodes: &'node [Node],
    index: &NodeIndex<'node>,
    signed_inputs: &mut SignedBindings<'node>,
) {
    for _ in 0..MAX_NESTED_LOCAL_DEPTH {
        let mut changed = false;
        for local in nodes {
            let Some(reference) = local.reference.as_deref() else {
                continue;
            };
            let Some(scope) = signed_local_scope(index, local) else {
                continue;
            };
            if signed_inputs.contains(&(scope.id, reference)) {
                continue;
            }
            if nodes.iter().any(|read| {
                alias_reads_signed_binding(
                    read,
                    local,
                    scope,
                    (index, signed_inputs),
                )
            }) {
                changed |= signed_inputs.insert((scope.id, reference));
            }
        }
        if !changed {
            break;
        }
    }
}

fn input_local_binding<'node>(
    input: &Node,
    index: &NodeIndex<'node>,
) -> Option<(u32, &'node str)> {
    // Comma initializers and other enclosing expressions may carry a
    // signed read into the declaration. Follow only bounded, containing
    // ancestors; an unused initializer remains harmless to guest output.
    let local = parent_ids(index, input.parent, MAX_NESTED_LOCAL_DEPTH)
        .map_while(|id| index.get(&id).copied())
        .take_while(|ancestor| within_span(input, ancestor))
        .find(|ancestor| ancestor.kind == "variable-declaration")?;
    let scope = signed_local_scope(index, local)?;
    let enclosed_by_control =
        parent_ids(index, scope.parent, MAX_NESTED_LOCAL_DEPTH)
            .filter_map(|id| index.get(&id).copied())
            .any(|ancestor| {
                is_loop(ancestor) || ancestor.kind == "function-declaration"
            });
    enclosed_by_control.then_some((scope.id, local.reference.as_deref()?))
}

fn output_reads_signed_binding(
    read: &Node,
    index: &NodeIndex<'_>,
    signed_inputs: &SignedBindings<'_>,
) -> bool {
    let Some(reference) = read.reference.as_deref() else {
        return false;
    };
    let enclosing_output =
        parent_ids(index, read.parent, MAX_NESTED_LOCAL_DEPTH)
            .filter_map(|id| index.get(&id).copied())
            .find(|ancestor| {
                is_output_call(ancestor) && within_span(read, ancestor)
            });
    let Some(output) = enclosing_output else {
        return false;
    };
    parent_ids(index, output.parent, MAX_NESTED_LOCAL_DEPTH)
        .filter_map(|id| index.get(&id).copied())
        .any(|ancestor| {
            ancestor.kind == "compound-statement"
                && signed_inputs.contains(&(ancestor.id, reference))
        })
}

// A bounded static unrolling does not prove signed getchar success. The
// output of a tainted local is unsafe until the full -1 domain is proved.
fn is_unchecked_counter_loop_signed_eof_output(
    nodes: &[Node],
    index: &NodeIndex<'_>,
) -> bool {
    let mut signed_inputs = nodes
        .iter()
        .filter(|node| is_signed_input(node))
        .filter_map(|input| input_local_binding(input, index))
        .collect();
    propagate_signed_getchar_aliases(nodes, index, &mut signed_inputs);
    nodes
        .iter()
        .filter(|node| is_signed_local_read(node))
        .any(|read| output_reads_signed_binding(read, index, &signed_inputs))
}

// A straight-line signed int local is just as EOF-sensitive as a direct
// putchar(getchar()). The byte-only projection can preserve an alias on the
// successful-byte domain, but it cannot convert a returned -1 to C's 0xff.
// Require pinned declaration/output ancestry; a copied alias is admitted
// only with exact original source bytes. This is a rejection proof, never a
// reason to accept a source or replace a genuine EOF guard.
fn is_unchecked_local_eof_echo(
    artifact: &Artifact,
    source: Option<&[u8]>,
) -> bool {
    let [function, body, nodes @ ..] = artifact.nodes.as_slice() else {
        return false;
    };
    if function.kind != "function-declaration"
        || body.kind != "compound-statement"
        || body.parent != function.id
    {
        return false;
    }
    // The signed local may follow source-ordered discarded getchar calls.
    // Those real guest reads do not make the later signed EOF observable
    // through the successful-u8 projection. Authenticate each complete
    // three-node Clang call before locating the declaration.
    let (local_prefix, previous) = skip_discarded_eof_prefix(nodes, body);
    let Some((declaration, remaining)) = local_prefix.split_first_chunk::<5>()
    else {
        return false;
    };
    let Some(local) =
        prove_local_declaration(declaration, body, previous, body.id)
    else {
        return false;
    };
    let [.., callee] = declaration;
    unchecked_local_output_prefix(
        body,
        source,
        local,
        (remaining, callee.id.saturating_add(1)),
    )
}

fn unchecked_local_output_prefix<'node>(
    body: &Node,
    source: Option<&[u8]>,
    mut local: LocalDeclaration<'node>,
    (mut remaining, mut expected_id): (&'node [Node], u32),
) -> bool {
    let mut previous = local.declaration_end;
    while let Some(first) = remaining.first() {
        if unchecked_direct_signed_output_width(remaining, body, previous)
            .is_some()
        {
            return true;
        }
        // Once a proven signed output is encountered, no later statement
        // can undo the already-observed wrong EOF byte. Stop at that proof.
        if prove_local_output_chain(
            remaining,
            (body, previous, expected_id, body.id),
            &local,
            source,
        )
        .is_some_and(|(width, calls)| {
            !calls.is_empty()
                && calls.len() <= MAX_ECHO_CALLS
                && remaining.get(width..).is_some()
        }) {
            return true;
        }
        let Some(witness) = source else {
            return false;
        };
        if let Some((assignment, rest)) = remaining.split_first_chunk::<5>()
            && prove_local_input_reassignment(
                assignment,
                (body, previous, body.id),
                &local,
                (witness, b';'),
            )
            .is_some()
        {
            previous = first.span.end.byte;
            remaining = rest;
            expected_id = expected_id.saturating_add(5);
            continue;
        }
        if let Some((declaration, rest)) = remaining.split_first_chunk::<4>()
            && let Some(alias) = prove_local_alias(
                declaration,
                (body, previous, body.id),
                &local,
                witness,
            )
        {
            previous = alias.declaration_end;
            local = alias;
            remaining = rest;
            expected_id = expected_id.saturating_add(4);
            continue;
        }
        return false;
    }
    false
}

// Only the signed-effect specializations may bypass this conservative gate.
// The four checks share one parsed artifact; neither structural refusal
// authorizes any guest publication when all four return false.
#[expect(
    clippy::redundant_pub_crate,
    reason = "private sibling gate; public visibility violates unreachable_pub"
)]
pub(super) fn refuses_unchecked_signed_eof(
    bytes: &[u8],
    source: Option<&[u8]>,
) -> bool {
    let Ok(artifact) = serde_json::from_slice::<Artifact>(bytes) else {
        return false;
    };
    if is_unchecked_direct_eof_echo(&artifact)
        || is_unchecked_local_eof_echo(&artifact, source)
    {
        return true;
    }
    let nodes = &artifact.nodes;
    let index: NodeIndex<'_> =
        nodes.iter().map(|node| (node.id, node)).collect();
    is_unchecked_direct_signed_output(nodes, &index)
        || is_unchecked_counter_loop_signed_eof_output(nodes, &index)
}

// Discarded reads are real guest effects; they do not make a later signed
// local's EOF result into an unsigned byte. Authenticate each call first.
fn skip_discarded_eof_prefix<'node>(
    mut remaining: &'node [Node],
    body: &Node,
) -> (&'node [Node], u32) {
    let mut previous = body.span.begin.byte;
    for _ in 0..MAX_ECHO_CALLS {
        let Some((head, tail)) = remaining.split_first_chunk::<3>() else {
            break;
        };
        let [input, ..] = head;
        let Some(call) =
            prove_input_call(head, body, previous, (input.id, body.id))
        else {
            break;
        };
        previous = call.span.end.byte;
        remaining = tail;
    }
    (remaining, previous)
}

// A source-proven getchar() is a guest effect even when its result
// is discarded. Both standalone and comma-child calls use the same exact
// three-node proof to preserve input ordering and prevent hidden effects.
fn prove_input_call<'node>(
    nodes: &'node [Node],
    body: &Node,
    previous: u32,
    identity: (u32, u32),
) -> Option<&'node Node> {
    let [call, cast, callee] = nodes else {
        return None;
    };
    let start = call.span.begin.byte;
    let line = call.span.begin.line;
    let column = call.span.begin.column;
    let end = start.checked_add(9)?;
    let source_ok = start > previous
        && start > body.span.begin.byte
        && end < body.span.end.byte
        && line > 0
        && column > 0
        && call.id == identity.0
        && call.parent == identity.1
        && call.kind == "call-expression"
        && call.type_name.as_deref() == Some("i32")
        && call.reference.as_deref() == Some("external:getchar")
        && call.operation.is_none()
        && metadata_empty(call)
        && source_word(call, start, end, line, column)
        && cast.id == call.id.checked_add(1)?
        && cast.parent == call.id
        && cast.kind == "cast-expression"
        && cast.type_name.as_deref() == Some("ptr(fn()->i32)")
        && cast.operation.as_deref() == Some("function-to-pointer")
        && cast.reference.is_none()
        && metadata_empty(cast)
        && source_word(cast, start, start.checked_add(7)?, line, column)
        && callee.id == cast.id.checked_add(1)?
        && callee.parent == cast.id
        && callee.kind == "declaration-reference-expression"
        && callee.type_name.as_deref() == Some("fn()->i32")
        && callee.reference.as_deref() == Some("external:getchar")
        && callee.operation.is_none()
        && metadata_empty(callee)
        && source_word(callee, start, start.checked_add(7)?, line, column);
    source_ok.then_some(call)
}

// Verify the pinned Clang call prefix independently of the argument grammar.
fn prove_output_call_metadata(nodes: [&Node; 3], parent: u32) -> Option<()> {
    let [call, cast, callee] = nodes;
    (call.parent == parent
        && call.kind == "call-expression"
        && call.type_name.as_deref() == Some("i32")
        && call.reference.as_deref() == Some("external:putchar")
        && call.operation.is_none()
        && metadata_empty(call)
        && cast.id == call.id.checked_add(1)?
        && cast.parent == call.id
        && cast.kind == "cast-expression"
        && cast.type_name.as_deref() == Some("ptr(fn(i32)->i32)")
        && cast.operation.as_deref() == Some("function-to-pointer")
        && cast.reference.is_none()
        && metadata_empty(cast)
        && callee.id == cast.id.checked_add(1)?
        && callee.parent == cast.id
        && callee.kind == "declaration-reference-expression"
        && callee.type_name.as_deref() == Some("fn(i32)->i32")
        && callee.reference.as_deref() == Some("external:putchar")
        && callee.operation.is_none()
        && metadata_empty(callee))
    .then_some(())
}

fn prove_output_call_prefix(
    nodes: [&Node; 3],
    parent: u32,
    position: (u32, u32, u32),
) -> Option<()> {
    prove_output_call_metadata(nodes, parent)?;
    let [_, cast, callee] = nodes;
    let (start, line, column) = position;
    let callee_end = start.checked_add(7)?;
    (source_word(cast, start, callee_end, line, column)
        && source_word(callee, start, callee_end, line, column))
    .then_some(())
}

fn prove_nested_output_prefix(
    nodes: &[Node],
    ancestry: (u32, u32),
    position: (u32, u32, u32),
    depth: usize,
) -> Option<Vec<&Node>> {
    let (expected_id, mut parent) = ancestry;
    let (start, line, column) = position;
    let mut calls = Vec::with_capacity(depth);
    for level in 0..depth {
        let offset = level.checked_mul(3)?;
        let [call, cast, callee] = nodes.get(offset..offset.checked_add(3)?)?
        else {
            return None;
        };
        let advance = u32::try_from(level).ok()?.checked_mul(8)?;
        if call.id != expected_id.checked_add(u32::try_from(offset).ok()?)? {
            return None;
        }
        prove_output_call_prefix(
            [call, cast, callee],
            parent,
            (
                start.checked_add(advance)?,
                line,
                column.checked_add(advance)?,
            ),
        )?;
        calls.push(call);
        parent = call.id;
    }
    Some(calls)
}

fn prove_nested_output_extents(
    calls: &[&Node],
    position: (u32, u32, u32),
    end: u32,
) -> Option<()> {
    let (start, line, column) = position;
    for (level, call) in calls.iter().enumerate() {
        let ordinal = u32::try_from(level).ok()?;
        let advance = ordinal.checked_mul(8)?;
        if !source_word(
            call,
            start.checked_add(advance)?,
            end.checked_sub(ordinal)?,
            line,
            column.checked_add(advance)?,
        ) {
            return None;
        }
    }
    Some(())
}

fn valid_parenthesized_child(paren: &Node, parent: u32) -> Option<bool> {
    Some(
        paren.id == parent.checked_add(1)?
            && paren.parent == parent
            && paren.kind == "parenthesized-expression"
            && paren.type_name.as_deref() == Some("i32")
            && paren.reference.is_none()
            && paren.operation.is_none()
            && metadata_empty(paren),
    )
}

fn valid_comma_expression(comma: &Node, parent: u32) -> bool {
    comma.parent == parent
        && comma.kind == "binary-expression"
        && comma.type_name.as_deref() == Some("i32")
        && comma.operation.as_deref() == Some(",")
        && comma.reference.is_none()
        && metadata_empty(comma)
}

fn prove_comma_output_prefix(nodes: &[Node], parent: u32) -> Option<()> {
    let [output, cast, callee, paren, comma, ..] = nodes else {
        return None;
    };
    prove_output_call_metadata([output, cast, callee], parent)?;
    (paren.id == callee.id.checked_add(1)?
        && paren.parent == output.id
        && paren.kind == "parenthesized-expression"
        && paren.type_name.as_deref() == Some("i32")
        && paren.reference.is_none()
        && paren.operation.is_none()
        && metadata_empty(paren)
        && comma.id == paren.id.checked_add(1)?)
    .then_some(())
}

fn prove_comma_output_spelling(
    source: Option<&[u8]>,
    start: u32,
    end: u32,
) -> Option<()> {
    if let Some(witness) = source {
        let begin = usize::try_from(start).ok()?;
        let close = usize::try_from(end).ok()?;
        if witness.get(begin..begin.checked_add(9)?) != Some(b"putchar((")
            || witness.get(close.checked_sub(2)?..close) != Some(b"))")
        {
            return None;
        }
    }
    Some(())
}

// The value of an entire comma expression is its rightmost successful
// input or putchar return. Every earlier operand is evaluated in the guest,
// and the enclosing putchar writes the last live byte one more time.
fn prove_comma_output_effects<'node>(
    nodes: &'node [Node],
    scope: (&Node, u32, u32, u32),
    local: Option<&LocalDeclaration<'node>>,
    source: Option<&[u8]>,
) -> Option<CommaOutputProof<'node>> {
    let (body, previous, expected_id, parent) = scope;
    let [output, cast, callee, paren, comma, ..] = nodes else {
        return None;
    };
    prove_comma_output_prefix(nodes, parent)?;
    let start = output.span.begin.byte;
    let line = output.span.begin.line;
    let column = output.span.begin.column;
    if start <= previous
        || start <= body.span.begin.byte
        || line == 0
        || column == 0
        || output.id != expected_id
    {
        return None;
    }
    let (comma_width, effects, last_end) = prove_discarded_comma_effects(
        nodes.get(4..)?,
        (body, previous, comma.id, paren.id),
        local,
        source,
    )?;
    let end = last_end.checked_add(2)?;
    let width = 4usize.checked_add(comma_width)?;
    prove_comma_output_spelling(source, start, end)?;
    if end >= body.span.end.byte
        || !source_word(output, start, end, line, column)
        || !source_word(cast, start, start.checked_add(7)?, line, column)
        || !source_word(callee, start, start.checked_add(7)?, line, column)
        || !source_word(
            paren,
            start.checked_add(8)?,
            last_end.checked_add(1)?,
            line,
            column.checked_add(8)?,
        )
        || comma.span.begin.byte != start.checked_add(9)?
    {
        return None;
    }
    Some((width, effects, output))
}

fn prove_comma_rebind_ids(
    [comma, assignment, input_callee, local_cast]: [&Node; 4],
) -> Option<()> {
    (assignment.id == comma.id.checked_add(1)?
        && input_callee.id == assignment.id.checked_add(4)?
        && local_cast.id == input_callee.id.checked_add(1)?)
    .then_some(())
}

fn prove_comma_assigned_extent(
    [output, paren, comma]: [&Node; 3],
    (start, end, line, column): (u32, u32, u32, u32),
    (assign_start, read_end): (u32, u32),
) -> Option<()> {
    (source_word(output, start, end, line, column)
        && source_word(
            paren,
            start.checked_add(8)?,
            end.checked_sub(1)?,
            line,
            column.checked_add(8)?,
        )
        && valid_comma_expression(comma, paren.id)
        && source_word(
            comma,
            assign_start,
            read_end,
            line,
            column.checked_add(9)?,
        ))
    .then_some(())
}

// C evaluates the left operand of this comma before reading the right.
// A successful `NAME = getchar()` rebinds the same source local that the
// outer putchar then reads. The target can replay this with one guest input
// and one output without ever recovering the overwritten prior byte.
#[expect(
    clippy::too_many_lines,
    reason = "the full comma assignment and output ancestry is one source proof"
)]
fn prove_comma_assigned_output<'node>(
    nodes: &'node [Node],
    scope: (&Node, u32, u32),
    local: &LocalDeclaration<'_>,
    source: &[u8],
) -> Option<(&'node Node, &'node Node)> {
    let (body, previous, parent) = scope;
    let [
        output,
        output_cast,
        output_callee,
        paren,
        comma,
        assignment,
        _,
        _,
        _,
        input_callee,
        local_cast,
        _,
        ..,
    ] = nodes
    else {
        return None;
    };
    prove_comma_output_prefix(nodes, parent)?;
    let start = output.span.begin.byte;
    let line = output.span.begin.line;
    let column = output.span.begin.column;
    let name_width = u32::try_from(local.name.len()).ok()?;
    let assign_start = start.checked_add(9)?;
    let assign_end = assign_start.checked_add(name_width)?.checked_add(12)?;
    let read_start = assign_end.checked_add(2)?;
    let read_end = read_start.checked_add(name_width)?;
    let end = read_end.checked_add(2)?;
    let spelling =
        format!("putchar(({} = getchar(), {}));", local.name, local.name);
    prove_delimited_spelling(source, start, end, &spelling)?;
    prove_output_call_prefix(
        [output, output_cast, output_callee],
        parent,
        (start, line, column),
    )?;
    follows_local_declaration(
        local,
        (body, previous),
        (start, end, line, column),
    )
    .then_some(())?;
    prove_comma_assigned_extent(
        [output, paren, comma],
        (start, end, line, column),
        (assign_start, read_end),
    )?;
    prove_comma_rebind_ids([comma, assignment, input_callee, local_cast])?;
    let read = prove_local_input_reassignment(
        nodes.get(5..10)?,
        (body, previous, comma.id),
        local,
        (source, b','),
    )?;
    let value = prove_comma_local_value(
        nodes.get(10..12)?,
        (body, assign_end, local_cast.id, comma.id),
        local,
    )?;
    (assignment.span.begin.byte == assign_start
        && assignment.span.end.byte == assign_end
        && value.span.end.byte == read_end)
        .then_some((read, output))
}

// A resident read is exactly one lvalue-to-rvalue conversion and its
// source-bound reference. Its containing expression proves the coordinates
// and preorder position independently.
fn prove_bound_local_read(
    nodes: [&Node; 2],
    ancestry: (u32, u32),
    local: &LocalDeclaration<'_>,
    extent: (u32, u32, u32, u32),
) -> Option<()> {
    let [cast, reference] = nodes;
    let (expected_id, parent) = ancestry;
    let (start, end, line, column) = extent;
    (cast.id == expected_id
        && cast.parent == parent
        && cast.kind == "cast-expression"
        && cast.type_name.as_deref() == Some("i32")
        && cast.operation.as_deref() == Some("lvalue-to-rvalue")
        && cast.reference.is_none()
        && metadata_empty(cast)
        && source_word(cast, start, end, line, column)
        && reference.id == cast.id.checked_add(1)?
        && reference.parent == cast.id
        && reference.kind == "declaration-reference-expression"
        && reference.type_name.as_deref() == Some("i32")
        && reference.reference.as_deref()
            == Some(local.variable_reference.as_str())
        && reference.operation.is_none()
        && metadata_empty(reference)
        && source_word(reference, start, end, line, column))
    .then_some(())
}

// Pure local operands have no new guest input or output effect. Both Clang
// nodes must denote the current source-proven local and the same C extent.
fn prove_comma_local_value<'node>(
    nodes: &'node [Node],
    scope: (&Node, u32, u32, u32),
    local: &LocalDeclaration<'_>,
) -> Option<&'node Node> {
    let (body, previous, expected_id, parent) = scope;
    let [cast, reference] = nodes else {
        return None;
    };
    let start = cast.span.begin.byte;
    let end = start.checked_add(u32::try_from(local.name.len()).ok()?)?;
    let line = cast.span.begin.line;
    let column = cast.span.begin.column;
    prove_bound_local_read(
        [cast, reference],
        (expected_id, parent),
        local,
        (start, end, line, column),
    )?;
    (start > previous
        && start > local.declaration_end
        && end < body.span.end.byte
        && line > local.line)
        .then_some(cast)
}

// The terminal delimiter depends on the enclosing statement, not on the
// AST's advertised assignment kind. Keep that source check independent.
fn comma_assignment_terminator(
    operand: &CommaOperand<'_, '_>,
    leaf: &Node,
) -> Option<u8> {
    if !operand.last {
        return Some(b',');
    }
    match operand
        .source?
        .get(usize::try_from(leaf.span.end.byte).ok()?)?
    {
        b')' => Some(b')'),
        b';' => Some(b';'),
        _ => None,
    }
}

fn prove_comma_assignment<'node>(
    operand: &CommaOperand<'node, '_>,
    leaf: &'node Node,
) -> Option<(usize, CommaEffect<'node>)> {
    let local = operand.local?;
    let witness = operand.source?;
    let terminator = comma_assignment_terminator(operand, leaf)?;
    let scope = (operand.body, operand.previous, operand.parent);
    let (width, value, outputs) = if let Some(read) =
        prove_local_input_reassignment(
            operand.nodes.get(..5)?,
            scope,
            local,
            (witness, terminator),
        ) {
        (5, CommaValue::ReadAndRebind(read), Vec::new())
    } else if let Some((width, read, outputs)) =
        prove_output_return_reassignment(
            operand.nodes,
            scope,
            local,
            (witness, terminator),
        )
    {
        (width, CommaValue::ReadAndRebind(read), outputs)
    } else {
        // A stale C local cannot be recovered by reassigning its output.
        operand.local_is_live.then_some(())?;
        let (width, outputs) = prove_resident_output_return_reassignment(
            operand.nodes,
            scope,
            local,
            (witness, terminator),
        )?;
        (width, CommaValue::ResidentAndRebind, outputs)
    };
    Some((width, CommaEffect {
        extent: leaf,
        outputs,
        value,
    }))
}

fn prove_comma_output_operand<'node>(
    operand: &CommaOperand<'node, '_>,
) -> Option<(usize, CommaEffect<'node>)> {
    if let Some(local) = operand.local
        && let Some(witness) = operand.source
        && let Some(slice) = operand.nodes.get(..8)
        && let Some((read, output)) = prove_output_input_assignment(
            slice,
            (operand.body, operand.previous, operand.parent),
            local,
            (
                witness,
                if operand.last {
                    b')'
                } else {
                    b','
                },
            ),
        )
    {
        return Some((8, CommaEffect {
            extent: output,
            outputs: vec![output],
            value: CommaValue::ReadAndRebind(read),
        }));
    }
    if operand.local_is_live
        && let Some(local) = operand.local
        && let Some((width, calls)) = prove_local_output_chain(
            operand.nodes,
            (
                operand.body,
                operand.previous,
                operand.expected_id,
                operand.parent,
            ),
            local,
            operand.source,
        )
    {
        return Some((width, CommaEffect {
            extent: *calls.first()?,
            outputs: calls,
            value: CommaValue::Resident,
        }));
    }
    let (width, input, calls) = super::nested_byte_echo::nested_call_in_parent(
        operand.nodes,
        operand.body,
        operand.previous,
        operand.expected_id,
        operand.parent,
    )?;
    Some((width, CommaEffect {
        extent: *calls.first()?,
        outputs: calls,
        value: CommaValue::Read(input),
    }))
}

fn prove_comma_operand<'node>(
    operand: &CommaOperand<'node, '_>,
) -> Option<(usize, CommaEffect<'node>)> {
    let leaf = operand.nodes.first()?;
    if leaf.kind == "binary-expression"
        && leaf.operation.as_deref() == Some("=")
    {
        return prove_comma_assignment(operand, leaf);
    }
    if leaf.reference.as_deref() == Some("external:putchar") {
        return prove_comma_output_operand(operand);
    }
    if leaf.kind == "cast-expression" {
        let local = operand.local.filter(|_| operand.local_is_live)?;
        let extent = prove_comma_local_value(
            operand.nodes.get(..2)?,
            (
                operand.body,
                operand.previous,
                operand.expected_id,
                operand.parent,
            ),
            local,
        )?;
        return Some((2, CommaEffect {
            extent,
            outputs: Vec::new(),
            value: CommaValue::Resident,
        }));
    }
    let input = prove_input_call(
        operand.nodes.get(..3)?,
        operand.body,
        operand.previous,
        (operand.expected_id, operand.parent),
    )?;
    Some((3, CommaEffect {
        extent: input,
        outputs: Vec::new(),
        value: CommaValue::Read(input),
    }))
}

// Every binary node is the left child of the previous comma, except the
// outermost root. This is distinct from the source extent of each operand.
fn prove_comma_spine<'node>(
    nodes: &'node [Node],
    scope: (&Node, u32, u32, u32),
) -> Option<&'node [Node]> {
    let (body, previous, expected_id, first_parent) = scope;
    let binary_count = nodes
        .iter()
        .take(16)
        .take_while(|node| {
            node.kind == "binary-expression"
                && node.operation.as_deref() == Some(",")
        })
        .count();
    if binary_count == 0 || binary_count >= 16 {
        return None;
    }
    let binary_nodes = nodes.get(..binary_count)?;
    let first = binary_nodes.first()?;
    if first.span.begin.byte <= previous
        || first.span.begin.byte <= body.span.begin.byte
        || first.span.begin.line == 0
        || first.span.begin.column == 0
    {
        return None;
    }
    let mut parent = first_parent;
    for (index, node) in binary_nodes.iter().enumerate() {
        if node.id != expected_id.checked_add(u32::try_from(index).ok()?)?
            || node.parent != parent
            || node.kind != "binary-expression"
            || node.type_name.as_deref() != Some("i32")
            || node.operation.as_deref() != Some(",")
            || node.reference.is_some()
            || !metadata_empty(node)
        {
            return None;
        }
        parent = node.id;
    }
    Some(binary_nodes)
}

fn prove_comma_extent(
    extent: &Node,
    operand: &CommaOperand<'_, '_>,
    first: &Node,
    index: usize,
) -> Option<()> {
    if index > 0
        && let Some(witness) = operand.source
    {
        let begin = usize::try_from(operand.previous).ok()?;
        let end = usize::try_from(extent.span.begin.byte).ok()?;
        if !matches!(witness.get(begin..end), Some(b"," | b", ")) {
            return None;
        }
    }
    let start = first.span.begin.byte;
    let line = first.span.begin.line;
    let column = first.span.begin.column;
    (extent.id == operand.expected_id
        && extent.span.begin.line == line
        && extent.span.end.line == line
        && extent.span.begin.column
            == column
                .checked_add(extent.span.begin.byte.checked_sub(start)?)?
        && (index == 0
            || matches!(
                extent.span.begin.byte.checked_sub(operand.previous)?,
                1 | 2
            )))
    .then_some(())
}

fn prove_comma_spine_extents(
    binary_nodes: &[Node],
    effects: &[CommaEffect<'_>],
) -> Option<()> {
    let first = binary_nodes.first()?;
    for (index, binary) in binary_nodes.iter().enumerate() {
        let right = effects.get(binary_nodes.len().checked_sub(index)?)?;
        if !source_word(
            binary,
            first.span.begin.byte,
            right.extent.span.end.byte,
            first.span.begin.line,
            first.span.begin.column,
        ) {
            return None;
        }
    }
    Some(())
}

fn comma_operand_parent(binary_nodes: &[Node], index: usize) -> Option<u32> {
    let parent = if index < 2 {
        binary_nodes.last()?
    } else {
        binary_nodes.get(binary_nodes.len().checked_sub(index)?)?
    };
    Some(parent.id)
}

// A left-associative C comma chain executes every operand, including
// discarded putchar(getchar()) results. The bounded grammar checks every
// call, source byte and Clang ancestor before admitting its guest effects.
fn prove_discarded_comma_effects<'node>(
    nodes: &'node [Node],
    scope: (&Node, u32, u32, u32),
    local: Option<&LocalDeclaration<'node>>,
    source: Option<&[u8]>,
) -> Option<CommaEffectsProof<'node>> {
    let (body, previous, expected_id, _) = scope;
    let binary_nodes = prove_comma_spine(nodes, scope)?;
    let binary_count = binary_nodes.len();
    let first = binary_nodes.first()?;
    let operand_count = binary_count.checked_add(1)?;
    let mut effects = Vec::with_capacity(operand_count);
    let mut cursor = binary_count;
    let mut last_end = previous;
    let mut local_is_live = local.is_some();
    for index in 0..operand_count {
        let parent = comma_operand_parent(binary_nodes, index)?;
        let operand = CommaOperand {
            body,
            expected_id: expected_id
                .checked_add(u32::try_from(cursor).ok()?)?,
            last: index.checked_add(1)? == operand_count,
            local,
            local_is_live,
            nodes: nodes.get(cursor..)?,
            parent,
            previous: last_end,
            source,
        };
        let (width, effect) = prove_comma_operand(&operand)?;
        prove_comma_extent(effect.extent, &operand, first, index)?;
        cursor = cursor.checked_add(width)?;
        last_end = effect.extent.span.end.byte;
        local_is_live = effect.value.assigns_local()
            || (effect.value.input().is_none() && local_is_live);
        effects.push(effect);
    }
    prove_comma_spine_extents(binary_nodes, &effects)?;
    if let Some(witness) = source
        && !source_identifiers_match(nodes.get(..cursor)?, witness)
    {
        return None;
    }
    Some((cursor, effects, last_end))
}

fn valid_statement_node(node: &Node, id: u32, parent: u32, kind: &str) -> bool {
    node.id == id
        && node.parent == parent
        && node.kind == kind
        && node.type_name.is_none()
        && node.reference.is_none()
        && node.operation.is_none()
        && metadata_empty(node)
}

fn valid_declaration_statement(node: &Node, parent: u32) -> bool {
    node.parent == parent
        && node.kind == "declaration-statement"
        && node.type_name.is_none()
        && node.reference.is_none()
        && node.operation.is_none()
        && metadata_empty(node)
}

fn valid_local_variable(
    variable: &Node,
    declaration: &Node,
    reference: &str,
    input_end: u32,
) -> bool {
    variable.id == declaration.id.saturating_add(1)
        && variable.parent == declaration.id
        && variable.kind == "variable-declaration"
        && variable.type_name.as_deref() == Some("i32")
        && variable.reference.as_deref() == Some(reference)
        && variable.definition.as_deref() == Some("definition")
        && variable.linkage.as_deref() == Some("none")
        && variable.storage_class.as_deref() == Some("none")
        && matches!(
            variable.storage_duration,
            Some(super::StorageDuration::Automatic)
        )
        && variable.inline_specified.is_none()
        && variable.operation.is_none()
        && variable.literal.is_none()
        && variable.constant_integer.is_none()
        && source_word(
            variable,
            declaration.span.begin.byte,
            input_end,
            declaration.span.begin.line,
            declaration.span.begin.column,
        )
}

fn valid_local_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .next()
            .is_some_and(|byte| byte.is_ascii_alphabetic() || byte == b'_')
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

// A borrowed outer byte has no local initializer inside the counted loop.
// Verify that each Clang name reference actually occurs in the caller-checked
// original C source, not just at a compatible normalized AST byte extent.
fn source_identifiers_match(nodes: &[Node], source: &[u8]) -> bool {
    nodes
        .iter()
        .filter(|node| node.kind == "declaration-reference-expression")
        .all(|node| {
            let Some(reference) = node.reference.as_deref() else {
                return false;
            };
            let resolved_name =
                reference.strip_prefix("external:").or_else(|| {
                    reference.split_once('@').map(|(name, _offset)| name)
                });
            let Some(name) = resolved_name else {
                return false;
            };
            let (Ok(start), Ok(end)) = (
                usize::try_from(node.span.begin.byte),
                usize::try_from(node.span.end.byte),
            ) else {
                return false;
            };
            valid_local_name(name)
                && source.get(start..end) == Some(name.as_bytes())
        })
}

#[expect(
    clippy::too_many_lines,
    reason = "check all five pinned Clang declaration nodes atomically"
)]
fn prove_local_declaration<'node>(
    nodes: &'node [Node],
    body: &Node,
    previous: u32,
    parent: u32,
) -> Option<LocalDeclaration<'node>> {
    let [declaration, variable, input, input_cast, input_callee] = nodes else {
        return None;
    };
    let start = declaration.span.begin.byte;
    let line = declaration.span.begin.line;
    let column = declaration.span.begin.column;
    let name = variable.name.as_deref()?;
    if !valid_local_name(name) {
        return None;
    }
    let name_len = u32::try_from(name.len()).ok()?;
    let name_start = start.checked_add(4)?;
    let input_start = name_start.checked_add(name_len)?.checked_add(3)?;
    let input_end = input_start.checked_add(9)?;
    let variable_reference = format!("{name}@{name_start}");
    let source_ok = start > previous
        && start > body.span.begin.byte
        && input_end < body.span.end.byte
        && declaration.parent == parent
        && declaration.kind == "declaration-statement"
        && declaration.type_name.is_none()
        && declaration.reference.is_none()
        && declaration.operation.is_none()
        && metadata_empty(declaration)
        && source_word(
            declaration,
            start,
            input_end.checked_add(1)?,
            line,
            column,
        )
        && valid_local_variable(
            variable,
            declaration,
            &variable_reference,
            input_end,
        )
        && input.id == variable.id.checked_add(1)?
        && input.parent == variable.id
        && input.kind == "call-expression"
        && input.type_name.as_deref() == Some("i32")
        && input.reference.as_deref() == Some("external:getchar")
        && input.operation.is_none()
        && metadata_empty(input)
        && source_word(
            input,
            input_start,
            input_end,
            line,
            column.checked_add(input_start.checked_sub(start)?)?,
        )
        && input_cast.id == input.id.checked_add(1)?
        && input_cast.parent == input.id
        && input_cast.kind == "cast-expression"
        && input_cast.type_name.as_deref() == Some("ptr(fn()->i32)")
        && input_cast.operation.as_deref() == Some("function-to-pointer")
        && input_cast.reference.is_none()
        && metadata_empty(input_cast)
        && source_word(
            input_cast,
            input_start,
            input_start.checked_add(7)?,
            line,
            column.checked_add(input_start.checked_sub(start)?)?,
        )
        && input_callee.id == input_cast.id.checked_add(1)?
        && input_callee.parent == input_cast.id
        && input_callee.kind == "declaration-reference-expression"
        && input_callee.type_name.as_deref() == Some("fn()->i32")
        && input_callee.reference.as_deref() == Some("external:getchar")
        && input_callee.operation.is_none()
        && metadata_empty(input_callee)
        && source_word(
            input_callee,
            input_start,
            input_start.checked_add(7)?,
            line,
            column.checked_add(input_start.checked_sub(start)?)?,
        );
    source_ok.then_some(LocalDeclaration {
        declaration_end: declaration.span.end.byte,
        input,
        line,
        name,
        variable_reference,
    })
}

// A successful output-call return can initialize a new C local, not only
// reassign an existing one. Prove the full source declaration and every
// normalized nested call before emitting a guest input and its writes.
// The fresh byte becomes the resident local; no older byte is restored.
#[expect(
    clippy::too_many_lines,
    reason = "the source declaration and nested call ancestry form one proof"
)]
fn prove_output_return_declaration<'node>(
    nodes: &'node [Node],
    scope: (&Node, u32, u32),
    source: &[u8],
) -> Option<LocalOutputProof<'node>> {
    let (body, previous, _parent) = scope;
    let [declaration, variable, output, ..] = nodes else {
        return None;
    };
    let name = variable.name.as_deref()?;
    if !valid_local_name(name) {
        return None;
    }
    let start = declaration.span.begin.byte;
    let line = declaration.span.begin.line;
    let column = declaration.span.begin.column;
    let name_start = start.checked_add(4)?;
    let output_start = name_start
        .checked_add(u32::try_from(name.len()).ok()?)?
        .checked_add(3)?;
    let local_reference = format!("{name}@{name_start}");
    let (call_width, read, calls) =
        super::nested_byte_echo::nested_call_in_parent(
            nodes.get(2..)?,
            body,
            previous,
            output.id,
            variable.id,
        )?;
    let depth = u32::try_from(calls.len()).ok()?;
    let end = output_start
        .checked_add(9)?
        .checked_add(depth.checked_mul(9)?)?;
    let spelling = format!(
        "int {name} = {}getchar(){};",
        "putchar(".repeat(calls.len()),
        ")".repeat(calls.len())
    );
    prove_delimited_spelling(source, start, end, &spelling)?;
    if !valid_local_declaration_start(declaration, scope)
        || end >= body.span.end.byte
        || !source_word(declaration, start, end.checked_add(1)?, line, column)
        || !valid_local_variable(variable, declaration, &local_reference, end)
        || output.id != variable.id.checked_add(1)?
        || output.span.end.byte != end
        || !node_starts_at(
            output,
            (
                output_start,
                line,
                column.checked_add(output_start.checked_sub(start)?)?,
            ),
        )
    {
        return None;
    }
    Some((
        LocalDeclaration {
            declaration_end: declaration.span.end.byte,
            input: read,
            line,
            name,
            variable_reference: local_reference,
        },
        call_width.checked_add(2)?,
        calls,
    ))
}

// A comma initializer is a C sequence: each left operand has its own guest
// effects and only the rightmost result initializes the new source local.
fn valid_comma_initializer_extent(
    [paren, comma]: [&Node; 2],
    (start, end, line, column): (u32, u32, u32, u32),
) -> Option<bool> {
    Some(
        source_word(paren, start, end, line, column)
            && comma.span.begin.byte == start.checked_add(1)?
            && comma.span.end.byte == end.checked_sub(1)?,
    )
}

// The verified source hash alone does not bind a normalized call to the
// corresponding C token. Require every comma operand and separator to have
// the exact effectful C spelling asserted by the Clang subtree.
fn prove_comma_initializer_spelling(
    effects: &[CommaEffect<'_>],
    name: &str,
    source: &[u8],
    (start, end): (u32, u32),
) -> Option<()> {
    let operands = effects
        .iter()
        .map(|effect| {
            format!(
                "{}getchar(){}",
                "putchar(".repeat(effect.outputs.len()),
                ")".repeat(effect.outputs.len())
            )
        })
        .collect::<Vec<_>>();
    let spelling = format!("int {name} = ({});", operands.join(", "));
    prove_delimited_spelling(source, start, end, &spelling)
}

fn prove_comma_declaration_extent(
    [declaration, variable, paren, comma]: [&Node; 4],
    (start, end, line, column): (u32, u32, u32, u32),
    (body, expression_start, reference): (&Node, u32, &str),
) -> Option<()> {
    (end < body.span.end.byte
        && source_word(declaration, start, end.checked_add(1)?, line, column)
        && valid_local_variable(variable, declaration, reference, end)
        && valid_comma_initializer_extent(
            [paren, comma],
            (
                expression_start,
                end,
                line,
                column.checked_add(expression_start.checked_sub(start)?)?,
            ),
        )?)
    .then_some(())
}

// This grammar deliberately accepts only fresh getchar() inputs, optionally
// wrapped in successful putchar() calls. Reading a stale C local would require
// storage this accumulator-only backend cannot provide.
fn prove_comma_local_declaration<'node>(
    nodes: &'node [Node],
    scope: (&Node, u32, u32),
    source: &[u8],
) -> Option<LocalCommaProof<'node>> {
    let (body, previous, _parent) = scope;
    let [declaration, variable, paren, comma, ..] = nodes else {
        return None;
    };
    let name = variable.name.as_deref()?;
    if !valid_local_name(name) {
        return None;
    }
    let start = declaration.span.begin.byte;
    let line = declaration.span.begin.line;
    let column = declaration.span.begin.column;
    let name_start = start.checked_add(4)?;
    let expression_start = name_start
        .checked_add(u32::try_from(name.len()).ok()?)?
        .checked_add(3)?;
    let local_reference = format!("{name}@{name_start}");
    if !valid_local_declaration_start(declaration, scope)
        || !valid_parenthesized_child(paren, variable.id)?
        || comma.id != paren.id.checked_add(1)?
    {
        return None;
    }
    let (comma_width, effects, last_end) = prove_discarded_comma_effects(
        nodes.get(3..)?,
        (body, previous, comma.id, paren.id),
        None,
        Some(source),
    )?;
    let end = last_end.checked_add(1)?;
    prove_comma_declaration_extent(
        [declaration, variable, paren, comma],
        (start, end, line, column),
        (body, expression_start, &local_reference),
    )?;
    prove_comma_initializer_spelling(&effects, name, source, (start, end))?;
    let input = effects.last()?.value.input()?;
    Some((
        LocalDeclaration {
            declaration_end: declaration.span.end.byte,
            input,
            line,
            name,
            variable_reference: local_reference,
        },
        comma_width.checked_add(3)?,
        effects,
    ))
}

// An assignment into an already authenticated C local may discard several
// ordered guest inputs/writes before retaining only its last comma operand.
// Prove every node and the exact original C expression: a fresh guest read
// cannot reconstruct old C storage, and the destination may previously be
// stale.
#[expect(
    clippy::too_many_lines,
    reason = "authenticate the entire comma assignment and each guest effect"
)]
fn prove_comma_local_reassignment<'node>(
    nodes: &'node [Node],
    scope: (&Node, u32, u32),
    local: &LocalDeclaration<'_>,
    source: &[u8],
) -> Option<CommaEffectsProof<'node>> {
    let (body, previous, parent) = scope;
    let [assignment, destination, paren, comma, ..] = nodes else {
        return None;
    };
    let start = assignment.span.begin.byte;
    let line = assignment.span.begin.line;
    let column = assignment.span.begin.column;
    let name_end = start.checked_add(u32::try_from(local.name.len()).ok()?)?;
    let expression_start = name_end.checked_add(3)?;
    if start <= previous
        || start <= local.declaration_end
        || start <= body.span.begin.byte
        || line <= local.line
        || column == 0
        || assignment.parent != parent
        || assignment.kind != "binary-expression"
        || assignment.type_name.as_deref() != Some("i32")
        || assignment.operation.as_deref() != Some("=")
        || assignment.reference.is_some()
        || !metadata_empty(assignment)
        || destination.id != assignment.id.checked_add(1)?
        || destination.parent != assignment.id
        || destination.kind != "declaration-reference-expression"
        || destination.type_name.as_deref() != Some("i32")
        || destination.reference.as_deref()
            != Some(local.variable_reference.as_str())
        || destination.operation.is_some()
        || !metadata_empty(destination)
        || !source_word(destination, start, name_end, line, column)
        || paren.id != destination.id.checked_add(1)?
        || paren.parent != assignment.id
        || paren.kind != "parenthesized-expression"
        || paren.type_name.as_deref() != Some("i32")
        || paren.reference.is_some()
        || paren.operation.is_some()
        || !metadata_empty(paren)
        || comma.id != paren.id.checked_add(1)?
    {
        return None;
    }
    let (comma_width, effects, last_end) = prove_discarded_comma_effects(
        nodes.get(3..)?,
        (body, previous, comma.id, paren.id),
        None,
        Some(source),
    )?;
    let end = last_end.checked_add(1)?;
    if end >= body.span.end.byte
        || !source_word(assignment, start, end, line, column)
        || !source_word(
            paren,
            expression_start,
            end,
            line,
            column.checked_add(expression_start.checked_sub(start)?)?,
        )
        || comma.span.begin.byte != expression_start.checked_add(1)?
        || comma.span.end.byte != last_end
    {
        return None;
    }
    let operands = effects
        .iter()
        .map(|effect| {
            format!(
                "{}getchar(){}",
                "putchar(".repeat(effect.outputs.len()),
                ")".repeat(effect.outputs.len())
            )
        })
        .collect::<Vec<_>>();
    let spelling = format!("{} = ({});", local.name, operands.join(", "));
    if source.get(
        usize::try_from(start).ok()?
            ..usize::try_from(end.checked_add(1)?).ok()?,
    ) != Some(spelling.as_bytes())
    {
        return None;
    }
    Some((comma_width.checked_add(3)?, effects, end))
}

// A plain C `int alias = live;` copies the currently resident input byte.
// It creates a new source binding but no guest instruction or host-time byte.
// Requiring original source bytes prevents a forged normalized AST from
// asserting an identity copy where the C expression performs other work.
#[expect(
    clippy::too_many_lines,
    reason = "authenticate every bound C alias node and its source spelling"
)]
fn prove_local_alias<'node>(
    nodes: &'node [Node],
    scope: (&Node, u32, u32),
    bound_local: &LocalDeclaration<'node>,
    source: &[u8],
) -> Option<LocalDeclaration<'node>> {
    let (body, previous, parent) = scope;
    let [declaration, variable, cast, reference] = nodes else {
        return None;
    };
    let name = variable.name.as_deref()?;
    if !valid_local_name(name) || name == bound_local.name {
        return None;
    }
    let start = declaration.span.begin.byte;
    let line = declaration.span.begin.line;
    let column = declaration.span.begin.column;
    let name_start = start.checked_add(4)?;
    let value_start = name_start
        .checked_add(u32::try_from(name.len()).ok()?)?
        .checked_add(3)?;
    let end =
        value_start.checked_add(u32::try_from(bound_local.name.len()).ok()?)?;
    let alias_reference = format!("{name}@{name_start}");
    let spelling = format!("int {name} = {};", bound_local.name);
    if source.get(
        usize::try_from(start).ok()?
            ..usize::try_from(end.checked_add(1)?).ok()?,
    ) != Some(spelling.as_bytes())
    {
        return None;
    }
    let verified = start > previous
        && start > bound_local.declaration_end
        && end < body.span.end.byte
        && line > bound_local.line
        && column > 0
        && declaration.parent == parent
        && declaration.kind == "declaration-statement"
        && declaration.type_name.is_none()
        && declaration.reference.is_none()
        && declaration.operation.is_none()
        && metadata_empty(declaration)
        && source_word(declaration, start, end.checked_add(1)?, line, column)
        && valid_local_variable(variable, declaration, &alias_reference, end)
        && cast.id == variable.id.checked_add(1)?
        && cast.parent == variable.id
        && cast.kind == "cast-expression"
        && cast.type_name.as_deref() == Some("i32")
        && cast.operation.as_deref() == Some("lvalue-to-rvalue")
        && cast.reference.is_none()
        && metadata_empty(cast)
        && source_word(
            cast,
            value_start,
            end,
            line,
            column.checked_add(value_start.checked_sub(start)?)?,
        )
        && reference.id == cast.id.checked_add(1)?
        && reference.parent == cast.id
        && reference.kind == "declaration-reference-expression"
        && reference.type_name.as_deref() == Some("i32")
        && reference.reference.as_deref()
            == Some(bound_local.variable_reference.as_str())
        && reference.operation.is_none()
        && metadata_empty(reference)
        && source_word(
            reference,
            value_start,
            end,
            line,
            column.checked_add(value_start.checked_sub(start)?)?,
        );
    verified.then_some(LocalDeclaration {
        declaration_end: declaration.span.end.byte,
        input: bound_local.input,
        line,
        name,
        variable_reference: alias_reference,
    })
}

// The destination of a source-local assignment must bind the precise
// declaration, independently of the expression whose value is assigned.
fn prove_local_assignment_prefix(
    nodes: [&Node; 2],
    parent: u32,
    local: &LocalDeclaration<'_>,
    extent: (u32, u32, u32, u32),
) -> Option<()> {
    let [assignment, destination] = nodes;
    let (start, end, line, column) = extent;
    let name_end = start.checked_add(u32::try_from(local.name.len()).ok()?)?;
    (assignment.parent == parent
        && assignment.kind == "binary-expression"
        && assignment.type_name.as_deref() == Some("i32")
        && assignment.operation.as_deref() == Some("=")
        && assignment.reference.is_none()
        && metadata_empty(assignment)
        && source_word(assignment, start, end, line, column)
        && destination.id == assignment.id.checked_add(1)?
        && destination.parent == assignment.id
        && destination.kind == "declaration-reference-expression"
        && destination.type_name.as_deref() == Some("i32")
        && destination.reference.as_deref()
            == Some(local.variable_reference.as_str())
        && destination.operation.is_none()
        && metadata_empty(destination)
        && source_word(destination, start, name_end, line, column))
    .then_some(())
}

fn valid_local_declaration_start(
    declaration: &Node,
    scope: (&Node, u32, u32),
) -> bool {
    let (body, previous, parent) = scope;
    let start = &declaration.span.begin;
    start.byte > previous
        && start.byte > body.span.begin.byte
        && start.line != 0
        && start.column != 0
        && valid_declaration_statement(declaration, parent)
}

const fn follows_local_declaration(
    local: &LocalDeclaration<'_>,
    scope: (&Node, u32),
    extent: (u32, u32, u32, u32),
) -> bool {
    let (body, previous) = scope;
    let (start, end, line, column) = extent;
    start > previous
        && start > local.declaration_end
        && end < body.span.end.byte
        && line > local.line
        && column > 0
}

const fn node_starts_at(node: &Node, position: (u32, u32, u32)) -> bool {
    let (start, line, column) = position;
    node.span.begin.byte == start
        && node.span.begin.line == line
        && node.span.begin.column == column
}

fn nested_putchar_depth(nodes: &[Node]) -> usize {
    (0..MAX_NESTED_LOCAL_DEPTH)
        .take_while(|level| {
            nodes.get(level.saturating_mul(3)).is_some_and(|node| {
                node.kind == "call-expression"
                    && node.reference.as_deref() == Some("external:putchar")
            })
        })
        .count()
}

// The end coordinate excludes the trailing delimiter; the source slice
// must include it to bind the exact accepted C expression.
fn prove_delimited_spelling(
    source: &[u8],
    start: u32,
    end: u32,
    spelling: &str,
) -> Option<()> {
    (source.get(
        usize::try_from(start).ok()?
            ..usize::try_from(end.checked_add(1)?).ok()?,
    ) == Some(spelling.as_bytes()))
    .then_some(())
}

// A source-local `name = getchar();` overwrites the live byte with a fresh
// *guest* input. The destination can have a stale previous value because
// reading a new byte never needs that old value. This is not general storage:
// prove all five pinned Clang nodes and the exact C bytes before emitting.
fn prove_local_input_reassignment<'node>(
    nodes: &'node [Node],
    scope: (&Node, u32, u32),
    local: &LocalDeclaration<'_>,
    witness: (&[u8], u8),
) -> Option<&'node Node> {
    let (source, terminator) = witness;
    if !matches!(terminator, b';' | b',' | b')') {
        return None;
    }
    let (body, previous, parent) = scope;
    let [assignment, destination, input, _, _] = nodes else {
        return None;
    };
    let start = assignment.span.begin.byte;
    let line = assignment.span.begin.line;
    let column = assignment.span.begin.column;
    let input_start = start
        .checked_add(u32::try_from(local.name.len()).ok()?)?
        .checked_add(3)?;
    let end = input_start.checked_add(9)?;
    let spelling =
        format!("{} = getchar(){}", local.name, char::from(terminator));
    // A later byte offset is sufficient even on the initializer's line.
    prove_delimited_spelling(source, start, end, &spelling)?;
    prove_local_assignment_prefix(
        [assignment, destination],
        parent,
        local,
        (start, end, line, column),
    )?;
    if start <= previous
        || start <= local.declaration_end
        || end >= body.span.end.byte
        || line < local.line
        || column == 0
        || input.id != destination.id.checked_add(1)?
        || prove_input_call(
            nodes.get(2..5)?,
            body,
            destination.span.end.byte,
            (input.id, assignment.id),
        )
        .is_none()
        || input.span.begin.byte != input_start
        || input.span.begin.line != line
        || input.span.begin.column
            != column.checked_add(input_start.checked_sub(start)?)?
    {
        return None;
    }
    Some(input)
}

fn prove_nested_assignment_spelling(
    local: &LocalDeclaration<'_>,
    (source, terminator): (&[u8], u8),
    (start, output_start): (u32, u32),
    depth: usize,
) -> Option<u32> {
    let prefix_depth = depth.checked_sub(1)?;
    let end = output_start
        .checked_add(18)?
        .checked_add(u32::try_from(prefix_depth.checked_mul(9)?).ok()?)?;
    let spelling = format!(
        "{} = {}getchar(){}{}",
        local.name,
        "putchar(".repeat(depth),
        ")".repeat(depth),
        char::from(terminator)
    );
    prove_delimited_spelling(source, start, end, &spelling)?;
    Some(end)
}

fn prove_following_output(
    local: &LocalDeclaration<'_>,
    scope: (&Node, u32),
    extent: (u32, u32, u32, u32),
    ([destination, output], position): FollowingOutputNodes<'_>,
) -> Option<()> {
    (follows_local_declaration(local, scope, extent)
        && output.id == destination.id.checked_add(1)?
        && node_starts_at(output, position))
    .then_some(())
}

const fn valid_assignment_terminator(terminator: u8) -> Option<()> {
    match terminator {
        b';' | b')' | b',' => Some(()),
        _ => None,
    }
}

fn prove_nested_terminal_nodes(
    nodes: &[Node],
    assignment: u32,
    (offset, width): (usize, usize),
) -> Option<&[Node]> {
    let inner = nodes.get(offset..width)?;
    (inner.first()?.id
        == assignment.checked_add(u32::try_from(offset).ok()?)?)
    .then_some(inner)
}

fn prove_nested_assignment_calls<'node>(
    nodes: &'node [Node],
    (body, assignment, destination): (&Node, &Node, &Node),
    (position, end): NestedAssignmentExtent,
    (prefix_depth, inner_offset, width): (usize, usize, usize),
) -> Option<InputOutputProof<'node>> {
    let mut calls = prove_nested_output_prefix(
        nodes.get(2..)?,
        (assignment.id.checked_add(2)?, assignment.id),
        position,
        prefix_depth,
    )?;
    let call_parent = calls.last().map_or(assignment.id, |call| call.id);
    let inner = prove_nested_terminal_nodes(
        nodes,
        assignment.id,
        (inner_offset, width),
    )?;
    let (read, innermost) =
        prove_call(inner, body, destination.span.end.byte, call_parent)?;
    calls.push(innermost);
    prove_nested_output_extents(&calls, position, end)?;
    Some((width, read, calls))
}

// The return of each successful nested putchar is the same guest byte.
// Assigning that result rebinds only the authenticated C destination.
// Each call must have canonical Clang ancestry and original source spelling.
fn prove_output_return_reassignment<'node>(
    nodes: &'node [Node],
    scope: (&Node, u32, u32),
    local: &LocalDeclaration<'_>,
    witness: (&[u8], u8),
) -> Option<InputOutputProof<'node>> {
    let (source, terminator) = witness;
    valid_assignment_terminator(terminator)?;
    let (body, previous, parent) = scope;
    let [assignment, destination, output, ..] = nodes else {
        return None;
    };
    let start = assignment.span.begin.byte;
    let line = assignment.span.begin.line;
    let column = assignment.span.begin.column;
    let name_end = start.checked_add(u32::try_from(local.name.len()).ok()?)?;
    let output_start = name_end.checked_add(3)?;
    let depth = nested_putchar_depth(nodes.get(2..)?);
    let prefix_depth = depth.checked_sub(1)?;
    let inner_offset = prefix_depth.checked_mul(3)?.checked_add(2)?;
    let width = inner_offset.checked_add(6)?;
    let end = prove_nested_assignment_spelling(
        local,
        (source, terminator),
        (start, output_start),
        depth,
    )?;
    prove_local_assignment_prefix(
        [assignment, destination],
        parent,
        local,
        (start, end, line, column),
    )?;
    let position = (
        output_start,
        line,
        column.checked_add(output_start.checked_sub(start)?)?,
    );
    prove_following_output(
        local,
        (body, previous),
        (start, end, line, column),
        ([destination, output], position),
    )?;
    prove_nested_assignment_calls(
        nodes,
        (body, assignment, destination),
        (position, end),
        (prefix_depth, inner_offset, width),
    )
}

// Assigning the successful return of putchar(LIVE) does not consume a second
// guest byte. Authenticate the C destination, all nested output calls, and
// the exact source tokens before reusing the accumulator's resident value.
fn prove_resident_output_return_reassignment<'node>(
    nodes: &'node [Node],
    scope: (&Node, u32, u32),
    local: &LocalDeclaration<'_>,
    witness: (&[u8], u8),
) -> Option<OutputCallProof<'node>> {
    let (source, terminator) = witness;
    valid_assignment_terminator(terminator)?;
    let (body, previous, parent) = scope;
    let [assignment, destination, call, ..] = nodes else {
        return None;
    };
    let start = assignment.span.begin.byte;
    let line = assignment.span.begin.line;
    let column = assignment.span.begin.column;
    let name_end = start.checked_add(u32::try_from(local.name.len()).ok()?)?;
    let call_start = name_end.checked_add(3)?;
    let (call_width, calls) = prove_local_output_chain(
        nodes.get(2..)?,
        (body, name_end, assignment.id.checked_add(2)?, assignment.id),
        local,
        Some(source),
    )?;
    let end = calls.first()?.span.end.byte;
    let depth = calls.len();
    let spelling = format!(
        "{} = {}{}{}{}",
        local.name,
        "putchar(".repeat(depth),
        local.name,
        ")".repeat(depth),
        char::from(terminator),
    );
    prove_delimited_spelling(source, start, end, &spelling)?;
    prove_local_assignment_prefix(
        [assignment, destination],
        parent,
        local,
        (start, end, line, column),
    )?;
    let call_position = (
        call_start,
        line,
        column.checked_add(call_start.checked_sub(start)?)?,
    );
    prove_following_output(
        local,
        (body, previous),
        (start, end, line, column),
        ([destination, call], call_position),
    )?;
    Some((call_width.checked_add(2)?, calls))
}

const fn valid_wrapped_output_start(
    local: &LocalDeclaration<'_>,
    previous: u32,
    (start, line, column): (u32, u32, u32),
) -> bool {
    start > previous
        && start > local.declaration_end
        && line > local.line
        && column != 0
}

// Output calls may surround an assignment whose value is itself a
// successful inner output return. Authenticate both call chains, the Clang
// ancestry and the original C spelling before binding the guest byte.
fn prove_wrapped_output_return_reassignment<'node>(
    nodes: &'node [Node],
    scope: (&Node, u32, u32),
    local: &LocalDeclaration<'_>,
    source: &[u8],
) -> Option<InputOutputProof<'node>> {
    let (body, previous, first_parent) = scope;
    let outer = nodes.first()?;
    let start = outer.span.begin.byte;
    let line = outer.span.begin.line;
    let column = outer.span.begin.column;
    let depth = nested_putchar_depth(nodes);
    if depth == 0
        || !valid_wrapped_output_start(local, previous, (start, line, column))
    {
        return None;
    }
    let offset = depth.checked_mul(3)?;
    let position = (start, line, column);
    let mut outer_calls = prove_nested_output_prefix(
        nodes,
        (outer.id, first_parent),
        position,
        depth,
    )?;
    let parent = outer_calls.last()?.id;
    let inner = nodes.get(offset..)?;
    let (inner_width, read, mut inner_calls) =
        prove_output_return_reassignment(
            inner,
            (body, previous, parent),
            local,
            (source, b')'),
        )?;
    if inner_calls.len().checked_add(depth)? > MAX_NESTED_LOCAL_DEPTH {
        return None;
    }
    let assignment = inner.first()?;
    let end = assignment
        .span
        .end
        .byte
        .checked_add(u32::try_from(depth).ok()?)?;
    (assignment.id == outer.id.checked_add(u32::try_from(offset).ok()?)?
        && end < body.span.end.byte)
        .then_some(())?;
    prove_nested_output_extents(&outer_calls, position, end)?;
    let spelling = format!(
        "{}{} = {}getchar(){}{};",
        "putchar(".repeat(depth),
        local.name,
        "putchar(".repeat(inner_calls.len()),
        ")".repeat(inner_calls.len()),
        ")".repeat(depth),
    );
    prove_delimited_spelling(source, start, end, &spelling)?;
    outer_calls.append(&mut inner_calls);
    Some((offset.checked_add(inner_width)?, read, outer_calls))
}

fn prove_output_input_spelling(
    local: &LocalDeclaration<'_>,
    (source, terminator): (&[u8], u8),
    (start, end): (u32, u32),
) -> Option<()> {
    let spelling = format!(
        "putchar({} = getchar()){}",
        local.name,
        char::from(terminator)
    );
    prove_delimited_spelling(source, start, end, &spelling)
}

const fn input_matches_extent(
    input: &Node,
    (start, end, line, column): (u32, u32, u32, u32),
) -> bool {
    input.span.end.byte == end && node_starts_at(input, (start, line, column))
}

fn prove_output_assignment_input_extent(
    [output, callee, assignment, destination, input]: [&Node; 5],
    (start, end, line, column): (u32, u32, u32, u32),
    (input_start, input_end): (u32, u32),
) -> Option<()> {
    (source_word(output, start, end, line, column)
        && assignment.id == callee.id.checked_add(1)?
        && input.id == destination.id.checked_add(1)?
        && input_matches_extent(
            input,
            (
                input_start,
                input_end,
                line,
                column.checked_add(input_start.checked_sub(start)?)?,
            ),
        ))
    .then_some(())
}

// `putchar(name = getchar());` returns and writes the fresh guest byte,
// *and* rebinds the source-C destination for subsequent source reads. The
// assignment is an expression inside the output call, not an independent
// statement: authenticate all eight pinned nodes and the actual source token.
fn prove_output_input_assignment<'node>(
    nodes: &'node [Node],
    scope: (&Node, u32, u32),
    local: &LocalDeclaration<'_>,
    witness: (&[u8], u8),
) -> Option<(&'node Node, &'node Node)> {
    let (source, terminator) = witness;
    let (body, previous, parent) = scope;
    valid_assignment_terminator(terminator)?;
    let [
        output,
        output_cast,
        output_callee,
        assignment,
        destination,
        input,
        _,
        _,
    ] = nodes
    else {
        return None;
    };
    let start = output.span.begin.byte;
    let line = output.span.begin.line;
    let column = output.span.begin.column;
    let destination_start = start.checked_add(8)?;
    let destination_end =
        destination_start.checked_add(u32::try_from(local.name.len()).ok()?)?;
    let input_start = destination_end.checked_add(3)?;
    let input_end = input_start.checked_add(9)?;
    let end = input_end.checked_add(1)?;
    prove_output_input_spelling(local, (source, terminator), (start, end))?;
    prove_output_call_prefix(
        [output, output_cast, output_callee],
        parent,
        (start, line, column),
    )?;
    prove_local_assignment_prefix(
        [assignment, destination],
        output.id,
        local,
        (destination_start, input_end, line, column.checked_add(8)?),
    )?;
    follows_local_declaration(
        local,
        (body, previous),
        (start, end, line, column),
    )
    .then_some(())?;
    prove_output_assignment_input_extent(
        [output, output_callee, assignment, destination, input],
        (start, end, line, column),
        (input_start, input_end),
    )?;
    let proven_input = prove_input_call(
        nodes.get(5..8)?,
        body,
        destination_end,
        (input.id, assignment.id),
    )?;
    Some((proven_input, output))
}

// A nested successful putchar returns the same byte through each enclosing
// call. The inner assignment is authenticated against the original C, and
// every outer call independently proves its precise Clang parent and span.
// Only the final source-proven destination remains bound after the read.
fn prove_nested_output_input_assignment<'node>(
    nodes: &'node [Node],
    scope: (&Node, u32, u32),
    local: &LocalDeclaration<'_>,
    source: &[u8],
) -> Option<InputOutputProof<'node>> {
    let (body, previous, first_parent) = scope;
    let outer = nodes.first()?;
    let start = outer.span.begin.byte;
    let line = outer.span.begin.line;
    let column = outer.span.begin.column;
    let depth = nested_putchar_depth(nodes);
    if depth < 2 || start <= previous || start <= local.declaration_end {
        return None;
    }
    let prefix_depth = depth.checked_sub(1)?;
    let inner_offset = prefix_depth.checked_mul(3)?;
    let position = (start, line, column);
    let mut calls = prove_nested_output_prefix(
        nodes,
        (outer.id, first_parent),
        position,
        prefix_depth,
    )?;
    let parent = calls.last()?.id;
    let (read, inner) = prove_output_input_assignment(
        nodes.get(inner_offset..inner_offset.checked_add(8)?)?,
        (body, previous, parent),
        local,
        (source, b')'),
    )?;
    let expected_end = inner
        .span
        .end
        .byte
        .checked_add(u32::try_from(prefix_depth).ok()?)?;
    if expected_end >= body.span.end.byte
        || inner.id
            != outer.id.checked_add(u32::try_from(inner_offset).ok()?)?
    {
        return None;
    }
    calls.push(inner);
    prove_nested_output_extents(&calls, position, expected_end)?;
    let spelling = format!(
        "{}putchar({} = getchar()){};",
        "putchar(".repeat(prefix_depth),
        local.name,
        ")".repeat(prefix_depth)
    );
    prove_delimited_spelling(source, start, expected_end, &spelling)?;
    Some((inner_offset.checked_add(8)?, read, calls))
}

// Copy a currently resident guest byte into an already declared C local.
// The destination may hold a stale byte: a successful identity assignment
// rebinds that C name without reading input or materializing another value.
// Both sides must come from independently authenticated declarations and
// exactly match the caller-verified original source bytes.
fn prove_local_copy_assignment(
    nodes: &[Node],
    scope: (&Node, u32, u32),
    locals: (&LocalDeclaration<'_>, &LocalDeclaration<'_>),
    source: &[u8],
) -> Option<()> {
    let (destination, source_local) = locals;
    let (body, previous, parent) = scope;
    let [assignment, destination_ref, read, source_ref] = nodes else {
        return None;
    };
    let start = assignment.span.begin.byte;
    let line = assignment.span.begin.line;
    let column = assignment.span.begin.column;
    let destination_end =
        start.checked_add(u32::try_from(destination.name.len()).ok()?)?;
    let source_start = destination_end.checked_add(3)?;
    let end = source_start
        .checked_add(u32::try_from(source_local.name.len()).ok()?)?;
    let spelling = format!("{} = {};", destination.name, source_local.name);
    prove_delimited_spelling(source, start, end, &spelling)?;
    prove_local_assignment_prefix(
        [assignment, destination_ref],
        parent,
        destination,
        (start, end, line, column),
    )?;
    prove_bound_local_read(
        [read, source_ref],
        (destination_ref.id.checked_add(1)?, assignment.id),
        source_local,
        (
            source_start,
            end,
            line,
            column.checked_add(source_start.checked_sub(start)?)?,
        ),
    )?;
    let verified = start > previous
        && start > destination.declaration_end
        && start > source_local.declaration_end
        && end < body.span.end.byte
        && line > destination.line
        && line > source_local.line
        && column > 0;
    verified.then_some(())
}

/// The exact read of the source-local value in the following output call.
fn prove_local_output<'node>(
    nodes: &'node [Node],
    scope: (&Node, u32, u32, u32),
    local: &LocalDeclaration<'_>,
) -> Option<&'node Node> {
    let (body, previous, expected_id, parent) = scope;
    let [
        output,
        output_cast,
        output_callee,
        value_cast,
        value_reference,
    ] = nodes
    else {
        return None;
    };
    let name_len = u32::try_from(local.name.len()).ok()?;
    let output_start = output.span.begin.byte;
    let output_line = output.span.begin.line;
    let output_column = output.span.begin.column;
    let output_end = output_start.checked_add(9)?.checked_add(name_len)?;
    let arg_start = output_start.checked_add(8)?;
    let arg_end = arg_start.checked_add(name_len)?;
    let argument_column = output_column.checked_add(8)?;
    prove_output_call_prefix(
        [output, output_cast, output_callee],
        parent,
        (output_start, output_line, output_column),
    )?;
    prove_bound_local_read(
        [value_cast, value_reference],
        (output_callee.id.checked_add(1)?, output.id),
        local,
        (arg_start, arg_end, output_line, argument_column),
    )?;
    (output_end < body.span.end.byte
        && output.id == expected_id
        && output_start > local.declaration_end
        && output_start > previous
        && output_line > local.line
        && source_word(
            output,
            output_start,
            output_end,
            output_line,
            output_column,
        ))
    .then_some(output)
}

// A successful getchar() returns a byte in [0, 255]. C's explicit
// `(unsigned char)` narrowing and integer promotion therefore preserve the
// exact runtime byte: the guest must not synthesize a second read or
// arithmetic. Authenticate both conversion nodes and the underlying live local
// read.
#[expect(
    clippy::too_many_lines,
    reason = "seven source-ordered Clang nodes constitute one cast proof"
)]
fn prove_unsigned_cast_local_output<'node>(
    nodes: &'node [Node],
    scope: (&Node, u32, u32, u32),
    local: &LocalDeclaration<'_>,
) -> Option<&'node Node> {
    let (body, previous, expected_id, parent) = scope;
    let [
        output,
        output_cast,
        output_callee,
        promoted,
        narrowed,
        value_cast,
        value_reference,
    ] = nodes
    else {
        return None;
    };
    let name_len = u32::try_from(local.name.len()).ok()?;
    let start = output.span.begin.byte;
    let line = output.span.begin.line;
    let column = output.span.begin.column;
    let argument_start = start.checked_add(8)?;
    let value_start = argument_start.checked_add(15)?;
    let argument_end = value_start.checked_add(name_len)?;
    let end = argument_end.checked_add(1)?;
    prove_output_call_prefix(
        [output, output_cast, output_callee],
        parent,
        (start, line, column),
    )?;
    prove_bound_local_read(
        [value_cast, value_reference],
        (narrowed.id.checked_add(1)?, narrowed.id),
        local,
        (value_start, argument_end, line, column.checked_add(23)?),
    )?;
    if start <= previous
        || start <= local.declaration_end
        || line <= local.line
        || end >= body.span.end.byte
        || output.id != expected_id
        || !source_word(output, start, end, line, column)
        || promoted.id != output_callee.id.checked_add(1)?
        || promoted.parent != output.id
        || promoted.kind != "cast-expression"
        || promoted.type_name.as_deref() != Some("i32")
        || promoted.operation.as_deref() != Some("integral-cast")
        || promoted.reference.is_some()
        || !metadata_empty(promoted)
        || !source_word(
            promoted,
            argument_start,
            argument_end,
            line,
            column.checked_add(8)?,
        )
        || narrowed.id != promoted.id.checked_add(1)?
        || narrowed.parent != promoted.id
        || narrowed.kind != "cast-expression"
        || narrowed.type_name.as_deref() != Some("u8")
        || narrowed.operation.as_deref() != Some("integral-cast")
        || narrowed.reference.is_some()
        || !metadata_empty(narrowed)
        || !source_word(
            narrowed,
            argument_start,
            argument_end,
            line,
            column.checked_add(8)?,
        )
    {
        return None;
    }
    Some(output)
}

// Every admitted operator is an exact integer identity on a successful
// `getchar()` result in [0, 255]. That range is preserved after *each* step,
// so finite compositions can reuse the same guest SSA byte without host-time
// evaluation. Other C operators and effects do not enter this proof.
fn byte_identity_operator(
    operation: Option<&str>,
) -> Option<(&'static str, &'static str)> {
    match operation? {
        "&" => Some(("&", "255")),
        "%" => Some(("%", "256")),
        "|" => Some(("|", "0")),
        "^" => Some(("^", "0")),
        "+" => Some(("+", "0")),
        "-" => Some(("-", "0")),
        "*" => Some(("*", "1")),
        "/" => Some(("/", "1")),
        "<<" => Some(("<<", "0")),
        ">>" => Some((">>", "0")),
        _ => None,
    }
}

// A C zero token must be both the exact source character and the exact
// normalized Clang integer value. No effectful expression can masquerade as
// the inactive branch of a guest-dependent byte identity.
#[expect(
    clippy::too_many_arguments,
    reason = "verify all source coordinates and normalized node identity"
)]
fn prove_byte_zero_literal(
    node: &Node,
    expected_id: u32,
    parent: u32,
    start: u32,
    line: u32,
    column: u32,
) -> Option<()> {
    (node.id == expected_id
        && node.parent == parent
        && node.kind == "integer-literal"
        && node.type_name.as_deref() == Some("i32")
        && node.reference.is_none()
        && node.operation.is_none()
        && node.name.is_none()
        && node.definition.is_none()
        && node.inline_specified.is_none()
        && node.linkage.is_none()
        && node.storage_class.is_none()
        && node.storage_duration.is_none()
        && node.literal.as_deref() == Some("0")
        && node.constant_integer.as_deref() == Some("0")
        && source_word(node, start, start.checked_add(1)?, line, column))
    .then_some(())
}

fn valid_guard_root(root: &Node, expected_id: u32, parent: u32) -> bool {
    root.id == expected_id
        && root.parent == parent
        && root.type_name.as_deref() == Some("i32")
        && root.reference.is_none()
        && metadata_empty(root)
}

fn exact_zero_guard_source(
    root: &Node,
    spelling: &str,
    source: &[u8],
) -> Option<()> {
    let start = root.span.begin.byte;
    let end = start.checked_add(u32::try_from(spelling.len()).ok()?)?;
    (source_word(
        root,
        start,
        end,
        root.span.begin.line,
        root.span.begin.column,
    ) && source.get(usize::try_from(start).ok()?..usize::try_from(end).ok()?)
        == Some(spelling.as_bytes()))
    .then_some(())
}

// Authenticate a pure C test equivalent to (b != 0) or (b == 0) for the
// one proven, successful resident byte. Strict source spelling rules out
// changing the tested byte, hiding guest I/O, or forging Clang parentage.
#[expect(
    clippy::too_many_arguments,
    reason = "a zero test combines a source proof and Clang preorder proof"
)]
fn prove_byte_zero_guard(
    nodes: &[Node],
    local: Option<&LocalDeclaration<'_>>,
    body: &Node,
    previous: u32,
    parent: u32,
    expected_id: u32,
    depth: usize,
    source: &[u8],
) -> Option<ByteZeroGuardProof> {
    let root = nodes.first()?;
    valid_guard_root(root, expected_id, parent).then_some(())?;
    let operation = root.operation.as_deref();
    let negation = root.kind == "unary-expression" && operation == Some("!");
    let comparison = root.kind == "binary-expression"
        && matches!(operation, Some("==" | "!="));
    let (width, spelling, nonzero) = if negation || comparison {
        let (width, operand) = pure_identity_arm(
            nodes.get(1..)?,
            local,
            body,
            previous,
            root.id,
            root.id.checked_add(1)?,
            depth.checked_add(1)?,
            source,
        )?;
        if negation {
            (width.checked_add(1)?, format!("!{operand}"), false)
        } else {
            prove_zero_comparison(nodes, root, width, &operand)?
        }
    } else {
        let (width, operand) = pure_identity_arm(
            nodes,
            local,
            body,
            previous,
            parent,
            expected_id,
            depth,
            source,
        )?;
        (width, operand, true)
    };
    exact_zero_guard_source(root, &spelling, source)?;
    Some((width, spelling, nonzero))
}

// The comparison's right operand is exactly the source-spelled zero.
fn prove_zero_comparison(
    nodes: &[Node],
    root: &Node,
    width: usize,
    operand: &str,
) -> Option<ByteZeroGuardProof> {
    let literal_index = width.checked_add(1)?;
    let literal = nodes.get(literal_index)?;
    let start = root
        .span
        .begin
        .byte
        .checked_add(u32::try_from(operand.len().checked_add(4)?).ok()?)?;
    prove_byte_zero_literal(
        literal,
        root.id.checked_add(u32::try_from(literal_index).ok()?)?,
        root.id,
        start,
        root.span.begin.line,
        root.span
            .begin
            .column
            .checked_add(start.checked_sub(root.span.begin.byte)?)?,
    )?;
    let operator = root.operation.as_deref()?;
    Some((
        literal_index.checked_add(1)?,
        format!("{operand} {operator} 0"),
        operator == "!=",
    ))
}

// Shared exact root contract for pure C integer expressions in the pinned
// normalized Clang preorder. Leaf/node checks remain independent below.
fn pure_integer_root(
    root: &Node,
    kind: &str,
    parent: u32,
    expected_id: u32,
) -> bool {
    root.id == expected_id
        && root.parent == parent
        && root.kind == kind
        && root.type_name.as_deref() == Some("i32")
        && root.reference.is_none()
        && (metadata_empty(root)
            || (kind == "unary-expression"
                && metadata_except_integer_constant_empty(root)))
}

// Independently bind a reconstructed pure expression to the same C source
// bytes and pinned Clang span. This is shared by the guard and full ternary.
fn pure_expression_source(
    root: &Node,
    spelling: &str,
    source: &[u8],
) -> Option<()> {
    let end = root
        .span
        .begin
        .byte
        .checked_add(u32::try_from(spelling.len()).ok()?)?;
    (spelling.len() <= MAX_BYTE_IDENTITY_LENGTH
        && source_word(
            root,
            root.span.begin.byte,
            end,
            root.span.begin.line,
            root.span.begin.column,
        )
        && source.get(
            usize::try_from(root.span.begin.byte).ok()?
                ..usize::try_from(end).ok()?,
        ) == Some(spelling.as_bytes()))
    .then_some(())
}

// A predicate literal is a nonnegative, source-backed signed C integer.
// This allows proving comparisons with thresholds outside the guest byte
// interval; the Clang coordinate and value must still agree exactly.
fn pure_guard_decimal_literal<'node>(
    literal: &'node Node,
    root: &Node,
    index: usize,
    prefix_len: usize,
) -> Option<&'node str> {
    let digits = literal.literal.as_deref()?;
    let value = digits.parse::<i32>().ok()?;
    if value.to_string() != digits {
        return None;
    }
    let start = root
        .span
        .begin
        .byte
        .checked_add(u32::try_from(prefix_len).ok()?)?;
    let end = start.checked_add(u32::try_from(digits.len()).ok()?)?;
    (literal.id == root.id.checked_add(u32::try_from(index).ok()?)?
        && literal.parent == root.id
        && literal.kind == "integer-literal"
        && literal.type_name.as_deref() == Some("i32")
        && literal.reference.is_none()
        && literal.operation.is_none()
        && literal.name.is_none()
        && literal.definition.is_none()
        && literal.inline_specified.is_none()
        && literal.linkage.is_none()
        && literal.storage_class.is_none()
        && literal.storage_duration.is_none()
        && literal.constant_integer.as_deref() == Some(digits)
        && source_word(
            literal,
            start,
            end,
            root.span.begin.line,
            root.span
                .begin
                .column
                .checked_add(start.checked_sub(root.span.begin.byte)?)?,
        ))
    .then_some(digits)
}

// A pure comparison or mask of the resident byte may choose either branch,
// provided both branches independently prove the same successful guest byte.
// This proves a conditional *result*, not guest-side control flow.
#[expect(
    clippy::too_many_arguments,
    reason = "cross-check the pure predicate against original C and Clang"
)]
fn prove_pure_byte_guard(
    nodes: &[Node],
    local: Option<&LocalDeclaration<'_>>,
    body: &Node,
    previous: u32,
    parent: u32,
    expected_id: u32,
    depth: usize,
    source: &[u8],
) -> Option<(usize, String)> {
    if let Some((width, spelling, _)) = prove_byte_zero_guard(
        nodes,
        local,
        body,
        previous,
        parent,
        expected_id,
        depth,
        source,
    ) {
        return Some((width, spelling));
    }
    let root = nodes.first()?;
    let operator = root.operation.as_deref()?;
    if !pure_integer_root(root, "binary-expression", parent, expected_id)
        || !matches!(operator, "<" | "<=" | ">" | ">=" | "==" | "!=" | "&")
    {
        return None;
    }
    let (left_width, left, input, outputs) = prove_byte_identity_expression(
        nodes.get(1..)?,
        local,
        body,
        previous,
        root.id,
        root.id.checked_add(1)?,
        depth.checked_add(1)?,
        source,
    )?;
    if input.is_some() || !outputs.is_empty() {
        return None;
    }
    let index = left_width.checked_add(1)?;
    let digits = pure_guard_decimal_literal(
        nodes.get(index)?,
        root,
        index,
        left.len().checked_add(operator.len())?.checked_add(2)?,
    )?;
    let spelling = format!("{left} {operator} {digits}");
    pure_expression_source(root, &spelling, source)?;
    Some((index.checked_add(1)?, spelling))
}

// Both operands must be pure and each must independently retain the same
// resident guest byte; a nested read or output can never be skipped.
#[expect(
    clippy::too_many_arguments,
    reason = "preserve independently checked nested Clang ancestry"
)]
fn pure_identity_arm(
    nodes: &[Node],
    local: Option<&LocalDeclaration<'_>>,
    body: &Node,
    previous: u32,
    parent: u32,
    expected_id: u32,
    depth: usize,
    source: &[u8],
) -> Option<(usize, String)> {
    let (width, spelling, input, outputs) = prove_byte_identity_expression(
        nodes,
        local,
        body,
        previous,
        parent,
        expected_id,
        depth,
        source,
    )?;
    (input.is_none() && outputs.is_empty()).then_some((width, spelling))
}

// Keep the source-ordered two-arm proof separate from the guard and outer
// source span: both byte identities must be established independently.
#[expect(
    clippy::too_many_arguments,
    reason = "retain parent IDs and limits for each Clang child proof"
)]
fn pure_ternary_arms(
    nodes: &[Node],
    local: Option<&LocalDeclaration<'_>>,
    body: &Node,
    previous: u32,
    root: &Node,
    guard_width: usize,
    depth: usize,
    source: &[u8],
) -> Option<PureTernaryArmProof> {
    let then_index = guard_width.checked_add(1)?;
    let (then_width, then_spelling) = pure_identity_arm(
        nodes.get(then_index..)?,
        local,
        body,
        previous,
        root.id,
        root.id.checked_add(u32::try_from(then_index).ok()?)?,
        depth.checked_add(1)?,
        source,
    )?;
    let else_index = then_index.checked_add(then_width)?;
    let (else_width, else_spelling) = pure_identity_arm(
        nodes.get(else_index..)?,
        local,
        body,
        previous,
        root.id,
        root.id.checked_add(u32::try_from(else_index).ok()?)?,
        depth.checked_add(1)?,
        source,
    )?;
    Some((
        else_index.checked_add(else_width)?,
        then_spelling,
        else_spelling,
    ))
}

#[expect(
    clippy::too_many_arguments,
    reason = "prove both ternary branches and the original source geometry"
)]
fn prove_equivalent_byte_arms(
    nodes: &[Node],
    local: Option<&LocalDeclaration<'_>>,
    body: &Node,
    previous: u32,
    parent: u32,
    expected_id: u32,
    depth: usize,
    source: &[u8],
) -> Option<(usize, String)> {
    let root = nodes.first().filter(|root| {
        pure_integer_root(root, "conditional-expression", parent, expected_id)
            && root.operation.is_none()
    })?;
    let (guard_width, guard) = prove_pure_byte_guard(
        nodes.get(1..)?,
        local,
        body,
        previous,
        root.id,
        root.id.checked_add(1)?,
        depth.checked_add(1)?,
        source,
    )?;
    let (width, then_spelling, else_spelling) = pure_ternary_arms(
        nodes,
        local,
        body,
        previous,
        root,
        guard_width,
        depth,
        source,
    )?;
    let spelling = format!("{guard} ? {then_spelling} : {else_spelling}");
    pure_expression_source(root, &spelling, source)?;
    Some((width, spelling))
}

// The selected pure identity must win on every *positive* successful byte.
// At zero, either the identity or the literal-zero arm produces the same 0.
// The caller already proved the entire pure C/Clang guard and both arm trees.
fn proven_positive_byte_range_truth(
    nodes: &[Node],
    width: usize,
) -> Option<bool> {
    let root = nodes.first()?;
    if root.kind != "binary-expression" {
        return None;
    }
    let value = nodes
        .get(width.checked_sub(1)?)?
        .literal
        .as_deref()?
        .parse::<i32>()
        .ok()?;
    match (root.operation.as_deref()?, value) {
        ("<", 0 | 1)
        | ("<=", 0)
        | (">", 255..)
        | (">=", 256..)
        | ("==", 0 | 256..) => Some(false),
        ("<", 256..)
        | ("<=", 255..)
        | (">", 0)
        | (">=", 0 | 1)
        | ("!=", 0 | 256..) => Some(true),
        ("&", mask) if mask.trailing_zeros() >= 8 => Some(false),
        ("&", mask) if mask & 255 == 255 => Some(true),
        _ => None,
    }
}

// Both C arms are authenticated even when one is unreachable for a successful
// byte: the selected arm is a pure identity and the other must be literal zero.
// No otherwise unreachable I/O or unproved arithmetic may be silently erased.
#[expect(
    clippy::too_many_arguments,
    reason = "retain the Clang parent, source span and pure selected C arm"
)]
fn prove_range_ternary_arm(
    nodes: &[Node],
    local: Option<&LocalDeclaration<'_>>,
    body: &Node,
    previous: u32,
    root: &Node,
    index: usize,
    depth: usize,
    source: &[u8],
    start: u32,
    selected: bool,
) -> Option<(usize, String)> {
    let expected_id = root.id.checked_add(u32::try_from(index).ok()?)?;
    if selected {
        return pure_identity_arm(
            nodes.get(index..)?,
            local,
            body,
            previous,
            root.id,
            expected_id,
            depth.checked_add(1)?,
            source,
        );
    }
    prove_byte_zero_literal(
        nodes.get(index)?,
        expected_id,
        root.id,
        start,
        root.span.begin.line,
        root.span
            .begin
            .column
            .checked_add(start.checked_sub(root.span.begin.byte)?)?,
    )?;
    Some((1, String::from("0")))
}

// The byte-bound guard is proven separately; this verifies source order and
// the full Clang child ancestry of both pure arms, regardless of selection.
#[expect(
    clippy::too_many_arguments,
    reason = "bind two C arm proofs to the exact parent and source context"
)]
fn prove_range_ternary_arms(
    nodes: &[Node],
    local: Option<&LocalDeclaration<'_>>,
    body: &Node,
    previous: u32,
    root: &Node,
    condition: &str,
    condition_width: usize,
    condition_value: bool,
    depth: usize,
    source: &[u8],
) -> Option<PureTernaryArmProof> {
    let then_index = condition_width.checked_add(1)?;
    let then_start =
        root.span.begin.byte.checked_add(
            u32::try_from(condition.len().checked_add(3)?).ok()?,
        )?;
    let (then_width, then_spelling) = prove_range_ternary_arm(
        nodes,
        local,
        body,
        previous,
        root,
        then_index,
        depth,
        source,
        then_start,
        condition_value,
    )?;
    let else_index = then_index.checked_add(then_width)?;
    let else_start = then_start.checked_add(
        u32::try_from(then_spelling.len().checked_add(3)?).ok()?,
    )?;
    let (else_width, else_spelling) = prove_range_ternary_arm(
        nodes,
        local,
        body,
        previous,
        root,
        else_index,
        depth,
        source,
        else_start,
        !condition_value,
    )?;
    Some((
        else_index.checked_add(else_width)?,
        then_spelling,
        else_spelling,
    ))
}

// The selected pure byte identity must execute for all successful positive
// bytes; zero may choose either pure arm since both produce zero at zero.
// The proof never inspects guest input or invents dynamic guest control.
#[expect(
    clippy::too_many_arguments,
    reason = "prove the original source, the guard and both C arm witnesses"
)]
fn prove_range_selected_byte_identity(
    nodes: &[Node],
    local: Option<&LocalDeclaration<'_>>,
    body: &Node,
    previous: u32,
    parent: u32,
    expected_id: u32,
    depth: usize,
    source: &[u8],
) -> Option<(usize, String)> {
    let root = nodes.first().filter(|root| {
        pure_integer_root(root, "conditional-expression", parent, expected_id)
            && root.operation.is_none()
    })?;
    let condition_nodes = nodes.get(1..)?;
    let (condition_width, condition) = prove_pure_byte_guard(
        condition_nodes,
        local,
        body,
        previous,
        root.id,
        root.id.checked_add(1)?,
        depth.checked_add(1)?,
        source,
    )?;
    let condition_value =
        proven_positive_byte_range_truth(condition_nodes, condition_width)?;
    let (width, then_spelling, else_spelling) = prove_range_ternary_arms(
        nodes,
        local,
        body,
        previous,
        root,
        &condition,
        condition_width,
        condition_value,
        depth,
        source,
    )?;
    let spelling = format!("{condition} ? {then_spelling} : {else_spelling}");
    pure_expression_source(root, &spelling, source)?;
    Some((width, spelling))
}

// Match the entire Clang preorder and original C bytes for exact identities.
// A leaf is either a proven live local or a source-proven input/output call
// that returns the same successful byte. Preserve the leaf's actual guest
// effects; arithmetic never evaluates the input on the host.
#[expect(
    clippy::cognitive_complexity,
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "check every Clang node and source byte as one proof"
)]
fn prove_byte_identity_expression<'node>(
    nodes: &'node [Node],
    local: Option<&LocalDeclaration<'_>>,
    body: &Node,
    previous: u32,
    parent: u32,
    expected_id: u32,
    depth: usize,
    source: &[u8],
) -> Option<ByteIdentityProof<'node>> {
    let root = nodes.first()?;
    if depth > MAX_BYTE_IDENTITY_DEPTH
        || root.id != expected_id
        || root.parent != parent
        || root.type_name.as_deref() != Some("i32")
        || !metadata_empty(root)
    {
        return None;
    }
    let (width, spelling, input, outputs) = match root.kind.as_str() {
        "cast-expression"
            if root.operation.as_deref() == Some("lvalue-to-rvalue")
                && root.reference.is_none() =>
        {
            let bound = local?;
            let reference = nodes.get(1)?;
            if reference.id != root.id.checked_add(1)?
                || reference.parent != root.id
                || reference.kind != "declaration-reference-expression"
                || reference.type_name.as_deref() != Some("i32")
                || reference.reference.as_deref()
                    != Some(bound.variable_reference.as_str())
                || reference.operation.is_some()
                || !metadata_empty(reference)
                || reference.span != root.span
            {
                return None;
            }
            (2, bound.name.to_owned(), None, Vec::new())
        },
        "parenthesized-expression"
            if root.operation.is_none() && root.reference.is_none() =>
        {
            let (child_width, child, input, outputs) =
                prove_byte_identity_expression(
                    nodes.get(1..)?,
                    local,
                    body,
                    previous,
                    root.id,
                    root.id.checked_add(1)?,
                    depth.checked_add(1)?,
                    source,
                )?;
            (
                child_width.checked_add(1)?,
                format!("({child})"),
                input,
                outputs,
            )
        },
        "call-expression"
            if root.reference.as_deref() == Some("external:getchar")
                && root.operation.is_none() =>
        {
            let read = prove_input_call(
                nodes.get(..3)?,
                body,
                previous,
                (root.id, root.parent),
            )?;
            (3, String::from("getchar()"), Some(read), Vec::new())
        },
        "call-expression"
            if root.reference.as_deref() == Some("external:putchar")
                && root.operation.is_none() =>
        {
            let (width, read, calls) =
                super::nested_byte_echo::nested_call_in_parent(
                    nodes,
                    body,
                    previous,
                    root.id,
                    root.parent,
                )?;
            let spelling = format!(
                "{}getchar(){}",
                "putchar(".repeat(calls.len()),
                ")".repeat(calls.len()),
            );
            (width, spelling, Some(read), calls)
        },
        // Both directions of a source-proven zero test select the same
        // successful guest byte: b ? b : 0, b != 0 ? b : 0,
        // b == 0 ? 0 : b and !b ? 0 : b. No guest branch executes because
        // the two pure C arms agree on the byte for every b in [0, 255].
        "conditional-expression"
            if root.reference.is_none() && root.operation.is_none() =>
        {
            if let Some((width, spelling)) = prove_equivalent_byte_arms(
                nodes,
                local,
                body,
                previous,
                parent,
                expected_id,
                depth,
                source,
            ) {
                return Some((width, spelling, None, Vec::new()));
            }
            if let Some((width, spelling)) = prove_range_selected_byte_identity(
                nodes,
                local,
                body,
                previous,
                parent,
                expected_id,
                depth,
                source,
            ) {
                return Some((width, spelling, None, Vec::new()));
            }
            let _: &LocalDeclaration<'_> = local?;
            let (condition_width, condition, nonzero) = prove_byte_zero_guard(
                nodes.get(1..)?,
                local,
                body,
                previous,
                root.id,
                root.id.checked_add(1)?,
                depth.checked_add(1)?,
                source,
            )?;
            let true_index = condition_width.checked_add(1)?;
            let (true_width, true_spelling) = if nonzero {
                let (width, spelling, input, outputs) =
                    prove_byte_identity_expression(
                        nodes.get(true_index..)?,
                        local,
                        body,
                        previous,
                        root.id,
                        root.id.checked_add(u32::try_from(true_index).ok()?)?,
                        depth.checked_add(1)?,
                        source,
                    )?;
                if input.is_some() || !outputs.is_empty() {
                    return None;
                }
                (width, spelling)
            } else {
                let true_start = root.span.begin.byte.checked_add(
                    u32::try_from(condition.len().checked_add(3)?).ok()?,
                )?;
                prove_byte_zero_literal(
                    nodes.get(true_index)?,
                    root.id.checked_add(u32::try_from(true_index).ok()?)?,
                    root.id,
                    true_start,
                    root.span.begin.line,
                    root.span.begin.column.checked_add(
                        true_start.checked_sub(root.span.begin.byte)?,
                    )?,
                )?;
                (1, String::from("0"))
            };
            let false_index = true_index.checked_add(true_width)?;
            let (false_width, false_spelling) = if nonzero {
                let false_start = root.span.begin.byte.checked_add(
                    u32::try_from(
                        condition
                            .len()
                            .checked_add(true_spelling.len())?
                            .checked_add(6)?,
                    )
                    .ok()?,
                )?;
                prove_byte_zero_literal(
                    nodes.get(false_index)?,
                    root.id.checked_add(u32::try_from(false_index).ok()?)?,
                    root.id,
                    false_start,
                    root.span.begin.line,
                    root.span.begin.column.checked_add(
                        false_start.checked_sub(root.span.begin.byte)?,
                    )?,
                )?;
                (1, String::from("0"))
            } else {
                let (width, spelling, input, outputs) =
                    prove_byte_identity_expression(
                        nodes.get(false_index..)?,
                        local,
                        body,
                        previous,
                        root.id,
                        root.id
                            .checked_add(u32::try_from(false_index).ok()?)?,
                        depth.checked_add(1)?,
                        source,
                    )?;
                if input.is_some() || !outputs.is_empty() {
                    return None;
                }
                (width, spelling)
            };
            (
                false_index.checked_add(false_width)?,
                format!("{condition} ? {true_spelling} : {false_spelling}"),
                None,
                Vec::new(),
            )
        },
        "binary-expression" if root.reference.is_none() => {
            let (operator, value) =
                byte_identity_operator(root.operation.as_deref())?;
            let (left_width, left, input, outputs) =
                prove_byte_identity_expression(
                    nodes.get(1..)?,
                    local,
                    body,
                    previous,
                    root.id,
                    root.id.checked_add(1)?,
                    depth.checked_add(1)?,
                    source,
                )?;
            let literal = nodes.get(left_width.checked_add(1)?)?;
            if literal.id
                != root
                    .id
                    .checked_add(u32::try_from(left_width).ok()?)?
                    .checked_add(1)?
                || literal.parent != root.id
                || literal.kind != "integer-literal"
                || literal.type_name.as_deref() != Some("i32")
                || literal.reference.is_some()
                || literal.operation.is_some()
                || literal.name.is_some()
                || literal.definition.is_some()
                || literal.inline_specified.is_some()
                || literal.linkage.is_some()
                || literal.storage_class.is_some()
                || literal.storage_duration.is_some()
                || literal.literal.as_deref() != Some(value)
                || literal.constant_integer.as_deref() != Some(value)
            {
                return None;
            }
            let literal_start = root.span.begin.byte.checked_add(
                u32::try_from(
                    left.len().checked_add(operator.len())?.checked_add(2)?,
                )
                .ok()?,
            )?;
            if !source_word(
                literal,
                literal_start,
                literal_start.checked_add(u32::try_from(value.len()).ok()?)?,
                root.span.begin.line,
                root.span.begin.column.checked_add(
                    literal_start.checked_sub(root.span.begin.byte)?,
                )?,
            ) {
                return None;
            }
            (
                left_width.checked_add(2)?,
                format!("{left} {operator} {value}"),
                input,
                outputs,
            )
        },
        _ => return None,
    };
    if spelling.len() > MAX_BYTE_IDENTITY_LENGTH {
        return None;
    }
    let start = root.span.begin.byte;
    let end = start.checked_add(u32::try_from(spelling.len()).ok()?)?;
    let source_start = usize::try_from(start).ok()?;
    let source_end = usize::try_from(end).ok()?;
    (source_word(
        root,
        start,
        end,
        root.span.begin.line,
        root.span.begin.column,
    ) && source.get(source_start..source_end) == Some(spelling.as_bytes()))
    .then_some((width, spelling, input, outputs))
}

// The call itself is checked separately from the recursive C expression:
// all argument nodes must belong to this output, and no unproven output or
// input can be hidden between its callee and the successful-byte expression.
#[expect(
    clippy::too_many_arguments,
    reason = "source proof requires independent Clang and call coordinates"
)]
fn prove_identity_byte_output<'node>(
    nodes: &'node [Node],
    body: &Node,
    local: Option<&LocalDeclaration<'_>>,
    expected_id: u32,
    previous: u32,
    parent: u32,
    source: &[u8],
    active_domain: Option<&[bool; 256]>,
) -> Option<IdentityOutputProof<'node>> {
    let [output, callee_cast, callee, rest @ ..] = nodes else {
        return None;
    };
    let (expression_width, argument, input, outputs) =
        prove_byte_identity_expression(
            rest,
            local,
            body,
            previous,
            output.id,
            output.id.checked_add(3)?,
            0,
            source,
        )
        .or_else(|| {
            prove_total_identity_byte_argument(
                rest,
                &TotalByteScope {
                    body,
                    local: Some(local?),
                    previous,
                    source,
                },
                GuardPosition::root(output.id, output.id.checked_add(3)?),
                active_domain,
            )
        })?;
    let start = output.span.begin.byte;
    let line = output.span.begin.line;
    let column = output.span.begin.column;
    let end = start
        .checked_add(u32::try_from(argument.len()).ok()?)?
        .checked_add(9)?;
    let spelling = format!("putchar({argument})");
    prove_output_call_prefix(
        [output, callee_cast, callee],
        parent,
        (start, line, column),
    )?;
    if start <= previous
        || local.is_some_and(|bound| {
            start <= bound.declaration_end || line <= bound.line
        })
        || end >= body.span.end.byte
        || source.get(usize::try_from(start).ok()?..usize::try_from(end).ok()?)
            != Some(spelling.as_bytes())
        || output.id != expected_id
        || !source_word(output, start, end, line, column)
    {
        return None;
    }
    Some((expression_width.checked_add(3)?, output, input, outputs))
}

// A standalone putchar converts its int argument to an unsigned char.
// Every successful stdin value must have defined C arithmetic, and the
// output must preserve the resident byte throughout the active domain.
fn prove_total_identity_byte_argument<'node>(
    nodes: &'node [Node],
    scope: &TotalByteScope<'_, '_>,
    position: GuardPosition,
    active_domain: Option<&[bool; 256]>,
) -> Option<ByteIdentityProof<'node>> {
    let (width, argument, values) =
        prove_total_byte_guard(nodes, scope, position)?;
    values
        .iter()
        .enumerate()
        .all(|(byte, value)| {
            let same_byte = value.is_some_and(|actual| {
                i32::try_from(byte).ok() == Some(actual.rem_euclid(256))
            });
            value.is_some()
                && active_domain.map_or(same_byte, |active| {
                    active
                        .get(byte)
                        .is_some_and(|enabled| !enabled || same_byte)
                })
        })
        .then_some((width, argument, None, Vec::new()))
}

// The local-only output path may borrow the existing guest accumulator but
// must never silently discard fresh input or nested output effects.
fn prove_identity_binary_local_output<'node>(
    nodes: &'node [Node],
    scope: (&Node, u32, u32, u32),
    local: &LocalDeclaration<'_>,
    source: &[u8],
) -> Option<(usize, &'node Node)> {
    let (body, previous, expected_id, parent) = scope;
    let (width, call, input, outputs) = prove_identity_byte_output(
        nodes,
        body,
        Some(local),
        expected_id,
        previous,
        parent,
        source,
        None,
    )?;
    (input.is_none() && outputs.is_empty()).then_some((width, call))
}

fn prove_nested_local_output<'node>(
    nodes: &'node [Node],
    scope: (&Node, u32, u32, u32),
    local: &LocalDeclaration<'_>,
) -> Option<OutputCallProof<'node>> {
    let (body, previous, expected_id, first_parent) = scope;
    let outer = nodes.first()?;
    let start = outer.span.begin.byte;
    let line = outer.span.begin.line;
    let column = outer.span.begin.column;
    if start <= previous
        || start <= local.declaration_end
        || line <= local.line
        || start <= body.span.begin.byte
        || line == 0
        || column == 0
    {
        return None;
    }
    let depth = nested_putchar_depth(nodes);
    if depth < 2 {
        return None;
    }
    let depth_u32 = u32::try_from(depth).ok()?;
    let name_len = u32::try_from(local.name.len()).ok()?;
    let argument_start = start.checked_add(depth_u32.checked_mul(8)?)?;
    let argument_end = argument_start.checked_add(name_len)?;
    let output_end = argument_end.checked_add(depth_u32)?;
    if output_end >= body.span.end.byte {
        return None;
    }
    let position = (start, line, column);
    let calls = prove_nested_output_prefix(
        nodes,
        (expected_id, first_parent),
        position,
        depth,
    )?;
    prove_nested_output_extents(&calls, position, output_end)?;
    let offset = prove_nested_local_argument(
        nodes,
        local,
        (depth, expected_id, calls.last()?.id),
        (argument_start, argument_end, line, column),
    )?;
    Some((offset.checked_add(2)?, calls))
}

fn prove_nested_local_argument(
    nodes: &[Node],
    local: &LocalDeclaration<'_>,
    (depth, expected_id, parent): (usize, u32, u32),
    (argument_start, argument_end, line, column): (u32, u32, u32, u32),
) -> Option<usize> {
    let offset = depth.checked_mul(3)?;
    let [value_cast, value_reference] =
        nodes.get(offset..offset.checked_add(2)?)?
    else {
        return None;
    };
    let argument_column =
        column.checked_add(u32::try_from(depth).ok()?.checked_mul(8)?)?;
    prove_bound_local_read(
        [value_cast, value_reference],
        (
            expected_id.checked_add(u32::try_from(offset).ok()?)?,
            parent,
        ),
        local,
        (argument_start, argument_end, line, argument_column),
    )?;
    Some(offset)
}

fn prove_local_output_chain<'node>(
    nodes: &'node [Node],
    scope: (&Node, u32, u32, u32),
    local: &LocalDeclaration<'_>,
    source: Option<&[u8]>,
) -> Option<OutputCallProof<'node>> {
    if let Some(first) = nodes.get(..5)
        && let Some(call) = prove_local_output(first, scope, local)
    {
        return Some((5, vec![call]));
    }
    if let Some(first) = nodes.get(..7)
        && let Some(call) =
            prove_unsigned_cast_local_output(first, scope, local)
    {
        return Some((7, vec![call]));
    }
    if let Some(witness) = source
        && let Some((width, call)) =
            prove_identity_binary_local_output(nodes, scope, local, witness)
    {
        return Some((width, vec![call]));
    }
    prove_nested_local_output(nodes, scope, local)
}

// Both discarded comma statements and comma-argument calls use the same
// verified operand trace. Only the latter adds one final outer output.
fn static_comma_effects<'node>(
    comma_effects: Vec<CommaEffect<'node>>,
    outer_output: Option<&'node Node>,
    local: Option<&LocalDeclaration<'node>>,
) -> Option<Vec<StaticIfEffect<'node>>> {
    let last = comma_effects.len().checked_sub(1)?;
    Some(
        comma_effects
            .into_iter()
            .enumerate()
            .map(|(index, effect)| {
                let input = effect.value.input();
                let assigned_local = local
                    .filter(|_| effect.value.assigns_local())
                    .map(|declaration| declaration.variable_reference.clone());
                let mut outputs = effect.outputs;
                if index == last
                    && let Some(output) = outer_output
                {
                    outputs.insert(0, output);
                }
                StaticIfEffect {
                    assigned_local,
                    input,
                    loop_exit: None,
                    outputs,
                }
            })
            .collect(),
    )
}

// Borrowed C storage is represented by exactly one resident guest byte.
// A discarded input may overwrite that byte temporarily, but a later output
// of the outer local needs a proven rebind first. Check the ordered, already
// source-authenticated effect trace, not just each input in isolation.
fn outer_loop_byte_after_effects(
    effects: &[StaticIfEffect<'_>],
    reference: &str,
    mut available: bool,
) -> Option<bool> {
    for effect in effects {
        if effect.input.is_some() {
            available = effect.assigned_local.as_deref() == Some(reference);
        } else if !available && !effect.outputs.is_empty() {
            return None;
        }
    }
    Some(available)
}

fn prove_switch_case_header<'node>(
    nodes: &'node [Node],
    switch: &'node Node,
    scope_index: usize,
    source: &[u8],
) -> Option<SwitchCaseHeader<'node>> {
    let [scope, case, constant, literal, ..] = nodes.get(scope_index..)? else {
        return None;
    };
    let (value, token) = source_proven_byte_guard_literal(
        literal,
        constant.id.checked_add(1)?,
        constant.id,
        source,
    )?;
    if value > 255i32
        || !valid_statement_node(
            scope,
            switch.id.checked_add(u32::try_from(scope_index).ok()?)?,
            switch.id,
            "compound-statement",
        )
        || scope.span.end != switch.span.end
        || !valid_statement_node(
            case,
            scope.id.checked_add(1)?,
            scope.id,
            "case-statement",
        )
        || !valid_switch_case_constant(constant, case, literal, value)?
    {
        return None;
    }
    Some(SwitchCaseHeader {
        call_index: scope_index.checked_add(4)?,
        label: case,
        literal,
        scope,
        token,
        value,
    })
}

// The accepted case must be a real single C integer label; a forged
// Clang ConstantExpr cannot redirect guest effects.
fn valid_switch_case_constant(
    constant: &Node,
    case: &Node,
    literal: &Node,
    value: i32,
) -> Option<bool> {
    Some(
        constant.id == case.id.checked_add(1)?
            && constant.parent == case.id
            && constant.kind == "constant-expression"
            && constant.type_name.as_deref() == Some("i32")
            && constant.operation.is_none()
            && constant.reference.is_none()
            && metadata_except_integer_constant_empty(constant)
            && constant.constant_integer.as_deref()
                == Some(value.to_string().as_str())
            && constant.span == literal.span,
    )
}

fn switch_domains(
    values: &BytePredicateArray,
    case: i32,
) -> Option<ByteDomainPartition> {
    let mut case_domain = [false; 256];
    let mut default_domain = [false; 256];
    for ((case_byte, default_byte), result) in case_domain
        .iter_mut()
        .zip(default_domain.iter_mut())
        .zip(values.iter())
    {
        let selected = (*result)? == case;
        *case_byte = selected;
        *default_byte = !selected;
    }
    Some((case_domain, default_domain))
}

fn prove_switch_arm<'node>(
    nodes: &'node [Node],
    binding: &TotalByteScope<'_, 'node>,
    location: SwitchArmLocation<'node>,
    domain: &ByteTruthDomain,
) -> Option<SwitchArm<'node>> {
    let SwitchArmLocation {
        call_index,
        label,
        scope,
        switch,
    } = location;
    let (width, call, None, nested) = prove_identity_byte_output(
        nodes.get(call_index..)?,
        binding.body,
        binding.local,
        switch.id.checked_add(u32::try_from(call_index).ok()?)?,
        label.span.begin.byte,
        label.id,
        binding.source,
        Some(domain),
    )?
    else {
        return None;
    };
    let break_index = call_index.checked_add(width)?;
    let jump = nodes.get(break_index)?;
    if !nested.is_empty()
        || label.span.end != call.span.end
        || !valid_statement_node(
            jump,
            switch.id.checked_add(u32::try_from(break_index).ok()?)?,
            scope.id,
            "break-statement",
        )
        || jump.span.end.byte != jump.span.begin.byte.checked_add(5)?
    {
        return None;
    }
    Some(SwitchArm {
        call,
        jump,
        label,
        next_index: break_index.checked_add(1)?,
    })
}

fn prove_switch_default<'node>(
    nodes: &'node [Node],
    binding: &TotalByteScope<'_, 'node>,
    (switch, scope, index): (&'node Node, &'node Node, usize),
    domain: &ByteTruthDomain,
) -> Option<SwitchArm<'node>> {
    let label = nodes.get(index)?;
    if !valid_statement_node(
        label,
        switch.id.checked_add(u32::try_from(index).ok()?)?,
        scope.id,
        "default-statement",
    ) {
        return None;
    }
    prove_switch_arm(
        nodes,
        binding,
        SwitchArmLocation {
            call_index: index.checked_add(1)?,
            label,
            scope,
            switch,
        },
        domain,
    )
}

fn switch_call_text<'source>(
    source: &'source [u8],
    node: &Node,
) -> Option<&'source str> {
    str::from_utf8(source.get(
        usize::try_from(node.span.begin.byte).ok()?
            ..usize::try_from(node.span.end.byte).ok()?,
    )?)
    .ok()
}

fn switch_source_spelling(
    switch: &Node,
    header: &SwitchCaseHeader<'_>,
    (case, default): (&SwitchArm<'_>, &SwitchArm<'_>),
    (condition, source): (&str, &[u8]),
) -> Option<String> {
    let line = switch.span.begin.line;
    let column = switch.span.begin.column;
    let indent = usize::try_from(column.checked_sub(1)?).ok()?;
    if indent > 128
        || line != case.label.span.begin.line.checked_sub(1)?
        || line != header.scope.span.begin.line
        || header.scope.span.begin.column
            != column.checked_add(
                u32::try_from(
                    "switch ("
                        .len()
                        .checked_add(condition.len())?
                        .checked_add(") ".len())?,
                )
                .ok()?,
            )?
    {
        return None;
    }
    let case_text = switch_call_text(source, case.call)?;
    let default_text = switch_call_text(source, default.call)?;
    let case_token = &header.token;
    let label_indent = " ".repeat(indent);
    let statement_indent = " ".repeat(indent.checked_add(4)?);
    Some(format!(
        "switch ({condition}) {{\n{label_indent}case {case_token}:\n\
         {statement_indent}{case_text};\n{statement_indent}break;\n\
         {label_indent}default:\n{statement_indent}{default_text};\n\
         {statement_indent}break;\n{label_indent}}}"
    ))
}

fn switch_arm_offsets(
    expected: &str,
    source: &[u8],
    (case, default): (&SwitchArm<'_>, &SwitchArm<'_>),
) -> Option<(SwitchArmOffsets, SwitchArmOffsets)> {
    let case_at = expected.find("case ")?;
    let default_at = expected.find("default:")?;
    let case_call = case_at.checked_add(
        expected
            .get(case_at..default_at)?
            .find(switch_call_text(source, case.call)?)?,
    )?;
    let default_call = default_at.checked_add(
        expected
            .get(default_at..)?
            .find(switch_call_text(source, default.call)?)?,
    )?;
    let mut breaks = expected.match_indices("break;").map(|(at, _)| at);
    let first = SwitchArmOffsets {
        call: case_call,
        jump: breaks.next()?,
        label: case_at,
    };
    let second = SwitchArmOffsets {
        call: default_call,
        jump: breaks.next()?,
        label: default_at,
    };
    breaks.next().is_none().then_some((first, second))
}

fn switch_source_position(start: u32, offset: usize) -> Option<u32> {
    start.checked_add(u32::try_from(offset).ok()?)
}

fn prove_switch_arm_positions(
    arm: &SwitchArm<'_>,
    offsets: SwitchArmOffsets,
    (start, line, column): (u32, u32, u32),
    source: &[u8],
) -> Option<()> {
    let jump_at = switch_source_position(start, offsets.jump)?;
    (arm.label.span.begin.byte == switch_source_position(start, offsets.label)?
        && arm.call.span.begin.byte
            == switch_source_position(start, offsets.call)?
        && arm.label.span.begin.line == line
        && arm.label.span.begin.column == column
        && arm.call.span.begin.line == line.checked_add(1)?
        && arm.call.span.begin.column == column.checked_add(4)?
        && source_word(
            arm.jump,
            jump_at,
            jump_at.checked_add(5)?,
            line.checked_add(2)?,
            column.checked_add(4)?,
        )
        && source.get(usize::try_from(arm.jump.span.end.byte).ok()?)
            == Some(&b';'))
    .then_some(())
}

// Verify every original source byte and all label, call, and break positions.
// A forged preorder that preserves the source hash must still fail.
fn prove_switch_source(
    switch: &Node,
    header: &SwitchCaseHeader<'_>,
    (case, default): (&SwitchArm<'_>, &SwitchArm<'_>),
    (condition, source): (&str, &[u8]),
) -> Option<()> {
    let start = switch.span.begin.byte;
    let line = switch.span.begin.line;
    let column = switch.span.begin.column;
    let expected = switch_source_spelling(
        switch,
        header,
        (case, default),
        (condition, source),
    )?;
    let (case_offsets, default_offsets) =
        switch_arm_offsets(&expected, source, (case, default))?;
    prove_switch_arm_positions(
        case,
        case_offsets,
        (start, line.checked_add(1)?, column),
        source,
    )?;
    prove_switch_arm_positions(
        default,
        default_offsets,
        (start, line.checked_add(4)?, column),
        source,
    )?;
    let end = switch.span.end.byte;
    let case_at = switch_source_position(start, case_offsets.label)?;
    (header.scope.span.begin.byte
        == switch_source_position(start, expected.find('{')?)?
        && header.literal.span.begin.byte == case_at.checked_add(5)?
        && header.literal.span.begin.line == line.checked_add(1)?
        && header.literal.span.begin.column == column.checked_add(5)?
        && source.get(usize::try_from(start).ok()?..usize::try_from(end).ok()?)
            == Some(expected.as_bytes())
        && switch.span.end.line == default.jump.span.end.line.checked_add(1)?
        && switch.span.end.column == column.checked_add(1)?)
    .then_some(())
}

fn valid_switch_root(switch: &Node, location: StatementLocation<'_>) -> bool {
    let start = switch.span.begin.byte;
    start > location.previous
        && start > location.body.span.begin.byte
        && switch.span.end.byte < location.body.span.end.byte
        && valid_statement_node(
            switch,
            location.expected_id,
            location.parent,
            "switch-statement",
        )
        && switch.span.begin.line != 0
        && switch.span.begin.column != 0
}

// A switch over the resident byte needs no guest branch if both source
// arms write that byte on their own reachable case domains. This narrow
// grammar requires exactly one integer case and a default, each with one
// source-proven putchar and an explicit break. No switch fallthrough, extra
// effects, or sampled guest values can disappear from the accepted trace.
fn prove_guarded_byte_switch<'node>(
    nodes: &'node [Node],
    location: StatementLocation<'_>,
    local_binding: Option<&LocalDeclaration<'node>>,
    source_witness: Option<&[u8]>,
) -> Option<StaticEffectsProof<'node>> {
    let source = source_witness?;
    let local = local_binding?;
    let switch = nodes.first()?;
    valid_switch_root(switch, location).then_some(())?;
    let binding = TotalByteScope {
        body: location.body,
        local: Some(local),
        previous: location.previous,
        source,
    };
    let (condition_width, condition, values) = prove_total_byte_guard(
        nodes.get(1..)?,
        &binding,
        GuardPosition::root(switch.id, switch.id.checked_add(1)?),
    )?;
    let header = prove_switch_case_header(
        nodes,
        switch,
        condition_width.checked_add(1)?,
        source,
    )?;
    let (case_domain, default_domain) = switch_domains(&values, header.value)?;
    let arm_location = SwitchArmLocation {
        call_index: header.call_index,
        label: header.label,
        scope: header.scope,
        switch,
    };
    let case = prove_switch_arm(nodes, &binding, arm_location, &case_domain)?;
    let default = prove_switch_default(
        nodes,
        &binding,
        (switch, header.scope, case.next_index),
        &default_domain,
    )?;
    prove_switch_source(
        switch,
        &header,
        (&case, &default),
        (&condition, source),
    )?;
    Some((
        default.next_index,
        vec![StaticIfEffect {
            assigned_local: None,
            input: None,
            loop_exit: None,
            outputs: vec![case.call],
        }],
        switch.span.end.byte,
    ))
}

fn prove_static_if_statement<'node>(
    nodes: &'node [Node],
    location: StatementLocation<'_>,
    bindings: StaticBindings<'_, 'node>,
    traversal: StatementTraversal,
) -> Option<StaticEffectsProof<'node>> {
    let child = nodes.first()?;
    match child.kind.as_str() {
        "for-statement" => prove_nested_for_statement(
            nodes,
            location,
            bindings,
            traversal.for_depth,
        ),
        "break-statement" | "continue-statement" | "return-statement" => {
            prove_static_exit(
                child,
                location,
                traversal.for_depth,
                bindings.source,
            )
        },
        "switch-statement" => prove_guarded_byte_switch(
            nodes,
            location,
            bindings.local,
            bindings.source,
        ),
        "if-statement" => {
            prove_nested_if_statement(nodes, location, bindings, traversal)
        },
        "binary-expression" if child.operation.as_deref() == Some("=") => {
            prove_static_assignment(
                nodes,
                location,
                bindings.local?,
                bindings.source?,
            )
        },
        "binary-expression" => {
            prove_static_comma_statement(nodes, location, bindings)
        },
        "call-expression"
            if child.reference.as_deref() == Some("external:putchar") =>
        {
            prove_static_putchar_statement(
                nodes,
                location,
                bindings.local,
                bindings.source,
            )
        },
        _ => prove_static_input_statement(nodes, location),
    }
}

fn prove_static_input_statement<'node>(
    nodes: &'node [Node],
    location: StatementLocation<'_>,
) -> Option<StaticEffectsProof<'node>> {
    let child = nodes.first()?;
    let read = prove_input_call(
        nodes.get(..3)?,
        location.body,
        location.previous,
        (location.expected_id, location.parent),
    )?;
    (child.id == location.expected_id).then_some(static_single_effect(
        3,
        (Some(read), Vec::new()),
        None,
        read.span.end.byte,
    ))
}

fn selected_static_effects(proof: StaticIfProof<'_>) -> StaticEffectsProof<'_> {
    (
        proof.width,
        if proof.selected {
            proof.effects
        } else {
            Vec::new()
        },
        proof.end,
    )
}

fn prove_nested_if_statement<'node>(
    nodes: &'node [Node],
    location: StatementLocation<'_>,
    bindings: StaticBindings<'_, 'node>,
    traversal: StatementTraversal,
) -> Option<StaticEffectsProof<'node>> {
    let proof =
        prove_static_if(nodes, location, bindings, StaticIfSelection {
            active_domain: None,
            traversal: StatementTraversal {
                depth: traversal.depth.checked_add(1)?,
                ..traversal
            },
        })?;
    Some(selected_static_effects(proof))
}

fn prove_static_comma_statement<'node>(
    nodes: &'node [Node],
    location: StatementLocation<'_>,
    bindings: StaticBindings<'_, 'node>,
) -> Option<StaticEffectsProof<'node>> {
    let (width, comma_effects, end) = prove_discarded_comma_effects(
        nodes,
        (
            location.body,
            location.previous,
            location.expected_id,
            location.parent,
        ),
        bindings.local,
        bindings.source,
    )?;
    Some((
        width,
        static_comma_effects(comma_effects, None, bindings.local)?,
        end,
    ))
}

fn prove_nested_for_statement<'node>(
    nodes: &'node [Node],
    location: StatementLocation<'_>,
    bindings: StaticBindings<'_, 'node>,
    for_depth: usize,
) -> Option<StaticEffectsProof<'node>> {
    let StaticBindings { local, source, .. } = bindings;
    if for_depth >= MAX_STATIC_FOR_DEPTH {
        return None;
    }
    let proof = prove_static_for(
        nodes,
        location,
        StaticBindings {
            local: None,
            outer_aliases: &[],
            ..bindings
        },
        for_depth.checked_add(1)?,
    )
    .or_else(|| {
        // Only an input-free loop can safely reuse a byte bound before
        // the loop. A fresh read in one trip would make it stale in the
        // next trip; do not project that lost C storage into the guest.
        let live = local?;
        let witness = source?;
        let proof = prove_static_for(
            nodes,
            location,
            bindings,
            for_depth.checked_add(1)?,
        )?;
        (outer_loop_byte_after_effects(
            &proof.effects,
            &live.variable_reference,
            true,
        )
        .is_some()
            && source_identifiers_match(nodes.get(..proof.width)?, witness))
        .then_some(proof)
    })?;
    if proof.effects.len() > 16 {
        return None;
    }
    Some((proof.width, proof.effects, proof.end))
}

fn prove_static_exit<'node>(
    child: &Node,
    location: StatementLocation<'_>,
    for_depth: usize,
    source: Option<&[u8]>,
) -> Option<StaticEffectsProof<'node>> {
    let StatementLocation {
        body,
        previous,
        expected_id,
        parent,
    } = location;
    // The semicolon lies outside the Clang keyword extent. Only a
    // void `return;` can terminate the containing function from any depth.
    let (keyword, exit) = match child.kind.as_str() {
        "break-statement" => ("break", StaticLoopExit::Break),
        "continue-statement" => ("continue", StaticLoopExit::Continue),
        "return-statement" => ("return", StaticLoopExit::Return),
        _ => return None,
    };
    let start = child.span.begin.byte;
    let end = start.checked_add(u32::try_from(keyword.len()).ok()?)?;
    // A same-width C statement may be effect-free even if an untrusted
    // Clang JSON node claims it is a control-flow exit. With a source
    // witness, authenticate the actual keyword before selecting an exit.
    let source_keyword_matches = source.is_none_or(|witness| {
        usize::try_from(start).ok().and_then(|begin| {
            witness.get(begin..begin.checked_add(keyword.len())?)
        }) == Some(keyword.as_bytes())
    });
    if !source_keyword_matches
        || (for_depth == 0 && exit != StaticLoopExit::Return)
        || start <= previous
        || end >= body.span.end.byte
        || child.id != expected_id
        || child.parent != parent
        || child.type_name.is_some()
        || child.reference.is_some()
        || child.operation.is_some()
        || !metadata_empty(child)
        || !source_word(
            child,
            start,
            end,
            child.span.begin.line,
            child.span.begin.column,
        )
    {
        return None;
    }
    Some((
        1,
        vec![StaticIfEffect {
            assigned_local: None,
            input: None,
            loop_exit: Some(exit),
            outputs: Vec::new(),
        }],
        end,
    ))
}

fn static_single_effect(
    width: usize,
    (input, outputs): StaticEffectValue<'_>,
    assigned_local: Option<String>,
    end: u32,
) -> StaticEffectsProof<'_> {
    (
        width,
        vec![StaticIfEffect {
            assigned_local,
            input,
            loop_exit: None,
            outputs,
        }],
        end,
    )
}

// A successful putchar argument may perform a fresh input and rebind the
// resident local. Keep the three distinct source grammars in their original
// precedence, and do not infer a rebind from an ordinary nested call.
fn prove_static_putchar_rebind<'node>(
    nodes: &'node [Node],
    location: StatementLocation<'_>,
    local: &LocalDeclaration<'node>,
    source: &[u8],
) -> Option<StaticEffectsProof<'node>> {
    let scope = (location.body, location.previous, location.parent);
    if let Some(candidate) = nodes.get(..8)
        && let Some((read, output)) = prove_output_input_assignment(
            candidate,
            scope,
            local,
            (source, b';'),
        )
    {
        return Some(static_single_effect(
            8,
            (Some(read), vec![output]),
            Some(local.variable_reference.clone()),
            output.span.end.byte,
        ));
    }
    if let Some((width, read, outputs)) =
        prove_wrapped_output_return_reassignment(nodes, scope, local, source)
            .or_else(|| {
                prove_nested_output_input_assignment(
                    nodes, scope, local, source,
                )
            })
    {
        let end = outputs.first()?.span.end.byte;
        return Some(static_single_effect(
            width,
            (Some(read), outputs),
            Some(local.variable_reference.clone()),
            end,
        ));
    }
    let (read, output) =
        prove_comma_assigned_output(nodes, scope, local, source)?;
    Some(static_single_effect(
        12,
        (Some(read), vec![output]),
        Some(local.variable_reference.clone()),
        output.span.end.byte,
    ))
}

fn prove_static_putchar_statement<'node>(
    nodes: &'node [Node],
    location: StatementLocation<'_>,
    local: Option<&LocalDeclaration<'node>>,
    source: Option<&[u8]>,
) -> Option<StaticEffectsProof<'node>> {
    let StatementLocation {
        body,
        previous,
        expected_id,
        parent,
    } = location;
    let child = nodes.first()?;
    if let Some(proof) = local.zip(source).and_then(|(bound, witness)| {
        prove_static_putchar_rebind(nodes, location, bound, witness)
    }) {
        return (child.id == expected_id).then_some(proof);
    }
    let scope = (body, previous, expected_id, parent);
    if let Some((width, comma_effects, output)) =
        prove_comma_output_effects(nodes, scope, local, source)
    {
        let effects = static_comma_effects(comma_effects, Some(output), local)?;
        return Some((width, effects, output.span.end.byte));
    }
    let (width, input, outputs) = if let Some(bound) = local
        && let Some((width, calls)) =
            prove_local_output_chain(nodes, scope, bound, source)
    {
        (width, None, calls)
    } else {
        let (width, input, calls) =
            super::nested_byte_echo::nested_call_in_parent(
                nodes,
                body,
                previous,
                expected_id,
                parent,
            )?;
        (width, Some(input), calls)
    };
    let end = outputs.first().copied().or(input)?.span.end.byte;
    (child.id == expected_id).then_some(static_single_effect(
        width,
        (input, outputs),
        None,
        end,
    ))
}

fn prove_static_assignment<'node>(
    nodes: &'node [Node],
    location: StatementLocation<'_>,
    local: &LocalDeclaration<'node>,
    source: &[u8],
) -> Option<StaticEffectsProof<'node>> {
    let child = nodes.first()?;
    let scope = (location.body, location.previous, location.parent);
    let assigned = Some(local.variable_reference.clone());
    if let Some((width, effects, end)) =
        prove_comma_local_reassignment(nodes, scope, local, source)
    {
        let mut ordered = static_comma_effects(effects, None, None)?;
        ordered.last_mut()?.assigned_local = assigned;
        return (child.id == location.expected_id)
            .then_some((width, ordered, end));
    }
    if let Some((width, read, outputs)) =
        prove_output_return_reassignment(nodes, scope, local, (source, b';'))
    {
        return (child.id == location.expected_id).then_some(
            static_single_effect(
                width,
                (Some(read), outputs),
                assigned,
                child.span.end.byte,
            ),
        );
    }
    let read = prove_local_input_reassignment(
        nodes.get(..5)?,
        scope,
        local,
        (source, b';'),
    )?;
    (child.id == location.expected_id).then_some(static_single_effect(
        5,
        (Some(read), Vec::new()),
        assigned,
        child.span.end.byte,
    ))
}

// An unreachable pure output expression remains a source-C effect. Prove
// every operand against the pinned Clang tree and original source bytes, and
// reject any undefined arithmetic over the successful guest-byte domain.
// Only a separately proven unreachable arm may drop the call; no guest
// arithmetic is evaluated or substituted for a reachable output.
fn prove_unreachable_pure_output(
    nodes: &[Node],
    location: StatementLocation<'_>,
    local: Option<&LocalDeclaration<'_>>,
    source: &[u8],
) -> Option<(usize, u32)> {
    let StatementLocation {
        body,
        previous,
        expected_id,
        parent,
    } = location;
    let [call, cast, callee, argument, ..] = nodes else {
        return None;
    };
    let start = call.span.begin.byte;
    let line = call.span.begin.line;
    let column = call.span.begin.column;
    let (argument_width, expression, values) = prove_total_byte_guard(
        nodes.get(3..)?,
        &TotalByteScope {
            body,
            local,
            previous,
            source,
        },
        GuardPosition::root(call.id, expected_id.checked_add(3)?),
    )?;
    values.iter().all(Option::is_some).then_some(())?;
    let spelling = format!("putchar({expression});");
    let end = start
        .checked_add(u32::try_from(spelling.len().checked_sub(1)?).ok()?)?;
    let from = usize::try_from(start).ok()?;
    let to = from.checked_add(spelling.len())?;
    prove_output_call_prefix(
        [call, cast, callee],
        parent,
        (start, line, column),
    )?;
    (start > previous
        && start > body.span.begin.byte
        && end < body.span.end.byte
        && source.get(from..to) == Some(spelling.as_bytes())
        && call.id == expected_id
        && source_word(call, start, end, line, column)
        && argument.id == expected_id.checked_add(3)?
        && argument.parent == call.id
        && argument.type_name.as_deref() == Some("i32")
        && source_word(
            argument,
            start.checked_add(8)?,
            end.checked_sub(1)?,
            line,
            column.checked_add(8)?,
        ))
    .then_some((3usize.checked_add(argument_width)?, end))
}

// Source-authenticate both one-line and canonical one-statement-per-line
// compound arms, including the unselected branch. Each effect must have an
// exact byte gap, line, column, ID and parent; no other C statement is erased.
fn prove_direct_static_if_arm<'node>(
    nodes: &'node [Node],
    location: StatementLocation<'_>,
    bindings: StaticBindings<'_, 'node>,
    selection: StaticArmSelection<'_>,
) -> Option<StaticIfArm<'node>> {
    let child = nodes.first()?;
    let StaticArmSelection {
        traversal,
        allow_unreachable_pure,
        active_domain,
        ..
    } = selection;
    if child.kind == "if-statement" {
        let proof =
            prove_static_if(nodes, location, bindings, StaticIfSelection {
                active_domain,
                traversal: StatementTraversal {
                    depth: traversal.depth.checked_add(1)?,
                    ..traversal
                },
            })?;
        return Some(direct_static_arm(child, selected_static_effects(proof)));
    }
    // Authenticate an unbraced output on its reachable byte domain.
    if child.kind == "call-expression"
        && let Some(domain) = active_domain
        && let Some(bound) = bindings.local
        && let Some(witness) = bindings.source
        && let Some((width, call, None, nested)) = prove_identity_byte_output(
            nodes,
            location.body,
            Some(bound),
            location.expected_id,
            location.previous,
            location.parent,
            witness,
            Some(domain),
        )
        && nested.is_empty()
        && witness.get(usize::try_from(call.span.end.byte).ok()?) == Some(&b';')
    {
        return Some(direct_static_arm(
            child,
            static_single_effect(
                width,
                (None, vec![call]),
                None,
                call.span.end.byte,
            ),
        ));
    }
    if allow_unreachable_pure
        && let Some((width, end)) = bindings.source.and_then(|witness| {
            prove_unreachable_pure_output(
                nodes,
                location,
                bindings.local,
                witness,
            )
        })
    {
        return Some(direct_static_arm(child, (width, Vec::new(), end)));
    }
    let proof =
        prove_static_if_statement(nodes, location, bindings, traversal)?;
    Some(direct_static_arm(child, proof))
}

fn direct_static_arm<'node>(
    child: &Node,
    (width, effects, end): StaticEffectsProof<'node>,
) -> StaticIfArm<'node> {
    StaticIfArm {
        begin: child.span.begin.byte,
        begin_column: child.span.begin.column,
        begin_line: child.span.begin.line,
        braced: false,
        effects,
        end,
        end_column: child.span.end.column,
        end_line: child.span.end.line,
        width,
    }
}

// The declaration is source-authenticated before a fresh read invalidates
// aliases.
fn prove_static_input_declaration<'node>(
    nodes: &'node [Node],
    scope: (&Node, u32, u32),
    witness: &[u8],
) -> Option<LocalOutputProof<'node>> {
    if let Some(proof) = prove_output_return_declaration(nodes, scope, witness)
    {
        return Some(proof);
    }
    let statement = nodes.first()?;
    let (body, previous, parent) = scope;
    let declaration =
        prove_local_declaration(nodes.get(..5)?, body, previous, parent)?;
    let initializer_begin = usize::try_from(statement.span.begin.byte).ok()?;
    let initializer_end = usize::try_from(declaration.declaration_end).ok()?;
    let spelling = format!("int {} = getchar();", declaration.name);
    if witness.get(initializer_begin..initializer_end)
        != Some(spelling.as_bytes())
        || declaration.input.id != statement.id.checked_add(2)?
    {
        return None;
    }
    Some((declaration, 5, Vec::new()))
}

fn prove_static_local_alias<'node>(
    nodes: &'node [Node],
    scope: (&Node, u32, u32),
    (active, equivalent): StaticAliasSet<'_, 'node>,
    source: Option<&[u8]>,
) -> Option<LocalDeclaration<'node>> {
    let live = active?;
    let witness = source?;
    let alias_nodes = nodes.get(..4)?;
    once(live).chain(equivalent.iter()).find_map(|candidate| {
        prove_local_alias(alias_nodes, scope, candidate, witness)
    })
}

fn static_statement_includes_terminator(
    statement: &Node,
    statement_end: u32,
    source: Option<&[u8]>,
) -> bool {
    statement.kind == "declaration-statement"
        || (matches!(
            statement.kind.as_str(),
            "if-statement" | "for-statement" | "switch-statement"
        ) && statement.span.end.line > statement.span.begin.line
            && source.is_none_or(|witness| {
                usize::try_from(statement_end)
                    .ok()
                    .and_then(|after| after.checked_sub(1))
                    .and_then(|at| witness.get(at))
                    == Some(&b'}')
            }))
}

fn prove_compound_arm_bounds(
    child: &Node,
    location: StatementLocation<'_>,
    conditional_column: u32,
) -> Option<bool> {
    let begin = child.span.begin.byte;
    let end = child.span.end.byte;
    let line = child.span.begin.line;
    let column = child.span.begin.column;
    let multiline = child.span.end.line > line;
    let span_is_canonical = if multiline {
        child.span.end.column == conditional_column.checked_add(1)?
    } else {
        source_word(child, begin, end, line, column)
    };
    (begin > location.previous
        && end < location.body.span.end.byte
        && line != 0
        && column != 0
        && valid_statement_node(
            child,
            location.expected_id,
            location.parent,
            "compound-statement",
        )
        && span_is_canonical)
        .then_some(multiline)
}

fn prove_arm_statement_gap(
    statement: &Node,
    progress: &StaticArmProgress<'_>,
    (multiline, column): (bool, u32),
) -> Option<()> {
    let gap = if multiline {
        column
            .checked_add(5)?
            .checked_sub(u32::from(progress.previous_includes_terminator))?
    } else {
        2
    };
    (statement.span.begin.byte == progress.effect_end.checked_add(gap)?
        && (!multiline
            || (statement.span.begin.line == progress.expected_line
                && statement.span.begin.column == column.checked_add(4)?)))
    .then_some(())
}

fn prove_arm_declaration<'node>(
    nodes: &'node [Node],
    location: StatementLocation<'_>,
    bindings: StaticBindings<'_, 'node>,
    progress: &mut StaticArmProgress<'node>,
) -> Option<StaticEffectsProof<'node>> {
    let scope = (location.body, location.previous, location.parent);
    let live = progress.declared_local.as_ref().or(bindings.local);
    if progress.local_is_live
        && let Some(alias) = prove_static_local_alias(
            nodes,
            scope,
            (live, &progress.equivalent_locals),
            bindings.source,
        )
    {
        let end = alias.declaration_end;
        if let Some(binding) = live {
            progress.equivalent_locals.push(binding.clone());
        }
        progress.declared_local = Some(alias);
        return Some((4, Vec::new(), end));
    }
    // Every fresh declaration must authenticate the original C initializer.
    // Only its last guest input remains resident in this lexical block.
    let witness = bindings.source?;
    let (declaration, width, effects) =
        if let Some((declaration, width, comma_effects)) =
            prove_comma_local_declaration(nodes, scope, witness)
        {
            (
                declaration,
                width,
                static_comma_effects(comma_effects, None, None)?,
            )
        } else {
            let (declaration, width, calls) =
                prove_static_input_declaration(nodes, scope, witness)?;
            let read = declaration.input;
            (declaration, width, vec![StaticIfEffect {
                assigned_local: None,
                input: Some(read),
                loop_exit: None,
                outputs: calls,
            }])
        };
    let end = declaration.declaration_end;
    progress.equivalent_locals.clear();
    progress.declared_local = Some(declaration);
    progress.local_is_live = true;
    Some((width, effects, end))
}

fn arm_prior_outputs_preserve_byte(progress: &StaticArmProgress<'_>) -> bool {
    progress.statement_count == 0
        || (progress.statement_count == progress.effects.len()
            && progress.effects.iter().all(|effect| {
                effect.input.is_none()
                    && effect.assigned_local.is_none()
                    && effect.loop_exit.is_none()
                    && !effect.outputs.is_empty()
            }))
}

fn prove_arm_guarded_output<'node>(
    nodes: &'node [Node],
    location: StatementLocation<'_>,
    bindings: StaticBindings<'_, 'node>,
    (active_domain, progress): (
        Option<&ByteTruthDomain>,
        &StaticArmProgress<'node>,
    ),
) -> Option<StaticEffectsProof<'node>> {
    // Multiple pure writes are valid only while the source-proven resident
    // byte remains unchanged on the complete inherited domain.
    if !arm_prior_outputs_preserve_byte(progress)
        || nodes.first()?.kind != "call-expression"
        || !progress.local_is_live
    {
        return None;
    }
    let domain = active_domain?;
    let bound = progress.declared_local.as_ref().or(bindings.local)?;
    let witness = bindings.source?;
    let (width, call, None, nested) = prove_identity_byte_output(
        nodes,
        location.body,
        Some(bound),
        location.expected_id,
        location.previous,
        location.parent,
        witness,
        Some(domain),
    )?
    else {
        return None;
    };
    if !nested.is_empty()
        || witness.get(usize::try_from(call.span.end.byte).ok()?) != Some(&b';')
    {
        return None;
    }
    Some((
        width,
        vec![StaticIfEffect {
            assigned_local: None,
            input: None,
            loop_exit: None,
            outputs: vec![call],
        }],
        call.span.end.byte,
    ))
}

fn prove_arm_nested_if<'node>(
    nodes: &'node [Node],
    location: StatementLocation<'_>,
    bindings: StaticBindings<'_, 'node>,
    selection: StaticArmSelection<'_>,
) -> Option<StaticEffectsProof<'node>> {
    if nodes.first()?.kind != "if-statement" {
        return None;
    }
    let domain = selection.active_domain?;
    let proof =
        prove_static_if(nodes, location, bindings, StaticIfSelection {
            active_domain: Some(domain),
            traversal: StatementTraversal {
                depth: selection.traversal.depth.checked_add(1)?,
                ..selection.traversal
            },
        })?;
    Some((
        proof.width,
        if proof.selected {
            proof.effects
        } else {
            Vec::new()
        },
        proof.end,
    ))
}

fn prove_arm_bound_statement<'node>(
    nodes: &'node [Node],
    location: StatementLocation<'_>,
    bindings: StaticBindings<'_, 'node>,
    (traversal, progress): (StatementTraversal, &StaticArmProgress<'node>),
) -> Option<StaticEffectsProof<'node>> {
    if !progress.local_is_live {
        return prove_static_if_statement(
            nodes,
            location,
            StaticBindings {
                local: None,
                outer_aliases: &[],
                ..bindings
            },
            traversal,
        );
    }
    let is_call = nodes.first()?.kind == "call-expression";
    progress
        .declared_local
        .as_ref()
        .or(bindings.local)
        .into_iter()
        .chain(progress.equivalent_locals.iter().filter(|_| is_call))
        .chain(
            bindings
                .outer_aliases
                .iter()
                .filter(|_| progress.outer_aliases_live && is_call),
        )
        .find_map(|candidate| {
            prove_static_if_statement(
                nodes,
                location,
                StaticBindings {
                    local: Some(candidate),
                    ..bindings
                },
                traversal,
            )
        })
}

fn prove_compound_arm_statement<'node>(
    nodes: &'node [Node],
    location: StatementLocation<'_>,
    bindings: StaticBindings<'_, 'node>,
    (selection, progress): (
        StaticArmSelection<'_>,
        &mut StaticArmProgress<'node>,
    ),
) -> Option<StaticEffectsProof<'node>> {
    let statement = nodes.first()?;
    if selection.traversal.allow_new_local
        && statement.kind == "declaration-statement"
    {
        return prove_arm_declaration(nodes, location, bindings, progress);
    }
    let active = StaticBindings {
        local: progress.declared_local.as_ref().or(bindings.local),
        ..bindings
    };
    if let Some(proof) = prove_arm_nested_if(nodes, location, active, selection)
    {
        return Some(proof);
    }
    if selection.allow_unreachable_pure
        && let Some((width, end)) = bindings.source.and_then(|witness| {
            prove_unreachable_pure_output(
                nodes,
                location,
                active.local,
                witness,
            )
        })
    {
        return Some((width, Vec::new(), end));
    }
    prove_arm_guarded_output(
        nodes,
        location,
        bindings,
        (selection.active_domain, progress),
    )
    .or_else(|| {
        prove_arm_bound_statement(
            nodes,
            location,
            bindings,
            (selection.traversal, progress),
        )
    })
}

fn record_arm_effects<'node>(
    progress: &mut StaticArmProgress<'node>,
    (width, statement_effects, statement_end): StaticEffectsProof<'node>,
    statement: &Node,
    (bindings, is_declaration): (StaticBindings<'_, 'node>, bool),
) -> Option<()> {
    progress.previous_includes_terminator =
        static_statement_includes_terminator(
            statement,
            statement_end,
            bindings.source,
        );
    progress.expected_line = statement.span.end.line.checked_add(1)?;
    let has_input = statement_effects
        .iter()
        .any(|effect| effect.input.is_some());
    if has_input {
        progress.outer_aliases_live = false;
    }
    if !is_declaration {
        if has_input {
            progress.equivalent_locals.clear();
        }
        if let Some(bound) = progress.declared_local.as_ref().or(bindings.local)
        {
            progress.local_is_live = outer_loop_byte_after_effects(
                &statement_effects,
                &bound.variable_reference,
                progress.local_is_live,
            )?;
        }
    }
    progress.effects.extend(statement_effects);
    progress.statement_count = progress.statement_count.checked_add(1)?;
    if progress.effects.len() > 16 {
        return None;
    }
    progress.cursor = progress.cursor.checked_add(width)?;
    progress.effect_end = statement_end;
    Some(())
}

fn arm_at_close(
    child: &Node,
    progress: &StaticArmProgress<'_>,
    (multiline, column): (bool, u32),
) -> Option<bool> {
    let end_gap = if multiline {
        column
            .checked_add(2)?
            .checked_sub(u32::from(progress.previous_includes_terminator))?
    } else {
        3
    };
    let closed =
        progress.effect_end.checked_add(end_gap)? == child.span.end.byte;
    if closed && multiline && child.span.end.line != progress.expected_line {
        return None;
    }
    Some(closed)
}

fn prove_compound_arm_body<'node>(
    nodes: &'node [Node],
    location: StatementLocation<'_>,
    bindings: StaticBindings<'_, 'node>,
    (selection, multiline): (StaticArmSelection<'_>, bool),
) -> Option<StaticArmProgress<'node>> {
    let child = nodes.first()?;
    let mut progress = StaticArmProgress {
        cursor: 1,
        declared_local: None,
        effect_end: child.span.begin.byte,
        effects: Vec::new(),
        equivalent_locals: Vec::new(),
        expected_line: child.span.begin.line.checked_add(1)?,
        local_is_live: bindings.local.is_some(),
        outer_aliases_live: true,
        previous_includes_terminator: false,
        statement_count: 0,
    };
    let spacing = (multiline, selection.conditional_column);
    loop {
        if progress.statement_count >= 16 || progress.effects.len() >= 16 {
            return None;
        }
        let rest = nodes.get(progress.cursor..)?;
        let statement = rest.first()?;
        prove_arm_statement_gap(statement, &progress, spacing)?;
        let statement_location = StatementLocation {
            expected_id: location
                .expected_id
                .checked_add(u32::try_from(progress.cursor).ok()?)?,
            parent: child.id,
            previous: progress.effect_end,
            ..location
        };
        let proof = prove_compound_arm_statement(
            rest,
            statement_location,
            bindings,
            (selection, &mut progress),
        )?;
        if proof.2 >= child.span.end.byte {
            return None;
        }
        let is_declaration = selection.traversal.allow_new_local
            && statement.kind == "declaration-statement";
        record_arm_effects(
            &mut progress,
            proof,
            statement,
            (bindings, is_declaration),
        )?;
        if arm_at_close(child, &progress, spacing)? {
            return Some(progress);
        }
    }
}

fn prove_static_if_arm<'node>(
    nodes: &'node [Node],
    location: StatementLocation<'_>,
    bindings: StaticBindings<'_, 'node>,
    selection: StaticArmSelection<'_>,
) -> Option<StaticIfArm<'node>> {
    let child = nodes.first()?;
    if child.kind != "compound-statement" {
        return prove_direct_static_if_arm(
            nodes, location, bindings, selection,
        );
    }
    let multiline = prove_compound_arm_bounds(
        child,
        location,
        selection.conditional_column,
    )?;
    let progress = prove_compound_arm_body(
        nodes,
        location,
        bindings,
        (selection, multiline),
    )?;
    Some(StaticIfArm {
        begin: child.span.begin.byte,
        begin_column: child.span.begin.column,
        begin_line: child.span.begin.line,
        braced: true,
        effects: progress.effects,
        end: child.span.end.byte,
        end_column: child.span.end.column,
        end_line: child.span.end.line,
        width: progress.cursor,
    })
}

// Authenticate an exact C identifier, not a prefix inside a longer token.
fn source_counter_identifier(
    source: &[u8],
    start: u32,
    name: &str,
) -> Option<bool> {
    let begin = usize::try_from(start).ok()?;
    let end = begin.checked_add(name.len())?;
    let identifier_byte =
        |byte: &u8| byte.is_ascii_alphanumeric() || *byte == b'_';
    Some(
        source.get(begin..end)? == name.as_bytes()
            && !begin
                .checked_sub(1)
                .and_then(|previous| source.get(previous))
                .is_some_and(identifier_byte)
            && !source.get(end).is_some_and(identifier_byte),
    )
}

const fn static_for_nodes(nodes: &[Node]) -> Option<StaticForNodes<'_>> {
    let [
        loop_node,
        declaration,
        variable,
        initial,
        condition,
        read_cast,
        read_variable,
        bound,
        increment,
        increment_variable,
        rest @ ..,
    ] = nodes
    else {
        return None;
    };
    Some(StaticForNodes {
        bound,
        condition,
        declaration,
        increment,
        increment_variable,
        initial,
        loop_node,
        read_cast,
        read_variable,
        rest,
        variable,
    })
}

fn valid_for_counter_name(name: &str, source: Option<&[u8]>) -> Option<()> {
    let name_bytes = name.as_bytes();
    let (first, tail) = name_bytes.split_first()?;
    (name_bytes.len() <= 32
        && (first.is_ascii_alphabetic() || *first == b'_')
        && tail
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
        && (source.is_some() || name == "i"))
        .then_some(())
}

fn prove_for_declaration_prefix(
    unsigned: bool,
    source: Option<&[u8]>,
    declaration_start: u32,
    prefix: &[u8],
) -> Option<()> {
    if unsigned {
        let witness = source?;
        let begin = usize::try_from(declaration_start).ok()?;
        (witness.get(begin..begin.checked_add(prefix.len())?) == Some(prefix))
            .then_some(())?;
    }
    Some(())
}

fn prove_for_counter_identifiers(
    source: Option<&[u8]>,
    (counter_start, condition_start): (u32, u32),
    name: &str,
) -> Option<()> {
    // Authenticate both source identifier tokens, not a compatible AST name.
    if let Some(witness) = source
        && (!source_counter_identifier(witness, counter_start, name)?
            || !source_counter_identifier(witness, condition_start, name)?)
    {
        return None;
    }
    Some(())
}

fn for_initial_width(initial: &Node) -> Option<u32> {
    let initial_width =
        initial.span.end.byte.checked_sub(initial.span.begin.byte)?;
    (1..=9).contains(&initial_width).then_some(())?;
    Some(initial_width)
}

fn for_counter_prefix(variable: &Node) -> ForCounterPrefix {
    let unsigned = variable.type_name.as_deref() == Some("u32");
    let (counter_type, prefix) = if unsigned {
        ("u32", b"unsigned ".as_slice())
    } else {
        ("i32", b"int ".as_slice())
    };
    (unsigned, counter_type, prefix)
}

fn for_counter_geometry<'node>(
    nodes: &StaticForNodes<'node>,
    source: Option<&[u8]>,
) -> Option<StaticForCounter<'node>> {
    let start = nodes.loop_node.span.begin.byte;
    let column = nodes.loop_node.span.begin.column;
    let declaration_start = start.checked_add(5)?;
    let (unsigned, counter_type, prefix) = for_counter_prefix(nodes.variable);
    let prefix_width = u32::try_from(prefix.len()).ok()?;
    let counter_start = declaration_start.checked_add(prefix_width)?;
    prove_for_declaration_prefix(unsigned, source, declaration_start, prefix)?;
    let name = nodes.variable.name.as_deref()?;
    valid_for_counter_name(name, source)?;
    let name_width = u32::try_from(name.len()).ok()?;
    let initial_width = for_initial_width(nodes.initial)?;
    let initial_start = start
        .checked_add(8)?
        .checked_add(prefix_width)?
        .checked_add(name_width)?;
    let declaration_end =
        initial_start.checked_add(initial_width)?.checked_add(1)?;
    let variable_end = declaration_end.checked_sub(1)?;
    let condition_start = declaration_end.checked_add(1)?;
    let condition_column =
        column.checked_add(condition_start.checked_sub(start)?)?;
    prove_for_counter_identifiers(
        source,
        (counter_start, condition_start),
        name,
    )?;
    Some(StaticForCounter {
        condition_column,
        condition_start,
        counter_type,
        declaration_end,
        declaration_start,
        initial_start,
        name,
        name_width,
        reference: format!("{name}@{counter_start}"),
        unsigned,
        variable_end,
    })
}

fn for_step_ascending(nodes: &StaticForNodes<'_>) -> Option<bool> {
    // Inequality termination takes its direction from the independent
    // step, not from the comparator.
    let step = if nodes.increment.operation.as_deref() == Some("=") {
        nodes.rest.first()?.operation.as_deref()?
    } else {
        nodes.increment.operation.as_deref()?
    };
    match step {
        "++" | "+=" | "+" => Some(true),
        "--" | "-=" | "-" => Some(false),
        _ => None,
    }
}

fn for_comparison_geometry(
    nodes: &StaticForNodes<'_>,
    counter: &StaticForCounter<'_>,
    source: Option<&[u8]>,
) -> Option<StaticForComparison> {
    let operator = nodes.condition.operation.as_deref()?;
    let (ascending, inclusive, operator_width, inequality) = match operator {
        "<" => (true, false, 1u32, false),
        "<=" => (true, true, 2u32, false),
        ">" => (false, false, 1u32, false),
        ">=" => (false, true, 2u32, false),
        "!=" => (for_step_ascending(nodes)?, false, 2u32, true),
        _ => return None,
    };
    // A same-width forged <= must not reinterpret the original C !=.
    let operator_start = usize::try_from(
        counter
            .condition_start
            .checked_add(counter.name_width)?
            .checked_add(1)?,
    )
    .ok()?;
    let operator_end = operator_start.checked_add(operator.len())?;
    if inequality && source.is_none()
        || source.is_some_and(|witness| {
            witness.get(operator_start..operator_end)
                != Some(operator.as_bytes())
        })
    {
        return None;
    }
    let bound_start = counter
        .condition_start
        .checked_add(counter.name_width)?
        .checked_add(2u32.checked_add(operator_width)?)?;
    Some(StaticForComparison {
        ascending,
        bound_start,
        inclusive,
        inequality,
        operator_width,
    })
}

fn for_step_leaf<'node>(
    nodes: &StaticForNodes<'node>,
    assigned: bool,
    compound: bool,
) -> Option<ForStepLeaf<'node>> {
    // The literal child determines the header width; its independent
    // source proof below authenticates its exact value and parent.
    let leaf = if assigned {
        Some(nodes.rest.get(3)?)
    } else if compound {
        Some(nodes.rest.first()?)
    } else {
        None
    };
    let stride_width = if let Some(literal) = leaf {
        literal.span.end.byte.checked_sub(literal.span.begin.byte)?
    } else {
        1
    };
    (1..=9).contains(&stride_width).then_some(())?;
    Some((leaf, stride_width))
}

fn for_step_geometry<'node>(
    nodes: &StaticForNodes<'node>,
    name_width: u32,
) -> Option<StaticForStep<'node>> {
    let start = nodes.bound.span.end.byte.checked_add(2)?;
    let compound = nodes.increment.kind == "compound-assignment-expression";
    let assigned = nodes.increment.kind == "binary-expression";
    let (leaf, stride_width) = for_step_leaf(nodes, assigned, compound)?;
    let length = (if assigned {
        name_width.checked_mul(2)?.checked_add(7)?
    } else if compound {
        name_width.checked_add(5)?
    } else {
        name_width.checked_add(2)?
    })
    .checked_add(stride_width.checked_sub(1)?)?;
    let end = start.checked_add(length)?;
    Some(StaticForStep {
        arm_start: end.checked_add(2)?,
        assigned,
        compound,
        end,
        leaf,
        length,
        start,
    })
}

fn valid_for_root(
    node: &Node,
    location: StatementLocation<'_>,
    for_depth: usize,
) -> bool {
    node.span.begin.byte > location.previous
        && node.span.begin.byte > location.body.span.begin.byte
        && node.span.begin.line != 0
        && node.span.begin.column != 0
        && (1..=MAX_STATIC_FOR_DEPTH).contains(&for_depth)
        && valid_statement_node(
            node,
            location.expected_id,
            location.parent,
            "for-statement",
        )
}

fn prove_for_variable(
    nodes: &StaticForNodes<'_>,
    counter: &StaticForCounter<'_>,
    expected_id: u32,
) -> Option<()> {
    let variable = nodes.variable;
    let line = nodes.loop_node.span.begin.line;
    let column = nodes.loop_node.span.begin.column;
    (variable.id == expected_id.checked_add(2)?
        && variable.parent == nodes.declaration.id
        && variable.kind == "variable-declaration"
        && variable.name.as_deref() == Some(counter.name)
        && variable.type_name.as_deref() == Some(counter.counter_type)
        && variable.reference.as_deref() == Some(counter.reference.as_str())
        && variable.definition.as_deref() == Some("definition")
        && variable.linkage.as_deref() == Some("none")
        && variable.storage_class.as_deref() == Some("none")
        && matches!(
            variable.storage_duration,
            Some(super::StorageDuration::Automatic)
        )
        && variable.operation.is_none()
        && variable.literal.is_none()
        && variable.constant_integer.is_none()
        && variable.inline_specified.is_none()
        && source_word(
            variable,
            counter.declaration_start,
            counter.variable_end,
            line,
            column.checked_add(5)?,
        ))
    .then_some(())
}

fn prove_for_initial(
    nodes: &StaticForNodes<'_>,
    counter: &StaticForCounter<'_>,
    (expected_id, ascending): (u32, bool),
    source: Option<&[u8]>,
) -> Option<i32> {
    let start = nodes.loop_node.span.begin.byte;
    let line = nodes.loop_node.span.begin.line;
    let column = nodes.loop_node.span.begin.column;
    let declaration = nodes.declaration;
    (valid_statement_node(
        declaration,
        expected_id.checked_add(1)?,
        nodes.loop_node.id,
        "declaration-statement",
    ) && source_word(
        declaration,
        counter.declaration_start,
        counter.declaration_end,
        line,
        column.checked_add(5)?,
    ))
    .then_some(())?;
    prove_for_variable(nodes, counter, expected_id)?;
    let initial_value = prove_for_literal_operand(
        nodes.initial,
        StaticValueLocation {
            column: column
                .checked_add(counter.initial_start.checked_sub(start)?)?,
            depth: 0,
            id: expected_id.checked_add(3)?,
            line,
            parent: nodes.variable.id,
            start: counter.initial_start,
        },
        counter.unsigned,
        source,
    )?;
    let range = if ascending {
        0i32..=99i32
    } else {
        1i32..=99i32
    };
    range.contains(&initial_value).then_some(initial_value)
}

fn for_bound_column(
    counter: &StaticForCounter<'_>,
    comparison: &StaticForComparison,
) -> Option<u32> {
    counter
        .condition_column
        .checked_add(counter.name_width)?
        .checked_add(2u32.checked_add(comparison.operator_width)?)
}

fn prove_for_condition_nodes(
    nodes: &StaticForNodes<'_>,
    counter: &StaticForCounter<'_>,
    comparison: &StaticForComparison,
    expected_id: u32,
) -> Option<()> {
    let line = nodes.loop_node.span.begin.line;
    let condition = nodes.condition;
    let read_cast = nodes.read_cast;
    let read_variable = nodes.read_variable;
    (condition.id == expected_id.checked_add(4)?
        && condition.parent == nodes.loop_node.id
        && condition.kind == "binary-expression"
        && condition.type_name.as_deref() == Some("i32")
        && metadata_empty(condition)
        && source_word(
            condition,
            counter.condition_start,
            nodes.bound.span.end.byte,
            line,
            counter.condition_column,
        )
        && read_cast.id == expected_id.checked_add(5)?
        && read_cast.parent == condition.id
        && read_cast.kind == "cast-expression"
        && read_cast.type_name.as_deref() == Some(counter.counter_type)
        && read_cast.operation.as_deref() == Some("lvalue-to-rvalue")
        && metadata_empty(read_cast)
        && source_word(
            read_cast,
            counter.condition_start,
            counter.condition_start.checked_add(counter.name_width)?,
            line,
            counter.condition_column,
        )
        && read_variable.id == expected_id.checked_add(6)?
        && read_variable.parent == read_cast.id
        && read_variable.kind == "declaration-reference-expression"
        && read_variable.type_name.as_deref() == Some(counter.counter_type)
        && read_variable.reference.as_deref()
            == Some(counter.reference.as_str())
        && read_variable.operation.is_none()
        && metadata_empty(read_variable)
        && read_variable.span == read_cast.span
        && nodes.bound.span.begin.byte == comparison.bound_start
        && nodes.bound.span.begin.column
            == for_bound_column(counter, comparison)?)
    .then_some(())
}

fn prove_for_bound(
    nodes: &StaticForNodes<'_>,
    counter: &StaticForCounter<'_>,
    comparison: &StaticForComparison,
    (expected_id, source): ForSourceContext<'_>,
) -> Option<i32> {
    prove_for_condition_nodes(nodes, counter, comparison, expected_id)?;
    prove_for_literal_operand(
        nodes.bound,
        StaticValueLocation {
            column: for_bound_column(counter, comparison)?,
            depth: 0,
            id: expected_id.checked_add(7)?,
            line: nodes.loop_node.span.begin.line,
            parent: nodes.condition.id,
            start: comparison.bound_start,
        },
        counter.unsigned,
        source,
    )
}

const fn for_increment_operator(
    step: &StaticForStep<'_>,
    ascending: bool,
) -> (&'static str, &'static str) {
    if step.assigned {
        ("binary-expression", "=")
    } else if step.compound {
        (
            "compound-assignment-expression",
            if ascending {
                "+="
            } else {
                "-="
            },
        )
    } else {
        (
            "unary-expression",
            if ascending {
                "++"
            } else {
                "--"
            },
        )
    }
}

fn prove_for_increment_variable(
    nodes: &StaticForNodes<'_>,
    counter: &StaticForCounter<'_>,
    step: &StaticForStep<'_>,
    expected_id: u32,
) -> Option<()> {
    let variable = nodes.increment_variable;
    let line = nodes.loop_node.span.begin.line;
    let column = nodes.bound.span.end.column;
    (variable.id == expected_id.checked_add(9)?
        && variable.parent == nodes.increment.id
        && variable.kind == "declaration-reference-expression"
        && variable.type_name.as_deref() == Some(counter.counter_type)
        && variable.reference.as_deref() == Some(counter.reference.as_str())
        && variable.operation.is_none()
        && metadata_empty(variable)
        && (source_word(
            variable,
            step.start,
            step.start.checked_add(counter.name_width)?,
            line,
            column.checked_add(2)?,
        ) || (!step.compound
            && source_word(
                variable,
                step.start.checked_add(2)?,
                step.start.checked_add(2)?.checked_add(counter.name_width)?,
                line,
                column.checked_add(4)?,
            ))))
    .then_some(())
}

fn prove_for_increment_nodes(
    nodes: &StaticForNodes<'_>,
    counter: &StaticForCounter<'_>,
    step: &StaticForStep<'_>,
    (expected_id, ascending): (u32, bool),
) -> Option<()> {
    let increment = nodes.increment;
    let (kind, operator) = for_increment_operator(step, ascending);
    (increment.id == expected_id.checked_add(8)?
        && increment.parent == nodes.loop_node.id
        && increment.kind == kind
        && increment.type_name.as_deref() == Some(counter.counter_type)
        && increment.operation.as_deref() == Some(operator)
        && metadata_empty(increment)
        && source_word(
            increment,
            step.start,
            step.end,
            nodes.loop_node.span.begin.line,
            nodes.bound.span.end.column.checked_add(2)?,
        ))
    .then_some(())?;
    prove_for_increment_variable(nodes, counter, step, expected_id)
}

// For i = i + 1, authenticate each arithmetic and reference child. The
// reference metadata belongs to the RHS node, never to the declaration.
fn prove_for_assigned_rhs(
    nodes: &StaticForNodes<'_>,
    counter: &StaticForCounter<'_>,
    step: &StaticForStep<'_>,
    (expected_id, ascending): (u32, bool),
) -> Option<()> {
    let [arithmetic, read, rhs_variable, ..] = nodes.rest else {
        return None;
    };
    let line = nodes.loop_node.span.begin.line;
    let rhs_start =
        step.start.checked_add(counter.name_width)?.checked_add(3)?;
    let rhs_column = nodes
        .bound
        .span
        .end
        .column
        .checked_add(counter.name_width)?
        .checked_add(5)?;
    (arithmetic.id == expected_id.checked_add(10)?
        && arithmetic.parent == nodes.increment.id
        && arithmetic.kind == "binary-expression"
        && arithmetic.type_name.as_deref() == Some(counter.counter_type)
        && arithmetic.operation.as_deref()
            == Some(if ascending {
                "+"
            } else {
                "-"
            })
        && arithmetic.reference.is_none()
        && metadata_empty(arithmetic)
        && source_word(arithmetic, rhs_start, step.end, line, rhs_column)
        && read.id == expected_id.checked_add(11)?
        && read.parent == arithmetic.id
        && read.kind == "cast-expression"
        && read.type_name.as_deref() == Some(counter.counter_type)
        && read.operation.as_deref() == Some("lvalue-to-rvalue")
        && read.reference.is_none()
        && metadata_empty(read)
        && source_word(
            read,
            rhs_start,
            rhs_start.checked_add(counter.name_width)?,
            line,
            rhs_column,
        )
        && rhs_variable.id == expected_id.checked_add(12)?
        && rhs_variable.parent == read.id
        && rhs_variable.kind == "declaration-reference-expression"
        && rhs_variable.type_name.as_deref() == Some(counter.counter_type)
        && rhs_variable.reference.as_deref()
            == Some(counter.reference.as_str())
        && rhs_variable.operation.is_none()
        && metadata_empty(rhs_variable)
        && rhs_variable.span == read.span)
        .then_some(())
}

fn prove_for_assigned_stride<'node>(
    nodes: &StaticForNodes<'node>,
    counter: &StaticForCounter<'_>,
    step: &StaticForStep<'_>,
    (expected_id, ascending, source): ForStrideContext<'_>,
) -> Option<ForStrideProof<'node>> {
    let [arithmetic, _, _, one, remaining @ ..] = nodes.rest else {
        return None;
    };
    prove_for_assigned_rhs(nodes, counter, step, (expected_id, ascending))?;
    let width = counter.name_width.checked_mul(2)?;
    let stride = prove_for_literal_operand(
        one,
        StaticValueLocation {
            column: nodes
                .bound
                .span
                .end
                .column
                .checked_add(width)?
                .checked_add(8)?,
            depth: 0,
            id: expected_id.checked_add(13)?,
            line: nodes.loop_node.span.begin.line,
            parent: arithmetic.id,
            start: step.start.checked_add(width)?.checked_add(6)?,
        },
        counter.unsigned,
        source,
    )?;
    Some((remaining, 14, stride))
}

fn prove_for_compound_stride<'node>(
    nodes: &StaticForNodes<'node>,
    counter: &StaticForCounter<'_>,
    step: &StaticForStep<'_>,
    (expected_id, source): ForSourceContext<'_>,
) -> Option<ForStrideProof<'node>> {
    let (one, remaining) = nodes.rest.split_first()?;
    let stride = prove_for_literal_operand(
        one,
        StaticValueLocation {
            column: nodes
                .bound
                .span
                .end
                .column
                .checked_add(counter.name_width)?
                .checked_add(6)?,
            depth: 0,
            id: expected_id.checked_add(10)?,
            line: nodes.loop_node.span.begin.line,
            parent: nodes.increment.id,
            start: step
                .start
                .checked_add(counter.name_width)?
                .checked_add(4)?,
        },
        counter.unsigned,
        source,
    )?;
    Some((remaining, 11, stride))
}

fn for_stride_spelling(
    step: &StaticForStep<'_>,
    unsigned: bool,
    stride: i32,
    source: &[u8],
) -> Option<String> {
    // Preserve a verified unsigned token (e.g. 0x2U) rather than replacing
    // it with its normalized decimal Clang value.
    if unsigned && let Some(leaf) = step.leaf {
        let begin = usize::try_from(leaf.span.begin.byte).ok()?;
        let end = usize::try_from(leaf.span.end.byte).ok()?;
        return Some(str::from_utf8(source.get(begin..end)?).ok()?.to_owned());
    }
    Some(format!(
        "{stride}{}",
        if unsigned {
            "U"
        } else {
            ""
        }
    ))
}

fn for_step_spelling(
    nodes: &StaticForNodes<'_>,
    counter: &StaticForCounter<'_>,
    step: &StaticForStep<'_>,
    (ascending, stride_spelling): (bool, &str),
) -> String {
    let name = counter.name;
    let operator = if ascending {
        "+"
    } else {
        "-"
    };
    if step.assigned {
        format!("{name} = {name} {operator} {stride_spelling}")
    } else if step.compound {
        format!("{name} {operator}= {stride_spelling}")
    } else {
        let unary = if ascending {
            "++"
        } else {
            "--"
        };
        if nodes.increment_variable.span.begin.byte == step.start {
            format!("{name}{unary}")
        } else {
            format!("{unary}{name}")
        }
    }
}

fn prove_for_step_source(
    nodes: &StaticForNodes<'_>,
    counter: &StaticForCounter<'_>,
    step: &StaticForStep<'_>,
    (ascending, stride, source): ForStepSourceContext<'_>,
) -> Option<()> {
    // A forged step cannot reverse a source-spelled inequality loop.
    if let Some(witness) = source {
        let stride_spelling =
            for_stride_spelling(step, counter.unsigned, stride, witness)?;
        let spelling = for_step_spelling(
            nodes,
            counter,
            step,
            (ascending, &stride_spelling),
        );
        let begin = usize::try_from(step.start).ok()?;
        (witness.get(begin..begin.checked_add(spelling.len())?)
            == Some(spelling.as_bytes()))
        .then_some(())?;
    }
    Some(())
}

fn prove_for_stride<'node>(
    nodes: &StaticForNodes<'node>,
    counter: &StaticForCounter<'_>,
    step: &StaticForStep<'_>,
    (expected_id, ascending, source): ForStrideContext<'_>,
) -> Option<ForStrideProof<'node>> {
    prove_for_increment_nodes(nodes, counter, step, (expected_id, ascending))?;
    let result = if step.assigned {
        prove_for_assigned_stride(
            nodes,
            counter,
            step,
            (expected_id, ascending, source),
        )?
    } else if step.compound {
        prove_for_compound_stride(nodes, counter, step, (expected_id, source))?
    } else {
        (nodes.rest, 10, 1i32)
    };
    let stride = result.2;
    ((1i32..=99i32).contains(&stride) && (stride == 1i32 || source.is_some()))
        .then_some(())?;
    prove_for_step_source(nodes, counter, step, (ascending, stride, source))?;
    Some(result)
}

// A false initial condition is a finite zero-trip loop. Inequality needs
// exact endpoint divisibility, not merely a step crossing that endpoint.
fn for_trip_count_from_distance(
    comparison: &StaticForComparison,
    distance: i32,
    stride: i32,
) -> Option<i32> {
    let trip_count = if comparison.inequality {
        if distance < 0i32 || distance.checked_rem(stride)? != 0i32 {
            return None;
        }
        distance.checked_div(stride)?
    } else if comparison.inclusive {
        if distance < 0i32 {
            0i32
        } else {
            distance.checked_div(stride)?.checked_add(1)?
        }
    } else if distance <= 0i32 {
        0i32
    } else {
        distance
            .checked_sub(1)?
            .checked_div(stride)?
            .checked_add(1)?
    };
    Some(trip_count)
}

fn for_trip_count(
    comparison: &StaticForComparison,
    (initial, bound, stride): (i32, i32, i32),
) -> Option<usize> {
    let distance = if comparison.ascending {
        bound.checked_sub(initial)?
    } else {
        initial.checked_sub(bound)?
    };
    let trip_count =
        for_trip_count_from_distance(comparison, distance, stride)?;
    let iterations = usize::try_from(trip_count).ok()?;
    (iterations <= 16).then_some(iterations)
}

fn prove_static_for_header<'node>(
    nodes: &'node [Node],
    location: StatementLocation<'_>,
    source: Option<&[u8]>,
    for_depth: usize,
) -> Option<StaticForHeader<'node>> {
    let header_nodes = static_for_nodes(nodes)?;
    valid_for_root(header_nodes.loop_node, location, for_depth).then_some(())?;
    let counter = for_counter_geometry(&header_nodes, source)?;
    let comparison = for_comparison_geometry(&header_nodes, &counter, source)?;
    let step = for_step_geometry(&header_nodes, counter.name_width)?;
    let initial_value = prove_for_initial(
        &header_nodes,
        &counter,
        (location.expected_id, comparison.ascending),
        source,
    )?;
    let bound_value = prove_for_bound(
        &header_nodes,
        &counter,
        &comparison,
        (location.expected_id, source),
    )?;
    let (arm_nodes, arm_id_offset, stride) = prove_for_stride(
        &header_nodes,
        &counter,
        &step,
        (location.expected_id, comparison.ascending, source),
    )?;
    let iterations =
        for_trip_count(&comparison, (initial_value, bound_value, stride))?;
    Some(StaticForHeader {
        arm_id_offset,
        arm_nodes,
        comparison,
        counter,
        initial_value,
        iterations,
        nodes: header_nodes,
        step,
        stride,
    })
}

fn for_counter_value(
    header: &StaticForHeader<'_>,
    iteration: usize,
) -> Option<i32> {
    let delta = header.stride.checked_mul(i32::try_from(iteration).ok()?)?;
    if header.comparison.ascending {
        header.initial_value.checked_add(delta)
    } else {
        header.initial_value.checked_sub(delta)
    }
}

fn prove_for_arm_extent(
    header: &StaticForHeader<'_>,
    arm: &StaticIfArm<'_>,
    body: &Node,
) -> Option<()> {
    let loop_node = header.nodes.loop_node;
    (arm.braced
        && arm.begin == header.step.arm_start
        && arm.begin_line == loop_node.span.begin.line
        && arm.begin_column
            == header
                .nodes
                .bound
                .span
                .end
                .column
                .checked_add(header.step.length)?
                .checked_add(4)?
        && loop_node.span.end.byte == arm.end
        && loop_node.span.end.line == arm.end_line
        && loop_node.span.end.column == arm.end_column
        && arm.end < body.span.end.byte)
        .then_some(())
}

fn prove_for_iteration<'node>(
    header: &StaticForHeader<'node>,
    location: StatementLocation<'_>,
    bindings: StaticBindings<'_, 'node>,
    (counter_value, for_depth): (i32, usize),
) -> Option<StaticIfArm<'node>> {
    let loop_node = header.nodes.loop_node;
    let enclosing = bindings.induction;
    let induction = StaticInduction {
        name: header.counter.name,
        outer: enclosing.map(|outer| StaticCounter {
            name: outer.name,
            reference: outer.reference,
            unsigned: outer.unsigned,
            value: outer.value,
        }),
        outermost: enclosing.and_then(|outer| outer.outer),
        reference: &header.counter.reference,
        source: bindings.source,
        unsigned: header.counter.unsigned,
        value: counter_value,
    };
    let arm = prove_static_if_arm(
        header.arm_nodes,
        StatementLocation {
            expected_id: location
                .expected_id
                .checked_add(header.arm_id_offset)?,
            parent: loop_node.id,
            previous: header.step.end,
            ..location
        },
        StaticBindings {
            induction: Some(&induction),
            ..bindings
        },
        StaticArmSelection {
            active_domain: None,
            allow_unreachable_pure: false,
            conditional_column: loop_node.span.begin.column,
            traversal: StatementTraversal {
                allow_new_local: true,
                depth: 0,
                for_depth,
            },
        },
    )?;
    prove_for_arm_extent(header, &arm, location.body)?;
    Some(arm)
}

// Break and continue are consumed at this loop level. A selected return
// must survive nested loops to terminate the entire source function.
fn select_for_trip(
    trip: &mut Vec<StaticIfEffect<'_>>,
) -> Option<StaticLoopExit> {
    let index = trip.iter().position(|effect| effect.loop_exit.is_some())?;
    let selected = trip.get(index)?.clone();
    let kind = selected.loop_exit;
    trip.truncate(index);
    if kind == Some(StaticLoopExit::Return) {
        trip.push(selected);
    }
    kind
}

fn prove_static_for_body<'node>(
    header: &StaticForHeader<'node>,
    location: StatementLocation<'_>,
    bindings: StaticBindings<'_, 'node>,
    for_depth: usize,
) -> Option<StaticForProof<'node>> {
    let mut effects = Vec::new();
    let mut arm_width = None;
    let mut arm_end = None;
    // Authenticate even a zero-trip body; only selected trips emit effects.
    for iteration in 0..header.iterations.max(1) {
        let counter_value = for_counter_value(header, iteration)?;
        let arm = prove_for_iteration(
            header,
            location,
            bindings,
            (counter_value, for_depth),
        )?;
        arm_width = Some(arm.width);
        arm_end = Some(arm.end);
        if header.iterations == 0 {
            continue;
        }
        let mut trip = arm.effects;
        let exit = select_for_trip(&mut trip);
        effects.extend(trip);
        if effects.len() > MAX_SOURCE_OUTPUTS {
            return None;
        }
        if matches!(exit, Some(StaticLoopExit::Break | StaticLoopExit::Return))
        {
            break;
        }
        // A normal trip or continue still executes its increment, including
        // the final trip. Break/return skip it. Do not interpret unsigned
        // wrap as a terminating mathematical negative counter.
        if header.counter.unsigned
            && !header.comparison.ascending
            && counter_value.checked_sub(header.stride)? < 0i32
        {
            return None;
        }
    }
    // An old outer alias cannot survive a selected accumulator-clobbering read.
    if !bindings.outer_aliases.is_empty()
        && effects.iter().any(|effect| effect.input.is_some())
    {
        return None;
    }
    Some(StaticForProof {
        effects,
        end: arm_end?,
        width: usize::try_from(header.arm_id_offset)
            .ok()?
            .checked_add(arm_width?)?,
    })
}

// A closed, finite one- or two-digit-step for loop with a verified i32 counter:
//     for (int i = 0; i < N; ++i) {
//     for (int i = 1; i <= N; i++) {
//     for (int i = 4; i >= 1; i--) {
//     for (int i = 4; i > 0; --i) {
//     for (int i = 4; i >= 1; i -= 1) {
//         <source-proven byte-effect statements>
//     }
// Ascending starts may be 0–99; descending starts remain 1–99.
// Both directions admit 0–16 finite trips.
// Source-spelled `!=` is safe only when the exact step reaches the bound
// before signed overflow; the original source must authenticate its operator.
// Both the induction arithmetic and all body statements are authenticated
// against the pinned Clang preorder before any target instructions exist.
fn prove_static_for<'node>(
    nodes: &'node [Node],
    location: StatementLocation<'_>,
    bindings: StaticBindings<'_, 'node>,
    for_depth: usize,
) -> Option<StaticForProof<'node>> {
    let header =
        prove_static_for_header(nodes, location, bindings.source, for_depth)?;
    prove_static_for_body(&header, location, bindings, for_depth)
}

// Signed induction retains the existing decimal AST-only witness. Unsigned
// induction must authenticate the complete C23 token against its normalized
// decimal Clang value, including radix and an exact `u`/`U` suffix. Reuse the
// shared lexer rather than inventing a second integer spelling authority.
fn prove_for_literal_operand(
    node: &Node,
    at: StaticValueLocation,
    unsigned: bool,
    source: Option<&[u8]>,
) -> Option<i32> {
    if !unsigned {
        return prove_signed_for_literal_operand(node, at, source);
    }
    let value = prove_integer_operand_metadata(node, at, "u32")?;
    let end = node.span.end.byte;
    let width = end.checked_sub(at.start)?;
    if !(2..=9).contains(&width) {
        return None;
    }
    let begin = usize::try_from(at.start).ok()?;
    let source_end = usize::try_from(end).ok()?;
    let token = source?.get(begin..source_end)?;
    let (suffix, _) = token.split_last()?;
    let spelled_value = source_integer_token_value(token)?;
    (matches!(*suffix, b'U' | b'u')
        && spelled_value == u64::try_from(value).ok()?)
    .then_some(value)
}

fn prove_signed_for_literal_operand(
    node: &Node,
    at: StaticValueLocation,
    source: Option<&[u8]>,
) -> Option<i32> {
    let value = prove_decimal_condition_operand(node, at)?;
    // Bind the physical token even on a pure, unexecuted arithmetic arm.
    if let Some(witness) = source {
        let begin = usize::try_from(at.start).ok()?;
        let end = usize::try_from(node.span.end.byte).ok()?;
        (witness.get(begin..end)? == node.literal.as_deref()?.as_bytes())
            .then_some(())?;
    }
    Some(value)
}

// Both integer operand grammars authenticate exact normalized metadata.
fn prove_integer_operand_metadata(
    node: &Node,
    at: StaticValueLocation,
    type_name: &str,
) -> Option<i32> {
    let spelling = node.literal.as_deref()?;
    let value = spelling.parse::<i32>().ok()?;
    (value >= 0
        && value.to_string() == spelling
        && node.id == at.id
        && node.parent == at.parent
        && node.kind == "integer-literal"
        && node.type_name.as_deref() == Some(type_name)
        && node.operation.is_none()
        && node.reference.is_none()
        && node.name.is_none()
        && node.definition.is_none()
        && node.inline_specified.is_none()
        && node.linkage.is_none()
        && node.storage_class.is_none()
        && node.storage_duration.is_none()
        && node.constant_integer.as_deref() == Some(spelling)
        && source_word(node, at.start, node.span.end.byte, at.line, at.column))
    .then_some(value)
}

// Match a source-spelled nonnegative decimal i32 operand, rather than
// accepting an evaluated constant divorced from its source coordinates.
fn prove_decimal_condition_operand(
    node: &Node,
    at: StaticValueLocation,
) -> Option<i32> {
    let value = prove_integer_operand_metadata(node, at, "i32")?;
    let spelling = node.literal.as_deref()?;
    let end = at.start.checked_add(u32::try_from(spelling.len()).ok()?)?;
    (node.span.end.byte == end).then_some(value)
}

// The source extent of a parenthesized value differs from its final leaf.
fn prove_static_prefix(
    nodes: &[Node],
    at: StaticValueLocation,
) -> Option<StaticExpressionProof> {
    let node = nodes.first()?;
    let parenthesized = node.kind == "parenthesized-expression";
    if !parenthesized
        && (node.kind != "unary-expression"
            || node.operation.as_deref() != Some("!"))
    {
        return None;
    }
    if parenthesized && node.operation.is_some() {
        return None;
    }
    let child = at.child(
        at.id.checked_add(1)?,
        at.start.checked_add(1)?,
        at.column.checked_add(1)?,
    )?;
    let (inner_width, inner_value) =
        prove_static_value(nodes.get(1..)?, child)?;
    let value = if parenthesized {
        inner_value
    } else {
        i32::from(inner_value == 0i32)
    };
    let end = nodes.get(1)?.span.end.byte;
    Some((
        inner_width.checked_add(1)?,
        value,
        if parenthesized {
            end.checked_add(1)?
        } else {
            end
        },
    ))
}

// Reconstruct both branches of a pure binary predicate, even when C would
// short-circuit the second value. Unknown/effectful operands reject.
fn prove_static_binary(
    nodes: &[Node],
    at: StaticValueLocation,
) -> Option<StaticExpressionProof> {
    let node = nodes.first()?;
    if node.kind != "binary-expression" {
        return None;
    }
    let operator = node.operation.as_deref()?;
    if !matches!(
        operator,
        "==" | "!=" | "<" | "<=" | ">" | ">=" | "&&" | "||"
    ) {
        return None;
    }
    let left_at = at.child_index(1, at.start, at.column)?;
    let (left_width, left) = prove_static_value(nodes.get(1..)?, left_at)?;
    let (right_index, right_width, right) =
        prove_static_binary_rhs(nodes, at, operator, left_width)?;
    let value = evaluate_static_binary(operator, left, right)?;
    Some((
        right_index.checked_add(right_width)?,
        i32::from(value),
        nodes.get(right_index)?.span.end.byte,
    ))
}

fn prove_static_binary_rhs(
    nodes: &[Node],
    at: StaticValueLocation,
    operator: &str,
    left_width: usize,
) -> Option<StaticBinaryRhsProof> {
    let right_index = left_width.checked_add(1)?;
    let left_root = nodes.get(1)?;
    let gap = u32::try_from(operator.len()).ok()?.checked_add(2)?;
    let right_at = at.child_index(
        right_index,
        left_root.span.end.byte.checked_add(gap)?,
        left_root.span.end.column.checked_add(gap)?,
    )?;
    let (right_width, right) =
        prove_static_value(nodes.get(right_index..)?, right_at)?;
    Some((right_index, right_width, right))
}

fn evaluate_static_binary(
    operator: &str,
    left: i32,
    right: i32,
) -> Option<bool> {
    Some(match operator {
        "==" => left == right,
        "!=" => left != right,
        "<" => left < right,
        "<=" => left <= right,
        ">" => left > right,
        ">=" => left >= right,
        "&&" => left != 0i32 && right != 0i32,
        "||" => left != 0i32 || right != 0i32,
        _ => return None,
    })
}

// Only bound, pure, pinned Clang expressions can select guest branch effects.
fn prove_static_value(
    nodes: &[Node],
    at: StaticValueLocation,
) -> Option<(usize, i32)> {
    if at.depth >= MAX_STATIC_PREDICATE_DEPTH {
        return None;
    }
    let node = nodes.first()?;
    if node.kind == "integer-literal" {
        return prove_decimal_condition_operand(node, at)
            .map(|value| (1, value));
    }
    if node.id != at.id
        || node.parent != at.parent
        || node.type_name.as_deref() != Some("i32")
        || node.reference.is_some()
        || node.literal.is_some()
        || node.name.is_some()
        || node.definition.is_some()
        || node.inline_specified.is_some()
        || node.linkage.is_some()
        || node.storage_class.is_some()
        || node.storage_duration.is_some()
    {
        return None;
    }
    let (width, value, end) = if node.kind == "binary-expression" {
        prove_static_binary(nodes, at)?
    } else {
        prove_static_prefix(nodes, at)?
    };
    (width <= MAX_STATIC_PREDICATE_NODES
        && node.constant_integer.as_deref() == Some(value.to_string().as_str())
        && source_word(node, at.start, end, at.line, at.column))
    .then_some((width, value))
}

// Normalized declaration references alone cannot authenticate the original
// source token. Require the bound name at each proven induction use.
fn induction_identifier_end(
    induction: &StaticInduction<'_>,
    at: StaticValueLocation,
) -> Option<u32> {
    let end = at
        .start
        .checked_add(u32::try_from(induction.name.len()).ok()?)?;
    if let Some(witness) = induction.source {
        if !source_counter_identifier(witness, at.start, induction.name)? {
            return None;
        }
    } else if induction.name != "i" {
        return None;
    }
    Some(end)
}

// C signed induction arithmetic is checked only on a selected evaluation
// path. A separate source-shape proof can authenticate an unexecuted path.
fn checked_induction_arithmetic(
    operator: &str,
    counter: i32,
    operand: i32,
    unsigned: bool,
) -> Option<i64> {
    if unsigned {
        // A finite u32 loop counter is known before guest execution, but C
        // arithmetic on it still wraps modulo 2^32. Retain the full unsigned
        // result for a later comparison rather than using signed overflow.
        let unsigned_counter = u32::try_from(counter).ok()?;
        let unsigned_operand = u32::try_from(operand).ok()?;
        let value = match operator {
            "%" => unsigned_counter.checked_rem(unsigned_operand)?,
            "/" => unsigned_counter.checked_div(unsigned_operand)?,
            "+" => unsigned_counter.wrapping_add(unsigned_operand),
            "-" => unsigned_counter.wrapping_sub(unsigned_operand),
            "*" => unsigned_counter.wrapping_mul(unsigned_operand),
            "&" => unsigned_counter & unsigned_operand,
            "^" => unsigned_counter ^ unsigned_operand,
            "|" => unsigned_counter | unsigned_operand,
            _ => return None,
        };
        return Some(i64::from(value));
    }
    let value = match operator {
        "%" => counter.checked_rem(operand),
        "/" => counter.checked_div(operand),
        "+" => counter.checked_add(operand),
        "-" => counter.checked_sub(operand),
        "*" => counter.checked_mul(operand),
        _ => None,
    }?;
    Some(i64::from(value))
}

// A counter read must bind the exact declared C scalar and both Clang
// nodes. All consumers share this proof before using a source-time value.
fn prove_induction_counter_read(
    cast: &Node,
    variable: &Node,
    at: StaticValueLocation,
    induction: &StaticInduction<'_>,
) -> Option<u32> {
    let end = induction_identifier_end(induction, at)?;
    let counter_type = if induction.unsigned {
        "u32"
    } else {
        "i32"
    };
    (cast.id == at.id
        && cast.parent == at.parent
        && cast.kind == "cast-expression"
        && cast.type_name.as_deref() == Some(counter_type)
        && cast.operation.as_deref() == Some("lvalue-to-rvalue")
        && cast.reference.is_none()
        && metadata_empty(cast)
        && source_word(cast, at.start, end, at.line, at.column)
        && variable.id == cast.id.checked_add(1)?
        && variable.parent == cast.id
        && variable.kind == "declaration-reference-expression"
        && variable.type_name.as_deref() == Some(counter_type)
        && variable.reference.as_deref() == Some(induction.reference)
        && variable.operation.is_none()
        && metadata_empty(variable)
        && variable.span == cast.span)
        .then_some(end)
}

fn induction_expression_root(
    node: &Node,
    at: StaticValueLocation,
    type_name: &str,
) -> bool {
    node.id == at.id
        && node.parent == at.parent
        && node.type_name.as_deref() == Some(type_name)
        && node.reference.is_none()
        && metadata_empty(node)
}

fn induction_binary_root(
    node: &Node,
    at: StaticValueLocation,
    type_name: &str,
) -> bool {
    node.kind == "binary-expression"
        && induction_expression_root(node, at, type_name)
}

// Pure arithmetic on a protected induction counter is a source-time value.
// Authenticate the complete `name op N` Clang subtree, source operator and
// canonical decimal operand; a live guest byte never enters this proof.
fn prove_induction_arithmetic_shape(
    nodes: &[Node],
    at: StaticValueLocation,
    induction: &StaticInduction<'_>,
) -> Option<InductionArithmeticShape> {
    let [remainder, cast, variable, divisor, ..] = nodes else {
        return None;
    };
    let read_at = at.child_index(1, at.start, at.column)?;
    let name_end =
        prove_induction_counter_read(cast, variable, read_at, induction)?;
    let rhs_start = name_end.checked_add(3)?;
    let rhs_column = at.column.checked_add(rhs_start.checked_sub(at.start)?)?;
    let operator = remainder.operation.as_deref()?;
    let counter_type = if induction.unsigned {
        "u32"
    } else {
        "i32"
    };
    if !matches!(operator, "%" | "/" | "+" | "-" | "*" | "&" | "^" | "|")
        || (matches!(operator, "&" | "^" | "|") && !induction.unsigned)
        || (induction.source.is_none() && operator != "%")
        || !induction_binary_root(remainder, at, counter_type)
    {
        return None;
    }
    source_induction_operator(induction, name_end, operator)?;
    let divisor_value = prove_for_literal_operand(
        divisor,
        StaticValueLocation {
            column: rhs_column,
            depth: 0,
            id: variable.id.checked_add(1)?,
            line: at.line,
            parent: remainder.id,
            start: rhs_start,
        },
        induction.unsigned,
        induction.source,
    )?;
    let end = divisor.span.end.byte;
    if !source_word(remainder, at.start, end, at.line, at.column) {
        return None;
    }
    let value = checked_induction_arithmetic(
        operator,
        induction.value,
        divisor_value,
        induction.unsigned,
    );
    Some((4, value, end))
}

// Require the actual C value for an evaluated induction expression. The
// shape-only verifier above also serves unexecuted pure C operands, where a
// division by zero or signed overflow has no observable C effect.
fn prove_induction_arithmetic(
    nodes: &[Node],
    at: StaticValueLocation,
    induction: &StaticInduction<'_>,
) -> Option<InductionArithmeticProof> {
    let (width, value, end) =
        prove_induction_arithmetic_shape(nodes, at, induction)?;
    Some((width, value?, end))
}

// Compare source-proven induction arithmetic with a canonical decimal value.
// Every child, offset, type and declaration binding is checked before its
// source-time result selects genuine guest I/O effects.
fn prove_induction_arithmetic_comparison_shape(
    nodes: &[Node],
    at: StaticValueLocation,
    induction: &StaticInduction<'_>,
) -> Option<InductionArmProof> {
    let comparison = nodes.first()?;
    let operator = comparison.operation.as_deref()?;
    let compare = induction_comparison_operator(operator)?;
    if !induction_binary_root(comparison, at, "i32") {
        return None;
    }
    let remainder_at = at.child_index(1, at.start, at.column)?;
    let (left_width, value, left_end) = prove_induction_arithmetic_shape(
        nodes.get(1..)?,
        remainder_at,
        induction,
    )?;
    let right_index = left_width.checked_add(1)?;
    let right = nodes.get(right_index)?;
    let right_offset = u32::try_from(operator.len()).ok()?.checked_add(2)?;
    let rhs = i64::from(prove_for_literal_operand(
        right,
        at.literal_after(right_index, left_end, right_offset)?,
        induction.unsigned,
        induction.source,
    )?);
    source_induction_operator(induction, left_end, operator)?;
    if !source_word(
        comparison,
        at.start,
        right.span.end.byte,
        at.line,
        at.column,
    ) {
        return None;
    }
    let selected = value.map(|actual| compare(actual, rhs));
    Some((right_index.checked_add(1)?, selected, right.span.end.byte))
}

fn induction_comparison_operator(
    operator: &str,
) -> Option<InductionComparison> {
    Some(match operator {
        "==" => |left, right| left == right,
        "!=" => |left, right| left != right,
        "<" => |left, right| left < right,
        "<=" => |left, right| left <= right,
        ">" => |left, right| left > right,
        ">=" => |left, right| left >= right,
        _ => return None,
    })
}

// An evaluated C comparison must have a defined arithmetic operand. Unselected
// expressions use only the authenticated shape, never this missing value.
fn prove_induction_arithmetic_comparison(
    nodes: &[Node],
    at: StaticValueLocation,
    induction: &StaticInduction<'_>,
) -> Option<InductionPredicateProof> {
    let (width, selected, end) =
        prove_induction_arithmetic_comparison_shape(nodes, at, induction)?;
    Some((width, selected?, end))
}

// This is source-time C induction, not a guest read. A leaf comparison
// must prove the same loop-local declaration, canonical token geometry and
// Clang ancestry on every unrolled trip. No C storage is projected.
fn prove_induction_comparison(
    nodes: &[Node],
    at: StaticValueLocation,
    induction: &StaticInduction<'_>,
) -> Option<InductionPredicateProof> {
    let [comparison, cast, variable, bound, ..] = nodes else {
        return None;
    };
    let operator = comparison.operation.as_deref()?;
    if !matches!(operator, "==" | "!=" | "<" | "<=" | ">" | ">=") {
        return None;
    }
    if !induction_binary_root(comparison, at, "i32") {
        return None;
    }
    let read_at = at.child_index(1, at.start, at.column)?;
    let name_end =
        prove_induction_counter_read(cast, variable, read_at, induction)?;
    let right_offset = name_end
        .checked_sub(at.start)?
        .checked_add(2)?
        .checked_add(u32::try_from(operator.len()).ok()?)?;
    let right_start = at.start.checked_add(right_offset)?;
    let right_column = at.column.checked_add(right_offset)?;
    let rhs = prove_for_literal_operand(
        bound,
        StaticValueLocation {
            column: right_column,
            depth: 0,
            id: variable.id.checked_add(1)?,
            line: at.line,
            parent: comparison.id,
            start: right_start,
        },
        induction.unsigned,
        induction.source,
    )?;
    source_induction_operator(induction, name_end, operator)?;
    if !source_word(
        comparison,
        at.start,
        bound.span.end.byte,
        at.line,
        at.column,
    ) {
        return None;
    }
    let selected = match operator {
        "==" => induction.value == rhs,
        "!=" => induction.value != rhs,
        "<" => induction.value < rhs,
        "<=" => induction.value <= rhs,
        ">" => induction.value > rhs,
        ">=" => induction.value >= rhs,
        _ => return None,
    };
    Some((4, selected, bound.span.end.byte))
}

// A C scalar test of the protected loop counter is pure even without an
// explicit comparison. Only the authenticated induction declaration is known;
// the latest byte read from the guest is never available to this proof.
fn prove_induction_truth(
    nodes: &[Node],
    at: StaticValueLocation,
    induction: &StaticInduction<'_>,
) -> Option<InductionPredicateProof> {
    let [read, variable, ..] = nodes else {
        return None;
    };
    let end = prove_induction_counter_read(read, variable, at, induction)?;
    Some((2, induction.value != 0, end))
}

// Parentheses and Boolean negation are checked against their exact Clang
// child and source extent. Their operand can itself contain induction
// comparisons; a runtime guest value is never evaluated at compile time.
fn prove_induction_prefix(
    nodes: &[Node],
    at: StaticValueLocation,
    induction: &StaticInduction<'_>,
) -> Option<InductionPredicateProof> {
    let node = nodes.first()?;
    let (grouped, child_at) = induction_prefix_location(node, at, induction)?;
    let (inner_width, inner_value, inner_end) =
        prove_induction_value(nodes.get(1..)?, child_at, induction)?;
    let (width, end) = finish_induction_prefix(
        node,
        at,
        induction,
        (grouped, inner_width, inner_end),
    )?;
    Some((
        width,
        if grouped {
            inner_value
        } else {
            !inner_value
        },
        end,
    ))
}

fn induction_prefix_location(
    node: &Node,
    at: StaticValueLocation,
    induction: &StaticInduction<'_>,
) -> Option<(bool, StaticValueLocation)> {
    let grouped = match (node.kind.as_str(), node.operation.as_deref()) {
        ("parenthesized-expression", None) => true,
        ("unary-expression", Some("!")) => false,
        _ => return None,
    };
    if node.id != at.id
        || node.parent != at.parent
        || node.type_name.as_deref() != Some("i32")
        || node.reference.is_some()
        || !metadata_empty(node)
    {
        return None;
    }
    source_induction_bytes(
        induction,
        at.start,
        if grouped {
            "("
        } else {
            "!"
        },
    )?;
    let child_at = at.child(
        at.id.checked_add(1)?,
        at.start.checked_add(1)?,
        at.column.checked_add(1)?,
    )?;
    Some((grouped, child_at))
}

fn finish_induction_prefix(
    node: &Node,
    at: StaticValueLocation,
    induction: &StaticInduction<'_>,
    (grouped, inner_width, inner_end): (bool, usize, u32),
) -> Option<(usize, u32)> {
    let end = if grouped {
        source_induction_bytes(induction, inner_end, ")")?;
        inner_end.checked_add(1)?
    } else {
        inner_end
    };
    let width = inner_width.checked_add(1)?;
    (width <= MAX_STATIC_PREDICATE_NODES
        && source_word(node, at.start, end, at.line, at.column))
    .then_some((width, end))
}

// The original C spelling must bind every induction predicate operator and
// grouping delimiter. Span length cannot distinguish && from || or ! from +.
fn source_induction_bytes(
    induction: &StaticInduction<'_>,
    start: u32,
    spelling: &str,
) -> Option<()> {
    if let Some(source) = induction.source {
        let offset = usize::try_from(start).ok()?;
        (source.get(offset..offset.checked_add(spelling.len())?)
            == Some(spelling.as_bytes()))
        .then_some(())?;
    }
    Some(())
}

fn source_induction_operator(
    induction: &StaticInduction<'_>,
    preceding_end: u32,
    spelling: &str,
) -> Option<()> {
    source_induction_bytes(induction, preceding_end.checked_add(1)?, spelling)
}

// Grouping and logical negation remain pure when the child is pure, even if
// the child's evaluation would be undefined. Verify original punctuation,
// preorder, source coordinates and the entire skipped child before accepting
// the shape. No unchecked value may escape this proof.
fn prove_skipped_induction_prefix_shape(
    nodes: &[Node],
    at: StaticValueLocation,
    induction: &StaticInduction<'_>,
) -> Option<(usize, u32)> {
    let node = nodes.first()?;
    let (grouped, child_at) = induction_prefix_location(node, at, induction)?;
    let (inner_width, inner_end) =
        prove_skipped_induction_shape(nodes.get(1..)?, child_at, induction)?;
    finish_induction_prefix(
        node,
        at,
        induction,
        (grouped, inner_width, inner_end),
    )
}

// Every skipped C expression must retain pure source/Clang ancestry. Basic
// arithmetic, comparisons and grouping have direct shape-only proofs. Other
// supported expressions may use a different defined counter witness, but
// that witness value is always discarded, never used to select guest effects.
// Unsupported or effectful expressions still refuse conservatively.
fn prove_skipped_induction_shape(
    nodes: &[Node],
    at: StaticValueLocation,
    induction: &StaticInduction<'_>,
) -> Option<(usize, u32)> {
    (at.depth < MAX_STATIC_PREDICATE_DEPTH && induction.source.is_some())
        .then_some(())?;
    // The same source- and Clang-authenticated primitive induction arithmetic
    // remains pure even if its actual evaluation would be undefined. Do not
    // invent a substitute value: the caller can use this shape only for a C
    // operand proven not to execute.
    if let Some((width, _, end)) =
        prove_induction_arithmetic_shape(nodes, at, induction)
    {
        return Some((width, end));
    }
    if let Some((width, _, end)) =
        prove_induction_arithmetic_comparison_shape(nodes, at, induction)
    {
        return Some((width, end));
    }
    if let Some((width, end)) =
        prove_skipped_induction_prefix_shape(nodes, at, induction)
    {
        return Some((width, end));
    }
    [0i32, 1i32, -1i32].into_iter().find_map(|value| {
        prove_induction_value(nodes, at, &StaticInduction {
            value,
            ..*induction
        })
        .map(|(width, _, end)| (width, end))
    })
}

// Validate source punctuation recursively; complete node shape and values
// have already passed the independent bounded static-expression evaluator.
fn authenticate_induction_static_prefix(
    nodes: &[Node],
    at: StaticValueLocation,
    induction: &StaticInduction<'_>,
    width: usize,
) -> Option<()> {
    let grouped = nodes.first()?.kind == "parenthesized-expression";
    source_induction_bytes(
        induction,
        at.start,
        if grouped {
            "("
        } else {
            "!"
        },
    )?;
    let child_at = at.child(
        at.id.checked_add(1)?,
        at.start.checked_add(1)?,
        at.column.checked_add(1)?,
    )?;
    let (child_width, _) =
        prove_induction_static_value(nodes.get(1..)?, child_at, induction)?;
    if grouped {
        source_induction_bytes(induction, nodes.get(1)?.span.end.byte, ")")?;
    }
    (child_width.checked_add(1)? == width).then_some(())
}

fn induction_static_binary_right_location(
    at: StaticValueLocation,
    left: &Node,
    operator: &str,
    right_index: usize,
) -> Option<StaticValueLocation> {
    let gap = u32::try_from(operator.len()).ok()?.checked_add(2)?;
    at.child(
        at.id.checked_add(u32::try_from(right_index).ok()?)?,
        left.span.end.byte.checked_add(gap)?,
        left.span.end.column.checked_add(gap)?,
    )
}

fn authenticate_induction_static_binary(
    nodes: &[Node],
    at: StaticValueLocation,
    induction: &StaticInduction<'_>,
    width: usize,
) -> Option<()> {
    let left_at = at.child_index(1, at.start, at.column)?;
    let (left_width, _) =
        prove_induction_static_value(nodes.get(1..)?, left_at, induction)?;
    let left = nodes.get(1)?;
    let operator = nodes.first()?.operation.as_deref()?;
    source_induction_operator(induction, left.span.end.byte, operator)?;
    let right_index = left_width.checked_add(1)?;
    let right_at = induction_static_binary_right_location(
        at,
        left,
        operator,
        right_index,
    )?;
    let (right_width, _) = prove_induction_static_value(
        nodes.get(right_index..)?,
        right_at,
        induction,
    )?;
    (right_index.checked_add(right_width)? == width).then_some(())
}

// Static constants inside source-backed induction predicates must have the
// same spelling as their original C tokens, not just plausible Clang spans.
// A forged constant-only subtree can otherwise change a compile-time branch
// decision while passing the normalized source digest check.
fn prove_induction_static_value(
    nodes: &[Node],
    at: StaticValueLocation,
    induction: &StaticInduction<'_>,
) -> Option<(usize, i32)> {
    let (width, value) = prove_static_value(nodes, at)?;
    if induction.source.is_none() {
        return Some((width, value));
    }
    let node = nodes.first()?;
    match node.kind.as_str() {
        "integer-literal" => {
            source_induction_bytes(
                induction,
                at.start,
                node.literal.as_deref()?,
            )?;
        },
        "unary-expression" | "parenthesized-expression" => {
            authenticate_induction_static_prefix(nodes, at, induction, width)?;
        },
        "binary-expression" => {
            authenticate_induction_static_binary(nodes, at, induction, width)?;
        },
        _ => return None,
    }
    Some((width, value))
}

// A selected C operand needs its actual value. An unselected operand still
// needs a complete independent pure/source/Clang proof, but its actual C
// arithmetic may be undefined without affecting the enclosing expression.
fn prove_induction_arm(
    nodes: &[Node],
    at: StaticValueLocation,
    induction: &StaticInduction<'_>,
    selected: bool,
) -> Option<InductionArmProof> {
    match prove_induction_value(nodes, at, induction) {
        Some((width, value, end)) => {
            Some((width, selected.then_some(value), end))
        },
        None if !selected => {
            prove_skipped_induction_shape(nodes, at, induction)
                .map(|(width, end)| (width, None, end))
        },
        None => None,
    }
}

fn prove_induction_operand_after(
    nodes: &[Node],
    at: StaticValueLocation,
    induction: &StaticInduction<'_>,
    (index, previous_end, operator, selected): (usize, u32, &str, bool),
) -> Option<InductionArmProof> {
    source_induction_operator(induction, previous_end, operator)?;
    let gap = if matches!(operator, "?" | ":") {
        3
    } else {
        4
    };
    let start = previous_end.checked_add(gap)?;
    let child = at.child_at(index, start)?;
    prove_induction_arm(nodes.get(index..)?, child, induction, selected)
}

// Clang's conditional-expression has three direct subtrees in preorder.
// Every arm must be independently source-proven even if that arm is never
// selected by the finite induction value. ` ? ` and ` : ` are exact token
// gaps; guest input and side effects cannot participate in these branches.
fn prove_induction_ternary(
    nodes: &[Node],
    at: StaticValueLocation,
    induction: &StaticInduction<'_>,
) -> Option<InductionPredicateProof> {
    let ternary = nodes.first()?;
    if !induction_expression_root(ternary, at, "i32")
        || ternary.kind != "conditional-expression"
        || ternary.operation.is_some()
    {
        return None;
    }
    let condition_at = at.child_index(1, at.start, at.column)?;
    let (condition_width, condition, condition_end) =
        prove_induction_value(nodes.get(1..)?, condition_at, induction)?;
    let true_index = condition_width.checked_add(1)?;
    let (true_width, true_value, true_end) = prove_induction_operand_after(
        nodes,
        at,
        induction,
        (true_index, condition_end, "?", condition),
    )?;
    let false_index = true_index.checked_add(true_width)?;
    let (false_width, false_value, false_end) = prove_induction_operand_after(
        nodes,
        at,
        induction,
        (false_index, true_end, ":", !condition),
    )?;
    let width = false_index.checked_add(false_width)?;
    at.valid_extent(ternary, width, false_end).then_some((
        width,
        if condition {
            true_value?
        } else {
            false_value?
        },
        false_end,
    ))
}

// Short-circuit only the integer value: validate the entire C source and
// pinned AST, even for a branch whose arithmetic need not be defined.
fn prove_induction_logical(
    nodes: &[Node],
    at: StaticValueLocation,
    induction: &StaticInduction<'_>,
) -> Option<InductionPredicateProof> {
    let node = nodes.first()?;
    if !induction_expression_root(node, at, "i32") {
        return None;
    }
    let operator = node.operation.as_deref()?;
    let left_at = at.child_index(1, at.start, at.column)?;
    let (left_width, left, left_end) =
        prove_induction_value(nodes.get(1..)?, left_at, induction)?;
    let right_index = left_width.checked_add(1)?;
    let short_circuited = if operator == "&&" {
        !left
    } else {
        left
    };
    let (right_width, right, right_end) = prove_induction_operand_after(
        nodes,
        at,
        induction,
        (right_index, left_end, operator, !short_circuited),
    )?;
    let width = right_index.checked_add(right_width)?;
    if !at.valid_extent(node, width, right_end) {
        return None;
    }
    let selected = if short_circuited {
        left
    } else {
        right?
    };
    Some((width, selected, right_end))
}

// Each selected enclosing counter retains its source token, Clang declaration
// binding and value, including when the intermediate loop has a different name.
fn enclosing_induction<'name>(
    induction: &StaticInduction<'name>,
) -> Option<StaticInduction<'name>> {
    let counter = induction.outer?;
    Some(StaticInduction {
        name: counter.name,
        outer: induction.outermost,
        outermost: None,
        reference: counter.reference,
        source: induction.source,
        unsigned: counter.unsigned,
        value: counter.value,
    })
}

fn induction_scopes<'name>(
    induction: &StaticInduction<'name>,
) -> impl Iterator<Item = StaticInduction<'name>> + use<'name> {
    successors(Some(*induction), enclosing_induction)
}

// Admit only fully proven, pure logical combinations of exact induction
// comparisons or already-proven source constants. Both sides are authenticated
// regardless of short-circuit selection, so no effect can hide on an arm.
fn prove_induction_value(
    nodes: &[Node],
    at: StaticValueLocation,
    induction: &StaticInduction<'_>,
) -> Option<InductionPredicateProof> {
    if at.depth >= MAX_STATIC_PREDICATE_DEPTH {
        return None;
    }
    let node = nodes.first()?;
    if node.kind == "binary-expression"
        && matches!(node.operation.as_deref(), Some("&&" | "||"))
    {
        return prove_induction_logical(nodes, at, induction);
    }
    if node.kind == "conditional-expression" {
        return prove_induction_ternary(nodes, at, induction);
    }
    if node.kind == "cast-expression" {
        return induction_scopes(induction)
            .find_map(|counter| prove_induction_truth(nodes, at, &counter));
    }
    if node.kind == "binary-expression"
        && matches!(
            node.operation.as_deref(),
            Some("%" | "/" | "+" | "-" | "*" | "&" | "^" | "|")
        )
    {
        let (width, value, end) =
            induction_scopes(induction).find_map(|counter| {
                prove_induction_arithmetic(nodes, at, &counter)
            })?;
        return Some((width, value != 0, end));
    }
    if let Some((width, value)) =
        prove_induction_static_value(nodes, at, induction)
    {
        return Some((width, value != 0, node.span.end.byte));
    }
    if matches!(
        node.kind.as_str(),
        "unary-expression" | "parenthesized-expression"
    ) {
        return prove_induction_prefix(nodes, at, induction);
    }
    induction_scopes(induction).find_map(|counter| {
        prove_induction_arithmetic_comparison(nodes, at, &counter)
            .or_else(|| prove_induction_comparison(nodes, at, &counter))
    })
}

fn prove_induction_predicate(
    nodes: &[Node],
    conditional: &Node,
    induction: &StaticInduction<'_>,
) -> Option<(usize, bool)> {
    let begin = &conditional.span.begin;
    let (width, selected, _) = prove_induction_value(
        nodes,
        StaticValueLocation {
            column: begin.column.checked_add(4)?,
            depth: 0,
            id: conditional.id.checked_add(1)?,
            line: begin.line,
            parent: conditional.id,
            start: begin.byte.checked_add(4)?,
        },
        induction,
    )?;
    Some((width, selected))
}

// All static predicates are pure, bounded expression trees. Prove every
// operand even for `&&` and `||`: skipping an unknown side effect is unsafe.
fn prove_static_predicate(
    nodes: &[Node],
    conditional: &Node,
    induction: Option<&StaticInduction<'_>>,
) -> Option<(usize, bool)> {
    if let Some(static_induction) = induction {
        // An entire branch can use only an enclosing counter. Retain every
        // complete source/Clang proof instead of guessing a counter value.
        if let Some(result) =
            induction_scopes(static_induction).find_map(|counter| {
                prove_induction_predicate(nodes, conditional, &counter)
            })
        {
            return Some(result);
        }
        // Preserve fully constant predicates that the induction-specific
        // logical grammar does not admit, but never reenter the AST-only
        // projector after a source-backed proof fails.
        if static_induction.source.is_some() {
            let begin = &conditional.span.begin;
            let (width, value) = prove_induction_static_value(
                nodes,
                StaticValueLocation {
                    column: begin.column.checked_add(4)?,
                    depth: 0,
                    id: conditional.id.checked_add(1)?,
                    line: begin.line,
                    parent: conditional.id,
                    start: begin.byte.checked_add(4)?,
                },
                static_induction,
            )?;
            return Some((width, value != 0));
        }
    }
    let begin = &conditional.span.begin;
    let (width, value) = prove_static_value(nodes, StaticValueLocation {
        column: begin.column.checked_add(4)?,
        depth: 0,
        id: conditional.id.checked_add(1)?,
        line: begin.line,
        parent: conditional.id,
        start: begin.byte.checked_add(4)?,
    })?;
    Some((width, value != 0))
}

// C converts a signed int to unsigned char modulo 256, then promotes the
// resulting u8 back to signed int at putchar's call boundary. The two cast
// nodes must cover the *same* original `(unsigned char)` source expression;
// no source-independent AST cast annotation is sufficient. The nested
// expression may perform checked signed arithmetic, but never guest I/O.
fn prove_total_byte_narrowing(
    nodes: &[Node],
    scope: &TotalByteScope<'_, '_>,
    position: GuardPosition,
) -> Option<TotalByteGuardProof> {
    let [promoted, narrowed, rest @ ..] = nodes else {
        return None;
    };
    if !pure_integer_root(
        promoted,
        "cast-expression",
        position.parent,
        position.expected_id,
    ) || promoted.operation.as_deref() != Some("integral-cast")
        || narrowed.id != promoted.id.checked_add(1)?
        || narrowed.parent != promoted.id
        || narrowed.kind != "cast-expression"
        || narrowed.type_name.as_deref() != Some("u8")
        || narrowed.operation.as_deref() != Some("integral-cast")
        || narrowed.reference.is_some()
        || !metadata_empty(narrowed)
        || narrowed.span != promoted.span
    {
        return None;
    }
    let (child_width, child, values) =
        prove_total_byte_guard(rest, scope, position.child(narrowed, 1)?)?;
    let spelling = format!("(unsigned char){child}");
    pure_expression_source(promoted, &spelling, scope.source)?;
    pure_expression_source(narrowed, &spelling, scope.source)?;
    let mut narrowed_values = Box::new([None; 256]);
    for (result, value) in narrowed_values.iter_mut().zip(values.iter()) {
        *result = value.map(|signed| signed.rem_euclid(256));
    }
    let width = child_width.checked_add(2)?;
    (width <= MAX_STATIC_PREDICATE_NODES).then_some((
        width,
        spelling,
        narrowed_values,
    ))
}

// Successful getchar/putchar returns are in [0, 255]. Prove a pure
// predicate's complete truth set over that finite domain, then select a
// statement only if all bytes agree. This includes tautologies whose leaves
// individually depend on the guest input. Neither the byte's actual value
// nor a guest conditional is predicted at compile time. Every operand must
// be pure and source-authenticated; only executed operands must be defined.
fn prove_total_byte_guard(
    nodes: &[Node],
    scope: &TotalByteScope<'_, '_>,
    position: GuardPosition,
) -> Option<TotalByteGuardProof> {
    (position.depth < MAX_STATIC_PREDICATE_DEPTH).then_some(())?;
    let root = nodes.first()?;
    if root.kind == "parenthesized-expression"
        || (root.kind == "unary-expression"
            && matches!(root.operation.as_deref(), Some("!" | "+" | "-" | "~")))
    {
        return prove_total_byte_unary(nodes, scope, position);
    }
    if root.kind == "cast-expression"
        && root.operation.as_deref() == Some("integral-cast")
    {
        return prove_total_byte_narrowing(nodes, scope, position);
    }
    if root.kind == "conditional-expression" {
        return prove_total_byte_ternary(nodes, scope, position);
    }
    if root.kind == "binary-expression"
        && matches!(
            root.operation.as_deref(),
            Some(
                "&&" | "||"
                    | "^"
                    | "&"
                    | "|"
                    | "+"
                    | "-"
                    | "*"
                    | "/"
                    | "%"
                    | "<<"
                    | ">>"
                    | "=="
                    | "!="
                    | "<"
                    | "<="
                    | ">"
                    | ">="
            )
        )
    {
        let compound = prove_total_byte_binary(nodes, scope, position);
        if compound.is_some() {
            return compound;
        }
        // Keep the older source-checked byte/mask and zero-test leaf path;
        // arithmetic remains closed if its complete proof cannot be made.
    }
    if matches!(root.operation.as_deref(), Some("==" | "!="))
        && let Some(proof) =
            prove_total_byte_zero_comparison(nodes, scope, position)
    {
        return Some(proof);
    }
    prove_total_byte_leaf(nodes, scope, position)
}

// Grouping and unary operations preserve exact signed C integer semantics.
fn prove_total_byte_unary(
    nodes: &[Node],
    scope: &TotalByteScope<'_, '_>,
    position: GuardPosition,
) -> Option<TotalByteGuardProof> {
    let root = nodes.first()?;
    if !pure_integer_root(
        root,
        &root.kind,
        position.parent,
        position.expected_id,
    ) || (root.kind == "parenthesized-expression"
        && root.operation.is_some())
    {
        return None;
    }
    let (child_width, child, child_values) =
        position.prove_child(nodes, scope, (root, 1))?;
    let operator = root.operation.as_deref();
    let spelling = if root.kind == "parenthesized-expression" {
        format!("({child})")
    } else {
        format!("{}{child}", operator?)
    };
    pure_expression_source(root, &spelling, scope.source)?;
    let values = if root.kind == "parenthesized-expression" {
        child_values
    } else {
        let mut results = Box::new([None; 256]);
        for (result, possible_operand) in
            results.iter_mut().zip(child_values.iter().copied())
        {
            *result = possible_operand.and_then(|operand| match operator? {
                "!" => Some(i32::from(operand == 0i32)),
                "+" => Some(operand),
                "-" => operand.checked_neg(),
                "~" => Some(!operand),
                _ => None,
            });
        }
        results
    };
    // Clang folds a literal unary expression such as `-1` into an
    // annotated constant. Treat the annotation as another checkable
    // claim, never as authority to replace actual guest-byte values.
    if let Some(annotation) = root.constant_integer.as_deref() {
        let constant = annotation.parse::<i32>().ok()?;
        (constant.to_string() == annotation
            && values
                .iter()
                .all(|value| value.is_none_or(|actual| actual == constant)))
        .then_some(())?;
    }
    let width = child_width.checked_add(1)?;
    (width <= MAX_STATIC_PREDICATE_NODES).then_some((width, spelling, values))
}

// Source-checked comparison with zero converts any proven pure integer
// predicate into an exact 0/1 C result. The proof does not require the
// underlying mask's value to be Boolean (e.g. `current & 2`).
fn prove_total_byte_zero_comparison(
    nodes: &[Node],
    scope: &TotalByteScope<'_, '_>,
    position: GuardPosition,
) -> Option<TotalByteGuardProof> {
    let root = nodes.first()?;
    let operator = root.operation.as_deref()?;
    pure_integer_root(
        root,
        "binary-expression",
        position.parent,
        position.expected_id,
    )
    .then_some(())?;
    let (left_width, left, left_values) =
        position.prove_child(nodes, scope, (root, 1))?;
    let index = left_width.checked_add(1)?;
    let digits = pure_guard_decimal_literal(
        nodes.get(index)?,
        root,
        index,
        left.len().checked_add(operator.len())?.checked_add(2)?,
    )?;
    (digits == "0").then_some(())?;
    let spelling = format!("{left} {operator} 0");
    pure_expression_source(root, &spelling, scope.source)?;
    let values = match operator {
        "==" => Box::new(
            (*left_values)
                .map(|value| value.map(|actual| i32::from(actual == 0i32))),
        ),
        "!=" => Box::new(
            (*left_values)
                .map(|value| value.map(|actual| i32::from(actual != 0i32))),
        ),
        _ => return None,
    };
    let width = index.checked_add(1)?;
    (width <= MAX_STATIC_PREDICATE_NODES).then_some((width, spelling, values))
}

// Reconstruct both pure integer operands in Clang preorder, then verify the
// original C spelling and i32 parent. Every successful byte must have a
// well-defined result; overflow, invalid shifts and zero divisors reject.
fn checked_c_byte_guard_binary(
    operator: &str,
    left: i32,
    right: i32,
) -> Option<i32> {
    match operator {
        "+" => left.checked_add(right),
        "-" => left.checked_sub(right),
        "*" => left.checked_mul(right),
        "/" => left.checked_div(right),
        "%" => left.checked_rem(right),
        "<<" => {
            // Signed left shifts must have a nonnegative operand and a
            // representable result in signed 32-bit C int.
            (left >= 0).then_some(())?;
            let shift = u32::try_from(right).ok()?;
            (shift < 32).then_some(())?;
            i32::try_from(i64::from(left).checked_shl(shift)?).ok()
        },
        ">>" => {
            // Right shift of a negative signed value is implementation-
            // defined; this proof only admits portable positive shifts.
            (left >= 0).then_some(())?;
            let shift = u32::try_from(right).ok()?;
            (shift < 32).then_some(left >> shift)
        },
        "^" => Some(left ^ right),
        "&" => Some(left & right),
        "|" => Some(left | right),
        "==" => Some(i32::from(left == right)),
        "!=" => Some(i32::from(left != right)),
        "<" => Some(i32::from(left < right)),
        "<=" => Some(i32::from(left <= right)),
        ">" => Some(i32::from(left > right)),
        ">=" => Some(i32::from(left >= right)),
        "&&" => Some(i32::from(left != 0 && right != 0)),
        "||" => Some(i32::from(left != 0 || right != 0)),
        _ => None,
    }
}

// Reconstruct both pure operands in Clang preorder, then verify the exact
// original C spelling and i32 parent before selecting either statement arm.
fn prove_total_byte_binary(
    nodes: &[Node],
    scope: &TotalByteScope<'_, '_>,
    position: GuardPosition,
) -> Option<TotalByteGuardProof> {
    let root = nodes.first()?;
    let operator = root.operation.as_deref()?;
    pure_integer_root(
        root,
        "binary-expression",
        position.parent,
        position.expected_id,
    )
    .then_some(())?;
    let (left_width, left, left_values) =
        position.prove_child(nodes, scope, (root, 1))?;
    let right_index = left_width.checked_add(1)?;
    let (right_width, right, right_values) =
        position.prove_child(nodes, scope, (root, right_index))?;
    let width = right_index.checked_add(right_width)?;
    (width <= MAX_STATIC_PREDICATE_NODES).then_some(())?;
    let spelling = format!("{left} {operator} {right}");
    pure_expression_source(root, &spelling, scope.source)?;
    let mut values = Box::new([None; 256]);
    for ((result, left_operand), right_operand) in values
        .iter_mut()
        .zip(left_values.iter().copied())
        .zip(right_values.iter().copied())
    {
        *result = match left_operand {
            None => None,
            Some(0i32) if operator == "&&" => Some(0i32),
            Some(lhs) if operator == "||" && lhs != 0i32 => Some(1i32),
            Some(lhs) => right_operand.and_then(|rhs| {
                checked_c_byte_guard_binary(operator, lhs, rhs)
            }),
        };
    }
    Some((width, spelling, values))
}

// C's conditional expression chooses its second or third operand separately
// for every successful guest byte. Each subtree must be pure and independently
// source-proven, including the arm that a particular byte would not execute.
// The compiler only folds the finite predicate truth set, never a guest value.
fn prove_total_byte_ternary(
    nodes: &[Node],
    scope: &TotalByteScope<'_, '_>,
    position: GuardPosition,
) -> Option<TotalByteGuardProof> {
    let root = nodes.first()?;
    (pure_integer_root(
        root,
        "conditional-expression",
        position.parent,
        position.expected_id,
    ) && root.operation.is_none())
    .then_some(())?;
    let (condition_width, condition, condition_values) =
        position.prove_child(nodes, scope, (root, 1))?;
    let true_index = condition_width.checked_add(1)?;
    let (true_width, when_true, true_values) =
        position.prove_child(nodes, scope, (root, true_index))?;
    let false_index = true_index.checked_add(true_width)?;
    let (false_width, when_false, false_values) =
        position.prove_child(nodes, scope, (root, false_index))?;
    let width = false_index.checked_add(false_width)?;
    (width <= MAX_STATIC_PREDICATE_NODES).then_some(())?;
    let spelling = format!("{condition} ? {when_true} : {when_false}");
    pure_expression_source(root, &spelling, scope.source)?;
    let mut values = Box::new([None; 256]);
    for (((result, condition_value), true_value), false_value) in values
        .iter_mut()
        .zip(condition_values.iter().copied())
        .zip(true_values.iter().copied())
        .zip(false_values.iter().copied())
    {
        *result = match condition_value {
            Some(0i32) => false_value,
            Some(_) => true_value,
            None => None,
        };
    }
    Some((width, spelling, values))
}

// Bind a pure i32 predicate literal to its exact C23 token and Clang value.
// The normalized node holds a decimal value, but its source may be radix-
// spelled; the token parser is shared with the frontend source identity gate.
fn source_proven_byte_guard_literal(
    node: &Node,
    expected_id: u32,
    parent: u32,
    source: &[u8],
) -> Option<(i32, String)> {
    let canonical = node.literal.as_deref()?;
    let value = canonical.parse::<i32>().ok()?;
    let start = node.span.begin.byte;
    let end = node.span.end.byte;
    let token =
        source.get(usize::try_from(start).ok()?..usize::try_from(end).ok()?)?;
    if !(value >= 0i32
        && canonical == value.to_string()
        && source_integer_token_value(token)? == u64::try_from(value).ok()?
        && node.id == expected_id
        && node.parent == parent
        && node.kind == "integer-literal"
        && node.type_name.as_deref() == Some("i32")
        && node.operation.is_none()
        && node.reference.is_none()
        && node.name.is_none()
        && node.definition.is_none()
        && node.inline_specified.is_none()
        && node.linkage.is_none()
        && node.storage_class.is_none()
        && node.storage_duration.is_none()
        && node.constant_integer.as_deref() == Some(canonical)
        && source_word(
            node,
            start,
            end,
            node.span.begin.line,
            node.span.begin.column,
        ))
    {
        return None;
    }
    Some((value, str::from_utf8(token).ok()?.to_owned()))
}

// Every leaf is an exact pure Clang/source predicate of the same resident
// byte. Enumerate the entire 256-value successful-input domain, rather than
// approximating with independently constant leaves. A bitmap keeps logical
// composition exact even when each leaf changes truth over that domain.
fn prove_total_byte_leaf(
    nodes: &[Node],
    scope: &TotalByteScope<'_, '_>,
    position: GuardPosition,
) -> Option<TotalByteGuardProof> {
    // A canonical C integer literal has one truth value for every successful
    // guest byte. Recover its exact original spelling and pinned Clang node,
    // rather than trusting a host-calculated constant detached from source.
    let root = nodes.first()?;
    if root.kind == "integer-literal" {
        let (value, spelling) = source_proven_byte_guard_literal(
            root,
            position.expected_id,
            position.parent,
            scope.source,
        )?;
        pure_expression_source(root, &spelling, scope.source)?;
        return Some((1, spelling, Box::new([Some(value); 256])));
    }
    // A source-proven identity retains the byte; its zero test produces
    // the complementary Boolean domain. No runtime branch is invented.
    if let Some((width, spelling, nonzero)) = prove_byte_zero_guard(
        nodes,
        scope.local,
        scope.body,
        scope.previous,
        position.parent,
        position.expected_id,
        position.depth.checked_add(1)?,
        scope.source,
    ) {
        let values = total_byte_zero_values(root.operation.as_deref(), nonzero);
        return (width <= MAX_STATIC_PREDICATE_NODES)
            .then_some((width, spelling, values));
    }
    prove_total_byte_mask_leaf(nodes, scope, position)
}

fn total_byte_zero_values(
    operator: Option<&str>,
    nonzero: bool,
) -> BytePredicateValues {
    let mut values = Box::new([None; 256]);
    for (signed_byte, result) in (0i32..=255i32).zip(values.iter_mut()) {
        *result = Some(if operator == Some("!=") {
            i32::from(signed_byte != 0i32)
        } else if nonzero {
            signed_byte
        } else {
            i32::from(signed_byte == 0i32)
        });
    }
    values
}

fn prove_total_byte_mask_leaf(
    nodes: &[Node],
    scope: &TotalByteScope<'_, '_>,
    position: GuardPosition,
) -> Option<TotalByteGuardProof> {
    let root = nodes.first()?;
    let (width, spelling) = prove_pure_byte_guard(
        nodes,
        scope.local,
        scope.body,
        scope.previous,
        position.parent,
        position.expected_id,
        position.depth.checked_add(1)?,
        scope.source,
    )?;
    let literal = nodes
        .get(width.checked_sub(1)?)?
        .literal
        .as_deref()?
        .parse::<i32>()
        .ok()?;
    let operation = root.operation.as_deref()?;
    let mut values = Box::new([None; 256]);
    for (byte, result) in (0i32..=255i32).zip(values.iter_mut()) {
        let value = match operation {
            "<" => i32::from(byte < literal),
            "<=" => i32::from(byte <= literal),
            ">" => i32::from(byte > literal),
            ">=" => i32::from(byte >= literal),
            "==" => i32::from(byte == literal),
            "!=" => i32::from(byte != literal),
            "&" => byte & literal,
            _ => return None,
        };
        *result = Some(value);
    }
    (width <= MAX_STATIC_PREDICATE_NODES).then_some((width, spelling, values))
}

#[expect(
    clippy::too_many_arguments,
    reason = "retain the source and Clang predicate envelope context"
)]
fn prove_total_byte_if_predicate(
    nodes: &[Node],
    body: &Node,
    previous: u32,
    conditional: &Node,
    local: Option<&LocalDeclaration<'_>>,
    source: Option<&[u8]>,
) -> Option<TotalByteIfProof> {
    let (width, _, values) = prove_total_byte_guard(
        nodes,
        &TotalByteScope {
            body,
            local,
            previous,
            source: source?,
        },
        GuardPosition::root(conditional.id, conditional.id.checked_add(1)?),
    )?;
    // No successful guest byte may execute an undefined integer operation.
    // Undefined values in unselected &&, || and ?: arms are harmless only
    // after the complete source/AST expression has been authenticated.
    if values.iter().any(Option::is_none) {
        return None;
    }
    let selected = if values
        .iter()
        .all(|value| value.is_some_and(|actual| actual != 0i32))
    {
        Some(true)
    } else if values.iter().all(|value| *value == Some(0i32)) {
        Some(false)
    } else {
        None
    };
    Some((width, selected, values))
}

// Two arms can be folded without predicting the guest byte only when their
// source-proven traces write that same resident byte the same number of times.
// No input, assignment, local storage update, or control exit is erased. The
// output nodes remain source-authenticated even though their spans differ.
fn equivalent_pure_byte_outputs(
    then_effects: &[StaticIfEffect<'_>],
    else_effects: &[StaticIfEffect<'_>],
) -> bool {
    !then_effects.is_empty()
        && then_effects.len() == else_effects.len()
        && then_effects.iter().zip(else_effects).all(|(left, right)| {
            left.input.is_none()
                && right.input.is_none()
                && left.assigned_local.is_none()
                && right.assigned_local.is_none()
                && left.loop_exit.is_none()
                && right.loop_exit.is_none()
                && !left.outputs.is_empty()
                && left.outputs.len() == right.outputs.len()
        })
}

// Preserve the complete authenticated output trace only when its contents
// cannot depend on a source-C branch that is still variable at guest runtime.
fn select_byte_if_effects<'node>(
    condition_true: Option<bool>,
    then_effects: Vec<StaticIfEffect<'node>>,
    else_effects: Vec<StaticIfEffect<'node>>,
) -> Option<Vec<StaticIfEffect<'node>>> {
    match condition_true {
        Some(true) => Some(then_effects),
        Some(false) => Some(else_effects),
        None if equivalent_pure_byte_outputs(&then_effects, &else_effects) => {
            Some(then_effects)
        },
        None => None,
    }
}

// Partition only reachable bytes. Both arrays share the same finite domain;
// an undefined reachable value refuses rather than selecting either arm.
fn partition_byte_domains(
    active: Option<&ByteTruthDomain>,
    values: Option<&BytePredicateArray>,
    condition: Option<bool>,
) -> Option<ByteDomainPartition> {
    let mut then_domain = [false; 256];
    let mut else_domain = [false; 256];
    let all_bytes = [true; 256];
    for (byte, ((then_byte, else_byte), enabled)) in then_domain
        .iter_mut()
        .zip(else_domain.iter_mut())
        .zip(active.unwrap_or(&all_bytes))
        .enumerate()
    {
        if !enabled {
            continue;
        }
        let truth = match values {
            Some(operands) => (*operands.get(byte)?)? != 0i32,
            None => condition?,
        };
        *then_byte = truth;
        *else_byte = !truth;
    }
    Some((then_domain, else_domain))
}

// Exact folded source-C predicates. Each bounded C call in both arms
// is authenticated before selecting guest effects. Invariant predicates
// over a successful guest byte also select an entire statement arm.

fn prove_then_arm_spacing(
    then_arm: &StaticIfArm<'_>,
    predicate_root: &Node,
    (line, alignment_column): (u32, u32),
    source: Option<&[u8]>,
) -> Option<()> {
    let then_inline = then_arm.begin
        == predicate_root.span.end.byte.checked_add(2)?
        && then_arm.begin_line == line
        && then_arm.begin_column
            == predicate_root.span.end.column.checked_add(2)?;
    // A direct (unbraced) C statement may follow on the next indented
    // line. The original bytes must be precisely `)`, LF and the four-space
    // deeper statement indentation; AST coordinates alone are insufficient.
    let then_multiline = !then_arm.braced
        && then_arm.begin_line == line.checked_add(1)?
        && then_arm.begin_column == alignment_column.checked_add(4)?
        && source.is_some_and(|witness| {
            let Some(indent) =
                usize::try_from(alignment_column.checked_add(3).unwrap_or(0))
                    .ok()
                    .filter(|amount| *amount <= 256)
            else {
                return false;
            };
            let expected = format!(")\n{}", " ".repeat(indent));
            match (
                usize::try_from(predicate_root.span.end.byte),
                usize::try_from(then_arm.begin),
            ) {
                (Ok(from), Ok(to)) => {
                    witness.get(from..to) == Some(expected.as_bytes())
                },
                _ => false,
            }
        });
    (then_inline || then_multiline).then_some(())
}

fn prove_else_arm_spacing(
    then_arm: &StaticIfArm<'_>,
    else_arm: &StaticIfArm<'_>,
    (else_root, alignment_column): (&Node, u32),
    source: Option<&[u8]>,
) -> Option<()> {
    let else_gap = if then_arm.braced {
        6
    } else {
        7
    };
    let else_inline = else_arm.begin == then_arm.end.checked_add(else_gap)?;
    // The canonical unbraced multi-line spelling includes the first
    // call's semicolon, a same-indent `else`, and the indented call.
    // No unexamined C statement or token may hide between these spans.
    let else_if_multiline = !then_arm.braced
        && else_root.kind == "if-statement"
        && else_arm.begin_line == then_arm.end_line.checked_add(1)?
        && else_arm.begin_column == alignment_column.checked_add(5)?
        && source.is_some_and(|witness| {
            let Some(indent) = alignment_column
                .checked_sub(1)
                .and_then(|indent_column| usize::try_from(indent_column).ok())
                .filter(|amount| *amount <= 256)
            else {
                return false;
            };
            let expected = format!(";\n{}else ", " ".repeat(indent));
            match (
                usize::try_from(then_arm.end),
                usize::try_from(else_arm.begin),
            ) {
                (Ok(from), Ok(to)) => {
                    witness.get(from..to) == Some(expected.as_bytes())
                },
                _ => false,
            }
        });
    let else_multiline = !then_arm.braced
        && else_arm.begin_line == then_arm.end_line.checked_add(2)?
        && else_arm.begin_column == alignment_column.checked_add(4)?
        && source.is_some_and(|witness| {
            let Some(indent) = alignment_column
                .checked_sub(1)
                .and_then(|indent_column| usize::try_from(indent_column).ok())
                .filter(|amount| *amount <= 256)
            else {
                return false;
            };
            let Some(call_indent) = indent.checked_add(4) else {
                return false;
            };
            let expected = format!(
                ";\n{}else\n{}",
                " ".repeat(indent),
                " ".repeat(call_indent),
            );
            match (
                usize::try_from(then_arm.end),
                usize::try_from(else_arm.begin),
            ) {
                (Ok(from), Ok(to)) => {
                    witness.get(from..to) == Some(expected.as_bytes())
                },
                _ => false,
            }
        });
    (else_inline || else_if_multiline || else_multiline).then_some(())
}

fn valid_if_root(
    conditional: &Node,
    location: StatementLocation<'_>,
    depth: usize,
) -> bool {
    let StatementLocation {
        body,
        previous,
        expected_id,
        parent,
    } = location;
    let start = conditional.span.begin.byte;
    let line = conditional.span.begin.line;
    let column = conditional.span.begin.column;
    if depth >= MAX_STATIC_IF_DEPTH
        || start <= previous
        || start <= body.span.begin.byte
        || line == 0
        || column == 0
        || !valid_statement_node(
            conditional,
            expected_id,
            parent,
            "if-statement",
        )
    {
        return false;
    }
    true
}

fn if_alignment_column(
    source: Option<&[u8]>,
    start: u32,
    column: u32,
) -> Option<u32> {
    // Clang locates an `else if` at its `if`, five columns after the
    // source's `else `. The nested unbraced calls and final `else` align
    // with the outer `else`, not with that inner `if` token. Accept the
    // deduction only from the original source bytes and exact coordinates.
    let alignment_column = if source.is_some_and(|witness| {
        let Ok(at) = usize::try_from(start) else {
            return false;
        };
        at.checked_sub(5).and_then(|begin| witness.get(begin..at))
            == Some(b"else ")
    }) {
        column.checked_sub(5)?
    } else {
        column
    };
    Some(alignment_column)
}

const fn prove_if_extent(
    conditional: &Node,
    body: &Node,
    (end, end_line, end_column): (u32, u32, u32),
) -> Option<()> {
    let start = conditional.span.begin.byte;
    let line = conditional.span.begin.line;
    let column = conditional.span.begin.column;
    let span_is_canonical = if end_line == line {
        source_word(conditional, start, end, line, column)
    } else {
        conditional.span.end.byte == end
            && conditional.span.end.line == end_line
            && conditional.span.end.column == end_column
    };
    if end >= body.span.end.byte || !span_is_canonical {
        return None;
    }
    Some(())
}

fn prove_if_predicate<'node>(
    nodes: &'node [Node],
    conditional: &Node,
    location: StatementLocation<'_>,
    bindings: StaticBindings<'_, 'node>,
) -> Option<IfPredicateProof> {
    let StatementLocation { body, previous, .. } = location;
    let StaticBindings {
        local, induction, source, ..
    } = bindings;
    prove_static_predicate(nodes.get(1..)?, conditional, induction)
        .map(|(width, selected)| (width, Some(selected), None))
        .or_else(|| {
            prove_total_byte_if_predicate(
                nodes.get(1..)?,
                body,
                previous,
                conditional,
                local,
                source,
            )
            .map(|(width, selected, values)| (width, selected, Some(values)))
        })
}

fn prove_if_branches<'node>(
    nodes: &'node [Node],
    bindings: StaticBindings<'_, 'node>,
    mut then_arm: StaticIfArm<'node>,
    branch: IfBranchContext<'_>,
) -> Option<StaticIfProof<'node>> {
    let IfBranchContext {
        alignment_column,
        condition_true,
        conditional,
        else_domain,
        location,
        traversal,
        mut width,
    } = branch;
    let StatementLocation { body, expected_id, .. } = location;
    let source = bindings.source;
    let mut end = then_arm.end;
    let mut end_line = then_arm.end_line;
    let mut end_column = then_arm.end_column;
    let mut selected = condition_true.unwrap_or(false);
    let mut effects = take(&mut then_arm.effects);
    if conditional.span.end.byte != then_arm.end {
        let else_arm = prove_static_if_arm(
            nodes.get(width..)?,
            StatementLocation {
                body,
                expected_id: expected_id
                    .checked_add(u32::try_from(width).ok()?)?,
                parent: conditional.id,
                previous: then_arm.end,
            },
            bindings,
            StaticArmSelection {
                active_domain: else_domain,
                allow_unreachable_pure: condition_true == Some(true),
                conditional_column: conditional.span.begin.column,
                traversal,
            },
        )?;
        prove_else_arm_spacing(
            &then_arm,
            &else_arm,
            (nodes.get(width)?, alignment_column),
            source,
        )?;
        width = width.checked_add(else_arm.width)?;
        end = else_arm.end;
        end_line = else_arm.end_line;
        end_column = else_arm.end_column;
        selected = true;
        effects =
            select_byte_if_effects(condition_true, effects, else_arm.effects)?;
    } else if condition_true.is_none() {
        // A non-total guard without an else would skip these effects.
        return None;
    }
    prove_if_extent(conditional, body, (end, end_line, end_column))?;
    Some(StaticIfProof {
        effects,
        end,
        selected,
        width,
    })
}

fn prove_static_if<'node>(
    nodes: &'node [Node],
    location: StatementLocation<'_>,
    bindings: StaticBindings<'_, 'node>,
    selection: StaticIfSelection<'_>,
) -> Option<StaticIfProof<'node>> {
    let StatementLocation { body, previous, .. } = location;
    let source = bindings.source;
    let StaticIfSelection { traversal, active_domain } = selection;

    let [conditional, ..] = nodes else {
        return None;
    };
    let start = conditional.span.begin.byte;
    let line = conditional.span.begin.line;
    let column = conditional.span.begin.column;
    valid_if_root(conditional, location, traversal.depth).then_some(())?;
    let alignment_column = if_alignment_column(source, start, column)?;
    let (predicate_width, condition_true, domain) =
        prove_if_predicate(nodes, conditional, location, bindings)?;
    // Each C arm inherits its enclosing byte constraints. Evaluating the
    // authenticated predicate for all 256 successful inputs prevents an
    // inactive nested arm from proving arithmetic on a reachable byte.
    let (then_domain, else_domain) = partition_byte_domains(
        active_domain,
        domain.as_deref(),
        condition_true,
    )?;
    let restricted = active_domain.is_some() || domain.is_some();
    let predicate_root = nodes.get(1)?;
    let predicate_last = nodes.get(predicate_width)?;
    let arm_offset = 1usize.checked_add(predicate_width)?;
    let rest = nodes.get(arm_offset..)?;
    let then_arm = prove_static_if_arm(
        rest,
        StatementLocation {
            body,
            expected_id: predicate_last.id.checked_add(1)?,
            parent: conditional.id,
            previous,
        },
        bindings,
        StaticArmSelection {
            active_domain: restricted.then_some(&then_domain),
            allow_unreachable_pure: condition_true == Some(false),
            conditional_column: column,
            traversal,
        },
    )?;
    prove_then_arm_spacing(
        &then_arm,
        predicate_root,
        (line, alignment_column),
        source,
    )?;
    let width = arm_offset.checked_add(then_arm.width)?;
    let branch = IfBranchContext {
        alignment_column,
        condition_true,
        conditional,
        else_domain: restricted.then_some(&else_domain),
        location,
        traversal,
        width,
    };
    prove_if_branches(nodes, bindings, then_arm, branch)
}

fn valid_envelope(input: &Artifact, function: &Node, body: &Node) -> bool {
    input.schema_version == 1
        && input.identity == super::EXPECTED_ARTIFACT
        && input.profile.abi_id == super::EXPECTED_ABI
        && input.profile.target_profile == super::EXPECTED_PROFILE
        && input.clang.version == "22.1.8"
        && input.clang.target == "wasm32-unknown-unknown"
        && input.clang.language == "c23"
        && !input.source.id.is_empty()
        && function.id == 1
        && function.parent == 0
        && function.kind == "function-declaration"
        && function
            .name
            .as_deref()
            .is_some_and(|name| !name.is_empty())
        && function.type_name.as_deref() == Some("fn()->void")
        && function.definition.as_deref() == Some("definition")
        && function.inline_specified == Some(false)
        && function.linkage.as_deref() == Some("external")
        && function.storage_class.as_deref() == Some("none")
        && function.storage_duration.is_none()
        && function.reference.is_none()
        && function.operation.is_none()
        && function.literal.is_none()
        && function.constant_integer.is_none()
        && body.id == 2
        && body.parent == 1
        && body.kind == "compound-statement"
        && body.type_name.is_none()
        && body.reference.is_none()
        && body.operation.is_none()
        && metadata_empty(body)
        && function.span.begin.byte < body.span.begin.byte
        && function.span.end == body.span.end
        && body.span.begin.line > 0
        && body.span.begin.column > 0
        && body.span.begin.byte < body.span.end.byte
}

// An explicit unsigned-char cast followed by integer promotion has the
// same output as C23 putchar's implicit byte conversion, even for EOF.
// Authenticate the exact cast and every enclosing output independently.
fn prove_signed_cast_output_chain<'node>(
    nodes: &'node [Node],
    scope: (&Node, u32, u32, u32),
    local: &LocalDeclaration<'_>,
    source: &[u8],
) -> Option<OutputCallProof<'node>> {
    let (body, previous, expected_id, parent) = scope;
    let outer = nodes.first()?;
    let depth = nested_putchar_depth(nodes);
    let position = (
        outer.span.begin.byte,
        outer.span.begin.line,
        outer.span.begin.column,
    );
    let calls = prove_nested_output_prefix(
        nodes,
        (expected_id, parent),
        position,
        depth,
    )?;
    let inner = calls.last()?;
    let offset = depth.checked_sub(1)?.checked_mul(3)?;
    let width = offset.checked_add(7)?;
    let _: &Node = prove_unsigned_cast_local_output(
        nodes.get(offset..width)?,
        (body, previous, inner.id, inner.parent),
        local,
    )?;
    prove_nested_output_extents(&calls, position, outer.span.end.byte)?;
    let spelling = format!(
        "{}(unsigned char){}{}",
        "putchar(".repeat(depth),
        local.name,
        ")".repeat(depth),
    );
    (super::signed_input_literal::source_slice(source, outer)?
        == spelling.as_bytes())
    .then_some((width, calls))
}

fn prove_signed_discard<'node>(
    body: &Node,
    head: &'node [Node; 3],
    source: &[u8],
    previous: u32,
) -> Option<&'node Node> {
    let [input, ..] = head;
    let call = prove_input_call(head, body, previous, (input.id, body.id))?;
    prove_delimited_spelling(
        source,
        call.span.begin.byte,
        call.span.end.byte,
        "getchar();",
    )?;
    Some(call)
}

fn signed_local_discards<'node>(
    body: &Node,
    mut remaining: &'node [Node],
    source: &[u8],
    mut previous: u32,
) -> SignedLocalDiscardProof<'node> {
    let mut calls = Vec::new();
    for _ in 0usize..=16 {
        let Some((head, tail)) = remaining.split_first_chunk::<3>() else {
            break;
        };
        let Some(call) = prove_signed_discard(body, head, source, previous)
        else {
            break;
        };
        previous = call.span.end.byte;
        calls.push(call);
        remaining = tail;
    }
    SignedLocalDiscardProof {
        calls,
        previous,
        remaining,
    }
}

fn prove_signed_read_local<'node>(
    declaration: &'node [Node],
    body: &Node,
    previous: u32,
    source: &[u8],
) -> Option<LocalDeclaration<'node>> {
    let local = prove_local_declaration(declaration, body, previous, body.id)?;
    let spelling = format!("int {} = getchar();", local.name);
    (super::signed_input_literal::source_slice(source, declaration.first()?)?
        == spelling.as_bytes())
    .then_some(local)
}

// Reuse the closed nested-call proof and bind the exact standalone
// expression. The global source-token gate also covers statement gaps.
fn prove_signed_direct_chain<'node>(
    body: &Node,
    nodes: &'node [Node],
    source: &[u8],
    previous: u32,
) -> Option<SignedDirectChain<'node>> {
    let outer = nodes.first()?;
    let (width, read, calls) =
        super::nested_byte_echo::nested_call(nodes, body, previous, outer.id)?;
    let spelling = format!(
        "{}getchar(){};",
        "putchar(".repeat(calls.len()),
        ")".repeat(calls.len()),
    );
    prove_delimited_spelling(
        source,
        outer.span.begin.byte,
        outer.span.end.byte,
        &spelling,
    )?;
    Some((width, read, calls))
}

fn signed_local_start<'node>(
    body: &Node,
    leading: SignedLocalDiscardProof<'node>,
    source: &[u8],
) -> Option<SignedEchoStart<'node>> {
    if let Some((declaration, remaining)) =
        leading.remaining.split_first_chunk::<5>()
        && let Some(local) =
            prove_signed_read_local(declaration, body, leading.previous, source)
    {
        let mut state = SignedLocalEcho::new(
            local.input,
            local.declaration_end,
            leading.calls,
        );
        state.bindings.push(local);
        return Some((state, remaining));
    }
    let (width, read, calls) = prove_signed_direct_chain(
        body,
        leading.remaining,
        source,
        leading.previous,
    )?;
    let outer = leading.remaining.first()?;
    let mut state =
        SignedLocalEcho::new(read, outer.span.end.byte, leading.calls);
    state.outputs.extend(calls.into_iter().rev());
    Some((state, leading.remaining.get(width..)?))
}

fn signed_local_echo_effects<'node>(
    body: &Node,
    nodes: &'node [Node],
    source: &[u8],
) -> Option<SignedLocalEchoEffects<'node>> {
    let leading =
        signed_local_discards(body, nodes, source, body.span.begin.byte);
    if leading.calls.len() > 10 {
        return None;
    }
    let (mut state, mut remaining) = signed_local_start(body, leading, source)?;
    while !remaining.is_empty() {
        let width = state.consume(body, remaining, source)?;
        remaining = remaining.get(width..)?;
    }
    state.finish()
}

// Every output must prove one exact immutable signed declaration, including
// nested putchar and explicit unsigned-char narrowing. Read declarations may
// interleave with outputs; no assignment, arithmetic or hidden effect is
// omitted by this projection.
fn saved_signed_output<'node>(
    (body, previous): (&Node, u32),
    nodes: &'node [Node],
    locals: &[LocalDeclaration<'node>],
    source: &[u8],
) -> Option<SavedSignedOutput<'node>> {
    let scope = (body, previous, nodes.first()?.id, body.id);
    locals.iter().enumerate().find_map(|(index, local)| {
        let (width, calls) = nodes
            .get(..5)
            .and_then(|prefix| prove_local_output(prefix, scope, local))
            .map(|call| (5, vec![call]))
            .or_else(|| prove_nested_local_output(nodes, scope, local))
            .or_else(|| {
                prove_signed_cast_output_chain(nodes, scope, local, source)
            })?;
        Some((u8::try_from(index).ok()?, width, calls))
    })
}

fn saved_signed_local_echo<'node>(
    body: &Node,
    mut nodes: &'node [Node],
    source: &[u8],
) -> Option<Vec<SavedSignedLocalEffect<'node>>> {
    let mut state = SavedSignedLocals {
        effects: Vec::new(),
        leading: 0,
        between: 0,
        locals: Vec::new(),
        outputs: 0,
        retained: false,
        used: HashSet::new(),
    };
    let mut previous = body.span.begin.byte;
    while let Some(first) = nodes.first() {
        if let Some((declaration, tail)) = nodes.split_first_chunk::<5>()
            && let Some(local) =
                prove_signed_read_local(declaration, body, previous, source)
        {
            previous = local.declaration_end;
            state.read(local)?;
            nodes = tail;
        } else if let Some((head, tail)) = nodes.split_first_chunk::<3>()
            && let Some(call) =
                prove_signed_discard(body, head, source, previous)
        {
            state.discard(call)?;
            previous = call.span.end.byte;
            nodes = tail;
        } else {
            let (index, width, calls) = saved_signed_output(
                (body, previous),
                nodes,
                &state.locals,
                source,
            )?;
            state.output(index, calls)?;
            previous = first.span.end.byte;
            nodes = nodes.get(width..)?;
        }
    }
    state.finish()
}

/// Admit source-proven signed outputs of the current live read identity.
///
/// Independent clusters are bounded by the fresh-pair layout contract.
/// This is not general signed local evaluation.
/// Called only after complete source token, position and digest admission.
#[expect(
    clippy::redundant_pub_crate,
    reason = "closed source-preflight projection"
)]
pub(super) fn canonical_signed_local_echo(
    input: &Artifact,
    source: &[u8],
) -> Result<super::CanonicalGuestProjection, FrontendJsonError> {
    let [function, body, nodes @ ..] = input.nodes.as_slice() else {
        return Err(FrontendJsonError::Unsupported);
    };
    if !valid_envelope(input, function, body)
        || function.name.as_deref() != Some("emit")
        || !nodes.iter().enumerate().all(|(offset, node)| {
            u32::try_from(offset).ok().and_then(|id| id.checked_add(3))
                == Some(node.id)
        })
    {
        return Err(FrontendJsonError::Unsupported);
    }
    if let Some(effects) = saved_signed_local_echo(body, nodes, source) {
        return super::signed_input_literal::emit_saved_signed_echo(
            input,
            (function, body),
            &effects,
        );
    }
    let effects = signed_local_echo_effects(body, nodes, source)
        .ok_or(FrontendJsonError::Unsupported)?;
    let discarded: Vec<_> =
        effects.discards.iter().map(Vec::as_slice).collect();
    match (effects.clusters.as_slice(), discarded.as_slice()) {
        ([(read, outputs)], [leading, trailing]) => {
            super::signed_input_literal::emit_signed_single_echo(
                input,
                (function, body),
                (leading, read, trailing),
                outputs,
            )
        },
        ([_, _, ..], _) => {
            super::signed_input_literal::emit_signed_echo_clusters(
                input,
                (function, body),
                effects.clusters,
                &discarded,
            )
        },
        _ => Err(FrontendJsonError::Unsupported),
    }
}

/// Admit a source-authenticated successful-byte input/output trace.
///
/// Repeated local outputs do not read input again, but a discarded read
/// and the left operand of a comma expression consume input without writing
/// output. A later input invalidates any earlier live SSA identity. No
/// other guest effects or EOF behavior are admitted.
///
/// # Errors
///
/// Rejects missing source ancestry, noncanonical LLVM metadata, extra effects,
/// invalid source bounds and malformed canonical typed IR.
#[expect(
    clippy::redundant_pub_crate,
    clippy::too_many_lines,
    reason = "private source-checked typed SSA proof remains a single gate"
)]
pub(super) fn canonical_source_byte_echo(
    bytes: &[u8],
    source: Option<&[u8]>,
) -> Result<super::CanonicalGuestProjection, FrontendJsonError> {
    if bytes.is_empty() || bytes.len() > super::MAX_FRONTEND_JSON_BYTES {
        return Err(FrontendJsonError::Malformed);
    }
    let input: Artifact = serde_json::from_slice(bytes)
        .map_err(|_error| FrontendJsonError::Malformed)?;
    let [function, body, rest @ ..] = input.nodes.as_slice() else {
        return Err(FrontendJsonError::Unsupported);
    };
    if !valid_envelope(&input, function, body) || rest.is_empty() {
        return Err(FrontendJsonError::Unsupported);
    }
    // A forged signed-char Clang node can have exactly the same extent as
    // `(unsigned char)`. The typed AST alone cannot prove the source token.
    // Require an explicitly supplied source witness for every narrowed u8
    // cast, and verify its literal spelling at the actual byte offset.
    let casts = input.nodes.iter().filter(|node| {
        node.kind == "cast-expression"
            && node.type_name.as_deref() == Some("u8")
    });
    for cast in casts {
        let start = usize::try_from(cast.span.begin.byte)
            .map_err(|_error| FrontendJsonError::Unsupported)?;
        let end = start
            .checked_add(15)
            .ok_or(FrontendJsonError::Unsupported)?;
        if source.and_then(|witness| witness.get(start..end))
            != Some(b"(unsigned char)")
        {
            return Err(FrontendJsonError::Unsupported);
        }
    }
    let mut state = EchoState::new(body);
    while state.consumed < rest.len() {
        let first = rest
            .get(state.consumed)
            .ok_or(FrontendJsonError::Unsupported)?;
        state.statement(EchoStatement {
            body,
            first,
            rest,
            source,
        })?;
    }
    if state.previous >= body.span.end.byte {
        return Err(FrontendJsonError::Unsupported);
    }
    let EchoState {
        inputs,
        outputs,
        requires_latest,
        mut instructions,
        ..
    } = state;
    let void_function = FrontendReturnVoidFunction::new_fallthrough(
        FrontendFallthroughVoidFunctionSpec {
            body_span: span(&body.span),
            definition: String::from("definition"),
            function_span: span(&function.span),
            inline_specified: false,
            linkage: String::from("external"),
            name: function
                .name
                .clone()
                .ok_or(FrontendJsonError::Unsupported)?,
            signature: String::from("fn()->void"),
            storage_class: String::from("none"),
        },
    );
    let artifact = FrontendArtifact::new_void(
        FrontendArtifactSpec {
            abi_id: input.profile.abi_id,
            artifact_id: input.identity,
            clang_target: input.clang.target,
            clang_version: input.clang.version,
            functions: Vec::new(),
            language: input.clang.language,
            schema_version: input.schema_version,
            source_id: input.source.id,
            source_sha256: source_digest(&input.source.sha256)?,
            target_profile: input.profile.target_profile,
        },
        void_function,
    );
    let base = lower_frontend_artifact(&artifact)
        .map_err(|_error| FrontendJsonError::InvalidTypedIr)?;
    let original = base
        .functions()
        .first()
        .ok_or(FrontendJsonError::InvalidTypedIr)?;
    let block = original
        .blocks()
        .first()
        .ok_or(FrontendJsonError::InvalidTypedIr)?;
    // A discarded C getchar is defined even at EOF. Preserve its signed i32
    // identity, rather than projecting an unconditionally successful u8 read.
    // This exact mode has no output and cannot observe the returned value.
    let discarded_getchar = inputs > 0
        && outputs == 0
        && instructions.iter().all(|entry| {
            matches!(entry.instruction(), Instruction::ByteInput { .. })
        });
    if discarded_getchar {
        instructions = instructions
            .into_iter()
            .map(|entry| {
                let Instruction::ByteInput { result, type_id } =
                    entry.instruction()
                else {
                    return Err(FrontendJsonError::InvalidTypedIr);
                };
                Ok(LocatedInstruction::new(
                    Instruction::Getchar {
                        result: *result,
                        type_id: *type_id,
                    },
                    entry.span(),
                ))
            })
            .collect::<Result<Vec<_>, _>>()?;
    }
    let mut types = base.types().to_vec();
    if discarded_getchar {
        *types.first_mut().ok_or(FrontendJsonError::InvalidTypedIr)? =
            TypeEntry::new(TypeId::new(0), TypeDef::I32);
    }
    let compiled = Function::new(FunctionSpec {
        blocks: vec![BasicBlock::new(BasicBlockSpec {
            id: block.id(),
            instructions,
            phis: block.phis().to_vec(),
            span: block.span(),
            terminator: block.terminator().clone(),
            terminator_span: block.terminator_span(),
        })],
        entry: original.entry(),
        id: original.id(),
        name: String::from(original.name()),
        parameters: original.parameters().to_vec(),
        signature: original.signature(),
        span: original.span(),
    });
    let module = Module::new(ModuleSpec {
        abi_id: String::from(base.abi_id()),
        format_version: base.format_version(),
        functions: vec![compiled],
        globals: base.globals().to_vec(),
        proof_obligations: base.proof_obligations().to_vec(),
        source_id: String::from(base.source_id()),
        source_sha256: *base.source_sha256(),
        target_profile: String::from(base.target_profile()),
        types,
    });
    let wire = canonical_bytes(&module)
        .map_err(|_error| FrontendJsonError::InvalidTypedIr)?;
    if canonical_module(&wire)
        .map_err(|_error| FrontendJsonError::InvalidTypedIr)?
        != module
    {
        return Err(FrontendJsonError::InvalidTypedIr);
    }
    Ok((
        wire,
        if discarded_getchar {
            FrontendGuestMode::DiscardedGetchar
        } else if requires_latest {
            FrontendGuestMode::LatestRead
        } else {
            FrontendGuestMode::AdjacentEcho
        },
    ))
}
