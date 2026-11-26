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
//   - Bounded Clang source-bound parenthesis chains around putchar constants.
// - Must-Not:
//   - Infer arithmetic, decode source token spellings, or bypass guest
//     verification.
// - Allows:
//   - Inputs: exact pinned Clang nested-argument semantic preorders.
//   - Outputs: typed source spans, normative guest bytes or strict rejection.
//   - Side effects: none beyond isolated in-process guest VM execution.
// - Split-When:
//   - General C expression lowering replaces source-bound argument admission.
// - Merge-When:
//   - One source-to-guest integration suite owns these exact wrapper cases.
// - Summary:
//   - Parenthesized C literals retain their signed-byte effects in guest code.
// - Description:
//   - Exact ancestor, constant, type, token and delimiter spans are required.
// - Usage:
//   - cargo test -p malbolge-c-frontend-json-adapter --test
//     normalized_parenthesized_output
// - Defaults:
//   - Native Clang is independently exercised by the corresponding Python test.

//! Strict parenthesized Clang argument projections with real Malbolge
//! execution.

#[path = "../../typed-echo-adapter/composition/lib.rs"]
pub mod adapter;

use malbolge::{ProfileMachine, RunOutcome, target_profile};
use malbolge_c_frontend_json_adapter::{
    FrontendGuestMode, canonical_guest_typed_ir, typed,
};
use serde as _;
use serde_json::{Value, json};

fn span(begin: u32, end: u32) -> Value {
    json!({"begin":{"byte":begin,"line":2,"column":begin.saturating_sub(18)},
           "end":{"byte":end,"line":2,"column":end.saturating_sub(18)}})
}

fn initial_nodes(body_end: u32, call_end: u32) -> Vec<Value> {
    vec![
        json!({"id":1u32,"parent":0u32,"kind":"function-declaration","span":span(19,body_end),

               "name":"emit","type":"fn()->void","definition":"definition",
               "inline_specified":false,"linkage":"external",
               "storage_class":"none"}),
        json!({"id":2u32,"parent":1u32,"kind":"compound-statement",
               "span":span(35,body_end)}),
        json!({"id":3u32,"parent":2u32,"kind":"call-expression",
               "span":span(37,call_end),
               "type":"i32","reference":"external:putchar"}),
        json!({"id":4u32,"parent":3u32,"kind":"cast-expression",
               "span":span(37,44),
               "type":"ptr(fn(i32)->i32)","operation":"function-to-pointer"}),
        json!({"id":5u32,"parent":4u32,"kind":"declaration-reference-expression",
               "span":span(37,44),"type":"fn(i32)->i32","reference":"external:putchar"}),
    ]
}

// Generated positions and semantic node relationships match pinned Clang's
// `putchar(((65)))`, `putchar((+65))`, `putchar((-191))`, `putchar((65u))`.
#[expect(
    clippy::arithmetic_side_effects,
    reason = "synthetic checked source offsets"
)]
fn input(
    parentheses: u32,
    sign: Option<&str>,
    digits: &str,
    suffix: &str,
) -> Value {
    let unsigned = suffix == "u";
    let evaluated = if sign == Some("-") && digits != "0" {
        format!("-{digits}")
    } else {
        digits.to_owned()
    };
    let value_type = if unsigned {
        "u32"
    } else {
        "i32"
    };
    let leaf_start = 45 + parentheses + u32::from(sign.is_some());
    let leaf_end = leaf_start
        + u32::try_from(digits.len() + suffix.len()).unwrap_or_default();
    let arg_end = leaf_end + parentheses;
    let call_end = arg_end + 1;
    let body_end = call_end + 3;
    let mut nodes = initial_nodes(body_end, call_end);
    let mut parent = 3u32;
    let mut id = 6u32;
    if unsigned {
        nodes.push(json!({"id":id,"parent":parent,"kind":"cast-expression",
                          "span":span(45,arg_end),"type":"i32",
                          "operation":"integral-cast","constant_integer":evaluated}));
        parent = id;
        id += 1;
    }
    for index in 0..parentheses {
        nodes.push(
            json!({"id":id,"parent":parent,"kind":"parenthesized-expression",
                          "span":span(45+index,arg_end-index),"type":value_type,
                          "constant_integer":evaluated}),
        );
        parent = id;
        id += 1;
    }
    if let Some(operation) = sign {
        nodes.push(json!({"id":id,"parent":parent,"kind":"unary-expression",
                          "span":span(leaf_start-1,leaf_end),"type":"i32",
                          "operation":operation,"constant_integer":evaluated}));
        parent = id;
        id += 1;
    }
    nodes.push(json!({"id":id,"parent":parent,"kind":"integer-literal",
                      "span":span(leaf_start,leaf_end),"type":value_type,
                      "constant_integer":digits,"literal":digits}));
    json!({
        "schema_version":1,"artifact_id":"malbolge-c-frontend-v1",
        "clang":{"version":"22.1.8","target":"wasm32-unknown-unknown",
                 "language":"c23"},
        "profile":{"abi_id":"malbolge-c32-v1","target_profile":"malbolge-2026"},
        "source":{"id":"parentheses.c","sha256":
            "a89c18405bc20022ede681f378721e9ba71298fd250b2841417bfe1a01a43009"},
        "nodes":nodes
    })
}

