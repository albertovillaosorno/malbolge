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
//   - Clang- and source-bound one discarded signed input then literal output.
// - Must-Not:
//   - Substitute byte-only EOF, skip an input, or interpret unproved source.
// - Allows:
//   - Inputs: pinned C23 AST, SHA-256 matched C source and exact nine nodes.
//   - Outputs: canonical MCTI Getchar(i32), constant(u8), output, void return.
//   - Side effects: none.
// - Split-When:
//   - General mixed effect SSA lowering replaces this closed source grammar.
// - Merge-When:
//   - General mutable EOF checksum compiles with authentic runtime semantics.
// - Summary:
//   - Source-checked input side effect precedes independent byte publication.

//! Closed mixed-effect C source proof; no host input or output interpretation.

use super::typed::{
    BasicBlock, BasicBlockSpec, CastOp, FrontendArtifact, FrontendArtifactSpec,
    FrontendFallthroughVoidFunctionSpec, FrontendReturnVoidFunction, Function,
    FunctionSpec, Instruction, IntegerConstant, LocatedInstruction, Module,
    ModuleSpec, TypeDef, TypeEntry, TypeId, ValueId,
};
use super::{
    Artifact, CanonicalGuestProjection, FrontendGuestMode, FrontendJsonError,
    Node, canonical_bytes, canonical_module, lower_frontend_artifact,
    source_digest, typed_span,
};

#[derive(Clone, Copy)]
enum CallKind {
    Getchar,
    Putchar,
}

struct DiscardedReads<'node> {
    calls: Vec<&'node Node>,
    next_id: u32,
    preceding_end: u32,
}

// Exact source effect order and immutable read identity, before typed SSA.
#[derive(Clone, Copy)]
#[expect(
    clippy::redundant_pub_crate,
    reason = "proof effects are private to the adapter"
)]
pub(super) enum SavedSignedLocalEffect<'node> {
    Discard(&'node Node),
    Output(u8, &'node Node),
    Read(&'node Node),
}

type SignedEchoCluster<'node> = (&'node Node, Vec<&'node Node>);

type SignedSingleReadSchedule<'node> =
    (&'node [&'node Node], &'node Node, &'node [&'node Node]);

// Authenticate every normalized subtree and source slice. A matching token
// and AST parent alone do not authorize any unrecognized sibling effect.
#[expect(
    clippy::redundant_pub_crate,
    reason = "shared proof helper remains internal to the frontend"
)]
#[expect(
    clippy::too_many_arguments,
    reason = "each argument independently binds one normalized AST field"
)]
pub(super) fn node_is(
    node: &Node,
    id: u32,
    parent: u32,
    kind: &str,
    type_name: Option<&str>,
    reference: Option<&str>,
    operation: Option<&str>,
) -> bool {
    node.id == id
        && node.parent == parent
        && node.kind == kind
        && node.type_name.as_deref() == type_name
        && node.reference.as_deref() == reference
        && node.operation.as_deref() == operation
        && node.span.begin.byte < node.span.end.byte
        && node.span.begin.line > 0
        && node.span.begin.column > 0
        && node.span.begin.line == node.span.end.line
        && node.span.end.column.checked_sub(node.span.begin.column)
            == node.span.end.byte.checked_sub(node.span.begin.byte)
        && node.name.is_none()
        && node.definition.is_none()
        && node.inline_specified.is_none()
        && node.linkage.is_none()
        && node.storage_class.is_none()
        && node.storage_duration.is_none()
        && (kind == "integer-literal"
            || (node.constant_integer.is_none() && node.literal.is_none()))
}

#[expect(
    clippy::redundant_pub_crate,
    reason = "shared proof helper remains internal to the frontend"
)]
pub(super) fn source_slice<'source>(
    source: &'source [u8],
    node: &Node,
) -> Option<&'source [u8]> {
    let start = usize::try_from(node.span.begin.byte).ok()?;
    let end = usize::try_from(node.span.end.byte).ok()?;
    source.get(start..end)
}

