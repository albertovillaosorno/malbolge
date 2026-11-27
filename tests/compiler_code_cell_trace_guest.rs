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
//   - Real idempotent code-cell store and prefetch XLAT2 journal evidence.
// - Must-Not:
//   - Substitute changed-cell deltas for physical instructions or C linkage.
// - Allows:
//   - Inputs: two source-loaded N15 guests, byte/EOF streams and VM traces.
//   - Outputs: exact live-cell journals and bounded negative outcomes.
//   - Side effects: bounded, isolated normative VM execution only.
// - Split-When:
//   - Complete physical target linker emits authentic chronological journals.
// - Merge-When:
//   - General source-locked verifier proves all C23 code/data effects.
// - Summary:
//   - Unchanged p/* writes still count as physical data operations.

//! Source-loaded trace proof of real code-cell effects without memory deltas.

#[path = "../src/compiler/malbolge-layout/composition/lib.rs"]
pub mod layout;

use layout::{
    CodeCellEvent, CodeCellScheduleError, SourceCodeCellTrace,
    SourceCodeCellTraceError, admit_code_cell_schedule,
    encode_code_cell_schedule, verify_source_code_cell_trace,
};
use malbolge::{
    ProfileMachine, ProfileMemoryRead, ProfileMemoryWrite, ProfileStepTrace,
    RunOutcome, current_profile, decode_profile_instruction,
    historical_profile,
};

const FIRST_DATA_SITE: u32 = 41;
const IDEMPOTENT_SITE: u32 = 57;
const IDEMPOTENT_WORD: u32 = 60;
const FIRST_ACCUMULATOR: u32 = 7_174_453;

fn encoded(site: u32, opcode: u8) -> Result<u8, String> {
    (33u8..=126u8)
        .find(|byte| {
            decode_profile_instruction(u32::from(*byte), site) == Some(opcode)
        })
        .ok_or_else(|| format!("unencodable C{site} opcode {opcode}"))
}

#[test]
#[expect(
    clippy::panic_in_result_fn,
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    reason = "independent five-step idempotent p source and VM read evidence"
)]
fn idempotent_code_cell_crazy_is_a_real_write_without_changed_delta()
-> Result<(), String> {
    let profile = current_profile();
    let mut source = (0..59u32)
        .map(|site| encoded(site, b'o'))
        .collect::<Result<Vec<_>, _>>()?;
    for (site, opcode) in
        [(0, b'j'), (1, b'p'), (2, b'j'), (3, b'p'), (4, b'v')]
    {
        *source.get_mut(site).ok_or("missing source instruction")? = encoded(
            u32::try_from(site).map_err(|error| error.to_string())?,
            opcode,
        )?;
    }
    // The first j reads its own C0 byte 40 and relocates D to M41.
    // The first p reads M41=40, producing A=all-one trits and D=M42.
    // The second j reads M42=56 and relocates D to M57.
    // The second p then writes crazy(M57=60, A=all-one trits) = 60.
    for (site, value) in [(41, 40), (42, 56), (57, 60)] {
        *source.get_mut(site).ok_or("missing source data cell")? = value;
    }
    let mut vm = ProfileMachine::from_source(profile, &source, Vec::new())
        .map_err(|error| error.to_string())?;
    let mut trace = Vec::new();
    let outcome = vm
        .run_traced(5, &mut |step| trace.push(*step))
        .map_err(|error| error.to_string())?;
    assert_eq!(outcome, RunOutcome::Terminated {
        reason: malbolge::Termination::HaltInstruction,
        steps: 5,
    });
    let first = trace.get(1).ok_or("missing first crazy write")?;
    assert_eq!(first.decoded, Some(b'p'));
    assert_eq!(first.before.registers.data_pointer, FIRST_DATA_SITE);
    assert_eq!(first.after.registers.accumulator, FIRST_ACCUMULATOR);
    let idempotent = trace.get(3).ok_or("missing second crazy write")?;
    assert_eq!(idempotent.decoded, Some(b'p'));
    assert_eq!(idempotent.before.registers.data_pointer, IDEMPOTENT_SITE);
    assert_eq!(
        idempotent.memory_reads.data,
        Some(ProfileMemoryRead {
            address: IDEMPOTENT_SITE,
            value: IDEMPOTENT_WORD,
        })
    );
    assert_eq!(idempotent.after.registers.accumulator, IDEMPOTENT_WORD);
    assert!(idempotent.memory_delta.data.is_none());
    assert_eq!(vm.memory_word(IDEMPOTENT_SITE), Ok(IDEMPOTENT_WORD));
    let admitted = verify_source_code_cell_trace(
        profile,
        &source,
        &[],
        5,
        IDEMPOTENT_SITE,
    )
    .map_err(|error| format!("idempotent code write: {error:?}"))?;
    assert_eq!(admitted.events, [CodeCellEvent::DataWrite {
        before: IDEMPOTENT_WORD,
        after: IDEMPOTENT_WORD,
    }]);
    assert_eq!(admitted.schedule.data_writes, 1);
    assert_eq!(admitted.schedule.fetches, 0);
    assert_eq!(admitted.final_word, IDEMPOTENT_WORD);
    assert_eq!(admitted.outcome, outcome);
    let mut disabled_store = source.clone();
    *disabled_store.get_mut(3).ok_or("missing writer")? = encoded(3, b'o')?;
    assert_eq!(
        verify_source_code_cell_trace(
            profile,
            &disabled_store,
            &[],
            5,
            IDEMPOTENT_SITE,
        ),
        Err(SourceCodeCellTraceError::MissingEffect),
        "no changed-value delta cannot substitute for a reached p",
    );
    Ok(())
}

