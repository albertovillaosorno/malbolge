// Copyright:
//   - Copyright © 2026 Alberto Villa Osorno.
// SPDX-License-Identifier:
//   - Apache-2.0
// Confidential:
//   - false
// License-File:
//   - LICENSE
// Boundary-Contract:
// - Owns:
//   - Source-locked reservations for the relocated EOF experiment.
// - Must-Not:
//   - Claim an executable complete source CFG or signed EOF normalization.
// - Allows:
//   - Inputs: canonical original checksum wire and real graphical guest.
//   - Outputs: exact reserved sites and independent source-I/O checks.
//   - Side effects: isolated normative VM replays.
// - Split-When:
//   - Complete source control and storage linking becomes available.
// - Merge-When:
//   - General source-locked physical linker tests subsume this witness.
// - Summary:
//   - Retains source identity while checking relocated guest limitations.

//! Original C23 checksum reservation and physical I/O boundary.

use std::str;

use malbolge::{TraceInput, current_profile};

use super::layout::typed_cfg_adapter::state_operations::GuestOperationBlock;
use super::layout::typed_cfg_adapter::state_relocation::{
    GuestAddressedCfgPlan, GuestCodeBlockPlacement, GuestCodeEdgeKind,
    GuestCodeEdgePadPlacement, GuestCodeEffectAnchor, GuestCodeInputAnchor,
    GuestCodeOperationAnchor, GuestCodeOperationEffect, GuestCodeProposals,
    GuestCodeSourcePlacement,
    bind_source_locked_cfg_code_targets_with_effect_anchors,
};
use super::layout::{
    AddressSelectedIndirectCase, AddressSelectedIndirectProbe,
    AddressSelectedIndirectProof, AddressSelectedSourceReturnError,
    AddressSelectedSourceReturnProbe, SourceBranchLanding, SourceInputProbe,
    SourceInputTraceError, SourcePhysicalTraceBudget,
    build_relocated_eof_branch_source, build_relocated_eof_parity_source,
    build_relocated_signed_eof_source, verify_address_selected_indirect_guest,
    verify_address_selected_indirect_guest_with_budget,
    verify_address_selected_source_return,
};

const FRAME: u32 = 7_174_417;
const BLOCKS: [GuestCodeBlockPlacement; 7] = [
    block(0, 0, 75, 76),
    block(1, 117, 118, 119),
    block(2, 120, 123, 124),
    block(3, 80, 84, 85),
    block(4, 85, 89, 90),
    block(5, 90, 97, 98),
    block(6, 126, 142, 143),
];
const PADS: [GuestCodeEdgePadPlacement; 4] = [
    pad(0, 1, 98, 107),
    pad(3, 5, 107, 112),
    pad(4, 5, 112, 117),
    pad(5, 1, 143, 152),
];
const PROPOSALS: GuestCodeProposals<'static> = GuestCodeProposals {
    code_blocks: &BLOCKS,
    edge_pads: &PADS,
};

const OPERATIONS: [GuestCodeOperationAnchor; 4] = [
    operation(0, 1, 53),
    operation(5, 2, 94),
    operation(6, 0, 140),
    operation(6, 1, 141),
];
const EFFECTS: [GuestCodeEffectAnchor; 4] = [
    effect(0, 0, 47),
    effect(0, 1, 44),
    effect(1, 1, 63),
    effect(1, 2, 64),
];
const READS: [GuestCodeInputAnchor; 2] = [
    GuestCodeInputAnchor {
        block: 0,
        code_address: 53,
        function: 0,
        ordinal: 1,
    },
    GuestCodeInputAnchor {
        block: 5,
        code_address: 94,
        function: 0,
        ordinal: 2,
    },
];
const BRANCH: SourceBranchLanding = SourceBranchLanding {
    after_inputs: 1,
    block: 1,
    false_landing: 126,
    function: 0,
    true_landing: 120,
};

const fn block(
    id: u32,
    start: u32,
    control: u32,
    end: u32,
) -> GuestCodeBlockPlacement {
    GuestCodeBlockPlacement {
        block: id,
        control_start: control,
        end_exclusive: end,
        function: 0,
        start,
    }
}

const fn pad(
    from: u32,
    to: u32,
    start: u32,
    end: u32,
) -> GuestCodeEdgePadPlacement {
    GuestCodeEdgePadPlacement {
        end_exclusive: end,
        function: 0,
        kind: GuestCodeEdgeKind::Jump,
        predecessor: from,
        start,
        successor: to,
    }
}

