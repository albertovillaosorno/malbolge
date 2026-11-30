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
//   - Source-bound normalized C scalar token admission regressions.
// - Must-Not:
//   - Accept normalized scalar tokens detached from original C bytes.
// - Allows:
//   - Inputs: pinned Clang golden and original C plus controlled forgeries.
//   - Outputs: typed admission or explicit refusal before guest publication.
//   - Side effects: none.
// - Split-When:
//   - Generic Clang source provenance verifier owns lexical token proofs.
// - Merge-When:
//   - Source-to-typed compiler verification subsumes this guard.
// - Summary:
//   - Reject forged scalar tokens in otherwise well-formed artifacts.

use std::collections::BTreeMap;
use std::ops::Range;

use serde_json::{Value, json};

use super::super::{
    Artifact, FrontendJsonError, Position, Span,
    canonical_guest_typed_ir_with_source,
};

const NORMALIZED: &[u8] =
    include_bytes!("c-frontend/golden/source_literal_auth_current.json");
const SOURCE: &[u8] =
    include_bytes!("c-frontend/accepted/local_multi_output.c");
const SWITCH_SOURCE: &[u8] =
    include_bytes!("c-frontend/accepted/unsigned_switch_guarded_live_input.c");

type ExpressionOperationAndSpan<'source> = (Option<&'source str>, Range<u32>);

fn require(condition: bool, reason: &str) -> Result<(), String> {
    if condition {
        Ok(())
    } else {
        Err(String::from(reason))
    }
}

fn fixture() -> Result<Value, String> {
    serde_json::from_slice(NORMALIZED).map_err(|error| error.to_string())
}

fn nodes_mut(value: &mut Value) -> Result<&mut Vec<Value>, String> {
    value
        .get_mut("nodes")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| String::from("missing nodes"))
}

fn field_matches(node: &Value, field: &str, expected: &str) -> bool {
    node.get(field).and_then(Value::as_str) == Some(expected)
}

fn changed_field(
    node: &mut Value,
    field: &str,
    value: Value,
) -> Result<(), String> {
    *node
        .get_mut(field)
        .ok_or_else(|| format!("missing {field}"))? = value;
    Ok(())
}

fn refused(value: &Value) -> Result<(), String> {
    let changed =
        serde_json::to_vec(value).map_err(|error| error.to_string())?;
    require(
        matches!(
            canonical_guest_typed_ir_with_source(&changed, Some(SOURCE)),
            Err(FrontendJsonError::Unsupported)
        ),
        "forged source was not refused",
    )
}

fn expression_node(
    id: u32,
    parent: u32,
    kind: &str,
    operation_and_span: ExpressionOperationAndSpan<'_>,
) -> super::super::Node {
    use super::super::Node;

    let (operation, span) = operation_and_span;
    let position = |byte| Position {
        byte,
        column: byte.saturating_add(1),
        line: 1,
    };
    Node {
        constant_integer: None,
        definition: None,
        id,
        inline_specified: None,
        kind: kind.to_owned(),
        linkage: None,
        literal: None,
        name: None,
        operation: operation.map(str::to_owned),
        parent,
        reference: None,
        span: Span {
            begin: position(span.start),
            end: position(span.end),
        },
        storage_class: None,
        storage_duration: None,
        type_name: None,
    }
}

fn expression_grouping_matches(nodes: &[super::super::Node]) -> bool {
    let mut children = BTreeMap::new();
    for node in nodes {
        children
            .entry(node.parent)
            .or_insert_with(Vec::new)
            .push(node);
    }
    nodes.iter().all(|node| {
        let direct = children.get(&node.id).map_or(&[][..], Vec::as_slice);
        super::source_expression_precedence::source_grouping_matches(
            node, direct, &children,
        )
    })
}

fn lexical_node(
    kind: &str,
    begin: u32,
    end: u32,
) -> Result<super::super::Node, String> {
    serde_json::from_value(json!({
        "id": 1,
        "parent": 0,
        "kind": kind,
        "span": {
            "begin": {
                "byte": begin,
                "line": 1,
                "column": begin.saturating_add(1),
            },
            "end": {
                "byte": end,
                "line": 1,
                "column": end.saturating_add(1),
            },
        },
    }))
    .map_err(|error| error.to_string())
}

#[test]
fn source_bound_local_literals_refuse_forged_values() -> Result<(), String> {
    require(
        canonical_guest_typed_ir_with_source(NORMALIZED, Some(SOURCE)).is_ok(),
        "genuine source refused",
    )?;
    let mut forged = fixture()?;
    let first = nodes_mut(&mut forged)?
        .iter_mut()
        .find(|node| {
            field_matches(node, "kind", "integer-literal")
                && field_matches(node, "literal", "60")
        })
        .ok_or_else(|| String::from("missing literal"))?;
    changed_field(first, "literal", json!("61"))?;
    changed_field(first, "constant_integer", json!("61"))?;
    refused(&forged)
}

#[test]
fn source_bound_binary_operator_refuses_same_width_forgery()
-> Result<(), String> {
    let mut forged = fixture()?;
    let first = nodes_mut(&mut forged)?
        .iter_mut()
        .find(|node| {
            field_matches(node, "kind", "binary-expression")
                && field_matches(node, "operation", "+")
        })
        .ok_or_else(|| String::from("missing addition"))?;
    changed_field(first, "operation", json!("-"))?;
    refused(&forged)
}

