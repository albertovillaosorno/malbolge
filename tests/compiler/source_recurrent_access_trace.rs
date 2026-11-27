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
//   - Input, memory and final-state controls for the source-loaded shadow.
// - Must-Not:
//   - Admit guest artifacts or replace the whole-C publication witness.
// - Allows:
//   - Inputs: actual normative execution and modified final checkpoints.
//   - Outputs: exact final-state acceptance and mutation refusals.
//   - Side effects: isolated VM execution and checkpoint construction.
// - Split-When:
//   - Separate geometries need different final-state policies.
// - Merge-When:
//   - General source transition replay owns these checks.

use malbolge::{
    ProfileExecutionGeometry, ProfileMachine, ProfileMachineIoState,
    ProfileMachineState, ProfileMemoryRead, ProfileMemoryWrite,
    ProfileStepTrace, RunOutcome, StepOutcome, Termination, TraceInput,
    current_profile, decode_profile_instruction, encrypt_profile_cell,
    historical_profile,
};

use super::{
    Effect, Error, INVALID, MISMATCH, SourceAccessTrace, SourceMemory,
};

const INPUT: u8 = 128;

type NoIoExecution = (ProfileMachine, Vec<ProfileStepTrace>);

#[derive(Clone, Copy, Debug)]
enum Mutation {
    Input,
    Output,
    TailEnd,
    TailStart,
}

#[derive(Clone, Copy, Debug)]
enum TraceMutation {
    AfterRegister,
    BeforeRegister,
    CodeRead,
    DataRead,
    Decoded,
    EncryptionRead,
    EncryptionWrite,
    FetchedCell,
    Geometry,
    Input,
    InputCount,
    Output,
    OutputCount,
    Profile,
    RegisterRead,
    RegisterWrite,
    Result,
    Termination,
}

impl TraceMutation {
    const ALL: [Self; 18] = [
        Self::AfterRegister,
        Self::BeforeRegister,
        Self::CodeRead,
        Self::DataRead,
        Self::Decoded,
        Self::EncryptionRead,
        Self::EncryptionWrite,
        Self::FetchedCell,
        Self::Geometry,
        Self::Input,
        Self::InputCount,
        Self::Output,
        Self::OutputCount,
        Self::Profile,
        Self::RegisterRead,
        Self::RegisterWrite,
        Self::Result,
        Self::Termination,
    ];

    fn alter(self, mut trace: ProfileStepTrace) -> ProfileStepTrace {
        const READ: ProfileMemoryRead =
            ProfileMemoryRead { address: 0, value: 0 };
        const WRITE: ProfileMemoryWrite = ProfileMemoryWrite {
            address: 0,
            before: 0,
            after: 1,
        };
        match self {
            Self::AfterRegister => trace.after.registers.accumulator ^= 1,
            Self::BeforeRegister => trace.before.registers.data_pointer ^= 1,
            Self::CodeRead => trace.memory_reads.fetch = None,
            Self::DataRead => trace.memory_reads.data = Some(READ),
            Self::Decoded => trace.decoded = None,
            Self::EncryptionRead => {
                trace.memory_reads.encryption =
                    remove_or_insert(trace.memory_reads.encryption, READ);
            },
            Self::EncryptionWrite => {
                trace.memory_delta.encryption =
                    remove_or_insert(trace.memory_delta.encryption, WRITE);
            },
            Self::FetchedCell => trace.fetched_cell = None,
            Self::Geometry => {
                trace.geometry =
                    ProfileExecutionGeometry::canonical(historical_profile());
            },
            Self::Input => {
                trace.input =
                    remove_or_insert(trace.input, TraceInput::EndOfInput);
            },
            Self::InputCount => {
                trace.after.input_consumed =
                    trace.after.input_consumed.saturating_add(1);
            },
            Self::Output => {
                trace.output = remove_or_insert(trace.output, 0);
            },
            Self::OutputCount => {
                trace.after.output_len =
                    trace.after.output_len.saturating_add(1);
            },
            Self::Profile => trace.profile = historical_profile(),
            Self::RegisterRead => {
                trace.register_accesses.reads.accumulator =
                    !trace.register_accesses.reads.accumulator;
            },
            Self::RegisterWrite => {
                trace.register_accesses.writes.data_pointer =
                    !trace.register_accesses.writes.data_pointer;
            },
            Self::Result => trace.result = Ok(altered_result(&trace)),
            Self::Termination => {
                trace.after.termination = remove_or_insert(
                    trace.after.termination,
                    Termination::HaltInstruction,
                );
            },
        }
        trace
    }
}

