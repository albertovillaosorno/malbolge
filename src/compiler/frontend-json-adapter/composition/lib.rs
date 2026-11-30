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
//   - Closed normalized Clang-JSON to typed void/literal-output adapter.
// - Must-Not:
//   - Parse C, reinterpret calls, silently drop effects, or bypass typed
//     admission.
// - Allows:
//   - Inputs: bounded version-one normalized frontend JSON bytes.
//   - Outputs: canonical MCTI for no-effect void or witnessed literal output.
//   - Side effects: none.
// - Split-When:
//   - General C byte-I/O gains independently modeled effect semantics.
// - Merge-When:
//   - Native frontend composition owns equivalent validated JSON decoding.
// - Summary:
//   - Connects exact C semantics to tested typed void and literal-output
//     slices.
// - Description:
//   - Unknown nodes, additional effects, identity/profile drift all fail
//     closed.
// - Usage:
//   - `canonical_guest_typed_ir(json)` yields MCTI and verified effect mode.
// - Defaults:
//   - Does not infer missing Clang metadata or source identity.
//

//! Closed, dependency-isolated adapter from normalized C frontend JSON to MCTI.
//! This is an artifact boundary, not a native C frontend or executable entry
//! ABI.

#[path = "literal_output_recipe.rs"]
mod literal_output_recipe;

#[path = "local_initialized_output.rs"]
mod local_initialized_output;

#[path = "local_constant_flow.rs"]
mod local_constant_flow;

#[path = "signed_input_literal.rs"]
mod signed_input_literal;

#[path = "source_mutable_input_literal.rs"]
mod source_mutable_input_literal;

#[path = "source_dynamic_eof_checksum.rs"]
mod source_dynamic_eof_checksum;

#[path = "source_signed_guarded_output.rs"]
mod source_signed_guarded_output;
#[path = "source_two_read_eof_branch.rs"]
mod source_two_read_eof_branch;

#[path = "source_byte_echo.rs"]
mod source_byte_echo;

#[path = "nested_byte_echo.rs"]
mod nested_byte_echo;

#[path = "source_sha256.rs"]
mod source_sha256;

#[path = "source_provenance.rs"]
mod source_provenance;

#[path = "../../typed-cfg-adapter/composition/lib.rs"]
pub mod typed_cfg_adapter;

// Both public paths denote the same canonical typed-IR implementation.
pub use typed_cfg_adapter::typed;

#[cfg(test)]
#[path = "../../../../tests/compiler/source_dynamic_checksum.rs"]
mod source_dynamic_checksum_tests;

use std::iter::once;
use std::str;

use literal_output_recipe::LiteralRecipe;
#[cfg(test)]
use malbolge as _;
use serde::Deserialize;
use source_provenance::source_integer_token_value;
use typed::{
    BasicBlock, BasicBlockSpec, FrontendArtifact, FrontendArtifactSpec,
    FrontendFallthroughVoidFunctionSpec, FrontendPosition,
    FrontendReturnVoidFunction, FrontendReturnVoidFunctionSpec, FrontendSpan,
    Function, FunctionSpec, Instruction, IntegerConstant, LocatedInstruction,
    Module, ModuleSpec, TypeId, ValueId, canonical_bytes, canonical_module,
    lower_frontend_artifact,
};

const EXPECTED_ABI: &str = "malbolge-c32-v1";
const EXPECTED_ARTIFACT: &str = "malbolge-c-frontend-v1";
const EXPECTED_PROFILE: &str = "malbolge-2026";
const MAX_FRONTEND_JSON_BYTES: usize = 1_048_576;
const MAX_EFFECT_FREE_BODY_NODES: usize = 4_094;
const MAX_COMPOUND_DEPTH: usize = 64;
const MAX_LITERAL_OUTPUT_CALLS: usize = 48;
const MAX_OUTPUT_PARENTHESES: usize = 3;
const MAX_OUTPUT_ARGUMENT_WRAPPERS: usize = MAX_OUTPUT_PARENTHESES + 1;
// Bound extra same-line source bytes between AST-delimited C tokens.
const MAX_OUTPUT_INLINE_PADDING: u32 = 16;
const MAX_INERT_OUTPUT_STATEMENTS: usize = 128;
const MAX_NESTED_OUTPUT_SCOPES: usize = 128;

