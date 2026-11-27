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
//   - Finite, input-specific, actual VM proofs of revisited code cells.
// - Must-Not:
//   - Substitute host computation, or claim C-to-Malbolge/EOF-loop lowering.
// - Allows:
//   - Inputs: actual profile-specific guest source and independent path oracle.
//   - Outputs: exact guest control, self-encryption, output and refusal tests.
//   - Side effects: bounded normative VM execution only.
// - Split-When:
//   - A separately accepted nonlinear guest operation family needs own tests.
// - Merge-When:
//   - The final nonlinear backend proves equivalent complete VM execution.
// - Summary:
//   - Tests bounded backward-jump, real input, and repeated code execution.
// - Description:
//   - Supplies exact code and D path oracles for both canonical VMs.
// - Usage:
//   - `cargo test --test bounded_revisit_layout`.
// - Defaults:
//   - Explicitly refuses unsupported or fabricated witnesses.
//

//! Input-specific, finite VM proofs of genuine revisiting guest source code.

#[path = "../src/compiler/malbolge-layout/composition/lib.rs"]
pub mod layout;

use std::fmt::{Arguments, Debug};

use layout::{
    BoundedRevisitDataWrite, BoundedRevisitError as Error,
    BoundedRevisitExpectation, BoundedRevisitIoEffect as IoEffect,
    BoundedRevisitIoEvent as IoEvent, BoundedRevisitLayout, LinearOpcode,
    LinearProfileIdentity, MAX_REVISIT_CASES, MAX_REVISIT_STEPS,
    admit_bounded_revisit_batch, admit_bounded_revisit_layout,
    encode_linear_layout,
};
use malbolge::{
    ProfileDescriptor, TraceInput, current_profile, decode_profile_instruction,
    historical_profile,
};

macro_rules! check_eq {
    ($actual:expr, $expected:expr $(,)?) => {
        check_equal(
            &$actual,
            &$expected,
            format_args!("{}", stringify!($actual)),
        )?
    };
}

type CheckResult = Result<(), String>;

fn check_equal<L, R>(
    actual: &L,
    expected: &R,
    context: Arguments<'_>,
) -> CheckResult
where
    L: Debug + PartialEq<R> + ?Sized,
    R: Debug + ?Sized,
{
    if actual == expected {
        Ok(())
    } else {
        Err(format!("{context}: expected {expected:?}, got {actual:?}"))
    }
}

fn at<T>(cells: &[T], position: usize) -> Result<T, String>
where
    T: Copy,
{
    cells
        .get(position)
        .copied()
        .ok_or_else(|| format!("missing cell at {position}"))
}

fn write<T>(cells: &mut [T], position: usize, value: T) -> CheckResult {
    *cells
        .get_mut(position)
        .ok_or_else(|| format!("missing cell at {position}"))? = value;
    Ok(())
}

const fn identity(
    profile: &'static ProfileDescriptor,
) -> LinearProfileIdentity<'static> {
    LinearProfileIdentity {
        fingerprint: profile.fingerprint(),
        id: profile.id(),
    }
}

// This is deliberately separate from the forward-only layout API. The first
// jump places D at 41; the following jump reads M[41]=76 to enter C=77. The
// real guest visits C=77..92 twice: the first pass reads and echoes one byte;
// the revisited input/output cells are XLAT2-encrypted into inert operations.
// The backedge at D=57 reads M[57]=76, and the second exit at D=73 reads
// M[73]=102 to reach the halt at C=103. None of these control decisions is
// supplied to the interpreter by a host callback.
fn bounded_revisit_echo_fixture(
    profile: &'static ProfileDescriptor,
) -> Result<Vec<u8>, String> {
    let mut source = (0..104)
        .map(|position| encoded_at(position, b'o'))
        .collect::<Result<Vec<_>, _>>()?;
    for (position, decoded) in [
        (0, b'j'),
        (1, b'i'),
        (77, profile.input_instruction()),
        (78, profile.output_instruction()),
        (92, b'i'),
        (103, b'v'),
    ] {
        write(&mut source, position, encoded_at(position, decoded)?)?;
    }
    // All three data bytes themselves decode as loader-admitted instructions
    // at the original source positions, despite being skipped during execution.
    write(&mut source, 41, 76)?;
    write(&mut source, 57, 76)?;
    write(&mut source, 73, 102)?;
    Ok(source)
}

