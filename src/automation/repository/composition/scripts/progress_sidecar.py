# Copyright:
#   - Copyright © 2026 Alberto Villa Osorno.
# SPDX-License-Identifier:
#   - Apache-2.0
# Confidential:
#   - false
# License-File:
#   - LICENSE
#
# Boundary-Contract:
# - Owns:
#   - Reference validation and atomic persistence for progress sidecar v1.
# - Must-Not:
#   - Publish final artifacts or infer compiler/checkpoint semantics.
# - Allows:
#   - Inputs: one explicit progress record and same-filesystem output path.
#   - Outputs: canonical JSON, validated records, exact timing summaries,
#     verified portable metadata/state bytes, immutable generations, and atomic
#     sidecar replacement.
#   - Side effects: immutable generation creation and atomic sidecar update.
# - Split-When:
#   - Product compiler or accelerator adapters gain independent persistence.
# - Merge-When:
#   - Another module owns this exact cross-language sidecar contract.
# - Summary:
#   - Fail-closed reference implementation of `malbolge-progress-v1`.
# - Description:
#   - Validates identity, timing, checkpoint, and publication invariants.
# - Usage:
#   - Construct, validate, encode, inspect, extract, or durably write one
#     sidecar/checkpoint generation.
# - Defaults:
#   - Unknown keys, duplicate keys, stale fingerprints, and torn pairs fail.
#

"""Reference implementation of the versioned Malbolge progress sidecar."""

from __future__ import annotations

from base64 import b64decode
from base64 import b64encode
from binascii import Error as BinasciiError
from contextlib import contextmanager
from dataclasses import asdict
from dataclasses import dataclass
from dataclasses import fields
from datetime import UTC
from datetime import datetime
from enum import Enum
import hashlib
from hashlib import sha256
from importlib import import_module
from io import FileIO
from io import TextIOWrapper
import json
import os
from pathlib import Path
import re
import stat
from struct import calcsize
import sys
import tempfile
from time import monotonic_ns
from time import sleep
from typing import Final
from typing import Never
from typing import Protocol
from typing import TYPE_CHECKING
from typing import cast
from urllib.parse import quote_from_bytes

if TYPE_CHECKING:
    from collections.abc import Callable
    from collections.abc import Generator
    from collections.abc import Iterable
    from types import GetSetDescriptorType
    from typing import BinaryIO

_NATIVE_PATH_TYPE: Final = type(Path())
_NATIVE_JSON_DECODER: Final = json.JSONDecoder
_NATIVE_JSON_ENCODER: Final = json.JSONEncoder
_NATIVE_PERCENT_ENCODER: Final = quote_from_bytes
_NATIVE_FSENCODE: Final = os.fsencode
_EXCEPTION_DICT: Final = cast(
    "GetSetDescriptorType", BaseException.__dict__["__dict__"]
)
SCHEMA_ID: Final = "malbolge-progress-v1"
CHECKPOINT_SCHEMA_ID: Final = "malbolge-checkpoint-v1"
COMPATIBILITY_PREFIX: Final = "malbolge-progress-compat-v1:sha256:"
TERMINAL_STATUSES: Final = frozenset({"cancelled", "completed", "failed"})
_CALLBACK_ERRORS: Final = (Exception,)
# The public CLI contains ordinary dependency faults without swallowing exits.
_OPERATOR_ERRORS: Final = (Exception,)
_OUTPUT_STREAM_ERRORS: Final = (
    OSError,
    ValueError,
    RuntimeError,
    AttributeError,
    TypeError,
)
_CHECKPOINT_INFO_FLAG: Final = "--checkpoint-info"
_CHECKPOINT_INFO_ARGUMENT_COUNT: Final = 2
_EXTRACT_CHECKPOINT_FLAG: Final = "--extract-checkpoint"
_EXTRACT_ARGUMENT_COUNT: Final = 3
_FOLLOW_FLAG: Final = "--follow"
_FOLLOW_ARGUMENT_COUNT: Final = 2
_FOLLOW_INTERVAL_SECONDS: Final = 1.0
_MAX_SIDECAR_BYTES: Final = 1_048_576
_RAW_READ_CHUNK_BYTES: Final = 65_536
_MAX_NATIVE_FILE_DESCRIPTOR: Final = (1 << (8 * calcsize("@i") - 1)) - 1
_MAX_STAGING_PREFIX_BYTES: Final = 128
_MAX_PORTABLE_FILENAME_COMPONENT_BYTES: Final = 255
_STAGING_DIGEST_HEX_CHARS: Final = 24
_JOB_IDENTITY_FIELD_COUNT: Final = 3
WINDOWS_PLATFORM: Final = "nt"
_NUL_PATH_CHARACTER: Final = "\x00"
_IDENTIFIER = re.compile(r"[A-Za-z0-9][A-Za-z0-9._:-]{0,127}")
_DIGEST = re.compile(r"sha256:[0-9a-f]{64}")
_PROFILE = re.compile(r"malbolge-profile-v1:sha256:[0-9a-f]{64}")
_REVISION = re.compile(r"[0-9a-f]{40}")
_COMPATIBILITY = re.compile(r"malbolge-progress-compat-v1:sha256:[0-9a-f]{64}")
_UTC_DATE: Final = r"[0-9]{4}-[0-9]{2}-[0-9]{2}T"
_UTC_TIME: Final = r"[0-9]{2}:[0-9]{2}:[0-9]{2}(?:\.[0-9]+)?Z"
_UTC = re.compile(f"{_UTC_DATE}{_UTC_TIME}")
_UTC_FRACTION_START: Final = len("2000-01-01T00:00:00.")

type JsonScalar = str | int | bool | None
type JsonValue = JsonScalar | list[JsonValue] | dict[str, JsonValue]
type JsonObject = dict[str, JsonValue]


class ProgressSidecarError(ValueError):
    """One progress sidecar is malformed or internally inconsistent."""


class ProgressSidecarCommittedError(ProgressSidecarError):
    """Publication committed before a later operation reported failure."""

    published_path: Path

    def __init__(self, message: str, published_path: Path) -> None:
        """Record the exact path known to have crossed publication commit."""
        super().__init__(message)
        self.published_path = published_path


class ProgressSidecarDurabilityError(ProgressSidecarCommittedError):
    """Publication committed but its directory durability is unconfirmed."""


class _DirectoryCloseAfterSyncError(OSError):
    """Directory durability succeeded before descriptor cleanup failed."""


class _LockStream(Protocol):
    """Seekable descriptor surface required by platform lock primitives."""

    def fileno(self) -> int:
        """Return the operating-system file descriptor."""
        ...

    def seek(self, target: int, whence: int = 0, /) -> int:
        """Move the descriptor-relative file position."""
        ...

    def close(self) -> None:
        """Close the operating-system lock stream."""
        ...


class _WindowsLockModule(Protocol):
    """Typed subset of the Windows CRT region-lock API."""

    LK_LOCK: int
    LK_UNLCK: int

    def locking(self, fd: int, mode: int, nbytes: int) -> None:
        """Lock or unlock one file region."""
        ...


class _BinaryOutput(Protocol):
    """Binary stdout surface used by checkpoint extraction."""

    def write(self, payload: bytes) -> int:
        """Write payload bytes and return the accepted byte count."""
        ...

    def flush(self) -> None:
        """Flush buffered payload bytes."""
        ...


class _PosixLockModule(Protocol):
    """Typed subset of the POSIX advisory flock API."""

    LOCK_EX: int
    LOCK_UN: int

    def flock(self, fd: int, operation: int) -> None:
        """Acquire or release one advisory file lock."""
        ...


class ProgressStatus(Enum):
    """Stable lifecycle state for one long-running operation."""

    CANCELLED = "cancelled"
    CHECKPOINTED = "checkpointed"
    COMPLETED = "completed"
    FAILED = "failed"
    QUEUED = "queued"
    RUNNING = "running"


class TimingPhase(Enum):
    """Exclusive monotonic timing phase for one long-running operation."""

    ACTIVE = "active"
    CHECKPOINT = "checkpoint"
    PAUSED = "paused"
    SERIALIZATION = "serialization"
    VERIFICATION = "verification"


def _validate_timing_phase(value: TimingPhase) -> None:
    if type(value) is not TimingPhase:
        _fail("timing phase must use the exact enum type")


def _monotonic_sample(value: object) -> int:
    if type(value) is not int or value < 0:
        _fail("monotonic clock must return a non-negative integer")
    return value


def _sample_clock(clock: object) -> int:
    if not callable(clock):
        _fail("monotonic clock must be callable")
    try:
        value = clock()
    except ProgressSidecarError:
        raise
    except _CALLBACK_ERRORS as error:
        _fail(f"monotonic clock failed: {_host_error_detail(error)}")
    return _monotonic_sample(value)


def _validate_observed_sample(
    observed: int | None, lower_bound: int, context: str
) -> None:
    if observed is None:
        _fail(f"{context} last observation is missing")
    _ = _nonnegative_integer(observed, f"{context} last observation")
    if observed < lower_bound:
        _fail(f"{context} last observation precedes current segment")


@dataclass(frozen=True, slots=True)
class ProgressTiming:
    """One exact snapshot of accumulated monotonic durations."""

    active_elapsed_ns: int
    checkpoint_elapsed_ns: int
    paused_elapsed_ns: int
    serialization_elapsed_ns: int
    verification_elapsed_ns: int
    wall_elapsed_ns: int


@dataclass(slots=True)
class ProgressTimer:
    """Injectable monotonic phase timer for sidecar timing fields."""

    _clock: Callable[[], int]
    _phase: TimingPhase
    _segment_started_ns: int
    _started_ns: int
    _active_elapsed_ns: int = 0
    _checkpoint_elapsed_ns: int = 0
    _paused_elapsed_ns: int = 0
    _serialization_elapsed_ns: int = 0
    _verification_elapsed_ns: int = 0
    _last_observed_ns: int | None = None

    @classmethod
    def start(
        cls,
        phase: TimingPhase = TimingPhase.ACTIVE,
        clock: Callable[[], int] = monotonic_ns,
    ) -> ProgressTimer:
        """Start one timer using an injectable monotonic nanosecond clock.

        Returns:
            Timer whose first segment begins at the sampled clock value.

        """
        _validate_timing_phase(phase)
        now = _sample_clock(clock)
        return cls(
            _clock=clock,
            _phase=phase,
            _segment_started_ns=now,
            _started_ns=now,
            _last_observed_ns=now,
        )

    def _validate_state(self) -> None:
        _validate_timing_phase(self._phase)
        if not callable(self._clock):
            _fail("monotonic clock must be callable")
        values = (
            (self._segment_started_ns, "timer segment start"),
            (self._started_ns, "timer start"),
            (self._active_elapsed_ns, "timer active elapsed"),
            (self._checkpoint_elapsed_ns, "timer checkpoint elapsed"),
            (self._paused_elapsed_ns, "timer paused elapsed"),
            (self._serialization_elapsed_ns, "timer serialization elapsed"),
            (self._verification_elapsed_ns, "timer verification elapsed"),
        )
        for value, context in values:
            _ = _nonnegative_integer(value, context)
        if self._segment_started_ns < self._started_ns:
            _fail("timer segment start precedes timer start")
        accumulated = (
            self._active_elapsed_ns
            + self._checkpoint_elapsed_ns
            + self._paused_elapsed_ns
            + self._serialization_elapsed_ns
            + self._verification_elapsed_ns
        )
        closed_elapsed = self._segment_started_ns - self._started_ns
        if accumulated != closed_elapsed:
            _fail("timer accumulated phases do not match closed elapsed time")
        _validate_observed_sample(
            self._last_observed_ns, self._segment_started_ns, "timer"
        )

    @property
    def phase(self) -> TimingPhase:
        """The currently accumulating exclusive phase."""
        self._validate_state()
        return self._phase

    def _sample(self) -> int:
        self._validate_state()
        now = _sample_clock(self._clock)
        reference = (
            self._segment_started_ns
            if self._last_observed_ns is None
            else self._last_observed_ns
        )
        if now < reference:
            _fail("monotonic clock moved backward")
        self._last_observed_ns = now
        return now

    def _snapshot_at(self, now: int) -> ProgressTiming:
        active = self._active_elapsed_ns
        checkpoint = self._checkpoint_elapsed_ns
        paused = self._paused_elapsed_ns
        serialization = self._serialization_elapsed_ns
        verification = self._verification_elapsed_ns
        delta = now - self._segment_started_ns
        if self._phase is TimingPhase.ACTIVE:
            active += delta
        elif self._phase is TimingPhase.CHECKPOINT:
            checkpoint += delta
        elif self._phase is TimingPhase.PAUSED:
            paused += delta
        elif self._phase is TimingPhase.SERIALIZATION:
            serialization += delta
        else:
            verification += delta
        return ProgressTiming(
            active_elapsed_ns=active,
            checkpoint_elapsed_ns=checkpoint,
            paused_elapsed_ns=paused,
            serialization_elapsed_ns=serialization,
            verification_elapsed_ns=verification,
            wall_elapsed_ns=now - self._started_ns,
        )

    def snapshot(self) -> ProgressTiming:
        """Capture exact durations without changing the active phase.

        Returns:
            Exact timing snapshot at the sampled monotonic time.

        """
        return self._snapshot_at(self._sample())

    def switch(self, phase: TimingPhase) -> ProgressTiming:
        """Finish the current segment and begin one new exclusive phase.

        Returns:
            Exact timing snapshot at the phase boundary.

        """
        _validate_timing_phase(phase)
        now = self._sample()
        timing = self._snapshot_at(now)
        self._active_elapsed_ns = timing.active_elapsed_ns
        self._checkpoint_elapsed_ns = timing.checkpoint_elapsed_ns
        self._paused_elapsed_ns = timing.paused_elapsed_ns
        self._serialization_elapsed_ns = timing.serialization_elapsed_ns
        self._verification_elapsed_ns = timing.verification_elapsed_ns
        self._phase = phase
        self._segment_started_ns = now
        return timing


@dataclass(slots=True)
class ProgressWriteLimiter:
    """Bound routine sidecar publications with an injectable monotonic clock."""

    _clock: Callable[[], int]
    _minimum_interval_ns: int
    _started_ns: int
    _last_committed_write_ns: int | None = None
    _last_observed_ns: int | None = None
    _last_committed_sidecar: ProgressSidecar | None = None

    @classmethod
    def start(
        cls,
        minimum_interval_ns: int,
        clock: Callable[[], int] = monotonic_ns,
    ) -> ProgressWriteLimiter:
        """Create one caller-local publication limiter.

        Returns:
            Limiter whose first valid publication is immediately eligible.

        """
        if type(minimum_interval_ns) is not int or minimum_interval_ns <= 0:
            _fail("progress write interval must be a positive integer")
        now = _sample_clock(clock)
        return cls(
            _clock=clock,
            _minimum_interval_ns=minimum_interval_ns,
            _started_ns=now,
            _last_observed_ns=now,
        )

    def _validate_committed_sidecar(self) -> None:
        if self._last_committed_sidecar is None:
            if self._last_committed_write_ns is not None:
                _fail("progress write last committed sidecar is missing")
            return
        if (
            type(self._last_committed_sidecar) is not ProgressSidecar
            or self._last_committed_write_ns is None
        ):
            _fail("progress write last committed sidecar is invalid")
        # The cached record is an admission boundary, not just a type tag.
        # Never let a malformed direct state be treated as a stale pointer.
        _ = validate(self._last_committed_sidecar)

    def _validate_state(self) -> None:
        if not callable(self._clock):
            _fail("monotonic clock must be callable")
        if (
            type(self._minimum_interval_ns) is not int
            or self._minimum_interval_ns <= 0
        ):
            _fail("progress write interval must be a positive integer")
        _ = _nonnegative_integer(self._started_ns, "progress write start")
        self._validate_committed_sidecar()
        observation_floor = self._started_ns
        if self._last_committed_write_ns is not None:
            _ = _nonnegative_integer(
                self._last_committed_write_ns,
                "progress write last commit",
            )
            if self._last_committed_write_ns < self._started_ns:
                _fail("progress write last commit precedes limiter start")
            observation_floor = self._last_committed_write_ns
        _validate_observed_sample(
            self._last_observed_ns, observation_floor, "progress write"
        )

    def _sample(self) -> int:
        self._validate_state()
        now = _sample_clock(self._clock)
        reference = (
            self._last_observed_ns
            if self._last_observed_ns is not None
            else (
                self._started_ns
                if self._last_committed_write_ns is None
                else self._last_committed_write_ns
            )
        )
        if now < reference:
            _fail("progress write monotonic clock moved backward")
        self._last_observed_ns = now
        return now

    @staticmethod
    def _job_identity(sidecar: ProgressSidecar) -> tuple[str, str, str]:
        return sidecar.operation_id, sidecar.progress_path, sidecar.started_at

    @staticmethod
    def _admit_writer_path(receipt: object, sidecar: ProgressSidecar) -> Path:
        """Admit only the exact native pointer path before caching a commit.

        Returns:
            Canonical destination, never a foreign or misdirected receipt.

        """
        expected = Path(sidecar.progress_path)
        if type(receipt) is not type(expected) or receipt != expected:
            _fail("progress write limiter received invalid committed path")
        return expected

    def _record_committed(
        self, path: Path, fallback_ns: int, sidecar: ProgressSidecar
    ) -> None:
        self._last_committed_write_ns = fallback_ns
        self._last_committed_sidecar = sidecar
        try:
            self._last_committed_write_ns = self._sample()
        except ProgressSidecarError as error:
            message = (
                "progress sidecar committed but limiter clock failed: "
                f"{_host_error_detail(error)}"
            )
            raise ProgressSidecarCommittedError(message, path) from error

    def _needs_durable_admission(self, candidate: ProgressSidecar) -> bool:
        previous = self._last_committed_sidecar
        if previous is None:
            return False
        mandatory = (
            previous.status is ProgressStatus.QUEUED
            and candidate.status is ProgressStatus.RUNNING
        ) or candidate.checkpoint_sequence != previous.checkpoint_sequence
        if not mandatory:
            try:
                _ = validate_transition(previous, candidate)
            except ProgressSidecarError:
                # A peer may have advanced the pointer. Let the serialized
                # writer, not our cached snapshot, decide admissibility.
                mandatory = True
        return mandatory

    def _record_failed_commit(
        self,
        error: ProgressSidecarCommittedError,
        now: int,
        candidate: ProgressSidecar,
    ) -> None:
        try:
            committed_path = self._admit_writer_path(
                error.published_path, candidate
            )
        except ProgressSidecarError as receipt_error:
            raise receipt_error from error
        try:
            self._record_committed(committed_path, now, candidate)
        except ProgressSidecarCommittedError as clock_error:
            BaseException.add_note(
                error,
                f"limiter clock also failed: {_host_error_detail(clock_error)}",
            )

    def publish(self, sidecar: ProgressSidecar) -> Path | None:
        """Publish one sidecar only when its lifecycle requires or permits it.

        Routine queued/running updates are suppressed until the configured
        interval has elapsed since the previous committed write. A durable
        queued-to-running transition, checkpoint-generation advance, terminal
        states, and possibly invalid transitions always attempt publication.
        A cached committed sidecar guards skipped changes, but the durable
        pointer remains authoritative for cross-process changes. A limiter
        cannot be reused for a different committed job.

        Returns:
            Canonical progress path when published, otherwise ``None``.

        Invalid sidecar admission raises a ProgressSidecarError.

        Raises:
            ProgressSidecarCommittedError: Publication or the limiter clock
                fails after the path is committed.

        """
        validated = validate(sidecar)
        now = self._sample()
        identity = self._job_identity(validated)
        if self._last_committed_sidecar is not None and (
            identity != self._job_identity(self._last_committed_sidecar)
        ):
            _fail("progress write limiter job identity changed")
        mandatory = (
            validated.status is ProgressStatus.CHECKPOINTED
            or validated.status.value in TERMINAL_STATUSES
            or self._needs_durable_admission(validated)
        )
        if (
            self._last_committed_write_ns is not None
            and not mandatory
            and now - self._last_committed_write_ns < self._minimum_interval_ns
        ):
            return None
        try:
            destination = write_atomic(validated)
        except ProgressSidecarCommittedError as error:
            self._record_failed_commit(error, now, validated)
            raise
        committed_path = self._admit_writer_path(destination, validated)
        self._record_committed(committed_path, now, validated)
        return committed_path