/// Which independently checked guest effect trace can realize this C source.
///
/// Explicit discriminants retain the prior declaration-order values; they
/// are not a wire format or independent proof of a guest layout.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FrontendGuestMode {
    /// One or more direct successful-byte input/output calls from source C.
    AdjacentEcho = 0,
    /// Bounded, independently searched static output trace from local flow.
    BoundedStaticLiteralStream = 58,
    /// One or more source-checked, discarded signed getchar results, EOF
    /// included.
    DiscardedGetchar = 3,
    /// One real signed getchar, then a source-checked independent byte output.
    DiscardedInputLiteral = 4,
    /// Eight separate guest arithmetic outputs, including zero-control bytes.
    DistinctLiteralEight = 13,
    /// Eighteen independent guest-computed binary bytes.
    DistinctLiteralEighteen = 23,
    /// Eleven independent guest-computed binary bytes.
    DistinctLiteralEleven = 16,
    /// Fifteen independent guest-computed binary bytes.
    DistinctLiteralFifteen = 20,
    /// Forty independently guest-computed bytes.
    DistinctLiteralForty = 45,
    /// Forty-eight independently guest-computed bytes.
    DistinctLiteralFortyEight = 53,
    /// Forty-five independently guest-computed bytes.
    DistinctLiteralFortyFive = 50,
    /// Forty-four independently guest-computed bytes.
    DistinctLiteralFortyFour = 49,
    /// Forty-one independently guest-computed bytes.
    DistinctLiteralFortyOne = 46,
    /// Forty-seven independently guest-computed bytes.
    DistinctLiteralFortySeven = 52,
    /// Forty-six independently guest-computed bytes.
    DistinctLiteralFortySix = 51,
    /// Forty-three independently guest-computed bytes.
    DistinctLiteralFortyThree = 48,
    /// Forty-two independently guest-computed bytes.
    DistinctLiteralFortyTwo = 47,
    /// Fourteen independent guest-computed binary bytes.
    DistinctLiteralFourteen = 19,
    /// Nine independent guest-computed binary bytes.
    DistinctLiteralNine = 14,
    /// Nineteen independent guest-computed binary bytes.
    DistinctLiteralNineteen = 24,
    /// Exactly two VM-witnessed distinct nonzero printable bytes.
    DistinctLiteralPair = 2,
    /// Exactly four independently VM-witnessed printable bytes.
    DistinctLiteralQuad = 9,
    /// Five distinct source-proven bytes, including one escape byte.
    DistinctLiteralQuint = 10,
    /// Seven independent guest-computed binary bytes.
    DistinctLiteralSeven = 12,
    /// Seventeen independent guest-computed binary bytes.
    DistinctLiteralSeventeen = 22,
    /// Six VM-computed distinct binary bytes.
    DistinctLiteralSix = 11,
    /// Sixteen independent guest-computed binary bytes.
    DistinctLiteralSixteen = 21,
    /// Ten independent guest-computed binary bytes.
    DistinctLiteralTen = 15,
    /// Thirteen independent guest-computed binary bytes.
    DistinctLiteralThirteen = 18,
    /// Thirty independently guest-computed bytes.
    DistinctLiteralThirty = 35,
    /// Thirty-eight independently guest-computed bytes.
    DistinctLiteralThirtyEight = 43,
    /// Thirty-five independently guest-computed bytes.
    DistinctLiteralThirtyFive = 40,
    /// Thirty-four independently guest-computed bytes.
    DistinctLiteralThirtyFour = 39,
    /// Thirty-nine independently guest-computed bytes.
    DistinctLiteralThirtyNine = 44,
    /// Thirty-one independently guest-computed bytes.
    DistinctLiteralThirtyOne = 36,
    /// Thirty-seven independently guest-computed bytes.
    DistinctLiteralThirtySeven = 42,
    /// Thirty-six independently guest-computed bytes.
    DistinctLiteralThirtySix = 41,
    /// Thirty-three independently guest-computed bytes.
    DistinctLiteralThirtyThree = 38,
    /// Thirty-two independently guest-computed bytes.
    DistinctLiteralThirtyTwo = 37,
    /// Exactly three independently VM-witnessed different bytes.
    DistinctLiteralTriple = 8,
    /// Twelve independent guest-computed binary bytes.
    DistinctLiteralTwelve = 17,
    /// Twenty independent guest-computed binary bytes.
    DistinctLiteralTwenty = 25,
    /// Twenty-eight independently guest-computed bytes.
    DistinctLiteralTwentyEight = 33,
    /// Twenty-five independently guest-computed bytes.
    DistinctLiteralTwentyFive = 30,
    /// Twenty-four independently guest-computed bytes.
    DistinctLiteralTwentyFour = 29,
    /// Twenty-nine independently guest-computed bytes.
    DistinctLiteralTwentyNine = 34,
    /// Twenty-one independent guest-computed binary bytes.
    DistinctLiteralTwentyOne = 26,
    /// Twenty-seven independently guest-computed bytes.
    DistinctLiteralTwentySeven = 32,
    /// Twenty-six independently guest-computed bytes.
    DistinctLiteralTwentySix = 31,
    /// Twenty-three independently guest-computed bytes.
    DistinctLiteralTwentyThree = 28,
    /// Twenty-two independently guest-computed bytes.
    DistinctLiteralTwentyTwo = 27,
    /// Source-authenticated dynamic EOF checksum typed CFG; target lowering
    /// unsupported.
    DynamicEofChecksum = 7,
    /// No byte effects, then a guest halt.
    EmptyVoid = 54,
    /// Emit a literal zero byte, then a guest halt.
    InitialZeroOutput = 55,
    /// A source-proven C local may be output repeatedly until the next input.
    LatestRead = 1,
    /// Emit an independently witnessed nonzero byte using guest rotation.
    SeededByteLiteral = 56,
    /// Three to eight independently converted signed read/output clusters.
    SignedClusterEcho = 61,
    /// Two independently converted signed reads and outputs.
    SignedDoubleEcho = 60,
    /// Two live signed input values are retained for arbitrary output order.
    SignedSavedEcho = 62,
    /// Signed second read is output with C23 EOF-to-byte conversion.
    SignedSecondEcho = 5,
    /// One signed read converted to a byte and forwarded through output calls.
    SignedSingleEcho = 59,
    /// Real second signed input selects EOF or byte output after first echo.
    TwoReadEofBranch = 6,
    /// Exactly two different outputs: initial zero then a VM-witnessed byte.
    ZeroThenLiteral = 57,
}

/// Canonical typed-IR bytes paired with their independently checked guest mode.
pub type CanonicalGuestProjection = (Vec<u8>, FrontendGuestMode);
type LiteralOutputProjection = (Vec<u8>, FrontendGuestMode);

/// A rejected normalized frontend artifact or typed-IR projection.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FrontendJsonError {
    /// The canonical typed-IR compiler rejected this semantic projection.
    InvalidTypedIr,
    /// JSON is malformed, has duplicate/unknown keys or exceeds the bound.
    Malformed,
    /// Metadata or semantic nodes are outside the admitted void-return slice.
    Unsupported,
}