fn encoded_at(position: usize, opcode: u8) -> Result<u8, String> {
    let address = u32::try_from(position).map_err(|error| error.to_string())?;
    (33u8..=126)
        .find(|cell| {
            decode_profile_instruction(u32::from(*cell), address)
                == Some(opcode)
        })
        .ok_or_else(|| format!("cannot encode opcode {opcode} at {position}"))
}

const fn eof_byte(profile: &ProfileDescriptor) -> u8 {
    let [low, _, _, _] = profile.eof_word().to_le_bytes();
    low
}

fn admit_case(
    profile: &'static ProfileDescriptor,
    source: &[u8],
    expected: BoundedRevisitExpectation<'_>,
) -> Result<BoundedRevisitLayout, String> {
    admit_bounded_revisit_layout(profile, source, identity(profile), expected)
        .map_err(|error| format!("bounded guest case {expected:?}: {error:?}"))
}

fn check_io_trace(
    admitted: &BoundedRevisitLayout,
    expected: BoundedRevisitExpectation<'_>,
) -> CheckResult {
    check_eq!(admitted.code_positions(), expected.code_positions);
    check_eq!(admitted.output(), expected.output);
    check_eq!(admitted.input_consumed(), expected.input_consumed);
    check_eq!(admitted.input_events(), expected.input_events);
    check_eq!(admitted.io_events(), expected.io_events);
    Ok(())
}

const fn echo_io(input: TraceInput, output: u8) -> [IoEvent; 2] {
    [
        IoEvent {
            effect: IoEffect::Input(input),
            step: 2,
        },
        IoEvent {
            effect: IoEffect::Output(output),
            step: 3,
        },
    ]
}

fn bounded_revisit_code_path() -> Vec<u32> {
    let mut path = vec![0, 1];
    path.extend(77..=92);
    path.extend(77..=92);
    path.push(103);
    path
}

#[test]
fn bounded_revisiting_guest_executes_real_input_output_and_xlat2()
-> Result<(), String> {
    for profile in [current_profile(), historical_profile()] {
        let source = bounded_revisit_echo_fixture(profile)?;
        let path = bounded_revisit_code_path();
        let writes = expected_revisited_data_write(profile)?;
        for (input, event, byte, consumed) in [
            (b"".as_slice(), TraceInput::EndOfInput, eof_byte(profile), 0),
            (&[0], TraceInput::Byte(0), 0, 1),
            (&[0x80], TraceInput::Byte(0x80), 0x80, 1),
            (&[0xff], TraceInput::Byte(0xff), 0xff, 1),
            (b"AB", TraceInput::Byte(b'A'), b'A', 1),
        ] {
            let expected = BoundedRevisitExpectation {
                code_positions: &path,
                data_writes: &writes,
                input,
                input_consumed: consumed,
                input_events: &[event],
                io_events: &echo_io(event, byte),
                output: &[byte],
            };
            let admitted = admit_case(profile, &source, expected)?;
            check_io_trace(&admitted, expected)?;
            check_eq!(admitted.source(), source);
            check_echo_positions(&admitted)?;
        }
    }
    Ok(())
}

fn check_echo_positions(admitted: &BoundedRevisitLayout) -> CheckResult {
    let mut data_path = vec![0, 41];
    data_path.extend(42..=57);
    data_path.extend(58..=73);
    data_path.push(74);
    check_eq!(admitted.data_positions(), data_path);
    check_eq!(admitted.code_positions().len(), 35);
    for (step, address) in [
        (0, Some(0)),
        (1, Some(76)),
        (17, Some(76)),
        (33, Some(102)),
        (34, None),
    ] {
        check_eq!(at(admitted.encrypted_positions(), step)?, address);
    }
    Ok(())
}