@dataclass(frozen=True, slots=True)
class ResumeIdentity:
    """Backend-neutral identity required to reuse a checkpoint."""

    algorithm_id: str
    algorithm_version: str
    repository_revision: str
    schema: str
    seed: int | None
    source_sha256: str
    target_profile_fingerprint: str
    target_profile_id: str
    toolchain_fingerprint: str


@dataclass(frozen=True, slots=True)
class PortableCheckpointMetadata:
    """Verified operator-visible identity for one portable checkpoint."""

    checkpoint_sequence: int
    payload_sha256: str
    stage: str
    state_codec: str
    units_completed: int


@dataclass(frozen=True, slots=True)
class PortableCheckpointPosition:
    """Backend-neutral durable position for one checkpoint generation."""

    checkpoint_sequence: int
    stage: str
    units_completed: int


@dataclass(frozen=True, slots=True)
class PortableCheckpoint:
    """Backend-neutral envelope for one opaque resumable state payload."""

    checkpoint_sequence: int
    compatibility_fingerprint: str
    payload_base64: str
    payload_sha256: str
    schema: str
    stage: str
    state_codec: str
    units_completed: int


@dataclass(frozen=True, slots=True)
class ProgressSidecar:
    """One exact `malbolge-progress-v1` document."""

    active_elapsed_ns: int
    algorithm_id: str
    algorithm_version: str
    backend: str
    checkpoint_elapsed_ns: int
    checkpoint_path: str | None
    checkpoint_sequence: int
    checkpoint_sha256: str | None
    compatibility_fingerprint: str
    completed_at: str | None
    device: str | None
    diagnostic_code: str | None
    diagnostic_message: str | None
    operation_id: str
    output_path: str
    partial_bytes: int | None
    partial_path: str | None
    partial_sha256: str | None
    paused_elapsed_ns: int
    progress_path: str
    repository_revision: str
    schema: str
    seed: int | None
    serialization_elapsed_ns: int
    source_path: str
    source_sha256: str
    stage: str
    started_at: str
    status: ProgressStatus
    target_profile_fingerprint: str
    target_profile_id: str
    toolchain_fingerprint: str
    units_completed: int
    units_total: int | None
    updated_at: str
    verification_elapsed_ns: int
    wall_elapsed_ns: int


def _fail(message: str) -> Never:
    raise ProgressSidecarError(message)


_NATIVE_ERROR_TYPES: Final = (
    OSError,
    FileNotFoundError,
    FileExistsError,
    PermissionError,
    IsADirectoryError,
    NotADirectoryError,
    BlockingIOError,
    BrokenPipeError,
    TimeoutError,
    ValueError,
    RecursionError,
    RuntimeError,
    AttributeError,
    TypeError,
    UnicodeEncodeError,
    UnicodeDecodeError,
    BinasciiError,
    _DirectoryCloseAfterSyncError,
    ProgressSidecarError,
    ProgressSidecarCommittedError,
    ProgressSidecarDurabilityError,
)


def _native_type_is_one_of(
    value: object, allowed: tuple[type[object], ...]
) -> bool:
    # Identity avoids invoking a foreign type's equality or hash methods.
    return any(type(value) is kind for kind in allowed)


def _native_os_error_fields(error: OSError) -> bool:
    return all(
        _native_type_is_one_of(value, (str, bytes, type(None)))
        for value in (
            cast("object", error.filename),
            cast("object", error.filename2),
            error.strerror,
        )
    )


def _native_field_types_match(
    fields: tuple[object, ...], expected: tuple[type[object], ...]
) -> bool:
    return all(
        type(value) is kind
        for value, kind in zip(fields, expected, strict=True)
    )


def _native_unicode_error_fields(
    error: UnicodeEncodeError | UnicodeDecodeError,
) -> bool:
    fields = (error.encoding, error.reason, error.start, error.end)
    return _native_field_types_match(fields, (str, str, int, int)) and (
        _native_type_is_one_of(error.object, (str, bytes))
    )


def _native_json_error_fields(error: json.JSONDecodeError) -> bool:
    fields = (error.msg, error.doc, error.pos, error.lineno, error.colno)
    return _native_field_types_match(fields, (str, str, int, int, int))


def _native_error_fields(error: BaseException) -> bool:
    if not _native_type_is_one_of(error, _NATIVE_ERROR_TYPES):
        return False
    arguments = cast("tuple[object, ...]", error.args)
    if not all(
        _native_type_is_one_of(arg, (str, int, bytes, type(None)))
        for arg in arguments
    ):
        return False
    return (
        not isinstance(error, OSError) or _native_os_error_fields(error)
    ) and (
        not isinstance(error, (UnicodeEncodeError, UnicodeDecodeError))
        or _native_unicode_error_fields(error)
    )


def _host_error_detail(error: BaseException) -> str:
    """Render trusted native error detail without running foreign formatters.

    Returns:
        A native exception's message, or only the foreign exception type.

    """
    if _native_error_fields(error):
        return str(error)
    if type(error) is json.JSONDecodeError and _native_json_error_fields(error):
        return str(error)
    return type(error).__name__


def _host_error_message(prefix: str, error: BaseException) -> str:
    return f"{prefix}: {_host_error_detail(error)}"


def _failure_with_source(
    message: str, source: Exception
) -> ProgressSidecarError:
    """Prepare a typed failure with the source's native cleanup notes.

    Returns:
        A new typed error retaining any admitted native cleanup notes.

    """
    failure = ProgressSidecarError(message)
    # Use the base exception's storage descriptor, not a foreign attribute
    # accessor or property that could replace the primary failure.
    attributes = cast("dict[str, object]", _EXCEPTION_DICT.__get__(source))
    notes = dict[str, object].get(attributes, "__notes__")
    if type(notes) is list:
        for note in cast("list[object]", notes):
            if type(note) is str:
                failure.add_note(note)
    return failure


def _fail_with_source(message: str, source: Exception) -> Never:
    """Wrap untrusted I/O while retaining its cause and close-failure notes."""
    failure = _failure_with_source(message, source)
    raise failure from source


def _canonical_json_text(document: object) -> str:
    """Require public canonical JSON to agree with import-bound source encoding.

    Returns:
        The corroborated canonical JSON text.

    Raises:
        ProgressSidecarError: Canonical JSON encoding cannot be corroborated.

    """
    try:
        # Encode the original document before invoking the replaceable writer.
        # That writer cannot mutate an input and silently rewrite its receipt.
        source = _NATIVE_JSON_ENCODER(
            ensure_ascii=True, separators=(",", ":"), sort_keys=True
        ).encode(document)
        observed = json.dumps(
            document, ensure_ascii=True, separators=(",", ":"), sort_keys=True
        )
    except ProgressSidecarError:
        raise
    except _CALLBACK_ERRORS as error:
        failure = _failure_with_source(
            f"invalid canonical JSON writer: {_host_error_detail(error)}", error
        )
        raise failure from error
    if (
        type(source) is not str
        or type(observed) is not str
        or source != observed
    ):
        _fail("canonical JSON encoder provider differs from source")
    return source


def _admit_filesystem_path(text: str, context: str) -> str:
    """Reject strings the host filesystem cannot interpret as pathnames.

    Returns:
        Unchanged filesystem-representable pathname text.

    """
    if _NUL_PATH_CHARACTER in text:
        _fail(f"{context} contains an embedded NUL")
    try:
        _ = text.encode("utf-8", errors="surrogateescape")
        _ = os.fsencode(text)
    except UnicodeEncodeError as error:
        _fail(
            _host_error_message(
                f"{context} cannot be encoded for filesystem access", error
            )
        )
    return text


def _output_path_text(output: object) -> str:
    if type(output) is str:
        text = output
    elif isinstance(output, Path) and type(output) is _NATIVE_PATH_TYPE:
        text = str(output)
    else:
        _fail("output path must use an exact string or pathlib Path")
    admitted = _admit_filesystem_path(text, "output path")
    # Path.name would normalize trailing separators and dot-only segments.
    leaf = os.path.basename(admitted)  # ruff: ignore[os-path-basename]
    if leaf in {"", ".", ".."}:
        _fail("output path must name a file")
    return admitted


def _read_path(path: object) -> Path:
    if not isinstance(path, Path) or type(path) is not _NATIVE_PATH_TYPE:
        _fail("progress sidecar read path must use pathlib Path")
    _ = _admit_filesystem_path(str(path), "progress sidecar read path")
    return path


def progress_path(output: str | Path) -> Path:
    """Return the canonical progress sidecar path.

    Returns:
        `<output>.progress.json` beside the requested artifact.

    """
    return Path(f"{_output_path_text(output)}.progress.json")


def checkpoint_path(output: str | Path, sequence: int) -> Path:
    """Return one immutable sequence-addressed checkpoint path.

    Returns:
        `<output>.checkpoint.<sequence>` beside the requested artifact.

    """
    if type(sequence) is not int or sequence <= 0:
        _fail("checkpoint sequence must be a positive integer")
    _ = _renderable_integer(sequence, "checkpoint sequence")
    return Path(f"{_output_path_text(output)}.checkpoint.{sequence:020d}")


def partial_path(output: str | Path, sequence: int) -> Path:
    """Return one immutable sequence-addressed partial-artifact path.

    Returns:
        `<output>.partial.<sequence>` beside the requested artifact.

    """
    if type(sequence) is not int or sequence <= 0:
        _fail("partial sequence must be a positive integer")
    _ = _renderable_integer(sequence, "partial sequence")
    return Path(f"{_output_path_text(output)}.partial.{sequence:020d}")


def _validate_checkpoint_position(
    position: PortableCheckpointPosition,
) -> PortableCheckpointPosition:
    if type(position) is not PortableCheckpointPosition:
        _fail("checkpoint position must use the exact immutable type")
    sequence = _renderable_integer(
        position.checkpoint_sequence,
        "checkpoint sequence",
    )
    if sequence == 0:
        _fail("portable checkpoint requires a positive checkpoint sequence")
    _identifier(position.stage, "checkpoint stage")
    _ = _renderable_integer(
        position.units_completed,
        "checkpoint completed units",
    )
    return position


def _portable_checkpoint_document(
    identity: ResumeIdentity,
    position: PortableCheckpointPosition,
    state_codec: str,
    *,
    payload: bytes,
) -> JsonObject:
    validated_identity = _validate_resume_identity(identity)
    validated_position = _validate_checkpoint_position(position)
    _identifier(state_codec, "checkpoint state codec")
    if type(payload) is not bytes:
        _fail("checkpoint state payload must use exact immutable bytes")
    encoded = b64encode(payload).decode("ascii")
    return {
        "checkpoint_sequence": validated_position.checkpoint_sequence,
        "compatibility_fingerprint": resume_compatibility_fingerprint(
            validated_identity,
        ),
        "payload_base64": encoded,
        "payload_sha256": _sha256_digest(payload),
        "schema": CHECKPOINT_SCHEMA_ID,
        "stage": validated_position.stage,
        "state_codec": state_codec,
        "units_completed": validated_position.units_completed,
    }


def encode_portable_checkpoint(
    identity: ResumeIdentity,
    position: PortableCheckpointPosition,
    state_codec: str,
    *,
    payload: bytes,
) -> bytes:
    """Encode opaque resumable state in one canonical backend-neutral envelope.

    Returns:
        Sorted compact UTF-8 JSON with one trailing newline.

    """
    document = _portable_checkpoint_document(
        identity,
        position,
        state_codec,
        payload=payload,
    )
    text = _canonical_json_text(document)
    return (text + "\n").encode("utf-8")


def _portable_checkpoint_from_document(
    document: JsonObject,
) -> PortableCheckpoint:
    expected = frozenset(field.name for field in fields(PortableCheckpoint))
    actual = frozenset(document)
    missing = sorted(expected - actual)
    unknown = sorted(actual - expected)
    if missing:
        _fail("missing checkpoint keys: " + ",".join(missing))
    if unknown:
        _fail("unknown checkpoint keys: " + ",".join(unknown))
    payload_base64 = document["payload_base64"]
    if type(payload_base64) is not str:
        _fail("payload_base64 must use the exact string type")
    return PortableCheckpoint(
        checkpoint_sequence=_int_field(document, "checkpoint_sequence"),
        compatibility_fingerprint=_str_field(
            document,
            "compatibility_fingerprint",
        ),
        payload_base64=payload_base64,
        payload_sha256=_str_field(document, "payload_sha256"),
        schema=_str_field(document, "schema"),
        stage=_str_field(document, "stage"),
        state_codec=_str_field(document, "state_codec"),
        units_completed=_int_field(document, "units_completed"),
    )


def _admit_checkpoint_tree(tree: object) -> PortableCheckpoint:
    return _portable_checkpoint_from_document(
        _mapping(tree, "portable checkpoint")
    )


def _decode_json_record[T](
    operation: Callable[[], object],
    kind: str,
    admit: Callable[[object], T],
) -> T:
    """Keep parser faults distinct from record validation failures.

    Returns:
        The independently admitted record.

    Raises:
        ProgressSidecarError: The provider or record is invalid.

    """
    try:
        tree = operation()
    except ProgressSidecarError:
        raise
    except (ValueError, RecursionError) as error:
        _fail(f"invalid {kind} JSON: {_host_error_detail(error)}")
    except _CALLBACK_ERRORS as error:
        message = f"invalid {kind} JSON: {_host_error_detail(error)}"
        failure = _failure_with_source(message, error)
        raise failure from error
    return admit(tree)


def _decode_reference_json(
    text: str, decoder: type[json.JSONDecoder]
) -> object:
    return cast(
        "object",
        decoder(object_pairs_hook=_reject_duplicate_pairs).decode(text),
    )


def _corroborate_json_record[T](
    text: str, kind: str, admit: Callable[[object], T]
) -> T:
    """Admit equal records from the distinct JSON decoder entrypoints.

    The public reference decoder's identity is bound before invoking it.
    A changed provider must additionally agree with the import-bound class.

    Returns:
        The primary admitted record, after all required comparisons.

    """
    primary = _decode_json_record(
        lambda: cast(
            "object",
            json.loads(text, object_pairs_hook=_reject_duplicate_pairs),
        ),
        kind,
        admit,
    )
    reference_decoder = json.JSONDecoder
    reference = _decode_json_record(
        lambda: _decode_reference_json(text, reference_decoder), kind, admit
    )
    if reference_decoder is not _NATIVE_JSON_DECODER:
        native_reference = _decode_json_record(
            lambda: _decode_reference_json(text, _NATIVE_JSON_DECODER),
            kind,
            admit,
        )
        if reference != native_reference:
            _fail(f"{kind} JSON decoder providers disagree")
    if primary != reference:
        _fail(f"{kind} JSON decoder providers disagree")
    return primary


def _decode_portable_checkpoint_document(
    checkpoint: bytes,
) -> PortableCheckpoint:
    if type(checkpoint) is not bytes:
        _fail("portable checkpoint must use exact immutable bytes")
    try:
        text = checkpoint.decode("utf-8")
    except UnicodeDecodeError as error:
        _fail(f"invalid checkpoint UTF-8: {_host_error_detail(error)}")
    return _corroborate_json_record(text, "checkpoint", _admit_checkpoint_tree)


