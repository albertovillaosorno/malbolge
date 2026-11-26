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
//   - Source-locked, effectful EOF-checksum typed CFG experiment.
// - Must-Not:
//   - Publish a guest without verified layout or replace EOF with byte input.
// - Allows:
//   - Inputs: frozen whole C23 checksum and exact pinned Clang subtree.
//   - Outputs: canonical typed SSA with EOF branches, mutable phi and C I/O.
//   - Side effects: none.
// - Split-When:
//   - General source C CFG lowering supersedes this bounded first witness.
// - Merge-When:
//   - Native typed source CFG lowering implements the same semantic contract.
// - Summary:
//   - Proves source and normalized tree before building dynamic checksum IR.

//! First complete mutable EOF checksum at the typed-CFG boundary.
//! The positional proof is intentionally narrow; no guest artifact is implied.

use super::typed::{
    BasicBlock, BasicBlockSpec, BinaryOp, BlockId, CastOp, CompareOp,
    FrontendArtifact, FrontendArtifactSpec,
    FrontendFallthroughVoidFunctionSpec, FrontendReturnVoidFunction, Function,
    FunctionSpec, Instruction, IntegerConstant, LocatedInstruction, Module,
    ModuleSpec, Phi, PhiIncoming, Terminator, TypeDef, TypeEntry, TypeId,
    ValueId,
};
use super::{
    Artifact, FrontendJsonError, Node, canonical_bytes, canonical_module,
    lower_frontend_artifact, source_digest, typed_span,
};

const FROZEN_SHA256: &str =
    "9ae147a9d0e824bafb9322ee4787cdc8a7f45cb84c3f8691ad74f9eef32553c7";

