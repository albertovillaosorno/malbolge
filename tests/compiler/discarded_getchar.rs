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
//   - Pinned Clang signed-getchar source admission and EOF-unsafe output
//     refusal.
// - Must-Not:
//   - Treat signed EOF as an unconditional successful u8 byte.
// - Allows:
//   - Inputs: frozen C23 sources and pinned normalized frontend JSON.
//   - Outputs: canonical signed MCTI effects or deterministic Unsupported.
//   - Side effects: none.
// - Split-When:
//   - Source-authenticated signed-EOF output becomes independently executable.
// - Merge-When:
//   - The source byte-effect tests own every signed input/output projection.
// - Summary:
//   - Getchar discarded results preserve i32, while direct output refuses EOF.

use super::super::typed::{
    CastOp, Instruction, TypeDef, TypeId, ValueId, canonical_module,
};
use super::super::{
    Artifact, FrontendGuestMode, FrontendJsonError,
    canonical_guest_typed_ir_with_source, source_byte_echo as echo,
};

const SINGLE_SOURCE: &[u8] =
    include_bytes!("c-frontend/accepted/discarded_getchar_one.c");
const SINGLE_JSON: &[u8] =
    include_bytes!("c-frontend/golden/discarded_getchar_one.json");
const DOUBLE_SOURCE: &[u8] =
    include_bytes!("c-frontend/accepted/discarded_getchar_two.c");
const DOUBLE_JSON: &[u8] =
    include_bytes!("c-frontend/golden/discarded_getchar_two.json");
const DIRECT_OUTPUT_SOURCE: &[u8] =
    include_bytes!("c-frontend/accepted/direct_getchar_putchar_eof.c");
const DIRECT_OUTPUT_JSON: &[u8] =
    include_bytes!("c-frontend/golden/direct_getchar_putchar_eof.json");

fn require(condition: bool, message: &str) -> Result<(), String> {
    if condition {
        Ok(())
    } else {
        Err(message.to_owned())
    }
}

fn parse(bytes: &[u8]) -> Result<serde_json::Value, String> {
    serde_json::from_slice(bytes).map_err(|error| error.to_string())
}

fn encode(value: &serde_json::Value) -> Result<Vec<u8>, String> {
    serde_json::to_vec(value).map_err(|error| error.to_string())
}

fn ast_nodes(
    value: &mut serde_json::Value,
) -> Result<&mut Vec<serde_json::Value>, String> {
    value
        .get_mut("nodes")
        .and_then(serde_json::Value::as_array_mut)
        .ok_or_else(|| "missing AST nodes".to_owned())
}

fn set_field(
    node: &mut serde_json::Value,
    field: &str,
    value: serde_json::Value,
) -> Result<(), String> {
    let object = node
        .as_object_mut()
        .ok_or_else(|| "expected AST node object".to_owned())?;
    let _previous = object.insert(field.to_owned(), value);
    Ok(())
}

#[test]
fn discarded_getchar_is_signed_and_tracks_each_source_read()
-> Result<(), String> {
    for (source, json, count) in [
        (SINGLE_SOURCE, SINGLE_JSON, 1usize),
        (DOUBLE_SOURCE, DOUBLE_JSON, 2usize),
    ] {
        let (canonical, mode) =
            canonical_guest_typed_ir_with_source(json, Some(source)).map_err(
                |error| {
                    format!("discarded reads must execute at EOF: {error:?}")
                },
            )?;
        require(
            mode == FrontendGuestMode::DiscardedGetchar,
            "discarded mode changed",
        )?;
        let module = canonical_module(&canonical)
            .map_err(|error| format!("{error:?}"))?;
        let instructions = module
            .functions()
            .first()
            .and_then(|function| function.blocks().first())
            .ok_or_else(|| "missing entry block".to_owned())?
            .instructions();
        require(instructions.len() == count, "wrong discarded-read count")?;
        for (index, instruction) in instructions.iter().enumerate() {
            let Instruction::Getchar { result, type_id } =
                instruction.instruction()
            else {
                return Err(
                    "discarded i32 getchar became a byte input".to_owned()
                );
            };
            let ordinal =
                u32::try_from(index).map_err(|error| error.to_string())?;
            require(result.value() == ordinal, "wrong input result ordinal")?;
            require(
                module.types().iter().any(|entry| {
                    entry.id() == *type_id
                        && *entry.definition() == TypeDef::I32
                }),
                "getchar must return i32",
            )?;
            require(
                instruction.span().begin().line() == 2,
                "wrong source line",
            )?;
        }
    }
    Ok(())
}