def _validate_checkpoint_identity(
    sidecar: ProgressSidecar,
    envelope: PortableCheckpoint,
) -> None:
    if envelope.compatibility_fingerprint != sidecar.compatibility_fingerprint:
        _fail("checkpoint compatibility fingerprint does not match sidecar")
    if envelope.checkpoint_sequence != sidecar.checkpoint_sequence:
        _fail("checkpoint sequence does not match sidecar")
    if envelope.stage != sidecar.stage:
        _fail("checkpoint stage does not match sidecar")
    if envelope.units_completed != sidecar.units_completed:
        _fail("checkpoint completed units do not match sidecar")


def _validate_checkpoint_wire_spelling(
    envelope: PortableCheckpoint,
    checkpoint: bytes,
) -> None:
    """Reject noncanonical envelope JSON before interpreting opaque state."""
    canonical = _canonical_json_text(asdict(envelope))
    if (canonical + "\n").encode("utf-8") != checkpoint:
        _fail("portable checkpoint is not canonical")


def _decode_checkpoint_payload(envelope: PortableCheckpoint) -> bytes:
    _digest(envelope.payload_sha256, "checkpoint payload_sha256")
    try:
        payload = b64decode(envelope.payload_base64, validate=True)
    except (BinasciiError, ValueError) as error:
        _fail(
            f"checkpoint payload_base64 is invalid: {_host_error_detail(error)}"
        )
    if b64encode(payload).decode("ascii") != envelope.payload_base64:
        _fail("checkpoint payload_base64 is not canonical")
    if _sha256_digest(payload) != envelope.payload_sha256:
        _fail("checkpoint payload digest does not match encoded state")
    return payload


def _checkpoint_position_from_envelope(
    envelope: PortableCheckpoint,
) -> PortableCheckpointPosition:
    return PortableCheckpointPosition(
        checkpoint_sequence=envelope.checkpoint_sequence,
        stage=envelope.stage,
        units_completed=envelope.units_completed,
    )


def _validate_sidecar_checkpoint_digest(
    sidecar: ProgressSidecar,
    checkpoint: bytes,
) -> None:
    if type(checkpoint) is not bytes:
        _fail("portable checkpoint must use exact immutable bytes")
    checkpoint_digest = _sha256_digest(checkpoint)
    if sidecar.checkpoint_sha256 != checkpoint_digest:
        _fail("portable checkpoint digest does not match sidecar")


def _validated_portable_checkpoint(
    sidecar: ProgressSidecar,
    checkpoint: bytes,
    *,
    state_codec: str | None,
) -> tuple[PortableCheckpoint, bytes]:
    validated = validate(sidecar)
    if state_codec is not None:
        _identifier(state_codec, "checkpoint state codec")
    _validate_sidecar_checkpoint_digest(validated, checkpoint)
    envelope = _decode_portable_checkpoint_document(checkpoint)
    if envelope.schema != CHECKPOINT_SCHEMA_ID:
        _fail(f"unsupported checkpoint schema: {envelope.schema}")
    _identifier(envelope.state_codec, "checkpoint state codec")
    if state_codec is not None and envelope.state_codec != state_codec:
        _fail("checkpoint state codec does not match requested codec")
    _validate_checkpoint_identity(validated, envelope)
    _validate_checkpoint_wire_spelling(envelope, checkpoint)
    payload = _decode_checkpoint_payload(envelope)
    canonical = encode_portable_checkpoint(
        _resume_identity(validated),
        _checkpoint_position_from_envelope(envelope),
        envelope.state_codec,
        payload=payload,
    )
    if canonical != checkpoint:
        _fail("portable checkpoint is not canonical")
    return envelope, payload


def decode_portable_checkpoint(
    sidecar: ProgressSidecar,
    state_codec: str,
    checkpoint: bytes,
) -> bytes:
    """Validate and decode one canonical backend-neutral checkpoint envelope.

    Returns:
        Exact opaque state bytes after identity, position, codec, and digest
        validation.

    """
    _, payload = _validated_portable_checkpoint(
        sidecar,
        checkpoint,
        state_codec=state_codec,
    )
    return payload


def resume_compatibility_fingerprint(identity: ResumeIdentity) -> str:
    """Hash backend-neutral identity required to resume a checkpoint.

    Returns:
        Stable versioned SHA-256 compatibility fingerprint.

    """
    validated = _validate_resume_identity(identity)
    encoded = _canonical_json_text(asdict(validated)).encode("ascii")
    return COMPATIBILITY_PREFIX + _checked_sha256(encoded).hex()


def _reject_duplicate_pairs(pairs: list[tuple[str, object]]) -> JsonObject:
    result: JsonObject = {}
    for key, value in pairs:
        if key in result:
            _fail(f"duplicate progress JSON key: {key}")
        result[key] = cast("JsonValue", value)
    return result


def _mapping(value: object, context: str) -> JsonObject:
    if type(value) is not dict:
        _fail(f"{context} must be an object")
    result: JsonObject = {}
    mapping = cast("dict[object, object]", value)
    for key, item in mapping.items():
        if type(key) is not str:
            _fail(f"{context} contains a non-string key")
        result[key] = cast("JsonValue", item)
    return result


def _string(value: object, context: str) -> str:
    if type(value) is not str or not value:
        _fail(f"{context} must be a non-empty string")
    return value


def _optional_string(value: object, context: str) -> str | None:
    if value is None:
        return None
    return _string(value, context)


def _nonnegative_integer(value: object, context: str) -> int:
    if type(value) is not int or value < 0:
        _fail(f"{context} must be a non-negative integer")
    return value


def _renderable_integer(value: object, context: str) -> int:
    """Admit a public metadata integer through host decimal conversion.

    Returns:
        Exact integer when its canonical JSON or operator rendering is safe.

    """
    number = _nonnegative_integer(value, context)
    try:
        _ = str(number)
    except ValueError:
        _fail(f"{context} cannot be rendered as decimal")
    return number


def _integer(value: JsonValue, context: str) -> int:
    return _nonnegative_integer(value, context)


def _optional_integer(value: JsonValue, context: str) -> int | None:
    if value is None:
        return None
    return _integer(value, context)


def _identifier(value: object, context: str) -> None:
    text = _string(value, context)
    if _IDENTIFIER.fullmatch(text) is None:
        _fail(f"{context} is not a stable identifier")


def _digest(value: object, context: str) -> None:
    text = _string(value, context)
    if _DIGEST.fullmatch(text) is None:
        _fail(f"{context} must use sha256 plus 64 lowercase hex digits")


def _timestamp(value: object, context: str) -> datetime:
    text = _string(value, context)
    if _UTC.fullmatch(text) is None:
        _fail(f"{context} must be an ISO-8601 UTC timestamp ending in Z")
    try:
        parsed = datetime.fromisoformat(text.removesuffix("Z") + "+00:00")
    except ValueError as error:
        _fail(
            _host_error_message(
                f"{context} is not a valid UTC timestamp", error
            )
        )
    if parsed.tzinfo != UTC:
        _fail(f"{context} must be UTC")
    return parsed


def _timestamp_order_key(value: object, context: str) -> tuple[datetime, str]:
    """Preserve every admitted fractional digit for exact UTC ordering.

    Returns:
        UTC whole-second instant plus normalized fractional-second digits.

    """
    timestamp = _timestamp(value, context)
    text = cast("str", value)
    fraction = (
        text[_UTC_FRACTION_START:-1].rstrip("0")
        if len(text) > _UTC_FRACTION_START
        else ""
    )
    return timestamp.replace(microsecond=0), fraction


def _validate_revision(value: object) -> None:
    text = _string(value, "repository_revision")
    if _REVISION.fullmatch(text) is None:
        _fail("repository_revision must be a lowercase 40-hex Git commit")


def _validate_profile_fingerprint(value: object) -> None:
    text = _string(value, "target_profile_fingerprint")
    if _PROFILE.fullmatch(text) is None:
        _fail("target_profile_fingerprint is invalid")


def _validate_resume_identity(identity: ResumeIdentity) -> ResumeIdentity:
    if type(identity) is not ResumeIdentity:
        _fail("resume identity must use the exact immutable type")
    for value, context in (
        (identity.algorithm_id, "algorithm_id"),
        (identity.algorithm_version, "algorithm_version"),
        (identity.target_profile_id, "target_profile_id"),
    ):
        _identifier(value, context)
    schema = _string(identity.schema, "schema")
    if schema != SCHEMA_ID:
        _fail(f"unsupported progress schema: {schema}")
    if identity.seed is not None:
        _ = _renderable_integer(identity.seed, "seed")
    _digest(identity.source_sha256, "source_sha256")
    _digest(identity.toolchain_fingerprint, "toolchain_fingerprint")
    _validate_revision(identity.repository_revision)
    _validate_profile_fingerprint(identity.target_profile_fingerprint)
    return identity


def _status(value: JsonValue) -> ProgressStatus:
    raw = _string(value, "status")
    try:
        return ProgressStatus(raw)
    except ValueError:
        _fail(f"unsupported progress status: {raw}")


def _str_field(document: JsonObject, key: str) -> str:
    return _string(document[key], key)


def _opt_str_field(document: JsonObject, key: str) -> str | None:
    return _optional_string(document[key], key)


def _int_field(document: JsonObject, key: str) -> int:
    return _integer(document[key], key)


def _opt_int_field(document: JsonObject, key: str) -> int | None:
    return _optional_integer(document[key], key)


def _from_document(document: JsonObject) -> ProgressSidecar:
    expected = frozenset(field.name for field in fields(ProgressSidecar))
    actual = frozenset(document)
    missing = sorted(expected - actual)
    unknown = sorted(actual - expected)
    if missing:
        _fail("missing progress keys: " + ",".join(missing))
    if unknown:
        _fail("unknown progress keys: " + ",".join(unknown))
    compatibility = _str_field(document, "compatibility_fingerprint")
    serialization = _int_field(document, "serialization_elapsed_ns")
    profile_fingerprint = _str_field(document, "target_profile_fingerprint")
    return ProgressSidecar(
        active_elapsed_ns=_int_field(document, "active_elapsed_ns"),
        algorithm_id=_str_field(document, "algorithm_id"),
        algorithm_version=_str_field(document, "algorithm_version"),
        backend=_str_field(document, "backend"),
        checkpoint_elapsed_ns=_int_field(document, "checkpoint_elapsed_ns"),
        checkpoint_path=_opt_str_field(document, "checkpoint_path"),
        checkpoint_sequence=_int_field(document, "checkpoint_sequence"),
        checkpoint_sha256=_opt_str_field(document, "checkpoint_sha256"),
        compatibility_fingerprint=compatibility,
        completed_at=_opt_str_field(document, "completed_at"),
        device=_opt_str_field(document, "device"),
        diagnostic_code=_opt_str_field(document, "diagnostic_code"),
        diagnostic_message=_opt_str_field(document, "diagnostic_message"),
        operation_id=_str_field(document, "operation_id"),
        output_path=_str_field(document, "output_path"),
        partial_bytes=_opt_int_field(document, "partial_bytes"),
        partial_path=_opt_str_field(document, "partial_path"),
        partial_sha256=_opt_str_field(document, "partial_sha256"),
        paused_elapsed_ns=_int_field(document, "paused_elapsed_ns"),
        progress_path=_str_field(document, "progress_path"),
        repository_revision=_str_field(document, "repository_revision"),
        schema=_str_field(document, "schema"),
        seed=_opt_int_field(document, "seed"),
        serialization_elapsed_ns=serialization,
        source_path=_str_field(document, "source_path"),
        source_sha256=_str_field(document, "source_sha256"),
        stage=_str_field(document, "stage"),
        started_at=_str_field(document, "started_at"),
        status=_status(document["status"]),
        target_profile_fingerprint=profile_fingerprint,
        target_profile_id=_str_field(document, "target_profile_id"),
        toolchain_fingerprint=_str_field(document, "toolchain_fingerprint"),
        units_completed=_int_field(document, "units_completed"),
        units_total=_opt_int_field(document, "units_total"),
        updated_at=_str_field(document, "updated_at"),
        verification_elapsed_ns=_int_field(document, "verification_elapsed_ns"),
        wall_elapsed_ns=_int_field(document, "wall_elapsed_ns"),
    )


def _validate_identity_formats(sidecar: ProgressSidecar) -> None:
    _ = _validate_resume_identity(_resume_identity(sidecar))
    for value, context in (
        (sidecar.operation_id, "operation_id"),
        (sidecar.backend, "backend"),
        (sidecar.stage, "stage"),
    ):
        _identifier(value, context)
    compatibility = _string(
        sidecar.compatibility_fingerprint,
        "compatibility_fingerprint",
    )
    if _COMPATIBILITY.fullmatch(compatibility) is None:
        _fail("compatibility_fingerprint is invalid")


def _resume_identity(sidecar: ProgressSidecar) -> ResumeIdentity:
    return ResumeIdentity(
        algorithm_id=sidecar.algorithm_id,
        algorithm_version=sidecar.algorithm_version,
        repository_revision=sidecar.repository_revision,
        schema=sidecar.schema,
        seed=sidecar.seed,
        source_sha256=sidecar.source_sha256,
        target_profile_fingerprint=sidecar.target_profile_fingerprint,
        target_profile_id=sidecar.target_profile_id,
        toolchain_fingerprint=sidecar.toolchain_fingerprint,
    )


def _validate_identity(sidecar: ProgressSidecar) -> None:
    _validate_identity_formats(sidecar)
    expected = resume_compatibility_fingerprint(_resume_identity(sidecar))
    if sidecar.compatibility_fingerprint != expected:
        _fail("resume compatibility fingerprint mismatch")


def _validate_checkpoint_path(sidecar: ProgressSidecar) -> None:
    if sidecar.checkpoint_path is None:
        return
    expected = str(
        checkpoint_path(sidecar.output_path, sidecar.checkpoint_sequence)
    )
    if sidecar.checkpoint_path != expected:
        _fail("checkpoint_path does not match output and sequence")


def _validate_partial_path(sidecar: ProgressSidecar) -> None:
    if sidecar.partial_path is None:
        return
    expected = str(
        partial_path(sidecar.output_path, sidecar.checkpoint_sequence)
    )
    if sidecar.partial_path != expected:
        _fail("partial_path does not match output and sequence")


def _validate_source_path(path: str) -> None:
    _ = _admit_filesystem_path(path, "source path")
    # Path.name would discard trailing separators and dot-only segments.
    leaf = os.path.basename(path)  # ruff: ignore[os-path-basename]
    if leaf in {"", ".", ".."}:
        _fail("source path must name a file")


def _validate_paths(sidecar: ProgressSidecar) -> None:
    _validate_source_path(sidecar.source_path)
    if sidecar.progress_path != str(progress_path(sidecar.output_path)):
        _fail("progress_path does not match output_path")
    _validate_checkpoint_path(sidecar)
    _validate_partial_path(sidecar)


def _validate_numeric_domain(sidecar: ProgressSidecar) -> None:
    required = (
        (sidecar.active_elapsed_ns, "active_elapsed_ns"),
        (sidecar.checkpoint_elapsed_ns, "checkpoint_elapsed_ns"),
        (sidecar.checkpoint_sequence, "checkpoint_sequence"),
        (sidecar.paused_elapsed_ns, "paused_elapsed_ns"),
        (sidecar.serialization_elapsed_ns, "serialization_elapsed_ns"),
        (sidecar.units_completed, "units_completed"),
        (sidecar.verification_elapsed_ns, "verification_elapsed_ns"),
        (sidecar.wall_elapsed_ns, "wall_elapsed_ns"),
    )
    optional = (
        (sidecar.partial_bytes, "partial_bytes"),
        (sidecar.seed, "seed"),
        (sidecar.units_total, "units_total"),
    )
    for value, context in required:
        _ = _renderable_integer(value, context)
    for value, context in optional:
        if value is not None:
            _ = _renderable_integer(value, context)


def _validate_units(sidecar: ProgressSidecar) -> None:
    if (
        sidecar.units_total is not None
        and sidecar.units_completed > sidecar.units_total
    ):
        _fail("units_completed exceeds units_total")


def _validate_elapsed_times(sidecar: ProgressSidecar) -> None:
    phases = (
        sidecar.active_elapsed_ns,
        sidecar.checkpoint_elapsed_ns,
        sidecar.paused_elapsed_ns,
        sidecar.serialization_elapsed_ns,
        sidecar.verification_elapsed_ns,
    )
    if sum(phases) != sidecar.wall_elapsed_ns:
        _fail("elapsed phases do not exactly partition wall_elapsed_ns")


def _validate_timestamps(sidecar: ProgressSidecar) -> None:
    started = _timestamp_order_key(sidecar.started_at, "started_at")
    updated = _timestamp_order_key(sidecar.updated_at, "updated_at")
    if updated < started:
        _fail("updated_at precedes started_at")
    terminal = sidecar.status.value in TERMINAL_STATUSES
    if terminal != (sidecar.completed_at is not None):
        _fail("completed_at presence does not match terminal status")
    if sidecar.completed_at is not None:
        completed = _timestamp_order_key(sidecar.completed_at, "completed_at")
        if completed < updated:
            _fail("completed_at precedes updated_at")


def _validate_timing(sidecar: ProgressSidecar) -> None:
    _validate_units(sidecar)
    _validate_elapsed_times(sidecar)
    _validate_timestamps(sidecar)


def _validate_checkpoint_pair(sidecar: ProgressSidecar) -> None:
    has_path = sidecar.checkpoint_path is not None
    has_hash = sidecar.checkpoint_sha256 is not None
    if has_path != has_hash:
        _fail("checkpoint path/hash must be present together")
    if sidecar.checkpoint_sequence == 0 and has_path:
        _fail("checkpoint sequence zero cannot name checkpoint data")
    if sidecar.checkpoint_sequence > 0 and not has_path:
        _fail("positive checkpoint sequence requires checkpoint data")
    if sidecar.checkpoint_sha256 is not None:
        _digest(sidecar.checkpoint_sha256, "checkpoint_sha256")


