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
//   - Explicit normalized Clang JSON-to-verified-Malbolge process handoff.
// - Must-Not:
//   - Claim direct C parsing or skip canonical typed/backend verification.
// - Allows:
//   - Inputs: bounded normalized JSON stdin and an explicit trusted backend.
//   - Outputs: verified graphical `.malbolge` through that backend only.
//   - Side effects: one child process and backend-owned artifact publication.
// - Split-When:
//   - Native C frontend process orchestration gains its own admitted boundary.
// - Merge-When:
//   - The complete C compiler composes the same typed/backend verification.
// - Summary:
//   - Connects Clang JSON through MCTI to the existing real VM publisher.
// - Description:
//   - The backend controls atomic no-clobber publication and final VM replay.
// - Usage:
//   - `c2malbolge_json --layout-backend BIN --output FILE [--capsule]`.
// - Defaults:
//   - No artifact is created when JSON admission or backend execution fails.
//

//! Explicit stdin-normalized C JSON to verified guest artifact composition.

use std::env;
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{self, Read as _, Write as _};
use std::path::Path;
use std::process::{Command, ExitCode, Stdio};

#[cfg(test)]
use malbolge as _;
use malbolge_c_frontend_json_adapter::{
    FrontendGuestMode, FrontendJsonError, canonical_guest_typed_ir_with_source,
    first_unlowered_c_node, typed_cfg_adapter as prelink,
};
use serde as _;
use serde_json as _;

const USAGE: &str = concat!(
    "expected --layout-backend BIN --output FILE ",
    "[--source C] [--capsule]",
);
const MAX_JSON_BYTES: u64 = 1_048_576;
const MAX_SOURCE_BYTES: u64 = 64 * 1024 * 1024;

