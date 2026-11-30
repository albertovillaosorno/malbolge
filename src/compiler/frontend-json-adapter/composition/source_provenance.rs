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
//   - Source-bound scalar tokens and translation-unit gap coverage.
// - Must-Not:
//   - Claim full C parsing or admit an executable layout.
// - Allows:
//   - Inputs: original C bytes and a normalized Clang artifact.
//   - Outputs: bounded source-provenance checks before typed projection.
//   - Side effects: none.
// - Split-When:
//   - Complete source-to-AST translation proof replaces lexical checks.
// - Merge-When:
//   - General Clang provenance validation owns this boundary.
// - Summary:
//   - Reject detached scalar tokens and uncovered statement effects.

//! Source provenance for the closed scalar frontend projection families.

#[path = "source_expression_precedence.rs"]
mod source_expression_precedence;

use std::collections::BTreeMap;
use std::str;

use super::{Artifact, Node, Span};

#[cfg(test)]
#[path = "../../../../tests/compiler/source_literal_auth.rs"]
mod source_literal_auth_tests;

const UTF8_BOM: &[u8] = b"\xef\xbb\xbf";

struct PhysicalCoordinates {
    column: u32,
    line: u32,
    previous_cr: bool,
}

struct TriviaScan<'source> {
    directive_start: bool,
    remaining: &'source [u8],
}

struct SourceIntegerToken {
    type_name: &'static str,
    value: u64,
}

// Clang's expansion locations count physical bytes. A CRLF is one line
// break; bare CR and LF also end a line. Retain the CR state across chunks.
fn advance_coordinates(
    bytes: &[u8],
    mut coordinates: PhysicalCoordinates,
) -> Option<PhysicalCoordinates> {
    for &byte in bytes {
        match byte {
            b'\n' if coordinates.previous_cr => {},
            b'\r' | b'\n' => {
                coordinates.line = coordinates.line.checked_add(1)?;
                coordinates.column = 1;
            },
            _ => {
                coordinates.column = coordinates.column.checked_add(1)?;
            },
        }
        coordinates.previous_cr = byte == b'\r';
    }
    Some(coordinates)
}

// Every coordinate must identify its byte in the original source, not merely
// agree with neighboring forged coordinates. Sorting allows a single scan
// of even a long source prefix rather than rescanning it for each node.
#[expect(
    clippy::redundant_pub_crate,
    reason = "shared source coordinate proof"
)]
pub(super) fn source_positions_match(
    source: &[u8],
    nodes: &[Node],
) -> Option<()> {
    let mut positions: Vec<_> = nodes
        .iter()
        .flat_map(|node| [&node.span.begin, &node.span.end])
        .collect();
    positions.sort_unstable_by_key(|position| position.byte);
    let mut previous = 0;
    let mut coordinates = PhysicalCoordinates {
        column: 1,
        line: 1,
        previous_cr: false,
    };
    for position in positions {
        let end = usize::try_from(position.byte).ok()?;
        coordinates =
            advance_coordinates(source.get(previous..end)?, coordinates)?;
        if (coordinates.line, coordinates.column)
            != (position.line, position.column)
        {
            return None;
        }
        previous = end;
    }
    Some(())
}

// The normalized Clang tree contains semantic integer values, not a proof
// that those values came from the original token. In source-backed compilation
// compare every integer literal with the C spelling before any projector can
// constant-fold it. AST-only callers retain their existing evidence contract.
#[expect(
    clippy::redundant_pub_crate,
    reason = "shared closed scalar proof"
)]
pub(super) fn source_integer_token_value(bytes: &[u8]) -> Option<u64> {
    source_integer_token(bytes).map(|token| token.value)
}

fn source_integer_token(bytes: &[u8]) -> Option<SourceIntegerToken> {
    let token = str::from_utf8(bytes).ok()?;
    let (radix, prefix) = if token.starts_with("0x") || token.starts_with("0X")
    {
        (16, 2)
    } else if token.starts_with("0b") || token.starts_with("0B") {
        (2, 2)
    } else if token.starts_with('0') {
        (8, 0)
    } else {
        (10, 0)
    };
    let tail = token.get(prefix..)?;
    let width = tail
        .bytes()
        .take_while(|byte| *byte == b'\'' || char::from(*byte).is_digit(radix))
        .count();
    let digits = tail.get(..width)?;
    let source_suffix = tail.get(width..)?;
    if source_suffix.contains("lL") || source_suffix.contains("Ll") {
        return None;
    }
    let suffix = source_suffix.to_ascii_lowercase();
    // C23 unsigned/long suffixes are admitted. Unknown or duplicate suffixes
    // cannot serve as evidence for a normalized Clang integer constant.
    if !matches!(
        suffix.as_str(),
        "" | "u" | "l" | "ll" | "ul" | "lu" | "ull" | "llu"
    ) || digits.is_empty()
        || digits.split('\'').any(str::is_empty)
    {
        return None;
    }
    let number: String = digits.chars().filter(|ch| *ch != '\'').collect();
    let value = u64::from_str_radix(&number, radix).ok()?;
    Some(SourceIntegerToken {
        type_name: source_integer_type(value, radix, &suffix)?,
        value,
    })
}