#[test]
fn signed_getchar_source_rejects_stale_or_forged_frontend_evidence()
-> Result<(), String> {
    let mut changed_source = SINGLE_SOURCE.to_vec();
    let needle = b"getchar();";
    let index = changed_source
        .windows(needle.len())
        .position(|window| window == needle)
        .ok_or_else(|| "missing getchar spelling".to_owned())?;
    *changed_source
        .get_mut(index)
        .ok_or_else(|| "missing source byte".to_owned())? = b'G';
    require(
        matches!(
            canonical_guest_typed_ir_with_source(
                SINGLE_JSON,
                Some(&changed_source)
            ),
            Err(FrontendJsonError::Unsupported)
        ),
        "stale source admitted",
    )?;
    let mut forged = parse(SINGLE_JSON)?;
    let node = ast_nodes(&mut forged)?
        .get_mut(2)
        .ok_or_else(|| "missing call node".to_owned())?;
    set_field(node, "reference", serde_json::json!("external:putchar"))?;
    require(
        matches!(
            canonical_guest_typed_ir_with_source(
                &encode(&forged)?,
                Some(SINGLE_SOURCE)
            ),
            Err(FrontendJsonError::Unsupported)
        ),
        "forged call admitted",
    )
}

#[test]
fn standalone_put_get_requires_source_and_signed_conversion()
-> Result<(), String> {
    require(
        canonical_guest_typed_ir_with_source(DIRECT_OUTPUT_JSON, None)
            == Err(FrontendJsonError::Unsupported),
        "source-less direct signed output admitted",
    )?;
    let (canonical, mode) = canonical_guest_typed_ir_with_source(
        DIRECT_OUTPUT_JSON,
        Some(DIRECT_OUTPUT_SOURCE),
    )
    .map_err(|error| format!("{error:?}"))?;
    require(
        mode == FrontendGuestMode::SignedSingleEcho,
        "signed conversion mode missing",
    )?;
    let module =
        canonical_module(&canonical).map_err(|error| format!("{error:?}"))?;
    let [function] = module.functions() else {
        return Err("missing function".to_owned());
    };
    let [block] = function.blocks() else {
        return Err("missing block".to_owned());
    };
    let [read, cast, output] = block.instructions() else {
        return Err("missing effects".to_owned());
    };
    require(
        matches!(read.instruction(), Instruction::Getchar { result, type_id }
        if *result == ValueId::new(0) && *type_id == TypeId::new(0)),
        "wrong signed read",
    )?;
    require(
        matches!(cast.instruction(), Instruction::Cast {
            operation: CastOp::Truncate, result, type_id, value,
        } if *result == ValueId::new(1)
            && *type_id == TypeId::new(2) && *value == ValueId::new(0)),
        "wrong signed conversion",
    )?;
    require(
        matches!(output.instruction(), Instruction::ByteOutput { value }
            if *value == ValueId::new(1)),
        "wrong output SSA value",
    )
}

