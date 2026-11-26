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
//   - Exact C23 first-input EOF coalescence and second-input EOF branch.
// - Must-Not:
//   - Replace live input with host data or elide signed EOF comparisons.
// - Allows:
//   - Inputs: one complete source and normalized pinned-Clang subtree.
//   - Outputs: typed two-read CFG for an independently linked real guest.
//   - Side effects: none.
// - Split-When:
//   - General typed conditional lowering implements the same effect trace.
// - Merge-When:
//   - General signed EOF branch linker supersedes source-bound proof.
// - Summary:
//   - Authenticates both C reads and both conditionals before guest linkage.

//! Closed source-C witness for two reads and a *real* second-input EOF arm.
//! The first ternary coalesces C EOF to the target EOF low byte (106).

use super::typed::{
    BasicBlock, BasicBlockSpec, BlockId, CastOp, CompareOp, FrontendArtifact,
    FrontendArtifactSpec, FrontendFallthroughVoidFunctionSpec,
    FrontendReturnVoidFunction, Function, FunctionSpec, Instruction,
    IntegerConstant, LocatedInstruction, Module, ModuleSpec, Phi, PhiIncoming,
    Terminator, TypeDef, TypeEntry, TypeId, ValueId,
};
use super::{
    Artifact, CanonicalGuestProjection, FrontendGuestMode, FrontendJsonError,
    Node, canonical_bytes, canonical_module, lower_frontend_artifact,
    source_digest, typed_span,
};

const SOURCE_SHA256: &str =
    "163a96c1724e0848a0a56bc9d6b69b04a45aabc29de58e83642325c6ffa418c3";
const GUARDED_SOURCE_SHA256: &str =
    "65c93f567b3460dfaa2588a1a4355312abfc469fa519b1d3bc697319a26ecd14";
const ECHO_SOURCE_SHA256: &str =
    "38b68cab604142ec1f08ec9972b2a585b42f02f671840044f982f079cf10d738";
const ECHO_FUNCTION_SOURCE: &str = concat!(
    "void emit(void) {\n",
    "    int first = getchar();\n",
    "    putchar(first == EOF ? 106 : first);\n",
    "    int second = getchar();\n",
    "    if (second == EOF) {\n",
    "        putchar(106);\n",
    "        putchar(30);\n",
    "    } else {\n",
    "        putchar(second);\n",
    "        putchar(154);\n",
    "    }\n",
    "}",
);
const GUARDED_FUNCTION_SOURCE: &str = concat!(
    "void emit(void) {\n",
    "    int first = getchar();\n",
    "    putchar(first == EOF ? 106 : first);\n",
    "    int second = getchar();\n",
    "    if (second == EOF) {\n",
    "        putchar(30);\n",
    "    } else {\n",
    "        putchar(154);\n",
    "        getchar();\n",
    "    }\n",
    "}",
);

const FUNCTION_SOURCE: &str = concat!(
    "void emit(void) {\n",
    "    int first = getchar();\n",
    "    putchar(first == EOF ? 106 : first);\n",
    "    int second = getchar();\n",
    "    if (second == EOF) {\n",
    "        putchar(30);\n",
    "    } else {\n",
    "        putchar(154);\n",
    "    }\n",
    "}",
);