// The AST preorder and byte-relative spans are the pinned Clang 22.1.8 C23
// witness. Any extra node, hidden effect, changed operator or forged reference
// must fail rather than silently disappear from the typed effect trace.
const SHAPES: &[NodeShape] = &[
    NodeShape {
        constant: None,
        end: 358,
        kind: Some("function-declaration"),
        literal: None,
        op: None,
        parent: 0,
        reference: None,
        start: 0,
        ty: Some("fn()->void"),
    },
    NodeShape {
        constant: None,
        end: 358,
        kind: Some("compound-statement"),
        literal: None,
        op: None,
        parent: 1,
        reference: None,
        start: 16,
        ty: None,
    },
    NodeShape {
        constant: None,
        end: 45,
        kind: Some("declaration-statement"),
        literal: None,
        op: None,
        parent: 2,
        reference: None,
        start: 22,
        ty: None,
    },
    NodeShape {
        constant: None,
        end: 44,
        kind: Some("variable-declaration"),
        literal: None,
        op: None,
        parent: 3,
        reference: Some("checksum@885"),
        start: 22,
        ty: Some("u32"),
    },
    NodeShape {
        constant: Some("0"),
        end: 44,
        kind: Some("integer-literal"),
        literal: Some("0"),
        op: None,
        parent: 4,
        reference: None,
        start: 42,
        ty: Some("u32"),
    },
    NodeShape {
        constant: None,
        end: 74,
        kind: Some("declaration-statement"),
        literal: None,
        op: None,
        parent: 2,
        reference: None,
        start: 50,
        ty: None,
    },
    NodeShape {
        constant: None,
        end: 73,
        kind: Some("variable-declaration"),
        literal: None,
        op: None,
        parent: 6,
        reference: Some("current@908"),
        start: 50,
        ty: Some("i32"),
    },
    NodeShape {
        constant: None,
        end: 73,
        kind: Some("call-expression"),
        literal: None,
        op: None,
        parent: 7,
        reference: Some("external:getchar"),
        start: 64,
        ty: Some("i32"),
    },
    NodeShape {
        constant: None,
        end: 71,
        kind: Some("cast-expression"),
        literal: None,
        op: Some("function-to-pointer"),
        parent: 8,
        reference: None,
        start: 64,
        ty: Some("ptr(fn()->i32)"),
    },
    NodeShape {
        constant: None,
        end: 71,
        kind: Some("declaration-reference-expression"),
        literal: None,
        op: None,
        parent: 9,
        reference: Some("external:getchar"),
        start: 64,
        ty: Some("fn()->i32"),
    },
    NodeShape {
        constant: None,
        end: 328,
        kind: Some("while-statement"),
        literal: None,
        op: None,
        parent: 2,
        reference: None,
        start: 79,
        ty: None,
    },
    NodeShape {
        constant: None,
        end: 100,
        kind: Some("binary-expression"),
        literal: None,
        op: Some("!="),
        parent: 11,
        reference: None,
        start: 86,
        ty: Some("i32"),
    },
    NodeShape {
        constant: None,
        end: 93,
        kind: Some("cast-expression"),
        literal: None,
        op: Some("lvalue-to-rvalue"),
        parent: 12,
        reference: None,
        start: 86,
        ty: Some("i32"),
    },
    NodeShape {
        constant: None,
        end: 93,
        kind: Some("declaration-reference-expression"),
        literal: None,
        op: None,
        parent: 13,
        reference: Some("current@908"),
        start: 86,
        ty: Some("i32"),
    },
    NodeShape {
        constant: Some("-1"),
        end: 100,
        kind: Some("parenthesized-expression"),
        literal: None,
        op: None,
        parent: 12,
        reference: None,
        start: 97,
        ty: Some("i32"),
    },
    NodeShape {
        constant: Some("-1"),
        end: 100,
        kind: Some("unary-expression"),
        literal: None,
        op: Some("-"),
        parent: 15,
        reference: None,
        start: 97,
        ty: Some("i32"),
    },
    NodeShape {
        constant: Some("1"),
        end: 100,
        kind: Some("integer-literal"),
        literal: Some("1"),
        op: None,
        parent: 16,
        reference: None,
        start: 97,
        ty: Some("i32"),
    },
    NodeShape {
        constant: None,
        end: 328,
        kind: Some("compound-statement"),
        literal: None,
        op: None,
        parent: 11,
        reference: None,
        start: 102,
        ty: None,
    },
    NodeShape {
        constant: None,
        end: 250,
        kind: Some("if-statement"),
        literal: None,
        op: None,
        parent: 18,
        reference: None,
        start: 112,
        ty: None,
    },
    NodeShape {
        constant: None,
        end: 134,
        kind: Some("binary-expression"),
        literal: None,
        op: Some("!="),
        parent: 19,
        reference: None,
        start: 116,
        ty: Some("i32"),
    },
    NodeShape {
        constant: None,
        end: 129,
        kind: Some("parenthesized-expression"),
        literal: None,
        op: None,
        parent: 20,
        reference: None,
        start: 116,
        ty: Some("i32"),
    },
    NodeShape {
        constant: None,
        end: 128,
        kind: Some("binary-expression"),
        literal: None,
        op: Some("&"),
        parent: 21,
        reference: None,
        start: 117,
        ty: Some("i32"),
    },
    NodeShape {
        constant: None,
        end: 124,
        kind: Some("cast-expression"),
        literal: None,
        op: Some("lvalue-to-rvalue"),
        parent: 22,
        reference: None,
        start: 117,
        ty: Some("i32"),
    },
    NodeShape {
        constant: None,
        end: 124,
        kind: Some("declaration-reference-expression"),
        literal: None,
        op: None,
        parent: 23,
        reference: Some("current@908"),
        start: 117,
        ty: Some("i32"),
    },
    NodeShape {
        constant: Some("1"),
        end: 128,
        kind: Some("integer-literal"),
        literal: Some("1"),
        op: None,
        parent: 22,
        reference: None,
        start: 127,
        ty: Some("i32"),
    },
    NodeShape {
        constant: Some("0"),
        end: 134,
        kind: Some("integer-literal"),
        literal: Some("0"),
        op: None,
        parent: 20,
        reference: None,
        start: 133,
        ty: Some("i32"),
    },
    NodeShape {
        constant: None,
        end: 190,
        kind: Some("compound-statement"),
        literal: None,
        op: None,
        parent: 19,
        reference: None,
        start: 136,
        ty: None,
    },
    NodeShape {
        constant: None,
        end: 179,
        kind: Some("compound-assignment-expression"),
        literal: None,
        op: Some("^="),
        parent: 27,
        reference: None,
        start: 150,
        ty: Some("u32"),
    },
    NodeShape {
        constant: None,
        end: 158,
        kind: Some("declaration-reference-expression"),
        literal: None,
        op: None,
        parent: 28,
        reference: Some("checksum@885"),
        start: 150,
        ty: Some("u32"),
    },
    NodeShape {
        constant: None,
        end: 179,
        kind: Some("cast-expression"),
        literal: None,
        op: Some("integral-cast"),
        parent: 28,
        reference: None,
        start: 162,
        ty: Some("u32"),
    },
    NodeShape {
        constant: None,
        end: 179,
        kind: Some("cast-expression"),
        literal: None,
        op: Some("lvalue-to-rvalue"),
        parent: 30,
        reference: None,
        start: 172,
        ty: Some("i32"),
    },
    NodeShape {
        constant: None,
        end: 179,
        kind: Some("declaration-reference-expression"),
        literal: None,
        op: None,
        parent: 31,
        reference: Some("current@908"),
        start: 172,
        ty: Some("i32"),
    },
    NodeShape {
        constant: None,
        end: 250,
        kind: Some("compound-statement"),
        literal: None,
        op: None,
        parent: 19,
        reference: None,
        start: 196,
        ty: None,
    },
    NodeShape {
        constant: None,
        end: 239,
        kind: Some("compound-assignment-expression"),
        literal: None,
        op: Some("+="),
        parent: 33,
        reference: None,
        start: 210,
        ty: Some("u32"),
    },
    NodeShape {
        constant: None,
        end: 218,
        kind: Some("declaration-reference-expression"),
        literal: None,
        op: None,
        parent: 34,
        reference: Some("checksum@885"),
        start: 210,
        ty: Some("u32"),
    },
    NodeShape {
        constant: None,
        end: 239,
        kind: Some("cast-expression"),
        literal: None,
        op: Some("integral-cast"),
        parent: 34,
        reference: None,
        start: 222,
        ty: Some("u32"),
    },
    NodeShape {
        constant: None,
        end: 239,
        kind: Some("cast-expression"),
        literal: None,
        op: Some("lvalue-to-rvalue"),
        parent: 36,
        reference: None,
        start: 232,
        ty: Some("i32"),
    },
    NodeShape {
        constant: None,
        end: 239,
        kind: Some("declaration-reference-expression"),
        literal: None,
        op: None,
        parent: 37,
        reference: Some("current@908"),
        start: 232,
        ty: Some("i32"),
    },
    NodeShape {
        constant: None,
        end: 292,
        kind: Some("binary-expression"),
        literal: None,
        op: Some("="),
        parent: 18,
        reference: None,
        start: 259,
        ty: Some("u32"),
    },
    NodeShape {
        constant: None,
        end: 267,
        kind: Some("declaration-reference-expression"),
        literal: None,
        op: None,
        parent: 39,
        reference: Some("checksum@885"),
        start: 259,
        ty: Some("u32"),
    },
    NodeShape {
        constant: None,
        end: 292,
        kind: Some("binary-expression"),
        literal: None,
        op: Some("&"),
        parent: 39,
        reference: None,
        start: 270,
        ty: Some("u32"),
    },
    NodeShape {
        constant: None,
        end: 285,
        kind: Some("parenthesized-expression"),
        literal: None,
        op: None,
        parent: 41,
        reference: None,
        start: 270,
        ty: Some("u32"),
    },
    NodeShape {
        constant: None,
        end: 284,
        kind: Some("binary-expression"),
        literal: None,
        op: Some("+"),
        parent: 42,
        reference: None,
        start: 271,
        ty: Some("u32"),
    },
    NodeShape {
        constant: None,
        end: 279,
        kind: Some("cast-expression"),
        literal: None,
        op: Some("lvalue-to-rvalue"),
        parent: 43,
        reference: None,
        start: 271,
        ty: Some("u32"),
    },
    NodeShape {
        constant: None,
        end: 279,
        kind: Some("declaration-reference-expression"),
        literal: None,
        op: None,
        parent: 44,
        reference: Some("checksum@885"),
        start: 271,
        ty: Some("u32"),
    },
    NodeShape {
        constant: Some("3"),
        end: 284,
        kind: Some("integer-literal"),
        literal: Some("3"),
        op: None,
        parent: 43,
        reference: None,
        start: 282,
        ty: Some("u32"),
    },
    NodeShape {
        constant: Some("255"),
        end: 292,
        kind: Some("integer-literal"),
        literal: Some("255"),
        op: None,
        parent: 41,
        reference: None,
        start: 288,
        ty: Some("u32"),
    },
    NodeShape {
        constant: None,
        end: 321,
        kind: Some("binary-expression"),
        literal: None,
        op: Some("="),
        parent: 18,
        reference: None,
        start: 302,
        ty: Some("i32"),
    },
    NodeShape {
        constant: None,
        end: 309,
        kind: Some("declaration-reference-expression"),
        literal: None,
        op: None,
        parent: 48,
        reference: Some("current@908"),
        start: 302,
        ty: Some("i32"),
    },
    NodeShape {
        constant: None,
        end: 321,
        kind: Some("call-expression"),
        literal: None,
        op: None,
        parent: 48,
        reference: Some("external:getchar"),
        start: 312,
        ty: Some("i32"),
    },
    NodeShape {
        constant: None,
        end: 319,
        kind: Some("cast-expression"),
        literal: None,
        op: Some("function-to-pointer"),
        parent: 50,
        reference: None,
        start: 312,
        ty: Some("ptr(fn()->i32)"),
    },
    NodeShape {
        constant: None,
        end: 319,
        kind: Some("declaration-reference-expression"),
        literal: None,
        op: None,
        parent: 51,
        reference: Some("external:getchar"),
        start: 312,
        ty: Some("fn()->i32"),
    },
    NodeShape {
        constant: None,
        end: 355,
        kind: Some("call-expression"),
        literal: None,
        op: None,
        parent: 2,
        reference: Some("external:putchar"),
        start: 333,
        ty: Some("i32"),
    },
    NodeShape {
        constant: None,
        end: 340,
        kind: Some("cast-expression"),
        literal: None,
        op: Some("function-to-pointer"),
        parent: 53,
        reference: None,
        start: 333,
        ty: Some("ptr(fn(i32)->i32)"),
    },
    NodeShape {
        constant: None,
        end: 340,
        kind: Some("declaration-reference-expression"),
        literal: None,
        op: None,
        parent: 54,
        reference: Some("external:putchar"),
        start: 333,
        ty: Some("fn(i32)->i32"),
    },
    NodeShape {
        constant: None,
        end: 354,
        kind: Some("cast-expression"),
        literal: None,
        op: Some("integral-cast"),
        parent: 53,
        reference: None,
        start: 341,
        ty: Some("i32"),
    },
    NodeShape {
        constant: None,
        end: 354,
        kind: Some("cast-expression"),
        literal: None,
        op: Some("lvalue-to-rvalue"),
        parent: 56,
        reference: None,
        start: 346,
        ty: Some("u32"),
    },
    NodeShape {
        constant: None,
        end: 354,
        kind: Some("declaration-reference-expression"),
        literal: None,
        op: None,
        parent: 57,
        reference: Some("checksum@885"),
        start: 346,
        ty: Some("u32"),
    },
];

