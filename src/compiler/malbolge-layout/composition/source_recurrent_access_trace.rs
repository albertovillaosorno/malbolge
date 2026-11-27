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
//   - Exact source-loaded memory and register access replay.
// - Must-Not:
//   - Admit general source-C frames or authorize guest publication.
// - Allows:
//   - Inputs: canonical graphical source and normative step traces.
//   - Outputs: authenticated contiguous execution through halt.
//   - Side effects: none.
// - Split-When:
//   - Multiple source execution geometries require different policies.
// - Merge-When:
//   - A general physical source replay owns the full transition journal.

use std::collections::BTreeMap;

use malbolge::{
    ProfileExecutionGeometry, ProfileMachine, ProfileMachineObservation,
    ProfileMemoryDelta, ProfileMemoryRead, ProfileMemoryReads,
    ProfileMemoryWrite, ProfileRegisterAccesses, ProfileRegisterSet,
    ProfileRegisters, ProfileStepTrace, StepOutcome, Termination, TraceInput,
    current_profile, decode_profile_instruction, encrypt_profile_cell,
    profile_crazy, profile_rotate,
};

use super::source_input_trace::source_recurrent_io::{
    SourceRecurrentIoEffect as Effect, SourceRecurrentIoError as Error,
};

const INVALID: Error = Error::InvalidTransitionBinding;
const MISMATCH: Error = Error::GuestTransitionMismatch;

type AccessFetch = (ProfileMemoryRead, u8);
type AccessStore = (ProfileMemoryRead, u32);

struct SourceMemory {
    source: Vec<u32>,
    tail: [u32; 6],
    writes: BTreeMap<u32, u32>,
}

impl SourceMemory {
    fn loader_word(&self, index: usize) -> Result<u32, Error> {
        let offset = index.checked_sub(self.source.len()).ok_or(MISMATCH)?;
        self.tail
            .get(offset.rem_euclid(self.tail.len()))
            .copied()
            .ok_or(MISMATCH)
    }

    fn matches(&self, words: &[u32]) -> bool {
        let Some((source, expanded)) =
            words.split_at_checked(self.source.len())
        else {
            return false;
        };
        if source != self.source
            || u32::try_from(words.len())
                != Ok(current_profile().memory_words())
        {
            return false;
        }
        // Reconcile all untouched loader words in the gaps between the
        // ordered writes, without constructing another full-width image.
        let mut offset = 0;
        for (&address, &value) in &self.writes {
            let Some(index) = usize::try_from(address)
                .ok()
                .and_then(|index| index.checked_sub(self.source.len()))
            else {
                return false;
            };
            let Some(gap) = expanded.get(offset..index) else {
                return false;
            };
            if !self.matches_loader(offset, gap)
                || expanded.get(index) != Some(&value)
            {
                return false;
            }
            offset = index.saturating_add(1);
        }
        expanded
            .get(offset..)
            .is_some_and(|gap| self.matches_loader(offset, gap))
    }

    fn matches_loader(&self, offset: usize, words: &[u32]) -> bool {
        let mut pattern = self.tail;
        pattern.rotate_left(offset.rem_euclid(self.tail.len()));
        let mut chunks = words.chunks_exact(pattern.len());
        chunks.all(|chunk| chunk == pattern)
            && pattern.get(..chunks.remainder().len())
                == Some(chunks.remainder())
    }

    fn new(source: &[u8]) -> Result<Self, Error> {
        let [.., older, previous] = source else {
            return Err(INVALID);
        };
        let length = u32::try_from(source.len()).map_err(|_error| INVALID)?;
        if length > current_profile().memory_words() {
            return Err(INVALID);
        }
        // This binding is the exact loaded graphical image, not an
        // unnormalized source file containing whitespace. Reject invalid
        // bytes even when the proposed trace would never fetch them.
        for (position, &byte) in source.iter().enumerate() {
            let address = u32::try_from(position).map_err(|_error| INVALID)?;
            if !matches!(
                decode_profile_instruction(u32::from(byte), address),
                Some(b'j' | b'i' | b'*' | b'p' | b'<' | b'/' | b'v' | b'o')
            ) {
                return Err(INVALID);
            }
        }
        // The initial expanded memory has a six-word recurrence after
        // the final two source words. Derive it from the source rather
        // than accepting arbitrary first-read values in the trace.
        let mut pair = [u32::from(*older), u32::from(*previous)];
        let mut tail = [0; 6];
        for word in &mut tail {
            let [left, right] = pair;
            *word = profile_crazy(left, right, current_profile().word_trits());
            pair = [right, *word];
        }
        let [left, right] = pair;
        let next = profile_crazy(left, right, current_profile().word_trits());
        let [first, second, ..] = tail;
        if next != first
            || profile_crazy(right, next, current_profile().word_trits())
                != second
        {
            return Err(INVALID);
        }
        Ok(Self {
            source: source.iter().copied().map(u32::from).collect(),
            tail,
            writes: BTreeMap::new(),
        })
    }

