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
//   - Source-proven ordered unsigned local constant updates with signed
//     getchar.
// - Must-Not:
//   - Fold a live getchar into a byte, discard effects, or infer dynamic state.
// - Allows:
//   - Inputs: source-exact C23 locals, signed read and 1-2 checked updates.
//   - Outputs: independently re-admitted signed Getchar and byte output IR.
//   - Side effects: none.
// - Split-When:
//   - General source-C local SSA lowering supports mutable input-dependent
//     data.
// - Merge-When:
//   - Complete EOF-checksum source lowering supersedes the closed proof.
// - Summary:
//   - Constant-folds ordered local updates after source-authenticated input.

//! Bounded source-authenticated mutable constant flow and live signed input.

use std::fmt::Write as _;

use super::signed_input_literal::{
    emit_signed_input_literal, node_is, source_slice,
};
use super::{
    Artifact, CanonicalGuestProjection, FrontendJsonError, Node,
    StorageDuration,
};

const MAX_UNSIGNED_UPDATES: usize = 2;

// A bounded trace holds only the authenticated literal state and the
// original read sites. The source text itself remains independently checked.
struct MutableTrace<'node> {
    checksum_name: &'node str,
    checksum_symbol: Option<&'node str>,
    current_name: &'node str,
    expected_body: String,
    last_end: u32,
    last_literal: &'node Node,
    next_id: u32,
    read_calls: Vec<&'node Node>,
    result: u32,
    update_count: usize,
}

impl<'node> MutableTrace<'node> {
    fn append_read(
        &mut self,
        source: &[u8],
        group: &'node [Node; 5],
    ) -> Option<()> {
        let [declaration, local, read, _, _] = group;
        let name = local_name(local, "i32", "int ")?;
        let spelling = format!("int {name} = getchar()");
        let id = self.next_id;
        if name == self.checksum_name
            || name == self.current_name
            || self.last_end >= declaration.span.begin.byte
        {
            return None;
        }
        signed_read_nodes(source, group, id, &spelling)?;
        writeln!(self.expected_body, "    {spelling};").ok()?;
        self.read_calls.push(read);
        self.last_end = declaration.span.end.byte;
        self.next_id = id.checked_add(5)?;
        Some(())
    }

    fn append_update(
        &mut self,
        source: &[u8],
        group: &'node [Node; 3],
    ) -> Option<()> {
        let [update, assigned, delta] = group;
        let id = self.next_id;
        let operator = update.operation.as_deref()?;
        let decimal = delta.constant_integer.as_deref()?;
        let operand = decimal.parse::<u32>().ok()?;
        // Both operators are defined on u32, including wrapping addition.
        let result = match operator {
            "+=" => self.result.wrapping_add(operand),
            "^=" => self.result ^ operand,
            _ => return None,
        };
        let name = self.checksum_name;
        if !node_is(
            update,
            id,
            2,
            "compound-assignment-expression",
            Some("u32"),
            None,
            Some(operator),
        ) || !node_is(
            assigned,
            id.checked_add(1)?,
            id,
            "declaration-reference-expression",
            Some("u32"),
            self.checksum_symbol,
            None,
        ) || !node_is(
            delta,
            id.checked_add(2)?,
            id,
            "integer-literal",
            Some("u32"),
            None,
            None,
        ) || delta.literal.as_deref() != Some(decimal)
            || source_slice(source, update)
                != Some(format!("{name} {operator} {decimal}U").as_bytes())
            || source_slice(source, assigned) != Some(name.as_bytes())
            || source_slice(source, delta)
                != Some(format!("{decimal}U").as_bytes())
            || self.last_end >= update.span.begin.byte
        {
            return None;
        }
        writeln!(self.expected_body, "    {name} {operator} {decimal}U;")
            .ok()?;
        self.last_end = update.span.end.byte;
        self.last_literal = delta;
        self.result = result;
        self.next_id = id.checked_add(3)?;
        self.update_count = self.update_count.checked_add(1)?;
        Some(())
    }