const FUNCTION_SOURCE: &str = concat!(
    "void emit(void) {\n",
    "    unsigned checksum = 0U;\n",
    "    int current = getchar();\n",
    "    while (current != EOF) {\n",
    "        if ((current & 1) != 0) {\n",
    "            checksum ^= (unsigned)current;\n",
    "        } else {\n",
    "            checksum += (unsigned)current;\n",
    "        }\n",
    "        checksum = (checksum + 3U) & 255U;\n",
    "        current = getchar();\n",
    "    }\n",
    "    putchar((int)checksum);\n",
    "}",
);

struct NodeShape {
    constant: Option<&'static str>,
    end: u32,
    kind: Option<&'static str>,
    literal: Option<&'static str>,
    op: Option<&'static str>,
    parent: u32,
    reference: Option<&'static str>,
    start: u32,
    ty: Option<&'static str>,
}

fn matches_header(input: &Artifact) -> bool {
    input.schema_version == 1
        && input.identity == "malbolge-c-frontend-v1"
        && input.profile.abi_id == "malbolge-c32-v1"
        && input.profile.target_profile == "malbolge-2026"
        && input.clang.version == "22.1.8"
        && input.clang.target == "wasm32-unknown-unknown"
        && input.clang.language == "c23"
        && input.source.sha256 == FROZEN_SHA256
        && input.nodes.len() == SHAPES.len()
}