def _validate_checkpoint_status(sidecar: ProgressSidecar) -> None:
    if (
        sidecar.status is ProgressStatus.CHECKPOINTED
        and sidecar.checkpoint_sequence == 0
    ):
        _fail("checkpointed status requires durable checkpoint data")


def _validate_checkpoint(sidecar: ProgressSidecar) -> None:
    _validate_checkpoint_pair(sidecar)
    _validate_checkpoint_status(sidecar)


def _validate_partial(sidecar: ProgressSidecar) -> None:
    members = (
        sidecar.partial_path is not None,
        sidecar.partial_bytes is not None,
        sidecar.partial_sha256 is not None,
    )
    if len(set(members)) != 1:
        _fail("partial path/bytes/hash must be present together")
    if sidecar.partial_sha256 is not None:
        _digest(sidecar.partial_sha256, "partial_sha256")
    if sidecar.status is ProgressStatus.COMPLETED and any(members):
        _fail("completed status cannot retain a partial artifact")


def _validate_diagnostic(sidecar: ProgressSidecar) -> None:
    has_code = sidecar.diagnostic_code is not None
    has_message = sidecar.diagnostic_message is not None
    if has_code != has_message:
        _fail("diagnostic code/message must be present together")
    required = sidecar.status in {
        ProgressStatus.CANCELLED,
        ProgressStatus.FAILED,
    }
    if required != has_code:
        _fail("diagnostic presence does not match progress status")
    if sidecar.diagnostic_code is not None:
        _identifier(sidecar.diagnostic_code, "diagnostic_code")


def _validate_direct_text_fields(sidecar: ProgressSidecar) -> None:
    required = (
        (sidecar.algorithm_id, "algorithm_id"),
        (sidecar.algorithm_version, "algorithm_version"),
        (sidecar.backend, "backend"),
        (sidecar.compatibility_fingerprint, "compatibility_fingerprint"),
        (sidecar.operation_id, "operation_id"),
        (sidecar.output_path, "output_path"),
        (sidecar.progress_path, "progress_path"),
        (sidecar.repository_revision, "repository_revision"),
        (sidecar.schema, "schema"),
        (sidecar.source_path, "source_path"),
        (sidecar.source_sha256, "source_sha256"),
        (sidecar.stage, "stage"),
        (sidecar.started_at, "started_at"),
        (sidecar.target_profile_fingerprint, "target_profile_fingerprint"),
        (sidecar.target_profile_id, "target_profile_id"),
        (sidecar.toolchain_fingerprint, "toolchain_fingerprint"),
        (sidecar.updated_at, "updated_at"),
    )
    optional = (
        (sidecar.checkpoint_path, "checkpoint_path"),
        (sidecar.checkpoint_sha256, "checkpoint_sha256"),
        (sidecar.completed_at, "completed_at"),
        (sidecar.device, "device"),
        (sidecar.diagnostic_code, "diagnostic_code"),
        (sidecar.diagnostic_message, "diagnostic_message"),
        (sidecar.partial_path, "partial_path"),
        (sidecar.partial_sha256, "partial_sha256"),
    )
    for value, context in required:
        _ = _string(value, context)
    for value, context in optional:
        if value is not None:
            _ = _string(value, context)


def validate(sidecar: ProgressSidecar) -> ProgressSidecar:
    """Validate one complete sidecar fail-closed.

    Returns:
        The same immutable sidecar after all invariants pass.

    """
    if type(sidecar) is not ProgressSidecar:
        _fail("sidecar must use the exact immutable type")
    _validate_direct_text_fields(sidecar)
    if type(sidecar.status) is not ProgressStatus:
        _fail("status must use the exact enum type")
    if sidecar.schema != SCHEMA_ID:
        _fail(f"unsupported progress schema: {sidecar.schema}")
    _validate_numeric_domain(sidecar)
    _validate_identity(sidecar)
    _validate_paths(sidecar)
    _validate_timing(sidecar)
    _validate_checkpoint(sidecar)
    _validate_partial(sidecar)
    _validate_diagnostic(sidecar)
    return sidecar


_ALLOWED_TRANSITIONS: Final = {
    ProgressStatus.QUEUED: frozenset({
        ProgressStatus.CANCELLED,
        ProgressStatus.FAILED,
        ProgressStatus.QUEUED,
        ProgressStatus.RUNNING,
    }),
    ProgressStatus.RUNNING: frozenset({
        ProgressStatus.CANCELLED,
        ProgressStatus.CHECKPOINTED,
        ProgressStatus.COMPLETED,
        ProgressStatus.FAILED,
        ProgressStatus.RUNNING,
    }),
    ProgressStatus.CHECKPOINTED: frozenset({
        ProgressStatus.CANCELLED,
        ProgressStatus.CHECKPOINTED,
        ProgressStatus.COMPLETED,
        ProgressStatus.FAILED,
        ProgressStatus.RUNNING,
    }),
}


# Following a mutable pointer can skip a short-lived RUNNING publication.
# Strict writer admission continues to use _ALLOWED_TRANSITIONS.
_ALLOWED_OBSERVED_TRANSITIONS: Final = {
    **_ALLOWED_TRANSITIONS,
    ProgressStatus.QUEUED: (
        _ALLOWED_TRANSITIONS[ProgressStatus.QUEUED]
        | _ALLOWED_TRANSITIONS[ProgressStatus.RUNNING]
    ),
}


def _validate_total_transition(
    previous: ProgressSidecar,
    current: ProgressSidecar,
) -> None:
    if previous.units_total is not None and (
        current.units_total != previous.units_total
    ):
        _fail("known units_total changed across progress transition")


def _validate_same_generation(
    previous: ProgressSidecar,
    current: ProgressSidecar,
) -> None:
    if current.checkpoint_sequence != previous.checkpoint_sequence:
        return
    previous_checkpoint = (
        previous.checkpoint_path,
        previous.checkpoint_sha256,
    )
    current_checkpoint = (
        current.checkpoint_path,
        current.checkpoint_sha256,
    )
    if current_checkpoint != previous_checkpoint:
        _fail("checkpoint generation changed without sequence advance")
    previous_partial = (
        previous.partial_path,
        previous.partial_bytes,
        previous.partial_sha256,
    )
    current_partial = (
        current.partial_path,
        current.partial_bytes,
        current.partial_sha256,
    )
    cleared_for_completion = (
        current.status is ProgressStatus.COMPLETED
        and current_partial == (None, None, None)
    )
    if current_partial != previous_partial and not cleared_for_completion:
        _fail("partial generation changed without sequence advance")


def _validate_checkpoint_transition(
    previous: ProgressSidecar,
    current: ProgressSidecar,
) -> None:
    if current.checkpoint_sequence < previous.checkpoint_sequence:
        _fail("checkpoint sequence moved backward")
    if current.checkpoint_sequence > previous.checkpoint_sequence + 1:
        _fail("checkpoint sequence skipped a generation")
    _validate_same_generation(previous, current)


def _validate_elapsed_transition(
    previous: ProgressSidecar,
    current: ProgressSidecar,
) -> None:
    fields_to_check = (
        "active_elapsed_ns",
        "checkpoint_elapsed_ns",
        "paused_elapsed_ns",
        "serialization_elapsed_ns",
        "units_completed",
        "verification_elapsed_ns",
        "wall_elapsed_ns",
    )
    for field_name in fields_to_check:
        if getattr(current, field_name) < getattr(previous, field_name):
            _fail(f"{field_name} moved backward")


def validate_transition(
    previous: ProgressSidecar,
    current: ProgressSidecar,
) -> ProgressSidecar:
    """Validate one monotonic update of an existing operation.

    Returns:
        The current sidecar after identity and transition checks pass.

    """
    old = validate(previous)
    new = validate(current)
    stable_fields = (
        "compatibility_fingerprint",
        "operation_id",
        "output_path",
        "progress_path",
        "repository_revision",
        "source_path",
        "started_at",
    )
    for field_name in stable_fields:
        if getattr(new, field_name) != getattr(old, field_name):
            _fail(f"{field_name} changed across progress transition")
    allowed = _ALLOWED_TRANSITIONS.get(old.status, frozenset())
    if new.status not in allowed:
        transition = f"{old.status.value}->{new.status.value}"
        _fail(f"invalid progress transition: {transition}")
    current_time = _timestamp_order_key(new.updated_at, "updated_at")
    previous_time = _timestamp_order_key(old.updated_at, "previous.updated_at")
    if current_time < previous_time:
        _fail("updated_at moved backward")
    _validate_total_transition(old, new)
    _validate_checkpoint_transition(old, new)
    _validate_elapsed_transition(old, new)
    return new


def _validate_observed_identity_and_status(
    old: ProgressSidecar,
    new: ProgressSidecar,
) -> None:
    stable_fields = (
        "compatibility_fingerprint",
        "operation_id",
        "output_path",
        "progress_path",
        "repository_revision",
        "source_path",
        "started_at",
    )
    for field_name in stable_fields:
        if getattr(new, field_name) != getattr(old, field_name):
            _fail(f"{field_name} changed across observed progress transition")
    allowed = _ALLOWED_OBSERVED_TRANSITIONS.get(old.status, frozenset())
    if new.status not in allowed:
        transition = f"{old.status.value}->{new.status.value}"
        _fail(f"invalid observed progress transition: {transition}")
    current_time = _timestamp_order_key(new.updated_at, "updated_at")
    previous_time = _timestamp_order_key(old.updated_at, "previous.updated_at")
    if current_time < previous_time:
        _fail("observed updated_at moved backward")


def _validate_observed_transition(
    previous: ProgressSidecar,
    current: ProgressSidecar,
) -> ProgressSidecar:
    """Validate a sampled observation without requiring every generation.

    Returns:
        Validated current sidecar after sampled-transition checks pass.

    """
    old = validate(previous)
    new = validate(current)
    _validate_observed_identity_and_status(old, new)
    _validate_total_transition(old, new)
    if new.checkpoint_sequence < old.checkpoint_sequence:
        _fail("observed checkpoint sequence moved backward")
    _validate_same_generation(old, new)
    _validate_elapsed_transition(old, new)
    return new


def to_document(sidecar: ProgressSidecar) -> JsonObject:
    """Convert one validated sidecar to its flat JSON object.

    Returns:
        Exact v1 document with the status enum encoded as text.

    """
    validated = validate(sidecar)
    document = cast("JsonObject", asdict(validated))
    document["status"] = validated.status.value
    return document


def encode(sidecar: ProgressSidecar) -> bytes:
    """Encode one sidecar as canonical UTF-8 JSON.

    Returns:
        Sorted compact JSON with one trailing newline.

    """
    text = _canonical_json_text(to_document(sidecar))
    return (text + "\n").encode("utf-8")


def _admit_sidecar_tree(tree: object) -> ProgressSidecar:
    return validate(_from_document(_mapping(tree, "progress sidecar")))


def loads(text: str) -> ProgressSidecar:
    """Parse one sidecar while rejecting duplicate keys.

    Returns:
        Immutable validated progress sidecar.

    Invalid JSON or sidecar invariants produce a ProgressSidecarError.

    """
    if type(text) is not str:
        _fail("progress JSON text must use exact string type")
    # Direct parser calls must obey the same UTF-8 wire budget as file reads.
    # Check character count first to avoid even encoding oversized input.
    if (
        len(text) > _MAX_SIDECAR_BYTES
        or len(text.encode("utf-8", errors="surrogatepass"))
        > _MAX_SIDECAR_BYTES
    ):
        _fail("progress sidecar exceeds maximum byte length")
    sidecar = _corroborate_json_record(text, "progress", _admit_sidecar_tree)
    # A short noncanonical UTF-8 spelling may expand beyond the canonical
    # ensure-ASCII pointer budget after decoding (e.g. multibyte text).
    _ = _admit_sidecar_wire_size(sidecar)
    return sidecar


def _admit_native_stat(receipt: object, context: str) -> os.stat_result:
    """Require a native stat wrapper and consumed numeric fields.

    Returns:
        The admitted native filesystem result.

    """
    if type(receipt) is not os.stat_result:
        _fail(f"{context} metadata must use native os.stat_result")
    # A caller can construct os.stat_result with foreign tuple members. Check
    # the consumed fields before comparisons, size arithmetic, or mode masks.
    for field in (
        "st_mode",
        "st_ino",
        "st_dev",
        "st_nlink",
        "st_size",
        "st_mtime_ns",
        "st_ctime_ns",
    ):
        if type(cast("object", getattr(receipt, field))) is not int:
            _fail(f"{context} metadata {field} must use a native integer")
    return receipt


def _admit_native_descriptor(receipt: object, context: str) -> int:
    """Require a native nonnegative C-int descriptor before using OS APIs.

    Returns:
        The admitted native C-int file descriptor.

    """
    if (
        type(receipt) is not int
        or receipt < 0
        or receipt > _MAX_NATIVE_FILE_DESCRIPTOR
    ):
        _fail(f"{context} descriptor must be a native bounded integer")
    return receipt


def _close_raw_descriptor_preserving_primary(
    descriptor: int, original_error: BaseException, context: str
) -> None:
    """Report unproved raw-descriptor cleanup without masking the cause."""
    try:
        if os.close(descriptor) is not None:
            _fail("raw descriptor close receipt must be None")
    except _CALLBACK_ERRORS as close_error:
        BaseException.add_note(
            original_error,
            f"{context} also failed: {_host_error_detail(close_error)}",
        )


def _verify_linux_read_path(path: Path, descriptor: int, context: str) -> None:
    # Device/inode checks cannot distinguish an open through a transient
    # redirected ancestor from a hard link to the same regular inode.
    # Require the raw native string receipt. Path.readlink() would construct
    # a Path before the exact-type admission check.
    read_link: Callable[[str], object] = os.readlink
    try:
        opened_path = read_link(f"/proc/self/fd/{descriptor}")
    except OSError as error:
        _fail_with_source(
            _host_error_message(
                f"{context} opened path cannot be verified", error
            ),
            error,
        )
    # Do not dispatch a foreign string subclass's comparison methods at
    # the trusted descriptor-path admission boundary.
    if type(opened_path) is not str:
        _fail(f"{context} opened path must use an exact native string")
    expected_path = os.path.abspath(path)  # ruff: ignore[os-path-abspath]
    if opened_path != expected_path:
        _fail(f"{context} opened path differs from requested path")


def _verify_opened_read_identity(
    path: Path,
    descriptor: int,
    context: str,
    *,
    phase: str = "file open",
) -> None:
    """Require an admitted regular descriptor to still name the read path."""
    opened = _admit_native_stat(os.fstat(descriptor), context)
    if not stat.S_ISREG(opened.st_mode):
        _fail(f"{context} must be a regular file")
    _reject_path_redirect(path, context)
    try:
        current = _admit_native_stat(path.stat(follow_symlinks=False), context)
    except OSError as error:
        _fail(
            _host_error_message(
                f"{context} path identity cannot be verified", error
            )
        )
    if (
        not stat.S_ISREG(current.st_mode)
        or opened.st_dev != current.st_dev
        or opened.st_ino != current.st_ino
    ):
        _fail(f"{context} path changed during {phase}")
    if sys.platform.startswith("linux"):
        _verify_linux_read_path(path, descriptor, context)


def _read_regular_bytes(
    path: Path, context: str, *, max_bytes: int | None = None
) -> bytes:
    """Read only a regular file, checking the opened descriptor as authority.

    Where supported, nonblocking/no-follow opens close the FIFO and leaf-link
    substitution window between path admission and descriptor admission.

    Returns:
        Exact bytes from one admitted regular-file descriptor.

    """
    _reject_path_redirect(path, context)
    if not stat.S_ISREG(_admit_native_stat(path.stat(), context).st_mode):
        _fail(f"{context} must be a regular file")
    flags = os.O_RDONLY
    flags |= cast("int", getattr(os, "O_NONBLOCK", 0))
    flags |= cast("int", getattr(os, "O_NOFOLLOW", 0))
    flags |= cast("int", getattr(os, "O_BINARY", 0))
    descriptor = _admit_native_descriptor(os.open(path, flags), context)
    try:
        _verify_opened_read_identity(path, descriptor, context)
        initial = _admit_native_stat(os.fstat(descriptor), context)
        if max_bytes is not None and initial.st_size > max_bytes:
            _fail(f"{context} exceeds maximum byte length")
        stream = FileIO(descriptor, "rb", closefd=True)
    except BaseException as error:
        _close_raw_descriptor_preserving_primary(
            descriptor, error, "read descriptor cleanup"
        )
        raise
    return _read_stream_preserving_primary(
        stream,
        descriptor=descriptor,
        admission=(path, context, initial),
        max_bytes=max_bytes,
    )


def _read_raw_chunk(stream: FileIO, size: int) -> bytes:
    chunk = stream.read(size)
    if type(chunk) is not bytes or len(chunk) > size:
        _fail("invalid raw stream read result")
    return chunk


def _read_with_budget(
    stream: FileIO, max_bytes: int | None, observed_size: int
) -> bytes:
    # The admitted regular inode is a natural allocation boundary even for
    # opaque checkpoint state, which has no separate fixed payload cap.
    # A huge declared count must not overflow the host read-size API.
    read_size = min(
        observed_size + 1,
        sys.maxsize,
        max_bytes + 1 if max_bytes is not None else sys.maxsize,
    )
    # Repeated tiny raw reads should not retain a Python object per chunk.
    assembled = bytearray()
    remaining = read_size
    while remaining > 0:
        # A sparse inode can claim terabytes while carrying no useful data.
        # Never pass that untrusted count as one FileIO allocation request.
        chunk = _read_raw_chunk(stream, min(remaining, _RAW_READ_CHUNK_BYTES))
        if not chunk:
            break
        assembled.extend(chunk)
        remaining -= len(chunk)
    return bytes(assembled)