// Two original input instructions execute before the first output. Their
// encrypted second-pass forms are inert, so EOF can be observed after a
// successful first byte without a host-controlled exit or synthetic input.
#[test]
fn revisiting_guest_proves_successful_reads_followed_by_real_eof()
-> Result<(), String> {
    for profile in [current_profile(), historical_profile()] {
        let mut source = bounded_revisit_echo_fixture(profile)?;
        write(
            &mut source,
            78,
            encoded_at(78, profile.input_instruction())?,
        )?;
        write(
            &mut source,
            79,
            encoded_at(79, profile.output_instruction())?,
        )?;
        let path = bounded_revisit_code_path();
        let writes = expected_revisited_data_write(profile)?;
        let eof = eof_byte(profile);
        for (input, events, byte, consumed) in [
            (
                b"".as_slice(),
                [TraceInput::EndOfInput, TraceInput::EndOfInput],
                eof,
                0,
            ),
            (&[0], [TraceInput::Byte(0), TraceInput::EndOfInput], eof, 1),
            (
                &[0x80, 0xff],
                [TraceInput::Byte(0x80), TraceInput::Byte(0xff)],
                0xff,
                2,
            ),
            (
                b"ABC",
                [TraceInput::Byte(b'A'), TraceInput::Byte(b'B')],
                b'B',
                2,
            ),
        ] {
            let expected = BoundedRevisitExpectation {
                code_positions: &path,
                data_writes: &writes,
                input,
                input_consumed: consumed,
                input_events: &events,
                io_events: &two_read_io(events, byte),
                output: &[byte],
            };
            let admitted = admit_case(profile, &source, expected)?;
            check_io_trace(&admitted, expected)?;
        }
        reject_missing_eof(profile, source, &path, &writes)?;
    }
    Ok(())
}

const fn two_read_io(
    [first, second]: [TraceInput; 2],
    output: u8,
) -> [IoEvent; 3] {
    [
        IoEvent {
            effect: IoEffect::Input(first),
            step: 2,
        },
        IoEvent {
            effect: IoEffect::Input(second),
            step: 3,
        },
        IoEvent {
            effect: IoEffect::Output(output),
            step: 4,
        },
    ]
}

// Deleting the second EOF read preserves this exact input's path,
// output and successful byte count. The extra EOF event is the only
// independent witness that must refuse the altered guest source.
fn reject_missing_eof(
    profile: &'static ProfileDescriptor,
    mut source: Vec<u8>,
    path: &[u32],
    writes: &[BoundedRevisitDataWrite],
) -> CheckResult {
    write(&mut source, 78, encoded_at(78, b'o')?)?;
    let events = [TraceInput::EndOfInput, TraceInput::EndOfInput];
    let byte = eof_byte(profile);
    let expected = BoundedRevisitExpectation {
        code_positions: path,
        data_writes: writes,
        input: &[],
        input_consumed: 0,
        input_events: &events,
        io_events: &two_read_io(events, byte),
        output: &[byte],
    };
    check_eq!(
        admit_bounded_revisit_layout(
            profile,
            &source,
            identity(profile),
            expected
        ),
        Err(Error::InputEventsMismatch)
    );
    Ok(())
}

