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
//   - Bounded machine/ternary input, VM preflight and artifact publication.
// - Must-Not:
//   - Infer guest semantics from host arguments or publish unverified source.
// - Allows:
//   - Inputs: exact profile, bounded MCTI/MCTR file or stdin, or machine
//     tokens.
//   - Outputs: one complete raw graphical `.malbolge` file.
//   - Side effects: same-directory staging and atomic no-clobber hard link.
// - Split-When:
//   - A full typed-IR machine lowering input/serialization format is admitted.
// - Merge-When:
//   - General backend owns equivalent publication with the same guarantees.
// - Summary:
//   - Publishes only complete executable machine and byte-I/O trace artifacts.
// - Description:
//   - Requires explicit profile, validates admitted source with a real VM.
// - Usage:
//   - `--profile malbolge-2026 --output hello.malbolge -- input output halt`.
// - Defaults:
//   - Never overwrites a target or exposes a partially written target path.
//

//! Closed bounded machine-subset CLI with independently checked target source.

use std::collections::BTreeSet;
use std::env;
use std::ffi::{OsStr, OsString};
use std::fs::{self, OpenOptions};
use std::io::{self, Read as _, Seek as _, Write as _};
use std::iter::once;
use std::path::{Path, PathBuf};
use std::process::{ExitCode, id};

use malbolge::{
    ProfileDescriptor, ProfileMachine, ProfileStepTrace, RunOutcome,
    Termination, TraceInput, build_capsule, parse_capsule, target_profile,
};

use crate::bridge::ternary::{
    TernaryOperation, TernaryProgram, canonical_ternary_program,
};
use crate::bridge::{
    ByteEchoBridgeError, encode_bounded_static_literal_stream,
    encode_discarded_getchar, encode_discarded_input_literal,
    encode_distinct_literal_eight, encode_distinct_literal_eighteen,
    encode_distinct_literal_eleven, encode_distinct_literal_fifteen,
    encode_distinct_literal_forty, encode_distinct_literal_forty_eight,
    encode_distinct_literal_forty_five, encode_distinct_literal_forty_four,
    encode_distinct_literal_forty_one, encode_distinct_literal_forty_seven,
    encode_distinct_literal_forty_six, encode_distinct_literal_forty_three,
    encode_distinct_literal_forty_two, encode_distinct_literal_fourteen,
    encode_distinct_literal_nine, encode_distinct_literal_nineteen,
    encode_distinct_literal_pair, encode_distinct_literal_quad,
    encode_distinct_literal_quint, encode_distinct_literal_seven,
    encode_distinct_literal_seventeen, encode_distinct_literal_six,
    encode_distinct_literal_sixteen, encode_distinct_literal_ten,
    encode_distinct_literal_thirteen, encode_distinct_literal_thirty,
    encode_distinct_literal_thirty_eight, encode_distinct_literal_thirty_five,
    encode_distinct_literal_thirty_four, encode_distinct_literal_thirty_nine,
    encode_distinct_literal_thirty_one, encode_distinct_literal_thirty_seven,
    encode_distinct_literal_thirty_six, encode_distinct_literal_thirty_three,
    encode_distinct_literal_thirty_two, encode_distinct_literal_triple,
    encode_distinct_literal_twelve, encode_distinct_literal_twenty,
    encode_distinct_literal_twenty_eight, encode_distinct_literal_twenty_five,
    encode_distinct_literal_twenty_four, encode_distinct_literal_twenty_nine,
    encode_distinct_literal_twenty_one, encode_distinct_literal_twenty_seven,
    encode_distinct_literal_twenty_six, encode_distinct_literal_twenty_three,
    encode_distinct_literal_twenty_two, encode_empty_void_function,
    encode_initial_zero_outputs, encode_latest_byte_identity_trace,
    encode_rotated_byte_literal, encode_successful_byte_echo,
    encode_successful_latest_byte_trace,
    encode_zero_prefixed_latest_byte_trace, encode_zero_then_literal,
};
use crate::layout::{
    LinearLayout, LinearOpcode, LinearProfileIdentity, PaddedForwardStep,
    SavedSignedEffect, admit_linear_layout,
    build_c23_double_signed_echo_with_discards_source,
    build_c23_nine_rotated_signed_output_source,
    build_c23_saved_signed_schedule_source,
    build_c23_signed_echo_clusters_source,
    build_c23_single_signed_echo_with_discards_source,
    build_second_input_eof_classified_first_echo_source,
    build_second_input_eof_classified_two_echo_source,
    build_second_input_guarded_third_read_source,
    encode_auto_padded_forward_layout, encode_linear_layout,
};
use crate::typed_adapter::typed::{
    Instruction as TypedInstruction,
    LocatedInstruction as TypedLocatedInstruction, Module as TypedModule,
    ValueId as TypedValueId, canonical_module as canonical_typed_module,
};
use crate::typed_adapter::{
    CompiledTypedEcho, TypedEchoAdapterError,
    compile_canonical_typed_bounded_static_literal_stream,
    compile_canonical_typed_discarded_getchar,
    compile_canonical_typed_discarded_input_literal,
    compile_canonical_typed_distinct_literal_eight,
    compile_canonical_typed_distinct_literal_eighteen,
    compile_canonical_typed_distinct_literal_eleven,
    compile_canonical_typed_distinct_literal_fifteen,
    compile_canonical_typed_distinct_literal_forty,
    compile_canonical_typed_distinct_literal_forty_eight,
    compile_canonical_typed_distinct_literal_forty_five,
    compile_canonical_typed_distinct_literal_forty_four,
    compile_canonical_typed_distinct_literal_forty_one,
    compile_canonical_typed_distinct_literal_forty_seven,
    compile_canonical_typed_distinct_literal_forty_six,
    compile_canonical_typed_distinct_literal_forty_three,
    compile_canonical_typed_distinct_literal_forty_two,
    compile_canonical_typed_distinct_literal_fourteen,
    compile_canonical_typed_distinct_literal_nine,
    compile_canonical_typed_distinct_literal_nineteen,
    compile_canonical_typed_distinct_literal_pair,
    compile_canonical_typed_distinct_literal_quad,
    compile_canonical_typed_distinct_literal_quint,
    compile_canonical_typed_distinct_literal_seven,
    compile_canonical_typed_distinct_literal_seventeen,
    compile_canonical_typed_distinct_literal_six,
    compile_canonical_typed_distinct_literal_sixteen,
    compile_canonical_typed_distinct_literal_ten,
    compile_canonical_typed_distinct_literal_thirteen,
    compile_canonical_typed_distinct_literal_thirty,
    compile_canonical_typed_distinct_literal_thirty_eight,
    compile_canonical_typed_distinct_literal_thirty_five,
    compile_canonical_typed_distinct_literal_thirty_four,
    compile_canonical_typed_distinct_literal_thirty_nine,
    compile_canonical_typed_distinct_literal_thirty_one,
    compile_canonical_typed_distinct_literal_thirty_seven,
    compile_canonical_typed_distinct_literal_thirty_six,
    compile_canonical_typed_distinct_literal_thirty_three,
    compile_canonical_typed_distinct_literal_thirty_two,
    compile_canonical_typed_distinct_literal_triple,
    compile_canonical_typed_distinct_literal_twelve,
    compile_canonical_typed_distinct_literal_twenty,
    compile_canonical_typed_distinct_literal_twenty_eight,
    compile_canonical_typed_distinct_literal_twenty_five,
    compile_canonical_typed_distinct_literal_twenty_four,
    compile_canonical_typed_distinct_literal_twenty_nine,
    compile_canonical_typed_distinct_literal_twenty_one,
    compile_canonical_typed_distinct_literal_twenty_seven,
    compile_canonical_typed_distinct_literal_twenty_six,
    compile_canonical_typed_distinct_literal_twenty_three,
    compile_canonical_typed_distinct_literal_twenty_two,
    compile_canonical_typed_echo, compile_canonical_typed_empty_void,
    compile_canonical_typed_identity_byte_trace,
    compile_canonical_typed_initial_zero_outputs,
    compile_canonical_typed_latest_byte_trace,
    compile_canonical_typed_rotated_byte_literal,
    compile_canonical_typed_zero_prefixed_latest_byte_trace,
    compile_canonical_typed_zero_then_literal,
};

// The registry retains the exact historical CLI spellings and all three
// independent stages per width. A mode can never be manufactured from an
// arbitrary count, and no previously unadmitted output width is added.
macro_rules! legacy_literal_mode {
    (
        $width:literal,
        $flag:ident,
        $compile:ident,
        $encode:ident,
        $verify:ident
    ) => {
        LegacyLiteralMode {
            compile: $compile,
            encode: $encode,
            flag: $flag,
            verify: |profile, artifact, bytes| {
                let expected = <[u8; $width]>::try_from(bytes).map_err(
                    |_error| "legacy literal witness width disagrees",
                )?;
                $verify(profile, artifact, expected)
            },
            width: $width,
        }
    };
}

const PROFILE_ARG: &str = "--profile";
const OUTPUT_ARG: &str = "--output";
const DELIMITER_ARG: &str = "--";
const CAPSULE_ARG: &str = "--capsule";
const MAX_OPERATIONS: usize = 4096;
const MAX_CANONICAL_WIRE_BYTES: u64 = 1_048_576;
const TERNARY_FILE_ARG: &str = "--ternary-file";
const LATEST_BYTE_TRACE_ARG: &str = "--latest-byte-trace";
const INITIAL_ZERO_OUTPUT_ARG: &str = "--initial-zero-output";
const ZERO_PREFIXED_BYTE_TRACE_ARG: &str = "--zero-prefixed-byte-trace";
const IDENTITY_BYTE_TRACE_ARG: &str = "--identity-byte-trace";
const SEEDED_BYTE_LITERAL_ARG: &str = "--seeded-byte-literal";
const ZERO_THEN_LITERAL_ARG: &str = "--zero-then-literal";
const DISTINCT_LITERAL_PAIR_ARG: &str = "--distinct-literal-pair";
const DISTINCT_LITERAL_TRIPLE_ARG: &str = "--distinct-literal-triple";
const DISTINCT_LITERAL_QUAD_ARG: &str = "--distinct-literal-quad";
const DISTINCT_LITERAL_QUINT_ARG: &str = "--distinct-literal-quint";
const DISTINCT_LITERAL_SIX_ARG: &str = "--distinct-literal-six";
const DISTINCT_LITERAL_SEVEN_ARG: &str = "--distinct-literal-seven";
const DISTINCT_LITERAL_EIGHT_ARG: &str = "--distinct-literal-eight";
const DISTINCT_LITERAL_NINE_ARG: &str = "--distinct-literal-nine";
const DISTINCT_LITERAL_TEN_ARG: &str = "--distinct-literal-ten";
const DISTINCT_LITERAL_ELEVEN_ARG: &str = "--distinct-literal-eleven";
const DISTINCT_LITERAL_TWELVE_ARG: &str = "--distinct-literal-twelve";
const DISTINCT_LITERAL_THIRTEEN_ARG: &str = "--distinct-literal-thirteen";
const DISTINCT_LITERAL_FOURTEEN_ARG: &str = "--distinct-literal-fourteen";
const DISTINCT_LITERAL_FIFTEEN_ARG: &str = "--distinct-literal-fifteen";
const DISTINCT_LITERAL_SIXTEEN_ARG: &str = "--distinct-literal-sixteen";
const DISTINCT_LITERAL_SEVENTEEN_ARG: &str = "--distinct-literal-seventeen";
const DISTINCT_LITERAL_EIGHTEEN_ARG: &str = "--distinct-literal-eighteen";
const DISTINCT_LITERAL_NINETEEN_ARG: &str = "--distinct-literal-nineteen";
const DISTINCT_LITERAL_TWENTY_ARG: &str = "--distinct-literal-twenty";
const DISTINCT_LITERAL_TWENTY_ONE_ARG: &str = "--distinct-literal-twenty-one";
const DISTINCT_LITERAL_TWENTY_TWO_ARG: &str = "--distinct-literal-twenty-two";
const DISTINCT_LITERAL_TWENTY_THREE_ARG: &str =
    "--distinct-literal-twenty-three";
const DISTINCT_LITERAL_TWENTY_FOUR_ARG: &str = "--distinct-literal-twenty-four";
const DISTINCT_LITERAL_TWENTY_FIVE_ARG: &str = "--distinct-literal-twenty-five";
const DISTINCT_LITERAL_TWENTY_SIX_ARG: &str = "--distinct-literal-twenty-six";
const DISTINCT_LITERAL_TWENTY_SEVEN_ARG: &str =
    "--distinct-literal-twenty-seven";
const DISTINCT_LITERAL_TWENTY_EIGHT_ARG: &str =
    "--distinct-literal-twenty-eight";
const DISTINCT_LITERAL_TWENTY_NINE_ARG: &str = "--distinct-literal-twenty-nine";
const DISTINCT_LITERAL_THIRTY_ARG: &str = "--distinct-literal-thirty";
const DISTINCT_LITERAL_THIRTY_ONE_ARG: &str = "--distinct-literal-thirty-one";
const DISTINCT_LITERAL_THIRTY_TWO_ARG: &str = "--distinct-literal-thirty-two";
const DISTINCT_LITERAL_THIRTY_THREE_ARG: &str =
    "--distinct-literal-thirty-three";
const DISTINCT_LITERAL_THIRTY_FOUR_ARG: &str = "--distinct-literal-thirty-four";
const DISTINCT_LITERAL_THIRTY_FIVE_ARG: &str = "--distinct-literal-thirty-five";
const DISTINCT_LITERAL_THIRTY_SIX_ARG: &str = "--distinct-literal-thirty-six";
const DISTINCT_LITERAL_THIRTY_SEVEN_ARG: &str =
    "--distinct-literal-thirty-seven";
const DISTINCT_LITERAL_THIRTY_EIGHT_ARG: &str =
    "--distinct-literal-thirty-eight";
const DISTINCT_LITERAL_THIRTY_NINE_ARG: &str = "--distinct-literal-thirty-nine";
const DISTINCT_LITERAL_FORTY_ARG: &str = "--distinct-literal-forty";
const DISTINCT_LITERAL_FORTY_ONE_ARG: &str = "--distinct-literal-forty-one";
const DISTINCT_LITERAL_FORTY_TWO_ARG: &str = "--distinct-literal-forty-two";
const DISTINCT_LITERAL_FORTY_THREE_ARG: &str = "--distinct-literal-forty-three";
const DISTINCT_LITERAL_FORTY_FOUR_ARG: &str = "--distinct-literal-forty-four";
const DISTINCT_LITERAL_FORTY_FIVE_ARG: &str = "--distinct-literal-forty-five";
const DISTINCT_LITERAL_FORTY_SIX_ARG: &str = "--distinct-literal-forty-six";
const DISTINCT_LITERAL_FORTY_SEVEN_ARG: &str = "--distinct-literal-forty-seven";
const DISTINCT_LITERAL_FORTY_EIGHT_ARG: &str = "--distinct-literal-forty-eight";
const EMPTY_VOID_ARG: &str = "--empty-void";
const DISCARDED_GETCHAR_ARG: &str = "--discarded-getchar";
const DISCARDED_INPUT_LITERAL_ARG: &str = "--discarded-input-literal";
const SIGNED_SECOND_ECHO_ARG: &str = "--signed-second-echo";
const SAVED_SIGNED_BASE: SignedDoubleEffects = SignedDoubleEffects {
    between: 0,
    first: 0,
    leading: 0,
    second: 0,
    trailing: 0,
};

const SIGNED_CLUSTER_ECHO_ARG: &str = "--signed-cluster-echo";
const SIGNED_SAVED_ECHO_ARG: &str = "--signed-saved-echo";
const SIGNED_DOUBLE_ECHO_ARG: &str = "--signed-double-echo";
const SIGNED_SINGLE_ECHO_ARG: &str = "--signed-single-echo";
const TWO_READ_EOF_BRANCH_ARG: &str = "--two-read-eof-branch";
const TYPED_FILE_ARG: &str = "--typed-file";
const TYPED_STDIN_ARG: &str = "--typed-stdin";
const TERNARY_STDIN_ARG: &str = "--ternary-stdin";
const AUTO_LAYOUT_ARG: &str = "--auto-layout";
const MALBOLGE_EXTENSION: &str = "malbolge";
const MAX_STAGE_NAME_ATTEMPTS: usize = 32;
// Leave enough room for an attempt suffix on ordinary filesystems and never
// derive an overlong staging component from a valid final target basename.
const MAX_STAGE_BASENAME_BYTES: usize = 128;
const STAGE_NAME_FNV_OFFSET: u64 = 14_695_981_039_346_656_037;
const STAGE_NAME_FNV_PRIME: u64 = 1_099_511_628_211;

const LEGACY_LITERAL_MODES: &[LegacyLiteralMode] = &[
    legacy_literal_mode!(
        5,
        DISTINCT_LITERAL_QUINT_ARG,
        compile_canonical_typed_distinct_literal_quint,
        encode_distinct_literal_quint,
        verify_distinct_literal_quint
    ),
    legacy_literal_mode!(
        6,
        DISTINCT_LITERAL_SIX_ARG,
        compile_canonical_typed_distinct_literal_six,
        encode_distinct_literal_six,
        verify_distinct_literal_six
    ),
    legacy_literal_mode!(
        7,
        DISTINCT_LITERAL_SEVEN_ARG,
        compile_canonical_typed_distinct_literal_seven,
        encode_distinct_literal_seven,
        verify_distinct_literal_seven
    ),
    legacy_literal_mode!(
        8,
        DISTINCT_LITERAL_EIGHT_ARG,
        compile_canonical_typed_distinct_literal_eight,
        encode_distinct_literal_eight,
        verify_distinct_literal_eight
    ),
    legacy_literal_mode!(
        9,
        DISTINCT_LITERAL_NINE_ARG,
        compile_canonical_typed_distinct_literal_nine,
        encode_distinct_literal_nine,
        verify_distinct_literal_nine
    ),
    legacy_literal_mode!(
        10,
        DISTINCT_LITERAL_TEN_ARG,
        compile_canonical_typed_distinct_literal_ten,
        encode_distinct_literal_ten,
        verify_distinct_literal_ten
    ),
    legacy_literal_mode!(
        11,
        DISTINCT_LITERAL_ELEVEN_ARG,
        compile_canonical_typed_distinct_literal_eleven,
        encode_distinct_literal_eleven,
        verify_distinct_literal_eleven
    ),
    legacy_literal_mode!(
        12,
        DISTINCT_LITERAL_TWELVE_ARG,
        compile_canonical_typed_distinct_literal_twelve,
        encode_distinct_literal_twelve,
        verify_distinct_literal_twelve
    ),
    legacy_literal_mode!(
        13,
        DISTINCT_LITERAL_THIRTEEN_ARG,
        compile_canonical_typed_distinct_literal_thirteen,
        encode_distinct_literal_thirteen,
        verify_distinct_literal_thirteen
    ),
    legacy_literal_mode!(
        14,
        DISTINCT_LITERAL_FOURTEEN_ARG,
        compile_canonical_typed_distinct_literal_fourteen,
        encode_distinct_literal_fourteen,
        verify_distinct_literal_fourteen
    ),
    legacy_literal_mode!(
        15,
        DISTINCT_LITERAL_FIFTEEN_ARG,
        compile_canonical_typed_distinct_literal_fifteen,
        encode_distinct_literal_fifteen,
        verify_distinct_literal_fifteen
    ),
    legacy_literal_mode!(
        16,
        DISTINCT_LITERAL_SIXTEEN_ARG,
        compile_canonical_typed_distinct_literal_sixteen,
        encode_distinct_literal_sixteen,
        verify_distinct_literal_sixteen
    ),
    legacy_literal_mode!(
        17,
        DISTINCT_LITERAL_SEVENTEEN_ARG,
        compile_canonical_typed_distinct_literal_seventeen,
        encode_distinct_literal_seventeen,
        verify_distinct_literal_seventeen
    ),
    legacy_literal_mode!(
        18,
        DISTINCT_LITERAL_EIGHTEEN_ARG,
        compile_canonical_typed_distinct_literal_eighteen,
        encode_distinct_literal_eighteen,
        verify_distinct_literal_eighteen
    ),
    legacy_literal_mode!(
        19,
        DISTINCT_LITERAL_NINETEEN_ARG,
        compile_canonical_typed_distinct_literal_nineteen,
        encode_distinct_literal_nineteen,
        verify_distinct_literal_nineteen
    ),
    legacy_literal_mode!(
        20,
        DISTINCT_LITERAL_TWENTY_ARG,
        compile_canonical_typed_distinct_literal_twenty,
        encode_distinct_literal_twenty,
        verify_distinct_literal_twenty
    ),
    legacy_literal_mode!(
        21,
        DISTINCT_LITERAL_TWENTY_ONE_ARG,
        compile_canonical_typed_distinct_literal_twenty_one,
        encode_distinct_literal_twenty_one,
        verify_distinct_literal_twenty_one
    ),
    legacy_literal_mode!(
        22,
        DISTINCT_LITERAL_TWENTY_TWO_ARG,
        compile_canonical_typed_distinct_literal_twenty_two,
        encode_distinct_literal_twenty_two,
        verify_distinct_literal_twenty_two
    ),
    legacy_literal_mode!(
        23,
        DISTINCT_LITERAL_TWENTY_THREE_ARG,
        compile_canonical_typed_distinct_literal_twenty_three,
        encode_distinct_literal_twenty_three,
        verify_distinct_literal_twenty_three
    ),
    legacy_literal_mode!(
        24,
        DISTINCT_LITERAL_TWENTY_FOUR_ARG,
        compile_canonical_typed_distinct_literal_twenty_four,
        encode_distinct_literal_twenty_four,
        verify_distinct_literal_twenty_four
    ),
    legacy_literal_mode!(
        25,
        DISTINCT_LITERAL_TWENTY_FIVE_ARG,
        compile_canonical_typed_distinct_literal_twenty_five,
        encode_distinct_literal_twenty_five,
        verify_distinct_literal_twenty_five
    ),
    legacy_literal_mode!(
        26,
        DISTINCT_LITERAL_TWENTY_SIX_ARG,
        compile_canonical_typed_distinct_literal_twenty_six,
        encode_distinct_literal_twenty_six,
        verify_distinct_literal_twenty_six
    ),
    legacy_literal_mode!(
        27,
        DISTINCT_LITERAL_TWENTY_SEVEN_ARG,
        compile_canonical_typed_distinct_literal_twenty_seven,
        encode_distinct_literal_twenty_seven,
        verify_distinct_literal_twenty_seven
    ),
    legacy_literal_mode!(
        28,
        DISTINCT_LITERAL_TWENTY_EIGHT_ARG,
        compile_canonical_typed_distinct_literal_twenty_eight,
        encode_distinct_literal_twenty_eight,
        verify_distinct_literal_twenty_eight
    ),
    legacy_literal_mode!(
        29,
        DISTINCT_LITERAL_TWENTY_NINE_ARG,
        compile_canonical_typed_distinct_literal_twenty_nine,
        encode_distinct_literal_twenty_nine,
        verify_distinct_literal_twenty_nine
    ),
    legacy_literal_mode!(
        30,
        DISTINCT_LITERAL_THIRTY_ARG,
        compile_canonical_typed_distinct_literal_thirty,
        encode_distinct_literal_thirty,
        verify_distinct_literal_thirty
    ),
    legacy_literal_mode!(
        31,
        DISTINCT_LITERAL_THIRTY_ONE_ARG,
        compile_canonical_typed_distinct_literal_thirty_one,
        encode_distinct_literal_thirty_one,
        verify_distinct_literal_thirty_one
    ),
    legacy_literal_mode!(
        32,
        DISTINCT_LITERAL_THIRTY_TWO_ARG,
        compile_canonical_typed_distinct_literal_thirty_two,
        encode_distinct_literal_thirty_two,
        verify_distinct_literal_thirty_two
    ),
    legacy_literal_mode!(
        33,
        DISTINCT_LITERAL_THIRTY_THREE_ARG,
        compile_canonical_typed_distinct_literal_thirty_three,
        encode_distinct_literal_thirty_three,
        verify_distinct_literal_thirty_three
    ),
    legacy_literal_mode!(
        34,
        DISTINCT_LITERAL_THIRTY_FOUR_ARG,
        compile_canonical_typed_distinct_literal_thirty_four,
        encode_distinct_literal_thirty_four,
        verify_distinct_literal_thirty_four
    ),
    legacy_literal_mode!(
        35,
        DISTINCT_LITERAL_THIRTY_FIVE_ARG,
        compile_canonical_typed_distinct_literal_thirty_five,
        encode_distinct_literal_thirty_five,
        verify_distinct_literal_thirty_five
    ),
    legacy_literal_mode!(
        36,
        DISTINCT_LITERAL_THIRTY_SIX_ARG,
        compile_canonical_typed_distinct_literal_thirty_six,
        encode_distinct_literal_thirty_six,
        verify_distinct_literal_thirty_six
    ),
    legacy_literal_mode!(
        37,
        DISTINCT_LITERAL_THIRTY_SEVEN_ARG,
        compile_canonical_typed_distinct_literal_thirty_seven,
        encode_distinct_literal_thirty_seven,
        verify_distinct_literal_thirty_seven
    ),
    legacy_literal_mode!(
        38,
        DISTINCT_LITERAL_THIRTY_EIGHT_ARG,
        compile_canonical_typed_distinct_literal_thirty_eight,
        encode_distinct_literal_thirty_eight,
        verify_distinct_literal_thirty_eight
    ),
    legacy_literal_mode!(
        39,
        DISTINCT_LITERAL_THIRTY_NINE_ARG,
        compile_canonical_typed_distinct_literal_thirty_nine,
        encode_distinct_literal_thirty_nine,
        verify_distinct_literal_thirty_nine
    ),
    legacy_literal_mode!(
        40,
        DISTINCT_LITERAL_FORTY_ARG,
        compile_canonical_typed_distinct_literal_forty,
        encode_distinct_literal_forty,
        verify_distinct_literal_forty
    ),
    legacy_literal_mode!(
        41,
        DISTINCT_LITERAL_FORTY_ONE_ARG,
        compile_canonical_typed_distinct_literal_forty_one,
        encode_distinct_literal_forty_one,
        verify_distinct_literal_forty_one
    ),
    legacy_literal_mode!(
        42,
        DISTINCT_LITERAL_FORTY_TWO_ARG,
        compile_canonical_typed_distinct_literal_forty_two,
        encode_distinct_literal_forty_two,
        verify_distinct_literal_forty_two
    ),
    legacy_literal_mode!(
        43,
        DISTINCT_LITERAL_FORTY_THREE_ARG,
        compile_canonical_typed_distinct_literal_forty_three,
        encode_distinct_literal_forty_three,
        verify_distinct_literal_forty_three
    ),
    legacy_literal_mode!(
        44,
        DISTINCT_LITERAL_FORTY_FOUR_ARG,
        compile_canonical_typed_distinct_literal_forty_four,
        encode_distinct_literal_forty_four,
        verify_distinct_literal_forty_four
    ),
    legacy_literal_mode!(
        45,
        DISTINCT_LITERAL_FORTY_FIVE_ARG,
        compile_canonical_typed_distinct_literal_forty_five,
        encode_distinct_literal_forty_five,
        verify_distinct_literal_forty_five
    ),
    legacy_literal_mode!(
        46,
        DISTINCT_LITERAL_FORTY_SIX_ARG,
        compile_canonical_typed_distinct_literal_forty_six,
        encode_distinct_literal_forty_six,
        verify_distinct_literal_forty_six
    ),
    legacy_literal_mode!(
        47,
        DISTINCT_LITERAL_FORTY_SEVEN_ARG,
        compile_canonical_typed_distinct_literal_forty_seven,
        encode_distinct_literal_forty_seven,
        verify_distinct_literal_forty_seven
    ),
    legacy_literal_mode!(
        48,
        DISTINCT_LITERAL_FORTY_EIGHT_ARG,
        compile_canonical_typed_distinct_literal_forty_eight,
        encode_distinct_literal_forty_eight,
        verify_distinct_literal_forty_eight
    ),
];

// A single closed mode registry is shared by source selection and parsing.
// The unprefixed canonical wire forms retain the strict adjacent-echo mode.
const EFFECT_MODES: &[(&str, ByteTraceMode)] = &[
    (
        "--bounded-static-literal-stream",
        ByteTraceMode::BoundedStaticLiteralStream,
    ),
    (DISCARDED_GETCHAR_ARG, ByteTraceMode::DiscardedGetchar),
    (
        DISCARDED_INPUT_LITERAL_ARG,
        ByteTraceMode::DiscardedInputLiteral,
    ),
    (
        DISTINCT_LITERAL_PAIR_ARG,
        ByteTraceMode::DistinctLiteralPair,
    ),
    (
        DISTINCT_LITERAL_QUAD_ARG,
        ByteTraceMode::DistinctLiteralQuad,
    ),
    (
        DISTINCT_LITERAL_TRIPLE_ARG,
        ByteTraceMode::DistinctLiteralTriple,
    ),
    (EMPTY_VOID_ARG, ByteTraceMode::EmptyVoid),
    (IDENTITY_BYTE_TRACE_ARG, ByteTraceMode::IdentityByteBitcast),
    (INITIAL_ZERO_OUTPUT_ARG, ByteTraceMode::InitialZero),
    (LATEST_BYTE_TRACE_ARG, ByteTraceMode::LatestRead),
    (SEEDED_BYTE_LITERAL_ARG, ByteTraceMode::RotatedLiteral),
    (SIGNED_CLUSTER_ECHO_ARG, ByteTraceMode::SignedClusterEcho),
    (SIGNED_DOUBLE_ECHO_ARG, ByteTraceMode::SignedDoubleEcho),
    (SIGNED_SAVED_ECHO_ARG, ByteTraceMode::SignedSavedEcho),
    (SIGNED_SECOND_ECHO_ARG, ByteTraceMode::SignedSecondEcho),
    (SIGNED_SINGLE_ECHO_ARG, ByteTraceMode::SignedSingleEcho),
    (TWO_READ_EOF_BRANCH_ARG, ByteTraceMode::TwoReadEofBranch),
    (
        ZERO_PREFIXED_BYTE_TRACE_ARG,
        ByteTraceMode::ZeroPrefixedLatest,
    ),
    (ZERO_THEN_LITERAL_ARG, ByteTraceMode::ZeroThenLiteral),
];

type LegacyTypedCompiler =
    fn(
        &[u8],
        &'static ProfileDescriptor,
    ) -> Result<CompiledTypedEcho, TypedEchoAdapterError>;
type LegacyTernaryEncoder = fn(
    &TernaryProgram,
    &'static ProfileDescriptor,
) -> Result<LinearLayout, ByteEchoBridgeError>;
type LegacyLiteralVerifier = fn(
    &'static ProfileDescriptor,
    &VerifiedSource,
    &[u8],
) -> Result<(), String>;

#[derive(Debug)]
struct LegacyLiteralMode {
    compile: LegacyTypedCompiler,
    encode: LegacyTernaryEncoder,
    flag: &'static str,
    verify: LegacyLiteralVerifier,
    width: usize,
}

#[derive(Debug)]
enum SourceSpec {
    AutoLayout(Vec<PaddedForwardStep>),
    CanonicalTernaryFile { path: PathBuf, mode: ByteTraceMode },
    CanonicalTernaryStdin { mode: ByteTraceMode },
    CanonicalTypedFile { path: PathBuf, mode: ByteTraceMode },
    CanonicalTypedStdin { mode: ByteTraceMode },
    MachineOperations(Vec<LinearOpcode>),
}