/// First source-located C construct that the bounded guest adapter cannot
/// lower.
/// This is diagnostic context, not evidence that other nodes are executable.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UnloweredCNode {
    /// One-based C source column.
    pub column: u32,
    /// One-based preorder node ID.
    pub id: u32,
    /// Exact kind published by the pinned normalized Clang frontend.
    pub kind: String,
    /// One-based C source line.
    pub line: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Clang {
    language: String,
    target: String,
    version: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Target {
    abi_id: String,
    target_profile: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    id: String,
    sha256: String,
}

#[derive(Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
struct Position {
    byte: u32,
    column: u32,
    line: u32,
}

#[derive(Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
struct Span {
    begin: Position,
    end: Position,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum StorageDuration {
    Automatic,
    Static,
    Thread,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Node {
    constant_integer: Option<String>,
    definition: Option<String>,
    id: u32,
    inline_specified: Option<bool>,
    kind: String,
    linkage: Option<String>,
    literal: Option<String>,
    name: Option<String>,
    operation: Option<String>,
    parent: u32,
    reference: Option<String>,
    span: Span,
    storage_class: Option<String>,
    storage_duration: Option<StorageDuration>,
    #[serde(rename = "type")]
    type_name: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Artifact {
    clang: Clang,
    #[serde(rename = "artifact_id")]
    identity: String,
    nodes: Vec<Node>,
    profile: Target,
    schema_version: u16,
    source: Source,
}

struct LiteralOutputNodes<'node> {
    body: &'node Node,
    byte: u8,
    calls: Vec<(&'node Node, &'node Node)>,
    function: &'node Node,
    mode: FrontendGuestMode,
    returned: Option<&'node Node>,
    source_bytes: Vec<u8>,
}

// Track the Clang semantic preorder through nested lexical compound blocks.
// Each scope owns its source cursor, so closing a block cannot re-admit
// a child outside its original parent span or reorder an emitted effect.
struct OutputScope<'node> {
    node: &'node Node,
    previous_end: u32,
    previous_span_has_terminator: bool,
}

const fn position(value: &Position) -> FrontendPosition {
    FrontendPosition::new(value.byte, value.line, value.column)
}

const fn span(value: &Span) -> FrontendSpan {
    FrontendSpan::new(position(&value.begin), position(&value.end))
}

/// Report the earliest *known* unimplemented C construct from valid JSON.
///
/// Call only after `canonical_guest_typed_ir` returns `Unsupported`; this
/// never accepts a source or proves its semantic correctness.
#[must_use]
pub fn first_unlowered_c_node(bytes: &[u8]) -> Option<UnloweredCNode> {
    if bytes.is_empty() || bytes.len() > MAX_FRONTEND_JSON_BYTES {
        return None;
    }
    let artifact: Artifact = serde_json::from_slice(bytes).ok()?;
    let node = artifact.nodes.into_iter().find(|node| {
        matches!(
            node.kind.as_str(),
            "array-subscript-expression"
                | "binary-expression"
                | "break-statement"
                | "compound-assignment-expression"
                | "conditional-expression"
                | "continue-statement"
                | "declaration-statement"
                | "do-statement"
                | "for-statement"
                | "goto-statement"
                | "if-statement"
                | "member-expression"
                | "parameter-declaration"
                | "switch-statement"
                | "variable-declaration"
                | "while-statement"
        )
    })?;
    Some(UnloweredCNode {
        column: node.span.begin.column,
        id: node.id,
        kind: node.kind,
        line: node.span.begin.line,
    })
}

fn source_digest(value: &str) -> Result<[u8; 32], FrontendJsonError> {
    if value.len() != 64 {
        return Err(FrontendJsonError::Unsupported);
    }
    let mut digest = [0; 32];
    let (pairs, remainder) = value.as_bytes().as_chunks::<2>();
    if !remainder.is_empty() {
        return Err(FrontendJsonError::Unsupported);
    }
    for (target, pair) in digest.iter_mut().zip(pairs) {
        let word = str::from_utf8(pair)
            .map_err(|_error| FrontendJsonError::Unsupported)?;
        if pair.iter().any(u8::is_ascii_uppercase) {
            return Err(FrontendJsonError::Unsupported);
        }
        *target = u8::from_str_radix(word, 16)
            .map_err(|_error| FrontendJsonError::Unsupported)?;
    }
    Ok(digest)
}

// Clang NullStmt spans one semicolon, and standalone integer zero spans one
// digit. Discard only their proven no-effect semantics, not source provenance.
fn valid_single_byte_statement_span(
    node: &Node,
    body: &Node,
    preceding_end: u32,
) -> bool {
    let start = &node.span.begin;
    let end = &node.span.end;
    start.byte >= preceding_end
        && start.byte >= body.span.begin.byte
        && end.byte <= body.span.end.byte
        && start.byte.checked_add(1) == Some(end.byte)
        && start.line != 0
        && start.column != 0
        && start.line == end.line
        && start.column.checked_add(1) == Some(end.column)
}

// Admit only the exact Clang semantic preorder for the source `(void)0`:
// one to-void cast with an immediately nested i32 zero literal. The cast's
// source end coincides with its literal child's end, unlike compound scopes.
fn valid_zero_void_cast(cast: &Node, operand: Option<&Node>) -> bool {
    let Some(child) = operand else {
        return false;
    };
    cast.kind == "cast-expression"
        && cast.type_name.as_deref() == Some("void")
        && cast.operation.as_deref() == Some("to-void")
        && child.kind == "integer-literal"
        && child.parent == cast.id
        && cast.id.checked_add(1) == Some(child.id)
        && child.type_name.as_deref() == Some("i32")
        && child.constant_integer.as_deref() == Some("0")
        && child.literal.as_deref() == Some("0")
        && cast.span.begin.byte.checked_add(7) == Some(cast.span.end.byte)
        && cast.span.begin.line == cast.span.end.line
        && cast.span.begin.column.checked_add(7) == Some(cast.span.end.column)
        && child.span.begin.byte.checked_add(1) == Some(child.span.end.byte)
        && child.span.begin.byte.checked_add(1) == Some(cast.span.end.byte)
        && child.span.begin.line == cast.span.end.line
        && child.span.end.line == cast.span.end.line
        && child.span.begin.column.checked_add(1) == Some(cast.span.end.column)
        && child.span.end.column == cast.span.end.column
}

// Clang's semantic preorder contains compound scopes and their children.
// Discard only proven effect-free nulls, literal zero, cast of zero to
// void and compound scopes, checking actual ancestor IDs and nonoverlapping
// source ranges at every depth. A terminal ReturnStmt may belong to any active
// compound scope, but no node can follow it. Scope bounds include braces; child
// ranges must be interior.
#[expect(
    clippy::too_many_lines,
    reason = "nested source-preorder and no-effect statement admission"
)]
fn admit_effect_free_body(
    body: &Node,
    statements: &[Node],
) -> Result<(), FrontendJsonError> {
    let mut scopes = vec![(body, body.span.begin.byte)];
    let mut index = 0;
    while let Some(node) = statements.get(index) {
        while scopes
            .last()
            .is_some_and(|(parent, _)| parent.id != node.parent)
        {
            let _popped = scopes.pop();
        }
        let Some((parent, next_child_byte)) = scopes.last_mut() else {
            return Err(FrontendJsonError::Unsupported);
        };
        let start = &node.span.begin;
        let end = &node.span.end;
        if node.id != u32::try_from(index).unwrap_or(u32::MAX).saturating_add(3)
            || start.byte < *next_child_byte
            || start.byte <= parent.span.begin.byte
            || end.byte >= parent.span.end.byte
            || start.line == 0
            || start.column == 0
            || end.line < start.line
            || end.column == 0
            || (end.line == start.line && end.column <= start.column)
        {
            return Err(FrontendJsonError::Unsupported);
        }
        match node.kind.as_str() {
            "null-statement"
                if valid_single_byte_statement_span(
                    node,
                    parent,
                    *next_child_byte,
                ) =>
            {
                *next_child_byte = end.byte;
            },
            // A literal zero directly inside a compound statement is a
            // one-byte expression statement with no reads, writes or effects.
            // It is not safe to discard arbitrary literal descendants or casts.
            "integer-literal"
                if node.type_name.as_deref() == Some("i32")
                    && node.constant_integer.as_deref() == Some("0")
                    && node.literal.as_deref() == Some("0")
                    && valid_single_byte_statement_span(
                        node,
                        parent,
                        *next_child_byte,
                    ) =>
            {
                *next_child_byte = end.byte;
            },
            "cast-expression"
                if valid_zero_void_cast(
                    node,
                    statements.get(index.saturating_add(1)),
                ) =>
            {
                *next_child_byte = end.byte;
                index = index.saturating_add(1); // consume the literal child
            },
            "compound-statement"
                if start
                    .byte
                    .checked_add(2)
                    .is_some_and(|min_end| end.byte >= min_end)
                    && (end.line != start.line
                        || start
                            .column
                            .checked_add(2)
                            .is_some_and(|min_end| end.column >= min_end)) =>
            {
                *next_child_byte = end.byte;
                if scopes.len() >= MAX_COMPOUND_DEPTH {
                    return Err(FrontendJsonError::Unsupported);
                }
                scopes.push((node, start.byte));
            },
            "return-statement"
                if index == statements.len().saturating_sub(1) =>
            {
                *next_child_byte = end.byte;
            },
            _ => return Err(FrontendJsonError::Unsupported),
        }
        index = index.saturating_add(1);
    }
    Ok(())
}