const fn operation(
    block: u32,
    ordinal: u32,
    code_address: u32,
) -> GuestCodeOperationAnchor {
    GuestCodeOperationAnchor {
        block,
        code_address,
        function: 0,
        ordinal,
    }
}

const fn effect(
    ordinal: u32,
    effect_index: u32,
    code_address: u32,
) -> GuestCodeEffectAnchor {
    GuestCodeEffectAnchor {
        block: 0,
        code_address,
        effect_index,
        function: 0,
        ordinal,
    }
}

fn checksum_wire() -> Result<Vec<u8>, String> {
    let digits = include_str!("typed-ir/golden/mutable-eof-checksum.hex")
        .trim_end()
        .strip_prefix("malbolge-typed-ir-v1:")
        .ok_or("missing original checksum wire prefix")?;
    let (pairs, remainder) = digits.as_bytes().as_chunks::<2>();
    if !remainder.is_empty() {
        return Err("odd original checksum wire digits".into());
    }
    pairs
        .iter()
        .map(|bytes| {
            let hex =
                str::from_utf8(bytes).map_err(|error| error.to_string())?;
            u8::from_str_radix(hex, 16).map_err(|error| error.to_string())
        })
        .collect()
}

fn physical_proof(
    source: &[u8],
) -> Result<AddressSelectedIndirectProof, String> {
    verify_address_selected_indirect_guest(
        current_profile(),
        AddressSelectedIndirectProbe {
            cases: [
                AddressSelectedIndirectCase {
                    input: &[0],
                    landing_address: 120,
                    pointer_cell: 117,
                },
                AddressSelectedIndirectCase {
                    input: &[],
                    landing_address: 126,
                    pointer_cell: 48,
                },
            ],
            indirect_code_cell: 118,
            input_code_cell: 53,
            selector_cell: 7_174_423,
            selector_code_cell: 107,
            selector_store_code_cell: 99,
            source,
            step_budget: 136,
        },
    )
    .map_err(|error| format!("paired route {error:?}"))
}

const fn source_probe<'source>(
    canonical: &'source [u8],
    source: &'source [u8],
    input: &'source [u8],
) -> AddressSelectedSourceReturnProbe<'source> {
    AddressSelectedSourceReturnProbe {
        branch: BRANCH,
        effect_anchors: &EFFECTS,
        operation_anchors: &OPERATIONS,
        proposals: PROPOSALS,
        source_input: SourceInputProbe {
            anchors: &READS,
            canonical,
            frame_base: FRAME,
            input,
            physical_source: source,
            step_budget: 136,
        },
    }
}

#[expect(
    clippy::panic_in_result_fn,
    reason = "exact original typed source reservation"
)]
#[test]
fn relocated_source_reservations_match_branch_and_eof_output()
-> Result<(), String> {
    let wire = checksum_wire()?;
    let plan = bind_source_locked_cfg_code_targets_with_effect_anchors(
        GuestCodeSourcePlacement::new(&wire, 156, FRAME),
        PROPOSALS,
        &OPERATIONS,
        &EFFECTS,
    )
    .map_err(|error| format!("original source plan: {error:?}"))?;
    assert_eq!(plan.code_blocks, BLOCKS, "seven original source blocks");
    assert_eq!(plan.edge_pads, PADS, "four original phi pads");
    let effects = plan
        .operation_effect_sites
        .iter()
        .filter_map(|site| match site.effect {
            GuestCodeOperationEffect::Store { destination, .. }
                if [44, 47, 63, 64, 140].contains(&site.code_address) =>
            {
                Some((site.code_address, destination))
            },
            GuestCodeOperationEffect::Input { .. }
            | GuestCodeOperationEffect::Output { .. }
            | GuestCodeOperationEffect::Store { .. }
            | GuestCodeOperationEffect::Compute => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        effects,
        [
            (44, 7_174_418),
            (47, 7_174_417),
            (63, 7_174_419),
            (64, 7_174_420),
            (140, 7_174_455)
        ],
        "exact source destination reservations"
    );
    assert_output_and_control_reservations(&plan)
}

#[expect(
    clippy::panic_in_result_fn,
    reason = "exact original output and control sites"
)]
fn assert_output_and_control_reservations(
    plan: &GuestAddressedCfgPlan,
) -> Result<(), String> {
    let output = plan
        .operation_effect_sites
        .iter()
        .find(|site| {
            matches!(site.effect, GuestCodeOperationEffect::Output { .. })
        })
        .ok_or("missing source output")?;
    let GuestCodeOperationEffect::Output { source } = output.effect else {
        return Err("wrong source effect".into());
    };
    assert_eq!(
        (
            output.block,
            output.ordinal,
            output.code_address,
            source.address
        ),
        (6, 1, 141, 7_174_455),
        "original checksum output"
    );
    for (kind, landing) in [
        (GuestCodeEdgeKind::WhenTrue, 120),
        (GuestCodeEdgeKind::WhenFalse, 126),
    ] {
        assert!(
            plan.control_edges.iter().any(|edge| {
                edge.predecessor == 1
                    && edge.kind == kind
                    && edge.control_address == 118
                    && edge.entry_address == landing
            }),
            "actual branch entry reservations"
        );
    }
    assert_eq!(
        plan.return_sites.first().map(|site| site.address),
        Some(142),
        "EOF halt reservation"
    );
    Ok(())
}