    // Pure, unobserved accumulator changes may cross an input effect;
    // two actual signed guest reads must retain their source order.
    fn consume(
        &mut self,
        source: &[u8],
        mut tail: &'node [Node],
    ) -> Option<&'node [Node]> {
        while tail.len() > 6 {
            if tail.first()?.kind == "declaration-statement"
                && self.read_calls.len() == 1
            {
                let (group, rest) = tail.split_first_chunk::<5>()?;
                self.append_read(source, group)?;
                tail = rest;
                continue;
            }
            if self.update_count >= MAX_UNSIGNED_UPDATES {
                return None;
            }
            let (group, rest) = tail.split_first_chunk::<3>()?;
            self.append_update(source, group)?;
            tail = rest;
        }
        // Source spans of typed instructions must remain in effect order.
        if self.update_count == 0
            || self.last_literal.span.begin.byte
                < self.read_calls.last()?.span.end.byte
        {
            return None;
        }
        write!(
            self.expected_body,
            "    putchar((int){});\n}}",
            self.checksum_name
        )
        .ok()?;
        Some(tail)
    }
}

#[expect(
    clippy::redundant_pub_crate,
    reason = "private sibling source proofs share this helper"
)]
pub(super) fn local_name(
    node: &Node,
    type_name: &str,
    prefix: &str,
) -> Option<String> {
    let name = node.name.as_deref()?;
    if name.is_empty()
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        || !name.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        || node.kind != "variable-declaration"
        || node.type_name.as_deref() != Some(type_name)
        || node.parent == 0
        || node.definition.as_deref() != Some("definition")
        || node.linkage.as_deref() != Some("none")
        || node.storage_class.as_deref() != Some("none")
        || !matches!(node.storage_duration, Some(StorageDuration::Automatic))
        || node.inline_specified.is_some()
        || node.operation.is_some()
        || node.literal.is_some()
        || node.constant_integer.is_some()
    {
        return None;
    }
    let reference = format!(
        "{name}@{}",
        node.span
            .begin
            .byte
            .checked_add(u32::try_from(prefix.len()).ok()?)?
    );
    (node.reference.as_deref() == Some(reference.as_str())
        && node.span.end.byte > node.span.begin.byte
        && prefix.len().checked_add(name.len())? < 128)
        .then_some(name.to_owned())
}

fn valid_metadata(input: &Artifact) -> bool {
    input.schema_version == 1
        && input.identity == "malbolge-c-frontend-v1"
        && input.profile.abi_id == "malbolge-c32-v1"
        && input.profile.target_profile == "malbolge-2026"
        && input.clang.version == "22.1.8"
        && input.clang.target == "wasm32-unknown-unknown"
        && input.clang.language == "c23"
        && !input.source.id.is_empty()
}

fn valid_function(function: &Node, body: &Node) -> bool {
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
        && body.id == 2
        && body.parent == 1
        && body.kind == "compound-statement"
        && body.span.end == function.span.end
        && body.span.begin.byte > function.span.begin.byte
        && body.name.is_none()
        && body.type_name.is_none()
        && body.reference.is_none()
        && body.operation.is_none()
}

fn signed_read_nodes(
    source: &[u8],
    group: &[Node; 5],
    id: u32,
    spelling: &str,
) -> Option<()> {
    let [declaration, local, read, decay, callee] = group;
    let local_id = id.checked_add(1)?;
    let read_id = id.checked_add(2)?;
    let decay_id = id.checked_add(3)?;
    let callee_id = id.checked_add(4)?;
    let good = node_is(
        declaration,
        id,
        2,
        "declaration-statement",
        None,
        None,
        None,
    ) && local.id == local_id
        && local.parent == id
        && node_is(
            read,
            read_id,
            local_id,
            "call-expression",
            Some("i32"),
            Some("external:getchar"),
            None,
        )
        && node_is(
            decay,
            decay_id,
            read_id,
            "cast-expression",
            Some("ptr(fn()->i32)"),
            None,
            Some("function-to-pointer"),
        )
        && node_is(
            callee,
            callee_id,
            decay_id,
            "declaration-reference-expression",
            Some("fn()->i32"),
            Some("external:getchar"),
            None,
        )
        && source_slice(source, declaration)
            == Some(format!("{spelling};").as_bytes())
        && source_slice(source, local) == Some(spelling.as_bytes())
        && source_slice(source, read) == Some(b"getchar()")
        && source_slice(source, decay) == Some(b"getchar")
        && decay.span == callee.span;
    good.then_some(())
}