#[test]
#[expect(
    clippy::panic_in_result_fn,
    reason = "source-loaded first-effect XLAT2 and bounded refusal checks"
)]
fn first_xlat2_and_missing_effect_are_distinct() -> Result<(), String> {
    let profile = current_profile();
    let first = encoded(0, b'i')?;
    let target = usize::from(first);
    let mut source = (0..=target + 1)
        .map(|site| {
            encoded(
                u32::try_from(site).map_err(|error| error.to_string())?,
                b'o',
            )
        })
        .collect::<Result<Vec<_>, _>>()?;
    *source.get_mut(0).ok_or("missing C0")? = first;
    *source.get_mut(target + 1).ok_or("missing halt")? = encoded(
        u32::try_from(target + 1).map_err(|error| error.to_string())?,
        b'v',
    )?;
    let site = u32::from(first);
    let admitted =
        verify_source_code_cell_trace(profile, &source, &[], 2, site)
            .map_err(|error| format!("first-effect XLAT2: {error:?}"))?;
    assert_eq!(admitted.events, [CodeCellEvent::JumpTargetEncryption]);
    assert_eq!(admitted.schedule.target_encryptions, 1);
    assert_eq!(admitted.schedule.fetches, 0);
    assert_eq!(
        verify_source_code_cell_trace(profile, &source, &[], 1, site),
        Ok(SourceCodeCellTrace {
            outcome: RunOutcome::BudgetExhausted { steps: 1 },
            ..admitted
        }),
    );
    // C1 is neither fetched nor overwritten in the two-step guest.
    let untouched = 1u32;
    assert_eq!(
        verify_source_code_cell_trace(profile, &source, &[], 1, untouched),
        Err(SourceCodeCellTraceError::MissingEffect),
    );
    assert_eq!(
        verify_source_code_cell_trace(profile, &source, &[], 0, site),
        Err(SourceCodeCellTraceError::InvalidBound),
    );
    assert_eq!(
        verify_source_code_cell_trace(profile, &source, &[], 513, site),
        Err(SourceCodeCellTraceError::InvalidBound),
    );
    Ok(())
}

/// A real source-loaded `i` skips the intentionally corrupted C41, then a
/// later `j` aligns C and D so p or * writes its *own* fetched instruction.
/// The VM must encrypt the resulting data word, not the original source byte.
fn source_with_self_alias(
    opcode: u8,
    entry: u32,
    self_site: u32,
    operand_site: u32,
) -> Result<Vec<u8>, String> {
    let stop = self_site.checked_add(2).ok_or("source exceeds u32")?;
    let previous = self_site.checked_sub(1).ok_or("missing predecessor")?;
    let next = self_site.checked_add(1).ok_or("missing successor")?;
    let entry_data = entry.checked_sub(1).ok_or("missing entry operand")?;
    let len = usize::try_from(stop).map_err(|error| error.to_string())?;
    let mut source = (0..u32::try_from(len)
        .map_err(|error| error.to_string())?)
        .map(|site| encoded(site, b'o'))
        .collect::<Result<Vec<_>, _>>()?;
    for (site, operation) in [
        (0, b'j'),
        (1, b'p'),
        (2, b'i'),
        (previous, b'j'),
        (self_site, opcode),
        (next, b'v'),
    ] {
        *source
            .get_mut(usize::try_from(site).map_err(|error| error.to_string())?)
            .ok_or("missing code site")? = encoded(site, operation)?;
    }
    for (site, value) in [(41, 40), (42, entry_data), (operand_site, previous)]
    {
        *source
            .get_mut(usize::try_from(site).map_err(|error| error.to_string())?)
            .ok_or("missing source operand")? =
            u8::try_from(value).map_err(|error| error.to_string())?;
    }
    Ok(source)
}