#[expect(
    clippy::panic_in_result_fn,
    reason = "exact source-bound I/O and omitted byte arm"
)]
#[test]
fn relocated_eof_source_return_io_passes_but_byte_arm_refuses()
-> Result<(), String> {
    let wire = checksum_wire()?;
    let guest = build_relocated_eof_branch_source(current_profile())
        .map_err(|error| format!("{error:?}"))?;
    let physical = physical_proof(&guest.source)?;
    let probe = source_probe(&wire, &guest.source, &[]);
    let receipt = verify_address_selected_source_return(&physical, &probe)
        .map_err(|error| format!("source EOF return: {error:?}"))?;
    assert_eq!(
        receipt.guest_output,
        [0],
        "real original checksum for empty stdin"
    );
    assert_eq!(receipt.bytes_consumed, 0, "true first EOF");
    let [input] = receipt.observations.as_slice() else {
        return Err("missing first source read".into());
    };
    assert_eq!(
        (
            input.block,
            input.ordinal,
            input.code_address,
            input.input,
            input.trace_index
        ),
        (0, 1, 53, TraceInput::EndOfInput, 53),
        "exact first C23 getchar"
    );
    let [output] = receipt.output_sites.as_slice() else {
        return Err("missing source output".into());
    };
    assert_eq!(
        (
            output.block,
            output.ordinal,
            output.code_address,
            output.byte,
            output.trace_index
        ),
        (6, 1, 141, 0, 134),
        "exact source ByteOutput"
    );
    let byte = source_probe(&wire, &guest.source, &[0]);
    assert_eq!(
        verify_address_selected_source_return(&physical, &byte),
        Err(AddressSelectedSourceReturnError::SourceInput(
            SourceInputTraceError::UnexpectedGuestInput
        )),
        "C120 is the loop-body entry, not the later C23 getchar"
    );
    Ok(())
}

#[expect(
    clippy::panic_in_result_fn,
    reason = "source/physical join refusal boundaries"
)]
#[test]
fn relocated_source_join_refuses_forged_control_and_replay()
-> Result<(), String> {
    use AddressSelectedSourceReturnError as Error;
    let wire = checksum_wire()?;
    let guest = build_relocated_eof_branch_source(current_profile())
        .map_err(|error| format!("{error:?}"))?;
    let physical = physical_proof(&guest.source)?;
    let probe = source_probe(&wire, &guest.source, &[]);
    let wrong_direction = SourceBranchLanding {
        false_landing: 120,
        true_landing: 126,
        ..BRANCH
    };
    assert_eq!(
        verify_address_selected_source_return(
            &physical,
            &AddressSelectedSourceReturnProbe {
                branch: wrong_direction,
                ..probe
            }
        ),
        Err(Error::InvalidBinding),
        "a swapped source branch is not a matching reservation"
    );
    assert_eq!(
        verify_address_selected_source_return(
            &physical,
            &AddressSelectedSourceReturnProbe {
                branch: SourceBranchLanding {
                    after_inputs: 0,
                    ..BRANCH
                },
                ..probe
            }
        ),
        Err(Error::InvalidBinding),
        "source conditional must follow the real first read"
    );
    assert_eq!(
        verify_address_selected_source_return(
            &physical,
            &source_probe(&wire, &guest.source, &[255])
        ),
        Err(Error::CaseNotProven),
        "physical proof only covers its own inputs"
    );
    assert_eq!(
        verify_address_selected_source_return(
            &physical,
            &source_probe(&wire, b"oo", &[])
        ),
        Err(Error::CaseNotProven),
        "same source cannot be replaced"
    );
    Ok(())
}