const SHAPES: &[Shape] = &[
    (
        0,
        "function-declaration",
        "fn()->void",
        "",
        "",
        "",
        "",
        0,
        202,
    ), // 1
    (1, "compound-statement", "", "", "", "", "", 16, 202), // 2
    (2, "declaration-statement", "", "", "", "", "", 22, 44), // 3
    (
        3,
        "variable-declaration",
        "i32",
        "",
        "first@862",
        "",
        "",
        22,
        43,
    ), // 4
    (
        4,
        "call-expression",
        "i32",
        "",
        "external:getchar",
        "",
        "",
        34,
        43,
    ), // 5
    (
        5,
        "cast-expression",
        "ptr(fn()->i32)",
        "function-to-pointer",
        "",
        "",
        "",
        34,
        41,
    ), // 6
    (
        6,
        "declaration-reference-expression",
        "fn()->i32",
        "",
        "external:getchar",
        "",
        "",
        34,
        41,
    ), // 7
    (
        2,
        "call-expression",
        "i32",
        "",
        "external:putchar",
        "",
        "",
        49,
        84,
    ), // 8
    (
        8,
        "cast-expression",
        "ptr(fn(i32)->i32)",
        "function-to-pointer",
        "",
        "",
        "",
        49,
        56,
    ), // 9
    (
        9,
        "declaration-reference-expression",
        "fn(i32)->i32",
        "",
        "external:putchar",
        "",
        "",
        49,
        56,
    ), // 10
    (8, "conditional-expression", "i32", "", "", "", "", 57, 83), // 11
    (11, "binary-expression", "i32", "==", "", "", "", 57, 69), // 12
    (
        12,
        "cast-expression",
        "i32",
        "lvalue-to-rvalue",
        "",
        "",
        "",
        57,
        62,
    ), // 13
    (
        13,
        "declaration-reference-expression",
        "i32",
        "",
        "first@862",
        "",
        "",
        57,
        62,
    ), // 14
    (
        12,
        "parenthesized-expression",
        "i32",
        "",
        "",
        "",
        "-1",
        66,
        69,
    ), // 15
    (15, "unary-expression", "i32", "-", "", "", "-1", 66, 69), // 16
    (16, "integer-literal", "i32", "", "", "1", "1", 66, 69), // 17
    (11, "integer-literal", "i32", "", "", "106", "106", 72, 75), // 18
    (
        11,
        "cast-expression",
        "i32",
        "lvalue-to-rvalue",
        "",
        "",
        "",
        78,
        83,
    ), // 19
    (
        19,
        "declaration-reference-expression",
        "i32",
        "",
        "first@862",
        "",
        "",
        78,
        83,
    ), // 20
    (2, "declaration-statement", "", "", "", "", "", 90, 113), // 21
    (
        21,
        "variable-declaration",
        "i32",
        "",
        "second@930",
        "",
        "",
        90,
        112,
    ), // 22
    (
        22,
        "call-expression",
        "i32",
        "",
        "external:getchar",
        "",
        "",
        103,
        112,
    ), // 23
    (
        23,
        "cast-expression",
        "ptr(fn()->i32)",
        "function-to-pointer",
        "",
        "",
        "",
        103,
        110,
    ), // 24
    (
        24,
        "declaration-reference-expression",
        "fn()->i32",
        "",
        "external:getchar",
        "",
        "",
        103,
        110,
    ), // 25
    (2, "if-statement", "", "", "", "", "", 118, 200),      // 26
    (26, "binary-expression", "i32", "==", "", "", "", 122, 135), // 27
    (
        27,
        "cast-expression",
        "i32",
        "lvalue-to-rvalue",
        "",
        "",
        "",
        122,
        128,
    ), // 28
    (
        28,
        "declaration-reference-expression",
        "i32",
        "",
        "second@930",
        "",
        "",
        122,
        128,
    ), // 29
    (
        27,
        "parenthesized-expression",
        "i32",
        "",
        "",
        "",
        "-1",
        132,
        135,
    ), // 30
    (30, "unary-expression", "i32", "-", "", "", "-1", 132, 135), // 31
    (31, "integer-literal", "i32", "", "", "1", "1", 132, 135), // 32
    (26, "compound-statement", "", "", "", "", "", 137, 165), // 33
    (
        33,
        "call-expression",
        "i32",
        "",
        "external:putchar",
        "",
        "",
        147,
        158,
    ), // 34
    (
        34,
        "cast-expression",
        "ptr(fn(i32)->i32)",
        "function-to-pointer",
        "",
        "",
        "",
        147,
        154,
    ), // 35
    (
        35,
        "declaration-reference-expression",
        "fn(i32)->i32",
        "",
        "external:putchar",
        "",
        "",
        147,
        154,
    ), // 36
    (34, "integer-literal", "i32", "", "", "30", "30", 155, 157), // 37
    (26, "compound-statement", "", "", "", "", "", 171, 200), // 38
    (
        38,
        "call-expression",
        "i32",
        "",
        "external:putchar",
        "",
        "",
        181,
        193,
    ), // 39
    (
        39,
        "cast-expression",
        "ptr(fn(i32)->i32)",
        "function-to-pointer",
        "",
        "",
        "",
        181,
        188,
    ), // 40
    (
        40,
        "declaration-reference-expression",
        "fn(i32)->i32",
        "",
        "external:putchar",
        "",
        "",
        181,
        188,
    ), // 41
    (39, "integer-literal", "i32", "", "", "154", "154", 189, 192), // 42
];

