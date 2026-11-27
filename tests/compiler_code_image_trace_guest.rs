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
//   - One normative VM replay authenticating an entire loaded source image.
// - Must-Not:
//   - Claim source-C checksum compilation or infer unreachable C semantics.
// - Allows:
//   - Inputs: fixed graphical N15 guests, binary input and finite step caps.
//   - Outputs: exact per-code-cell journals, untouched parity and refusals.
//   - Side effects: isolated normative VM execution only.
// - Split-When:
//   - The source-linked physical compiler checks its complete guest image.
// - Merge-When:
//   - Whole-CFG translation verification subsumes physical image checking.
// - Summary:
//   - Every changed code cell must have an observed real guest effect.

//! Whole-image physical source verification, not a C23 checksum witness.

#[path = "../src/compiler/malbolge-layout/composition/lib.rs"]
pub mod layout;

use layout::{
    CodeCellEvent, CodeVisitRequirement, SourceCodeImageTrace,
    SourceCodeImageTraceError, SourcePhysicalCodeFetch, SourcePhysicalDataRead,
    SourcePhysicalDataWrite, SourcePhysicalEncryptionWrite,
    SourcePhysicalImageTrace, SourcePhysicalImageTraceError,
    SourcePhysicalIoEvent, SourcePhysicalWordEffect,
    build_byte_exact_input_store_source, verify_source_code_cell_trace,
    verify_source_code_image_trace, verify_source_expanded_code_cells_trace,
    verify_source_physical_image_trace,
};
use malbolge::{
    ProfileMachine, RunOutcome, TraceInput, current_profile,
    decode_profile_instruction, historical_profile,
};

const FOUR_READS: &[u8] =
    include_bytes!("compiler/fixtures/same-site-four-read.malbolge");
const DYNAMIC_INPUT: &[u8] =
    include_bytes!("compiler/fixtures/code-data-alias-dynamic-input.malbolge");

/// Literal physical oracle from the five-step dependent indirect jump guest.
const INDIRECT_DATA_READS: [SourcePhysicalDataRead; 4] = [
    SourcePhysicalDataRead {
        code_address: 0,
        data_address: 0,
        last_data_write_step: None,
        last_word_effect: None,
        opcode: b'j',
        trace_index: 0,
        value: 40,
    },
    SourcePhysicalDataRead {
        code_address: 1,
        data_address: 41,
        last_data_write_step: None,
        last_word_effect: None,
        opcode: b'p',
        trace_index: 1,
        value: 7_174_467,
    },
    SourcePhysicalDataRead {
        code_address: 2,
        data_address: 42,
        last_data_write_step: None,
        last_word_effect: None,
        opcode: b'j',
        trace_index: 2,
        value: 40,
    },
    SourcePhysicalDataRead {
        code_address: 3,
        data_address: 41,
        last_data_write_step: Some(1),
        last_word_effect: Some(SourcePhysicalWordEffect::DataWrite {
            trace_index: 1,
        }),
        opcode: b'i',
        trace_index: 3,
        value: 7_174_480,
    },
];

struct OffsiteFixture {
    encrypted_target: u32,
    jump_site: u32,
    original_target: u8,
    source: Vec<u8>,
    target: u32,
}

fn encode(site: u32, opcode: u8) -> Result<u8, String> {
    (33..=126u8)
        .find(|byte| {
            decode_profile_instruction(u32::from(*byte), site) == Some(opcode)
        })
        .ok_or_else(|| format!("cannot encode {opcode} at C{site}"))
}

fn patched_source(
    length: u32,
    opcodes: &[(usize, u8)],
    operands: &[(usize, u8)],
) -> Result<Vec<u8>, String> {
    let mut source = (0..length)
        .map(|site| encode(site, b'o'))
        .collect::<Result<Vec<_>, _>>()?;
    for &(site, opcode) in opcodes {
        *source.get_mut(site).ok_or("missing opcode site")? = encode(
            u32::try_from(site).map_err(|error| error.to_string())?,
            opcode,
        )?;
    }
    for &(site, byte) in operands {
        *source.get_mut(site).ok_or("missing operand site")? = byte;
    }
    Ok(source)
}

#[test]
#[expect(
    clippy::panic_in_result_fn,
    reason = "source-loaded entire-code-image and independent site replay"
)]
fn original_code_mutation_and_all_untouched_sites_have_exact_journals()
-> Result<(), String> {
    let profile = current_profile();
    let input = [0x00, 0xff];
    let image =
        verify_source_code_image_trace(profile, DYNAMIC_INPUT, &input, 81)
            .map_err(|error| format!("physical image: {error:?}"))?;
    assert_eq!(image.source_cells, 81);
    assert_eq!(image.outcome, RunOutcome::Terminated {
        reason: malbolge::Termination::HaltInstruction,
        steps: 81,
    });
    assert!(image.touched.windows(2).all(
        |pair| matches!(pair, [first, second] if first.site < second.site)
    ));
    assert_eq!(image.touched.len(), image.source_cells);
    let alias = image
        .touched
        .iter()
        .find(|cell| cell.site == 79)
        .ok_or("missing actual source code/data alias")?;
    assert_eq!(alias.schedule.data_writes, 1);
    assert_eq!(alias.schedule.fetches, 1);
    assert_eq!(alias.events, [
        CodeCellEvent::DataWrite { before: 114, after: 38 },
        CodeCellEvent::Fetch(CodeVisitRequirement::Decoded(b'/')),
    ]);
    let isolated =
        verify_source_code_cell_trace(profile, DYNAMIC_INPUT, &input, 81, 79)
            .map_err(|error| format!("isolated source site: {error:?}"))?;
    assert_eq!(
        (
            &alias.events,
            &alias.schedule,
            alias.final_word,
            image.outcome
        ),
        (
            &isolated.events,
            &isolated.schedule,
            isolated.final_word,
            isolated.outcome
        ),
        "isolated C79 replay must agree with complete image"
    );
    verify_direct_image(&image, &input)
}