fn signed_base(
    input: &Artifact,
    function: &Node,
    body: &Node,
) -> Result<Module, FrontendJsonError> {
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
                body_span: super::span(&body.span),
                definition: String::from("definition"),
                function_span: super::span(&function.span),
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

fn signed_projection(
    input: &Artifact,
    (function, body): (&Node, &Node),
    instructions: Vec<LocatedInstruction>,
    mode: FrontendGuestMode,
) -> Result<CanonicalGuestProjection, FrontendJsonError> {
    let base = signed_base(input, function, body)?;
    let original = base
        .functions()
        .first()
        .ok_or(FrontendJsonError::InvalidTypedIr)?;
    let block = original
        .blocks()
        .first()
        .ok_or(FrontendJsonError::InvalidTypedIr)?;
    let mut types = base.types().to_vec();
    let [first, _] = types.as_mut_slice() else {
        return Err(FrontendJsonError::InvalidTypedIr);
    };
    if first.id() != TypeId::new(0) {
        return Err(FrontendJsonError::InvalidTypedIr);
    }
    *first = TypeEntry::new(TypeId::new(0), TypeDef::I32);
    types.push(TypeEntry::new(TypeId::new(2), TypeDef::U8));
    let lowered = Function::new(FunctionSpec {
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
        functions: vec![lowered],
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
    Ok((wire, mode))
}

const fn read_instruction(read: &Node, result: u32) -> LocatedInstruction {
    LocatedInstruction::new(
        Instruction::Getchar {
            result: ValueId::new(result),
            type_id: TypeId::new(0),
        },
        typed_span(&read.span),
    )
}

/// Lower one source-proven signed read, outputs and discarded reads in order.
#[expect(
    clippy::redundant_pub_crate,
    reason = "closed source proof entry"
)]
pub(super) fn emit_signed_single_echo(
    input: &Artifact,
    (function, body): (&Node, &Node),
    (leading, read, trailing): SignedSingleReadSchedule<'_>,
    outputs: &[&Node],
) -> Result<CanonicalGuestProjection, FrontendJsonError> {
    let invalid = FrontendJsonError::InvalidTypedIr;
    let read_id = u32::try_from(leading.len()).map_err(|_error| invalid)?;
    let byte_id = read_id.checked_add(1).ok_or(invalid)?;
    let mut instructions = Vec::new();
    for (ordinal, call) in leading.iter().enumerate() {
        let id = u32::try_from(ordinal).map_err(|_error| invalid)?;
        instructions.push(read_instruction(call, id));
    }
    instructions.push(read_instruction(read, read_id));
    instructions.push(LocatedInstruction::new(
        Instruction::Cast {
            operation: CastOp::Truncate,
            result: ValueId::new(byte_id),
            type_id: TypeId::new(2),
            value: ValueId::new(read_id),
        },
        typed_span(&read.span),
    ));
    for call in outputs {
        instructions.push(LocatedInstruction::new(
            Instruction::ByteOutput {
                value: ValueId::new(byte_id),
            },
            typed_span(&call.span),
        ));
    }
    for (ordinal, call) in trailing.iter().enumerate() {
        let id = u32::try_from(ordinal)
            .ok()
            .and_then(|index| byte_id.checked_add(1)?.checked_add(index))
            .ok_or(invalid)?;
        instructions.push(read_instruction(call, id));
    }
    signed_projection(
        input,
        (function, body),
        instructions,
        FrontendGuestMode::SignedSingleEcho,
    )
}

fn append_signed_discards(
    instructions: &mut Vec<LocatedInstruction>,
    discards: &[&Node],
    next_id: &mut u32,
) -> Result<(), FrontendJsonError> {
    for read in discards {
        instructions.push(read_instruction(read, *next_id));
        *next_id = next_id
            .checked_add(1)
            .ok_or(FrontendJsonError::InvalidTypedIr)?;
    }
    Ok(())
}

/// Lower two signed read/conversion/output chains with ordered dead reads.
#[expect(
    clippy::redundant_pub_crate,
    reason = "closed source proof entry"
)]
pub(super) fn emit_signed_double_echo(
    input: &Artifact,
    (function, body): (&Node, &Node),
    chains: [SignedEchoCluster<'_>; 2],
    discards: [&[&Node]; 3],
) -> Result<CanonicalGuestProjection, FrontendJsonError> {
    emit_signed_echo_clusters(
        input,
        (function, body),
        Vec::from(chains),
        &discards,
    )
}

/// Lower independently converted signed read/output clusters.
#[expect(
    clippy::redundant_pub_crate,
    reason = "closed source proof entry"
)]
pub(super) fn emit_signed_echo_clusters(
    input: &Artifact,
    (function, body): (&Node, &Node),
    chains: Vec<SignedEchoCluster<'_>>,
    discards: &[&[&Node]],
) -> Result<CanonicalGuestProjection, FrontendJsonError> {
    let invalid = FrontendJsonError::InvalidTypedIr;
    let count = chains.len();
    let (trailing, preceding) = discards.split_last().ok_or(invalid)?;
    if !(2..=8).contains(&count) || preceding.len() != count {
        return Err(invalid);
    }
    let mut instructions = Vec::new();
    let mut next_id = 0u32;
    for ((read, outputs), skipped) in chains.into_iter().zip(preceding) {
        append_signed_discards(&mut instructions, skipped, &mut next_id)?;
        let read_id = next_id;
        let byte_id = read_id.checked_add(1).ok_or(invalid)?;
        next_id = byte_id.checked_add(1).ok_or(invalid)?;
        instructions.push(read_instruction(read, read_id));
        instructions.push(LocatedInstruction::new(
            Instruction::Cast {
                operation: CastOp::Truncate,
                result: ValueId::new(byte_id),
                type_id: TypeId::new(2),
                value: ValueId::new(read_id),
            },
            typed_span(&read.span),
        ));
        for output in outputs {
            instructions.push(LocatedInstruction::new(
                Instruction::ByteOutput {
                    value: ValueId::new(byte_id),
                },
                typed_span(&output.span),
            ));
        }
    }
    append_signed_discards(&mut instructions, trailing, &mut next_id)?;
    let mode = if count == 2 {
        FrontendGuestMode::SignedDoubleEcho
    } else {
        FrontendGuestMode::SignedClusterEcho
    };
    signed_projection(input, (function, body), instructions, mode)
}