#[derive(Debug)]
struct CommandSpec {
    capsule: bool,
    output: PathBuf,
    profile: String,
    source: SourceSpec,
}

#[derive(Clone, Copy, Debug)]
enum ByteTraceMode {
    AdjacentEcho,
    BoundedStaticLiteralStream,
    DiscardedGetchar,
    DiscardedInputLiteral,
    DistinctLiteralPair,
    DistinctLiteralQuad,
    DistinctLiteralTriple,
    EmptyVoid,
    IdentityByteBitcast,
    InitialZero,
    LatestRead,
    LegacyLiteral(&'static LegacyLiteralMode),
    RotatedLiteral,
    SignedClusterEcho,
    SignedDoubleEcho,
    SignedSavedEcho,
    SignedSecondEcho,
    SignedSingleEcho,
    TwoReadEofBranch,
    ZeroPrefixedLatest,
    ZeroThenLiteral,
}

#[derive(Clone, Copy, Debug)]
enum SuccessfulByteEffect {
    Input,
    Output,
    ZeroOutput,
}

enum SourceEffectWitness {
    BoundedStaticLiteralStream {
        bytes: Vec<u8>,
    },
    DiscardedGetchar {
        reads: usize,
    },
    DiscardedInputLiteral {
        byte: u8,
        reads: usize,
    },
    DistinctLiteralPair {
        first: u8,
        second: u8,
    },
    DistinctLiteralQuad {
        bytes: [u8; 4],
    },
    DistinctLiteralTriple {
        bytes: [u8; 3],
    },
    EmptyVoid,
    InitialZero {
        outputs: usize,
    },
    LegacyLiteral {
        bytes: Vec<u8>,
        mode: &'static LegacyLiteralMode,
    },
    RotatedLiteral {
        byte: u8,
        outputs: usize,
    },
    SignedClusterEcho(SignedClusterEffects),
    SignedDoubleEcho(SignedDoubleEffects),
    SignedSavedEcho(SavedSignedEffects),
    SignedSecondEcho,
    SignedSingleEcho(SignedSingleEffects),
    SuccessfulByteTrace(Vec<SuccessfulByteEffect>),
    TwoReadEofBranch,
    ZeroThenLiteral {
        byte: u8,
    },
}

struct SignedDoubleCluster<'wire> {
    discards: usize,
    next_id: u32,
    outputs: usize,
    remainder: &'wire [TypedLocatedInstruction],
}

type SignedDoubleStage = (u32, u32, usize, u32, u32, u32, usize);
type SignedClusterCounts = (usize, usize);
type SignedCodeEffect = (u32, Option<u8>);
type SignedConversion = (u32, u32, u32, u32, u32);
type SignedDataWrite = (u32, u32, u32, u32);

#[derive(Clone, Copy)]
struct SignedDoubleEffects {
    between: usize,
    first: usize,
    leading: usize,
    second: usize,
    trailing: usize,
}

impl SignedDoubleEffects {
    fn admitted(self) -> bool {
        (1..=3).contains(&self.first)
            && (1..=16).contains(&self.second)
            && self.leading <= 10
            && self.between <= 6
            && self.discarded().is_some_and(|count| count <= 16)
    }

    fn discarded(self) -> Option<usize> {
        self.leading
            .checked_add(self.between)?
            .checked_add(self.trailing)
    }

    fn input_count(self) -> Option<usize> {
        self.discarded()?.checked_add(2)
    }

    fn steps(self) -> Option<usize> {
        163usize
            .checked_add(self.second)?
            .checked_add(self.trailing)
    }
}

struct ExpectedSignedCluster {
    address: u32,
    conversion: u32,
    first_rotation: u32,
    output: u32,
    read: u32,
    reset: u32,
    stride: usize,
}

impl ExpectedSignedCluster {
    fn new(index: u32) -> Option<Self> {
        let output = signed_cluster_output_position(index)?;
        let previous = signed_cluster_output_position(index.checked_sub(1)?)?;
        let stride = index.checked_mul(6)?.checked_add(3)?;
        let conversion = output.checked_sub(2)?;
        let read = conversion.checked_sub(stride)?;
        Some(Self {
            address: 7_174_485u32.checked_add(index.checked_mul(6)?)?,
            conversion,
            first_rotation: read.checked_sub(stride.checked_mul(9)?)?,
            output,
            read,
            reset: previous.checked_add(17)?,
            stride: usize::try_from(stride).ok()?,
        })
    }

    fn opcode(
        &self,
        position: u32,
        profile: &ProfileDescriptor,
        (discards, output_end): (u32, u32),
    ) -> u8 {
        if position >= self.output && position < output_end {
            return profile.output_instruction();
        }
        if position >= self.read.saturating_sub(discards)
            && position <= self.read
        {
            return profile.input_instruction();
        }
        if [
            self.reset,
            self.reset.saturating_add(1),
            self.read.saturating_add(1),
            self.read.saturating_add(2),
        ]
        .contains(&position)
        {
            return b'j';
        }
        if [self.conversion, self.conversion.saturating_add(1)]
            .contains(&position)
        {
            return b'p';
        }
        for rotation in (self.first_rotation..).step_by(self.stride).take(9) {
            if position == rotation {
                return b'*';
            }
            if [rotation.saturating_add(1), rotation.saturating_add(2)]
                .contains(&position)
            {
                return b'j';
            }
        }
        b'o'
    }
}

// These are independently recovered from the typed effects, not from the
// builder's route metadata.
struct SignedClusterEffects {
    clusters: Vec<(usize, usize)>,
    trailing: usize,
}

impl SignedClusterEffects {
    fn admitted(&self) -> bool {
        let [(leading, first), later @ ..] = self.clusters.as_slice() else {
            return false;
        };
        (3..=8).contains(&self.clusters.len())
            && *leading <= 10
            && (1..=3).contains(first)
            && later.iter().all(|(discards, outputs)| {
                *discards <= 6 && (1..=16).contains(outputs)
            })
            && self.discarded().is_some_and(|count| count <= 16)
    }

    fn discarded(&self) -> Option<usize> {
        self.clusters
            .iter()
            .try_fold(self.trailing, |sum, (skipped, _)| {
                sum.checked_add(*skipped)
            })
    }

    const fn first_two(&self) -> Option<SignedDoubleEffects> {
        let [(leading, first), (between, second), ..] =
            self.clusters.as_slice()
        else {
            return None;
        };
        Some(SignedDoubleEffects {
            between: *between,
            first: *first,
            leading: *leading,
            second: *second,
            trailing: 0,
        })
    }

    fn halt(&self) -> Option<u32> {
        let index = u32::try_from(self.clusters.len().checked_sub(1)?).ok()?;
        let (_, outputs) = self.clusters.last()?;
        signed_cluster_output_position(index)?
            .checked_add(u32::try_from(*outputs).ok()?)?
            .checked_add(u32::try_from(self.trailing).ok()?)
    }

    fn input_count(&self) -> Option<usize> {
        self.discarded()?.checked_add(self.clusters.len())
    }

    fn steps(&self) -> Option<usize> {
        usize::try_from(self.halt()?.checked_sub(87)?).ok()
    }
}

#[derive(Clone, Copy)]
struct SignedSingleEffects {
    leading: usize,
    outputs: usize,
    trailing: usize,
}

impl SignedSingleEffects {
    fn admitted(self) -> bool {
        self.leading <= 10
            && self.outputs != 0
            && self
                .leading
                .checked_add(self.outputs)
                .and_then(|count| count.checked_add(self.trailing))
                .is_some_and(|count| count <= 16)
    }

    fn steps(self) -> Option<usize> {
        64usize
            .checked_add(self.outputs)?
            .checked_add(self.trailing)
    }
}

struct SavedSignedEffects {
    effects: Vec<SavedSignedEffect>,
    leading: usize,
    between: usize,
    first_outputs: usize,
    reads: usize,
}

// Independently reconstruct the complete guest trace. Code before C250 is
// the two conversion witness with optional first-read outputs. The tail moves
// D to the next untouched 121, returns through the fixed pointer M122, and
// selects a saved word. Every rotation must match its scalar trit oracle.
struct SavedSignedCursor {
    code: u32,
    data_offset: u32,
    reset_offset: u32,
    selected: u8,
}

impl SavedSignedCursor {
    fn convert(
        &mut self,
        trace: &mut SignedSingleTrace,
        operand: u32,
        accumulator: u32,
    ) -> Result<u32, String> {
        let result = checked_signed_echo_crazy(operand, accumulator)
            .ok_or("saved signed conversion overflow")?;
        let address = 7_174_485u32.saturating_add(self.data_offset);
        trace.conversions.push((
            self.code,
            address,
            operand,
            accumulator,
            result,
        ));
        if operand != result {
            trace.changes.push((self.code, address, operand, result));
        }
        self.emit(trace, b'p');
        self.data_offset = self.data_offset.saturating_add(1);
        Ok(result)
    }

    fn emit(&mut self, trace: &mut SignedSingleTrace, opcode: u8) {
        trace.code.push((self.code, Some(opcode)));
        self.code = self.code.saturating_add(1);
    }

    fn read(
        &mut self,
        trace: &mut SignedSingleTrace,
        profile: &ProfileDescriptor,
        (index, byte): (u8, Option<u8>),
    ) -> Result<(), String> {
        let target = u32::from(index).saturating_mul(6);
        let mut word = 7_174_404;
        for _ in 0usize..9 {
            word = self.rotate(trace, target, word)?;
        }
        trace.reads.push((
            self.code,
            byte.map_or(TraceInput::EndOfInput, TraceInput::Byte),
        ));
        self.emit(trace, profile.input_instruction());
        self.data_offset = self.data_offset.saturating_add(1);
        self.seek(trace, target)?;
        let raw = byte.map_or_else(|| profile.eof_word(), u32::from);
        let intermediate = self.convert(trace, word, raw)?;
        let _: u32 = self.convert(trace, 121, intermediate)?;
        self.selected = index;
        Ok(())
    }

    fn rotate(
        &mut self,
        trace: &mut SignedSingleTrace,
        target: u32,
        word: u32,
    ) -> Result<u32, String> {
        self.seek(trace, target)?;
        let rotated = rotate_saved_signed_word(word);
        let effect = (
            self.code,
            7_174_485u32.saturating_add(target),
            word,
            rotated,
        );
        trace.rotations.push(effect);
        if word != rotated {
            trace.changes.push(effect);
        }
        self.emit(trace, b'*');
        self.data_offset = target.saturating_add(1);
        Ok(rotated)
    }

    fn seek(
        &mut self,
        trace: &mut SignedSingleTrace,
        target: u32,
    ) -> Result<(), String> {
        let reset = (self.reset_offset..=self.reset_offset.saturating_add(24))
            .step_by(6)
            .find(|&offset| offset >= self.data_offset)
            .ok_or("saved signed reset extent overflow")?;
        for _ in self.data_offset..reset {
            self.emit(trace, b'o');
        }
        self.emit(trace, b'j');
        self.emit(trace, b'j');
        for _ in 0..target {
            self.emit(trace, b'o');
        }
        self.data_offset = target;
        Ok(())
    }

    fn select(
        &mut self,
        trace: &mut SignedSingleTrace,
        index: u8,
        original: u32,
    ) -> Result<(), String> {
        let target = 1u32.saturating_add(u32::from(index).saturating_mul(6));
        let mut word = original;
        for _ in 0usize..15 {
            word = self.rotate(trace, target, word)?;
        }
        self.selected = index;
        Ok(())
    }
}

#[derive(Debug, Default, Eq, PartialEq)]
struct SignedSingleTrace {
    changes: Vec<SignedDataWrite>,
    code: Vec<SignedCodeEffect>,
    conversions: Vec<SignedConversion>,
    reads: Vec<(u32, TraceInput)>,
    rotations: Vec<SignedDataWrite>,
    writes: Vec<(u32, u8)>,
}

impl SignedSingleTrace {
    fn observe(&mut self, step: &ProfileStepTrace) {
        let position = step.before.registers.code_pointer;
        self.code.push((position, step.decoded));
        if let Some(value) = step.input {
            self.reads.push((position, value));
        }
        if let Some(value) = step.output {
            self.writes.push((position, value));
        }
        if let Some(change) = step.memory_delta.data {
            self.changes.push((
                position,
                change.address,
                change.before,
                change.after,
            ));
        }
        if let Some(operand) = step.memory_reads.data {
            match step.decoded {
                Some(b'*') => self.rotations.push((
                    position,
                    operand.address,
                    operand.value,
                    step.after.registers.accumulator,
                )),
                Some(b'p') => self.conversions.push((
                    position,
                    operand.address,
                    operand.value,
                    step.before.registers.accumulator,
                    step.after.registers.accumulator,
                )),
                _ => {},
            }
        }
    }
}

type StageFile = (PathBuf, fs::File);

#[derive(Clone, Copy)]
struct LiteralWriteWitness {
    admission_label: &'static str,
    count: usize,
    decode_error: &'static str,
    geometry_error: &'static str,
}

struct ScratchShape<'source> {
    decoded: &'source [u8],
    disjoint: bool,
    relocations: Vec<usize>,
    revisits: bool,
    target: usize,
}

struct TwoReadExpectation {
    expected_consumed: usize,
    expected_output: Vec<u8>,
    expected_reads: Vec<(u32, TraceInput)>,
    expected_writes: Vec<(u32, u8)>,
    steps: usize,
}

struct VerifiedSource {
    effect_witness: Option<SourceEffectWitness>,
    source: Vec<u8>,
    steps: usize,
}

fn parse_operation(token: &str) -> Result<LinearOpcode, String> {
    match token {
        "crazy" => Ok(LinearOpcode::CrazyData),
        "halt" => Ok(LinearOpcode::Halt),
        "input" => Ok(LinearOpcode::InputWord),
        "nop" => Ok(LinearOpcode::NoOperation),
        "output" => Ok(LinearOpcode::OutputByte),
        "relocate" => Ok(LinearOpcode::RelocateDataPointer),
        "rotate" => Ok(LinearOpcode::RotateData),
        _ => {
            let Some(raw) = token.strip_prefix("jump:") else {
                return Err(format!("unsupported machine opcode: {token}"));
            };
            if raw.is_empty() || !raw.bytes().all(|byte| byte.is_ascii_digit())
            {
                return Err(String::from(
                    "jump target must be an unsigned decimal address",
                ));
            }
            let target = raw.parse::<u32>().map_err(|error| {
                format!("jump target exceeds supported code address: {error}")
            })?;
            Ok(LinearOpcode::JumpForward { target })
        },
    }
}

fn parse_auto_layout_operation(
    token: &str,
) -> Result<PaddedForwardStep, String> {
    match token {
        "jump" => Ok(PaddedForwardStep::Jump),
        "auto-relocate" => Ok(PaddedForwardStep::AutoRelocate),
        _ => {
            let operation = parse_operation(token)?;
            if matches!(operation, LinearOpcode::JumpForward { .. }) {
                Err(String::from(
                    "--auto-layout accepts symbolic jump, not jump:TARGET",
                ))
            } else {
                Ok(PaddedForwardStep::Instruction(operation))
            }
        },
    }
}

fn parse_auto_layout(
    arguments: &mut impl Iterator<Item = OsString>,
) -> Result<SourceSpec, String> {
    let mut operations = Vec::new();
    for raw in arguments {
        if operations.len() >= MAX_OPERATIONS {
            return Err(String::from("too many auto-layout operation tokens"));
        }
        let token = raw.into_string().map_err(|_error| {
            String::from("auto-layout token must be UTF-8")
        })?;
        operations.push(parse_auto_layout_operation(&token)?);
    }
    if operations.is_empty() {
        return Err(String::from("missing auto-layout operation tokens"));
    }
    Ok(SourceSpec::AutoLayout(operations))
}

fn effect_mode(token: &OsStr) -> Option<ByteTraceMode> {
    EFFECT_MODES
        .iter()
        .find_map(|(flag, mode)| (token == OsStr::new(flag)).then_some(*mode))
        .or_else(|| {
            LEGACY_LITERAL_MODES
                .iter()
                .find(|mode| token == OsStr::new(mode.flag))
                .map(ByteTraceMode::LegacyLiteral)
        })
}

fn parse_canonical_source(
    first: OsString,
    effect: Option<ByteTraceMode>,
    arguments: &mut impl Iterator<Item = OsString>,
) -> Result<SourceSpec, String> {
    let (kind, mode) = if let Some(mode) = effect {
        (
            arguments
                .next()
                .ok_or("missing canonical wire input mode")?,
            mode,
        )
    } else {
        (first, ByteTraceMode::AdjacentEcho)
    };
    let uses_file = kind == OsStr::new(TERNARY_FILE_ARG)
        || kind == OsStr::new(TYPED_FILE_ARG);
    let uses_stdin = kind == OsStr::new(TERNARY_STDIN_ARG)
        || kind == OsStr::new(TYPED_STDIN_ARG);
    if !uses_file && !uses_stdin {
        return Err(String::from(concat!(
            "effect mode requires --ternary-file, --typed-file, ",
            "--ternary-stdin or --typed-stdin"
        )));
    }
    let source = if uses_stdin {
        if arguments.next().is_some() {
            return Err(String::from(
                "canonical stdin mode accepts no input path",
            ));
        }
        if kind == OsStr::new(TERNARY_STDIN_ARG) {
            SourceSpec::CanonicalTernaryStdin { mode }
        } else {
            SourceSpec::CanonicalTypedStdin { mode }
        }
    } else {
        let path = PathBuf::from(
            arguments.next().ok_or("missing canonical wire path")?,
        );
        if arguments.next().is_some() {
            return Err(String::from(
                "canonical wire mode accepts exactly one input path",
            ));
        }
        if kind == OsStr::new(TERNARY_FILE_ARG) {
            SourceSpec::CanonicalTernaryFile { path, mode }
        } else {
            SourceSpec::CanonicalTypedFile { path, mode }
        }
    };
    Ok(source)
}

fn parse_source(
    arguments: &mut impl Iterator<Item = OsString>,
) -> Result<SourceSpec, String> {
    let first = arguments
        .next()
        .ok_or("missing machine operations or canonical wire argument")?;
    let mode = effect_mode(&first);
    let source = if first == OsStr::new(AUTO_LAYOUT_ARG) {
        return parse_auto_layout(arguments);
    } else if first == OsStr::new(TERNARY_FILE_ARG)
        || first == OsStr::new(TYPED_FILE_ARG)
        || first == OsStr::new(TERNARY_STDIN_ARG)
        || first == OsStr::new(TYPED_STDIN_ARG)
        || mode.is_some()
    {
        return parse_canonical_source(first, mode, arguments);
    } else {
        let first_token = first
            .into_string()
            .map_err(|_error| String::from("opcode token must be UTF-8"))?;
        let mut operations = vec![parse_operation(&first_token)?];
        for raw_token in arguments {
            if operations.len() >= MAX_OPERATIONS {
                return Err(String::from("too many machine opcode tokens"));
            }
            let token = raw_token
                .into_string()
                .map_err(|_error| String::from("opcode token must be UTF-8"))?;
            operations.push(parse_operation(&token)?);
        }
        SourceSpec::MachineOperations(operations)
    };
    Ok(source)
}

fn parse_arguments(
    mut arguments: impl Iterator<Item = OsString>,
) -> Result<CommandSpec, String> {
    if arguments.next().as_deref() != Some(OsStr::new(PROFILE_ARG)) {
        return Err(String::from("expected --profile <canonical-id>"));
    }
    let profile = arguments
        .next()
        .ok_or("missing target profile")?
        .into_string()
        .map_err(|_error| String::from("profile must be UTF-8"))?;
    if arguments.next().as_deref() != Some(OsStr::new(OUTPUT_ARG)) {
        return Err(String::from("expected --output <path>.malbolge"));
    }
    let output = PathBuf::from(arguments.next().ok_or("missing output path")?);
    let next = arguments.next();
    let capsule = next.as_deref() == Some(OsStr::new(CAPSULE_ARG));
    if (capsule
        && arguments.next().as_deref() != Some(OsStr::new(DELIMITER_ARG)))
        || (!capsule && next.as_deref() != Some(OsStr::new(DELIMITER_ARG)))
    {
        return Err(String::from(
            "expected optional --capsule then -- before opcode tokens",
        ));
    }
    let source = parse_source(&mut arguments)?;
    Ok(CommandSpec {
        capsule,
        output,
        profile,
        source,
    })
}

fn fresh_stage_basename(name: &str) -> String {
    let named = format!(".{name}.stage-{}", id());
    if named.len() <= MAX_STAGE_BASENAME_BYTES {
        return named;
    }
    // This noncryptographic digest is only a deterministic *name hint*, not
    // an integrity authority. All candidates still require create_new(true), so
    // even a forced digest collision cannot overwrite a prior stage.
    let digest =
        name.as_bytes()
            .iter()
            .fold(STAGE_NAME_FNV_OFFSET, |hash, byte| {
                (hash ^ u64::from(*byte)).wrapping_mul(STAGE_NAME_FNV_PRIME)
            });
    format!(".layout-{digest:016x}.stage-{}", id())
}

fn open_fresh_stage(path: &Path, name: &str) -> Result<StageFile, String> {
    let basename = fresh_stage_basename(name);
    for attempt in 0..MAX_STAGE_NAME_ATTEMPTS {
        let staged = if attempt == 0 {
            path.with_file_name(&basename)
        } else {
            path.with_file_name(format!("{basename}-{attempt}"))
        };
        match OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&staged)
        {
            Ok(file) => return Ok((staged, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {},
            Err(error) => {
                return Err(format!("cannot open fresh stage: {error}"));
            },
        }
    }
    Err(String::from(
        "cannot open fresh stage: all staging names occupied",
    ))
}

// The staging inode starts with one link and has exactly two links after
// atomic publication (staging + final). An extra link gives a foreign writer
// another pathname to mutate an otherwise verified executable artifact.
#[cfg(unix)]
fn has_exact_link_count(metadata: &fs::Metadata, expected: u64) -> bool {
    use std::os::unix::fs::MetadataExt as _;

    metadata.nlink() == expected
}

#[cfg(windows)]
fn has_exact_link_count(metadata: &fs::Metadata, expected: u64) -> bool {
    use std::os::windows::fs::MetadataExt as _;

    u32::try_from(expected)
        .ok()
        .is_some_and(|count| metadata.number_of_links() == Some(count))
}

#[cfg(not(any(unix, windows)))]
fn has_exact_link_count(_metadata: &fs::Metadata, _expected: u64) -> bool {
    true
}

fn verify_fsynced_stage(
    staged: &Path,
    file: &mut fs::File,
    expected: &[u8],
    admission: (&fs::Metadata, u64, &Path),
) -> Result<(), String> {
    // Pin link count and resolved pathname independently of metadata observed
    // after publication hooks, so redirected ancestors cannot reset identity.
    let (initial, expected_links, resolved_path) = admission;
    let check_identity = |opened: &fs::File| {
        let descriptor = opened.metadata().map_err(|error| {
            format!("cannot inspect staged descriptor: {error}")
        })?;
        let named = fs::symlink_metadata(staged).map_err(|error| {
            format!("cannot inspect staged pathname: {error}")
        })?;
        if !has_exact_link_count(&descriptor, expected_links)
            || !has_exact_link_count(&named, expected_links)
        {
            return Err(String::from(
                "staged output has an external hard link",
            ));
        }
        // Inode checks alone cannot detect renaming the parent directory
        // and installing a symlink back to that same regular inode.
        let observed_path = fs::canonicalize(staged).map_err(|error| {
            format!("cannot resolve staged pathname: {error}")
        })?;
        if observed_path != resolved_path {
            return Err(String::from(
                "staged output resolved pathname changed",
            ));
        }
        if !canonical_wire_metadata_matches(initial, &descriptor)
            || !canonical_wire_metadata_matches(initial, &named)
        {
            return Err(String::from(
                "staged output inode or contents changed after sync",
            ));
        }
        Ok(())
    };
    let expected_len = u64::try_from(expected.len()).map_err(|_error| {
        String::from("staged output length exceeds host range")
    })?;
    if !initial.is_file() || initial.len() != expected_len {
        return Err(String::from(
            "staged output size disagrees with verified source",
        ));
    }
    check_identity(file)?;
    file.rewind()
        .map_err(|error| format!("cannot rewind staged descriptor: {error}"))?;
    // Never reopen an attacker-swappable stage pathname (FIFO or symlink),
    // and never allocate beyond the exact source length plus a one-byte probe.
    let mut observed = Vec::new();
    let _count = (&mut *file)
        .take(expected_len.saturating_add(1))
        .read_to_end(&mut observed)
        .map_err(|error| format!("cannot reread staged descriptor: {error}"))?;
    if observed != expected {
        return Err(String::from("staged output differs from verified source"));
    }
    check_identity(file)
}

fn publish_new(path: &Path, bytes: &[u8]) -> Result<(), String> {
    publish_new_with_stage_hook(path, bytes, |_staged| Ok(()))
}

fn publish_new_with_stage_hook(
    path: &Path,
    bytes: &[u8],
    after_sync: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), String> {
    publish_new_with_hooks(path, bytes, after_sync, |_published| Ok(()))
}

fn publish_new_with_hooks(
    path: &Path,
    bytes: &[u8],
    after_sync: impl FnOnce(&Path) -> Result<(), String>,
    after_link: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), String> {
    publish_new_with_directory_sync_hook(
        path,
        bytes,
        after_sync,
        after_link,
        sync_published_directory,
    )
}

// Syncing the inode alone does not make a newly linked directory entry durable.
// Windows does not support opening directories through std::fs::File; retain
// the previous best-effort boundary there rather than rejecting valid output.
fn sync_published_directory(directory: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        // Use the nonblocking Linux descriptor opener so a pathname raced
        // from a directory to a FIFO cannot stall the durability barrier.
        let opened = open_canonical_file(directory).map_err(|error| {
            format!("cannot open publication directory: {error}")
        })?;
        let metadata = opened.metadata().map_err(|error| {
            format!("cannot inspect publication directory: {error}")
        })?;
        if !metadata.is_dir() {
            return Err(String::from(
                "publication sync target is not a directory",
            ));
        }
        opened.sync_all().map_err(|error| {
            format!("cannot sync publication directory: {error}")
        })
    }
    #[cfg(not(unix))]
    {
        let _directory = directory;
        Ok(())
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "separate stage, link and directory-sync failure injection hooks"
)]
fn publish_new_with_directory_sync_hook(
    path: &Path,
    bytes: &[u8],
    after_sync: impl FnOnce(&Path) -> Result<(), String>,
    after_link: impl FnOnce(&Path) -> Result<(), String>,
    sync_directory: impl FnMut(&Path) -> Result<(), String>,
) -> Result<(), String> {
    publish_new_with_postverify_hook(
        path,
        bytes,
        after_sync,
        after_link,
        sync_directory,
        |_stage| Ok(()),
    )
}

fn verified_output_basename(path: &Path) -> Result<&str, String> {
    if path.extension() != Some(OsStr::new(MALBOLGE_EXTENSION)) {
        return Err(String::from("output must have a .malbolge extension"));
    }
    path.file_name()
        .and_then(OsStr::to_str)
        .ok_or_else(|| String::from("output needs a UTF-8 filename"))
}

fn verify_cleaned_publication(
    paths: (&Path, Option<&Path>),
    bytes: &[u8],
    file: &mut fs::File,
    sync_directory: &mut impl FnMut(&Path) -> Result<(), String>,
) -> Result<(), String> {
    let (path, resolved_target) = paths;
    let target =
        resolved_target.ok_or("missing original resolved output path")?;
    let parent = target.parent().ok_or("cannot identify cleanup directory")?;
    // A synced final link does not persist the subsequent stage unlink.
    // Sync the same resolved directory again before reporting success.
    sync_directory(parent)?;
    let final_metadata = file
        .metadata()
        .map_err(|error| format!("cannot inspect cleaned output: {error}"))?;
    verify_fsynced_stage(path, file, bytes, (&final_metadata, 1, target))
}

fn cleanup_original_stage(
    staged: &Path,
    opened: io::Result<fs::Metadata>,
) -> Result<(), String> {
    match (opened, fs::symlink_metadata(staged)) {
        (Ok(original), Ok(named))
            if canonical_wire_metadata_matches(&original, &named) =>
        {
            fs::remove_file(staged).map_err(|error| {
                format!("stage cleanup failed after publication: {error}")
            })
        },
        // A pre-unlinked stage is safe only if its inode now has the final
        // link.
        (Ok(original), Err(error))
            if error.kind() == io::ErrorKind::NotFound
                && cfg!(any(unix, windows))
                && has_exact_link_count(&original, 1) =>
        {
            Ok(())
        },
        (Ok(_), Ok(_)) => {
            Err(String::from("stage cleanup rejected substituted pathname"))
        },
        (Ok(_), Err(error)) => {
            Err(format!("stage cleanup cannot inspect path: {error}"))
        },
        (Err(error), _) => {
            Err(format!("stage cleanup cannot inspect inode: {error}"))
        },
    }
}

fn verify_linked_publication(
    (path, resolved_target): (&Path, &Path),
    file: &mut fs::File,
    bytes: &[u8],
    sync_directory: &mut impl FnMut(&Path) -> Result<(), String>,
) -> Result<(), String> {
    let opened = file
        .metadata()
        .map_err(|error| format!("cannot inspect published stage: {error}"))?;
    let published = fs::symlink_metadata(path)
        .map_err(|error| format!("cannot inspect published target: {error}"))?;
    if !canonical_wire_metadata_matches(&opened, &published) {
        return Err(String::from(
            "published target inode changed after stage admission",
        ));
    }
    // The hard link exposes a writable inode. Recheck the final path and
    // exact bytes before claiming success; late mutation leaves an already
    // published target but cannot be falsely called a verified artifact.
    verify_fsynced_stage(path, file, bytes, (&opened, 2, resolved_target))?;
    // The final no-clobber hard link must survive a host crash before
    // reporting success. Sync the originally resolved parent, never a
    // newly redirected symlinked parent of the requested output path.
    let parent = resolved_target
        .parent()
        .ok_or("cannot identify publication directory")?;
    sync_directory(parent)?;
    // The durability barrier is not the end of the trust boundary: a
    // competing writer may replace the final name or rewrite its inode
    // while that directory is being synced. Check the same original
    // descriptor, pathname, link count and exact bytes once more before
    // declaring the published artifact verified.
    verify_fsynced_stage(path, file, bytes, (&opened, 2, resolved_target))?;
    Ok(())
}