fn matches_pinned_frontend(input: &Artifact, source: &[u8]) -> bool {
    let Some(function) = input.nodes.first() else {
        return false;
    };
    let (Ok(begin), Ok(end)) = (
        usize::try_from(function.span.begin.byte),
        usize::try_from(function.span.end.byte),
    ) else {
        return false;
    };
    matches_header(input)
        && source.get(begin..end) == Some(FUNCTION_SOURCE.as_bytes())
        && input.nodes.iter().zip(SHAPES).enumerate().all(
            |(index, (node, shape))| {
                let Some(id) = u32::try_from(index)
                    .ok()
                    .and_then(|ordinal| ordinal.checked_add(1))
                else {
                    return false;
                };
                node.id == id
                    && matches_node(
                        node,
                        shape,
                        source,
                        function.span.begin.byte,
                    )
            },
        )
}

fn matches_node(
    node: &Node,
    shape: &NodeShape,
    source: &[u8],
    origin: u32,
) -> bool {
    let (Some(start), Some(end)) = (
        origin.checked_add(shape.start),
        origin.checked_add(shape.end),
    ) else {
        return false;
    };
    node.parent == shape.parent
        && node.kind == shape.kind.unwrap_or("")
        && node.type_name.as_deref() == shape.ty
        && node.operation.as_deref() == shape.op
        && node.reference.as_deref() == shape.reference
        && node.literal.as_deref() == shape.literal
        && node.constant_integer.as_deref() == shape.constant
        && matches_position(source, start, &node.span.begin)
        && matches_position(source, end, &node.span.end)
        && matches_declaration(node)
}