fn altered_result(trace: &ProfileStepTrace) -> StepOutcome {
    if trace.result == Ok(StepOutcome::Continued) {
        StepOutcome::Terminated(Termination::HaltInstruction)
    } else {
        StepOutcome::Continued
    }
}

const fn remove_or_insert<Value>(
    original: Option<Value>,
    value: Value,
) -> Option<Value>
where
    Value: Copy,
{
    if original.is_some() {
        None
    } else {
        Some(value)
    }
}

fn graphical_source() -> Result<Vec<u8>, String> {
    graphical_opcodes(b"/<v")
}

fn graphical_opcodes(opcodes: &[u8]) -> Result<Vec<u8>, String> {
    opcodes
        .iter()
        .copied()
        .enumerate()
        .map(|(index, opcode)| {
            let address =
                u32::try_from(index).map_err(|error| error.to_string())?;
            (33..=126u8)
                .find(|byte| {
                    decode_profile_instruction(u32::from(*byte), address)
                        == Some(opcode)
                })
                .ok_or_else(|| format!("missing graphical opcode {opcode}"))
        })
        .collect()
}

fn mutated_checkpoint(
    vm: &ProfileMachine,
    source_len: usize,
    mutation: Mutation,
) -> Result<ProfileMachine, String> {
    let mut input = vm.input().to_vec();
    let mut output = vm.output().to_vec();
    let mut memory = vm.memory().to_vec();
    match mutation {
        Mutation::Input => {
            *input.first_mut().ok_or("missing consumed input")? = 0;
        },
        Mutation::Output => {
            *output.first_mut().ok_or("missing output")? = 0;
        },
        Mutation::TailStart => {
            let word = memory.get_mut(source_len).ok_or("missing tail")?;
            *word = word
                .saturating_add(1)
                .rem_euclid(current_profile().memory_words());
        },
        Mutation::TailEnd => {
            let word = memory.last_mut().ok_or("missing final word")?;
            *word = word
                .saturating_add(1)
                .rem_euclid(current_profile().memory_words());
        },
    }
    let io = ProfileMachineIoState::new(
        input,
        vm.input_consumed(),
        output,
        vm.termination(),
    )
    .map_err(|error| error.to_string())?;
    let state =
        ProfileMachineState::new(current_profile(), memory, vm.registers(), io)
            .map_err(|error| error.to_string())?;
    Ok(ProfileMachine::from_snapshot(state))
}

#[test]
fn source_recurrent_access_matches_sparse_loader_gaps() -> Result<(), String> {
    let source = graphical_source()?;
    let vm =
        ProfileMachine::from_source(current_profile(), &source, Vec::new())
            .map_err(|error| error.to_string())?;
    let mut words = vm.memory().to_vec();
    let mut shadow = SourceMemory::new(&source)
        .map_err(|error| format!("shadow: {error:?}"))?;
    if !shadow.matches(&words) {
        return Err("actual loader image refused".to_owned());
    }
    // Model sparse changed words in a copy of the actual loader image.
    // The gaps cover every rotation of the six-word loader recurrence.
    let start = source.len();
    for offset in [0usize, 7, 14, 21, 28, 35, 42, 43, 46] {
        let index = start.saturating_add(offset);
        let address =
            u32::try_from(index).map_err(|error| error.to_string())?;
        let word = words.get_mut(index).ok_or("missing changed word")?;
        let changed = word
            .saturating_add(1)
            .rem_euclid(current_profile().memory_words());
        shadow
            .write(address, changed)
            .map_err(|error| format!("write: {error:?}"))?;
        *word = changed;
    }
    if !shadow.matches(&words) {
        return Err("matching sparse image refused".to_owned());
    }
    // A changed word and interior gaps with all six starting phases must
    // refuse even though the remaining image is still identical.
    for offset in [0usize, 1, 8, 15, 22, 29, 36, 44, 47] {
        let index = start.saturating_add(offset);
        let prior = *words.get(index).ok_or("missing mutation word")?;
        *words.get_mut(index).ok_or("missing mutation word")? = prior
            .saturating_add(1)
            .rem_euclid(current_profile().memory_words());
        if shadow.matches(&words) {
            return Err(format!("accepted mutated word at offset {offset}"));
        }
        *words.get_mut(index).ok_or("missing restored word")? = prior;
    }
    if !shadow.matches(&words)
        || shadow.matches(
            words
                .get(..words.len().saturating_sub(1))
                .ok_or("missing truncated image")?,
        )
    {
        return Err("restored or truncated image mismatch".to_owned());
    }
    Ok(())
}