/// Decode one no-effect void C function with optional nested scopes and
/// returns.
///
/// This validates the serialized Clang artifact shape, **not** the contents
/// of an independently supplied C source. Raw-source digest verification and
/// native frontend execution belong to the future process composition.
///
/// # Errors
///
/// Rejects malformed/duplicate/unknown JSON fields, version/profile drift,
/// extra statements or definitions, and invalid typed-IR source spans.
#[expect(
    clippy::too_many_lines,
    reason = "closed versioned Clang node and typed IR admission"
)]
pub fn decode_void_frontend_json(
    bytes: &[u8],
) -> Result<FrontendArtifact, FrontendJsonError> {
    if bytes.is_empty() || bytes.len() > MAX_FRONTEND_JSON_BYTES {
        return Err(FrontendJsonError::Malformed);
    }
    let input: Artifact = serde_json::from_slice(bytes)
        .map_err(|_error| FrontendJsonError::Malformed)?;
    if input.schema_version != 1
        || input.identity != EXPECTED_ARTIFACT
        || input.profile.abi_id != EXPECTED_ABI
        || input.profile.target_profile != EXPECTED_PROFILE
        || input.clang.version != "22.1.8"
        || input.clang.target != "wasm32-unknown-unknown"
        || input.clang.language != "c23"
        || input.source.id.is_empty()
    {
        return Err(FrontendJsonError::Unsupported);
    }
    let [function, body, statements @ ..] = input.nodes.as_slice() else {
        return Err(FrontendJsonError::Unsupported);
    };
    let returned = statements
        .last()
        .filter(|node| node.kind == "return-statement");
    if statements.len() > MAX_EFFECT_FREE_BODY_NODES {
        return Err(FrontendJsonError::Unsupported);
    }
    if function.kind != "function-declaration"
        || function.parent != 0
        || function.id != 1
        || function.name.as_deref().is_none_or(str::is_empty)
        || function.type_name.as_deref() != Some("fn()->void")
        || function.definition.as_deref() != Some("definition")
        || function.inline_specified != Some(false)
        || function.linkage.as_deref() != Some("external")
        || function.storage_class.as_deref() != Some("none")
        || function.storage_duration.is_some()
        || function.constant_integer.is_some()
        || function.literal.is_some()
        || function.operation.is_some()
        || body.kind != "compound-statement"
        || body.parent != function.id
        || body.id != 2
        || once(body).chain(statements.iter()).any(|node| {
            let is_zero = node.kind == "integer-literal";
            let is_zero_cast = node.kind == "cast-expression";
            node.name.is_some()
                || node.reference.is_some()
                || (!is_zero && !is_zero_cast && node.type_name.is_some())
                || (!is_zero && node.constant_integer.is_some())
                || (!is_zero && node.literal.is_some())
                || (!is_zero_cast && node.operation.is_some())
                || node.definition.is_some()
                || node.inline_specified.is_some()
                || node.linkage.is_some()
                || node.storage_class.is_some()
                || node.storage_duration.is_some()
        })
    {
        return Err(FrontendJsonError::Unsupported);
    }
    admit_effect_free_body(body, statements)?;
    let void_function = if let Some(return_node) = returned {
        FrontendReturnVoidFunction::new(FrontendReturnVoidFunctionSpec {
            body_span: span(&body.span),
            definition: String::from("definition"),
            function_span: span(&function.span),
            inline_specified: false,
            linkage: String::from("external"),
            name: function
                .name
                .clone()
                .ok_or(FrontendJsonError::Unsupported)?,
            return_span: span(&return_node.span),
            signature: String::from("fn()->void"),
            storage_class: String::from("none"),
        })
    } else {
        FrontendReturnVoidFunction::new_fallthrough(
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
        )
    };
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
    let _validated = lower_frontend_artifact(&artifact)
        .map_err(|_error| FrontendJsonError::InvalidTypedIr)?;
    Ok(artifact)
}

/// Produce canonical typed MCTI from a supported normalized C JSON artifact.
///
/// # Errors
///
/// Refuses any unsupported Clang structure or independently invalid typed wire.
pub fn canonical_void_typed_ir(
    bytes: &[u8],
) -> Result<Vec<u8>, FrontendJsonError> {
    let artifact = decode_void_frontend_json(bytes)?;
    let module = lower_frontend_artifact(&artifact)
        .map_err(|_error| FrontendJsonError::InvalidTypedIr)?;
    let encoded = canonical_bytes(&module)
        .map_err(|_error| FrontendJsonError::InvalidTypedIr)?;
    let decoded = canonical_module(&encoded)
        .map_err(|_error| FrontendJsonError::InvalidTypedIr)?;
    if decoded != module {
        return Err(FrontendJsonError::InvalidTypedIr);
    }
    Ok(encoded)
}

const fn typed_span(value: &Span) -> typed::SourceSpan {
    let begin = &value.begin;
    let end = &value.end;
    typed::SourceSpan::new(
        typed::SourcePosition::new(begin.byte, begin.line, begin.column),
        typed::SourcePosition::new(end.byte, end.line, end.column),
    )
}

// Clang's normalized preorder has complete semantic ancestry but carries only
// offsets, not source text. Accept short gaps around source delimiters only
// when byte and column distances agree on one line. The pinned AST, source
// digest check, and closed node grammar still prove the guest byte effect.
fn bounded_inline_gap(
    before: &Position,
    after: &Position,
    required: u32,
) -> bool {
    before.line != 0
        && before.line == after.line
        && before.column != 0
        && before
            .byte
            .checked_add(required)
            .is_some_and(|start| start <= after.byte)
        && after.byte.checked_sub(before.byte).is_some_and(|gap| {
            gap <= required.saturating_add(MAX_OUTPUT_INLINE_PADDING)
                && after.column.checked_sub(before.column) == Some(gap)
        })
}