// Extra pinned Clang nodes from the successful second-read arm only.
const GUARDED_EXTRA_SHAPES: &[Shape] = &[
    (
        38,
        "call-expression",
        "i32",
        "",
        "external:getchar",
        "",
        "",
        203,
        212,
    ),
    (
        43,
        "cast-expression",
        "ptr(fn()->i32)",
        "function-to-pointer",
        "",
        "",
        "",
        203,
        210,
    ),
    (
        44,
        "declaration-reference-expression",
        "fn()->i32",
        "",
        "external:getchar",
        "",
        "",
        203,
        210,
    ),
];

// An independently pinned Clang AST for a second signed input echo before
// selecting its actual EOF/byte output arm. Exact node geometry and ancestry
// are checked along with source SHA; this is not a generic C AST grammar.
// The first 32 pinned Clang nodes share the prior source's exact statement
// structure, aside from enclosing span ends and declaration-origin IDs.
// Keeping this prefix shared makes changes to the branch-effect subtree
// explicit.
const ECHO_SHARED_PREFIX_NODES: usize = 32;
const ECHO_SUFFIX_SHAPES: &[Shape] = &[
    (26, "compound-statement", "", "", "", "", "", 137, 187), // 33
    (
        33,
        "call-expression",
        "i32",
        "",
        "external:putchar",
        "",
        "",
        147,
        159,
    ), // 34
    (
        34,
        "cast-expression",
        "ptr(fn(i32)->i32)",
        "function-to-pointer",
        "",
        "",
        "",
        147,
        154,
    ), // 35
    (
        35,
        "declaration-reference-expression",
        "fn(i32)->i32",
        "",
        "external:putchar",
        "",
        "",
        147,
        154,
    ), // 36
    (34, "integer-literal", "i32", "", "", "106", "106", 155, 158), // 37
    (
        33,
        "call-expression",
        "i32",
        "",
        "external:putchar",
        "",
        "",
        169,
        180,
    ), // 38
    (
        38,
        "cast-expression",
        "ptr(fn(i32)->i32)",
        "function-to-pointer",
        "",
        "",
        "",
        169,
        176,
    ), // 39
    (
        39,
        "declaration-reference-expression",
        "fn(i32)->i32",
        "",
        "external:putchar",
        "",
        "",
        169,
        176,
    ), // 40
    (38, "integer-literal", "i32", "", "", "30", "30", 177, 179), // 41
    (26, "compound-statement", "", "", "", "", "", 193, 247), // 42
    (
        42,
        "call-expression",
        "i32",
        "",
        "external:putchar",
        "",
        "",
        203,
        218,
    ), // 43
    (
        43,
        "cast-expression",
        "ptr(fn(i32)->i32)",
        "function-to-pointer",
        "",
        "",
        "",
        203,
        210,
    ), // 44
    (
        44,
        "declaration-reference-expression",
        "fn(i32)->i32",
        "",
        "external:putchar",
        "",
        "",
        203,
        210,
    ), // 45
    (
        43,
        "cast-expression",
        "i32",
        "lvalue-to-rvalue",
        "",
        "",
        "",
        211,
        217,
    ), // 46
    (
        46,
        "declaration-reference-expression",
        "i32",
        "",
        "second@972",
        "",
        "",
        211,
        217,
    ), // 47
    (
        42,
        "call-expression",
        "i32",
        "",
        "external:putchar",
        "",
        "",
        228,
        240,
    ), // 48
    (
        48,
        "cast-expression",
        "ptr(fn(i32)->i32)",
        "function-to-pointer",
        "",
        "",
        "",
        228,
        235,
    ), // 49
    (
        49,
        "declaration-reference-expression",
        "fn(i32)->i32",
        "",
        "external:putchar",
        "",
        "",
        228,
        235,
    ), // 50
    (48, "integer-literal", "i32", "", "", "154", "154", 236, 239), // 51
];

// parent, kind, type, operator, reference, literal, folded constant,
// source-relative begin and end. Every AST descendant is mandatory.
type Shape = (
    u32,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    u32,
    u32,
);
type ShapeSlices = (&'static [Shape], &'static [Shape]);

#[derive(Clone, Copy, PartialEq, Eq)]
enum SourceVariant {
    Echo,
    Guarded,
    Marker,
}