#[test]
fn bounded_revisiting_admission_rejects_forged_or_incomplete_evidence()
-> CheckResult {
    let profile = current_profile();
    let source = bounded_revisit_echo_fixture(profile)?;
    let path = bounded_revisit_code_path();
    let writes = expected_revisited_data_write(profile)?;
    let expected = BoundedRevisitExpectation {
        code_positions: &path,
        data_writes: &writes,
        input: &[0xe7],
        input_consumed: 1,
        input_events: &[TraceInput::Byte(0xe7)],
        io_events: &echo_io(TraceInput::Byte(0xe7), 0xe7),
        output: &[0xe7],
    };
    reject_forged_source(profile, &source, expected)?;
    reject_forged_effects(profile, &source, expected)?;
    reject_invalid_bounds(profile, &source, expected)
}

fn reject_forged_source(
    profile: &'static ProfileDescriptor,
    source: &[u8],
    expected: BoundedRevisitExpectation<'_>,
) -> CheckResult {
    let id = identity(profile);
    check_eq!(
        admit_bounded_revisit_layout(
            profile,
            source,
            LinearProfileIdentity {
                id: "malbolge-forged",
                ..id
            },
            expected
        ),
        Err(Error::ProfileMismatch)
    );
    let mut corrupted = source.to_vec();
    write(&mut corrupted, 2, b' ')?;
    check_eq!(
        admit_bounded_revisit_layout(profile, &corrupted, id, expected),
        Err(Error::InvalidSource)
    );
    let mut changed = source.to_vec();
    // A different loader-valid backedge operand changes the successor.
    write(&mut changed, 57, 77)?;
    check_eq!(
        admit_bounded_revisit_layout(profile, &changed, id, expected),
        Err(Error::PathMismatch)
    );
    let mut wrong_path = expected.code_positions.to_vec();
    write(&mut wrong_path, 18, 78)?;
    check_eq!(
        admit_bounded_revisit_layout(
            profile,
            source,
            id,
            BoundedRevisitExpectation {
                code_positions: &wrong_path,
                ..expected
            }
        ),
        Err(Error::PathMismatch)
    );
    let truncated = expected
        .code_positions
        .get(..34)
        .ok_or("missing truncated path")?;
    check_eq!(
        admit_bounded_revisit_layout(
            profile,
            source,
            id,
            BoundedRevisitExpectation {
                code_positions: truncated,
                ..expected
            }
        ),
        Err(Error::TerminationMismatch)
    );
    Ok(())
}

fn reject_forged_effects(
    profile: &'static ProfileDescriptor,
    source: &[u8],
    expected: BoundedRevisitExpectation<'_>,
) -> CheckResult {
    let admit = |witness| {
        admit_bounded_revisit_layout(
            profile,
            source,
            identity(profile),
            witness,
        )
    };
    for (witness, error) in [
        (
            BoundedRevisitExpectation { output: b"Q", ..expected },
            Error::OutputMismatch,
        ),
        (
            BoundedRevisitExpectation {
                input_consumed: 0,
                ..expected
            },
            Error::InputConsumptionMismatch,
        ),
        (
            BoundedRevisitExpectation {
                input_events: &[TraceInput::EndOfInput],
                ..expected
            },
            Error::InputEventsMismatch,
        ),
        (
            BoundedRevisitExpectation {
                input_events: &[],
                ..expected
            },
            Error::InputEventsMismatch,
        ),
    ] {
        check_eq!(admit(witness), Err(error));
    }
    reject_forged_order_and_data(profile, source, expected)
}

fn reject_forged_order_and_data(
    profile: &'static ProfileDescriptor,
    source: &[u8],
    expected: BoundedRevisitExpectation<'_>,
) -> CheckResult {
    let forged_order = [
        IoEvent {
            effect: IoEffect::Input(TraceInput::Byte(0xe7)),
            step: 2,
        },
        IoEvent {
            effect: IoEffect::Output(0xe7),
            step: 4,
        },
    ];
    let forged_data = [BoundedRevisitDataWrite {
        address: 43,
        after: 42,
        before: 119,
        step: 4,
    }];
    for (witness, error) in [
        (
            BoundedRevisitExpectation {
                io_events: &forged_order,
                ..expected
            },
            Error::IoEventsMismatch,
        ),
        (
            BoundedRevisitExpectation {
                data_writes: &forged_data,
                ..expected
            },
            Error::DataWritesMismatch,
        ),
    ] {
        check_eq!(
            admit_bounded_revisit_layout(
                profile,
                source,
                identity(profile),
                witness
            ),
            Err(error)
        );
    }
    Ok(())
}