const MODE_ARGUMENTS: [(FrontendGuestMode, &str); 62] = [
    (
        FrontendGuestMode::BoundedStaticLiteralStream,
        "--bounded-static-literal-stream",
    ),
    (FrontendGuestMode::AdjacentEcho, ""),
    (FrontendGuestMode::DiscardedGetchar, "--discarded-getchar"),
    (
        FrontendGuestMode::DiscardedInputLiteral,
        "--discarded-input-literal",
    ),
    (
        FrontendGuestMode::SignedClusterEcho,
        "--signed-cluster-echo",
    ),
    (FrontendGuestMode::SignedDoubleEcho, "--signed-double-echo"),
    (FrontendGuestMode::SignedSavedEcho, "--signed-saved-echo"),
    (FrontendGuestMode::SignedSecondEcho, "--signed-second-echo"),
    (FrontendGuestMode::SignedSingleEcho, "--signed-single-echo"),
    (FrontendGuestMode::TwoReadEofBranch, "--two-read-eof-branch"),
    (FrontendGuestMode::LatestRead, "--latest-byte-trace"),
    (FrontendGuestMode::EmptyVoid, "--empty-void"),
    (
        FrontendGuestMode::InitialZeroOutput,
        "--initial-zero-output",
    ),
    (
        FrontendGuestMode::SeededByteLiteral,
        "--seeded-byte-literal",
    ),
    (FrontendGuestMode::ZeroThenLiteral, "--zero-then-literal"),
    (
        FrontendGuestMode::DistinctLiteralPair,
        "--distinct-literal-pair",
    ),
    (
        FrontendGuestMode::DistinctLiteralTriple,
        "--distinct-literal-triple",
    ),
    (
        FrontendGuestMode::DistinctLiteralQuad,
        "--distinct-literal-quad",
    ),
    (
        FrontendGuestMode::DistinctLiteralQuint,
        "--distinct-literal-quint",
    ),
    (
        FrontendGuestMode::DistinctLiteralSix,
        "--distinct-literal-six",
    ),
    (
        FrontendGuestMode::DistinctLiteralSeven,
        "--distinct-literal-seven",
    ),
    (
        FrontendGuestMode::DistinctLiteralEight,
        "--distinct-literal-eight",
    ),
    (
        FrontendGuestMode::DistinctLiteralNine,
        "--distinct-literal-nine",
    ),
    (
        FrontendGuestMode::DistinctLiteralTen,
        "--distinct-literal-ten",
    ),
    (
        FrontendGuestMode::DistinctLiteralEleven,
        "--distinct-literal-eleven",
    ),
    (
        FrontendGuestMode::DistinctLiteralTwelve,
        "--distinct-literal-twelve",
    ),
    (
        FrontendGuestMode::DistinctLiteralThirteen,
        "--distinct-literal-thirteen",
    ),
    (
        FrontendGuestMode::DistinctLiteralFourteen,
        "--distinct-literal-fourteen",
    ),
    (
        FrontendGuestMode::DistinctLiteralFifteen,
        "--distinct-literal-fifteen",
    ),
    (
        FrontendGuestMode::DistinctLiteralSixteen,
        "--distinct-literal-sixteen",
    ),
    (
        FrontendGuestMode::DistinctLiteralSeventeen,
        "--distinct-literal-seventeen",
    ),
    (
        FrontendGuestMode::DistinctLiteralEighteen,
        "--distinct-literal-eighteen",
    ),
    (
        FrontendGuestMode::DistinctLiteralNineteen,
        "--distinct-literal-nineteen",
    ),
    (
        FrontendGuestMode::DistinctLiteralTwenty,
        "--distinct-literal-twenty",
    ),
    (
        FrontendGuestMode::DistinctLiteralTwentyOne,
        "--distinct-literal-twenty-one",
    ),
    (
        FrontendGuestMode::DistinctLiteralTwentyTwo,
        "--distinct-literal-twenty-two",
    ),
    (
        FrontendGuestMode::DistinctLiteralTwentyThree,
        "--distinct-literal-twenty-three",
    ),
    (
        FrontendGuestMode::DistinctLiteralTwentyFour,
        "--distinct-literal-twenty-four",
    ),
    (
        FrontendGuestMode::DistinctLiteralTwentyFive,
        "--distinct-literal-twenty-five",
    ),
    (
        FrontendGuestMode::DistinctLiteralTwentySix,
        "--distinct-literal-twenty-six",
    ),
    (
        FrontendGuestMode::DistinctLiteralTwentySeven,
        "--distinct-literal-twenty-seven",
    ),
    (
        FrontendGuestMode::DistinctLiteralTwentyEight,
        "--distinct-literal-twenty-eight",
    ),
    (
        FrontendGuestMode::DistinctLiteralTwentyNine,
        "--distinct-literal-twenty-nine",
    ),
    (
        FrontendGuestMode::DistinctLiteralThirty,
        "--distinct-literal-thirty",
    ),
    (
        FrontendGuestMode::DistinctLiteralThirtyOne,
        "--distinct-literal-thirty-one",
    ),
    (
        FrontendGuestMode::DistinctLiteralThirtyTwo,
        "--distinct-literal-thirty-two",
    ),
    (
        FrontendGuestMode::DistinctLiteralThirtyThree,
        "--distinct-literal-thirty-three",
    ),
    (
        FrontendGuestMode::DistinctLiteralThirtyFour,
        "--distinct-literal-thirty-four",
    ),
    (
        FrontendGuestMode::DistinctLiteralThirtyFive,
        "--distinct-literal-thirty-five",
    ),
    (
        FrontendGuestMode::DistinctLiteralThirtySix,
        "--distinct-literal-thirty-six",
    ),
    (
        FrontendGuestMode::DistinctLiteralThirtySeven,
        "--distinct-literal-thirty-seven",
    ),
    (
        FrontendGuestMode::DistinctLiteralThirtyEight,
        "--distinct-literal-thirty-eight",
    ),
    (
        FrontendGuestMode::DistinctLiteralThirtyNine,
        "--distinct-literal-thirty-nine",
    ),
    (
        FrontendGuestMode::DistinctLiteralForty,
        "--distinct-literal-forty",
    ),
    (
        FrontendGuestMode::DistinctLiteralFortyOne,
        "--distinct-literal-forty-one",
    ),
    (
        FrontendGuestMode::DistinctLiteralFortyTwo,
        "--distinct-literal-forty-two",
    ),
    (
        FrontendGuestMode::DistinctLiteralFortyThree,
        "--distinct-literal-forty-three",
    ),
    (
        FrontendGuestMode::DistinctLiteralFortyFour,
        "--distinct-literal-forty-four",
    ),
    (
        FrontendGuestMode::DistinctLiteralFortyFive,
        "--distinct-literal-forty-five",
    ),
    (
        FrontendGuestMode::DistinctLiteralFortySix,
        "--distinct-literal-forty-six",
    ),
    (
        FrontendGuestMode::DistinctLiteralFortySeven,
        "--distinct-literal-forty-seven",
    ),
    (
        FrontendGuestMode::DistinctLiteralFortyEight,
        "--distinct-literal-forty-eight",
    ),
];