#[expect(
    clippy::too_many_arguments,
    reason = "inject a stage cleanup race after final admission"
)]
fn publish_new_with_postverify_hook(
    path: &Path,
    bytes: &[u8],
    after_sync: impl FnOnce(&Path) -> Result<(), String>,
    after_link: impl FnOnce(&Path) -> Result<(), String>,
    mut sync_directory: impl FnMut(&Path) -> Result<(), String>,
    after_final_verify: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), String> {
    let name = verified_output_basename(path)?;
    // A crashed publisher may leave its stage behind, and PIDs get recycled.
    // Create only a fresh path; never remove or reuse any collided stage.
    let (staged, mut file) = open_fresh_stage(path, name)?;
    let mut resolved_final_path = None;
    let outcome = (|| {
        // Capture the originally opened stage location before any externally
        // observable write or verification hooks. Stable symlinked parents are
        // allowed; a later symlink rebound to a moved directory is not.
        let resolved_stage = fs::canonicalize(&staged).map_err(|error| {
            format!("cannot resolve original stage: {error}")
        })?;
        let resolved_target = resolved_stage.with_file_name(name);
        resolved_final_path = Some(resolved_target.clone());
        file.write_all(bytes)
            .map_err(|error| format!("stage write failed: {error}"))?;
        file.sync_all()
            .map_err(|error| format!("stage sync failed: {error}"))?;
        let initial = file
            .metadata()
            .map_err(|error| format!("cannot inspect synced stage: {error}"))?;
        after_sync(&staged)?;
        verify_fsynced_stage(
            &staged,
            &mut file,
            bytes,
            (&initial, 1, &resolved_stage),
        )?;
        fs::hard_link(&staged, path)
            .map_err(|error| format!("cannot publish new target: {error}"))?;
        after_link(path)?;
        verify_linked_publication(
            (path, &resolved_target),
            &mut file,
            bytes,
            &mut sync_directory,
        )?;
        after_final_verify(&staged)?;
        Ok(())
    })();
    // Retire only our own original staging inode. A stage pathname swapped
    // after the exclusive create belongs to the other writer and is preserved.
    let cleanup = cleanup_original_stage(&staged, file.metadata());
    // Unlinking the stage changes inode ctime and its link count. Re-admit the
    // original descriptor and final pathname *after* cleanup, requiring the
    // final output to be its only surviving hard link. A foreign alias created
    // after the last pre-cleanup verification must not authorize success.
    let post_cleanup = if outcome.is_ok() && cleanup.is_ok() {
        verify_cleaned_publication(
            (path, resolved_final_path.as_deref()),
            bytes,
            &mut file,
            &mut sync_directory,
        )
    } else {
        Ok(())
    };
    drop(file);
    // A committed final file survives a failed cleanup, but a surviving stage
    // or external alias remains a writable hard link. Never claim success
    // without final identity, byte and link-count admission after cleanup.
    // Never remove a foreign staging path; retain any primary publication
    // error.
    outcome.and(cleanup).and(post_cleanup)
}

// On Linux/Android use nonblocking open first, *then* inspect the actual
// opened descriptor. A writerless FIFO (or one substituted for a regular
// symlink) cannot block acquisition; subsequent fstat refuses that handle.
// Ordinary regular-file symlinks remain valid.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn open_canonical_file(path: &Path) -> io::Result<fs::File> {
    use std::os::unix::fs::OpenOptionsExt as _;

    // Linux asm-generic fcntl.h: O_NONBLOCK = 1 << 11. Regular files ignore
    // this status bit for reads; FIFO opens cannot wait for a writer.
    const LINUX_O_NONBLOCK: i32 = 1 << 11;
    OpenOptions::new()
        .read(true)
        .custom_flags(LINUX_O_NONBLOCK)
        .open(path)
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn open_canonical_file(path: &Path) -> io::Result<fs::File> {
    fs::File::open(path)
}

// A bounded read is not a stable snapshot unless the opened file and its
// source pathname still identify the same unchanged inode afterwards.
#[cfg(unix)]
fn canonical_wire_metadata_matches(
    before: &fs::Metadata,
    after: &fs::Metadata,
) -> bool {
    use std::os::unix::fs::MetadataExt as _;

    before.is_file()
        && after.is_file()
        && before.dev() == after.dev()
        && before.ino() == after.ino()
        && before.len() == after.len()
        && before.mtime() == after.mtime()
        && before.mtime_nsec() == after.mtime_nsec()
        && before.ctime() == after.ctime()
        && before.ctime_nsec() == after.ctime_nsec()
}

#[cfg(windows)]
fn canonical_wire_metadata_matches(
    before: &fs::Metadata,
    after: &fs::Metadata,
) -> bool {
    use std::os::windows::fs::MetadataExt as _;

    before.is_file()
        && after.is_file()
        && before.len() == after.len()
        && before.volume_serial_number().is_some()
        && before.volume_serial_number() == after.volume_serial_number()
        && before.file_index().is_some()
        && before.file_index() == after.file_index()
        && before.last_write_time() == after.last_write_time()
        && before.change_time() == after.change_time()
}

#[cfg(not(any(unix, windows)))]
fn canonical_wire_metadata_matches(
    before: &fs::Metadata,
    after: &fs::Metadata,
) -> bool {
    before.is_file()
        && after.is_file()
        && before.len() == after.len()
        && before.modified().ok().is_some()
        && before.modified().ok() == after.modified().ok()
}

fn read_canonical_wire(path: &Path, kind: &str) -> Result<Vec<u8>, String> {
    read_canonical_wire_with_reader(path, kind, |file, bytes| {
        file.take(MAX_CANONICAL_WIRE_BYTES.saturating_add(1))
            .read_to_end(bytes)
    })
}

fn admit_wire_read_receipt(
    kind: &str,
    reported: usize,
    collected: usize,
) -> Result<(), String> {
    if reported != collected {
        return Err(format!(
            "canonical {kind} wire read count disagrees with collected bytes",
        ));
    }
    Ok(())
}

fn verify_canonical_wire_metadata(
    file: &fs::File,
    path: &Path,
    kind: &str,
    metadata: &fs::Metadata,
) -> Result<(), String> {
    let after = file.metadata().map_err(|error| {
        format!("cannot recheck canonical {kind} wire: {error}")
    })?;
    let current = fs::metadata(path).map_err(|error| {
        format!("cannot recheck canonical {kind} path: {error}")
    })?;
    if !canonical_wire_metadata_matches(metadata, &after)
        || !canonical_wire_metadata_matches(metadata, &current)
    {
        return Err(String::from("canonical wire changed during read"));
    }
    Ok(())
}

fn corroborate_reader_bytes(
    file: &mut fs::File,
    kind: &str,
    bytes: &[u8],
) -> Result<(), String> {
    // A correct byte count alone does not bind a replaceable reader's
    // returned buffer to the opened descriptor. Independently reread the
    // same bounded file before accepting compiler input bytes.
    file.rewind().map_err(|error| {
        format!("cannot rewind canonical {kind} wire: {error}")
    })?;
    let mut source_bytes = Vec::new();
    let _count = (&mut *file)
        .take(MAX_CANONICAL_WIRE_BYTES.saturating_add(1))
        .read_to_end(&mut source_bytes)
        .map_err(|error| {
            format!("cannot corroborate canonical {kind} wire: {error}")
        })?;
    if source_bytes != bytes {
        return Err(format!(
            "canonical {kind} wire reader bytes disagree with opened source",
        ));
    }
    Ok(())
}

fn admit_opened_wire_metadata(
    file: &fs::File,
    path: &Path,
    kind: &str,
) -> Result<fs::Metadata, String> {
    let metadata = file.metadata().map_err(|error| {
        format!("cannot inspect canonical {kind} wire: {error}")
    })?;
    if !metadata.is_file()
        || metadata.len() == 0
        || metadata.len() > MAX_CANONICAL_WIRE_BYTES
    {
        return Err(String::from(
            "canonical wire must be a nonempty bounded regular file",
        ));
    }
    let before = fs::metadata(path).map_err(|error| {
        format!("cannot inspect canonical {kind} path: {error}")
    })?;
    if !canonical_wire_metadata_matches(&metadata, &before) {
        return Err(String::from("canonical wire changed during read"));
    }
    Ok(metadata)
}

fn read_canonical_wire_with_reader(
    path: &Path,
    kind: &str,
    read: impl FnOnce(&mut fs::File, &mut Vec<u8>) -> io::Result<usize>,
) -> Result<Vec<u8>, String> {
    // Linux/Android open the descriptor nonblocking and inspect that very
    // handle. Other platforms retain the bounded pre-open pathname guard.
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    {
        let path_metadata = fs::metadata(path).map_err(|error| {
            format!("cannot inspect canonical {kind} path: {error}")
        })?;
        if !path_metadata.is_file()
            || path_metadata.len() == 0
            || path_metadata.len() > MAX_CANONICAL_WIRE_BYTES
        {
            return Err(String::from(
                "canonical wire must be a nonempty bounded regular file",
            ));
        }
    }
    // A changed parent may lead through a symlink to another hard link of
    // the exact same inode. Metadata equality alone cannot bind that path.
    // Linux exposes the actual opened dentry through /proc/self/fd; check
    // it both before and after the caller-supplied bounded reader.
    #[cfg(target_os = "linux")]
    let expected_opened_path = fs::canonicalize(path).map_err(|error| {
        format!("cannot resolve canonical {kind} path: {error}")
    })?;
    let mut file = open_canonical_file(path).map_err(|error| {
        format!("cannot open canonical {kind} wire: {error}")
    })?;
    #[cfg(target_os = "linux")]
    verify_opened_canonical_path(&file, &expected_opened_path, kind)?;
    let metadata = admit_opened_wire_metadata(&file, path, kind)?;
    let mut bytes = Vec::new();
    let bytes_read = read(&mut file, &mut bytes).map_err(|error| {
        format!("cannot read canonical {kind} wire: {error}")
    })?;
    admit_wire_read_receipt(kind, bytes_read, bytes.len())?;
    let length = u64::try_from(bytes.len())
        .map_err(|_error| String::from("ternary wire length overflow"))?;
    if length > MAX_CANONICAL_WIRE_BYTES || length != metadata.len() {
        return Err(String::from(
            "ternary wire read length disagrees with bounded file",
        ));
    }
    // Reject observed source or pathname mutation before attributing any
    // mismatch to the reader's returned bytes.
    verify_canonical_wire_metadata(&file, path, kind, &metadata)?;
    #[cfg(target_os = "linux")]
    {
        verify_opened_canonical_path(&file, &expected_opened_path, kind)?;
        verify_requested_canonical_path(path, &expected_opened_path, kind)?;
    }
    corroborate_reader_bytes(&mut file, kind, &bytes)?;
    verify_canonical_wire_metadata(&file, path, kind, &metadata)?;
    #[cfg(target_os = "linux")]
    {
        verify_opened_canonical_path(&file, &expected_opened_path, kind)?;
        verify_requested_canonical_path(path, &expected_opened_path, kind)?;
    }
    Ok(bytes)
}

// The opened descriptor can still name its original physical path after an
// initially stable parent symlink is rebound to a different hard link of the
// same inode. The caller's requested path must still resolve to that source.
#[cfg(target_os = "linux")]
fn verify_requested_canonical_path(
    path: &Path,
    expected: &Path,
    kind: &str,
) -> Result<(), String> {
    let current = fs::canonicalize(path).map_err(|error| {
        format!("cannot resolve canonical {kind} path after read: {error}")
    })?;
    if current != expected {
        return Err(String::from(
            "canonical wire requested path changed during read",
        ));
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn verify_opened_canonical_path(
    file: &fs::File,
    expected: &Path,
    kind: &str,
) -> Result<(), String> {
    use std::os::fd::AsRawFd as _;
    let descriptor_path = format!("/proc/self/fd/{}", file.as_raw_fd());
    let opened_path = fs::read_link(descriptor_path).map_err(|error| {
        format!("cannot inspect canonical {kind} opened path: {error}")
    })?;
    if opened_path != expected {
        return Err(String::from(
            "canonical wire opened path changed during read",
        ));
    }
    Ok(())
}

fn read_canonical_stdin(kind: &str) -> Result<Vec<u8>, String> {
    // Input must finish (EOF), but memory is bounded even if the writer
    // supplies an unlimited stream. Never publish until canonical admission.
    let mut bytes = Vec::new();
    let _read = io::stdin()
        .lock()
        .take(MAX_CANONICAL_WIRE_BYTES.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|error| {
            format!("cannot read canonical {kind} stdin: {error}")
        })?;
    if bytes.is_empty()
        || u64::try_from(bytes.len())
            .map_err(|_error| "canonical stdin length overflow")?
            > MAX_CANONICAL_WIRE_BYTES
    {
        return Err(String::from(
            "canonical stdin must be nonempty and at most 1 MiB",
        ));
    }
    Ok(bytes)
}

// Independently authenticate the exact literal/output SSA pairs in the
// canonical wire. The width remains fixed by the existing closed CLI mode.
fn checked_literal_witness(
    operations: &[TernaryOperation],
    width: usize,
    label: &str,
) -> Result<Vec<u8>, String> {
    let (pairs, remainder) = operations.as_chunks::<2>();
    let [TernaryOperation::ReturnVoid { .. }] = remainder else {
        return Err(format!("missing {label} return"));
    };
    if pairs.len() != width {
        return Err(format!("missing {label} effects"));
    }
    let mut bytes = Vec::with_capacity(width);
    for [constant, output] in pairs {
        let (
            TernaryOperation::MaterializeU8 { result, scalar, .. },
            TernaryOperation::ByteOutput { value, .. },
        ) = (constant, output)
        else {
            return Err(format!("missing {label} effects"));
        };
        if result != value {
            return Err(format!("{label} SSA mismatch"));
        }
        bytes.push(scalar.bits());
    }
    Ok(bytes)
}

fn ternary_encoder(
    mode: ByteTraceMode,
) -> Result<LegacyTernaryEncoder, String> {
    let encoder: LegacyTernaryEncoder = match mode {
        ByteTraceMode::TwoReadEofBranch => {
            return Err(String::from(
                "two-read EOF branch requires canonical typed IR",
            ));
        },
        ByteTraceMode::SignedClusterEcho
        | ByteTraceMode::SignedDoubleEcho
        | ByteTraceMode::SignedSavedEcho
        | ByteTraceMode::SignedSecondEcho
        | ByteTraceMode::SignedSingleEcho => {
            return Err(String::from(
                "signed echo requires canonical typed IR",
            ));
        },
        ByteTraceMode::AdjacentEcho => encode_successful_byte_echo,
        ByteTraceMode::BoundedStaticLiteralStream => {
            encode_bounded_static_literal_stream
        },
        ByteTraceMode::DiscardedGetchar => encode_discarded_getchar,
        ByteTraceMode::DiscardedInputLiteral => encode_discarded_input_literal,
        ByteTraceMode::EmptyVoid => encode_empty_void_function,
        ByteTraceMode::InitialZero => encode_initial_zero_outputs,
        ByteTraceMode::LatestRead => encode_successful_latest_byte_trace,
        ByteTraceMode::ZeroPrefixedLatest => {
            encode_zero_prefixed_latest_byte_trace
        },
        ByteTraceMode::IdentityByteBitcast => encode_latest_byte_identity_trace,
        ByteTraceMode::RotatedLiteral => encode_rotated_byte_literal,
        ByteTraceMode::ZeroThenLiteral => encode_zero_then_literal,
        ByteTraceMode::DistinctLiteralPair => encode_distinct_literal_pair,
        ByteTraceMode::DistinctLiteralTriple => encode_distinct_literal_triple,
        ByteTraceMode::DistinctLiteralQuad => encode_distinct_literal_quad,
        ByteTraceMode::LegacyLiteral(literal_mode) => literal_mode.encode,
    };
    Ok(encoder)
}

fn verified_ternary_bytes(
    bytes: &[u8],
    mode: ByteTraceMode,
    profile: &'static ProfileDescriptor,
) -> Result<VerifiedSource, String> {
    let program = canonical_ternary_program(bytes).map_err(|error| {
        format!("canonical ternary wire rejected: {error:?}")
    })?;
    let layout =
        ternary_encoder(mode)?(&program, profile).map_err(|error| {
            format!("ternary byte-trace bridge rejected: {error:?}")
        })?;
    if layout.profile_id() != profile.id()
        || layout.profile_fingerprint() != profile.fingerprint()
    {
        return Err(String::from(
            "ternary source profile mismatch after admission",
        ));
    }
    let operations = &program
        .functions
        .first()
        .ok_or("bridge accepted no ternary function")?
        .operations;
    let effect_witness = source_effect_witness(mode, operations)?;
    Ok(VerifiedSource {
        effect_witness,
        source: layout.source().to_vec(),
        steps: layout.executed_code_positions().len(),
    })
}

fn signed_literal_witness(
    operations: &[TernaryOperation],
) -> Result<Option<SourceEffectWitness>, String> {
    let Some((TernaryOperation::ReturnVoid { .. }, effects)) =
        operations.split_last()
    else {
        return Err(String::from("missing signed-input literal return"));
    };
    let Some((TernaryOperation::ByteOutput { value, .. }, prefix)) =
        effects.split_last()
    else {
        return Err(String::from("missing signed-input literal output"));
    };
    let Some((TernaryOperation::MaterializeU8 { result, scalar, .. }, reads)) =
        prefix.split_last()
    else {
        return Err(String::from("missing signed-input literal scalar"));
    };
    if reads.is_empty()
        || reads.len() > 2
        || result != value
        || !reads.iter().all(|operation| {
            matches!(operation, TernaryOperation::GetcharI32 { .. })
        })
    {
        return Err(String::from("missing signed-input literal effects"));
    }
    Ok(Some(SourceEffectWitness::DiscardedInputLiteral {
        byte: scalar.bits(),
        reads: reads.len(),
    }))
}

fn small_literal_witness(
    mode: ByteTraceMode,
    operations: &[TernaryOperation],
) -> Result<Option<SourceEffectWitness>, String> {
    let (width, label) = match mode {
        ByteTraceMode::ZeroThenLiteral => (2, "zero-then-literal"),
        ByteTraceMode::DistinctLiteralPair => (2, "distinct-literal-pair"),
        ByteTraceMode::DistinctLiteralTriple => (3, "distinct-literal-triple"),
        ByteTraceMode::DistinctLiteralQuad => (4, "distinct-literal-quad"),
        ByteTraceMode::AdjacentEcho
        | ByteTraceMode::BoundedStaticLiteralStream
        | ByteTraceMode::DiscardedGetchar
        | ByteTraceMode::DiscardedInputLiteral
        | ByteTraceMode::EmptyVoid
        | ByteTraceMode::IdentityByteBitcast
        | ByteTraceMode::InitialZero
        | ByteTraceMode::LatestRead
        | ByteTraceMode::LegacyLiteral(_)
        | ByteTraceMode::RotatedLiteral
        | ByteTraceMode::SignedClusterEcho
        | ByteTraceMode::SignedDoubleEcho
        | ByteTraceMode::SignedSavedEcho
        | ByteTraceMode::SignedSecondEcho
        | ByteTraceMode::SignedSingleEcho
        | ByteTraceMode::TwoReadEofBranch
        | ByteTraceMode::ZeroPrefixedLatest => {
            return Err(String::from("unsupported small literal witness"));
        },
    };
    let bytes = checked_literal_witness(operations, width, label)?;
    let witness = match (mode, bytes.as_slice()) {
        (ByteTraceMode::ZeroThenLiteral, [0, byte]) => {
            SourceEffectWitness::ZeroThenLiteral { byte: *byte }
        },
        (ByteTraceMode::DistinctLiteralPair, [first, second]) => {
            SourceEffectWitness::DistinctLiteralPair {
                first: *first,
                second: *second,
            }
        },
        (ByteTraceMode::DistinctLiteralTriple, [first, second, third]) => {
            SourceEffectWitness::DistinctLiteralTriple {
                bytes: [*first, *second, *third],
            }
        },
        (
            ByteTraceMode::DistinctLiteralQuad,
            [first, second, third, fourth],
        ) => SourceEffectWitness::DistinctLiteralQuad {
            bytes: [*first, *second, *third, *fourth],
        },
        _ => return Err(format!("missing {label} effects")),
    };
    Ok(Some(witness))
}

fn count_byte_outputs(operations: &[TernaryOperation]) -> usize {
    operations
        .iter()
        .filter(|operation| {
            matches!(operation, TernaryOperation::ByteOutput { .. })
        })
        .count()
}

fn successful_byte_effects(
    mode: ByteTraceMode,
    operations: &[TernaryOperation],
) -> Vec<SuccessfulByteEffect> {
    operations
        .iter()
        .filter(|operation| {
            matches!(
                operation,
                TernaryOperation::ByteInput { .. }
                    | TernaryOperation::ByteOutput { .. }
            )
        })
        .scan(false, |seen_input, operation| {
            if matches!(operation, TernaryOperation::ByteInput { .. }) {
                *seen_input = true;
                Some(SuccessfulByteEffect::Input)
            } else if matches!(mode, ByteTraceMode::ZeroPrefixedLatest)
                && !*seen_input
            {
                Some(SuccessfulByteEffect::ZeroOutput)
            } else {
                Some(SuccessfulByteEffect::Output)
            }
        })
        .collect()
}

fn bounded_static_witness(
    operations: &[TernaryOperation],
) -> Result<SourceEffectWitness, String> {
    let width = operations.as_chunks::<2>().0.len();
    if !(7..=11).contains(&width) {
        return Err(String::from("unsupported bounded static stream width"));
    }
    Ok(SourceEffectWitness::BoundedStaticLiteralStream {
        bytes: checked_literal_witness(
            operations,
            width,
            "bounded-static-literal-stream",
        )?,
    })
}

fn rotated_literal_witness(
    operations: &[TernaryOperation],
) -> Result<SourceEffectWitness, String> {
    let [TernaryOperation::MaterializeU8 { scalar, .. }, ..] = operations
    else {
        return Err(String::from("missing seeded byte scalar"));
    };
    Ok(SourceEffectWitness::RotatedLiteral {
        byte: scalar.bits(),
        outputs: count_byte_outputs(operations),
    })
}

fn source_effect_witness(
    mode: ByteTraceMode,
    operations: &[TernaryOperation],
) -> Result<Option<SourceEffectWitness>, String> {
    let witness = match mode {
        ByteTraceMode::BoundedStaticLiteralStream => {
            bounded_static_witness(operations)?
        },
        ByteTraceMode::DiscardedInputLiteral => {
            return signed_literal_witness(operations);
        },
        ByteTraceMode::DiscardedGetchar => {
            SourceEffectWitness::DiscardedGetchar {
                reads: operations
                    .iter()
                    .filter(|operation| {
                        matches!(operation, TernaryOperation::GetcharI32 { .. })
                    })
                    .count(),
            }
        },
        ByteTraceMode::EmptyVoid => SourceEffectWitness::EmptyVoid,
        ByteTraceMode::RotatedLiteral => rotated_literal_witness(operations)?,
        ByteTraceMode::ZeroThenLiteral
        | ByteTraceMode::DistinctLiteralPair
        | ByteTraceMode::DistinctLiteralTriple
        | ByteTraceMode::DistinctLiteralQuad => {
            return small_literal_witness(mode, operations);
        },
        ByteTraceMode::LegacyLiteral(literal_mode) => {
            SourceEffectWitness::LegacyLiteral {
                bytes: checked_literal_witness(
                    operations,
                    literal_mode.width,
                    literal_mode.flag.trim_start_matches("--"),
                )?,
                mode: literal_mode,
            }
        },
        ByteTraceMode::InitialZero => SourceEffectWitness::InitialZero {
            outputs: count_byte_outputs(operations),
        },
        ByteTraceMode::AdjacentEcho
        | ByteTraceMode::LatestRead
        | ByteTraceMode::ZeroPrefixedLatest
        | ByteTraceMode::IdentityByteBitcast => {
            SourceEffectWitness::SuccessfulByteTrace(successful_byte_effects(
                mode, operations,
            ))
        },
        ByteTraceMode::TwoReadEofBranch
        | ByteTraceMode::SignedClusterEcho
        | ByteTraceMode::SignedDoubleEcho
        | ByteTraceMode::SignedSavedEcho
        | ByteTraceMode::SignedSecondEcho
        | ByteTraceMode::SignedSingleEcho => {
            return Err(String::from("mode requires canonical typed IR"));
        },
    };
    Ok(Some(witness))
}

fn typed_compiler(mode: ByteTraceMode) -> Option<LegacyTypedCompiler> {
    let compiler: LegacyTypedCompiler = match mode {
        ByteTraceMode::TwoReadEofBranch
        | ByteTraceMode::SignedClusterEcho
        | ByteTraceMode::SignedDoubleEcho
        | ByteTraceMode::SignedSavedEcho
        | ByteTraceMode::SignedSecondEcho
        | ByteTraceMode::SignedSingleEcho => {
            return None;
        },
        ByteTraceMode::AdjacentEcho => compile_canonical_typed_echo,
        ByteTraceMode::BoundedStaticLiteralStream => {
            compile_canonical_typed_bounded_static_literal_stream
        },
        ByteTraceMode::DiscardedGetchar => {
            compile_canonical_typed_discarded_getchar
        },
        ByteTraceMode::DiscardedInputLiteral => {
            compile_canonical_typed_discarded_input_literal
        },
        ByteTraceMode::EmptyVoid => compile_canonical_typed_empty_void,
        ByteTraceMode::InitialZero => {
            compile_canonical_typed_initial_zero_outputs
        },
        ByteTraceMode::LatestRead => compile_canonical_typed_latest_byte_trace,
        ByteTraceMode::ZeroPrefixedLatest => {
            compile_canonical_typed_zero_prefixed_latest_byte_trace
        },
        ByteTraceMode::IdentityByteBitcast => {
            compile_canonical_typed_identity_byte_trace
        },
        ByteTraceMode::RotatedLiteral => {
            compile_canonical_typed_rotated_byte_literal
        },
        ByteTraceMode::ZeroThenLiteral => {
            compile_canonical_typed_zero_then_literal
        },
        ByteTraceMode::DistinctLiteralPair => {
            compile_canonical_typed_distinct_literal_pair
        },
        ByteTraceMode::DistinctLiteralTriple => {
            compile_canonical_typed_distinct_literal_triple
        },
        ByteTraceMode::DistinctLiteralQuad => {
            compile_canonical_typed_distinct_literal_quad
        },
        ByteTraceMode::LegacyLiteral(literal_mode) => literal_mode.compile,
    };
    Some(compiler)
}

fn verified_typed_bytes(
    typed_bytes: &[u8],
    mode: ByteTraceMode,
    profile: &'static ProfileDescriptor,
) -> Result<VerifiedSource, String> {
    match mode {
        ByteTraceMode::TwoReadEofBranch => {
            return verified_two_read_eof_branch(typed_bytes, profile);
        },
        ByteTraceMode::SignedClusterEcho => {
            return verified_signed_cluster_echo(typed_bytes, profile);
        },
        ByteTraceMode::SignedDoubleEcho => {
            return verified_signed_double_echo(typed_bytes, profile);
        },
        ByteTraceMode::SignedSavedEcho => {
            return verified_saved_signed_echo(typed_bytes, profile);
        },
        ByteTraceMode::SignedSecondEcho => {
            return verified_signed_second_echo(typed_bytes, profile);
        },
        ByteTraceMode::SignedSingleEcho => {
            return verified_signed_single_echo(typed_bytes, profile);
        },
        ByteTraceMode::AdjacentEcho
        | ByteTraceMode::BoundedStaticLiteralStream
        | ByteTraceMode::DiscardedGetchar
        | ByteTraceMode::DiscardedInputLiteral
        | ByteTraceMode::EmptyVoid
        | ByteTraceMode::IdentityByteBitcast
        | ByteTraceMode::InitialZero
        | ByteTraceMode::LatestRead
        | ByteTraceMode::LegacyLiteral(_)
        | ByteTraceMode::RotatedLiteral
        | ByteTraceMode::ZeroPrefixedLatest
        | ByteTraceMode::DistinctLiteralPair
        | ByteTraceMode::DistinctLiteralQuad
        | ByteTraceMode::DistinctLiteralTriple
        | ByteTraceMode::ZeroThenLiteral => (),
    }
    let encode_typed =
        typed_compiler(mode).ok_or("missing canonical typed compiler")?;
    let compiled = encode_typed(typed_bytes, profile).map_err(|error| {
        format!("canonical typed byte bridge rejected: {error:?}")
    })?;
    // The typed adapter proposes an MCTR wire and encoded layout. Re-decode
    // its actual MCTR bytes and re-encode target code through the independent
    // ternary bridge before any guest execution or file publication.
    let admitted =
        verified_ternary_bytes(compiled.ternary_bytes(), mode, profile)?;
    if admitted.source != compiled.layout().source()
        || admitted.steps != compiled.layout().executed_code_positions().len()
        || compiled.layout().profile_id() != profile.id()
        || compiled.layout().profile_fingerprint() != profile.fingerprint()
    {
        return Err(String::from(
            "independently admitted typed and ternary target source disagree",
        ));
    }
    Ok(admitted)
}

fn verified_auto_layout(
    logical: &[PaddedForwardStep],
    profile: &'static ProfileDescriptor,
) -> Result<VerifiedSource, String> {
    let proposed = encode_auto_padded_forward_layout(profile, logical)
        .map_err(|error| format!("auto-layout rejected: {error:?}"))?;
    let artifact = admit_linear_layout(
        profile,
        proposed.operations(),
        proposed.layout().source(),
        LinearProfileIdentity {
            fingerprint: proposed.layout().profile_fingerprint(),
            id: proposed.layout().profile_id(),
        },
    )
    .map_err(|error| {
        format!("auto-layout independent admission failed: {error:?}")
    })?;
    Ok(VerifiedSource {
        effect_witness: None,
        source: artifact.source().to_vec(),
        steps: artifact.executed_code_positions().len(),
    })
}

fn verified_source(
    spec: &SourceSpec,
    profile: &'static ProfileDescriptor,
) -> Result<VerifiedSource, String> {
    match spec {
        SourceSpec::AutoLayout(logical) => {
            verified_auto_layout(logical, profile)
        },
        SourceSpec::MachineOperations(operations) => {
            let artifact = encode_linear_layout(profile, operations)
                .map_err(|error| format!("layout rejected: {error:?}"))?;
            let admitted = admit_linear_layout(
                profile,
                operations,
                artifact.source(),
                LinearProfileIdentity {
                    fingerprint: artifact.profile_fingerprint(),
                    id: artifact.profile_id(),
                },
            )
            .map_err(|error| format!("source admission failed: {error:?}"))?;
            Ok(VerifiedSource {
                effect_witness: None,
                source: admitted.source().to_vec(),
                steps: admitted.executed_code_positions().len(),
            })
        },
        SourceSpec::CanonicalTernaryFile { path, mode } => {
            verified_ternary_bytes(
                &read_canonical_wire(path, "ternary")?,
                *mode,
                profile,
            )
        },
        SourceSpec::CanonicalTypedFile { path, mode } => verified_typed_bytes(
            &read_canonical_wire(path, "typed")?,
            *mode,
            profile,
        ),
        SourceSpec::CanonicalTernaryStdin { mode } => verified_ternary_bytes(
            &read_canonical_stdin("ternary")?,
            *mode,
            profile,
        ),
        SourceSpec::CanonicalTypedStdin { mode } => verified_typed_bytes(
            &read_canonical_stdin("typed")?,
            *mode,
            profile,
        ),
    }
}

// The authored C ternary is extensionally equal to the first guest echo:
// C23 EOF (-1) selects decimal 106, exactly the N15 EOF word's low byte.
// The *second* C comparison is a true guest-dependent two-arm branch. Only
// this closed and independently re-derived SSA graph may link to that source.
#[expect(
    clippy::too_many_lines,
    reason = "closed signed-C23 branch identity checker"
)]
fn verified_two_read_eof_branch(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<VerifiedSource, String> {
    use crate::typed_adapter::typed::{
        BlockId, CastOp, CompareOp, Instruction, IntegerConstant,
        LocatedInstruction, PhiIncoming, Terminator, TypeDef, TypeId, ValueId,
        canonical_module,
    };
    const SHA: [u8; 32] = [
        22, 58, 150, 193, 114, 78, 8, 72, 160, 165, 107, 201, 214, 182, 155, 4,
        164, 90, 171, 194, 157, 229, 142, 131, 100, 35, 37, 198, 255, 164, 24,
        195,
    ];
    const GUARDED_SHA: [u8; 32] = [
        101, 201, 63, 86, 123, 52, 96, 223, 170, 37, 136, 161, 164, 53, 83, 18,
        171, 252, 70, 159, 165, 25, 177, 211, 188, 105, 115, 25, 162, 110, 205,
        20,
    ];
    const ECHO_SHA: [u8; 32] = [
        56, 182, 140, 171, 96, 65, 66, 236, 31, 8, 236, 153, 114, 178, 165,
        133, 180, 47, 2, 246, 113, 132, 0, 68, 249, 130, 240, 121, 207, 16,
        215, 56,
    ];
    let module = canonical_module(canonical).map_err(|error| {
        format!("two-read EOF typed wire rejected: {error:?}")
    })?;
    let guarded = module.source_sha256() == &GUARDED_SHA;
    let echoed = module.source_sha256() == &ECHO_SHA;
    if module.abi_id() != "malbolge-c32-v1"
        || module.target_profile() != profile.id()
        || (module.source_sha256() != &SHA && !guarded && !echoed)
        || !module.globals().is_empty()
        || module.functions().len() != 1
        || module.types().len() != 4
        || module
            .types()
            .iter()
            .map(|entry| (entry.id(), entry.definition()))
            .ne([
                (TypeId::new(0), &TypeDef::I32),
                (TypeId::new(1), &TypeDef::Function {
                    parameters: Vec::new(),
                    result: None,
                    variadic: false,
                }),
                (TypeId::new(2), &TypeDef::Bool),
                (TypeId::new(3), &TypeDef::U8),
            ])
    {
        return Err(String::from("two-read EOF typed envelope disagrees"));
    }
    let [function] = module.functions() else {
        return Err(String::from("typed function count disagrees"));
    };
    if function.name() != "emit"
        || !function.parameters().is_empty()
        || function.entry() != BlockId::new(0)
        || function.blocks().len() != 6
    {
        return Err(String::from("two-read EOF function disagrees"));
    }
    let id = ValueId::new;
    let ty = TypeId::new;
    let blocks = function.blocks();
    let mut instructions = [
        vec![
            Instruction::Getchar {
                result: id(0),
                type_id: ty(0),
            },
            Instruction::ConstantInteger {
                result: id(1),
                type_id: ty(0),
                constant: IntegerConstant::new(32, vec![255; 4]),
            },
            Instruction::Compare {
                left: id(0),
                right: id(1),
                operation: CompareOp::Equal,
                result: id(2),
                type_id: ty(2),
            },
        ],
        vec![Instruction::ConstantInteger {
            result: id(3),
            type_id: ty(3),
            constant: IntegerConstant::new(8, vec![106]),
        }],
        vec![Instruction::Cast {
            operation: CastOp::Truncate,
            result: id(4),
            type_id: ty(3),
            value: id(0),
        }],
        vec![
            Instruction::ByteOutput { value: id(5) },
            Instruction::Getchar {
                result: id(6),
                type_id: ty(0),
            },
            Instruction::Compare {
                left: id(6),
                right: id(1),
                operation: CompareOp::Equal,
                result: id(7),
                type_id: ty(2),
            },
        ],
        vec![
            Instruction::ConstantInteger {
                result: id(8),
                type_id: ty(3),
                constant: IntegerConstant::new(8, vec![30]),
            },
            Instruction::ByteOutput { value: id(8) },
        ],
        vec![
            Instruction::ConstantInteger {
                result: id(9),
                type_id: ty(3),
                constant: IntegerConstant::new(8, vec![154]),
            },
            Instruction::ByteOutput { value: id(9) },
        ],
    ];
    if echoed {
        // The C branch arms agree on the second input's low byte (106 at
        // EOF) before their different final markers. The physical guest
        // emits that byte at C63 *before* selecting its exact EOF arm.
        instructions[4].insert(0, Instruction::ByteOutput { value: id(10) });
        instructions[4].insert(0, Instruction::ConstantInteger {
            result: id(10),
            type_id: ty(3),
            constant: IntegerConstant::new(8, vec![106]),
        });
        instructions[5].insert(0, Instruction::ByteOutput { value: id(11) });
        instructions[5].insert(0, Instruction::Cast {
            operation: CastOp::Truncate,
            result: id(11),
            type_id: ty(3),
            value: id(6),
        });
    }
    if guarded {
        instructions[5].push(Instruction::Getchar {
            result: id(10),
            type_id: ty(0),
        });
    }
    let controls = [
        Terminator::Branch {
            condition: id(2),
            true_target: BlockId::new(1),
            false_target: BlockId::new(2),
        },
        Terminator::Jump { target: BlockId::new(3) },
        Terminator::Jump { target: BlockId::new(3) },
        Terminator::Branch {
            condition: id(7),
            true_target: BlockId::new(4),
            false_target: BlockId::new(5),
        },
        Terminator::Return { value: None },
        Terminator::Return { value: None },
    ];
    if blocks
        .iter()
        .zip(controls.iter())
        .zip(instructions.iter())
        .enumerate()
        .any(|(index, ((block, control), expected))| {
            block.id() != BlockId::new(u32::try_from(index).unwrap_or(u32::MAX))
                || block.terminator() != control
                || !block
                    .instructions()
                    .iter()
                    .map(LocatedInstruction::instruction)
                    .eq(expected.iter())
                || (index != 3 && !block.phis().is_empty())
        })
    {
        return Err(String::from(
            "two-read EOF instruction and control trace disagrees",
        ));
    }
    let [phi] = blocks
        .get(3)
        .ok_or("two-read EOF missing phi block")?
        .phis()
    else {
        return Err(String::from("two-read EOF first-result phi disagrees"));
    };
    if phi.result() != id(5)
        || phi.type_id() != ty(3)
        || phi.incoming()
            != [
                PhiIncoming::new(BlockId::new(1), id(3)),
                PhiIncoming::new(BlockId::new(2), id(4)),
            ]
    {
        return Err(String::from("two-read EOF phi inputs disagree"));
    }
    let source = if echoed {
        build_second_input_eof_classified_two_echo_source(profile)
    } else if guarded {
        build_second_input_guarded_third_read_source(profile)
    } else {
        build_second_input_eof_classified_first_echo_source(profile)
    }
    .map_err(|error| format!("two-read EOF physical layout: {error:?}"))?;
    let artifact = VerifiedSource {
        effect_witness: Some(SourceEffectWitness::TwoReadEofBranch),
        source,
        steps: 119,
    };
    // The final publisher performs the normative multi-input replay exactly
    // once, after checking the same source's empty-input halt.
    Ok(artifact)
}

fn verify_two_read_eof_branch(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
) -> Result<(), String> {
    if artifact.steps != 119
        || artifact.source.len() != 132
        || artifact.source.get(130..) != Some(b"-}".as_slice())
    {
        return Err(String::from(
            "two-read EOF branch physical geometry disagrees",
        ));
    }
    let guarded_source = build_second_input_guarded_third_read_source(profile)
        .map_err(|error| format!("guarded third-read source: {error:?}"))?;
    let base_source =
        build_second_input_eof_classified_first_echo_source(profile)
            .map_err(|error| format!("two-read source: {error:?}"))?;
    let echoed_source =
        build_second_input_eof_classified_two_echo_source(profile)
            .map_err(|error| format!("second echo source: {error:?}"))?;
    let guarded = artifact.source == guarded_source;
    let echoed = artifact.source == echoed_source;
    if !guarded && !echoed && artifact.source != base_source {
        return Err(String::from(
            "two-read EOF source is not a verified guest construction",
        ));
    }
    let loaded =
        ProfileMachine::from_source(profile, &artifact.source, Vec::new())
            .map_err(|error| format!("two-read EOF guest load: {error:?}"))?;
    for input in two_read_verification_inputs() {
        verify_two_read_path(&loaded, &input, (guarded, echoed))?;
    }
    Ok(())
}

fn two_read_verification_inputs() -> Vec<Vec<u8>> {
    let mut inputs = vec![
        vec![],
        vec![0],
        vec![255],
        vec![0, 0],
        vec![255, 255],
        vec![5, 128, 119],
        vec![128, 0, 254],
        vec![3, 31, 255, 4],
        vec![3, 255, 0],
        vec![3, 1],
    ];
    // Verify all second-byte values against a fixed first byte. Also
    // exercise the first byte on both second-EOF and second-byte paths at
    // selected boundaries. Exhaustive first-byte replay lives in the
    // independent regression, not on every artifact publication.
    for first in [
        0, 1, 2, 3, 15, 16, 31, 32, 63, 64, 127, 128, 129, 165, 254, 255,
    ] {
        inputs.push(vec![first]);
        inputs.push(vec![first, 0x7c, 0xa5]);
    }
    for second in u8::MIN..=u8::MAX {
        inputs.push(vec![0xa5, second, 0x7c]);
    }
    inputs
}

fn two_read_expected_reads(
    input: &[u8],
    (guarded, echoed): (bool, bool),
    eof_second: bool,
) -> Vec<(u32, TraceInput)> {
    let first = input
        .first()
        .copied()
        .map_or(TraceInput::EndOfInput, TraceInput::Byte);
    let second = input
        .get(1)
        .copied()
        .map_or(TraceInput::EndOfInput, TraceInput::Byte);
    let mut expected_reads = vec![
        (53, first),
        (
            if echoed {
                62
            } else {
                63
            },
            second,
        ),
    ];
    if guarded && !eof_second {
        expected_reads.push((
            101,
            input
                .get(2)
                .copied()
                .map_or(TraceInput::EndOfInput, TraceInput::Byte),
        ));
    }
    expected_reads
}

fn two_read_expectation(
    input: &[u8],
    (guarded, echoed): (bool, bool),
) -> TwoReadExpectation {
    let eof_second = input.len() < 2;
    let steps = if eof_second {
        119
    } else {
        175
    };
    let first_value = input.first().copied().unwrap_or(106);
    let second_value = input.get(1).copied().unwrap_or(106);
    let marker = if eof_second {
        30
    } else {
        154
    };
    let expected_reads =
        two_read_expected_reads(input, (guarded, echoed), eof_second);
    let expected_consumed = input.len().min(if guarded && !eof_second {
        3
    } else {
        2
    });
    let mut expected_writes = vec![(54, first_value)];
    if echoed {
        expected_writes.push((63, second_value));
    }
    expected_writes.push((
        if eof_second {
            128
        } else {
            57
        },
        marker,
    ));
    let expected_output =
        expected_writes.iter().map(|&(_, byte)| byte).collect();
    TwoReadExpectation {
        expected_consumed,
        expected_output,
        expected_reads,
        expected_writes,
        steps,
    }
}

fn verify_two_read_path(
    loaded: &ProfileMachine,
    input: &[u8],
    flags: (bool, bool),
) -> Result<(), String> {
    let expected = two_read_expectation(input, flags);
    let mut vm = loaded
        .fork_with_input(input.to_vec())
        .map_err(|error| format!("two-read EOF guest copy: {error:?}"))?;
    let mut reads = Vec::new();
    let mut writes = Vec::new();
    let outcome = vm
        .run_traced(expected.steps, &mut |step| {
            if let Some(value) = step.input {
                reads.push((step.before.registers.code_pointer, value));
            }
            if let Some(value) = step.output {
                writes.push((step.before.registers.code_pointer, value));
            }
        })
        .map_err(|error| format!("two-read EOF guest execution: {error:?}"))?;
    if !matches!(outcome, RunOutcome::Terminated {
        reason: Termination::HaltInstruction,
        steps: actual,
    } if actual == expected.steps)
        || vm.input_consumed() != expected.expected_consumed
        || vm.output() != expected.expected_output
        || reads != expected.expected_reads
        || writes != expected.expected_writes
    {
        return Err(format!("two-read EOF guest path mismatch for {input:?}"));
    }
    Ok(())
}

// Independently rederive exact signed SSA identities before linking the
// source-proven C read/read/truncate/output operation trace to a real guest.
// The 81-step converter physically reads twice, performs nine operand
// rotations and two crazy operations, and emits C23 EOF as byte 255.
fn is_signed_getchar(
    instruction: &TypedInstruction,
    expected: TypedValueId,
) -> bool {
    use crate::typed_adapter::typed::{Instruction, TypeId};
    matches!(
        instruction,
        Instruction::Getchar { result, type_id }
            if *result == expected && *type_id == TypeId::new(0)
    )
}

fn admit_signed_second_echo(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<(), String> {
    use crate::typed_adapter::typed::{
        CastOp, Instruction, Terminator, TypeDef, TypeId, ValueId,
        canonical_module,
    };
    let module = canonical_module(canonical).map_err(|error| {
        format!("signed second echo typed wire rejected: {error:?}")
    })?;
    let [first_type, _, last_type] = module.types() else {
        return Err(String::from(
            "signed second echo typed envelope disagrees",
        ));
    };
    if module.abi_id() != "malbolge-c32-v1"
        || module.target_profile() != profile.id()
        || module.functions().len() != 1
        || !module.globals().is_empty()
        || first_type.id() != TypeId::new(0)
        || *first_type.definition() != TypeDef::I32
        || last_type.id() != TypeId::new(2)
        || *last_type.definition() != TypeDef::U8
    {
        return Err(String::from(
            "signed second echo typed envelope disagrees",
        ));
    }
    let [function] = module.functions() else {
        return Err(String::from("typed function count disagrees"));
    };
    if function.name() != "emit"
        || !function.parameters().is_empty()
        || function.blocks().len() != 1
    {
        return Err(String::from("signed second echo function disagrees"));
    }
    let [block] = function.blocks() else {
        return Err(String::from("signed second echo function disagrees"));
    };
    let [first, second, cast, write] = block.instructions() else {
        return Err(String::from(
            "signed second echo requires four guest effects",
        ));
    };
    if !block.phis().is_empty()
        || !matches!(block.terminator(), Terminator::Return { value: None })
        || !is_signed_getchar(first.instruction(), ValueId::new(0))
        || !is_signed_getchar(second.instruction(), ValueId::new(1))
        || !matches!(cast.instruction(), Instruction::Cast {
            operation: CastOp::Truncate, result, type_id, value,
        } if *result == ValueId::new(2)
             && *type_id == TypeId::new(2) && *value == ValueId::new(1))
        || !matches!(write.instruction(), Instruction::ByteOutput { value }
            if *value == ValueId::new(2))
    {
        return Err(String::from("signed second echo SSA/control disagrees"));
    }
    Ok(())
}

// Re-admit the typed SSA contract: discarded reads, one converted signed
// read, a cluster of outputs of that same value, then discarded reads.
fn signed_echo_instructions<'module>(
    module: &'module TypedModule,
    profile: &'static ProfileDescriptor,
) -> Result<&'module [TypedLocatedInstruction], String> {
    use crate::typed_adapter::typed::{Terminator, TypeDef, TypeId};
    let [signed, signature, byte] = module.types() else {
        return Err(String::from(
            "signed single echo typed envelope disagrees",
        ));
    };
    if module.abi_id() != "malbolge-c32-v1"
        || module.target_profile() != profile.id()
        || !module.globals().is_empty()
        || !module.proof_obligations().is_empty()
        || signed.id() != TypeId::new(0)
        || *signed.definition() != TypeDef::I32
        || signature.id() != TypeId::new(1)
        || !matches!(signature.definition(), TypeDef::Function {
            parameters, result: None, variadic: false,
        } if parameters.is_empty())
        || byte.id() != TypeId::new(2)
        || *byte.definition() != TypeDef::U8
    {
        return Err(String::from(
            "signed single echo typed envelope disagrees",
        ));
    }
    let [function] = module.functions() else {
        return Err(String::from("signed single echo function disagrees"));
    };
    let [block] = function.blocks() else {
        return Err(String::from("signed single echo block disagrees"));
    };
    if function.name() != "emit"
        || !function.parameters().is_empty()
        || function.signature() != TypeId::new(1)
        || function.entry() != block.id()
        || !block.phis().is_empty()
        || !matches!(block.terminator(), Terminator::Return { value: None })
    {
        return Err(String::from("signed single echo control disagrees"));
    }
    Ok(block.instructions())
}