fn verify_direct_image(
    image: &SourceCodeImageTrace,
    input: &[u8],
) -> Result<(), String> {
    let mut vm = ProfileMachine::from_source(
        current_profile(),
        DYNAMIC_INPUT,
        input.to_vec(),
    )
    .map_err(|error| error.to_string())?;
    let mut input_events = Vec::new();
    let outcome = vm
        .run_traced(81, &mut |step| {
            if let Some(event) = step.input {
                input_events.push(event);
            }
        })
        .map_err(|error| error.to_string())?;
    if image.outcome != outcome || input_events != [TraceInput::Byte(0)] {
        return Err(String::from("direct VM outcome or input journal differs"));
    }
    for (index, &original) in DYNAMIC_INPUT.iter().enumerate() {
        let site = u32::try_from(index).map_err(|error| error.to_string())?;
        let actual = vm.memory_word(site).map_err(|error| error.to_string())?;
        let journaled = image.touched.iter().find(|cell| cell.site == site);
        if actual
            != journaled
                .map_or_else(|| u32::from(original), |cell| cell.final_word)
        {
            return Err(format!("C{site} differs from direct VM replay"));
        }
    }
    Ok(())
}

#[test]
#[expect(
    clippy::panic_in_result_fn,
    reason = "real repeated input and offsite code encryption image parity"
)]
fn full_four_input_code_image_has_repeated_fetches_and_offsite_xlat2()
-> Result<(), String> {
    let profile = current_profile();
    for input in [&b""[..], &b"\x00\xff\x80\x01\x02"[..]] {
        let full =
            verify_source_physical_image_trace(profile, FOUR_READS, input, 83)
                .map_err(|error| format!("four-read image: {error:?}"))?;
        let image = &full.source;
        assert_eq!(image.source_cells, 120);
        assert_eq!(image.outcome, RunOutcome::BudgetExhausted { steps: 83 });
        for (site, fetches, jump_encryption) in
            [(43, 1, true), (47, 7, false), (49, 7, false)]
        {
            let site_state = image
                .touched
                .iter()
                .find(|cell| cell.site == site)
                .ok_or("missing source-image physical site")?;
            assert_eq!(site_state.schedule.fetches, fetches);
            assert_eq!(
                site_state.schedule.target_encryptions > 0,
                jump_encryption
            );
        }
        assert_four_read_io(&full, input);
        let input_site = image
            .touched
            .iter()
            .find(|cell| cell.site == 47)
            .ok_or("missing repeated input site")?;
        assert_eq!(
            input_site
                .events
                .iter()
                .filter(|event| {
                    **event
                        == CodeCellEvent::Fetch(CodeVisitRequirement::Decoded(
                            b'/',
                        ))
                })
                .count(),
            4
        );
        let jump_site = image
            .touched
            .iter()
            .find(|cell| cell.site == 49)
            .ok_or("missing repeated jump site")?;
        assert_eq!(
            jump_site.final_word,
            u32::from(*FOUR_READS.get(49).ok_or("missing original C49")?)
        );
        assert!(jump_site.events.iter().all(|event| {
            *event == CodeCellEvent::Fetch(CodeVisitRequirement::Decoded(b'i'))
        }));
    }
    Ok(())
}

fn assert_four_read_io(full: &SourcePhysicalImageTrace, input: &[u8]) {
    let actual_input = input
        .first()
        .copied()
        .map_or(TraceInput::EndOfInput, TraceInput::Byte);
    let io_reads = &full.io_events;
    assert_eq!(io_reads.len(), 5, "four input attempts and one output");
    assert_eq!(
        io_reads
            .iter()
            .filter(|event| matches!(event, SourcePhysicalIoEvent::Input {
                code_address: 47,
                ..
            }))
            .count(),
        4,
        "four reached input operations at C47",
    );
    assert!(
        matches!(
            io_reads.get(3),
            Some(SourcePhysicalIoEvent::Output {
                code_address: 46,
                trace_index: 73,
                ..
            })
        ),
        "output at C46 on step 73"
    );
    assert_eq!(
        io_reads.first(),
        Some(&SourcePhysicalIoEvent::Input {
            code_address: 47,
            raw_word: match actual_input {
                TraceInput::Byte(byte) => u32::from(byte),
                TraceInput::EndOfInput => current_profile().eof_word(),
            },
            read: actual_input,
            trace_index: 47,
        }),
        "raw first input event must match",
    );
}