// The pinned C frontend targets wasm32: int and long are both 32 bits,
// long long is 64 bits. Unsuffixed decimal constants choose only signed
// candidates; octal, hex and binary also consider the unsigned candidates.
// Distinct C ranks of the same width normalize to the same scalar type.
fn source_integer_type(
    value: u64,
    radix: u32,
    suffix: &str,
) -> Option<&'static str> {
    let fits_signed_int = i32::try_from(value).is_ok();
    let fits_unsigned_int = u32::try_from(value).is_ok();
    let fits_signed_long_long = i64::try_from(value).is_ok();
    match suffix {
        "" | "l" if fits_signed_int => Some("i32"),
        "" | "l" if radix != 10 && fits_unsigned_int => Some("u32"),
        "" | "l" | "ll" if fits_signed_long_long => Some("i64"),
        "" | "l" | "ll" if radix != 10 => Some("u64"),
        "u" | "ul" | "lu" if fits_unsigned_int => Some("u32"),
        "u" | "ul" | "lu" | "ull" | "llu" => Some("u64"),
        _ => None,
    }
}

// C23 preprocessing tokens use the longest available punctuator. An AST
// may not split adjacent characters into different operators, even when
// both individual spans would match their claimed spelling. Comments also
// cannot be manufactured into a division followed by another operator.
fn source_operator_matches(
    source: &[u8],
    begin: usize,
    end: usize,
    operator: &str,
) -> bool {
    const LONGER_TOKENS: [&str; 27] = [
        "++", "--", "->", "&&", "||", "*=", "/=", "%=", "+=", "-=", "<<", ">>",
        "<=", ">=", "==", "!=", "&=", "^=", "|=", "<<=", ">>=", "<:", "<%",
        "%>", "%:", "/*", "//",
    ];
    let Some(gap) = source.get(begin..end) else {
        return false;
    };
    let Some(token) = skip_source_trivia(gap, false) else {
        return false;
    };
    if operator.is_empty()
        || !token
            .strip_prefix(operator.as_bytes())
            .and_then(|rest| skip_source_trivia(rest, false))
            .is_some_and(<[u8]>::is_empty)
    {
        return false;
    }
    let Some(tail) = begin
        .checked_add(gap.len().saturating_sub(token.len()))
        .and_then(|offset| source.get(offset..))
    else {
        return false;
    };
    !LONGER_TOKENS.iter().any(|longer| {
        longer.len() > operator.len() && tail.starts_with(longer.as_bytes())
    })
}

// Clang uses the same normalized operator for a prefix and postfix
// increment or decrement. The operand's exact source boundaries distinguish
// them, and a postfix spelling is not legal for any other unary operator.
fn source_unary_operator_matches(
    source: &[u8],
    expression: &Span,
    operand: &Span,
    operator: &str,
) -> bool {
    if !matches!(operator, "++" | "--" | "+" | "-" | "!" | "~" | "*" | "&")
        || operand.begin.byte >= operand.end.byte
        || !usize::try_from(expression.end.byte)
            .is_ok_and(|end| end <= source.len())
    {
        return false;
    }
    let (start_byte, end_byte) = if expression.end == operand.end
        && expression.begin.byte < operand.begin.byte
    {
        (expression.begin.byte, operand.begin.byte)
    } else if matches!(operator, "++" | "--")
        && expression.begin == operand.begin
        && operand.end.byte < expression.end.byte
    {
        (operand.end.byte, expression.end.byte)
    } else {
        return false;
    };
    let (Ok(begin), Ok(end)) =
        (usize::try_from(start_byte), usize::try_from(end_byte))
    else {
        return false;
    };
    source_operator_matches(source, begin, end, operator)
}