def _require_complete_read(payload: bytes, expected: int, context: str) -> None:
    if len(payload) < expected:
        _fail(f"{context} incomplete file read")
    if len(payload) > expected:
        _fail(f"{context} invalid raw stream read length")


def _verify_closed_read_path(
    path: Path, context: str, initial: os.stat_result
) -> None:
    """Reattest the named inode after its raw stream closes."""
    _reject_path_redirect(path, context)
    try:
        observed = _admit_native_stat(path.stat(follow_symlinks=False), context)
    except OSError as error:
        detail = _host_error_detail(error)
        _fail_with_source(
            f"{context} path unavailable after stream close: {detail}", error
        )
    expected = (
        initial.st_dev,
        initial.st_ino,
        initial.st_size,
        initial.st_mtime_ns,
        initial.st_ctime_ns,
    )
    current = (
        observed.st_dev,
        observed.st_ino,
        observed.st_size,
        observed.st_mtime_ns,
        observed.st_ctime_ns,
    )
    if not stat.S_ISREG(observed.st_mode) or current != expected:
        _fail(f"{context} contents changed after stream close")


def _collect_verified_read(
    stream: FileIO,
    *,
    descriptor: int,
    admission: tuple[Path, str, os.stat_result],
    max_bytes: int | None,
) -> bytes:
    path, context, initial = admission
    payload = _read_with_budget(stream, max_bytes, initial.st_size)
    if max_bytes is not None and len(payload) > max_bytes:
        _fail(f"{context} exceeds maximum byte length")
    _require_complete_read(payload, initial.st_size, context)
    _verify_opened_read_identity(path, descriptor, context, phase="file read")
    final = _admit_native_stat(os.fstat(descriptor), context)
    if (
        initial.st_size != final.st_size
        or initial.st_mtime_ns != final.st_mtime_ns
        or initial.st_ctime_ns != final.st_ctime_ns
    ):
        _fail(f"{context} contents changed during file read")
    return payload


def _read_stream_preserving_primary(
    stream: FileIO,
    *,
    descriptor: int,
    admission: tuple[Path, str, os.stat_result],
    max_bytes: int | None,
) -> bytes:
    """Keep the read error primary if descriptor close also fails.

    Returns:
        Exact bytes from the admitted regular-file stream.

    Read failures retain precedence over later stream-close exceptions.

    """
    path, context, initial = admission
    try:
        payload = _collect_verified_read(
            stream,
            descriptor=descriptor,
            admission=admission,
            max_bytes=max_bytes,
        )
    finally:
        primary_error = sys.exception()
        try:
            if stream.close() is not None:
                _fail("read stream close receipt must be None")
        except BaseException as error:
            if primary_error is not None:
                BaseException.add_note(
                    primary_error,
                    _host_error_message("read stream close also failed", error),
                )
            else:
                raise
    # Close callbacks may rewrite a file after the last descriptor inspection.
    _verify_closed_read_path(path, context, initial)
    return payload


def read(path: Path) -> ProgressSidecar:
    """Read and validate one sidecar file.

    Returns:
        Immutable validated progress sidecar.

    Raises:
        ProgressSidecarError: If filesystem admission, reading, or validation
            fails, including unexpected stream cleanup exceptions.

    """
    admitted_path = _read_path(path)
    try:
        text = _read_regular_bytes(
            admitted_path, "progress sidecar", max_bytes=_MAX_SIDECAR_BYTES
        ).decode("utf-8-sig")
    except UnicodeDecodeError as error:
        _fail(f"invalid progress UTF-8: {_host_error_detail(error)}")
    except ProgressSidecarError:
        raise
    except _CALLBACK_ERRORS as error:
        failure = _failure_with_source(
            f"progress sidecar is unavailable: {_host_error_detail(error)}",
            error,
        )
        raise failure from error
    return loads(text)


def _open_durability_directory(path: Path) -> int:
    _reject_path_redirect(path, "progress durability directory")
    flags = os.O_RDONLY
    flags |= cast("int", getattr(os, "O_DIRECTORY", 0))
    flags |= cast("int", getattr(os, "O_NOFOLLOW", 0))
    return _admit_native_descriptor(
        os.open(path, flags), "progress durability directory"
    )


def _verify_durability_directory(path: Path, descriptor: int) -> None:
    context = "progress durability directory"
    _reject_path_redirect(path, context)
    opened = _admit_native_stat(os.fstat(descriptor), context)
    current = _admit_native_stat(path.stat(follow_symlinks=False), context)
    same_inode = (
        opened.st_dev == current.st_dev and opened.st_ino == current.st_ino
    )
    if (
        not stat.S_ISDIR(opened.st_mode)
        or not stat.S_ISDIR(current.st_mode)
        or not same_inode
    ):
        _fail("progress durability directory changed during sync")
    _reject_path_redirect(path, "progress durability directory")


def _require_native_sync_receipt(receipt: object, context: str) -> None:
    """Only a native ``None`` fsync return establishes completion."""
    if receipt is not None:
        _fail(f"{context} sync returned noncanonical completion receipt")


def _close_durability_directory(
    descriptor: int, sync_error: Exception | None
) -> None:
    try:
        if os.close(descriptor) is not None:
            _fail("progress directory close receipt must be None")
    except _CALLBACK_ERRORS as error:
        if sync_error is not None:
            BaseException.add_note(
                sync_error,
                _host_error_message(
                    "directory descriptor close also failed", error
                ),
            )
        else:
            message = (
                "directory descriptor close failed:"
                f" {_host_error_detail(error)}"
            )
            raise _DirectoryCloseAfterSyncError(message) from error


def _flush_parent(path: Path, *, platform: str = os.name) -> None:
    if platform == WINDOWS_PLATFORM:
        return
    descriptor = _open_durability_directory(path)
    sync_error: Exception | None = None
    try:
        try:
            _verify_durability_directory(path, descriptor)
            _require_native_sync_receipt(
                os.fsync(descriptor), "progress directory"
            )
            _verify_durability_directory(path, descriptor)
        except _CALLBACK_ERRORS as error:
            sync_error = error
            raise
    finally:
        _close_durability_directory(descriptor, sync_error)


def _confirm_directory_durability(
    published_path: Path,
    *,
    context: str,
    platform: str = os.name,
) -> None:
    try:
        _flush_parent(published_path.parent, platform=platform)
    except _DirectoryCloseAfterSyncError as error:
        message = (
            f"{context} committed durably but directory close failed: "
            f"{_host_error_detail(error)}"
        )
        raise ProgressSidecarCommittedError(message, published_path) from error
    except _CALLBACK_ERRORS as error:
        message = (
            f"{context} committed but durability confirmation failed: "
            f"{_host_error_detail(error)}"
        )
        raise ProgressSidecarDurabilityError(message, published_path) from error


def _confirm_publication_durability(
    published_path: Path,
    *,
    context: str,
    platform: str = os.name,
) -> None:
    _confirm_directory_durability(
        published_path, context=context, platform=platform
    )


def _writer_lock_path(destination: Path) -> Path:
    """Keep the single persistent lock name valid for long pointer basenames.

    A portable pointer basename can fill the entire POSIX 255-byte component
    budget. Its legacy ``.lock`` suffix would then exceed that budget, so
    derive a stable, full-digest name in the same directory. Existing shorter
    lock names retain their original on-disk coordination identity.

    Returns:
        The persistent lock path beside the destination.

    """
    direct = f"{destination.name}.lock"
    if len(os.fsencode(direct)) <= _MAX_PORTABLE_FILENAME_COMPONENT_BYTES:
        return destination.with_name(direct)
    digest = _checked_sha256(os.fsencode(destination.name)).hex()
    return destination.with_name(f".progress-lock-{digest}.lock")


def _require_native_lock_receipt(receipt: object, action: str) -> None:
    """Only a native lock API's ``None`` completion proves success."""
    if receipt is not None:
        _fail(f"progress writer lock {action} receipt must be None")


def _require_zero_lock_seek_receipt(receipt: object) -> None:
    """Reject unproved lock-byte positions, including boolean zero aliases."""
    if type(receipt) is not int or receipt != 0:
        _fail("progress writer lock seek receipt must be exact integer zero")


def _native_writer_lock_descriptor(receipt: object) -> int:
    """Reject nonnative, boolean, or out-of-range lock descriptor receipts.

    Returns:
        The admitted native writer-lock descriptor.

    """
    return _admit_native_descriptor(receipt, "progress writer lock")


def _acquire_writer_lock(stream: _LockStream) -> Callable[[], None]:
    file_descriptor = _native_writer_lock_descriptor(stream.fileno())
    _require_zero_lock_seek_receipt(stream.seek(0))
    if os.name == WINDOWS_PLATFORM:
        module = cast(
            "_WindowsLockModule",
            cast("object", import_module("msvcrt")),
        )
        _require_native_lock_receipt(
            module.locking(file_descriptor, module.LK_LOCK, 1), "acquisition"
        )

        def release() -> None:
            _require_zero_lock_seek_receipt(stream.seek(0))
            _require_native_lock_receipt(
                module.locking(file_descriptor, module.LK_UNLCK, 1), "release"
            )

        return release
    module = cast("_PosixLockModule", cast("object", import_module("fcntl")))
    _require_native_lock_receipt(
        module.flock(file_descriptor, module.LOCK_EX), "acquisition"
    )

    def release() -> None:
        _require_native_lock_receipt(
            module.flock(file_descriptor, module.LOCK_UN), "release"
        )

    return release


def _open_regular_writer_lock(lock_path: Path) -> _LockStream:
    """Admit a stable regular descriptor for process-shared writer locking.

    Returns:
        Open regular-file stream usable by the platform lock primitive.

    """
    context = "progress writer lock"
    present = lock_path.exists()
    if type(present) is not bool:
        _fail("progress writer lock presence must use a native boolean")
    if present and not stat.S_ISREG(
        _admit_native_stat(lock_path.stat(), context).st_mode
    ):
        _fail(f"{context} must be a regular file")
    flags = os.O_RDWR | os.O_CREAT | os.O_APPEND
    flags |= cast("int", getattr(os, "O_NONBLOCK", 0))
    flags |= cast("int", getattr(os, "O_NOFOLLOW", 0))
    flags |= cast("int", getattr(os, "O_BINARY", 0))
    # Persistent coordination files must not request broad access or execute.
    descriptor = _admit_native_descriptor(
        os.open(lock_path, flags, 0o600), context
    )
    try:
        if not stat.S_ISREG(
            _admit_native_stat(os.fstat(descriptor), context).st_mode
        ):
            _fail(f"{context} must be a regular file")
        return FileIO(descriptor, "r+b", closefd=True)
    except BaseException as error:
        _close_raw_descriptor_preserving_primary(
            descriptor, error, "writer lock descriptor cleanup"
        )
        raise


def _open_writer_lock_stream(lock_path: Path) -> _LockStream:
    try:
        _reject_path_redirect(lock_path.parent, "progress writer lock")
        lock_path.parent.mkdir(parents=True, exist_ok=True)
        _reject_path_redirect(lock_path, "progress writer lock")
        return _open_regular_writer_lock(lock_path)
    except ProgressSidecarError:
        raise
    except _CALLBACK_ERRORS as error:
        failure = _failure_with_source(
            _host_error_message("progress writer lock cannot be opened", error),
            error,
        )
        raise failure from error


def _release_writer_lock(release: Callable[[], None]) -> None:
    try:
        _require_native_lock_receipt(release(), "release callback")
    except ProgressSidecarError:
        raise
    except _CALLBACK_ERRORS as error:
        failure = _failure_with_source(
            _host_error_message(
                "progress writer lock cannot be released", error
            ),
            error,
        )
        raise failure from error


def _close_writer_lock_stream(stream: _LockStream) -> None:
    try:
        _require_native_lock_receipt(stream.close(), "close")
    except ProgressSidecarError:
        raise
    except _CALLBACK_ERRORS as error:
        failure = _failure_with_source(
            _host_error_message("progress writer lock cannot be closed", error),
            error,
        )
        raise failure from error


def _release_writer_lock_preserving_primary(
    release: Callable[[], None],
) -> None:
    primary_error = sys.exception()
    try:
        _release_writer_lock(release)
    except _CALLBACK_ERRORS as error:
        if primary_error is not None:
            BaseException.add_note(
                primary_error,
                f"writer lock release also failed: {_host_error_detail(error)}",
            )
            return
        raise


def _close_writer_lock_preserving_primary(stream: _LockStream) -> None:
    primary_error = sys.exception()
    try:
        _close_writer_lock_stream(stream)
    except _CALLBACK_ERRORS as error:
        if primary_error is not None:
            BaseException.add_note(
                primary_error,
                f"writer lock close also failed: {_host_error_detail(error)}",
            )
            return
        raise


def _admit_acquired_lock_inodes(
    lock_path: Path, stream: _LockStream
) -> tuple[os.stat_result, os.stat_result]:
    _reject_path_redirect(lock_path, "progress writer lock")
    try:
        descriptor = _native_writer_lock_descriptor(stream.fileno())
        opened = _admit_native_stat(
            os.fstat(descriptor), "progress writer lock"
        )
        current = _admit_native_stat(
            lock_path.stat(follow_symlinks=False), "progress writer lock"
        )
    except ProgressSidecarError:
        raise
    except _CALLBACK_ERRORS as error:
        failure = _failure_with_source(
            _host_error_message(
                "progress writer lock identity cannot be verified", error
            ),
            error,
        )
        raise failure from error
    return opened, current


def _verify_acquired_writer_lock(lock_path: Path, stream: _LockStream) -> None:
    """Reject a linked or replaced lock with a ProgressSidecarError."""
    opened, current = _admit_acquired_lock_inodes(lock_path, stream)
    if not stat.S_ISREG(opened.st_mode):
        _fail("progress writer lock opened descriptor must be a regular file")
    if (
        not stat.S_ISREG(current.st_mode)
        or opened.st_dev != current.st_dev
        or opened.st_ino != current.st_ino
    ):
        _fail("progress writer lock path changed during acquisition")
    if opened.st_nlink != 1 or current.st_nlink != 1:
        _fail("progress writer lock has an external hard link")


@contextmanager
def _writer_lock(destination: Path) -> Generator[_LockStream]:
    stream = _open_writer_lock_stream(_writer_lock_path(destination))
    try:
        try:
            release = _acquire_writer_lock(stream)
        except ProgressSidecarError:
            raise
        except _CALLBACK_ERRORS as error:
            failure = _failure_with_source(
                _host_error_message(
                    "progress writer lock cannot be acquired", error
                ),
                error,
            )
            raise failure from error
        try:
            _verify_acquired_writer_lock(_writer_lock_path(destination), stream)
            yield stream
        finally:
            _release_writer_lock_preserving_primary(release)
    finally:
        _close_writer_lock_preserving_primary(stream)


@dataclass(slots=True)
class _WriterPublicationReceipt:
    completed: bool = False
    body_error: BaseException | None = None


@contextmanager
def _writer_publication_body(
    destination: Path, receipt: _WriterPublicationReceipt
) -> Generator[_LockStream]:
    with _writer_lock(destination) as stream:
        try:
            yield stream
        except BaseException as error:
            # A substituted writer context cannot swallow a rejected body.
            receipt.body_error = error
            raise
        receipt.completed = True


def _preserve_publication_body_failure(
    receipt: _WriterPublicationReceipt, secondary: Exception
) -> None:
    primary = receipt.body_error
    if primary is not None and primary is not secondary:
        BaseException.add_note(
            primary, "writer lock context cleanup also failed"
        )
        raise primary


@contextmanager
def _writer_publication_lock(destination: Path) -> Generator[_LockStream]:
    receipt = _WriterPublicationReceipt()
    try:
        with _writer_publication_body(destination, receipt) as stream:
            yield stream
    except ProgressSidecarCommittedError as error:
        _preserve_publication_body_failure(receipt, error)
        raise
    except _OPERATOR_ERRORS as error:
        _preserve_publication_body_failure(receipt, error)
        if not receipt.completed:
            raise
        message = _host_error_message(
            "progress sidecar committed durably but writer lock cleanup failed",
            error,
        )
        source = (
            error.__cause__
            if isinstance(error, ProgressSidecarError)
            and isinstance(error.__cause__, Exception)
            else error
        )
        raise ProgressSidecarCommittedError(message, destination) from source
    if receipt.body_error is not None:
        raise receipt.body_error


def _owned_temporary_still_named(
    temporary: Path, identity: tuple[int, int] | None
) -> bool:
    """Never remove a foreign entry substituted for the staging inode.

    Returns:
        Whether the pathname still names the originally created regular inode.

    """
    if identity is None:
        # Descriptor admission failed before ownership could be proved. A
        # replaced staging path may name an unrelated inode or symlink; leave
        # that path intact rather than risk deleting a foreign entry.
        return False
    try:
        current = _admit_native_stat(
            temporary.stat(follow_symlinks=False), "progress temporary cleanup"
        )
    except FileNotFoundError:
        return False
    return (
        stat.S_ISREG(current.st_mode)
        and (
            current.st_dev,
            current.st_ino,
        )
        == identity
    )


def _cleanup_mutable_temporary(
    temporary: Path,
    *,
    replaced: bool,
    identity: tuple[int, int] | None,
) -> None:
    if replaced:
        return
    primary_error = sys.exception()
    try:
        if not _owned_temporary_still_named(temporary, identity):
            return
        temporary.unlink(missing_ok=True)
    except _CALLBACK_ERRORS as error:
        if primary_error is not None:
            BaseException.add_note(
                primary_error,
                _host_error_message(
                    "mutable temporary cleanup also failed", error
                ),
            )
            return
        raise


def _close_unadmitted_temporary(descriptor: int, error: BaseException) -> None:
    """Preserve staging-admission failure over descriptor-close errors."""
    _close_raw_descriptor_preserving_primary(
        descriptor, error, "progress temporary cleanup"
    )