#[expect(
    clippy::panic_in_result_fn,
    reason = "exact output and halt reservation refusal"
)]
#[test]
fn relocated_source_join_refuses_other_output_and_halt_sites()
-> Result<(), String> {
    use AddressSelectedSourceReturnError as Error;
    let wire = checksum_wire()?;
    let guest = build_relocated_eof_branch_source(current_profile())
        .map_err(|error| format!("{error:?}"))?;
    let physical = physical_proof(&guest.source)?;
    let probe = source_probe(&wire, &guest.source, &[]);
    let wrong_output = [
        operation(0, 1, 53),
        operation(5, 2, 94),
        operation(6, 0, 139),
        operation(6, 1, 140),
    ];
    assert_eq!(
        verify_address_selected_source_return(
            &physical,
            &AddressSelectedSourceReturnProbe {
                operation_anchors: &wrong_output,
                ..probe
            }
        ),
        Err(Error::SourceInput(
            SourceInputTraceError::UnexpectedGuestOutput
        )),
        "a matching output value cannot borrow a different source effect"
    );
    let mut blocks = BLOCKS;
    let last = blocks.last_mut().ok_or("missing return block")?;
    last.control_start = 143;
    last.end_exclusive = 144;
    let mut pads = PADS;
    let backedge = pads.last_mut().ok_or("missing backedge")?;
    backedge.start = 144;
    backedge.end_exclusive = 153;
    assert_eq!(
        verify_address_selected_source_return(
            &physical,
            &AddressSelectedSourceReturnProbe {
                proposals: GuestCodeProposals {
                    code_blocks: &blocks,
                    edge_pads: &pads
                },
                ..probe
            }
        ),
        Err(Error::InvalidBinding),
        "actual halt cannot borrow a different reserved return"
    );
    Ok(())
}

#[expect(
    clippy::panic_in_result_fn,
    reason = "unimplemented source second input cannot occupy loop entry"
)]
#[test]
fn second_source_input_cannot_borrow_loop_entry() -> Result<(), String> {
    let wire = checksum_wire()?;
    let misplaced = [
        operation(0, 1, 53),
        operation(5, 2, 120),
        operation(6, 0, 140),
        operation(6, 1, 141),
    ];
    assert!(
        bind_source_locked_cfg_code_targets_with_effect_anchors(
            GuestCodeSourcePlacement::new(&wire, 156, FRAME),
            PROPOSALS,
            &misplaced,
            &EFFECTS,
        )
        .is_err(),
        "C120 belongs to block 2, not block 5's second source getchar"
    );
    Ok(())
}