// A normalized identifier must occupy its complete source token. In the
// admitted scalar subset identifiers are plain ASCII C names.
fn source_identifier_matches(
    source: &[u8],
    start_byte: u32,
    end_byte: u32,
    name: &str,
) -> bool {
    let (Ok(begin), Ok(end)) =
        (usize::try_from(start_byte), usize::try_from(end_byte))
    else {
        return false;
    };
    // Clang accepts raw UTF-8 and universal-character-name continuations in
    // identifiers, plus `$` as an extension. A backslash can also splice the
    // following physical line into the same preprocessing token. Treat all
    // of those boundary bytes as continuation so an ASCII suffix/prefix is
    // never mistaken for a complete token.
    let identifier_byte =
        |byte: &u8| byte.is_ascii_alphanumeric() || *byte == b'_';
    let token_boundary_byte = |byte: &u8| {
        !byte.is_ascii()
            || identifier_byte(byte)
            || matches!(*byte, b'$' | b'\\')
    };
    let begins_after_bom =
        begin == UTF8_BOM.len() && source.get(..begin) == Some(UTF8_BOM);
    name.as_bytes()
        .first()
        .is_some_and(|byte| byte.is_ascii_alphabetic() || *byte == b'_')
        && name.as_bytes().iter().all(identifier_byte)
        && source.get(begin..end) == Some(name.as_bytes())
        && (begins_after_bom
            || !begin
                .checked_sub(1)
                .and_then(|previous| source.get(previous))
                .is_some_and(token_boundary_byte))
        && !source.get(end).is_some_and(token_boundary_byte)
}

// Reference names must agree with the source token at the actual use site.
// A valid declaration offset and matching width do not establish this.
fn source_reference_matches(source: &[u8], node: &Node) -> bool {
    let Some(reference) = node.reference.as_deref() else {
        return false;
    };
    let spelling = reference
        .strip_prefix("external:")
        .or_else(|| reference.split_once('@').map(|(name, _offset)| name));
    spelling.is_some_and(|name| {
        source_identifier_matches(
            source,
            node.span.begin.byte,
            node.span.end.byte,
            name,
        )
    })
}

// Local declaration identities are name@byte-offset pairs emitted by the
// pinned Clang normalizer. Authenticate the name at that original offset.
fn source_variable_name_extent(
    source: &[u8],
    node: &Node,
) -> Option<(u32, u32)> {
    let (name, offset) = node.reference.as_deref()?.rsplit_once('@')?;
    let begin = offset.parse::<u32>().ok()?;
    let end = begin.checked_add(u32::try_from(name.len()).ok()?)?;
    (node.name.as_deref() == Some(name)
        && node.span.begin.byte <= begin
        && end <= node.span.end.byte
        && source_identifier_matches(source, begin, end, name))
    .then_some((begin, end))
}

// A genuine name and rightmost literal do not prove a whole initializer.
// From the name to the declarator end, the only permitted unrepresented
// tokens are trivia and the initializer's single assignment separator.
fn source_variable_matches(
    source: &[u8],
    node: &Node,
    children: &[&Node],
) -> Option<()> {
    let (_, name_end) = source_variable_name_extent(source, node)?;
    match children {
        [] => source_gap_matches(source, name_end, node.span.end.byte, ""),
        [initializer]
            if initializer.span.end == node.span.end
                && initializer.span.begin.byte < initializer.span.end.byte =>
        {
            source_gap_matches(
                source,
                name_end,
                initializer.span.begin.byte,
                "=",
            )
        },
        _ => None,
    }
}

// Clang gives each comma-separated declarator the same type-prefix start.
// Use authenticated name offsets instead of requiring nonoverlapping
// variable spans. All intervening declarators and the semicolon must be
// represented, even when a normalized projector would not use a local.
fn source_declaration_statement_matches(
    source: &[u8],
    node: &Node,
    children: &[&Node],
) -> Option<()> {
    let first = children.first()?;
    let ty = first.type_name.as_deref()?;
    let (first_name, _) = source_variable_name_extent(source, first)?;
    source_scalar_type_matches(source, node.span.begin.byte, first_name, ty)?;
    let mut cursor = first.span.end.byte;
    for variable in children {
        if variable.kind != "variable-declaration"
            || variable.type_name.as_deref() != Some(ty)
            || variable.span.begin != node.span.begin
            || variable.span.end.byte >= node.span.end.byte
        {
            return None;
        }
    }
    for variable in children.get(1..)? {
        let (name, _) = source_variable_name_extent(source, variable)?;
        source_gap_matches(source, cursor, name, ",")?;
        cursor = variable.span.end.byte;
    }
    source_gap_matches(source, cursor, node.span.end.byte, ";")
}

fn source_scalar_type_matches(
    source: &[u8],
    begin: u32,
    end: u32,
    ty: &str,
) -> Option<()> {
    source_scalar_spellings(ty)
        .iter()
        .find_map(|spelling| source_gap_matches(source, begin, end, spelling))
}

// The pinned wasm32 C ABI assigns both int and long a 32-bit width.
// Permit their complete legal specifier sequences, but never conflate
// long long, qualifiers, aliases, or opposite signedness with this width.
fn source_scalar_spellings(ty: &str) -> &'static [&'static str] {
    match ty {
        "u32" => &[
            "unsigned",
            "unsigned int",
            "int unsigned",
            "unsigned long",
            "long unsigned",
            "unsigned long int",
            "unsigned int long",
            "long unsigned int",
            "long int unsigned",
            "int unsigned long",
            "int long unsigned",
        ],
        "i32" => &[
            "int",
            "signed",
            "signed int",
            "int signed",
            "long",
            "long int",
            "int long",
            "signed long",
            "long signed",
            "signed long int",
            "signed int long",
            "long signed int",
            "long int signed",
            "int signed long",
            "int long signed",
        ],
        _ => &[],
    }
}