fn reject_invalid_bounds(
    profile: &'static ProfileDescriptor,
    source: &[u8],
    expected: BoundedRevisitExpectation<'_>,
) -> CheckResult {
    let oversized_path = vec![0; MAX_REVISIT_STEPS + 1];
    let oversized_events = vec![TraceInput::EndOfInput; MAX_REVISIT_STEPS + 1];
    let oversized_input = vec![0; MAX_REVISIT_STEPS + 1];
    for witness in [
        BoundedRevisitExpectation {
            code_positions: &oversized_path,
            ..expected
        },
        BoundedRevisitExpectation {
            input_events: &oversized_events,
            ..expected
        },
        BoundedRevisitExpectation {
            input: &oversized_input,
            ..expected
        },
        BoundedRevisitExpectation {
            code_positions: &[],
            ..expected
        },
    ] {
        check_eq!(
            admit_bounded_revisit_layout(
                profile,
                source,
                identity(profile),
                witness
            ),
            Err(Error::InvalidExpectation)
        );
    }
    reject_forward(profile)
}

fn reject_forward(profile: &'static ProfileDescriptor) -> CheckResult {
    let forward = encode_linear_layout(profile, &[
        LinearOpcode::NoOperation,
        LinearOpcode::OutputByte,
        LinearOpcode::Halt,
    ])
    .map_err(|error| format!("forward witness: {error:?}"))?;
    let expected = BoundedRevisitExpectation {
        code_positions: &[0, 1, 2],
        data_writes: &[],
        input: &[],
        input_consumed: 0,
        input_events: &[],
        io_events: &[IoEvent {
            effect: IoEffect::Output(0),
            step: 1,
        }],
        output: &[0],
    };
    check_eq!(
        admit_bounded_revisit_layout(
            profile,
            forward.source(),
            identity(profile),
            expected
        ),
        Err(Error::NotRevisiting)
    );
    Ok(())
}

#[test]
fn bounded_expectation_rejects_duplicate_and_reversed_steps()
-> Result<(), String> {
    let profile = current_profile();
    let source = bounded_revisit_echo_fixture(profile)?;
    let path = bounded_revisit_code_path();
    let read = IoEvent {
        effect: IoEffect::Input(TraceInput::Byte(0xe7)),
        step: 2,
    };
    let output = IoEvent {
        effect: IoEffect::Output(0xe7),
        step: 3,
    };
    let writes = expected_revisited_data_write(profile)?;
    let id = identity(profile);
    let expected = BoundedRevisitExpectation {
        code_positions: &path,
        data_writes: &writes,
        input: &[0xe7],
        input_consumed: 1,
        input_events: &[TraceInput::Byte(0xe7)],
        io_events: &[read, output],
        output: &[0xe7],
    };
    let _admitted = admit_bounded_revisit_layout(
        profile, &source, id, expected,
    )
    .map_err(|error| {
        format!("strictly ordered oracle must be admitted: {error:?}")
    })?;
    reject_invalid_step_oracles(profile, &source, id, expected)
}