type SourceWitness = Result<Option<Vec<u8>>, String>;

struct Arguments {
    backend: OsString,
    capsule: bool,
    output: OsString,
    source: Option<OsString>,
}

fn parse_args() -> Result<Arguments, &'static str> {
    let args = env::args_os().skip(1).collect::<Vec<_>>();
    let [backend_arg, backend, output_arg, output, rest @ ..] = args.as_slice()
    else {
        return Err(USAGE);
    };
    if backend_arg != OsStr::new("--layout-backend")
        || output_arg != OsStr::new("--output")
    {
        return Err(USAGE);
    }
    let (source, capsule) = match rest {
        [] => (None, false),
        [flag] if flag == OsStr::new("--capsule") => (None, true),
        [flag, name] if flag == OsStr::new("--source") => {
            (Some(name.clone()), false)
        },
        [flag, name, capsule]
            if flag == OsStr::new("--source")
                && capsule == OsStr::new("--capsule") =>
        {
            (Some(name.clone()), true)
        },
        _ => {
            return Err(USAGE);
        },
    };
    Ok(Arguments {
        backend: backend.clone(),
        capsule,
        output: output.clone(),
        source,
    })
}

fn read_source_witness(name: Option<&OsString>) -> SourceWitness {
    let Some(source_name) = name else {
        return Ok(None);
    };
    let path = Path::new(source_name);
    let file = File::open(path)
        .map_err(|error| format!("cannot open C source witness: {error}"))?;
    let metadata = file
        .metadata()
        .map_err(|error| format!("cannot inspect C source witness: {error}"))?;
    if !metadata.is_file() || metadata.len() > MAX_SOURCE_BYTES {
        return Err(
            "C source witness must be a regular file of at most 64 MiB"
                .to_owned(),
        );
    }
    let mut bytes = Vec::new();
    let _read = file
        .take(MAX_SOURCE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("cannot read C source witness: {error}"))?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_SOURCE_BYTES {
        return Err("C source witness exceeds the 64 MiB bound".to_owned());
    }
    Ok(Some(bytes))
}

fn read_normalized_stdin() -> Result<Vec<u8>, String> {
    let mut input = Vec::new();
    let _read = io::stdin()
        .lock()
        .take(MAX_JSON_BYTES + 1)
        .read_to_end(&mut input)
        .map_err(|error| {
            format!("cannot read normalized JSON stdin: {error}")
        })?;
    Ok(input)
}

fn canonical_projection(
    input: &[u8],
    source_witness: Option<&[u8]>,
) -> Result<malbolge_c_frontend_json_adapter::CanonicalGuestProjection, String>
{
    canonical_guest_typed_ir_with_source(input, source_witness).map_err(
        |error| {
            if error == FrontendJsonError::Unsupported
                && let Some(node) = first_unlowered_c_node(input)
            {
                return format!(
                    concat!(
                        "normalized frontend rejected: {:?}; ",
                        "unlowered C {} at {}:{} (node {})"
                    ),
                    error, node.kind, node.line, node.column, node.id
                );
            }
            format!("normalized frontend rejected: {error:?}")
        },
    )
}