#[expect(
    clippy::panic_in_result_fn,
    clippy::too_many_lines,
    reason = "source-bound signed EOF path and unchanged short admission"
)]
#[test]
fn relocated_signed_eof_binds_source_return_only() -> Result<(), String> {
    let wire = checksum_wire()?;
    let guest = build_relocated_signed_eof_source(current_profile())
        .map_err(|error| format!("signed EOF: {error:?}"))?;
    let physical = verify_address_selected_indirect_guest_with_budget(
        current_profile(),
        AddressSelectedIndirectProbe {
            cases: [
                AddressSelectedIndirectCase {
                    input: &[0],
                    landing_address: 120,
                    pointer_cell: 117,
                },
                AddressSelectedIndirectCase {
                    input: &[],
                    landing_address: 126,
                    pointer_cell: 48,
                },
            ],
            indirect_code_cell: 118,
            input_code_cell: 53,
            selector_cell: 7_174_423,
            selector_code_cell: 107,
            selector_store_code_cell: 99,
            source: &guest.source,
            step_budget: 6600,
        },
        SourcePhysicalTraceBudget::MarkerTape,
    )
    .map_err(|error| format!("long paired route: {error:?}"))?;
    let blocks = [
        block(0, 0, 75, 76),
        block(1, 117, 118, 119),
        block(2, 120, 123, 124),
        block(3, 80, 84, 85),
        block(4, 85, 89, 90),
        block(5, 90, 97, 98),
        block(6, 126, 6529, 6530),
    ];
    let pads = [
        pad(0, 1, 98, 107),
        pad(3, 5, 107, 112),
        pad(4, 5, 112, 117),
        pad(5, 1, 6530, 6539),
    ];
    let proposals = GuestCodeProposals {
        code_blocks: &blocks,
        edge_pads: &pads,
    };
    let operations = [
        operation(0, 1, 53),
        operation(5, 2, 94),
        operation(6, 0, 6527),
        operation(6, 1, 6528),
    ];
    let probe = AddressSelectedSourceReturnProbe {
        branch: BRANCH,
        effect_anchors: &EFFECTS,
        operation_anchors: &operations,
        proposals,
        source_input: SourceInputProbe {
            anchors: &READS,
            canonical: &wire,
            frame_base: FRAME,
            input: &[],
            physical_source: &guest.source,
            step_budget: 6600,
        },
    };
    assert_eq!(
        probe.source_input.verify_return_with_effect_anchors(
            proposals,
            &operations,
            &EFFECTS
        ),
        Err(SourceInputTraceError::InvalidProbeBound),
        "standalone source input verifier retains its short limit"
    );
    let receipt = verify_address_selected_source_return(&physical, &probe)
        .map_err(|error| format!("extended source EOF return: {error:?}"))?;
    assert_eq!(receipt.guest_output, [0]);
    assert_eq!(receipt.bytes_consumed, 0);
    let [input] = receipt.observations.as_slice() else {
        return Err("missing source input".into());
    };
    assert_eq!(
        (input.block, input.ordinal, input.code_address, input.input),
        (0, 1, 53, TraceInput::EndOfInput)
    );
    let [output] = receipt.output_sites.as_slice() else {
        return Err("missing source output".into());
    };
    assert_eq!(
        (
            output.block,
            output.ordinal,
            output.code_address,
            output.byte
        ),
        (6, 1, 6528, 0)
    );
    let byte = AddressSelectedSourceReturnProbe {
        source_input: SourceInputProbe {
            input: &[0],
            ..probe.source_input
        },
        ..probe
    };
    assert_eq!(
        verify_address_selected_source_return(&physical, &byte),
        Err(AddressSelectedSourceReturnError::SourceInput(
            SourceInputTraceError::UnexpectedGuestInput
        ))
    );
    Ok(())
}

#[expect(
    clippy::panic_in_result_fn,
    clippy::too_many_lines,
    reason = "exact original empty return and incomplete byte refusal"
)]
#[test]
fn relocated_composed_eof_binds_source_return_only() -> Result<(), String> {
    let wire = checksum_wire()?;
    let guest = build_relocated_eof_parity_source(current_profile())
        .map_err(|error| format!("composed EOF: {error:?}"))?;
    let physical = verify_address_selected_indirect_guest_with_budget(
        current_profile(),
        AddressSelectedIndirectProbe {
            cases: [
                AddressSelectedIndirectCase {
                    input: &[0, 128],
                    landing_address: guest.byte_entry,
                    pointer_cell: 7_174_485,
                },
                AddressSelectedIndirectCase {
                    input: &[],
                    landing_address: guest.eof_entry,
                    pointer_cell: 7_174_535,
                },
            ],
            indirect_code_cell: guest.guard_code_address,
            input_code_cell: guest.first_input_code_address,
            selector_cell: guest.class_address,
            selector_code_cell: guest.guard_selector_code_address,
            selector_store_code_cell: guest.class_store_code_address,
            source: &guest.source,
            step_budget: 24_000,
        },
        SourcePhysicalTraceBudget::ComposedMarkerTape,
    )
    .map_err(|error| format!("composed route: {error:?}"))?;
    // Only the reached EOF control and I/O reservations are authenticated.
    // The unimplemented arithmetic blocks have nonoverlapping reservations
    // in unused source cells, not executable source-C effects.
    let blocks = [
        block(0, 0, 75, 76),
        block(1, 117, 20_353, 20_354),
        block(2, 30_000, 32_944, 32_945),
        block(3, 33_000, 33_004, 33_005),
        block(4, 33_005, 33_009, 33_010),
        block(5, 33_010, 33_017, 33_018),
        block(6, 45_000, 47_697, 47_698),
    ];
    let pads = [
        pad(0, 1, 98, 107),
        pad(3, 5, 33_018, 33_023),
        pad(4, 5, 33_023, 33_028),
        pad(5, 1, 33_028, 33_037),
    ];
    let operations = [
        operation(0, 1, 53),
        operation(5, 2, 33_014),
        operation(6, 0, 47_695),
        operation(6, 1, 47_696),
    ];
    let reads = [READS[0], GuestCodeInputAnchor {
        code_address: 33_014,
        ..READS[1]
    }];
    let probe = AddressSelectedSourceReturnProbe {
        branch: SourceBranchLanding {
            false_landing: guest.eof_entry,
            true_landing: guest.byte_entry,
            ..BRANCH
        },
        effect_anchors: &EFFECTS,
        operation_anchors: &operations,
        proposals: GuestCodeProposals {
            code_blocks: &blocks,
            edge_pads: &pads,
        },
        source_input: SourceInputProbe {
            anchors: &reads,
            canonical: &wire,
            frame_base: FRAME,
            input: &[],
            physical_source: &guest.source,
            step_budget: 24_000,
        },
    };
    let receipt = verify_address_selected_source_return(&physical, &probe)
        .map_err(|error| format!("composed source EOF: {error:?}"))?;
    assert_eq!(receipt.guest_output, [0]);
    assert_eq!(receipt.bytes_consumed, 0);
    let [input] = receipt.observations.as_slice() else {
        return Err("missing source input".into());
    };
    assert_eq!(
        (input.code_address, input.input),
        (53, TraceInput::EndOfInput)
    );
    let [output] = receipt.output_sites.as_slice() else {
        return Err("missing source output".into());
    };
    assert_eq!(
        (
            output.block,
            output.ordinal,
            output.code_address,
            output.byte
        ),
        (6, 1, 47_696, 0)
    );
    let byte = AddressSelectedSourceReturnProbe {
        source_input: SourceInputProbe {
            input: &[0, 128],
            ..probe.source_input
        },
        ..probe
    };
    assert!(verify_address_selected_source_return(&physical, &byte).is_err());
    Ok(())
}