impl SourceVariant {
    const fn adjusted_end(self, index: usize, end: u32) -> u32 {
        match (self, index) {
            (Self::Guarded, 0 | 1) => 221,
            (Self::Guarded, 25 | 37) => 219,
            (Self::Echo, 0 | 1) => 249,
            (Self::Echo, 25) => 247,
            _ => end,
        }
    }

    fn adjusted_reference(self, reference: &'static str) -> &'static str {
        match (self, reference) {
            (Self::Guarded, "first@862") => "first@836",
            (Self::Guarded, "second@930") => "second@904",
            (Self::Echo, "first@862") => "first@904",
            (Self::Echo, "second@930") => "second@972",
            _ => reference,
        }
    }

    const fn echo(self) -> bool {
        matches!(self, Self::Echo)
    }

    fn from_digest(digest: &str) -> Option<Self> {
        match digest {
            SOURCE_SHA256 => Some(Self::Marker),
            GUARDED_SOURCE_SHA256 => Some(Self::Guarded),
            ECHO_SOURCE_SHA256 => Some(Self::Echo),
            _ => None,
        }
    }

    const fn shapes(self) -> ShapeSlices {
        match self {
            Self::Marker => (SHAPES, &[]),
            Self::Guarded => (SHAPES, GUARDED_EXTRA_SHAPES),
            Self::Echo => (
                SHAPES.split_at(ECHO_SHARED_PREFIX_NODES).0,
                ECHO_SUFFIX_SHAPES,
            ),
        }
    }

    const fn source(self) -> &'static str {
        match self {
            Self::Marker => FUNCTION_SOURCE,
            Self::Guarded => GUARDED_FUNCTION_SOURCE,
            Self::Echo => ECHO_FUNCTION_SOURCE,
        }
    }
}

fn position(source: &[u8], offset: u32) -> Option<(u32, u32)> {
    let prefix = source.get(..usize::try_from(offset).ok()?)?;
    let mut lines = prefix.rsplit(|value| *value == b'\n');
    let column = u32::try_from(lines.next()?.len()).ok()?.checked_add(1)?;
    let line = u32::try_from(lines.count()).ok()?.checked_add(1)?;
    Some((line, column))
}

fn matches_header(input: &Artifact) -> bool {
    input.schema_version == 1
        && input.identity == "malbolge-c-frontend-v1"
        && input.profile.abi_id == "malbolge-c32-v1"
        && input.profile.target_profile == "malbolge-2026"
        && input.clang.version == "22.1.8"
        && input.clang.target == "wasm32-unknown-unknown"
        && input.clang.language == "c23"
}

fn source_matches(
    input: &Artifact,
    source: &[u8],
    variant: SourceVariant,
) -> bool {
    let Some(function) = input.nodes.first() else {
        return false;
    };
    let (Ok(begin), Ok(end)) = (
        usize::try_from(function.span.begin.byte),
        usize::try_from(function.span.end.byte),
    ) else {
        return false;
    };
    let (shared, suffix) = variant.shapes();
    matches_header(input)
        && shared.len().checked_add(suffix.len()) == Some(input.nodes.len())
        && source.get(begin..end) == Some(variant.source().as_bytes())
        && input
            .nodes
            .iter()
            .zip(shared.iter().chain(suffix))
            .enumerate()
            .all(|(index, (node, shape))| {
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
                        (function.span.begin.byte, variant, index),
                    )
            })
}

fn matches_node(
    node: &Node,
    shape: &Shape,
    source: &[u8],
    (origin, variant, index): (u32, SourceVariant, usize),
) -> bool {
    let &(parent, kind, ty, op, reference, literal, constant, start, end) =
        shape;
    let (Some(begin), Some(adjusted_end)) = (
        origin.checked_add(start),
        origin.checked_add(variant.adjusted_end(index, end)),
    ) else {
        return false;
    };
    node.parent == parent
        && node.kind == kind
        && node.type_name.as_deref().unwrap_or("") == ty
        && node.operation.as_deref().unwrap_or("") == op
        && node.reference.as_deref().unwrap_or("")
            == variant.adjusted_reference(reference)
        && node.literal.as_deref().unwrap_or("") == literal
        && node.constant_integer.as_deref().unwrap_or("") == constant
        && matches_position(source, begin, &node.span.begin)
        && matches_position(source, adjusted_end, &node.span.end)
        && matches_declaration(node)
}