#[test]
fn source_recurrent_access_rejects_forged_final_checkpoint()
-> Result<(), String> {
    let source = graphical_source()?;
    let mut vm =
        ProfileMachine::from_source(current_profile(), &source, vec![INPUT])
            .map_err(|error| error.to_string())?;
    let mut audit = SourceAccessTrace::new(&source, &[INPUT])
        .map_err(|error| format!("shadow: {error:?}"))?;
    let events = [
        Some(Effect::Input(TraceInput::Byte(INPUT))),
        Some(Effect::Output(INPUT)),
        None,
    ];
    let mut index = 0usize;
    let mut result = Ok(());
    let outcome = vm
        .run_traced(events.len(), &mut |trace| {
            if result.is_ok() {
                result = events
                    .get(index)
                    .ok_or(MISMATCH)
                    .and_then(|event| audit.observe(trace, index, *event));
            }
            index = index.saturating_add(1);
        })
        .map_err(|error| error.to_string())?;
    if outcome
        != (RunOutcome::Terminated {
            reason: Termination::HaltInstruction,
            steps: events.len(),
        })
        || index != events.len()
    {
        return Err("wrong physical witness outcome".to_owned());
    }
    result.map_err(|error| format!("actual trace: {error:?}"))?;
    audit
        .finish(&vm)
        .map_err(|error| format!("actual final state: {error:?}"))?;
    let mut accepted = Vec::new();
    for mutation in [
        Mutation::Input,
        Mutation::Output,
        Mutation::TailStart,
        Mutation::TailEnd,
    ] {
        let forged = mutated_checkpoint(&vm, source.len(), mutation)?;
        if audit.finish(&forged) != Err(MISMATCH) {
            accepted.push(mutation);
        }
    }
    if !accepted.is_empty() {
        return Err(format!(
            "accepted final checkpoint mutations: {accepted:?}"
        ));
    }
    Ok(())
}

#[test]
fn source_recurrent_access_rejects_wrong_input_binding() -> Result<(), String> {
    let source = graphical_source()?;
    let mut vm =
        ProfileMachine::from_source(current_profile(), &source, vec![INPUT])
            .map_err(|error| error.to_string())?;
    let mut actual = None;
    let outcome = vm
        .step_traced(&mut |trace| actual = Some(*trace))
        .map_err(|error| error.to_string())?;
    let trace = actual.ok_or("missing input trace")?;
    if outcome != StepOutcome::Continued
        || trace.input != Some(TraceInput::Byte(INPUT))
    {
        return Err("wrong actual input effect".to_owned());
    }
    // Even a matching projected event and genuine trace must refuse if
    // they do not match the immutable input stream bound to the audit.
    let effect = Some(Effect::Input(TraceInput::Byte(INPUT)));
    for stream in [&[][..], &[0][..]] {
        let mut audit = SourceAccessTrace::new(&source, stream)
            .map_err(|error| format!("shadow: {error:?}"))?;
        if audit.observe(&trace, 0, effect) != Err(MISMATCH) {
            return Err(format!("accepted wrong bound stream: {stream:?}"));
        }
    }
    let mut audit = SourceAccessTrace::new(&source, &[INPUT])
        .map_err(|error| format!("shadow: {error:?}"))?;
    audit
        .observe(&trace, 0, effect)
        .map_err(|error| format!("actual input effect: {error:?}"))
}