// Direct compound children must account for every nontrivial source token
// between the braces. A discarded expression's semicolon may lie outside its
// Clang span; standalone semicolons have no observable effect either.
fn skip_source_trivia(source: &[u8], semicolons: bool) -> Option<&[u8]> {
    skip_trivia(source, (semicolons, false))
}

fn skip_trivia(source: &[u8], options: (bool, bool)) -> Option<&[u8]> {
    scan_trivia(source, options).map(|scan| scan.remaining)
}

// Directives may follow comments at the start of a preprocessing line.
// A block comment becomes whitespace, even across physical newlines: it
// neither makes a preceding semicolon disappear nor starts a new directive
// line. Only an unspliced newline outside a comment resets that state.
fn scan_trivia(
    mut source: &[u8],
    (semicolons, line_comment_eof): (bool, bool),
) -> Option<TriviaScan<'_>> {
    let mut directive_start = true;
    while let Some((&first, rest)) = source.split_first() {
        match first {
            b'\n' | b'\r' => directive_start = true,
            b' ' | b'\t' | 0x0b | 0x0c => (),
            b';' if semicolons => directive_start = false,
            b'/' if source.starts_with(b"//") || source.starts_with(b"/*") => {
                source = skip_comment(source, line_comment_eof)?;
                continue;
            },
            _ => break,
        }
        source = rest;
    }
    Some(TriviaScan {
        directive_start,
        remaining: source,
    })
}

fn skip_comment(source: &[u8], line_comment_eof: bool) -> Option<&[u8]> {
    if let Some(comment) = source.strip_prefix(b"//") {
        return skip_line_comment(comment, line_comment_eof);
    }
    let comment = source.strip_prefix(b"/*")?;
    let end = comment.windows(2).position(|window| window == b"*/")?;
    let (text, delimiter) = comment.split_at_checked(end)?;
    if block_comment_has_splice(text) {
        return None;
    }
    delimiter.strip_prefix(b"*/")
}

// Clang also treats a backslash followed by horizontal whitespace and a
// newline as a splice. Other backslashes are ordinary comment contents.
fn possible_splice_suffix(line: &[u8]) -> bool {
    line.iter()
        .rfind(|&&byte| !matches!(byte, b' ' | b'\t' | 0x0b | 0x0c))
        == Some(&b'\\')
}

fn block_comment_has_splice(text: &[u8]) -> bool {
    text.split_inclusive(|byte| matches!(byte, b'\r' | b'\n'))
        .any(|line| {
            line.split_last().is_some_and(|(&last, body)| {
                matches!(last, b'\r' | b'\n') && possible_splice_suffix(body)
            })
        })
}

// A splice into active source would change preprocessing boundaries. Admit
// only an exact continuation into a line that is already a line comment,
// as used by the versioned corpus's multiline documentation commands.
fn skip_line_comment(mut comment: &[u8], allow_eof: bool) -> Option<&[u8]> {
    loop {
        let Some(end) = comment
            .iter()
            .position(|&byte| matches!(byte, b'\n' | b'\r'))
        else {
            // At physical EOF, there is no following line to splice.
            return allow_eof.then_some(b"".as_slice());
        };
        let (text, next) = comment.split_at_checked(end)?;
        if !possible_splice_suffix(text) {
            return Some(next);
        }
        let before_splice = text.strip_suffix(b"\\")?;
        if before_splice.contains(&b'\\') {
            return None;
        }
        let after_newline = next
            .strip_prefix(b"\r\n")
            .or_else(|| next.strip_prefix(b"\n"))
            .or_else(|| next.strip_prefix(b"\r"))?;
        let continuation = after_newline.trim_ascii_start();
        // Only horizontal whitespace may precede the next comment marker.
        let indentation = after_newline
            .get(..after_newline.len().checked_sub(continuation.len())?)?;
        if !indentation.iter().all(|byte| matches!(byte, b' ' | b'\t')) {
            return None;
        }
        comment = continuation.strip_prefix(b"//")?;
    }
}

fn source_compound_trivia(source: &[u8]) -> bool {
    skip_source_trivia(source, true).is_some_and(<[u8]>::is_empty)
}