#[test]
#[expect(
    clippy::panic_in_result_fn,
    reason = "raw-source loader fidelity and fail-closed image bounds"
)]
fn image_source_uses_loaded_positions_and_rejects_invalid_bounds()
-> Result<(), String> {
    let profile = current_profile();
    let canonical =
        verify_source_code_image_trace(profile, FOUR_READS, &[], 83)
            .map_err(|error| format!("canonical image: {error:?}"))?;
    let whitespace = [b' ', b'\t', b'\n', 0x0b, 0x0c, b'\r'];
    let mut spaced = Vec::with_capacity(FOUR_READS.len() * 2 + 6);
    spaced.extend_from_slice(&whitespace);
    for (byte, separator) in FOUR_READS
        .iter()
        .copied()
        .zip(whitespace.iter().copied().cycle())
    {
        spaced.push(byte);
        spaced.push(separator);
    }
    let formatted = verify_source_code_image_trace(profile, &spaced, &[], 83)
        .map_err(|error| format!("whitespace image: {error:?}"))?;
    assert_eq!(formatted, canonical);
    assert_eq!(
        verify_source_code_image_trace(profile, FOUR_READS, &[], 0),
        Err(SourceCodeImageTraceError::InvalidBound),
    );
    assert_eq!(
        verify_source_code_image_trace(profile, FOUR_READS, &[], 513),
        Err(SourceCodeImageTraceError::InvalidBound),
    );
    assert_eq!(
        verify_source_code_image_trace(profile, &vec![b' '; 4097], &[], 1),
        Err(SourceCodeImageTraceError::InvalidBound),
    );
    let invalid_byte = (33u8..=126u8)
        .find(|byte| {
            !b"oijp*/<v".contains(
                &decode_profile_instruction(u32::from(*byte), 0)
                    .unwrap_or_default(),
            )
        })
        .ok_or("no loader-invalid graphical byte")?;
    assert_eq!(
        verify_source_code_image_trace(profile, &[invalid_byte], &[], 1),
        Err(SourceCodeImageTraceError::InvalidSource),
    );
    let historical = historical_tail_image()?;
    assert_eq!((historical.source_cells, historical.touched.len()), (4, 2));
    assert_eq!(
        historical
            .touched
            .iter()
            .map(|cell| cell.site)
            .collect::<Vec<_>>(),
        [0, 1]
    );
    Ok(())
}

fn historical_tail_image() -> Result<SourceCodeImageTrace, String> {
    // Historical C0..C1 loader-valid inert code still has a complete image.
    // A subsequent untouched C2/C3 tail must remain byte-identical.
    let source = [
        encode(0, b'o')?,
        encode(1, b'v')?,
        encode(2, b'o')?,
        encode(3, b'o')?,
    ];
    verify_source_code_image_trace(historical_profile(), &source, &[], 2)
        .map_err(|error| format!("historical image: {error:?}"))
}

#[test]
#[expect(
    clippy::panic_in_result_fn,
    reason = "whole-source terminal alias proof with real normative VM"
)]
fn terminal_non_graphical_code_fetch_is_reconciled_in_whole_image()
-> Result<(), String> {
    let profile = current_profile();
    let source =
        patched_source(43, &[(0, b'j'), (1, b'p'), (2, b'i'), (41, b'i')], &[
            (42, 39),
        ])?;
    let image = verify_source_code_image_trace(profile, &source, &[], 8)
        .map_err(|error| format!("non-graphical terminal image: {error:?}"))?;
    assert_eq!(image.outcome, RunOutcome::Terminated {
        reason: malbolge::Termination::NonGraphicalCell,
        steps: 5,
    });
    assert_eq!(image.source_cells, source.len());
    let terminal = image
        .touched
        .iter()
        .find(|cell| cell.site == 41)
        .ok_or("missing source site 41")?;
    assert_eq!(
        (terminal.schedule.fetches, terminal.schedule.data_writes),
        (1, 1)
    );
    assert!(terminal.final_word > 126);
    assert!(matches!(terminal.events.as_slice(), [
        CodeCellEvent::DataWrite { .. },
        CodeCellEvent::FetchNonGraphicalHalt
    ]));
    assert!(image.touched.iter().all(|cell| cell.site <= 42));
    Ok(())
}

#[test]
#[expect(
    clippy::panic_in_result_fn,
    reason = "real byte/EOF stores and all expanded memory from one VM replay"
)]
fn complete_physical_footprint_includes_both_input_dependent_expanded_writes()
-> Result<(), String> {
    let profile = current_profile();
    let plan = build_byte_exact_input_store_source(profile)
        .map_err(|error| format!("source builder: {error:?}"))?;
    assert!(
        usize::try_from(plan.exact_data_address)
            .is_ok_and(|site| site >= plan.source.len())
    );
    assert!(
        usize::try_from(plan.first_data_address)
            .is_ok_and(|site| site >= plan.source.len())
    );
    let mut sites = [plan.first_data_address, plan.exact_data_address];
    sites.sort_unstable();
    for input in [&b""[..], &b"\x00"[..], &b"\x02"[..], &b"\xff"[..]] {
        let complete = verify_source_physical_image_trace(
            profile,
            &plan.source,
            input,
            512,
        )
        .map_err(|error| format!("complete physical image: {error:?}"))?;
        let isolated = verify_source_expanded_code_cells_trace(
            profile,
            &plan.source,
            input,
            512,
            &sites,
        )
        .map_err(|error| format!("isolated expanded sites: {error:?}"))?;
        let source_only =
            verify_source_code_image_trace(profile, &plan.source, input, 512)
                .map_err(|error| format!("source image: {error:?}"))?;
        assert_eq!(complete.source, source_only);
        assert_eq!(complete.expanded, isolated);
        assert_eq!(complete.expanded.len(), 2);
        assert!(complete.expanded.iter().all(|cell| {
            cell.schedule.data_writes == 1 && cell.schedule.fetches == 0
        }));
        assert_eq!(
            complete
                .expanded
                .iter()
                .map(|cell| cell.site)
                .collect::<Vec<_>>(),
            sites,
        );
        let expected = input
            .first()
            .map_or_else(|| profile.eof_word(), |byte| u32::from(*byte));
        let stored = complete
            .expanded
            .iter()
            .find(|cell| cell.site == plan.exact_data_address)
            .ok_or("missing exact input store")?;
        assert_eq!(stored.final_word, expected);
    }
    Ok(())
}