// Each putchar expression has the pinned Clang semantic preorder:
// optional explicit to-void discard -> call -> function decay -> declaration
// ref -> bounded argument wrappers -> literal. One signed unary may occur in
// a checked parenthesis chain; a separate unsigned integral cast may surround
// the leaf. No folded arithmetic, nested discards or side effects are inferred.
#[expect(
    clippy::too_many_lines,
    clippy::too_many_arguments,
    clippy::cognitive_complexity,
    reason = "exact Clang node metadata and positional proof stay together"
)]
fn admitted_output_byte(
    group: &[Node],
    body: &Node,
    previous_end: u32,
    expected_id: u32,
    previous_span_has_terminator: bool,
) -> Option<u8> {
    let discard = group.first().filter(|node| {
        node.kind == "cast-expression"
            && node.operation.as_deref() == Some("to-void")
    });
    let call_group = if discard.is_some() {
        group.get(1..)?
    } else {
        group
    };
    let [call, cast, callee, rest @ ..] = call_group else {
        return None;
    };
    let statement = discard.unwrap_or(call);
    let call_id = expected_id.checked_add(u32::from(discard.is_some()))?;
    let discard_valid = discard.is_none_or(|outer| {
        outer.id == expected_id
            && outer.parent == body.id
            && outer.type_name.as_deref() == Some("void")
            && outer.name.is_none()
            && outer.reference.is_none()
            && outer.definition.is_none()
            && outer.inline_specified.is_none()
            && outer.linkage.is_none()
            && outer.storage_class.is_none()
            && outer.storage_duration.is_none()
            && outer.constant_integer.is_none()
            && outer.literal.is_none()
            && bounded_inline_gap(&outer.span.begin, &call.span.begin, 6)
            && outer.span.end.byte == call.span.end.byte
            && outer.span.end.line == call.span.end.line
            && outer.span.end.column == call.span.end.column
    });
    let (literal, wrappers) = rest.split_last()?;
    if wrappers.len() > MAX_OUTPUT_ARGUMENT_WRAPPERS {
        return None;
    }
    let integral_cast = wrappers.first().is_some_and(|node| {
        node.kind == "cast-expression"
            && node.operation.as_deref() == Some("integral-cast")
    });
    let unary_index = wrappers
        .iter()
        .position(|node| node.kind == "unary-expression");
    if (integral_cast && unary_index.is_some())
        || wrappers
            .iter()
            .filter(|node| node.kind == "unary-expression")
            .count()
            > 1
    {
        return None;
    }
    let unary = unary_index.and_then(|index| wrappers.get(index));
    let digits = literal.literal.as_deref()?;
    // The source-bound leaf must be a nonnegative representable i32 value,
    // even when Clang inferred unsigned u32 for the source token.
    let operand = digits.parse::<i32>().ok()?;
    if operand.is_negative()
        || digits != operand.to_string()
        || literal.constant_integer.as_deref() != Some(digits)
        || literal.type_name.as_deref()
            != Some(if integral_cast {
                "u32"
            } else {
                "i32"
            })
        || (integral_cast && literal.kind != "integer-literal")
    {
        return None;
    }
    let evaluated = match unary {
        Some(node) => match node.operation.as_deref() {
            Some("+") => operand,
            Some("-") => operand.checked_neg()?,
            _ => return None,
        },
        None => operand,
    };
    let evaluated_digits = evaluated.to_string();
    let [byte, ..] = evaluated.to_le_bytes();
    let call_span = &call.span;
    let cast_span = &cast.span;
    let callee_span = &callee.span;
    let literal_span = &literal.span;
    let argument_span =
        wrappers.first().map_or(literal_span, |node| &node.span);
    let source_width =
        literal_span.end.byte.checked_sub(literal_span.begin.byte)?;
    // Clang already decodes decimal, octal, hexadecimal, C23 binary and
    // character tokens. Retain its evaluated integer and exact source span;
    // never guess the spelling from a normalized decimal string.
    let width = match literal.kind.as_str() {
        "integer-literal"
            if (1..=32).contains(&source_width)
                && literal_span.begin.line == literal_span.end.line
                && literal_span
                    .end
                    .column
                    .checked_sub(literal_span.begin.column)
                    == Some(source_width) =>
        {
            source_width
        },
        "character-literal"
            if (3..=10).contains(&source_width)
                && literal_span.begin.line == literal_span.end.line
                && literal_span
                    .end
                    .column
                    .checked_sub(literal_span.begin.column)
                    == Some(source_width) =>
        {
            source_width
        },
        _ => return None,
    };

    let mut parent_id = call.id;
    let mut next_id = call_id.checked_add(3)?;
    let mut parentheses = 0usize;
    for (index, node) in wrappers.iter().enumerate() {
        let child = wrappers.get(index.saturating_add(1)).unwrap_or(literal);
        let node_span = &node.span;
        let child_span = &child.span;
        if node.id != next_id
            || node.parent != parent_id
            || node.name.is_some()
            || node.reference.is_some()
            || node.definition.is_some()
            || node.inline_specified.is_some()
            || node.linkage.is_some()
            || node.storage_class.is_some()
            || node.storage_duration.is_some()
            || node.literal.is_some()
            || node.constant_integer.as_deref()
                != Some(
                    if unary_index
                        .is_some_and(|unary_position| index > unary_position)
                    {
                        digits
                    } else {
                        evaluated_digits.as_str()
                    },
                )
        {
            return None;
        }
        let shape = match node.kind.as_str() {
            "parenthesized-expression" => {
                parentheses = parentheses.checked_add(1)?;
                parentheses <= MAX_OUTPUT_PARENTHESES
                    && node.type_name == child.type_name
                    && node.operation.is_none()
                    && bounded_inline_gap(
                        &node_span.begin,
                        &child_span.begin,
                        1,
                    )
                    && bounded_inline_gap(&child_span.end, &node_span.end, 1)
            },
            "cast-expression" => {
                index == 0
                    && integral_cast
                    && node.type_name.as_deref() == Some("i32")
                    && child.type_name.as_deref() == Some("u32")
                    && node.operation.as_deref() == Some("integral-cast")
                    && node_span.begin.byte == child_span.begin.byte
                    && node_span.end.byte == child_span.end.byte
                    && node_span.begin.line == child_span.begin.line
                    && node_span.end.line == child_span.end.line
                    && node_span.begin.column == child_span.begin.column
                    && node_span.end.column == child_span.end.column
            },
            "unary-expression" => {
                unary_index == Some(index)
                    && !integral_cast
                    && node.type_name.as_deref() == Some("i32")
                    && child.type_name.as_deref() == Some("i32")
                    && matches!(node.operation.as_deref(), Some("+" | "-"))
                    && bounded_inline_gap(
                        &node_span.begin,
                        &child_span.begin,
                        1,
                    )
                    && node_span.end.byte == child_span.end.byte
                    && node_span.end.line == child_span.end.line
                    && node_span.end.column == child_span.end.column
            },
            _ => false,
        };
        if !shape {
            return None;
        }
        parent_id = node.id;
        next_id = next_id.checked_add(1)?;
    }
    // NullStmt and CompoundStmt spans include their final delimiter.
    let statement_order = statement.span.begin.byte > previous_end
        || (previous_span_has_terminator
            && statement.span.begin.byte == previous_end);
    let literal_end = literal_span.begin.byte.checked_add(width);
    let valid = discard_valid
        && literal.id == next_id
        && literal.parent == parent_id
        && call.id == call_id
        && call.parent == discard.map_or(body.id, |outer| outer.id)
        && call.kind == "call-expression"
        && call.type_name.as_deref() == Some("i32")
        && call.reference.as_deref() == Some("external:putchar")
        && cast.id == call_id.checked_add(1)?
        && cast.parent == call.id
        && cast.kind == "cast-expression"
        && cast.type_name.as_deref() == Some("ptr(fn(i32)->i32)")
        && cast.operation.as_deref() == Some("function-to-pointer")
        && callee.id == call_id.checked_add(2)?
        && callee.parent == cast.id
        && callee.kind == "declaration-reference-expression"
        && callee.type_name.as_deref() == Some("fn(i32)->i32")
        && callee.reference.as_deref() == Some("external:putchar")
        && [call, cast, callee, literal].iter().all(|node| {
            node.name.is_none()
                && node.definition.is_none()
                && node.inline_specified.is_none()
                && node.linkage.is_none()
                && node.storage_class.is_none()
                && node.storage_duration.is_none()
        })
        && [call, cast, callee].iter().all(|node| {
            node.constant_integer.is_none() && node.literal.is_none()
        })
        && [call, callee, literal]
            .iter()
            .all(|node| node.operation.is_none())
        && [cast, literal].iter().all(|node| node.reference.is_none())
        && statement_order
        && call_span.end.byte < body.span.end.byte
        && call_span.begin.byte == cast_span.begin.byte
        && cast_span.begin.byte == callee_span.begin.byte
        && cast_span.end.byte == callee_span.end.byte
        && bounded_inline_gap(&cast_span.end, &argument_span.begin, 1)
        && bounded_inline_gap(&argument_span.end, &call_span.end, 1)
        && cast_span.begin.column == call_span.begin.column
        && cast_span.begin.line == call_span.begin.line
        && cast_span.begin.byte.checked_add(7) == Some(cast_span.end.byte)
        && literal_end == Some(literal_span.end.byte)
        && [
            call_span,
            cast_span,
            callee_span,
            argument_span,
            literal_span,
        ]
        .iter()
        .all(|span| {
            span.begin.line != 0
                && span.begin.column != 0
                && span.end.line != 0
                && span.end.column != 0
                && span.begin.byte < span.end.byte
                && (span.begin.line != span.end.line
                    || span.begin.column < span.end.column)
        });
    valid.then_some(byte)
}