#[expect(
    clippy::panic_in_result_fn,
    reason = "original source SSA pair reservations"
)]
fn check_iteration_operations(
    blocks: &[GuestOperationBlock],
    guest: &super::layout::RelocatedFirstIterationSource,
) -> Result<(), String> {
    let body = blocks
        .iter()
        .find(|block| block.function == 0 && block.block == 5)
        .ok_or("missing body")?;
    for (ordinal, addresses) in [(1, guest.masked_pair), (2, guest.second_pair)]
    {
        let write = body
            .instructions
            .get(ordinal)
            .and_then(|op| op.write)
            .ok_or("missing source write")?;
        assert_eq!(
            write.words, 2,
            "source operation requires a signed or unsigned pair"
        );
        let low = FRAME.checked_add(write.offset).ok_or("overflow")?;
        assert_eq!(
            addresses,
            [low, low.checked_add(1).ok_or("overflow")?],
            "physical pair must match original source reservation"
        );
    }
    Ok(())
}

#[expect(
    clippy::panic_in_result_fn,
    reason = "original SSA and phi reservation binding"
)]
#[test]
fn first_iteration_matches_source_edge_reservations() -> Result<(), String> {
    let wire = checksum_wire()?;
    let prelink =
        super::layout::typed_cfg_adapter::prepare_canonical_dynamic_cfg(&wire)
            .map_err(|error| format!("prelink: {error:?}"))?;
    let guest = super::layout::build_relocated_first_iteration_source(
        current_profile(),
    )
    .map_err(|error| format!("iteration source: {error:?}"))?;
    check_iteration_operations(&prelink.operation_blocks, &guest)?;
    let edge = prelink
        .cell_edges
        .iter()
        .find(|edge| {
            (edge.function, edge.predecessor, edge.successor) == (0, 5, 1)
        })
        .ok_or("missing backedge")?;
    let [second_low, second_high] = guest.second_pair;
    let [mask_low, mask_high] = guest.masked_pair;
    assert_eq!(edge.snapshots.len(), 4);
    assert_eq!(edge.commits.len(), 4);
    for ((copy, source), destination) in edge
        .snapshots
        .iter()
        .zip([second_low, second_high, mask_low, mask_high])
        .zip(guest.phi_snapshot_words)
    {
        assert_eq!(FRAME.checked_add(copy.source), Some(source));
        assert_eq!(FRAME.checked_add(copy.destination), Some(destination));
    }
    for ((copy, source), destination) in edge
        .commits
        .iter()
        .zip(guest.phi_snapshot_words)
        .zip(guest.phi_header_words)
    {
        assert_eq!(FRAME.checked_add(copy.source), Some(source));
        assert_eq!(FRAME.checked_add(copy.destination), Some(destination));
    }
    Ok(())
}