#[test]
#[expect(
    clippy::panic_in_result_fn,
    reason = "actual data-dependent guest jump and expanded terminal fetch"
)]
fn physical_image_discovers_indirect_jump_and_unexecutable_expanded_cell()
-> Result<(), String> {
    let profile = current_profile();
    let source = b"(=&_@?>=<;:987C";
    let complete = verify_source_physical_image_trace(profile, source, &[], 5)
        .map_err(|error| format!("complete indirect jump: {error:?}"))?;
    assert_eq!(complete.source.source_cells, source.len());
    assert_eq!(complete.source.outcome, RunOutcome::Terminated {
        reason: malbolge::Termination::NonGraphicalCell,
        steps: 5,
    });
    assert_indirect_effects(&complete);
    assert_eq!(
        complete.expanded,
        verify_source_expanded_code_cells_trace(profile, source, &[], 5, &[
            41, 7_174_480, 7_174_481
        ],)
        .map_err(|error| format!("selected indirect jump: {error:?}"))?
    );
    assert_eq!(
        complete.source,
        verify_source_code_image_trace(profile, source, &[], 5)
            .map_err(|error| format!("indirect jump source: {error:?}"))?
    );
    Ok(())
}

fn assert_indirect_effects(complete: &SourcePhysicalImageTrace) {
    assert_eq!(
        complete
            .expanded
            .iter()
            .map(|cell| cell.site)
            .collect::<Vec<_>>(),
        [41, 7_174_480, 7_174_481],
        "three reached expanded sites"
    );
    assert_eq!(
        complete.expanded.first().map(|cell| cell.events.as_slice()),
        Some(
            [CodeCellEvent::DataWrite {
                before: 7_174_467,
                after: 7_174_480,
            }]
            .as_slice()
        ),
        "first expanded site is actual p write"
    );
    assert_eq!(
        complete.expanded.get(1).map(|cell| cell.events.as_slice()),
        Some([CodeCellEvent::JumpTargetEncryption].as_slice()),
        "jump target encryption"
    );
    assert_eq!(
        complete.expanded.get(2).map(|cell| cell.events.as_slice()),
        Some([CodeCellEvent::FetchNonGraphicalHalt].as_slice()),
        "terminal expanded fetch"
    );
    // Prove one actually reached guest p write precedes the later i operand
    // read of the *new* value, without inferring a C source branch.
    assert_eq!(
        complete.data_reads, INDIRECT_DATA_READS,
        "exact operand journal"
    );
    assert_eq!(
        complete.data_writes,
        [SourcePhysicalDataWrite {
            after: 7_174_480,
            before: 7_174_467,
            code_address: 1,
            data_address: 41,
            last_word_effect: None,
            opcode: b'p',
            trace_index: 1,
        }],
        "exact store journal"
    );
}

#[test]
#[expect(
    clippy::panic_in_result_fn,
    reason = "real code-data alias and exact fetch-before-encryption ordering"
)]
fn physical_fetches_retain_data_write_and_xlat2_provenance()
-> Result<(), String> {
    let profile = current_profile();
    let alias =
        verify_source_physical_image_trace(profile, DYNAMIC_INPUT, &[], 81)
            .map_err(|error| format!("source-code alias image: {error:?}"))?;
    assert_eq!(alias.code_fetches.len(), 81);
    assert!(alias.data_writes.iter().any(|write| {
        write.code_address == 57
            && write.opcode == b'*'
            && write.data_address == 79
            && write.before == 114
            && write.after == 38
            && write.last_word_effect.is_none()
            && write.trace_index == 57
    }));
    let changed_fetch =
        alias.code_fetches.get(79).ok_or("missing C79 fetch")?;
    assert_eq!(*changed_fetch, SourcePhysicalCodeFetch {
        code_address: 79,
        last_data_write_step: Some(57),
        last_word_effect: Some(SourcePhysicalWordEffect::DataWrite {
            trace_index: 57,
        }),
        trace_index: 79,
        value: 38,
    });
    assert_eq!(
        decode_profile_instruction(changed_fetch.value, 79),
        Some(b'/'),
        "later instruction must decode physically changed source word",
    );

    let repeated =
        verify_source_physical_image_trace(profile, FOUR_READS, &[], 83)
            .map_err(|error| format!("repeated code-fetch image: {error:?}"))?;
    let original_jump =
        u32::from(*FOUR_READS.get(49).ok_or("missing original C49")?);
    assert_repeated_fetches(&repeated, original_jump);
    Ok(())
}