fn matches_declaration(node: &Node) -> bool {
    match node.id {
        1 => {
            node.name.as_deref() == Some("emit")
                && node.definition.as_deref() == Some("definition")
                && node.linkage.as_deref() == Some("external")
                && node.storage_class.as_deref() == Some("none")
                && node.inline_specified == Some(false)
                && node.storage_duration.is_none()
        },
        4 | 7 => {
            node.name.as_deref()
                == Some(if node.id == 4 {
                    "checksum"
                } else {
                    "current"
                })
                && node.definition.as_deref() == Some("definition")
                && node.linkage.as_deref() == Some("none")
                && node.storage_class.as_deref() == Some("none")
                && matches!(
                    node.storage_duration,
                    Some(super::StorageDuration::Automatic)
                )
                && node.inline_specified.is_none()
        },
        _ => {
            node.name.is_none()
                && node.definition.is_none()
                && node.inline_specified.is_none()
                && node.linkage.is_none()
                && node.storage_class.is_none()
                && node.storage_duration.is_none()
        },
    }
}

fn matches_position(
    source: &[u8],
    byte: u32,
    position: &super::Position,
) -> bool {
    position.byte == byte
        && source_position(source, byte)
            == Some((position.line, position.column))
}

fn source_position(source: &[u8], byte: u32) -> Option<(u32, u32)> {
    let prefix = source.get(..usize::try_from(byte).ok()?)?;
    let mut lines = prefix.rsplit(|value| *value == b'\n');
    let column = u32::try_from(lines.next()?.len()).ok()?.checked_add(1)?;
    let line = u32::try_from(lines.count()).ok()?.checked_add(1)?;
    Some((line, column))
}

const fn instruction(
    operation: Instruction,
    node: &Node,
) -> LocatedInstruction {
    LocatedInstruction::new(operation, typed_span(&node.span))
}

const fn id(nodes: u32) -> ValueId {
    ValueId::new(nodes)
}

const fn block_id(nodes: u32) -> BlockId {
    BlockId::new(nodes)
}