#[test]
#[expect(
    clippy::panic_in_result_fn,
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    reason = "real same-step guest self-alias and exact journal evidence"
)]
fn source_loaded_fetch_and_self_write_preserves_real_event_order()
-> Result<(), String> {
    // Both paths avoid fetching overwritten M41, then align D with C.
    // p uses the previous p's all-one-trit accumulator to write unchanged
    // M84=72; * rotates M122=105 into the graphical word 35.
    for profile in [current_profile(), historical_profile()] {
        for (opcode, entry, site, data_site, expected_written) in
            [(b'p', 76, 84, 50, 72), (b'*', 92, 122, 72, 35)]
        {
            let source =
                source_with_self_alias(opcode, entry, site, data_site)?;
            let initial_byte = *source
                .get(usize::try_from(site).map_err(|error| error.to_string())?)
                .ok_or("missing self-alias byte")?;
            let initial = u32::from(initial_byte);
            let mut vm =
                ProfileMachine::from_source(profile, &source, Vec::new())
                    .map_err(|error| {
                        format!("source opcode {opcode}: {error:?}")
                    })?;
            let mut steps = Vec::new();
            let count = usize::try_from(site - entry + 5)
                .map_err(|error| error.to_string())?;
            let outcome = vm
                .run_traced(count, &mut |step| steps.push(*step))
                .map_err(|error| {
                format!("step opcode {opcode}: {error:?}")
            })?;
            assert_eq!(outcome, RunOutcome::Terminated {
                reason: malbolge::Termination::HaltInstruction,
                steps: count,
            });
            let step = steps.get(count - 2).ok_or("missing alias step")?;
            assert_eq!(step.before.registers.code_pointer, site);
            assert_eq!(step.before.registers.data_pointer, site);
            assert_eq!(step.decoded, Some(opcode));
            assert_eq!(step.fetched_cell, Some(initial));
            assert_eq!(
                step.memory_reads.data,
                Some(ProfileMemoryRead {
                    address: site,
                    value: initial,
                })
            );
            assert_eq!(step.after.registers.accumulator, expected_written);
            assert_eq!(
                step.memory_delta.data, None,
                "self-alias data writes are folded into the net XLAT2 delta",
            );
            let encrypted = malbolge::encrypt_profile_cell(expected_written)
                .ok_or("expected graphical data-write result")?;
            assert_eq!(
                step.memory_delta.encryption,
                Some(ProfileMemoryWrite {
                    address: site,
                    before: initial,
                    after: encrypted,
                }),
            );
            assert_eq!(vm.memory_word(site), Ok(encrypted));
            let admitted = verify_source_code_cell_trace(
                profile,
                &source,
                &[],
                count,
                site,
            )
            .map_err(|error| format!("same-step alias: {error:?}"))?;
            assert_eq!(admitted.events, [CodeCellEvent::FetchSelfWrite {
                opcode,
                after: expected_written,
            }]);
            assert_eq!(admitted.schedule.fetches, 1);
            assert_eq!(admitted.schedule.data_writes, 1);
            assert_eq!(admitted.schedule.target_encryptions, 0);
            assert_eq!(
                admitted.final_word,
                vm.memory_word(site).map_err(|error| error.to_string())?
            );
            assert_eq!(admitted.outcome, outcome);
            assert_eq!(
                admit_code_cell_schedule(
                    profile,
                    site,
                    initial_byte,
                    &admitted.events
                ),
                Ok(admitted.schedule),
            );
            assert_eq!(
                encode_code_cell_schedule(profile, site, &admitted.events),
                Ok(admitted.schedule),
            );
            assert_eq!(
                admit_code_cell_schedule(profile, site, initial_byte, &[
                    CodeCellEvent::FetchSelfWrite {
                        opcode: b'j',
                        after: expected_written
                    }
                ],),
                Err(CodeCellScheduleError::DecodeMismatch { event: 0 }),
            );
            for (after, expected) in [
                (8, CodeCellScheduleError::InvalidEncryptionTarget {
                    event: 0,
                }),
                (
                    profile.memory_words(),
                    CodeCellScheduleError::InvalidDataWord { event: 0 },
                ),
            ] {
                assert_eq!(
                    admit_code_cell_schedule(profile, site, initial_byte, &[
                        CodeCellEvent::FetchSelfWrite { opcode, after }
                    ],),
                    Err(expected),
                );
            }
            // A plain fetch loses the * data write, so it cannot reproduce
            // the real encrypted code word even though its opcode is correct.
            let false_fetch =
                admit_code_cell_schedule(profile, site, initial_byte, &[
                    CodeCellEvent::Fetch(
                        layout::CodeVisitRequirement::Decoded(opcode),
                    ),
                ])
                .map_err(|error| format!("unlinked fetch: {error:?}"))?;
            assert_eq!(false_fetch.data_writes, 0);
            if opcode == b'*' {
                assert_ne!(false_fetch.final_cell, admitted.final_word);
            }
        }
    }
    Ok(())
}