fn admit_signed_single_echo(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<SignedSingleEffects, String> {
    let module = signed_echo_module(canonical)?;
    signed_single_effect_count(signed_echo_instructions(&module, profile)?)
}

fn signed_echo_module(canonical: &[u8]) -> Result<TypedModule, String> {
    canonical_typed_module(canonical)
        .map_err(|error| format!("signed echo typed wire rejected: {error:?}"))
}

fn verified_signed_double_echo(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<VerifiedSource, String> {
    let module = signed_echo_module(canonical)?;
    let effects = admit_signed_double_effects(signed_echo_instructions(
        &module, profile,
    )?)?;
    let source = build_c23_double_signed_echo_with_discards_source(
        profile,
        effects.first,
        effects.second,
        (effects.leading, effects.between, effects.trailing),
    )
    .map_err(|error| {
        format!("signed double echo physical layout: {error:?}")
    })?;
    Ok(VerifiedSource {
        effect_witness: Some(SourceEffectWitness::SignedDoubleEcho(effects)),
        source,
        steps: effects.steps().ok_or("signed double echo step overflow")?,
    })
}

fn signed_read_sequence(
    reads: &[TypedLocatedInstruction],
    first_id: u32,
) -> bool {
    use crate::typed_adapter::typed::ValueId;
    reads.iter().enumerate().all(|(ordinal, entry)| {
        u32::try_from(ordinal)
            .ok()
            .and_then(|offset| first_id.checked_add(offset))
            .is_some_and(|id| {
                is_signed_getchar(entry.instruction(), ValueId::new(id))
            })
    })
}

fn signed_double_cluster(
    instructions: &[TypedLocatedInstruction],
    first_id: u32,
) -> Result<SignedDoubleCluster<'_>, String> {
    use crate::typed_adapter::typed::{CastOp, Instruction, TypeId, ValueId};
    let error = || String::from("signed double echo SSA effects disagree");
    let split = instructions
        .iter()
        .position(|entry| {
            matches!(entry.instruction(), Instruction::Cast { .. })
        })
        .ok_or_else(error)?;
    let (reads, remaining) =
        instructions.split_at_checked(split).ok_or_else(error)?;
    let [cast, tail @ ..] = remaining else {
        return Err(error());
    };
    let discards = reads.len().checked_sub(1).ok_or_else(error)?;
    let read_id = first_id
        .checked_add(u32::try_from(discards).map_err(|_error| error())?)
        .ok_or_else(error)?;
    let byte_id = read_id.checked_add(1).ok_or_else(error)?;
    if !signed_read_sequence(reads, first_id)
        || !matches!(cast.instruction(), Instruction::Cast {
            operation: CastOp::Truncate, result, type_id, value,
        } if *result == ValueId::new(byte_id) && *type_id == TypeId::new(2)
            && *value == ValueId::new(read_id))
    {
        return Err(error());
    }
    let outputs = tail
        .iter()
        .take_while(|entry| {
            matches!(entry.instruction(), Instruction::ByteOutput { value }
            if *value == ValueId::new(byte_id))
        })
        .count();
    Ok(SignedDoubleCluster {
        discards,
        next_id: byte_id.checked_add(1).ok_or_else(error)?,
        outputs,
        remainder: tail.get(outputs..).ok_or_else(error)?,
    })
}

fn admit_signed_double_effects(
    instructions: &[TypedLocatedInstruction],
) -> Result<SignedDoubleEffects, String> {
    let first = signed_double_cluster(instructions, 0)?;
    let second = signed_double_cluster(first.remainder, first.next_id)?;
    let effects = SignedDoubleEffects {
        between: second.discards,
        first: first.outputs,
        leading: first.discards,
        second: second.outputs,
        trailing: second.remainder.len(),
    };
    if !effects.admitted()
        || !signed_read_sequence(second.remainder, second.next_id)
    {
        return Err(String::from("signed double echo effect count disagrees"));
    }
    Ok(effects)
}

fn admit_signed_cluster_effects(
    instructions: &[TypedLocatedInstruction],
) -> Result<SignedClusterEffects, String> {
    use crate::typed_adapter::typed::Instruction;
    let error = || String::from("signed cluster echo effect count disagrees");
    let mut remainder = instructions;
    let mut next_id = 0u32;
    let mut clusters = Vec::new();
    while remainder
        .iter()
        .any(|entry| matches!(entry.instruction(), Instruction::Cast { .. }))
    {
        if clusters.len() >= 8 {
            return Err(error());
        }
        let cluster = signed_double_cluster(remainder, next_id)?;
        clusters.push((cluster.discards, cluster.outputs));
        next_id = cluster.next_id;
        remainder = cluster.remainder;
    }
    let effects = SignedClusterEffects {
        clusters,
        trailing: remainder.len(),
    };
    if !effects.admitted() || !signed_read_sequence(remainder, next_id) {
        return Err(error());
    }
    Ok(effects)
}

fn verified_signed_cluster_echo(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<VerifiedSource, String> {
    let module = signed_echo_module(canonical)?;
    let effects = admit_signed_cluster_effects(signed_echo_instructions(
        &module, profile,
    )?)?;
    let (mut discards, outputs): (Vec<_>, Vec<_>) =
        effects.clusters.iter().copied().unzip();
    discards.push(effects.trailing);
    let source =
        build_c23_signed_echo_clusters_source(profile, &outputs, &discards)
            .map_err(|error| {
                format!("signed cluster echo physical layout: {error:?}")
            })?;
    let steps = effects.steps().ok_or("signed cluster echo step overflow")?;
    Ok(VerifiedSource {
        effect_witness: Some(SourceEffectWitness::SignedClusterEcho(effects)),
        source,
        steps,
    })
}

fn saved_signed_read_pair(
    read: &TypedLocatedInstruction,
    cast: &TypedLocatedInstruction,
    id: u32,
) -> bool {
    use crate::typed_adapter::typed::{CastOp, Instruction, TypeId, ValueId};
    is_signed_getchar(read.instruction(), ValueId::new(id))
        && matches!(cast.instruction(), Instruction::Cast {
            operation: CastOp::Truncate, result, type_id, value,
        } if *result == ValueId::new(id.saturating_add(1))
            && *type_id == TypeId::new(2)
            && *value == ValueId::new(id))
}

fn admit_saved_signed_effects(
    mut instructions: &[TypedLocatedInstruction],
) -> Result<SavedSignedEffects, String> {
    use crate::typed_adapter::typed::{Instruction, ValueId};
    let error = || String::from("saved signed echo SSA effects disagree");
    let mut effects = Vec::new();
    let mut reads = 0u8;
    let mut next_id = 0u32;
    let mut saved = Vec::new();
    let mut leading = 0usize;
    let mut between = 0usize;
    let mut outputs = 0usize;
    let mut first_outputs = 0usize;
    let mut used = 0u16;
    let mut retained = false;
    while let Some((entry, rest)) = instructions.split_first() {
        if let Instruction::ByteOutput { value } = entry.instruction() {
            let index = saved
                .iter()
                .position(|id| id == value)
                .and_then(|index| u8::try_from(index).ok())
                .ok_or_else(error)?;
            if reads == 1 && between != 0 {
                return Err(error());
            }
            used |= 1u16.checked_shl(u32::from(index)).ok_or_else(error)?;
            retained |= index.saturating_add(1) < reads;
            outputs = outputs.saturating_add(1);
            first_outputs =
                first_outputs.saturating_add(usize::from(reads == 1));
            effects.push(SavedSignedEffect::Output(index));
            instructions = rest;
        } else {
            if let Some((cast, tail)) = rest.split_first()
                && saved_signed_read_pair(entry, cast, next_id)
            {
                if reads >= 8 {
                    return Err(error());
                }
                effects.push(SavedSignedEffect::Read);
                saved.push(ValueId::new(next_id.saturating_add(1)));
                next_id = next_id.saturating_add(2);
                reads = reads.saturating_add(1);
                instructions = tail;
            } else if is_signed_getchar(
                entry.instruction(),
                ValueId::new(next_id),
            ) {
                match reads {
                    0 if leading < 10 => leading += 1,
                    1 if between < 6 => between += 1,
                    _ => return Err(error()),
                }
                effects.push(SavedSignedEffect::Discard);
                next_id = next_id.saturating_add(1);
                instructions = rest;
            } else {
                return Err(error());
            }
        }
    }
    let all_used = 1u16
        .checked_shl(u32::from(reads))
        .ok_or_else(error)?
        .saturating_sub(1);
    if reads < 2
        || outputs > 16
        || first_outputs > 3
        || !retained
        || used != all_used
    {
        return Err(error());
    }
    Ok(SavedSignedEffects {
        effects,
        leading,
        between,
        first_outputs,
        reads: usize::from(reads),
    })
}

fn verified_saved_signed_echo(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<VerifiedSource, String> {
    let module = signed_echo_module(canonical)?;
    let effects = admit_saved_signed_effects(signed_echo_instructions(
        &module, profile,
    )?)?;
    let source =
        build_c23_saved_signed_schedule_source(profile, &effects.effects)
            .map_err(|error| {
                format!("saved signed echo physical layout: {error:?}")
            })?;
    let steps = saved_signed_expected_trace(profile, &effects, &[])?
        .code
        .len();
    Ok(VerifiedSource {
        effect_witness: Some(SourceEffectWitness::SignedSavedEcho(effects)),
        source,
        steps,
    })
}

fn signed_single_effect_count(
    instructions: &[TypedLocatedInstruction],
) -> Result<SignedSingleEffects, String> {
    use crate::typed_adapter::typed::{CastOp, Instruction, TypeId, ValueId};
    let error = || String::from("signed single echo SSA effects disagree");
    let split = instructions
        .iter()
        .position(|entry| {
            matches!(entry.instruction(), Instruction::Cast { .. })
        })
        .ok_or_else(error)?;
    let (reads, remaining) =
        instructions.split_at_checked(split).ok_or_else(error)?;
    let [cast, tail @ ..] = remaining else {
        return Err(error());
    };
    let leading = reads.len().checked_sub(1).ok_or_else(error)?;
    let read_id = u32::try_from(leading).map_err(|_error| error())?;
    let byte_id = read_id.checked_add(1).ok_or_else(error)?;
    if !reads.iter().enumerate().all(|(ordinal, entry)| {
        u32::try_from(ordinal).is_ok_and(|id| {
            is_signed_getchar(entry.instruction(), ValueId::new(id))
        })
    }) || !matches!(cast.instruction(), Instruction::Cast {
        operation: CastOp::Truncate, result, type_id, value,
    } if *result == ValueId::new(byte_id)
         && *type_id == TypeId::new(2) && *value == ValueId::new(read_id))
    {
        return Err(error());
    }
    let outputs = tail
        .iter()
        .take_while(|entry| {
            matches!(entry.instruction(), Instruction::ByteOutput { value }
            if *value == ValueId::new(byte_id))
        })
        .count();
    let trailing = tail.get(outputs..).ok_or_else(error)?;
    let effects = SignedSingleEffects {
        leading,
        outputs,
        trailing: trailing.len(),
    };
    if !effects.admitted()
        || !trailing.iter().enumerate().all(|(ordinal, entry)| {
            u32::try_from(ordinal)
                .ok()
                .and_then(|index| byte_id.checked_add(1)?.checked_add(index))
                .is_some_and(|id| {
                    is_signed_getchar(entry.instruction(), ValueId::new(id))
                })
        })
    {
        return Err(error());
    }
    Ok(effects)
}

fn verified_signed_single_echo(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<VerifiedSource, String> {
    let effects = admit_signed_single_echo(canonical, profile)?;
    let source = build_c23_single_signed_echo_with_discards_source(
        profile,
        effects.leading,
        effects.outputs,
        effects.trailing,
    )
    .map_err(|error| {
        format!("signed single echo physical layout: {error:?}")
    })?;
    Ok(VerifiedSource {
        effect_witness: Some(SourceEffectWitness::SignedSingleEcho(effects)),
        source,
        steps: effects.steps().ok_or("signed single echo step overflow")?,
    })
}

fn verified_signed_second_echo(
    canonical: &[u8],
    profile: &'static ProfileDescriptor,
) -> Result<VerifiedSource, String> {
    admit_signed_second_echo(canonical, profile)?;
    let source = build_c23_nine_rotated_signed_output_source(profile).map_err(
        |error| format!("signed second echo physical layout: {error:?}"),
    )?;
    let artifact = VerifiedSource {
        effect_witness: Some(SourceEffectWitness::SignedSecondEcho),
        source,
        steps: 81,
    };
    // The final publisher owns normative replay after source admission.
    Ok(artifact)
}

// Independent fifteen-trit truth table for the physical C23 converter.
// Unlike a sampled VM trace, this checks the entire signed getchar domain
// without allocating a 15-trit memory image for every possible byte.
#[expect(
    clippy::integer_division_remainder_used,
    reason = "explicit independent ternary-digit arithmetic oracle"
)]
fn checked_signed_echo_crazy(mut lhs: u32, mut rhs: u32) -> Option<u32> {
    let mut result = 0u32;
    let mut place = 1u32;
    for _ in 0usize..15usize {
        let digit = match (lhs % 3, rhs % 3) {
            (0 | 1, 0) | (2, 2) => 1u32,
            (1, 2) | (2, 0 | 1) => 2u32,
            _ => 0u32,
        };
        result = result.checked_add(digit.checked_mul(place)?)?;
        lhs = lhs.checked_div(3)?;
        rhs = rhs.checked_div(3)?;
        place = place.checked_mul(3)?;
    }
    Some(result)
}

#[expect(
    clippy::too_many_lines,
    reason = "signed byte oracle and physical four-step VM conversion audit"
)]
fn verify_signed_second_echo(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
) -> Result<(), String> {
    use malbolge::ProfileRegisters;
    if artifact.steps != 81
        || artifact.source.len() != 91
        || artifact.source.get(89..91) != Some(b"Iy".as_slice())
    {
        return Err(String::from(
            "signed second echo physical geometry disagrees",
        ));
    }
    let matrix = [
        Vec::new(),
        vec![0],
        vec![255],
        vec![0, 0],
        vec![255, 255],
        vec![0, 128, 42],
        vec![128, 0, 254],
    ];
    // All 256 valid C bytes plus the distinct signed EOF class are modeled
    // independently. The physical guest check below then authenticates the
    // exact M95/M96 operand path and emitted result on representative inputs.
    for input in once(None).chain((u8::MIN..=u8::MAX).map(Some)) {
        let raw = input.map_or_else(|| profile.eof_word(), u32::from);
        let intermediate = checked_signed_echo_crazy(7_138_732, raw)
            .ok_or("signed second echo first crazy overflow")?;
        let converted = checked_signed_echo_crazy(121, intermediate)
            .ok_or("signed second echo second crazy overflow")?;
        if converted & 0xff != u32::from(input.unwrap_or(255)) {
            return Err(String::from(
                "signed second echo complete C23 byte domain disagrees",
            ));
        }
    }
    let loaded =
        ProfileMachine::from_source(profile, &artifact.source, Vec::new())
            .map_err(|error| {
                format!("signed second echo VM load: {error:?}")
            })?;
    for input in matrix {
        let mut vm = ProfileMachine::from_state(
            profile,
            loaded.memory().to_vec(),
            input.clone(),
            ProfileRegisters::default(),
        )
        .map_err(|error| format!("signed second echo VM copy: {error:?}"))?;
        let mut reads = Vec::new();
        let mut writes = Vec::new();
        let mut conversions = Vec::new();
        let outcome = vm
            .run_traced(artifact.steps, &mut |step| {
                if let Some(value) = step.input {
                    reads.push((step.before.registers.code_pointer, value));
                }
                if let Some(value) = step.output {
                    writes.push((step.before.registers.code_pointer, value));
                }
                if step.decoded == Some(b'p') {
                    conversions.push((
                        step.before.registers.code_pointer,
                        step.before.registers.data_pointer,
                        step.memory_reads.data.map(|read| read.value),
                        step.before.registers.accumulator,
                        step.after.registers.accumulator,
                    ));
                }
            })
            .map_err(|error| {
                format!("signed second echo VM execution: {error:?}")
            })?;
        let expected_second = input.get(1).copied().unwrap_or(255);
        let first = input
            .first()
            .copied()
            .map_or(TraceInput::EndOfInput, TraceInput::Byte);
        let second = input
            .get(1)
            .copied()
            .map_or(TraceInput::EndOfInput, TraceInput::Byte);
        let raw = input
            .get(1)
            .copied()
            .map_or_else(|| profile.eof_word(), u32::from);
        let intermediate = checked_signed_echo_crazy(7_138_732, raw)
            .ok_or("signed second echo invalid first conversion")?;
        let converted = checked_signed_echo_crazy(121, intermediate)
            .ok_or("signed second echo invalid second conversion")?;
        // The loader itself performs two fixed `p` operations before the
        // signed reads. Neither may be mistaken for one of the two later
        // C23 conversion writes at C77 and C78.
        if conversions
            != [
                (2, 94, Some(157), 0, 7_174_489),
                (6, 158, Some(157), 7_174_489, 36),
                (77, 95, Some(7_138_732), raw, intermediate),
                (78, 96, Some(121), intermediate, converted),
            ]
        {
            return Err(String::from(
                "signed second echo physical p operands disagree",
            ));
        }
        if !matches!(outcome, RunOutcome::Terminated {
            reason: Termination::HaltInstruction,
            steps: 81,
        }) || vm.input_consumed() != input.len().min(2)
            || vm.output() != [expected_second]
            || reads != [(37, first), (66, second)]
            || writes != [(79, expected_second)]
        {
            return Err(String::from(
                "signed second echo guest EOF or input trace disagrees",
            ));
        }
    }
    Ok(())
}