fn reject_invalid_step_oracles(
    profile: &'static ProfileDescriptor,
    source: &[u8],
    id: LinearProfileIdentity<'_>,
    expected: BoundedRevisitExpectation<'_>,
) -> Result<(), String> {
    let [read, output] = expected.io_events else {
        return Err("expected two I/O events".to_owned());
    };
    let [write] = expected.data_writes else {
        return Err("expected one write event".to_owned());
    };
    for events in [
        [*read, IoEvent {
            step: read.step,
            ..*output
        }],
        [*output, *read],
    ] {
        if admit_bounded_revisit_layout(
            profile,
            source,
            id,
            BoundedRevisitExpectation {
                io_events: &events,
                ..expected
            },
        ) != Err(Error::InvalidExpectation)
        {
            return Err(
                "duplicate or reversed I/O indices must fail before replay"
                    .to_owned(),
            );
        }
    }
    for stores in [[*write, *write], [*write, BoundedRevisitDataWrite {
        step: 24,
        ..*write
    }]] {
        if admit_bounded_revisit_layout(
            profile,
            source,
            id,
            BoundedRevisitExpectation {
                data_writes: &stores,
                ..expected
            },
        ) != Err(Error::InvalidExpectation)
        {
            return Err(
                "invalid data-write order must fail before replay".to_owned()
            );
        }
    }
    Ok(())
}

// This small scalar calculation is independent of the VM's generated ternary
// table. It justifies every byte and data write in the guest arithmetic test.
fn independent_crazy(
    mut data: u32,
    mut accumulator: u32,
    trits: u8,
) -> Result<u32, String> {
    let table = [[1u32, 0, 0], [1, 0, 2], [2, 2, 1]];
    let mut result = 0u32;
    let mut place = 1u32;
    for _ in 0..trits {
        let row = usize::try_from(data.checked_rem(3).ok_or("data trit")?)
            .map_err(|error| error.to_string())?;
        let column = usize::try_from(
            accumulator.checked_rem(3).ok_or("accumulator trit")?,
        )
        .map_err(|error| error.to_string())?;
        let digit = at(&at(&table, row)?, column)?;
        result = result
            .checked_add(digit.checked_mul(place).ok_or("trit weight")?)
            .ok_or("crazy result")?;
        data = data.checked_div(3).ok_or("data division")?;
        accumulator =
            accumulator.checked_div(3).ok_or("accumulator division")?;
        place = place.checked_mul(3).ok_or("next trit weight")?;
    }
    Ok(result)
}

fn independent_rotate(word: u32, modulus: u32) -> Result<u32, String> {
    let low = word.checked_rem(3).ok_or("rotation trit")?;
    let tail = word.checked_div(3).ok_or("rotation tail")?;
    let top = modulus.checked_div(3).ok_or("rotation weight")?;
    tail.checked_add(low.checked_mul(top).ok_or("rotation product")?)
        .ok_or_else(|| "rotation sum".to_owned())
}

fn expected_revisited_data_write(
    profile: &ProfileDescriptor,
) -> Result<[BoundedRevisitDataWrite; 1], String> {
    Ok([BoundedRevisitDataWrite {
        address: 65,
        after: independent_rotate(97, profile.word_modulus())?,
        before: 97,
        step: 25,
    }])
}

#[test]
fn revisiting_guest_mutates_real_data_using_live_input() -> CheckResult {
    for profile in [current_profile(), historical_profile()] {
        let mut source = bounded_revisit_echo_fixture(profile)?;
        write(&mut source, 78, encoded_at(78, b'p')?)?;
        write(
            &mut source,
            79,
            encoded_at(79, profile.output_instruction())?,
        )?;
        check_eq!(at(&source, 43)?, 119);
        check_eq!(at(&source, 65)?, 97);
        for input in [b"".as_slice(), &[0], &[0x80], &[0xff], b"AB"] {
            check_live_data_case(profile, &source, input)?;
        }
    }
    Ok(())
}