    fn read(&self, address: u32) -> Result<ProfileMemoryRead, Error> {
        if address >= current_profile().memory_words() {
            return Err(MISMATCH);
        }
        let index = usize::try_from(address).map_err(|_error| MISMATCH)?;
        let value = if let Some(&value) = self.source.get(index) {
            value
        } else if let Some(&value) = self.writes.get(&address) {
            value
        } else {
            self.loader_word(index)?
        };
        Ok(ProfileMemoryRead { address, value })
    }

    fn write(&mut self, address: u32, value: u32) -> Result<(), Error> {
        let capacity = current_profile().memory_words();
        if address >= capacity || value >= capacity {
            return Err(MISMATCH);
        }
        let index = usize::try_from(address).map_err(|_error| MISMATCH)?;
        if let Some(word) = self.source.get_mut(index) {
            *word = value;
        } else if value == self.loader_word(index)? {
            // Retain only deviations from the immutable loaded recurrence.
            // Recurrent arithmetic often restores an expanded scratch word.
            let _previous = self.writes.remove(&address);
        } else {
            let _previous = self.writes.insert(address, value);
        }
        Ok(())
    }
}

pub(super) struct SourceAccessTrace {
    index: usize,
    input: Vec<u8>,
    memory: SourceMemory,
    output: Vec<u8>,
    state: ProfileMachineObservation,
}

impl SourceAccessTrace {
    fn fetch(
        &self,
        trace: &ProfileStepTrace,
        index: usize,
    ) -> Result<AccessFetch, Error> {
        let profile = current_profile();
        let fetch = self.memory.read(self.state.registers.code_pointer)?;
        let opcode = decode_profile_instruction(fetch.value, fetch.address)
            .ok_or(MISMATCH)?;
        if self.state.termination.is_some()
            || index != self.index
            || trace.before != self.state
            || trace.register_accesses != accesses(opcode)
            || trace.profile != profile
            || trace.geometry != ProfileExecutionGeometry::canonical(profile)
            || trace.fetched_cell != Some(fetch.value)
            || trace.memory_reads.fetch != Some(fetch)
            || trace.decoded != Some(opcode)
        {
            return Err(MISMATCH);
        }
        Ok((fetch, opcode))
    }

    pub(super) fn finish(&self, vm: &ProfileMachine) -> Result<(), Error> {
        let observed = ProfileMachineObservation {
            input_consumed: vm.input_consumed(),
            output_len: vm.output().len(),
            registers: vm.registers(),
            termination: vm.termination(),
        };
        if self.state.termination != Some(Termination::HaltInstruction)
            || self.state != observed
            || vm.profile() != current_profile()
            || vm.geometry()
                != ProfileExecutionGeometry::canonical(current_profile())
            || vm.input() != self.input
            || vm.output() != self.output
            || !self.memory.matches(vm.memory())
        {
            return Err(MISMATCH);
        }
        Ok(())
    }

    fn halt(
        &mut self,
        trace: &ProfileStepTrace,
        fetch: ProfileMemoryRead,
        next: ProfileMachineObservation,
    ) -> Result<(), Error> {
        let terminated = ProfileMachineObservation {
            termination: Some(Termination::HaltInstruction),
            ..next
        };
        if trace.after != terminated
            || trace.result
                != Ok(StepOutcome::Terminated(Termination::HaltInstruction))
            || trace.memory_reads
                != (ProfileMemoryReads {
                    fetch: Some(fetch),
                    ..ProfileMemoryReads::default()
                })
            || trace.memory_delta != ProfileMemoryDelta::default()
        {
            return Err(MISMATCH);
        }
        self.state = terminated;
        Ok(())
    }

    pub(super) fn new(source: &[u8], input: &[u8]) -> Result<Self, Error> {
        Ok(Self {
            index: 0,
            input: input.to_vec(),
            memory: SourceMemory::new(source)?,
            output: Vec::new(),
            state: ProfileMachineObservation {
                input_consumed: 0,
                output_len: 0,
                registers: ProfileRegisters::default(),
                termination: None,
            },
        })
    }

    pub(super) fn observe(
        &mut self,
        trace: &ProfileStepTrace,
        index: usize,
        effect: Option<Effect>,
    ) -> Result<(), Error> {
        let (fetch, opcode) = self.fetch(trace, index)?;
        if let Some(Effect::Input(input)) = effect {
            let expected = self
                .input
                .get(self.state.input_consumed)
                .copied()
                .map_or(TraceInput::EndOfInput, TraceInput::Byte);
            if input != expected {
                return Err(MISMATCH);
            }
        }
        let mut next = self.state;
        plan_effect(trace, opcode, effect, &mut next)?;
        if opcode == b'v' {
            self.halt(trace, fetch, next)?;
        } else {
            self.step(trace, (fetch, opcode), next)?;
        }
        if let Some(Effect::Output(byte)) = effect {
            self.output.push(byte);
        }
        self.index = self.index.checked_add(1).ok_or(MISMATCH)?;
        Ok(())
    }