// Between output calls, discard only the same exact source-bound
// no-effect statements admitted by the void-return frontend. Never infer that
// an unrecognized expression lacks observable effects.
fn inert_output_statement(
    nodes: &[Node],
    body: &Node,
    previous_end: u32,
    expected_id: u32,
) -> Option<(usize, u32)> {
    let node = nodes.first()?;
    let closed_metadata = |candidate: &Node| {
        candidate.name.is_none()
            && candidate.reference.is_none()
            && candidate.definition.is_none()
            && candidate.inline_specified.is_none()
            && candidate.linkage.is_none()
            && candidate.storage_class.is_none()
            && candidate.storage_duration.is_none()
    };
    if node.id != expected_id
        || node.parent != body.id
        || !closed_metadata(node)
        || node.span.begin.byte <= body.span.begin.byte
        || node.span.begin.byte < previous_end
        || node.span.end.byte >= body.span.end.byte
    {
        return None;
    }
    let end = node.span.end.byte;
    match node.kind.as_str() {
        "null-statement"
            if node.type_name.is_none()
                && node.operation.is_none()
                && node.constant_integer.is_none()
                && node.literal.is_none()
                && valid_single_byte_statement_span(
                    node,
                    body,
                    previous_end,
                ) =>
        {
            Some((1, end))
        },
        "integer-literal"
            if node.type_name.as_deref() == Some("i32")
                && node.operation.is_none()
                && node.constant_integer.as_deref() == Some("0")
                && node.literal.as_deref() == Some("0")
                && valid_single_byte_statement_span(
                    node,
                    body,
                    previous_end,
                ) =>
        {
            Some((1, end))
        },
        "cast-expression" => {
            let child = nodes.get(1)?;
            (node.constant_integer.is_none()
                && node.literal.is_none()
                && closed_metadata(child)
                && child.operation.is_none()
                && child.id == expected_id.checked_add(1)?
                && valid_zero_void_cast(node, Some(child)))
            .then_some((2, end))
        },
        _ => None,
    }
}

