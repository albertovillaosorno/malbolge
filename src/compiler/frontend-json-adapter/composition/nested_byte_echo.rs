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
//   - Exact nested source-C putchar return-value forwarding to guest I/O.
// - Must-Not:
//   - Assume EOF, failed putchar success, or guest-side C storage.
// - Allows:
//   - Inputs: source-checked pinned Clang nested call expression ancestry.
//   - Outputs: successful-byte guest input and repeated real guest output.
//   - Side effects: none.
// - Split-When:
//   - General call/return guest dataflow owns these semantics.
// - Merge-When:
//   - Source byte echo also verifies nested call-return identities.
// - Summary:
//   - Preserve inner-to-outer putchar evaluation and return semantics.

//! Admit complete C call chains only when every byte read/write succeeds.

use super::typed::{
    BasicBlock, BasicBlockSpec, FrontendArtifact, FrontendArtifactSpec,
    FrontendFallthroughVoidFunctionSpec, FrontendReturnVoidFunction, Function,
    FunctionSpec, Instruction, LocatedInstruction, Module, ModuleSpec, TypeId,
    ValueId,
};
use super::{
    Artifact, CanonicalGuestProjection, FrontendGuestMode, FrontendJsonError,
    Node, canonical_bytes, canonical_module, lower_frontend_artifact,
    source_digest, span, typed_span,
};

const MAX_READS: usize = 128;
const MAX_OUTPUTS: usize = 256;
const MAX_DEPTH: usize = 16;

type NestedCall<'node> = (usize, &'node Node, Vec<&'node Node>);

struct NestedChain<'node> {
    input: &'node [Node; 3],
    output: Vec<&'node [Node; 3]>,
}

const fn clean(node: &Node) -> bool {
    node.name.is_none()
        && node.definition.is_none()
        && node.inline_specified.is_none()
        && node.linkage.is_none()
        && node.storage_class.is_none()
        && node.storage_duration.is_none()
        && node.constant_integer.is_none()
        && node.literal.is_none()
}

fn source_word(
    node: &Node,
    (start, end, line, col): (u32, u32, u32, u32),
) -> bool {
    node.span.begin.byte == start
        && node.span.end.byte == end
        && node.span.begin.line == line
        && node.span.end.line == line
        && node.span.begin.column == col
        && node.span.end.column
            == col.checked_add(end.saturating_sub(start)).unwrap_or(0)
}

fn envelope(artifact: &Artifact, function: &Node, body: &Node) -> bool {
    artifact.schema_version == 1
        && artifact.identity == super::EXPECTED_ARTIFACT
        && artifact.profile.abi_id == super::EXPECTED_ABI
        && artifact.profile.target_profile == super::EXPECTED_PROFILE
        && artifact.clang.version == "22.1.8"
        && artifact.clang.target == "wasm32-unknown-unknown"
        && artifact.clang.language == "c23"
        && !artifact.source.id.is_empty()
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
        && body.parent == function.id
        && body.kind == "compound-statement"
        && body.type_name.is_none()
        && body.operation.is_none()
        && body.reference.is_none()
        && clean(body)
        && function.span.begin.byte < body.span.begin.byte
        && function.span.end == body.span.end
        && body.span.begin.line > 0
        && body.span.begin.column > 0
        && body.span.begin.byte < body.span.end.byte
}

fn triple_matches(
    [call, cast, callee]: &[Node; 3],
    (id, parent): (u32, u32),
    input: bool,
) -> Option<()> {
    use super::signed_input_literal::node_is;
    let (reference, pointer, signature) = if input {
        ("external:getchar", "ptr(fn()->i32)", "fn()->i32")
    } else {
        ("external:putchar", "ptr(fn(i32)->i32)", "fn(i32)->i32")
    };
    let cast_id = id.checked_add(1)?;
    let callee_id = id.checked_add(2)?;
    (node_is(
        call,
        id,
        parent,
        "call-expression",
        Some("i32"),
        Some(reference),
        None,
    ) && node_is(
        cast,
        cast_id,
        id,
        "cast-expression",
        Some(pointer),
        None,
        Some("function-to-pointer"),
    ) && node_is(
        callee,
        callee_id,
        cast_id,
        "declaration-reference-expression",
        Some(signature),
        Some(reference),
        None,
    ))
    .then_some(())
}