#[test]
#[expect(
    clippy::panic_in_result_fn,
    reason = "loader-accurate whitespace positions and source-backed VM parity"
)]
fn raw_source_whitespace_does_not_shift_code_cell_journals()
-> Result<(), String> {
    let source = source_with_self_alias(b'*', 92, 122, 72)?;
    let mut spaced = Vec::new();
    spaced.extend_from_slice(b" \t\n\x0b\x0c\r");
    let whitespace = [b' ', b'\t', b'\n', 0x0b, 0x0c, b'\r'];
    for (byte, separator) in source
        .iter()
        .copied()
        .zip(whitespace.iter().copied().cycle())
    {
        spaced.push(byte);
        spaced.push(separator);
    }
    // A site outside the *loaded* code does not become valid just because
    // whitespace occupies many raw presentation offsets.
    let beyond =
        u32::try_from(source.len()).map_err(|error| error.to_string())?;
    for profile in [current_profile(), historical_profile()] {
        let canonical =
            verify_source_code_cell_trace(profile, &source, &[], 35, 122)
                .map_err(|error| format!("canonical source: {error:?}"))?;
        let formatted =
            verify_source_code_cell_trace(profile, &spaced, &[], 35, 122)
                .map_err(|error| format!("whitespace source: {error:?}"))?;
        assert_eq!(canonical, formatted);
        assert_eq!(
            formatted.schedule.initial,
            *source.get(122).ok_or("missing source site")?,
        );
        assert_eq!(
            verify_source_code_cell_trace(profile, &spaced, &[], 35, beyond),
            Err(SourceCodeCellTraceError::InvalidBound),
        );
    }
    Ok(())
}

#[test]
#[expect(
    clippy::panic_in_result_fn,
    reason = "source-loaded non-graphical terminal fetch and physical alias"
)]
fn code_write_followed_by_non_graphical_fetch_is_a_valid_terminal_effect()
-> Result<(), String> {
    let profile = current_profile();
    let mut source = (0..43u32)
        .map(|site| encoded(site, b'o'))
        .collect::<Result<Vec<_>, _>>()?;
    for (site, opcode) in [(0, b'j'), (1, b'p'), (2, b'i'), (41, b'i')] {
        *source.get_mut(site).ok_or("missing source cell")? = encoded(
            u32::try_from(site).map_err(|error| error.to_string())?,
            opcode,
        )?;
    }
    // C0 j moves D to C41; C1 p writes a non-graphical word there.
    // C2 i reads graphical M42=39 to jump to C40. C40 o advances to C41,
    // which must terminate without fetching a decoded instruction or XLAT2.
    *source.get_mut(42).ok_or("missing jump operand")? = 39;
    assert_eq!(decode_profile_instruction(39, 42), Some(b'v'));
    let mut machine = ProfileMachine::from_source(profile, &source, vec![])
        .map_err(|error| error.to_string())?;
    let mut steps = Vec::new();
    let outcome = machine
        .run_traced(8, &mut |step| steps.push(*step))
        .map_err(|error| error.to_string())?;
    assert_eq!(outcome, RunOutcome::Terminated {
        reason: malbolge::Termination::NonGraphicalCell,
        steps: 5,
    });
    assert_eq!(steps.len(), 5);
    let data = steps
        .get(1)
        .ok_or("missing reached p")?
        .memory_delta
        .data
        .ok_or("missing p data write")?;
    let terminal = steps.get(4).ok_or("missing terminal fetch")?;
    assert_terminal_fetch(data, terminal);
    assert_eq!(machine.memory_word(41), Ok(data.after));
    let verified = verify_source_code_cell_trace(profile, &source, &[], 8, 41)
        .map_err(|error| format!("actual terminal source site: {error:?}"))?;
    let source_byte = *source.get(41).ok_or("missing aliased code")?;
    assert_non_graphical_journal(source_byte, data, outcome, &verified);
    let mut missing_write = source.clone();
    *missing_write.get_mut(1).ok_or("missing original p")? = encoded(1, b'o')?;
    assert_ne!(
        verify_source_code_cell_trace(profile, &missing_write, &[], 8, 41),
        Ok(verified),
        "removing the actual p must not authenticate its terminal journal",
    );
    Ok(())
}