fn assert_repeated_fetches(
    repeated: &SourcePhysicalImageTrace,
    original_jump: u32,
) {
    assert_eq!(repeated.code_fetches.len(), 83, "bounded prefix size");
    assert!(
        repeated
            .code_fetches
            .iter()
            .enumerate()
            .all(|(step, fetch)| { fetch.trace_index == step }),
        "trace index order"
    );
    let reads = repeated
        .code_fetches
        .iter()
        .filter(|fetch| fetch.code_address == 47)
        .collect::<Vec<_>>();
    assert_eq!(reads.len(), 7, "C47 fetch count");
    assert_eq!(
        reads.first().map(|read| read.last_word_effect),
        Some(None),
        "first read has no earlier effect"
    );
    for (before, after) in reads.iter().zip(reads.iter().skip(1)) {
        assert_eq!(
            after.last_data_write_step, None,
            "no data write on repeated input code"
        );
        assert_eq!(
            after.last_word_effect,
            Some(SourcePhysicalWordEffect::Encryption {
                trace_index: before.trace_index,
            }),
            "C47 is re-fetched after its own latest XLAT2",
        );
    }
    let jumps = repeated
        .code_fetches
        .iter()
        .filter(|fetch| fetch.code_address == 49)
        .collect::<Vec<_>>();
    assert_eq!(jumps.len(), 7, "C49 fetch count");

    assert!(
        jumps.iter().all(|fetch| {
            fetch.last_word_effect.is_none() && fetch.value == original_jump
        }),
        "repeated i never encrypts its fetched C49 instruction"
    );
}

#[test]
#[expect(
    clippy::panic_in_result_fn,
    reason = "real source and expanded terminal fetch evidence"
)]
fn physical_fetches_include_terminal_non_graphical_read_after_data_write()
-> Result<(), String> {
    // Keep C56 j/C57 * and all preceding code identical, but rotate an
    // initially loader-valid source word at C79 into a non-graphical value.
    let profile = current_profile();
    let mut non_graphical = DYNAMIC_INPUT.to_vec();
    let original = (33..=126u8)
        .find(|byte| {
            !byte.is_multiple_of(3)
                && b"oijp*/<v".contains(
                    &decode_profile_instruction(u32::from(*byte), 79)
                        .unwrap_or_default(),
                )
        })
        .ok_or("no source-valid non-graphical rotation at C79")?;
    *non_graphical.get_mut(79).ok_or("missing C79 source word")? = original;
    let rewritten =
        verify_source_physical_image_trace(profile, &non_graphical, &[], 81)
            .map_err(|error| format!("code/data terminal alias: {error:?}"))?;
    assert_eq!(rewritten.source.outcome, RunOutcome::Terminated {
        reason: malbolge::Termination::NonGraphicalCell,
        steps: 80,
    });
    assert_eq!(rewritten.code_fetches.len(), 80);
    assert!(rewritten.code_fetches.last().is_some_and(|fetch| {
        fetch.code_address == 79
            && fetch.trace_index == 79
            && fetch.value > 126
            && fetch.last_data_write_step == Some(57)
            && fetch.last_word_effect
                == Some(SourcePhysicalWordEffect::DataWrite { trace_index: 57 })
    }));

    let source = b"(=&_@?>=<;:987C";
    let trace =
        verify_source_physical_image_trace(current_profile(), source, &[], 5)
            .map_err(|error| format!("terminal fetch image: {error:?}"))?;
    assert_eq!(trace.code_fetches.len(), 5);
    assert_eq!(
        trace.code_fetches.last().map(|fetch| (
            fetch.code_address,
            fetch.trace_index,
            fetch.last_word_effect,
        )),
        Some((7_174_481, 4, None))
    );
    assert!(
        trace
            .code_fetches
            .last()
            .is_some_and(|fetch| fetch.value > 126)
    );
    Ok(())
}

#[test]
#[expect(
    clippy::panic_in_result_fn,
    reason = "real two-indirect-jump physical XLAT2 before target fetch"
)]
fn offsite_xlat2_precedes_first_code_fetch_at_original_target()
-> Result<(), String> {
    let profile = current_profile();
    let OffsiteFixture {
        encrypted_target,
        jump_site,
        original_target,
        source,
        target,
    } = offsite_fixture()?;
    let image = verify_source_physical_image_trace(profile, &source, &[], 3)
        .map_err(|error| format!("XLAT2-before-fetch image: {error:?}"))?;
    assert_eq!(image.source.outcome, RunOutcome::BudgetExhausted {
        steps: 3
    });
    assert_eq!(image.code_fetches.len(), 3);
    assert_eq!(
        image
            .code_fetches
            .iter()
            .map(|read| read.code_address)
            .collect::<Vec<_>>(),
        [0, jump_site, target],
    );
    assert_eq!(image.data_reads.len(), 2);
    assert_eq!(
        image.data_reads.first().map(|read| read.value),
        Some(target)
    );
    assert_eq!(
        image.data_reads.get(1).map(|read| read.value),
        Some(target - 1)
    );
    assert_eq!(
        image.encryptions.first(),
        Some(&SourcePhysicalEncryptionWrite {
            after: encrypted_target,
            code_address: 0,
            input_word: u32::from(original_target),
            prior_word: u32::from(original_target),
            target_address: target,
            trace_index: 0,
        })
    );
    let target_fetch =
        image.code_fetches.get(2).ok_or("missing target fetch")?;
    assert_eq!(*target_fetch, SourcePhysicalCodeFetch {
        code_address: target,
        last_data_write_step: None,
        last_word_effect: Some(SourcePhysicalWordEffect::Encryption {
            trace_index: 0,
        }),
        trace_index: 2,
        value: encrypted_target,
    });
    assert_eq!(
        decode_profile_instruction(target_fetch.value, target),
        Some(b'J'),
        "post-XLAT2 target is an inert instruction, not its original o",
    );
    verify_unfetched_target(source, jump_site, target)
}