#[test]
fn source_recurrent_access_rejects_invalid_loaded_image() -> Result<(), String>
{
    let source = graphical_source()?;
    let mut invalid = source.clone();
    let invalid_opcode = (33..=126u8)
        .find(|byte| {
            decode_profile_instruction(u32::from(*byte), 1)
                .is_some_and(|opcode| !b"ji*p/<vo".contains(&opcode))
        })
        .ok_or("missing invalid graphical opcode")?;
    *invalid.get_mut(1).ok_or("missing source cell")? = invalid_opcode;
    let mut whitespace = source.clone();
    whitespace.push(b' ');
    let mut nongraphical = source.clone();
    nongraphical.push(0);
    for bad in [
        [].as_slice(),
        source.get(..1).ok_or("missing first cell")?,
        invalid.as_slice(),
        whitespace.as_slice(),
        nongraphical.as_slice(),
    ] {
        if !matches!(SourceMemory::new(bad), Err(INVALID)) {
            return Err("accepted invalid loaded source".to_owned());
        }
    }
    let mut shadow = SourceMemory::new(&source)
        .map_err(|error| format!("shadow: {error:?}"))?;
    let capacity = current_profile().memory_words();
    for (address, value) in [(capacity, 0), (0, capacity)] {
        if shadow.write(address, value) != Err(MISMATCH) {
            return Err("accepted out-of-domain store".to_owned());
        }
    }
    Ok(())
}

fn no_io_execution(
    source: &[u8],
    steps: usize,
) -> Result<NoIoExecution, String> {
    let mut vm =
        ProfileMachine::from_source(current_profile(), source, Vec::new())
            .map_err(|error| error.to_string())?;
    let mut traces = Vec::new();
    let outcome = vm
        .run_traced(steps, &mut |trace| traces.push(*trace))
        .map_err(|error| error.to_string())?;
    if outcome
        != (RunOutcome::Terminated {
            reason: Termination::HaltInstruction,
            steps,
        })
        || traces.len() != steps
    {
        return Err("wrong no-I/O witness outcome".to_owned());
    }
    Ok((vm, traces))
}

fn replay_no_io(
    source: &[u8],
    traces: &[ProfileStepTrace],
) -> Result<SourceAccessTrace, Error> {
    let mut audit = SourceAccessTrace::new(source, &[])?;
    for (index, trace) in traces.iter().enumerate() {
        audit.observe(trace, index, None)?;
    }
    Ok(audit)
}

fn refuse_altered_step(
    source: &[u8],
    prefix: &[ProfileStepTrace],
    altered: &ProfileStepTrace,
) -> Result<(), String> {
    let mut audit = replay_no_io(source, prefix)
        .map_err(|error| format!("actual prefix: {error:?}"))?;
    if audit.observe(altered, prefix.len(), None) != Err(MISMATCH) {
        return Err("accepted altered physical step".to_owned());
    }
    Ok(())
}

#[test]
fn source_recurrent_access_combines_aliased_rotation_and_encryption()
-> Result<(), String> {
    // At position 13, '*' is graphical byte 120. With C == D,
    // rotating it yields graphical byte 40 before self-encryption.
    let source = graphical_opcodes(b"ooooooooooooo*v")?;
    let (vm, traces) = no_io_execution(&source, 15)?;
    let prefix = traces.get(..13).ok_or("missing no-op prefix")?;
    let rotate = traces.get(13).ok_or("missing rotate")?;
    let read = ProfileMemoryRead { address: 13, value: 120 };
    let final_value =
        encrypt_profile_cell(40).ok_or("missing encryption value")?;
    let combined = ProfileMemoryWrite {
        address: read.address,
        before: read.value,
        after: final_value,
    };
    if rotate.memory_reads.fetch != Some(read)
        || rotate.memory_reads.data != Some(read)
        || rotate.memory_reads.encryption.is_some()
        || rotate.memory_delta.data.is_some()
        || rotate.memory_delta.encryption != Some(combined)
        || rotate.after.registers.accumulator != 40
    {
        return Err("wrong aliased rotation witness".to_owned());
    }
    replay_no_io(&source, &traces)
        .and_then(|audit| audit.finish(&vm))
        .map_err(|error| format!("actual aliased trace: {error:?}"))?;
    let mut extra_read = *rotate;
    extra_read.memory_reads.encryption = Some(read);
    refuse_altered_step(&source, prefix, &extra_read)?;
    let mut split_write = *rotate;
    split_write.memory_delta.data =
        Some(ProfileMemoryWrite { after: 40, ..combined });
    refuse_altered_step(&source, prefix, &split_write)?;
    let mut intermediate_before = *rotate;
    intermediate_before.memory_delta.encryption =
        Some(ProfileMemoryWrite { before: 40, ..combined });
    refuse_altered_step(&source, prefix, &intermediate_before)
}