// Block comments are whitespace within a directive, even across physical
// lines. Other newlines terminate the directive; do not skip past them.
fn skip_directive_spacing(mut source: &[u8]) -> Option<&[u8]> {
    while let Some((&first, rest)) = source.split_first() {
        match first {
            b' ' | b'\t' | 0x0b | 0x0c => source = rest,
            b'/' if source.starts_with(b"/*") => {
                source = skip_comment(source, false)?;
            },
            _ => break,
        }
    }
    Some(source)
}

// Only the repository's contracted guest headers can occupy a source gap.
// Do not trust macros, conditional compilation, quoted/local headers or
// unrepresented declarations to have no effect on a normalized function.
fn trusted_include(source: &[u8]) -> Option<&[u8]> {
    let after_hash = skip_directive_spacing(source.strip_prefix(b"#")?)?;
    let after_include = after_hash.strip_prefix(b"include")?;
    let header = skip_directive_spacing(after_include)?;
    let rest = [
        b"<stdio.h>".as_slice(),
        b"<stdlib.h>",
        b"<string.h>",
        b"<math.h>",
    ]
    .into_iter()
    .find_map(|trusted| header.strip_prefix(trusted))?;
    finish_include(skip_directive_spacing(rest)?)
}

fn finish_include(rest: &[u8]) -> Option<&[u8]> {
    if let Some(comment) = rest.strip_prefix(b"//") {
        let line_end = comment
            .iter()
            .position(|byte| matches!(byte, b'\r' | b'\n'))?;
        let (text, next) = comment.split_at_checked(line_end)?;
        return (!possible_splice_suffix(text)).then_some(next);
    }
    matches!(rest.first(), Some(b'\r' | b'\n')).then_some(rest)
}

fn source_prefix_matches(source: &[u8], end: usize) -> Option<()> {
    let prefix = source.get(..end)?;
    let mut remaining = prefix.strip_prefix(UTF8_BOM).unwrap_or(prefix);
    loop {
        let scan = scan_trivia(remaining, (true, false))?;
        remaining = scan.remaining;
        if remaining.is_empty() {
            return Some(());
        }
        if !scan.directive_start {
            return None;
        }
        remaining = trusted_include(remaining)?;
    }
}

fn source_root_extent(node: &Node, length: usize) -> Option<(usize, usize)> {
    let begin = usize::try_from(node.span.begin.byte).ok()?;
    let end = usize::try_from(node.span.end.byte).ok()?;
    (begin < end && end <= length).then_some((begin, end))
}

// The first and last AST nodes do not delimit the C translation unit.
// Account for every byte outside root spans, including the physical
// preamble and trailing source. Includes are restricted to the preamble.
fn source_translation_unit_matches(
    source: &[u8],
    nodes: &[Node],
) -> Option<()> {
    let mut roots = nodes.iter().filter(|node| node.parent == 0);
    let (begin, mut cursor) = source_root_extent(roots.next()?, source.len())?;
    source_prefix_matches(source, begin)?;
    for root in roots {
        let (start, end) = source_root_extent(root, source.len())?;
        if !source_compound_trivia(source.get(cursor..start)?) {
            return None;
        }
        cursor = end;
    }
    skip_trivia(source.get(cursor..)?, (true, true))?
        .is_empty()
        .then_some(())
}

// For the closed void-function family, bind the name and opening brace
// to the original declaration. Matching only an inner compound's braces
// would not establish the source function's complete body.
fn source_void_header(source: &[u8], name: &str) -> Option<()> {
    let after_void = source.strip_prefix(b"void")?;
    let identifier = skip_source_trivia(after_void, false)?;
    if identifier.len() == after_void.len()
        || !name
            .as_bytes()
            .first()
            .is_some_and(|byte| byte.is_ascii_alphabetic() || *byte == b'_')
        || !name
            .as_bytes()
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
    {
        return None;
    }
    let after_name = identifier.strip_prefix(name.as_bytes())?;
    let after_open =
        skip_source_trivia(after_name, false)?.strip_prefix(b"(")?;
    let parameters = skip_source_trivia(after_open, false)?;
    let after_parameters = if let Some(rest) = parameters.strip_prefix(b"void")
    {
        skip_source_trivia(rest, false)?
    } else {
        parameters
    };
    let after_close = after_parameters.strip_prefix(b")")?;
    skip_source_trivia(after_close, false)?
        .is_empty()
        .then_some(())
}

fn source_void_function_matches(
    source: &[u8],
    node: &Node,
    children: &[&Node],
) -> bool {
    let [body] = children else {
        return false;
    };
    if body.kind != "compound-statement" || node.span.end != body.span.end {
        return false;
    }
    let (Ok(begin), Ok(end)) = (
        usize::try_from(node.span.begin.byte),
        usize::try_from(body.span.begin.byte),
    ) else {
        return false;
    };
    node.name.as_deref().is_some_and(|name| {
        source
            .get(begin..end)
            .is_some_and(|header| source_void_header(header, name).is_some())
    })
}