#[test]
fn signed_direct_eof_output_in_control_requires_its_own_conversion()
-> Result<(), String> {
    // Synthetic topology is only a refusal control, not source proof.
    for kind in [
        "for-statement",
        "while-statement",
        "do-statement",
        "if-statement",
    ] {
        let mut value = parse(DIRECT_OUTPUT_JSON)?;
        let nodes = ast_nodes(&mut value)?;
        let output = nodes
            .get_mut(2)
            .ok_or_else(|| "missing output node".to_owned())?;
        let mut wrapper = output.clone();
        set_field(&mut wrapper, "id", serde_json::json!(9u32))?;
        set_field(&mut wrapper, "parent", serde_json::json!(2u32))?;
        set_field(&mut wrapper, "kind", serde_json::json!(kind))?;
        set_field(&mut wrapper, "reference", serde_json::Value::Null)?;
        set_field(output, "parent", serde_json::json!(9u32))?;
        nodes.insert(2, wrapper);
        let encoded = encode(&value)?;
        require(
            direct_signed_output_refusal(&encoded),
            &format!("signed getchar escaped {kind} EOF guard"),
        )?;
        require(
            canonical_guest_typed_ir_with_source(
                &encoded,
                Some(DIRECT_OUTPUT_SOURCE),
            ) == Err(FrontendJsonError::Unsupported),
            "synthetic control admitted",
        )?;
    }
    require(
        direct_signed_output_refusal(DIRECT_OUTPUT_JSON),
        "standalone signed output requires EOF conversion",
    )
}

#[test]
fn signed_local_output_in_each_loop_kind_refuses_byte_only_projection()
-> Result<(), String> {
    // Genuine pinned-Clang ancestry supplies the local and its references;
    // only the loop kind changes for these refusal-only controls.
    const LOOP_JSON: &[u8] = include_bytes!(
        "c-frontend/golden/unsigned_conditional_live_input.json"
    );
    for kind in ["for-statement", "while-statement", "do-statement"] {
        let mut value = parse(LOOP_JSON)?;
        let node = ast_nodes(&mut value)?
            .iter_mut()
            .find(|node| {
                node.get("kind").and_then(serde_json::Value::as_str)
                    == Some("for-statement")
            })
            .ok_or_else(|| "missing for-loop node".to_owned())?;
        set_field(node, "kind", serde_json::json!(kind))?;
        require(
            counter_loop_refusal(&encode(&value)?),
            &format!("signed local escaped {kind} EOF guard"),
        )?;
    }
    let mut altered = parse(LOOP_JSON)?;
    let local = ast_nodes(&mut altered)?
        .iter_mut()
        .find(|node| {
            node.get("kind").and_then(serde_json::Value::as_str)
                == Some("variable-declaration")
                && node
                    .get("reference")
                    .and_then(serde_json::Value::as_str)
                    .is_some_and(|reference| reference.starts_with("current@"))
        })
        .ok_or_else(|| "missing current local".to_owned())?;
    set_field(local, "type", serde_json::json!("u8"))?;
    require(
        !counter_loop_refusal(&encode(&altered)?),
        "unsigned local is not signed EOF evidence",
    )
}

#[test]
fn signed_loop_local_nested_in_an_inner_scope_stays_eof_sensitive()
-> Result<(), String> {
    const LOOP_JSON: &[u8] = include_bytes!(
        "c-frontend/golden/unsigned_conditional_live_input.json"
    );
    // Move the genuine local and its three outputs into synthetic inner
    // scopes. These controls prove refusal, not admissible source topology.
    for inner_kind in ["if-statement", "switch-statement", "compound-statement"]
    {
        let mut value = parse(LOOP_JSON)?;
        let nodes = ast_nodes(&mut value)?;
        let body_index = nodes
            .iter()
            .position(|node| {
                node.get("id").and_then(serde_json::Value::as_u64) == Some(13)
            })
            .ok_or_else(|| "missing loop body".to_owned())?;
        let body = nodes
            .get_mut(body_index)
            .ok_or_else(|| "missing indexed loop body".to_owned())?;
        let mut wrapper = body.clone();
        set_field(&mut wrapper, "kind", serde_json::json!(inner_kind))?;
        set_field(&mut wrapper, "id", serde_json::json!(41u32))?;
        set_field(&mut wrapper, "parent", serde_json::json!(3u32))?;
        set_field(body, "parent", serde_json::json!(41u32))?;
        nodes.insert(body_index, wrapper);
        require(
            counter_loop_refusal(&encode(&value)?),
            &format!(
                "signed loop local inside {inner_kind} evaded EOF refusal"
            ),
        )?;
    }
    Ok(())
}