// Calculate the actual data operand's rotation history without using the
// VM's rotate instruction implementation. A complete trace is checked,
// including exact straight-line code addresses, every data write and every
// input/output; there is no unstated input-dependent branch.
#[expect(
    clippy::integer_division_remainder_used,
    reason = "independent ternary rotation oracle"
)]
fn signed_rotation_history(
    positions: impl Iterator<Item = u32>,
    address: u32,
) -> Result<Vec<SignedDataWrite>, String> {
    let mut expected = Vec::new();
    let mut word = 7_174_404u32;
    for code in positions {
        let rotated = word
            .checked_div(3)
            .and_then(|high| {
                high.checked_add((word % 3).checked_mul(4_782_969)?)
            })
            .ok_or("signed single echo rotation overflow")?;
        expected.push((code, address, word, rotated));
        word = rotated;
    }
    if word != 7_138_732 {
        return Err(String::from(
            "signed single echo rotation oracle disagrees",
        ));
    }
    Ok(expected)
}

fn verify_signed_conversion_domain(
    profile: &ProfileDescriptor,
) -> Result<(), String> {
    // Exhaust the independent signed conversion oracle over the complete
    // C byte domain and the separate target EOF sentinel.
    for input in once(None).chain((u8::MIN..=u8::MAX).map(Some)) {
        let raw = input.map_or_else(|| profile.eof_word(), u32::from);
        let intermediate = checked_signed_echo_crazy(7_138_732, raw)
            .ok_or("signed single echo first crazy overflow")?;
        let converted = checked_signed_echo_crazy(121, intermediate)
            .ok_or("signed single echo second crazy overflow")?;
        if converted & 0xff != u32::from(input.unwrap_or(255)) {
            return Err(String::from(
                "signed single echo complete byte domain disagrees",
            ));
        }
    }
    Ok(())
}

// Closed-form location independent of the builder's iterative route plan.
// There are 66k+51 code cells between the outputs of clusters k-1 and k.
fn signed_cluster_output_position(index: u32) -> Option<u32> {
    if !(1..=7).contains(&index) {
        return None;
    }
    let square_sum =
        index.checked_mul(index.checked_add(1)?)?.checked_div(2)?;
    250u32
        .checked_add(square_sum.checked_sub(1)?.checked_mul(66)?)?
        .checked_add(index.checked_sub(1)?.checked_mul(51)?)
}

fn signed_double_code(
    profile: &ProfileDescriptor,
    effects: SignedDoubleEffects,
) -> Result<Vec<SignedCodeEffect>, String> {
    let extent = |start: u32, count: usize| {
        start
            .checked_add(
                u32::try_from(count).map_err(|error| error.to_string())?,
            )
            .ok_or_else(|| String::from("signed double echo extent overflow"))
    };
    let leading_end = extent(16, effects.leading)?;
    let first_end = extent(66, effects.first)?;
    let between_end = extent(233, effects.between)?;
    let second_end = extent(250, effects.second)?;
    let halt = extent(second_end, effects.trailing)?;
    Ok((0..70)
        .chain(158..=halt)
        .map(|position| {
            let opcode = match position {
                13 | 15 | 33 | 62 | 63 | 240 | 241 => b'j',
                14 | 64 | 65 | 248 | 249 => b'p',
                61 | 239 => profile.input_instruction(),
                69 => b'i',
                _ if position == halt => b'v',
                66..=68 if position < first_end => profile.output_instruction(),
                16..=25 if position < leading_end => {
                    profile.input_instruction()
                },
                233..=238 if position < between_end => {
                    profile.input_instruction()
                },
                250.. if position < second_end => profile.output_instruction(),
                250.. if position < halt => profile.input_instruction(),
                34..=60 => {
                    if (34..=58).step_by(3).any(|start| start == position) {
                        b'*'
                    } else {
                        b'j'
                    }
                },
                158..=238 => signed_double_second_rotation_opcode(position),
                _ => b'o',
            };
            (position, Some(opcode))
        })
        .collect())
}

fn signed_double_second_rotation_opcode(position: u32) -> u8 {
    if (158..=230).step_by(9).any(|start| start == position) {
        b'*'
    } else if (159..=231)
        .step_by(9)
        .chain((160..=232).step_by(9))
        .any(|jump| jump == position)
    {
        b'j'
    } else {
        b'o'
    }
}

fn signed_double_expected_trace(
    profile: &ProfileDescriptor,
    input: &[u8],
    effects: SignedDoubleEffects,
) -> Result<SignedSingleTrace, String> {
    let pointer = (14, 122, 71, 0, 7_174_484);
    let code = signed_double_code(profile, effects)?;
    let reads = code
        .iter()
        .filter_map(|&(position, opcode)| {
            (opcode == Some(profile.input_instruction())).then_some(position)
        })
        .enumerate()
        .map(|(index, position)| {
            (
                position,
                input
                    .get(index)
                    .copied()
                    .map_or(TraceInput::EndOfInput, TraceInput::Byte),
            )
        })
        .collect();
    let mut trace = SignedSingleTrace {
        changes: vec![(14, 122, 71, 7_174_484)],
        code,
        conversions: vec![pointer],
        reads,
        ..SignedSingleTrace::default()
    };
    let stages = [
        (
            7_174_485u32,
            34u32,
            3usize,
            64u32,
            65u32,
            66u32,
            effects.first,
        ),
        (7_174_491, 158, 9, 248, 249, 250, effects.second),
    ];
    let second_index = effects
        .leading
        .checked_add(effects.between)
        .and_then(|index| index.checked_add(1))
        .ok_or("signed double echo input index overflow")?;
    for (stage, index) in
        stages.into_iter().zip([effects.leading, second_index])
    {
        append_signed_double_stage(
            &mut trace,
            profile,
            stage,
            input.get(index).copied(),
        )?;
    }
    Ok(trace)
}

fn append_signed_double_stage(
    trace: &mut SignedSingleTrace,
    profile: &ProfileDescriptor,
    stage: SignedDoubleStage,
    byte: Option<u8>,
) -> Result<(), String> {
    let (address, start, stride, first, second, output, count) = stage;
    let raw = byte.map_or_else(|| profile.eof_word(), u32::from);
    let intermediate = checked_signed_echo_crazy(7_138_732, raw)
        .ok_or("signed double echo first conversion overflow")?;
    let converted = checked_signed_echo_crazy(121, intermediate)
        .ok_or("signed double echo second conversion overflow")?;
    let rotations =
        signed_rotation_history((start..).step_by(stride).take(9), address)?;
    trace.changes.extend(
        rotations
            .iter()
            .copied()
            .filter(|(_, _, before, after)| before != after),
    );
    trace.rotations.extend(rotations);
    let adjacent = address
        .checked_add(1)
        .ok_or("signed double echo address overflow")?;
    trace.changes.extend(
        [
            (first, address, 7_138_732, intermediate),
            (second, adjacent, 121, converted),
        ]
        .into_iter()
        .filter(|(_, _, before, after)| before != after),
    );
    trace.conversions.extend([
        (first, address, 7_138_732, raw, intermediate),
        (second, adjacent, 121, intermediate, converted),
    ]);
    let end = output
        .checked_add(u32::try_from(count).map_err(|error| error.to_string())?)
        .ok_or("signed double echo output extent overflow")?;
    trace
        .writes
        .extend((output..end).map(|position| (position, byte.unwrap_or(255))));
    Ok(())
}

#[expect(
    clippy::integer_division_remainder_used,
    reason = "independent scalar N15 rotation oracle"
)]
fn rotate_saved_signed_word(word: u32) -> u32 {
    word.checked_div(3)
        .unwrap_or(0)
        .saturating_add((word % 3).saturating_mul(4_782_969))
}

fn saved_signed_expected_trace(
    profile: &ProfileDescriptor,
    effects: &SavedSignedEffects,
    input: &[u8],
) -> Result<SignedSingleTrace, String> {
    let mut trace =
        signed_double_expected_trace(profile, input, SignedDoubleEffects {
            first: effects.first_outputs,
            leading: effects.leading,
            between: effects.between,
            ..SAVED_SIGNED_BASE
        })?;
    let _: SignedCodeEffect =
        trace.code.pop().ok_or("missing saved input halt")?;
    let mut cursor = SavedSignedCursor {
        code: 250,
        data_offset: 8,
        reset_offset: u32::try_from(effects.reads)
            .map_err(|error| error.to_string())?
            .saturating_mul(6)
            .saturating_add(1),
        selected: 1,
    };
    let mut next_read = 2u8;
    let prefix = effects.leading.saturating_add(effects.between);
    for effect in effects.effects.iter().skip(
        prefix
            .saturating_add(effects.first_outputs)
            .saturating_add(2),
    ) {
        match *effect {
            SavedSignedEffect::Read => {
                cursor.read(
                    &mut trace,
                    profile,
                    (
                        next_read,
                        input
                            .get(prefix.saturating_add(usize::from(next_read)))
                            .copied(),
                    ),
                )?;
                next_read = next_read.saturating_add(1);
            },
            SavedSignedEffect::Discard => {
                return Err(String::from(
                    "unexpected saved signed tail discard",
                ));
            },
            SavedSignedEffect::Output(index) => {
                let ordinal = if index == 0 {
                    effects.leading
                } else {
                    prefix.saturating_add(usize::from(index))
                };
                let byte = input.get(ordinal).copied();
                if cursor.selected != index {
                    let raw =
                        byte.map_or_else(|| profile.eof_word(), u32::from);
                    let intermediate =
                        checked_signed_echo_crazy(7_138_732, raw)
                            .ok_or("saved signed first conversion overflow")?;
                    let word = checked_signed_echo_crazy(121, intermediate)
                        .ok_or("saved signed second conversion overflow")?;
                    cursor.select(&mut trace, index, word)?;
                }
                trace.writes.push((cursor.code, byte.unwrap_or(255)));
                cursor.emit(&mut trace, profile.output_instruction());
                cursor.data_offset = cursor.data_offset.saturating_add(1);
            },
        }
    }
    cursor.emit(&mut trace, b'v');
    Ok(trace)
}

fn saved_signed_inputs(effects: &SavedSignedEffects) -> Vec<Vec<u8>> {
    if effects.reads == 2 {
        return signed_double_echo_inputs(SignedDoubleEffects {
            leading: effects.leading,
            between: effects.between,
            ..SAVED_SIGNED_BASE
        })
        .into();
    }
    let pattern = [0, 255, 128, 127, 1, 254, 42, 17, 90];
    let reads = effects
        .reads
        .saturating_add(effects.leading)
        .saturating_add(effects.between);
    let mut inputs = Vec::new();
    for length in 0..=reads.saturating_add(1) {
        inputs.push(pattern.iter().copied().cycle().take(length).collect());
    }
    inputs.push(
        pattern
            .into_iter()
            .rev()
            .cycle()
            .take(reads.saturating_add(1))
            .collect(),
    );
    inputs
}

fn verify_saved_signed_echo(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    effects: &SavedSignedEffects,
) -> Result<(), String> {
    let geometry = saved_signed_expected_trace(profile, effects, &[])?;
    let halt = geometry.code.last().ok_or("missing saved signed halt")?.0;
    let extent = usize::try_from(halt).map_err(|error| error.to_string())?;
    let length = artifact.source.len();
    if geometry.code.len() != artifact.steps
        || length < 467
        || length <= extent.saturating_add(2)
        || length.saturating_sub(467).checked_rem(282) != Some(0)
        || !artifact.source.ends_with(b"Iy")
    {
        return Err(String::from("saved signed echo geometry disagrees"));
    }
    verify_signed_conversion_domain(profile)?;
    let loaded =
        ProfileMachine::from_source(profile, &artifact.source, Vec::new())
            .map_err(|error| format!("saved signed echo VM load: {error:?}"))?;
    for index in 0..effects.reads {
        let address = 7_174_485usize.saturating_add(index.saturating_mul(6));
        if loaded.memory().get(address..address.saturating_add(2))
            != Some(&[7_174_404, 121])
        {
            return Err(String::from(
                "saved signed echo virgin operands disagree",
            ));
        }
    }
    for input in saved_signed_inputs(effects) {
        let expected = saved_signed_expected_trace(profile, effects, &input)?;
        verify_signed_expected_trace(
            &loaded,
            artifact,
            &expected,
            (
                &input,
                effects
                    .reads
                    .saturating_add(effects.leading)
                    .saturating_add(effects.between),
            ),
        )?;
    }
    Ok(())
}

fn verify_signed_double_echo(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    effects: SignedDoubleEffects,
) -> Result<(), String> {
    if !effects.admitted()
        || Some(artifact.steps) != effects.steps()
        || artifact.source.len() != 467
        || artifact.source.get(465..467) != Some(b"Iy".as_slice())
    {
        return Err(String::from("signed double echo geometry disagrees"));
    }
    verify_signed_conversion_domain(profile)?;
    let loaded =
        ProfileMachine::from_source(profile, &artifact.source, Vec::new())
            .map_err(|error| {
                format!("signed double echo VM load: {error:?}")
            })?;
    for address in [7_174_485usize, 7_174_491] {
        if loaded.memory().get(address..address.saturating_add(2))
            != Some(&[7_174_404, 121])
        {
            return Err(String::from(
                "signed double echo virgin operands disagree",
            ));
        }
    }
    for input in signed_double_echo_inputs(effects) {
        verify_signed_double_trace(&loaded, artifact, effects, &input)?;
    }
    Ok(())
}

fn signed_double_echo_inputs(effects: SignedDoubleEffects) -> [Vec<u8>; 8] {
    let prefix = vec![42; effects.leading];
    let middle = vec![17; effects.between];
    let suffix = vec![90; effects.trailing.saturating_add(1)];
    let single = |value| [prefix.as_slice(), &[value]].concat();
    let both = |first, second, tail: &[u8]| {
        [
            prefix.as_slice(),
            &[first],
            middle.as_slice(),
            &[second],
            tail,
        ]
        .concat()
    };
    [
        Vec::new(),
        prefix.clone(),
        single(0),
        single(255),
        both(0, 128, &[]),
        both(128, 0, &suffix),
        both(127, 255, &[]),
        both(255, 1, &suffix),
    ]
}

fn verify_signed_double_trace(
    loaded: &ProfileMachine,
    artifact: &VerifiedSource,
    effects: SignedDoubleEffects,
    input: &[u8],
) -> Result<(), String> {
    let expected =
        signed_double_expected_trace(loaded.profile(), input, effects)?;
    let count = effects
        .input_count()
        .ok_or("signed double echo input count overflow")?;
    verify_signed_expected_trace(loaded, artifact, &expected, (input, count))
}

fn verify_signed_expected_trace(
    loaded: &ProfileMachine,
    artifact: &VerifiedSource,
    expected: &SignedSingleTrace,
    (input, input_count): (&[u8], usize),
) -> Result<(), String> {
    use malbolge::ProfileRegisters;
    let profile = loaded.profile();
    let mut vm = ProfileMachine::from_state(
        profile,
        loaded.memory().to_vec(),
        input.to_vec(),
        ProfileRegisters::default(),
    )
    .map_err(|error| format!("signed double echo VM copy: {error:?}"))?;
    let mut actual = SignedSingleTrace::default();
    let outcome = vm
        .run_traced(artifact.steps, &mut |step| actual.observe(step))
        .map_err(|error| {
            format!("signed double echo VM execution: {error:?}")
        })?;
    if !matches!(outcome, RunOutcome::Terminated {
        reason: Termination::HaltInstruction,
        steps,
    } if steps == artifact.steps)
        || &actual != expected
        || vm.input_consumed() != input.len().min(input_count)
        || !vm
            .output()
            .iter()
            .copied()
            .eq(expected.writes.iter().map(|&(_, byte)| byte))
    {
        return Err(format!(
            "signed double echo normative trace disagrees: {actual:?}"
        ));
    }
    Ok(())
}

fn append_expected_signed_cluster(
    trace: &mut SignedSingleTrace,
    profile: &ProfileDescriptor,
    (cluster, (discards, outputs)): (
        &ExpectedSignedCluster,
        SignedClusterCounts,
    ),
    input: &[u8],
) -> Result<(), String> {
    let start = trace
        .code
        .last()
        .ok_or("missing preceding code")?
        .0
        .checked_add(1)
        .ok_or("code overflow")?;
    let output_end = cluster
        .output
        .checked_add(u32::try_from(outputs).map_err(|error| error.to_string())?)
        .ok_or("output overflow")?;
    let skipped = u32::try_from(discards).map_err(|error| error.to_string())?;
    let first_read =
        cluster.read.checked_sub(skipped).ok_or("read overflow")?;
    let preceding_reads = trace.reads.len();
    trace.code.extend((start..output_end).map(|position| {
        (
            position,
            Some(cluster.opcode(position, profile, (skipped, output_end))),
        )
    }));
    for position in first_read..=cluster.read {
        let value = input
            .get(trace.reads.len())
            .copied()
            .map_or(TraceInput::EndOfInput, TraceInput::Byte);
        trace.reads.push((position, value));
    }
    let live_input = preceding_reads
        .checked_add(discards)
        .ok_or("input index overflow")?;
    append_signed_double_stage(
        trace,
        profile,
        (
            cluster.address,
            cluster.first_rotation,
            cluster.stride,
            cluster.conversion,
            cluster
                .conversion
                .checked_add(1)
                .ok_or("conversion overflow")?,
            cluster.output,
            outputs,
        ),
        input.get(live_input).copied(),
    )
}

fn signed_cluster_expected_trace(
    profile: &ProfileDescriptor,
    effects: &SignedClusterEffects,
    input: &[u8],
) -> Result<SignedSingleTrace, String> {
    let first_two = effects
        .first_two()
        .ok_or("missing first two signed clusters")?;
    let mut trace = signed_double_expected_trace(profile, input, first_two)?;
    // The two-cluster layout ends with a halt; the generalized schedule
    // instead traverses the fresh continuation from that position.
    let _: SignedCodeEffect = trace.code.pop().ok_or("missing first halt")?;
    for (index, counts) in effects.clusters.iter().copied().enumerate().skip(2)
    {
        let ordinal =
            u32::try_from(index).map_err(|error| error.to_string())?;
        let cluster = ExpectedSignedCluster::new(ordinal)
            .ok_or("cluster geometry overflow")?;
        append_expected_signed_cluster(
            &mut trace,
            profile,
            (&cluster, counts),
            input,
        )?;
    }
    let halt = effects.halt().ok_or("missing cluster halt")?;
    let start = trace
        .code
        .last()
        .ok_or("missing final output")?
        .0
        .checked_add(1)
        .ok_or("code overflow")?;
    for position in start..halt {
        let value = input
            .get(trace.reads.len())
            .copied()
            .map_or(TraceInput::EndOfInput, TraceInput::Byte);
        trace.reads.push((position, value));
        trace
            .code
            .push((position, Some(profile.input_instruction())));
    }
    trace.code.push((halt, Some(b'v')));
    Ok(trace)
}

fn verify_signed_cluster_echo(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    effects: &SignedClusterEffects,
) -> Result<(), String> {
    let halt = usize::try_from(effects.halt().ok_or("missing cluster halt")?)
        .map_err(|error| error.to_string())?;
    let length = artifact.source.len();
    if !effects.admitted()
        || effects.steps() != Some(artifact.steps)
        || length < 467
        || length <= halt.saturating_add(2)
        || length.saturating_sub(467).checked_rem(282) != Some(0)
        || !artifact.source.ends_with(b"Iy")
    {
        return Err(String::from("signed cluster echo geometry disagrees"));
    }
    verify_signed_conversion_domain(profile)?;
    let loaded =
        ProfileMachine::from_source(profile, &artifact.source, Vec::new())
            .map_err(|error| {
                format!("signed cluster echo VM load: {error:?}")
            })?;
    for index in 0..effects.clusters.len() {
        let address = 7_174_485usize.saturating_add(index.saturating_mul(6));
        if loaded.memory().get(address..address.saturating_add(2))
            != Some(&[7_174_404, 121])
        {
            return Err(String::from(
                "signed cluster echo virgin operands disagree",
            ));
        }
    }
    let count = effects
        .input_count()
        .ok_or("signed cluster input count overflow")?;
    let pattern: Vec<u8> = [0, 255, 128, 127, 1, 254, 42]
        .into_iter()
        .cycle()
        .take(count.saturating_add(1))
        .collect();
    // Every EOF boundary, including discarded inputs, is physically replayed.
    for prefix_len in 0..=pattern.len() {
        let input = pattern
            .get(..prefix_len)
            .ok_or("signed cluster input extent")?;
        let expected = signed_cluster_expected_trace(profile, effects, input)?;
        verify_signed_expected_trace(
            &loaded,
            artifact,
            &expected,
            (input, count),
        )?;
    }
    let reversed: Vec<_> = pattern.into_iter().rev().collect();
    let expected = signed_cluster_expected_trace(profile, effects, &reversed)?;
    verify_signed_expected_trace(
        &loaded,
        artifact,
        &expected,
        (&reversed, count),
    )
}

fn verify_signed_single_echo(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    effects: SignedSingleEffects,
) -> Result<(), String> {
    if !effects.admitted()
        || Some(artifact.steps) != effects.steps()
        || artifact.source.len() != 91
        || artifact.source.get(89..91) != Some(b"Iy".as_slice())
    {
        return Err(String::from(
            "signed single echo physical geometry disagrees",
        ));
    }
    let rotations = signed_rotation_history((11u32..56).step_by(5), 125)?;
    verify_signed_conversion_domain(profile)?;
    let loaded =
        ProfileMachine::from_source(profile, &artifact.source, Vec::new())
            .map_err(|error| {
                format!("signed single echo VM load: {error:?}")
            })?;
    if loaded.memory().get(125..127) != Some(&[7_174_404, 121]) {
        return Err(String::from(
            "signed single echo loader operands disagree",
        ));
    }
    for input in signed_single_echo_inputs(effects) {
        verify_signed_single_echo_trace(
            artifact,
            &loaded,
            (&rotations, effects),
            &input,
        )?;
    }
    Ok(())
}

fn signed_single_echo_inputs(effects: SignedSingleEffects) -> [Vec<u8>; 7] {
    let prefix = vec![42; effects.leading];
    let stream = |tail: &[u8]| {
        prefix
            .iter()
            .copied()
            .chain(tail.iter().copied())
            .collect::<Vec<_>>()
    };
    let complete = once(255u8)
        .chain((0..=u8::MAX).take(effects.trailing.saturating_add(1)))
        .collect::<Vec<_>>();
    let before_eof = if effects.leading == 0 {
        vec![42, 0, 255]
    } else {
        prefix.clone()
    };
    [
        vec![],
        before_eof,
        stream(&[0]),
        stream(&[1]),
        stream(&[128, 0, 255]),
        stream(&[255]),
        stream(&complete),
    ]
}

fn signed_single_expected_code(
    profile: &'static ProfileDescriptor,
    leading: u32,
    write_end: u32,
    halt: u32,
) -> Vec<SignedCodeEffect> {
    (0..=halt)
        .map(|position| {
            let opcode = match position {
                10 | 12 | 17 | 22 | 27 | 32 | 37 | 42 | 47 | 52 | 57 => b'j',
                11 | 16 | 21 | 26 | 31 | 36 | 41 | 46 | 51 => b'*',
                56 => profile.input_instruction(),
                61 | 62 => b'p',
                _ if position == halt => b'v',
                _ if position < leading => profile.input_instruction(),
                63.. if position < write_end => profile.output_instruction(),
                63.. => profile.input_instruction(),
                _ => b'o',
            };
            (position, Some(opcode))
        })
        .collect()
}

fn signed_single_expected_trace(
    profile: &'static ProfileDescriptor,
    effects: SignedSingleEffects,
    rotations: &[SignedDataWrite],
    input: &[u8],
) -> Result<SignedSingleTrace, String> {
    let first = input.get(effects.leading).copied();
    let raw = first.map_or_else(|| profile.eof_word(), u32::from);
    let intermediate = checked_signed_echo_crazy(7_138_732, raw)
        .ok_or("signed single echo invalid first conversion")?;
    let converted = checked_signed_echo_crazy(121, intermediate)
        .ok_or("signed single echo invalid second conversion")?;
    let halt = effects
        .steps()
        .and_then(|steps| steps.checked_sub(1))
        .and_then(|steps| u32::try_from(steps).ok())
        .ok_or("invalid echo steps")?;
    let leading =
        u32::try_from(effects.leading).map_err(|error| error.to_string())?;
    let write_end = 63u32
        .checked_add(
            u32::try_from(effects.outputs)
                .map_err(|error| error.to_string())?,
        )
        .ok_or("signed output address overflow")?;
    let reads = (0..leading)
        .chain(once(56))
        .chain(write_end..halt)
        .enumerate()
        .map(|(index, position)| {
            (
                position,
                input
                    .get(index)
                    .copied()
                    .map_or(TraceInput::EndOfInput, TraceInput::Byte),
            )
        })
        .collect();
    Ok(SignedSingleTrace {
        changes: rotations
            .iter()
            .copied()
            .chain([
                (61, 125, 7_138_732, intermediate),
                (62, 126, 121, converted),
            ])
            .filter(|(_, _, before, after)| before != after)
            .collect(),
        code: signed_single_expected_code(profile, leading, write_end, halt),
        conversions: vec![
            (61, 125, 7_138_732, raw, intermediate),
            (62, 126, 121, intermediate, converted),
        ],
        reads,
        rotations: rotations.to_vec(),
        writes: (63..write_end)
            .map(|position| (position, first.unwrap_or(255)))
            .collect(),
    })
}

fn verify_signed_single_echo_trace(
    artifact: &VerifiedSource,
    loaded: &ProfileMachine,
    (rotations, effects): (&[SignedDataWrite], SignedSingleEffects),
    input: &[u8],
) -> Result<(), String> {
    use malbolge::ProfileRegisters;
    let profile = loaded.profile();
    let first = input.get(effects.leading).copied();
    let expected =
        signed_single_expected_trace(profile, effects, rotations, input)?;
    let mut vm = ProfileMachine::from_state(
        profile,
        loaded.memory().to_vec(),
        input.to_vec(),
        ProfileRegisters::default(),
    )
    .map_err(|error| format!("signed single echo VM copy: {error:?}"))?;
    let mut actual = SignedSingleTrace::default();
    let outcome = vm
        .run_traced(artifact.steps, &mut |step| actual.observe(step))
        .map_err(|error| {
            format!("signed single echo VM execution: {error:?}")
        })?;
    if !matches!(outcome, RunOutcome::Terminated {
        reason: Termination::HaltInstruction, steps,
    } if steps == artifact.steps)
        || actual != expected
        || vm.input_consumed() != input.len().min(expected.reads.len())
        || vm.output() != vec![first.unwrap_or(255); effects.outputs]
    {
        return Err(String::from(
            "signed single echo normative trace disagrees",
        ));
    }
    Ok(())
}

fn verify_successful_byte_trace(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    effects: &[SuccessfulByteEffect],
) -> Result<(), String> {
    let patterns: [[u8; 8]; 2] = [[0, 255, 173, 128, 1, 254, 10, 65], [
        255, 0, 82, 127, 254, 1, 42, 13,
    ]];
    let reads = effects
        .iter()
        .filter(|effect| matches!(effect, SuccessfulByteEffect::Input))
        .count();
    if reads == 0 || effects.len().checked_add(1) != Some(artifact.steps) {
        return Err(String::from(
            "ternary bridge emitted an unexpected effect geometry",
        ));
    }
    for pattern in patterns {
        let input: Vec<u8> = pattern.into_iter().cycle().take(reads).collect();
        let mut consumed = 0;
        let mut latest = None;
        let mut expected_output = Vec::new();
        for effect in effects {
            match effect {
                SuccessfulByteEffect::Input => {
                    latest = input.get(consumed).copied();
                    consumed = consumed
                        .checked_add(1)
                        .ok_or("byte input count overflow")?;
                },
                SuccessfulByteEffect::Output => {
                    expected_output
                        .push(latest.ok_or("output before successful input")?);
                },
                SuccessfulByteEffect::ZeroOutput if latest.is_none() => {
                    expected_output.push(0);
                },
                SuccessfulByteEffect::ZeroOutput => {
                    return Err(String::from(
                        "zero output after accumulator overwrite",
                    ));
                },
            }
        }
        let mut vm =
            ProfileMachine::from_source(profile, &artifact.source, input)
                .map_err(|error| {
                    format!("successful-byte VM load failed: {error:?}")
                })?;
        if !matches!(vm.run(artifact.steps),
            Ok(RunOutcome::Terminated {
                reason: Termination::HaltInstruction,
                steps: count,
            }) if count == artifact.steps)
        {
            return Err(String::from(
                "successful-byte VM trace did not terminate",
            ));
        }
        if vm.output() != expected_output || vm.input_consumed() != reads {
            return Err(String::from("successful-byte VM trace mismatch"));
        }
    }
    Ok(())
}

// An effect-free function still reaches its actual guest halt. The second
// admission independently proves no output or input effects for two inputs.
// Each discarded C read executes one real guest input operation, including
// exhausted-input reads. Neither stdin nor EOF is ever substituted by host
// output; the normatively run source must consume exactly the available bytes.
fn verify_discarded_getchar(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    reads: usize,
) -> Result<(), String> {
    if reads == 0 || reads > 128 || Some(artifact.steps) != reads.checked_add(1)
    {
        return Err(String::from("discarded getchar guest geometry disagrees"));
    }
    for input in [Vec::new(), vec![0], vec![255, 128, 0, 1], vec![65; 128]] {
        let expected_consumed = reads.min(input.len());
        let mut vm = ProfileMachine::from_adaptive_source(
            profile,
            &artifact.source,
            input,
        )
        .map_err(|error| {
            format!("discarded getchar VM load failed: {error:?}")
        })?;
        if !matches!(vm.run(artifact.steps),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == artifact.steps)
            || vm.input_consumed() != expected_consumed
            || !vm.output().is_empty()
        {
            return Err(String::from("discarded getchar VM trace mismatch"));
        }
    }
    Ok(())
}