#[test]
fn c23_integer_spelling_is_checked_across_radices_and_suffixes() {
    use super::source_integer_token_value;

    for (token, value) in [
        ("60U", 60),
        ("074u", 60),
        ("0x3cUL", 60),
        ("0X3Cllu", 60),
        ("0b111100U", 60),
        ("0B111'100U", 60),
        ("4'294'967'295ULL", 4_294_967_295),
        ("0", 0),
    ] {
        assert_eq!(source_integer_token_value(token.as_bytes()), Some(value));
    }
    for token in [
        "",
        "0x",
        "0b",
        "08",
        "0b2",
        "0x1'",
        "0x''f",
        "60UU",
        "60ULLU",
        "18446744073709551616U",
        "getchar()",
        "-1",
    ] {
        assert_eq!(
            source_integer_token_value(token.as_bytes()),
            None,
            "{token}"
        );
    }
}

#[test]
fn c23_character_spelling_binds_one_ordinary_ascii_value() {
    use super::source_character_token;

    for value in 0u8..=127 {
        for token in [
            format!("'\\{value:03o}'"),
            format!("'\\x{value:02x}'"),
            format!("'\\u{value:04x}'"),
        ] {
            assert_eq!(
                source_character_token(token.as_bytes()),
                Some(value),
                "{token}"
            );
        }
        if matches!(value, b' '..=b'~') && !matches!(value, b'\'' | b'\\') {
            let token = format!("'{}'", char::from(value));
            assert_eq!(
                source_character_token(token.as_bytes()),
                Some(value),
                "{token}"
            );
        }
    }
    for (token, expected) in [
        (r"'\0'", 0),
        (r"'\a'", 7),
        (r"'\b'", 8),
        (r"'\t'", 9),
        (r"'\n'", 10),
        (r"'\v'", 11),
        (r"'\f'", 12),
        (r"'\r'", 13),
        (r#"'\"'"#, 34),
        (r"'\''", 39),
        (r"'\?'", 63),
        (r"'\\'", 92),
        (r"'\x000041'", 65),
    ] {
        assert_eq!(
            source_character_token(token.as_bytes()),
            Some(expected),
            "{token}"
        );
    }
}

#[test]
fn c23_character_spelling_rejects_nonordinary_values() {
    use super::source_character_token;

    for token in [
        "''",
        "'AB'",
        "'''",
        "'\u{e9}'",
        "'\n'",
        "L'A'",
        "u8'A'",
        "65",
        r"'\'",
        r"'\8'",
        r"'\400'",
        r"'\0123'",
        r"'\x'",
        r"'\x+1'",
        r"'\x100'",
        r"'\xff'",
        r"'\x{41}'",
        r"'\x00000041'",
        r"'\e'",
        r"'\u041'",
        r"'\u00411'",
        r"'\u0080'",
        r"'\u00ff'",
    ] {
        assert_eq!(source_character_token(token.as_bytes()), None, "{token}");
    }
}

#[test]
fn c23_integer_spelling_binds_the_wasm32_normalized_type() {
    use super::source_integer_token;

    for (token, expected) in [
        ("0", "i32"),
        ("2147483647", "i32"),
        ("2147483648", "i64"),
        ("4294967295U", "u32"),
        ("4294967295L", "i64"),
        ("4294967295UL", "u32"),
        ("4294967296lu", "u64"),
        ("1L", "i32"),
        ("1LL", "i64"),
        ("1ULL", "u64"),
        ("9223372036854775807LL", "i64"),
        ("18446744073709551615uLL", "u64"),
        ("0x7fff'ffff", "i32"),
        ("0x80000000", "u32"),
        ("0xffffffffL", "u32"),
        ("0x1'0000'0000", "i64"),
        ("0x8000'0000'0000'0000", "u64"),
        ("0xffff'ffff'ffff'ffffLL", "u64"),
        ("0xffff'ffffLL", "i64"),
        ("037777777777", "u32"),
        ("040000000000", "i64"),
        ("0b111100U", "u32"),
        ("0B111'100llu", "u64"),
    ] {
        assert_eq!(
            source_integer_token(token.as_bytes()).map(|value| value.type_name),
            Some(expected),
            "{token}"
        );
    }
    for token in ["1lL", "1LlU", "9223372036854775808LL"] {
        assert!(source_integer_token(token.as_bytes()).is_none(), "{token}");
    }
}

#[test]
fn c23_integer_type_matrix_matches_pinned_wasm32() {
    use super::source_integer_token;

    let suffixes = ["", "U", "L", "UL", "LU", "LL", "ULL", "LLU"];
    let small = "i32 u32 i32 u32 u32 i64 u64 u64";
    let decimal_mid = "i64 u32 i64 u32 u32 i64 u64 u64";
    let other_mid = "u32 u32 u32 u32 u32 i64 u64 u64";
    let wide = "i64 u64 i64 u64 u64 i64 u64 u64";
    let decimal_high = "- u64 - u64 u64 - u64 u64";
    let other_high = "u64 u64 u64 u64 u64 u64 u64 u64";
    for (value, decimal, other) in [
        (0u64, small, small),
        (1, small, small),
        (2_147_483_647, small, small),
        (2_147_483_648, decimal_mid, other_mid),
        (4_294_967_295, decimal_mid, other_mid),
        (4_294_967_296, wide, wide),
        (9_223_372_036_854_775_807, wide, wide),
        (9_223_372_036_854_775_808, decimal_high, other_high),
        (u64::MAX, decimal_high, other_high),
    ] {
        for (digits, row) in [
            (format!("{value}"), decimal),
            (format!("0{value:o}"), other),
            (format!("0x{value:x}"), other),
            (format!("0b{value:b}"), other),
        ] {
            for (suffix, type_name) in
                suffixes.iter().zip(row.split_whitespace())
            {
                let spelling = format!("{digits}{suffix}");
                let actual = source_integer_token(spelling.as_bytes())
                    .map(|token| (token.value, token.type_name));
                let expected = (type_name != "-").then_some((value, type_name));
                assert_eq!(actual, expected, "{spelling}");
            }
        }
    }
}

fn switch_source_fixture() -> Result<Artifact, String> {
    let original = include_bytes!(
        "c-frontend/golden/unsigned_switch_guarded_live_input.json"
    );
    serde_json::from_slice(original).map_err(|error| error.to_string())
}

#[test]
fn source_scalar_gate_closes_unknown_nodes() -> Result<(), String> {
    use super::source_tokens_match;
    let mut artifact = switch_source_fixture()?;
    require(
        source_tokens_match(&artifact, SWITCH_SOURCE),
        "real switch tree refused",
    )?;
    let changed = artifact
        .nodes
        .iter_mut()
        .find(|node| node.kind == "constant-expression")
        .ok_or_else(|| String::from("no constant wrapper"))?;
    changed.kind = String::from("unrecognized-expression");
    require(
        !source_tokens_match(&artifact, SWITCH_SOURCE),
        "unknown node admitted",
    )
}

#[test]
fn source_scalar_gate_binds_constant_wrappers() -> Result<(), String> {
    use super::{
        source_constant_matches, source_node_matches, source_tokens_match,
    };
    let mut artifact = switch_source_fixture()?;
    let index = artifact
        .nodes
        .iter()
        .position(|node| node.kind == "constant-expression")
        .ok_or_else(|| String::from("no constant wrapper"))?;
    let wrapper = artifact
        .nodes
        .get(index)
        .ok_or_else(|| String::from("missing wrapper"))?;
    let literal = artifact
        .nodes
        .iter()
        .find(|node| node.parent == wrapper.id)
        .ok_or_else(|| String::from("missing literal"))?;
    require(
        source_constant_matches(wrapper, &[literal]),
        "real wrapper refused",
    )?;
    require(
        !source_constant_matches(wrapper, &[]),
        "missing child admitted",
    )?;
    require(
        !source_constant_matches(wrapper, &[literal, literal]),
        "duplicate children admitted",
    )?;
    require(
        !source_node_matches(SWITCH_SOURCE, literal, &[wrapper]),
        "literal with child admitted",
    )?;
    let changed = artifact
        .nodes
        .get_mut(index)
        .ok_or_else(|| String::from("missing wrapper"))?;
    changed.constant_integer = Some(String::from("1"));
    require(
        !source_tokens_match(&artifact, SWITCH_SOURCE),
        "different wrapper value admitted",
    )
}

#[test]
fn source_bound_literal_requires_same_original_source_bytes()
-> Result<(), String> {
    let mut source = SOURCE.to_vec();
    let site = source
        .windows(3)
        .position(|window| window == b"60U")
        .ok_or_else(|| String::from("missing source token"))?;
    *source
        .get_mut(site.saturating_add(1))
        .ok_or_else(|| String::from("invalid token extent"))? = b'1';
    require(
        matches!(
            canonical_guest_typed_ir_with_source(NORMALIZED, Some(&source)),
            Err(FrontendJsonError::Unsupported)
        ),
        "changed source bytes were admitted",
    )
}

#[test]
fn source_bound_local_reference_refuses_same_width_forgery()
-> Result<(), String> {
    let mut forged = fixture()?;
    let nodes = nodes_mut(&mut forged)?;
    let other = nodes
        .iter()
        .filter_map(|node| node.get("reference").and_then(Value::as_str))
        .find(|reference| reference.starts_with("b@"))
        .ok_or_else(|| String::from("missing b reference"))?
        .to_owned();
    let changed = nodes
        .iter_mut()
        .find(|node| {
            field_matches(node, "kind", "declaration-reference-expression")
                && node
                    .get("reference")
                    .and_then(Value::as_str)
                    .is_some_and(|reference| reference.starts_with("a@"))
        })
        .ok_or_else(|| String::from("missing a use site"))?;
    changed_field(changed, "reference", json!(other))?;
    refused(&forged)
}

#[test]
fn unary_operator_proof_requires_exact_spelling_and_operand_extent() {
    use super::source_unary_operator_matches;

    fn span(begin: u32, end: u32) -> Span {
        Span {
            begin: Position {
                byte: begin,
                column: begin.saturating_add(1),
                line: 1,
            },
            end: Position {
                byte: end,
                column: end.saturating_add(1),
                line: 1,
            },
        }
    }

    for (source, operator, begin, end) in [
        ("++a", "++", 2, 3),
        ("--a", "--", 2, 3),
        ("a++", "++", 0, 1),
        ("a--", "--", 0, 1),
        ("++ a", "++", 3, 4),
        ("-a", "-", 1, 2),
        ("!a", "!", 1, 2),
        ("~a", "~", 1, 2),
    ] {
        assert!(source_unary_operator_matches(
            source.as_bytes(),
            &span(0, u32::try_from(source.len()).unwrap_or(u32::MAX)),
            &span(begin, end),
            operator,
        ));
    }
    for (source, operator, begin, end, width) in [
        ("++a", "--", 2, 3, 3),
        ("a--", "++", 0, 1, 3),
        ("a!", "!", 0, 1, 2),
        ("++a++", "++", 2, 3, 5),
        ("++a", "++", 2, 2, 3),
        ("++a", "++", 2, 4, 4),
        (" a", "", 1, 2, 2),
        ("!a", "~", 1, 2, 2),
    ] {
        assert!(!source_unary_operator_matches(
            source.as_bytes(),
            &span(0, width),
            &span(begin, end),
            operator,
        ));
    }
    let mut forged = span(2, 3);
    forged.end.column = 99;
    assert!(!source_unary_operator_matches(
        b"++a",
        &span(0, 3),
        &forged,
        "++",
    ));
}

#[test]
fn identifier_proof_rejects_partial_and_wrong_source_tokens() {
    use super::source_identifier_matches;
    let source = b"a, ab, _item2, b";
    for (begin, end, name) in
        [(0, 1, "a"), (3, 5, "ab"), (7, 13, "_item2"), (15, 16, "b")]
    {
        assert!(source_identifier_matches(source, begin, end, name));
    }
    for (begin, end, name) in [
        (3, 4, "a"),
        (4, 5, "b"),
        (12, 13, "2"),
        (0, 1, "b"),
        (0, 0, ""),
        (15, 17, "b"),
    ] {
        assert!(!source_identifier_matches(source, begin, end, name));
    }
    for (candidate_source, begin, end, name) in [
        ("\u{e9}foo".as_bytes(), 2, 5, "foo"),
        ("foo\u{e9}".as_bytes(), 0, 3, "foo"),
        (b"foo\\u00e9".as_slice(), 0, 3, "foo"),
        (b"$foo".as_slice(), 1, 4, "foo"),
        (b"foo$".as_slice(), 0, 3, "foo"),
        (b"foo\\\nbar".as_slice(), 0, 3, "foo"),
    ] {
        assert!(
            !source_identifier_matches(candidate_source, begin, end, name),
            "accepted partial identifier {name:?} in {candidate_source:?}",
        );
    }
    assert!(!source_identifier_matches(
        "foo\u{e9}".as_bytes(),
        0,
        5,
        "foo\u{e9}",
    ));
    assert!(!source_identifier_matches(b"foo$", 0, 4, "foo$"));
    let bom_source = b"\xef\xbb\xbfitem";
    assert!(source_identifier_matches(bom_source, 3, 7, "item"));
}

#[test]
fn source_variable_proof_refuses_forged_declaration_identity()
-> Result<(), String> {
    use super::source_variable_name_extent;
    let mut artifact: Artifact = serde_json::from_slice(NORMALIZED)
        .map_err(|error| error.to_string())?;
    let variable = artifact
        .nodes
        .iter_mut()
        .find(|node| {
            node.kind == "variable-declaration"
                && node.name.as_deref() == Some("a")
        })
        .ok_or_else(|| String::from("missing a declaration"))?;
    require(
        source_variable_name_extent(SOURCE, variable).is_some(),
        "genuine declaration refused",
    )?;
    let symbol = variable
        .reference
        .as_deref()
        .ok_or_else(|| String::from("missing symbol"))?;
    let (_, offset) = symbol
        .rsplit_once('@')
        .ok_or_else(|| String::from("missing declaration offset"))?;
    variable.reference = Some(format!("b@{offset}"));
    variable.name = Some(String::from("b"));
    require(
        source_variable_name_extent(SOURCE, variable).is_none(),
        "forged declaration admitted",
    )
}

#[test]
fn compound_trivia_rejects_effects_and_uncertain_comments() {
    use super::source_compound_trivia;
    for trivia in [
        "",
        " ; \n\t",
        "// comment\r\n",
        "// command \\\n//   argument \\\n//   output\n",
        "// command \\\r\n\t// argument\r\n",
        "/* block */; // line\n",
        "/* ; ++a; */",
        "/* path C:\\source\\file.c */",
        "/* backslash\\ followed by text */",
        "/* literal slash\\*/",
        "// path C:\\source\\file.c\n",
        "// ordinary \\ text\r\n",
    ] {
        assert!(source_compound_trivia(trivia.as_bytes()));
    }
    for invalid in [
        "++a;",
        "/* */ putchar(0);",
        "// no newline",
        "/* unclosed",
        "// splice\\\n++a;",
        "// splice\\\n\n// unrelated\n",
        "// splice\\ \n// comment\n",
        "// splice\\\n/* block */\n",
        "// splice\\\n// unterminated",
        "/* splice\\\n */",
        "/* *\\ \n/ putchar(0); */",
        "/* *\\\r\n/ putchar(0); */",
        "/* *\\\t\r/ putchar(0); */",
        "// splice\\\t\n++a;",
        "// splice\\\x0b\r++a;",
        "#if 0\n",
    ] {
        assert!(!source_compound_trivia(invalid.as_bytes()));
    }
}

#[test]
fn closed_source_prefix_admits_only_trusted_header_lines() {
    use super::source_prefix_matches;
    for prefix in [
        "",
        "\u{feff}#include <stdio.h>\r\n",
        "/* license */\n # include /* note */ <stdio.h> // line\n",
        "/* same line */ #include <stdio.h>\n",
        "/* documentation\n continues */ #include <stdio.h>\n",
        "#include <stdlib.h>\r\n/* a\r\n */ /* b */ #include <stdio.h>\r\n",
        ";\n/* documentation\n continues */ #include <stdio.h>\n",
        "#include <stdio.h> // path C:\\src\n",
        "# /* before\n keyword */ include <stdio.h>\n",
        "#include /* before\n header */ <stdio.h>\n",
        "#include <stdio.h> /* after\n header */\n",
        "# /* a\r\n */ include /* b\r\n */ <stdio.h> /* c\r\n */ // d\r\n",
        "#include <string.h>\n#include <stdlib.h>\n#include <math.h>\n",
        "// #define inactive comment\n;\n",
        "// command \\\n// argument\n#include <stdio.h>\n",
    ] {
        assert!(
            source_prefix_matches(prefix.as_bytes(), prefix.len()).is_some(),
            "{prefix:?}"
        );
    }
    for prefix in [
        "#define putchar(x) putchar((x)+1)\n",
        "#undef EOF\n",
        "#if 0\n#endif\n",
        "#pragma once\n",
        "#include \"stdio.h\"\n",
        "#include <stdint.h>\n",
        "#include_next <stdio.h>\n",
        "#include <stdio.h> invalid\n",
        "#\ninclude <stdio.h>\n",
        "#include\n<stdio.h>\n",
        "#include <stdio.h> /* after\n */ #include <stdlib.h>\n",
        "#include <stdio.h> /* after\n */ invalid\n",
        "# /* before\n */ define UNUSED 1\n",
        "#include /* before\n */ <stdint.h>\n",
        "#include <stdio.h> /* after\n */",
        "#include /* splice\\\n */ <stdio.h>\n",
        "#include <stdio.h>\\\n",
        "#include <stdio.h> // splice\\\n",
        "; #include <stdio.h>\n",
        "; /* documentation\n continues */ #include <stdio.h>\n",
        "/* documentation\n */ ; /* second\n */ #include <stdio.h>\n",
        "/* splice\\\n */ #include <stdio.h>\n",
        "/* documentation\n */ #define UNUSED 1\n",
        "int putchar(int value) { return value; }\n",
        "%:include <stdio.h>\n",
        "#include <stdio.h>",
    ] {
        assert!(
            source_prefix_matches(prefix.as_bytes(), prefix.len()).is_none(),
            "{prefix:?}"
        );
    }
}

#[test]
fn source_translation_unit_refuses_unrepresented_trailing_tokens()
-> Result<(), String> {
    use super::source_translation_unit_matches;
    let artifact: Artifact = serde_json::from_slice(NORMALIZED)
        .map_err(|error| error.to_string())?;
    for tail in [
        "",
        "\n// terminal comment",
        "\n// terminal path C:\\",
        "\n// terminal path C:\\ ",
        "\n// path C:\\src",
        "\r\n/* complete */\n;",
    ] {
        let mut source = SOURCE.to_vec();
        source.extend_from_slice(tail.as_bytes());
        require(
            source_translation_unit_matches(&source, &artifact.nodes).is_some(),
            "genuine top-level trivia refused",
        )?;
    }
    for tail in [
        "\nint putchar(int value) { return value; }",
        "\n#define putchar(x) (x)",
        "\n#include <stdio.h>\n",
        "\n/* unterminated",
        "\n// line splice\\\n",
    ] {
        let mut source = SOURCE.to_vec();
        source.extend_from_slice(tail.as_bytes());
        require(
            source_translation_unit_matches(&source, &artifact.nodes).is_none(),
            "unrepresented top-level source accepted",
        )?;
    }
    Ok(())
}

#[test]
fn compound_coverage_refuses_a_dropped_statement() -> Result<(), String> {
    use super::source_compound_matches;
    let artifact: Artifact = serde_json::from_slice(NORMALIZED)
        .map_err(|error| error.to_string())?;
    let body = artifact
        .nodes
        .iter()
        .find(|node| node.kind == "compound-statement")
        .ok_or_else(|| String::from("missing compound"))?;
    let mut children = artifact
        .nodes
        .iter()
        .filter(|node| node.parent == body.id)
        .collect::<Vec<_>>();
    require(
        source_compound_matches(SOURCE, &body.span, &children),
        "genuine compound refused",
    )?;
    let _removed = children
        .pop()
        .ok_or_else(|| String::from("missing output"))?;
    require(
        !source_compound_matches(SOURCE, &body.span, &children),
        "omitted output was admitted",
    )
}

#[test]
fn leaf_statement_tokens_cannot_cover_an_effect() {
    use super::source_statement_token_matches;
    for (source, token, begin, end, expected) in [
        ("return;", "return", 0, 6, true),
        ("break;", "break", 0, 5, true),
        ("continue;", "continue", 0, 8, true),
        (";", ";", 0, 1, true),
        ("putchar(65);", "return", 0, 11, false),
        ("return 65;", "return", 0, 9, false),
        ("continue;", "break", 0, 8, false),
        ("0;", ";", 0, 1, false),
        ("return;", "return", 0, 12, false),
    ] {
        let span = Span {
            begin: Position {
                byte: begin,
                column: begin.saturating_add(1),
                line: 1,
            },
            end: Position {
                byte: end,
                column: end.saturating_add(1),
                line: 1,
            },
        };
        assert_eq!(
            source_statement_token_matches(
                source.as_bytes(),
                &span,
                token.as_bytes()
            ),
            expected,
            "{source}: {token}"
        );
    }
}

#[test]
fn void_header_binds_declaration_name_and_delimiters() {
    use super::source_void_header;
    for header in [
        "void emit(void) ",
        "void emit() ",
        "void/* comment */emit ( void )
",
        "void // comment
 emit(void) ",
    ] {
        assert_eq!(source_void_header(header.as_bytes(), "emit"), Some(()));
    }
    for header in [
        "void other(void) ",
        "void emitter(void) ",
        "voidemit(void) ",
        "int emit(void) ",
        "void emit(unsigned a) ",
        "void emit(void); ",
        "void emit(void) { putchar(65); ",
        "void /* unterminated emit(void) ",
    ] {
        assert_eq!(source_void_header(header.as_bytes(), "emit"), None);
    }
}

#[test]
fn source_bound_function_name_cannot_be_replaced() -> Result<(), String> {
    let mut forged = fixture()?;
    let function = nodes_mut(&mut forged)?
        .first_mut()
        .ok_or_else(|| String::from("missing function"))?;
    changed_field(function, "name", json!("different"))?;
    refused(&forged)
}

#[test]
fn source_bound_coordinates_cannot_be_shifted() -> Result<(), String> {
    use super::source_positions_match;
    let original: Artifact = serde_json::from_slice(NORMALIZED)
        .map_err(|error| error.to_string())?;
    require(
        source_positions_match(SOURCE, &original.nodes).is_some(),
        "genuine source coordinates refused",
    )?;
    for field in ["line", "column"] {
        let mut forged = fixture()?;
        for node in nodes_mut(&mut forged)? {
            let span = node
                .get_mut("span")
                .ok_or_else(|| String::from("missing source span"))?;
            for endpoint in ["begin", "end"] {
                let position = span
                    .get_mut(endpoint)
                    .ok_or_else(|| String::from("missing source position"))?;
                let coordinate = position
                    .get(field)
                    .and_then(Value::as_u64)
                    .and_then(|value| value.checked_add(1))
                    .ok_or_else(|| format!("invalid {field}"))?;
                changed_field(position, field, json!(coordinate))?;
            }
        }
        refused(&forged)?;
    }
    Ok(())
}

#[test]
fn source_bound_single_endpoint_cannot_lie() -> Result<(), String> {
    let mut forged = fixture()?;
    let node = nodes_mut(&mut forged)?
        .iter_mut()
        .find(|node| field_matches(node, "kind", "cast-expression"))
        .ok_or_else(|| String::from("missing implicit cast"))?;
    let position = node
        .get_mut("span")
        .and_then(|span| span.get_mut("begin"))
        .ok_or_else(|| String::from("missing source position"))?;
    let column = position
        .get("column")
        .and_then(Value::as_u64)
        .and_then(|value| value.checked_add(1))
        .ok_or_else(|| String::from("invalid column"))?;
    changed_field(position, "column", json!(column))?;
    refused(&forged)
}

#[test]
fn source_gap_proof_requires_complete_keywords_and_punctuation() {
    use super::source_gap_matches;
    for (source, start, end, tokens, expected) in [
        ("if (", 0, 4, "if (", true),
        ("if /* comment */(", 0, 17, "if (", true),
        ("; else", 0, 6, "; else", true),
        ("default:", 0, 8, "default :", true),
        ("if (a > ", 0, 8, "if (", false),
        ("while (", 0, 7, "if (", false),
        ("elseif", 0, 4, "else", false),
        ("xif (", 1, 5, "if (", false),
        ("case2U", 0, 4, "case", false),
        ("/* missing", 0, 10, "", false),
        ("// splice\\\n(", 0, 12, "(", false),
        ("()", 1, 0, "", false),
        ("()", 0, 3, "( )", false),
    ] {
        assert_eq!(
            source_gap_matches(source.as_bytes(), start, end, tokens).is_some(),
            expected,
            "{source}: {tokens}"
        );
    }
}

// Independent short physical spans isolate each lexical predicate from
// downstream AST-shape validation.
#[test]
fn binary_operator_proof_covers_the_outer_span() -> Result<(), String> {
    use super::source_binary_operator_matches;
    let source = b"a+b+c";
    let left = lexical_node("declaration-reference-expression", 2, 3)?;
    let right = lexical_node("declaration-reference-expression", 4, 5)?;
    let mut binary = lexical_node("binary-expression", 2, 5)?;
    binary.operation = Some(String::from("+"));
    require(
        source_binary_operator_matches(source, &binary, &[&left, &right]),
        "genuine binary refused",
    )?;
    binary.span.begin.byte = 0;
    binary.span.begin.column = 1;
    require(
        !source_binary_operator_matches(source, &binary, &[&left, &right]),
        "omitted binary prefix admitted",
    )
}

#[test]
fn cast_proof_covers_explicit_type_and_operand() -> Result<(), String> {
    use super::source_cast_matches;
    let source = b"(unsigned char)a";
    let operand = lexical_node("declaration-reference-expression", 15, 16)?;
    let mut cast = lexical_node("cast-expression", 0, 16)?;
    cast.type_name = Some(String::from("u8"));
    require(
        source_cast_matches(source, &cast, &[&operand]),
        "genuine explicit cast refused",
    )?;
    cast.type_name = Some(String::from("i32"));
    require(
        !source_cast_matches(source, &cast, &[&operand]),
        "false explicit cast type admitted",
    )?;
    cast.span = lexical_node("cast-expression", 15, 16)?.span;
    require(
        source_cast_matches(source, &cast, &[&operand]),
        "genuine implicit conversion refused",
    )
}

#[test]
fn scalar_long_spelling_preserves_width_and_signedness() -> Result<(), String> {
    use super::{source_cast_matches, source_scalar_type_matches};
    for (spelling, ty, expected) in [
        ("long", "i32", true),
        ("long signed int", "i32", true),
        ("int long signed", "i32", true),
        ("unsigned long", "u32", true),
        ("long /* note */ unsigned int", "u32", true),
        ("int long unsigned", "u32", true),
        ("long", "u32", false),
        ("unsigned long", "i32", false),
        ("unsigned long long", "u32", false),
        ("long long", "i32", false),
        ("volatile unsigned long", "u32", false),
        ("longlong", "i32", false),
        ("unsignedlong", "u32", false),
        ("unsigned unsigned long", "u32", false),
    ] {
        let extent =
            u32::try_from(spelling.len()).map_err(|error| error.to_string())?;
        if source_scalar_type_matches(spelling.as_bytes(), 0, extent, ty)
            .is_some()
            != expected
        {
            return Err(format!("declaration: {spelling:?}, {ty}"));
        }
        let source = format!("({spelling})a");
        let end =
            u32::try_from(source.len()).map_err(|error| error.to_string())?;
        let operand = lexical_node(
            "declaration-reference-expression",
            end.checked_sub(1).ok_or("operand offset")?,
            end,
        )?;
        let mut cast = lexical_node("cast-expression", 0, end)?;
        cast.type_name = Some(ty.to_owned());
        if source_cast_matches(source.as_bytes(), &cast, &[&operand])
            != expected
        {
            return Err(format!("cast: {spelling:?}, {ty}"));
        }
    }
    Ok(())
}

#[test]
fn call_proof_requires_complete_argument_delimiters() -> Result<(), String> {
    use super::source_call_matches;
    let source = b"putchar(a+b)";
    let call = lexical_node("call-expression", 0, 12)?;
    let callee = lexical_node("cast-expression", 0, 7)?;
    let argument = lexical_node("binary-expression", 8, 11)?;
    let truncated = lexical_node("declaration-reference-expression", 10, 11)?;
    require(
        source_call_matches(source, &call, &[&callee, &argument]),
        "genuine call refused",
    )?;
    require(
        !source_call_matches(source, &call, &[&callee, &truncated]),
        "truncated argument admitted",
    )?;
    require(
        !source_call_matches(source, &call, &[&callee]),
        "omitted argument admitted",
    )
}

#[test]
fn operator_token_must_not_split_a_longer_punctuator() {
    use super::source_operator_matches;

    for (source, begin, end, operator, expected) in [
        ("a+++b", 1, 3, "++", true),
        ("a+++b", 3, 4, "+", true),
        ("a+++b", 1, 2, "+", false),
        ("a + ++b", 1, 4, "+", true),
        ("a---b", 1, 2, "-", false),
        ("a>>=b", 1, 3, ">>", false),
        ("a>>=b", 1, 4, ">>=", true),
        ("a&&b", 1, 2, "&", false),
        ("a/*b", 1, 2, "/", false),
        ("a//b", 1, 2, "/", false),
        ("a / *b", 1, 4, "/", true),
        ("a<:b", 1, 2, "<", false),
        ("a%:b", 1, 2, "%", false),
        ("a!=b", 1, 2, "!", false),
    ] {
        assert_eq!(
            source_operator_matches(source.as_bytes(), begin, end, operator),
            expected,
            "{source}: {operator} at {begin}..{end}"
        );
    }
}

#[test]
fn operator_gap_accepts_complete_comments_only() {
    use super::source_operator_matches;

    for (source, operator, expected) in [
        ("a /* before */ + /* after */ b", "+", true),
        ("a + // continued\n b", "+", true),
        ("a // before\r\n + b", "+", true),
        ("a /* caf\u{e9} */ += b", "+=", true),
        ("a + /* unclosed b", "+", false),
        ("a + // no newline b", "+", false),
        ("a + /* text \\ */ b", "+", true),
        ("a + /* text \\\n */ b", "+", false),
        ("a + // path C:\\src\n b", "+", true),
        ("a + /* comment */ - b", "+", false),
        ("a + /* comment */ + b", "++", false),
        ("a /* comment */ + = b", "+=", false),
        ("a /* comment */ += b", "+", false),
        ("a /* comment */ b", "", false),
    ] {
        assert_eq!(
            source_operator_matches(
                source.as_bytes(),
                1,
                source.len().saturating_sub(1),
                operator,
            ),
            expected,
            "{source}: {operator}"
        );
    }
}

#[test]
fn source_expression_grouping_enforces_operator_precedence() {
    let additive_with_multiplicative_rhs = [
        expression_node(1, 0, "binary-expression", (Some("+"), 0..5)),
        expression_node(2, 1, "declaration-reference-expression", (None, 0..1)),
        expression_node(3, 1, "binary-expression", (Some("*"), 2..5)),
        expression_node(4, 3, "declaration-reference-expression", (None, 2..3)),
        expression_node(5, 3, "declaration-reference-expression", (None, 4..5)),
    ];
    assert!(expression_grouping_matches(
        &additive_with_multiplicative_rhs
    ));
}

#[test]
fn source_expression_grouping_enforces_left_associative_binary_operators() {
    let left_associative_subtraction = [
        expression_node(1, 0, "binary-expression", (Some("-"), 0..5)),
        expression_node(2, 1, "binary-expression", (Some("-"), 0..3)),
        expression_node(3, 2, "declaration-reference-expression", (None, 0..1)),
        expression_node(4, 2, "declaration-reference-expression", (None, 2..3)),
        expression_node(5, 1, "declaration-reference-expression", (None, 4..5)),
    ];
    assert!(expression_grouping_matches(&left_associative_subtraction));

    let forged_right_associative_subtraction = [
        expression_node(1, 0, "binary-expression", (Some("-"), 0..5)),
        expression_node(2, 1, "declaration-reference-expression", (None, 0..1)),
        expression_node(3, 1, "binary-expression", (Some("-"), 2..5)),
        expression_node(4, 3, "declaration-reference-expression", (None, 2..3)),
        expression_node(5, 3, "declaration-reference-expression", (None, 4..5)),
    ];
    assert!(!expression_grouping_matches(
        &forged_right_associative_subtraction
    ));

    let parenthesized_right_associative_subtraction = [
        expression_node(1, 0, "binary-expression", (Some("-"), 0..7)),
        expression_node(2, 1, "declaration-reference-expression", (None, 0..1)),
        expression_node(3, 1, "parenthesized-expression", (None, 2..7)),
        expression_node(4, 3, "binary-expression", (Some("-"), 3..6)),
        expression_node(5, 4, "declaration-reference-expression", (None, 3..4)),
        expression_node(6, 4, "declaration-reference-expression", (None, 5..6)),
    ];
    assert!(expression_grouping_matches(
        &parenthesized_right_associative_subtraction
    ));
}

#[test]
fn source_expression_grouping_enforces_right_associative_assignment() {
    let right_associative_assignment = [
        expression_node(1, 0, "binary-expression", (Some("="), 0..5)),
        expression_node(2, 1, "declaration-reference-expression", (None, 0..1)),
        expression_node(3, 1, "binary-expression", (Some("="), 2..5)),
        expression_node(4, 3, "declaration-reference-expression", (None, 2..3)),
        expression_node(5, 3, "declaration-reference-expression", (None, 4..5)),
    ];
    assert!(expression_grouping_matches(&right_associative_assignment));

    let forged_left_associative_assignment = [
        expression_node(1, 0, "binary-expression", (Some("="), 0..5)),
        expression_node(2, 1, "binary-expression", (Some("="), 0..3)),
        expression_node(3, 2, "declaration-reference-expression", (None, 0..1)),
        expression_node(4, 2, "declaration-reference-expression", (None, 2..3)),
        expression_node(5, 1, "declaration-reference-expression", (None, 4..5)),
    ];
    assert!(!expression_grouping_matches(
        &forged_left_associative_assignment
    ));
}

#[test]
fn source_expression_grouping_requires_parentheses_for_cast_and_call() {
    let unparenthesized_cast_operand = [
        expression_node(1, 0, "cast-expression", (None, 0..8)),
        expression_node(2, 1, "binary-expression", (Some("+"), 5..8)),
        expression_node(3, 2, "declaration-reference-expression", (None, 5..6)),
        expression_node(4, 2, "declaration-reference-expression", (None, 7..8)),
    ];
    assert!(!expression_grouping_matches(&unparenthesized_cast_operand));

    let parenthesized_cast_operand = [
        expression_node(1, 0, "cast-expression", (None, 0..10)),
        expression_node(2, 1, "parenthesized-expression", (None, 5..10)),
        expression_node(3, 2, "binary-expression", (Some("+"), 6..9)),
        expression_node(4, 3, "declaration-reference-expression", (None, 6..7)),
        expression_node(5, 3, "declaration-reference-expression", (None, 8..9)),
    ];
    assert!(expression_grouping_matches(&parenthesized_cast_operand));

    let unparenthesized_binary_callee = [
        expression_node(1, 0, "call-expression", (None, 0..7)),
        expression_node(2, 1, "binary-expression", (Some("+"), 0..3)),
        expression_node(3, 2, "declaration-reference-expression", (None, 0..1)),
        expression_node(4, 2, "declaration-reference-expression", (None, 2..3)),
        expression_node(5, 1, "declaration-reference-expression", (None, 5..6)),
    ];
    assert!(!expression_grouping_matches(&unparenthesized_binary_callee));

    let parenthesized_binary_callee = [
        expression_node(1, 0, "call-expression", (None, 0..7)),
        expression_node(2, 1, "parenthesized-expression", (None, 0..5)),
        expression_node(3, 2, "binary-expression", (Some("+"), 1..4)),
        expression_node(4, 3, "declaration-reference-expression", (None, 1..2)),
        expression_node(5, 3, "declaration-reference-expression", (None, 3..4)),
        expression_node(6, 1, "declaration-reference-expression", (None, 6..7)),
    ];
    assert!(expression_grouping_matches(&parenthesized_binary_callee));
}