fn collect_chain(
    rest: &[Node],
    mut id: u32,
    mut parent: u32,
) -> Option<NestedChain<'_>> {
    let (groups, _) = rest.as_chunks::<3>();
    let mut output = Vec::new();
    for group in groups {
        let [call, ..] = group;
        let input = call.reference.as_deref() == Some("external:getchar");
        triple_matches(group, (id, parent), input)?;
        if input {
            return (!output.is_empty())
                .then_some(NestedChain { input: group, output });
        }
        if output.len() >= MAX_DEPTH {
            return None;
        }
        output.push(group);
        parent = id;
        id = id.checked_add(3)?;
    }
    None
}

fn triple_positions(
    [call, cast, callee]: &[Node; 3],
    (start, end, line, col): (u32, u32, u32, u32),
) -> Option<()> {
    let token_end = start.checked_add(7)?;
    (source_word(call, (start, end, line, col))
        && source_word(cast, (start, token_end, line, col))
        && source_word(callee, (start, token_end, line, col)))
    .then_some(())
}

fn chain_positions(
    chain: &NestedChain<'_>,
    body: &Node,
    (start, line, col): (u32, u32, u32),
) -> Option<()> {
    let depth = u32::try_from(chain.output.len()).ok()?;
    let input_offset = depth.checked_mul(8)?;
    let input_start = start.checked_add(input_offset)?;
    let input_end = input_start.checked_add(9)?;
    let total_end = input_end.checked_add(depth)?;
    if total_end >= body.span.end.byte {
        return None;
    }
    for (index, group) in chain.output.iter().enumerate() {
        let ordinal = u32::try_from(index).ok()?;
        let offset = ordinal.checked_mul(8)?;
        triple_positions(
            group,
            (
                start.checked_add(offset)?,
                total_end.checked_sub(ordinal)?,
                line,
                col.checked_add(offset)?,
            ),
        )?;
    }
    triple_positions(
        chain.input,
        (input_start, input_end, line, col.checked_add(input_offset)?),
    )
}

// One C expression: putchar(putchar(...putchar(getchar())...)).
// The nested output calls return the successful byte in reverse preorder.
#[expect(
    clippy::redundant_pub_crate,
    reason = "shared nested-call proof remains internal to the frontend"
)]
pub(super) fn nested_call<'node>(
    rest: &'node [Node],
    body: &Node,
    previous: u32,
    expected_id: u32,
) -> Option<NestedCall<'node>> {
    nested_call_in_parent(rest, body, previous, expected_id, body.id)
}

// Also prove a comma operand whose parent is a verified binary-expression.
// Each call triple must retain its exact preorder ordinal and parent links.
#[expect(
    clippy::redundant_pub_crate,
    reason = "shared nested-call proof remains internal to the frontend"
)]
#[expect(
    clippy::too_many_arguments,
    reason = "independent source and preorder bounds are explicit"
)]
pub(super) fn nested_call_in_parent<'node>(
    rest: &'node [Node],
    body: &Node,
    previous: u32,
    expected_id: u32,
    first_parent: u32,
) -> Option<NestedCall<'node>> {
    let outer = rest.first()?;
    let start = outer.span.begin.byte;
    let line = outer.span.begin.line;
    let col = outer.span.begin.column;
    if outer.id != expected_id
        || outer.parent != first_parent
        || start <= previous
        || start <= body.span.begin.byte
        || line <= body.span.begin.line
        || col == 0
    {
        return None;
    }
    let chain = collect_chain(rest, expected_id, first_parent)?;
    chain_positions(&chain, body, (start, line, col))?;
    let width = chain.output.len().checked_add(1)?.checked_mul(3)?;
    let [input, ..] = chain.input;
    let calls = chain.output.into_iter().map(|[call, ..]| call).collect();
    Some((width, input, calls))
}