    fn plan_data(
        &self,
        opcode: u8,
        next: &mut ProfileRegisters,
        reads: &mut ProfileMemoryReads,
    ) -> Result<Option<AccessStore>, Error> {
        if !b"ji*p".contains(&opcode) {
            return Ok(None);
        }
        let read = self.memory.read(next.data_pointer)?;
        reads.data = Some(read);
        let value = match opcode {
            b'j' => {
                next.data_pointer = read.value;
                return Ok(None);
            },
            b'i' => {
                next.code_pointer = read.value;
                return Ok(None);
            },
            b'p' => profile_crazy(
                read.value,
                next.accumulator,
                current_profile().word_trits(),
            ),
            b'*' => {
                profile_rotate(read.value, current_profile().memory_words())
            },
            _ => return Err(MISMATCH),
        };
        next.accumulator = value;
        Ok(Some((read, value)))
    }

    fn step(
        &mut self,
        trace: &ProfileStepTrace,
        (fetch, opcode): AccessFetch,
        mut next: ProfileMachineObservation,
    ) -> Result<(), Error> {
        let mut reads = ProfileMemoryReads {
            fetch: Some(fetch),
            ..ProfileMemoryReads::default()
        };
        let data = self.plan_data(opcode, &mut next.registers, &mut reads)?;
        let target = self.memory.read(next.registers.code_pointer)?;
        let memory_delta = plan_encryption(data, target, &mut reads)?;
        next.registers.code_pointer = successor(next.registers.code_pointer);
        next.registers.data_pointer = successor(next.registers.data_pointer);
        if trace.result != Ok(StepOutcome::Continued)
            || trace.after != next
            || trace.memory_reads != reads
            || trace.memory_delta != memory_delta
        {
            return Err(MISMATCH);
        }
        for write in [memory_delta.data, memory_delta.encryption]
            .into_iter()
            .flatten()
        {
            self.memory.write(write.address, write.after)?;
        }
        self.state = next;
        Ok(())
    }

    pub(super) fn word(&self, address: u32) -> Result<u32, Error> {
        self.memory.read(address).map(|read| read.value)
    }
}

const fn accesses(opcode: u8) -> ProfileRegisterAccesses {
    if opcode == b'v' {
        return ProfileRegisterAccesses {
            reads: ProfileRegisterSet {
                accumulator: false,
                code_pointer: true,
                data_pointer: false,
            },
            writes: ProfileRegisterSet {
                accumulator: false,
                code_pointer: false,
                data_pointer: false,
            },
        };
    }
    ProfileRegisterAccesses {
        reads: ProfileRegisterSet {
            accumulator: matches!(opcode, b'p' | b'<'),
            code_pointer: true,
            data_pointer: true,
        },
        writes: ProfileRegisterSet {
            accumulator: matches!(opcode, b'p' | b'*' | b'/'),
            code_pointer: true,
            data_pointer: true,
        },
    }
}

fn delta(read: ProfileMemoryRead, value: u32) -> Option<ProfileMemoryWrite> {
    (value != read.value).then_some(ProfileMemoryWrite {
        address: read.address,
        before: read.value,
        after: value,
    })
}

fn plan_effect(
    trace: &ProfileStepTrace,
    opcode: u8,
    effect: Option<Effect>,
    next: &mut ProfileMachineObservation,
) -> Result<(), Error> {
    match (opcode, effect) {
        (b'/', Some(Effect::Input(input)))
            if trace.input == Some(input) && trace.output.is_none() =>
        {
            match input {
                TraceInput::Byte(byte) => {
                    next.registers.accumulator = u32::from(byte);
                    next.input_consumed =
                        next.input_consumed.checked_add(1).ok_or(MISMATCH)?;
                },
                TraceInput::EndOfInput => {
                    next.registers.accumulator = current_profile().eof_word();
                },
            }
        },
        (b'<', Some(Effect::Output(byte)))
            if trace.input.is_none()
                && trace.output == Some(byte)
                && next.registers.accumulator.rem_euclid(256)
                    == u32::from(byte) =>
        {
            next.output_len = next.output_len.checked_add(1).ok_or(MISMATCH)?;
        },
        (other, None)
            if !matches!(other, b'/' | b'<')
                && trace.input.is_none()
                && trace.output.is_none() => {},
        _ => return Err(MISMATCH),
    }
    Ok(())
}

fn plan_encryption(
    data: Option<AccessStore>,
    target: ProfileMemoryRead,
    reads: &mut ProfileMemoryReads,
) -> Result<ProfileMemoryDelta, Error> {
    // Arithmetic at C == D supplies the encryption input itself.
    // The VM records only the final combined write in that case.
    let same_cell = data.filter(|(read, _)| read.address == target.address);
    let pre_encryption = if let Some((_, value)) = same_cell {
        value
    } else {
        reads.encryption = Some(target);
        target.value
    };
    let encrypted = encrypt_profile_cell(pre_encryption).ok_or(MISMATCH)?;
    Ok(ProfileMemoryDelta {
        data: data
            .filter(|(read, _)| read.address != target.address)
            .and_then(|(read, value)| delta(read, value)),
        encryption: delta(target, encrypted),
    })
}

const fn successor(word: u32) -> u32 {
    word.saturating_add(1)
        .rem_euclid(current_profile().memory_words())
}

#[cfg(test)]
#[path = "../../../../tests/compiler/source_recurrent_access_trace.rs"]
mod tests;