#[test]
fn source_recurrent_access_encrypts_jump_target() -> Result<(), String> {
    // 'i' at position zero has graphical byte 98, so C == D == 0
    // transfers to cell 98, encrypts that cell, then increments to 99.
    let mut opcodes = vec![b'o'; 100];
    *opcodes.first_mut().ok_or("missing entry")? = b'i';
    *opcodes.last_mut().ok_or("missing halt")? = b'v';
    let source = graphical_opcodes(&opcodes)?;
    let (vm, traces) = no_io_execution(&source, 2)?;
    let jump = traces.first().ok_or("missing jump")?;
    let fetch = ProfileMemoryRead { address: 0, value: 98 };
    let target = ProfileMemoryRead {
        address: 98,
        value: u32::from(*source.get(98).ok_or("missing jump target")?),
    };
    if jump.memory_reads.fetch != Some(fetch)
        || jump.memory_reads.data != Some(fetch)
        || jump.memory_reads.encryption != Some(target)
        || jump.after.registers.code_pointer != 99
        || jump.after.registers.data_pointer != 1
    {
        return Err("wrong jump witness".to_owned());
    }
    replay_no_io(&source, &traces)
        .and_then(|audit| audit.finish(&vm))
        .map_err(|error| format!("actual jump trace: {error:?}"))?;
    let mut wrong_read = *jump;
    wrong_read.memory_reads.encryption = Some(fetch);
    refuse_altered_step(&source, &[], &wrong_read)?;
    let mut wrong_write = *jump;
    wrong_write.memory_delta.encryption = Some(ProfileMemoryWrite {
        address: fetch.address,
        before: fetch.value,
        after: encrypt_profile_cell(fetch.value)
            .ok_or("missing fetch encryption")?,
    });
    refuse_altered_step(&source, &[], &wrong_write)
}

#[test]
fn source_recurrent_access_retires_restored_loader_words() -> Result<(), String>
{
    let source = graphical_source()?;
    let vm =
        ProfileMachine::from_source(current_profile(), &source, Vec::new())
            .map_err(|error| error.to_string())?;
    let mut image = vm.memory().to_vec();
    let mut shadow = SourceMemory::new(&source)
        .map_err(|error| format!("shadow: {error:?}"))?;
    let start = source.len();
    let end = image.len().checked_sub(1).ok_or("empty memory")?;
    let addresses = [
        start,
        start.saturating_add(1),
        start.saturating_add(2),
        start.saturating_add(3),
        start.saturating_add(4),
        start.saturating_add(5),
        end,
    ];
    change_loader_words(&mut shadow, &mut image, addresses)?;
    // Source modifications must not redefine the initially expanded tail,
    // even when the last original graphical byte is overwritten.
    let seed = start.checked_sub(1).ok_or("missing source seed")?;
    let seed_address =
        u32::try_from(seed).map_err(|error| error.to_string())?;
    shadow
        .write(seed_address, 0)
        .map_err(|error| format!("source write: {error:?}"))?;
    *image.get_mut(seed).ok_or("missing seed word")? = 0;
    restore_loader_words(&mut shadow, &mut image, vm.memory(), addresses)?;
    if !shadow.writes.is_empty()
        || !shadow.matches(&image)
        || shadow.matches(vm.memory())
    {
        return Err(
            "restored tail or changed source not authenticated".to_owned()
        );
    }
    let original_seed =
        *vm.memory().get(seed).ok_or("missing original seed")?;
    shadow
        .write(seed_address, original_seed)
        .map_err(|error| format!("seed restore: {error:?}"))?;
    if !shadow.matches(vm.memory()) {
        return Err("restored loaded image refused".to_owned());
    }
    Ok(())
}