// Re-admit the guest's real input followed by its independent constant byte.
// For signed EOF the consumed count is zero; the input instruction still
// executes and must never be mistaken for a successful byte read.
fn verify_discarded_input_literal(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    byte: u8,
    reads: usize,
) -> Result<(), String> {
    if !(1..=2).contains(&reads)
        || reads
            .checked_add(4)
            .is_none_or(|minimum| artifact.steps < minimum)
        || artifact.steps > 99
    {
        return Err(String::from(
            "signed-input literal guest geometry disagrees",
        ));
    }
    for input in [Vec::new(), vec![0], vec![128, 255], vec![0, 128, 255]] {
        let expected_consumed = input.len().min(reads);
        let mut vm =
            ProfileMachine::from_source(profile, &artifact.source, input)
                .map_err(|error| {
                    format!("signed-input literal VM load failed: {error:?}")
                })?;
        if !matches!(vm.run(artifact.steps),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == artifact.steps)
            || vm.input_consumed() != expected_consumed
            || vm.output() != [byte]
        {
            return Err(String::from(
                "signed-input literal guest trace mismatch",
            ));
        }
    }
    Ok(())
}

fn verify_empty_void(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
) -> Result<(), String> {
    if artifact.steps != 2 {
        return Err(String::from("empty-void guest halt geometry disagrees"));
    }
    for input in [Vec::new(), vec![255, 0, 128]] {
        let mut vm =
            ProfileMachine::from_source(profile, &artifact.source, input)
                .map_err(|error| {
                    format!("empty-void guest VM load failed: {error:?}")
                })?;
        if !matches!(vm.run(artifact.steps),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == artifact.steps)
            || vm.input_consumed() != 0
            || !vm.output().is_empty()
        {
            return Err(String::from("empty-void guest trace mismatch"));
        }
    }
    Ok(())
}

// Constant-zero emission has no successful input effects: the selected VM
// must emit each zero from initial A=0 while ignoring any supplied guest stdin.
fn verify_initial_zero_outputs(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    outputs: usize,
) -> Result<(), String> {
    if outputs == 0 || outputs.checked_add(1) != Some(artifact.steps) {
        return Err(String::from(
            "initial-zero guest output geometry disagrees",
        ));
    }
    for input in [Vec::new(), vec![255, 0, 128]] {
        let mut vm =
            ProfileMachine::from_source(profile, &artifact.source, input)
                .map_err(|error| {
                    format!("initial-zero guest VM load failed: {error:?}")
                })?;
        if !matches!(vm.run(artifact.steps),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == artifact.steps)
            || vm.input_consumed() != 0
            || vm.output().len() != outputs
            || vm.output().iter().any(|byte| *byte != 0)
        {
            return Err(String::from("initial-zero guest VM output mismatch"));
        }
    }
    Ok(())
}

// The bridge proposes a seed; publication repeats the complete VM witness.
fn verify_rotated_literal(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    byte: u8,
    outputs: usize,
) -> Result<(), String> {
    if outputs == 0 || artifact.steps < outputs.saturating_add(3) {
        return Err(String::from(
            "seeded literal guest output geometry disagrees",
        ));
    }
    for input in [Vec::new(), vec![255, 0, 128]] {
        let mut vm =
            ProfileMachine::from_source(profile, &artifact.source, input)
                .map_err(|error| {
                    format!("seeded literal guest load: {error:?}")
                })?;
        if !matches!(vm.run(artifact.steps),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == artifact.steps)
            || vm.input_consumed() != 0
            || vm.output().len() != outputs
            || vm.output().iter().any(|actual| *actual != byte)
        {
            return Err(String::from("rotated literal guest output disagrees"));
        }
    }
    Ok(())
}

// Publication independently re-runs the full effect order in the actual VM.
fn verify_zero_then_literal(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    byte: u8,
) -> Result<(), String> {
    if artifact.steps < 5 || !matches!(byte, b'Z' | b'P' | b'T' | b'S') {
        return Err(String::from("zero-then-literal guest geometry disagrees"));
    }
    for input in [Vec::new(), vec![255, 0, 128]] {
        let mut vm =
            ProfileMachine::from_source(profile, &artifact.source, input)
                .map_err(|error| {
                    format!("zero-then-literal guest load: {error:?}")
                })?;
        if !matches!(vm.run(artifact.steps),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == artifact.steps)
            || vm.input_consumed() != 0
            || vm.output() != [0, byte]
        {
            return Err(String::from(
                "zero-then-literal guest output disagrees",
            ));
        }
    }
    Ok(())
}

// A forward jump can leave its skipped graphical no-op source cells behind
// the running code pointer. Independent linear admission proves that scratch
// writes never overwrite pending instructions; this publisher then rechecks
// the exact jump, byte effects, write addresses and two normative VM replays.
// Split at the reached relocations rather than indexing their offsets. The
// number of output instructions between consecutive relocations is exact.
fn scratch_revisit_shape(body: &[u8], output: u8, width: usize) -> bool {
    let runs = body
        .split(|&opcode| opcode == b'j')
        .map(|part| {
            part.split(|&opcode| opcode == output)
                .count()
                .saturating_sub(1)
        })
        .collect::<Vec<_>>();
    match runs.as_slice() {
        [2, tail] if matches!(width, 3 | 4) => {
            Some(*tail) == width.checked_sub(2)
        },
        [2, 1, 9] if width == 12 => true,
        _ => false,
    }
}

fn scratch_layout(
    profile: &'static ProfileDescriptor,
    source: &[u8],
    shape: &ScratchShape<'_>,
) -> Result<LinearLayout, String> {
    let target = shape.target;
    let relocates = shape.revisits || shape.disjoint;
    let operations = shape
        .decoded
        .iter()
        .enumerate()
        .map(|(position, &opcode)| match opcode {
            _ if position > 0 && position < target => {
                Some(LinearOpcode::SkippedDataByte {
                    byte: u32::from(*source.get(position)?),
                })
            },
            b'i' if position == 0 => Some(LinearOpcode::JumpForward {
                target: u32::try_from(target).ok()?,
            }),
            b'o' => Some(LinearOpcode::NoOperation),
            b'p' => Some(LinearOpcode::CrazyData),
            b'*' => Some(LinearOpcode::RotateData),
            b'j' if relocates => Some(LinearOpcode::RelocateDataPointer),
            b'v' => Some(LinearOpcode::Halt),
            output if output == profile.output_instruction() => {
                Some(LinearOpcode::OutputByte)
            },
            _ => None,
        })
        .collect::<Option<Vec<_>>>()
        .ok_or("source-scratch guest opcode disagrees")?;
    admit_linear_layout(profile, &operations, source, LinearProfileIdentity {
        fingerprint: profile.fingerprint(),
        id: profile.id(),
    })
    .map_err(|error| format!("source-scratch admission: {error:?}"))
}

fn scratch_relocation_step(
    layout: &LinearLayout,
    target: usize,
    offset: usize,
) -> Option<usize> {
    let address = u32::try_from(target.checked_add(offset)?).ok()?;
    layout
        .executed_code_positions()
        .iter()
        .position(|&code| code == address)
}

// The resumed rotation must act on the exact word previously rotated.
fn valid_scratch_revisit(
    layout: &LinearLayout,
    shape: &ScratchShape<'_>,
    writes: &[u32],
    unique: usize,
) -> bool {
    let target = shape.target;
    let Some(&offset) = shape.relocations.first() else {
        return false;
    };
    let Some(step) = scratch_relocation_step(layout, target, offset) else {
        return false;
    };
    let Some(resumed) = step.checked_add(1) else {
        return false;
    };
    let Some(address) = layout
        .data_write_positions()
        .get(resumed)
        .copied()
        .flatten()
    else {
        return false;
    };
    let rotation = |code: u32| {
        usize::try_from(code)
            .ok()
            .and_then(|index| shape.decoded.get(index))
            == Some(&b'*')
    };
    let first_rotation = layout
        .data_write_positions()
        .iter()
        .zip(layout.executed_code_positions())
        .take(step)
        .any(|(&write, &code)| write == Some(address) && rotation(code));
    let second_rotation = layout
        .executed_code_positions()
        .get(resumed)
        .copied()
        .is_some_and(rotation);
    usize::try_from(address).is_ok_and(|at| at > 0 && at < target)
        && first_rotation
        && second_rotation
        && layout.data_pointer_positions().get(resumed) == Some(&address)
        && writes.iter().filter(|&&write| write == address).count() >= 2
        && unique < writes.len()
}

fn valid_disjoint_scratch_relocation(
    layout: &LinearLayout,
    target: usize,
    offset: usize,
) -> bool {
    let Some(step) = scratch_relocation_step(layout, target, offset) else {
        return false;
    };
    let Some(resumed) = step.checked_add(1) else {
        return false;
    };
    let pointer = layout.data_pointer_positions();
    let (Some(&operand), Some(&destination)) =
        (pointer.get(step), pointer.get(resumed))
    else {
        return false;
    };
    let in_scratch = |address: u32| {
        usize::try_from(address).is_ok_and(|at| at > 0 && at < target)
    };
    let Some(previous) = layout.data_write_positions().get(..step) else {
        return false;
    };
    in_scratch(operand)
        && in_scratch(destination)
        && previous.iter().any(Option::is_some)
        && !previous.contains(&Some(operand))
}

fn validate_scratch_writes(
    layout: &LinearLayout,
    shape: &ScratchShape<'_>,
    expected: &[u8],
    steps: usize,
) -> Result<(), String> {
    let writes = layout
        .data_write_positions()
        .iter()
        .flatten()
        .copied()
        .collect::<Vec<_>>();
    let unique = writes.iter().copied().collect::<BTreeSet<_>>().len();
    let valid_revisit = if shape.revisits {
        valid_scratch_revisit(layout, shape, &writes, unique)
    } else {
        unique == writes.len()
    };
    let valid_disjoint = !shape.disjoint
        || (unique == writes.len()
            && shape.relocations.first().is_some_and(|&offset| {
                valid_disjoint_scratch_relocation(layout, shape.target, offset)
            }));
    let min_writes = expected
        .array_windows::<2>()
        .filter(|[first, second]| first != second)
        .count()
        .checked_add(usize::from(
            expected.first().is_some_and(|&byte| byte != 0),
        ))
        .ok_or("source-scratch write count overflow")?;
    let source_length = u32::try_from(layout.source().len())
        .map_err(|_error| "source-scratch source length overflow")?;
    if writes.len() < min_writes
        || !valid_revisit
        || !valid_disjoint
        || writes.iter().any(|&address| address >= source_length)
        || layout
            .executed_code_positions()
            .iter()
            .zip(layout.data_write_positions())
            .any(|(&code, &write)| write.is_some_and(|address| address >= code))
        || layout.executed_code_positions().len() != steps
    {
        return Err(String::from("source-scratch write geometry disagrees"));
    }
    Ok(())
}

fn verify_source_scratch_literal_stream(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    expected: &[u8],
) -> Result<(), String> {
    let width = expected.len();
    let decoded = decode_literal_source(
        &artifact.source,
        "source-scratch guest decode disagrees",
    )?;
    let target =
        usize::from(*artifact.source.first().ok_or("empty scratch guest")?)
            .checked_add(1)
            .ok_or("scratch jump target overflow")?;
    let Some((&b'v', prefix)) = decoded.split_last() else {
        return Err(String::from("source-scratch guest shape disagrees"));
    };
    let body = prefix
        .get(target..)
        .ok_or("source-scratch guest shape disagrees")?;
    let relocations = body
        .iter()
        .enumerate()
        .filter_map(|(offset, &opcode)| (opcode == b'j').then_some(offset))
        .collect::<Vec<_>>();
    let output = profile.output_instruction();
    let revisits = scratch_revisit_shape(body, output, width);
    let disjoint = width == 12 && relocations.len() == 1;
    if !relocations.is_empty() && !revisits && !disjoint {
        return Err(String::from("source-scratch relocation shape disagrees"));
    }
    if decoded.first() != Some(&b'i')
        || body.iter().any(|&opcode| {
            !matches!(opcode, b'o' | b'p' | b'*')
                && opcode != output
                && !((revisits || disjoint) && opcode == b'j')
        })
        || body
            .split(|&opcode| opcode == output)
            .count()
            .saturating_sub(1)
            != width
    {
        return Err(String::from("source-scratch guest shape disagrees"));
    }
    let shape = ScratchShape {
        decoded: &decoded,
        disjoint,
        relocations,
        revisits,
        target,
    };
    let layout = scratch_layout(profile, &artifact.source, &shape)?;
    validate_scratch_writes(&layout, &shape, expected, artifact.steps)?;
    replay_literal_output(
        profile,
        artifact,
        expected,
        (
            "source-scratch guest load",
            "source-scratch guest output disagrees",
        ),
    )
}

// Independent publisher proof: outputs are real guest instructions, while
// repeated values may reuse a live accumulator without a second data write.
fn admit_disjoint_literal_writes(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    decoded: &[u8],
    witness: LiteralWriteWitness,
) -> Result<(), String> {
    let operations = decoded
        .iter()
        .map(|&opcode| match opcode {
            b'o' => Some(LinearOpcode::NoOperation),
            b'j' => Some(LinearOpcode::RelocateDataPointer),
            b'p' => Some(LinearOpcode::CrazyData),
            b'*' => Some(LinearOpcode::RotateData),
            b'v' => Some(LinearOpcode::Halt),
            output if output == profile.output_instruction() => {
                Some(LinearOpcode::OutputByte)
            },
            _ => None,
        })
        .collect::<Option<Vec<_>>>()
        .ok_or(witness.decode_error)?;
    let layout = admit_linear_layout(
        profile,
        &operations,
        &artifact.source,
        LinearProfileIdentity {
            fingerprint: profile.fingerprint(),
            id: profile.id(),
        },
    )
    .map_err(|error| format!("{}: {error:?}", witness.admission_label))?;
    let writes = layout
        .data_write_positions()
        .iter()
        .flatten()
        .copied()
        .collect::<Vec<_>>();
    let source_length = u32::try_from(layout.source().len())
        .map_err(|_error| "literal source length overflow")?;
    if writes.len() != witness.count
        || writes.iter().copied().collect::<BTreeSet<_>>().len() != writes.len()
        || writes.iter().any(|&address| address < source_length)
        || layout.executed_code_positions().len() != artifact.steps
    {
        return Err(String::from(witness.geometry_error));
    }
    Ok(())
}

fn replay_literal_output(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    expected: &[u8],
    diagnostics: (&str, &str),
) -> Result<(), String> {
    let (load_error, output_error) = diagnostics;
    for input in [Vec::new(), vec![255, 0, 128]] {
        let mut vm =
            ProfileMachine::from_source(profile, &artifact.source, input)
                .map_err(|error| format!("{load_error}: {error:?}"))?;
        if !matches!(
            vm.run(artifact.steps),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == artifact.steps
        ) || vm.input_consumed() != 0
            || vm.output() != expected
        {
            return Err(String::from(output_error));
        }
    }
    Ok(())
}

fn decode_literal_source(
    source: &[u8],
    diagnostic: &str,
) -> Result<Vec<u8>, String> {
    source
        .iter()
        .enumerate()
        .map(|(position, &byte)| {
            malbolge::decode_profile_instruction(
                u32::from(byte),
                u32::try_from(position).ok()?,
            )
        })
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| String::from(diagnostic))
}

fn consume_literal_run(
    rest: &mut &[u8],
    predicate: impl Fn(u8) -> bool,
) -> Result<usize, String> {
    let count = rest.iter().take_while(|&&opcode| predicate(opcode)).count();
    *rest = rest
        .get(count..)
        .ok_or("literal grammar source truncated")?;
    Ok(count)
}

fn consume_literal_opcode(
    rest: &mut &[u8],
    predicate: impl Fn(u8) -> bool,
) -> bool {
    let Some((&opcode, tail)) = rest.split_first() else {
        return false;
    };
    if !predicate(opcode) {
        return false;
    }
    *rest = tail;
    true
}

fn consume_arithmetic_run(rest: &mut &[u8]) -> Result<usize, String> {
    consume_literal_run(rest, |opcode| matches!(opcode, b'p' | b'*'))
}

fn verify_pair_grammar(
    decoded: &[u8],
    output: u8,
    repeated: bool,
) -> Result<usize, String> {
    let mut rest = decoded;
    let prefix = consume_literal_run(&mut rest, |opcode| opcode == b'o')?;
    if prefix >= 94
        || !consume_literal_opcode(&mut rest, |opcode| opcode == b'j')
    {
        return Err(String::from(
            "distinct-literal guest relocation disagrees",
        ));
    }
    let before = consume_literal_run(&mut rest, |opcode| opcode == b'o')?;
    let first_writes = consume_arithmetic_run(&mut rest)?;
    let (internal_stride, extra_writes) = if repeated {
        (
            consume_literal_run(&mut rest, |opcode| opcode == b'o')?,
            consume_arithmetic_run(&mut rest)?,
        )
    } else {
        (0, 0)
    };
    if !consume_literal_opcode(&mut rest, |opcode| opcode == output) {
        return Err(String::from(
            "distinct-literal first guest output disagrees",
        ));
    }
    let between = consume_literal_run(&mut rest, |opcode| opcode == b'o')?;
    let second_writes = consume_arithmetic_run(&mut rest)?;
    if rest != [output, b'v'] {
        return Err(String::from(
            "distinct-literal final guest output disagrees",
        ));
    }
    let legacy = !repeated
        && (first_writes, second_writes, before, between) == (1, 1, 0, 0);
    let compound = !repeated
        && prefix < 12
        && before <= 8
        && between <= 20
        && matches!((first_writes, second_writes), (2, 1) | (1, 2));
    let repeated_single = repeated
        && (first_writes, extra_writes, internal_stride) == (1, 0, 0)
        && (second_writes, before, between) == (0, 0, 0);
    let repeated_compound = repeated
        && prefix < 12
        && before <= 8
        && internal_stride <= 20
        && between == 0
        && second_writes == 0
        && (first_writes == 2 && extra_writes == 0 && internal_stride == 0
            || first_writes == 1 && extra_writes == 1);
    if !legacy && !compound && !repeated_single && !repeated_compound {
        return Err(String::from("distinct-literal guest grammar disagrees"));
    }
    first_writes
        .checked_add(extra_writes)
        .and_then(|total| total.checked_add(second_writes))
        .ok_or_else(|| String::from("literal write count overflow"))
}

fn verify_distinct_literal_pair(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    first: u8,
    second: u8,
) -> Result<(), String> {
    // Decode the published bytes, never the bridge's untrusted candidate.
    // Unequal pairs require distinct guest writes. Equal pairs allow one or
    // two writes before adjacent output instructions with no host copying.
    if artifact.source.len() != artifact.steps {
        return verify_source_scratch_literal_stream(profile, artifact, &[
            first, second,
        ]);
    }
    let decoded = decode_literal_source(
        &artifact.source,
        "distinct-literal guest decode disagrees",
    )?;
    let expected_writes = verify_pair_grammar(
        &decoded,
        profile.output_instruction(),
        first == second,
    )?;
    admit_disjoint_literal_writes(
        profile,
        artifact,
        &decoded,
        LiteralWriteWitness {
            admission_label: "distinct-literal source admission",
            count: expected_writes,
            decode_error: "distinct-literal guest instructions disagree",
            geometry_error: "distinct-literal data-write geometry disagrees",
        },
    )?;
    replay_literal_output(
        profile,
        artifact,
        &[first, second],
        (
            "distinct-literal guest load",
            "distinct-literal guest output disagrees",
        ),
    )
}

// Three independent source effects may share one live guest accumulator.
// Inspect the staged instruction bytes rather than trusting bridge geometry.
fn uniform_triple_grammar(decoded: &[u8], output: u8) -> Result<usize, String> {
    let prefix = decoded.iter().take_while(|&&code| code == b'o').count();
    let suffix = decoded
        .len()
        .checked_sub(4)
        .ok_or("uniform triple source is truncated")?;
    if prefix >= 94
        || decoded.get(prefix) != Some(&b'j')
        || decoded.get(suffix..) != Some(&[output, output, output, b'v'][..])
    {
        return Err(String::from("uniform triple control flow disagrees"));
    }
    let body = decoded
        .get(
            prefix
                .checked_add(1)
                .ok_or("literal grammar prefix overflow")?..suffix,
        )
        .ok_or("uniform triple arithmetic is truncated")?;
    let expected_writes = if matches!(body, [b'p' | b'*']) {
        1
    } else {
        if prefix >= 12 {
            return Err(String::from("uniform triple prefix exceeds grammar"));
        }
        let mut cursor = body.iter().take_while(|&&op| op == b'o').count();
        if cursor > 8 || !matches!(body.get(cursor), Some(b'p' | b'*')) {
            return Err(String::from("uniform triple first write disagrees"));
        }
        cursor = cursor
            .checked_add(1)
            .ok_or("literal grammar cursor overflow")?;
        let between = body
            .get(cursor..)
            .ok_or("literal grammar source truncated")?
            .iter()
            .take_while(|&&op| op == b'o')
            .count();
        cursor = cursor
            .checked_add(between)
            .ok_or("literal grammar cursor overflow")?;
        if between > 20
            || !matches!(body.get(cursor), Some(b'p' | b'*'))
            || cursor
                .checked_add(1)
                .ok_or("literal grammar cursor overflow")?
                != body.len()
        {
            return Err(String::from("uniform triple second write disagrees"));
        }
        2
    };
    Ok(expected_writes)
}

fn verify_uniform_literal_triple(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    bytes: [u8; 3],
) -> Result<(), String> {
    if bytes[0] != bytes[1]
        || bytes[1] != bytes[2]
        || artifact.source.len() != artifact.steps
    {
        return Err(String::from("uniform triple geometry disagrees"));
    }
    let decoded = decode_literal_source(
        &artifact.source,
        "uniform triple decode disagrees",
    )?;
    let expected_writes =
        uniform_triple_grammar(&decoded, profile.output_instruction())?;
    admit_disjoint_literal_writes(
        profile,
        artifact,
        &decoded,
        LiteralWriteWitness {
            admission_label: "uniform triple admission",
            count: expected_writes,
            decode_error: "uniform triple instruction decode disagrees",
            geometry_error: "uniform triple data writes disagree",
        },
    )?;
    replay_literal_output(
        profile,
        artifact,
        &bytes,
        ("uniform triple load", "uniform triple output disagrees"),
    )
}

// Re-admit a repeated guest output from the staged bytes, never from the
// proposal's operations. Two writes must explain three independent outputs.
fn repeated_triple_grammar(
    decoded: &[u8],
    output: u8,
    repeated_first: bool,
) -> Result<(), String> {
    let prefix = decoded.iter().take_while(|&&code| code == b'o').count();
    if prefix >= 12 || decoded.get(prefix) != Some(&b'j') {
        return Err(String::from("repeated triple relocation disagrees"));
    }
    let mut rest = decoded
        .get(prefix..)
        .ok_or("literal grammar source truncated")?;
    if !consume_literal_opcode(&mut rest, |opcode| opcode == b'j') {
        return Err(String::from("repeated triple relocation disagrees"));
    }
    if consume_literal_run(&mut rest, |opcode| opcode == b'o')? > 12
        || !consume_literal_opcode(&mut rest, |opcode| {
            matches!(opcode, b'p' | b'*')
        })
        || !consume_literal_opcode(&mut rest, |opcode| opcode == output)
    {
        return Err(String::from("repeated triple first write disagrees"));
    }
    if repeated_first
        && !consume_literal_opcode(&mut rest, |opcode| opcode == output)
    {
        return Err(String::from("repeated triple first repeat disagrees"));
    }
    if consume_literal_run(&mut rest, |opcode| opcode == b'o')? > 12
        || !consume_literal_opcode(&mut rest, |opcode| {
            matches!(opcode, b'p' | b'*')
        })
        || !consume_literal_opcode(&mut rest, |opcode| opcode == output)
    {
        return Err(String::from("repeated triple second write disagrees"));
    }
    if !repeated_first
        && !consume_literal_opcode(&mut rest, |opcode| opcode == output)
    {
        return Err(String::from("repeated triple last repeat disagrees"));
    }
    if rest != b"v" {
        return Err(String::from("repeated triple termination disagrees"));
    }
    Ok(())
}

fn verify_repeated_literal_triple(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    bytes: [u8; 3],
) -> Result<(), String> {
    if bytes[0] == bytes[1] && bytes[1] == bytes[2] {
        return verify_uniform_literal_triple(profile, artifact, bytes);
    }
    let repeated_first = bytes[0] == bytes[1];
    if bytes[0] == bytes[2]
        || !(repeated_first || bytes[1] == bytes[2])
        || artifact.source.len() != artifact.steps
    {
        return Err(String::from("repeated triple effect geometry disagrees"));
    }
    let decoded = decode_literal_source(
        &artifact.source,
        "repeated triple decode disagrees",
    )?;
    repeated_triple_grammar(
        &decoded,
        profile.output_instruction(),
        repeated_first,
    )?;
    admit_disjoint_literal_writes(
        profile,
        artifact,
        &decoded,
        LiteralWriteWitness {
            admission_label: "repeated triple source admission",
            count: 2,
            decode_error: "repeated triple instructions disagree",
            geometry_error: "repeated triple data writes disagree",
        },
    )?;
    replay_literal_output(
        profile,
        artifact,
        &bytes,
        (
            "repeated triple guest load",
            "repeated triple guest output disagrees",
        ),
    )
}

/// Independently parse the admitted three-output guest layout grammar.
///
/// The four-write variant has exactly one additional arithmetic instruction
/// before one of the first three output sites. No output is elided, and all
/// arithmetic writes remain subject to independent layout re-admission.
fn triple_write_pattern(
    prefix: usize,
    gaps: &[usize],
    after_write: &[bool],
) -> Result<usize, String> {
    match (gaps, after_write) {
        ([first, second, third], [true, true, true])
            if (*first == 0 && *second == 0 && *third == 0)
                || (prefix < 12
                    && [first, second, third].iter().all(|&gap| *gap <= 8)) =>
        {
            Ok(3)
        },
        ([first, second, third, fourth], pattern)
            if prefix < 2
                && *first <= 1
                && *second <= 2
                && *third <= 8
                && *fourth <= 12
                && pattern.get(3) == Some(&true)
                && pattern.iter().filter(|&&output| output).count() == 3 =>
        {
            Ok(4)
        },
        _ => Err(String::from("distinct-literal triple grammar disagrees")),
    }
}

fn verify_distinct_triple_grammar(
    decoded: &[u8],
    output_instruction: u8,
) -> Result<usize, String> {
    let prefix = decoded.iter().take_while(|&&op| op == b'o').count();
    if prefix >= 94 || decoded.get(prefix) != Some(&b'j') {
        return Err(String::from(
            "distinct-literal triple relocation disagrees",
        ));
    }
    // Three live relocation regions are a separate source-length-sensitive
    // grammar. Every move follows a completed guest output and precedes
    // another real arithmetic write. The independent layout admission below
    // must still prove each operand fresh and every write source-disjoint.
    let tail = decoded
        .get(prefix..)
        .ok_or("distinct-literal triple is truncated")?;
    if prefix <= 32 {
        let three_regions = matches!(
            tail,
            [b'j', b'p' | b'*', first, b'j', b'p' | b'*', second,
                b'j', b'p' | b'*', third, b'v']
                if [*first, *second, *third] == [output_instruction; 3]
        );
        if three_regions {
            return Ok(3);
        }
    }
    let mut rest = tail
        .get(1..)
        .ok_or("distinct-literal triple is truncated")?;
    let mut gaps = Vec::with_capacity(4);
    let mut after_write = Vec::with_capacity(4);
    while rest.first() != Some(&b'v') {
        if gaps.len() == 4 {
            return Err(String::from(
                "distinct-literal triple exceeds write budget",
            ));
        }
        let gap = consume_literal_run(&mut rest, |opcode| opcode == b'o')?;
        if !consume_literal_opcode(&mut rest, |opcode| {
            matches!(opcode, b'p' | b'*')
        }) {
            return Err(String::from(
                "distinct-literal triple effect disagrees",
            ));
        }
        let has_output = consume_literal_opcode(&mut rest, |opcode| {
            opcode == output_instruction
        });
        gaps.push(gap);
        after_write.push(has_output);
    }
    if rest != b"v" {
        return Err(String::from(
            "distinct-literal triple termination disagrees",
        ));
    }
    triple_write_pattern(prefix, &gaps, &after_write)
}

// Independent file-publisher proof that every byte was guest-computed.
fn verify_distinct_literal_triple(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    bytes: [u8; 3],
) -> Result<(), String> {
    if bytes[0] == bytes[1] || bytes[1] == bytes[2] {
        return verify_repeated_literal_triple(profile, artifact, bytes);
    }
    // A nonadjacent repeat is not an adjacent accumulator reuse. All three
    // output positions still need independent guest arithmetic writes, even
    // if the first and third observed low bytes happen to agree.
    // Decode the actual staged source, not the bridge's proposed plan.
    // The grammar independently distinguishes three-write and four-write
    // layouts; every guest arithmetic write must be disjoint from source.
    if artifact.source.len() != artifact.steps {
        return verify_source_scratch_literal_stream(profile, artifact, &bytes);
    }
    let decoded = decode_literal_source(
        &artifact.source,
        "distinct-literal triple decode disagrees",
    )?;
    let expected_writes =
        verify_distinct_triple_grammar(&decoded, profile.output_instruction())?;
    admit_disjoint_literal_writes(
        profile,
        artifact,
        &decoded,
        LiteralWriteWitness {
            admission_label: "distinct-literal triple admission",
            count: expected_writes,
            decode_error: "distinct-literal triple instructions disagree",
            geometry_error: "distinct-literal triple writes disagree",
        },
    )?;
    replay_literal_output(
        profile,
        artifact,
        &bytes,
        (
            "distinct-literal triple load",
            "distinct-literal triple output disagrees",
        ),
    )
}

// Reopen the five-source-byte claim under the normative profile VM.
fn quint_grammar(decoded: &[u8], output: u8) -> Result<(), String> {
    let mut position = decoded.iter().take_while(|&&op| op == b'o').count();
    if position > 32 || decoded.get(position) != Some(&b'j') {
        return Err(String::from(
            "distinct-literal quint relocation grammar disagrees",
        ));
    }
    position = position
        .checked_add(1)
        .ok_or("literal grammar cursor overflow")?;
    let mut relocations = 1usize;
    for output_index in 0usize..5 {
        if output_index > 0 && decoded.get(position) == Some(&b'j') {
            relocations = relocations
                .checked_add(1)
                .ok_or("literal grammar cursor overflow")?;
            position = position
                .checked_add(1)
                .ok_or("literal grammar cursor overflow")?;
        }
        if !matches!(decoded.get(position), Some(b'p' | b'*'))
            || decoded.get(
                position
                    .checked_add(1)
                    .ok_or("literal grammar cursor overflow")?,
            ) != Some(&output)
        {
            return Err(String::from(
                "distinct-literal quint arithmetic grammar disagrees",
            ));
        }
        position = position
            .checked_add(2)
            .ok_or("literal grammar cursor overflow")?;
    }
    if relocations != 4
        || position
            .checked_add(1)
            .ok_or("literal grammar cursor overflow")?
            != decoded.len()
        || decoded.get(position) != Some(&b'v')
    {
        return Err(String::from(
            "distinct-literal quint effect grammar disagrees",
        ));
    }
    Ok(())
}