def _temporary_descriptor_identity(descriptor: int) -> tuple[int, int]:
    """Retain the inode created by mkstemp before stream ownership moves.

    Returns:
        Device and inode numbers for the unique staging descriptor.

    """
    _ = _admit_native_descriptor(descriptor, "progress temporary")
    try:
        opened = _admit_native_stat(os.fstat(descriptor), "progress temporary")
    except _CALLBACK_ERRORS as error:
        _close_unadmitted_temporary(descriptor, error)
        failure = _failure_with_source(
            _host_error_message(
                "progress temporary descriptor cannot be inspected", error
            ),
            error,
        )
        raise failure from error
    if not stat.S_ISREG(opened.st_mode):
        error = ProgressSidecarError(
            "progress temporary descriptor must be a regular file"
        )
        _close_unadmitted_temporary(descriptor, error)
        raise error
    return opened.st_dev, opened.st_ino


def _admit_staging_path(destination: Path, pathname: object) -> Path:
    """Admit an exact native mkstemp stage name in the requested directory.

    Returns:
        The lexical staging path with the expected random-name shape.

    """
    if type(pathname) is not str:
        _fail("progress temporary path receipt must be an exact string")
    temporary = Path(pathname)
    prefix = _temporary_stage_prefix(destination)
    basename = temporary.name
    # tempfile.mkstemp returns an absolute pathname even if its ``dir`` was
    # relative. Normalize only the expected parent lexically: resolving links
    # would authorize exactly the redirections forbidden by staging checks.
    requested_parent = Path(os.path.abspath(destination.parent))  # ruff: ignore[os-path-abspath]
    if (
        not temporary.is_absolute()
        or temporary != Path(os.path.abspath(temporary))  # ruff: ignore[os-path-abspath]
        or temporary.parent != requested_parent
    ):
        _fail("progress temporary path receipt is outside requested directory")
    if not basename.startswith(prefix) or not basename.endswith(".tmp"):
        _fail("progress temporary path receipt has an unexpected stage name")
    token = basename[len(prefix) : -len(".tmp")]
    if _RETAINED_STAGING_TOKEN.fullmatch(token) is None:
        _fail("progress temporary path receipt has an unexpected stage token")
    return temporary


def _admit_created_temporary(
    destination: Path, descriptor: int, pathname: object
) -> tuple[Path, tuple[int, int]]:
    """Bind mkstemp's native pathname receipt to the requested stage.

    Returns:
        Admitted staging name and opened descriptor inode identity.

    """
    identity = _temporary_descriptor_identity(descriptor)
    try:
        temporary = _admit_staging_path(destination, pathname)
    except _CALLBACK_ERRORS as error:
        # The returned name may belong to a foreign directory or inode.
        # Close the owned descriptor without following or unlinking the name.
        _close_unadmitted_temporary(descriptor, error)
        if isinstance(error, ProgressSidecarError):
            raise
        detail = _host_error_detail(error)
        failure = _failure_with_source(
            f"progress temporary path receipt failed: {detail}", error
        )
        raise failure from error
    return temporary, identity


def _admit_temporary_inode(
    observed: os.stat_result, identity: tuple[int, int], expected_size: int
) -> None:
    """Require the same regular staging inode with its expected byte count."""
    observed = _admit_native_stat(observed, "progress temporary")
    if (
        not stat.S_ISREG(observed.st_mode)
        or (observed.st_dev, observed.st_ino) != identity
        or observed.st_size != expected_size
    ):
        _fail("progress temporary inode or size changed during staging")
    if observed.st_nlink != 1:
        _fail("progress temporary gained an external hard link during staging")


def _read_staged_chunk(descriptor: int, requested: int) -> bytes:
    """Reject malformed raw reads, including simulated unsupported streams.

    Returns:
        One valid bounded read chunk.

    """
    chunk = os.read(descriptor, requested)
    if type(chunk) is not bytes or len(chunk) > requested:
        _fail("progress temporary returned invalid read bytes")
    return chunk


def _staged_digest(descriptor: int, expected_size: int) -> bytes:
    """Hash bounded staged bytes, rejecting missing or extra file content.

    Returns:
        SHA-256 digest of exactly the declared number of bytes.

    """
    direct = sha256()
    independent = hashlib.new("sha256")
    remaining = expected_size
    while remaining:
        chunk = _read_staged_chunk(
            descriptor, min(remaining, _RAW_READ_CHUNK_BYTES)
        )
        if not chunk:
            _fail("progress temporary has incomplete staged bytes")
        direct.update(chunk)
        independent.update(chunk)
        remaining -= len(chunk)
    if _read_staged_chunk(descriptor, 1):
        _fail("progress temporary size changed during staging")
    independent_digest = independent.digest()
    if direct.digest() != independent_digest:
        _fail("progress SHA-256 providers disagree")
    return independent_digest


def _verify_staged_content(
    temporary: Path,
    descriptor: int,
    identity: tuple[int, int],
    *,
    payload: bytes,
) -> os.stat_result:
    """Bind staged bytes and identity; return the pre-close metadata receipt.

    Returns:
        Admitted inode metadata after the content digest verification.

    """
    _verify_opened_read_identity(temporary, descriptor, "progress temporary")
    initial = os.fstat(descriptor)
    _admit_temporary_inode(initial, identity, len(payload))
    staged_digest = _staged_digest(descriptor, len(payload))
    _verify_opened_read_identity(
        temporary, descriptor, "progress temporary", phase="content check"
    )
    final = os.fstat(descriptor)
    _admit_temporary_inode(final, identity, len(payload))
    if (
        final.st_size != initial.st_size
        or final.st_mtime_ns != initial.st_mtime_ns
        or final.st_ctime_ns != initial.st_ctime_ns
    ):
        _fail("progress temporary contents changed during verification")
    if staged_digest != _checked_sha256(payload):
        _fail("progress temporary content does not match staged bytes")
    return final


def _close_staged_reader(descriptor: int) -> None:
    """Preserve the earlier staged-read error over descriptor-close failure."""
    primary_error = sys.exception()
    try:
        if os.close(descriptor) is not None:
            _fail("progress temporary descriptor close receipt must be None")
    except _CALLBACK_ERRORS as error:
        if primary_error is not None:
            BaseException.add_note(
                primary_error,
                _host_error_message(
                    "progress temporary descriptor close also failed", error
                ),
            )
        else:
            _fail_with_source(
                _host_error_message(
                    "progress temporary descriptor close failed", error
                ),
                error,
            )


def _open_staged_reader(temporary: Path) -> int:
    """Open a nonfollowing, nonblocking reader for staged content.

    Returns:
        File descriptor owned by the verifying caller.

    Raises:
        ProgressSidecarError: Opening the staged reader fails.

    """
    flags = os.O_RDONLY
    flags |= cast("int", getattr(os, "O_NONBLOCK", 0))
    flags |= cast("int", getattr(os, "O_NOFOLLOW", 0))
    flags |= cast("int", getattr(os, "O_BINARY", 0))
    try:
        return _admit_native_descriptor(
            os.open(temporary, flags), "progress temporary"
        )
    except ProgressSidecarError:
        raise
    except _CALLBACK_ERRORS as error:
        failure = _failure_with_source(
            _host_error_message("progress temporary cannot be verified", error),
            error,
        )
        raise failure from error


def _admit_temporary_path(
    temporary: Path, identity: tuple[int, int], expected_size: int
) -> None:
    """Check pathname redirects and exclusive staged-inode ownership."""
    _reject_path_redirect(temporary, "progress temporary")
    try:
        current = temporary.stat(follow_symlinks=False)
    except _CALLBACK_ERRORS as error:
        failure = _failure_with_source(
            _host_error_message(
                "progress temporary identity cannot be verified", error
            ),
            error,
        )
        raise failure from error
    _admit_temporary_inode(current, identity, expected_size)


def _verify_written_temporary(
    temporary: Path, identity: tuple[int, int], payload: bytes
) -> None:
    """Recheck the staged pathname and all bytes before publication.

    A same-inode, same-length overwrite evades inode/size-only admission.
    Opaque checkpoint size remains unbounded; verification reads are 64 KiB.

    Raises:
        ProgressSidecarError: If the staging inode or contents are invalid.

    """
    _admit_temporary_path(temporary, identity, len(payload))
    descriptor = _open_staged_reader(temporary)
    try:
        try:
            verified = _verify_staged_content(
                temporary, descriptor, identity, payload=payload
            )
        except ProgressSidecarError:
            raise
        except _CALLBACK_ERRORS as error:
            failure = _failure_with_source(
                _host_error_message(
                    "progress temporary verification failed", error
                ),
                error,
            )
            raise failure from error
    finally:
        _close_staged_reader(descriptor)
    # A close callback can rewrite a verified same-inode stage without
    # changing its size or mtime; reject before linking or replacing it.
    _admit_temporary_path(temporary, identity, len(payload))
    _verify_closed_read_path(temporary, "progress temporary", verified)


def _confirm_mutable_postpublication_identity(
    destination: Path, identity: tuple[int, int], payload: bytes
) -> None:
    """Check the committed pointer still owns its verified staged bytes.

    Raises:
        ProgressSidecarCommittedError: If the pointer was replaced or linked
            after the durable publication but before final admission.

    """
    try:
        _admit_temporary_path(destination, identity, len(payload))
        committed = _read_regular_bytes(
            destination, "committed progress sidecar", max_bytes=len(payload)
        )
        _admit_temporary_path(destination, identity, len(payload))
        if committed != payload:
            _fail("progress sidecar content changed after durable publication")
    except _CALLBACK_ERRORS as error:
        message = (
            "progress sidecar committed durably but final identity "
            f"admission failed: {_host_error_detail(error)}"
        )
        raise ProgressSidecarCommittedError(message, destination) from error


def _temporary_stage_prefix(destination: Path) -> str:
    """Keep exclusive staging names short even for long valid destinations.

    Returns:
        A reproducible naming hint; inode checks, not this name, own identity.

    """
    direct = f".{destination.name}."
    if len(os.fsencode(direct)) <= _MAX_STAGING_PREFIX_BYTES:
        return direct
    # This digest is only a collision-prone name hint. The exclusive mkstemp
    # creator and verified stage inode remain the publication authority.
    digest = _checked_sha256(os.fsencode(destination.name)).hex()
    return f".progress-{digest[:_STAGING_DIGEST_HEX_CHARS]}."


def _close_mutable_parent(
    descriptor: int, destination: Path, *, replaced: bool
) -> None:
    """Retain commit evidence if a pinned-directory close reports failure.

    Raises:
        ProgressSidecarCommittedError: If a completed replacement cannot close.

    """
    primary = sys.exception()
    if primary is not None:
        _close_raw_descriptor_preserving_primary(
            descriptor, primary, "progress mutable parent close"
        )
        return
    try:
        if os.close(descriptor) is not None:
            _fail("progress mutable parent close receipt must be None")
    except _CALLBACK_ERRORS as error:
        message = (
            f"progress mutable parent close failed: {_host_error_detail(error)}"
        )
        if replaced:
            raise ProgressSidecarCommittedError(message, destination) from error
        failure = _failure_with_source(message, error)
        raise failure from error


def _replace_pinned_mutable_stage(
    temporary: Path,
    destination: Path,
    stage_receipt: tuple[tuple[int, int], int],
    *,
    parent_descriptor: int,
) -> None:
    """Verify staged inode then rename both leaves under the same dirfd.

    Raises:
        ProgressSidecarCommittedError: If the rename gives a bad receipt.

    """
    identity, payload_size = stage_receipt
    _verify_durability_directory(destination.parent, parent_descriptor)
    observed = _admit_native_stat(
        os.stat(
            temporary.name,
            dir_fd=parent_descriptor,
            follow_symlinks=False,
        ),
        "progress mutable staged inode",
    )
    _admit_temporary_inode(observed, identity, payload_size)
    _verify_durability_directory(destination.parent, parent_descriptor)
    receipt = os.replace(
        temporary.name,
        destination.name,
        src_dir_fd=parent_descriptor,
        dst_dir_fd=parent_descriptor,
    )
    if receipt is not None:
        message = "progress mutable replacement returned a noncanonical receipt"
        raise ProgressSidecarCommittedError(message, destination)


def _open_mutable_parent(destination: Path) -> int:
    """Open the physical POSIX destination before any leaf replacement.

    Returns:
        Native directory descriptor for anchored stage and pointer admission.

    Raises:
        ProgressSidecarError: If the parent cannot be opened and admitted.

    """
    try:
        return _open_durability_directory(destination.parent)
    except ProgressSidecarError:
        raise
    except _CALLBACK_ERRORS as error:
        failure = _failure_with_source(
            f"progress mutable parent open failed: {_host_error_detail(error)}",
            error,
        )
        raise failure from error


def _replace_mutable_pointer(
    temporary: Path,
    destination: Path,
    identity: tuple[int, int],
    *,
    payload_size: int,
) -> None:
    """Replace a verified stage relative to one pinned POSIX parent inode.

    Raises:
        ProgressSidecarError: When staging or replacement cannot be admitted.

    """
    if os.name == WINDOWS_PLATFORM:
        _ = temporary.replace(destination)
        return
    expected_parent = Path(os.path.abspath(destination.parent))  # ruff: ignore[os-path-abspath]
    if temporary.parent != expected_parent:
        _fail("progress mutable stage requires its destination parent")
    parent_descriptor = _open_mutable_parent(destination)
    replaced = False
    try:
        _replace_pinned_mutable_stage(
            temporary,
            destination,
            (identity, payload_size),
            parent_descriptor=parent_descriptor,
        )
        replaced = True
    except ProgressSidecarError:
        raise
    except _CALLBACK_ERRORS as error:
        failure = _failure_with_source(
            f"progress mutable replacement failed: {_host_error_detail(error)}",
            error,
        )
        raise failure from error
    finally:
        _close_mutable_parent(parent_descriptor, destination, replaced=replaced)


def _write_atomic_bytes(
    destination: Path,
    payload: bytes,
    *,
    held_lock: _LockStream | None = None,
) -> Path:
    destination.parent.mkdir(parents=True, exist_ok=True)
    _reject_path_redirect(destination, "progress sidecar")
    descriptor, temporary_name = tempfile.mkstemp(
        dir=destination.parent,
        prefix=_temporary_stage_prefix(destination),
        suffix=".tmp",
    )
    temporary, temporary_identity = _admit_created_temporary(
        destination, descriptor, temporary_name
    )
    replaced = False
    try:
        _write_payload_descriptor(descriptor, payload)
        _reject_path_redirect(destination, "progress sidecar")
        _verify_written_temporary(temporary, temporary_identity, payload)
        if held_lock is not None:
            _verify_acquired_writer_lock(
                _writer_lock_path(destination), held_lock
            )
        _replace_mutable_pointer(
            temporary,
            destination,
            temporary_identity,
            payload_size=len(payload),
        )
        replaced = True
        _confirm_publication_durability(
            destination,
            context="progress sidecar",
        )
    finally:
        _cleanup_mutable_temporary(
            temporary,
            replaced=replaced,
            identity=temporary_identity,
        )
    _confirm_mutable_postpublication_identity(
        destination, temporary_identity, payload
    )
    return destination


def _native_link_status(probe: Callable[[], bool], kind: str) -> bool:
    """Admit native link receipts and preserve host failure evidence.

    Returns:
        The exact native redirect verdict.

    """
    try:
        verdict = probe()
    except _CALLBACK_ERRORS as error:
        detail = _host_error_detail(error)
        failure = _failure_with_source(
            f"progress path {kind} probe failed: {detail}", error
        )
        raise failure from error
    if type(verdict) is not bool:
        _fail(f"progress path {kind} probe must return a native boolean")
    return verdict


def _path_redirects(path: Path) -> bool:
    """Reject foreign link-status receipts before truth-value dispatch.

    Returns:
        Whether the path is a symbolic link or junction.

    """
    return _native_link_status(
        path.is_symlink, "symlink"
    ) or _native_link_status(path.is_junction, "junction")


def _redirecting_component(path: Path) -> Path | None:
    candidate = path
    while True:
        if _path_redirects(candidate):
            return candidate
        parent = candidate.parent
        if parent == candidate:
            return None
        candidate = parent


def _reject_path_redirect(path: Path, context: str) -> None:
    redirect = _redirecting_component(path)
    if redirect is not None:
        _fail(f"{context} path is linked: {redirect}")


def _admit_immutable_link_receipt(
    temporary: Path, destination: Path, receipt: object
) -> None:
    """Reject forged link completion with evidence of physical publication.

    A noncanonical return can follow a real hard link, or an untrusted no-op.
    Do not claim committed durability without matching named inode evidence.

    Raises:
        ProgressSidecarDurabilityError: If publication occurred, without a
            trustworthy completion receipt or confirmed durability.

    """
    if receipt is None:
        return
    _reject_path_redirect(destination, "immutable progress payload")
    try:
        linked = _admit_native_stat(
            destination.stat(follow_symlinks=False),
            "immutable progress payload",
        )
        staged = _admit_native_stat(
            temporary.stat(follow_symlinks=False),
            "immutable progress temporary",
        )
    except FileNotFoundError:
        _fail("immutable progress link receipt lacks a published inode")
    except _CALLBACK_ERRORS as error:
        detail = _host_error_detail(error)
        failure = _failure_with_source(
            f"immutable progress link receipt cannot be verified: {detail}",
            error,
        )
        raise failure from error
    if not stat.S_ISREG(linked.st_mode) or (
        linked.st_dev,
        linked.st_ino,
    ) != (staged.st_dev, staged.st_ino):
        _fail("immutable progress link receipt mismatches published inode")
    message = "immutable progress link receipt invalid; durability unconfirmed"
    raise ProgressSidecarDurabilityError(message, destination)