fn replay_prefix(
    source: &[u8],
    traces: &[ProfileStepTrace],
    effects: &[Option<Effect>],
) -> Result<SourceAccessTrace, Error> {
    let mut audit = SourceAccessTrace::new(source, &[INPUT])?;
    for (index, trace) in traces.iter().enumerate() {
        audit.observe(trace, index, *effects.get(index).ok_or(MISMATCH)?)?;
    }
    Ok(audit)
}

#[test]
fn source_recurrent_access_refuses_single_field_trace_mutations()
-> Result<(), String> {
    // The second physical input reaches EOF after the first consumes 128.
    let source = graphical_opcodes(b"//<ov")?;
    let effects = [
        Some(Effect::Input(TraceInput::Byte(INPUT))),
        Some(Effect::Input(TraceInput::EndOfInput)),
        Some(Effect::Output(106)),
        None,
        None,
    ];
    let mut vm =
        ProfileMachine::from_source(current_profile(), &source, vec![INPUT])
            .map_err(|error| error.to_string())?;
    let mut traces = Vec::new();
    let outcome = vm
        .run_traced(effects.len(), &mut |trace| traces.push(*trace))
        .map_err(|error| error.to_string())?;
    if outcome
        != (RunOutcome::Terminated {
            reason: Termination::HaltInstruction,
            steps: effects.len(),
        })
        || traces.len() != effects.len()
    {
        return Err("actual byte/EOF fixture did not halt".to_owned());
    }
    replay_prefix(&source, &traces, &effects)
        .and_then(|audit| audit.finish(&vm))
        .map_err(|error| format!("actual trace: {error:?}"))?;
    for (index, (trace, effect)) in traces.iter().zip(effects).enumerate() {
        let prefix = traces.get(..index).ok_or("missing prefix")?;
        for mutation in TraceMutation::ALL {
            let altered = mutation.alter(*trace);
            let mut audit = replay_prefix(&source, prefix, &effects)
                .map_err(|error| format!("actual prefix: {error:?}"))?;
            if altered == *trace
                || audit.observe(&altered, index, effect) != Err(MISMATCH)
            {
                return Err(format!(
                    "accepted mutation {mutation:?} at {index}"
                ));
            }
        }
    }
    Ok(())
}

fn change_loader_words(
    shadow: &mut SourceMemory,
    image: &mut [u32],
    addresses: [usize; 7],
) -> Result<(), String> {
    for (count, index) in addresses.into_iter().enumerate() {
        let original = *image.get(index).ok_or("missing loader word")?;
        let address =
            u32::try_from(index).map_err(|error| error.to_string())?;
        let changed = original
            .saturating_add(1)
            .rem_euclid(current_profile().memory_words());
        shadow
            .write(address, changed)
            .map_err(|error| format!("write: {error:?}"))?;
        *image.get_mut(index).ok_or("missing image word")? = changed;
        if shadow.writes.len() != count.saturating_add(1) {
            return Err("did not retain each changed loader word".to_owned());
        }
    }
    if !shadow.matches(image) {
        return Err("modified image refused".to_owned());
    }
    Ok(())
}

fn restore_loader_words(
    shadow: &mut SourceMemory,
    image: &mut [u32],
    pristine: &[u32],
    addresses: [usize; 7],
) -> Result<(), String> {
    for index in addresses.into_iter().rev() {
        let original = *pristine.get(index).ok_or("missing original word")?;
        let address =
            u32::try_from(index).map_err(|error| error.to_string())?;
        shadow
            .write(address, original)
            .map_err(|error| format!("restore: {error:?}"))?;
        *image.get_mut(index).ok_or("missing restored word")? = original;
        if shadow.writes.contains_key(&address)
            || shadow.read(address).map(|read| read.value) != Ok(original)
        {
            return Err("restored word retained or changed".to_owned());
        }
    }
    Ok(())
}