fn make_block(
    (index, source_node): (u32, &Node),
    instructions: Vec<LocatedInstruction>,
    phis: Vec<Phi>,
    (terminator, terminator_node): (Terminator, &Node),
) -> BasicBlock {
    BasicBlock::new(BasicBlockSpec {
        id: block_id(index),
        instructions,
        phis,
        span: typed_span(&source_node.span),
        terminator,
        terminator_span: typed_span(&terminator_node.span),
    })
}

/// Lower the frozen *complete* dynamic checksum to typed SSA and re-admit it.
///
/// Unlike the independent-byte projections, the input value is live: EOF
/// selects exit, parity selects a distinct arithmetic arm, and phi edges
/// preserve the evolving checksum and the next signed `getchar` result.
/// This routine never produces an executable Malbolge guest; dynamic layout
/// remains a separately diagnosed, unsupported compilation stage.
///
/// # Errors
///
/// Refuses missing original C, drifted Clang tree, mismatched ABI and invalid
/// typed SSA before a target backend may publish anything.
#[expect(
    clippy::redundant_pub_crate,
    reason = "private projection; public visibility violates unreachable_pub"
)]
pub(super) fn canonical_dynamic_eof_checksum(
    bytes: &[u8],
    source: &[u8],
) -> Result<Vec<u8>, FrontendJsonError> {
    if bytes.is_empty() || bytes.len() > 1_048_576 {
        return Err(FrontendJsonError::Malformed);
    }
    let input: Artifact = serde_json::from_slice(bytes)
        .map_err(|_error| FrontendJsonError::Malformed)?;
    if !matches_pinned_frontend(&input, source) {
        return Err(FrontendJsonError::Unsupported);
    }
    let base = base_module(&input)?;
    let original = base
        .functions()
        .first()
        .ok_or(FrontendJsonError::InvalidTypedIr)?;
    let mut types = base.types().to_vec();
    let [entry, _] = types.as_mut_slice() else {
        return Err(FrontendJsonError::InvalidTypedIr);
    };
    if entry.id() != TypeId::new(0) {
        return Err(FrontendJsonError::InvalidTypedIr);
    }
    *entry = TypeEntry::new(TypeId::new(0), TypeDef::I32);
    types.push(TypeEntry::new(TypeId::new(2), TypeDef::U32));
    types.push(TypeEntry::new(TypeId::new(3), TypeDef::Bool));
    types.push(TypeEntry::new(TypeId::new(4), TypeDef::U8));
    let function = Function::new(FunctionSpec {
        blocks: checksum_blocks(&input.nodes)?,
        entry: block_id(0),
        id: original.id(),
        name: String::from(original.name()),
        parameters: original.parameters().to_vec(),
        signature: original.signature(),
        span: original.span(),
    });
    let module = Module::new(ModuleSpec {
        abi_id: String::from(base.abi_id()),
        format_version: base.format_version(),
        functions: vec![function],
        globals: base.globals().to_vec(),
        proof_obligations: base.proof_obligations().to_vec(),
        source_id: String::from(base.source_id()),
        source_sha256: *base.source_sha256(),
        target_profile: String::from(base.target_profile()),
        types,
    });
    let encoded = canonical_bytes(&module)
        .map_err(|_error| FrontendJsonError::InvalidTypedIr)?;
    if canonical_module(&encoded)
        .map_err(|_error| FrontendJsonError::InvalidTypedIr)?
        != module
    {
        return Err(FrontendJsonError::InvalidTypedIr);
    }
    Ok(encoded)
}