def _publish_no_replace(
    temporary: Path,
    destination: Path,
    *,
    platform: str = os.name,
) -> None:
    if platform == WINDOWS_PLATFORM:
        _ = temporary.rename(destination)
    else:
        receipt = os.link(temporary, destination)
        _admit_immutable_link_receipt(temporary, destination, receipt)


def _require_complete_payload_write(written: int, expected: int) -> None:
    if type(written) is not int:
        _fail("short payload write: invalid integer byte count")
    if written != expected:
        _fail(f"short payload write: wrote {written} of {expected} bytes")


def _write_and_sync_payload(
    stream: BinaryIO, descriptor: int, payload: bytes
) -> None:
    written = stream.write(payload)
    _require_complete_payload_write(written, len(payload))
    if stream.flush() is not None:
        _fail("progress file flush returned noncanonical completion receipt")
    sync_descriptor = stream.fileno()
    if type(sync_descriptor) is not int or sync_descriptor != descriptor:
        _fail("progress payload stream descriptor changed before file sync")
    _require_native_sync_receipt(os.fsync(sync_descriptor), "progress file")


def _write_payload_descriptor(descriptor: int, payload: bytes) -> None:
    try:
        stream = os.fdopen(descriptor, "wb")
    except BaseException as error:
        _close_raw_descriptor_preserving_primary(
            descriptor, error, "payload descriptor ownership cleanup"
        )
        raise
    try:
        _write_and_sync_payload(stream, descriptor, payload)
    finally:
        primary_error = sys.exception()
        try:
            if stream.close() is not None:
                _fail("progress payload close receipt must be None")
        except BaseException as error:
            if primary_error is not None:
                BaseException.add_note(
                    primary_error,
                    _host_error_message(
                        "payload descriptor close also failed", error
                    ),
                )
            else:
                raise


def _admit_collided_immutable_inode(destination: Path) -> os.stat_result:
    """Reject a pre-existing generation with an externally writable alias.

    Returns:
        Stat metadata for the single-link regular collision inode.

    """
    _reject_path_redirect(destination, "immutable progress payload")
    observed = _admit_native_stat(
        destination.stat(follow_symlinks=False), "immutable progress payload"
    )
    if not stat.S_ISREG(observed.st_mode):
        _fail("immutable progress payload must be a regular file")
    if observed.st_nlink != 1:
        _fail("immutable progress payload has an external hard link")
    return observed


_RETAINED_STAGING_LINK_COUNT = 2
# Collision repair inspects physical directory entries, including unrelated
# names: a large hostile sibling inventory must not force an unbounded walk.
_MAX_RETAINED_STAGING_DIRECTORY_ENTRIES = 4_096
# Python 3.14's mkstemp candidate alphabet is not arbitrary glob text.
_RETAINED_STAGING_TOKEN = re.compile(r"[a-z0-9_]{8}")


def _has_retained_stage_name(name: object, prefix: str) -> bool:
    if type(name) is not str:
        return False
    return (
        name.startswith(prefix)
        and name.endswith(".tmp")
        and _RETAINED_STAGING_TOKEN.fullmatch(name[len(prefix) : -len(".tmp")])
        is not None
    )


def _matches_retained_immutable_stage(
    entry: os.DirEntry[str],
    prefix: str,
    identity: tuple[int, int],
    *,
    name: str | None = None,
) -> bool:
    """Check one literal-pattern, regular, same-inode staging entry.

    Returns:
        Whether this entry is a candidate retained alias.

    """
    if name is None:
        name = entry.name
    if not _has_retained_stage_name(name, prefix):
        return False
    try:
        observed = _admit_native_stat(
            entry.stat(follow_symlinks=False), "immutable staging alias"
        )
    except _OUTPUT_STREAM_ERRORS:
        return False
    return (
        stat.S_ISREG(observed.st_mode)
        and (
            observed.st_dev,
            observed.st_ino,
        )
        == identity
    )


def _collect_retained_stage_matches(
    entries: Iterable[os.DirEntry[str]],
    destination: Path,
    *,
    prefix: str,
    identity: tuple[int, int],
) -> list[Path]:
    matches: list[Path] = []
    for count, entry in enumerate(entries, start=1):
        if count > _MAX_RETAINED_STAGING_DIRECTORY_ENTRIES:
            _fail("immutable staging alias directory scan exceeds budget")
        name = entry.name
        if type(name) is not str:
            continue
        if _matches_retained_immutable_stage(
            entry, prefix, identity, name=name
        ):
            matches.append(destination.parent / name)
    return matches


def _find_retained_immutable_stage(
    destination: Path, identity: tuple[int, int]
) -> Path | None:
    """Find a sole matching same-inode staging-pattern alias.

    Returns:
        The only matching same-inode staging entry, when it exists.

    Raises:
        ProgressSidecarError: The retained stage cannot be identified.

    """
    raw_prefix = _temporary_stage_prefix(destination)
    receipt: list[list[Path]] = []
    try:
        with os.scandir(destination.parent) as entries:
            receipt.append(
                _collect_retained_stage_matches(
                    entries, destination, prefix=raw_prefix, identity=identity
                )
            )
    except ProgressSidecarError:
        raise
    except _CALLBACK_ERRORS as error:
        message = "immutable staging alias directory scan failed"
        raise ProgressSidecarError(message) from error
    if not receipt:
        # A substituted scan context may swallow an iterator or bound failure.
        _fail("immutable staging alias directory scan was suppressed")
    matches = receipt[0]
    return matches[0] if len(matches) == 1 else None


def _verify_retained_immutable_alias(
    destination: Path, alias: Path, previous: os.stat_result
) -> None:
    """Require unchanged collision and alias identity after payload read."""
    current = _admit_native_stat(
        destination.stat(follow_symlinks=False), "immutable progress payload"
    )
    if (
        current.st_dev,
        current.st_ino,
        current.st_nlink,
        current.st_ctime_ns,
        current.st_mtime_ns,
    ) != (
        previous.st_dev,
        previous.st_ino,
        previous.st_nlink,
        previous.st_ctime_ns,
        previous.st_mtime_ns,
    ):
        _fail("immutable progress payload collision inode changed")
    _reject_path_redirect(alias, "immutable progress temporary")
    linked = _admit_native_stat(
        alias.stat(follow_symlinks=False), "immutable staging alias"
    )
    if (linked.st_dev, linked.st_ino) != (previous.st_dev, previous.st_ino):
        _fail("immutable progress temporary changed before recovery cleanup")


def _repair_retained_immutable_stage(destination: Path, payload: bytes) -> None:
    """Clean a matching staging alias only after its bytes are admitted."""
    observed = _admit_native_stat(
        destination.stat(follow_symlinks=False), "immutable progress payload"
    )
    if (
        not stat.S_ISREG(observed.st_mode)
        or observed.st_nlink != _RETAINED_STAGING_LINK_COUNT
    ):
        return
    alias = _find_retained_immutable_stage(
        destination, (observed.st_dev, observed.st_ino)
    )
    if alias is None:
        return
    existing = _read_regular_bytes(
        destination, "immutable progress payload", max_bytes=len(payload)
    )
    if existing != payload:
        _fail(f"immutable progress payload already differs: {destination}")
    # A different candidate or a changed collision must not lose the alias.
    _verify_retained_immutable_alias(destination, alias, observed)
    if not _owned_temporary_still_named(
        alias, (observed.st_dev, observed.st_ino)
    ):
        _fail("immutable progress temporary changed before recovery cleanup")
    alias.unlink()


def _admit_existing_immutable(
    destination: Path, payload: bytes
) -> tuple[int, int]:
    try:
        _repair_retained_immutable_stage(destination, payload)
        initial = _admit_collided_immutable_inode(destination)
        existing = _read_regular_bytes(
            destination,
            "immutable progress payload",
            max_bytes=len(payload),
        )
        final = _admit_collided_immutable_inode(destination)
    except OSError as error:
        _fail(
            _host_error_message(
                "immutable progress payload publication failed", error
            )
        )
    if (initial.st_dev, initial.st_ino) != (final.st_dev, final.st_ino):
        _fail("immutable progress payload collision inode changed")
    if existing != payload:
        _fail(f"immutable progress payload already differs: {destination}")
    return final.st_dev, final.st_ino


def _publish_immutable_payload(
    temporary: Path,
    destination: Path,
    payload: bytes,
    *,
    platform: str,
) -> tuple[int, int] | None:
    """Return an admitted collision inode, or None for a new publication.

    Returns:
        The existing admitted collision inode, or None for a new publication.

    """
    try:
        _publish_no_replace(temporary, destination, platform=platform)
    except OSError as error:
        if type(error) is FileExistsError:
            return _admit_existing_immutable(destination, payload)
        _fail(
            _host_error_message(
                "immutable progress payload publication failed", error
            )
        )
    return None


def _cleanup_immutable_temporary(
    temporary: Path,
    destination: Path,
    *,
    durable: bool,
    identity: tuple[int, int] | None,
) -> None:
    primary_error = sys.exception()
    try:
        if not _owned_temporary_still_named(temporary, identity):
            return
        temporary.unlink(missing_ok=True)
    except _CALLBACK_ERRORS as error:
        if primary_error is not None:
            BaseException.add_note(
                primary_error,
                _host_error_message(
                    "immutable temporary cleanup also failed", error
                ),
            )
            return
        if durable:
            message = (
                "immutable progress payload committed durably but temporary "
                f"cleanup failed: {_host_error_detail(error)}"
            )
            raise ProgressSidecarCommittedError(message, destination) from error
        raise


def _confirm_immutable_postcleanup_identity(
    destination: Path, expected_identity: tuple[int, int], payload: bytes
) -> None:
    """Reject changed committed inode, links, or payload bytes.

    Raises:
        ProgressSidecarCommittedError: If the committed inode is no longer
            an isolated regular generation after staging cleanup.

    """
    try:
        observed = _admit_collided_immutable_inode(destination)
        if (observed.st_dev, observed.st_ino) != expected_identity:
            _fail("immutable progress payload inode changed after publication")
        _verify_written_temporary(destination, expected_identity, payload)
    except _CALLBACK_ERRORS as error:
        message = (
            "immutable progress payload committed durably but final "
            f"identity admission failed: {_host_error_detail(error)}"
        )
        raise ProgressSidecarCommittedError(message, destination) from error


def _admit_published_immutable_inode(
    destination: Path, expected_identity: tuple[int, int]
) -> None:
    try:
        published = _admit_native_stat(
            destination.stat(follow_symlinks=False),
            "immutable progress payload",
        )
        if (published.st_dev, published.st_ino) != expected_identity:
            _fail("immutable progress payload published inode changed")
    except _CALLBACK_ERRORS as error:
        message = (
            "immutable progress payload committed but published inode "
            f"cannot be identified: {_host_error_detail(error)}"
        )
        raise ProgressSidecarCommittedError(message, destination) from error


def _write_immutable(
    destination: Path,
    payload: bytes,
    *,
    platform: str = os.name,
) -> Path:
    _reject_path_redirect(destination.parent, "immutable progress payload")
    destination.parent.mkdir(parents=True, exist_ok=True)
    _reject_path_redirect(destination, "immutable progress payload")
    descriptor, temporary_name = tempfile.mkstemp(
        dir=destination.parent,
        prefix=_temporary_stage_prefix(destination),
        suffix=".tmp",
    )
    temporary, temporary_identity = _admit_created_temporary(
        destination, descriptor, temporary_name
    )
    durable = False
    try:
        _write_payload_descriptor(descriptor, payload)
        _reject_path_redirect(destination, "immutable progress payload")
        _verify_written_temporary(temporary, temporary_identity, payload)
        collision_identity = _publish_immutable_payload(
            temporary,
            destination,
            payload,
            platform=platform,
        )
        # The first post-link stat cannot establish which inode was actually
        # admitted. Bind it to either the fsynced staging inode or the
        # byte-checked collision inode, before permitting durability success.
        expected_identity = collision_identity or temporary_identity
        _admit_published_immutable_inode(destination, expected_identity)
        _confirm_publication_durability(
            destination,
            context="immutable progress payload",
            platform=platform,
        )
        durable = True
    finally:
        _cleanup_immutable_temporary(
            temporary,
            destination,
            durable=durable,
            identity=temporary_identity,
        )
    # POSIX no-replace publication creates two hard links to one inode.
    # The first parent sync makes the new generation durable, but unlinking
    # its staging name afterward is a separate directory mutation. Do not
    # report a completed generation while a crash can restore that alias.
    # Collision reuse does not link the existing generation to our stage.
    if collision_identity is None and platform != WINDOWS_PLATFORM:
        _confirm_directory_durability(
            destination,
            context="immutable progress payload stage cleanup",
            platform=platform,
        )
    _confirm_immutable_postcleanup_identity(
        destination, expected_identity, payload
    )
    return destination


def _checked_sha256(payload: bytes) -> bytes:
    """Corroborate a digest across separate native constructor routes.

    Returns:
        The corroborated digest bytes.

    """
    direct = sha256(payload).digest()
    independent = hashlib.new("sha256", payload).digest()
    if direct != independent:
        _fail("progress SHA-256 providers disagree")
    return independent


def _sha256_digest(payload: bytes) -> str:
    return "sha256:" + _checked_sha256(payload).hex()


@dataclass(frozen=True, slots=True)
class _PayloadReference:
    """Expected sidecar metadata for one immutable payload."""

    byte_count: int | None
    context: str
    path: str | None
    sha256: str | None


def _validate_payload_integrity(
    payload: bytes, reference: _PayloadReference
) -> None:
    # A declared partial length is cheap to verify. Reject it before hashing
    # potentially huge caller-owned bytes that cannot satisfy the sidecar.
    if (
        reference.byte_count is not None
        and len(payload) != reference.byte_count
    ):
        _fail(f"{reference.context} byte count does not match sidecar")
    if _sha256_digest(payload) != reference.sha256:
        _fail(f"{reference.context} bytes do not match sidecar hash")


def _validate_payload(
    payload: bytes | None,
    reference: _PayloadReference,
) -> bytes | None:
    present = payload is not None
    if present != (reference.path is not None and reference.sha256 is not None):
        _fail(f"{reference.context} bytes do not match sidecar presence")
    if payload is None:
        return None
    if type(payload) is not bytes:
        _fail(f"{reference.context} payload must use exact bytes")
    _validate_payload_integrity(payload, reference)
    return payload


def _admit_immutable_payload_path(path: Path, context: str) -> tuple[int, int]:
    """Require a singly linked regular generation inode at the given path.

    Returns:
        Device and inode identity for a safely named immutable member.

    """
    _reject_path_redirect(path, f"{context} payload")
    observed = _admit_native_stat(
        path.stat(follow_symlinks=False), f"{context} payload"
    )
    if not stat.S_ISREG(observed.st_mode):
        _fail(f"{context} payload must be a regular file")
    if observed.st_nlink != 1:
        _fail(f"{context} payload has an external hard link")
    return observed.st_dev, observed.st_ino


def _read_payload(
    path: Path, context: str, *, max_bytes: int | None = None
) -> bytes:
    try:
        before = _admit_immutable_payload_path(path, context)
        payload = _read_regular_bytes(
            path, f"{context} payload", max_bytes=max_bytes
        )
        after = _admit_immutable_payload_path(path, context)
        if after != before:
            _fail(f"{context} payload inode changed during file read")
    except ProgressSidecarError:
        raise
    except _CALLBACK_ERRORS as error:
        failure = _failure_with_source(
            f"{context} payload is unavailable: {_host_error_detail(error)}",
            error,
        )
        raise failure from error
    return payload


def _validate_referenced_generation(sidecar: ProgressSidecar) -> None:
    if sidecar.checkpoint_path is None:
        return
    checkpoint = _read_payload(Path(sidecar.checkpoint_path), "checkpoint")
    _ = _validate_payload(
        checkpoint,
        _PayloadReference(
            byte_count=None,
            context="checkpoint",
            path=sidecar.checkpoint_path,
            sha256=sidecar.checkpoint_sha256,
        ),
    )
    if sidecar.partial_path is None:
        return
    partial = _read_payload(
        Path(sidecar.partial_path),
        "partial",
        max_bytes=sidecar.partial_bytes,
    )
    _ = _validate_payload(
        partial,
        _PayloadReference(
            byte_count=sidecar.partial_bytes,
            context="partial",
            path=sidecar.partial_path,
            sha256=sidecar.partial_sha256,
        ),
    )


def _admit_sidecar_wire_size(sidecar: ProgressSidecar) -> bytes:
    """Bound canonical pointer bytes before durable publication begins.

    Returns:
        Exact canonical metadata bytes within the sidecar resource budget.

    """
    payload = encode(sidecar)
    if len(payload) > _MAX_SIDECAR_BYTES:
        _fail("progress sidecar exceeds maximum byte length")
    return payload


def write_atomic(sidecar: ProgressSidecar) -> Path:
    """Atomically replace one sidecar after transition and payload validation.

    Returns:
        Canonical progress path after flush and atomic replacement.

    Raises:
        ProgressSidecarCommittedError: If publication commits before a later
            durability or cleanup operation fails.
        ProgressSidecarError: If validation, staging, or publication fails.

    """
    validated = validate(sidecar)
    payload = _admit_sidecar_wire_size(validated)
    destination = Path(validated.progress_path)
    _reject_path_redirect(destination, "progress sidecar")
    with _writer_publication_lock(destination) as lock_stream:
        _reject_path_redirect(destination, "progress sidecar")
        _validate_existing_pointer(destination, validated)
        _validate_referenced_generation(validated)
        # Admission may involve expensive referenced-state reads. The lock
        # pathname must still identify the inode this process holds.
        _verify_acquired_writer_lock(
            _writer_lock_path(destination), lock_stream
        )
        try:
            return _write_atomic_bytes(
                destination, payload, held_lock=lock_stream
            )
        except ProgressSidecarCommittedError:
            raise
        except ProgressSidecarError:
            # The staged verifier already attached the original I/O cause and
            # any secondary reader-close notes. Do not rewrap this typed error.
            raise
        except _CALLBACK_ERRORS as error:
            _fail(
                _host_error_message(
                    "progress sidecar publication failed", error
                )
            )