fn matches_position(
    source: &[u8],
    byte: u32,
    actual: &super::Position,
) -> bool {
    actual.byte == byte
        && position(source, byte) == Some((actual.line, actual.column))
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
        4 | 22 => {
            node.name.as_deref()
                == Some(if node.id == 4 {
                    "first"
                } else {
                    "second"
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
                && node.linkage.is_none()
                && node.storage_class.is_none()
                && node.storage_duration.is_none()
                && node.inline_specified.is_none()
        },
    }
}

const fn value(index: u32) -> ValueId {
    ValueId::new(index)
}

const fn block(index: u32) -> BlockId {
    BlockId::new(index)
}

const fn located(
    instruction: Instruction,
    provenance: &Node,
) -> LocatedInstruction {
    LocatedInstruction::new(instruction, typed_span(&provenance.span))
}

fn code_block(
    (id, scope): (u32, &Node),
    instructions: Vec<LocatedInstruction>,
    phis: Vec<Phi>,
    (terminator, control): (Terminator, &Node),
) -> BasicBlock {
    BasicBlock::new(BasicBlockSpec {
        id: block(id),
        instructions,
        phis,
        span: typed_span(&scope.span),
        terminator,
        terminator_span: typed_span(&control.span),
    })
}

/// Re-admit the two-read signed-EOF conditional as genuine canonical SSA.
///
/// # Errors
/// Refuses changed source, unauthorized Clang nodes, or untyped effects.
#[expect(
    clippy::redundant_pub_crate,
    reason = "private projection; public visibility violates unreachable_pub"
)]
pub(super) fn canonical_two_read_eof_branch(
    bytes: &[u8],
    source: &[u8],
) -> Result<CanonicalGuestProjection, FrontendJsonError> {
    if bytes.is_empty() || bytes.len() > 1_048_576 {
        return Err(FrontendJsonError::Malformed);
    }
    let input: Artifact = serde_json::from_slice(bytes)
        .map_err(|_error| FrontendJsonError::Malformed)?;
    let variant = SourceVariant::from_digest(&input.source.sha256)
        .ok_or(FrontendJsonError::Unsupported)?;
    if !source_matches(&input, source, variant) {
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
    types.push(TypeEntry::new(TypeId::new(2), TypeDef::Bool));
    types.push(TypeEntry::new(TypeId::new(3), TypeDef::U8));
    let function = Function::new(FunctionSpec {
        blocks: two_read_blocks(&input.nodes, variant)?,
        entry: block(0),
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
    let wire = canonical_bytes(&module)
        .map_err(|_error| FrontendJsonError::InvalidTypedIr)?;
    if canonical_module(&wire)
        .map_err(|_error| FrontendJsonError::InvalidTypedIr)?
        != module
    {
        return Err(FrontendJsonError::InvalidTypedIr);
    }
    Ok((wire, FrontendGuestMode::TwoReadEofBranch))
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

fn two_read_blocks(
    nodes: &[Node],
    variant: SourceVariant,
) -> Result<Vec<BasicBlock>, FrontendJsonError> {
    Ok(vec![
        entry_block(nodes)?,
        first_eof_block(nodes)?,
        first_byte_block(nodes)?,
        second_read_block(nodes)?,
        second_eof_block(nodes, variant)?,
        second_byte_block(nodes, variant)?,
    ])
}

const fn input(result: u32, source: &Node) -> LocatedInstruction {
    located(
        Instruction::Getchar {
            result: value(result),
            type_id: TypeId::new(0),
        },
        source,
    )
}

fn byte_constant(result: u32, byte: u8, source: &Node) -> LocatedInstruction {
    located(
        Instruction::ConstantInteger {
            constant: IntegerConstant::new(8, vec![byte]),
            result: value(result),
            type_id: TypeId::new(3),
        },
        source,
    )
}

const fn output(result: u32, source: &Node) -> LocatedInstruction {
    located(Instruction::ByteOutput { value: value(result) }, source)
}

const fn truncate(
    result: u32,
    original: u32,
    source: &Node,
) -> LocatedInstruction {
    located(
        Instruction::Cast {
            operation: CastOp::Truncate,
            result: value(result),
            type_id: TypeId::new(3),
            value: value(original),
        },
        source,
    )
}

const fn compare_eof(
    result: u32,
    input: u32,
    source: &Node,
) -> LocatedInstruction {
    located(
        Instruction::Compare {
            left: value(input),
            right: value(1),
            operation: CompareOp::Equal,
            result: value(result),
            type_id: TypeId::new(2),
        },
        source,
    )
}

fn entry_block(nodes: &[Node]) -> Result<BasicBlock, FrontendJsonError> {
    Ok(code_block(
        (0, node(nodes, 1)?),
        vec![
            input(0, node(nodes, 4)?),
            located(
                Instruction::ConstantInteger {
                    constant: IntegerConstant::new(32, vec![255; 4]),
                    result: value(1),
                    type_id: TypeId::new(0),
                },
                node(nodes, 15)?,
            ),
            compare_eof(2, 0, node(nodes, 11)?),
        ],
        vec![],
        (
            Terminator::Branch {
                condition: value(2),
                true_target: block(1),
                false_target: block(2),
            },
            node(nodes, 11)?,
        ),
    ))
}

fn first_eof_block(nodes: &[Node]) -> Result<BasicBlock, FrontendJsonError> {
    let scope = node(nodes, 17)?;
    Ok(code_block(
        (1, scope),
        vec![byte_constant(3, 106, scope)],
        vec![],
        (Terminator::Jump { target: block(3) }, scope),
    ))
}

fn first_byte_block(nodes: &[Node]) -> Result<BasicBlock, FrontendJsonError> {
    let scope = node(nodes, 18)?;
    Ok(code_block(
        (2, scope),
        vec![truncate(4, 0, scope)],
        vec![],
        (Terminator::Jump { target: block(3) }, scope),
    ))
}

fn second_read_block(nodes: &[Node]) -> Result<BasicBlock, FrontendJsonError> {
    Ok(code_block(
        (3, node(nodes, 1)?),
        vec![
            output(5, node(nodes, 7)?),
            input(6, node(nodes, 22)?),
            compare_eof(7, 6, node(nodes, 26)?),
        ],
        vec![Phi::new(
            value(5),
            TypeId::new(3),
            vec![
                PhiIncoming::new(block(1), value(3)),
                PhiIncoming::new(block(2), value(4)),
            ],
            typed_span(&node(nodes, 10)?.span),
        )],
        (
            Terminator::Branch {
                condition: value(7),
                true_target: block(4),
                false_target: block(5),
            },
            node(nodes, 26)?,
        ),
    ))
}

fn second_eof_block(
    nodes: &[Node],
    variant: SourceVariant,
) -> Result<BasicBlock, FrontendJsonError> {
    let mut instructions = Vec::new();
    if variant.echo() {
        instructions.extend([
            byte_constant(10, 106, node(nodes, 36)?),
            output(10, node(nodes, 33)?),
        ]);
    }
    let (constant_node, call_node) = if variant.echo() {
        (40, 37)
    } else {
        (36, 33)
    };
    instructions.extend([
        byte_constant(8, 30, node(nodes, constant_node)?),
        output(8, node(nodes, call_node)?),
    ]);
    let scope = node(nodes, 32)?;
    Ok(code_block(
        (4, scope),
        instructions,
        vec![],
        (Terminator::Return { value: None }, scope),
    ))
}

fn second_byte_block(
    nodes: &[Node],
    variant: SourceVariant,
) -> Result<BasicBlock, FrontendJsonError> {
    let mut instructions = Vec::new();
    if variant.echo() {
        instructions.extend([
            truncate(11, 6, node(nodes, 45)?),
            output(11, node(nodes, 42)?),
        ]);
    }
    let (constant_node, call_node, scope_node) = if variant.echo() {
        (50, 47, 41)
    } else {
        (41, 38, 37)
    };
    instructions.extend([
        byte_constant(9, 154, node(nodes, constant_node)?),
        output(9, node(nodes, call_node)?),
    ]);
    if variant == SourceVariant::Guarded {
        instructions.push(input(10, node(nodes, 42)?));
    }
    let scope = node(nodes, scope_node)?;
    Ok(code_block(
        (5, scope),
        instructions,
        vec![],
        (Terminator::Return { value: None }, scope),
    ))
}

#[cfg(test)]
#[path = "../../../../tests/compiler/source_two_read_eof_branch.rs"]
mod tests;