fn verify_unfetched_target(
    source: Vec<u8>,
    jump_site: u32,
    target: u32,
) -> Result<(), String> {
    // Changing only the second i to a true halt leaves C98 encrypted, but
    // never fetched. An XLAT2 effect is not evidence of target reachability.
    let mut no_fetch = source;
    *no_fetch
        .get_mut(usize::try_from(jump_site).map_err(|error| error.to_string())?)
        .ok_or("missing second jump for halt mutation")? =
        encode(jump_site, b'v')?;
    let halted = verify_source_physical_image_trace(
        current_profile(),
        &no_fetch,
        &[],
        3,
    )
    .map_err(|error| format!("unreached XLAT2 target image: {error:?}"))?;
    if halted.source.outcome
        != (RunOutcome::Terminated {
            reason: malbolge::Termination::HaltInstruction,
            steps: 2,
        })
        || halted.code_fetches.len() != 2
        || halted
            .code_fetches
            .iter()
            .any(|fetch| fetch.code_address == target)
    {
        return Err(String::from(
            "halt control must terminate before fetching encrypted target",
        ));
    }
    let untouched_by_fetch = halted
        .source
        .touched
        .iter()
        .find(|cell| cell.site == target)
        .ok_or("missing real off-site XLAT2")?;
    if untouched_by_fetch.events != [CodeCellEvent::JumpTargetEncryption] {
        return Err(String::from(
            "unfetched target must only record off-site encryption",
        ));
    }
    Ok(())
}

fn offsite_fixture() -> Result<OffsiteFixture, String> {
    // C0 i encrypts C98 and jumps to C99; C99 i reads untouched M1=97,
    // targets C97 and jumps back to C98, *after* its earlier off-site XLAT2.
    let first_jump = encode(0, b'i')?;
    if first_jump != 98 {
        return Err(String::from("unexpected first jump encoding"));
    }
    let target = u32::from(first_jump);
    let jump_site = target.checked_add(1).ok_or("jump overflow")?;
    let mut source = (0..=jump_site)
        .map(|site| encode(site, b'o'))
        .collect::<Result<Vec<_>, _>>()?;
    *source.first_mut().ok_or("missing first jump")? = first_jump;
    let second_operand = first_jump.checked_sub(1).ok_or("bad jump operand")?;
    *source.get_mut(1).ok_or("missing second jump operand")? = second_operand;
    if decode_profile_instruction(u32::from(second_operand), 1) != Some(b'i') {
        return Err(String::from(
            "the unexecuted second-jump operand must remain loader-admitted",
        ));
    }
    *source
        .get_mut(usize::try_from(jump_site).map_err(|error| error.to_string())?)
        .ok_or("missing second jump")? = encode(jump_site, b'i')?;
    let original_target = *source
        .get(usize::try_from(target).map_err(|error| error.to_string())?)
        .ok_or("missing original target")?;
    let encrypted_target =
        malbolge::encrypt_profile_cell(u32::from(original_target))
            .ok_or("source target cannot be encrypted")?;
    if encrypted_target == u32::from(original_target) {
        return Err(String::from("off-site encryption must change the word"));
    }
    Ok(OffsiteFixture {
        encrypted_target,
        jump_site,
        original_target,
        source,
        target,
    })
}

#[test]
#[expect(
    clippy::panic_in_result_fn,
    reason = "complete-prefix bounds and source-only negative controls"
)]
fn physical_image_is_bounded_and_does_not_invent_unreached_expanded_effects()
-> Result<(), String> {
    let profile = current_profile();
    let image =
        verify_source_physical_image_trace(profile, DYNAMIC_INPUT, &[], 81)
            .map_err(|error| format!("source-only image: {error:?}"))?;
    assert!(image.expanded.is_empty());
    assert_eq!(image.source.source_cells, DYNAMIC_INPUT.len());
    for steps in [0, 513] {
        assert_eq!(
            verify_source_physical_image_trace(
                profile,
                DYNAMIC_INPUT,
                &[],
                steps,
            ),
            Err(SourcePhysicalImageTraceError::Source(
                SourceCodeImageTraceError::InvalidBound
            ))
        );
    }
    assert_eq!(
        verify_source_physical_image_trace(profile, &vec![b' '; 4097], &[], 1,),
        Err(SourcePhysicalImageTraceError::Source(
            SourceCodeImageTraceError::InvalidBound
        ))
    );
    Ok(())
}