fn nested_instructions(
    body: &Node,
    mut remaining: &[Node],
) -> Option<Vec<LocatedInstruction>> {
    let mut previous = body.span.begin.byte;
    let mut next_id = 3u32;
    let mut read_count = 0usize;
    let mut output_count = 0usize;
    let mut nested = false;
    let mut instructions = Vec::new();
    while !remaining.is_empty() {
        if read_count >= MAX_READS || output_count >= MAX_OUTPUTS {
            return None;
        }
        let (width, input, calls) =
            nested_call(remaining, body, previous, next_id)?;
        output_count = output_count.checked_add(calls.len())?;
        if output_count > MAX_OUTPUTS {
            return None;
        }
        nested |= calls.len() > 1;
        let id = ValueId::new(u32::try_from(read_count).ok()?);
        instructions.push(LocatedInstruction::new(
            Instruction::ByteInput {
                result: id,
                type_id: TypeId::new(0),
            },
            typed_span(&input.span),
        ));
        for call in calls.iter().rev() {
            instructions.push(LocatedInstruction::new(
                Instruction::ByteOutput { value: id },
                typed_span(&call.span),
            ));
        }
        previous = calls.first()?.span.end.byte;
        next_id = next_id.checked_add(u32::try_from(width).ok()?)?;
        remaining = remaining.get(width..)?;
        read_count = read_count.checked_add(1)?;
    }
    (nested && previous < body.span.end.byte).then_some(instructions)
}

fn nested_base(
    artifact: &Artifact,
    function: &Node,
    body: &Node,
) -> Result<Module, FrontendJsonError> {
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
    let frontend = FrontendArtifact::new_void(
        FrontendArtifactSpec {
            abi_id: artifact.profile.abi_id.clone(),
            artifact_id: artifact.identity.clone(),
            clang_target: artifact.clang.target.clone(),
            clang_version: artifact.clang.version.clone(),
            functions: Vec::new(),
            language: artifact.clang.language.clone(),
            schema_version: artifact.schema_version,
            source_id: artifact.source.id.clone(),
            source_sha256: source_digest(&artifact.source.sha256)?,
            target_profile: artifact.profile.target_profile.clone(),
        },
        void_function,
    );
    lower_frontend_artifact(&frontend)
        .map_err(|_error| FrontendJsonError::InvalidTypedIr)
}

fn nested_projection(
    base: &Module,
    instructions: Vec<LocatedInstruction>,
) -> Result<CanonicalGuestProjection, FrontendJsonError> {
    let original = base
        .functions()
        .first()
        .ok_or(FrontendJsonError::InvalidTypedIr)?;
    let block = original
        .blocks()
        .first()
        .ok_or(FrontendJsonError::InvalidTypedIr)?;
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
        types: base.types().to_vec(),
    });
    let wire = canonical_bytes(&module)
        .map_err(|_error| FrontendJsonError::InvalidTypedIr)?;
    if canonical_module(&wire)
        .map_err(|_error| FrontendJsonError::InvalidTypedIr)?
        != module
    {
        return Err(FrontendJsonError::InvalidTypedIr);
    }
    Ok((wire, FrontendGuestMode::LatestRead))
}

/// Prove complete nested successful-byte expression calls to canonical MCTI.
///
/// # Errors
/// Refuses any other C effect, stale Clang location, invalid source ancestry,
/// profile drift or typed IR which cannot be independently re-admitted.
#[expect(
    clippy::redundant_pub_crate,
    reason = "closed source dispatch remains internal to the frontend"
)]
pub(super) fn canonical_nested_byte_echo(
    bytes: &[u8],
) -> Result<CanonicalGuestProjection, FrontendJsonError> {
    if bytes.is_empty() || bytes.len() > super::MAX_FRONTEND_JSON_BYTES {
        return Err(FrontendJsonError::Malformed);
    }
    let artifact: Artifact = serde_json::from_slice(bytes)
        .map_err(|_error| FrontendJsonError::Malformed)?;
    let [function, body, rest @ ..] = artifact.nodes.as_slice() else {
        return Err(FrontendJsonError::Unsupported);
    };
    if !envelope(&artifact, function, body) || rest.is_empty() {
        return Err(FrontendJsonError::Unsupported);
    }
    let instructions = nested_instructions(body, rest)
        .ok_or(FrontendJsonError::Unsupported)?;
    let base = nested_base(&artifact, function, body)?;
    nested_projection(&base, instructions)
}