/// Lower chronological retained signed reads and their ordered outputs.
#[expect(
    clippy::redundant_pub_crate,
    reason = "closed source proof entry"
)]
pub(super) fn emit_saved_signed_echo(
    input: &Artifact,
    function_body: (&Node, &Node),
    effects: &[SavedSignedLocalEffect<'_>],
) -> Result<CanonicalGuestProjection, FrontendJsonError> {
    let mut instructions = Vec::new();
    let mut next_id = 0u32;
    let mut saved = Vec::new();
    for &effect in effects {
        match effect {
            SavedSignedLocalEffect::Discard(read) => {
                instructions.push(read_instruction(read, next_id));
                next_id = next_id.saturating_add(1);
            },
            SavedSignedLocalEffect::Read(read) => {
                let id = next_id;
                let byte = id.saturating_add(1);
                instructions.push(read_instruction(read, id));
                instructions.push(LocatedInstruction::new(
                    Instruction::Cast {
                        operation: CastOp::Truncate,
                        result: ValueId::new(byte),
                        type_id: TypeId::new(2),
                        value: ValueId::new(id),
                    },
                    typed_span(&read.span),
                ));
                saved.push(ValueId::new(byte));
                next_id = next_id.saturating_add(2);
            },
            SavedSignedLocalEffect::Output(index, output) => {
                let value = *saved
                    .get(usize::from(index))
                    .ok_or(FrontendJsonError::InvalidTypedIr)?;
                instructions.push(LocatedInstruction::new(
                    Instruction::ByteOutput { value },
                    typed_span(&output.span),
                ));
            },
        }
    }
    signed_projection(
        input,
        function_body,
        instructions,
        FrontendGuestMode::SignedSavedEcho,
    )
}

/// Construct the same re-admitted signed read/independent output trace
/// from separate complete source/Clang proofs.
#[expect(
    clippy::redundant_pub_crate,
    reason = "shared typed projection remains internal to the frontend"
)]
#[expect(
    clippy::too_many_arguments,
    reason = "callers specify independent source nodes and proven byte"
)]
pub(super) fn emit_signed_input_literal(
    input: &Artifact,
    function: &Node,
    body: &Node,
    read_calls: &[&Node],
    literal: &Node,
    write: &Node,
    byte: u8,
) -> Result<CanonicalGuestProjection, FrontendJsonError> {
    let mut instructions = Vec::new();
    for (index, read) in read_calls.iter().enumerate() {
        let id = u32::try_from(index)
            .map_err(|_error| FrontendJsonError::Unsupported)?;
        instructions.push(read_instruction(read, id));
    }
    let literal_id = ValueId::new(
        u32::try_from(read_calls.len())
            .map_err(|_error| FrontendJsonError::Unsupported)?,
    );
    instructions.push(LocatedInstruction::new(
        Instruction::ConstantInteger {
            constant: IntegerConstant::new(8, vec![byte]),
            result: literal_id,
            type_id: TypeId::new(2),
        },
        typed_span(&literal.span),
    ));
    instructions.push(LocatedInstruction::new(
        Instruction::ByteOutput { value: literal_id },
        typed_span(&write.span),
    ));
    signed_projection(
        input,
        (function, body),
        instructions,
        FrontendGuestMode::DiscardedInputLiteral,
    )
}