fn base_module(input: &Artifact) -> Result<Module, FrontendJsonError> {
    let nodes = &input.nodes;
    let frontend = FrontendArtifact::new_void(
        FrontendArtifactSpec {
            abi_id: input.profile.abi_id.clone(),
            artifact_id: input.identity.clone(),
            clang_target: input.clang.target.clone(),
            clang_version: input.clang.version.clone(),
            functions: Vec::new(),
            language: input.clang.language.clone(),
            schema_version: input.schema_version,
            source_id: input.source.id.clone(),
            source_sha256: source_digest(&input.source.sha256)?,
            target_profile: input.profile.target_profile.clone(),
        },
        FrontendReturnVoidFunction::new_fallthrough(
            FrontendFallthroughVoidFunctionSpec {
                body_span: super::span(&node(nodes, 1)?.span),
                definition: String::from("definition"),
                function_span: super::span(&node(nodes, 0)?.span),
                inline_specified: false,
                linkage: String::from("external"),
                name: String::from("emit"),
                signature: String::from("fn()->void"),
                storage_class: String::from("none"),
            },
        ),
    );
    lower_frontend_artifact(&frontend)
        .map_err(|_error| FrontendJsonError::InvalidTypedIr)
}

fn node(nodes: &[Node], index: usize) -> Result<&Node, FrontendJsonError> {
    nodes.get(index).ok_or(FrontendJsonError::InvalidTypedIr)
}

fn constant_instruction(
    result: u32,
    type_id: TypeId,
    value: u32,
    source: &Node,
) -> LocatedInstruction {
    instruction(
        Instruction::ConstantInteger {
            constant: IntegerConstant::new(32, value.to_le_bytes().to_vec()),
            result: id(result),
            type_id,
        },
        source,
    )
}

fn checksum_blocks(
    nodes: &[Node],
) -> Result<Vec<BasicBlock>, FrontendJsonError> {
    Ok(vec![
        entry_block(nodes)?,
        header_block(nodes)?,
        parity_block(nodes)?,
        xor_arm_block(nodes)?,
        add_arm_block(nodes)?,
        backedge_block(nodes)?,
        exit_block(nodes)?,
    ])
}

fn entry_block(nodes: &[Node]) -> Result<BasicBlock, FrontendJsonError> {
    let i32_type = TypeId::new(0);
    let u32_type = TypeId::new(2);
    Ok(make_block(
        (0, node(nodes, 1)?),
        vec![
            constant_instruction(0, u32_type, 0, node(nodes, 4)?),
            instruction(
                Instruction::Getchar {
                    result: id(1),
                    type_id: i32_type,
                },
                node(nodes, 7)?,
            ),
            constant_instruction(2, i32_type, u32::MAX, node(nodes, 16)?),
            constant_instruction(3, i32_type, 1, node(nodes, 24)?),
            constant_instruction(4, i32_type, 0, node(nodes, 25)?),
            constant_instruction(5, u32_type, 3, node(nodes, 45)?),
            constant_instruction(6, u32_type, 255, node(nodes, 46)?),
        ],
        vec![],
        (Terminator::Jump { target: block_id(1) }, node(nodes, 10)?),
    ))
}

fn header_block(nodes: &[Node]) -> Result<BasicBlock, FrontendJsonError> {
    let i32_type = TypeId::new(0);
    let u32_type = TypeId::new(2);
    let bool_type = TypeId::new(3);
    Ok(make_block(
        (1, node(nodes, 10)?),
        vec![instruction(
            Instruction::Compare {
                left: id(7),
                right: id(2),
                operation: CompareOp::NotEqual,
                result: id(9),
                type_id: bool_type,
            },
            node(nodes, 11)?,
        )],
        vec![
            Phi::new(
                id(7),
                i32_type,
                vec![
                    PhiIncoming::new(block_id(0), id(1)),
                    PhiIncoming::new(block_id(5), id(19)),
                ],
                typed_span(&node(nodes, 13)?.span),
            ),
            Phi::new(
                id(8),
                u32_type,
                vec![
                    PhiIncoming::new(block_id(0), id(0)),
                    PhiIncoming::new(block_id(5), id(18)),
                ],
                typed_span(&node(nodes, 11)?.span),
            ),
        ],
        (
            Terminator::Branch {
                condition: id(9),
                false_target: block_id(6),
                true_target: block_id(2),
            },
            node(nodes, 11)?,
        ),
    ))
}