fn source_compound_matches(
    source: &[u8],
    span: &Span,
    children: &[&Node],
) -> bool {
    let (Ok(begin), Ok(end)) = (
        usize::try_from(span.begin.byte),
        usize::try_from(span.end.byte),
    ) else {
        return false;
    };
    let Some(body) = source.get(begin..end) else {
        return false;
    };
    if body.len() < 2 || !body.starts_with(b"{") || !body.ends_with(b"}") {
        return false;
    }
    let mut cursor = begin.saturating_add(1);
    let close = end.saturating_sub(1);
    for child in children {
        let (Ok(start), Ok(finish)) = (
            usize::try_from(child.span.begin.byte),
            usize::try_from(child.span.end.byte),
        ) else {
            return false;
        };
        if start < cursor
            || finish <= start
            || finish > close
            || !source
                .get(cursor..start)
                .is_some_and(source_compound_trivia)
        {
            return false;
        }
        cursor = finish;
    }
    source
        .get(cursor..close)
        .is_some_and(source_compound_trivia)
}

fn source_binary_operator_matches(
    source: &[u8],
    node: &Node,
    children: &[&Node],
) -> bool {
    let [left, right] = children else {
        return false;
    };
    if node.span.begin != left.span.begin || node.span.end != right.span.end {
        return false;
    }
    let (Ok(begin), Ok(end)) = (
        usize::try_from(left.span.end.byte),
        usize::try_from(right.span.begin.byte),
    ) else {
        return false;
    };
    node.operation.as_deref().is_some_and(|operator| {
        source_operator_matches(source, begin, end, operator)
    })
}

// Literal nodes must cover one physical token, not a detached value claim.
fn source_literal_bytes<'source>(
    source: &'source [u8],
    node: &Node,
) -> Option<&'source [u8]> {
    if node.span.begin.line != node.span.end.line
        || node.span.end.column.checked_sub(node.span.begin.column)
            != node.span.end.byte.checked_sub(node.span.begin.byte)
        || node.literal.as_deref() != node.constant_integer.as_deref()
    {
        return None;
    }
    let begin = usize::try_from(node.span.begin.byte).ok()?;
    let end = usize::try_from(node.span.end.byte).ok()?;
    source.get(begin..end)
}

fn source_integer_matches(source: &[u8], node: &Node) -> bool {
    let Some(value) = node
        .constant_integer
        .as_deref()
        .and_then(|literal| literal.parse::<u64>().ok())
    else {
        return false;
    };
    source_literal_bytes(source, node)
        .and_then(source_integer_token)
        .is_some_and(|token| {
            token.value == value
                && node.type_name.as_deref() == Some(token.type_name)
        })
}

fn ascii_escape_value(digits: &[u8], radix: u32) -> Option<u8> {
    if digits.is_empty()
        || !digits
            .iter()
            .all(|&digit| char::from(digit).is_digit(radix))
    {
        return None;
    }
    let value = u8::from_str_radix(str::from_utf8(digits).ok()?, radix).ok()?;
    value.is_ascii().then_some(value)
}

// The contracted literal-output family admits one ordinary C character
// with a nonnegative i32 value. The pinned wasm32 frontend uses signed char:
// high ordinary escapes normalize to negative int, not unsigned bytes.
// Do not infer multi-character, wide or prefixed literal semantics from
// their evaluated integer. Authenticate only one bounded ASCII character.
fn source_character_token(token: &[u8]) -> Option<u8> {
    if !(3..=10).contains(&token.len()) {
        return None;
    }
    let body = token.strip_prefix(b"'")?.strip_suffix(b"'")?;
    match body {
        &[byte @ b' '..=b'~'] if !matches!(byte, b'\'' | b'\\') => Some(byte),
        b"\\'" => Some(b'\''),
        b"\\\"" => Some(b'"'),
        b"\\?" => Some(b'?'),
        b"\\\\" => Some(b'\\'),
        b"\\a" => Some(7),
        b"\\b" => Some(8),
        b"\\f" => Some(12),
        b"\\n" => Some(10),
        b"\\r" => Some(13),
        b"\\t" => Some(9),
        b"\\v" => Some(11),
        [b'\\', b'x', digits @ ..] => ascii_escape_value(digits, 16),
        [b'\\', b'u', digits @ ..] if digits.len() == 4 => {
            ascii_escape_value(digits, 16)
        },
        [b'\\', digits @ ..] if (1..=3).contains(&digits.len()) => {
            ascii_escape_value(digits, 8)
        },
        _ => None,
    }
}

fn source_character_matches(source: &[u8], node: &Node) -> bool {
    node.type_name.as_deref() == Some("i32")
        && source_literal_bytes(source, node)
            .and_then(source_character_token)
            .is_some_and(|value| {
                node.constant_integer.as_deref()
                    == Some(value.to_string().as_str())
            })
}