fn emit_signed_second_echo(
    input: &Artifact,
    function_body: (&Node, &Node),
    (first, second): (&Node, &Node),
    write: &Node,
) -> Result<CanonicalGuestProjection, FrontendJsonError> {
    let instructions = vec![
        read_instruction(first, 0),
        read_instruction(second, 1),
        LocatedInstruction::new(
            Instruction::Cast {
                operation: CastOp::Truncate,
                result: ValueId::new(2),
                type_id: TypeId::new(2),
                value: ValueId::new(1),
            },
            typed_span(&second.span),
        ),
        LocatedInstruction::new(
            Instruction::ByteOutput { value: ValueId::new(2) },
            typed_span(&write.span),
        ),
    ];
    signed_projection(
        input,
        function_body,
        instructions,
        FrontendGuestMode::SignedSecondEcho,
    )
}

fn source_artifact(bytes: &[u8]) -> Result<Artifact, FrontendJsonError> {
    if bytes.len() > super::MAX_FRONTEND_JSON_BYTES {
        return Err(FrontendJsonError::Malformed);
    }
    let input: Artifact = serde_json::from_slice(bytes)
        .map_err(|_error| FrontendJsonError::Malformed)?;
    if input.schema_version != 1
        || input.identity != super::EXPECTED_ARTIFACT
        || input.profile.abi_id != super::EXPECTED_ABI
        || input.profile.target_profile != super::EXPECTED_PROFILE
        || input.clang.version != "22.1.8"
        || input.clang.target != "wasm32-unknown-unknown"
        || input.clang.language != "c23"
        || input.source.id.is_empty()
    {
        return Err(FrontendJsonError::Unsupported);
    }
    Ok(input)
}

fn function_matches(function: &Node, body: &Node) -> bool {
    function.id == 1
        && function.parent == 0
        && function.kind == "function-declaration"
        && function.name.as_deref() == Some("emit")
        && function.type_name.as_deref() == Some("fn()->void")
        && function.definition.as_deref() == Some("definition")
        && function.inline_specified == Some(false)
        && function.linkage.as_deref() == Some("external")
        && function.storage_class.as_deref() == Some("none")
        && function.storage_duration.is_none()
        && function.reference.is_none()
        && function.operation.is_none()
        && function.constant_integer.is_none()
        && function.literal.is_none()
        && node_is(body, 2, 1, "compound-statement", None, None, None)
        && body.span.end == function.span.end
        && function.span.begin.byte < body.span.begin.byte
}