def _validate_existing_pointer(
    destination: Path, sidecar: ProgressSidecar
) -> None:
    try:
        _ = destination.stat(follow_symlinks=False)
    except ProgressSidecarError:
        raise
    except _CALLBACK_ERRORS as error:
        if type(error) is FileNotFoundError:
            return
        failure = _failure_with_source(
            f"progress pointer preflight failed: {_host_error_detail(error)}",
            error,
        )
        raise failure from error
    _ = validate_transition(read(destination), sidecar)


def _preflight_generation_destination(sidecar: ProgressSidecar) -> None:
    destination = Path(sidecar.progress_path)
    _reject_path_redirect(destination, "progress sidecar")
    _validate_existing_pointer(destination, sidecar)


def _validated_generation_payloads(
    sidecar: ProgressSidecar,
    checkpoint: bytes,
    partial: bytes | None,
) -> tuple[bytes, bytes | None]:
    checkpoint_payload = _validate_payload(
        checkpoint,
        _PayloadReference(
            byte_count=None,
            context="checkpoint",
            path=sidecar.checkpoint_path,
            sha256=sidecar.checkpoint_sha256,
        ),
    )
    partial_payload = _validate_payload(
        partial,
        _PayloadReference(
            byte_count=sidecar.partial_bytes,
            context="partial",
            path=sidecar.partial_path,
            sha256=sidecar.partial_sha256,
        ),
    )
    if checkpoint_payload is None or sidecar.checkpoint_path is None:
        _fail("checkpoint generation requires checkpoint bytes")
    return checkpoint_payload, partial_payload


def _raise_generation_publication_failure(
    error: Exception,
    *,
    checkpoint_path: Path,
    checkpoint_committed: bool,
) -> Never:
    if isinstance(error, ProgressSidecarCommittedError):
        raise error
    if checkpoint_committed:
        message = (
            "checkpoint progress payload committed durably but later "
            f"generation member publication failed: {_host_error_detail(error)}"
        )
        raise ProgressSidecarCommittedError(message, checkpoint_path) from error
    if isinstance(error, ProgressSidecarError):
        raise error
    _fail(
        _host_error_message(
            "immutable progress payload publication failed", error
        )
    )


def _publish_generation_payloads(
    sidecar: ProgressSidecar,
    checkpoint: bytes,
    partial: bytes | None,
) -> None:
    checkpoint_path_value = sidecar.checkpoint_path
    if checkpoint_path_value is None:
        _fail("checkpoint generation requires checkpoint path")
    checkpoint_path = Path(checkpoint_path_value)
    checkpoint_committed = False
    try:
        _ = _write_immutable(checkpoint_path, checkpoint)
        checkpoint_committed = True
        if partial is not None and sidecar.partial_path is not None:
            _ = _write_immutable(Path(sidecar.partial_path), partial)
    except _CALLBACK_ERRORS as error:
        _raise_generation_publication_failure(
            error,
            checkpoint_path=checkpoint_path,
            checkpoint_committed=checkpoint_committed,
        )


def write_checkpoint_generation(
    sidecar: ProgressSidecar,
    checkpoint: bytes,
    partial: bytes | None = None,
) -> Path:
    """Publish immutable generation payloads and then the sidecar pointer.

    Returns:
        Canonical progress path after all durable writes complete.

    Raises:
        ProgressSidecarCommittedError: If an immutable generation member or
            sidecar pointer commits before a later operation fails.

    """
    validated = validate(sidecar)
    _ = _admit_sidecar_wire_size(validated)
    _preflight_generation_destination(validated)
    checkpoint_payload, partial_payload = _validated_generation_payloads(
        validated,
        checkpoint,
        partial,
    )
    _publish_generation_payloads(validated, checkpoint_payload, partial_payload)
    last_member_value = (
        validated.partial_path
        if partial_payload is not None
        else validated.checkpoint_path
    )
    if last_member_value is None:
        _fail("checkpoint generation requires a committed generation path")
    last_member_path = Path(last_member_value)
    try:
        return write_atomic(validated)
    except ProgressSidecarCommittedError:
        raise
    except _CALLBACK_ERRORS as error:
        message = (
            "generation payload committed durably but progress sidecar "
            f"publication failed: {_host_error_detail(error)}"
        )
        raise ProgressSidecarCommittedError(
            message,
            last_member_path,
        ) from error


def read_checkpoint_generation(
    sidecar: ProgressSidecar,
) -> tuple[bytes, bytes | None]:
    """Read and verify one sidecar-referenced immutable generation.

    Returns:
        Checkpoint bytes and optional partial-output bytes.

    """
    validated = validate(sidecar)
    if validated.checkpoint_path is None:
        _fail("sidecar does not name a checkpoint generation")
    checkpoint = _read_payload(
        Path(validated.checkpoint_path),
        "checkpoint",
    )
    _ = _validate_payload(
        checkpoint,
        _PayloadReference(
            byte_count=None,
            context="checkpoint",
            path=validated.checkpoint_path,
            sha256=validated.checkpoint_sha256,
        ),
    )
    partial = None
    if validated.partial_path is not None:
        partial = _read_payload(
            Path(validated.partial_path),
            "partial",
            max_bytes=validated.partial_bytes,
        )
        _ = _validate_payload(
            partial,
            _PayloadReference(
                byte_count=validated.partial_bytes,
                context="partial",
                path=validated.partial_path,
                sha256=validated.partial_sha256,
            ),
        )
    return checkpoint, partial


def read_portable_checkpoint_generation(
    sidecar: ProgressSidecar,
    state_codec: str,
) -> tuple[bytes, bytes | None]:
    """Read one durable generation and decode its portable checkpoint state.

    Returns:
        Opaque state payload plus the optional verified partial-output bytes.

    """
    checkpoint, partial = read_checkpoint_generation(sidecar)
    payload = decode_portable_checkpoint(sidecar, state_codec, checkpoint)
    return payload, partial


def read_portable_checkpoint_metadata(
    sidecar: ProgressSidecar,
) -> PortableCheckpointMetadata:
    """Read and verify operator-visible metadata for one durable checkpoint.

    Returns:
        Codec, payload digest, and durable position after complete envelope
        validation without emitting or interpreting the opaque state payload.

    """
    checkpoint, _ = read_checkpoint_generation(sidecar)
    envelope, _ = _validated_portable_checkpoint(
        sidecar,
        checkpoint,
        state_codec=None,
    )
    return PortableCheckpointMetadata(
        checkpoint_sequence=envelope.checkpoint_sequence,
        payload_sha256=envelope.payload_sha256,
        stage=envelope.stage,
        state_codec=envelope.state_codec,
        units_completed=envelope.units_completed,
    )


def render_checkpoint_metadata(metadata: PortableCheckpointMetadata) -> str:
    """Render one stable operator-facing portable checkpoint identity.

    Returns:
        One newline-terminated key/value record with no opaque payload bytes.

    """
    if type(metadata) is not PortableCheckpointMetadata:
        _fail("checkpoint metadata must use exact immutable type")
    _ = _validate_checkpoint_position(
        PortableCheckpointPosition(
            checkpoint_sequence=metadata.checkpoint_sequence,
            stage=metadata.stage,
            units_completed=metadata.units_completed,
        ),
    )
    _identifier(metadata.state_codec, "checkpoint state codec")
    _digest(metadata.payload_sha256, "checkpoint payload digest")
    fields = (
        f"checkpoint_sequence={metadata.checkpoint_sequence}",
        f"stage={metadata.stage}",
        f"units_completed={metadata.units_completed}",
        f"state_codec={metadata.state_codec}",
        f"payload_sha256={metadata.payload_sha256}",
    )
    return " ".join(fields) + "\n"


def _source_bound_summary_path_bytes(path: str) -> bytes:
    """Require an unchanged native filesystem-byte spelling for display.

    Returns:
        The source-bound native filesystem encoding.

    """
    original = _NATIVE_FSENCODE(path)
    observed = os.fsencode(path)
    if (
        type(original) is not bytes
        or type(observed) is not bytes
        or original != observed
    ):
        _fail("progress summary filesystem encoder differs from source")
    return original


def _summary_path(path: str | None) -> str:
    """Percent-encode original filesystem bytes for a single-line record.

    Returns:
        Lossless path field without raw whitespace or control characters.

    Raises:
        ProgressSidecarError: If a provider changes the displayed pathname.

    """
    if path is None:
        return "none"
    try:
        original = _source_bound_summary_path_bytes(path)
        # Bind the source spelling before calling the replaceable display
        # encoder, which must not rewrite an operator-visible pathname.
        source = _NATIVE_PERCENT_ENCODER(original, safe="/")
        observed = quote_from_bytes(original, safe="/")
    except ProgressSidecarError:
        raise
    except _CALLBACK_ERRORS as error:
        detail = _host_error_detail(error)
        failure = _failure_with_source(
            f"progress summary path encoder failed: {detail}", error
        )
        raise failure from error
    if (
        type(source) is not str
        or type(observed) is not str
        or source != observed
    ):
        _fail("progress summary path encoder differs from source")
    return source


def render_summary(sidecar: ProgressSidecar) -> str:
    """Render one exact operator-facing progress and timing summary.

    Returns:
        One newline-terminated stable key/value record.

    """
    value = validate(sidecar)
    total = "unknown" if value.units_total is None else str(value.units_total)
    checkpoint = _summary_path(value.checkpoint_path)
    partial = _summary_path(value.partial_path)
    fields = (
        f"status={value.status.value}",
        f"stage={value.stage}",
        f"units={value.units_completed}/{total}",
        f"active_ns={value.active_elapsed_ns}",
        f"wall_ns={value.wall_elapsed_ns}",
        f"paused_ns={value.paused_elapsed_ns}",
        f"verification_ns={value.verification_elapsed_ns}",
        f"serialization_ns={value.serialization_elapsed_ns}",
        f"checkpoint_ns={value.checkpoint_elapsed_ns}",
        f"progress={_summary_path(value.progress_path)}",
        f"checkpoint={checkpoint}",
        f"partial={partial}",
    )
    return " ".join(fields) + "\n"


def _binary_stdout() -> _BinaryOutput:
    if not isinstance(sys.stdout, TextIOWrapper):
        _fail("binary stdout is unavailable")
    return cast("_BinaryOutput", cast("object", sys.stdout.buffer))


def _emit_binary_stdout(payload: bytes) -> None:
    stream = _binary_stdout()
    written = stream.write(payload)
    if type(written) is not int or written != len(payload):
        _fail("portable checkpoint extraction wrote incomplete stdout")
    if stream.flush() is not None:
        prefix = "portable checkpoint extraction stdout"
        _fail(f"{prefix} noncanonical flush completion")


def _write_binary_stdout(payload: bytes) -> None:
    try:
        _emit_binary_stdout(payload)
    except ProgressSidecarError:
        raise
    except _CALLBACK_ERRORS as error:
        failure = _failure_with_source(
            _host_error_message(
                "portable checkpoint extraction stdout failed", error
            ),
            error,
        )
        raise failure from error


def _write_operator_text(text: str) -> None:
    """Write operator metadata through the typed stdout failure boundary.

    Raises:
        ProgressSidecarError: If output write or flush fails.

    """
    try:
        written = sys.stdout.write(text)
        if type(written) is not int or written != len(text):
            _fail("progress operator stdout wrote incomplete text")
        if sys.stdout.flush() is not None:
            _fail("progress operator stdout noncanonical flush completion")
    except ProgressSidecarError:
        raise
    except _CALLBACK_ERRORS as error:
        failure = _failure_with_source(
            f"progress operator stdout failed: {_host_error_detail(error)}",
            error,
        )
        raise failure from error


def _write_error_diagnostic(message: str) -> None:
    """Preserve a known CLI failure even if stderr cannot accept text."""
    try:
        _ = sys.stderr.write(message)
        _ = sys.stderr.flush()
    except _OPERATOR_ERRORS:
        # The caller already rejected the operation. The status must remain
        # nonzero even when the diagnostic sink is unavailable.
        return


def _read_canonical_pointer(path: Path) -> ProgressSidecar:
    """Bind operator-visible inspection to the declared pointer location.

    Returns:
        Verified sidecar at its own canonical progress pathname.

    """
    sidecar = read(path)
    # A lexical absolute path collapses dot segments without following links.
    # Path.resolve() would follow the very redirects rejected by read().
    selected = Path(os.path.abspath(path))  # ruff: ignore[os-path-abspath]
    declared = Path(
        os.path.abspath(sidecar.progress_path)  # ruff: ignore[os-path-abspath]
    )
    if selected != declared:
        _fail("progress sidecar location does not match declared progress_path")
    return sidecar


def _portable_payload_from_path(path: Path, state_codec: str) -> bytes:
    sidecar = _read_canonical_pointer(path)
    payload, _ = read_portable_checkpoint_generation(sidecar, state_codec)
    return payload


def _checkpoint_info_path(path: Path) -> int:
    try:
        metadata = read_portable_checkpoint_metadata(
            _read_canonical_pointer(path)
        )
        _write_operator_text(render_checkpoint_metadata(metadata))
    except _OPERATOR_ERRORS as error:
        message = (
            "portable checkpoint inspection "
            f"failed: {_host_error_detail(error)}\n"
        )
        _write_error_diagnostic(message)
        return 1
    return 0


def _extract_checkpoint_path(path: Path, state_codec: str) -> int:
    try:
        payload = _portable_payload_from_path(path, state_codec)
        _write_binary_stdout(payload)
    except _OPERATOR_ERRORS as error:
        message = (
            "portable checkpoint extraction "
            f"failed: {_host_error_detail(error)}\n"
        )
        _write_error_diagnostic(message)
        return 1
    return 0


def _inspect_path(path: Path) -> int:
    try:
        sidecar = _read_canonical_pointer(path)
        _write_operator_text(render_summary(sidecar))
    except _OPERATOR_ERRORS as error:
        message = (
            f"progress sidecar inspection failed: {_host_error_detail(error)}\n"
        )
        _write_error_diagnostic(message)
        return 1
    return 0


def _follow_wait(wait: Callable[[float], None]) -> None:
    try:
        wait(_FOLLOW_INTERVAL_SECONDS)
    except ProgressSidecarError:
        raise
    except _CALLBACK_ERRORS as error:
        _fail(f"progress follow wait failed: {_host_error_detail(error)}")


def _next_observed_change(
    path: Path,
    current: ProgressSidecar,
    wait: Callable[[float], None],
) -> ProgressSidecar:
    while True:
        _follow_wait(wait)
        observed = _validate_observed_transition(
            current, _read_canonical_pointer(path)
        )
        if observed != current:
            return observed


def _follow_validated_path(
    path: Path,
    wait: Callable[[float], None],
) -> int:
    current = _read_canonical_pointer(path)
    while True:
        _write_operator_text(render_summary(current))
        if current.status.value in TERMINAL_STATUSES:
            return 0
        current = _next_observed_change(path, current, wait)


def _follow_path(
    path: Path,
    *,
    wait: Callable[[float], None] = sleep,
) -> int:
    try:
        return _follow_validated_path(path, wait)
    except _OPERATOR_ERRORS as error:
        message = (
            f"progress sidecar follow failed: {_host_error_detail(error)}\n"
        )
        _write_error_diagnostic(message)
        return 1


def _dispatch_inspection(arguments: list[str], usage: str) -> int:
    if (
        len(arguments) == _CHECKPOINT_INFO_ARGUMENT_COUNT
        and arguments[0] == _CHECKPOINT_INFO_FLAG
    ):
        status = _checkpoint_info_path(Path(arguments[1]))
    elif (
        len(arguments) == _FOLLOW_ARGUMENT_COUNT
        and arguments[0] == _FOLLOW_FLAG
    ):
        status = _follow_path(Path(arguments[1]))
    elif (
        len(arguments) == _EXTRACT_ARGUMENT_COUNT
        and arguments[0] == _EXTRACT_CHECKPOINT_FLAG
    ):
        status = _extract_checkpoint_path(Path(arguments[2]), arguments[1])
    elif len(arguments) == 1 and arguments[0] not in {
        _CHECKPOINT_INFO_FLAG,
        _EXTRACT_CHECKPOINT_FLAG,
        _FOLLOW_FLAG,
    }:
        status = _inspect_path(Path(arguments[0]))
    else:
        _write_error_diagnostic(usage)
        status = 2
    return status


def _print_operator_help(usage: str) -> int:
    try:
        _write_operator_text(usage)
    except _OPERATOR_ERRORS as error:
        _write_error_diagnostic(
            f"progress sidecar help failed: {_host_error_detail(error)}\n"
        )
        return 1
    return 0


def main(argv: list[str] | None = None) -> int:
    """Inspect a sidecar, checkpoint metadata, or verified state payload.

    Returns:
        Process-style status code: zero on valid output, nonzero otherwise.

    """
    usage = (
        "usage: progress_sidecar.py PROGRESS.json\n"
        "       progress_sidecar.py --checkpoint-info PROGRESS.json\n"
        "       progress_sidecar.py --extract-checkpoint "
        "STATE_CODEC PROGRESS.json\n"
        "       progress_sidecar.py --follow PROGRESS.json\n"
    )
    # Direct callers may supply arbitrary Python objects rather than native
    # process argv strings. Admit them before equality or pathlib dispatch.
    arguments = sys.argv[1:] if argv is None else argv
    if type(arguments) is not list or any(
        type(item) is not str for item in arguments
    ):
        _write_error_diagnostic(usage)
        return 2
    if arguments in (["-h"], ["--help"]):
        return _print_operator_help(usage)
    return _dispatch_inspection(arguments, usage)


if __name__ == "__main__":
    raise SystemExit(main())