// Clang excludes the trailing semicolon from return, break and
// continue spans; a null statement is exactly the semicolon itself.
// Without the spelling check an effectful call can be relabeled as return.
fn source_statement_token_matches(
    source: &[u8],
    span: &Span,
    token: &[u8],
) -> bool {
    let (Ok(begin), Ok(end)) = (
        usize::try_from(span.begin.byte),
        usize::try_from(span.end.byte),
    ) else {
        return false;
    };
    source.get(begin..end) == Some(token)
        && span.begin.line == span.end.line
        && span.end.column.checked_sub(span.begin.column)
            == span.end.byte.checked_sub(span.begin.byte)
}

// Match the complete token sequence in a gap, not merely its width. The
// templates below describe closed direct-child shapes emitted by Clang;
// they do not parse arbitrary C or accept unaccounted-for source tokens.
fn source_gap_matches(
    source: &[u8],
    start: u32,
    end: u32,
    tokens: &str,
) -> Option<()> {
    let begin = usize::try_from(start).ok()?;
    let limit = usize::try_from(end).ok()?;
    let mut gap = source.get(begin..limit)?;
    for token in tokens.split_ascii_whitespace() {
        gap = skip_source_trivia(gap, false)?;
        if token
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphabetic)
        {
            let offset = u32::try_from(limit.checked_sub(gap.len())?).ok()?;
            let finish =
                offset.checked_add(u32::try_from(token.len()).ok()?)?;
            if !source_identifier_matches(source, offset, finish, token) {
                return None;
            }
        }
        gap = gap.strip_prefix(token.as_bytes())?;
    }
    skip_source_trivia(gap, false)?.is_empty().then_some(())
}

fn source_structure_matches(
    source: &[u8],
    span: &Span,
    children: &[&Node],
    gaps: &[&str],
) -> Option<()> {
    let (last, prefixes) = gaps.split_last()?;
    if prefixes.len() != children.len() || span.begin.byte >= span.end.byte {
        return None;
    }
    let mut cursor = span.begin.byte;
    for (child, tokens) in children.iter().zip(prefixes) {
        let begin = child.span.begin.byte;
        let end = child.span.end.byte;
        if begin < cursor || end <= begin || end > span.end.byte {
            return None;
        }
        source_gap_matches(source, cursor, begin, tokens)?;
        cursor = end;
    }
    source_gap_matches(source, cursor, span.end.byte, last)
}

// An AST can turn a one-shot `if` into a repeated `while`, or hide part of
// a predicate by retaining just a genuine source-spelled literal. Both
// changes preserve valid child geometry unless the actual source gaps
// account for the complete statement and expression structure.
fn source_delimited_node_matches(
    source: &[u8],
    node: &Node,
    children: &[&Node],
) -> bool {
    let matches = |gaps: &[&str]| {
        source_structure_matches(source, &node.span, children, gaps).is_some()
    };
    match node.kind.as_str() {
        "if-statement" => {
            if let [_, then_arm, _] = children
                && matches!(
                    then_arm.kind.as_str(),
                    "break-statement" | "continue-statement"
                )
            {
                // Direct loop exits exclude their semicolon from the
                // Clang span. Do not authenticate a missing terminator.
                matches(&["if (", ")", "; else", ""])
            } else {
                matches(&["if (", ")", ""])
                    || matches(&["if (", ")", "else", ""])
                    || matches(&["if (", ")", "; else", ""])
            }
        },
        "while-statement" => matches(&["while (", ")", ""]),
        "do-statement" => {
            matches(&["do", "while (", ")"])
                || matches(&["do", "; while (", ")"])
        },
        "for-statement" => matches(&["for (", "", ";", ")", ""]),
        "switch-statement" => matches(&["switch (", ")", ""]),
        "case-statement" => matches(&["case", ":", ""]),
        "default-statement" => matches(&["default :", ""]),
        "conditional-expression" => matches(&["", "?", ":", ""]),
        "parenthesized-expression" => matches(&["(", ")"]),
        _ => false,
    }
}

// Implicit conversions retain the exact operand span. Explicit conversions
// must account for their complete type spelling, not an arbitrary prefix.
fn source_cast_matches(source: &[u8], node: &Node, children: &[&Node]) -> bool {
    let [operand] = children else {
        return false;
    };
    if operand.span.begin.byte >= operand.span.end.byte {
        return false;
    }
    if node.span == operand.span {
        return true;
    }
    let spellings: &[&str] = match node.type_name.as_deref() {
        Some(ty @ ("i32" | "u32")) => {
            return source_scalar_spellings(ty).iter().any(|spelling| {
                let tokens = format!("( {spelling} )");
                source_structure_matches(source, &node.span, children, &[
                    &tokens, "",
                ])
                .is_some()
            });
        },
        Some("u8") => &["( unsigned char )", "( char unsigned )"],
        Some("void") => &["( void )"],
        _ => return false,
    };
    spellings.iter().any(|spelling| {
        source_structure_matches(source, &node.span, children, &[spelling, ""])
            .is_some()
    })
}