fn verify_distinct_literal_quint(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    bytes: [u8; 5],
) -> Result<(), String> {
    if !(bytes == *b"Q\"\x1b79" && artifact.steps == 23
        || bytes[0] == 0 && (2..=126).contains(&artifact.steps))
    {
        // Admit the additional bounded four-relocation geometry only after
        // independently decoding the published bytes. The bridge's search
        // choice is not evidence for the file publisher.
        if artifact.source.len() != artifact.steps
            || !(15..=126).contains(&artifact.steps)
        {
            return Err(String::from(
                "distinct-literal quint has no guest witness",
            ));
        }
        let decoded = decode_literal_source(
            &artifact.source,
            "distinct-literal quint decoder disagrees",
        )?;
        quint_grammar(&decoded, profile.output_instruction())?;
        admit_disjoint_literal_writes(
            profile,
            artifact,
            &decoded,
            LiteralWriteWitness {
                admission_label: "distinct-literal quint layout admission",
                count: 5,
                decode_error: "distinct-literal quint instructions disagree",
                geometry_error: "distinct-literal quint data writes disagree",
            },
        )?;
    }
    replay_literal_output(
        profile,
        artifact,
        &bytes,
        (
            "distinct-literal quint load",
            "distinct-literal quint output disagrees",
        ),
    )
}

// Reopen the six-source-byte claim under the normative profile VM.
fn verify_distinct_literal_six(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    bytes: [u8; 6],
) -> Result<(), String> {
    // The bridge admits a source-independent state-space proposal only
    // after re-encoding, proving disjoint guest writes and replaying the VM.
    // The publisher must not reintroduce a literal-byte whitelist: it
    // independently checks this exact six-effect byte claim below.
    if !(10..=126).contains(&artifact.steps) {
        return Err(String::from("distinct-literal six has no guest witness"));
    }
    for input in [Vec::new(), vec![255, 0, 128]] {
        let mut vm =
            ProfileMachine::from_source(profile, &artifact.source, input)
                .map_err(|error| {
                    format!("distinct-literal six load: {error:?}")
                })?;
        if !matches!(vm.run(artifact.steps),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == artifact.steps)
            || vm.input_consumed() != 0
            || vm.output() != bytes
        {
            return Err(String::from("distinct-literal six output disagrees"));
        }
    }
    Ok(())
}

// Reopen the seven-source-byte claim under the normative profile VM.
fn verify_distinct_literal_seven(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    bytes: [u8; 7],
) -> Result<(), String> {
    if bytes != *b"6>5\x02T\x1f\x18" || artifact.steps != 21 {
        return Err(String::from(
            "distinct-literal seven has no guest witness",
        ));
    }
    for input in [Vec::new(), vec![255, 0, 128]] {
        let mut vm =
            ProfileMachine::from_source(profile, &artifact.source, input)
                .map_err(|error| {
                    format!("distinct-literal seven load: {error:?}")
                })?;
        if !matches!(vm.run(artifact.steps),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == artifact.steps)
            || vm.input_consumed() != 0
            || vm.output() != bytes
        {
            return Err(String::from(
                "distinct-literal seven output disagrees",
            ));
        }
    }
    Ok(())
}

// Reopen the eight-source-byte claim under the normative profile VM.
fn verify_distinct_literal_eight(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    bytes: [u8; 8],
) -> Result<(), String> {
    if bytes != *b"S \x17<6\x01R\x06" || artifact.steps != 21 {
        return Err(String::from(
            "distinct-literal eight has no guest witness",
        ));
    }
    for input in [Vec::new(), vec![255, 0, 128]] {
        let mut vm =
            ProfileMachine::from_source(profile, &artifact.source, input)
                .map_err(|error| {
                    format!("distinct-literal eight load: {error:?}")
                })?;
        if !matches!(vm.run(artifact.steps),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == artifact.steps)
            || vm.input_consumed() != 0
            || vm.output() != bytes
        {
            return Err(String::from(
                "distinct-literal eight output disagrees",
            ));
        }
    }
    Ok(())
}

// Reopen the nine-source-byte claim under the normative profile VM.
fn verify_distinct_literal_nine(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    bytes: [u8; 9],
) -> Result<(), String> {
    if bytes != *b"T=\x8d\xd1\xc0\xb4\xbf\xd2\xa2" || artifact.steps != 21 {
        return Err(String::from("distinct-literal nine has no guest witness"));
    }
    for input in [Vec::new(), vec![255, 0, 128]] {
        let mut vm =
            ProfileMachine::from_source(profile, &artifact.source, input)
                .map_err(|error| {
                    format!("distinct-literal nine load: {error:?}")
                })?;
        if !matches!(vm.run(artifact.steps),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == artifact.steps)
            || vm.input_consumed() != 0
            || vm.output() != bytes
        {
            return Err(String::from("distinct-literal nine output disagrees"));
        }
    }
    Ok(())
}

// Reopen the ten-source-byte claim under the normative profile VM.
fn verify_distinct_literal_ten(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    bytes: [u8; 10],
) -> Result<(), String> {
    if bytes != *b"Q\"\xfd\xce\xa5\x98\xba\xb6\x87\xcb" || artifact.steps != 23
    {
        return Err(String::from("distinct-literal ten has no guest witness"));
    }
    for input in [Vec::new(), vec![255, 0, 128]] {
        let mut vm =
            ProfileMachine::from_source(profile, &artifact.source, input)
                .map_err(|error| {
                    format!("distinct-literal ten load: {error:?}")
                })?;
        if !matches!(vm.run(artifact.steps),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == artifact.steps)
            || vm.input_consumed() != 0
            || vm.output() != bytes
        {
            return Err(String::from("distinct-literal ten output disagrees"));
        }
    }
    Ok(())
}

// Reopen the eleven-source-byte claim under the normative profile VM.
fn verify_distinct_literal_eleven(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    bytes: [u8; 11],
) -> Result<(), String> {
    if bytes != *b"P\x1d\x1a6\x05\xb4\xba\xb3\x84\xcf\x9e"
        || artifact.steps != 24
    {
        return Err(String::from(
            "distinct-literal eleven has no guest witness",
        ));
    }
    for input in [Vec::new(), vec![255, 0, 128]] {
        let mut vm =
            ProfileMachine::from_source(profile, &artifact.source, input)
                .map_err(|error| {
                    format!("distinct-literal eleven load: {error:?}")
                })?;
        if !matches!(vm.run(artifact.steps),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == artifact.steps)
            || vm.input_consumed() != 0
            || vm.output() != bytes
        {
            return Err(String::from(
                "distinct-literal eleven output disagrees",
            ));
        }
    }
    Ok(())
}

// Independently re-decode the publisher's twelve-byte linear effect grammar.
// An output-correct guest may still execute a branch or input instruction.
fn decode_distinct_twelve_operations(
    profile: &'static ProfileDescriptor,
    source: &[u8],
) -> Result<Vec<LinearOpcode>, String> {
    let operations = source
        .iter()
        .enumerate()
        .map(|(position, &byte)| {
            let decoded = malbolge::decode_profile_instruction(
                u32::from(byte),
                u32::try_from(position).ok()?,
            )?;
            match decoded {
                b'o' => Some(LinearOpcode::NoOperation),
                b'j' => Some(LinearOpcode::RelocateDataPointer),
                b'p' => Some(LinearOpcode::CrazyData),
                b'*' => Some(LinearOpcode::RotateData),
                b'v' => Some(LinearOpcode::Halt),
                code if code == profile.output_instruction() => {
                    Some(LinearOpcode::OutputByte)
                },
                _ => None,
            }
        })
        .collect::<Option<Vec<_>>>()
        .ok_or("distinct-literal twelve decoder disagrees")?;
    if operations
        .iter()
        .filter(|&&operation| operation == LinearOpcode::OutputByte)
        .count()
        != 12
    {
        return Err(String::from(
            "distinct-literal twelve output opcode count disagrees",
        ));
    }
    Ok(operations)
}

fn verify_distinct_twelve_layout(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
) -> Result<(), String> {
    if artifact.source.len() != artifact.steps {
        return Err(String::from(
            "distinct-literal twelve execution geometry disagrees",
        ));
    }
    let operations =
        decode_distinct_twelve_operations(profile, &artifact.source)?;
    let layout = admit_linear_layout(
        profile,
        &operations,
        &artifact.source,
        LinearProfileIdentity {
            fingerprint: profile.fingerprint(),
            id: profile.id(),
        },
    )
    .map_err(|error| {
        format!("distinct-literal twelve layout admission: {error:?}")
    })?;
    let expected_writes = operations
        .iter()
        .filter(|&&operation| {
            matches!(
                operation,
                LinearOpcode::CrazyData | LinearOpcode::RotateData
            )
        })
        .count();
    let writes: Vec<_> = layout
        .data_write_positions()
        .iter()
        .flatten()
        .copied()
        .collect();
    let source_limit = u32::try_from(artifact.source.len())
        .map_err(|error| format!("twelve source geometry: {error:?}"))?;
    if writes.len() != expected_writes
        || writes.iter().copied().collect::<BTreeSet<_>>().len() != writes.len()
        || writes.iter().any(|&address| address < source_limit)
        || layout.executed_code_positions().len() != artifact.steps
    {
        return Err(String::from(
            "distinct-literal twelve data writes disagree",
        ));
    }
    Ok(())
}

// Reopen the twelve-source-byte claim under the normative profile VM.
fn verify_distinct_literal_twelve(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    bytes: [u8; 12],
) -> Result<(), String> {
    if !(26..=126).contains(&artifact.steps) {
        return Err(String::from(
            "distinct-literal twelve has no guest witness",
        ));
    }
    // Source-scratch writes are inside source but behind the running code.
    // The independent forward-jump proof owns their distinct safety rule.
    if artifact.source.len() != artifact.steps {
        return verify_source_scratch_literal_stream(profile, artifact, &bytes);
    }
    // Do not trust the bridge's proposal, nor only the real VM transcript.
    // Prove positional execution and source-disjoint writes first.
    verify_distinct_twelve_layout(profile, artifact)?;
    for input in [Vec::new(), vec![255, 0, 128]] {
        let mut vm =
            ProfileMachine::from_source(profile, &artifact.source, input)
                .map_err(|error| {
                    format!("distinct-literal twelve load: {error:?}")
                })?;
        if !matches!(vm.run(artifact.steps),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == artifact.steps)
            || vm.input_consumed() != 0
            || vm.output() != bytes
        {
            return Err(String::from(
                "distinct-literal twelve output disagrees",
            ));
        }
    }
    Ok(())
}

fn verify_distinct_literal_thirteen(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    bytes: [u8; 13],
) -> Result<(), String> {
    if bytes != *b"BC0\x16T\x09\xbf\xc6\xc8\x87\xe3\xab\xa4"
        || artifact.steps != 29
    {
        return Err(String::from(
            "distinct-literal thirteen has no guest witness",
        ));
    }
    for input in [Vec::new(), vec![255, 0, 128]] {
        let mut vm =
            ProfileMachine::from_source(profile, &artifact.source, input)
                .map_err(|error| {
                    format!("distinct-literal thirteen load: {error:?}")
                })?;
        if !matches!(vm.run(artifact.steps),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == artifact.steps)
            || vm.input_consumed() != 0
            || vm.output() != bytes
        {
            return Err(String::from(
                "distinct-literal thirteen output disagrees",
            ));
        }
    }
    Ok(())
}

fn verify_distinct_literal_fourteen(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    bytes: [u8; 14],
) -> Result<(), String> {
    if bytes != *b"YE,HS\x17LO=@[1\x194" || artifact.steps != 31 {
        return Err(String::from(
            "distinct-literal fourteen has no guest witness",
        ));
    }
    for input in [Vec::new(), vec![255, 0, 128]] {
        let mut vm =
            ProfileMachine::from_source(profile, &artifact.source, input)
                .map_err(|error| {
                    format!("distinct-literal fourteen load: {error:?}")
                })?;
        if !matches!(vm.run(artifact.steps),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == artifact.steps)
            || vm.input_consumed() != 0
            || vm.output() != bytes
        {
            return Err(String::from(
                "distinct-literal fourteen output disagrees",
            ));
        }
    }
    Ok(())
}

fn verify_distinct_literal_fifteen(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    bytes: [u8; 15],
) -> Result<(), String> {
    if bytes != *b"Q.\x198>\x89\xd2\xad\xa3\xb7\xc8\x88\x08\xd5\xc6"
        || artifact.steps != 33
    {
        return Err(String::from(
            "distinct-literal fifteen has no guest witness",
        ));
    }
    for input in [Vec::new(), vec![255, 0, 128]] {
        let mut vm =
            ProfileMachine::from_source(profile, &artifact.source, input)
                .map_err(|error| {
                    format!("distinct-literal fifteen load: {error:?}")
                })?;
        if !matches!(vm.run(artifact.steps),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == artifact.steps)
            || vm.input_consumed() != 0
            || vm.output() != bytes
        {
            return Err(String::from(
                "distinct-literal fifteen output disagrees",
            ));
        }
    }
    Ok(())
}

fn verify_distinct_literal_sixteen(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    bytes: [u8; 16],
) -> Result<(), String> {
    if bytes != *b"?I6\x13Z\x0a\xba\xb3\xc3\x86\xcc\xaa\x01\x07\xd5\xc5"
        || artifact.steps != 35
    {
        return Err(String::from(
            "distinct-literal sixteen has no guest witness",
        ));
    }
    for input in [Vec::new(), vec![255, 0, 128]] {
        let mut vm =
            ProfileMachine::from_source(profile, &artifact.source, input)
                .map_err(|error| {
                    format!("distinct-literal sixteen load: {error:?}")
                })?;
        if !matches!(vm.run(artifact.steps),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == artifact.steps)
            || vm.input_consumed() != 0
            || vm.output() != bytes
        {
            return Err(String::from(
                "distinct-literal sixteen output disagrees",
            ));
        }
    }
    Ok(())
}

fn verify_distinct_literal_seventeen(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    bytes: [u8; 17],
) -> Result<(), String> {
    if bytes != *b"Y?,HP\x1b\x182\x15MK;B\x0fD0\x17" || artifact.steps != 37 {
        return Err(String::from(
            "distinct-literal seventeen has no guest witness",
        ));
    }
    for input in [Vec::new(), vec![255, 0, 128]] {
        let mut vm =
            ProfileMachine::from_source(profile, &artifact.source, input)
                .map_err(|error| {
                    format!("distinct-literal seventeen load: {error:?}")
                })?;
        if !matches!(vm.run(artifact.steps),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == artifact.steps)
            || vm.input_consumed() != 0
            || vm.output() != bytes
        {
            return Err(String::from(
                "distinct-literal seventeen output disagrees",
            ));
        }
    }
    Ok(())
}

fn verify_distinct_literal_eighteen(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    bytes: [u8; 18],
) -> Result<(), String> {
    if bytes
        != [
            0x54, 0x22, 0x19, 0x3e, 0x38, 0x03, 0x09, 0xdd, 0x87, 0xd1, 0xa5,
            0x99, 0xbf, 0x08, 0xc7, 0xc6, 0xc2, 0x91,
        ]
        || artifact.steps != 39
    {
        return Err(String::from(
            "distinct-literal eighteen has no guest witness",
        ));
    }
    for input in [Vec::new(), vec![255, 0, 128]] {
        let mut vm =
            ProfileMachine::from_source(profile, &artifact.source, input)
                .map_err(|error| {
                    format!("distinct-literal eighteen load: {error:?}")
                })?;
        if !matches!(vm.run(artifact.steps),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == artifact.steps)
            || vm.input_consumed() != 0
            || vm.output() != bytes
        {
            return Err(String::from(
                "distinct-literal eighteen output disagrees",
            ));
        }
    }
    Ok(())
}

fn verify_distinct_literal_nineteen(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    bytes: [u8; 19],
) -> Result<(), String> {
    if bytes != *b"S!\x1a<8\x03\x17U\x0eI+\x10F\x16@L:\x19X"
        || artifact.steps != 40
    {
        return Err(String::from(
            "distinct-literal nineteen has no guest witness",
        ));
    }
    for input in [Vec::new(), vec![255, 0, 128]] {
        let mut vm =
            ProfileMachine::from_source(profile, &artifact.source, input)
                .map_err(|error| {
                    format!("distinct-literal nineteen load: {error:?}")
                })?;
        if !matches!(vm.run(artifact.steps),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == artifact.steps)
            || vm.input_consumed() != 0
            || vm.output() != bytes
        {
            return Err(String::from(
                "distinct-literal nineteen output disagrees",
            ));
        }
    }
    Ok(())
}

fn verify_distinct_literal_twenty(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    bytes: [u8; 20],
) -> Result<(), String> {
    if bytes
        != [
            0x3e, 0x14, 0x35, 0x12, 0x3f, 0x0a, 0xa4, 0x9c, 0xad, 0xa3, 0x1a,
            0xa8, 0xa2, 0x95, 0xab, 0x9f, 0x98, 0x1d, 0xac, 0xae,
        ]
        || artifact.steps != 54
    {
        return Err(String::from(
            "distinct-literal twenty has no guest witness",
        ));
    }
    for input in [Vec::new(), vec![255, 0, 128]] {
        let mut vm =
            ProfileMachine::from_source(profile, &artifact.source, input)
                .map_err(|error| {
                    format!("distinct-literal twenty load: {error:?}")
                })?;
        if !matches!(vm.run(artifact.steps),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == artifact.steps)
            || vm.input_consumed() != 0
            || vm.output() != bytes
        {
            return Err(String::from(
                "distinct-literal twenty output disagrees",
            ));
        }
    }
    Ok(())
}

fn verify_distinct_literal_twenty_one(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    bytes: [u8; 21],
) -> Result<(), String> {
    if bytes
        != [
            0x41, 0x0e, 0x3b, 0x0f, 0x3f, 0x0a, 0x40, 0x8e, 0x26, 0x92, 0x27,
            0x96, 0x22, 0x97, 0x8d, 0x15, 0x31, 0x18, 0x35, 0x1a, 0x2f,
        ]
        || artifact.steps != 60
    {
        return Err(String::from(
            "distinct-literal twenty-one has no guest witness",
        ));
    }
    for input in [Vec::new(), vec![255, 0, 128]] {
        let mut vm =
            ProfileMachine::from_source(profile, &artifact.source, input)
                .map_err(|error| {
                    format!("distinct-literal twenty-one load: {error:?}")
                })?;
        if !matches!(vm.run(artifact.steps),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == artifact.steps)
            || vm.input_consumed() != 0
            || vm.output() != bytes
        {
            return Err(String::from(
                "distinct-literal twenty-one output disagrees",
            ));
        }
    }
    Ok(())
}

fn verify_distinct_literal_twenty_two(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    bytes: [u8; 22],
) -> Result<(), String> {
    if bytes
        != [
            0x39, 0x16, 0x37, 0x05, 0x41, 0x0c, 0x30, 0x8e, 0x24, 0x9f, 0x1b,
            0xa0, 0x23, 0x97, 0x15, 0x28, 0x27, 0x29, 0x14, 0x32, 0x1e, 0x1f,
        ]
        || artifact.steps != 57
    {
        return Err(String::from(
            "distinct-literal twenty-two has no guest witness",
        ));
    }
    for input in [Vec::new(), vec![255, 0, 128]] {
        let mut vm =
            ProfileMachine::from_source(profile, &artifact.source, input)
                .map_err(|error| {
                    format!("distinct-literal twenty-two load: {error:?}")
                })?;
        if !matches!(vm.run(artifact.steps),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == artifact.steps)
            || vm.input_consumed() != 0
            || vm.output() != bytes
        {
            return Err(String::from(
                "distinct-literal twenty-two output disagrees",
            ));
        }
    }
    Ok(())
}

fn verify_distinct_literal_twenty_three(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    bytes: [u8; 23],
) -> Result<(), String> {
    if bytes
        != [
            0x42, 0x0e, 0x2f, 0x17, 0x39, 0x04, 0x8e, 0x24, 0x9f, 0x1b, 0xa0,
            0x23, 0x97, 0x15, 0x28, 0x27, 0x29, 0x14, 0x32, 0x1e, 0x8b, 0x26,
            0x92,
        ]
        || artifact.steps != 57
    {
        return Err(String::from(
            "distinct-literal twenty-three has no guest witness",
        ));
    }
    for input in [Vec::new(), vec![255, 0, 128]] {
        let mut vm =
            ProfileMachine::from_source(profile, &artifact.source, input)
                .map_err(|error| {
                    format!("distinct-literal twenty-three load: {error:?}")
                })?;
        if !matches!(vm.run(artifact.steps),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == artifact.steps)
            || vm.input_consumed() != 0
            || vm.output() != bytes
        {
            return Err(String::from(
                "distinct-literal twenty-three output disagrees",
            ));
        }
    }
    Ok(())
}

fn verify_distinct_literal_twenty_four(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    bytes: [u8; 24],
) -> Result<(), String> {
    if bytes
        != [
            0x3e, 0x0b, 0x2c, 0x12, 0x36, 0x01, 0x3d, 0x95, 0x0f, 0x9d, 0x17,
            0x8b, 0x21, 0x93, 0x92, 0x20, 0x94, 0x0e, 0x9b, 0x18, 0x8a, 0x1c,
            0x2f, 0x23,
        ]
        || artifact.steps != 72
    {
        return Err(String::from(
            "distinct-literal twenty-four has no guest witness",
        ));
    }
    for input in [Vec::new(), vec![255, 0, 128]] {
        let mut vm =
            ProfileMachine::from_source(profile, &artifact.source, input)
                .map_err(|error| {
                    format!("distinct-literal twenty-four load: {error:?}")
                })?;
        if !matches!(vm.run(artifact.steps),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == artifact.steps)
            || vm.input_consumed() != 0
            || vm.output() != bytes
        {
            return Err(String::from(
                "distinct-literal twenty-four output disagrees",
            ));
        }
    }
    Ok(())
}

fn verify_distinct_literal_twenty_five(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    bytes: [u8; 25],
) -> Result<(), String> {
    if bytes
        != [
            0x51, 0x3e, 0x35, 0x38, 0x54, 0x1f, 0x4e, 0x33, 0x3d, 0x39, 0x05,
            0x53, 0x23, 0x1b, 0xb5, 0x2c, 0xcb, 0x12, 0xc6, 0x2e, 0xaf, 0xb4,
            0xf8, 0xca, 0x0e,
        ]
        || artifact.steps != 105
    {
        return Err(String::from(
            "distinct-literal twenty-five has no guest witness",
        ));
    }
    for input in [Vec::new(), vec![255, 0, 128]] {
        let mut vm =
            ProfileMachine::from_source(profile, &artifact.source, input)
                .map_err(|error| {
                    format!("distinct-literal twenty-five load: {error:?}")
                })?;
        if !matches!(vm.run(artifact.steps),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == artifact.steps)
            || vm.input_consumed() != 0
            || vm.output() != bytes
        {
            return Err(String::from(
                "distinct-literal twenty-five output disagrees",
            ));
        }
    }
    Ok(())
}

fn verify_distinct_literal_twenty_six(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    bytes: [u8; 26],
) -> Result<(), String> {
    if bytes
        != [
            0x51, 0x3e, 0x35, 0x38, 0x54, 0x1f, 0x4e, 0x33, 0x3d, 0x39, 0x05,
            0x53, 0x23, 0x1b, 0xb5, 0x2c, 0xcb, 0x12, 0xc6, 0x2e, 0xaf, 0xb4,
            0xf8, 0xca, 0x0e, 0x95,
        ]
        || artifact.steps != 105
    {
        return Err(String::from(
            "distinct-literal twenty-six has no guest witness",
        ));
    }
    for input in [Vec::new(), vec![255, 0, 128]] {
        let mut vm =
            ProfileMachine::from_source(profile, &artifact.source, input)
                .map_err(|error| {
                    format!("distinct-literal twenty-six load: {error:?}")
                })?;
        if !matches!(vm.run(artifact.steps),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == artifact.steps)
            || vm.input_consumed() != 0
            || vm.output() != bytes
        {
            return Err(String::from(
                "distinct-literal twenty-six output disagrees",
            ));
        }
    }
    Ok(())
}

fn verify_distinct_literal_twenty_seven(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    bytes: [u8; 27],
) -> Result<(), String> {
    if bytes
        != [
            0x51, 0x3e, 0x35, 0x38, 0x54, 0x1f, 0x4e, 0x33, 0x3d, 0x39, 0x05,
            0x53, 0x23, 0x1b, 0xb5, 0x2c, 0xcb, 0x12, 0xc6, 0x2e, 0xaf, 0xb4,
            0xf8, 0xca, 0x0e, 0x95, 0x2d,
        ]
        || artifact.steps != 105
    {
        return Err(String::from(
            "distinct-literal twenty-seven has no guest witness",
        ));
    }
    for input in [Vec::new(), vec![255, 0, 128]] {
        let mut vm =
            ProfileMachine::from_source(profile, &artifact.source, input)
                .map_err(|error| {
                    format!("distinct-literal twenty-seven load: {error:?}")
                })?;
        if !matches!(vm.run(artifact.steps),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == artifact.steps)
            || vm.input_consumed() != 0
            || vm.output() != bytes
        {
            return Err(String::from(
                "distinct-literal twenty-seven output disagrees",
            ));
        }
    }
    Ok(())
}

fn verify_distinct_literal_twenty_eight(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    bytes: [u8; 28],
) -> Result<(), String> {
    if bytes
        != [
            0x51, 0x3e, 0x35, 0x38, 0x54, 0x1f, 0x4e, 0x33, 0x3d, 0x39, 0x05,
            0x53, 0x23, 0x1b, 0xb5, 0x2c, 0xcb, 0x12, 0xc6, 0x2e, 0xaf, 0xb4,
            0xf8, 0xca, 0x0e, 0x95, 0x2d, 0xab,
        ]
        || artifact.steps != 105
    {
        return Err(String::from(
            "distinct-literal twenty-eight has no guest witness",
        ));
    }
    for input in [Vec::new(), vec![255, 0, 128]] {
        let mut vm =
            ProfileMachine::from_source(profile, &artifact.source, input)
                .map_err(|error| {
                    format!("distinct-literal twenty-eight load: {error:?}")
                })?;
        if !matches!(vm.run(artifact.steps),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == artifact.steps)
            || vm.input_consumed() != 0
            || vm.output() != bytes
        {
            return Err(String::from(
                "distinct-literal twenty-eight output disagrees",
            ));
        }
    }
    Ok(())
}

fn verify_distinct_literal_twenty_nine(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    bytes: [u8; 29],
) -> Result<(), String> {
    if bytes
        != [
            0x87, 0xb7, 0xbc, 0xb1, 0x8a, 0xce, 0x9f, 0x9c, 0xb5, 0x2c, 0xcb,
            0x12, 0xc6, 0x2e, 0xaf, 0xb4, 0xf8, 0xca, 0x0e, 0x95, 0x2d, 0xab,
            0x33, 0x3d, 0x39, 0x05, 0x53, 0x23, 0x1b,
        ]
        || artifact.steps != 105
    {
        return Err(String::from(
            "distinct-literal twenty-nine has no guest witness",
        ));
    }
    for input in [Vec::new(), vec![255, 0, 128]] {
        let mut vm =
            ProfileMachine::from_source(profile, &artifact.source, input)
                .map_err(|error| {
                    format!("distinct-literal twenty-nine load: {error:?}")
                })?;
        if !matches!(vm.run(artifact.steps),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == artifact.steps)
            || vm.input_consumed() != 0
            || vm.output() != bytes
        {
            return Err(String::from(
                "distinct-literal twenty-nine output disagrees",
            ));
        }
    }
    Ok(())
}

fn verify_distinct_literal_thirty(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    bytes: [u8; 30],
) -> Result<(), String> {
    if bytes
        != [
            0x39, 0xa8, 0x07, 0xda, 0x99, 0xdd, 0xa3, 0xcf, 0xa7, 0xd9, 0x09,
            0xd4, 0xac, 0xe1, 0x9e, 0xe2, 0xab, 0x0b, 0xd6, 0x9c, 0xe3, 0xa0,
            0xd2, 0xad, 0x93, 0xe0, 0x9f, 0xe4, 0xaa, 0xd5,
        ]
        || artifact.steps != 97
    {
        return Err(String::from(
            "distinct-literal thirty has no guest witness",
        ));
    }
    for input in [Vec::new(), vec![255, 0, 128]] {
        let mut vm =
            ProfileMachine::from_source(profile, &artifact.source, input)
                .map_err(|error| {
                    format!("distinct-literal thirty load: {error:?}")
                })?;
        if !matches!(vm.run(artifact.steps),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == artifact.steps)
            || vm.input_consumed() != 0
            || vm.output() != bytes
        {
            return Err(String::from(
                "distinct-literal thirty output disagrees",
            ));
        }
    }
    Ok(())
}

fn verify_distinct_literal_thirty_one(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    bytes: [u8; 31],
) -> Result<(), String> {
    if bytes
        != [
            0x3f, 0x0b, 0x92, 0x21, 0x94, 0x0e, 0x9d, 0x1c, 0x34, 0x27, 0x2b,
            0x25, 0x35, 0x1d, 0x33, 0x11, 0xa8, 0xa2, 0x95, 0xab, 0x9f, 0x98,
            0x14, 0xac, 0xae, 0xa4, 0x9b, 0xa5, 0xad, 0xa3, 0x9c,
        ]
        || artifact.steps != 73
    {
        return Err(String::from(
            "distinct-literal thirty-one has no guest witness",
        ));
    }
    for input in [Vec::new(), vec![255, 0, 128]] {
        let mut vm =
            ProfileMachine::from_source(profile, &artifact.source, input)
                .map_err(|error| {
                    format!("distinct-literal thirty-one load: {error:?}")
                })?;
        if !matches!(vm.run(artifact.steps),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == artifact.steps)
            || vm.input_consumed() != 0
            || vm.output() != bytes
        {
            return Err(String::from(
                "distinct-literal thirty-one output disagrees",
            ));
        }
    }
    Ok(())
}

fn verify_distinct_literal_thirty_two(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    bytes: [u8; 32],
) -> Result<(), String> {
    if bytes
        != [
            0x41, 0x17, 0x32, 0x18, 0x50, 0x23, 0x5c, 0x27, 0x4b, 0x34, 0x4f,
            0x09, 0xd4, 0xac, 0xe1, 0x9e, 0xe2, 0xab, 0x0b, 0xd6, 0x9c, 0xe3,
            0xa0, 0xd2, 0xad, 0x93, 0xe0, 0x9f, 0xe4, 0xaa, 0xd5, 0xae,
        ]
        || artifact.steps != 97
    {
        return Err(String::from(
            "distinct-literal thirty-two has no guest witness",
        ));
    }
    for input in [Vec::new(), vec![255, 0, 128]] {
        let mut vm =
            ProfileMachine::from_source(profile, &artifact.source, input)
                .map_err(|error| {
                    format!("distinct-literal thirty-two load: {error:?}")
                })?;
        if !matches!(vm.run(artifact.steps),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == artifact.steps)
            || vm.input_consumed() != 0
            || vm.output() != bytes
        {
            return Err(String::from(
                "distinct-literal thirty-two output disagrees",
            ));
        }
    }
    Ok(())
}