fn call_matches(
    source: &[u8],
    [call, decay, callee]: [&Node; 3],
    (id, parent): (u32, u32),
    kind: CallKind,
) -> bool {
    let Some(decay_id) = id.checked_add(1) else {
        return false;
    };
    let Some(callee_id) = id.checked_add(2) else {
        return false;
    };
    let (reference, pointer_type, function_type, spelling): (_, _, _, &[u8]) =
        match kind {
            CallKind::Getchar => (
                "external:getchar",
                "ptr(fn()->i32)",
                "fn()->i32",
                b"getchar",
            ),
            CallKind::Putchar => (
                "external:putchar",
                "ptr(fn(i32)->i32)",
                "fn(i32)->i32",
                b"putchar",
            ),
        };
    node_is(
        call,
        id,
        parent,
        "call-expression",
        Some("i32"),
        Some(reference),
        None,
    ) && node_is(
        decay,
        decay_id,
        id,
        "cast-expression",
        Some(pointer_type),
        None,
        Some("function-to-pointer"),
    ) && node_is(
        callee,
        callee_id,
        decay_id,
        "declaration-reference-expression",
        Some(function_type),
        Some(reference),
        None,
    ) && call.span.begin == decay.span.begin
        && decay.span == callee.span
        && source_slice(source, decay) == Some(spelling)
}

const fn precedes(first: &Node, second: &Node) -> bool {
    first.span.end.byte < second.span.begin.byte
}

const fn inside(body: &Node, first: &Node, last: &Node) -> bool {
    body.span.begin.byte < first.span.begin.byte
        && last.span.end.byte < body.span.end.byte
}

fn discarded_reads<'node>(
    source: &[u8],
    body: &Node,
    reads: &'node [Node],
) -> Option<DiscardedReads<'node>> {
    let mut proof = DiscardedReads {
        calls: Vec::new(),
        next_id: 3,
        preceding_end: body.span.begin.byte,
    };
    let (groups, rest) = reads.as_chunks::<3>();
    if !rest.is_empty() {
        return None;
    }
    for [read, decay, callee] in groups {
        if !call_matches(
            source,
            [read, decay, callee],
            (proof.next_id, 2),
            CallKind::Getchar,
        ) || proof.preceding_end >= read.span.begin.byte
            || source_slice(source, read) != Some(b"getchar()")
        {
            return None;
        }
        proof.next_id = proof.next_id.checked_add(3)?;
        proof.preceding_end = read.span.end.byte;
        proof.calls.push(read);
    }
    Some(proof)
}

fn literal_output(
    source: &[u8],
    [write, decay, callee, literal]: [&Node; 4],
    id: u32,
) -> Option<u8> {
    if !call_matches(source, [write, decay, callee], (id, 2), CallKind::Putchar)
        || !node_is(
            literal,
            id.checked_add(3)?,
            id,
            "integer-literal",
            Some("i32"),
            None,
            None,
        )
        || literal.span.begin.byte
            != decay.span.end.byte.checked_add(1).unwrap_or(0)
        || literal.span.end.byte.checked_add(1) != Some(write.span.end.byte)
    {
        return None;
    }
    let digits = source_slice(source, literal)?;
    if digits.is_empty()
        || !digits.iter().all(u8::is_ascii_digit)
        || (digits.len() > 1 && digits.first() == Some(&b'0'))
    {
        return None;
    }
    let decimal = str::from_utf8(digits).ok()?;
    let byte = decimal.parse::<u8>().ok()?;
    (literal.constant_integer.as_deref() == Some(decimal)
        && literal.literal.as_deref() == Some(decimal)
        && source_slice(source, write)
            == Some(format!("putchar({decimal})").as_bytes()))
    .then_some(byte)
}