// Bounded literal outputs are identical, except an exact witnessed zero-first
// pair.
#[expect(
    clippy::too_many_lines,
    reason = "closed bounded C literal-output preorder admission"
)]
fn admit_literal_output_nodes(
    nodes: &[Node],
) -> Result<LiteralOutputNodes<'_>, FrontendJsonError> {
    let [function, body, rest @ ..] = nodes else {
        return Err(FrontendJsonError::Unsupported);
    };
    let (returned, call_nodes) = match rest.split_last() {
        Some((last, preceding)) if last.kind == "return-statement" => {
            (Some(last), preceding)
        },
        _ => (None, rest),
    };
    if call_nodes.is_empty()
        || call_nodes.len()
            > MAX_LITERAL_OUTPUT_CALLS
                .saturating_mul(5 + MAX_OUTPUT_ARGUMENT_WRAPPERS)
                .saturating_add(MAX_INERT_OUTPUT_STATEMENTS.saturating_mul(2))
                .saturating_add(MAX_NESTED_OUTPUT_SCOPES)
        || function.kind != "function-declaration"
        || function.id != 1
        || function.parent != 0
        || function.name.as_deref().is_none_or(str::is_empty)
        || function.type_name.as_deref() != Some("fn()->void")
        || function.definition.as_deref() != Some("definition")
        || function.inline_specified != Some(false)
        || function.linkage.as_deref() != Some("external")
        || function.storage_class.as_deref() != Some("none")
        || function.storage_duration.is_some()
        || function.constant_integer.is_some()
        || function.literal.is_some()
        || function.operation.is_some()
        || function.reference.is_some()
        || body.id != 2
        || body.parent != 1
        || body.kind != "compound-statement"
        || returned.is_some_and(|node| {
            node.id != u32::try_from(nodes.len()).unwrap_or(u32::MAX)
                || node.parent != body.id
                || node.span.begin.byte <= body.span.begin.byte
                || node.span.end.byte >= body.span.end.byte
        })
        || once(body).chain(returned).any(|node| {
            node.name.is_some()
                || node.definition.is_some()
                || node.inline_specified.is_some()
                || node.linkage.is_some()
                || node.storage_class.is_some()
                || node.storage_duration.is_some()
                || node.type_name.is_some()
                || node.reference.is_some()
                || node.operation.is_some()
                || node.constant_integer.is_some()
                || node.literal.is_some()
        })
        || function.span.begin.byte > body.span.begin.byte
        || function.span.end.byte < body.span.end.byte
        || body.span.begin.byte >= body.span.end.byte
        || once(body).chain(returned).any(|node| {
            node.span.begin.line == 0
                || node.span.begin.column == 0
                || node.span.end.line == 0
                || node.span.end.column == 0
                || node.span.begin.byte >= node.span.end.byte
                || (node.span.begin.line == node.span.end.line
                    && node.span.begin.column >= node.span.end.column)
        })
    {
        return Err(FrontendJsonError::Unsupported);
    }
    let mut calls = Vec::new();
    let mut source_bytes = Vec::new();
    let mut recipe = LiteralRecipe::default();
    let mut scopes = vec![OutputScope {
        node: body,
        previous_end: body.span.begin.byte,
        previous_span_has_terminator: false,
    }];
    let mut inert_count = 0usize;
    let mut nested_count = 0usize;
    let mut offset = 0usize;
    while offset < call_nodes.len() {
        let id = u32::try_from(offset)
            .ok()
            .and_then(|value| value.checked_add(3))
            .ok_or(FrontendJsonError::Unsupported)?;
        let remaining = call_nodes
            .get(offset..)
            .ok_or(FrontendJsonError::Unsupported)?;
        let node = remaining.first().ok_or(FrontendJsonError::Unsupported)?;
        // A child of an earlier block cannot re-enter that closed block.
        while scopes
            .last()
            .is_some_and(|scope| scope.node.id != node.parent)
        {
            let _closed = scopes.pop();
        }
        let scope_depth = scopes.len();
        let scope = scopes.last_mut().ok_or(FrontendJsonError::Unsupported)?;
        if node.kind == "compound-statement" {
            let start = &node.span.begin;
            let end = &node.span.end;
            if node.id != id
                || node.name.is_some()
                || node.reference.is_some()
                || node.definition.is_some()
                || node.inline_specified.is_some()
                || node.linkage.is_some()
                || node.storage_class.is_some()
                || node.storage_duration.is_some()
                || node.type_name.is_some()
                || node.operation.is_some()
                || node.constant_integer.is_some()
                || node.literal.is_some()
                || start.byte < scope.previous_end
                || start.byte <= scope.node.span.begin.byte
                || end.byte >= scope.node.span.end.byte
                || start.byte.checked_add(2).is_none_or(|min| end.byte < min)
                || start.line == 0
                || start.column == 0
                || end.line < start.line
                || end.column == 0
                || start.line < scope.node.span.begin.line
                || end.line > scope.node.span.end.line
                || (start.line == end.line
                    && (end.column.checked_sub(start.column)
                        != end.byte.checked_sub(start.byte)))
                || scope_depth >= MAX_COMPOUND_DEPTH
            {
                return Err(FrontendJsonError::Unsupported);
            }
            nested_count = nested_count.saturating_add(1);
            if nested_count > MAX_NESTED_OUTPUT_SCOPES {
                return Err(FrontendJsonError::Unsupported);
            }
            scope.previous_end = end.byte;
            scope.previous_span_has_terminator = true;
            scopes.push(OutputScope {
                node,
                previous_end: start.byte,
                previous_span_has_terminator: false,
            });
            offset = offset.saturating_add(1);
            continue;
        }
        if let Some((consumed, end)) = inert_output_statement(
            remaining,
            scope.node,
            scope.previous_end,
            id,
        ) {
            inert_count = inert_count.saturating_add(1);
            if inert_count > MAX_INERT_OUTPUT_STATEMENTS {
                return Err(FrontendJsonError::Unsupported);
            }
            scope.previous_end = end;
            scope.previous_span_has_terminator = node.kind == "null-statement";
            offset = offset.saturating_add(consumed);
            continue;
        }
        if calls.len() >= MAX_LITERAL_OUTPUT_CALLS {
            return Err(FrontendJsonError::Unsupported);
        }
        let discards_return_value = node.kind == "cast-expression"
            && node.operation.as_deref() == Some("to-void");
        let mut argument_end = offset
            .checked_add(
                3usize.saturating_add(usize::from(discards_return_value)),
            )
            .ok_or(FrontendJsonError::Unsupported)?;
        for _ in 0..MAX_OUTPUT_ARGUMENT_WRAPPERS {
            let Some(argument_node) = call_nodes.get(argument_end) else {
                return Err(FrontendJsonError::Unsupported);
            };
            if !matches!(
                argument_node.kind.as_str(),
                "parenthesized-expression"
                    | "cast-expression"
                    | "unary-expression"
            ) {
                break;
            }
            argument_end = argument_end
                .checked_add(1)
                .ok_or(FrontendJsonError::Unsupported)?;
        }
        let end = argument_end
            .checked_add(1)
            .ok_or(FrontendJsonError::Unsupported)?;
        let group = call_nodes
            .get(offset..end)
            .ok_or(FrontendJsonError::Unsupported)?;
        let byte = admitted_output_byte(
            group,
            scope.node,
            scope.previous_end,
            id,
            scope.previous_span_has_terminator,
        )
        .ok_or(FrontendJsonError::Unsupported)?;
        recipe.push(byte).ok_or(FrontendJsonError::Unsupported)?;
        let call = group
            .get(usize::from(discards_return_value))
            .ok_or(FrontendJsonError::Unsupported)?;
        let literal = group.last().ok_or(FrontendJsonError::Unsupported)?;
        // Attribute signed constants to their complete source sign rather
        // than the positive leaf; parentheses retain checked source spans.
        let argument = group
            .iter()
            .find(|argument_node| argument_node.kind == "unary-expression")
            .unwrap_or(literal);
        scope.previous_end = node.span.end.byte;
        scope.previous_span_has_terminator = false;
        calls.push((call, argument));
        source_bytes.push(byte);
        offset = end;
    }
    let root = scopes.first().ok_or(FrontendJsonError::Unsupported)?;
    let next_begin =
        returned.map_or(body.span.end.byte, |node| node.span.begin.byte);
    if root.previous_end > next_begin
        || (root.previous_end == next_begin
            && (returned.is_none() || !root.previous_span_has_terminator))
    {
        return Err(FrontendJsonError::Unsupported);
    }
    let (byte, mode) = recipe.finish().ok_or(FrontendJsonError::Unsupported)?;
    Ok(LiteralOutputNodes {
        body,
        byte,
        calls,
        function,
        mode,
        returned,
        source_bytes,
    })
}