/// Encode only the three real positional guest instructions used below.
fn three_step_read_source() -> Result<Vec<u8>, String> {
    b"jpv"
        .iter()
        .copied()
        .enumerate()
        .map(|(site, opcode)| {
            (33..=126u8)
                .find(|byte| {
                    decode_profile_instruction(
                        u32::from(*byte),
                        u32::try_from(site).unwrap_or_default(),
                    ) == Some(opcode)
                })
                .ok_or_else(|| format!("cannot encode {opcode} at C{site}"))
        })
        .collect()
}

#[test]
#[expect(
    clippy::panic_in_result_fn,
    reason = "two real profile executions with whitespace and prefix parity"
)]
fn physical_operand_reads_preserve_loader_positions_and_prefix_bounds()
-> Result<(), String> {
    for profile in [current_profile(), historical_profile()] {
        let source = three_step_read_source()?;
        assert_eq!(source.first(), Some(&40));
        let complete =
            verify_source_physical_image_trace(profile, &source, &[], 3)
                .map_err(|error| {
                    format!("full three-step read journal: {error:?}")
                })?;
        assert_eq!(complete.source.source_cells, 3);
        assert_eq!(complete.source.outcome, RunOutcome::Terminated {
            reason: malbolge::Termination::HaltInstruction,
            steps: 3,
        });
        assert_operand_journal(&complete);
        let padded = source
            .iter()
            .flat_map(|byte| [b'\n', *byte, b'\t'])
            .collect::<Vec<_>>();
        assert_eq!(
            verify_source_physical_image_trace(profile, &padded, &[], 3),
            Ok(complete.clone()),
        );
        let prefix =
            verify_source_physical_image_trace(profile, &source, &[], 1)
                .map_err(|error| {
                    format!("one-step read-only prefix: {error:?}")
                })?;
        assert!(prefix.expanded.is_empty());
        assert!(prefix.data_writes.is_empty());
        assert_eq!(prefix.data_reads.len(), 1);
        assert_eq!(prefix.data_reads.first(), complete.data_reads.first());
    }
    Ok(())
}

fn assert_operand_journal(complete: &SourcePhysicalImageTrace) {
    assert_eq!(complete.data_reads.len(), 2, "two actual operand reads");
    assert_eq!(complete.data_writes.len(), 1, "one actual operand write");
    let write = complete.data_writes.first();
    assert_eq!(
        write.map(|effect| (
            effect.trace_index,
            effect.code_address,
            effect.data_address,
            effect.opcode
        )),
        Some((1, 1, 41, b'p')),
        "exact operand write position and opcode"
    );
    assert_eq!(
        write.map(|effect| effect.before),
        complete.data_reads.get(1).map(|read| read.value),
        "store reads the actual old word"
    );
    assert_eq!(
        complete.data_reads.first().map(|read| (
            read.trace_index,
            read.opcode,
            read.data_address,
            read.value,
        )),
        Some((0, b'j', 0, 40)),
        "first read relocates D",
    );
    assert_eq!(
        complete.data_reads.get(1).map(|read| (
            read.trace_index,
            read.opcode,
            read.data_address,
            read.last_data_write_step,
        )),
        Some((1, b'p', 41, None)),
        "second read observes virgin operand",
    );
    assert_eq!(complete.expanded.len(), 1, "exact expanded footprint");
    assert_eq!(
        complete
            .expanded
            .first()
            .map(|cell| (cell.site, cell.schedule.data_writes,)),
        Some((41, 1)),
        "one expanded write at D41"
    );
}