fn valid_initial_nodes(
    source: &[u8],
    group: &[Node; 8],
    names: (&str, &str),
    initial_decimal: &str,
) -> Option<()> {
    let ([initial_decl, checksum, initial_value], rest) =
        group.split_first_chunk::<3>()?;
    let input: &[Node; 5] = rest.try_into().ok()?;
    let [input_decl, current, ..] = input;
    let (checksum_name, current_name) = names;
    let spelling = format!("int {current_name} = getchar()");
    signed_read_nodes(source, input, 6, &spelling)?;
    let good = node_is(
        initial_decl,
        3,
        2,
        "declaration-statement",
        None,
        None,
        None,
    ) && checksum.id == 4
        && checksum.parent == 3
        && node_is(
            initial_value,
            5,
            4,
            "integer-literal",
            Some("u32"),
            None,
            None,
        )
        && initial_value.literal.as_deref() == Some(initial_decimal)
        && current.reference.is_some()
        && source_slice(source, initial_decl)
            == Some(
                format!("unsigned {checksum_name} = {initial_decimal}U;")
                    .as_bytes(),
            )
        && source_slice(source, checksum)
            == Some(
                format!("unsigned {checksum_name} = {initial_decimal}U")
                    .as_bytes(),
            )
        && source_slice(source, initial_value)
            == Some(format!("{initial_decimal}U").as_bytes())
        && initial_decl.span.end.byte < input_decl.span.begin.byte;
    good.then_some(())
}

fn valid_output_call(
    source: &[u8],
    group: &[Node; 3],
    id: u32,
    name: &str,
) -> Option<()> {
    let [write, decay, callee] = group;
    let decay_id = id.checked_add(1)?;
    let callee_id = id.checked_add(2)?;
    let good = node_is(
        write,
        id,
        2,
        "call-expression",
        Some("i32"),
        Some("external:putchar"),
        None,
    ) && node_is(
        decay,
        decay_id,
        id,
        "cast-expression",
        Some("ptr(fn(i32)->i32)"),
        None,
        Some("function-to-pointer"),
    ) && node_is(
        callee,
        callee_id,
        decay_id,
        "declaration-reference-expression",
        Some("fn(i32)->i32"),
        Some("external:putchar"),
        None,
    ) && source_slice(source, write)
        == Some(format!("putchar((int){name})").as_bytes())
        && source_slice(source, decay) == Some(b"putchar")
        && decay.span == callee.span;
    good.then_some(())
}

fn valid_output_argument(
    source: &[u8],
    group: &[Node; 3],
    trace: &MutableTrace<'_>,
) -> Option<()> {
    let [integral_cast, value_cast, value_ref] = group;
    let id = trace.next_id;
    let integral_id = id.checked_add(3)?;
    let value_id = id.checked_add(4)?;
    let reference_id = id.checked_add(5)?;
    let name = trace.checksum_name;
    let good = node_is(
        integral_cast,
        integral_id,
        id,
        "cast-expression",
        Some("i32"),
        None,
        Some("integral-cast"),
    ) && node_is(
        value_cast,
        value_id,
        integral_id,
        "cast-expression",
        Some("u32"),
        None,
        Some("lvalue-to-rvalue"),
    ) && node_is(
        value_ref,
        reference_id,
        value_id,
        "declaration-reference-expression",
        Some("u32"),
        trace.checksum_symbol,
        None,
    ) && source_slice(source, integral_cast)
        == Some(format!("(int){name}").as_bytes())
        && source_slice(source, value_cast) == Some(name.as_bytes())
        && value_cast.span == value_ref.span
        && source_slice(source, value_ref) == Some(name.as_bytes());
    good.then_some(())
}