/// Recognize only one `void emit(void)` body with one or two discarded
/// signed reads followed by a source-spelled decimal literal `putchar`. The
/// ordinary frontend source SHA-256 check is also repeated by the caller.
///
/// # Errors
///
/// Refuses any drift in pinned Clang metadata, source spelling, AST ancestry,
/// signed EOF representation, SSA identity or canonical typed admission.
#[expect(
    clippy::redundant_pub_crate,
    reason = "source-bound dispatch remains internal to the frontend"
)]
pub(super) fn canonical_signed_input_literal(
    bytes: &[u8],
    source: &[u8],
) -> Result<CanonicalGuestProjection, FrontendJsonError> {
    let input = source_artifact(bytes)?;
    let [function, body, tail @ ..] = input.nodes.as_slice() else {
        return Err(FrontendJsonError::Unsupported);
    };
    let split = match tail.len() {
        7 => 3,
        10 => 6,
        _ => return Err(FrontendJsonError::Unsupported),
    };
    let (reads, output) = tail
        .split_at_checked(split)
        .ok_or(FrontendJsonError::Unsupported)?;
    let [write, decay, callee, literal] = output else {
        return Err(FrontendJsonError::Unsupported);
    };
    if !function_matches(function, body)
        || function.span.begin.byte >= function.span.end.byte
        || function.span.begin.line == 0
    {
        return Err(FrontendJsonError::Unsupported);
    }
    let proof = discarded_reads(source, body, reads)
        .ok_or(FrontendJsonError::Unsupported)?;
    let byte =
        literal_output(source, [write, decay, callee, literal], proof.next_id)
            .ok_or(FrontendJsonError::Unsupported)?;
    let expected = format!(
        "{{ {}putchar({byte}); }}",
        "getchar(); ".repeat(proof.calls.len())
    );
    if proof.preceding_end >= write.span.begin.byte
        || write.span.end.byte >= body.span.end.byte
        || source_slice(source, body) != Some(expected.as_bytes())
    {
        return Err(FrontendJsonError::Unsupported);
    }
    emit_signed_input_literal(
        &input,
        function,
        body,
        &proof.calls,
        literal,
        write,
        byte,
    )
}

fn direct_second_echo(
    input: &Artifact,
    source: &[u8],
) -> Result<CanonicalGuestProjection, FrontendJsonError> {
    let [
        function,
        body,
        first,
        first_decay,
        first_callee,
        write,
        write_decay,
        write_callee,
        second,
        second_decay,
        second_callee,
    ] = input.nodes.as_slice()
    else {
        return Err(FrontendJsonError::Unsupported);
    };
    if !function_matches(function, body)
        || !call_matches(
            source,
            [first, first_decay, first_callee],
            (3, 2),
            CallKind::Getchar,
        )
        || !call_matches(
            source,
            [write, write_decay, write_callee],
            (6, 2),
            CallKind::Putchar,
        )
        || !call_matches(
            source,
            [second, second_decay, second_callee],
            (9, 6),
            CallKind::Getchar,
        )
        || !inside(body, first, write)
        || !precedes(first, write)
        || source_slice(source, body)
            != Some(b"{ getchar(); putchar(getchar()); }")
        || source_slice(source, first) != Some(b"getchar()")
        || source_slice(source, write) != Some(b"putchar(getchar())")
        || source_slice(source, second) != Some(b"getchar()")
    {
        return Err(FrontendJsonError::Unsupported);
    }
    emit_signed_second_echo(input, (function, body), (first, second), write)
}

fn local_binding(local: &Node) -> Option<(&str, String)> {
    let name = local.name.as_deref()?;
    let (first, rest) = name.as_bytes().split_first()?;
    if name.len() > 32
        || !(first.is_ascii_alphabetic() || *first == b'_')
        || !rest
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
    {
        return None;
    }
    let declared_at = local.span.begin.byte.checked_add(4)?;
    let identity = format!("{name}@{declared_at}");
    let valid = local.id == 7
        && local.parent == 6
        && local.kind == "variable-declaration"
        && local.type_name.as_deref() == Some("i32")
        && local.reference.as_deref() == Some(identity.as_str())
        && local.definition.as_deref() == Some("definition")
        && local.linkage.as_deref() == Some("none")
        && local.storage_class.as_deref() == Some("none")
        && matches!(
            local.storage_duration,
            Some(super::StorageDuration::Automatic)
        )
        && local.inline_specified.is_none()
        && local.operation.is_none()
        && local.constant_integer.is_none()
        && local.literal.is_none();
    valid.then_some((name, identity))
}