#[test]
#[expect(
    clippy::panic_in_result_fn,
    reason = "three real guest I/O instructions and exact EOF effects"
)]
fn physical_input_output_journal_keeps_raw_eof_and_output_order()
-> Result<(), String> {
    // The actual graphical source executes /; <; v. This is a physical
    // I/O witness only: it is not a source-C EOF normalization or checksum.
    let profile = current_profile();
    let source = b"/<v"
        .iter()
        .copied()
        .enumerate()
        .map(|(site, opcode)| {
            (33..=126u8)
                .find(|byte| {
                    decode_profile_instruction(
                        u32::from(*byte),
                        u32::try_from(site).unwrap_or_default(),
                    ) == Some(opcode)
                })
                .ok_or_else(|| format!("cannot encode {opcode} at C{site}"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    for input in [&b""[..], &b"\x00"[..], &b"\xff\x05"[..]] {
        let raw = input
            .first()
            .map_or_else(|| profile.eof_word(), |byte| u32::from(*byte));
        let read = input
            .first()
            .map_or(TraceInput::EndOfInput, |byte| TraceInput::Byte(*byte));
        let image =
            verify_source_physical_image_trace(profile, &source, input, 3)
                .map_err(|error| format!("real guest byte I/O: {error:?}"))?;
        assert_eq!(image.source.outcome, RunOutcome::Terminated {
            reason: malbolge::Termination::HaltInstruction,
            steps: 3,
        });
        assert!(image.data_reads.is_empty());
        assert!(image.data_writes.is_empty());
        assert_eq!(image.io_events, [
            SourcePhysicalIoEvent::Input {
                code_address: 0,
                raw_word: raw,
                read,
                trace_index: 0,
            },
            SourcePhysicalIoEvent::Output {
                code_address: 1,
                accumulator: raw,
                byte: *raw.to_le_bytes().first().ok_or("missing low byte")?,
                trace_index: 1,
            },
        ]);
        let prefix =
            verify_source_physical_image_trace(profile, &source, input, 1)
                .map_err(|error| format!("one-input prefix: {error:?}"))?;
        assert_eq!(prefix.source.outcome, RunOutcome::BudgetExhausted {
            steps: 1,
        });
        assert_eq!(Some(prefix.io_events.as_slice()), image.io_events.get(..1));
    }
    Ok(())
}

#[test]
#[expect(
    clippy::panic_in_result_fn,
    reason = "idempotent physical store is a reached guest effect, not a delta"
)]
fn physical_data_writes_retain_idempotent_store_and_last_writer()
-> Result<(), String> {
    let profile = current_profile();
    let source = patched_source(
        59,
        &[(0, b'j'), (1, b'p'), (2, b'j'), (3, b'p'), (4, b'v')],
        &[(41, 40), (42, 56), (57, 60)],
    )?;
    let image = verify_source_physical_image_trace(profile, &source, &[], 5)
        .map_err(|error| format!("idempotent guest image: {error:?}"))?;
    assert_eq!(image.source.outcome, RunOutcome::Terminated {
        reason: malbolge::Termination::HaltInstruction,
        steps: 5,
    });
    assert_eq!(image.data_writes, [
        SourcePhysicalDataWrite {
            after: 7_174_453,
            before: 40,
            code_address: 1,
            data_address: 41,
            last_word_effect: None,
            opcode: b'p',
            trace_index: 1,
        },
        SourcePhysicalDataWrite {
            after: 60,
            before: 60,
            code_address: 3,
            data_address: 57,
            last_word_effect: None,
            opcode: b'p',
            trace_index: 3,
        },
    ]);
    let observed = image
        .source
        .touched
        .iter()
        .find(|cell| cell.site == 57)
        .ok_or("idempotent source site not journaled")?;
    assert_eq!(observed.events, [CodeCellEvent::DataWrite {
        before: 60,
        after: 60,
    }]);
    assert_eq!(observed.schedule.data_writes, 1);
    assert_eq!(observed.final_word, 60);
    let mut without_store = source;
    *without_store.get_mut(3).ok_or("missing idempotent store")? =
        encode(3, b'o')?;
    let missing =
        verify_source_physical_image_trace(profile, &without_store, &[], 5)
            .map_err(|error| format!("disabled idempotent store: {error:?}"))?;
    assert_eq!(missing.data_writes.len(), 1);
    assert!(!missing.source.touched.iter().any(|cell| cell.site == 57));
    Ok(())
}

#[test]
#[expect(
    clippy::panic_in_result_fn,
    reason = "source-loaded p self-alias and post-store XLAT2"
)]
fn physical_data_journal_distinguishes_same_step_alias_from_xlat2()
-> Result<(), String> {
    let profile = current_profile();
    let source = patched_source(
        86,
        &[
            (0, b'j'),
            (1, b'p'),
            (2, b'i'),
            (83, b'j'),
            (84, b'p'),
            (85, b'v'),
        ],
        &[(41, 40), (42, 75), (50, 83)],
    )?;
    assert_eq!(source.get(84), Some(&72));
    let image =
        verify_source_physical_image_trace(profile, &source, &[], 13)
            .map_err(|error| format!("self-alias physical image: {error:?}"))?;
    assert_eq!(image.source.outcome, RunOutcome::Terminated {
        reason: malbolge::Termination::HaltInstruction,
        steps: 13,
    });
    assert_eq!(image.data_writes.len(), 2);
    let last = image.data_writes.last().ok_or("missing self-alias p")?;
    assert_eq!(*last, SourcePhysicalDataWrite {
        after: 72,
        before: 72,
        code_address: 84,
        data_address: 84,
        last_word_effect: None,
        opcode: b'p',
        trace_index: 11,
    });
    let code = image
        .code_fetches
        .iter()
        .find(|read| read.code_address == 84)
        .ok_or("self-alias fetch not found")?;
    assert_eq!(
        (code.trace_index, code.value, code.last_word_effect),
        (last.trace_index, last.before, None),
        "fetch precedes same-step store"
    );
    let cell = image
        .source
        .touched
        .iter()
        .find(|cell| cell.site == 84)
        .ok_or("missing self-alias cell")?;
    assert_eq!(cell.events, [CodeCellEvent::FetchSelfWrite {
        opcode: b'p',
        after: 72,
    }]);
    assert_eq!(cell.schedule.data_writes, 1);
    verify_self_alias_encryption(&image, cell.final_word)
}

fn verify_self_alias_encryption(
    image: &SourcePhysicalImageTrace,
    final_word: u32,
) -> Result<(), String> {
    let encrypted =
        malbolge::encrypt_profile_cell(72).ok_or("self-alias must encrypt")?;
    if final_word != encrypted {
        return Err(String::from("self-alias final word differs from XLAT2"));
    }
    let final_encryption = image
        .encryptions
        .iter()
        .find(|write| write.trace_index == 11)
        .ok_or("missing self-alias XLAT2 event")?;
    if *final_encryption
        != (SourcePhysicalEncryptionWrite {
            after: encrypted,
            code_address: 84,
            input_word: 72,
            prior_word: 72,
            target_address: 84,
            trace_index: 11,
        })
    {
        return Err(String::from("self-alias XLAT2 journal differs"));
    }
    Ok(())
}