// Move the one source sign before the parentheses without modifying the
// literal leaf offsets. This models pinned Clang for `-(191)` and `+((65))`.
#[expect(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    reason = "bounded synthetic normalized nodes"
)]
fn outer_sign_input(parentheses: u32, sign: &str, digits: &str) -> Value {
    let mut source = input(parentheses, Some(sign), digits, "");
    source["nodes"][5]["kind"] = json!("unary-expression");
    source["nodes"][5]["operation"] = json!(sign);
    let argument_end =
        46 + parentheses * 2 + u32::try_from(digits.len()).unwrap_or_default();
    for index in 1..=parentheses {
        let begin = 45 + index;
        let end = argument_end - index + 1;
        let node = &mut source["nodes"]
            [5 + usize::try_from(index).unwrap_or_default()];
        node["kind"] = json!("parenthesized-expression");
        drop(
            node.as_object_mut()
                .and_then(|fields| fields.remove("operation")),
        );
        node["constant_integer"] = json!(digits);
        node["span"]["begin"]["byte"] = json!(begin);
        node["span"]["begin"]["column"] = json!(begin - 18);
        node["span"]["end"]["byte"] = json!(end);
        node["span"]["end"]["column"] = json!(end - 18);
    }
    source
}

fn encode(source: &Value) -> Result<Vec<u8>, String> {
    serde_json::to_vec(source).map_err(|error| error.to_string())
}

fn assert_guest(
    source: &Value,
    expected_span: (u32, u32),
) -> Result<(), String> {
    let profile =
        target_profile("malbolge-2026").ok_or("missing current profile")?;
    let (wire, mode) = canonical_guest_typed_ir(&encode(source)?)
        .map_err(|error| format!("{source} rejected: {error:?}"))?;
    if mode != FrontendGuestMode::SeededByteLiteral {
        return Err(format!("unexpected guest mode: {mode:?}"));
    }
    let module = typed::canonical_module(&wire)
        .map_err(|error| format!("canonical typed IR: {error:?}"))?;
    let located = module
        .functions()
        .first()
        .and_then(|function| function.blocks().first())
        .and_then(|block| block.instructions().first())
        .ok_or("missing source constant")?;
    if !matches!(
        located.instruction(),
        typed::Instruction::ConstantInteger { constant, .. }
            if constant.bit_width() == 8 && constant.little_endian() == [65]
    ) {
        return Err(format!(
            "unexpected source constant: {:?}",
            located.instruction()
        ));
    }
    let actual_span =
        (located.span().begin().byte(), located.span().end().byte());
    if actual_span != expected_span {
        return Err(format!(
            "source span {actual_span:?}, expected {expected_span:?}"
        ));
    }
    let guest =
        adapter::compile_canonical_typed_rotated_byte_literal(&wire, profile)
            .map_err(|error| format!("guest compilation: {error:?}"))?;
    let mut vm = ProfileMachine::from_source(
        profile,
        guest.layout().source(),
        Vec::new(),
    )
    .map_err(|error| format!("guest load: {error:?}"))?;
    if !matches!(
        vm.run(guest.layout().executed_code_positions().len()),
        Ok(RunOutcome::Terminated { .. })
    ) {
        return Err("guest did not terminate within its exact bound".into());
    }
    if vm.output() != b"A" {
        return Err(format!("unexpected guest output: {:?}", vm.output()));
    }
    Ok(())
}

#[test]
fn nested_source_constants_execute_as_single_guest_a() -> Result<(), String> {
    for (parens, sign, digits, suffix, expected_span) in [
        (3, None, "65", "", (48, 50)),
        (1, Some("+"), "65", "", (46, 49)),
        (2, Some("-"), "191", "", (47, 51)),
        (2, None, "65", "u", (47, 50)),
        (3, Some("+"), "65", "", (48, 51)),
    ] {
        assert_guest(&input(parens, sign, digits, suffix), expected_span)?;
    }
    Ok(())
}

#[test]
fn outer_signed_parentheses_execute_with_proven_source_span()
-> Result<(), String> {
    for (parentheses, sign, digits, expected_end) in
        [(1, "-", "191", 51), (2, "+", "65", 52)]
    {
        assert_guest(
            &outer_sign_input(parentheses, sign, digits),
            (45, expected_end),
        )?;
    }
    Ok(())
}

fn reject(source: &Value, label: &str) -> Result<(), String> {
    if canonical_guest_typed_ir(&encode(source)?).is_ok() {
        return Err(format!("unexpected admission: {label}"));
    }
    Ok(())
}

fn reject_mutation(
    source: &Value,
    pointer: &str,
    value: Value,
) -> Result<(), String> {
    let mut changed = source.clone();
    let field = changed
        .pointer_mut(pointer)
        .ok_or_else(|| format!("missing mutation field: {pointer}"))?;
    *field = value;
    reject(&changed, pointer)
}

#[test]
fn forged_or_unbounded_wrapper_nodes_reject() -> Result<(), String> {
    let valid = input(2, Some("-"), "191", "");
    for (pointer, value) in [
        ("/nodes/5/constant_integer", json!("191")),
        ("/nodes/6/parent", json!(3u32)),
        ("/nodes/6/span/end/byte", json!(51u32)),
        ("/nodes/7/operation", json!("~")),
    ] {
        reject_mutation(&valid, pointer, value)?;
    }
    let outer = outer_sign_input(1, "-", "191");
    for (pointer, value) in [
        ("/nodes/6/constant_integer", json!("-191")),
        ("/nodes/5/operation", json!("~")),
        ("/nodes/6/span/begin/byte", json!(45u32)),
    ] {
        reject_mutation(&outer, pointer, value)?;
    }
    reject(&input(4, None, "65", ""), "wrapper depth")?;
    reject_mutation(
        &input(2, None, "65", "u"),
        "/nodes/5/operation",
        json!("floating-cast"),
    )
}