fn parity_block(nodes: &[Node]) -> Result<BasicBlock, FrontendJsonError> {
    let i32_type = TypeId::new(0);
    let bool_type = TypeId::new(3);
    Ok(make_block(
        (2, node(nodes, 18)?),
        vec![
            instruction(
                Instruction::Binary {
                    left: id(7),
                    right: id(3),
                    operation: BinaryOp::And,
                    result: id(10),
                    type_id: i32_type,
                },
                node(nodes, 21)?,
            ),
            instruction(
                Instruction::Compare {
                    left: id(10),
                    right: id(4),
                    operation: CompareOp::NotEqual,
                    result: id(11),
                    type_id: bool_type,
                },
                node(nodes, 19)?,
            ),
        ],
        vec![],
        (
            Terminator::Branch {
                condition: id(11),
                false_target: block_id(4),
                true_target: block_id(3),
            },
            node(nodes, 19)?,
        ),
    ))
}

fn xor_arm_block(nodes: &[Node]) -> Result<BasicBlock, FrontendJsonError> {
    let u32_type = TypeId::new(2);
    Ok(make_block(
        (3, node(nodes, 26)?),
        vec![
            instruction(
                Instruction::Cast {
                    operation: CastOp::IntegerBitcast,
                    result: id(12),
                    type_id: u32_type,
                    value: id(7),
                },
                node(nodes, 29)?,
            ),
            instruction(
                Instruction::Binary {
                    left: id(8),
                    right: id(12),
                    operation: BinaryOp::Xor,
                    result: id(13),
                    type_id: u32_type,
                },
                node(nodes, 27)?,
            ),
        ],
        vec![],
        (Terminator::Jump { target: block_id(5) }, node(nodes, 27)?),
    ))
}

fn add_arm_block(nodes: &[Node]) -> Result<BasicBlock, FrontendJsonError> {
    let u32_type = TypeId::new(2);
    Ok(make_block(
        (4, node(nodes, 32)?),
        vec![
            instruction(
                Instruction::Cast {
                    operation: CastOp::IntegerBitcast,
                    result: id(14),
                    type_id: u32_type,
                    value: id(7),
                },
                node(nodes, 35)?,
            ),
            instruction(
                Instruction::Binary {
                    left: id(8),
                    right: id(14),
                    operation: BinaryOp::Add,
                    result: id(15),
                    type_id: u32_type,
                },
                node(nodes, 33)?,
            ),
        ],
        vec![],
        (Terminator::Jump { target: block_id(5) }, node(nodes, 33)?),
    ))
}

fn backedge_block(nodes: &[Node]) -> Result<BasicBlock, FrontendJsonError> {
    let i32_type = TypeId::new(0);
    let u32_type = TypeId::new(2);
    Ok(make_block(
        (5, node(nodes, 17)?),
        vec![
            instruction(
                Instruction::Binary {
                    left: id(16),
                    right: id(5),
                    operation: BinaryOp::Add,
                    result: id(17),
                    type_id: u32_type,
                },
                node(nodes, 42)?,
            ),
            instruction(
                Instruction::Binary {
                    left: id(17),
                    right: id(6),
                    operation: BinaryOp::And,
                    result: id(18),
                    type_id: u32_type,
                },
                node(nodes, 40)?,
            ),
            instruction(
                Instruction::Getchar {
                    result: id(19),
                    type_id: i32_type,
                },
                node(nodes, 49)?,
            ),
        ],
        vec![Phi::new(
            id(16),
            u32_type,
            vec![
                PhiIncoming::new(block_id(3), id(13)),
                PhiIncoming::new(block_id(4), id(15)),
            ],
            typed_span(&node(nodes, 38)?.span),
        )],
        (Terminator::Jump { target: block_id(1) }, node(nodes, 47)?),
    ))
}

fn exit_block(nodes: &[Node]) -> Result<BasicBlock, FrontendJsonError> {
    let u8_type = TypeId::new(4);
    Ok(make_block(
        (6, node(nodes, 52)?),
        vec![
            instruction(
                Instruction::Cast {
                    operation: CastOp::Truncate,
                    result: id(20),
                    type_id: u8_type,
                    value: id(8),
                },
                node(nodes, 55)?,
            ),
            instruction(
                Instruction::ByteOutput { value: id(20) },
                node(nodes, 52)?,
            ),
        ],
        vec![],
        (Terminator::Return { value: None }, node(nodes, 52)?),
    ))
}