fn verify_distinct_literal_thirty_three(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    bytes: [u8; 33],
) -> Result<(), String> {
    if bytes
        != [
            0x39, 0x19, 0x34, 0x08, 0x41, 0x0c, 0x5c, 0x32, 0x4d, 0x33, 0x5a,
            0x25, 0x5b, 0x09, 0xd4, 0xac, 0xe1, 0x9e, 0xe2, 0xab, 0x0b, 0xd6,
            0x9c, 0xe3, 0xa0, 0xd2, 0xad, 0x93, 0xe0, 0x9f, 0xe4, 0xaa, 0xd5,
        ]
        || artifact.steps != 97
    {
        return Err(String::from(
            "distinct-literal thirty-three has no guest witness",
        ));
    }
    for input in [Vec::new(), vec![255, 0, 128]] {
        let mut vm =
            ProfileMachine::from_source(profile, &artifact.source, input)
                .map_err(|error| {
                    format!("distinct-literal thirty-three load: {error:?}")
                })?;
        if !matches!(vm.run(artifact.steps),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == artifact.steps)
            || vm.input_consumed() != 0
            || vm.output() != bytes
        {
            return Err(String::from(
                "distinct-literal thirty-three output disagrees",
            ));
        }
    }
    Ok(())
}

fn verify_distinct_literal_thirty_four(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    bytes: [u8; 34],
) -> Result<(), String> {
    if bytes
        != [
            0x3f, 0x11, 0x2c, 0x14, 0x39, 0x04, 0xa8, 0x50, 0x36, 0x3d, 0x42,
            0x44, 0x2f, 0x0b, 0xd6, 0x9c, 0xe3, 0xa0, 0xd2, 0xad, 0x93, 0xe0,
            0x9f, 0xe4, 0xaa, 0xd5, 0xae, 0x09, 0xd4, 0xac, 0xe1, 0x9e, 0xe2,
            0xab,
        ]
        || artifact.steps != 97
    {
        return Err(String::from(
            "distinct-literal thirty-four has no guest witness",
        ));
    }
    for input in [Vec::new(), vec![255, 0, 128]] {
        let mut vm =
            ProfileMachine::from_source(profile, &artifact.source, input)
                .map_err(|error| {
                    format!("distinct-literal thirty-four load: {error:?}")
                })?;
        if !matches!(vm.run(artifact.steps),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == artifact.steps)
            || vm.input_consumed() != 0
            || vm.output() != bytes
        {
            return Err(String::from(
                "distinct-literal thirty-four output disagrees",
            ));
        }
    }
    Ok(())
}

fn verify_distinct_literal_thirty_five(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    bytes: [u8; 35],
) -> Result<(), String> {
    if bytes
        != [
            0x30, 0x0d, 0x3c, 0x11, 0x2c, 0x14, 0x39, 0xa6, 0x46, 0x42, 0x44,
            0x2f, 0x50, 0x36, 0x09, 0xd4, 0xac, 0xe1, 0x9e, 0xe2, 0xab, 0x0b,
            0xd6, 0x9c, 0xe3, 0xa0, 0xd2, 0xad, 0x93, 0xe0, 0x9f, 0xe4, 0xaa,
            0xd5, 0xae,
        ]
        || artifact.steps != 97
    {
        return Err(String::from(
            "distinct-literal thirty-five has no guest witness",
        ));
    }
    for input in [Vec::new(), vec![255, 0, 128]] {
        let mut vm =
            ProfileMachine::from_source(profile, &artifact.source, input)
                .map_err(|error| {
                    format!("distinct-literal thirty-five load: {error:?}")
                })?;
        if !matches!(vm.run(artifact.steps),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == artifact.steps)
            || vm.input_consumed() != 0
            || vm.output() != bytes
        {
            return Err(String::from(
                "distinct-literal thirty-five output disagrees",
            ));
        }
    }
    Ok(())
}

fn verify_distinct_literal_thirty_six(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    bytes: [u8; 36],
) -> Result<(), String> {
    if bytes
        != [
            0x39, 0xa8, 0x07, 0xbb, 0x02, 0xb6, 0x0c, 0xb1, 0x30, 0x0d, 0x4b,
            0x34, 0x4f, 0x23, 0x5c, 0x93, 0xe0, 0x9f, 0xe4, 0xaa, 0xd5, 0xae,
            0x09, 0xd4, 0xac, 0xe1, 0x9e, 0xe2, 0xab, 0x0b, 0xd6, 0x9c, 0xe3,
            0xa0, 0xd2, 0xad,
        ]
        || artifact.steps != 97
    {
        return Err(String::from(
            "distinct-literal thirty-six has no guest witness",
        ));
    }
    for input in [Vec::new(), vec![255, 0, 128]] {
        let mut vm =
            ProfileMachine::from_source(profile, &artifact.source, input)
                .map_err(|error| {
                    format!("distinct-literal thirty-six load: {error:?}")
                })?;
        if !matches!(vm.run(artifact.steps),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == artifact.steps)
            || vm.input_consumed() != 0
            || vm.output() != bytes
        {
            return Err(String::from(
                "distinct-literal thirty-six output disagrees",
            ));
        }
    }
    Ok(())
}

fn verify_distinct_literal_thirty_seven(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    bytes: [u8; 37],
) -> Result<(), String> {
    if bytes
        != [
            0x3f, 0x11, 0x2c, 0xa8, 0x07, 0xbb, 0x02, 0xb6, 0x0c, 0xb1, 0x30,
            0x0d, 0x4b, 0x34, 0x4f, 0x23, 0x5c, 0x93, 0xe0, 0x9f, 0xe4, 0xaa,
            0xd5, 0xae, 0x09, 0xd4, 0xac, 0xe1, 0x9e, 0xe2, 0xab, 0x0b, 0xd6,
            0x9c, 0xe3, 0xa0, 0xd2,
        ]
        || artifact.steps != 97
    {
        return Err(String::from(
            "distinct-literal thirty-seven has no guest witness",
        ));
    }
    for input in [Vec::new(), vec![255, 0, 128]] {
        let mut vm =
            ProfileMachine::from_source(profile, &artifact.source, input)
                .map_err(|error| {
                    format!("distinct-literal thirty-seven load: {error:?}")
                })?;
        if !matches!(vm.run(artifact.steps),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == artifact.steps)
            || vm.input_consumed() != 0
            || vm.output() != bytes
        {
            return Err(String::from(
                "distinct-literal thirty-seven output disagrees",
            ));
        }
    }
    Ok(())
}

fn verify_distinct_literal_thirty_eight(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    bytes: [u8; 38],
) -> Result<(), String> {
    if bytes
        != [
            0x41, 0x17, 0x32, 0x30, 0x0d, 0x3c, 0x11, 0x2c, 0x14, 0x39, 0xa6,
            0x46, 0x42, 0x44, 0x2f, 0x50, 0x36, 0x09, 0xd4, 0xac, 0xe1, 0x9e,
            0xe2, 0xab, 0x0b, 0xd6, 0x9c, 0xe3, 0xa0, 0xd2, 0xad, 0x93, 0xe0,
            0x9f, 0xe4, 0xaa, 0xd5, 0xae,
        ]
        || artifact.steps != 97
    {
        return Err(String::from(
            "distinct-literal thirty-eight has no guest witness",
        ));
    }
    for input in [Vec::new(), vec![255, 0, 128]] {
        let mut vm =
            ProfileMachine::from_source(profile, &artifact.source, input)
                .map_err(|error| {
                    format!("distinct-literal thirty-eight load: {error:?}")
                })?;
        if !matches!(vm.run(artifact.steps),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == artifact.steps)
            || vm.input_consumed() != 0
            || vm.output() != bytes
        {
            return Err(String::from(
                "distinct-literal thirty-eight output disagrees",
            ));
        }
    }
    Ok(())
}

fn verify_distinct_literal_thirty_nine(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    bytes: [u8; 39],
) -> Result<(), String> {
    if bytes
        != [
            0x5c, 0x32, 0x26, 0xa8, 0x07, 0xbb, 0x02, 0xb6, 0x0c, 0xb1, 0x30,
            0x0d, 0x3c, 0x11, 0x2c, 0x14, 0x39, 0xa6, 0x46, 0x42, 0x44, 0x2f,
            0x50, 0x36, 0x09, 0xd4, 0xac, 0xe1, 0x9e, 0xe2, 0xab, 0x0b, 0xd6,
            0x9c, 0xe3, 0xa0, 0xd2, 0xad, 0x93,
        ]
        || artifact.steps != 97
    {
        return Err(String::from(
            "distinct-literal thirty-nine has no guest witness",
        ));
    }
    for input in [Vec::new(), vec![255, 0, 128]] {
        let mut vm =
            ProfileMachine::from_source(profile, &artifact.source, input)
                .map_err(|error| {
                    format!("distinct-literal thirty-nine load: {error:?}")
                })?;
        if !matches!(vm.run(artifact.steps),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == artifact.steps)
            || vm.input_consumed() != 0
            || vm.output() != bytes
        {
            return Err(String::from(
                "distinct-literal thirty-nine output disagrees",
            ));
        }
    }
    Ok(())
}

fn verify_distinct_literal_forty(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    bytes: [u8; 40],
) -> Result<(), String> {
    if bytes
        != [
            0xa8, 0x07, 0xbb, 0x02, 0xb6, 0x0c, 0xb1, 0x30, 0x0d, 0x3c, 0x11,
            0x2c, 0x14, 0x39, 0xa6, 0x46, 0x42, 0x44, 0x2f, 0x50, 0x36, 0x09,
            0xd4, 0xac, 0xe1, 0x9e, 0xe2, 0xab, 0x0b, 0xd6, 0x9c, 0xe3, 0xa0,
            0xd2, 0xad, 0x93, 0xe0, 0x9f, 0xe4, 0xaa,
        ]
        || artifact.steps != 97
    {
        return Err(String::from(
            "distinct-literal forty has no guest witness",
        ));
    }
    for input in [Vec::new(), vec![255, 0, 128]] {
        let mut vm =
            ProfileMachine::from_source(profile, &artifact.source, input)
                .map_err(|error| {
                    format!("distinct-literal forty load: {error:?}")
                })?;
        if !matches!(vm.run(artifact.steps),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == artifact.steps)
            || vm.input_consumed() != 0
            || vm.output() != bytes
        {
            return Err(String::from(
                "distinct-literal forty output disagrees",
            ));
        }
    }
    Ok(())
}

fn verify_distinct_literal_forty_one(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    bytes: [u8; 41],
) -> Result<(), String> {
    if bytes
        != [
            0x5a, 0xa8, 0x07, 0xbb, 0x02, 0xb6, 0x0c, 0xb1, 0x30, 0x0d, 0x3c,
            0x11, 0x2c, 0x14, 0x39, 0xa6, 0x46, 0x42, 0x44, 0x2f, 0x50, 0x36,
            0x09, 0xd4, 0xac, 0xe1, 0x9e, 0xe2, 0xab, 0x0b, 0xd6, 0x9c, 0xe3,
            0xa0, 0xd2, 0xad, 0x93, 0xe0, 0x9f, 0xe4, 0xaa,
        ]
        || artifact.steps != 97
    {
        return Err(String::from(
            "distinct-literal forty-one has no guest witness",
        ));
    }
    for input in [Vec::new(), vec![255, 0, 128]] {
        let mut vm =
            ProfileMachine::from_source(profile, &artifact.source, input)
                .map_err(|error| {
                    format!("distinct-literal forty-one load: {error:?}")
                })?;
        if !matches!(vm.run(artifact.steps),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == artifact.steps)
            || vm.input_consumed() != 0
            || vm.output() != bytes
        {
            return Err(String::from(
                "distinct-literal forty-one output disagrees",
            ));
        }
    }
    Ok(())
}

fn verify_distinct_literal_forty_two(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    bytes: [u8; 42],
) -> Result<(), String> {
    if bytes
        != [
            0xa8, 0x07, 0xbb, 0x02, 0xb6, 0x0c, 0xb1, 0x30, 0x0d, 0x3c, 0x11,
            0x2c, 0x14, 0x39, 0xa6, 0x46, 0x42, 0x44, 0x2f, 0x50, 0x36, 0x09,
            0xd4, 0xac, 0xe1, 0x9e, 0xe2, 0xab, 0x0b, 0xd6, 0x9c, 0xe3, 0xa0,
            0xd2, 0xad, 0x93, 0xe0, 0x9f, 0xe4, 0xaa, 0xd5, 0xae,
        ]
        || artifact.steps != 97
    {
        return Err(String::from(
            "distinct-literal forty-two has no guest witness",
        ));
    }
    for input in [Vec::new(), vec![255, 0, 128]] {
        let mut vm =
            ProfileMachine::from_source(profile, &artifact.source, input)
                .map_err(|error| {
                    format!("distinct-literal forty-two load: {error:?}")
                })?;
        if !matches!(vm.run(artifact.steps),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == artifact.steps)
            || vm.input_consumed() != 0
            || vm.output() != bytes
        {
            return Err(String::from(
                "distinct-literal forty-two output disagrees",
            ));
        }
    }
    Ok(())
}

fn verify_distinct_literal_forty_three(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    bytes: [u8; 43],
) -> Result<(), String> {
    if bytes
        != [
            0x51, 0x2e, 0x4f, 0x1d, 0x1a, 0x2f, 0x1b, 0x1c, 0x24, 0x26, 0x11,
            0xa7, 0x05, 0xb8, 0xfc, 0xb6, 0x40, 0x2d, 0x49, 0x34, 0x38, 0x3e,
            0x92, 0xe4, 0xa4, 0xe2, 0xae, 0xda, 0xac, 0x08, 0xd5, 0xab, 0xdd,
            0xa2, 0xde, 0xaa, 0x0b, 0xd9, 0x9c, 0xe3, 0xa3, 0xd2, 0xad,
        ]
        || artifact.steps != 100
    {
        return Err(String::from(
            "distinct-literal forty-three has no guest witness",
        ));
    }
    for input in [Vec::new(), vec![255, 0, 128]] {
        let mut vm =
            ProfileMachine::from_source(profile, &artifact.source, input)
                .map_err(|error| {
                    format!("distinct-literal forty-three load: {error:?}")
                })?;
        if !matches!(vm.run(artifact.steps),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == artifact.steps)
            || vm.input_consumed() != 0
            || vm.output() != bytes
        {
            return Err(String::from(
                "distinct-literal forty-three output disagrees",
            ));
        }
    }
    Ok(())
}

fn verify_distinct_literal_forty_four(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    bytes: [u8; 44],
) -> Result<(), String> {
    if bytes
        != [
            0x5a, 0x26, 0x47, 0x0b, 0x3e, 0x09, 0x2d, 0x13, 0x34, 0xa5, 0x06,
            0xaf, 0xf3, 0xa8, 0x2f, 0x11, 0x41, 0x0f, 0x30, 0x19, 0x37, 0x08,
            0x4d, 0x32, 0x4e, 0x1f, 0x57, 0x29, 0x44, 0x0a, 0xd4, 0x99, 0xdd,
            0xa0, 0xcc, 0xaa, 0xd3, 0x07, 0xd5, 0x91, 0xde, 0xa1, 0xdc, 0xab,
        ]
        || artifact.steps != 103
    {
        return Err(String::from(
            "distinct-literal forty-four has no guest witness",
        ));
    }
    for input in [Vec::new(), vec![255, 0, 128]] {
        let mut vm =
            ProfileMachine::from_source(profile, &artifact.source, input)
                .map_err(|error| {
                    format!("distinct-literal forty-four load: {error:?}")
                })?;
        if !matches!(vm.run(artifact.steps),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == artifact.steps)
            || vm.input_consumed() != 0
            || vm.output() != bytes
        {
            return Err(String::from(
                "distinct-literal forty-four output disagrees",
            ));
        }
    }
    Ok(())
}
fn verify_distinct_literal_forty_five(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    bytes: [u8; 45],
) -> Result<(), String> {
    if bytes
        != [
            0x51, 0x3e, 0x35, 0x38, 0x54, 0x1f, 0x4e, 0x87, 0xd1, 0xa5, 0x99,
            0x09, 0x08, 0xc7, 0xc6, 0xc2, 0x91, 0xe1, 0xa7, 0xac, 0x98, 0xdb,
            0x9b, 0xa0, 0xb7, 0xbf, 0x7c, 0xb5, 0x2c, 0xcb, 0x12, 0xb4, 0xf8,
            0xca, 0x0e, 0x95, 0x2d, 0xab, 0x33, 0x3d, 0x39, 0x05, 0x53, 0x23,
            0x1b,
        ]
        || artifact.steps != 105
    {
        return Err(String::from(
            "distinct-literal forty-five has no guest witness",
        ));
    }
    for input in [Vec::new(), vec![255, 0, 128]] {
        let mut vm =
            ProfileMachine::from_source(profile, &artifact.source, input)
                .map_err(|error| {
                    format!("distinct-literal forty-five load: {error:?}")
                })?;
        if !matches!(vm.run(artifact.steps),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == artifact.steps)
            || vm.input_consumed() != 0
            || vm.output() != bytes
        {
            return Err(String::from(
                "distinct-literal forty-five output disagrees",
            ));
        }
    }
    Ok(())
}

fn verify_distinct_literal_forty_six(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    bytes: [u8; 46],
) -> Result<(), String> {
    if bytes
        != [
            84, 34, 79, 35, 83, 30, 9, 8, 226, 171, 221, 126, 192, 125, 186,
            129, 188, 123, 42, 16, 48, 14, 47, 17, 45, 163, 255, 167, 0, 162,
            1, 166, 252, 207, 165, 206, 159, 210, 161, 204, 144, 227, 174, 225,
            173, 228,
        ]
        || artifact.steps != 106
    {
        return Err(String::from(
            "distinct-literal forty-six has no guest witness",
        ));
    }
    for input in [Vec::new(), vec![255, 0, 128]] {
        let mut vm =
            ProfileMachine::from_source(profile, &artifact.source, input)
                .map_err(|error| {
                    format!("distinct-literal forty-six load: {error:?}")
                })?;
        if !matches!(vm.run(artifact.steps),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == artifact.steps)
            || vm.input_consumed() != 0
            || vm.output() != bytes
        {
            return Err(String::from(
                "distinct-literal forty-six output disagrees",
            ));
        }
    }
    Ok(())
}

fn verify_distinct_literal_forty_seven(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    bytes: [u8; 47],
) -> Result<(), String> {
    if bytes
        != [
            5, 252, 205, 167, 216, 194, 187, 195, 215, 64, 65, 89, 36, 90, 28,
            27, 46, 79, 47, 26, 72, 185, 253, 211, 23, 157, 51, 183, 176, 59,
            175, 55, 81, 29, 80, 56, 54, 74, 53, 20, 44, 63, 45, 10, 70, 38,
            17,
        ]
        || artifact.steps != 118
    {
        return Err(String::from(
            "distinct-literal forty-seven has no guest witness",
        ));
    }
    for input in [Vec::new(), vec![255, 0, 128]] {
        let mut vm =
            ProfileMachine::from_source(profile, &artifact.source, input)
                .map_err(|error| {
                    format!("distinct-literal forty-seven load: {error:?}")
                })?;
        if !matches!(vm.run(artifact.steps),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == artifact.steps)
            || vm.input_consumed() != 0
            || vm.output() != bytes
        {
            return Err(String::from(
                "distinct-literal forty-seven output disagrees",
            ));
        }
    }
    Ok(())
}

fn verify_distinct_literal_forty_eight(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    bytes: [u8; 48],
) -> Result<(), String> {
    if bytes
        != [
            81, 55, 52, 56, 251, 206, 159, 152, 184, 180, 131, 205, 4, 202, 28,
            27, 46, 79, 139, 207, 167, 162, 149, 214, 150, 161, 175, 197, 186,
            224, 157, 225, 185, 65, 71, 92, 42, 68, 41, 14, 50, 78, 49, 24, 31,
            76, 32, 23,
        ]
        || artifact.steps != 121
    {
        return Err(String::from(
            "distinct-literal forty-eight has no guest witness",
        ));
    }
    for input in [Vec::new(), vec![255, 0, 128]] {
        let mut vm =
            ProfileMachine::from_source(profile, &artifact.source, input)
                .map_err(|error| {
                    format!("distinct-literal forty-eight load: {error:?}")
                })?;
        if !matches!(vm.run(artifact.steps),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == artifact.steps)
            || vm.input_consumed() != 0
            || vm.output() != bytes
        {
            return Err(String::from(
                "distinct-literal forty-eight output disagrees",
            ));
        }
    }
    Ok(())
}

// Independently decode the complete staged guest without trusting the
// four-byte proposer. Arbitrary bounded interleavings of disjoint arithmetic
// writes and outputs replace the earlier exact write/output-pair grammar.
fn validate_quad_geometry(
    profile: &ProfileDescriptor,
    decoded: &[u8],
    prefix: usize,
) -> Result<(), String> {
    let terminal = decoded.get(decoded.len().saturating_sub(2)).copied();
    if prefix > 30
        || decoded.len() > 94
        || !decoded.get(..prefix).is_some_and(|prefix_bytes| {
            prefix_bytes
                .iter()
                .all(|&op| op == b'o' || op == profile.output_instruction())
        })
        || decoded.last() != Some(&b'v')
        || !terminal.is_some_and(|op| {
            matches!(op, b'o' | b'p' | b'*')
                || op == profile.output_instruction()
        })
    {
        return Err(String::from("distinct-literal quad geometry disagrees"));
    }
    Ok(())
}

fn decode_distinct_quad_operations(
    profile: &ProfileDescriptor,
    source: &[u8],
) -> Result<Vec<LinearOpcode>, String> {
    let decoded = decode_literal_source(
        source,
        "distinct-literal quad decode disagrees",
    )?;
    let prefix = decoded
        .iter()
        .position(|&op| op == b'j')
        .ok_or("distinct-literal quad has no relocation")?;
    // Before j, the accumulator is zero. Early output instructions are
    // real observable effects; all other prefix cells must be inert.
    // After j, independently admitted writes are disjoint from the source.
    validate_quad_geometry(profile, &decoded, prefix)?;
    let mut writes = 0usize;
    let mut outputs = 0usize;
    let mut operations = Vec::with_capacity(decoded.len());
    for (index, &op) in decoded.iter().enumerate() {
        let operation = match op {
            b'o' => LinearOpcode::NoOperation,
            b'j' if index == prefix => LinearOpcode::RelocateDataPointer,
            b'p' => {
                writes =
                    writes.checked_add(1).ok_or("quad write count overflow")?;
                LinearOpcode::CrazyData
            },
            b'*' => {
                writes =
                    writes.checked_add(1).ok_or("quad write count overflow")?;
                LinearOpcode::RotateData
            },
            b'v' if index.checked_add(1) == Some(decoded.len()) => {
                LinearOpcode::Halt
            },
            code if code == profile.output_instruction() => {
                outputs = outputs
                    .checked_add(1)
                    .ok_or("quad output count overflow")?;
                LinearOpcode::OutputByte
            },
            _ => {
                return Err(String::from(
                    "distinct-literal quad instruction disagrees",
                ));
            },
        };
        operations.push(operation);
    }
    if outputs != 4 || !(1..=32).contains(&writes) {
        return Err(String::from("distinct-literal quad effect disagrees"));
    }
    Ok(operations)
}

fn verify_distinct_literal_quad(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    bytes: [u8; 4],
) -> Result<(), String> {
    if artifact.source.len() != artifact.steps {
        return verify_source_scratch_literal_stream(profile, artifact, &bytes);
    }
    let operations =
        decode_distinct_quad_operations(profile, &artifact.source)?;
    let layout = admit_linear_layout(
        profile,
        &operations,
        &artifact.source,
        LinearProfileIdentity {
            fingerprint: profile.fingerprint(),
            id: profile.id(),
        },
    )
    .map_err(|error| format!("distinct-literal quad admission: {error:?}"))?;
    let writes: Vec<_> = layout
        .data_write_positions()
        .iter()
        .flatten()
        .copied()
        .collect();
    let source_limit = u32::try_from(artifact.source.len())
        .map_err(|error| format!("quad source geometry: {error:?}"))?;
    if !(1..=32).contains(&writes.len())
        || writes.iter().copied().collect::<BTreeSet<_>>().len() != writes.len()
        || writes.iter().any(|&position| position < source_limit)
        || layout.executed_code_positions().len() != artifact.steps
    {
        return Err(String::from("distinct-literal quad writes disagree"));
    }
    for input in [Vec::new(), vec![255, 0, 128]] {
        let mut vm =
            ProfileMachine::from_source(profile, &artifact.source, input)
                .map_err(|error| {
                    format!("distinct-literal quad load: {error:?}")
                })?;
        if !matches!(vm.run(artifact.steps),
            Ok(RunOutcome::Terminated { steps, .. }) if steps == artifact.steps)
            || vm.input_consumed() != 0
            || vm.output() != bytes
        {
            return Err(String::from("distinct-literal quad output disagrees"));
        }
    }
    Ok(())
}

fn verify_initial_halt(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
) -> Result<(), String> {
    let mut vm = if matches!(
        artifact.effect_witness,
        Some(SourceEffectWitness::DiscardedGetchar { .. })
    ) {
        // A source-proven input/halt trace admits an exact narrower VM
        // geometry; the certified adaptive loader rejects unsafe widths.
        ProfileMachine::from_adaptive_source(
            profile,
            &artifact.source,
            Vec::new(),
        )
    } else {
        ProfileMachine::from_source(profile, &artifact.source, Vec::new())
    }
    .map_err(|error| format!("normative VM rejected source: {error:?}"))?;
    if !matches!(vm.run(artifact.steps), Ok(RunOutcome::Terminated {
        reason: Termination::HaltInstruction,
        steps: count,
    }) if count == artifact.steps)
    {
        return Err(String::from(
            "normative VM did not halt at the proven code step",
        ));
    }
    Ok(())
}

fn verify_bounded_static_literal_stream(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
    bytes: &[u8],
) -> Result<(), String> {
    if !(7..=11).contains(&bytes.len()) {
        return Err(String::from("unsupported bounded static stream width"));
    }
    if artifact.source.len() == artifact.steps {
        let legacy = LEGACY_LITERAL_MODES
            .iter()
            .find(|mode| mode.width == bytes.len())
            .ok_or("missing legacy literal verifier")?;
        return (legacy.verify)(profile, artifact, bytes);
    }
    // The proposal uses only an initial forward jump and fresh skipped
    // operands. Its body has at most target - 2 steps before the halt.
    let target =
        usize::from(*artifact.source.first().ok_or("empty scratch guest")?)
            .checked_add(1)
            .ok_or("scratch jump target overflow")?;
    let maximum_length = target
        .checked_mul(2)
        .and_then(|twice| twice.checked_sub(1))
        .ok_or("scratch geometry length overflow")?;
    if artifact.source.len() > maximum_length || artifact.steps > 126 {
        return Err(String::from(
            "bounded static stream exceeds scratch geometry",
        ));
    }
    verify_source_scratch_literal_stream(profile, artifact, bytes)
}

fn verify_artifact_effects(
    profile: &'static ProfileDescriptor,
    artifact: &VerifiedSource,
) -> Result<(), String> {
    verify_initial_halt(profile, artifact)?;
    match &artifact.effect_witness {
        Some(SourceEffectWitness::TwoReadEofBranch) => {
            verify_two_read_eof_branch(profile, artifact)?;
        },
        Some(SourceEffectWitness::SignedClusterEcho(effects)) => {
            verify_signed_cluster_echo(profile, artifact, effects)?;
        },
        Some(SourceEffectWitness::SignedDoubleEcho(effects)) => {
            verify_signed_double_echo(profile, artifact, *effects)?;
        },
        Some(SourceEffectWitness::SignedSavedEcho(effects)) => {
            verify_saved_signed_echo(profile, artifact, effects)?;
        },
        Some(SourceEffectWitness::SignedSecondEcho) => {
            verify_signed_second_echo(profile, artifact)?;
        },
        Some(SourceEffectWitness::SignedSingleEcho(effects)) => {
            verify_signed_single_echo(profile, artifact, *effects)?;
        },
        Some(SourceEffectWitness::SuccessfulByteTrace(effects)) => {
            verify_successful_byte_trace(profile, artifact, effects)?;
        },
        Some(SourceEffectWitness::DiscardedGetchar { reads }) => {
            verify_discarded_getchar(profile, artifact, *reads)?;
        },
        Some(SourceEffectWitness::DiscardedInputLiteral { byte, reads }) => {
            verify_discarded_input_literal(profile, artifact, *byte, *reads)?;
        },
        Some(SourceEffectWitness::EmptyVoid) => {
            verify_empty_void(profile, artifact)?;
        },
        Some(SourceEffectWitness::InitialZero { outputs }) => {
            verify_initial_zero_outputs(profile, artifact, *outputs)?;
        },
        Some(SourceEffectWitness::RotatedLiteral { byte, outputs }) => {
            verify_rotated_literal(profile, artifact, *byte, *outputs)?;
        },
        Some(SourceEffectWitness::ZeroThenLiteral { byte }) => {
            verify_zero_then_literal(profile, artifact, *byte)?;
        },
        Some(SourceEffectWitness::DistinctLiteralPair { first, second }) => {
            verify_distinct_literal_pair(profile, artifact, *first, *second)?;
        },
        Some(SourceEffectWitness::DistinctLiteralTriple { bytes }) => {
            verify_distinct_literal_triple(profile, artifact, *bytes)?;
        },
        Some(SourceEffectWitness::DistinctLiteralQuad { bytes }) => {
            verify_distinct_literal_quad(profile, artifact, *bytes)?;
        },
        Some(SourceEffectWitness::BoundedStaticLiteralStream { bytes }) => {
            verify_bounded_static_literal_stream(profile, artifact, bytes)?;
        },
        Some(SourceEffectWitness::LegacyLiteral { bytes, mode }) => {
            (mode.verify)(profile, artifact, bytes)?;
        },
        None => {},
    }
    Ok(())
}

fn execute(spec: &CommandSpec) -> Result<(), String> {
    let profile = target_profile(&spec.profile)
        .ok_or("unknown canonical target profile")?;
    let artifact = verified_source(&spec.source, profile)?;

    verify_artifact_effects(profile, &artifact)?;
    let publication = if spec.capsule {
        let bytes = build_capsule(profile, &artifact.source)
            .map_err(|error| format!("capsule build rejected: {error}"))?;
        let parsed = parse_capsule(&bytes)
            .map_err(|error| {
                format!("capsule independent parse rejected: {error}")
            })?
            .ok_or("capsule marker missing after framing")?;
        if parsed.profile() != profile || parsed.payload() != artifact.source {
            return Err(String::from(
                "capsule profile or source payload disagrees",
            ));
        }
        bytes
    } else {
        artifact.source
    };
    publish_new(&spec.output, &publication)?;
    let notice = format!(
        "emitted {} bytes for {} ({} VM steps)\n",
        publication.len(),
        profile.id(),
        artifact.steps,
    );
    drop(io::stderr().lock().write_all(notice.as_bytes()));
    Ok(())
}

/// Executes the closed validated layout CLI and returns a failure exit code
/// without publishing partial target artifacts.
#[must_use]
pub fn run() -> ExitCode {
    match parse_arguments(env::args_os().skip(1))
        .and_then(|spec| execute(&spec))
    {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let notice = format!("malbolge_layout: {error}\n");
            drop(io::stderr().lock().write_all(notice.as_bytes()));
            ExitCode::FAILURE
        },
    }
}

#[cfg(test)]
#[path = "../../../../tests/compiler/layout/canonical_wire_read.rs"]
mod canonical_wire_read_tests;

#[cfg(test)]
#[path = "../../../../tests/compiler/layout/staging_retry.rs"]
mod staging_retry_tests;

#[cfg(test)]
#[path = "../../../../tests/compiler/layout/twelve_stream_admission.rs"]
mod twelve_stream_admission_tests;