fn check_live_data_case(
    profile: &'static ProfileDescriptor,
    source: &[u8],
    input: &[u8],
) -> CheckResult {
    let input_event = input
        .first()
        .copied()
        .map_or(TraceInput::EndOfInput, TraceInput::Byte);
    let accumulator = input
        .first()
        .map_or_else(|| profile.eof_word(), |value| u32::from(*value));
    let first_word = independent_crazy(119, accumulator, profile.word_trits())?;
    let second_word = independent_rotate(97, profile.word_modulus())?;
    let output = u8::try_from(
        first_word
            .checked_rem(256)
            .ok_or("invalid byte remainder")?,
    )
    .map_err(|error| error.to_string())?;
    let data_writes = [
        BoundedRevisitDataWrite {
            address: 43,
            after: first_word,
            before: 119,
            step: 3,
        },
        BoundedRevisitDataWrite {
            address: 65,
            after: second_word,
            before: 97,
            step: 25,
        },
    ];
    let io_events = [
        IoEvent {
            effect: IoEffect::Input(input_event),
            step: 2,
        },
        IoEvent {
            effect: IoEffect::Output(output),
            step: 4,
        },
    ];
    let expected = BoundedRevisitExpectation {
        code_positions: &bounded_revisit_code_path(),
        data_writes: &data_writes,
        input,
        input_consumed: usize::from(!input.is_empty()),
        input_events: &[input_event],
        io_events: &io_events,
        output: &[output],
    };
    let admitted = admit_case(profile, source, expected)?;
    check_eq!(admitted.output(), [output]);
    check_eq!(admitted.io_events(), io_events);
    check_eq!(admitted.data_writes(), data_writes);
    Ok(())
}

#[test]
fn bounded_batch_rechecks_each_distinct_guest_input_without_inference()
-> CheckResult {
    for profile in [current_profile(), historical_profile()] {
        let source = bounded_revisit_echo_fixture(profile)?;
        let path = bounded_revisit_code_path();
        let writes = expected_revisited_data_write(profile)?;
        let expected = [
            BoundedRevisitExpectation {
                code_positions: &path,
                data_writes: &writes,
                input: &[],
                input_consumed: 0,
                input_events: &[TraceInput::EndOfInput],
                io_events: &echo_io(TraceInput::EndOfInput, eof_byte(profile)),
                output: &[eof_byte(profile)],
            },
            BoundedRevisitExpectation {
                code_positions: &path,
                data_writes: &writes,
                input: &[0xff],
                input_consumed: 1,
                input_events: &[TraceInput::Byte(0xff)],
                io_events: &echo_io(TraceInput::Byte(0xff), 0xff),
                output: &[0xff],
            },
            BoundedRevisitExpectation {
                code_positions: &path,
                data_writes: &writes,
                input: b"AB",
                input_consumed: 1,
                input_events: &[TraceInput::Byte(b'A')],
                io_events: &echo_io(TraceInput::Byte(b'A'), b'A'),
                output: b"A",
            },
        ];
        let admitted = admit_bounded_revisit_batch(
            profile,
            &source,
            identity(profile),
            &expected,
        )
        .map_err(|error| format!("multi-input guest: {error:?}"))?;
        check_eq!(admitted.len(), expected.len());
        for (trace, witness) in admitted.iter().zip(expected) {
            check_eq!(trace.output(), witness.output);
            check_eq!(trace.io_events(), witness.io_events);
            check_eq!(trace.data_writes(), writes);
        }
        reject_invalid_batches(profile, &source, expected)?;
    }
    Ok(())
}

fn reject_invalid_batches(
    profile: &'static ProfileDescriptor,
    source: &[u8],
    [first, second, _]: [BoundedRevisitExpectation<'_>; 3],
) -> CheckResult {
    let overlong = vec![first; MAX_REVISIT_CASES + 1];
    for batch in [[].as_slice(), &[first], &[first, second, first], &overlong] {
        check_eq!(
            admit_bounded_revisit_batch(
                profile,
                source,
                identity(profile),
                batch
            ),
            Err(Error::InvalidBatch)
        );
    }
    let invalid_case = BoundedRevisitExpectation { output: &[0], ..second };
    check_eq!(
        admit_bounded_revisit_batch(profile, source, identity(profile), &[
            first,
            invalid_case
        ]),
        Err(Error::OutputMismatch)
    );
    Ok(())
}