/// Lower up to 48 source-proven literal `putchar(N)` outputs to canonical IR.
///
/// The guest layout remains separately responsible for proving the executable
/// effect trace; this layer only preserves validated C output semantics.
#[expect(
    clippy::too_many_lines,
    reason = "canonical typed-effect projection and re-admission"
)]
fn canonical_literal_output_typed_ir(
    bytes: &[u8],
) -> Result<LiteralOutputProjection, FrontendJsonError> {
    if bytes.is_empty() || bytes.len() > MAX_FRONTEND_JSON_BYTES {
        return Err(FrontendJsonError::Malformed);
    }
    let input: Artifact = serde_json::from_slice(bytes)
        .map_err(|_error| FrontendJsonError::Malformed)?;
    if input.schema_version != 1
        || input.identity != EXPECTED_ARTIFACT
        || input.profile.abi_id != EXPECTED_ABI
        || input.profile.target_profile != EXPECTED_PROFILE
        || input.clang.version != "22.1.8"
        || input.clang.target != "wasm32-unknown-unknown"
        || input.clang.language != "c23"
        || input.source.id.is_empty()
    {
        return Err(FrontendJsonError::Unsupported);
    }
    let LiteralOutputNodes {
        function,
        body,
        byte,
        mode,
        calls,
        returned,
        source_bytes,
    } = admit_literal_output_nodes(&input.nodes)?;
    let name = function
        .name
        .clone()
        .ok_or(FrontendJsonError::Unsupported)?;
    let void_function = if let Some(return_node) = returned {
        FrontendReturnVoidFunction::new(FrontendReturnVoidFunctionSpec {
            body_span: span(&body.span),
            definition: String::from("definition"),
            function_span: span(&function.span),
            inline_specified: false,
            linkage: String::from("external"),
            name,
            return_span: span(&return_node.span),
            signature: String::from("fn()->void"),
            storage_class: String::from("none"),
        })
    } else {
        FrontendReturnVoidFunction::new_fallthrough(
            FrontendFallthroughVoidFunctionSpec {
                body_span: span(&body.span),
                definition: String::from("definition"),
                function_span: span(&function.span),
                inline_specified: false,
                linkage: String::from("external"),
                name,
                signature: String::from("fn()->void"),
                storage_class: String::from("none"),
            },
        )
    };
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
    // Source admission already proved each argument's complete Clang subtree.
    // Preserve one SSA constant per changed output while reusing the first
    // definition for repeated identical literals. The independent target
    // verifier, not an output-count-specific SSA builder, admits guest code.
    if source_bytes.len() != calls.len() {
        return Err(FrontendJsonError::Unsupported);
    }
    let mut instructions = Vec::with_capacity(calls.len().saturating_mul(2));
    let mut last_value_id = 0u32;
    for (index, ((call, argument), current_byte)) in
        calls.into_iter().zip(source_bytes).enumerate()
    {
        // Multiple repeated first-byte calls reuse the first SSA value;
        // every distinct call thereafter receives the next contiguous ID.
        let value_id = if current_byte == byte {
            0
        } else {
            last_value_id = last_value_id
                .checked_add(1)
                .ok_or(FrontendJsonError::Unsupported)?;
            last_value_id
        };
        if index == 0 || value_id != 0 {
            instructions.push(LocatedInstruction::new(
                Instruction::ConstantInteger {
                    constant: IntegerConstant::new(8, vec![current_byte]),
                    result: ValueId::new(value_id),
                    type_id: TypeId::new(0),
                },
                typed_span(&argument.span),
            ));
        }
        instructions.push(LocatedInstruction::new(
            Instruction::ByteOutput {
                value: ValueId::new(value_id),
            },
            typed_span(&call.span),
        ));
    }
    let compiled_function = Function::new(FunctionSpec {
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
        functions: vec![compiled_function],
        globals: base.globals().to_vec(),
        proof_obligations: base.proof_obligations().to_vec(),
        source_id: String::from(base.source_id()),
        source_sha256: *base.source_sha256(),
        target_profile: String::from(base.target_profile()),
        types: base.types().to_vec(),
    });
    let encoded = canonical_bytes(&module)
        .map_err(|_error| FrontendJsonError::InvalidTypedIr)?;
    if canonical_module(&encoded)
        .map_err(|_error| FrontendJsonError::InvalidTypedIr)?
        != module
    {
        return Err(FrontendJsonError::InvalidTypedIr);
    }
    Ok((encoded, mode))
}

/// Project the two supported C families without dropping observable output.
///
/// # Errors
///
/// Refuses unsupported Clang shapes, metadata drift and invalid typed IR.
pub fn canonical_guest_typed_ir(
    bytes: &[u8],
) -> Result<CanonicalGuestProjection, FrontendJsonError> {
    canonical_guest_typed_ir_with_source(bytes, None)
}

// Authenticate original source before attempting any generic projection.
// Two narrowly source-locked C23 EOF families precede scalar token matching.
fn source_preflight(
    bytes: &[u8],
    witness: &[u8],
) -> Result<Option<CanonicalGuestProjection>, FrontendJsonError> {
    let artifact: Artifact = serde_json::from_slice(bytes)
        .map_err(|_error| FrontendJsonError::Malformed)?;
    if source_digest(&artifact.source.sha256)? != source_sha256::sha256(witness)
    {
        return Err(FrontendJsonError::Unsupported);
    }
    // `EOF` is Clang's signed -1, not a source-spelled u64 literal.
    // The full source-locked dynamic checksum authenticates that macro's
    // unary ancestry before the generic scalar token gate runs.
    if let Ok(wire) =
        source_dynamic_eof_checksum::canonical_dynamic_eof_checksum(
            bytes, witness,
        )
    {
        return Ok(Some((wire, FrontendGuestMode::DynamicEofChecksum)));
    }
    if let Ok(projection) =
        source_two_read_eof_branch::canonical_two_read_eof_branch(
            bytes, witness,
        )
    {
        return Ok(Some(projection));
    }
    if !source_provenance::source_tokens_match(&artifact, witness) {
        return Err(FrontendJsonError::Unsupported);
    }
    Ok(
        signed_input_literal::canonical_signed_second_echo(bytes, witness)
            .or_else(|_error| {
                nested_byte_echo::canonical_signed_single_echo(bytes, witness)
            })
            .or_else(|_error| {
                nested_byte_echo::canonical_signed_double_echo(
                    &artifact, witness,
                )
            })
            .or_else(|_error| {
                source_byte_echo::canonical_signed_local_echo(
                    &artifact, witness,
                )
            })
            .ok(),
    )
}

/// Admit source-checked byte casts only when the caller supplies the original
/// C bytes; other existing JSON-only projection families remain unchanged.
///
/// # Errors
///
/// Rejects unsupported normalized source, cast spelling and invalid typed IR.
pub fn canonical_guest_typed_ir_with_source(
    bytes: &[u8],
    source: Option<&[u8]>,
) -> Result<CanonicalGuestProjection, FrontendJsonError> {
    if let Some(witness) = source
        && let Some(projection) = source_preflight(bytes, witness)?
    {
        return Ok(projection);
    }
    if source_byte_echo::refuses_unchecked_signed_eof(bytes, source) {
        return Err(FrontendJsonError::Unsupported);
    }
    if let Some(witness) = source {
        if let Ok(projection) =
            signed_input_literal::canonical_signed_input_literal(bytes, witness)
        {
            return Ok(projection);
        }
        if let Ok(projection) =
            source_mutable_input_literal::canonical_mutable_input_literal(
                bytes, witness,
            )
        {
            return Ok(projection);
        }
        if let Ok(projection) =
            source_signed_guarded_output::canonical_signed_guarded_output(
                bytes, witness,
            )
        {
            return Ok(projection);
        }
    }
    // An effect-free explicit return also fits the byte-echo front end's
    // terminal statement grammar, but its typed trace has no byte effects.
    // Give the stricter complete void proof ownership of that mode first.
    if let Ok(wire) = canonical_void_typed_ir(bytes) {
        return Ok((wire, FrontendGuestMode::EmptyVoid));
    }
    if let Ok(projection) =
        source_byte_echo::canonical_source_byte_echo(bytes, source)
    {
        return Ok(projection);
    }
    if let Ok(projection) = nested_byte_echo::canonical_nested_byte_echo(bytes)
    {
        return Ok(projection);
    }
    if let Ok(projection) =
        local_initialized_output::canonical_local_initialized_output(bytes)
    {
        return Ok(projection);
    }
    if let Ok(projection) = local_constant_flow::canonical_multi_local_output(
        bytes,
        source.is_some(),
    ) {
        return Ok(projection);
    }
    canonical_literal_output_typed_ir(bytes)
}