fn local_declaration_matches(
    source: &[u8],
    [declaration, local, second]: [&Node; 3],
    name: &str,
) -> bool {
    node_is(declaration, 6, 2, "declaration-statement", None, None, None)
        && local.span.begin == declaration.span.begin
        && local.span.end.byte.checked_add(1) == Some(declaration.span.end.byte)
        && local.span.begin.byte < second.span.begin.byte
        && second.span.end == local.span.end
        && source_slice(source, local)
            == Some(format!("int {name} = getchar()").as_bytes())
}

fn local_read_matches(
    source: &[u8],
    [load, reference]: [&Node; 2],
    (name, identity): (&str, &str),
) -> bool {
    node_is(
        load,
        14,
        11,
        "cast-expression",
        Some("i32"),
        None,
        Some("lvalue-to-rvalue"),
    ) && node_is(
        reference,
        15,
        14,
        "declaration-reference-expression",
        Some("i32"),
        Some(identity),
        None,
    ) && load.span == reference.span
        && source_slice(source, load) == Some(name.as_bytes())
}

fn local_echo_body_matches(
    source: &[u8],
    [body, first, declaration, second, write]: [&Node; 5],
    name: &str,
) -> bool {
    let expected_body =
        format!("{{ getchar(); int {name} = getchar(); putchar({name}); }}");
    inside(body, first, write)
        && precedes(first, declaration)
        && precedes(declaration, write)
        && source_slice(source, body) == Some(expected_body.as_bytes())
        && source_slice(source, first) == Some(b"getchar()")
        && source_slice(source, second) == Some(b"getchar()")
        && source_slice(source, write)
            == Some(format!("putchar({name})").as_bytes())
}

/// Source-checked automatic `int` alias for the already-linked second signed
/// guest input. No reassignment, extra call or host-computed value is allowed.
fn canonical_signed_second_local_echo(
    input: &Artifact,
    source: &[u8],
) -> Result<CanonicalGuestProjection, FrontendJsonError> {
    let [
        function,
        body,
        first,
        first_decay,
        first_callee,
        declaration,
        local,
        second,
        second_decay,
        second_callee,
        write,
        write_decay,
        write_callee,
        load,
        reference,
    ] = input.nodes.as_slice()
    else {
        return Err(FrontendJsonError::Unsupported);
    };
    let (name, identity) =
        local_binding(local).ok_or(FrontendJsonError::Unsupported)?;
    if !function_matches(function, body)
        || !call_matches(
            source,
            [first, first_decay, first_callee],
            (3, 2),
            CallKind::Getchar,
        )
        || !call_matches(
            source,
            [second, second_decay, second_callee],
            (8, 7),
            CallKind::Getchar,
        )
        || !call_matches(
            source,
            [write, write_decay, write_callee],
            (11, 2),
            CallKind::Putchar,
        )
        || !local_declaration_matches(
            source,
            [declaration, local, second],
            name,
        )
        || !local_read_matches(
            source,
            [load, reference],
            (name, identity.as_str()),
        )
        || !local_echo_body_matches(
            source,
            [body, first, declaration, second, write],
            name,
        )
    {
        return Err(FrontendJsonError::Unsupported);
    }
    emit_signed_second_echo(input, (function, body), (first, second), write)
}

/// Authenticate a discarded signed read followed by one signed read fed to
/// putchar. EOF must be converted from signed C -1 to byte 255 in the guest.
/// No host-provided input, source output bytes or general C echo is inferred.
///
/// # Errors
/// Rejects all but the closed two-call source/Clang C23 effect grammar.
#[expect(
    clippy::redundant_pub_crate,
    reason = "source-bound dispatch remains internal to the frontend"
)]
pub(super) fn canonical_signed_second_echo(
    bytes: &[u8],
    source: &[u8],
) -> Result<CanonicalGuestProjection, FrontendJsonError> {
    let input = source_artifact(bytes)?;
    if input.nodes.len() == 15 {
        canonical_signed_second_local_echo(&input, source)
    } else {
        direct_second_echo(&input, source)
    }
}