#[cfg(test)]
mod tests {
    use super::{Node, nested_call};

    type NodeKind<'text> = (
        &'text str,
        Option<&'text str>,
        Option<&'text str>,
        Option<&'text str>,
    );
    type ProofNodes = (Node, Vec<Node>);

    // The pinned Clang 22.1.8 preorder for the expression
    // putchar(putchar(getchar())) on its own source line.
    fn node(
        (id, parent): (u32, u32),
        (kind, type_name, reference, operation): NodeKind<'_>,
        (begin, end, line, column): (u32, u32, u32, u32),
    ) -> Option<Node> {
        let end_column = column.checked_add(end.checked_sub(begin)?)?;
        serde_json::from_value(serde_json::json!({
            "id": id, "parent": parent, "kind": kind, "type": type_name,
            "reference": reference, "operation": operation,
            "span": {
                "begin": {"byte": begin, "line": line, "column": column},
                "end": {"byte": end, "line": line, "column": end_column}
            }
        }))
        .ok()
    }

    fn proof_nodes() -> Option<ProofNodes> {
        let body = node(
            (2, 1),
            ("compound-statement", None, None, None),
            (35, 71, 2, 17),
        )?;
        let mut nodes = Vec::new();
        for (id, parent, start, end, col, input) in [
            (3u32, 2u32, 41u32, 68u32, 5u32, false),
            (6, 3, 49, 67, 13, false),
            (9, 6, 57, 66, 21, true),
        ] {
            let (reference, ty, pointer) = if input {
                ("external:getchar", "fn()->i32", "ptr(fn()->i32)")
            } else {
                ("external:putchar", "fn(i32)->i32", "ptr(fn(i32)->i32)")
            };
            let decay = id.checked_add(1)?;
            let callee = id.checked_add(2)?;
            let token_end = start.checked_add(7)?;
            nodes.push(node(
                (id, parent),
                ("call-expression", Some("i32"), Some(reference), None),
                (start, end, 3, col),
            )?);
            nodes.push(node(
                (decay, id),
                (
                    "cast-expression",
                    Some(pointer),
                    None,
                    Some("function-to-pointer"),
                ),
                (start, token_end, 3, col),
            )?);
            nodes.push(node(
                (callee, decay),
                (
                    "declaration-reference-expression",
                    Some(ty),
                    Some(reference),
                    None,
                ),
                (start, token_end, 3, col),
            )?);
        }
        Some((body, nodes))
    }

    #[test]
    fn nested_inner_call_must_keep_pinned_preorder_ordinals()
    -> Result<(), &'static str> {
        let (body, mut nodes) = proof_nodes().ok_or("fixture")?;
        let (width, read, writes) =
            nested_call(&nodes, &body, 35, 3).ok_or("genuine shape")?;
        if width != 9
            || read.id != 9
            || writes.iter().map(|node| node.id).collect::<Vec<_>>() != [3, 6]
        {
            return Err("genuine shape receipt");
        }
        // Preserve all local parent links and source coordinates, but
        // replace the middle call triple's Clang ordinals.
        for node in &mut nodes {
            let forge = |id| match id {
                6 => 106,
                7 => 107,
                8 => 108,
                _ => id,
            };
            node.id = forge(node.id);
            node.parent = forge(node.parent);
        }
        if nested_call(&nodes, &body, 35, 3).is_some() {
            return Err("nonordinal middle call admitted");
        }
        Ok(())
    }
}