fn direct_signed_output_refusal(bytes: &[u8]) -> bool {
    let Ok(artifact) = serde_json::from_slice::<Artifact>(bytes) else {
        return false;
    };
    let nodes = &artifact.nodes;
    let index = nodes.iter().map(|node| (node.id, node)).collect();
    echo::is_unchecked_direct_signed_output(nodes, &index)
}

fn counter_loop_refusal(bytes: &[u8]) -> bool {
    let Ok(artifact) = serde_json::from_slice::<Artifact>(bytes) else {
        return false;
    };
    let nodes = &artifact.nodes;
    let index = nodes.iter().map(|node| (node.id, node)).collect();
    echo::is_unchecked_counter_loop_signed_eof_output(nodes, &index)
}

// The structural refusal walker may encounter malformed parent links. A
// cycle cannot extend its configured depth, and an absent parent terminates
// the chain without treating a fabricated ancestor as source evidence.
#[test]
fn signed_eof_parent_walk_is_bounded_on_missing_and_cyclic_links()
-> Result<(), String> {
    let mut artifact: Artifact = serde_json::from_slice(DIRECT_OUTPUT_JSON)
        .map_err(|error| error.to_string())?;
    let [function, body, ..] = artifact.nodes.as_mut_slice() else {
        return Err("direct-output fixture has no function/body".to_owned());
    };
    let body_id = body.id;
    let function_id = function.id;
    body.parent = body_id;
    let index = artifact.nodes.iter().map(|node| (node.id, node)).collect();
    let cycle: Vec<u32> = echo::parent_ids(&index, body_id, 16).collect();
    if cycle != vec![body_id; 16] {
        return Err("cycle exceeded its depth".to_owned());
    }
    if echo::parent_ids(&index, body_id, 0).count() != 0 {
        return Err("zero depth produced a parent".to_owned());
    }
    if !echo::is_unchecked_direct_signed_output(&artifact.nodes, &index) {
        return Err(
            "outer parent cycle hid the direct signed output".to_owned()
        );
    }
    let [_, restored_body, ..] = artifact.nodes.as_mut_slice() else {
        return Err("direct-output fixture lost its body".to_owned());
    };
    restored_body.parent = function_id;
    let restored_index =
        artifact.nodes.iter().map(|node| (node.id, node)).collect();
    let parents: Vec<u32> =
        echo::parent_ids(&restored_index, body_id, 16).collect();
    if parents != vec![body_id, function_id, 0] {
        return Err("missing root link did not terminate".to_owned());
    }
    let input = artifact
        .nodes
        .iter_mut()
        .find(|node| node.reference.as_deref() == Some("external:getchar"))
        .ok_or_else(|| "missing signed input".to_owned())?;
    input.parent = input.id;
    let cyclic_index =
        artifact.nodes.iter().map(|node| (node.id, node)).collect();
    if echo::is_unchecked_direct_signed_output(&artifact.nodes, &cyclic_index) {
        return Err("input cycle fabricated an output ancestor".to_owned());
    }
    if !echo::refuses_unchecked_signed_eof(DIRECT_OUTPUT_JSON, None) {
        return Err("standalone signed output must still refuse".to_owned());
    }
    if echo::refuses_unchecked_signed_eof(b"not JSON", None) {
        return Err("malformed JSON is not an EOF proof".to_owned());
    }
    Ok(())
}