fn valid_output(
    source: &[u8],
    group: &[Node; 6],
    trace: &MutableTrace<'_>,
    body: &Node,
) -> Option<()> {
    let (call, rest) = group.split_first_chunk::<3>()?;
    let [write, ..] = call;
    valid_output_call(source, call, trace.next_id, trace.checksum_name)?;
    valid_output_argument(source, rest.try_into().ok()?, trace)?;
    (source_slice(source, body) == Some(trace.expected_body.as_bytes())
        && trace.last_end < write.span.begin.byte
        && write.span.end.byte < body.span.end.byte)
        .then_some(())
}

fn project_mutable(
    input: &Artifact,
    source: &[u8],
) -> Option<Result<CanonicalGuestProjection, FrontendJsonError>> {
    let ([function, body], rest) = input.nodes.split_first_chunk::<2>()?;
    let (initial, tail) = rest.split_first_chunk::<8>()?;
    let [_, checksum, initial_value, input_decl, current, read, _, _] = initial;
    let checksum_name = local_name(checksum, "u32", "unsigned ")?;
    let current_name = local_name(current, "i32", "int ")?;
    let initial_decimal = initial_value.constant_integer.as_deref()?;
    let result = initial_decimal.parse::<u32>().ok()?;
    if checksum_name == current_name || !valid_function(function, body) {
        return None;
    }
    valid_initial_nodes(
        source,
        initial,
        (&checksum_name, &current_name),
        initial_decimal,
    )?;
    let mut trace = MutableTrace {
        checksum_name: &checksum_name,
        checksum_symbol: checksum.reference.as_deref(),
        current_name: &current_name,
        expected_body: format!(
            concat!(
                "{{\n    unsigned {checksum_name} = {initial_decimal}U;\n",
                "    int {current_name} = getchar();\n",
            ),
            checksum_name = checksum_name,
            initial_decimal = initial_decimal,
            current_name = current_name
        ),
        last_end: input_decl.span.end.byte,
        last_literal: initial_value,
        next_id: 11,
        read_calls: vec![read],
        result,
        update_count: 0,
    };
    let output: &[Node; 6] = trace.consume(source, tail)?.try_into().ok()?;
    valid_output(source, output, &trace, body)?;
    // Do not project an out-of-range integer through a guest byte.
    // That would collapse an otherwise observable C conversion distinction.
    let byte = u8::try_from(trace.result).ok()?;
    let [write, ..] = output;
    Some(emit_signed_input_literal(
        input,
        function,
        body,
        &trace.read_calls,
        trace.last_literal,
        write,
        byte,
    ))
}

/// Authenticate the entire local operation trace from pinned Clang and source.
///
/// The signed getchar is always emitted as a real guest effect, but its
/// unused result cannot influence the independent unsigned accumulator.
/// This is constant propagation, not guest execution of arithmetic or
/// support for dynamic mutable storage.
///
/// # Errors
///
/// Refuses any unrecognized effect, spelling, span, tree or target drift.
#[expect(
    clippy::redundant_pub_crate,
    reason = "parent dispatch owns the public compiler boundary"
)]
pub(super) fn canonical_mutable_input_literal(
    bytes: &[u8],
    source: &[u8],
) -> Result<CanonicalGuestProjection, FrontendJsonError> {
    if bytes.len() > 1_048_576 {
        return Err(FrontendJsonError::Malformed);
    }
    let input: Artifact = serde_json::from_slice(bytes)
        .map_err(|_error| FrontendJsonError::Malformed)?;
    if !valid_metadata(&input) {
        return Err(FrontendJsonError::Unsupported);
    }
    project_mutable(&input, source).ok_or(FrontendJsonError::Unsupported)?
}