fn dynamic_checksum_diagnostic(typed: &[u8]) -> Result<String, String> {
    // The validated source-derived typed wire is the only authority
    // for this symbolic CFG; neither stdin nor SSA phi edges may be
    // supplied by the host. No target image may be published here.
    let unlinked = prelink::prepare_canonical_dynamic_cfg(typed)
        .map_err(|error| format!("symbolic ternary CFG rejected: {error:?}"))?;
    let blocks = unlinked.operation_blocks.len();
    let operations: usize = unlinked
        .operation_blocks
        .iter()
        .map(|block| block.instructions.len())
        .sum();
    let phi_edges = unlinked.phi_edges.len();
    let phi_moves: usize = unlinked
        .phi_edges
        .iter()
        .map(|edge| edge.simultaneous.len())
        .sum();
    let frame_words: u32 = unlinked
        .state_frames
        .iter()
        .map(|frame| frame.total_words)
        .sum();
    // Exact source-typed operation widths and every parallel
    // predecessor copy now determine a necessary physical code
    // capacity. This is not encoded or executable Malbolge.
    let minimum_code_cells =
        prelink::state_relocation::source_locked_cfg_minimum_code_cells(typed)
            .map_err(|error| {
                format!("source-locked CFG code bound rejected: {error:?}")
            })?;
    Ok(format!(
        concat!(
            "target lowering rejected: dynamic EOF checksum CFG is ",
            "unlinked; source-backed prelink has {blocks} blocks, ",
            "{operations} operations, {phi_edges} phi edges, ",
            "{phi_moves} phi moves, and {frame_words} reserved ",
            "guest words; minimum {minimum_code_cells} guest code ",
            "cells (unlinked lower bound); missing physical guest ",
            "operations, ",
            "parallel phi writes, branching and EOF loop",
        ),
        blocks = blocks,
        operations = operations,
        phi_edges = phi_edges,
        phi_moves = phi_moves,
        frame_words = frame_words,
        minimum_code_cells = minimum_code_cells,
    ))
}

fn mode_argument(
    mode: FrontendGuestMode,
    typed: &[u8],
) -> Result<&'static str, String> {
    if mode == FrontendGuestMode::DynamicEofChecksum {
        return Err(dynamic_checksum_diagnostic(typed)?);
    }
    MODE_ARGUMENTS
        .iter()
        .find_map(|&(candidate, flag)| (candidate == mode).then_some(flag))
        .ok_or_else(|| {
            format!(
                "normalized frontend mode has no layout backend flag: {mode:?}"
            )
        })
}

fn invoke_backend(
    arguments: &Arguments,
    typed: &[u8],
    mode_arg: &str,
) -> Result<(), String> {
    let mut command = Command::new(&arguments.backend);
    let _arguments = command.args([
        OsStr::new("--profile"),
        OsStr::new("malbolge-2026"),
        OsStr::new("--output"),
        arguments.output.as_os_str(),
    ]);
    if arguments.capsule {
        let _capsule_argument = command.arg("--capsule");
    }
    let _separator = command.arg("--");
    if !mode_arg.is_empty() {
        let _mode = command.arg(mode_arg);
    }
    let mut child = command
        .arg("--typed-stdin")
        .stdin(Stdio::piped())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|error| {
            format!("cannot launch selected layout backend: {error}")
        })?;
    let write_result = child
        .stdin
        .take()
        .ok_or("cannot open layout backend stdin")
        .and_then(|mut pipe| {
            pipe.write_all(typed).map_err(
                |_error| "layout backend rejected canonical typed input",
            )
        });
    let status = child
        .wait()
        .map_err(|error| format!("cannot reap layout backend: {error}"))?;
    write_result.map_err(str::to_owned)?;
    if !status.success() {
        return Err(format!("layout backend exited unsuccessfully: {status}"));
    }
    Ok(())
}

fn execute() -> Result<(), String> {
    let arguments = parse_args().map_err(str::to_owned)?;
    let input = read_normalized_stdin()?;
    let source_witness = read_source_witness(arguments.source.as_ref())?;
    let (typed, mode) =
        canonical_projection(&input, source_witness.as_deref())?;
    let mode_arg = mode_argument(mode, &typed)?;
    invoke_backend(&arguments, &typed, mode_arg)
}

fn main() -> ExitCode {
    match execute() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let _reported =
                writeln!(io::stderr().lock(), "c2malbolge_json: {error}");
            ExitCode::FAILURE
        },
    }
}