fn assert_terminal_fetch(
    data: ProfileMemoryWrite,
    terminal: &ProfileStepTrace,
) {
    assert_eq!(data.address, 41, "wrong code alias");
    assert!(data.after > 126, "write must make the cell non-graphical");
    assert_eq!(
        terminal.fetched_cell,
        Some(data.after),
        "wrong fetched word"
    );
    assert_eq!(terminal.decoded, None, "non-graphical word was decoded");
    assert_eq!(
        terminal.before.registers, terminal.after.registers,
        "terminal fetch changed registers"
    );
    assert!(
        terminal.memory_delta.data.is_none(),
        "terminal fetch wrote data"
    );
    assert!(
        terminal.memory_delta.encryption.is_none(),
        "terminal fetch encrypted data"
    );
    assert!(
        terminal.memory_reads.encryption.is_none(),
        "terminal fetch read an encryption target"
    );
}

fn assert_non_graphical_journal(
    source_byte: u8,
    data: ProfileMemoryWrite,
    outcome: RunOutcome,
    verified: &SourceCodeCellTrace,
) {
    let profile = current_profile();
    let journal = [
        CodeCellEvent::DataWrite {
            before: data.before,
            after: data.after,
        },
        CodeCellEvent::FetchNonGraphicalHalt,
    ];
    assert_eq!(verified.events, journal, "terminal event sequence");
    assert_eq!(verified.schedule.data_writes, 1, "physical write count");
    assert_eq!(verified.schedule.fetches, 1, "terminal fetch count");
    assert_eq!(
        verified.schedule.target_encryptions, 0,
        "terminal encryption count"
    );
    assert_eq!(verified.final_word, data.after, "final alias word");
    assert_eq!(verified.outcome, outcome, "normative termination");
    assert_eq!(data.before, u32::from(source_byte), "source alias identity");
    assert_eq!(
        admit_code_cell_schedule(profile, 41, source_byte, &journal),
        Ok(verified.schedule),
        "independent journal admission",
    );
    assert_non_graphical_refusals(source_byte, data);
}

fn assert_non_graphical_refusals(source_byte: u8, data: ProfileMemoryWrite) {
    let profile = current_profile();
    assert_eq!(
        admit_code_cell_schedule(profile, 41, source_byte, &[
            CodeCellEvent::FetchNonGraphicalHalt,
        ]),
        Err(CodeCellScheduleError::DecodeMismatch { event: 0 }),
        "the loader-graphical source cannot itself be a terminal fetch",
    );
    assert_eq!(
        admit_code_cell_schedule(profile, 41, source_byte, &[
            CodeCellEvent::DataWrite {
                before: data.before,
                after: data.after,
            },
            CodeCellEvent::FetchNonGraphicalHalt,
            CodeCellEvent::JumpTargetEncryption,
        ]),
        Err(CodeCellScheduleError::EventsAfterHalt { event: 1 }),
        "terminal fetch must end the journal",
    );
    assert_eq!(
        admit_code_cell_schedule(historical_profile(), 41, source_byte, &[
            CodeCellEvent::DataWrite {
                before: data.before,
                after: 127,
            },
            CodeCellEvent::FetchNonGraphicalHalt,
        ]),
        Err(CodeCellScheduleError::DecodeMismatch { event: 1 }),
        "historical non-graphical fetch is not modern termination",
    );
}