// The closed scalar projections use a direct callee and up to three
// arguments. All argument separators and the closing delimiter are covered.
fn source_call_matches(source: &[u8], node: &Node, children: &[&Node]) -> bool {
    let gaps: &[&str] = match children.len() {
        1 => &["", "( )"],
        2 => &["", "(", ")"],
        3 => &["", "(", ",", ")"],
        4 => &["", "(", ",", ",", ")"],
        _ => return false,
    };
    source_structure_matches(source, &node.span, children, gaps).is_some()
}

fn source_leaf_statement_matches(
    source: &[u8],
    node: &Node,
    children: &[&Node],
) -> bool {
    let token: &[u8] = match node.kind.as_str() {
        "break-statement" => b"break",
        "continue-statement" => b"continue",
        "null-statement" => b";",
        _ => return false,
    };
    children.is_empty()
        && source_statement_token_matches(source, &node.span, token)
}

// The admitted switch-label ConstantExpr is a transparent wrapper of one
// authenticated integer leaf, not a second independent constant claim.
fn source_constant_matches(node: &Node, children: &[&Node]) -> bool {
    let [literal] = children else {
        return false;
    };
    literal.kind == "integer-literal"
        && literal.span == node.span
        && literal.type_name == node.type_name
        && literal.constant_integer == node.constant_integer
        && node.constant_integer.is_some()
}

fn source_unary_matches(
    source: &[u8],
    node: &Node,
    children: &[&Node],
) -> bool {
    let [operand] = children else {
        return false;
    };
    node.operation.as_deref().is_some_and(|operator| {
        source_unary_operator_matches(
            source,
            &node.span,
            &operand.span,
            operator,
        )
    })
}

fn source_node_matches(source: &[u8], node: &Node, children: &[&Node]) -> bool {
    match node.kind.as_str() {
        "function-declaration"
            if node.type_name.as_deref() == Some("fn()->void")
                && node.definition.as_deref() == Some("definition") =>
        {
            source_void_function_matches(source, node, children)
        },
        "compound-statement" => {
            source_compound_matches(source, &node.span, children)
        },
        "declaration-reference-expression" => {
            children.is_empty() && source_reference_matches(source, node)
        },
        "declaration-statement" => {
            source_declaration_statement_matches(source, node, children)
                .is_some()
        },
        "variable-declaration" => {
            source_variable_matches(source, node, children).is_some()
        },
        "unary-expression" => source_unary_matches(source, node, children),
        "binary-expression" | "compound-assignment-expression" => {
            source_binary_operator_matches(source, node, children)
        },
        "integer-literal" => {
            children.is_empty() && source_integer_matches(source, node)
        },
        "character-literal" => {
            children.is_empty() && source_character_matches(source, node)
        },
        "constant-expression" => source_constant_matches(node, children),
        "cast-expression" => source_cast_matches(source, node, children),
        "call-expression" => source_call_matches(source, node, children),
        "if-statement"
        | "while-statement"
        | "do-statement"
        | "for-statement"
        | "switch-statement"
        | "case-statement"
        | "default-statement"
        | "conditional-expression"
        | "parenthesized-expression" => {
            source_delimited_node_matches(source, node, children)
        },
        "return-statement" if children.is_empty() => {
            source_statement_token_matches(source, &node.span, b"return")
        },
        "break-statement" | "continue-statement" | "null-statement" => {
            source_leaf_statement_matches(source, node, children)
        },
        // A generic source-aware projection must not silently inherit an
        // unchecked node kind. Exact source-locked families are separate.
        _ => false,
    }
}

/// Check original token spellings and direct compound-body coverage before
/// any source-aware scalar projector can fold or discard an effect.
#[expect(
    clippy::redundant_pub_crate,
    reason = "closed source proof entry"
)]
pub(super) fn source_tokens_match(artifact: &Artifact, source: &[u8]) -> bool {
    if source_positions_match(source, &artifact.nodes).is_none()
        || source_translation_unit_matches(source, &artifact.nodes).is_none()
    {
        return false;
    }
    let mut children = BTreeMap::<u32, Vec<&Node>>::new();
    for node in &artifact.nodes {
        children.entry(node.parent).or_default().push(node);
    }
    artifact.nodes.iter().all(|node| {
        let direct = children.get(&node.id).map_or(&[][..], Vec::as_slice);
        source_node_matches(source, node, direct)
            && source_expression_precedence::source_grouping_matches(
                node, direct, &children,
            )
    })
}
