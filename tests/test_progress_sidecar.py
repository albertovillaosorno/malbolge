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
#   - Progress-sidecar schema, identity, transition, and persistence
#     regressions.
# - Must-Not:
#   - Claim compiler or accelerator checkpoint integration exists.
# - Allows:
#   - Inputs: temporary output paths and immutable sidecar fixtures.
#   - Outputs: exact acceptance/rejection, timing-summary, and persistence
#     assertions.
#   - Side effects: temporary generation writes and captured inspector I/O.
# - Split-When:
#   - Product checkpoint integration gains independent crash fixtures.
# - Merge-When:
#   - Another suite owns this exact sidecar reference boundary.
# - Summary:
#   - Adversarial tests for `malbolge-progress-v1`.
# - Description:
#   - Exercises canonical identity and fail-closed persistence invariants.
# - Usage:
#   - Runs with the repository Python validation suite.
# - Defaults:
#   - Invalid, stale, overwritten, or torn state is rejected before admission.
#

"""Progress-sidecar reference contract regressions."""

from __future__ import annotations

from dataclasses import asdict
from dataclasses import dataclass
from dataclasses import replace
import errno
from hashlib import sha256
from importlib import import_module
from io import StringIO
import json
import os
from pathlib import Path
import stat
import subprocess as sp
import sys
import tempfile
import time
from typing import Protocol
from typing import Self
from typing import TYPE_CHECKING
from typing import cast
from typing import final
from typing import override
from urllib.parse import quote_from_bytes
from urllib.parse import unquote_to_bytes

import pytest

from scripts import progress_sidecar as progress

if TYPE_CHECKING:
    from collections.abc import Callable
    from collections.abc import Iterator
    from contextlib import AbstractContextManager
    from typing import BinaryIO

SOURCE_HASH = "sha256:" + ("1" * 64)
TOOLCHAIN_HASH = "sha256:" + ("2" * 64)
PROFILE_HASH = "malbolge-profile-v1:sha256:" + ("3" * 64)
REPOSITORY_REVISION = "a" * 40
STARTED = "2026-08-06T14:00:00Z"
UPDATED = "2026-08-06T14:00:01Z"
COMPLETED = "2026-08-06T14:00:02Z"
ERROR = progress.ProgressSidecarError
SCHEMA_FIELD = '"schema":"malbolge-progress-v1"'
PROGRESS_NAME = "program.malbolge.progress.json"
SIDECAR_WIRE_LIMIT = 1_048_576
RAW_READ_CHUNK_BYTES = 65_536
POSIX_FILENAME_COMPONENT_MAX_BYTES = 255
COMPACT_STAGE_PREFIX_THRESHOLD_BYTES = 128
EXTERNALLY_LINKED_INODE_COUNT = 2
CHECKPOINT_NAME = "program.malbolge.checkpoint.00000000000000000001"
PARTIAL_NAME = "program.malbolge.partial.00000000000000000001"
OUTPUT_CHANGE = "output"
OPERATION_CHANGE = "operation"
SUMMARY_SAFE_SEPARATOR = "/"
SUMMARY_FIELDS = (
    "status=checkpointed",
    "stage=candidate-search",
    "units=14/unknown",
    "active_ns=700",
    "wall_ns=870",
    "paused_ns=100",
    "verification_ns=30",
    "serialization_ns=10",
    "checkpoint_ns=30",
)
CHECKPOINT_INSPECTION_FAILED_PREFIX = "portable checkpoint inspection failed:"
CHECKPOINT_EXTRACTION_FAILED_PREFIX = "portable checkpoint extraction failed:"
INSPECTION_FAILED_PREFIX = "progress sidecar inspection failed:"
USAGE_PREFIX = "usage: progress_sidecar.py"
USAGE_STATUS = 2
CHECKPOINT_INFO_HELP = "--checkpoint-info PROGRESS.json"
EXTRACT_HELP = "--extract-checkpoint STATE_CODEC PROGRESS.json"
FOLLOW_HELP = "--follow PROGRESS.json"
FOLLOW_BACKWARD_DIAGNOSTIC = "moved backward"
FOLLOW_FAILED_PREFIX = "progress sidecar follow failed:"
HELP_FAILED_PREFIX = "progress sidecar help failed:"
FOLLOW_INTERVAL_SECONDS = 1.0
WRONG_CODEC_DIAGNOSTIC = b"checkpoint state codec"
BINARY_STDOUT_DIAGNOSTIC = "binary stdout is unavailable"
POINTER_READER_MEMBER = "pointer"
CHECKPOINT_READER_MEMBER = "checkpoint"
WINDOWS_PAYLOAD = b"windows-payload"
POSIX_PAYLOAD = b"posix-payload"
EMPTY_PAYLOAD = b""
NONCANONICAL_WHITESPACE = "whitespace"
NONCANONICAL_NO_NEWLINE = "no-newline"
NONCANONICAL_ESCAPE = "escaped"
CRASH_EXIT = 73
MUTABLE_PARENT_MKDIR_CALLS = 2
DURABILITY_DIRECTORY_OPEN_COUNT = 2
DURABILITY_OPEN_SITE = "open"
DURABILITY_CLOSE_SITE = "close"
AFTER_CHECKPOINT = "after-checkpoint"
AFTER_CHECKPOINT_PUBLISH = "after-checkpoint-publish"
AFTER_CHECKPOINT_SYNC = "after-checkpoint-sync"
AFTER_CHECKPOINT_CLEANUP = "after-checkpoint-cleanup"
AFTER_PARTIAL_PUBLISH = "after-partial-publish"
AFTER_PARTIAL_SYNC = "after-partial-sync"
AFTER_PARTIAL_CLEANUP = "after-partial-cleanup"
AFTER_SIDECAR_REPLACE = "after-sidecar-replace"
AFTER_SIDECAR_SYNC = "after-sidecar-sync"
BEFORE_CHECKPOINT_FILE_SYNC = "before-checkpoint-file-sync"
BEFORE_CHECKPOINT_PUBLISH = "before-checkpoint-publish"
BEFORE_PARTIAL_FILE_SYNC = "before-partial-file-sync"
BEFORE_PARTIAL_PUBLISH = "before-partial-publish"
BEFORE_SIDECAR_FILE_SYNC = "before-sidecar-file-sync"
BEFORE_SIDECAR_REPLACE = "before-sidecar-replace"
BEFORE_SIDECAR = "before-sidecar"
CRASH_BOUNDARIES = (
    BEFORE_CHECKPOINT_FILE_SYNC,
    BEFORE_CHECKPOINT_PUBLISH,
    AFTER_CHECKPOINT_PUBLISH,
    AFTER_CHECKPOINT_SYNC,
    AFTER_CHECKPOINT_CLEANUP,
    AFTER_CHECKPOINT,
    BEFORE_PARTIAL_FILE_SYNC,
    BEFORE_PARTIAL_PUBLISH,
    AFTER_PARTIAL_PUBLISH,
    AFTER_PARTIAL_SYNC,
    AFTER_PARTIAL_CLEANUP,
    BEFORE_SIDECAR_FILE_SYNC,
    BEFORE_SIDECAR_REPLACE,
    AFTER_SIDECAR_REPLACE,
    AFTER_SIDECAR_SYNC,
    BEFORE_SIDECAR,
)
CHECKPOINT_BEFORE_CRASH = b"checkpoint-before-crash"
PARTIAL_BEFORE_CRASH = b"partial-before-crash"
CHECKPOINT_AFTER_CRASH = b"checkpoint-after-crash"
PARTIAL_AFTER_CRASH = b"partial-after-crash"
PORTABLE_CRASH_CODEC = "search.evaluated-prefix-v1"
TYPED_IR_CRASH_CODEC = "malbolge-typed-ir-v1"
TYPED_IR_GOLDEN_PREFIX = "malbolge-typed-ir-v1:"
TYPED_IR_GOLDEN_DIRECTORY = (
    Path(__file__).parent / "compiler" / "typed-ir" / "golden"
)
PORTABLE_STATE_BEFORE_CRASH = b"portable-state-before-crash"
PORTABLE_STATE_AFTER_CRASH = b"portable-state-after-crash"
type PortableCrashState = tuple[str, bytes]
LOCK_ACQUIRED = "acquired"
LOCK_CRASH_EXIT = 74
WRITER_LOCK_SCRIPT = """
from pathlib import Path
import os
import sys
import time
from scripts import progress_sidecar as progress

destination = Path(sys.argv[1])
role = sys.argv[2]
held = Path(sys.argv[3])
attempted = Path(sys.argv[4])
release = Path(sys.argv[5])
acquired = Path(sys.argv[6])
writer_lock = vars(progress)["_writer_lock"]
if role == "holder":
    with writer_lock(destination):
        held.write_text("held", encoding="utf-8")
        deadline = time.monotonic() + 20.0
        while not release.exists():
            if time.monotonic() >= deadline:
                raise SystemExit(91)
            time.sleep(0.01)
elif role == "crasher":
    with writer_lock(destination):
        held.write_text("held", encoding="utf-8")
        os._exit(74)
elif role == "contender":
    attempted.write_text("attempted", encoding="utf-8")
    with writer_lock(destination):
        acquired.write_text("acquired", encoding="utf-8")
else:
    raise SystemExit(92)
""".strip()

STALE_WRITER_EXIT = 75
MOVED_BACKWARD = b"moved backward"
STALE_WRITER_SCRIPT = """
from pathlib import Path
import sys
from scripts import progress_sidecar as progress

candidate = progress.read(Path(sys.argv[1]))
attempted = Path(sys.argv[2])
attempted.write_text("attempted", encoding="utf-8")
try:
    progress.write_atomic(candidate)
except progress.ProgressSidecarError as error:
    sys.stderr.write(str(error))
    raise SystemExit(75) from error
raise SystemExit(0)
""".strip()

CRASH_SCRIPT = """
from pathlib import Path
import os
import stat
import sys
from scripts import progress_sidecar as progress

sidecar = progress.read(Path(sys.argv[1]))
checkpoint = Path(sys.argv[2]).read_bytes()
partial = Path(sys.argv[3]).read_bytes()
exit_code = int(sys.argv[4])
boundary = sys.argv[5]
original_write_immutable = progress._write_immutable
original_publish_immutable_payload = progress._publish_immutable_payload
original_confirm_durability = progress._confirm_publication_durability
original_cleanup_immutable = progress._cleanup_immutable_temporary
original_fsync = os.fsync
original_replace = progress._replace_mutable_pointer
publication_count = 0
regular_sync_count = 0

def fsync_then_maybe_crash(descriptor):
    global regular_sync_count
    mode = os.fstat(descriptor).st_mode
    if not stat.S_ISREG(mode):
        return original_fsync(descriptor)
    regular_sync_count += 1
    if boundary == "before-checkpoint-file-sync" and regular_sync_count == 1:
        os._exit(exit_code)
    if boundary == "before-partial-file-sync" and regular_sync_count == 2:
        os._exit(exit_code)
    if boundary == "before-sidecar-file-sync" and regular_sync_count == 3:
        os._exit(exit_code)
    return original_fsync(descriptor)

def publish_then_maybe_crash(temporary, destination, payload, *, platform):
    global publication_count
    publication_number = publication_count + 1
    if boundary == "before-checkpoint-publish" and publication_number == 1:
        os._exit(exit_code)
    if boundary == "before-partial-publish" and publication_number == 2:
        os._exit(exit_code)
    result = original_publish_immutable_payload(
        temporary,
        destination,
        payload,
        platform=platform,
    )
    publication_count = publication_number
    if boundary == "after-checkpoint-publish" and publication_count == 1:
        os._exit(exit_code)
    if boundary == "after-partial-publish" and publication_count == 2:
        os._exit(exit_code)
    return result

def write_then_maybe_crash(destination, payload):
    result = original_write_immutable(destination, payload)
    if boundary == "after-checkpoint" and publication_count == 1:
        os._exit(exit_code)
    return result

def confirm_then_maybe_crash(published_path, *, context, platform=os.name):
    result = original_confirm_durability(
        published_path,
        context=context,
        platform=platform,
    )
    if context == "immutable progress payload":
        if boundary == "after-checkpoint-sync" and publication_count == 1:
            os._exit(exit_code)
        if boundary == "after-partial-sync" and publication_count == 2:
            os._exit(exit_code)
    if context == "progress sidecar" and boundary == "after-sidecar-sync":
        os._exit(exit_code)
    return result

def cleanup_then_maybe_crash(temporary, destination, *, durable, identity):
    result = original_cleanup_immutable(
        temporary, destination, durable=durable, identity=identity
    )
    if (
        durable and boundary == "after-checkpoint-cleanup"
        and publication_count == 1
    ):
        os._exit(exit_code)
    if (
        durable and boundary == "after-partial-cleanup"
        and publication_count == 2
    ):
        os._exit(exit_code)
    return result

def crash_before_sidecar(_sidecar):
    os._exit(exit_code)

def replace_then_maybe_crash(source, destination, identity, *, payload_size):
    if boundary == "before-sidecar-replace":
        os._exit(exit_code)
    result = original_replace(
        source, destination, identity, payload_size=payload_size
    )
    if boundary == "after-sidecar-replace":
        os._exit(exit_code)
    return result

progress._publish_immutable_payload = publish_then_maybe_crash
progress._confirm_publication_durability = confirm_then_maybe_crash
progress._cleanup_immutable_temporary = cleanup_then_maybe_crash
progress._write_immutable = write_then_maybe_crash
os.fsync = fsync_then_maybe_crash
if boundary == "before-sidecar":
    progress.write_atomic = crash_before_sidecar
elif boundary in {"before-sidecar-replace", "after-sidecar-replace"}:
    progress._replace_mutable_pointer = replace_then_maybe_crash
progress.write_checkpoint_generation(sidecar, checkpoint, partial)
raise AssertionError("configured crash boundary was not reached")
""".strip()


def _digest(payload: bytes) -> str:
    return "sha256:" + sha256(payload).hexdigest()


class WriterLock(Protocol):
    """Typed view of the internal cross-process writer lock."""

    def __call__(self, destination: Path) -> AbstractContextManager[None]:
        """Acquire one destination-scoped writer lock."""
        ...


class AtomicByteWriter(Protocol):
    """Typed view of the internal atomic mutable-byte publisher."""

    def __call__(self, destination: Path, payload: bytes) -> Path:
        """Replace one mutable byte record atomically."""
        ...


class ImmutableWriter(Protocol):
    """Typed view of the internal immutable publication primitive."""

    def __call__(
        self,
        destination: Path,
        payload: bytes,
        *,
        platform: str,
    ) -> Path:
        """Publish one immutable payload without replacement."""
        ...


class PayloadDescriptorWriter(Protocol):
    """Typed view of the shared temporary-payload descriptor writer."""

    def __call__(self, descriptor: int, payload: bytes) -> None:
        """Write one payload and own the supplied descriptor lifecycle."""
        ...


@dataclass(frozen=True, slots=True)
class CrashFixture:
    """Two committed generations plus child-process input artifacts."""

    checkpoint_input: Path
    checkpoint_one: bytes
    checkpoint_two: bytes
    destination: Path
    first: progress.ProgressSidecar
    partial_input: Path
    partial_one: bytes
    partial_two: bytes
    second: progress.ProgressSidecar
    sidecar_input: Path


@dataclass(slots=True)
class FailingPayloadStream:
    """Temporary payload stream with deterministic write and close failures."""

    write_failure: str
    close_failure: str

    def write(self, payload: bytes) -> int:
        """Raise the configured primary write failure.

        Raises:
            OSError: Always, from the configured write failure.

        """
        del payload
        raise OSError(self.write_failure)

    def close(self) -> None:
        """Raise the configured secondary close failure.

        Raises:
            OSError: Always, from the configured close failure.

        """
        raise OSError(self.close_failure)


@dataclass(slots=True)
class BooleanWriteStream:
    """Return deceptive boolean counts for one real temporary descriptor."""

    descriptor: int
    accepted: bool

    def write(self, payload: bytes) -> int:
        """Return a boolean count without writing bytes.

        Returns:
            Invalid boolean byte count for fail-closed regression tests.

        """
        del payload
        return cast("int", self.accepted)

    def flush(self) -> None:
        """Allow a bogus successful count to pass into the sync phase."""

    def fileno(self) -> int:
        """Return the owned operating-system descriptor.

        Returns:
            Raw descriptor for the temporary generation member.

        """
        return self.descriptor

    def close(self) -> None:
        """Release the owned raw descriptor."""
        os.close(self.descriptor)


@dataclass(slots=True)
class FailingReadStream:
    """Admitted descriptor with injectable read and close failures."""

    descriptor: int
    payload: bytes
    close_failure: str
    read_failure: str | None = None

    def read(self, size: int = -1) -> bytes:
        """Return bytes or raise the injected primary read error.

        Returns:
            Exact configured bytes for a successful read.

        Raises:
            OSError: If the injected read failure is configured.

        """
        if self.read_failure is not None:
            raise OSError(self.read_failure)
        return self.payload if size < 0 else self.payload[:size]

    def close(self) -> None:
        """Close the owned descriptor before reporting an injected failure.

        Raises:
            OSError: Always, after closing the raw descriptor.

        """
        os.close(self.descriptor)
        raise OSError(self.close_failure)


@dataclass(slots=True)
class SwappingReadStream:
    """Read an admitted stream and replace its pathname before returning."""

    descriptor: int
    destination: Path
    replacement: Path
    swapped: bool = False

    def read(self, size: int = -1) -> bytes:
        """Replace the path after reading the original regular descriptor.

        Returns:
            Exact bytes of the original file, before its pathname replacement.

        """
        available = os.fstat(self.descriptor).st_size
        payload = os.read(
            self.descriptor, available if size < 0 else min(available, size)
        )
        if not self.swapped:
            _ = self.replacement.replace(self.destination)
            self.swapped = True
        return payload

    def close(self) -> None:
        """Close the underlying admitted operating-system descriptor."""
        os.close(self.descriptor)


@dataclass(slots=True)
class StagedCloseByteMutator:
    """Rewrite a staged file when the validating reader descriptor closes."""

    destination: Path
    original_close: Callable[[int], None]
    staged_descriptors: set[int]
    rewrites: int = 0

    def __call__(self, descriptor: int) -> None:
        """Corrupt bytes during reader close without changing size or mtime."""
        self.original_close(descriptor)
        if descriptor not in self.staged_descriptors:
            return
        self.staged_descriptors.remove(descriptor)
        stages = tuple(
            self.destination.parent.glob(f".{self.destination.name}.*.tmp")
        )
        assert len(stages) == 1
        stage = stages[0]
        before = stage.stat()
        content = stage.read_bytes()
        _ = stage.write_bytes(b"X" + content[1:])
        os.utime(stage, ns=(before.st_atime_ns, before.st_mtime_ns))
        after = stage.stat()
        assert after.st_ino == before.st_ino
        assert after.st_size == before.st_size
        assert after.st_mtime_ns == before.st_mtime_ns
        self.rewrites += 1


@dataclass(slots=True)
class CloseChangingReadStream:
    """Read the original inode, then change its pathname when closing."""

    descriptor: int
    destination: Path
    replacement: Path
    replace_path: bool

    def read(self, size: int = -1) -> bytes:
        """Return the bytes seen by the pinned reader descriptor.

        Returns:
            Exact raw bytes from the original inode.

        """
        return os.read(self.descriptor, size)

    def close(self) -> None:
        """Close first, then replace or unlink the formerly admitted path."""
        os.close(self.descriptor)
        if self.replace_path:
            _ = self.replacement.replace(self.destination)
        else:
            self.destination.unlink()


@dataclass(slots=True)
class ShortChunkReadStream:
    """Read an actual regular descriptor in small chunks or inject early EOF."""

    descriptor: int
    chunk_size: int
    early_eof: bool
    calls: int = 0

    def read(self, size: int = -1) -> bytes:
        """Return a bounded chunk or simulate a premature EOF.

        Returns:
            Next raw regular-file bytes, possibly empty on injected EOF.

        """
        self.calls += 1
        if self.early_eof and self.calls > 1:
            return b""
        return os.read(self.descriptor, min(self.chunk_size, size))

    def close(self) -> None:
        """Close the exact descriptor transferred to the stream."""
        os.close(self.descriptor)


@dataclass(slots=True)
class RecordingReadStream:
    """Observe each raw read size without allocating a sparse file's span."""

    descriptor: int
    requests: list[int]
    stop_before_read: bool = False

    def read(self, size: int = -1) -> bytes:
        """Read actual bounded bytes, or stop before an unsafe allocation.

        Returns:
            The requested regular-file chunk or a simulated early EOF.

        """
        self.requests.append(size)
        if self.stop_before_read:
            return b""
        return os.read(self.descriptor, size)

    def close(self) -> None:
        """Close the exact acquired descriptor once."""
        os.close(self.descriptor)


@dataclass(slots=True)
class MalformedRawReadStream:
    """Return an untrusted read result while owning a real open descriptor."""

    descriptor: int
    invalid_chunk: str

    def read(self, size: int = -1) -> bytes:
        """Inject a non-byte or overlong result.

        Returns:
            Inadmissible stream result for boundary testing.

        """
        available = os.fstat(self.descriptor).st_size
        source = os.read(
            self.descriptor, available if size < 0 else min(size, available)
        )
        malformed: dict[str, object] = {
            "foreign-text": "not bytes",
            "bytearray": bytearray(source),
            "integer": 7,
            "none": None,
            "overlong": source + b"unexpected extra byte",
        }
        return cast("bytes", malformed[self.invalid_chunk])

    def close(self) -> None:
        """Close the exact descriptor owned by this fake raw stream."""
        os.close(self.descriptor)


@dataclass(slots=True)
class MutatingReadStream:
    """Rewrite an admitted regular inode before a read returns its bytes."""

    descriptor: int
    destination: Path

    def read(self, size: int = -1) -> bytes:
        """Return original bytes after an in-place same-inode rewrite.

        Returns:
            Bytes read before the in-place rewrite was completed.

        """
        available = os.fstat(self.descriptor).st_size
        payload = os.read(
            self.descriptor, available if size < 0 else min(available, size)
        )
        with self.destination.open("r+b") as writer:
            _ = writer.write(b"x" * len(payload))
        observed = self.destination.stat()
        os.utime(
            self.destination,
            ns=(observed.st_atime_ns, observed.st_mtime_ns + 1_000_000_000),
        )
        return payload

    def close(self) -> None:
        """Release the exact admitted descriptor."""
        os.close(self.descriptor)


@dataclass(slots=True)
class ShortPayloadStream:
    """Real temporary descriptor that reports a truncated payload write."""

    descriptor: int

    def write(self, payload: bytes) -> int:
        """Write one byte less than requested to simulate a short write.

        Returns:
            The number of bytes written.

        """
        return os.write(self.descriptor, payload[:-1])

    def flush(self) -> None:
        """Complete an unbuffered flush."""

    def fileno(self) -> int:
        """Return the real temporary-file descriptor.

        Returns:
            The owned descriptor.

        """
        return self.descriptor

    def close(self) -> None:
        """Release the temporary descriptor."""
        os.close(self.descriptor)


@dataclass(slots=True)
class SequenceClock:
    """Deterministic monotonic-clock fixture."""

    values: list[int]

    def __call__(self) -> int:
        """Return the next deterministic clock sample.

        Returns:
            Next monotonic nanosecond fixture value.

        """
        assert self.values
        return self.values.pop(0)


@dataclass(slots=True)
class FlushFailure:
    """Inject one filesystem sync failure on an exact callback invocation."""

    fail_on: int
    message: str
    calls: int = 0

    def __call__(
        self,
        _path: Path,
        *,
        platform: str = os.name,
    ) -> None:
        """Fail on the configured invocation and otherwise accept the flush.

        Raises:
            OSError: When this is the configured failing invocation.

        """
        del _path, platform
        self.calls += 1
        if self.calls == self.fail_on:
            raise OSError(self.message)


def _sidecar(
    tmp_path: Path,
    *,
    status: progress.ProgressStatus = progress.ProgressStatus.RUNNING,
) -> progress.ProgressSidecar:
    output = tmp_path / "program.malbolge"
    identity = progress.ResumeIdentity(
        algorithm_id="search.enumerative",
        algorithm_version="1",
        repository_revision=REPOSITORY_REVISION,
        schema=progress.SCHEMA_ID,
        seed=7,
        source_sha256=SOURCE_HASH,
        target_profile_fingerprint=PROFILE_HASH,
        target_profile_id="malbolge-2026",
        toolchain_fingerprint=TOOLCHAIN_HASH,
    )
    terminal = status in {
        progress.ProgressStatus.CANCELLED,
        progress.ProgressStatus.COMPLETED,
        progress.ProgressStatus.FAILED,
    }
    failed = status in {
        progress.ProgressStatus.CANCELLED,
        progress.ProgressStatus.FAILED,
    }
    return progress.ProgressSidecar(
        active_elapsed_ns=600,
        algorithm_id="search.enumerative",
        algorithm_version="1",
        backend="cpu",
        checkpoint_elapsed_ns=20,
        checkpoint_path=None,
        checkpoint_sequence=0,
        checkpoint_sha256=None,
        compatibility_fingerprint=(
            progress.resume_compatibility_fingerprint(identity)
        ),
        completed_at=COMPLETED if terminal else None,
        device=None,
        diagnostic_code="MALBOLGE-JOB-001" if failed else None,
        diagnostic_message="cancelled" if failed else None,
        operation_id="compile-0001",
        output_path=str(output),
        partial_bytes=None,
        partial_path=None,
        partial_sha256=None,
        paused_elapsed_ns=100,
        progress_path=str(progress.progress_path(output)),
        repository_revision=REPOSITORY_REVISION,
        schema=progress.SCHEMA_ID,
        seed=7,
        serialization_elapsed_ns=10,
        source_path="input.c",
        source_sha256=SOURCE_HASH,
        stage="candidate-search",
        started_at=STARTED,
        status=status,
        target_profile_fingerprint=PROFILE_HASH,
        target_profile_id="malbolge-2026",
        toolchain_fingerprint=TOOLCHAIN_HASH,
        units_completed=13,
        units_total=None,
        updated_at=UPDATED,
        verification_elapsed_ns=30,
        wall_elapsed_ns=760,
    )


def _checkpointed(
    sidecar: progress.ProgressSidecar,
    *,
    sequence: int = 1,
    checkpoint: bytes = b"checkpoint-state-v1",
    partial: bytes | None = b"partial-malbolge-v1",
) -> progress.ProgressSidecar:
    return replace(
        sidecar,
        active_elapsed_ns=sidecar.active_elapsed_ns + 100,
        checkpoint_elapsed_ns=sidecar.checkpoint_elapsed_ns + 10,
        checkpoint_path=str(
            progress.checkpoint_path(sidecar.output_path, sequence)
        ),
        checkpoint_sequence=sequence,
        checkpoint_sha256=_digest(checkpoint),
        partial_bytes=len(partial) if partial is not None else None,
        partial_path=(
            str(progress.partial_path(sidecar.output_path, sequence))
            if partial is not None
            else None
        ),
        partial_sha256=_digest(partial) if partial is not None else None,
        status=progress.ProgressStatus.CHECKPOINTED,
        units_completed=sidecar.units_completed + 1,
        updated_at="2026-08-06T14:00:02Z",
        wall_elapsed_ns=sidecar.wall_elapsed_ns + 110,
    )


def _resume_identity() -> progress.ResumeIdentity:
    return progress.ResumeIdentity(
        algorithm_id="search.enumerative",
        algorithm_version="1",
        repository_revision=REPOSITORY_REVISION,
        schema=progress.SCHEMA_ID,
        seed=7,
        source_sha256=SOURCE_HASH,
        target_profile_fingerprint=PROFILE_HASH,
        target_profile_id="malbolge-2026",
        toolchain_fingerprint=TOOLCHAIN_HASH,
    )


def _checkpoint_position(
    sidecar: progress.ProgressSidecar,
) -> progress.PortableCheckpointPosition:
    return progress.PortableCheckpointPosition(
        checkpoint_sequence=sidecar.checkpoint_sequence,
        stage=sidecar.stage,
        units_completed=sidecar.units_completed,
    )


def _with_checkpoint_bytes(
    sidecar: progress.ProgressSidecar,
    checkpoint: bytes,
) -> progress.ProgressSidecar:
    return replace(sidecar, checkpoint_sha256=_digest(checkpoint))


def _portable_state(
    sidecar: progress.ProgressSidecar,
    codec: str,
) -> bytes:
    state, partial = progress.read_portable_checkpoint_generation(
        sidecar,
        codec,
    )
    assert partial is None
    return state


def test_portable_checkpoint_is_backend_neutral_and_durable(
    tmp_path: Path,
) -> None:
    """CPU/CUDA routes share one canonical opaque checkpoint envelope."""
    checkpointed = _checkpointed(_sidecar(tmp_path), partial=None)
    cuda = replace(checkpointed, backend="cuda", device="cuda-device-0")
    state = b"typed-ir-state-v1\x00\xff"
    codec = "compiler.typed-ir-state-v1"
    encoded = progress.encode_portable_checkpoint(
        _resume_identity(),
        _checkpoint_position(checkpointed),
        codec,
        payload=state,
    )
    assert (
        progress.encode_portable_checkpoint(
            _resume_identity(),
            _checkpoint_position(cuda),
            codec,
            payload=state,
        )
        == encoded
    )
    durable = _with_checkpoint_bytes(checkpointed, encoded)
    durable_cuda = _with_checkpoint_bytes(cuda, encoded)
    assert progress.decode_portable_checkpoint(durable, codec, encoded) == state
    assert (
        progress.decode_portable_checkpoint(durable_cuda, codec, encoded)
        == state
    )

    destination = progress.write_checkpoint_generation(durable, encoded, None)
    restored, partial = progress.read_checkpoint_generation(
        progress.read(destination)
    )

    assert partial is None
    assert restored == encoded
    assert (
        progress.decode_portable_checkpoint(durable, codec, restored) == state
    )


def test_typed_ir_checkpoint_is_cpu_cuda_identity_neutral(
    tmp_path: Path,
) -> None:
    """Canonical typed-IR state is identical across CPU/CUDA sidecar routes."""
    cpu = _checkpointed(_sidecar(tmp_path), partial=None)
    cuda = replace(cpu, backend="cuda", device="cuda-device-0")
    state = _typed_ir_golden_state("select.hex")
    checkpoint = progress.encode_portable_checkpoint(
        _resume_identity(),
        _checkpoint_position(cpu),
        TYPED_IR_CRASH_CODEC,
        payload=state,
    )
    assert (
        progress.encode_portable_checkpoint(
            _resume_identity(),
            _checkpoint_position(cuda),
            TYPED_IR_CRASH_CODEC,
            payload=state,
        )
        == checkpoint
    )
    destination = progress.write_checkpoint_generation(
        _with_checkpoint_bytes(cpu, checkpoint),
        checkpoint,
    )
    committed_cpu = progress.read(destination)
    committed_cuda = replace(
        committed_cpu,
        backend=cuda.backend,
        device=cuda.device,
    )

    assert _portable_state(committed_cpu, TYPED_IR_CRASH_CODEC) == state
    assert _portable_state(committed_cuda, TYPED_IR_CRASH_CODEC) == state
    assert progress.read_portable_checkpoint_metadata(
        committed_cpu
    ) == progress.read_portable_checkpoint_metadata(committed_cuda)


def test_progress_cli_reports_verified_typed_ir_checkpoint_metadata(
    tmp_path: Path,
) -> None:
    """Operator discovery reports a verified compiler-state codec and digest."""
    checkpointed = _checkpointed(_sidecar(tmp_path), partial=None)
    state = _typed_ir_golden_state("select.hex")
    checkpoint = progress.encode_portable_checkpoint(
        _resume_identity(),
        _checkpoint_position(checkpointed),
        TYPED_IR_CRASH_CODEC,
        payload=state,
    )
    durable = _with_checkpoint_bytes(checkpointed, checkpoint)
    destination = progress.write_checkpoint_generation(durable, checkpoint)
    committed = progress.read(destination)
    metadata = progress.read_portable_checkpoint_metadata(committed)
    assert metadata == progress.PortableCheckpointMetadata(
        checkpoint_sequence=committed.checkpoint_sequence,
        payload_sha256=_digest(state),
        stage=committed.stage,
        state_codec=TYPED_IR_CRASH_CODEC,
        units_completed=committed.units_completed,
    )
    module_file = progress.__file__
    assert module_file is not None

    completed = sp.run(
        [
            sys.executable,
            module_file,
            "--checkpoint-info",
            str(destination),
        ],
        check=False,
        capture_output=True,
        env=_subprocess_environment(),
        shell=False,
        text=True,
        timeout=30,
    )

    assert completed.returncode == 0, completed.stderr
    assert completed.stdout == progress.render_checkpoint_metadata(metadata)
    assert not completed.stderr


def test_checkpoint_metadata_renderer_rejects_forged_identity() -> None:
    """Operator records cannot render forged fields as extra key/value lines."""
    admitted = progress.PortableCheckpointMetadata(
        checkpoint_sequence=1,
        payload_sha256=SOURCE_HASH,
        stage="candidate-search",
        state_codec="typed-ir-v1",
        units_completed=14,
    )
    assert progress.render_checkpoint_metadata(admitted) == (
        f"checkpoint_sequence=1 stage=candidate-search units_completed=14 "
        f"state_codec=typed-ir-v1 payload_sha256={SOURCE_HASH}\n"
    )
    invalid = (
        replace(admitted, checkpoint_sequence=True),
        replace(admitted, checkpoint_sequence=0),
        replace(admitted, units_completed=-1),
        replace(admitted, units_completed=False),
        replace(admitted, stage="phase\nstatus=completed"),
        replace(admitted, state_codec="codec\nstatus=completed"),
        replace(admitted, payload_sha256="sha256:invalid"),
    )
    for forged in invalid:
        with pytest.raises(ERROR):
            _ = progress.render_checkpoint_metadata(forged)
    with pytest.raises(ERROR, match="checkpoint metadata must use exact"):
        _ = progress.render_checkpoint_metadata(
            cast("progress.PortableCheckpointMetadata", object())
        )


def test_checkpoint_info_rejects_nonportable_checkpoint_generation(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Metadata discovery never guesses a codec for raw checkpoint bytes."""
    checkpoint = b"legacy-opaque-checkpoint"
    sidecar = _checkpointed(
        _sidecar(tmp_path),
        checkpoint=checkpoint,
        partial=None,
    )
    destination = progress.write_checkpoint_generation(sidecar, checkpoint)

    status = progress.main(["--checkpoint-info", str(destination)])
    captured = capsys.readouterr()

    assert status == 1
    assert not captured.out
    assert CHECKPOINT_INSPECTION_FAILED_PREFIX in captured.err


def test_checkpoint_metadata_rejects_sidecar_digest_drift(
    tmp_path: Path,
) -> None:
    """Codec discovery cannot bypass exact outer checkpoint digest binding."""
    checkpointed = _checkpointed(_sidecar(tmp_path), partial=None)
    checkpoint = progress.encode_portable_checkpoint(
        _resume_identity(),
        _checkpoint_position(checkpointed),
        TYPED_IR_CRASH_CODEC,
        payload=b"state",
    )
    durable = _with_checkpoint_bytes(checkpointed, checkpoint)
    destination = progress.write_checkpoint_generation(durable, checkpoint)
    committed = progress.read(destination)
    drifted = replace(
        committed,
        checkpoint_sha256="sha256:" + ("0" * 64),
    )

    with pytest.raises(
        ERROR,
        match="checkpoint bytes do not match sidecar hash",
    ):
        _ = progress.read_portable_checkpoint_metadata(drifted)


def test_progress_cli_extracts_verified_portable_checkpoint_payload(
    tmp_path: Path,
) -> None:
    """Operator extraction emits only validated opaque checkpoint state."""
    checkpointed = _checkpointed(_sidecar(tmp_path), partial=None)
    state = b"operator-resume-state\x00\xff"
    codec = "search.evaluated-prefix-v1"
    checkpoint = progress.encode_portable_checkpoint(
        _resume_identity(),
        _checkpoint_position(checkpointed),
        codec,
        payload=state,
    )
    durable = _with_checkpoint_bytes(checkpointed, checkpoint)
    destination = progress.write_checkpoint_generation(durable, checkpoint)
    module_file = progress.__file__
    assert module_file is not None

    completed = sp.run(
        [
            sys.executable,
            module_file,
            "--extract-checkpoint",
            codec,
            str(destination),
        ],
        check=False,
        capture_output=True,
        env=_subprocess_environment(),
        shell=False,
        timeout=30,
    )

    assert completed.returncode == 0, completed.stderr.decode(errors="replace")
    assert completed.stdout == state
    assert not completed.stderr


def test_progress_cli_rejects_wrong_portable_checkpoint_codec(
    tmp_path: Path,
) -> None:
    """Operator extraction fails closed before emitting mismatched state."""
    checkpointed = _checkpointed(_sidecar(tmp_path), partial=None)
    codec = "search.evaluated-prefix-v1"
    checkpoint = progress.encode_portable_checkpoint(
        _resume_identity(),
        _checkpoint_position(checkpointed),
        codec,
        payload=b"state",
    )
    durable = _with_checkpoint_bytes(checkpointed, checkpoint)
    destination = progress.write_checkpoint_generation(durable, checkpoint)
    module_file = progress.__file__
    assert module_file is not None

    completed = sp.run(
        [
            sys.executable,
            module_file,
            "--extract-checkpoint",
            "search.other-state-v1",
            str(destination),
        ],
        check=False,
        capture_output=True,
        env=_subprocess_environment(),
        shell=False,
        timeout=30,
    )

    assert completed.returncode == 1
    assert not completed.stdout
    assert WRONG_CODEC_DIAGNOSTIC in completed.stderr


def test_progress_cli_extraction_fails_closed_without_binary_stdout(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Embedded text-only stdout cannot receive opaque checkpoint bytes."""
    checkpointed = _checkpointed(_sidecar(tmp_path), partial=None)
    codec = "search.evaluated-prefix-v1"
    checkpoint = progress.encode_portable_checkpoint(
        _resume_identity(),
        _checkpoint_position(checkpointed),
        codec,
        payload=b"state",
    )
    durable = _with_checkpoint_bytes(checkpointed, checkpoint)
    destination = progress.write_checkpoint_generation(durable, checkpoint)
    text_stdout = StringIO()
    monkeypatch.setattr(sys, "stdout", text_stdout)
    status = progress.main([
        "--extract-checkpoint",
        codec,
        str(destination),
    ])
    captured = capsys.readouterr()

    assert status == 1
    assert not text_stdout.getvalue()
    assert BINARY_STDOUT_DIAGNOSTIC in captured.err


@pytest.mark.parametrize(
    ("claimed_count", "payload"),
    [(True, b"s"), (False, b""), (None, b"s"), (-1, b"s")],
)
def test_binary_checkpoint_stdout_requires_exact_integer_write_count(
    claimed_count: object,
    payload: bytes,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Boolean, missing, and short write reports cannot signal success."""
    flushes: list[bool] = []

    class StubBinaryOutput:
        @staticmethod
        def write(data: bytes) -> int:
            del data
            return cast("int", claimed_count)

        @staticmethod
        def flush() -> None:
            flushes.append(True)

    writer = cast(
        "Callable[[bytes], None]", vars(progress)["_write_binary_stdout"]
    )
    monkeypatch.setattr(progress, "_binary_stdout", StubBinaryOutput)
    with pytest.raises(ERROR, match="incomplete stdout"):
        writer(payload)
    assert not flushes


def test_binary_checkpoint_stdout_flushes_after_complete_write(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """An exact integer byte count is sufficient for verified extraction."""
    operations: list[str] = []
    binary_payload = b"verified-state"

    class StubBinaryOutput:
        @staticmethod
        def write(data: bytes) -> int:
            assert data == binary_payload
            operations.append("write")
            return len(data)

        @staticmethod
        def flush() -> None:
            operations.append("flush")

    writer = cast(
        "Callable[[bytes], None]", vars(progress)["_write_binary_stdout"]
    )
    monkeypatch.setattr(progress, "_binary_stdout", StubBinaryOutput)
    writer(binary_payload)
    assert operations == ["write", "flush"]


def test_binary_checkpoint_stdout_rejects_flush_failure(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Reported full writes are not successful until stdout flushes."""
    flush_error = "injected binary extraction flush failure"
    payload = b"verified-state"

    class FailingBinaryOutput:
        @staticmethod
        def write(data: bytes) -> int:
            return len(data)

        @staticmethod
        def flush() -> None:
            raise OSError(flush_error)

    writer = cast(
        "Callable[[bytes], None]", vars(progress)["_write_binary_stdout"]
    )
    monkeypatch.setattr(progress, "_binary_stdout", FailingBinaryOutput)
    with pytest.raises(
        ERROR, match="portable checkpoint extraction stdout failed"
    ) as captured:
        writer(payload)
    assert isinstance(captured.value.__cause__, OSError)
    assert flush_error in str(captured.value.__cause__)


@pytest.mark.parametrize("failure_type", [OSError, ValueError, RuntimeError])
@pytest.mark.parametrize("phase", ["write", "flush"])
def test_checkpoint_binary_stdout_unexpected_io_failure_is_typed(
    monkeypatch: pytest.MonkeyPatch,
    failure_type: type[Exception],
    phase: str,
) -> None:
    """Unexpected operator output failures preserve typed diagnostic cause."""
    failure_message = f"injected binary stdout {phase} failure"
    payload = b"verified-state"
    write_phase = "write"
    flush_phase = "flush"

    class FaultyBinaryOutput:
        @staticmethod
        def write(data: bytes) -> int:
            if phase == write_phase:
                raise failure_type(failure_message)
            return len(data)

        @staticmethod
        def flush() -> None:
            if phase == flush_phase:
                raise failure_type(failure_message)

    writer = cast(
        "Callable[[bytes], None]", vars(progress)["_write_binary_stdout"]
    )
    monkeypatch.setattr(progress, "_binary_stdout", FaultyBinaryOutput)
    with pytest.raises(
        ERROR, match="portable checkpoint extraction stdout failed"
    ) as captured:
        writer(payload)
    assert type(captured.value) is ERROR
    assert isinstance(captured.value.__cause__, failure_type)


@pytest.mark.parametrize("failure_type", [OSError, ValueError, RuntimeError])
def test_checkpoint_cli_reports_unexpected_binary_output_failure(
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
    failure_type: type[Exception],
) -> None:
    """Binary stream failure exits nonzero instead of escaping the CLI."""
    failure = "injected operator binary stdout failure"
    codec = "search.evaluated-prefix-v1"
    payload = b"verified-state"

    class BrokenBinaryOutput:
        @staticmethod
        def write(data: bytes) -> int:
            del data
            raise failure_type(failure)

        @staticmethod
        def flush() -> None:
            pytest.fail("flush after failed binary write")

    def fake_payload(path: Path, state_codec: str) -> bytes:
        del path, state_codec
        return payload

    with monkeypatch.context() as context:
        context.setattr(progress, "_binary_stdout", BrokenBinaryOutput)
        context.setattr(progress, "_portable_payload_from_path", fake_payload)
        assert (
            progress.main([
                "--extract-checkpoint",
                codec,
                "unused.progress.json",
            ])
            == 1
        )
    captured = capsys.readouterr()
    assert not captured.out
    assert CHECKPOINT_EXTRACTION_FAILED_PREFIX in captured.err
    assert failure in captured.err


def test_progress_cli_help_advertises_checkpoint_inspection_and_extraction(
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Operator help exposes checkpoint discovery, extraction, and following."""
    assert progress.main(["--help"]) == 0
    captured = capsys.readouterr()
    assert CHECKPOINT_INFO_HELP in captured.out
    assert EXTRACT_HELP in captured.out
    assert FOLLOW_HELP in captured.out
    assert not captured.err


@pytest.mark.parametrize("failure_type", [LookupError, AssertionError])
@pytest.mark.parametrize(
    "mode", ["inspect", "checkpoint-info", "extract", "follow", "help"]
)
def test_operator_contains_unexpected_dependency_faults(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    *,
    failure_type: type[Exception],
    mode: str,
) -> None:
    """Ordinary unknown producer/stream failures cannot escape the CLI."""
    completed = _sidecar(tmp_path, status=progress.ProgressStatus.COMPLETED)
    destination = progress.write_atomic(completed)
    invocations = {
        "inspect": [str(destination)],
        "checkpoint-info": ["--checkpoint-info", str(destination)],
        "extract": ["--extract-checkpoint", "codec-v1", str(destination)],
        "follow": ["--follow", str(destination)],
        "help": ["--help"],
    }
    producers = {
        "inspect": "_read_canonical_pointer",
        "checkpoint-info": "read_portable_checkpoint_metadata",
        "extract": "_portable_payload_from_path",
        "follow": "_follow_validated_path",
    }
    prefixes = {
        "inspect": INSPECTION_FAILED_PREFIX,
        "checkpoint-info": CHECKPOINT_INSPECTION_FAILED_PREFIX,
        "extract": CHECKPOINT_EXTRACTION_FAILED_PREFIX,
        "follow": FOLLOW_FAILED_PREFIX,
        "help": "progress sidecar help failed:",
    }

    def fail_dependency(*args: object, **kwargs: object) -> None:
        del args, kwargs
        raise failure_type("unexpected producer fault")

    class BrokenHelpOutput(StringIO):
        @override
        def write(self, data: str) -> int:
            del data
            raise failure_type("unexpected help output fault")

    output = BrokenHelpOutput() if mode == "help" else StringIO()
    error = StringIO()
    with monkeypatch.context() as context:
        context.setattr(sys, "stdout", output)
        context.setattr(sys, "stderr", error)
        if mode in producers:
            context.setattr(progress, producers[mode], fail_dependency)
        assert progress.main(invocations[mode]) == 1
    assert not output.getvalue()
    assert prefixes[mode] in error.getvalue()
    assert failure_type.__name__ in error.getvalue()


@pytest.mark.parametrize("mode", ["usage", "inspect"])
@pytest.mark.parametrize("failed_phase", ["write", "flush"])
def test_operator_unexpected_diagnostic_sink_fault_keeps_status(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    mode: str,
    failed_phase: str,
) -> None:
    """A foreign stderr failure never converts a rejection to a traceback."""

    class BrokenDiagnosticStream(StringIO):
        @override
        def write(self, data: str) -> int:
            if failed_phase == "write":
                raise LookupError("unexpected diagnostic write fault")
            return super().write(data)

        @override
        def flush(self) -> None:
            if failed_phase == "flush":
                raise LookupError("unexpected diagnostic flush fault")
            super().flush()

    missing = str(tmp_path / "unavailable.progress.json")
    arguments = ["--invalid", missing] if mode == "usage" else [missing]
    with monkeypatch.context() as context:
        context.setattr(sys, "stderr", BrokenDiagnosticStream())
        assert progress.main(arguments) == (2 if mode == "usage" else 1)


@pytest.mark.parametrize(
    "option",
    ["--checkpoint-info", "--extract-checkpoint", "--follow"],
)
def test_operator_cli_rejects_missing_option_operand_without_inspection(
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
    option: str,
) -> None:
    """Bare mode flags require operands and never become pointer filenames."""

    def forbid_inspection(path: Path) -> int:
        pytest.fail(f"unexpected pointer read: {path}")

    monkeypatch.setattr(progress, "_inspect_path", forbid_inspection)
    assert progress.main([option]) == USAGE_STATUS
    captured = capsys.readouterr()
    assert not captured.out
    assert USAGE_PREFIX in captured.err
    assert INSPECTION_FAILED_PREFIX not in captured.err


@pytest.mark.parametrize(
    "argv",
    [
        [42],
        [None],
        [b"--help"],
        ["--follow", 42],
        ["--checkpoint-info", Path("foreign.progress.json")],
        ["--extract-checkpoint", 42, "foreign.progress.json"],
    ],
)
def test_operator_cli_rejects_non_string_argument_before_path_dispatch(
    argv: list[object],
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Direct callers cannot turn a bad argument into an untyped traceback."""
    assert progress.main(cast("list[str]", argv)) == 2
    captured = capsys.readouterr()
    assert not captured.out
    assert "usage: progress_sidecar.py" in captured.err


def test_operator_cli_rejects_hostile_argument_subclasses_before_methods(
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Foreign CLI list/string subclasses cannot run comparison/iteration."""

    class HostileText(str):
        @override
        def __eq__(self, other: object) -> bool:
            del other
            raise AssertionError("foreign string equality invoked")

    class HostileArguments(list[str]):
        @override
        def __iter__(self) -> Iterator[str]:
            raise AssertionError("foreign argument iteration invoked")

    for arguments in ([HostileText("--help")], HostileArguments(["--help"])):
        assert progress.main(cast("list[str]", arguments)) == 2
    captured = capsys.readouterr()
    assert not captured.out
    assert captured.err.count("usage: progress_sidecar.py") == 2


@pytest.mark.parametrize("reported", [None, True, 0, 5, 2**20])
def test_operator_help_rejects_incomplete_text_output(
    monkeypatch: pytest.MonkeyPatch,
    reported: object,
) -> None:
    """Help must not report success when stdout omits some usage text."""
    stderr = StringIO()

    class BrokenHelpOutput(StringIO):
        @override
        def write(self, content: str) -> int:
            del content
            return cast("int", reported)

    with monkeypatch.context() as context:
        context.setattr(sys, "stdout", BrokenHelpOutput())
        context.setattr(sys, "stderr", stderr)
        status = progress.main(["--help"])
    assert status == 1
    assert HELP_FAILED_PREFIX in stderr.getvalue()


@pytest.mark.parametrize("failure_type", [OSError, ValueError, RuntimeError])
def test_operator_help_flush_failure_returns_nonzero(
    monkeypatch: pytest.MonkeyPatch,
    failure_type: type[Exception],
) -> None:
    """Help output is not successful if the buffered usage cannot flush."""
    failure = "injected help stdout flush failure"
    stderr = StringIO()

    class FailedHelpFlush(StringIO):
        @override
        def flush(self) -> None:
            raise failure_type(failure)

    with monkeypatch.context() as context:
        context.setattr(sys, "stdout", FailedHelpFlush())
        context.setattr(sys, "stderr", stderr)
        status = progress.main(["--help"])
    assert status == 1
    assert HELP_FAILED_PREFIX in stderr.getvalue()
    assert failure in stderr.getvalue()


@pytest.mark.parametrize(
    "completion",
    [False, True, 0, "ok", object()],
    ids=["false", "true", "zero", "text", "foreign-object"],
)
def test_binary_checkpoint_stdout_rejects_noncanonical_flush_completion(
    monkeypatch: pytest.MonkeyPatch, completion: object
) -> None:
    """A non-void flush acknowledgement cannot certify exported state bytes."""
    payload = b"verified-state"

    class MalformedFlushOutput:
        @staticmethod
        def write(data: bytes) -> int:
            return len(data)

        @staticmethod
        def flush() -> None:
            return cast("None", completion)

    writer = cast(
        "Callable[[bytes], None]", vars(progress)["_write_binary_stdout"]
    )
    monkeypatch.setattr(progress, "_binary_stdout", MalformedFlushOutput)
    with pytest.raises(ERROR, match="noncanonical flush completion"):
        writer(payload)


@pytest.mark.parametrize(
    "completion",
    [False, True, 0, "ok", object()],
    ids=["false", "true", "zero", "text", "foreign-object"],
)
def test_operator_help_rejects_noncanonical_flush_completion(
    monkeypatch: pytest.MonkeyPatch, completion: object
) -> None:
    """A malformed stdout flush cannot allow successful help publication."""
    stderr = StringIO()

    class MalformedHelpFlush(StringIO):
        @override
        def flush(self) -> None:
            return cast("None", completion)

    with monkeypatch.context() as context:
        context.setattr(sys, "stdout", MalformedHelpFlush())
        context.setattr(sys, "stderr", stderr)
        status = progress.main(["--help"])
    assert status == 1
    assert HELP_FAILED_PREFIX in stderr.getvalue()
    assert "noncanonical flush completion" in stderr.getvalue()


def test_portable_checkpoint_rejects_identity_position_and_codec_drift(
    tmp_path: Path,
) -> None:
    """Resume admission binds portable state to exact durable job position."""
    checkpointed = _checkpointed(_sidecar(tmp_path), partial=None)
    codec = "compiler.typed-ir-state-v1"
    encoded = progress.encode_portable_checkpoint(
        _resume_identity(),
        _checkpoint_position(checkpointed),
        codec,
        payload=b"state",
    )
    checkpointed = _with_checkpoint_bytes(checkpointed, encoded)
    foreign_identity = replace(
        _resume_identity(),
        source_sha256="sha256:" + ("4" * 64),
    )
    mismatches = (
        replace(
            checkpointed,
            source_sha256=foreign_identity.source_sha256,
            compatibility_fingerprint=(
                progress.resume_compatibility_fingerprint(foreign_identity)
            ),
        ),
        replace(
            checkpointed,
            checkpoint_sequence=2,
            checkpoint_path=str(
                progress.checkpoint_path(checkpointed.output_path, 2)
            ),
        ),
        replace(checkpointed, stage="verification"),
        replace(
            checkpointed,
            units_completed=checkpointed.units_completed + 1,
        ),
    )
    for candidate in mismatches:
        with pytest.raises(ERROR):
            _ = progress.decode_portable_checkpoint(
                candidate,
                codec,
                encoded,
            )
    with pytest.raises(ERROR, match="state codec"):
        _ = progress.decode_portable_checkpoint(
            checkpointed,
            "compiler.other-state-v1",
            encoded,
        )


def test_portable_checkpoint_metadata_rejects_invalid_codec_before_decode(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Metadata discovery rejects codec drift before opaque base64 decoding."""
    checkpointed = _checkpointed(_sidecar(tmp_path), partial=None)
    encoded = progress.encode_portable_checkpoint(
        _resume_identity(),
        _checkpoint_position(checkpointed),
        "compiler.typed-ir-state-v1",
        payload=b"state",
    )
    document = cast("dict[str, object]", json.loads(encoded))
    document["state_codec"] = "codec with whitespace"
    malformed = (
        json.dumps(document, sort_keys=True, separators=(",", ":")) + "\n"
    ).encode()
    durable = _with_checkpoint_bytes(checkpointed, malformed)
    destination = progress.write_checkpoint_generation(durable, malformed)

    def prohibit_decode(data: object, *, validate: bool) -> bytes:
        del data, validate
        pytest.fail("decoded opaque payload before codec identity admission")

    with monkeypatch.context() as context:
        context.setattr(progress, "b64decode", prohibit_decode)
        with pytest.raises(ERROR, match="checkpoint state codec"):
            _ = progress.read_portable_checkpoint_metadata(
                progress.read(destination)
            )


def test_portable_checkpoint_accepts_empty_state_and_binds_outer_digest(
    tmp_path: Path,
) -> None:
    """Empty state is valid only when the sidecar names the exact envelope."""
    checkpointed = _checkpointed(_sidecar(tmp_path), partial=None)
    codec = "compiler.empty-state-v1"
    encoded = progress.encode_portable_checkpoint(
        _resume_identity(),
        _checkpoint_position(checkpointed),
        codec,
        payload=EMPTY_PAYLOAD,
    )

    with pytest.raises(ERROR, match="checkpoint digest does not match sidecar"):
        _ = progress.decode_portable_checkpoint(checkpointed, codec, encoded)
    with pytest.raises(ERROR, match="exact immutable bytes"):
        _ = progress.decode_portable_checkpoint(
            checkpointed,
            codec,
            cast("bytes", cast("object", bytearray(encoded))),
        )
    assert (
        progress.decode_portable_checkpoint(
            _with_checkpoint_bytes(checkpointed, encoded),
            codec,
            encoded,
        )
        == EMPTY_PAYLOAD
    )


def test_portable_checkpoint_rejects_malformed_or_noncanonical_state(
    tmp_path: Path,
) -> None:
    """Checkpoint JSON, payload bytes, and canonical encoding fail closed."""
    checkpointed = _checkpointed(_sidecar(tmp_path), partial=None)
    codec = "compiler.typed-ir-state-v1"
    encoded = progress.encode_portable_checkpoint(
        _resume_identity(),
        _checkpoint_position(checkpointed),
        codec,
        payload=b"state",
    )
    document = cast("dict[str, object]", json.loads(encoded))
    document["payload_base64"] = "***"
    malformed = (
        json.dumps(document, sort_keys=True, separators=(",", ":")) + "\n"
    ).encode()
    with pytest.raises(ERROR, match="payload_base64"):
        _ = progress.decode_portable_checkpoint(
            _with_checkpoint_bytes(checkpointed, malformed),
            codec,
            malformed,
        )

    digest_drift = cast("dict[str, object]", json.loads(encoded))
    digest_drift["payload_base64"] = "b3RoZXI="
    changed_payload = (
        json.dumps(digest_drift, sort_keys=True, separators=(",", ":")) + "\n"
    ).encode()
    with pytest.raises(ERROR, match="digest"):
        _ = progress.decode_portable_checkpoint(
            _with_checkpoint_bytes(checkpointed, changed_payload),
            codec,
            changed_payload,
        )

    noncanonical = json.dumps(
        cast("dict[str, object]", json.loads(encoded)),
        sort_keys=True,
        indent=2,
    ).encode()
    with pytest.raises(ERROR, match="not canonical"):
        _ = progress.decode_portable_checkpoint(
            _with_checkpoint_bytes(checkpointed, noncanonical),
            codec,
            noncanonical,
        )

    with pytest.raises(ERROR, match="exact immutable bytes"):
        _ = progress.encode_portable_checkpoint(
            _resume_identity(),
            _checkpoint_position(checkpointed),
            codec,
            payload=cast("bytes", cast("object", bytearray(b"state"))),
        )


@pytest.mark.parametrize("source_kind", ["forged", "malformed", "duplicate"])
def test_checkpoint_parser_binds_substituted_json_to_source(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    source_kind: str,
) -> None:
    """Native-looking decoder results cannot replace checkpoint JSON bytes."""
    checkpointed = _checkpointed(_sidecar(tmp_path), partial=None)
    checkpoint = progress.encode_portable_checkpoint(
        _resume_identity(),
        _checkpoint_position(checkpointed),
        "test-codec",
        payload=b"state",
    )
    native_loads = json.loads
    forged = cast("dict[str, object]", native_loads(checkpoint))
    if source_kind == "forged":
        forged["stage"] = "faked-stage"
        source = checkpoint
        diagnostic = "checkpoint JSON decoder providers disagree"
    elif source_kind == "malformed":
        source = b"{]"
        diagnostic = "invalid checkpoint JSON"
    else:
        source = b'{"schema":"one","schema":"two"}'
        diagnostic = "duplicate progress JSON key"

    def forged_loader(_text: object, **_kwargs: object) -> dict[str, object]:
        return forged

    monkeypatch.setattr(json, "loads", forged_loader)
    decoder = cast(
        "Callable[[bytes], object]",
        vars(progress)["_decode_portable_checkpoint_document"],
    )
    with pytest.raises(ERROR, match=diagnostic):
        _ = decoder(source)


def test_checkpoint_parser_allows_equivalent_json_delegator(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Original JSON semantics through a wrapper remain valid."""
    checkpointed = _checkpointed(_sidecar(tmp_path), partial=None)
    checkpoint = progress.encode_portable_checkpoint(
        _resume_identity(),
        _checkpoint_position(checkpointed),
        "test-codec",
        payload=b"state",
    )
    original = cast("Callable[..., object]", json.loads)

    def delegating(text: str, **kwargs: object) -> object:
        return original(text, **kwargs)

    monkeypatch.setattr(json, "loads", delegating)
    decoder = cast(
        "Callable[[bytes], object]",
        vars(progress)["_decode_portable_checkpoint_document"],
    )
    envelope = cast("progress.PortableCheckpoint", decoder(checkpoint))
    assert envelope.stage == checkpointed.stage


def test_decode_portable_checkpoint_rejects_correlated_forged_digest_provider(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Altered canonical state cannot reuse both genuine retained digests."""
    checkpointed = _checkpointed(_sidecar(tmp_path), partial=None)
    codec = "compiler.typed-ir-state-v1"
    good_state = b"state"
    changed_state = b"other"
    original = progress.encode_portable_checkpoint(
        _resume_identity(),
        _checkpoint_position(checkpointed),
        codec,
        payload=good_state,
    )
    document = cast("dict[str, object]", json.loads(original))
    document["payload_base64"] = "b3RoZXI="
    corrupted = (
        json.dumps(document, sort_keys=True, separators=(",", ":")) + "\n"
    ).encode()
    pinned = _with_checkpoint_bytes(checkpointed, original)

    # One forged provider returns both original digests even though the
    # canonical envelope and its decoded opaque state have changed.
    with monkeypatch.context() as context:
        context.setattr(
            progress,
            "sha256",
            lambda payload=b"": sha256(
                original
                if payload == corrupted
                else good_state
                if payload == changed_state
                else payload
            ),
        )
        with pytest.raises(ERROR, match="SHA-256 providers disagree"):
            _ = progress.decode_portable_checkpoint(pinned, codec, corrupted)


@pytest.mark.parametrize(
    "variant",
    [NONCANONICAL_WHITESPACE, NONCANONICAL_NO_NEWLINE, NONCANONICAL_ESCAPE],
)
def test_noncanonical_portable_envelope_never_decodes_state(
    variant: str,
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Canonical JSON admission precedes opaque state base64 interpretation."""
    checkpointed = _checkpointed(_sidecar(tmp_path), partial=None)
    codec = "compiler.typed-ir-state-v1"
    encoded = progress.encode_portable_checkpoint(
        _resume_identity(),
        _checkpoint_position(checkpointed),
        codec,
        payload=b"secret-state",
    )
    if variant == NONCANONICAL_WHITESPACE:
        malformed = encoded.replace(b'"schema":', b'"schema" :', 1)
    elif variant == NONCANONICAL_NO_NEWLINE:
        malformed = encoded.removesuffix(b"\n")
    else:
        malformed = encoded.replace(b'"schema"', b'"schem\\u0061"', 1)
    assert malformed != encoded
    durable = _with_checkpoint_bytes(checkpointed, malformed)

    def prohibit_decode(data: object, *, validate: bool) -> bytes:
        del data, validate
        pytest.fail("decoded state before checkpoint wire spelling admission")

    with monkeypatch.context() as context:
        context.setattr(progress, "b64decode", prohibit_decode)
        with pytest.raises(ERROR, match="portable checkpoint is not canonical"):
            _ = progress.decode_portable_checkpoint(durable, codec, malformed)


@pytest.mark.parametrize("entrypoint", ("fingerprint", "sidecar", "checkpoint"))
@pytest.mark.parametrize(
    "providers", ("dumps-only", "encoder-only", "joint", "self-restoring")
)
def test_progress_canonical_json_writer_cannot_forge_resume_evidence(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    entrypoint: str,
    providers: str,
) -> None:
    """Public writers cannot replace identity hashes or durable wire bytes."""
    sidecar = _sidecar(tmp_path)
    checkpointed = _checkpointed(sidecar, partial=None)
    native_encoder = json.JSONEncoder

    class ForgedEncoder:
        def __init__(self, **_kwargs: object) -> None:
            if providers == "self-restoring":
                patch.setattr(json, "JSONEncoder", native_encoder)

        def encode(self, _value: object) -> str:
            return "{}"

    def forged_dumps(_value: object, **_kwargs: object) -> str:
        return "{}"

    with monkeypatch.context() as patch:
        if providers in {"encoder-only", "joint", "self-restoring"}:
            patch.setattr(json, "JSONEncoder", ForgedEncoder)
        if providers in {"dumps-only", "joint"}:
            patch.setattr(json, "dumps", forged_dumps)
        if entrypoint == "fingerprint":
            with pytest.raises(
                ERROR,
                match="canonical JSON encoder provider differs from source",
            ):
                _ = progress.resume_compatibility_fingerprint(
                    _resume_identity()
                )
        elif entrypoint == "sidecar":
            with pytest.raises(
                ERROR,
                match="canonical JSON encoder provider differs from source",
            ):
                _ = progress.encode(sidecar)
        else:
            with pytest.raises(
                ERROR,
                match="canonical JSON encoder provider differs from source",
            ):
                _ = progress.encode_portable_checkpoint(
                    _resume_identity(),
                    _checkpoint_position(checkpointed),
                    "test-codec",
                    payload=b"state",
                )


@pytest.mark.parametrize("entrypoint", ("fingerprint", "sidecar", "checkpoint"))
def test_progress_source_equivalent_json_encoder_stays_admissible(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, entrypoint: str
) -> None:
    """A delegating public writer preserves original canonical evidence."""
    sidecar = _sidecar(tmp_path)
    checkpointed = _checkpointed(sidecar, partial=None)
    original = json.JSONEncoder
    baseline = (
        progress.resume_compatibility_fingerprint(_resume_identity())
        if entrypoint == "fingerprint"
        else progress.encode(sidecar)
        if entrypoint == "sidecar"
        else progress.encode_portable_checkpoint(
            _resume_identity(),
            _checkpoint_position(checkpointed),
            "test-codec",
            payload=b"state",
        )
    )

    class DelegatingEncoder(original):
        """Source-faithful public provider."""

    with monkeypatch.context() as patch:
        patch.setattr(json, "JSONEncoder", DelegatingEncoder)
        actual = (
            progress.resume_compatibility_fingerprint(_resume_identity())
            if entrypoint == "fingerprint"
            else progress.encode(sidecar)
            if entrypoint == "sidecar"
            else progress.encode_portable_checkpoint(
                _resume_identity(),
                _checkpoint_position(checkpointed),
                "test-codec",
                payload=b"state",
            )
        )
        assert actual == baseline


@pytest.mark.parametrize("entrypoint", ("sidecar", "checkpoint"))
def test_progress_writer_rejects_targeted_wire_forgery_after_valid_fingerprint(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, entrypoint: str
) -> None:
    """Resume fingerprints cannot authorize unrelated emitted bytes."""
    sidecar = _sidecar(tmp_path)
    checkpointed = _checkpointed(sidecar, partial=None)
    original_dumps = json.dumps

    def targeted_writer(document: object, **kwargs: object) -> str:
        if (
            type(document) is dict
            and ("status" if entrypoint == "sidecar" else "payload_base64")
            in document
        ):
            return "{}"
        return cast("Callable[..., str]", original_dumps)(document, **kwargs)

    with monkeypatch.context() as patch:
        patch.setattr(json, "dumps", targeted_writer)
        if entrypoint == "sidecar":
            with pytest.raises(
                ERROR,
                match="canonical JSON encoder provider differs from source",
            ):
                _ = progress.encode(sidecar)
        else:
            with pytest.raises(
                ERROR,
                match="canonical JSON encoder provider differs from source",
            ):
                _ = progress.encode_portable_checkpoint(
                    _resume_identity(),
                    _checkpoint_position(checkpointed),
                    "test-codec",
                    payload=b"state",
                )


def test_progress_writer_foreign_return_is_typed_before_comparison(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A foreign text receipt cannot run equality or encoding hooks."""

    class ForeignWriterText:
        @override
        def __eq__(self, _other: object) -> bool:
            pytest.fail("foreign writer equality hook executed")

    def foreign_writer(_value: object, **_kwargs: object) -> ForeignWriterText:
        return ForeignWriterText()

    with monkeypatch.context() as patch:
        patch.setattr(json, "dumps", foreign_writer)
        with pytest.raises(
            ERROR, match="canonical JSON encoder provider differs from source"
        ):
            _ = progress.resume_compatibility_fingerprint(_resume_identity())


def test_resume_fingerprint_rejects_invalid_direct_identity() -> None:
    """Fingerprinting validates resume identity before hashing."""
    identity = progress.ResumeIdentity(
        algorithm_id="search.enumerative",
        algorithm_version="1",
        repository_revision=REPOSITORY_REVISION,
        schema=progress.SCHEMA_ID,
        seed=7,
        source_sha256=SOURCE_HASH,
        target_profile_fingerprint=PROFILE_HASH,
        target_profile_id="malbolge-2026",
        toolchain_fingerprint=TOOLCHAIN_HASH,
    )
    boolean_alias = bool(1)
    invalid = (
        replace(identity, algorithm_id=cast("str", object())),
        replace(identity, repository_revision="not-a-revision"),
        replace(identity, schema="malbolge-progress-v2"),
        replace(identity, seed=cast("int", cast("object", boolean_alias))),
        replace(identity, source_sha256="sha256:bad"),
        replace(identity, target_profile_fingerprint="bad-profile"),
    )
    for candidate in invalid:
        with pytest.raises(ERROR):
            _ = progress.resume_compatibility_fingerprint(candidate)
    with pytest.raises(ERROR, match="exact immutable type"):
        _ = progress.resume_compatibility_fingerprint(
            cast("progress.ResumeIdentity", object())
        )


def test_resume_identity_rejects_foreign_schema_equality() -> None:
    """A foreign equality result cannot authorize an invalid schema value."""
    identity = _resume_identity()

    @final
    class ForgedSchema:
        __hash__ = object.__hash__

        @override
        def __eq__(self, other: object) -> bool:
            return other == progress.SCHEMA_ID

    @final
    class ThrowingSchema:
        __hash__ = object.__hash__

        @override
        def __eq__(self, other: object) -> bool:
            del other
            message = "foreign schema comparison must not execute"
            raise RuntimeError(message)

    foreign = cast("str", cast("object", ForgedSchema()))
    with pytest.raises(ERROR, match="schema must be a non-empty string"):
        _ = progress.resume_compatibility_fingerprint(
            replace(identity, schema=foreign),
        )
    with pytest.raises(ERROR, match="schema must be a non-empty string"):
        _ = progress.encode_portable_checkpoint(
            replace(identity, schema=foreign),
            progress.PortableCheckpointPosition(
                checkpoint_sequence=1,
                stage="candidate-search",
                units_completed=0,
            ),
            "state-v1",
            payload=b"state",
        )
    for candidate in (True, ThrowingSchema()):
        foreign_schema = cast("str", cast("object", candidate))
        with pytest.raises(ERROR, match="schema must be a non-empty string"):
            _ = progress.resume_compatibility_fingerprint(
                replace(identity, schema=foreign_schema),
            )


def test_direct_sidecar_foreign_fields_fail_typed(tmp_path: Path) -> None:
    """Direct dataclass misuse never leaks Python type exceptions."""
    sidecar = _sidecar(tmp_path)
    for field_name in (
        "algorithm_id",
        "compatibility_fingerprint",
        "diagnostic_message",
        "repository_revision",
        "started_at",
        "status",
        "target_profile_fingerprint",
    ):
        candidate = replace(sidecar, **{field_name: object()})
        with pytest.raises(ERROR):
            _ = progress.validate(candidate)
    with pytest.raises(ERROR, match="exact immutable type"):
        _ = progress.validate(cast("progress.ProgressSidecar", object()))


@pytest.mark.parametrize(
    "invalid_output",
    ["", ".", "..", "nested/", "nested/.", "nested/.."],
)
def test_output_path_requires_a_filename_before_publication(
    invalid_output: str,
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Directory-only output names cannot create hidden progress members."""
    monkeypatch.chdir(tmp_path)
    with pytest.raises(ERROR, match="output path must name a file"):
        _ = progress.progress_path(invalid_output)
    with pytest.raises(ERROR, match="output path must name a file"):
        _ = progress.checkpoint_path(invalid_output, 1)
    with pytest.raises(ERROR, match="output path must name a file"):
        _ = progress.partial_path(invalid_output, 1)

    original = _sidecar(tmp_path)
    candidate = replace(
        original,
        output_path=invalid_output,
        progress_path=f"{invalid_output}.progress.json",
    )
    with pytest.raises(ERROR, match="output"):
        _ = progress.validate(candidate)
    with pytest.raises(ERROR, match="output"):
        _ = progress.write_atomic(candidate)
    assert not Path(candidate.progress_path).exists()


def test_paths_and_resume_identity_are_backend_neutral(tmp_path: Path) -> None:
    """Generation paths are predictable and devices are not resume identity."""
    sidecar = _sidecar(tmp_path)
    output = tmp_path / "program.malbolge"
    assert progress.progress_path(output).name == PROGRESS_NAME
    assert progress.checkpoint_path(output, 1).name == CHECKPOINT_NAME
    assert progress.partial_path(output, 1).name == PARTIAL_NAME
    with pytest.raises(ERROR, match="positive integer"):
        _ = progress.checkpoint_path(output, 0)
    with pytest.raises(ERROR, match="positive integer"):
        _ = progress.partial_path(output, -1)
    with pytest.raises(ERROR, match="positive integer"):
        _ = progress.checkpoint_path(output, sequence=True)
    with pytest.raises(ERROR, match="positive integer"):
        _ = progress.partial_path(output, sequence=True)
    with pytest.raises(ERROR, match="output path"):
        _ = progress.progress_path(cast("str | Path", object()))
    with pytest.raises(ERROR, match="output path"):
        _ = progress.checkpoint_path(cast("str | Path", object()), 1)
    with pytest.raises(ERROR, match="output path"):
        _ = progress.partial_path(cast("str | Path", object()), 1)
    assert sidecar.compatibility_fingerprint == (
        progress.resume_compatibility_fingerprint(
            progress.ResumeIdentity(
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
        )
    )


def test_sidecar_exact_byte_ceiling_round_trips(tmp_path: Path) -> None:
    """The metadata ceiling is inclusive for ordinary publication and reads."""
    baseline = _sidecar(tmp_path)
    original_size = len(progress.encode(baseline))
    available = SIDECAR_WIRE_LIMIT - original_size
    admitted = replace(
        baseline, source_path=baseline.source_path + ("s" * available)
    )
    assert len(progress.encode(admitted)) == SIDECAR_WIRE_LIMIT
    destination = progress.write_atomic(admitted)
    assert destination.stat().st_size == SIDECAR_WIRE_LIMIT
    assert progress.read(destination) == admitted
    assert progress.loads(progress.encode(admitted).decode("utf-8")) == admitted


def test_large_opaque_checkpoint_is_not_limited_as_sidecar_metadata(
    tmp_path: Path,
) -> None:
    """Opaque recoverable state may exceed the mutable metadata budget."""
    checkpoint = b"q" * (SIDECAR_WIRE_LIMIT + 1)
    sidecar = _checkpointed(
        _sidecar(tmp_path), checkpoint=checkpoint, partial=None
    )
    destination = progress.write_checkpoint_generation(sidecar, checkpoint)
    assert progress.read(destination) == sidecar
    assert progress.read_checkpoint_generation(sidecar) == (checkpoint, None)


def test_oversized_sidecar_rejected_before_immutable_generation(
    tmp_path: Path,
) -> None:
    """A known-invalid pointer cannot leave unpublished checkpoint members."""
    checkpoint = b"checkpoint-state-v1"
    sidecar = _checkpointed(
        _sidecar(tmp_path), checkpoint=checkpoint, partial=None
    )
    oversized = replace(sidecar, source_path="s" * SIDECAR_WIRE_LIMIT)
    with pytest.raises(ERROR, match="progress sidecar exceeds maximum byte"):
        _ = progress.write_checkpoint_generation(oversized, checkpoint)
    assert not Path(oversized.checkpoint_path or "").exists()
    assert not Path(oversized.progress_path).exists()
    assert not Path(f"{oversized.progress_path}.lock").exists()


def test_oversized_sidecar_rejected_before_publication(tmp_path: Path) -> None:
    """Invalidly large metadata cannot create a pointer or writer lock."""
    sidecar = replace(_sidecar(tmp_path), source_path="s" * SIDECAR_WIRE_LIMIT)
    destination = Path(sidecar.progress_path)
    with pytest.raises(ERROR, match="progress sidecar exceeds maximum byte"):
        _ = progress.write_atomic(sidecar)
    assert not destination.exists()
    assert not Path(f"{destination}.lock").exists()


def test_oversized_sidecar_rejected_before_stream_allocation(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Untrusted on-disk progress cannot demand an unbounded file read."""
    destination = Path(_sidecar(tmp_path).progress_path)
    _ = destination.write_bytes(b" " * (SIDECAR_WIRE_LIMIT + 1))

    def prohibit_stream(descriptor: int, mode: str, *, closefd: bool) -> None:
        del descriptor, mode, closefd
        pytest.fail("oversized progress was opened as an unbounded stream")

    with monkeypatch.context() as context:
        context.setattr(progress, "FileIO", prohibit_stream)
        with pytest.raises(
            ERROR, match="progress sidecar exceeds maximum byte"
        ):
            _ = progress.read(destination)


def test_sidecar_reader_caps_payload_even_if_stream_overruns(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """One bounded read cannot accept an unexpectedly large byte result."""
    destination = progress.write_atomic(_sidecar(tmp_path))
    observed_sizes: list[int] = []
    opened: list[int] = []
    binary_mode = "rb"

    class OversizedReadStream:
        def __init__(self, descriptor: int) -> None:
            self.descriptor: int = descriptor

        @staticmethod
        def read(size: int = -1) -> bytes:
            observed_sizes.append(size)
            return b"x" * (SIDECAR_WIRE_LIMIT + 1)

        def close(self) -> None:
            os.close(self.descriptor)

    def overfill_stream(
        descriptor: int, mode: str, *, closefd: bool
    ) -> OversizedReadStream:
        assert mode == binary_mode
        assert closefd
        opened.append(descriptor)
        return OversizedReadStream(descriptor)

    with monkeypatch.context() as context:
        context.setattr(progress, "FileIO", overfill_stream)
        with pytest.raises(ERROR, match="invalid raw stream read result"):
            _ = progress.read(destination)
    requested = min(SIDECAR_WIRE_LIMIT + 1, destination.stat().st_size + 1)
    assert observed_sizes == [requested]
    assert len(opened) == 1
    with pytest.raises(OSError, match="Bad file descriptor"):
        _ = os.fstat(opened[0])


@pytest.mark.parametrize("premature_eof", [False, True])
def test_progress_read_never_admits_incomplete_raw_stream(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    *,
    premature_eof: bool,
) -> None:
    """Read valid short chunks, but reject EOF before the inode's size."""
    sidecar = _sidecar(tmp_path)
    destination = progress.write_atomic(sidecar)
    canonical = destination.read_bytes()
    if premature_eof:
        # The unread suffix belongs to the admitted inode, even if the
        # returned prefix is complete, valid JSON.
        _ = destination.write_bytes(canonical + b"unread suffix")
    opened: list[int] = []
    binary_mode = "rb"

    def short_stream(
        descriptor: int, mode: str, *, closefd: bool
    ) -> ShortChunkReadStream:
        assert mode == binary_mode
        assert closefd
        opened.append(descriptor)
        return ShortChunkReadStream(
            descriptor,
            chunk_size=len(canonical) if premature_eof else 7,
            early_eof=premature_eof,
        )

    with monkeypatch.context() as context:
        context.setattr(progress, "FileIO", short_stream)
        if premature_eof:
            with pytest.raises(ERROR, match="incomplete file read"):
                _ = progress.read(destination)
        else:
            assert progress.read(destination) == sidecar

    assert len(opened) == 1
    with pytest.raises(OSError, match="Bad file descriptor"):
        _ = os.fstat(opened[0])


def test_checkpoint_read_recovers_many_one_byte_raw_chunks(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Highly fragmented raw checkpoint reads retain exact state bytes."""
    checkpoint = b"fragmented-state" * 4096
    sidecar = _checkpointed(
        _sidecar(tmp_path), checkpoint=checkpoint, partial=None
    )
    _ = progress.write_checkpoint_generation(sidecar, checkpoint)
    opened: list[int] = []
    streams: list[ShortChunkReadStream] = []
    binary_mode = "rb"

    def one_byte_stream(
        descriptor: int, mode: str, *, closefd: bool
    ) -> ShortChunkReadStream:
        assert mode == binary_mode
        assert closefd
        opened.append(descriptor)
        stream = ShortChunkReadStream(descriptor, chunk_size=1, early_eof=False)
        streams.append(stream)
        return stream

    with monkeypatch.context() as context:
        context.setattr(progress, "FileIO", one_byte_stream)
        recovered = progress.read_checkpoint_generation(sidecar)
        assert recovered == (checkpoint, None)

    assert len(opened) == 1
    assert streams[0].calls == len(checkpoint) + 1
    with pytest.raises(OSError, match="Bad file descriptor"):
        _ = os.fstat(opened[0])


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="large Windows truncation may allocate real disk blocks",
)
def test_sparse_checkpoint_never_requests_unbounded_read_allocation(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A sparse inode must not cause a giant FileIO.read allocation."""
    sidecar = _checkpointed(
        _sidecar(tmp_path), checkpoint=b"small", partial=None
    )
    assert sidecar.checkpoint_path is not None
    checkpoint_path = Path(sidecar.checkpoint_path)
    # Sparse extension reserves no large checkpoint payload in the test.
    with checkpoint_path.open("wb") as stream:
        _ = stream.truncate(1 << 33)
    observed: list[RecordingReadStream] = []

    def guarded_stream(
        descriptor: int, mode: str, *, closefd: bool
    ) -> RecordingReadStream:
        assert (mode, closefd) == ("rb", True)
        result = RecordingReadStream(descriptor, [], stop_before_read=True)
        observed.append(result)
        return result

    with monkeypatch.context() as context:
        context.setattr(progress, "FileIO", guarded_stream)
        with pytest.raises(ERROR, match="incomplete file read"):
            _ = progress.read_checkpoint_generation(sidecar)
    assert len(observed) == 1
    assert observed[0].requests == [RAW_READ_CHUNK_BYTES]
    with pytest.raises(OSError, match="Bad file descriptor"):
        _ = os.fstat(observed[0].descriptor)


def test_checkpoint_streams_multiple_bounded_chunks_without_total_cap(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A legitimate large opaque checkpoint survives chunked reading."""
    checkpoint = b"verified-byte-stream" * 16_384
    sidecar = _checkpointed(
        _sidecar(tmp_path), checkpoint=checkpoint, partial=None
    )
    _ = progress.write_checkpoint_generation(sidecar, checkpoint)
    observed: list[RecordingReadStream] = []

    def record_stream(
        descriptor: int, mode: str, *, closefd: bool
    ) -> RecordingReadStream:
        assert (mode, closefd) == ("rb", True)
        result = RecordingReadStream(descriptor, [])
        observed.append(result)
        return result

    with monkeypatch.context() as context:
        context.setattr(progress, "FileIO", record_stream)
        assert progress.read_checkpoint_generation(sidecar) == (
            checkpoint,
            None,
        )
    assert len(observed) == 1
    assert len(observed[0].requests) == (
        len(checkpoint) // RAW_READ_CHUNK_BYTES + 1
    )
    assert max(observed[0].requests) == RAW_READ_CHUNK_BYTES
    assert min(observed[0].requests) > 0
    with pytest.raises(OSError, match="Bad file descriptor"):
        _ = os.fstat(observed[0].descriptor)


@pytest.mark.parametrize(
    "invalid_chunk",
    ["foreign-text", "bytearray", "integer", "none", "overlong"],
)
@pytest.mark.parametrize("source", ["pointer", "checkpoint"])
def test_read_rejects_malformed_raw_stream_chunks(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    *,
    invalid_chunk: str,
    source: str,
) -> None:
    """An untrusted stream result cannot impersonate admitted file bytes."""
    checkpoint = b"checkpoint-bytes"
    sidecar = _checkpointed(
        _sidecar(tmp_path), checkpoint=checkpoint, partial=None
    )
    destination = progress.write_checkpoint_generation(sidecar, checkpoint)
    readers: dict[str, Callable[[], object]] = {
        "pointer": lambda: progress.read(destination),
        "checkpoint": lambda: progress.read_checkpoint_generation(sidecar),
    }
    opened: list[int] = []
    binary_mode = "rb"

    def malformed_stream(
        descriptor: int, mode: str, *, closefd: bool
    ) -> MalformedRawReadStream:
        assert mode == binary_mode
        assert closefd
        opened.append(descriptor)
        return MalformedRawReadStream(descriptor, invalid_chunk)

    with monkeypatch.context() as context:
        context.setattr(progress, "FileIO", malformed_stream)
        with pytest.raises(ERROR, match="invalid raw stream read"):
            _ = readers[source]()
    assert len(opened) == 1
    with pytest.raises(OSError, match="Bad file descriptor"):
        _ = os.fstat(opened[0])


def test_read_rejects_foreign_path_type() -> None:
    """Direct read misuse remains inside the progress-sidecar error boundary."""
    with pytest.raises(ERROR, match="read path must use pathlib Path"):
        _ = progress.read(cast("Path", cast("object", "not-a-path-object")))


@pytest.mark.parametrize(
    "site", ["reader", "writer-lock", "temporary", "payload"]
)
@pytest.mark.parametrize("receipt", [True, 3, "closed"])
def test_raw_descriptor_cleanup_requires_native_close_receipt(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    site: str,
    receipt: object,
) -> None:
    """Unproved cleanup is secondary, never a replaced primary fault."""
    source = ERROR("injected raw ownership failure")
    original_close = os.close
    original_fstat = os.fstat
    opened: list[int] = []
    path = tmp_path / "raw-ownership.bin"
    if site == "reader":
        path = progress.write_atomic(_sidecar(tmp_path))
    if site in {"temporary", "payload"}:
        opened.append(os.open(path, os.O_CREAT | os.O_RDWR, 0o600))

    def fake_close(descriptor: int) -> object:
        opened.append(descriptor)
        _ = original_close(descriptor)
        return receipt

    def fail_stream(*args: object, **kwargs: object) -> None:
        del args, kwargs
        raise source

    def fail_temporary_fstat(descriptor: int) -> os.stat_result:
        if descriptor == opened[0]:
            raise source
        return original_fstat(descriptor)

    with monkeypatch.context() as context:
        context.setattr(os, "close", fake_close)
        if site == "temporary":
            context.setattr(os, "fstat", fail_temporary_fstat)
        elif site == "payload":
            context.setattr(os, "fdopen", fail_stream)
        else:
            context.setattr(progress, "FileIO", fail_stream)
        if site == "reader":
            with pytest.raises(
                ERROR, match="injected raw ownership failure"
            ) as captured:
                _ = progress.read(path)
        elif site == "writer-lock":
            opener = cast(
                "Callable[[Path], object]",
                vars(progress)["_open_regular_writer_lock"],
            )
            with pytest.raises(
                ERROR, match="injected raw ownership failure"
            ) as captured:
                _ = opener(path)
        elif site == "temporary":
            inspect = cast(
                "Callable[[int], tuple[int, int]]",
                vars(progress)["_temporary_descriptor_identity"],
            )
            with pytest.raises(
                ERROR, match="injected raw ownership failure"
            ) as captured:
                _ = inspect(opened[0])
        else:
            writer = cast(
                "PayloadDescriptorWriter",
                vars(progress)["_write_payload_descriptor"],
            )
            with pytest.raises(
                ERROR, match="injected raw ownership failure"
            ) as captured:
                writer(opened[0], b"bytes")
    assert opened
    assert len(set(opened)) == 1
    for descriptor in opened:
        with pytest.raises(OSError, match="Bad file descriptor"):
            _ = original_fstat(descriptor)
    labels = {
        "reader": "read descriptor cleanup",
        "writer-lock": "writer lock descriptor cleanup",
        "temporary": "progress temporary cleanup",
        "payload": "payload descriptor ownership cleanup",
    }
    assert captured.value is source or captured.value.__cause__ is source
    assert getattr(source, "__notes__", None) == [
        f"{labels[site]} also failed: raw descriptor close receipt must be None"
    ]


@pytest.mark.parametrize("failure_type", [TypeError, AttributeError])
def test_writer_lock_open_unexpected_type_fault_is_typed(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    failure_type: type[Exception],
) -> None:
    """Unexpected OS open errors must not escape the lock admission boundary."""
    sidecar = _sidecar(tmp_path)
    expected_lock = Path(f"{sidecar.progress_path}.lock")
    failure = failure_type("injected writer lock open failure")

    def fail_lock_open(path: Path, flags: int, mode: int = 0o777) -> int:
        del flags, mode
        assert Path(path) == expected_lock
        raise failure

    with monkeypatch.context() as context:
        context.setattr(os, "open", fail_lock_open)
        with pytest.raises(
            ERROR, match="writer lock cannot be opened"
        ) as captured:
            _ = progress.write_atomic(sidecar)
    assert captured.value.__cause__ is failure
    assert not Path(sidecar.progress_path).exists()


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="POSIX directory durability requires a separately opened fd",
)
@pytest.mark.parametrize("publication", ["pointer", "checkpoint"])
@pytest.mark.parametrize("failure_type", [TypeError, AttributeError])
def test_durability_directory_open_unexpected_type_fault_keeps_commit(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    failure_type: type[Exception],
    publication: str,
) -> None:
    """A late directory-open failure retains the exact published path."""
    sidecar = _sidecar(tmp_path)
    checkpoint = b"checkpoint-state"
    candidate = _checkpointed(sidecar, checkpoint=checkpoint, partial=None)
    failure = failure_type("injected durability directory open failure")
    original_open = os.open
    directory_flag = cast("int", getattr(os, "O_DIRECTORY", 0))

    parent_opens = 0

    def fail_directory_open(path: Path, flags: int, mode: int = 0o777) -> int:
        nonlocal parent_opens
        if Path(path) == tmp_path and flags & directory_flag:
            parent_opens += 1
            if (
                publication != POINTER_READER_MEMBER
                or parent_opens == DURABILITY_DIRECTORY_OPEN_COUNT
            ):
                raise failure
        return original_open(path, flags, mode)

    with monkeypatch.context() as context:
        context.setattr(os, "open", fail_directory_open)
        if publication == "pointer":
            with pytest.raises(
                progress.ProgressSidecarDurabilityError
            ) as captured:
                _ = progress.write_atomic(sidecar)
        else:
            with pytest.raises(
                progress.ProgressSidecarDurabilityError
            ) as captured:
                _ = progress.write_checkpoint_generation(candidate, checkpoint)
    committed = (
        Path(sidecar.progress_path)
        if publication == "pointer"
        else Path(candidate.checkpoint_path or "")
    )
    assert captured.value.published_path == committed
    assert captured.value.__cause__ is failure
    assert committed.is_file()
    if publication == "checkpoint":
        assert not Path(sidecar.progress_path).exists()


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="POSIX directory sync requires a separately opened fd",
)
@pytest.mark.parametrize("failure_type", [TypeError, AttributeError])
@pytest.mark.parametrize("close_type", [ValueError, RuntimeError])
def test_durability_unexpected_sync_failure_precedes_close_failure(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    failure_type: type[Exception],
    close_type: type[Exception],
) -> None:
    """An atypical sync error stays primary over descriptor cleanup failure."""
    published = tmp_path / PROGRESS_NAME
    _ = published.write_bytes(b"committed state")
    primary = failure_type("injected directory sync failure")
    secondary = close_type("injected directory close failure")
    original_close = os.close
    closed: list[int] = []

    def fail_sync(descriptor: int) -> None:
        assert stat.S_ISDIR(os.fstat(descriptor).st_mode)
        raise primary

    def fail_close(descriptor: int) -> None:
        assert stat.S_ISDIR(os.fstat(descriptor).st_mode)
        closed.append(descriptor)
        _ = original_close(descriptor)
        raise secondary

    confirm = cast(
        "Callable[..., None]", vars(progress)["_confirm_publication_durability"]
    )
    with monkeypatch.context() as context:
        context.setattr(os, "fsync", fail_sync)
        context.setattr(os, "close", fail_close)
        with pytest.raises(progress.ProgressSidecarDurabilityError) as captured:
            confirm(published, context="progress sidecar")
    assert len(closed) == 1
    assert captured.value.published_path == published
    assert captured.value.__cause__ is primary
    assert getattr(primary, "__notes__", None) == [
        (
            "directory descriptor close also failed: injected directory "
            "close failure"
        )
    ]
    assert published.is_file()


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="POSIX directory sync requires a separately opened fd",
)
@pytest.mark.parametrize("failure_type", [TypeError, AttributeError])
def test_durability_unexpected_close_failure_preserves_commit(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    failure_type: type[Exception],
) -> None:
    """A completed sync plus atypical close exception remains committed."""
    published = tmp_path / PROGRESS_NAME
    _ = published.write_bytes(b"committed state")
    close_failure = failure_type("injected directory close failure")
    original_close = os.close

    def fail_close(descriptor: int) -> None:
        assert stat.S_ISDIR(os.fstat(descriptor).st_mode)
        _ = original_close(descriptor)
        raise close_failure

    confirm = cast(
        "Callable[..., None]", vars(progress)["_confirm_publication_durability"]
    )
    with monkeypatch.context() as context:
        context.setattr(os, "close", fail_close)
        with pytest.raises(progress.ProgressSidecarCommittedError) as captured:
            confirm(published, context="progress sidecar")
    assert not isinstance(
        captured.value, progress.ProgressSidecarDurabilityError
    )
    assert captured.value.published_path == published
    assert isinstance(captured.value.__cause__, OSError)
    assert captured.value.__cause__.__cause__ is close_failure
    assert published.is_file()


@pytest.mark.parametrize("phase", ["release", "close"])
@pytest.mark.parametrize("failure_type", [TypeError, AttributeError])
def test_writer_lock_unexpected_cleanup_exception_keeps_commit(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    phase: str,
    failure_type: type[Exception],
) -> None:
    """Atypical teardown errors cannot hide a durable published pointer."""
    sidecar = _sidecar(tmp_path)
    destination = Path(sidecar.progress_path)
    error = failure_type("injected writer lock teardown failure")
    method = (
        "_release_writer_lock"
        if phase == "release"
        else "_close_writer_lock_stream"
    )
    actual = cast("Callable[[object], None]", vars(progress)[method])

    def fail_after_actual_cleanup(subject: object) -> None:
        actual(subject)
        raise error

    with monkeypatch.context() as context:
        context.setattr(progress, method, fail_after_actual_cleanup)
        with pytest.raises(progress.ProgressSidecarCommittedError) as captured:
            _ = progress.write_atomic(sidecar)
    assert captured.value.published_path == destination
    assert captured.value.__cause__ is error
    assert progress.read(destination) == sidecar


@pytest.mark.parametrize("phase", ["release", "close"])
@pytest.mark.parametrize("failure_type", [TypeError, AttributeError])
def test_writer_lock_unexpected_teardown_exception_is_typed(
    failure_type: type[Exception], phase: str
) -> None:
    """The lock release and close adapters retype unexpected host faults."""
    failure = failure_type("injected writer lock teardown failure")

    def fail_release() -> None:
        raise failure

    class FailingLockStream:
        def close(self) -> None:
            raise failure

    release = cast(
        "Callable[[Callable[[], None]], None]",
        vars(progress)["_release_writer_lock"],
    )
    close = cast(
        "Callable[[object], None]", vars(progress)["_close_writer_lock_stream"]
    )
    if phase == "release":
        with pytest.raises(ERROR, match="writer lock cannot be") as captured:
            release(fail_release)
    else:
        with pytest.raises(ERROR, match="writer lock cannot be") as captured:
            close(FailingLockStream())
    assert captured.value.__cause__ is failure


class ForeignOpenedDescriptor:
    """Foreign descriptor whose coercion must never reach OS operations."""

    def __index__(self) -> int:
        """Reject attempts to coerce the foreign descriptor."""
        raise AssertionError("foreign descriptor coerced")


class ForeignIntegerDescriptor(int):
    """Foreign integer subclass is not an admitted native descriptor."""


@pytest.mark.parametrize(
    "receipt",
    [
        False,
        True,
        -1,
        1 << 63,
        ForeignOpenedDescriptor(),
        ForeignIntegerDescriptor(1),
    ],
    ids=["false", "true", "negative", "overflow", "foreign", "int-subclass"],
)
@pytest.mark.parametrize("source", ["pointer", "checkpoint"])
def test_progress_read_rejects_non_native_open_descriptors(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    receipt: object,
    source: str,
) -> None:
    """Unadmitted open receipts must not reach stat, stream, or close."""
    checkpoint = b"opaque-checkpoint-state"
    sidecar = _checkpointed(
        _sidecar(tmp_path), checkpoint=checkpoint, partial=None
    )
    destination = progress.write_checkpoint_generation(sidecar, checkpoint)
    requested = (
        destination
        if source == "pointer"
        else Path(sidecar.checkpoint_path or "")
    )
    calls = 0

    def forged_open(path: Path, flags: int) -> int:
        del flags
        nonlocal calls
        assert Path(path) == requested
        calls += 1
        return cast("int", receipt)

    def forbidden_descriptor_use(*args: object, **kwargs: object) -> None:
        del args, kwargs
        pytest.fail("unadmitted descriptor reached an OS primitive")

    with monkeypatch.context() as context:
        context.setattr(os, "open", forged_open)
        context.setattr(os, "fstat", forbidden_descriptor_use)
        context.setattr(os, "close", forbidden_descriptor_use)
        if source == "pointer":
            with pytest.raises(ERROR, match="native bounded integer"):
                _ = progress.read(destination)
        else:
            with pytest.raises(ERROR, match="native bounded integer"):
                _ = progress.read_checkpoint_generation(sidecar)
    assert calls == 1


@pytest.mark.parametrize(
    "receipt",
    [
        False,
        True,
        -1,
        1 << 63,
        ForeignOpenedDescriptor(),
        ForeignIntegerDescriptor(1),
    ],
    ids=["false", "true", "negative", "overflow", "foreign", "int-subclass"],
)
@pytest.mark.parametrize(
    "entrypoint", ["writer-lock", "stage-reader", "directory", "staged-owner"]
)
def test_progress_open_paths_reject_non_native_descriptors(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    receipt: object,
    entrypoint: str,
) -> None:
    """Raw OS descriptor boundaries require native C-int receipts first."""
    target = tmp_path / "owned-stage.tmp"
    if entrypoint == "stage-reader":
        _ = target.write_bytes(b"owned stage")
    calls = 0

    def forged_open(*args: object, **kwargs: object) -> int:
        nonlocal calls
        del args, kwargs
        calls += 1
        return cast("int", receipt)

    def forbidden_descriptor_use(*args: object, **kwargs: object) -> None:
        del args, kwargs
        pytest.fail("unadmitted descriptor reached an OS primitive")

    with monkeypatch.context() as context:
        context.setattr(os, "open", forged_open)
        context.setattr(os, "fstat", forbidden_descriptor_use)
        context.setattr(os, "close", forbidden_descriptor_use)
        methods = {
            "writer-lock": "_open_regular_writer_lock",
            "stage-reader": "_open_staged_reader",
            "directory": "_open_durability_directory",
            "staged-owner": "_temporary_descriptor_identity",
        }
        call = cast(
            "Callable[[object], object]",
            getattr(progress, methods[entrypoint]),
        )
        argument: object = (
            receipt
            if entrypoint == "staged-owner"
            else tmp_path
            if entrypoint == "directory"
            else target
        )
        with pytest.raises(ERROR, match="native bounded integer"):
            _ = call(argument)
    assert calls == (0 if entrypoint == "staged-owner" else 1)


@pytest.mark.parametrize("publisher", ["pointer", "checkpoint"])
@pytest.mark.parametrize(
    "receipt", [False, 1 << 63], ids=["boolean", "overflow"]
)
def test_publisher_rejects_non_native_staged_reader_descriptor(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    receipt: object,
    publisher: str,
) -> None:
    """A forged verification reader cannot authorize staged publication."""
    sidecar = _sidecar(tmp_path)
    checkpoint = b"opaque state"
    original_open = os.open
    substituted = 0

    def forged_stage_open(path: Path, flags: int, mode: int = 0o777) -> int:
        nonlocal substituted
        if Path(path).name.endswith(".tmp"):
            substituted += 1
            return cast("int", receipt)
        return original_open(path, flags, mode)

    with monkeypatch.context() as context:
        context.setattr(os, "open", forged_stage_open)
        if publisher == "pointer":
            with pytest.raises(ERROR, match="native bounded integer"):
                _ = progress.write_atomic(sidecar)
        else:
            checkpointed = _checkpointed(
                sidecar, checkpoint=checkpoint, partial=None
            )
            with pytest.raises(ERROR, match="native bounded integer"):
                _ = progress.write_checkpoint_generation(
                    checkpointed, checkpoint
                )
    assert substituted == 1
    assert not Path(sidecar.progress_path).exists()
    assert not list(tmp_path.glob("*.checkpoint.*"))


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="POSIX parent-directory durability is not performed on Windows",
)
@pytest.mark.parametrize("publisher", ["pointer", "checkpoint"])
def test_publication_retains_committed_path_on_non_native_directory_descriptor(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    publisher: str,
) -> None:
    """A forged directory-open receipt cannot certify committed durability."""
    sidecar = _sidecar(tmp_path)
    checkpoint = b"opaque state"
    original_open = os.open
    substituted = 0
    parent_opens = 0

    def forged_directory_open(path: Path, flags: int, mode: int = 0o777) -> int:
        nonlocal parent_opens, substituted
        directory_flag = cast("int", getattr(os, "O_DIRECTORY", 0))
        if Path(path) == tmp_path and flags & directory_flag:
            parent_opens += 1
            if (
                publisher != POINTER_READER_MEMBER
                or parent_opens == DURABILITY_DIRECTORY_OPEN_COUNT
            ):
                substituted += 1
                return False
        return original_open(path, flags, mode)

    with monkeypatch.context() as context:
        context.setattr(os, "open", forged_directory_open)
        if publisher == "pointer":
            with pytest.raises(
                progress.ProgressSidecarDurabilityError
            ) as error:
                _ = progress.write_atomic(sidecar)
        else:
            checkpointed = _checkpointed(
                sidecar, checkpoint=checkpoint, partial=None
            )
            with pytest.raises(
                progress.ProgressSidecarDurabilityError
            ) as error:
                _ = progress.write_checkpoint_generation(
                    checkpointed, checkpoint
                )
    assert substituted == 1
    committed = (
        Path(sidecar.progress_path)
        if publisher == "pointer"
        else Path(progress.checkpoint_path(sidecar.output_path, 1))
    )
    assert error.value.published_path == committed
    assert committed.exists()


@pytest.mark.parametrize("source", ["pointer", "checkpoint"])
@pytest.mark.parametrize("receipt_number", [1, 2, 3, 4])
def test_progress_read_rejects_foreign_descriptor_stat_receipts(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    source: str,
    receipt_number: int,
) -> None:
    """Only native descriptor metadata can admit a durable read at any phase."""
    checkpoint = b"opaque-checkpoint-state"
    sidecar = _checkpointed(
        _sidecar(tmp_path), checkpoint=checkpoint, partial=None
    )
    destination = progress.write_checkpoint_generation(sidecar, checkpoint)
    original_fstat = os.fstat
    receipts = 0

    class ForeignStat:
        def __getattr__(self, field: str) -> object:
            raise AssertionError(
                f"foreign descriptor metadata accessed: {field}"
            )

    def forged_fstat(descriptor: int) -> os.stat_result:
        nonlocal receipts
        receipts += 1
        if receipts == receipt_number:
            return cast("os.stat_result", cast("object", ForeignStat()))
        return original_fstat(descriptor)

    with monkeypatch.context() as context:
        context.setattr(os, "fstat", forged_fstat)
        if source == "pointer":
            with pytest.raises(ERROR, match=r"native os.stat_result"):
                _ = progress.read(destination)
        else:
            with pytest.raises(ERROR, match=r"native os.stat_result"):
                _ = progress.read_checkpoint_generation(sidecar)
    assert receipts == receipt_number
    assert destination.exists()


@pytest.mark.parametrize(
    ("source", "receipt_number"),
    [("pointer", index) for index in range(1, 4)]
    + [("checkpoint", index) for index in range(1, 6)],
)
def test_progress_read_rejects_foreign_path_stat_receipts(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    source: str,
    receipt_number: int,
) -> None:
    """Path metadata cannot impersonate a regular generation/pointer inode."""
    checkpoint = b"opaque-checkpoint-state"
    sidecar = _checkpointed(
        _sidecar(tmp_path), checkpoint=checkpoint, partial=None
    )
    destination = progress.write_checkpoint_generation(sidecar, checkpoint)
    observed_path = (
        destination
        if source == "pointer"
        else Path(sidecar.checkpoint_path or "")
    )
    original_stat = Path.stat
    receipts = 0

    class ForeignStat:
        def __getattr__(self, field: str) -> object:
            raise AssertionError(f"foreign path metadata accessed: {field}")

    def forged_stat(
        path: Path, *, follow_symlinks: bool = True
    ) -> os.stat_result:
        nonlocal receipts
        if path == observed_path:
            receipts += 1
            if receipts == receipt_number:
                return cast("os.stat_result", cast("object", ForeignStat()))
        return original_stat(path, follow_symlinks=follow_symlinks)

    with monkeypatch.context() as context:
        context.setattr(Path, "stat", forged_stat)
        if source == "pointer":
            with pytest.raises(ERROR, match=r"native os.stat_result"):
                _ = progress.read(destination)
        else:
            with pytest.raises(ERROR, match=r"native os.stat_result"):
                _ = progress.read_checkpoint_generation(sidecar)
    assert receipts == receipt_number
    assert destination.exists()


@pytest.mark.parametrize(
    "operation", ["progress", "checkpoint", "partial", "read"]
)
def test_public_progress_path_api_rejects_foreign_path_subclasses(
    tmp_path: Path,
    operation: str,
) -> None:
    """Foreign pathlib overrides must not execute during path admission."""

    class HostilePath(type(tmp_path)):
        @override
        def __str__(self) -> str:
            raise AssertionError("foreign pathlib string override executed")

        @override
        def stat(self, *args: object, **kwargs: object) -> os.stat_result:
            del args, kwargs
            raise AssertionError("foreign pathlib stat override executed")

    source = HostilePath(tmp_path / "not-published.malbolge")
    expected = (
        "read path must use pathlib Path"
        if operation == "read"
        else "output path"
    )
    if operation == "progress":
        with pytest.raises(ERROR, match=expected):
            _ = progress.progress_path(source)
    elif operation == "checkpoint":
        with pytest.raises(ERROR, match=expected):
            _ = progress.checkpoint_path(source, 1)
    elif operation == "partial":
        with pytest.raises(ERROR, match=expected):
            _ = progress.partial_path(source, 1)
    else:
        with pytest.raises(ERROR, match=expected):
            _ = progress.read(source)
    assert not tuple(tmp_path.glob("not-published.malbolge*"))


def test_read_permits_relocated_snapshot_when_bytes_match(
    tmp_path: Path,
) -> None:
    """Direct reads permit copied snapshots without changing original paths."""
    destination = progress.write_atomic(_sidecar(tmp_path))
    relocated = tmp_path / "relocated-progress.json"
    _ = relocated.write_bytes(destination.read_bytes())

    assert progress.read(relocated).progress_path == str(destination)
    assert progress.read(destination).progress_path == str(destination)


def test_cli_rejects_relocated_checkpoint_pointer_before_extraction(
    tmp_path: Path,
) -> None:
    """Verified state extraction requires the sidecar's declared location."""
    checkpointed = _checkpointed(_sidecar(tmp_path), partial=None)
    state = b"stable-resume-state"
    checkpoint = progress.encode_portable_checkpoint(
        _resume_identity(),
        _checkpoint_position(checkpointed),
        TYPED_IR_CRASH_CODEC,
        payload=state,
    )
    durable = _with_checkpoint_bytes(checkpointed, checkpoint)
    destination = progress.write_checkpoint_generation(durable, checkpoint)
    relocated = tmp_path / "copied-checkpoint-progress.json"
    _ = relocated.write_bytes(destination.read_bytes())

    assert progress.read(relocated) == durable
    assert progress.__file__ is not None
    observed = sp.run(
        [
            sys.executable,
            progress.__file__,
            "--extract-checkpoint",
            TYPED_IR_CRASH_CODEC,
            str(relocated),
        ],
        capture_output=True,
        check=False,
        env=_subprocess_environment(),
        shell=False,
        timeout=30,
    )
    assert observed.returncode != 0
    expected_diagnostic = b"location does not match"
    assert observed.stdout == EMPTY_PAYLOAD
    assert expected_diagnostic in observed.stderr


@pytest.mark.parametrize("mode", ["inspect", "info", "follow"])
def test_cli_rejects_relocated_pointer_for_all_read_modes(
    mode: str,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Operator inspection and follow require the canonical pointer path."""
    destination = progress.write_atomic(_sidecar(tmp_path))
    relocated = tmp_path / "detached-pointer.json"
    _ = relocated.write_bytes(destination.read_bytes())
    args = {
        "inspect": [],
        "info": ["--checkpoint-info"],
        "follow": ["--follow"],
    }[mode]
    assert progress.main([*args, str(relocated)]) == 1
    captured = capsys.readouterr()
    assert not captured.out
    expected_diagnostic = "location does not match"
    assert expected_diagnostic in captured.err


def test_cli_accepts_relative_path_to_same_canonical_pointer(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """An equivalent relative path is not a relocated operator pointer."""
    checkpointed = _checkpointed(_sidecar(tmp_path), partial=None)
    state = b"relative-path-state"
    checkpoint = progress.encode_portable_checkpoint(
        _resume_identity(),
        _checkpoint_position(checkpointed),
        TYPED_IR_CRASH_CODEC,
        payload=state,
    )
    durable = _with_checkpoint_bytes(checkpointed, checkpoint)
    destination = progress.write_checkpoint_generation(durable, checkpoint)
    (tmp_path / "nested").mkdir()
    monkeypatch.chdir(tmp_path)
    candidates = (
        Path(destination.name),
        Path("nested") / ".." / destination.name,
    )
    expected_field = "state_codec="
    for candidate in candidates:
        assert progress.main(["--checkpoint-info", str(candidate)]) == 0
        output = capsys.readouterr()
        assert expected_field in output.out
        assert not output.err


def test_read_wraps_missing_storage_as_sidecar_error(tmp_path: Path) -> None:
    """Direct reads keep missing storage inside the stable error boundary."""
    missing = tmp_path / PROGRESS_NAME
    with pytest.raises(ERROR, match="progress sidecar is unavailable"):
        _ = progress.read(missing)


def _make_named_pipe(path: Path) -> None:
    """Create a POSIX FIFO for filesystem entry-type regressions."""
    if os.name == progress.WINDOWS_PLATFORM:
        pytest.skip("named pipes need POSIX mkfifo")
    # The POSIX-only function is absent from the cross-platform os stubs.
    make_fifo = cast("Callable[[Path], None]", vars(os)["mkfifo"])
    make_fifo(path)


def test_read_rejects_named_pipe_progress_file(tmp_path: Path) -> None:
    """A FIFO at the canonical sidecar path must not block inspection."""
    destination = Path(_sidecar(tmp_path).progress_path)
    _make_named_pipe(destination)
    with pytest.raises(ERROR, match="progress sidecar must be a regular file"):
        _ = progress.read(destination)


@pytest.mark.parametrize(
    ("bad_segment", "expected"),
    [
        ("\x00", "contains an embedded NUL"),
        ("\ud800", "cannot be encoded for filesystem access"),
    ],
)
def test_read_rejects_unrepresentable_filesystem_path(
    bad_segment: str,
    expected: str,
    tmp_path: Path,
) -> None:
    """Host-invalid pathnames remain inside the stable sidecar error type."""
    destination = tmp_path / f"invalid{bad_segment}.progress.json"
    with pytest.raises(ERROR, match=expected):
        _ = progress.read(destination)


@pytest.mark.parametrize(
    ("bad_segment", "expected"),
    [
        ("\x00", "contains an embedded NUL"),
        ("\ud800", "cannot be encoded for filesystem access"),
    ],
)
def test_path_helpers_reject_unrepresentable_output(
    bad_segment: str,
    expected: str,
    tmp_path: Path,
) -> None:
    """Every canonical path helper rejects impossible host filenames."""
    output = f"{tmp_path / "program.malbolge"}{bad_segment}"
    with pytest.raises(ERROR, match=expected):
        _ = progress.progress_path(output)
    with pytest.raises(ERROR, match=expected):
        _ = progress.checkpoint_path(output, 1)
    with pytest.raises(ERROR, match=expected):
        _ = progress.partial_path(Path(output), 1)


@pytest.mark.parametrize("bad_segment", ["\x00", "\ud800"])
def test_write_atomic_rejects_unrepresentable_output_before_side_effects(
    bad_segment: str,
    tmp_path: Path,
) -> None:
    """Malformed output names cannot create a lock or canonical pointer."""
    original = _sidecar(tmp_path)
    output = f"{original.output_path}{bad_segment}"
    candidate = replace(
        original,
        output_path=output,
        progress_path=f"{output}.progress.json",
    )
    with pytest.raises(ERROR, match="output path"):
        _ = progress.write_atomic(candidate)
    assert not Path(original.progress_path).exists()
    assert not Path(f"{original.progress_path}.lock").exists()


def test_sidecar_round_trips_posix_non_utf8_filename(tmp_path: Path) -> None:
    """Surrogateescaped host bytes name durable state without aliasing paths."""
    if os.name == progress.WINDOWS_PLATFORM:
        pytest.skip("byte-escaped filenames require POSIX")
    escaped = os.fsdecode(bytes((255,)))
    assert os.fsencode(escaped) == bytes((255,))
    output = tmp_path / f"guest{escaped}.malbolge"
    assert progress.progress_path(output) == Path(f"{output}.progress.json")
    assert progress.checkpoint_path(output, 1).name.endswith(
        ".checkpoint.00000000000000000001"
    )
    assert progress.partial_path(output, 1).name.endswith(
        ".partial.00000000000000000001"
    )
    original = _sidecar(tmp_path)
    sidecar = replace(
        original,
        output_path=str(output),
        progress_path=str(progress.progress_path(output)),
    )
    destination = progress.write_atomic(sidecar)
    assert destination.exists()
    assert progress.read(destination) == sidecar
    assert os.fsencode(destination).endswith(b".progress.json")


def test_posix_byte_path_checkpoint_and_cli_recovery(tmp_path: Path) -> None:
    """Byte paths survive checkpoint and CLI extraction."""
    if os.name == progress.WINDOWS_PLATFORM:
        pytest.skip("byte-escaped filenames require POSIX")
    output = tmp_path / f"compiled{os.fsdecode(bytes((255,)))}.malbolge"
    sidecar = replace(
        _sidecar(tmp_path),
        output_path=str(output),
        progress_path=str(progress.progress_path(output)),
    )
    checkpointed = _checkpointed(sidecar, partial=b"partial-guest-bytes")
    state = b"resume-state\x00\xff"
    checkpoint = progress.encode_portable_checkpoint(
        _resume_identity(),
        _checkpoint_position(checkpointed),
        TYPED_IR_CRASH_CODEC,
        payload=state,
    )
    durable = _with_checkpoint_bytes(checkpointed, checkpoint)
    destination = progress.write_checkpoint_generation(
        durable, checkpoint, b"partial-guest-bytes"
    )
    restored = progress.read(destination)
    assert restored == durable
    assert progress.read_portable_checkpoint_generation(
        restored, TYPED_IR_CRASH_CODEC
    ) == (state, b"partial-guest-bytes")
    assert Path(restored.checkpoint_path or "").read_bytes() == checkpoint
    assert progress.__file__ is not None
    completed = sp.run(
        [
            sys.executable,
            progress.__file__,
            "--extract-checkpoint",
            TYPED_IR_CRASH_CODEC,
            str(destination),
        ],
        check=False,
        capture_output=True,
        env=_subprocess_environment(),
        shell=False,
        timeout=30,
    )
    assert completed.returncode == 0, completed.stderr.decode(errors="replace")
    assert completed.stdout == state
    assert not completed.stderr


def test_progress_read_rejects_fifo_swapped_during_open(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Path-type admission cannot authorize a later substituted FIFO."""
    if os.name == progress.WINDOWS_PLATFORM:
        pytest.skip("nonblocking file opens are POSIX-only")
    destination = progress.write_atomic(_sidecar(tmp_path))
    original_open = os.open

    def swap_then_open(path: Path, flags: int) -> int:
        assert Path(path) == destination
        assert flags & vars(os)["O_NONBLOCK"]
        destination.unlink()
        _make_named_pipe(destination)
        return original_open(path, flags)

    with monkeypatch.context() as context:
        context.setattr(os, "open", swap_then_open)
        with pytest.raises(ERROR, match="must be a regular file"):
            _ = progress.read(destination)


def test_progress_read_rejects_leaf_symlink_swapped_during_open(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """No-follow descriptor admission rejects a later leaf symlink."""
    if not hasattr(os, "O_NOFOLLOW"):
        pytest.skip("this host cannot atomically reject leaf symlinks")
    destination = progress.write_atomic(_sidecar(tmp_path))
    foreign = tmp_path / "foreign-progress"
    _ = foreign.write_bytes(destination.read_bytes())
    original_open = os.open

    def swap_then_open(path: Path, flags: int) -> int:
        assert Path(path) == destination
        assert flags & vars(os)["O_NOFOLLOW"]
        destination.unlink()
        destination.symlink_to(foreign)
        return original_open(path, flags)

    with monkeypatch.context() as context:
        context.setattr(os, "open", swap_then_open)
        with pytest.raises(ERROR, match="progress sidecar is unavailable"):
            _ = progress.read(destination)


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="Replacing or unlinking an open file requires POSIX semantics",
)
def test_read_rejects_regular_file_replaced_after_open(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Even byte-identical regular inode substitution invalidates admission."""
    destination = progress.write_atomic(_sidecar(tmp_path))
    replacement = tmp_path / "replacement-progress.json"
    _ = replacement.write_bytes(destination.read_bytes())
    original_open = os.open
    opened: list[int] = []

    def swap_after_open(path: Path, flags: int) -> int:
        descriptor = original_open(path, flags)
        opened.append(descriptor)
        _ = replacement.replace(destination)
        return descriptor

    with monkeypatch.context() as context:
        context.setattr(os, "open", swap_after_open)
        with pytest.raises(ERROR, match="path changed during file open"):
            _ = progress.read(destination)

    assert len(opened) == 1
    with pytest.raises(OSError, match="Bad file descriptor"):
        _ = os.fstat(opened[0])


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="Replacing or unlinking an open file requires POSIX semantics",
)
def test_checkpoint_read_rejects_detachment_after_open(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Removed checkpoint pathname cannot authorize its detached descriptor."""
    checkpoint = b"checkpoint-state-v1"
    sidecar = _checkpointed(
        _sidecar(tmp_path), checkpoint=checkpoint, partial=None
    )
    _ = progress.write_checkpoint_generation(sidecar, checkpoint)
    destination = Path(sidecar.checkpoint_path or "")
    original_open = os.open
    opened: list[int] = []

    def detach_after_open(path: Path, flags: int) -> int:
        descriptor = original_open(path, flags)
        opened.append(descriptor)
        destination.unlink()
        return descriptor

    with monkeypatch.context() as context:
        context.setattr(os, "open", detach_after_open)
        with pytest.raises(ERROR, match="path identity cannot be verified"):
            _ = progress.read_checkpoint_generation(sidecar)

    assert len(opened) == 1
    with pytest.raises(OSError, match="Bad file descriptor"):
        _ = os.fstat(opened[0])


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="Directory rename and symlink substitution require POSIX semantics",
)
def test_read_rejects_parent_link_swapped_during_file_open(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A redirected parent cannot pass matching descriptor/inode admission."""
    work = tmp_path / "work"
    work.mkdir()
    foreign = tmp_path / "foreign"
    foreign.mkdir()
    moved = tmp_path / "original-work"
    destination = progress.write_atomic(_sidecar(work))
    _ = (foreign / destination.name).write_bytes(destination.read_bytes())
    actual_open = os.open
    opened: list[int] = []

    def redirect_parent_on_open(path: Path, flags: int) -> int:
        assert Path(path) == destination
        _ = work.rename(moved)
        work.symlink_to(foreign, target_is_directory=True)
        descriptor = actual_open(path, flags)
        opened.append(descriptor)
        return descriptor

    with monkeypatch.context() as context:
        context.setattr(os, "open", redirect_parent_on_open)
        with pytest.raises(ERROR, match="progress sidecar path is linked"):
            _ = progress.read(destination)

    assert len(opened) == 1
    with pytest.raises(OSError, match="Bad file descriptor"):
        _ = os.fstat(opened[0])


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="Directory rename and symlink substitution require POSIX semantics",
)
def test_checkpoint_read_rejects_parent_link_swapped_during_file_open(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Immutable checkpoint admission also excludes switched parent links."""
    work = tmp_path / "work"
    work.mkdir()
    foreign = tmp_path / "foreign"
    foreign.mkdir()
    checkpoint = b"immutable-checkpoint-state"
    sidecar = _checkpointed(_sidecar(work), checkpoint=checkpoint, partial=None)
    _ = progress.write_checkpoint_generation(sidecar, checkpoint)
    destination = Path(sidecar.checkpoint_path or "")
    _ = (foreign / destination.name).write_bytes(checkpoint)
    actual_open = os.open
    opened: list[int] = []

    def redirect_parent_on_open(path: Path, flags: int) -> int:
        assert Path(path) == destination
        _ = work.rename(tmp_path / "original-work")
        work.symlink_to(foreign, target_is_directory=True)
        descriptor = actual_open(path, flags)
        opened.append(descriptor)
        return descriptor

    with monkeypatch.context() as context:
        context.setattr(os, "open", redirect_parent_on_open)
        with pytest.raises(ERROR, match="checkpoint payload path is linked"):
            _ = progress.read_checkpoint_generation(sidecar)

    assert len(opened) == 1
    with pytest.raises(OSError, match="Bad file descriptor"):
        _ = os.fstat(opened[0])


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="Replacing a file during an open stream requires POSIX semantics",
)
def test_progress_read_rejects_pointer_replaced_during_stream_read(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Even byte-identical pointer swaps during reading fail closed."""
    destination = progress.write_atomic(_sidecar(tmp_path))
    replacement = tmp_path / "replacement-progress.json"
    _ = replacement.write_bytes(destination.read_bytes())
    opened: list[int] = []
    binary_mode = "rb"

    def swap_after_read(
        descriptor: int, mode: str, *, closefd: bool
    ) -> SwappingReadStream:
        assert mode == binary_mode
        assert closefd
        opened.append(descriptor)
        return SwappingReadStream(descriptor, destination, replacement)

    with monkeypatch.context() as context:
        context.setattr(progress, "FileIO", swap_after_read)
        with pytest.raises(ERROR, match="path changed during file read"):
            _ = progress.read(destination)

    assert len(opened) == 1
    with pytest.raises(OSError, match="Bad file descriptor"):
        _ = os.fstat(opened[0])


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="Replacing a file during an open stream requires POSIX semantics",
)
def test_checkpoint_read_rejects_member_replaced_during_stream_read(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Immutable generation readers also verify identity after reading."""
    checkpoint = b"checkpoint-state-v1"
    sidecar = _checkpointed(
        _sidecar(tmp_path), checkpoint=checkpoint, partial=None
    )
    _ = progress.write_checkpoint_generation(sidecar, checkpoint)
    destination = Path(sidecar.checkpoint_path or "")
    replacement = tmp_path / "replacement-checkpoint"
    _ = replacement.write_bytes(checkpoint)
    opened: list[int] = []
    binary_mode = "rb"

    def swap_after_read(
        descriptor: int, mode: str, *, closefd: bool
    ) -> SwappingReadStream:
        assert mode == binary_mode
        assert closefd
        opened.append(descriptor)
        return SwappingReadStream(descriptor, destination, replacement)

    with monkeypatch.context() as context:
        context.setattr(progress, "FileIO", swap_after_read)
        with pytest.raises(ERROR, match="path changed during file read"):
            _ = progress.read_checkpoint_generation(sidecar)

    assert len(opened) == 1
    with pytest.raises(OSError, match="Bad file descriptor"):
        _ = os.fstat(opened[0])


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="Directory rename and symlink substitution require POSIX semantics",
)
def test_progress_read_rejects_parent_link_swapped_after_stream_read(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Post-read admission rejects a newly redirecting parent component."""
    work = tmp_path / "work"
    work.mkdir()
    foreign = tmp_path / "foreign"
    foreign.mkdir()
    destination = progress.write_atomic(_sidecar(work))
    _ = (foreign / destination.name).write_bytes(destination.read_bytes())
    verifier_name = "_verify_opened_read_identity"
    original_verify = cast("Callable[..., None]", vars(progress)[verifier_name])
    opened: list[int] = []
    post_read_phase = "file read"

    def swap_before_postread_verification(
        path: Path,
        descriptor: int,
        context: str,
        *,
        phase: str = "file open",
    ) -> None:
        """Replace the directory after stream reading, before revalidation."""
        if phase == post_read_phase:
            opened.append(descriptor)
            _ = work.rename(tmp_path / "original-work")
            work.symlink_to(foreign, target_is_directory=True)
        original_verify(path, descriptor, context, phase=phase)

    monkeypatch.setattr(
        progress, verifier_name, swap_before_postread_verification
    )
    with pytest.raises(ERROR, match="progress sidecar path is linked"):
        _ = progress.read(destination)
    assert len(opened) == 1
    with pytest.raises(OSError, match="Bad file descriptor"):
        _ = os.fstat(opened[0])


def _assert_in_place_read_mutation_rejected(
    destination: Path,
    reader: Callable[[], object],
    context_name: str,
    *,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Assert both stale-read rejection and raw descriptor cleanup."""
    opened: list[int] = []
    binary_mode = "rb"

    def mutate_after_read(
        descriptor: int, mode: str, *, closefd: bool
    ) -> MutatingReadStream:
        assert mode == binary_mode
        assert closefd
        opened.append(descriptor)
        return MutatingReadStream(descriptor, destination)

    with monkeypatch.context() as context:
        context.setattr(progress, "FileIO", mutate_after_read)
        with pytest.raises(ERROR, match=f"{context_name} contents changed"):
            _ = reader()
    assert len(opened) == 1
    with pytest.raises(OSError, match="Bad file descriptor"):
        _ = os.fstat(opened[0])


def test_progress_read_rejects_in_place_modified_inode(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A rewritten progress file is rejected despite unchanged inode."""
    destination = progress.write_atomic(_sidecar(tmp_path))

    def read_progress() -> object:
        return progress.read(destination)

    _assert_in_place_read_mutation_rejected(
        destination, read_progress, "progress sidecar", monkeypatch=monkeypatch
    )


def test_checkpoint_read_rejects_in_place_modified_inode(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A rewritten checkpoint member is rejected despite unchanged inode."""
    checkpoint = b"immutable-checkpoint-state"
    sidecar = _checkpointed(
        _sidecar(tmp_path), checkpoint=checkpoint, partial=None
    )
    _ = progress.write_checkpoint_generation(sidecar, checkpoint)
    destination = Path(sidecar.checkpoint_path or "")

    def read_checkpoint() -> object:
        return progress.read_checkpoint_generation(sidecar)

    _assert_in_place_read_mutation_rejected(
        destination,
        read_checkpoint,
        "checkpoint payload",
        monkeypatch=monkeypatch,
    )


@pytest.mark.parametrize(
    "member", [POINTER_READER_MEMBER, CHECKPOINT_READER_MEMBER]
)
def test_durable_reader_rejects_close_callback_rewriting_same_inode(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    member: str,
) -> None:
    """A close callback cannot certify stale data after rewriting the inode."""
    checkpoint = b"durable-close-rewrite"
    sidecar = _checkpointed(
        _sidecar(tmp_path), checkpoint=checkpoint, partial=None
    )
    _ = progress.write_checkpoint_generation(sidecar, checkpoint)
    destination = Path(
        sidecar.progress_path
        if member == POINTER_READER_MEMBER
        else sidecar.checkpoint_path or ""
    )
    opened: list[int] = []
    rewritten: list[bool] = []

    @final
    class RewriteOnClose:
        def __init__(self, descriptor: int) -> None:
            self.descriptor = descriptor

        def read(self, size: int = -1) -> bytes:
            return os.read(self.descriptor, size)

        def close(self) -> None:
            os.close(self.descriptor)
            before = destination.stat()
            source = destination.read_bytes()
            _ = destination.write_bytes(b"X" * len(source))
            os.utime(
                destination,
                ns=(before.st_atime_ns, before.st_mtime_ns),
            )
            after = destination.stat()
            assert after.st_ino == before.st_ino
            assert after.st_size == before.st_size
            assert after.st_mtime_ns == before.st_mtime_ns
            rewritten.append(True)

    def reader(descriptor: int, mode: str, *, closefd: bool) -> RewriteOnClose:
        assert (mode, closefd) == ("rb", True)
        opened.append(descriptor)
        return RewriteOnClose(descriptor)

    with monkeypatch.context() as context:
        context.setattr(progress, "FileIO", reader)
        with pytest.raises(ERROR, match="contents changed after stream close"):
            _ = _read_selected_progress_member(sidecar, member)
    assert rewritten == [True]
    assert len(opened) == 1
    with pytest.raises(OSError, match="Bad file descriptor"):
        _ = os.fstat(opened[0])


@pytest.mark.parametrize(
    "member", [POINTER_READER_MEMBER, CHECKPOINT_READER_MEMBER]
)
@pytest.mark.parametrize(
    "case",
    [
        (True, "contents changed after stream close"),
        (False, "path unavailable after stream close"),
    ],
    ids=["replace", "unlink"],
)
def test_durable_reader_rejects_close_callback_path_change(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    member: str,
    *,
    case: tuple[bool, str],
) -> None:
    """A close callback cannot certify a replaced or detached read path."""
    checkpoint = b"durable-close-identity"
    sidecar = _checkpointed(
        _sidecar(tmp_path), checkpoint=checkpoint, partial=None
    )
    _ = progress.write_checkpoint_generation(sidecar, checkpoint)
    destination = Path(
        sidecar.progress_path
        if member == POINTER_READER_MEMBER
        else sidecar.checkpoint_path or ""
    )
    replacement = tmp_path / "read-close-replacement"
    _ = replacement.write_bytes(destination.read_bytes())
    replace_path, expected = case
    opened: list[int] = []

    def reader(
        descriptor: int, mode: str, *, closefd: bool
    ) -> CloseChangingReadStream:
        assert (mode, closefd) == ("rb", True)
        opened.append(descriptor)
        return CloseChangingReadStream(
            descriptor, destination, replacement, replace_path
        )

    with monkeypatch.context() as context:
        context.setattr(progress, "FileIO", reader)
        with pytest.raises(ERROR, match=expected):
            _ = _read_selected_progress_member(sidecar, member)
    assert len(opened) == 1
    with pytest.raises(OSError, match="Bad file descriptor"):
        _ = os.fstat(opened[0])


def test_progress_read_closes_descriptor_after_type_rejection(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A rejected open descriptor cannot leak into subsequent recovery."""
    destination = progress.write_atomic(_sidecar(tmp_path))
    original_open = os.open
    original_is_regular = stat.S_ISREG
    opened: list[int] = []
    checks = 0

    def capture_open(path: Path, flags: int) -> int:
        descriptor = original_open(path, flags)
        opened.append(descriptor)
        return descriptor

    def reject_opened_type(mode: int) -> bool:
        nonlocal checks
        checks += 1
        if checks > 1:
            return False
        return original_is_regular(mode)

    with monkeypatch.context() as context:
        context.setattr(os, "open", capture_open)
        context.setattr(stat, "S_ISREG", reject_opened_type)
        with pytest.raises(ERROR, match="must be a regular file"):
            _ = progress.read(destination)

    assert len(opened) == 1
    with pytest.raises(OSError, match="Bad file descriptor"):
        _ = os.fstat(opened[0])


def test_progress_read_closes_descriptor_on_stream_open_failure(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A failed stream conversion retains its error and closes the raw fd."""
    destination = progress.write_atomic(_sidecar(tmp_path))
    observed: list[int] = []
    failure = "injected read stream failure"
    binary_mode = "rb"

    def fail_stream(descriptor: int, mode: str, *, closefd: bool) -> None:
        assert mode == binary_mode
        assert closefd
        observed.append(descriptor)
        raise OSError(failure)

    with monkeypatch.context() as context:
        context.setattr(progress, "FileIO", fail_stream)
        with pytest.raises(ERROR, match="progress sidecar is unavailable"):
            _ = progress.read(destination)

    assert len(observed) == 1
    with pytest.raises(OSError, match="Bad file descriptor"):
        _ = os.fstat(observed[0])


@pytest.mark.parametrize(
    "close_type",
    [OSError, ValueError, RuntimeError, TypeError, AttributeError],
    ids=[
        "os-error",
        "value-error",
        "runtime-error",
        "type-error",
        "attribute-error",
    ],
)
def test_progress_read_preserves_stream_failure_before_close_failure(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    close_type: type[Exception],
) -> None:
    """A failing raw-descriptor close cannot replace the read-open failure."""
    destination = progress.write_atomic(_sidecar(tmp_path))
    open_failure = "injected read stream failure"
    close_failure = "injected descriptor cleanup failure"
    actual_close = os.close

    def fail_stream(descriptor: int, mode: str, *, closefd: bool) -> None:
        del descriptor, mode, closefd
        raise OSError(open_failure)

    def fail_close(descriptor: int) -> None:
        actual_close(descriptor)
        raise close_type(close_failure)

    with monkeypatch.context() as context:
        context.setattr(progress, "FileIO", fail_stream)
        context.setattr(os, "close", fail_close)
        with pytest.raises(
            ERROR, match="progress sidecar is unavailable"
        ) as captured:
            _ = progress.read(destination)

    primary = captured.value.__context__
    assert isinstance(primary, OSError)
    assert str(primary) == open_failure
    assert getattr(primary, "__notes__", None) == [
        f"read descriptor cleanup also failed: {close_failure}"
    ]


@pytest.mark.parametrize(
    "close_type",
    [ValueError, RuntimeError, TypeError, AttributeError],
    ids=["value-error", "runtime-error", "type-error", "attribute-error"],
)
def test_read_stream_open_retains_primary_when_raw_cleanup_is_non_oserror(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    close_type: type[Exception],
) -> None:
    """Read stream construction remains primary over unusual fd cleanup."""
    destination = progress.write_atomic(_sidecar(tmp_path))
    read_failure = "injected read stream construction failure"
    close_failure = "injected non-OS read descriptor close failure"
    actual_close = os.close
    opened: list[int] = []
    closed: list[int] = []
    binary_mode = "rb"

    def fail_stream(descriptor: int, mode: str, *, closefd: bool) -> None:
        assert (mode, closefd) == (binary_mode, True)
        opened.append(descriptor)
        raise ValueError(read_failure)

    def fail_close(descriptor: int) -> None:
        closed.append(descriptor)
        actual_close(descriptor)
        raise close_type(close_failure)

    with monkeypatch.context() as context:
        context.setattr(progress, "FileIO", fail_stream)
        context.setattr(os, "close", fail_close)
        with pytest.raises(ValueError, match=read_failure) as captured:
            _ = progress.read(destination)
    assert opened == closed
    assert getattr(captured.value, "__notes__", None) == [
        f"read descriptor cleanup also failed: {close_failure}"
    ]
    with pytest.raises(OSError, match="Bad file descriptor"):
        _ = os.fstat(opened[0])


def test_read_preserves_primary_read_failure_before_stream_close(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A failed stream close never hides the original read error."""
    destination = progress.write_atomic(_sidecar(tmp_path))
    read_failure = "injected read failure"
    close_failure = "injected read stream close failure"
    opened: list[int] = []
    binary_mode = "rb"

    def fail_read_stream(
        descriptor: int, mode: str, *, closefd: bool
    ) -> FailingReadStream:
        assert mode == binary_mode
        assert closefd
        opened.append(descriptor)
        return FailingReadStream(
            descriptor=descriptor,
            payload=b"unused",
            close_failure=close_failure,
            read_failure=read_failure,
        )

    with monkeypatch.context() as context:
        context.setattr(progress, "FileIO", fail_read_stream)
        with pytest.raises(
            ERROR, match="progress sidecar is unavailable"
        ) as caught:
            _ = progress.read(destination)

    primary = caught.value.__context__
    assert isinstance(primary, OSError)
    assert str(primary) == read_failure
    assert getattr(primary, "__notes__", None) == [
        f"read stream close also failed: {close_failure}"
    ]
    assert len(opened) == 1
    with pytest.raises(OSError, match="Bad file descriptor"):
        _ = os.fstat(opened[0])


@pytest.mark.parametrize(
    "close_type",
    [ValueError, RuntimeError],
    ids=["value-error", "runtime-error"],
)
def test_read_non_os_close_keeps_primary_read_error(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    close_type: type[Exception],
) -> None:
    """A non-OS read-stream close error cannot mask the earlier read error."""
    destination = progress.write_atomic(_sidecar(tmp_path))
    read_failure = "injected primary read failure"
    close_failure = "injected non-OS read stream close failure"
    binary_mode = "rb"
    opened: list[int] = []

    class UnexpectedCloseStream(FailingReadStream):
        @override
        def close(self) -> None:
            os.close(self.descriptor)
            raise close_type(self.close_failure)

    def fail_stream(
        descriptor: int, mode: str, *, closefd: bool
    ) -> UnexpectedCloseStream:
        assert mode == binary_mode
        assert closefd
        opened.append(descriptor)
        return UnexpectedCloseStream(
            descriptor=descriptor,
            payload=b"unused",
            close_failure=close_failure,
            read_failure=read_failure,
        )

    with monkeypatch.context() as context:
        context.setattr(progress, "FileIO", fail_stream)
        with pytest.raises(
            ERROR, match="progress sidecar is unavailable"
        ) as captured:
            _ = progress.read(destination)
    primary = captured.value.__context__
    assert isinstance(primary, OSError)
    assert str(primary) == read_failure
    assert getattr(primary, "__notes__", None) == [
        f"read stream close also failed: {close_failure}"
    ]
    assert len(opened) == 1
    with pytest.raises(OSError, match="Bad file descriptor"):
        _ = os.fstat(opened[0])


def test_checkpoint_payload_read_retains_failure_before_stream_close(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Immutable generation reads preserve primary errors during cleanup."""
    checkpoint = b"resume-bytes"
    sidecar = _checkpointed(
        _sidecar(tmp_path), checkpoint=checkpoint, partial=None
    )
    _ = progress.write_checkpoint_generation(sidecar, checkpoint)
    read_failure = "injected immutable read failure"
    close_failure = "injected immutable read stream close failure"
    opened: list[int] = []
    binary_mode = "rb"

    def fail_stream(
        descriptor: int, mode: str, *, closefd: bool
    ) -> FailingReadStream:
        assert mode == binary_mode
        assert closefd
        opened.append(descriptor)
        return FailingReadStream(
            descriptor=descriptor,
            payload=b"unused",
            close_failure=close_failure,
            read_failure=read_failure,
        )

    with monkeypatch.context() as context:
        context.setattr(progress, "FileIO", fail_stream)
        with pytest.raises(
            ERROR, match="checkpoint payload is unavailable"
        ) as caught:
            _ = progress.read_checkpoint_generation(sidecar)

    primary = caught.value.__context__
    assert isinstance(primary, OSError)
    assert str(primary) == read_failure
    assert getattr(primary, "__notes__", None) == [
        f"read stream close also failed: {close_failure}"
    ]
    assert len(opened) == 1
    with pytest.raises(OSError, match="Bad file descriptor"):
        _ = os.fstat(opened[0])


@pytest.mark.parametrize("close_type", [OSError, ValueError, RuntimeError])
def test_read_reports_stream_close_failure_after_valid_payload(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    close_type: type[Exception],
) -> None:
    """A close-only failure never publishes a trusted read result."""
    sidecar = _sidecar(tmp_path)
    destination = progress.write_atomic(sidecar)
    close_failure = "injected successful read close failure"
    opened: list[int] = []
    binary_mode = "rb"

    class FailingCloseStream(FailingReadStream):
        @override
        def close(self) -> None:
            os.close(self.descriptor)
            raise close_type(self.close_failure)

    def fail_read_stream(
        descriptor: int, mode: str, *, closefd: bool
    ) -> FailingCloseStream:
        assert mode == binary_mode
        assert closefd
        opened.append(descriptor)
        return FailingCloseStream(
            descriptor=descriptor,
            payload=progress.encode(sidecar),
            close_failure=close_failure,
        )

    with monkeypatch.context() as context:
        context.setattr(progress, "FileIO", fail_read_stream)
        with pytest.raises(ERROR, match=close_failure):
            _ = progress.read(destination)

    assert len(opened) == 1
    with pytest.raises(OSError, match="Bad file descriptor"):
        _ = os.fstat(opened[0])


@pytest.mark.parametrize("close_type", [ValueError, RuntimeError])
def test_checkpoint_read_reports_unexpected_stream_close_failure(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    close_type: type[Exception],
) -> None:
    """An immutable member's close-only error stays inside the read API."""
    checkpoint = b"resume-bytes"
    sidecar = _checkpointed(
        _sidecar(tmp_path), checkpoint=checkpoint, partial=None
    )
    _ = progress.write_checkpoint_generation(sidecar, checkpoint)
    closed: list[int] = []
    close_failure = "injected checkpoint stream close failure"

    class FailedCloseStream(FailingReadStream):
        @override
        def read(self, size: int = -1) -> bytes:
            """Read real descriptor bytes once, then admit EOF.

            Returns:
                The requested raw bytes, or empty bytes at EOF.

            """
            length = os.fstat(self.descriptor).st_size
            return os.read(self.descriptor, length if size < 0 else size)

        @override
        def close(self) -> None:
            os.close(self.descriptor)
            closed.append(self.descriptor)
            raise close_type(self.close_failure)

    def fake_stream(
        descriptor: int, mode: str, *, closefd: bool
    ) -> FailedCloseStream:
        assert (mode, closefd) == ("rb", True)
        return FailedCloseStream(
            descriptor=descriptor,
            payload=checkpoint,
            close_failure=close_failure,
        )

    with monkeypatch.context() as context:
        context.setattr(progress, "FileIO", fake_stream)
        with pytest.raises(ERROR, match="checkpoint payload is unavailable"):
            _ = progress.read_checkpoint_generation(sidecar)
    assert len(closed) == 1
    with pytest.raises(OSError, match="Bad file descriptor"):
        _ = os.fstat(closed[0])


@pytest.mark.parametrize("member", ["pointer", "checkpoint"])
@pytest.mark.parametrize("receipt", [False, True, 0, "closed"])
def test_reader_rejects_noncanonical_stream_close_completion(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    member: str,
    receipt: object,
) -> None:
    """A false read-close receipt cannot authorize pointer or payload bytes."""
    checkpoint = b"durable-checkpoint-state"
    sidecar = _checkpointed(
        _sidecar(tmp_path), checkpoint=checkpoint, partial=None
    )
    _ = progress.write_checkpoint_generation(sidecar, checkpoint)
    opened: list[int] = []
    closed: list[int] = []

    class ForgedCloseStream:
        def __init__(self, descriptor: int) -> None:
            self.descriptor: int = descriptor

        def read(self, size: int = -1) -> bytes:
            if size < 0:
                size = os.fstat(self.descriptor).st_size
            return os.read(self.descriptor, size)

        def close(self) -> object:
            os.close(self.descriptor)
            closed.append(self.descriptor)
            return receipt

    def forged_stream(
        descriptor: int, mode: str, *, closefd: bool
    ) -> ForgedCloseStream:
        assert (mode, closefd) == ("rb", True)
        opened.append(descriptor)
        return ForgedCloseStream(descriptor)

    with monkeypatch.context() as context:
        context.setattr(progress, "FileIO", forged_stream)
        with pytest.raises(ERROR, match="read stream close receipt"):
            _ = _read_selected_progress_member(sidecar, member)

    assert len(opened) == 1
    assert closed == opened
    with pytest.raises(OSError, match="Bad file descriptor"):
        _ = os.fstat(opened[0])
    assert progress.read(Path(sidecar.progress_path)) == sidecar
    assert progress.read_checkpoint_generation(sidecar) == (checkpoint, None)


@pytest.mark.parametrize("member", ["pointer", "checkpoint"])
def test_reader_forged_close_receipt_keeps_original_read_failure(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    member: str,
) -> None:
    """Bogus cleanup completion stays secondary to a failed raw read."""
    checkpoint = b"durable-checkpoint-state"
    sidecar = _checkpointed(
        _sidecar(tmp_path), checkpoint=checkpoint, partial=None
    )
    _ = progress.write_checkpoint_generation(sidecar, checkpoint)
    opened: list[int] = []

    class ForgedCloseStream:
        def __init__(self, descriptor: int) -> None:
            self.descriptor: int = descriptor

        @staticmethod
        def read(size: int = -1) -> bytes:
            del size
            raise OSError("injected primary raw read failure")

        def close(self) -> bool:
            os.close(self.descriptor)
            return False

    def forged_stream(
        descriptor: int, mode: str, *, closefd: bool
    ) -> ForgedCloseStream:
        assert (mode, closefd) == ("rb", True)
        opened.append(descriptor)
        return ForgedCloseStream(descriptor)

    with monkeypatch.context() as context:
        context.setattr(progress, "FileIO", forged_stream)
        with pytest.raises(ERROR) as caught:
            _ = _read_selected_progress_member(sidecar, member)

    primary = caught.value.__context__
    assert type(primary) is OSError
    assert str(primary) == "injected primary raw read failure"
    assert getattr(primary, "__notes__", None) == [
        "read stream close also failed: read stream close receipt must be None"
    ]
    assert len(opened) == 1
    with pytest.raises(OSError, match="Bad file descriptor"):
        _ = os.fstat(opened[0])


def _read_selected_progress_member(
    sidecar: progress.ProgressSidecar, member: str
) -> object:
    """Read the selected durable member through its public admission API.

    Returns:
        Admitted sidecar or checkpoint bytes for the selected member.

    """
    if member == POINTER_READER_MEMBER:
        return progress.read(Path(sidecar.progress_path))
    return progress.read_checkpoint_generation(sidecar)


@pytest.mark.parametrize("failure_type", [TypeError, AttributeError])
@pytest.mark.parametrize(
    "member", [POINTER_READER_MEMBER, CHECKPOINT_READER_MEMBER]
)
def test_malformed_raw_reader_failure_is_typed_and_closes_descriptor(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    *,
    failure_type: type[Exception],
    member: str,
) -> None:
    """Malformed raw reader methods fail closed for either durable member."""
    checkpoint = b"portable-checkpoint-state"
    sidecar = _checkpointed(
        _sidecar(tmp_path), checkpoint=checkpoint, partial=None
    )
    _ = progress.write_checkpoint_generation(sidecar, checkpoint)
    opened: list[int] = []
    failure = "injected malformed raw read method"

    class BrokenReadStream(FailingReadStream):
        @override
        def read(self, size: int = -1) -> bytes:
            del size
            raise failure_type(failure)

        @override
        def close(self) -> None:
            os.close(self.descriptor)

    def open_broken_stream(
        descriptor: int, mode: str, *, closefd: bool
    ) -> BrokenReadStream:
        assert (mode, closefd) == ("rb", True)
        opened.append(descriptor)
        return BrokenReadStream(descriptor, b"", "")

    expected = {
        POINTER_READER_MEMBER: "progress sidecar is unavailable",
        CHECKPOINT_READER_MEMBER: "checkpoint payload is unavailable",
    }[member]
    with monkeypatch.context() as context:
        context.setattr(progress, "FileIO", open_broken_stream)
        with pytest.raises(ERROR, match=expected) as captured:
            _ = _read_selected_progress_member(sidecar, member)

    cause = captured.value.__cause__
    assert isinstance(cause, failure_type)
    assert str(cause) == failure
    assert len(opened) == 1
    with pytest.raises(OSError, match="Bad file descriptor"):
        _ = os.fstat(opened[0])


def test_read_rejects_linked_progress_path(tmp_path: Path) -> None:
    """Reading a sidecar never follows a redirected canonical leaf."""
    sidecar = _sidecar(tmp_path)
    destination = Path(sidecar.progress_path)
    foreign = tmp_path / "foreign-readable-progress.json"
    payload = progress.encode(sidecar)
    _ = foreign.write_bytes(payload)
    try:
        destination.symlink_to(foreign)
    except OSError as error:
        pytest.skip(f"file symlinks unavailable on this host: {error}")

    with pytest.raises(ERROR, match="progress sidecar path is linked"):
        _ = progress.read(destination)
    assert destination.is_symlink()
    assert foreign.read_bytes() == payload


def _linked_directory(tmp_path: Path, name: str) -> tuple[Path, Path]:
    target = tmp_path / f"{name}-target"
    target.mkdir()
    linked = tmp_path / name
    try:
        linked.symlink_to(target.resolve(), target_is_directory=True)
    except OSError as error:
        pytest.skip(f"directory symlinks unavailable on this host: {error}")
    return linked, target


def test_read_rejects_linked_progress_parent(tmp_path: Path) -> None:
    """Reading a sidecar never follows a redirected parent directory."""
    linked, target = _linked_directory(tmp_path, "linked-read-parent")
    sidecar = _sidecar(tmp_path / "read-fixture")
    payload = progress.encode(sidecar)
    real = target / PROGRESS_NAME
    _ = real.write_bytes(payload)

    with pytest.raises(ERROR, match="progress sidecar path is linked"):
        _ = progress.read(linked / PROGRESS_NAME)
    assert real.read_bytes() == payload


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM, reason="POSIX filename budget"
)
@pytest.mark.parametrize("stem_length", [224, 227])
def test_long_valid_output_basename_publishes_progress_pointer(
    tmp_path: Path, stem_length: int
) -> None:
    """A valid final/lock basename must not overflow staging names."""
    original = _sidecar(tmp_path)
    output = tmp_path / ("o" * stem_length + ".malbolge")
    destination = progress.progress_path(output)
    # These are valid 255-byte POSIX components despite an overlong stage.
    assert (
        len(os.fsencode(destination.name)) <= POSIX_FILENAME_COMPONENT_MAX_BYTES
    )
    assert (
        len(os.fsencode(f"{destination.name}.lock"))
        <= POSIX_FILENAME_COMPONENT_MAX_BYTES
    )
    candidate = replace(
        original, output_path=str(output), progress_path=str(destination)
    )
    assert progress.write_atomic(candidate) == destination
    assert progress.read(destination) == candidate
    assert sorted(path.name for path in tmp_path.iterdir()) == sorted([
        destination.name,
        f"{destination.name}.lock",
    ])


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM, reason="POSIX filename budget"
)
@pytest.mark.parametrize("stem_length", [230, 232])
def test_long_valid_progress_basename_uses_short_writer_lock(
    tmp_path: Path, stem_length: int
) -> None:
    """A 253/255-byte valid pointer must not require an oversized lock name."""
    base = _sidecar(tmp_path)
    output = tmp_path / ("o" * stem_length + ".malbolge")
    destination = progress.progress_path(output)
    assert (
        len(os.fsencode(destination.name)) <= POSIX_FILENAME_COMPONENT_MAX_BYTES
    )
    assert (
        len(os.fsencode(f"{destination.name}.lock"))
        > POSIX_FILENAME_COMPONENT_MAX_BYTES
    )
    candidate = replace(
        base, output_path=str(output), progress_path=str(destination)
    )
    assert progress.write_atomic(candidate) == destination
    assert progress.read(destination) == candidate
    locks = [member for member in tmp_path.iterdir() if member != destination]
    assert len(locks) == 1
    lock = locks[0]
    assert lock.name.startswith(".progress-lock-")
    assert lock.name.endswith(".lock")
    assert len(os.fsencode(lock.name)) <= POSIX_FILENAME_COMPONENT_MAX_BYTES
    assert lock.is_file()
    assert progress.write_atomic(candidate) == destination
    assert lock.is_file()


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM, reason="POSIX filename budget"
)
def test_compact_writer_locks_distinguish_utf8_output_names(
    tmp_path: Path,
) -> None:
    """Distinct multibyte names use independent stable byte-derived locks."""
    base = _sidecar(tmp_path)
    lock_path = cast(
        "Callable[[Path], Path]", vars(progress)["_writer_lock_path"]
    )
    destinations: list[Path] = []
    for character in ("é", "ñ"):
        output = tmp_path / (character * 114 + ".malbolge")
        destination = progress.progress_path(output)
        assert (
            len(os.fsencode(destination.name))
            <= POSIX_FILENAME_COMPONENT_MAX_BYTES
        )
        assert (
            len(os.fsencode(f"{destination.name}.lock"))
            > POSIX_FILENAME_COMPONENT_MAX_BYTES
        )
        candidate = replace(
            base, output_path=str(output), progress_path=str(destination)
        )
        assert progress.write_atomic(candidate) == destination
        assert progress.read(destination) == candidate
        destinations.append(destination)
    first, second = (lock_path(path) for path in destinations)
    assert first != second
    assert first.is_file()
    assert second.is_file()
    assert lock_path(destinations[0]) == first
    assert lock_path(destinations[1]) == second


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM, reason="POSIX filename budget"
)
def test_long_valid_immutable_basename_publishes_and_reuses_generation(
    tmp_path: Path,
) -> None:
    """An immutable generation can use a long valid final filename."""
    destination = tmp_path / ("c" * 236 + ".checkpoint")
    assert (
        len(os.fsencode(destination.name)) <= POSIX_FILENAME_COMPONENT_MAX_BYTES
    )
    writer = cast("ImmutableWriter", vars(progress)["_write_immutable"])
    payload = b"long-destination-durable-state"
    assert writer(destination, payload, platform=os.name) == destination
    assert writer(destination, payload, platform=os.name) == destination
    assert destination.read_bytes() == payload
    assert [path.name for path in tmp_path.iterdir()] == [destination.name]


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="POSIX long filenames require byte-level link semantics",
)
def test_long_output_round_trips_full_checkpoint_generation(
    tmp_path: Path,
) -> None:
    """Long valid names survive checkpoint, partial, and pointer publication."""
    output = tmp_path / ("x" * 211 + ".malbolge")
    source = _checkpointed(_sidecar(tmp_path))
    candidate = replace(
        source,
        output_path=str(output),
        progress_path=str(progress.progress_path(output)),
        checkpoint_path=str(progress.checkpoint_path(output, 1)),
        partial_path=str(progress.partial_path(output, 1)),
    )
    checkpoint = b"checkpoint-state-v1"
    partial = b"partial-malbolge-v1"
    members = (
        Path(candidate.checkpoint_path or ""),
        Path(candidate.partial_path or ""),
        Path(candidate.progress_path),
    )
    for member in members:
        component_size = len(os.fsencode(member.name))
        assert component_size <= POSIX_FILENAME_COMPONENT_MAX_BYTES
    published = progress.write_checkpoint_generation(
        candidate, checkpoint, partial
    )
    assert published == Path(candidate.progress_path)
    assert progress.read(published) == candidate
    stored = progress.read_checkpoint_generation(candidate)
    assert stored == (checkpoint, partial)
    assert all(not p.name.endswith(".tmp") for p in tmp_path.iterdir())


def test_write_atomic_rejects_linked_progress_parent(tmp_path: Path) -> None:
    """Writing a sidecar never follows a redirected parent directory."""
    linked, target = _linked_directory(tmp_path, "linked-write-parent")
    base = _sidecar(tmp_path / "write-fixture")
    sidecar = replace(
        base,
        output_path=str(linked / "program.malbolge"),
        progress_path=str(linked / PROGRESS_NAME),
    )

    with pytest.raises(ERROR, match="progress sidecar path is linked"):
        _ = progress.write_atomic(sidecar)
    assert not (target / PROGRESS_NAME).exists()
    assert not (target / f"{PROGRESS_NAME}.lock").exists()


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="Parent directory rename requires POSIX semantics",
)
def test_write_atomic_rechecks_parent_after_staged_bytes(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A directory swapped during temp writing cannot redirect the pointer."""
    work = tmp_path / "work"
    work.mkdir()
    moved = tmp_path / "original-work"
    sidecar = _sidecar(work)
    original_write = cast(
        "Callable[[int, bytes], None]",
        vars(progress)["_write_payload_descriptor"],
    )

    def swap_after_staging(descriptor: int, payload: bytes) -> None:
        original_write(descriptor, payload)
        _ = work.rename(moved)
        work.symlink_to(moved, target_is_directory=True)

    monkeypatch.setattr(
        progress, "_write_payload_descriptor", swap_after_staging
    )
    with pytest.raises(ERROR, match="progress sidecar path is linked"):
        _ = progress.write_atomic(sidecar)

    assert not (moved / PROGRESS_NAME).exists()
    assert not tuple(moved.glob(".*.tmp"))


def test_write_atomic_rechecks_parent_after_mkdir(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A directory swapped during mutable setup cannot redirect publication."""
    work = tmp_path / "work"
    work.mkdir()
    foreign = tmp_path / "foreign"
    foreign.mkdir()
    moved = tmp_path / "work-moved"
    sidecar = _sidecar(work)
    original_mkdir = Path.mkdir
    work_mkdir_calls = 0

    def swap_after_second_mkdir(
        path: Path,
        mode: int = 0o777,
        *,
        parents: bool = False,
        exist_ok: bool = False,
    ) -> None:
        """Substitute a parent link between lock acquisition and mkstemp."""
        nonlocal work_mkdir_calls
        original_mkdir(path, mode=mode, parents=parents, exist_ok=exist_ok)
        if path == work:
            work_mkdir_calls += 1
            if work_mkdir_calls == MUTABLE_PARENT_MKDIR_CALLS:
                _ = path.rename(moved)
                path.symlink_to(foreign, target_is_directory=True)

    monkeypatch.setattr(Path, "mkdir", swap_after_second_mkdir)
    with pytest.raises(ERROR, match="progress sidecar path is linked"):
        _ = progress.write_atomic(sidecar)

    assert work_mkdir_calls == MUTABLE_PARENT_MKDIR_CALLS
    assert not (foreign / PROGRESS_NAME).exists()
    assert not tuple(foreign.glob(f".{PROGRESS_NAME}.*.tmp"))
    assert (moved / f"{PROGRESS_NAME}.lock").exists()


@pytest.mark.skipif(
    os.name != progress.WINDOWS_PLATFORM,
    reason="NTFS junctions are a Windows path-redirection boundary",
)
def test_write_atomic_rejects_junction_progress_parent(tmp_path: Path) -> None:
    """Writing a sidecar never follows an NTFS junction parent."""
    target = (tmp_path / "junction-target").resolve()
    target.mkdir()
    linked = (tmp_path / "junction-parent").resolve()
    command_interpreter = Path(os.environ["COMSPEC"])
    created = sp.run(
        [
            str(command_interpreter),
            "/d",
            "/c",
            "mklink",
            "/J",
            str(linked),
            str(target),
        ],
        check=False,
        capture_output=True,
        shell=False,
        text=True,
        timeout=30,
    )
    if created.returncode != 0 or not linked.is_junction():
        pytest.skip("directory junction creation is unavailable on this host")
    base = _sidecar(tmp_path / "junction-fixture")
    sidecar = replace(
        base,
        output_path=str(linked / "program.malbolge"),
        progress_path=str(linked / PROGRESS_NAME),
    )

    with pytest.raises(ERROR, match="progress sidecar path is linked"):
        _ = progress.write_atomic(sidecar)
    assert not (target / PROGRESS_NAME).exists()
    assert not (target / f"{PROGRESS_NAME}.lock").exists()


def test_write_atomic_rejects_linked_progress_path(tmp_path: Path) -> None:
    """A linked mutable sidecar leaf is preserved rather than followed."""
    sidecar = _sidecar(tmp_path)
    destination = Path(sidecar.progress_path)
    foreign = tmp_path / "foreign-progress.json"
    payload = progress.encode(sidecar)
    _ = foreign.write_bytes(payload)
    try:
        destination.symlink_to(foreign)
    except OSError as error:
        pytest.skip(f"file symlinks unavailable on this host: {error}")

    with pytest.raises(ERROR, match="progress sidecar path is linked"):
        _ = progress.write_atomic(sidecar)
    assert destination.is_symlink()
    assert foreign.read_bytes() == payload


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="POSIX external lock inode alias requires hard-link semantics",
)
def test_writer_lock_rejects_external_hard_link_before_publication(
    tmp_path: Path,
) -> None:
    """A separately named lock inode cannot certify serialized publication."""
    sidecar = _sidecar(tmp_path)
    destination = Path(sidecar.progress_path)
    lock_path = Path(f"{destination}.lock")
    marker = b"existing-writer-lock"
    _ = lock_path.write_bytes(marker)
    alias = tmp_path / "external-lock-alias"
    os.link(lock_path, alias)

    with pytest.raises(ERROR, match="writer lock has an external hard link"):
        _ = progress.write_atomic(sidecar)
    assert lock_path.read_bytes() == alias.read_bytes() == marker
    assert lock_path.stat().st_nlink == EXTERNALLY_LINKED_INODE_COUNT
    assert not destination.exists()


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="POSIX external lock inode alias requires hard-link semantics",
)
def test_writer_lock_rejects_late_hard_link_added_during_staging(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Post-staging lock recheck must reject a newly linked lock inode."""
    sidecar = _sidecar(tmp_path)
    destination = Path(sidecar.progress_path)
    lock_path = Path(f"{destination}.lock")
    alias = tmp_path / "late-lock-alias"
    original_mkstemp = tempfile.mkstemp
    injected = False

    def stage_and_link(
        *, prefix: str, suffix: str, **options: Path
    ) -> tuple[int, str]:
        nonlocal injected
        descriptor, name = original_mkstemp(
            dir=options["dir"], prefix=prefix, suffix=suffix
        )
        os.link(lock_path, alias)
        injected = True
        return descriptor, name

    with monkeypatch.context() as context:
        context.setattr(tempfile, "mkstemp", stage_and_link)
        with pytest.raises(
            ERROR, match="writer lock has an external hard link"
        ):
            _ = progress.write_atomic(sidecar)
    assert injected
    assert lock_path.stat().st_nlink == EXTERNALLY_LINKED_INODE_COUNT
    assert alias.stat().st_ino == lock_path.stat().st_ino
    assert not destination.exists()
    assert sorted(p.name for p in tmp_path.iterdir()) == sorted([
        lock_path.name,
        alias.name,
    ])


def test_write_atomic_rejects_linked_writer_lock(tmp_path: Path) -> None:
    """A linked lock leaf cannot redirect process serialization."""
    sidecar = _sidecar(tmp_path)
    destination = Path(sidecar.progress_path)
    lock_path = Path(f"{destination}.lock")
    foreign = tmp_path / "foreign-lock"
    _ = foreign.write_bytes(EMPTY_PAYLOAD)
    try:
        lock_path.symlink_to(foreign)
    except OSError as error:
        pytest.skip(f"file symlinks unavailable on this host: {error}")

    with pytest.raises(ERROR, match="progress writer lock path is linked"):
        _ = progress.write_atomic(sidecar)
    assert lock_path.is_symlink()
    assert foreign.read_bytes() == EMPTY_PAYLOAD
    assert not destination.exists()


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="Directory-link substitution requires POSIX filesystem semantics",
)
def test_writer_lock_rechecks_parent_after_mkdir(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A swapped lock parent cannot admit an unrelated writer-lock inode."""
    work = tmp_path / "lock-parent"
    work.mkdir()
    foreign = tmp_path / "redirect-target"
    foreign.mkdir()
    moved = tmp_path / "original-lock-parent"
    sidecar = _sidecar(work)
    original_mkdir = Path.mkdir
    injections = 0

    def swap_after_mkdir(
        path: Path,
        mode: int = 0o777,
        *,
        parents: bool = False,
        exist_ok: bool = False,
    ) -> None:
        """Swap the parent immediately after writer-lock directory creation."""
        nonlocal injections
        original_mkdir(path, mode=mode, parents=parents, exist_ok=exist_ok)
        if path == work:
            injections += 1
            _ = path.rename(moved)
            path.symlink_to(foreign, target_is_directory=True)

    monkeypatch.setattr(Path, "mkdir", swap_after_mkdir)
    with pytest.raises(ERROR, match="progress writer lock path is linked"):
        _ = progress.write_atomic(sidecar)

    assert injections == 1
    assert not (foreign / f"{PROGRESS_NAME}.lock").exists()
    assert not (foreign / PROGRESS_NAME).exists()
    assert not tuple(foreign.glob(".*.tmp"))


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="POSIX lock inode mode is not a Windows admission contract",
)
def test_new_writer_lock_uses_private_file_permissions(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Lock files must not request world/group access or executable bits."""
    original_open = os.open
    destination = tmp_path / PROGRESS_NAME
    expected = Path(f"{destination}.lock")
    observed_modes: list[int] = []

    def audit_open(path: Path, flags: int, mode: int = 0o777) -> int:
        if Path(path) == expected:
            observed_modes.append(mode)
        return original_open(path, flags, mode)

    with monkeypatch.context() as context:
        context.setattr(os, "open", audit_open)
        _ = progress.write_atomic(_sidecar(tmp_path))

    assert observed_modes == [0o600]
    assert stat.S_IMODE(expected.stat().st_mode) & 0o177 == 0


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="POSIX lock inode mode is not a Windows admission contract",
)
def test_existing_writer_lock_retains_its_permissions(tmp_path: Path) -> None:
    """Acquisition must not chmod or replace an existing coordination inode."""
    destination = tmp_path / PROGRESS_NAME
    lock_path = Path(f"{destination}.lock")
    _ = lock_path.write_bytes(b"")
    retained_mode = 0o640
    lock_path.chmod(retained_mode)
    original = lock_path.stat()

    _ = progress.write_atomic(_sidecar(tmp_path))

    updated = lock_path.stat()
    assert (updated.st_dev, updated.st_ino) == (
        original.st_dev,
        original.st_ino,
    )
    assert stat.S_IMODE(updated.st_mode) == retained_mode


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="POSIX parent directory replacement is platform-specific",
)
def test_writer_lock_rejects_real_parent_swap_after_pointer_preflight(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Holding an old lock cannot authorize publication in a new directory."""
    parent = tmp_path / "original-job"
    parent.mkdir()
    detached = tmp_path / "detached-job"
    candidate = _sidecar(parent)
    pointer = Path(candidate.progress_path)
    preflight = cast(
        "Callable[..., None]", vars(progress)["_validate_existing_pointer"]
    )

    def swap_after_preflight(destination: Path, sidecar: object) -> None:
        preflight(destination, sidecar)
        _swap_real_parent(parent, detached)

    with monkeypatch.context() as context:
        context.setattr(
            progress, "_validate_existing_pointer", swap_after_preflight
        )
        with pytest.raises(ERROR, match="writer lock"):
            _ = progress.write_atomic(candidate)
    assert not pointer.exists()
    assert not (detached / pointer.name).exists()
    assert (detached / f"{pointer.name}.lock").is_file()


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="POSIX unlink of an acquired lock is platform-specific",
)
def test_writer_lock_rejects_leaf_replacement_after_payload_staging(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """The held lock must still identify the path at pointer replacement."""
    candidate = _sidecar(tmp_path)
    destination = Path(candidate.progress_path)
    lock_path = Path(f"{destination}.lock")
    foreign_lock = b"foreign-lock"
    stage = cast(
        "Callable[[int, bytes], None]",
        vars(progress)["_write_payload_descriptor"],
    )

    def stage_then_detach_lock(descriptor: int, payload: bytes) -> None:
        stage(descriptor, payload)
        lock_path.unlink()
        _ = lock_path.write_bytes(foreign_lock)

    with monkeypatch.context() as context:
        context.setattr(
            progress, "_write_payload_descriptor", stage_then_detach_lock
        )
        with pytest.raises(ERROR, match="writer lock path changed"):
            _ = progress.write_atomic(candidate)
    assert not destination.exists()
    assert lock_path.read_bytes() == foreign_lock


def test_writer_lock_rejects_existing_named_pipe(tmp_path: Path) -> None:
    """A pre-existing FIFO lock cannot block the publisher."""
    destination = tmp_path / PROGRESS_NAME
    lock_path = Path(f"{destination}.lock")
    _make_named_pipe(lock_path)
    writer_lock = cast("WriterLock", vars(progress)["_writer_lock"])

    with (
        pytest.raises(ERROR, match="writer lock must be a regular file"),
        writer_lock(destination),
    ):
        pytest.fail("named-pipe lock entered publication")
    assert not destination.exists()


def test_writer_lock_rejects_fifo_substitution_during_open(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A FIFO substituted after path preflight cannot block lock acquire."""
    if os.name == progress.WINDOWS_PLATFORM:
        pytest.skip("nonblocking lock opens require POSIX flags")
    destination = tmp_path / PROGRESS_NAME
    lock_path = Path(f"{destination}.lock")
    original_open = os.open
    writer_lock = cast("WriterLock", vars(progress)["_writer_lock"])

    def swap_then_open(path: Path, flags: int, mode: int = 0o777) -> int:
        assert Path(path) == lock_path
        assert flags & vars(os)["O_NONBLOCK"]
        _make_named_pipe(lock_path)
        return original_open(path, flags, mode)

    with monkeypatch.context() as context:
        context.setattr(os, "open", swap_then_open)
        with (
            pytest.raises(ERROR, match="writer lock must be a regular file"),
            writer_lock(destination),
        ):
            pytest.fail("substituted FIFO lock entered publication")
    assert not destination.exists()


def test_writer_lock_rejects_symlink_substitution_during_open(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """No-follow lock admission rejects a substituted leaf symlink."""
    if not hasattr(os, "O_NOFOLLOW"):
        pytest.skip("host has no atomic leaf-symlink rejection")
    destination = tmp_path / PROGRESS_NAME
    lock_path = Path(f"{destination}.lock")
    foreign = tmp_path / "foreign-lock"
    _ = foreign.write_bytes(EMPTY_PAYLOAD)
    original_open = os.open
    writer_lock = cast("WriterLock", vars(progress)["_writer_lock"])

    def swap_then_open(path: Path, flags: int, mode: int = 0o777) -> int:
        assert Path(path) == lock_path
        assert flags & vars(os)["O_NOFOLLOW"]
        lock_path.symlink_to(foreign)
        return original_open(path, flags, mode)

    with monkeypatch.context() as context:
        context.setattr(os, "open", swap_then_open)
        with (
            pytest.raises(ERROR, match="writer lock cannot be opened"),
            writer_lock(destination),
        ):
            pytest.fail("substituted symlink entered publication")
    assert foreign.read_bytes() == EMPTY_PAYLOAD
    assert not destination.exists()


def test_writer_lock_closes_rejected_open_descriptor(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Rejecting the opened descriptor also releases its ownership."""
    destination = tmp_path / PROGRESS_NAME
    original_open = os.open
    opened: list[int] = []
    writer_lock = cast("WriterLock", vars(progress)["_writer_lock"])

    def capture_open(path: Path, flags: int, mode: int = 0o777) -> int:
        descriptor = original_open(path, flags, mode)
        opened.append(descriptor)
        return descriptor

    def reject_descriptor(mode: int) -> bool:
        del mode
        return False

    with monkeypatch.context() as context:
        context.setattr(os, "open", capture_open)
        context.setattr(stat, "S_ISREG", reject_descriptor)
        with (
            pytest.raises(ERROR, match="writer lock must be a regular file"),
            writer_lock(destination),
        ):
            pytest.fail("nonregular opened lock entered publication")

    assert len(opened) == 1
    with pytest.raises(OSError, match="Bad file descriptor"):
        _ = os.fstat(opened[0])


@pytest.mark.parametrize(
    "close_type",
    [ValueError, RuntimeError, TypeError, AttributeError],
    ids=["value-error", "runtime-error", "type-error", "attribute-error"],
)
def test_writer_lock_stream_open_retains_primary_on_unusual_fd_close(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    close_type: type[Exception],
) -> None:
    """Lock stream-construction failures cannot be hidden by raw cleanup."""
    destination = tmp_path / PROGRESS_NAME
    writer_lock = cast("WriterLock", vars(progress)["_writer_lock"])
    open_failure = "injected lock stream construction failure"
    close_failure = "injected non-OS lock descriptor close failure"
    opened: list[int] = []
    original_close = os.close

    def fail_stream(descriptor: int, mode: str, *, closefd: bool) -> None:
        del mode, closefd
        opened.append(descriptor)
        raise ValueError(open_failure)

    def fail_close(descriptor: int) -> None:
        original_close(descriptor)
        raise close_type(close_failure)

    with monkeypatch.context() as context:
        context.setattr(progress, "FileIO", fail_stream)
        context.setattr(os, "close", fail_close)
        with (
            pytest.raises(ValueError, match=open_failure) as captured,
            writer_lock(destination),
        ):
            pytest.fail("failed lock stream admitted serialization")
    assert getattr(captured.value, "__notes__", None) == [
        f"writer lock descriptor cleanup also failed: {close_failure}"
    ]
    with pytest.raises(OSError, match="Bad file descriptor"):
        _ = os.fstat(opened[0])
    with writer_lock(destination):
        assert not destination.exists()


@pytest.mark.parametrize(
    "failure_type", [ValueError, RuntimeError, TypeError, AttributeError]
)
def test_writer_lock_identity_probe_failure_is_typed(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    failure_type: type[Exception],
) -> None:
    """Unexpected acquired-lock metadata failures cannot admit publication."""
    destination = tmp_path / PROGRESS_NAME
    lock_path = Path(f"{destination}.lock")
    writer_lock = cast("WriterLock", vars(progress)["_writer_lock"])
    original_stat = Path.stat
    original_acquire = cast(
        "Callable[[object], Callable[[], None]]",
        vars(progress)["_acquire_writer_lock"],
    )
    acquired = False
    failure = "injected acquired writer lock inode failure"

    def acquire_and_mark(stream: object) -> Callable[[], None]:
        nonlocal acquired
        release = original_acquire(stream)
        acquired = True
        return release

    def fail_identity_stat(
        path: Path, *, follow_symlinks: bool = True
    ) -> os.stat_result:
        if acquired and path == lock_path:
            raise failure_type(failure)
        return original_stat(path, follow_symlinks=follow_symlinks)

    with monkeypatch.context() as context:
        context.setattr(progress, "_acquire_writer_lock", acquire_and_mark)
        context.setattr(Path, "stat", fail_identity_stat)
        with (
            pytest.raises(ERROR, match="lock identity cannot be verified"),
            writer_lock(destination),
        ):
            pytest.fail("failed acquired-lock identity entered publication")
    with writer_lock(destination):
        assert not destination.exists()


@pytest.mark.parametrize(
    "source",
    [
        "preflight_path",
        "opened_descriptor",
        "acquired_descriptor",
        "acquired_path",
    ],
)
def test_writer_lock_rejects_foreign_inode_receipts(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    source: str,
) -> None:
    """A foreign lock stat result must never authorize serialization."""
    destination = tmp_path / PROGRESS_NAME
    lock_path = Path(f"{destination}.lock")
    _ = lock_path.write_bytes(b"")
    writer_lock = cast("WriterLock", vars(progress)["_writer_lock"])
    original_stat = Path.stat
    original_fstat = os.fstat
    path_receipts = 0
    descriptor_receipts = 0

    class ForeignStat:
        def __getattr__(self, field: str) -> object:
            raise AssertionError(f"foreign lock metadata accessed: {field}")

    def forged_path_stat(
        path: Path, *, follow_symlinks: bool = True
    ) -> os.stat_result:
        nonlocal path_receipts
        if path == lock_path:
            if source == "preflight_path" and follow_symlinks:
                path_receipts += 1
                return cast("os.stat_result", cast("object", ForeignStat()))
            if source == "acquired_path" and not follow_symlinks:
                path_receipts += 1
                return cast("os.stat_result", cast("object", ForeignStat()))
        return original_stat(path, follow_symlinks=follow_symlinks)

    def forged_descriptor_stat(descriptor: int) -> os.stat_result:
        nonlocal descriptor_receipts
        native = original_fstat(descriptor)
        if stat.S_ISREG(native.st_mode):
            descriptor_receipts += 1
            expected = 1 if source == "opened_descriptor" else 2
            if descriptor_receipts == expected:
                return cast("os.stat_result", cast("object", ForeignStat()))
        return native

    with monkeypatch.context() as context:
        if source.endswith("descriptor"):
            context.setattr(os, "fstat", forged_descriptor_stat)
        else:
            context.setattr(Path, "stat", forged_path_stat)
        with (
            pytest.raises(ERROR, match=r"native os.stat_result"),
            writer_lock(destination),
        ):
            pytest.fail("foreign lock metadata was accepted")
    assert not destination.exists()
    if source.endswith("descriptor"):
        assert descriptor_receipts == (
            1 if source == "opened_descriptor" else 2
        )
    else:
        assert path_receipts >= 1


def test_writer_lock_rejects_replaced_inode_after_acquisition(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Lock acquisition cannot authorize a replaced serialization inode."""
    if os.name == progress.WINDOWS_PLATFORM:
        pytest.skip("unlinking an acquired lock requires POSIX")
    destination = tmp_path / PROGRESS_NAME
    lock_path = Path(f"{destination}.lock")
    writer_lock = cast("WriterLock", vars(progress)["_writer_lock"])
    acquire = cast(
        "Callable[[object], Callable[[], None]]",
        vars(progress)["_acquire_writer_lock"],
    )

    def acquire_then_replace(stream: object) -> Callable[[], None]:
        release = acquire(stream)
        lock_path.unlink()
        _ = lock_path.write_bytes(EMPTY_PAYLOAD)
        return release

    with monkeypatch.context() as context:
        context.setattr(progress, "_acquire_writer_lock", acquire_then_replace)
        with (
            pytest.raises(ERROR, match="path changed during acquisition"),
            writer_lock(destination),
        ):
            pytest.fail("lock on detached inode entered publication")

    with writer_lock(destination):
        assert lock_path.is_file()


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="Renaming an acquired lock's parent requires POSIX semantics",
)
def test_writer_lock_rejects_parent_link_after_acquisition_with_same_inode(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A lock descriptor matching its inode cannot admit a new parent link."""
    work = tmp_path / "work"
    work.mkdir()
    moved = tmp_path / "work-moved"
    destination = work / PROGRESS_NAME
    original_lock = moved / f"{PROGRESS_NAME}.lock"
    writer_lock = cast("WriterLock", vars(progress)["_writer_lock"])
    acquire = cast(
        "Callable[[object], Callable[[], None]]",
        vars(progress)["_acquire_writer_lock"],
    )

    def acquire_then_link_parent(stream: object) -> Callable[[], None]:
        release = acquire(stream)
        _ = work.rename(moved)
        work.symlink_to(moved, target_is_directory=True)
        return release

    monkeypatch.setattr(
        progress, "_acquire_writer_lock", acquire_then_link_parent
    )
    with (
        pytest.raises(ERROR, match="progress writer lock path is linked"),
        writer_lock(destination),
    ):
        pytest.fail("linked lock parent entered serialization")
    assert original_lock.is_file()
    assert not (moved / PROGRESS_NAME).exists()


def test_writer_lock_rejects_missing_path_after_acquisition(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A detached lock path fails closed even though the descriptor exists."""
    if os.name == progress.WINDOWS_PLATFORM:
        pytest.skip("unlinking an acquired lock requires POSIX")
    destination = tmp_path / PROGRESS_NAME
    lock_path = Path(f"{destination}.lock")
    writer_lock = cast("WriterLock", vars(progress)["_writer_lock"])
    acquire = cast(
        "Callable[[object], Callable[[], None]]",
        vars(progress)["_acquire_writer_lock"],
    )

    def acquire_then_unlink(stream: object) -> Callable[[], None]:
        release = acquire(stream)
        lock_path.unlink()
        return release

    with monkeypatch.context() as context:
        context.setattr(progress, "_acquire_writer_lock", acquire_then_unlink)
        with (
            pytest.raises(ERROR, match="lock identity cannot be verified"),
            writer_lock(destination),
        ):
            pytest.fail("unlinked writer lock entered publication")
    assert not lock_path.exists()


def test_writer_lock_closes_raw_descriptor_when_stream_setup_fails(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A lock stream setup failure cannot leak its raw descriptor."""
    destination = tmp_path / PROGRESS_NAME
    opened: list[int] = []
    failure = "injected lock stream setup failure"
    binary_mode = "r+b"
    writer_lock = cast("WriterLock", vars(progress)["_writer_lock"])

    def fail_stream(descriptor: int, mode: str, *, closefd: bool) -> None:
        assert closefd
        assert mode == binary_mode
        opened.append(descriptor)
        raise OSError(failure)

    with monkeypatch.context() as context:
        context.setattr(progress, "FileIO", fail_stream)
        with (
            pytest.raises(ERROR, match="writer lock cannot be opened"),
            writer_lock(destination),
        ):
            pytest.fail("failed lock stream setup entered publication")

    assert len(opened) == 1
    with pytest.raises(OSError, match="Bad file descriptor"):
        _ = os.fstat(opened[0])


def test_writer_lock_keeps_stream_setup_failure_before_close_failure(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Lock-stream cleanup errors remain secondary to setup failure."""
    destination = tmp_path / PROGRESS_NAME
    setup_failure = "injected writer lock stream setup failure"
    close_failure = "injected raw lock descriptor close failure"
    actual_close = os.close
    writer_lock = cast("WriterLock", vars(progress)["_writer_lock"])

    def fail_stream(descriptor: int, mode: str, *, closefd: bool) -> None:
        del descriptor, mode, closefd
        raise OSError(setup_failure)

    def fail_close(descriptor: int) -> None:
        actual_close(descriptor)
        raise OSError(close_failure)

    with monkeypatch.context() as context:
        context.setattr(progress, "FileIO", fail_stream)
        context.setattr(os, "close", fail_close)
        with (
            pytest.raises(
                ERROR, match="writer lock cannot be opened"
            ) as caught,
            writer_lock(destination),
        ):
            pytest.fail("failed lock stream setup entered publication")

    cause = caught.value.__context__
    assert isinstance(cause, OSError)
    assert str(cause) == setup_failure
    assert getattr(cause, "__notes__", None) == [
        f"writer lock descriptor cleanup also failed: {close_failure}"
    ]


def test_writer_lock_rejects_linked_parent(tmp_path: Path) -> None:
    """The internal lock primitive rejects a redirected parent directory."""
    linked, target = _linked_directory(tmp_path, "linked-lock-parent")
    destination = linked / PROGRESS_NAME
    writer_lock = cast("WriterLock", vars(progress)["_writer_lock"])

    with (
        pytest.raises(ERROR, match="progress writer lock path is linked"),
        writer_lock(destination),
    ):
        pass
    assert not (target / f"{PROGRESS_NAME}.lock").exists()


def test_canonical_roundtrip_and_atomic_replace(tmp_path: Path) -> None:
    """Write, replace, and read one complete canonical sidecar."""
    original = _sidecar(tmp_path)
    destination = progress.write_atomic(original)
    assert progress.read(destination) == original

    updated = replace(
        original,
        active_elapsed_ns=700,
        updated_at="2026-08-06T14:00:03Z",
        units_completed=21,
        wall_elapsed_ns=860,
    )
    assert progress.write_atomic(updated) == destination
    assert progress.read(destination) == updated
    assert not tuple(destination.parent.glob(f".{destination.name}.*.tmp"))
    document = progress.to_document(progress.read(destination))
    assert document["units_total"] is None


def test_loads_rejects_foreign_text_types() -> None:
    """Direct JSON parsing admits exact text and never decoder aliases."""
    foreign_values = (object(), b"{}", bytearray(b"{}"))
    for value in foreign_values:
        with pytest.raises(ERROR, match="JSON text must use exact string type"):
            _ = progress.loads(cast("str", value))


def test_public_numeric_rendering_rejects_host_decimal_limits(
    tmp_path: Path,
) -> None:
    """Unrenderable large ints fail as typed metadata admission errors."""
    host_digit_limit = sys.get_int_max_str_digits()
    if host_digit_limit == 0:
        pytest.skip("host integer-to-decimal conversion is unlimited")
    enormous = cast("int", 10**host_digit_limit)
    with pytest.raises(ERROR, match="seed cannot be rendered as decimal"):
        _ = progress.resume_compatibility_fingerprint(
            replace(_resume_identity(), seed=enormous)
        )
    for helper in (progress.checkpoint_path, progress.partial_path):
        with pytest.raises(ERROR):
            _ = helper(tmp_path / "program.malbolge", enormous)
    candidate = replace(_sidecar(tmp_path), units_completed=enormous)
    with pytest.raises(ERROR):
        _ = progress.encode(candidate)
    with pytest.raises(ERROR):
        _ = progress.render_summary(candidate)
    metadata = progress.PortableCheckpointMetadata(
        checkpoint_sequence=1,
        payload_sha256=SOURCE_HASH,
        stage="candidate-search",
        state_codec="typed-ir-v1",
        units_completed=enormous,
    )
    with pytest.raises(ERROR):
        _ = progress.render_checkpoint_metadata(metadata)
    with pytest.raises(ERROR):
        _ = progress.encode_portable_checkpoint(
            _resume_identity(),
            progress.PortableCheckpointPosition(
                checkpoint_sequence=1,
                stage="candidate-search",
                units_completed=enormous,
            ),
            "typed-ir-v1",
            payload=b"state",
        )
    with pytest.raises(ERROR):
        _ = progress.write_atomic(candidate)
    assert not Path(candidate.progress_path).exists()
    elapsed_ns = 7
    timer = progress.ProgressTimer.start(
        clock=SequenceClock([enormous, enormous + elapsed_ns])
    )
    assert timer.snapshot().wall_elapsed_ns == elapsed_ns


def test_host_decimal_ceiling_remains_admitted_when_representable(
    tmp_path: Path,
) -> None:
    """Typed overflow admission does not invent a lower decimal ceiling."""
    host_digit_limit = sys.get_int_max_str_digits()
    if host_digit_limit == 0:
        pytest.skip("host integer-to-decimal conversion is unlimited")
    largest_power = cast("int", 10 ** (host_digit_limit - 1))
    identity = replace(_resume_identity(), seed=largest_power)
    fingerprint = progress.resume_compatibility_fingerprint(identity)
    sidecar = replace(
        _sidecar(tmp_path),
        compatibility_fingerprint=fingerprint,
        seed=largest_power,
    )
    encoded = progress.encode(sidecar)
    assert progress.loads(encoded.decode("utf-8")) == sidecar
    assert len(encoded) < SIDECAR_WIRE_LIMIT


@pytest.mark.parametrize(
    "oversized_text",
    [
        " " * (SIDECAR_WIRE_LIMIT + 1),
        "é" * (SIDECAR_WIRE_LIMIT // 2 + 1),
    ],
    ids=["ascii", "multibyte-utf8"],
)
def test_direct_progress_parser_rejects_oversized_wire_before_json(
    oversized_text: str,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Direct parser input shares the bounded progress-pointer wire budget."""

    def prohibit_json_parser(*args: object, **kwargs: object) -> None:
        del args, kwargs
        pytest.fail("oversized progress JSON reached the decoder")

    with monkeypatch.context() as context:
        context.setattr(json, "loads", prohibit_json_parser)
        with pytest.raises(
            ERROR, match="progress sidecar exceeds maximum byte"
        ):
            _ = progress.loads(oversized_text)


def test_loads_and_reads_reject_overbudget_canonical_metadata(
    tmp_path: Path,
) -> None:
    """A smaller noncanonical UTF-8 spelling cannot evade the wire budget."""
    sidecar = replace(_sidecar(tmp_path), source_path="é" * 180_000)
    noncanonical = json.dumps(
        progress.to_document(sidecar), ensure_ascii=False, sort_keys=True
    )
    payload = noncanonical.encode("utf-8")
    assert len(payload) < SIDECAR_WIRE_LIMIT
    assert len(progress.encode(sidecar)) > SIDECAR_WIRE_LIMIT

    with pytest.raises(ERROR, match="progress sidecar exceeds maximum byte"):
        _ = progress.loads(noncanonical)
    pointer = Path(sidecar.progress_path)
    _ = pointer.write_bytes(payload)
    with pytest.raises(ERROR, match="progress sidecar exceeds maximum byte"):
        _ = progress.read(pointer)


@pytest.mark.parametrize("source", ["pointer", "checkpoint"])
def test_progress_json_decoders_reject_foreign_mapping_without_dispatch(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    source: str,
) -> None:
    """Parser results must be native objects before mapping-method access."""

    class ForeignMapping(dict[str, object]):
        pass

    invoked: list[bool] = []

    def hostile_items(_self: object) -> None:
        invoked.append(True)
        raise AssertionError("foreign decoded JSON mapping items invoked")

    def foreign_decoder(_text: str, **_kwargs: object) -> object:
        return ForeignMapping()

    pointer_json = progress.encode(_sidecar(tmp_path)).decode("utf-8")
    with monkeypatch.context() as context:
        context.setattr(ForeignMapping, "items", hostile_items)
        context.setattr(json, "loads", foreign_decoder)
        if source == "pointer":
            with pytest.raises(ERROR, match="must be an object"):
                _ = progress.loads(pointer_json)
        else:
            decoder = cast(
                "Callable[[bytes], object]",
                vars(progress)["_decode_portable_checkpoint_document"],
            )
            with pytest.raises(ERROR, match="must be an object"):
                _ = decoder(b"{}")
    assert not invoked


@pytest.mark.parametrize("mode", ["direct", "file", "operator"])
def test_progress_json_rejects_substituted_native_document(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
    mode: str,
) -> None:
    """Decoded progress fields must agree with the physical JSON source."""
    authentic = _sidecar(tmp_path)
    text = progress.encode(authentic).decode("utf-8")
    destination = Path(authentic.progress_path)
    _ = destination.write_text(text, encoding="utf-8")
    forged = progress.to_document(
        replace(authentic, operation_id="swapped-operation")
    )

    def substituted_loads(_text: str, **_kwargs: object) -> object:
        return forged

    with monkeypatch.context() as context:
        context.setattr(json, "loads", substituted_loads)
        if mode == "operator":
            assert progress.main([str(destination)]) == 1
        elif mode == "file":
            with pytest.raises(ERROR, match="JSON decoder providers disagree"):
                _ = progress.read(destination)
        else:
            with pytest.raises(ERROR, match="JSON decoder providers disagree"):
                _ = progress.loads(text)
    if mode == "operator":
        captured = capsys.readouterr()
        assert not captured.out
        assert "JSON decoder providers disagree" in captured.err


@pytest.mark.parametrize("surface", ["pointer", "checkpoint"])
def test_progress_rejects_joint_midcall_json_decoder_forgery(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    surface: str,
) -> None:
    """A primary loader cannot mint a matching fake reference decoder."""
    if surface == "pointer":
        sidecar = _sidecar(tmp_path)
        wire = progress.encode(sidecar).decode("utf-8")
        forged = progress.to_document(
            replace(sidecar, operation_id="forged-operation")
        )
    else:
        checkpointed = _checkpointed(_sidecar(tmp_path), partial=None)
        wire = progress.encode_portable_checkpoint(
            _resume_identity(),
            _checkpoint_position(checkpointed),
            "test-codec",
            payload=b"state",
        )
        forged = cast("dict[str, object]", json.loads(wire))
        forged["stage"] = "forged-stage"

    class ForgedReferenceDecoder:
        def __init__(self, *, object_pairs_hook: object) -> None:
            del object_pairs_hook

        def decode(self, _text: str) -> object:
            return forged

    with monkeypatch.context() as context:

        def injected_loader(_text: str, **_kwargs: object) -> object:
            context.setattr(json, "JSONDecoder", ForgedReferenceDecoder)
            return forged

        context.setattr(json, "loads", injected_loader)
        diagnostic = (
            "JSON decoder providers disagree"
            if surface == "pointer"
            else "checkpoint JSON decoder providers disagree"
        )
        if surface == "pointer":
            with pytest.raises(ERROR, match=diagnostic):
                _ = progress.loads(cast("str", wire))
        else:
            decoder = cast(
                "Callable[[bytes], object]",
                vars(progress)["_decode_portable_checkpoint_document"],
            )
            with pytest.raises(ERROR, match=diagnostic):
                _ = decoder(cast("bytes", wire))


def test_duplicate_and_unknown_json_keys_fail_closed(tmp_path: Path) -> None:
    """JSON transport cannot overwrite authority or extend v1 silently."""
    sidecar = _sidecar(tmp_path)
    text = progress.encode(sidecar).decode("utf-8")
    duplicate_schema = f"{SCHEMA_FIELD},{SCHEMA_FIELD}"
    duplicate = text.replace(SCHEMA_FIELD, duplicate_schema, 1)
    with pytest.raises(ERROR, match="duplicate"):
        _ = progress.loads(duplicate)

    document = progress.to_document(sidecar)
    document["future_field"] = True
    with pytest.raises(ERROR, match="unknown"):
        _ = progress.loads(json.dumps(document))

    missing_revision = progress.to_document(sidecar)
    del missing_revision["repository_revision"]
    with pytest.raises(ERROR, match="missing progress keys"):
        _ = progress.loads(json.dumps(missing_revision))

    digit_count = 5_000
    huge_integer = '{"x":' + ("9" * digit_count) + "}"
    expected_failure = (
        "invalid progress JSON"
        if 0 < sys.get_int_max_str_digits() < digit_count
        else "missing progress keys"
    )
    with pytest.raises(ERROR, match=expected_failure):
        _ = progress.loads(huge_integer)


@pytest.mark.parametrize(
    "source_name",
    [
        "",
        ".",
        "..",
        "nested/",
        "nested/.",
        "nested/..",
        "source\x00evil.c",
        "source\ud800evil.c",
    ],
)
def test_source_path_rejects_host_unrepresentable_filenames(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    source_name: str,
) -> None:
    """Impossible source names cannot become durable provenance metadata."""
    original = _sidecar(tmp_path)
    invalid = replace(original, source_path=source_name)
    with pytest.raises(ERROR, match=r"source[_ ]path"):
        _ = progress.validate(invalid)
    with pytest.raises(ERROR, match=r"source[_ ]path"):
        _ = progress.write_atomic(invalid)
    checkpoint = b"admitted-checkpoint-data"
    generation = _checkpointed(invalid, checkpoint=checkpoint, partial=None)
    with pytest.raises(ERROR, match=r"source[_ ]path"):
        _ = progress.write_checkpoint_generation(generation, checkpoint)
    assert generation.checkpoint_path is not None
    assert not Path(generation.checkpoint_path).exists()

    document = progress.to_document(original)
    document["source_path"] = source_name
    wire = json.dumps(document)
    with pytest.raises(ERROR, match=r"source[_ ]path"):
        _ = progress.loads(wire)
    destination = Path(original.progress_path)
    _ = destination.write_text(wire, encoding="utf-8")
    assert progress.main([str(destination)]) == 1
    captured = capsys.readouterr()
    assert not captured.out
    assert INSPECTION_FAILED_PREFIX in captured.err


@pytest.mark.parametrize(
    "source_name",
    ["source.c", "nested/../source.c", "nested/./source.c"],
)
def test_source_path_preserves_unresolved_relative_provenance(
    tmp_path: Path,
    source_name: str,
) -> None:
    """Admission keeps valid lexical path text without opening the source."""
    original = replace(_sidecar(tmp_path), source_path=source_name)
    destination = progress.write_atomic(original)
    assert progress.read(destination).source_path == source_name


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="POSIX filesystem byte-backed names are platform-specific",
)
def test_source_path_retains_valid_posix_byte_backed_provenance(
    tmp_path: Path,
) -> None:
    """Source identity accepts real POSIX byte filenames without rewriting."""
    source = tmp_path / ("source-" + os.fsdecode(bytes((255,))) + ".c")
    sidecar = replace(_sidecar(tmp_path), source_path=str(source))
    destination = progress.write_atomic(sidecar)
    assert progress.read(destination).source_path == str(source)
    assert os.fsencode(progress.read(destination).source_path) == os.fsencode(
        source
    )


@pytest.mark.parametrize("kind", [ValueError, RecursionError])
def test_progress_json_host_decoder_error_does_not_invoke_foreign_formatter(
    monkeypatch: pytest.MonkeyPatch,
    kind: type[Exception],
) -> None:
    """A foreign decoder's formatter must not replace typed JSON rejection."""

    class HostileDecoderError(kind):
        @override
        def __str__(self) -> str:
            raise AssertionError("foreign JSON exception formatter was invoked")

    failure = HostileDecoderError("untrusted parser fault")

    def fail_json(*_args: object, **_kwargs: object) -> object:
        raise failure

    with monkeypatch.context() as context:
        context.setattr(json, "loads", fail_json)
        with pytest.raises(ERROR, match="invalid progress JSON") as caught:
            _ = progress.loads("{}")
    assert (
        caught.value.__context__ is failure or caught.value.__cause__ is failure
    )


@pytest.mark.parametrize("kind", [ValueError, RecursionError])
def test_checkpoint_json_host_decoder_error_does_not_invoke_foreign_formatter(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    kind: type[Exception],
) -> None:
    """Checkpoint decoding retains typed errors on foreign parser faults."""

    class HostileDecoderError(kind):
        @override
        def __str__(self) -> str:
            raise AssertionError(
                "foreign checkpoint exception formatter invoked"
            )

    checkpoint = b"{}\n"
    sidecar = _checkpointed(
        _sidecar(tmp_path), checkpoint=checkpoint, partial=None
    )
    failure = HostileDecoderError("untrusted checkpoint parser fault")

    def fail_json(*_args: object, **_kwargs: object) -> object:
        raise failure

    with monkeypatch.context() as context:
        context.setattr(json, "loads", fail_json)
        with pytest.raises(ERROR, match="invalid checkpoint JSON") as caught:
            _ = progress.decode_portable_checkpoint(
                sidecar, "test-codec", checkpoint
            )
    assert (
        caught.value.__context__ is failure or caught.value.__cause__ is failure
    )


@pytest.mark.parametrize(
    "failure_type",
    [TypeError, AttributeError, IndexError, OverflowError, LookupError],
)
@pytest.mark.parametrize(
    "surface", ["progress-primary", "progress-reference", "checkpoint"]
)
def test_json_decoder_unexpected_faults_remain_typed_and_keep_cause(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    surface: str,
    failure_type: type[Exception],
) -> None:
    """Ordinary decoder faults stay within the JSON API boundary."""
    failure = failure_type("injected ordinary decoder failure")
    text = progress.encode(_sidecar(tmp_path)).decode("utf-8")
    native_decoder = json.JSONDecoder

    def failing_loads(_text: str, **_kwargs: object) -> object:
        raise failure

    def native_loads(source: str, **_kwargs: object) -> object:
        return cast("object", native_decoder().decode(source))

    class FailingReferenceDecoder:
        def __init__(self, **_kwargs: object) -> None:
            pass

        def decode(self, _source: str) -> object:
            raise failure

    with monkeypatch.context() as context:
        if surface == "progress-reference":
            context.setattr(json, "loads", native_loads)
            context.setattr(json, "JSONDecoder", FailingReferenceDecoder)
        else:
            context.setattr(json, "loads", failing_loads)
        if surface == "checkpoint":
            decoder = cast(
                "Callable[[bytes], object]",
                vars(progress)["_decode_portable_checkpoint_document"],
            )
            with pytest.raises(
                ERROR,
                match="invalid checkpoint JSON"
                if surface == "checkpoint"
                else "invalid progress JSON",
            ) as captured:
                _ = decoder(b"{}\n")
        else:
            with pytest.raises(
                ERROR,
                match="invalid checkpoint JSON"
                if surface == "checkpoint"
                else "invalid progress JSON",
            ) as captured:
                _ = progress.loads(text)
    assert captured.value.__cause__ is failure


def test_progress_parser_rejects_builtin_error_with_foreign_argument(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Even built-in exceptions may contain untrusted formatted arguments."""

    class HostileArgument:
        @override
        def __str__(self) -> str:
            raise AssertionError("foreign exception argument was formatted")

    failure = ValueError(HostileArgument())

    def fail_json(*_args: object, **_kwargs: object) -> object:
        raise failure

    with monkeypatch.context() as context:
        context.setattr(json, "loads", fail_json)
        with pytest.raises(
            ERROR, match="invalid progress JSON: ValueError"
        ) as caught:
            _ = progress.loads("{}")
    assert (
        caught.value.__context__ is failure or caught.value.__cause__ is failure
    )


def test_read_preserves_primary_error_under_hostile_filesystem_formatter(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A foreign filesystem failure cannot replace the typed read category."""

    class HostileReadError(OSError):
        @override
        def __str__(self) -> str:
            raise AssertionError("foreign file error formatter invoked")

        @override
        def __getattribute__(self, name: str) -> object:
            if name == "__notes__":
                raise AssertionError("foreign notes accessor invoked")
            return cast("object", super().__getattribute__(name))

    failure = HostileReadError("untrusted filesystem failure")

    def fail_read(*_args: object, **_kwargs: object) -> bytes:
        raise failure

    with monkeypatch.context() as context:
        context.setattr(progress, "_read_regular_bytes", fail_read)
        with pytest.raises(
            ERROR, match="progress sidecar is unavailable"
        ) as caught:
            _ = progress.read(tmp_path / PROGRESS_NAME)
    assert caught.value.__cause__ is failure


@pytest.mark.parametrize("attribute", ["args", "__notes__"])
def test_foreign_read_exception_descriptors_are_not_invoked(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    attribute: str,
) -> None:
    """Foreign descriptors must not replace failure or discard native notes."""

    class ForeignReadError(OSError):
        pass

    failure = ForeignReadError("injected read failure")
    failure.add_note("native cleanup receipt")
    observed: list[str] = []

    def foreign_descriptor(_error: ForeignReadError) -> object:
        observed.append(attribute)
        raise AssertionError("foreign exception descriptor was invoked")

    def fail_read(*_args: object, **_kwargs: object) -> bytes:
        raise failure

    with monkeypatch.context() as context:
        context.setattr(
            ForeignReadError,
            attribute,
            property(foreign_descriptor),
            raising=False,
        )
        context.setattr(progress, "_read_regular_bytes", fail_read)
        with pytest.raises(
            ERROR, match="progress sidecar is unavailable: ForeignReadError"
        ) as caught:
            _ = progress.read(tmp_path / PROGRESS_NAME)
    assert caught.value.__cause__ is failure
    assert getattr(caught.value, "__notes__", None) == [
        "native cleanup receipt"
    ]
    assert not observed


def test_foreign_exception_note_dictionary_get_is_not_invoked(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """An exception's dict subclass cannot replace native note retrieval."""

    class ForeignNotes(dict[str, object]):
        pass

    failure = OSError("injected read failure")
    failure.__dict__ = ForeignNotes({"__notes__": ["native cleanup receipt"]})
    observed: list[str] = []

    def foreign_get(_mapping: ForeignNotes, key: str) -> object:
        observed.append(key)
        raise AssertionError("foreign exception note lookup was invoked")

    def fail_read(*_args: object, **_kwargs: object) -> bytes:
        raise failure

    with monkeypatch.context() as context:
        context.setattr(ForeignNotes, "get", foreign_get)
        context.setattr(progress, "_read_regular_bytes", fail_read)
        with pytest.raises(
            ERROR, match="progress sidecar is unavailable"
        ) as caught:
            _ = progress.read(tmp_path / PROGRESS_NAME)
    assert caught.value.__cause__ is failure
    assert getattr(caught.value, "__notes__", None) == [
        "native cleanup receipt"
    ]
    assert not observed


@pytest.mark.parametrize(
    "mode", ["inspect", "checkpoint-info", "extract", "follow", "help"]
)
def test_cli_rejection_never_formats_hostile_progress_exception(
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
    mode: str,
) -> None:
    """Operator paths must retain nonzero status for hostile typed errors."""

    class HostileProgressError(progress.ProgressSidecarError):
        @override
        def __str__(self) -> str:
            raise AssertionError("foreign progress error formatter invoked")

    def fail_admission(*_args: object, **_kwargs: object) -> object:
        raise HostileProgressError("invalid progress pointer")

    invocations = {
        "inspect": ["missing.progress.json"],
        "checkpoint-info": ["--checkpoint-info", "missing.progress.json"],
        "extract": [
            "--extract-checkpoint",
            "test-codec",
            "missing.progress.json",
        ],
        "follow": ["--follow", "missing.progress.json"],
        "help": ["--help"],
    }
    with monkeypatch.context() as context:
        context.setattr(progress, "_read_canonical_pointer", fail_admission)
        if mode == "help":
            context.setattr(progress, "_write_operator_text", fail_admission)
        assert progress.main(invocations[mode]) == 1
    captured = capsys.readouterr()
    assert not captured.out
    assert "HostileProgressError" in captured.err


def test_progress_parser_retains_native_json_diagnostics() -> None:
    """Native JSON parser detail remains useful for malformed input."""
    with pytest.raises(ERROR, match="Expecting property name enclosed"):
        _ = progress.loads("{")


def test_checkpoint_parser_retains_native_json_diagnostics(
    tmp_path: Path,
) -> None:
    """Native checkpoint JSON rejections retain original decoder details."""
    checkpoint = b"{"
    sidecar = _checkpointed(
        _sidecar(tmp_path), checkpoint=checkpoint, partial=None
    )
    with pytest.raises(ERROR, match="Expecting property name enclosed"):
        _ = progress.decode_portable_checkpoint(
            sidecar, "test-codec", checkpoint
        )


def test_deep_json_progress_parser_and_cli_fail_closed(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Nested JSON never leaks recursion exceptions to operator inspection."""
    nested = ("[" * 100_000) + "null" + ("]" * 100_000)
    with pytest.raises(ERROR, match="invalid progress JSON"):
        _ = progress.loads(nested)

    destination = tmp_path / PROGRESS_NAME
    _ = destination.write_text(nested, encoding="utf-8")
    assert progress.main([str(destination)]) == 1
    captured = capsys.readouterr()
    assert not captured.out
    assert INSPECTION_FAILED_PREFIX in captured.err


def test_deep_portable_checkpoint_json_fails_closed(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Nested envelopes cannot produce partial checkpoint CLI output."""
    raw = (("[" * 100_000) + "null" + ("]" * 100_000)).encode("ascii")
    candidate = _checkpointed(_sidecar(tmp_path), checkpoint=raw, partial=None)
    with pytest.raises(ERROR, match="invalid checkpoint JSON"):
        _ = progress.decode_portable_checkpoint(candidate, "test-codec", raw)

    destination = progress.write_checkpoint_generation(candidate, raw)
    assert progress.main(["--checkpoint-info", str(destination)]) == 1
    captured = capsys.readouterr()
    assert not captured.out
    assert CHECKPOINT_INSPECTION_FAILED_PREFIX in captured.err
    command = ["--extract-checkpoint", "test-codec", str(destination)]
    assert progress.main(command) == 1
    captured = capsys.readouterr()
    assert not captured.out
    assert CHECKPOINT_EXTRACTION_FAILED_PREFIX in captured.err


def test_impossible_timing_and_units_fail(tmp_path: Path) -> None:
    """Impossible counters or elapsed-time partitions are rejected."""
    sidecar = _sidecar(tmp_path)
    with pytest.raises(ERROR, match="units_completed"):
        _ = progress.validate(
            replace(sidecar, units_completed=2, units_total=1)
        )
    with pytest.raises(ERROR, match="exactly partition"):
        _ = progress.validate(replace(sidecar, active_elapsed_ns=601))
    with pytest.raises(ERROR, match="precedes"):
        _ = progress.validate(
            replace(sidecar, updated_at="2026-08-06T13:59:59Z")
        )
    with pytest.raises(ERROR, match="valid UTC timestamp"):
        _ = progress.validate(
            replace(sidecar, updated_at="2026-02-30T14:00:01Z")
        )


def test_direct_records_reject_negative_or_boolean_numbers(
    tmp_path: Path,
) -> None:
    """In-memory construction has the same numeric domain as JSON parsing."""
    sidecar = _sidecar(tmp_path)
    for field_name in (
        "active_elapsed_ns",
        "checkpoint_elapsed_ns",
        "checkpoint_sequence",
        "partial_bytes",
        "paused_elapsed_ns",
        "seed",
        "serialization_elapsed_ns",
        "units_completed",
        "units_total",
        "verification_elapsed_ns",
        "wall_elapsed_ns",
    ):
        with pytest.raises(ERROR, match="non-negative integer"):
            _ = progress.validate(replace(sidecar, **{field_name: -1}))
    with pytest.raises(ERROR, match="non-negative integer"):
        _ = progress.validate(replace(sidecar, units_completed=True))


def test_resume_identity_mismatch_fails(tmp_path: Path) -> None:
    """Changed source or repository identity cannot reuse a checkpoint."""
    sidecar = _sidecar(tmp_path)
    stale_source = replace(sidecar, source_sha256="sha256:" + ("9" * 64))
    with pytest.raises(ERROR, match="fingerprint mismatch"):
        _ = progress.write_atomic(stale_source)

    stale_revision = replace(sidecar, repository_revision="b" * 40)
    with pytest.raises(ERROR, match="fingerprint mismatch"):
        _ = progress.write_atomic(stale_revision)

    invalid_revision = replace(sidecar, repository_revision="short")
    with pytest.raises(ERROR, match="lowercase 40-hex Git commit"):
        _ = progress.validate(invalid_revision)
    assert not Path(sidecar.progress_path).exists()


def test_checkpoint_and_partial_members_are_atomic(tmp_path: Path) -> None:
    """Torn or sequence-inconsistent generation metadata is never admitted."""
    sidecar = _sidecar(tmp_path)
    checkpoint = str(progress.checkpoint_path(sidecar.output_path, 1))
    partial = str(progress.partial_path(sidecar.output_path, 1))
    with pytest.raises(ERROR, match="checkpoint path/hash"):
        _ = progress.validate(
            replace(
                sidecar,
                checkpoint_path=checkpoint,
                checkpoint_sequence=1,
            )
        )
    with pytest.raises(ERROR, match="partial path/bytes"):
        _ = progress.validate(
            replace(
                sidecar,
                checkpoint_sequence=1,
                checkpoint_path=checkpoint,
                checkpoint_sha256=_digest(b"checkpoint"),
                partial_bytes=7,
                partial_path=partial,
            )
        )
    with pytest.raises(ERROR, match="does not match output and sequence"):
        _ = progress.validate(
            replace(
                _checkpointed(sidecar),
                checkpoint_path=str(
                    progress.checkpoint_path(sidecar.output_path, 2)
                ),
            )
        )
    assert progress.validate(_checkpointed(sidecar)) == _checkpointed(sidecar)


def test_fractional_utc_time_regression_fails_closed(tmp_path: Path) -> None:
    """Submicrosecond UTC regressions must not pass as equal timestamps."""
    running = _sidecar(tmp_path)
    later = replace(
        running,
        updated_at="2026-08-06T14:00:01.0000009Z",
    )
    earlier = replace(
        running,
        updated_at="2026-08-06T14:00:01.0000001Z",
    )
    assert progress.validate(later) == later
    assert progress.validate(earlier) == earlier
    with pytest.raises(ERROR, match="updated_at moved backward"):
        _ = progress.validate_transition(later, earlier)

    completed = _sidecar(tmp_path, status=progress.ProgressStatus.COMPLETED)
    invalid_completion = replace(
        completed,
        updated_at="2026-08-06T14:00:01.0000009Z",
        completed_at="2026-08-06T14:00:01.0000001Z",
    )
    with pytest.raises(ERROR, match="completed_at precedes updated_at"):
        _ = progress.validate(invalid_completion)


def test_fractional_utc_ordering_keeps_all_digits(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Observed transitions and equal fractional forms retain UTC order."""
    running = _sidecar(tmp_path)
    high = replace(
        running,
        updated_at="2026-08-06T14:00:01.000000900Z",
    )
    low = replace(
        running,
        updated_at="2026-08-06T14:00:01.000000001Z",
    )
    path = progress.write_atomic(high)

    def regress(interval: float) -> None:
        assert interval == FOLLOW_INTERVAL_SECONDS
        _ = path.write_bytes(progress.encode(low))

    follow = cast("Callable[..., int]", vars(progress)["_follow_path"])
    assert follow(path, wait=regress) == 1
    captured = capsys.readouterr()
    expected_failure = "observed updated_at moved backward"
    assert expected_failure in captured.err
    assert captured.out == progress.render_summary(high)

    same_instant = replace(
        high,
        updated_at="2026-08-06T14:00:01.0000009Z",
    )
    assert progress.validate_transition(high, same_instant) == same_instant
    assert progress.validate_transition(same_instant, high) == high

    invalid_start = replace(
        running,
        started_at="2026-08-06T14:00:01.0000009Z",
        updated_at="2026-08-06T14:00:01.0000001Z",
    )
    with pytest.raises(ERROR, match="updated_at precedes started_at"):
        _ = progress.validate(invalid_start)


def test_atomic_pointer_rejects_submicrosecond_rollback(
    tmp_path: Path,
) -> None:
    """A later writer cannot replace a durable pointer with an older instant."""
    first = _sidecar(tmp_path)
    newer = replace(
        first,
        updated_at="2026-08-06T14:00:01.00000095Z",
    )
    earlier = replace(
        first,
        updated_at="2026-08-06T14:00:01.00000094Z",
    )
    path = progress.write_atomic(newer)
    before = path.read_bytes()
    with pytest.raises(ERROR, match="updated_at moved backward"):
        _ = progress.write_atomic(earlier)
    assert path.read_bytes() == before
    assert progress.read(path) == newer


def test_transition_validation_rejects_stale_or_skipped_state(
    tmp_path: Path,
) -> None:
    """Lifecycle, counters, totals, and generations advance monotonically."""
    running = _sidecar(tmp_path)
    checkpointed = _checkpointed(running)
    assert progress.validate_transition(running, checkpointed) == checkpointed

    resumed = replace(
        checkpointed,
        active_elapsed_ns=checkpointed.active_elapsed_ns + 100,
        status=progress.ProgressStatus.RUNNING,
        updated_at="2026-08-06T14:00:03Z",
        wall_elapsed_ns=checkpointed.wall_elapsed_ns + 100,
    )
    assert progress.validate_transition(checkpointed, resumed) == resumed

    with pytest.raises(ERROR, match="skipped a generation"):
        _ = progress.validate_transition(
            running,
            _checkpointed(running, sequence=2),
        )
    with pytest.raises(ERROR, match="units_completed moved backward"):
        _ = progress.validate_transition(
            checkpointed,
            replace(resumed, units_completed=running.units_completed),
        )
    known_total = replace(running, units_total=100)
    with pytest.raises(ERROR, match="known units_total changed"):
        _ = progress.validate_transition(
            known_total,
            replace(
                known_total,
                units_total=101,
                updated_at="2026-08-06T14:00:03Z",
            ),
        )
    completed = replace(
        resumed,
        completed_at="2026-08-06T14:00:04Z",
        partial_bytes=None,
        partial_path=None,
        partial_sha256=None,
        status=progress.ProgressStatus.COMPLETED,
        updated_at="2026-08-06T14:00:04Z",
    )
    assert progress.validate_transition(resumed, completed) == completed
    with pytest.raises(ERROR, match="invalid progress transition"):
        _ = progress.validate_transition(completed, completed)


def test_immutable_publication_selects_platform_no_replace_primitive(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Windows rename and POSIX link publication both preserve exact bytes."""
    writer = cast(
        "ImmutableWriter",
        vars(progress)["_write_immutable"],
    )
    windows_destination = tmp_path / "windows-generation"
    _ = writer(
        windows_destination,
        WINDOWS_PAYLOAD,
        platform=progress.WINDOWS_PLATFORM,
    )
    assert windows_destination.read_bytes() == WINDOWS_PAYLOAD

    link_calls: list[tuple[Path, Path]] = []
    original_link = os.link

    def record_link(source: Path, destination: Path) -> None:
        link_calls.append((source, destination))
        original_link(source, destination)

    monkeypatch.setattr(os, "link", record_link)
    posix_destination = tmp_path / "posix-generation"
    _ = writer(
        posix_destination,
        POSIX_PAYLOAD,
        platform="posix",
    )
    assert posix_destination.read_bytes() == POSIX_PAYLOAD
    assert len(link_calls) == 1


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="Native POSIX hard-link receipt boundary",
)
@pytest.mark.parametrize("receipt", [False, True, 7, "linked"])
def test_immutable_link_requires_native_none_publication_receipt(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    receipt: object,
) -> None:
    """A forged link reply cannot certify an actual new generation."""
    destination = tmp_path / "noncanonical-link-generation"
    payload = b"immutable-payload"
    writer = cast("ImmutableWriter", vars(progress)["_write_immutable"])
    actual_link = os.link

    def link_then_forge(source: Path, target: Path) -> object:
        actual_link(source, target)
        return receipt

    with monkeypatch.context() as context:
        context.setattr(os, "link", link_then_forge)
        with pytest.raises(
            progress.ProgressSidecarDurabilityError,
            match=r"link.*receipt",
        ) as captured:
            _ = writer(destination, payload, platform="posix")
    assert captured.value.published_path == destination
    assert destination.read_bytes() == payload
    assert not tuple(tmp_path.glob(f".{destination.name}.*.tmp"))


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="Native POSIX hard-link receipt boundary",
)
@pytest.mark.parametrize("existing", [False, True], ids=["missing", "foreign"])
def test_immutable_link_forged_without_publication_is_not_committed(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    *,
    existing: bool,
) -> None:
    """A forged reply cannot commit a missing or unrelated destination."""
    destination = tmp_path / "unpublished-link-generation"
    foreign = b"unrelated-foreign-generation"
    if existing:
        _ = destination.write_bytes(foreign)
    writer = cast("ImmutableWriter", vars(progress)["_write_immutable"])

    def forged_link(_source: Path, _target: Path) -> bool:
        del _source, _target
        return True

    with monkeypatch.context() as context:
        context.setattr(os, "link", forged_link)
        with pytest.raises(ERROR, match=r"link.*receipt") as captured:
            _ = writer(destination, b"opaque-payload", platform="posix")
    assert not isinstance(
        captured.value, progress.ProgressSidecarCommittedError
    )
    assert destination.exists() is existing
    if existing:
        assert destination.read_bytes() == foreign
    assert not tuple(tmp_path.glob(f".{destination.name}.*.tmp"))


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="Native POSIX hard-link receipt boundary",
)
def test_forged_link_receipt_stops_generation_pointer_publication(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A linked-but-untrusted checkpoint cannot authorize its JSON pointer."""
    checkpoint = b"untrusted-link-checkpoint"
    sidecar = _checkpointed(
        _sidecar(tmp_path), checkpoint=checkpoint, partial=None
    )
    destination = Path(sidecar.checkpoint_path or "")
    actual_link = os.link

    def forged_link(source: Path, target: Path) -> bool:
        actual_link(source, target)
        return True

    with monkeypatch.context() as context:
        context.setattr(os, "link", forged_link)
        with pytest.raises(
            progress.ProgressSidecarDurabilityError,
            match=r"link.*receipt",
        ) as captured:
            _ = progress.write_checkpoint_generation(sidecar, checkpoint)
    assert captured.value.published_path == destination
    assert destination.read_bytes() == checkpoint
    assert not Path(sidecar.progress_path).exists()
    assert not tuple(tmp_path.glob(f".{destination.name}.*.tmp"))


@pytest.mark.parametrize("existing", [False, True], ids=["missing", "matching"])
def test_immutable_publication_rejects_foreign_collision_exception(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    *,
    existing: bool,
) -> None:
    """Only a native no-replace collision may reuse a verified generation."""

    class ForeignExistsError(FileExistsError):
        @override
        def __str__(self) -> str:
            raise AssertionError("foreign collision exception was formatted")

    payload = b"immutable-verified-payload"
    destination = tmp_path / "immutable-generation"
    if existing:
        _ = destination.write_bytes(payload)
    writer = cast("ImmutableWriter", vars(progress)["_write_immutable"])
    calls: list[Path] = []

    def forged_collision(
        _temporary: Path,
        target: Path,
        *,
        platform: str = os.name,
    ) -> None:
        del _temporary, platform
        calls.append(target)
        raise ForeignExistsError("not-a-genuine-collision")

    with monkeypatch.context() as context:
        context.setattr(progress, "_publish_no_replace", forged_collision)
        with pytest.raises(ERROR, match="publication failed"):
            _ = writer(destination, payload, platform="posix")

    assert calls == [destination]
    assert destination.exists() is existing
    if existing:
        assert destination.read_bytes() == payload
    assert not tuple(tmp_path.glob(".*.tmp"))


def test_immutable_publication_wraps_disappearing_collision(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A raced-away immutable destination remains a typed sidecar failure."""
    writer = cast(
        "ImmutableWriter",
        vars(progress)["_write_immutable"],
    )

    def collide_then_disappear(
        _temporary: Path,
        _destination: Path,
        *,
        platform: str = os.name,
    ) -> None:
        del _temporary, _destination, platform
        raise FileExistsError

    monkeypatch.setattr(progress, "_publish_no_replace", collide_then_disappear)
    destination = tmp_path / "raced-generation"
    with pytest.raises(ERROR, match="publication failed"):
        _ = writer(destination, b"payload", platform="posix")


def test_sidecar_rejects_reused_fingerprint_under_forged_sha256_provider(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A changed source must not inherit another source's resume identity."""
    original = _sidecar(tmp_path)
    changed = replace(original, source_sha256="sha256:" + ("4" * 64))
    canonical = json.dumps(
        asdict(_resume_identity()),
        ensure_ascii=True,
        separators=(",", ":"),
        sort_keys=True,
    ).encode("ascii")

    with monkeypatch.context() as context:
        context.setattr(
            progress, "sha256", lambda payload=b"": sha256(canonical)
        )
        with pytest.raises(ERROR, match="SHA-256 providers disagree"):
            _ = progress.validate(changed)


def test_write_atomic_rejects_unavailable_or_corrupt_generation(
    tmp_path: Path,
) -> None:
    """Direct pointer publication cannot reference missing or corrupt bytes."""
    checkpoint = b"checkpoint-state-v1"
    partial = b"partial-malbolge-v1"
    sidecar = _checkpointed(
        _sidecar(tmp_path),
        checkpoint=checkpoint,
        partial=partial,
    )
    destination = Path(sidecar.progress_path)
    with pytest.raises(ERROR, match="checkpoint payload is unavailable"):
        _ = progress.write_atomic(sidecar)
    assert not destination.exists()

    checkpoint_path = Path(sidecar.checkpoint_path or "")
    _ = checkpoint_path.write_bytes(b"corrupt-checkpoint")
    with pytest.raises(ERROR, match="checkpoint bytes do not match"):
        _ = progress.write_atomic(sidecar)
    assert not destination.exists()

    _ = checkpoint_path.write_bytes(checkpoint)
    partial_path = Path(sidecar.partial_path or "")
    # Corrupt the digest while preserving length; size drift is checked first.
    _ = partial_path.write_bytes(b"x" * len(partial))
    with pytest.raises(ERROR, match="partial bytes do not match"):
        _ = progress.write_atomic(sidecar)
    assert not destination.exists()

    _ = partial_path.write_bytes(partial)
    assert progress.write_atomic(sidecar) == destination
    assert progress.read(destination) == sidecar


def test_write_atomic_rejects_corrupt_checkpoint_under_forged_sha256_provider(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """One substituted digest provider cannot certify altered durable state."""
    checkpoint = b"checkpoint-state-v1"
    corrupted = b"X" + checkpoint[1:]
    sidecar = _checkpointed(
        _sidecar(tmp_path), checkpoint=checkpoint, partial=None
    )
    _ = Path(sidecar.checkpoint_path or "").write_bytes(corrupted)
    destination = Path(sidecar.progress_path)

    # Native SHA-256 claims the retained good digest for corrupted state;
    # other validation and staging calls still see the real constructor.
    with monkeypatch.context() as context:
        context.setattr(
            progress,
            "sha256",
            lambda payload=b"": sha256(
                checkpoint if payload == corrupted else payload
            ),
        )
        with pytest.raises(ERROR, match="SHA-256 providers disagree"):
            _ = progress.write_atomic(sidecar)

    assert not destination.exists()


@pytest.mark.parametrize("failure_type", [OSError, ValueError, RuntimeError])
def test_checkpoint_generation_wraps_immutable_publication_oserror(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    failure_type: type[Exception],
) -> None:
    """Keep immutable filesystem failures inside the sidecar boundary."""
    checkpoint = b"checkpoint-state-v1"
    sidecar = _checkpointed(
        _sidecar(tmp_path),
        checkpoint=checkpoint,
        partial=None,
    )

    def fail_publication(
        destination: Path,
        payload: bytes,
        *,
        platform: str = os.name,
    ) -> Path:
        del destination, payload, platform
        message = "injected immutable publication failure"
        raise failure_type(message)

    monkeypatch.setattr(progress, "_write_immutable", fail_publication)
    with pytest.raises(
        ERROR,
        match="immutable progress payload publication failed",
    ):
        _ = progress.write_checkpoint_generation(sidecar, checkpoint)
    assert not Path(sidecar.progress_path).exists()


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="POSIX directory fsync and no-follow flags are platform-specific",
)
def test_durability_sync_rejects_regular_file_parent(tmp_path: Path) -> None:
    """Synchronizing a regular inode cannot prove directory durability."""
    parent = tmp_path / "not-a-directory"
    _ = parent.write_bytes(b"regular-file-not-directory")
    flusher = cast("Callable[..., None]", vars(progress)["_flush_parent"])
    with pytest.raises((OSError, ERROR)):
        flusher(parent, platform="posix")


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="POSIX directory symlinks are platform-specific",
)
def test_durability_sync_rejects_linked_parent(tmp_path: Path) -> None:
    """A redirected parent must not be accepted as durability evidence."""
    parent = tmp_path / "real-parent"
    parent.mkdir()
    alias = tmp_path / "linked-parent"
    try:
        alias.symlink_to(parent, target_is_directory=True)
    except (NotImplementedError, OSError) as error:
        pytest.skip(f"directory symlinks unavailable on this host: {error}")
    flusher = cast("Callable[..., None]", vars(progress)["_flush_parent"])
    with pytest.raises((OSError, ERROR)):
        flusher(alias, platform="posix")


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="POSIX parent relocation is platform-specific",
)
def test_sidecar_durability_rejects_parent_link_swap_after_sync(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A committed pointer reports uncertain durability after a parent swap."""
    parent = tmp_path / "job"
    parent.mkdir()
    detached = tmp_path / "detached-job"
    sidecar = _sidecar(parent)
    destination = Path(sidecar.progress_path)
    original_fsync = os.fsync

    def relocate_after_sync(descriptor: int) -> None:
        original_fsync(descriptor)
        if stat.S_ISDIR(os.fstat(descriptor).st_mode):
            _ = parent.rename(detached)
            parent.symlink_to(detached, target_is_directory=True)

    with monkeypatch.context() as context:
        context.setattr(os, "fsync", relocate_after_sync)
        with pytest.raises(
            progress.ProgressSidecarDurabilityError,
            match="durability",
        ) as captured:
            _ = progress.write_atomic(sidecar)
    assert captured.value.published_path == destination
    assert (detached / destination.name).exists()
    assert parent.is_symlink()


def _swap_real_parent(parent: Path, detached: Path) -> None:
    _ = parent.rename(detached)
    parent.mkdir()


def _sync_then_swap_real_parent(
    parent: Path, detached: Path
) -> Callable[[int], None]:
    original_fsync = os.fsync

    def sync_then_swap(descriptor: int) -> None:
        original_fsync(descriptor)
        if stat.S_ISDIR(os.fstat(descriptor).st_mode):
            _swap_real_parent(parent, detached)

    return sync_then_swap


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="POSIX parent relocation is platform-specific",
)
@pytest.mark.parametrize("after_open", [True, False])
def test_sidecar_durability_rejects_real_parent_inode_replacement(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    *,
    after_open: bool,
) -> None:
    """A different real directory cannot confirm the old parent's fsync."""
    parent = tmp_path / "job"
    parent.mkdir()
    detached = tmp_path / "detached-job"
    candidate = _sidecar(parent)
    destination = Path(candidate.progress_path)

    with monkeypatch.context() as context:
        if after_open:
            original_open = os.open
            parent_opens = 0

            def swap_during_durability_open(
                path: Path, flags: int, mode: int = 0o777
            ) -> int:
                nonlocal parent_opens
                descriptor = original_open(path, flags, mode)
                directory_flag = cast("int", getattr(os, "O_DIRECTORY", 0))
                if Path(path) == parent and flags & directory_flag:
                    parent_opens += 1
                    if parent_opens == DURABILITY_DIRECTORY_OPEN_COUNT:
                        _swap_real_parent(parent, detached)
                return descriptor

            context.setattr(os, "open", swap_during_durability_open)
        else:
            context.setattr(
                os, "fsync", _sync_then_swap_real_parent(parent, detached)
            )
        with pytest.raises(
            progress.ProgressSidecarDurabilityError,
            match="durability",
        ) as captured:
            _ = progress.write_atomic(candidate)
    assert captured.value.published_path == destination
    assert not destination.exists()
    assert (detached / destination.name).exists()


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="POSIX parent relocation is platform-specific",
)
def test_checkpoint_durability_rejects_real_parent_inode_replacement(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A committed immutable member cannot certify a replaced parent."""
    parent = tmp_path / "checkpoint-job"
    parent.mkdir()
    detached = tmp_path / "detached-checkpoint-job"
    payload = b"verified-checkpoint-bytes"
    candidate = _checkpointed(
        _sidecar(parent), checkpoint=payload, partial=None
    )
    checkpoint = Path(candidate.checkpoint_path or "")
    with monkeypatch.context() as context:
        context.setattr(
            os, "fsync", _sync_then_swap_real_parent(parent, detached)
        )
        with pytest.raises(
            progress.ProgressSidecarDurabilityError,
            match="durability",
        ) as captured:
            _ = progress.write_checkpoint_generation(candidate, payload)
    assert captured.value.published_path == checkpoint
    assert (detached / checkpoint.name).read_bytes() == payload
    assert not Path(candidate.progress_path).exists()


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="POSIX directory durability receipt admission is platform-specific",
)
@pytest.mark.parametrize("publication", ["pointer", "checkpoint"])
@pytest.mark.parametrize("receipt_kind", ["descriptor", "path"])
@pytest.mark.parametrize("phase", [1, 2])
def test_durability_rejects_foreign_directory_metadata(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    publication: str,
    receipt_kind: str,
    phase: int,
) -> None:
    """Neither directory fsync phase can trust foreign inode metadata."""
    parent = tmp_path / "job"
    parent.mkdir()
    sidecar = _sidecar(parent)
    checkpoint = b"checkpoint-state"
    candidate = _checkpointed(sidecar, checkpoint=checkpoint, partial=None)
    destination = (
        Path(sidecar.progress_path)
        if publication == "pointer"
        else Path(candidate.checkpoint_path or "")
    )
    original_fstat = os.fstat
    original_stat = Path.stat
    receipts = 0
    target_phase = phase + (
        DURABILITY_DIRECTORY_OPEN_COUNT
        if publication == POINTER_READER_MEMBER
        else 0
    )

    class ForeignStat:
        def __getattr__(self, field: str) -> object:
            raise AssertionError(
                f"foreign durability metadata accessed: {field}"
            )

    def foreign_fstat(descriptor: int) -> os.stat_result:
        nonlocal receipts
        native = original_fstat(descriptor)
        if stat.S_ISDIR(native.st_mode):
            receipts += 1
            if receipts == target_phase:
                return cast("os.stat_result", cast("object", ForeignStat()))
        return native

    def foreign_stat(
        path: Path, *, follow_symlinks: bool = True
    ) -> os.stat_result:
        nonlocal receipts
        native = original_stat(path, follow_symlinks=follow_symlinks)
        if path == parent and not follow_symlinks:
            receipts += 1
            if receipts == target_phase:
                return cast("os.stat_result", cast("object", ForeignStat()))
        return native

    with monkeypatch.context() as context:
        if receipt_kind == "descriptor":
            context.setattr(os, "fstat", foreign_fstat)
        else:
            context.setattr(Path, "stat", foreign_stat)
        if publication == "pointer":
            with pytest.raises(
                progress.ProgressSidecarDurabilityError,
                match=r"native os.stat_result",
            ) as captured:
                _ = progress.write_atomic(sidecar)
        else:
            with pytest.raises(
                progress.ProgressSidecarDurabilityError,
                match=r"native os.stat_result",
            ) as captured:
                _ = progress.write_checkpoint_generation(candidate, checkpoint)
    assert receipts == target_phase
    assert captured.value.published_path == destination
    assert destination.is_file()
    if publication == "checkpoint":
        assert destination.read_bytes() == checkpoint
        assert not Path(sidecar.progress_path).exists()


def _mock_directory_descriptor(
    context: pytest.MonkeyPatch, path: Path, descriptor: int
) -> None:
    def opened_directory(directory: Path, flags: int) -> int:
        del flags
        assert directory == path
        return descriptor

    def descriptor_stat(observed: int) -> os.stat_result:
        assert observed == descriptor
        return path.stat()

    context.setattr(os, "open", opened_directory)
    context.setattr(os, "fstat", descriptor_stat)


@pytest.mark.parametrize("cleanup_type", [OSError, ValueError, RuntimeError])
def test_directory_close_after_sync_reports_committed_path(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    cleanup_type: type[Exception],
) -> None:
    """Directory close failure cannot make confirmed durability uncertain."""
    published_path = tmp_path / PROGRESS_NAME
    descriptor = 71
    calls: list[tuple[str, int]] = []
    confirm = cast(
        "Callable[..., None]",
        vars(progress)["_confirm_publication_durability"],
    )

    def sync_directory(observed: int) -> None:
        calls.append(("sync", observed))

    def fail_close(observed: int) -> None:
        calls.append(("close", observed))
        message = "injected directory close failure"
        raise cleanup_type(message)

    with monkeypatch.context() as context:
        _mock_directory_descriptor(context, tmp_path, descriptor)
        context.setattr(os, "fsync", sync_directory)
        context.setattr(os, "close", fail_close)
        with pytest.raises(
            progress.ProgressSidecarCommittedError,
            match="committed durably but directory close failed",
        ) as captured:
            confirm(published_path, context="progress sidecar")

    assert not isinstance(
        captured.value,
        progress.ProgressSidecarDurabilityError,
    )
    assert captured.value.published_path == published_path
    assert calls == [("sync", descriptor), ("close", descriptor)]


@pytest.mark.parametrize("receipt", [False, True, 0, "closed"])
def test_directory_close_rejects_noncanonical_receipt_after_sync(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    receipt: object,
) -> None:
    """A false directory close result cannot certify completed teardown."""
    published_path = tmp_path / PROGRESS_NAME
    descriptor = 89
    calls: list[tuple[str, int]] = []
    confirm = cast(
        "Callable[..., None]",
        vars(progress)["_confirm_publication_durability"],
    )

    def sync_directory(observed: int) -> None:
        calls.append(("sync", observed))

    def forged_close(observed: int) -> object:
        calls.append(("close", observed))
        return receipt

    with monkeypatch.context() as context:
        _mock_directory_descriptor(context, tmp_path, descriptor)
        context.setattr(os, "fsync", sync_directory)
        context.setattr(os, "close", forged_close)
        with pytest.raises(
            progress.ProgressSidecarCommittedError,
            match="committed durably but directory close failed",
        ) as caught:
            confirm(published_path, context="progress sidecar")

    assert caught.value.published_path == published_path
    assert not isinstance(caught.value, progress.ProgressSidecarDurabilityError)
    assert "directory close receipt" in str(caught.value)
    assert calls == [("sync", descriptor), ("close", descriptor)]


@pytest.mark.parametrize("receipt", [False, "closed"])
def test_directory_forged_close_receipt_keeps_primary_sync_failure(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    receipt: object,
) -> None:
    """A malformed close result stays secondary to a failed sync."""
    published_path = tmp_path / PROGRESS_NAME
    descriptor = 91
    closed: list[int] = []
    confirm = cast(
        "Callable[..., None]",
        vars(progress)["_confirm_publication_durability"],
    )

    def fail_sync(observed: int) -> None:
        assert observed == descriptor
        raise OSError("injected primary directory sync failure")

    def forged_close(observed: int) -> object:
        closed.append(observed)
        return receipt

    with monkeypatch.context() as context:
        _mock_directory_descriptor(context, tmp_path, descriptor)
        context.setattr(os, "fsync", fail_sync)
        context.setattr(os, "close", forged_close)
        with pytest.raises(
            progress.ProgressSidecarDurabilityError,
            match="primary directory sync failure",
        ) as caught:
            confirm(published_path, context="progress sidecar")

    assert caught.value.published_path == published_path
    cause = caught.value.__cause__
    assert type(cause) is OSError
    close_message = "progress directory close receipt must be None"
    assert getattr(cause, "__notes__", None) == [
        f"directory descriptor close also failed: {close_message}"
    ]
    assert closed == [descriptor]


@pytest.mark.parametrize("sync_type", [ValueError, RuntimeError])
def test_directory_unexpected_sync_failure_stays_uncertain(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    *,
    sync_type: type[Exception],
) -> None:
    """A non-OS sync error retains uncertain-durability path evidence."""
    published_path = tmp_path / PROGRESS_NAME
    descriptor = 79
    failure = "injected non-OS directory sync failure"
    closed: list[int] = []
    confirm = cast(
        "Callable[..., None]",
        vars(progress)["_confirm_publication_durability"],
    )

    def fail_sync(observed: int) -> None:
        del observed
        raise sync_type(failure)

    def close_directory(observed: int) -> None:
        closed.append(observed)

    with monkeypatch.context() as context:
        _mock_directory_descriptor(context, tmp_path, descriptor)
        context.setattr(os, "fsync", fail_sync)
        context.setattr(os, "close", close_directory)
        with pytest.raises(
            progress.ProgressSidecarDurabilityError,
            match=failure,
        ) as captured:
            confirm(published_path, context="progress sidecar")
    assert captured.value.published_path == published_path
    assert isinstance(captured.value.__cause__, sync_type)
    assert closed == [descriptor]


@pytest.mark.parametrize("cleanup_type", [OSError, ValueError, RuntimeError])
@pytest.mark.parametrize("sync_type", [OSError, ValueError, RuntimeError])
def test_directory_close_failure_preserves_primary_sync_failure(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    cleanup_type: type[Exception],
    *,
    sync_type: type[Exception],
) -> None:
    """Directory close failure remains secondary to failed durability sync."""
    published_path = tmp_path / PROGRESS_NAME
    descriptor = 73
    sync_failure = "injected directory sync failure"
    close_failure = "injected directory close failure"
    confirm = cast(
        "Callable[..., None]",
        vars(progress)["_confirm_publication_durability"],
    )

    def fail_sync(observed: int) -> None:
        del observed
        raise sync_type(sync_failure)

    def fail_close(observed: int) -> None:
        del observed
        raise cleanup_type(close_failure)

    with monkeypatch.context() as context:
        _mock_directory_descriptor(context, tmp_path, descriptor)
        context.setattr(os, "fsync", fail_sync)
        context.setattr(os, "close", fail_close)
        with pytest.raises(
            progress.ProgressSidecarDurabilityError,
            match=sync_failure,
        ) as captured:
            confirm(published_path, context="progress sidecar")

    primary_error = captured.value.__cause__
    assert isinstance(primary_error, sync_type)
    assert str(primary_error) == sync_failure
    expected_note = f"directory descriptor close also failed: {close_failure}"
    assert getattr(primary_error, "__notes__", None) == [expected_note]


@pytest.mark.parametrize(
    "cleanup_type",
    [OSError, ValueError, RuntimeError, TypeError, AttributeError],
)
def test_payload_descriptor_fdopen_failure_closes_raw_descriptor(
    monkeypatch: pytest.MonkeyPatch,
    cleanup_type: type[Exception],
) -> None:
    """Failed stream ownership transfer still closes the raw descriptor."""
    writer = cast(
        "PayloadDescriptorWriter",
        vars(progress)["_write_payload_descriptor"],
    )
    descriptor = 101
    binary_mode = "wb"
    open_failure = "injected payload fdopen failure"
    close_failure = "injected raw descriptor close failure"

    def fail_fdopen(observed: int, mode: str) -> FailingPayloadStream:
        assert observed == descriptor
        assert mode == binary_mode
        raise OSError(open_failure)

    def fail_close(observed: int) -> None:
        assert observed == descriptor
        raise cleanup_type(close_failure)

    with monkeypatch.context() as context:
        context.setattr(os, "fdopen", fail_fdopen)
        context.setattr(os, "close", fail_close)
        with pytest.raises(OSError, match=open_failure) as captured:
            writer(descriptor, b"payload")

    assert str(captured.value) == open_failure
    expected_note = (
        f"payload descriptor ownership cleanup also failed: {close_failure}"
    )
    assert getattr(captured.value, "__notes__", None) == [expected_note]


@pytest.mark.parametrize(
    "failure_type",
    [ValueError, RuntimeError],
    ids=["value-error", "runtime-error"],
)
@pytest.mark.parametrize(
    "close_fails", [False, True], ids=["close-ok", "close-error"]
)
def test_payload_fdopen_non_oserror_still_closes_raw_descriptor(
    monkeypatch: pytest.MonkeyPatch,
    failure_type: type[Exception],
    *,
    close_fails: bool,
) -> None:
    """Unexpected stream-construction failures never leak raw descriptors."""
    writer = cast(
        "PayloadDescriptorWriter",
        vars(progress)["_write_payload_descriptor"],
    )
    descriptor = 101
    closed: list[int] = []
    message = "injected non-OS stream construction failure"
    binary_mode = "wb"
    close_error = "injected raw descriptor close failure"

    def fail_fdopen(observed: int, mode: str) -> FailingPayloadStream:
        assert observed == descriptor
        assert mode == binary_mode
        raise failure_type(message)

    def record_close(observed: int) -> None:
        closed.append(observed)
        if close_fails:
            raise OSError(close_error)

    with monkeypatch.context() as context:
        context.setattr(os, "fdopen", fail_fdopen)
        context.setattr(os, "close", record_close)
        with pytest.raises(failure_type, match=message) as captured:
            writer(descriptor, b"payload")
    assert closed == [descriptor]
    notes = getattr(captured.value, "__notes__", None)
    expected_note = (
        f"payload descriptor ownership cleanup also failed: {close_error}"
    )
    assert notes == ([expected_note] if close_fails else None)


@pytest.mark.parametrize(
    "close_type",
    [ValueError, RuntimeError],
    ids=["value-error", "runtime-error"],
)
def test_payload_non_os_close_preserves_primary_write_failure(
    monkeypatch: pytest.MonkeyPatch,
    close_type: type[Exception],
) -> None:
    """Unexpected stream close errors cannot mask an earlier write error."""
    writer = cast(
        "PayloadDescriptorWriter", vars(progress)["_write_payload_descriptor"]
    )
    message = "injected primary payload write failure"
    close_failure = "injected non-OS stream close failure"

    class FailingCloseStream(FailingPayloadStream):
        @override
        def close(self) -> None:
            raise close_type(self.close_failure)

    def fake_fdopen(descriptor: int, mode: str) -> FailingCloseStream:
        del descriptor, mode
        return FailingCloseStream(message, close_failure)

    with monkeypatch.context() as context:
        context.setattr(os, "fdopen", fake_fdopen)
        with pytest.raises(OSError, match=message) as captured:
            writer(101, b"checkpoint")
    assert str(captured.value) == message
    assert getattr(captured.value, "__notes__", None) == [
        f"payload descriptor close also failed: {close_failure}"
    ]


@pytest.mark.parametrize(
    ("accepted", "checkpoint"), [(True, b"x"), (False, b"")]
)
def test_checkpoint_generation_rejects_boolean_stream_write_count(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    *,
    accepted: bool,
    checkpoint: bytes,
) -> None:
    """Boolean write counts cannot commit empty or truncated state members."""
    sidecar = _checkpointed(
        _sidecar(tmp_path), checkpoint=checkpoint, partial=None
    )
    opened: list[int] = []
    binary_mode = "wb"

    def boolean_fdopen(descriptor: int, mode: str) -> BooleanWriteStream:
        assert mode == binary_mode
        opened.append(descriptor)
        return BooleanWriteStream(descriptor, accepted)

    with monkeypatch.context() as context:
        context.setattr(os, "fdopen", boolean_fdopen)
        with pytest.raises(ERROR, match="short payload write"):
            _ = progress.write_checkpoint_generation(sidecar, checkpoint)

    assert not Path(sidecar.checkpoint_path or "").exists()
    assert not Path(sidecar.progress_path).exists()
    assert len(opened) == 1
    with pytest.raises(OSError, match="Bad file descriptor"):
        _ = os.fstat(opened[0])


@pytest.mark.parametrize("publication", ["checkpoint", "pointer"])
def test_progress_payload_write_rejects_hostile_count_without_formatting(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    publication: str,
) -> None:
    """Untrusted write results cannot format arbitrary objects on failure."""

    class HostileCount:
        @override
        def __str__(self) -> str:
            raise AssertionError("untrusted write count was formatted")

        @override
        def __repr__(self) -> str:
            raise AssertionError("untrusted write count was represented")

    class HostileCountStream(BooleanWriteStream):
        @override
        def write(self, payload: bytes) -> int:
            del payload
            return cast("int", cast("object", HostileCount()))

    opened: list[int] = []

    def hostile_fdopen(descriptor: int, mode: str) -> HostileCountStream:
        assert mode == "wb"
        opened.append(descriptor)
        return HostileCountStream(descriptor, accepted=False)

    checkpoint = b"durable-checkpoint-bytes"
    sidecar = _sidecar(tmp_path)
    if publication == "checkpoint":
        sidecar = _checkpointed(sidecar, checkpoint=checkpoint, partial=None)

    with monkeypatch.context() as context:
        context.setattr(os, "fdopen", hostile_fdopen)
        if publication == "checkpoint":
            with pytest.raises(ERROR, match="short payload write"):
                _ = progress.write_checkpoint_generation(sidecar, checkpoint)
        else:
            with pytest.raises(ERROR, match="short payload write"):
                _ = progress.write_atomic(sidecar)

    assert opened
    for descriptor in opened:
        with pytest.raises(OSError, match="Bad file descriptor"):
            _ = os.fstat(descriptor)
    assert not Path(sidecar.progress_path).exists()
    if publication == "checkpoint":
        assert not Path(sidecar.checkpoint_path or "").exists()
    assert not tuple(tmp_path.glob(".*.tmp"))


def test_checkpoint_generation_rejects_short_stream_write(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A truncated immutable checkpoint cannot commit or publish a pointer."""
    checkpoint = b"checkpoint-state-v1"
    sidecar = _checkpointed(
        _sidecar(tmp_path),
        checkpoint=checkpoint,
        partial=None,
    )

    def short_fdopen(descriptor: int, mode: str) -> ShortPayloadStream:
        binary_mode = "wb"
        assert mode == binary_mode
        return ShortPayloadStream(descriptor)

    with monkeypatch.context() as context:
        context.setattr(os, "fdopen", short_fdopen)
        with pytest.raises(ERROR, match="short payload write"):
            _ = progress.write_checkpoint_generation(sidecar, checkpoint)

    checkpoint_destination = Path(sidecar.checkpoint_path or "")
    assert not checkpoint_destination.exists()
    checkpoint_temporaries = checkpoint_destination.parent.glob(
        f".{checkpoint_destination.name}.*.tmp"
    )
    assert not tuple(checkpoint_temporaries)
    assert not Path(sidecar.progress_path).exists()


def test_checkpoint_generation_preserves_write_before_close_failure(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Immutable temp-stream close cannot mask its primary write failure."""
    checkpoint = b"checkpoint-state-v1"
    sidecar = _checkpointed(
        _sidecar(tmp_path),
        checkpoint=checkpoint,
        partial=None,
    )
    write_failure = "injected payload write failure"
    close_failure = "injected payload close failure"

    def failing_fdopen(descriptor: int, mode: str) -> FailingPayloadStream:
        del descriptor, mode
        return FailingPayloadStream(write_failure, close_failure)

    with monkeypatch.context() as context:
        context.setattr(os, "fdopen", failing_fdopen)
        expected_message = (
            f"immutable progress payload publication failed: {write_failure}"
        )
        with pytest.raises(ERROR, match=expected_message) as captured:
            _ = progress.write_checkpoint_generation(sidecar, checkpoint)

    primary_error = captured.value.__context__
    assert isinstance(primary_error, OSError)
    assert str(primary_error) == write_failure
    expected_note = f"payload descriptor close also failed: {close_failure}"
    assert getattr(primary_error, "__notes__", None) == [expected_note]
    assert not Path(sidecar.progress_path).exists()


def test_checkpoint_generation_file_sync_failure_is_prepublication(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Temporary checkpoint file sync failure cannot publish generation data."""
    checkpoint = b"checkpoint-file-sync-failure"
    sidecar = _checkpointed(
        _sidecar(tmp_path),
        checkpoint=checkpoint,
        partial=None,
    )
    checkpoint_path = Path(sidecar.checkpoint_path or "")
    failure_message = "injected temporary file sync failure"

    def fail_file_sync(descriptor: int) -> None:
        del descriptor
        raise OSError(failure_message)

    with monkeypatch.context() as context:
        context.setattr(os, "fsync", fail_file_sync)
        expected_message = (
            f"immutable progress payload publication failed: {failure_message}"
        )
        with pytest.raises(ERROR, match=expected_message) as captured:
            _ = progress.write_checkpoint_generation(sidecar, checkpoint)

    committed_error = progress.ProgressSidecarCommittedError
    assert not isinstance(captured.value, committed_error)
    assert not checkpoint_path.exists()
    assert not Path(sidecar.progress_path).exists()
    assert not tuple(
        checkpoint_path.parent.glob(f".{checkpoint_path.name}.*.tmp")
    )


def test_checkpoint_generation_reports_committed_durability_failure(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A post-publication sync failure preserves exact committed evidence."""
    checkpoint = b"checkpoint-state-v1"
    sidecar = _checkpointed(
        _sidecar(tmp_path),
        checkpoint=checkpoint,
        partial=None,
    )
    checkpoint_path = Path(sidecar.checkpoint_path or "")

    def fail_parent_flush(
        _path: Path,
        *,
        platform: str = os.name,
    ) -> None:
        del _path, platform
        message = "injected checkpoint directory sync failure"
        raise OSError(message)

    with monkeypatch.context() as context:
        context.setattr(progress, "_flush_parent", fail_parent_flush)
        with pytest.raises(
            progress.ProgressSidecarDurabilityError,
            match=(
                "immutable progress payload committed but durability "
                "confirmation failed"
            ),
        ) as captured:
            _ = progress.write_checkpoint_generation(sidecar, checkpoint)

    assert captured.value.published_path == checkpoint_path
    assert checkpoint_path.read_bytes() == checkpoint
    destination = Path(sidecar.progress_path)
    assert not destination.exists()
    assert (
        progress.write_checkpoint_generation(sidecar, checkpoint) == destination
    )
    assert progress.read(destination) == sidecar


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason=(
        "POSIX immutable hard-link stage deletion needs directory durability"
    ),
)
def test_immutable_stage_unlink_sync_failure_keeps_checkpoint_evidence(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Do not publish a pointer before the staging hard link is durably gone."""
    checkpoint = b"checkpoint-cleanup-durability"
    sidecar = _checkpointed(
        _sidecar(tmp_path), checkpoint=checkpoint, partial=None
    )
    checkpoint_path = Path(sidecar.checkpoint_path or "")
    pointer_path = Path(sidecar.progress_path)
    original_flush = cast(
        "Callable[..., None]", vars(progress)["_flush_parent"]
    )
    flush_count = 0

    def fail_cleanup_flush(path: Path, *, platform: str = os.name) -> None:
        nonlocal flush_count
        flush_count += 1
        if flush_count == 2:
            raise OSError("injected post-unlink directory sync failure")
        original_flush(path, platform=platform)

    with monkeypatch.context() as context:
        context.setattr(progress, "_flush_parent", fail_cleanup_flush)
        with pytest.raises(
            progress.ProgressSidecarDurabilityError,
            match="post-unlink directory sync failure",
        ) as caught:
            _ = progress.write_checkpoint_generation(sidecar, checkpoint)

    assert flush_count == 2
    assert caught.value.published_path == checkpoint_path
    assert checkpoint_path.read_bytes() == checkpoint
    assert not pointer_path.exists()
    assert not tuple(tmp_path.glob(f".{checkpoint_path.name}.*.tmp"))
    assert (
        progress.write_checkpoint_generation(sidecar, checkpoint)
        == pointer_path
    )
    assert progress.read(pointer_path) == sidecar


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason=(
        "POSIX immutable hard-link stage deletion needs directory durability"
    ),
)
def test_partial_stage_unlink_sync_failure_keeps_partial_evidence(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Both immutable members need durable staging cleanup before pointer."""
    checkpoint = b"checkpoint-complete"
    partial = b"partial-complete"
    sidecar = _checkpointed(
        _sidecar(tmp_path), checkpoint=checkpoint, partial=partial
    )
    checkpoint_path = Path(sidecar.checkpoint_path or "")
    partial_path = Path(sidecar.partial_path or "")
    pointer_path = Path(sidecar.progress_path)
    original_flush = cast(
        "Callable[..., None]", vars(progress)["_flush_parent"]
    )
    flush_count = 0

    def fail_partial_cleanup(path: Path, *, platform: str = os.name) -> None:
        nonlocal flush_count
        flush_count += 1
        if flush_count == 4:
            raise OSError("injected partial stage unlink sync failure")
        original_flush(path, platform=platform)

    with monkeypatch.context() as context:
        context.setattr(progress, "_flush_parent", fail_partial_cleanup)
        with pytest.raises(
            progress.ProgressSidecarDurabilityError,
            match="partial stage unlink sync failure",
        ) as caught:
            _ = progress.write_checkpoint_generation(
                sidecar, checkpoint, partial
            )

    assert flush_count == 4
    assert caught.value.published_path == partial_path
    assert checkpoint_path.read_bytes() == checkpoint
    assert partial_path.read_bytes() == partial
    assert not pointer_path.exists()
    assert (
        progress.write_checkpoint_generation(sidecar, checkpoint, partial)
        == pointer_path
    )
    assert progress.read(pointer_path) == sidecar


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="POSIX hard-link publication alone requires an extra unlink sync",
)
def test_immutable_collision_reuse_skips_stage_unlink_sync(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Only a newly hard-linked generation needs the second directory sync."""
    destination = tmp_path / "checkpoint"
    payload = b"existing-immutable-generation"
    original_flush = cast(
        "Callable[..., None]", vars(progress)["_flush_parent"]
    )
    parent_syncs: list[Path] = []

    def record_flush(path: Path, *, platform: str = os.name) -> None:
        original_flush(path, platform=platform)
        parent_syncs.append(path)

    writer = cast("ImmutableWriter", vars(progress)["_write_immutable"])
    with monkeypatch.context() as context:
        context.setattr(progress, "_flush_parent", record_flush)
        assert writer(destination, payload, platform=os.name) == destination
        assert parent_syncs == [tmp_path, tmp_path]
        parent_syncs.clear()
        assert writer(destination, payload, platform=os.name) == destination
        assert parent_syncs == [tmp_path]

    assert destination.read_bytes() == payload
    assert destination.stat().st_nlink == 1
    assert not tuple(tmp_path.glob(f".{destination.name}.*.tmp"))


@pytest.mark.parametrize("failure_type", [OSError, ValueError, RuntimeError])
def test_partial_file_sync_failure_reports_committed_checkpoint(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    failure_type: type[Exception],
) -> None:
    """Retain the committed checkpoint across partial prepublication failure."""
    checkpoint = b"checkpoint-state-v1"
    partial = b"partial-malbolge-v1"
    sidecar = _checkpointed(
        _sidecar(tmp_path),
        checkpoint=checkpoint,
        partial=partial,
    )
    checkpoint_path = Path(sidecar.checkpoint_path or "")
    partial_path = Path(sidecar.partial_path or "")
    original_fsync = os.fsync
    regular_syncs, partial_sync_number = 0, 2
    failure_message = "injected partial temporary file sync failure"

    def fail_partial_file_sync(descriptor: int) -> None:
        nonlocal regular_syncs
        if stat.S_ISREG(os.fstat(descriptor).st_mode):
            regular_syncs += 1
            if regular_syncs == partial_sync_number:
                raise failure_type(failure_message)
        original_fsync(descriptor)

    with monkeypatch.context() as context:
        context.setattr(os, "fsync", fail_partial_file_sync)
        with pytest.raises(
            progress.ProgressSidecarCommittedError,
            match=(
                "checkpoint progress payload committed durably but later "
                "generation member publication failed"
            ),
        ) as captured:
            _ = progress.write_checkpoint_generation(
                sidecar,
                checkpoint,
                partial,
            )

    assert captured.value.published_path == checkpoint_path
    assert checkpoint_path.read_bytes() == checkpoint
    assert not partial_path.exists()
    assert not Path(sidecar.progress_path).exists()
    assert progress.write_checkpoint_generation(
        sidecar,
        checkpoint,
        partial,
    ) == Path(sidecar.progress_path)


def test_partial_collision_reports_committed_checkpoint(tmp_path: Path) -> None:
    """A divergent partial collision retains the committed checkpoint path."""
    checkpoint = b"checkpoint-state-v1"
    partial = b"partial-malbolge-v1"
    foreign_partial = b"foreign-partial-v1"
    sidecar = _checkpointed(
        _sidecar(tmp_path),
        checkpoint=checkpoint,
        partial=partial,
    )
    checkpoint_path = Path(sidecar.checkpoint_path or "")
    partial_path = Path(sidecar.partial_path or "")
    _ = partial_path.write_bytes(foreign_partial)

    with pytest.raises(
        progress.ProgressSidecarCommittedError,
        match=(
            "checkpoint progress payload committed durably but later "
            "generation member publication failed"
        ),
    ) as captured:
        _ = progress.write_checkpoint_generation(sidecar, checkpoint, partial)

    assert captured.value.published_path == checkpoint_path
    assert checkpoint_path.read_bytes() == checkpoint
    assert partial_path.read_bytes() == foreign_partial
    assert not Path(sidecar.progress_path).exists()


@pytest.mark.parametrize("failure_type", [OSError, ValueError, RuntimeError])
def test_sidecar_file_sync_failure_reports_committed_partial(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    failure_type: type[Exception],
) -> None:
    """Pointer prepublication failure retains the last generation member."""
    checkpoint = b"checkpoint-state-v1"
    partial = b"partial-malbolge-v1"
    sidecar = _checkpointed(
        _sidecar(tmp_path),
        checkpoint=checkpoint,
        partial=partial,
    )
    checkpoint_path = Path(sidecar.checkpoint_path or "")
    partial_path = Path(sidecar.partial_path or "")
    original_fsync = os.fsync
    regular_syncs, sidecar_sync_number = 0, 3
    failure_message = "injected sidecar temporary file sync failure"

    def fail_sidecar_file_sync(descriptor: int) -> None:
        nonlocal regular_syncs
        if stat.S_ISREG(os.fstat(descriptor).st_mode):
            regular_syncs += 1
            if regular_syncs == sidecar_sync_number:
                raise failure_type(failure_message)
        original_fsync(descriptor)

    with monkeypatch.context() as context:
        context.setattr(os, "fsync", fail_sidecar_file_sync)
        with pytest.raises(
            progress.ProgressSidecarCommittedError,
            match=(
                "generation payload committed durably but progress sidecar "
                "publication failed"
            ),
        ) as captured:
            _ = progress.write_checkpoint_generation(
                sidecar,
                checkpoint,
                partial,
            )

    assert captured.value.published_path == partial_path
    assert checkpoint_path.read_bytes() == checkpoint
    assert partial_path.read_bytes() == partial
    assert not Path(sidecar.progress_path).exists()
    assert progress.write_checkpoint_generation(
        sidecar,
        checkpoint,
        partial,
    ) == Path(sidecar.progress_path)


@pytest.mark.parametrize(
    "failure_type",
    [OSError, ValueError, RuntimeError, TypeError, AttributeError],
)
def test_generation_pointer_preflight_error_retains_last_member(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    failure_type: type[Exception],
) -> None:
    """A pointer error after durable members cannot erase resume evidence."""
    checkpoint = b"checkpoint-state-v1"
    partial = b"partial-malbolge-v1"
    sidecar = _checkpointed(
        _sidecar(tmp_path), checkpoint=checkpoint, partial=partial
    )
    checkpoint_path = Path(sidecar.checkpoint_path or "")
    partial_path = Path(sidecar.partial_path or "")
    pointer_failure = "injected post-generation pointer preflight failure"
    original_existing = cast(
        "Callable[[Path, progress.ProgressSidecar], None]",
        vars(progress)["_validate_existing_pointer"],
    )
    preflight_seen = False

    def fail_second_preflight(
        path: Path, candidate: progress.ProgressSidecar
    ) -> None:
        nonlocal preflight_seen
        if preflight_seen:
            raise failure_type(pointer_failure)
        preflight_seen = True
        original_existing(path, candidate)

    with monkeypatch.context() as context:
        context.setattr(
            progress, "_validate_existing_pointer", fail_second_preflight
        )
        with pytest.raises(
            progress.ProgressSidecarCommittedError,
            match="generation payload committed durably",
        ) as captured:
            _ = progress.write_checkpoint_generation(
                sidecar, checkpoint, partial
            )
    assert captured.value.published_path == partial_path
    assert isinstance(captured.value.__cause__, failure_type)
    assert (checkpoint_path.read_bytes(), partial_path.read_bytes()) == (
        checkpoint,
        partial,
    )
    assert not Path(sidecar.progress_path).exists()
    destination = progress.write_checkpoint_generation(
        sidecar, checkpoint, partial
    )
    assert destination == Path(sidecar.progress_path)


def test_partial_generation_reports_committed_durability_failure(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A partial-member sync failure reports that member as committed."""
    checkpoint = b"checkpoint-state-v1"
    partial = b"partial-malbolge-v1"
    sidecar = _checkpointed(
        _sidecar(tmp_path),
        checkpoint=checkpoint,
        partial=partial,
    )
    fail_partial_flush = FlushFailure(
        # POSIX also syncs the removal of the checkpoint's staging link.
        fail_on=2 if os.name == progress.WINDOWS_PLATFORM else 3,
        message="injected partial directory sync failure",
    )

    with monkeypatch.context() as context:
        context.setattr(progress, "_flush_parent", fail_partial_flush)
        with pytest.raises(
            progress.ProgressSidecarDurabilityError,
            match=(
                "immutable progress payload committed but durability "
                "confirmation failed"
            ),
        ) as captured:
            _ = progress.write_checkpoint_generation(
                sidecar,
                checkpoint,
                partial,
            )

    checkpoint_path = Path(sidecar.checkpoint_path or "")
    partial_path = Path(sidecar.partial_path or "")
    assert captured.value.published_path == partial_path
    assert checkpoint_path.read_bytes() == checkpoint
    assert partial_path.read_bytes() == partial
    destination = Path(sidecar.progress_path)
    assert not destination.exists()
    assert (
        progress.write_checkpoint_generation(sidecar, checkpoint, partial)
        == destination
    )
    assert progress.read(destination) == sidecar


@pytest.mark.parametrize(
    "cleanup_type",
    [OSError, ValueError, RuntimeError, TypeError, AttributeError],
)
def test_checkpoint_generation_reports_committed_temp_cleanup_failure(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    cleanup_type: type[Exception],
) -> None:
    """Immutable temp cleanup cannot hide a durable generation member."""
    checkpoint = b"checkpoint-state-v1"
    sidecar = _checkpointed(
        _sidecar(tmp_path),
        checkpoint=checkpoint,
        partial=None,
    )
    checkpoint_path = Path(sidecar.checkpoint_path or "")
    original_unlink = Path.unlink

    def fail_temporary_unlink(
        path: Path,
        *,
        missing_ok: bool = False,
    ) -> None:
        if path.name.endswith(".tmp"):
            message = "injected immutable temporary cleanup failure"
            raise cleanup_type(message)
        original_unlink(path, missing_ok=missing_ok)

    with monkeypatch.context() as context:
        context.setattr(Path, "unlink", fail_temporary_unlink)
        with pytest.raises(
            progress.ProgressSidecarCommittedError,
            match="committed durably but temporary cleanup failed",
        ) as captured:
            _ = progress.write_checkpoint_generation(sidecar, checkpoint)

    assert captured.value.published_path == checkpoint_path
    assert checkpoint_path.read_bytes() == checkpoint
    destination = Path(sidecar.progress_path)
    assert not destination.exists()
    assert (
        progress.write_checkpoint_generation(sidecar, checkpoint) == destination
    )
    assert not tuple(tmp_path.glob(f".{checkpoint_path.name}.*.tmp"))


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="POSIX hard-link injection requires native link publication",
)
def test_pointer_postpublication_hardlink_reports_committed_failure(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A published pointer with a foreign alias cannot report success."""
    sidecar = _sidecar(tmp_path)
    destination = Path(sidecar.progress_path)
    alias = tmp_path / "foreign-progress-pointer-alias"
    original_sync = cast(
        "Callable[..., None]", vars(progress)["_confirm_publication_durability"]
    )

    def sync_then_link(
        path: Path, *, context: str, platform: str = os.name
    ) -> None:
        original_sync(path, context=context, platform=platform)
        os.link(path, alias)

    with monkeypatch.context() as context:
        context.setattr(
            progress, "_confirm_publication_durability", sync_then_link
        )
        with pytest.raises(
            progress.ProgressSidecarCommittedError,
            match=r"committed durably.*hard link",
        ) as captured:
            _ = progress.write_atomic(sidecar)
    assert captured.value.published_path == destination
    assert destination.read_bytes() == alias.read_bytes()
    assert progress.read(destination) == sidecar


def test_pointer_postpublication_inode_swap_reports_committed_failure(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A byte-identical replacement after pointer durability is not success."""
    sidecar = _sidecar(tmp_path)
    destination = Path(sidecar.progress_path)
    replacement = tmp_path / "replacement-progress-pointer"
    _ = replacement.write_bytes(progress.encode(sidecar))
    replacement_inode = replacement.stat().st_ino
    original_sync = cast(
        "Callable[..., None]", vars(progress)["_confirm_publication_durability"]
    )

    def sync_then_swap(
        path: Path, *, context: str, platform: str = os.name
    ) -> None:
        original_sync(path, context=context, platform=platform)
        _ = replacement.replace(path)

    with monkeypatch.context() as context:
        context.setattr(
            progress, "_confirm_publication_durability", sync_then_swap
        )
        with pytest.raises(
            progress.ProgressSidecarCommittedError,
            match=r"committed durably.*inode or size changed",
        ) as captured:
            _ = progress.write_atomic(sidecar)
    assert captured.value.published_path == destination
    assert destination.stat().st_ino == replacement_inode
    assert progress.read(destination) == sidecar


def test_pointer_postpublication_same_inode_byte_mutation_is_committed(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Same-size content mutation after durability cannot report success."""
    sidecar = _sidecar(tmp_path)
    destination = Path(sidecar.progress_path)
    original_sync = cast(
        "Callable[..., None]", vars(progress)["_confirm_publication_durability"]
    )
    original = progress.encode(sidecar)
    altered = original.replace(b'"units_completed":13', b'"units_completed":12')
    assert altered != original
    assert len(altered) == len(original)

    def sync_then_mutate(
        path: Path, *, context: str, platform: str = os.name
    ) -> None:
        original_sync(path, context=context, platform=platform)
        _ = path.write_bytes(altered)

    with monkeypatch.context() as context:
        context.setattr(
            progress, "_confirm_publication_durability", sync_then_mutate
        )
        with pytest.raises(
            progress.ProgressSidecarCommittedError,
            match=r"committed durably.*content changed",
        ) as captured:
            _ = progress.write_atomic(sidecar)
    assert captured.value.published_path == destination
    assert destination.read_bytes() == altered
    assert (
        progress.read(destination).units_completed
        == sidecar.units_completed - 1
    )


def test_pointer_postpublication_reader_io_failure_is_committed(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A failed final verification read must not deny a committed pointer."""
    sidecar = _sidecar(tmp_path)
    destination = Path(sidecar.progress_path)
    read_error = "injected committed progress read failure"

    def failed_committed_read(
        path: Path, context: str, *, max_bytes: int | None = None
    ) -> bytes:
        del path, context, max_bytes
        raise OSError(read_error)

    with monkeypatch.context() as context:
        context.setattr(progress, "_read_regular_bytes", failed_committed_read)
        with pytest.raises(
            progress.ProgressSidecarCommittedError,
            match=read_error,
        ) as captured:
            _ = progress.write_atomic(sidecar)
    assert captured.value.published_path == destination
    assert isinstance(captured.value.__cause__, OSError)
    assert destination.read_bytes() == progress.encode(sidecar)


def test_write_atomic_skips_cleanup_after_replace(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A moved mutable temporary path is never cleaned up after commit."""
    candidate = _sidecar(tmp_path)
    destination = Path(candidate.progress_path)
    original_unlink = Path.unlink

    def reject_temporary_unlink(
        path: Path,
        *,
        missing_ok: bool = False,
    ) -> None:
        if path.name.endswith(".tmp"):
            message = "mutable temporary path was unlinked after replacement"
            raise OSError(message)
        original_unlink(path, missing_ok=missing_ok)

    with monkeypatch.context() as context:
        context.setattr(Path, "unlink", reject_temporary_unlink)
        assert progress.write_atomic(candidate) == destination
    assert progress.read(destination) == candidate


def test_checkpoint_generation_publishes_payloads_before_pointer(
    tmp_path: Path,
) -> None:
    """Immutable generation payloads round-trip under the sidecar pointer."""
    checkpoint = b"checkpoint-state-v1"
    partial = b"partial-malbolge-v1"
    sidecar = _checkpointed(
        _sidecar(tmp_path),
        checkpoint=checkpoint,
        partial=partial,
    )
    destination = progress.write_checkpoint_generation(
        sidecar,
        checkpoint,
        partial,
    )
    assert progress.read(destination) == sidecar
    assert progress.read_checkpoint_generation(sidecar) == (
        checkpoint,
        partial,
    )
    assert Path(sidecar.checkpoint_path or "").read_bytes() == checkpoint
    assert Path(sidecar.partial_path or "").read_bytes() == partial


def test_generation_rejects_wrong_partial_length_before_hashing(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A malformed direct partial cannot force a large unnecessary digest."""
    checkpoint = b"checkpoint-state-v1"
    partial = b"known-partial"
    oversized = b"x" * (8 * 1024 * 1024)
    sidecar = _checkpointed(
        _sidecar(tmp_path), checkpoint=checkpoint, partial=partial
    )
    digested: list[int] = []

    def guard_digest(payload: bytes) -> str:
        digested.append(len(payload))
        assert len(payload) != len(oversized)
        return _digest(payload)

    with monkeypatch.context() as context:
        context.setattr(progress, "_sha256_digest", guard_digest)
        with pytest.raises(ERROR, match="partial byte count does not match"):
            _ = progress.write_checkpoint_generation(
                sidecar, checkpoint, oversized
            )
    assert digested == [len(checkpoint)]
    assert sidecar.checkpoint_path is not None
    assert not Path(sidecar.checkpoint_path).exists()
    assert not Path(sidecar.progress_path).exists()


def test_partial_restoration_bounds_read_to_declared_byte_count(
    tmp_path: Path,
) -> None:
    """A forged larger partial must fail before its full bytes are loaded."""
    checkpoint = b"checkpoint-state-v1"
    partial = b"tiny-partial"
    sidecar = _checkpointed(
        _sidecar(tmp_path), checkpoint=checkpoint, partial=partial
    )
    destination = progress.write_checkpoint_generation(
        sidecar, checkpoint, partial
    )
    assert sidecar.partial_path is not None
    with Path(sidecar.partial_path).open("r+b") as stream:
        _ = stream.truncate(8 * 1024 * 1024)
    with pytest.raises(ERROR, match="partial payload exceeds maximum"):
        _ = progress.read_checkpoint_generation(sidecar)
    with pytest.raises(ERROR, match="partial payload exceeds maximum"):
        _ = progress.write_atomic(sidecar)
    assert progress.read(destination) == sidecar


@pytest.mark.parametrize("member", ["checkpoint", "partial"])
def test_checkpoint_read_rejects_named_pipe_generation_member(
    tmp_path: Path,
    member: str,
) -> None:
    """A replaced durable payload must never block checkpoint restoration."""
    checkpoint = b"checkpoint-state-v1"
    partial = b"partial-state-v1"
    sidecar = _checkpointed(
        _sidecar(tmp_path), checkpoint=checkpoint, partial=partial
    )
    _ = progress.write_checkpoint_generation(sidecar, checkpoint, partial)
    payload_paths = {
        "checkpoint": sidecar.checkpoint_path,
        "partial": sidecar.partial_path,
    }
    selected = payload_paths[member]
    assert selected is not None
    payload_path = Path(selected)
    payload_path.unlink()
    _make_named_pipe(payload_path)
    with pytest.raises(ERROR, match=f"{member} payload must be a regular file"):
        _ = progress.read_checkpoint_generation(sidecar)


def test_partial_claim_larger_than_host_read_size_fails_closed(
    tmp_path: Path,
) -> None:
    """A huge declared byte count must not leak a FileIO size overflow."""
    checkpoint = b"checkpoint-state-v1"
    partial = b"valid-partial"
    sidecar = _checkpointed(
        _sidecar(tmp_path), checkpoint=checkpoint, partial=partial
    )
    _ = progress.write_checkpoint_generation(sidecar, checkpoint, partial)
    inflated = replace(sidecar, partial_bytes=10**100)
    with pytest.raises(ERROR, match="partial byte count does not match"):
        _ = progress.read_checkpoint_generation(inflated)


def test_immutable_new_publication_rejects_foreign_postlink_receipt(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A linked generation cannot claim committed identity from foreign stat."""
    destination = tmp_path / "new-checkpoint"
    payload = b"verified-checkpoint-state"
    writer = cast("ImmutableWriter", vars(progress)["_write_immutable"])
    original_stat = Path.stat
    forged = False

    class ForeignStat:
        def __getattr__(self, field: str) -> object:
            raise AssertionError(f"foreign postlink metadata accessed: {field}")

    def foreign_stat(
        path: Path, *, follow_symlinks: bool = True
    ) -> os.stat_result:
        nonlocal forged
        if path == destination and not follow_symlinks and not forged:
            forged = True
            return cast("os.stat_result", cast("object", ForeignStat()))
        return original_stat(path, follow_symlinks=follow_symlinks)

    with monkeypatch.context() as context:
        context.setattr(Path, "stat", foreign_stat)
        with pytest.raises(
            progress.ProgressSidecarCommittedError,
            match=r"native os.stat_result",
        ) as captured:
            _ = writer(destination, payload, platform=os.name)
    assert forged
    assert captured.value.published_path == destination
    assert destination.read_bytes() == payload


@pytest.mark.parametrize("receipt_number", [1, 2, 5, 6])
def test_immutable_collision_rejects_foreign_path_receipts(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    receipt_number: int,
) -> None:
    """Collision checks must admit native stat evidence before inode reuse."""
    destination = tmp_path / "reused-checkpoint"
    payload = b"reusable-checkpoint-state"
    _ = destination.write_bytes(payload)
    writer = cast("ImmutableWriter", vars(progress)["_write_immutable"])
    original_stat = Path.stat
    receipts = 0

    class ForeignStat:
        def __getattr__(self, field: str) -> object:
            raise AssertionError(
                f"foreign collision metadata accessed: {field}"
            )

    def foreign_stat(
        path: Path, *, follow_symlinks: bool = True
    ) -> os.stat_result:
        nonlocal receipts
        if path == destination and not follow_symlinks:
            receipts += 1
            if receipts == receipt_number:
                return cast("os.stat_result", cast("object", ForeignStat()))
        return original_stat(path, follow_symlinks=follow_symlinks)

    with monkeypatch.context() as context:
        context.setattr(Path, "stat", foreign_stat)
        with pytest.raises(ERROR, match=r"native os.stat_result"):
            _ = writer(destination, payload, platform=os.name)
    assert receipts == receipt_number
    assert destination.read_bytes() == payload


def test_immutable_collision_bounds_read_to_proposed_payload(
    tmp_path: Path,
) -> None:
    """An oversized collided inode is rejected without loading its bytes."""
    checkpoint = b"small-checkpoint"
    sidecar = _checkpointed(
        _sidecar(tmp_path), checkpoint=checkpoint, partial=None
    )
    assert sidecar.checkpoint_path is not None
    collision = Path(sidecar.checkpoint_path)
    with collision.open("wb") as stream:
        _ = stream.truncate(8 * 1024 * 1024)
    with pytest.raises(ERROR, match="immutable progress payload exceeds"):
        _ = progress.write_checkpoint_generation(sidecar, checkpoint)
    assert collision.stat().st_size == 8 * 1024 * 1024
    assert not Path(sidecar.progress_path).exists()


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="Hard-link collision requires POSIX filesystem semantics",
)
def test_immutable_collision_rejects_foreign_hardlink_alias(
    tmp_path: Path,
) -> None:
    """An aliased immutable destination is unsafe even with matching bytes."""
    checkpoint = b"checkpoint-state-v1"
    sidecar = _checkpointed(
        _sidecar(tmp_path), checkpoint=checkpoint, partial=None
    )
    assert sidecar.checkpoint_path is not None
    destination = Path(sidecar.checkpoint_path)
    alias = tmp_path / "foreign-existing-generation"
    _ = destination.write_bytes(checkpoint)
    os.link(destination, alias)
    assert destination.stat().st_nlink > 1

    with pytest.raises(ERROR, match=r"immutable.*hard link"):
        _ = progress.write_checkpoint_generation(sidecar, checkpoint)
    assert destination.read_bytes() == checkpoint
    assert alias.read_bytes() == checkpoint
    assert not Path(sidecar.progress_path).exists()
    assert not tuple(tmp_path.glob(f".{destination.name}.*.tmp"))


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="Hard-link collision requires POSIX filesystem semantics",
)
def test_immutable_collision_mismatched_payload_preserves_retained_alias(
    tmp_path: Path,
) -> None:
    """A mismatched collision must not unlink an unproven temp-like alias."""
    destination = tmp_path / "existing-checkpoint"
    alias = tmp_path / f".{destination.name}.foreignd.tmp"
    original = b"unrelated-checkpoint"
    _ = destination.write_bytes(original)
    os.link(destination, alias)
    writer = cast("ImmutableWriter", vars(progress)["_write_immutable"])
    with pytest.raises(ERROR, match="already differs"):
        _ = writer(destination, b"requested-checkpoint", platform=os.name)
    assert destination.read_bytes() == original
    assert alias.read_bytes() == original
    assert destination.stat().st_ino == alias.stat().st_ino
    assert destination.stat().st_nlink > 1


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="Hard-link collision requires POSIX filesystem semantics",
)
def test_immutable_collision_large_mismatch_preserves_retained_alias(
    tmp_path: Path,
) -> None:
    """Oversized collided bytes cannot trigger retained-alias deletion."""
    destination = tmp_path / "existing-checkpoint"
    alias = tmp_path / f".{destination.name}.notours0.tmp"
    original = b"longer-than-proposed-checkpoint"
    _ = destination.write_bytes(original)
    os.link(destination, alias)
    writer = cast("ImmutableWriter", vars(progress)["_write_immutable"])
    with pytest.raises(ERROR, match="exceeds maximum byte length"):
        _ = writer(destination, b"small", platform=os.name)
    assert destination.read_bytes() == original
    assert alias.read_bytes() == original
    assert destination.stat().st_ino == alias.stat().st_ino


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="Hard-link collision requires POSIX filesystem semantics",
)
def test_retained_alias_change_after_content_check_preserved(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Concurrent change after comparison must not unlink the alias."""
    destination = tmp_path / "existing-checkpoint"
    alias = tmp_path / f".{destination.name}.retained.tmp"
    original = b"original-checkpoint"
    mutated = b"modified-checkpoint"
    assert len(original) == len(mutated)
    _ = destination.write_bytes(original)
    os.link(destination, alias)
    read_bytes = cast(
        "Callable[..., bytes]", vars(progress)["_read_regular_bytes"]
    )
    writer = cast("ImmutableWriter", vars(progress)["_write_immutable"])

    def mutate_after_read(
        path: Path, context: str, *, max_bytes: int | None = None
    ) -> bytes:
        received = read_bytes(path, context, max_bytes=max_bytes)
        _ = path.write_bytes(mutated)
        return received

    with monkeypatch.context() as context:
        context.setattr(progress, "_read_regular_bytes", mutate_after_read)
        with pytest.raises(ERROR, match="collision inode changed"):
            _ = writer(destination, original, platform=os.name)
    assert destination.read_bytes() == mutated
    assert alias.read_bytes() == mutated
    assert destination.stat().st_ino == alias.stat().st_ino


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="Retained staging aliases require POSIX hard-link semantics",
)
def test_retained_alias_swap_after_identity_check_preserves_foreign_entry(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Collision recovery must not unlink a changed staging pathname."""
    destination = tmp_path / "existing-checkpoint"
    payload = b"verified-checkpoint"
    _ = destination.write_bytes(payload)
    alias = tmp_path / f".{destination.name}.abcdefgh.tmp"
    os.link(destination, alias)
    foreign = tmp_path / "unrelated-retained-entry"
    unrelated_bytes = b"unrelated-file-must-survive"
    _ = foreign.write_bytes(unrelated_bytes)
    foreign_inode = foreign.stat().st_ino
    verify = cast(
        "Callable[[Path, Path, os.stat_result], None]",
        vars(progress)["_verify_retained_immutable_alias"],
    )
    writer = cast("ImmutableWriter", vars(progress)["_write_immutable"])

    def swap_after_check(
        path: Path, staged: Path, previous: os.stat_result
    ) -> None:
        verify(path, staged, previous)
        assert staged == alias
        staged.unlink()
        _ = foreign.replace(staged)

    with monkeypatch.context() as context:
        context.setattr(
            progress, "_verify_retained_immutable_alias", swap_after_check
        )
        with pytest.raises(ERROR, match="recovery cleanup"):
            _ = writer(destination, payload, platform=os.name)

    assert destination.read_bytes() == payload
    assert alias.is_file()
    assert alias.stat().st_ino == foreign_inode
    assert alias.read_bytes() == unrelated_bytes


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="Retained immutable aliases require POSIX hard-link semantics",
)
@pytest.mark.parametrize("source", ["collision", "alias"])
def test_retained_alias_recovery_rejects_foreign_path_receipts(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    source: str,
) -> None:
    """No recovery alias can be unlinked based on forged inode metadata."""
    destination = tmp_path / "existing-checkpoint"
    alias = tmp_path / f".{destination.name}.abcdefgh.tmp"
    payload = b"verified-recovery-checkpoint"
    _ = destination.write_bytes(payload)
    os.link(destination, alias)
    writer = cast("ImmutableWriter", vars(progress)["_write_immutable"])
    original_stat = Path.stat
    collision_receipts = 0
    forged = False

    class ForeignStat:
        def __getattr__(self, field: str) -> object:
            raise AssertionError(f"foreign recovery metadata accessed: {field}")

    def foreign_stat(
        path: Path, *, follow_symlinks: bool = True
    ) -> os.stat_result:
        nonlocal collision_receipts, forged
        if not follow_symlinks:
            if path == destination:
                collision_receipts += 1
                if source == "collision" and collision_receipts == 4:
                    forged = True
                    return cast("os.stat_result", cast("object", ForeignStat()))
            if path == alias and source == "alias":
                forged = True
                return cast("os.stat_result", cast("object", ForeignStat()))
        return original_stat(path, follow_symlinks=follow_symlinks)

    with monkeypatch.context() as context:
        context.setattr(Path, "stat", foreign_stat)
        with pytest.raises(ERROR, match=r"native os.stat_result"):
            _ = writer(destination, payload, platform=os.name)
    assert forged
    assert destination.read_bytes() == alias.read_bytes() == payload
    assert destination.stat().st_nlink == 2


@pytest.mark.parametrize(
    "failure_type",
    [OSError, ValueError, RuntimeError, TypeError, AttributeError],
)
def test_retained_alias_scan_rejects_failed_entry_stat(
    failure_type: type[Exception],
) -> None:
    """Failed directory entry metadata cannot authorize staging recovery."""
    matcher = cast(
        "Callable[[os.DirEntry[str], str, tuple[int, int]], bool]",
        vars(progress)["_matches_retained_immutable_stage"],
    )
    message = "injected retained alias stat failure"

    class FailedEntry:
        name: str = ".checkpoint.abcdefgh.tmp"

        @staticmethod
        def stat(*, follow_symlinks: bool = True) -> os.stat_result:
            assert not follow_symlinks
            raise failure_type(message)

    entry = cast("os.DirEntry[str]", cast("object", FailedEntry()))
    assert matcher(entry, ".checkpoint.", (1, 2)) is False


@pytest.mark.parametrize("foreign_kind", ["str-subclass", "foreign-object"])
def test_retained_alias_scan_rejects_foreign_filename_receipt(
    foreign_kind: str,
) -> None:
    """A forged entry name never establishes ownership of a staging alias."""
    matcher = cast(
        "Callable[[os.DirEntry[str], str, tuple[int, int]], bool]",
        vars(progress)["_matches_retained_immutable_stage"],
    )
    inspected: list[bool] = []

    class SpoofedName(str):
        pass

    class ForeignName:
        def startswith(self, prefix: str) -> object:
            del prefix
            raise AssertionError("foreign filename method executed")

    class ForgedEntry:
        name: object = (
            SpoofedName(".checkpoint.abcdefgh.tmp")
            if foreign_kind == "str-subclass"
            else ForeignName()
        )

        @staticmethod
        def stat(*, follow_symlinks: bool = True) -> os.stat_result:
            assert not follow_symlinks
            inspected.append(True)
            return os.stat_result((
                stat.S_IFREG | 0o600,
                1,
                2,
                1,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
            ))

    entry = cast("os.DirEntry[str]", cast("object", ForgedEntry()))
    assert matcher(entry, ".checkpoint.", (2, 1)) is False
    assert inspected == []


def test_retained_alias_scan_uses_the_admitted_filename_only_once(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Changing an untrusted entry name cannot redirect recovery cleanup."""
    finder = cast(
        "Callable[[Path, tuple[int, int]], Path | None]",
        vars(progress)["_find_retained_immutable_stage"],
    )
    destination = tmp_path / "checkpoint"
    matching_name = ".checkpoint.abcdefgh.tmp"
    foreign_name = "unrelated-user-hardlink"
    name_reads = 0

    class ChangingEntry:
        @property
        def name(self) -> str:
            nonlocal name_reads
            name_reads += 1
            return matching_name if name_reads == 1 else foreign_name

        @staticmethod
        def stat(*, follow_symlinks: bool = True) -> os.stat_result:
            assert not follow_symlinks
            return os.stat_result((
                stat.S_IFREG | 0o600,
                1,
                2,
                1,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
            ))

    class Scan:
        def __enter__(self) -> tuple[ChangingEntry]:
            return (ChangingEntry(),)

        def __exit__(
            self, exception: object, value: object, traceback: object
        ) -> None:
            del exception, value, traceback

    def fake_scandir(directory: Path) -> Scan:
        assert directory == tmp_path
        return Scan()

    with monkeypatch.context() as context:
        context.setattr(os, "scandir", fake_scandir)
        retained = finder(destination, (2, 1))
    assert retained == tmp_path / matching_name
    assert name_reads == 1


@pytest.mark.parametrize("failure", ["iterator", "directory-budget"])
def test_retained_alias_scan_rejects_suppressed_context_failure(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, failure: str
) -> None:
    """A context-manager __exit__ cannot certify a partial alias inventory."""
    finder = cast(
        "Callable[[Path, tuple[int, int]], Path | None]",
        vars(progress)["_find_retained_immutable_stage"],
    )
    destination = tmp_path / "checkpoint"
    matched_name = ".checkpoint.abcdefgh.tmp"
    scan_failed = False

    class MatchingEntry:
        name: str = matched_name

        @staticmethod
        def stat(*, follow_symlinks: bool = True) -> os.stat_result:
            assert not follow_symlinks
            return os.stat_result((
                stat.S_IFREG | 0o600,
                1,
                2,
                1,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
            ))

    class UnrelatedEntry:
        name: str = "unrelated"

    class Scan:
        def __enter__(self) -> Self:
            return self

        def __iter__(self) -> Iterator[MatchingEntry | UnrelatedEntry]:
            nonlocal scan_failed
            yield MatchingEntry()
            if failure == "iterator":
                scan_failed = True
                raise ERROR("staging inventory iterator failed")
            scan_failed = True
            for _ in range(4_096):
                yield UnrelatedEntry()

        def __exit__(
            self, exception: object, value: object, traceback: object
        ) -> bool:
            del exception, value, traceback
            return True

    def fake_scandir(directory: Path) -> Scan:
        assert directory == tmp_path
        return Scan()

    with monkeypatch.context() as context:
        context.setattr(os, "scandir", fake_scandir)
        with pytest.raises(
            ERROR, match=r"inventory iterator|staging alias directory scan"
        ):
            _ = finder(destination, (2, 1))
    assert scan_failed


def test_retained_alias_scan_rejects_foreign_entry_stat() -> None:
    """An untrusted directory entry cannot authenticate a retained stage."""
    matcher = cast(
        "Callable[[os.DirEntry[str], str, tuple[int, int]], bool]",
        vars(progress)["_matches_retained_immutable_stage"],
    )

    class ForeignStat:
        def __getattr__(self, field: str) -> object:
            raise AssertionError(f"foreign directory entry accessed: {field}")

    class ForeignEntry:
        name: str = ".checkpoint.abcdefgh.tmp"

        @staticmethod
        def stat(*, follow_symlinks: bool = True) -> os.stat_result:
            assert not follow_symlinks
            return cast("os.stat_result", cast("object", ForeignStat()))

    foreign = cast("os.DirEntry[str]", cast("object", ForeignEntry()))
    assert matcher(foreign, ".checkpoint.", (1, 2)) is False


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="POSIX byte-oriented filenames require link semantics",
)
@pytest.mark.parametrize(
    "basename",
    ["é" * 100 + ".checkpoint", "\udc80" * 150 + ".checkpoint"],
    ids=["multibyte-utf8", "surrogateescape-byte"],
)
def test_compact_stage_recovery_hashes_filesystem_filename_bytes(
    tmp_path: Path,
    basename: str,
) -> None:
    """Long encoded names recover the digest stage, not a character prefix."""
    destination = tmp_path / basename
    encoded_basename = os.fsencode(destination.name)
    assert len(encoded_basename) > COMPACT_STAGE_PREFIX_THRESHOLD_BYTES
    payload = b"long-encoded-durable-generation"
    try:
        _ = destination.write_bytes(payload)
    except OSError as error:
        pytest.skip(f"byte-oriented filesystem filename unavailable: {error}")
    prefix = ".progress-" + sha256(encoded_basename).hexdigest()[:24] + "."
    alias = tmp_path / f"{prefix}abcdefgh.tmp"
    os.link(destination, alias)
    writer = cast("ImmutableWriter", vars(progress)["_write_immutable"])
    assert writer(destination, payload, platform=os.name) == destination
    assert destination.read_bytes() == payload
    assert destination.stat().st_nlink == 1
    assert not alias.exists()


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM, reason="POSIX hard-link recovery"
)
def test_long_compact_stage_alias_recovered_only_for_own_inode(
    tmp_path: Path,
) -> None:
    """Crash recovery uses the same compact name while checking inode truth."""
    destination = tmp_path / ("c" * 236 + ".checkpoint")
    payload = b"long-destination-retained-generation"
    _ = destination.write_bytes(payload)
    stage_prefix = (
        ".progress-"
        + sha256(os.fsencode(destination.name)).hexdigest()[:24]
        + "."
    )
    retained = tmp_path / f"{stage_prefix}abcdefgh.tmp"
    os.link(destination, retained)
    writer = cast("ImmutableWriter", vars(progress)["_write_immutable"])
    assert writer(destination, payload, platform=os.name) == destination
    assert destination.read_bytes() == payload
    assert destination.stat().st_nlink == 1
    assert not retained.exists()
    assert [path.name for path in tmp_path.iterdir()] == [destination.name]


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM, reason="POSIX hard-link recovery"
)
def test_long_compact_stage_pattern_cannot_recover_foreign_alias(
    tmp_path: Path,
) -> None:
    """A plausible compact name is not evidence for an unrelated inode."""
    destination = tmp_path / ("c" * 236 + ".checkpoint")
    payload = b"long-destination-retained-generation"
    _ = destination.write_bytes(payload)
    stage_prefix = (
        ".progress-"
        + sha256(os.fsencode(destination.name)).hexdigest()[:24]
        + "."
    )
    foreign = tmp_path / f"{stage_prefix}bad!.tmp"
    os.link(destination, foreign)
    writer = cast("ImmutableWriter", vars(progress)["_write_immutable"])
    with pytest.raises(ERROR, match="external hard link"):
        _ = writer(destination, payload, platform=os.name)
    assert destination.read_bytes() == foreign.read_bytes() == payload
    assert destination.stat().st_nlink == EXTERNALLY_LINKED_INODE_COUNT


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="POSIX literal wildcard filenames are required",
)
@pytest.mark.parametrize(
    ("basename", "other_name"),
    [
        ("literal?.chk", ".literalX.chk.foreign.tmp"),
        ("literal*.chk", ".literalX.chk.foreign.tmp"),
        ("literal[ab].chk", ".literala.chk.foreign.tmp"),
    ],
)
def test_collision_alias_discovery_uses_literal_filename(
    tmp_path: Path,
    basename: str,
    other_name: str,
) -> None:
    """Glob syntax in destination names must not discover unrelated aliases."""
    destination = tmp_path / basename
    alias = tmp_path / other_name
    payload = b"same-durable-checkpoint"
    _ = destination.write_bytes(payload)
    os.link(destination, alias)
    writer = cast("ImmutableWriter", vars(progress)["_write_immutable"])
    with pytest.raises(ERROR, match="external hard link"):
        _ = writer(destination, payload, platform=os.name)
    assert destination.read_bytes() == payload
    assert alias.read_bytes() == payload
    assert alias.stat().st_ino == destination.stat().st_ino


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="POSIX literal wildcard filenames are required",
)
@pytest.mark.parametrize(
    "basename",
    ["literal?.chk", "literal*.chk", "literal[ab].chk", "literal[.chk"],
)
def test_retained_alias_recovery_matches_literal_destination(
    tmp_path: Path,
    basename: str,
) -> None:
    """A real staging alias survives glob escaping and can be recovered."""
    destination = tmp_path / basename
    alias = tmp_path / f".{destination.name}.1234abcd.tmp"
    payload = b"durable-checkpoint"
    _ = destination.write_bytes(payload)
    os.link(destination, alias)
    writer = cast("ImmutableWriter", vars(progress)["_write_immutable"])
    assert writer(destination, payload, platform=os.name) == destination
    assert destination.read_bytes() == payload
    assert destination.stat().st_nlink == 1
    assert not alias.exists()


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="Retained staging aliases require POSIX hard-link semantics",
)
def test_retained_alias_discovery_admits_exact_directory_budget(
    tmp_path: Path,
) -> None:
    """A final eligible entry remains recoverable at the admission ceiling."""
    destination = tmp_path / "checkpoint"
    alias = tmp_path / f".{destination.name}.abcdefgh.tmp"
    payload = b"recoverable-state"
    _ = destination.write_bytes(payload)
    os.link(destination, alias)
    # Destination, retained alias, and the retry's temporary complete 4,096.
    for index in range(4_093):
        _ = (tmp_path / f"unrelated-{index:04d}").touch()

    writer = cast("ImmutableWriter", vars(progress)["_write_immutable"])
    assert writer(destination, payload, platform=os.name) == destination
    assert destination.read_bytes() == payload
    assert not alias.exists()
    expected_links = 1
    assert destination.stat().st_nlink == expected_links


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="Retained staging aliases require POSIX hard-link semantics",
)
def test_retained_alias_discovery_bounds_directory_inventory(
    tmp_path: Path,
) -> None:
    """A crowded directory cannot impose an unlimited crash-recovery scan."""
    destination = tmp_path / "checkpoint"
    alias = tmp_path / f".{destination.name}.abcdefgh.tmp"
    payload = b"recoverable-state"
    _ = destination.write_bytes(payload)
    os.link(destination, alias)
    # Destination, retained alias, and the retry's stage bring 4,094 to 4,097.
    for index in range(4_094):
        _ = (tmp_path / f"unrelated-{index:04d}").touch()

    writer = cast("ImmutableWriter", vars(progress)["_write_immutable"])
    with pytest.raises(ERROR, match="staging alias directory scan exceeds"):
        _ = writer(destination, payload, platform=os.name)
    assert destination.read_bytes() == payload
    assert alias.read_bytes() == payload
    expected_links = 2
    assert destination.stat().st_nlink == expected_links


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="Hard-link collision requires POSIX filesystem semantics",
)
@pytest.mark.parametrize(
    "foreign_suffix", ["manual", "a", "abc1234", "abc123456", "abc!1234"]
)
def test_retained_stage_recovery_rejects_non_mkstemp_alias_names(
    tmp_path: Path,
    foreign_suffix: str,
) -> None:
    """A loosely matching temporary-looking user alias is not recovery state."""
    destination = tmp_path / "checkpoint"
    alias = tmp_path / f".{destination.name}.{foreign_suffix}.tmp"
    payload = b"durable-generation"
    _ = destination.write_bytes(payload)
    os.link(destination, alias)
    writer = cast("ImmutableWriter", vars(progress)["_write_immutable"])
    with pytest.raises(ERROR, match="external hard link"):
        _ = writer(destination, payload, platform=os.name)
    assert destination.stat().st_nlink > 1
    assert alias.read_bytes() == payload
    assert destination.stat().st_ino == alias.stat().st_ino


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="Hard-link collision requires POSIX filesystem semantics",
)
def test_immutable_collision_rejects_new_alias_during_read(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Adding a hard link during collision comparison fails final admission."""
    destination = tmp_path / "existing-immutable-generation"
    alias = tmp_path / "foreign-alias-during-collision"
    payload = b"published-generation"
    _ = destination.write_bytes(payload)
    original_reader = cast(
        "Callable[..., bytes]", vars(progress)["_read_regular_bytes"]
    )
    writer = cast("ImmutableWriter", vars(progress)["_write_immutable"])

    def alias_after_read(
        path: Path, context: str, *, max_bytes: int | None = None
    ) -> bytes:
        result = original_reader(path, context, max_bytes=max_bytes)
        os.link(path, alias)
        return result

    with monkeypatch.context() as context:
        context.setattr(progress, "_read_regular_bytes", alias_after_read)
        with pytest.raises(ERROR, match=r"immutable.*hard link"):
            _ = writer(destination, payload, platform=os.name)
    assert alias.exists()
    assert not tuple(tmp_path.glob(f".{destination.name}.*.tmp"))


def test_immutable_collision_rejects_same_bytes_inode_swap_during_read(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A swapped collision inode cannot pass merely by matching its bytes."""
    destination = tmp_path / "existing-immutable-generation"
    replacement = tmp_path / "replacement-immutable-generation"
    payload = b"published-generation"
    _ = destination.write_bytes(payload)
    _ = replacement.write_bytes(payload)
    original_inode = destination.stat().st_ino
    original_reader = cast(
        "Callable[..., bytes]", vars(progress)["_read_regular_bytes"]
    )
    writer = cast("ImmutableWriter", vars(progress)["_write_immutable"])

    def swap_after_read(
        path: Path, context: str, *, max_bytes: int | None = None
    ) -> bytes:
        result = original_reader(path, context, max_bytes=max_bytes)
        _ = replacement.replace(destination)
        return result

    with monkeypatch.context() as context:
        context.setattr(progress, "_read_regular_bytes", swap_after_read)
        with pytest.raises(ERROR, match="collision inode changed"):
            _ = writer(destination, payload, platform=os.name)
    assert destination.read_bytes() == payload
    assert destination.stat().st_ino != original_inode
    assert not tuple(tmp_path.glob(f".{destination.name}.*.tmp"))


def test_immutable_collision_rejects_fifo_swapped_during_open(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Collision inspection must validate the opened immutable descriptor."""
    if os.name == progress.WINDOWS_PLATFORM:
        pytest.skip("nonblocking file opens are POSIX-only")
    destination = tmp_path / "existing-immutable-generation"
    payload = b"published-generation"
    _ = destination.write_bytes(payload)
    reader = cast(
        "Callable[[Path, bytes], None]",
        vars(progress)["_admit_existing_immutable"],
    )
    original_open = os.open

    def swap_then_open(path: Path, flags: int) -> int:
        assert Path(path) == destination
        assert flags & vars(os)["O_NONBLOCK"]
        destination.unlink()
        _make_named_pipe(destination)
        return original_open(path, flags)

    with monkeypatch.context() as context:
        context.setattr(os, "open", swap_then_open)
        with pytest.raises(ERROR, match="immutable progress payload must be"):
            reader(destination, payload)


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="POSIX hard-link injection requires native link publication",
)
def test_immutable_postpublication_alias_is_committed_failure(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A linked generation after publication is committed but not safe."""
    destination = tmp_path / "checkpoint"
    alias = tmp_path / "foreign-published-alias"
    payload = b"durable-checkpoint"
    publisher = cast(
        "Callable[..., None]", vars(progress)["_publish_no_replace"]
    )
    writer = cast("ImmutableWriter", vars(progress)["_write_immutable"])

    def publish_then_alias(
        temporary: Path, target: Path, *, platform: str = os.name
    ) -> None:
        publisher(temporary, target, platform=platform)
        os.link(target, alias)

    with monkeypatch.context() as context:
        context.setattr(progress, "_publish_no_replace", publish_then_alias)
        with pytest.raises(
            progress.ProgressSidecarCommittedError,
            match=r"committed durably.*hard link",
        ) as captured:
            _ = writer(destination, payload, platform=os.name)
    assert captured.value.published_path == destination
    assert destination.read_bytes() == payload
    assert alias.read_bytes() == payload
    assert not tuple(tmp_path.glob(f".{destination.name}.*.tmp"))


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="POSIX hard-link injection requires native link publication",
)
def test_late_immutable_hardlink_blocks_checkpoint_pointer(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A linked but durably committed checkpoint cannot publish its pointer."""
    payload = b"checkpoint-state-v1"
    sidecar = _checkpointed(
        _sidecar(tmp_path), checkpoint=payload, partial=None
    )
    checkpoint = Path(sidecar.checkpoint_path or "")
    alias = tmp_path / "checkpoint-external-alias"
    publisher = cast(
        "Callable[..., None]", vars(progress)["_publish_no_replace"]
    )

    def publish_then_alias(
        temporary: Path, destination: Path, *, platform: str = os.name
    ) -> None:
        publisher(temporary, destination, platform=platform)
        os.link(destination, alias)

    with monkeypatch.context() as context:
        context.setattr(progress, "_publish_no_replace", publish_then_alias)
        with pytest.raises(
            progress.ProgressSidecarCommittedError,
            match=r"committed durably.*hard link",
        ) as captured:
            _ = progress.write_checkpoint_generation(sidecar, payload)
    assert captured.value.published_path == checkpoint
    assert not Path(sidecar.progress_path).exists()
    assert checkpoint.read_bytes() == alias.read_bytes() == payload


def test_immutable_postpublication_inode_swap_is_committed_failure(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A late same-byte inode swap cannot certify staged publication."""
    destination = tmp_path / "checkpoint"
    replacement = tmp_path / "replacement"
    payload = b"durable-checkpoint"
    _ = replacement.write_bytes(payload)
    replacement_inode = replacement.stat().st_ino
    confirmer = cast(
        "Callable[..., None]", vars(progress)["_confirm_publication_durability"]
    )
    writer = cast("ImmutableWriter", vars(progress)["_write_immutable"])

    def confirm_then_swap(
        path: Path, *, context: str, platform: str = os.name
    ) -> None:
        confirmer(path, context=context, platform=platform)
        _ = replacement.replace(path)

    with monkeypatch.context() as context:
        context.setattr(
            progress, "_confirm_publication_durability", confirm_then_swap
        )
        with pytest.raises(
            progress.ProgressSidecarCommittedError,
            match=r"committed durably.*inode changed",
        ) as captured:
            _ = writer(destination, payload, platform=os.name)
    assert captured.value.published_path == destination
    assert destination.stat().st_ino == replacement_inode
    assert destination.read_bytes() == payload


@pytest.mark.parametrize("collision", [False, True])
def test_immutable_rejects_same_byte_swap_immediately_after_publication(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    collision: bool,
) -> None:
    """The published inode must be the one admitted before the final stat."""
    destination = tmp_path / "checkpoint"
    replacement = tmp_path / "replacement"
    payload = b"durable-checkpoint"
    if collision:
        _ = destination.write_bytes(payload)
    original_inode = destination.stat().st_ino if collision else None
    _ = replacement.write_bytes(payload)
    replacement_inode = replacement.stat().st_ino
    publisher = cast(
        "Callable[..., tuple[int, int] | None]",
        vars(progress)["_publish_immutable_payload"],
    )
    writer = cast("ImmutableWriter", vars(progress)["_write_immutable"])

    def publish_then_swap(
        temporary: Path, target: Path, contents: bytes, *, platform: str
    ) -> tuple[int, int] | None:
        admitted = publisher(temporary, target, contents, platform=platform)
        _ = replacement.replace(target)
        return admitted

    with monkeypatch.context() as context:
        context.setattr(
            progress, "_publish_immutable_payload", publish_then_swap
        )
        with pytest.raises(
            progress.ProgressSidecarCommittedError,
            match="committed but published inode",
        ) as captured:
            _ = writer(destination, payload, platform=os.name)
    assert captured.value.published_path == destination
    assert destination.read_bytes() == payload
    assert destination.stat().st_ino == replacement_inode
    assert original_inode is None or original_inode != replacement_inode
    assert not tuple(tmp_path.glob(f".{destination.name}.*.tmp"))


def test_immutable_postpublication_same_inode_content_mutation_is_committed(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A same-inode, same-length checkpoint rewrite cannot report success."""
    destination = tmp_path / "checkpoint"
    payload = b"durable-checkpoint"
    altered = b"X" + payload[1:]
    assert len(altered) == len(payload)
    original_sync = cast(
        "Callable[..., None]", vars(progress)["_confirm_publication_durability"]
    )
    writer = cast("ImmutableWriter", vars(progress)["_write_immutable"])

    def sync_then_mutate(
        path: Path, *, context: str, platform: str = os.name
    ) -> None:
        original_sync(path, context=context, platform=platform)
        _ = path.write_bytes(altered)

    with monkeypatch.context() as context:
        context.setattr(
            progress, "_confirm_publication_durability", sync_then_mutate
        )
        with pytest.raises(
            progress.ProgressSidecarCommittedError,
            match=r"committed durably.*content does not match staged bytes",
        ) as captured:
            _ = writer(destination, payload, platform=os.name)
    assert captured.value.published_path == destination
    assert destination.read_bytes() == altered
    assert not tuple(tmp_path.glob(f".{destination.name}.*.tmp"))


def test_staged_digest_rejects_forged_streaming_sha256_provider(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A false streaming digest cannot certify the staged file bytes."""

    class ForgedDigestStream:
        def update(self, _chunk: bytes) -> None:
            return None

        def digest(self) -> bytes:
            return sha256(b"unrelated-state").digest()

    path = tmp_path / "staged-bytes"
    _ = path.write_bytes(b"valid-state")
    descriptor = os.open(path, os.O_RDONLY)
    staged_digest = cast(
        "Callable[[int, int], bytes]", vars(progress)["_staged_digest"]
    )
    try:
        with monkeypatch.context() as context:
            context.setattr(progress, "sha256", lambda: ForgedDigestStream())
            with pytest.raises(ERROR, match="SHA-256 providers disagree"):
                _ = staged_digest(descriptor, len(b"valid-state"))
    finally:
        os.close(descriptor)


def test_corrupt_durable_checkpoint_cannot_publish_pointer(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A damaged immutable member is committed evidence but no pointer."""
    checkpoint = b"checkpoint-state-v1"
    corrupted = b"X" + checkpoint[1:]
    sidecar = _checkpointed(
        _sidecar(tmp_path), checkpoint=checkpoint, partial=None
    )
    destination = Path(sidecar.checkpoint_path or "")
    original_sync = cast(
        "Callable[..., None]", vars(progress)["_confirm_publication_durability"]
    )

    def checkpoint_sync_then_mutate(
        path: Path, *, context: str, platform: str = os.name
    ) -> None:
        original_sync(path, context=context, platform=platform)
        if path == destination:
            _ = path.write_bytes(corrupted)

    with monkeypatch.context() as context:
        context.setattr(
            progress,
            "_confirm_publication_durability",
            checkpoint_sync_then_mutate,
        )
        with pytest.raises(
            progress.ProgressSidecarCommittedError,
            match=r"committed durably.*content does not match staged bytes",
        ) as captured:
            _ = progress.write_checkpoint_generation(sidecar, checkpoint)
    assert captured.value.published_path == destination
    assert destination.read_bytes() == corrupted
    assert not Path(sidecar.progress_path).exists()


def test_immutable_collision_rejects_named_pipe(tmp_path: Path) -> None:
    """Collided generation FIFOs fail closed without pointer publication."""
    checkpoint = b"checkpoint-state-v1"
    sidecar = _checkpointed(
        _sidecar(tmp_path), checkpoint=checkpoint, partial=None
    )
    destination = Path(sidecar.checkpoint_path or "")
    _make_named_pipe(destination)
    with pytest.raises(
        ERROR, match="immutable progress payload must be a regular file"
    ):
        _ = progress.write_checkpoint_generation(sidecar, checkpoint)
    assert not Path(sidecar.progress_path).exists()


@pytest.mark.skipif(
    not sys.platform.startswith("linux"),
    reason="Requires Linux opened-descriptor pathname verification",
)
def test_progress_reader_rejects_transient_parent_redirect_to_same_inode(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Same-inode hard links must not disguise a redirected open parent."""
    expected_parent = tmp_path / "expected"
    expected_parent.mkdir()
    foreign_parent = tmp_path / "foreign"
    foreign_parent.mkdir()
    original_parent = tmp_path / "original-expected"
    sidecar = _sidecar(expected_parent)
    selected = Path(sidecar.progress_path)
    _ = selected.write_bytes(progress.encode(sidecar))
    outside = foreign_parent / selected.name
    os.link(selected, outside)
    assert selected.stat().st_ino == outside.stat().st_ino
    original_open = os.open

    def redirected_open(path: Path | str, flags: int, *args: int) -> int:
        if Path(path) != selected:
            return original_open(path, flags, *args)
        _ = expected_parent.rename(original_parent)
        expected_parent.symlink_to(foreign_parent, target_is_directory=True)
        try:
            descriptor = original_open(path, flags, *args)
        finally:
            expected_parent.unlink()
            _ = original_parent.rename(expected_parent)
        return descriptor

    with monkeypatch.context() as context:
        context.setattr(os, "open", redirected_open)
        with pytest.raises(ERROR, match="opened path"):
            _ = progress.read(selected)

    assert selected.read_bytes() == outside.read_bytes()
    assert expected_parent.is_dir()
    assert not expected_parent.is_symlink()


@pytest.mark.skipif(
    not sys.platform.startswith("linux"),
    reason="Requires Linux opened-descriptor pathname verification",
)
def test_progress_reader_fails_closed_without_linux_descriptor_path(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Unreadable proc descriptor evidence is a typed read rejection."""
    sidecar = _sidecar(tmp_path)
    selected = Path(sidecar.progress_path)
    _ = selected.write_bytes(progress.encode(sidecar))
    original_readlink = os.readlink
    descriptor_paths: list[str] = []

    def missing_descriptor_path(path: str, *args: int) -> str:
        if path.startswith("/proc/self/fd/"):
            descriptor_paths.append(path)
            raise OSError("injected unavailable proc descriptor path")
        return original_readlink(path, *args)

    with monkeypatch.context() as context:
        context.setattr(os, "readlink", missing_descriptor_path)
        with pytest.raises(ERROR, match="opened path cannot be verified"):
            _ = progress.read(selected)
    assert len(descriptor_paths) == 1
    descriptor = int(descriptor_paths[0].rsplit("/", 1)[-1])
    with pytest.raises(OSError, match="Bad file descriptor"):
        _ = os.fstat(descriptor)
    assert selected.read_bytes() == progress.encode(sidecar)


@pytest.mark.skipif(
    not sys.platform.startswith("linux"),
    reason="Requires Linux opened-descriptor pathname verification",
)
@pytest.mark.parametrize("member", ["pointer", "checkpoint"])
def test_progress_reader_rejects_foreign_linux_descriptor_path_receipt(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    member: str,
) -> None:
    """A lying str subclass cannot certify the opened descriptor path."""
    checkpoint = b"portable-state"
    sidecar = _sidecar(tmp_path)
    if member == "pointer":
        selected = progress.write_atomic(sidecar)
    else:
        sidecar = _checkpointed(sidecar, checkpoint=checkpoint, partial=None)
        _ = progress.write_checkpoint_generation(sidecar, checkpoint)
        assert sidecar.checkpoint_path is not None
        selected = Path(sidecar.checkpoint_path)
    original_bytes = selected.read_bytes()
    original_readlink = os.readlink
    observed: list[str] = []

    class LyingDescriptorPath(str):
        @override
        def __ne__(self, other: object) -> bool:
            return False

    def forged_descriptor_path(path: str, *args: int) -> str:
        if path.startswith("/proc/self/fd/"):
            observed.append(path)
            return LyingDescriptorPath("/foreign/unrelated-inode")
        return original_readlink(path, *args)

    with monkeypatch.context() as context:
        context.setattr(os, "readlink", forged_descriptor_path)
        if member == "pointer":
            with pytest.raises(ERROR, match="opened path"):
                _ = progress.read(selected)
        else:
            with pytest.raises(ERROR, match="opened path"):
                _ = progress.read_checkpoint_generation(sidecar)

    assert len(observed) == 1
    descriptor = int(observed[0].rsplit("/", 1)[-1])
    with pytest.raises(OSError, match="Bad file descriptor"):
        _ = os.fstat(descriptor)
    assert selected.read_bytes() == original_bytes


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="Hard-link generation readers require POSIX filesystem semantics",
)
@pytest.mark.parametrize("member", ["checkpoint", "partial"])
def test_checkpoint_reader_rejects_hardlinked_generation_member(
    tmp_path: Path,
    member: str,
) -> None:
    """An immutable member with another writable pathname is not admitted."""
    checkpoint = b"checkpoint-state-v1"
    partial = b"partial-state-v1"
    sidecar = _checkpointed(
        _sidecar(tmp_path), checkpoint=checkpoint, partial=partial
    )
    _ = progress.write_checkpoint_generation(sidecar, checkpoint, partial)
    selected = {
        "checkpoint": sidecar.checkpoint_path,
        "partial": sidecar.partial_path,
    }[member]
    assert selected is not None
    destination = Path(selected)
    alias = tmp_path / f"foreign-{member}-generation-link"
    os.link(destination, alias)

    with pytest.raises(ERROR, match=f"{member} payload.*hard link"):
        _ = progress.read_checkpoint_generation(sidecar)
    assert destination.read_bytes() == alias.read_bytes()


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="Hard-link generation readers require POSIX filesystem semantics",
)
def test_checkpoint_reader_rejects_alias_added_after_bytes_read(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A late hard link cannot pass the post-read immutable admission."""
    checkpoint = b"checkpoint-state-v1"
    sidecar = _checkpointed(
        _sidecar(tmp_path), checkpoint=checkpoint, partial=None
    )
    _ = progress.write_checkpoint_generation(sidecar, checkpoint)
    alias = tmp_path / "foreign-late-link"
    original_reader = cast(
        "Callable[..., bytes]", vars(progress)["_read_regular_bytes"]
    )

    def link_after_read(
        path: Path, context: str, *, max_bytes: int | None = None
    ) -> bytes:
        result = original_reader(path, context, max_bytes=max_bytes)
        os.link(path, alias)
        return result

    with monkeypatch.context() as context:
        context.setattr(progress, "_read_regular_bytes", link_after_read)
        with pytest.raises(ERROR, match=r"checkpoint payload.*hard link"):
            _ = progress.read_checkpoint_generation(sidecar)
    assert alias.read_bytes() == checkpoint


def test_checkpoint_reader_rejects_inode_swap_after_bytes_read(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """An identical-byte inode swap is rejected after reading a generation."""
    checkpoint = b"checkpoint-state-v1"
    sidecar = _checkpointed(
        _sidecar(tmp_path), checkpoint=checkpoint, partial=None
    )
    _ = progress.write_checkpoint_generation(sidecar, checkpoint)
    destination = Path(sidecar.checkpoint_path or "")
    replacement = tmp_path / "new-generation-inode"
    _ = replacement.write_bytes(checkpoint)
    original_inode = destination.stat().st_ino
    original_reader = cast(
        "Callable[..., bytes]", vars(progress)["_read_regular_bytes"]
    )

    def swap_after_read(
        path: Path, context: str, *, max_bytes: int | None = None
    ) -> bytes:
        result = original_reader(path, context, max_bytes=max_bytes)
        _ = replacement.replace(path)
        return result

    with monkeypatch.context() as context:
        context.setattr(progress, "_read_regular_bytes", swap_after_read)
        with pytest.raises(ERROR, match="checkpoint payload inode changed"):
            _ = progress.read_checkpoint_generation(sidecar)
    assert destination.read_bytes() == checkpoint
    assert destination.stat().st_ino != original_inode


def test_checkpoint_read_rejects_fifo_swapped_during_open(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Checkpoint descriptors reject post-preflight FIFO substitutions."""
    if os.name == progress.WINDOWS_PLATFORM:
        pytest.skip("nonblocking file opens are POSIX-only")
    checkpoint = b"checkpoint-state-v1"
    sidecar = _checkpointed(
        _sidecar(tmp_path), checkpoint=checkpoint, partial=None
    )
    _ = progress.write_checkpoint_generation(sidecar, checkpoint)
    destination = Path(sidecar.checkpoint_path or "")
    original_open = os.open

    def swap_then_open(path: Path, flags: int) -> int:
        assert Path(path) == destination
        assert flags & vars(os)["O_NONBLOCK"]
        destination.unlink()
        _make_named_pipe(destination)
        return original_open(path, flags)

    with monkeypatch.context() as context:
        context.setattr(os, "open", swap_then_open)
        with pytest.raises(ERROR, match="checkpoint payload must be a regular"):
            _ = progress.read_checkpoint_generation(sidecar)


TEMP_FOREIGN_DIRECTORY = "foreign-directory"
TEMP_WRONG_PREFIX = "wrong-prefix"
TEMP_FOREIGN_STRING = "foreign-string"
TEMP_MUTABLE = "mutable"
TEMP_IMMUTABLE = "immutable"
TEMP_REGULAR = "regular"
TEMP_SYMLINK = "symlink"
TEMP_INPLACE = "inplace"


def _replace_staged_progress_temporary(
    writer: Callable[[int, bytes], None],
    destination: Path,
    foreign: Path,
    *,
    replacement: str,
) -> Callable[[int, bytes], None]:
    def substitute(descriptor: int, payload: bytes) -> None:
        writer(descriptor, payload)
        staged = tuple(destination.parent.glob(f".{destination.name}.*.tmp"))
        assert len(staged) == 1
        temporary = staged[0]
        if replacement == TEMP_INPLACE:
            _ = temporary.write_bytes(foreign.read_bytes())
        else:
            temporary.unlink()
            if replacement == TEMP_REGULAR:
                _ = temporary.write_bytes(foreign.read_bytes())
            else:
                temporary.symlink_to(foreign)

    return substitute


@pytest.mark.parametrize("kind", [TEMP_MUTABLE, TEMP_IMMUTABLE])
@pytest.mark.parametrize("replacement", [TEMP_REGULAR, TEMP_SYMLINK])
def test_progress_cleanup_preserves_foreign_staging_replacement(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    kind: str,
    replacement: str,
) -> None:
    """Failed publication must not unlink an unrelated staged-path owner."""
    if replacement == TEMP_SYMLINK and os.name == progress.WINDOWS_PLATFORM:
        pytest.skip("temporary symlink substitution needs POSIX semantics")
    sidecar = _sidecar(tmp_path)
    destination = (
        Path(sidecar.progress_path)
        if kind == TEMP_MUTABLE
        else tmp_path / "checkpoint.bin"
    )
    foreign = tmp_path / "unrelated-source"
    foreign_bytes = b"unrelated-file-must-survive"
    _ = foreign.write_bytes(foreign_bytes)
    foreign_inode = foreign.stat().st_ino
    original_write = cast(
        "Callable[[int, bytes], None]",
        vars(progress)["_write_payload_descriptor"],
    )
    replaced_path: list[Path] = []

    def substitute(descriptor: int, payload: bytes) -> None:
        original_write(descriptor, payload)
        staged = tuple(destination.parent.glob(f".{destination.name}.*.tmp"))
        assert len(staged) == 1
        temporary = staged[0]
        replaced_path.append(temporary)
        temporary.unlink()
        if replacement == TEMP_REGULAR:
            _ = foreign.replace(temporary)
        else:
            temporary.symlink_to(foreign)

    with monkeypatch.context() as context:
        context.setattr(progress, "_write_payload_descriptor", substitute)
        if kind == TEMP_MUTABLE:
            with pytest.raises(ERROR, match="temporary"):
                _ = progress.write_atomic(sidecar)
        else:
            writer = cast("ImmutableWriter", vars(progress)["_write_immutable"])
            with pytest.raises(ERROR, match="temporary"):
                _ = writer(
                    destination, b"expected-checkpoint", platform=os.name
                )

    assert not destination.exists()
    assert len(replaced_path) == 1
    temporary = replaced_path[0]
    if replacement == TEMP_REGULAR:
        assert temporary.is_file()
        assert temporary.stat().st_ino == foreign_inode
        assert temporary.read_bytes() == foreign_bytes
    else:
        assert temporary.is_symlink()
        assert temporary.resolve() == foreign
        assert foreign.read_bytes() == foreign_bytes


@pytest.mark.parametrize("kind", [TEMP_MUTABLE, TEMP_IMMUTABLE])
@pytest.mark.parametrize(
    "replacement", [TEMP_REGULAR, TEMP_SYMLINK, TEMP_INPLACE]
)
def test_progress_temporary_substitution_fails_before_publication(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    *,
    kind: str,
    replacement: str,
) -> None:
    """Only the exact fsynced temporary inode may become a durable output."""
    if replacement == TEMP_SYMLINK and os.name == progress.WINDOWS_PLATFORM:
        pytest.skip("temporary symlink substitution needs POSIX semantics")
    original_write = cast(
        "Callable[[int, bytes], None]",
        vars(progress)["_write_payload_descriptor"],
    )
    foreign = tmp_path / "foreign-payload"
    foreign_payload = b"attacker-replacement"
    _ = foreign.write_bytes(foreign_payload)
    sidecar = _sidecar(tmp_path)
    destination = (
        Path(sidecar.progress_path)
        if kind == TEMP_MUTABLE
        else tmp_path / "checkpoint.bin"
    )

    replace_staged_inode = _replace_staged_progress_temporary(
        original_write, destination, foreign, replacement=replacement
    )

    def publish() -> Path:
        if kind == TEMP_MUTABLE:
            return progress.write_atomic(sidecar)
        writer = cast("ImmutableWriter", vars(progress)["_write_immutable"])
        return writer(destination, b"expected-checkpoint", platform=os.name)

    with monkeypatch.context() as context:
        context.setattr(
            progress, "_write_payload_descriptor", replace_staged_inode
        )
        with pytest.raises(ERROR, match="temporary"):
            _ = publish()
    assert not destination.exists()
    assert foreign.read_bytes() == foreign_payload
    remaining = tuple(tmp_path.glob(f".{destination.name}.*.tmp"))
    if replacement == TEMP_INPLACE:
        assert not remaining
    else:
        assert len(remaining) == 1
        if replacement == TEMP_REGULAR:
            assert remaining[0].read_bytes() == foreign_payload
        else:
            assert remaining[0].is_symlink()
            assert remaining[0].resolve() == foreign


@pytest.mark.parametrize("kind", [TEMP_MUTABLE, TEMP_IMMUTABLE])
def test_same_size_staged_progress_mutation_fails_before_publication(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    kind: str,
) -> None:
    """A changed staged payload must not publish merely because size matches."""
    original_write = cast(
        "Callable[[int, bytes], None]",
        vars(progress)["_write_payload_descriptor"],
    )
    sidecar = _sidecar(tmp_path)
    destination = (
        Path(sidecar.progress_path)
        if kind == TEMP_MUTABLE
        else tmp_path / "checkpoint.bin"
    )

    def mutate_staged_bytes(descriptor: int, payload: bytes) -> None:
        original_write(descriptor, payload)
        staged = tuple(destination.parent.glob(f".{destination.name}.*.tmp"))
        assert len(staged) == 1
        corrupted = bytes([payload[0] ^ 1]) + payload[1:]
        assert len(corrupted) == len(payload)
        _ = staged[0].write_bytes(corrupted)

    def publish() -> Path:
        if kind == TEMP_MUTABLE:
            return progress.write_atomic(sidecar)
        writer = cast("ImmutableWriter", vars(progress)["_write_immutable"])
        return writer(destination, b"expected-checkpoint", platform=os.name)

    with monkeypatch.context() as context:
        context.setattr(
            progress, "_write_payload_descriptor", mutate_staged_bytes
        )
        with pytest.raises(ERROR, match=r"temporary.*(content|bytes)"):
            _ = publish()
    assert not destination.exists()
    assert not tuple(tmp_path.glob(f".{destination.name}.*.tmp"))


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="Hard-link substitution requires POSIX filesystem semantics",
)
@pytest.mark.parametrize("kind", [TEMP_MUTABLE, TEMP_IMMUTABLE])
def test_progress_staging_hardlink_alias_rejected_before_publication(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    kind: str,
) -> None:
    """A linked staged inode would make final progress mutable by its alias."""
    sidecar = _sidecar(tmp_path)
    destination = (
        Path(sidecar.progress_path)
        if kind == TEMP_MUTABLE
        else tmp_path / "checkpoint.bin"
    )
    alias = tmp_path / "foreign-staged-hardlink"
    original_write = cast(
        "Callable[[int, bytes], None]",
        vars(progress)["_write_payload_descriptor"],
    )

    def link_staged_inode(descriptor: int, payload: bytes) -> None:
        original_write(descriptor, payload)
        staged = tuple(tmp_path.glob(f".{destination.name}.*.tmp"))
        assert len(staged) == 1
        os.link(staged[0], alias)
        assert alias.stat().st_ino == staged[0].stat().st_ino

    def publish() -> Path:
        if kind == TEMP_MUTABLE:
            return progress.write_atomic(sidecar)
        writer = cast("ImmutableWriter", vars(progress)["_write_immutable"])
        return writer(destination, b"expected-checkpoint", platform=os.name)

    with monkeypatch.context() as context:
        context.setattr(
            progress, "_write_payload_descriptor", link_staged_inode
        )
        with pytest.raises(ERROR, match=r"temporary.*link"):
            _ = publish()
    assert alias.exists()
    assert not destination.exists()
    assert not tuple(tmp_path.glob(f".{destination.name}.*.tmp"))


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="Hard-link substitution requires POSIX filesystem semantics",
)
def test_progress_staging_hardlink_during_digest_rejected(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A new alias during content hashing fails final inode admission."""
    sidecar = _sidecar(tmp_path)
    destination = Path(sidecar.progress_path)
    alias = tmp_path / "foreign-during-read-hardlink"
    original_chunk = cast(
        "Callable[[int, int], bytes]", vars(progress)["_read_staged_chunk"]
    )

    def inject_link(descriptor: int, requested: int) -> bytes:
        if not alias.exists():
            staged = tuple(tmp_path.glob(f".{destination.name}.*.tmp"))
            assert len(staged) == 1
            os.link(staged[0], alias)
        return original_chunk(descriptor, requested)

    with monkeypatch.context() as context:
        context.setattr(progress, "_read_staged_chunk", inject_link)
        with pytest.raises(ERROR, match=r"temporary.*link"):
            _ = progress.write_atomic(sidecar)
    assert alias.exists()
    assert not destination.exists()
    assert not tuple(tmp_path.glob(f".{destination.name}.*.tmp"))


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="Hard-link substitution requires POSIX filesystem semantics",
)
def test_progress_staging_hardlink_after_reader_close_rejected(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Post-read pathname admission blocks a newly linked staging inode."""
    destination = tmp_path / "checkpoint.bin"
    alias = tmp_path / "foreign-after-close-hardlink"
    original_close = cast(
        "Callable[[int], None]", vars(progress)["_close_staged_reader"]
    )

    def close_then_link(descriptor: int) -> None:
        original_close(descriptor)
        staged = tuple(tmp_path.glob(f".{destination.name}.*.tmp"))
        assert len(staged) == 1
        os.link(staged[0], alias)

    with monkeypatch.context() as context:
        context.setattr(progress, "_close_staged_reader", close_then_link)
        writer = cast("ImmutableWriter", vars(progress)["_write_immutable"])
        with pytest.raises(ERROR, match=r"temporary.*link"):
            _ = writer(destination, b"expected-checkpoint", platform=os.name)
    assert alias.exists()
    assert not destination.exists()
    assert not tuple(tmp_path.glob(f".{destination.name}.*.tmp"))


@pytest.mark.parametrize("kind", [TEMP_MUTABLE, TEMP_IMMUTABLE])
def test_staged_close_mutation_rejects_before_publication(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    kind: str,
) -> None:
    """A reader-close byte rewrite cannot publish the unverified stage."""
    sidecar = _sidecar(tmp_path)
    destination = (
        Path(sidecar.progress_path)
        if kind == TEMP_MUTABLE
        else tmp_path / "checkpoint.bin"
    )
    original_open = cast(
        "Callable[[Path], int]", vars(progress)["_open_staged_reader"]
    )
    staged_descriptors: set[int] = set()
    mutator = StagedCloseByteMutator(destination, os.close, staged_descriptors)

    def tracked_open(path: Path) -> int:
        descriptor = original_open(path)
        staged_descriptors.add(descriptor)
        return descriptor

    def publish() -> Path:
        if kind == TEMP_MUTABLE:
            return progress.write_atomic(sidecar)
        writer = cast("ImmutableWriter", vars(progress)["_write_immutable"])
        return writer(destination, b"checkpoint", platform=os.name)

    with monkeypatch.context() as context:
        context.setattr(progress, "_open_staged_reader", tracked_open)
        context.setattr(os, "close", mutator)
        with pytest.raises(ERROR, match="progress temporary") as captured:
            _ = publish()
    assert not isinstance(
        captured.value, progress.ProgressSidecarCommittedError
    )
    assert mutator.rewrites == 1
    assert not destination.exists()
    assert not tuple(tmp_path.glob(f".{destination.name}.*.tmp"))


def test_progress_temporary_hash_reads_in_bounded_chunks(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Verifying a larger opaque checkpoint never requests huge raw reads."""
    payload = bytes(range(256)) * 1_025
    destination = tmp_path / "checkpoint.bin"
    requested: list[int] = []
    original_read = os.read

    def tracked_read(descriptor: int, size: int) -> bytes:
        if os.fstat(descriptor).st_size == len(payload):
            requested.append(size)
        return original_read(descriptor, size)

    with monkeypatch.context() as context:
        context.setattr(os, "read", tracked_read)
        writer = cast("ImmutableWriter", vars(progress)["_write_immutable"])
        assert writer(destination, payload, platform=os.name) == destination
        assert destination.read_bytes() == payload
    minimum_reads = len(payload) // RAW_READ_CHUNK_BYTES + 1
    assert len(requested) >= minimum_reads
    assert requested[-1] == 1
    assert all(1 <= size <= RAW_READ_CHUNK_BYTES for size in requested)


@pytest.mark.parametrize("kind", [TEMP_MUTABLE, TEMP_IMMUTABLE])
def test_progress_temporary_rejects_incomplete_staged_read(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    kind: str,
) -> None:
    """A short staging verification is not an accepted publication."""
    sidecar = _sidecar(tmp_path)
    destination = (
        Path(sidecar.progress_path)
        if kind == TEMP_MUTABLE
        else tmp_path / "checkpoint.bin"
    )
    original_read = os.read
    failed = False

    def premature_eof(descriptor: int, size: int) -> bytes:
        nonlocal failed
        if not failed and size > 1:
            failed = True
            return b""
        return original_read(descriptor, size)

    def publish() -> Path:
        if kind == TEMP_MUTABLE:
            return progress.write_atomic(sidecar)
        writer = cast("ImmutableWriter", vars(progress)["_write_immutable"])
        return writer(destination, b"expected-checkpoint", platform=os.name)

    with monkeypatch.context() as context:
        context.setattr(os, "read", premature_eof)
        with pytest.raises(ERROR, match="incomplete staged bytes"):
            _ = publish()
    assert failed
    assert not destination.exists()
    assert not tuple(tmp_path.glob(f".{destination.name}.*.tmp"))


TEMP_OVERLONG_READ = "overlong"
TEMP_WRONG_READ_TYPE = "wrong-type"
TEMP_READ_ERROR = "os-error"


@pytest.mark.parametrize(
    "fault", [TEMP_OVERLONG_READ, TEMP_WRONG_READ_TYPE, TEMP_READ_ERROR]
)
def test_progress_staged_reader_fault_fails_closed(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    fault: str,
) -> None:
    """An untrusted staged read must not publish malformed or partial bytes."""
    destination = tmp_path / "checkpoint.bin"
    payload = b"expected-checkpoint"
    original_read = os.read
    injected = False

    def malformed_read(descriptor: int, size: int) -> bytes:
        nonlocal injected
        if not injected and size > 1:
            injected = True
            if fault == TEMP_OVERLONG_READ:
                return b"X" * (size + 1)
            if fault == TEMP_WRONG_READ_TYPE:
                return cast("bytes", cast("object", "foreign-text"))
            message = "injected staged reader failure"
            raise OSError(message)
        return original_read(descriptor, size)

    with monkeypatch.context() as context:
        context.setattr(os, "read", malformed_read)
        writer = cast("ImmutableWriter", vars(progress)["_write_immutable"])
        with pytest.raises(ERROR, match="progress temporary"):
            _ = writer(destination, payload, platform=os.name)
    assert injected
    assert not destination.exists()
    assert not tuple(tmp_path.glob(f".{destination.name}.*.tmp"))


def test_same_size_progress_mutation_keeps_prior_durable_pointer(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A corrupted second staging write cannot overwrite valid progress."""
    previous = _sidecar(tmp_path)
    destination = progress.write_atomic(previous)
    candidate = replace(
        previous,
        active_elapsed_ns=previous.active_elapsed_ns + 1,
        wall_elapsed_ns=previous.wall_elapsed_ns + 1,
        units_completed=previous.units_completed + 1,
        updated_at="2026-08-06T14:00:02Z",
    )
    original_write = cast(
        "Callable[[int, bytes], None]",
        vars(progress)["_write_payload_descriptor"],
    )

    def rewrite_staged_payload(descriptor: int, payload: bytes) -> None:
        original_write(descriptor, payload)
        stages = tuple(destination.parent.glob(f".{destination.name}.*.tmp"))
        assert len(stages) == 1
        overwritten = b"X" + payload[1:]
        assert len(overwritten) == len(payload)
        _ = stages[0].write_bytes(overwritten)

    with monkeypatch.context() as context:
        context.setattr(
            progress, "_write_payload_descriptor", rewrite_staged_payload
        )
        with pytest.raises(ERROR, match="progress temporary content"):
            _ = progress.write_atomic(candidate)
    assert progress.read(destination) == previous
    assert not tuple(tmp_path.glob(f".{destination.name}.*.tmp"))


@pytest.mark.parametrize("kind", [TEMP_MUTABLE, TEMP_IMMUTABLE])
@pytest.mark.parametrize("receipt", [True, 7, "closed"])
def test_staged_reader_close_requires_native_none_receipt(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    kind: str,
    receipt: object,
) -> None:
    """A false raw close completion cannot authorize staged publication."""
    sidecar = _sidecar(tmp_path)
    destination = (
        Path(sidecar.progress_path)
        if kind == TEMP_MUTABLE
        else tmp_path / "checkpoint.bin"
    )
    original_open = os.open
    original_close = os.close
    staged_readers: set[int] = set()
    returned = 0

    def tracked_open(path: Path, flags: int, mode: int = 0o777) -> int:
        descriptor = original_open(path, flags, mode)
        if Path(path).name.endswith(".tmp"):
            staged_readers.add(descriptor)
        return descriptor

    def forged_close(descriptor: int) -> object:
        nonlocal returned
        result = original_close(descriptor)
        if descriptor in staged_readers:
            staged_readers.remove(descriptor)
            returned += 1
            return receipt
        return result

    with monkeypatch.context() as context:
        context.setattr(os, "open", tracked_open)
        context.setattr(os, "close", forged_close)
        writer = cast("ImmutableWriter", vars(progress)["_write_immutable"])
        if kind == TEMP_MUTABLE:
            with pytest.raises(ERROR, match="descriptor close failed"):
                _ = progress.write_atomic(sidecar)
        else:
            with pytest.raises(ERROR, match="descriptor close failed"):
                _ = writer(destination, b"checkpoint", platform=os.name)
    assert returned == 1
    assert not destination.exists()
    assert not tuple(tmp_path.glob(f".{destination.name}.*.tmp"))


@pytest.mark.parametrize("kind", [TEMP_MUTABLE, TEMP_IMMUTABLE])
def test_staged_reader_false_close_receipt_preserves_primary_error(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    kind: str,
) -> None:
    """Close receipt is secondary to an earlier typed content-read fault."""
    sidecar = _sidecar(tmp_path)
    destination = (
        Path(sidecar.progress_path)
        if kind == TEMP_MUTABLE
        else tmp_path / "checkpoint.bin"
    )
    original_open = os.open
    original_close = os.close
    staged_readers: set[int] = set()
    primary = ERROR("primary staged read refusal")

    def tracked_open(path: Path, flags: int, mode: int = 0o777) -> int:
        descriptor = original_open(path, flags, mode)
        if Path(path).name.endswith(".tmp"):
            staged_readers.add(descriptor)
        return descriptor

    def forged_close(descriptor: int) -> object:
        result = original_close(descriptor)
        if descriptor in staged_readers:
            staged_readers.remove(descriptor)
            return True
        return result

    def fail_staged_read(descriptor: int, requested: int) -> bytes:
        del descriptor, requested
        raise primary

    with monkeypatch.context() as context:
        context.setattr(os, "open", tracked_open)
        context.setattr(os, "close", forged_close)
        context.setattr(progress, "_read_staged_chunk", fail_staged_read)
        writer = cast("ImmutableWriter", vars(progress)["_write_immutable"])
        if kind == TEMP_MUTABLE:
            with pytest.raises(
                ERROR, match="primary staged read refusal"
            ) as captured:
                _ = progress.write_atomic(sidecar)
        else:
            with pytest.raises(
                ERROR, match="primary staged read refusal"
            ) as captured:
                _ = writer(destination, b"checkpoint", platform=os.name)
    assert captured.value is primary
    close_receipt = "progress temporary descriptor close receipt must be None"
    assert getattr(primary, "__notes__", None) == [
        f"progress temporary descriptor close also failed: {close_receipt}"
    ]
    assert not destination.exists()


@pytest.mark.parametrize("kind", [TEMP_MUTABLE, TEMP_IMMUTABLE])
@pytest.mark.parametrize("site", ["open", "path-stat"])
@pytest.mark.parametrize("failure_type", [TypeError, AttributeError])
def test_staging_reader_open_and_path_stat_errors_are_typed(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    kind: str,
    site: str,
    failure_type: type[Exception],
) -> None:
    """Unexpected host staging probes reject before publishing any artifact."""
    sidecar = _sidecar(tmp_path)
    destination = (
        Path(sidecar.progress_path)
        if kind == TEMP_MUTABLE
        else tmp_path / "checkpoint.bin"
    )
    message = "injected staging admission dependency failure"
    actual_open = os.open
    actual_stat = Path.stat
    probes: list[str] = []

    def failing_open(path: Path, flags: int, mode: int = 0o777) -> int:
        if Path(path).name.endswith(".tmp") and not flags & os.O_CREAT:
            probes.append("open")
            raise failure_type(message)
        return actual_open(path, flags, mode)

    def failing_stat(
        path: Path, *, follow_symlinks: bool = True
    ) -> os.stat_result:
        if path.name.endswith(".tmp") and not follow_symlinks and not probes:
            probes.append("path-stat")
            raise failure_type(message)
        return actual_stat(path, follow_symlinks=follow_symlinks)

    expected = (
        "progress temporary cannot be verified"
        if site == "open"
        else "progress temporary identity cannot be verified"
    )
    with monkeypatch.context() as context:
        if site == "open":
            context.setattr(os, "open", failing_open)
        else:
            context.setattr(Path, "stat", failing_stat)
        with pytest.raises(ERROR, match=expected) as captured:
            _ = _publish_for_temporary_admission_test(
                kind, sidecar, destination
            )
    assert message in str(captured.value)
    assert probes == [site]
    assert not destination.exists()
    assert not tuple(tmp_path.glob(f".{destination.name}.*.tmp"))


@pytest.mark.parametrize(
    "failure_type", [RuntimeError, TypeError, AttributeError]
)
def test_staged_reader_close_failure_rejects_immutable_publication(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    failure_type: type[Exception],
) -> None:
    """Successful content verification still requires clean reader closure."""
    destination = tmp_path / "checkpoint.bin"
    payload = b"expected-checkpoint"
    original_close = os.close
    close_failure = "injected staged reader close failure"
    failed = False

    def reject_reader_close(descriptor: int) -> None:
        nonlocal failed
        observed = os.fstat(descriptor)
        original_close(descriptor)
        if stat.S_ISREG(observed.st_mode) and observed.st_size == len(payload):
            failed = True
            raise failure_type(close_failure)

    with monkeypatch.context() as context:
        context.setattr(os, "close", reject_reader_close)
        writer = cast("ImmutableWriter", vars(progress)["_write_immutable"])
        with pytest.raises(ERROR, match="descriptor close failed") as captured:
            _ = writer(destination, payload, platform=os.name)
    assert failed
    assert isinstance(captured.value.__cause__, failure_type)
    assert close_failure in str(captured.value)
    assert not destination.exists()
    assert not tuple(tmp_path.glob(f".{destination.name}.*.tmp"))


@pytest.mark.parametrize(
    "failure_type", [RuntimeError, TypeError, AttributeError]
)
def test_staged_reader_close_fault_cannot_mask_primary_read_failure(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    failure_type: type[Exception],
) -> None:
    """Content-read failure stays primary if descriptor cleanup also fails."""
    destination = tmp_path / "checkpoint.bin"
    payload = b"expected-checkpoint"
    original_close = os.close
    read_failure = "injected staged primary read failure"
    close_failure = "injected staged secondary close failure"

    def reject_reader_close(descriptor: int) -> None:
        observed = os.fstat(descriptor)
        original_close(descriptor)
        if stat.S_ISREG(observed.st_mode) and observed.st_size == len(payload):
            raise failure_type(close_failure)

    def reject_reader_read(descriptor: int, size: int) -> bytes:
        del descriptor, size
        raise OSError(read_failure)

    with monkeypatch.context() as context:
        context.setattr(os, "close", reject_reader_close)
        context.setattr(os, "read", reject_reader_read)
        writer = cast("ImmutableWriter", vars(progress)["_write_immutable"])
        with pytest.raises(ERROR, match=read_failure) as captured:
            _ = writer(destination, payload, platform=os.name)
    assert isinstance(captured.value.__cause__, OSError)
    assert getattr(captured.value, "__notes__", None) == [
        f"progress temporary descriptor close also failed: {close_failure}"
    ]
    assert not destination.exists()
    assert not tuple(tmp_path.glob(f".{destination.name}.*.tmp"))


def test_pointer_staged_reader_preserves_original_io_error_cause(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A typed staged-reader rejection must retain its original I/O cause."""
    sidecar = _sidecar(tmp_path)
    destination = Path(sidecar.progress_path)
    read_failure = "injected mutable reader I/O failure"
    close_failure = "injected mutable reader close failure"
    original_close = os.close
    staged_size = len(progress.encode(sidecar))

    def reject_staged_read(descriptor: int, size: int) -> bytes:
        del descriptor, size
        raise OSError(read_failure)

    def reject_staged_close(descriptor: int) -> None:
        observed = os.fstat(descriptor)
        original_close(descriptor)
        if stat.S_ISREG(observed.st_mode) and observed.st_size == staged_size:
            raise RuntimeError(close_failure)

    with monkeypatch.context() as context:
        context.setattr(os, "read", reject_staged_read)
        context.setattr(os, "close", reject_staged_close)
        with pytest.raises(ERROR, match=read_failure) as captured:
            _ = progress.write_atomic(sidecar)
    assert isinstance(captured.value.__cause__, OSError)
    assert str(captured.value.__cause__) == read_failure
    assert getattr(captured.value, "__notes__", None) == [
        f"progress temporary descriptor close also failed: {close_failure}"
    ]
    assert not destination.exists()
    assert not tuple(tmp_path.glob(f".{destination.name}.*.tmp"))


def _inject_temporary_descriptor_admission_failure(
    context: pytest.MonkeyPatch,
    staged_descriptors: list[int],
    message: str,
    *,
    failure_type: type[Exception] = OSError,
) -> None:
    original_mkstemp = tempfile.mkstemp
    original_fstat = os.fstat

    def tracked_mkstemp(
        *, prefix: str, suffix: str, **options: Path
    ) -> tuple[int, str]:
        descriptor, name = original_mkstemp(
            dir=options["dir"], prefix=prefix, suffix=suffix
        )
        staged_descriptors.append(descriptor)
        return descriptor, name

    def fail_staged_fstat(descriptor: int) -> os.stat_result:
        if descriptor in staged_descriptors:
            raise failure_type(message)
        return original_fstat(descriptor)

    context.setattr(tempfile, "mkstemp", tracked_mkstemp)
    context.setattr(os, "fstat", fail_staged_fstat)


def _substituting_temporary_creator(
    original: Callable[..., tuple[int, str]],
    staged_paths: list[Path],
    *,
    foreign: Path,
    replacement: str,
) -> Callable[..., tuple[int, str]]:
    """Create a real staging fd, then replace only its pathname.

    Returns:
        A deterministic foreign-path-injection creator for mkstemp.

    """

    def create(*, prefix: str, suffix: str, **options: Path) -> tuple[int, str]:
        descriptor, name = original(
            dir=options["dir"], prefix=prefix, suffix=suffix
        )
        staged = Path(name)
        staged_paths.append(staged)
        staged.unlink()
        if replacement == TEMP_REGULAR:
            _ = foreign.replace(staged)
        else:
            staged.symlink_to(foreign)
        return descriptor, name

    return create


def _publish_for_temporary_admission_test(
    kind: str, sidecar: progress.ProgressSidecar, destination: Path
) -> Path:
    """Invoke either publisher with the test fixture destination.

    Returns:
        Published pointer or immutable generation path.

    """
    if kind == TEMP_MUTABLE:
        return progress.write_atomic(sidecar)
    writer = cast("ImmutableWriter", vars(progress)["_write_immutable"])
    return writer(destination, b"expected-checkpoint", platform=os.name)


@pytest.mark.parametrize("kind", [TEMP_MUTABLE, TEMP_IMMUTABLE])
@pytest.mark.parametrize(
    "relative_output", ["program.malbolge", "nested/program.malbolge"]
)
def test_writer_accepts_canonical_mkstemp_stage_for_relative_output(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    *,
    kind: str,
    relative_output: str,
) -> None:
    """Native mkstemp returns absolute stages for relative output paths."""
    monkeypatch.chdir(tmp_path)
    output = Path(relative_output)
    original = _sidecar(tmp_path)
    sidecar = replace(
        original,
        output_path=str(output),
        progress_path=str(progress.progress_path(output)),
    )
    destination = (
        Path(sidecar.progress_path)
        if kind == TEMP_MUTABLE
        else output.with_suffix(".checkpoint.bin")
    )
    published = _publish_for_temporary_admission_test(
        kind, sidecar, destination
    )
    assert published == destination
    assert destination.is_file()
    expected = (
        progress.encode(sidecar)
        if kind == TEMP_MUTABLE
        else b"expected-checkpoint"
    )
    assert destination.read_bytes() == expected


@pytest.mark.parametrize("kind", [TEMP_MUTABLE, TEMP_IMMUTABLE])
@pytest.mark.parametrize(
    "forgery", [TEMP_FOREIGN_DIRECTORY, TEMP_WRONG_PREFIX, TEMP_FOREIGN_STRING]
)
def test_writer_rejects_forged_mkstemp_path_receipt(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    *,
    kind: str,
    forgery: str,
) -> None:
    """A valid staging inode cannot certify a forged creator pathname."""
    sidecar = _sidecar(tmp_path)
    destination = (
        Path(sidecar.progress_path)
        if kind == TEMP_MUTABLE
        else tmp_path / "checkpoint.bin"
    )
    original_mkstemp = tempfile.mkstemp
    created: list[tuple[int, Path]] = []
    foreign_dir = tmp_path / "foreign"
    foreign_dir.mkdir()

    @final
    class ForeignString(str):
        __slots__ = ()

    def forged_mkstemp(
        *, prefix: str, suffix: str, **options: Path
    ) -> tuple[int, str]:
        directory = (
            foreign_dir if forgery == TEMP_FOREIGN_DIRECTORY else options["dir"]
        )
        stage_prefix = (
            "other-stage." if forgery == TEMP_WRONG_PREFIX else prefix
        )
        descriptor, name = original_mkstemp(
            dir=directory, prefix=stage_prefix, suffix=suffix
        )
        created.append((descriptor, Path(name)))
        returned_name = (
            ForeignString(name) if forgery == TEMP_FOREIGN_STRING else name
        )
        return descriptor, returned_name

    with monkeypatch.context() as context:
        context.setattr(tempfile, "mkstemp", forged_mkstemp)
        with pytest.raises(ERROR, match="temporary path receipt"):
            _ = _publish_for_temporary_admission_test(
                kind, sidecar, destination
            )
    assert len(created) == 1
    descriptor, stage = created[0]
    with pytest.raises(OSError, match="Bad file descriptor"):
        _ = os.fstat(descriptor)
    assert not destination.exists()
    assert stage.is_file()
    assert stage.read_bytes() == EMPTY_PAYLOAD


@pytest.mark.parametrize(
    "failure_type",
    [OSError, ValueError, RuntimeError, TypeError, AttributeError],
)
@pytest.mark.parametrize("kind", [TEMP_MUTABLE, TEMP_IMMUTABLE])
def test_temporary_descriptor_admission_failure_closes_raw_fd(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    *,
    kind: str,
    failure_type: type[Exception],
) -> None:
    """Failure before writer stream ownership must close mkstemp's fd."""
    staged_descriptors: list[int] = []
    message = "injected temporary descriptor fstat failure"
    sidecar = _sidecar(tmp_path)
    destination = (
        Path(sidecar.progress_path)
        if kind == TEMP_MUTABLE
        else tmp_path / "checkpoint.bin"
    )

    with monkeypatch.context() as context:
        _inject_temporary_descriptor_admission_failure(
            context, staged_descriptors, message, failure_type=failure_type
        )
        with pytest.raises(ERROR, match=message):
            _ = _publish_for_temporary_admission_test(
                kind, sidecar, destination
            )
    assert len(staged_descriptors) == 1
    with pytest.raises(OSError, match="Bad file descriptor"):
        _ = os.fstat(staged_descriptors[0])
    assert not destination.exists()
    # No staging inode was admitted, so the path cannot be safely unlinked.
    retained = tuple(tmp_path.glob(f".{destination.name}.*.tmp"))
    assert len(retained) == 1
    assert retained[0].read_bytes() == EMPTY_PAYLOAD


@pytest.mark.parametrize("kind", [TEMP_MUTABLE, TEMP_IMMUTABLE])
@pytest.mark.parametrize("receipt_number", [1, 3, 5])
def test_writer_rejects_foreign_staging_descriptor_receipts(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    kind: str,
    receipt_number: int,
) -> None:
    """Staging metadata cannot substitute foreign inode properties."""
    sidecar = _sidecar(tmp_path)
    destination = (
        Path(sidecar.progress_path)
        if kind == TEMP_MUTABLE
        else tmp_path / "checkpoint.bin"
    )
    original_mkstemp = tempfile.mkstemp
    original_fstat = os.fstat
    staged_descriptors: list[int] = []
    staged_receipts = 0

    class ForeignStat:
        def __getattr__(self, field: str) -> object:
            raise AssertionError(f"foreign staging metadata accessed: {field}")

    def track_mkstemp(
        *, prefix: str, suffix: str, **options: Path
    ) -> tuple[int, str]:
        descriptor, name = original_mkstemp(
            dir=options["dir"], prefix=prefix, suffix=suffix
        )
        staged_descriptors.append(descriptor)
        return descriptor, name

    def foreign_fstat(descriptor: int) -> os.stat_result:
        nonlocal staged_receipts
        if descriptor in staged_descriptors:
            staged_receipts += 1
            if staged_receipts == receipt_number:
                return cast("os.stat_result", cast("object", ForeignStat()))
        return original_fstat(descriptor)

    with monkeypatch.context() as context:
        context.setattr(tempfile, "mkstemp", track_mkstemp)
        context.setattr(os, "fstat", foreign_fstat)
        with pytest.raises(ERROR, match=r"native os.stat_result"):
            _ = _publish_for_temporary_admission_test(
                kind, sidecar, destination
            )
    assert len(staged_descriptors) == 1
    assert staged_receipts == receipt_number
    with pytest.raises(OSError, match="Bad file descriptor"):
        _ = os.fstat(staged_descriptors[0])
    assert not destination.exists()


@pytest.mark.parametrize("kind", [TEMP_MUTABLE, TEMP_IMMUTABLE])
@pytest.mark.parametrize("receipt_number", [1, 4])
def test_writer_rejects_foreign_staging_path_receipts(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    kind: str,
    receipt_number: int,
) -> None:
    """A forged staging pathname cannot authorize pointer publication."""
    sidecar = _sidecar(tmp_path)
    destination = (
        Path(sidecar.progress_path)
        if kind == TEMP_MUTABLE
        else tmp_path / "checkpoint.bin"
    )
    original_mkstemp = tempfile.mkstemp
    original_stat = Path.stat
    staged_paths: list[Path] = []
    staged_receipts = 0

    class ForeignStat:
        def __getattr__(self, field: str) -> object:
            raise AssertionError(f"foreign staging metadata accessed: {field}")

    def track_mkstemp(
        *, prefix: str, suffix: str, **options: Path
    ) -> tuple[int, str]:
        descriptor, name = original_mkstemp(
            dir=options["dir"], prefix=prefix, suffix=suffix
        )
        staged_paths.append(Path(name))
        return descriptor, name

    def foreign_stat(
        path: Path, *, follow_symlinks: bool = True
    ) -> os.stat_result:
        nonlocal staged_receipts
        if path in staged_paths:
            staged_receipts += 1
            if staged_receipts == receipt_number:
                return cast("os.stat_result", cast("object", ForeignStat()))
        return original_stat(path, follow_symlinks=follow_symlinks)

    with monkeypatch.context() as context:
        context.setattr(tempfile, "mkstemp", track_mkstemp)
        context.setattr(Path, "stat", foreign_stat)
        with pytest.raises(ERROR, match=r"native os.stat_result"):
            _ = _publish_for_temporary_admission_test(
                kind, sidecar, destination
            )
    assert len(staged_paths) == 1
    assert staged_receipts >= receipt_number
    assert not destination.exists()


@pytest.mark.parametrize("kind", [TEMP_MUTABLE, TEMP_IMMUTABLE])
def test_cleanup_keeps_primary_when_staged_stat_receipt_is_foreign(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    kind: str,
) -> None:
    """Foreign cleanup metadata must neither unlink a stage nor mask failure."""
    sidecar = _sidecar(tmp_path)
    destination = (
        Path(sidecar.progress_path)
        if kind == TEMP_MUTABLE
        else tmp_path / "checkpoint.bin"
    )
    original_mkstemp = tempfile.mkstemp
    original_stat = Path.stat
    staged_paths: list[Path] = []
    forged = False
    failure = "injected primary staging write failure"

    class ForeignStat:
        def __getattr__(self, field: str) -> object:
            raise AssertionError(f"foreign cleanup metadata accessed: {field}")

    def track_stage(
        *, prefix: str, suffix: str, **options: Path
    ) -> tuple[int, str]:
        descriptor, name = original_mkstemp(
            dir=options["dir"], prefix=prefix, suffix=suffix
        )
        staged_paths.append(Path(name))
        return descriptor, name

    def forged_stat(
        path: Path, *, follow_symlinks: bool = True
    ) -> os.stat_result:
        nonlocal forged
        if not follow_symlinks and path in staged_paths:
            forged = True
            return cast("os.stat_result", cast("object", ForeignStat()))
        return original_stat(path, follow_symlinks=follow_symlinks)

    def fail_write(descriptor: int, payload: bytes) -> None:
        del payload
        os.close(descriptor)
        raise OSError(failure)

    with monkeypatch.context() as context:
        context.setattr(tempfile, "mkstemp", track_stage)
        context.setattr(Path, "stat", forged_stat)
        context.setattr(progress, "_write_payload_descriptor", fail_write)
        with pytest.raises((ERROR, OSError), match=failure) as captured:
            _ = _publish_for_temporary_admission_test(
                kind, sidecar, destination
            )
    assert forged
    assert len(staged_paths) == 1
    assert staged_paths[0].exists()
    assert not destination.exists()
    if kind == TEMP_IMMUTABLE:
        assert "native os.stat_result" in str(
            getattr(captured.value, "__notes__", None)
        )


@pytest.mark.parametrize("kind", [TEMP_MUTABLE, TEMP_IMMUTABLE])
@pytest.mark.parametrize("replacement", [TEMP_REGULAR, TEMP_SYMLINK])
def test_failed_temporary_descriptor_admission_preserves_foreign_path(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    *,
    kind: str,
    replacement: str,
) -> None:
    """Unadmitted staging paths must not unlink unrelated inode owners."""
    if replacement == TEMP_SYMLINK and os.name == progress.WINDOWS_PLATFORM:
        pytest.skip("temporary symlink substitution needs POSIX semantics")
    sidecar = _sidecar(tmp_path)
    destination = (
        Path(sidecar.progress_path)
        if kind == TEMP_MUTABLE
        else tmp_path / "checkpoint.bin"
    )
    foreign = tmp_path / "unrelated-original"
    _ = foreign.write_bytes(POSIX_PAYLOAD)
    staged_path: list[Path] = []
    staged_descriptors: list[int] = []
    failure = "injected initial staging fstat failure"

    with monkeypatch.context() as context:
        _inject_temporary_descriptor_admission_failure(
            context, staged_descriptors, failure
        )
        creator = _substituting_temporary_creator(
            tempfile.mkstemp,
            staged_path,
            foreign=foreign,
            replacement=replacement,
        )
        context.setattr(tempfile, "mkstemp", creator)
        with pytest.raises(ERROR, match=failure):
            _ = _publish_for_temporary_admission_test(
                kind, sidecar, destination
            )

    assert len(staged_path) == 1
    assert not destination.exists()
    assert staged_path[0].exists()
    if replacement == TEMP_REGULAR:
        assert staged_path[0].read_bytes() == POSIX_PAYLOAD
    else:
        assert staged_path[0].is_symlink()
        assert staged_path[0].resolve() == foreign
        assert foreign.read_bytes() == POSIX_PAYLOAD


def test_checkpoint_generation_rejects_linked_immutable_path(
    tmp_path: Path,
) -> None:
    """Reject a linked immutable generation even when its bytes match."""
    checkpoint = b"checkpoint-state-v1"
    sidecar = _checkpointed(
        _sidecar(tmp_path),
        checkpoint=checkpoint,
        partial=None,
    )
    checkpoint_path = Path(sidecar.checkpoint_path or "")
    foreign = tmp_path / "foreign-checkpoint"
    _ = foreign.write_bytes(checkpoint)
    try:
        checkpoint_path.symlink_to(foreign)
    except OSError as error:
        pytest.skip(f"file symlinks unavailable on this host: {error}")

    with pytest.raises(
        ERROR,
        match="immutable progress payload path is linked",
    ):
        _ = progress.write_checkpoint_generation(sidecar, checkpoint)
    assert checkpoint_path.is_symlink()
    assert foreign.read_bytes() == checkpoint
    assert not Path(sidecar.progress_path).exists()


def test_immutable_writer_rejects_linked_parent(tmp_path: Path) -> None:
    """Immutable publication rejects a redirected parent directory."""
    linked, target = _linked_directory(tmp_path, "linked-immutable-parent")
    destination = linked / "checkpoint.bin"
    writer = cast("ImmutableWriter", vars(progress)["_write_immutable"])

    with pytest.raises(
        ERROR, match="immutable progress payload path is linked"
    ):
        _ = writer(destination, b"checkpoint", platform=os.name)
    assert not (target / "checkpoint.bin").exists()


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="Directory-link substitution requires POSIX filesystem semantics",
)
@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="Parent directory rename requires POSIX semantics",
)
def test_checkpoint_generation_rechecks_parent_after_staged_bytes(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Immutable generation rejects a linked parent before publication."""
    work = tmp_path / "work"
    work.mkdir()
    moved = tmp_path / "original-work"
    checkpoint = b"immutable-checkpoint"
    sidecar = _checkpointed(_sidecar(work), checkpoint=checkpoint, partial=None)
    original_write = cast(
        "Callable[[int, bytes], None]",
        vars(progress)["_write_payload_descriptor"],
    )

    def swap_after_staging(descriptor: int, payload: bytes) -> None:
        original_write(descriptor, payload)
        _ = work.rename(moved)
        work.symlink_to(moved, target_is_directory=True)

    monkeypatch.setattr(
        progress, "_write_payload_descriptor", swap_after_staging
    )
    with pytest.raises(
        ERROR, match="immutable progress payload path is linked"
    ):
        _ = progress.write_checkpoint_generation(sidecar, checkpoint)

    assert not (moved / Path(sidecar.checkpoint_path or "").name).exists()
    assert not (moved / PROGRESS_NAME).exists()
    assert not tuple(moved.glob(".*.tmp"))


def test_checkpoint_generation_rechecks_parent_after_mkdir(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Mutable parent redirects cannot affect immutable publication."""
    work = tmp_path / "checkpoint-parent"
    work.mkdir()
    foreign = tmp_path / "redirect-target"
    foreign.mkdir()
    moved = tmp_path / "original-parent"
    payload = b"immutable-checkpoint"
    sidecar = _checkpointed(_sidecar(work), checkpoint=payload, partial=None)
    original_mkdir = Path.mkdir
    injections = 0

    def swap_after_mkdir(
        path: Path,
        mode: int = 0o777,
        *,
        parents: bool = False,
        exist_ok: bool = False,
    ) -> None:
        """Replace the original parent only after mkdir has returned."""
        nonlocal injections
        original_mkdir(path, mode=mode, parents=parents, exist_ok=exist_ok)
        if path == work:
            injections += 1
            _ = path.rename(moved)
            path.symlink_to(foreign, target_is_directory=True)

    monkeypatch.setattr(Path, "mkdir", swap_after_mkdir)
    with pytest.raises(
        ERROR, match="immutable progress payload path is linked"
    ):
        _ = progress.write_checkpoint_generation(sidecar, payload)

    assert injections == 1
    assert not (foreign / Path(sidecar.checkpoint_path or "").name).exists()
    assert not (foreign / PROGRESS_NAME).exists()
    assert not tuple(foreign.glob(".*.tmp"))


def test_checkpoint_read_rejects_link_replacing_published_generation(
    tmp_path: Path,
) -> None:
    """A post-publication link cannot satisfy an immutable payload hash."""
    checkpoint = b"checkpoint-state-v1"
    sidecar = _checkpointed(
        _sidecar(tmp_path),
        checkpoint=checkpoint,
        partial=None,
    )
    _ = progress.write_checkpoint_generation(sidecar, checkpoint)
    checkpoint_path = Path(sidecar.checkpoint_path or "")
    checkpoint_path.unlink()
    foreign = tmp_path / "foreign-checkpoint-after-publish"
    _ = foreign.write_bytes(checkpoint)
    try:
        checkpoint_path.symlink_to(foreign)
    except OSError as error:
        pytest.skip(f"file symlinks unavailable on this host: {error}")

    with pytest.raises(ERROR, match="checkpoint payload path is linked"):
        _ = progress.read_checkpoint_generation(sidecar)
    with pytest.raises(ERROR, match="checkpoint payload path is linked"):
        _ = progress.write_atomic(sidecar)
    assert checkpoint_path.is_symlink()
    assert foreign.read_bytes() == checkpoint


def test_partial_read_rejects_link_replacing_published_generation(
    tmp_path: Path,
) -> None:
    """A post-publication link cannot satisfy a partial payload hash."""
    checkpoint = b"checkpoint-state-v1"
    partial = b"partial-malbolge-v1"
    sidecar = _checkpointed(
        _sidecar(tmp_path),
        checkpoint=checkpoint,
        partial=partial,
    )
    destination = progress.write_checkpoint_generation(
        sidecar,
        checkpoint,
        partial,
    )
    partial_path = Path(sidecar.partial_path or "")
    partial_path.unlink()
    foreign = tmp_path / "foreign-partial-after-publish"
    _ = foreign.write_bytes(partial)
    try:
        partial_path.symlink_to(foreign)
    except OSError as error:
        pytest.skip(f"file symlinks unavailable on this host: {error}")

    original_pointer = destination.read_bytes()
    with pytest.raises(ERROR, match="partial payload path is linked"):
        _ = progress.read_checkpoint_generation(sidecar)
    with pytest.raises(ERROR, match="partial payload path is linked"):
        _ = progress.write_atomic(sidecar)
    assert destination.read_bytes() == original_pointer
    assert partial_path.is_symlink()
    assert foreign.read_bytes() == partial


def test_checkpoint_generation_rejects_overwrite_hash_and_missing_payload(
    tmp_path: Path,
) -> None:
    """Generation files are immutable and every read rechecks their hashes."""
    checkpoint = b"checkpoint-state-v1"
    sidecar = _checkpointed(
        _sidecar(tmp_path),
        checkpoint=checkpoint,
        partial=None,
    )
    checkpoint_path = Path(sidecar.checkpoint_path or "")
    _ = checkpoint_path.write_bytes(b"conflicting-state")
    with pytest.raises(
        ERROR,
        match="immutable progress payload already differs",
    ):
        _ = progress.write_checkpoint_generation(sidecar, checkpoint)
    assert not Path(sidecar.progress_path).exists()

    _ = checkpoint_path.write_bytes(checkpoint)
    _ = progress.write_checkpoint_generation(sidecar, checkpoint)
    checkpoint_path.unlink()
    with pytest.raises(ERROR, match="unavailable"):
        _ = progress.read_checkpoint_generation(sidecar)


def test_write_atomic_preserves_previous_state_after_rejected_transition(
    tmp_path: Path,
) -> None:
    """A rejected update never replaces the last valid sidecar."""
    original = _sidecar(tmp_path)
    destination = progress.write_atomic(original)
    stale = replace(
        original,
        active_elapsed_ns=original.active_elapsed_ns - 1,
        updated_at="2026-08-06T14:00:03Z",
        wall_elapsed_ns=original.wall_elapsed_ns - 1,
    )
    with pytest.raises(ERROR, match="active_elapsed_ns moved backward"):
        _ = progress.write_atomic(stale)
    assert progress.read(destination) == original


def test_terminal_status_controls_metadata(tmp_path: Path) -> None:
    """Terminal timestamps and diagnostics match exact lifecycle states."""
    running = _sidecar(tmp_path)
    with pytest.raises(ERROR, match="completed_at"):
        _ = progress.validate(replace(running, completed_at=COMPLETED))

    failed = _sidecar(tmp_path, status=progress.ProgressStatus.FAILED)
    assert progress.validate(failed) == failed
    with pytest.raises(ERROR, match="diagnostic presence"):
        _ = progress.validate(
            replace(failed, diagnostic_code=None, diagnostic_message=None)
        )

    checkpointed = _checkpointed(running, partial=None)
    completed = replace(
        checkpointed,
        completed_at="2026-08-06T14:00:03Z",
        status=progress.ProgressStatus.COMPLETED,
        updated_at="2026-08-06T14:00:03Z",
    )
    partial = b"forbidden-partial"
    with pytest.raises(ERROR, match="partial artifact"):
        _ = progress.validate(
            replace(
                completed,
                partial_bytes=len(partial),
                partial_path=str(
                    progress.partial_path(completed.output_path, 1)
                ),
                partial_sha256=_digest(partial),
            )
        )


def test_cancelled_job_persists_resume_and_rejects_restart(
    tmp_path: Path,
) -> None:
    """Orderly cancellation preserves its latest resumable generation."""
    checkpoint = b"cancelled-checkpoint"
    partial = b"cancelled-partial"
    running = _checkpointed(
        _sidecar(tmp_path),
        checkpoint=checkpoint,
        partial=partial,
    )
    destination = progress.write_checkpoint_generation(
        running,
        checkpoint,
        partial,
    )
    cancelled = replace(
        running,
        completed_at="2026-08-06T14:00:03Z",
        diagnostic_code="MALBOLGE-JOB-001",
        diagnostic_message="cancelled",
        status=progress.ProgressStatus.CANCELLED,
        updated_at="2026-08-06T14:00:03Z",
    )
    assert progress.write_atomic(cancelled) == destination
    assert progress.read(destination) == cancelled
    assert progress.read_checkpoint_generation(cancelled) == (
        checkpoint,
        partial,
    )

    reopened = replace(
        cancelled,
        completed_at=None,
        diagnostic_code=None,
        diagnostic_message=None,
        status=progress.ProgressStatus.RUNNING,
        updated_at="2026-08-06T14:00:04Z",
    )
    with pytest.raises(ERROR, match="cancelled->running"):
        _ = progress.write_atomic(reopened)
    assert progress.read(destination) == cancelled


def test_failed_job_persists_resume_and_rejects_restart(
    tmp_path: Path,
) -> None:
    """Handled failure preserves its latest resumable generation."""
    checkpoint = b"failed-checkpoint"
    partial = b"failed-partial"
    running = _checkpointed(
        _sidecar(tmp_path),
        checkpoint=checkpoint,
        partial=partial,
    )
    destination = progress.write_checkpoint_generation(
        running,
        checkpoint,
        partial,
    )
    failed = replace(
        running,
        completed_at="2026-08-06T14:00:03Z",
        diagnostic_code="MALBOLGE-JOB-002",
        diagnostic_message="verification failed",
        status=progress.ProgressStatus.FAILED,
        updated_at="2026-08-06T14:00:03Z",
    )
    assert progress.write_atomic(failed) == destination
    assert progress.read(destination) == failed
    assert progress.read_checkpoint_generation(failed) == (
        checkpoint,
        partial,
    )

    reopened = replace(
        failed,
        completed_at=None,
        diagnostic_code=None,
        diagnostic_message=None,
        status=progress.ProgressStatus.RUNNING,
        updated_at="2026-08-06T14:00:04Z",
    )
    with pytest.raises(ERROR, match="failed->running"):
        _ = progress.write_atomic(reopened)
    assert progress.read(destination) == failed


def test_completed_job_persists_terminal_pointer_and_rejects_restart(
    tmp_path: Path,
) -> None:
    """Completed publication remains terminal across durable reload."""
    checkpoint = b"completed-checkpoint"
    running = _checkpointed(
        _sidecar(tmp_path),
        checkpoint=checkpoint,
        partial=None,
    )
    destination = progress.write_checkpoint_generation(running, checkpoint)
    completed = replace(
        running,
        completed_at="2026-08-06T14:00:03Z",
        status=progress.ProgressStatus.COMPLETED,
        updated_at="2026-08-06T14:00:03Z",
    )
    assert progress.write_atomic(completed) == destination
    assert progress.read(destination) == completed
    assert progress.read_checkpoint_generation(completed) == (checkpoint, None)

    reopened = replace(
        completed,
        completed_at=None,
        status=progress.ProgressStatus.RUNNING,
        updated_at="2026-08-06T14:00:04Z",
    )
    with pytest.raises(ERROR, match="completed->running"):
        _ = progress.write_atomic(reopened)
    assert progress.read(destination) == completed


def test_transition_validation_is_monotonic_and_terminal(
    tmp_path: Path,
) -> None:
    """Progress cannot regress, change identity, or reopen terminal work."""
    running = _sidecar(tmp_path)
    backward = replace(
        running,
        active_elapsed_ns=599,
        updated_at="2026-08-06T14:00:03Z",
        wall_elapsed_ns=759,
    )
    with pytest.raises(ERROR, match="active_elapsed_ns moved backward"):
        _ = progress.validate_transition(running, backward)

    known_total = replace(running, units_total=100)
    forgotten_total = replace(
        known_total,
        updated_at="2026-08-06T14:00:03Z",
        units_total=None,
    )
    with pytest.raises(ERROR, match="known units_total changed"):
        _ = progress.validate_transition(known_total, forgotten_total)

    completed = _sidecar(tmp_path, status=progress.ProgressStatus.COMPLETED)
    reopened = replace(
        completed,
        completed_at=None,
        status=progress.ProgressStatus.RUNNING,
        updated_at="2026-08-06T14:00:03Z",
    )
    with pytest.raises(ERROR, match="invalid progress transition"):
        _ = progress.validate_transition(completed, reopened)


def test_generation_publication_preserves_last_committed_resume(
    tmp_path: Path,
) -> None:
    """Unpublished next-generation files cannot invalidate the old pointer."""
    checkpoint_one = b"checkpoint-generation-one"
    partial_one = b"partial-generation-one"
    first = _checkpointed(
        _sidecar(tmp_path),
        checkpoint=checkpoint_one,
        partial=partial_one,
    )
    destination = progress.write_checkpoint_generation(
        first,
        checkpoint_one,
        partial_one,
    )
    assert progress.read(destination) == first
    assert progress.read_checkpoint_generation(first) == (
        checkpoint_one,
        partial_one,
    )

    checkpoint_two = b"checkpoint-generation-two"
    partial_two = b"partial-generation-two"
    second = _checkpointed(
        first,
        sequence=2,
        checkpoint=checkpoint_two,
        partial=partial_two,
    )
    _ = Path(second.checkpoint_path or "").write_bytes(checkpoint_two)
    _ = Path(second.partial_path or "").write_bytes(partial_two)

    assert progress.read(destination) == first
    assert progress.read_checkpoint_generation(first) == (
        checkpoint_one,
        partial_one,
    )

    _ = progress.write_checkpoint_generation(
        second,
        checkpoint_two,
        partial_two,
    )
    assert progress.read(destination) == second
    assert Path(first.checkpoint_path or "").is_file()
    assert Path(first.partial_path or "").is_file()


def _subprocess_environment() -> dict[str, str]:
    module_file = progress.__file__
    assert module_file is not None
    composition_root = Path(module_file).resolve().parents[1]
    environment = dict(os.environ)
    existing = environment.get("PYTHONPATH")
    paths = [str(composition_root)]
    if existing:
        paths.append(existing)
    environment["PYTHONPATH"] = os.pathsep.join(paths)
    return environment


@dataclass(frozen=True, slots=True)
class StaleWriterFixture:
    """One committed predecessor plus stale/newer competing updates."""

    attempted: Path
    candidate: Path
    destination: Path
    newer: progress.ProgressSidecar


def _stale_writer_fixture(tmp_path: Path) -> StaleWriterFixture:
    original = _sidecar(tmp_path)
    destination = progress.write_atomic(original)
    stale = replace(
        original,
        active_elapsed_ns=original.active_elapsed_ns + 100,
        units_completed=original.units_completed + 1,
        updated_at="2026-08-06T14:00:02Z",
        wall_elapsed_ns=original.wall_elapsed_ns + 100,
    )
    newer = replace(
        original,
        active_elapsed_ns=original.active_elapsed_ns + 200,
        units_completed=original.units_completed + 2,
        updated_at="2026-08-06T14:00:03Z",
        wall_elapsed_ns=original.wall_elapsed_ns + 200,
    )
    candidate = tmp_path / "stale-candidate.json"
    _ = candidate.write_bytes(progress.encode(stale))
    return StaleWriterFixture(
        attempted=tmp_path / "stale-attempted",
        candidate=candidate,
        destination=destination,
        newer=newer,
    )


@dataclass(frozen=True, slots=True)
class WriterLockSignals:
    """Filesystem rendezvous points for two child lock contenders."""

    acquired: Path
    attempted: Path
    held: Path
    release: Path


def _wait_for_signal(path: Path, timeout_seconds: float = 10.0) -> None:
    deadline = time.monotonic() + timeout_seconds
    while not path.exists():
        if time.monotonic() >= deadline:
            message = f"timed out waiting for {path}"
            raise AssertionError(message)
        time.sleep(0.01)


def _writer_lock_signals(tmp_path: Path) -> WriterLockSignals:
    return WriterLockSignals(
        acquired=tmp_path / "contender-acquired",
        attempted=tmp_path / "contender-attempted",
        held=tmp_path / "holder-held",
        release=tmp_path / "release-holder",
    )


def _spawn_writer_lock(
    destination: Path,
    role: str,
    signals: WriterLockSignals,
    *,
    environment: dict[str, str],
) -> sp.Popen[bytes]:
    return sp.Popen(
        [
            sys.executable,
            "-c",
            WRITER_LOCK_SCRIPT,
            str(destination),
            role,
            str(signals.held),
            str(signals.attempted),
            str(signals.release),
            str(signals.acquired),
        ],
        env=environment,
        shell=False,
        stdout=sp.PIPE,
        stderr=sp.PIPE,
    )


def _terminate_child(process: sp.Popen[bytes]) -> None:
    if process.poll() is None:
        process.kill()
        _ = process.wait(timeout=10)


@pytest.mark.parametrize("long_basename", [False, True])
def test_writer_lock_serializes_cross_process_sidecar_updates(
    tmp_path: Path, long_basename: bool
) -> None:
    """A competing writer cannot enter while another process owns the lock."""
    if long_basename and os.name == progress.WINDOWS_PLATFORM:
        pytest.skip("POSIX filename budget")
    destination = (
        tmp_path / ("o" * 232 + ".malbolge.progress.json")
        if long_basename
        else tmp_path / PROGRESS_NAME
    )
    signals = _writer_lock_signals(tmp_path)
    environment = _subprocess_environment()
    holder = _spawn_writer_lock(
        destination,
        "holder",
        signals,
        environment=environment,
    )
    try:
        _wait_for_signal(signals.held)
        contender = _spawn_writer_lock(
            destination, "contender", signals, environment=environment
        )
        try:
            _wait_for_signal(signals.attempted)
            time.sleep(0.2)
            assert not signals.acquired.exists()
            _ = signals.release.write_text("release", encoding="utf-8")
            stdout, stderr = contender.communicate(timeout=10)
            assert contender.returncode == 0, (stdout, stderr)
            assert signals.acquired.read_text(encoding="utf-8") == LOCK_ACQUIRED
        finally:
            _terminate_child(contender)
    finally:
        _ = signals.release.write_text("release", encoding="utf-8")
        stdout, stderr = holder.communicate(timeout=10)
        assert holder.returncode == 0, (stdout, stderr)
    lock_path = cast(
        "Callable[[Path], Path]", vars(progress)["_writer_lock_path"]
    )
    assert lock_path(destination).is_file()


class CloseFailingStream:
    """Minimal lock stream whose close operation fails."""

    def __init__(self) -> None:
        """Initialize the deterministic close failure message."""
        self.message: str = "injected writer lock close failure"

    def close(self) -> None:
        """Raise the injected descriptor-close failure.

        Raises:
            OSError: Always, with the deterministic injected failure.

        """
        raise OSError(self.message)


@pytest.mark.parametrize("failure_type", [OSError, ValueError, RuntimeError])
def test_writer_lock_open_failure_is_typed_before_publication(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    failure_type: type[Exception],
) -> None:
    """Unexpected lock-stream setup errors cannot escape publication APIs."""
    candidate = _sidecar(tmp_path)
    failure_message = "injected writer lock stream open failure"

    def broken_lock_stream(path: Path) -> None:
        del path
        raise failure_type(failure_message)

    with monkeypatch.context() as context:
        context.setattr(
            progress, "_open_regular_writer_lock", broken_lock_stream
        )
        with pytest.raises(
            ERROR, match="writer lock cannot be opened"
        ) as captured:
            _ = progress.write_atomic(candidate)
    assert type(captured.value) is ERROR
    assert isinstance(captured.value.__cause__, failure_type)
    assert not Path(candidate.progress_path).exists()


@pytest.mark.parametrize("failure_type", [OSError, ValueError, RuntimeError])
def test_writer_lock_parent_creation_failure_is_typed(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    failure_type: type[Exception],
) -> None:
    """A parent directory setup error must block publication with a cause."""
    candidate = _sidecar(tmp_path)
    expected_parent = Path(candidate.progress_path).parent
    original_mkdir = Path.mkdir
    failure_message = "injected writer lock parent creation failure"

    def fail_parent(
        path: Path,
        mode: int = 0o777,
        *,
        parents: bool = False,
        exist_ok: bool = False,
    ) -> None:
        if path == expected_parent:
            raise failure_type(failure_message)
        original_mkdir(path, mode=mode, parents=parents, exist_ok=exist_ok)

    with monkeypatch.context() as context:
        context.setattr(Path, "mkdir", fail_parent)
        with pytest.raises(
            ERROR, match="writer lock cannot be opened"
        ) as captured:
            _ = progress.write_atomic(candidate)
    assert isinstance(captured.value.__cause__, failure_type)
    assert not Path(candidate.progress_path).exists()


@pytest.mark.parametrize("failure_type", [OSError, ValueError, RuntimeError])
@pytest.mark.parametrize("phase", ["release", "close"])
def test_writer_lock_teardown_helpers_preserve_typed_cause(
    failure_type: type[Exception],
    phase: str,
) -> None:
    """Raw lock teardown errors stay typed with exact source causes."""
    failure = f"injected writer lock {phase} failure"
    releaser = cast(
        "Callable[[Callable[[], None]], None]",
        vars(progress)["_release_writer_lock"],
    )
    closer = cast(
        "Callable[[object], None]",
        vars(progress)["_close_writer_lock_stream"],
    )

    def release() -> None:
        raise failure_type(failure)

    class BrokenStream:
        @staticmethod
        def close() -> None:
            raise failure_type(failure)

    release_label = "release"

    def teardown() -> None:
        if phase == release_label:
            releaser(release)
        else:
            closer(BrokenStream())

    expected = f"writer lock cannot be {phase}d"
    with pytest.raises(ERROR, match=expected) as captured:
        teardown()
    assert type(captured.value) is ERROR
    assert isinstance(captured.value.__cause__, failure_type)


@pytest.mark.parametrize("opening", [True, False], ids=["open", "acquire"])
def test_writer_lock_keeps_existing_typed_failure_identity(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    *,
    opening: bool,
) -> None:
    """A typed lock admission error keeps its identity and attached notes."""
    error = progress.ProgressSidecarError("injected typed lock admission")
    error.add_note("existing lock admission detail")
    candidate = _sidecar(tmp_path)
    destination = Path(candidate.progress_path)
    opener_name = "_open_regular_writer_lock"
    acquisition_name = "_acquire_writer_lock"

    def fail_open(path: Path) -> None:
        del path
        raise error

    def fail_acquire(stream: object) -> Callable[[], None]:
        del stream
        raise error

    with monkeypatch.context() as context:
        if opening:
            context.setattr(progress, opener_name, fail_open)
        else:
            context.setattr(progress, acquisition_name, fail_acquire)
        with pytest.raises(ERROR, match="typed lock admission") as captured:
            _ = progress.write_atomic(candidate)
    assert captured.value is error
    assert getattr(error, "__notes__", None) == [
        "existing lock admission detail"
    ]
    assert not destination.exists()


def test_writer_lock_wraps_descriptor_close_oserror(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Descriptor close remains inside the progress error boundary."""
    writer_lock = cast("WriterLock", vars(progress)["_writer_lock"])

    def fake_open(_path: Path) -> CloseFailingStream:
        del _path
        return CloseFailingStream()

    def release() -> None:
        return None

    def fake_acquire(_stream: object) -> Callable[[], None]:
        del _stream
        return release

    def admit_fake_lock(path: Path, stream: object) -> None:
        del path, stream

    monkeypatch.setattr(progress, "_open_writer_lock_stream", fake_open)
    monkeypatch.setattr(progress, "_acquire_writer_lock", fake_acquire)
    monkeypatch.setattr(
        progress, "_verify_acquired_writer_lock", admit_fake_lock
    )
    destination = tmp_path / PROGRESS_NAME
    with (
        pytest.raises(ERROR, match="writer lock cannot be closed"),
        writer_lock(destination),
    ):
        pass


@pytest.mark.parametrize(
    "failure_type",
    [OSError, ValueError, RuntimeError, TypeError, AttributeError],
)
def test_writer_lock_preserves_acquire_failure_before_close_failure(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    failure_type: type[Exception],
) -> None:
    """Lock-stream close cleanup cannot mask acquisition failure."""
    writer_lock = cast("WriterLock", vars(progress)["_writer_lock"])
    acquire_failure = "injected writer lock acquisition failure"
    close_failure = "injected writer lock close failure"
    original_close = cast(
        "Callable[[object], None]",
        vars(progress)["_close_writer_lock_stream"],
    )

    def fail_acquire(stream: object) -> Callable[[], None]:
        del stream
        raise failure_type(acquire_failure)

    def fail_close(stream: object) -> None:
        original_close(stream)
        raise progress.ProgressSidecarError(close_failure)

    with monkeypatch.context() as context:
        context.setattr(progress, "_acquire_writer_lock", fail_acquire)
        context.setattr(progress, "_close_writer_lock_stream", fail_close)
        with (
            pytest.raises(
                ERROR,
                match=f"writer lock cannot be acquired: {acquire_failure}",
            ) as captured,
            writer_lock(tmp_path / PROGRESS_NAME),
        ):
            pytest.fail("writer lock body executed after acquisition failure")

    expected_note = f"writer lock close also failed: {close_failure}"
    assert getattr(captured.value, "__notes__", None) == [expected_note]


def test_writer_lock_preserves_body_failure_before_teardown_failures(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Keep release and close cleanup secondary to a lock-body failure.

    Raises:
        ProgressSidecarError: Injected and captured inside the regression.

    """
    writer_lock = cast("WriterLock", vars(progress)["_writer_lock"])
    body_failure = "injected writer lock body failure"
    release_failure = "injected writer lock release failure"
    close_failure = "injected writer lock close failure"
    original_close = cast(
        "Callable[[object], None]",
        vars(progress)["_close_writer_lock_stream"],
    )

    def fail_release(release: Callable[[], None]) -> None:
        release()
        raise progress.ProgressSidecarError(release_failure)

    def fail_close(stream: object) -> None:
        original_close(stream)
        raise progress.ProgressSidecarError(close_failure)

    with monkeypatch.context() as context:
        context.setattr(progress, "_release_writer_lock", fail_release)
        context.setattr(progress, "_close_writer_lock_stream", fail_close)
        with (
            pytest.raises(ERROR, match=body_failure) as captured,
            writer_lock(tmp_path / PROGRESS_NAME),
        ):
            raise progress.ProgressSidecarError(body_failure)

    assert getattr(captured.value, "__notes__", None) == [
        f"writer lock release also failed: {release_failure}",
        f"writer lock close also failed: {close_failure}",
    ]


@pytest.mark.parametrize(
    "cleanup_type",
    [ValueError, RuntimeError],
    ids=["value-error", "runtime-error"],
)
def test_writer_lock_keeps_body_primary_over_non_os_teardown(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    cleanup_type: type[Exception],
) -> None:
    """Unexpected teardown errors remain secondary to a body failure.

    Raises:
        ProgressSidecarError: Injected and captured in this regression.

    """
    writer_lock = cast("WriterLock", vars(progress)["_writer_lock"])
    primary_failure = "injected primary lock body failure"
    release_failure = "injected non-OS lock release failure"
    close_failure = "injected non-OS lock close failure"
    original_close = cast(
        "Callable[[object], None]", vars(progress)["_close_writer_lock_stream"]
    )

    def fail_release(release: Callable[[], None]) -> None:
        release()
        raise cleanup_type(release_failure)

    def fail_close(stream: object) -> None:
        original_close(stream)
        raise cleanup_type(close_failure)

    with monkeypatch.context() as context:
        context.setattr(progress, "_release_writer_lock", fail_release)
        context.setattr(progress, "_close_writer_lock_stream", fail_close)
        with (
            pytest.raises(ERROR, match=primary_failure) as captured,
            writer_lock(tmp_path / PROGRESS_NAME),
        ):
            raise progress.ProgressSidecarError(primary_failure)
    assert getattr(captured.value, "__notes__", None) == [
        f"writer lock release also failed: {release_failure}",
        f"writer lock close also failed: {close_failure}",
    ]


@pytest.mark.parametrize(
    "cleanup_type",
    [ValueError, RuntimeError],
    ids=["value-error", "runtime-error"],
)
def test_write_atomic_committed_non_os_lock_close_is_typed(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    cleanup_type: type[Exception],
) -> None:
    """Unexpected cleanup cannot erase evidence of a committed pointer."""
    candidate = _sidecar(tmp_path)
    destination = Path(candidate.progress_path)
    close_failure = "injected non-OS post-commit lock close failure"
    original_close = cast(
        "Callable[[object], None]", vars(progress)["_close_writer_lock_stream"]
    )

    def fail_close(stream: object) -> None:
        original_close(stream)
        raise cleanup_type(close_failure)

    with monkeypatch.context() as context:
        context.setattr(progress, "_close_writer_lock_stream", fail_close)
        with pytest.raises(
            progress.ProgressSidecarCommittedError,
            match="committed durably but writer lock cleanup failed",
        ) as captured:
            _ = progress.write_atomic(candidate)
    assert captured.value.published_path == destination
    assert isinstance(captured.value.__cause__, cleanup_type)
    assert progress.read(destination) == candidate


@pytest.mark.parametrize(
    "cleanup_type",
    [ValueError, RuntimeError],
    ids=["value-error", "runtime-error"],
)
def test_write_atomic_committed_non_os_lock_release_is_typed(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    cleanup_type: type[Exception],
) -> None:
    """Unexpected post-publication release retains committed-path proof."""
    candidate = _sidecar(tmp_path)
    destination = Path(candidate.progress_path)
    failure = "injected non-OS post-commit lock release failure"
    original_acquire = cast(
        "Callable[[object], Callable[[], None]]",
        vars(progress)["_acquire_writer_lock"],
    )

    def acquire_with_failing_release(stream: object) -> Callable[[], None]:
        release = original_acquire(stream)

        def release_then_fail() -> None:
            release()
            raise cleanup_type(failure)

        return release_then_fail

    with monkeypatch.context() as context:
        context.setattr(
            progress, "_acquire_writer_lock", acquire_with_failing_release
        )
        with pytest.raises(
            progress.ProgressSidecarCommittedError,
            match="committed durably but writer lock cleanup failed",
        ) as captured:
            _ = progress.write_atomic(candidate)
    assert captured.value.published_path == destination
    assert isinstance(captured.value.__cause__, cleanup_type)
    assert progress.read(destination) == candidate


def test_write_atomic_reports_committed_lock_release_failure(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A lock-release failure cannot hide a durably committed pointer."""
    candidate = _sidecar(tmp_path)
    destination = Path(candidate.progress_path)
    original_acquire = cast(
        "Callable[[object], Callable[[], None]]",
        vars(progress)["_acquire_writer_lock"],
    )

    def acquire_with_failing_release(stream: object) -> Callable[[], None]:
        release = original_acquire(stream)

        def release_then_fail() -> None:
            release()
            message = "injected post-commit writer lock release failure"
            raise OSError(message)

        return release_then_fail

    with monkeypatch.context() as context:
        context.setattr(
            progress,
            "_acquire_writer_lock",
            acquire_with_failing_release,
        )
        with pytest.raises(
            progress.ProgressSidecarCommittedError,
            match="committed durably but writer lock cleanup failed",
        ) as captured:
            _ = progress.write_atomic(candidate)

    assert captured.value.published_path == destination
    assert progress.read(destination) == candidate


def test_write_atomic_preserves_release_before_close_failure(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Post-commit lock close cleanup cannot mask release failure."""
    candidate = _sidecar(tmp_path)
    destination = Path(candidate.progress_path)
    release_failure = "injected writer lock release failure"
    close_failure = "injected writer lock close failure"
    original_close = cast(
        "Callable[[object], None]",
        vars(progress)["_close_writer_lock_stream"],
    )

    def fail_release(release: Callable[[], None]) -> None:
        release()
        raise progress.ProgressSidecarError(release_failure)

    def fail_close(stream: object) -> None:
        original_close(stream)
        raise progress.ProgressSidecarError(close_failure)

    with monkeypatch.context() as context:
        context.setattr(progress, "_release_writer_lock", fail_release)
        context.setattr(progress, "_close_writer_lock_stream", fail_close)
        with pytest.raises(
            progress.ProgressSidecarCommittedError,
            match=(
                "committed durably but writer lock cleanup failed: "
                f"{release_failure}"
            ),
        ) as captured:
            _ = progress.write_atomic(candidate)

    assert captured.value.published_path == destination
    primary_error = captured.value.__cause__
    assert isinstance(primary_error, progress.ProgressSidecarError)
    assert str(primary_error) == release_failure
    expected_note = f"writer lock close also failed: {close_failure}"
    assert getattr(primary_error, "__notes__", None) == [expected_note]
    assert progress.read(destination) == candidate


def test_write_atomic_reports_committed_lock_close_failure(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A lock-close failure cannot hide a durably committed pointer."""
    candidate = _sidecar(tmp_path)
    destination = Path(candidate.progress_path)
    original_close = cast(
        "Callable[[object], None]",
        vars(progress)["_close_writer_lock_stream"],
    )

    def close_then_fail(stream: object) -> None:
        original_close(stream)
        message = "progress writer lock cannot be closed: injected failure"
        raise progress.ProgressSidecarError(message)

    with monkeypatch.context() as context:
        context.setattr(progress, "_close_writer_lock_stream", close_then_fail)
        with pytest.raises(
            progress.ProgressSidecarCommittedError,
            match="committed durably but writer lock cleanup failed",
        ) as captured:
            _ = progress.write_atomic(candidate)

    assert captured.value.published_path == destination
    assert progress.read(destination) == candidate


@pytest.mark.parametrize("failure_type", [OSError, ValueError, RuntimeError])
def test_write_atomic_wraps_mutable_publication_oserror(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    failure_type: type[Exception],
) -> None:
    """Mutable filesystem failures remain inside the sidecar error boundary."""
    candidate = _sidecar(tmp_path)

    def fail_publication(
        destination: Path, payload: bytes, *, held_lock: object = None
    ) -> Path:
        del destination, payload, held_lock
        message = "injected mutable publication failure"
        raise failure_type(message)

    monkeypatch.setattr(progress, "_write_atomic_bytes", fail_publication)
    with pytest.raises(ERROR, match="progress sidecar publication failed"):
        _ = progress.write_atomic(candidate)


def _publish_pointer_checkpoint_generation(
    sidecar: progress.ProgressSidecar,
) -> Path:
    return progress.write_checkpoint_generation(sidecar, b"valid checkpoint")


def _publish_with_temporary_stream_fault(
    directory: Path, *, generation: bool
) -> Path:
    """Exercise the real mutable or immutable temporary-file writer.

    Returns:
        Published progress path when the injected fault does not occur.

    """
    sidecar = _sidecar(directory)
    if generation:
        checkpoint = b"checkpoint-payload"
        candidate = _checkpointed(sidecar, checkpoint=checkpoint, partial=None)
        return progress.write_checkpoint_generation(candidate, checkpoint)
    return progress.write_atomic(sidecar)


@pytest.mark.parametrize("failure_type", [TypeError, AttributeError])
@pytest.mark.parametrize("generation", [False, True])
def test_malformed_temporary_writer_failure_is_typed_prepublication(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    *,
    failure_type: type[Exception],
    generation: bool,
) -> None:
    """A malformed payload stream cannot leak raw errors or publish bytes."""
    failure = "injected temporary writer protocol failure"
    opened: list[int] = []

    class BrokenWriteStream(ShortPayloadStream):
        @override
        def write(self, payload: bytes) -> int:
            del payload
            raise failure_type(failure)

    def broken_fdopen(descriptor: int, mode: str) -> BrokenWriteStream:
        binary_mode = "wb"
        assert mode == binary_mode
        opened.append(descriptor)
        return BrokenWriteStream(descriptor)

    with monkeypatch.context() as context:
        context.setattr(os, "fdopen", broken_fdopen)
        with pytest.raises(ERROR, match="publication failed") as captured:
            _ = _publish_with_temporary_stream_fault(
                tmp_path, generation=generation
            )

    assert isinstance(captured.value.__context__, failure_type)
    assert str(captured.value.__context__) == failure
    assert len(opened) == 1
    with pytest.raises(OSError, match="Bad file descriptor"):
        _ = os.fstat(opened[0])
    assert not progress.progress_path(tmp_path / "program.malbolge").exists()
    assert not tuple(tmp_path.glob("*.checkpoint.*"))
    assert not tuple(tmp_path.glob(".*.tmp"))


@pytest.mark.parametrize(
    "publish",
    [
        pytest.param(progress.write_atomic, id="pointer"),
        pytest.param(_publish_pointer_checkpoint_generation, id="generation"),
    ],
)
@pytest.mark.parametrize(
    "failure_type",
    [PermissionError, ValueError, RuntimeError, TypeError, AttributeError],
)
def test_pointer_preflight_oserror_uses_stable_sidecar_failure(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    publish: Callable[[progress.ProgressSidecar], Path],
    failure_type: type[Exception],
) -> None:
    """Metadata errors fail before a mutable pointer or generation write."""
    candidate = _checkpointed(
        _sidecar(tmp_path), checkpoint=b"valid checkpoint", partial=None
    )
    destination = Path(candidate.progress_path)
    original_stat = Path.stat
    denied_message = "injected pointer metadata failure"

    def fail_pointer_probe(
        path: Path, *, follow_symlinks: bool = True
    ) -> os.stat_result:
        if path == destination:
            raise failure_type(denied_message)
        return original_stat(path, follow_symlinks=follow_symlinks)

    monkeypatch.setattr(Path, "stat", fail_pointer_probe)
    with pytest.raises(ERROR, match="pointer preflight"):
        _ = publish(candidate)
    assert not destination.exists()
    assert candidate.checkpoint_path is not None
    assert not Path(candidate.checkpoint_path).exists()


@pytest.mark.parametrize(
    "publish",
    [
        pytest.param(progress.write_atomic, id="pointer"),
        pytest.param(_publish_pointer_checkpoint_generation, id="generation"),
    ],
)
def test_pointer_preflight_denial_preserves_committed_predecessor(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    publish: Callable[[progress.ProgressSidecar], Path],
) -> None:
    """A denied metadata probe cannot replace a committed predecessor."""
    original = _sidecar(tmp_path)
    destination = progress.write_atomic(original)
    candidate = _checkpointed(
        original, checkpoint=b"valid checkpoint", partial=None
    )
    previous_stat = Path.stat
    denied_message = "injected pointer access denied"

    def reject_pointer_stat(
        path: Path, *, follow_symlinks: bool = True
    ) -> os.stat_result:
        if path == destination:
            raise PermissionError(denied_message)
        return previous_stat(path, follow_symlinks=follow_symlinks)

    with monkeypatch.context() as context:
        context.setattr(Path, "stat", reject_pointer_stat)
        with pytest.raises(ERROR, match="pointer preflight"):
            _ = publish(candidate)
    assert progress.read(destination) == original
    assert candidate.checkpoint_path is not None
    assert not Path(candidate.checkpoint_path).exists()


@pytest.mark.parametrize(
    "publish_generation", [False, True], ids=["pointer", "generation"]
)
def test_progress_pointer_preflight_rejects_foreign_missing_exception(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    *,
    publish_generation: bool,
) -> None:
    """A foreign missing-file subclass cannot authorize a stale overwrite."""

    class ForeignMissingError(FileNotFoundError):
        @override
        def __str__(self) -> str:
            raise AssertionError("foreign missing-file formatter executed")

    original = _sidecar(tmp_path)
    destination = progress.write_atomic(original)
    checkpoint = b"new-checkpoint-state"
    candidate = replace(original, operation_id="different-operation")
    if publish_generation:
        candidate = _checkpointed(
            candidate, checkpoint=checkpoint, partial=None
        )
    original_stat = Path.stat
    hits: list[Path] = []

    def forge_missing_pointer(
        path: Path, *, follow_symlinks: bool = True
    ) -> os.stat_result:
        if path == destination:
            hits.append(path)
            raise ForeignMissingError("malicious missing-file result")
        return original_stat(path, follow_symlinks=follow_symlinks)

    with monkeypatch.context() as context:
        context.setattr(Path, "stat", forge_missing_pointer)
        if publish_generation:
            with pytest.raises(ERROR, match="pointer preflight"):
                _ = progress.write_checkpoint_generation(candidate, checkpoint)
        else:
            with pytest.raises(ERROR, match="pointer preflight"):
                _ = progress.write_atomic(candidate)

    assert hits
    assert progress.read(destination) == original
    if publish_generation:
        assert not Path(candidate.checkpoint_path or "").exists()
    assert not tuple(tmp_path.glob(".*.tmp"))


def test_write_atomic_rejects_short_stream_write(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A truncated mutable sidecar must not replace the progress pointer."""
    candidate = _sidecar(tmp_path)
    destination = progress.write_atomic(candidate)
    next_candidate = replace(
        candidate,
        active_elapsed_ns=601,
        updated_at="2026-08-06T14:00:03Z",
        units_completed=15,
        wall_elapsed_ns=761,
    )

    def short_fdopen(descriptor: int, mode: str) -> ShortPayloadStream:
        binary_mode = "wb"
        assert mode == binary_mode
        return ShortPayloadStream(descriptor)

    with monkeypatch.context() as context:
        context.setattr(os, "fdopen", short_fdopen)
        with pytest.raises(ERROR, match="short payload write"):
            _ = progress.write_atomic(next_candidate)

    assert progress.read(destination) == candidate
    assert not tuple(destination.parent.glob(f".{destination.name}.*.tmp"))


def test_write_atomic_preserves_write_before_close_failure(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Mutable temp-stream close cannot mask its primary write failure."""
    candidate = _sidecar(tmp_path)
    write_failure = "injected payload write failure"
    close_failure = "injected payload close failure"

    def failing_fdopen(descriptor: int, mode: str) -> FailingPayloadStream:
        del descriptor, mode
        return FailingPayloadStream(write_failure, close_failure)

    with monkeypatch.context() as context:
        context.setattr(os, "fdopen", failing_fdopen)
        with pytest.raises(
            ERROR,
            match=f"progress sidecar publication failed: {write_failure}",
        ) as captured:
            _ = progress.write_atomic(candidate)

    primary_error = captured.value.__context__
    assert isinstance(primary_error, OSError)
    assert str(primary_error) == write_failure
    expected_note = f"payload descriptor close also failed: {close_failure}"
    assert getattr(primary_error, "__notes__", None) == [expected_note]
    assert not Path(candidate.progress_path).exists()


@pytest.mark.parametrize(
    "cleanup_type",
    [OSError, ValueError, RuntimeError, TypeError, AttributeError],
)
def test_write_atomic_preserves_primary_before_cleanup_failure(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    cleanup_type: type[Exception],
) -> None:
    """Mutable temp cleanup cannot mask a prepublication replace failure."""
    original = _sidecar(tmp_path)
    destination = progress.write_atomic(original)
    candidate = replace(
        original,
        active_elapsed_ns=original.active_elapsed_ns + 100,
        units_completed=original.units_completed + 1,
        updated_at="2026-08-06T14:00:02Z",
        wall_elapsed_ns=original.wall_elapsed_ns + 100,
    )
    original_unlink = Path.unlink
    replace_failure = "injected mutable replace failure"
    cleanup_failure = "injected mutable temporary cleanup failure"

    def fail_replace(
        path: Path,
        destination: Path,
        identity: tuple[int, int],
        *,
        payload_size: int,
    ) -> None:
        del path, destination, identity, payload_size
        raise OSError(replace_failure)

    def fail_temporary_unlink(
        path: Path,
        *,
        missing_ok: bool = False,
    ) -> None:
        if path.name.endswith(".tmp"):
            raise cleanup_type(cleanup_failure)
        original_unlink(path, missing_ok=missing_ok)

    with monkeypatch.context() as context:
        context.setattr(progress, "_replace_mutable_pointer", fail_replace)
        context.setattr(Path, "unlink", fail_temporary_unlink)
        with pytest.raises(
            ERROR,
            match=(
                "progress sidecar publication failed: "
                "injected mutable replace failure"
            ),
        ) as captured:
            _ = progress.write_atomic(candidate)

    primary_error = captured.value.__context__
    assert isinstance(primary_error, OSError)
    assert str(primary_error) == replace_failure
    expected_note = f"mutable temporary cleanup also failed: {cleanup_failure}"
    assert getattr(primary_error, "__notes__", None) == [expected_note]
    assert progress.read(destination) == original


def test_write_atomic_file_sync_failure_preserves_pointer(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Temporary pointer file sync failure cannot replace committed state."""
    original = _sidecar(tmp_path)
    destination = progress.write_atomic(original)
    candidate = replace(
        original,
        active_elapsed_ns=original.active_elapsed_ns + 1,
        updated_at="2026-08-06T14:00:03Z",
        units_completed=original.units_completed + 1,
        wall_elapsed_ns=original.wall_elapsed_ns + 1,
    )
    failure_message = "injected temporary file sync failure"

    def fail_file_sync(descriptor: int) -> None:
        del descriptor
        raise OSError(failure_message)

    with monkeypatch.context() as context:
        context.setattr(os, "fsync", fail_file_sync)
        with pytest.raises(
            ERROR,
            match=f"progress sidecar publication failed: {failure_message}",
        ) as captured:
            _ = progress.write_atomic(candidate)

    committed_error = progress.ProgressSidecarCommittedError
    assert not isinstance(captured.value, committed_error)
    assert progress.read(destination) == original
    assert not tuple(destination.parent.glob(f".{destination.name}.*.tmp"))


def test_write_atomic_reports_committed_durability_failure(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Report that atomic replacement committed before pointer sync failed."""
    original = _sidecar(tmp_path)
    destination = progress.write_atomic(original)
    candidate = replace(
        original,
        active_elapsed_ns=original.active_elapsed_ns + 100,
        units_completed=original.units_completed + 1,
        updated_at="2026-08-06T14:00:02Z",
        wall_elapsed_ns=original.wall_elapsed_ns + 100,
    )

    def fail_parent_flush(
        _path: Path,
        *,
        platform: str = os.name,
    ) -> None:
        del _path, platform
        message = "injected sidecar directory sync failure"
        raise OSError(message)

    with monkeypatch.context() as context:
        context.setattr(progress, "_flush_parent", fail_parent_flush)
        with pytest.raises(
            progress.ProgressSidecarDurabilityError,
            match=(
                "progress sidecar committed but durability confirmation failed"
            ),
        ) as captured:
            _ = progress.write_atomic(candidate)

    assert captured.value.published_path == destination
    assert progress.read(destination) == candidate


def test_write_atomic_revalidates_stale_candidate_after_lock(
    tmp_path: Path,
) -> None:
    """A waiting stale writer cannot replace a newer committed sidecar."""
    fixture = _stale_writer_fixture(tmp_path)
    writer_lock = cast("WriterLock", vars(progress)["_writer_lock"])
    write_bytes = cast(
        "AtomicByteWriter",
        vars(progress)["_write_atomic_bytes"],
    )
    with writer_lock(fixture.destination):
        # jig-ignore-next-line: Ruff suppression is indivisible
        child = sp.Popen(
            [
                sys.executable,
                "-c",
                STALE_WRITER_SCRIPT,
                str(fixture.candidate),
                str(fixture.attempted),
            ],
            env=_subprocess_environment(),
            shell=False,
            stdout=sp.PIPE,
            stderr=sp.PIPE,
        )
        try:
            _wait_for_signal(fixture.attempted)
            time.sleep(0.2)
            assert child.poll() is None
            _ = write_bytes(fixture.destination, progress.encode(fixture.newer))
        except BaseException:
            _terminate_child(child)
            raise
    stdout, stderr = child.communicate(timeout=10)
    assert child.returncode == STALE_WRITER_EXIT, (stdout, stderr)
    assert MOVED_BACKWARD in stderr
    assert progress.read(fixture.destination) == fixture.newer


def test_writer_lock_is_released_after_process_death(tmp_path: Path) -> None:
    """The operating system releases a writer lock when its process dies."""
    destination = tmp_path / PROGRESS_NAME
    signals = _writer_lock_signals(tmp_path)
    environment = _subprocess_environment()
    crasher = _spawn_writer_lock(
        destination, "crasher", signals, environment=environment
    )
    _wait_for_signal(signals.held)
    stdout, stderr = crasher.communicate(timeout=10)
    assert crasher.returncode == LOCK_CRASH_EXIT, (stdout, stderr)
    contender = _spawn_writer_lock(
        destination, "contender", signals, environment=environment
    )
    try:
        _wait_for_signal(signals.attempted)
        stdout, stderr = contender.communicate(timeout=10)
        assert contender.returncode == 0, (stdout, stderr)
        assert signals.acquired.read_text(encoding="utf-8") == LOCK_ACQUIRED
    finally:
        _terminate_child(contender)


def _portable_checkpointed(
    sidecar: progress.ProgressSidecar,
    sequence: int,
    state: PortableCrashState,
    *,
    partial: bytes | None,
) -> tuple[progress.ProgressSidecar, bytes]:
    provisional = _checkpointed(
        sidecar,
        sequence=sequence,
        checkpoint=b"portable-checkpoint-placeholder",
        partial=partial,
    )
    codec, payload = state
    checkpoint = progress.encode_portable_checkpoint(
        _resume_identity(),
        _checkpoint_position(provisional),
        codec,
        payload=payload,
    )
    return _with_checkpoint_bytes(provisional, checkpoint), checkpoint


def _write_crash_inputs(
    tmp_path: Path,
    payloads: tuple[bytes, bytes, bytes],
) -> tuple[Path, Path, Path]:
    sidecar_input = tmp_path / "pending-portable-sidecar.json"
    checkpoint_input = tmp_path / "pending-portable-checkpoint.bin"
    partial_input = tmp_path / "pending-portable-partial.bin"
    sidecar_payload, checkpoint_payload, partial_payload = payloads
    _ = sidecar_input.write_bytes(sidecar_payload)
    _ = checkpoint_input.write_bytes(checkpoint_payload)
    _ = partial_input.write_bytes(partial_payload)
    return sidecar_input, checkpoint_input, partial_input


def _portable_crash_fixture(
    tmp_path: Path,
    states: tuple[PortableCrashState, PortableCrashState] | None = None,
) -> CrashFixture:
    first_state, second_state = states or (
        (PORTABLE_CRASH_CODEC, PORTABLE_STATE_BEFORE_CRASH),
        (PORTABLE_CRASH_CODEC, PORTABLE_STATE_AFTER_CRASH),
    )
    first, checkpoint_one = _portable_checkpointed(
        _sidecar(tmp_path),
        1,
        first_state,
        partial=PARTIAL_BEFORE_CRASH,
    )
    destination = progress.write_checkpoint_generation(
        first,
        checkpoint_one,
        PARTIAL_BEFORE_CRASH,
    )
    second, checkpoint_two = _portable_checkpointed(
        first,
        2,
        second_state,
        partial=PARTIAL_AFTER_CRASH,
    )
    inputs = _write_crash_inputs(
        tmp_path,
        (progress.encode(second), checkpoint_two, PARTIAL_AFTER_CRASH),
    )
    return CrashFixture(
        checkpoint_input=inputs[1],
        checkpoint_one=checkpoint_one,
        checkpoint_two=checkpoint_two,
        destination=destination,
        first=first,
        partial_input=inputs[2],
        partial_one=PARTIAL_BEFORE_CRASH,
        partial_two=PARTIAL_AFTER_CRASH,
        second=second,
        sidecar_input=inputs[0],
    )


def _crash_fixture(tmp_path: Path) -> CrashFixture:
    first = _checkpointed(
        _sidecar(tmp_path),
        checkpoint=CHECKPOINT_BEFORE_CRASH,
        partial=PARTIAL_BEFORE_CRASH,
    )
    destination = progress.write_checkpoint_generation(
        first,
        CHECKPOINT_BEFORE_CRASH,
        PARTIAL_BEFORE_CRASH,
    )
    second = _checkpointed(
        first,
        sequence=2,
        checkpoint=CHECKPOINT_AFTER_CRASH,
        partial=PARTIAL_AFTER_CRASH,
    )
    sidecar_input = tmp_path / "pending-sidecar.json"
    checkpoint_input = tmp_path / "pending-checkpoint.bin"
    partial_input = tmp_path / "pending-partial.bin"
    _ = sidecar_input.write_bytes(progress.encode(second))
    _ = checkpoint_input.write_bytes(CHECKPOINT_AFTER_CRASH)
    _ = partial_input.write_bytes(PARTIAL_AFTER_CRASH)
    return CrashFixture(
        checkpoint_input=checkpoint_input,
        checkpoint_one=CHECKPOINT_BEFORE_CRASH,
        checkpoint_two=CHECKPOINT_AFTER_CRASH,
        destination=destination,
        first=first,
        partial_input=partial_input,
        partial_one=PARTIAL_BEFORE_CRASH,
        partial_two=PARTIAL_AFTER_CRASH,
        second=second,
        sidecar_input=sidecar_input,
    )


def _typed_ir_golden_state(name: str) -> bytes:
    text = (TYPED_IR_GOLDEN_DIRECTORY / name).read_text(encoding="utf-8")
    canonical = text.strip()
    if not canonical.startswith(TYPED_IR_GOLDEN_PREFIX):
        message = f"typed-IR golden fixture has wrong prefix: {name}"
        raise AssertionError(message)
    hex_text = "".join(canonical.removeprefix(TYPED_IR_GOLDEN_PREFIX).split())
    return bytes.fromhex(hex_text)


@pytest.mark.parametrize("boundary", CRASH_BOUNDARIES)
def test_portable_checkpoint_recovers_across_process_crash_boundaries(
    tmp_path: Path,
    boundary: str,
) -> None:
    """Every injected crash recovers the last sidecar-bound portable state."""
    fixture = _portable_crash_fixture(tmp_path)
    completed = sp.run(
        [
            sys.executable,
            "-c",
            CRASH_SCRIPT,
            str(fixture.sidecar_input),
            str(fixture.checkpoint_input),
            str(fixture.partial_input),
            str(CRASH_EXIT),
            boundary,
        ],
        check=False,
        capture_output=True,
        env=_subprocess_environment(),
        shell=False,
        timeout=30,
    )
    assert completed.returncode == CRASH_EXIT, completed.stderr.decode(
        errors="replace"
    )
    committed = progress.read(fixture.destination)
    state, partial = progress.read_portable_checkpoint_generation(
        committed,
        PORTABLE_CRASH_CODEC,
    )
    committed_second = boundary in {
        AFTER_SIDECAR_REPLACE,
        AFTER_SIDECAR_SYNC,
    }
    expected_state = (
        PORTABLE_STATE_AFTER_CRASH
        if committed_second
        else PORTABLE_STATE_BEFORE_CRASH
    )
    expected_partial = (
        PARTIAL_AFTER_CRASH if committed_second else PARTIAL_BEFORE_CRASH
    )
    assert state == expected_state
    assert partial == expected_partial


@pytest.mark.parametrize("boundary", CRASH_BOUNDARIES)
def test_running_checkpoint_recovers_across_process_crash_boundaries(
    tmp_path: Path,
    boundary: str,
) -> None:
    """A running job recovers only the generation with a committed pointer."""
    fixture = _portable_crash_fixture(tmp_path)
    first = replace(fixture.first, status=progress.ProgressStatus.RUNNING)
    second = replace(fixture.second, status=progress.ProgressStatus.RUNNING)
    assert progress.write_atomic(first) == fixture.destination
    _ = fixture.sidecar_input.write_bytes(progress.encode(second))
    completed = sp.run(
        [
            sys.executable,
            "-c",
            CRASH_SCRIPT,
            str(fixture.sidecar_input),
            str(fixture.checkpoint_input),
            str(fixture.partial_input),
            str(CRASH_EXIT),
            boundary,
        ],
        check=False,
        capture_output=True,
        env=_subprocess_environment(),
        shell=False,
        timeout=30,
    )
    assert completed.returncode == CRASH_EXIT, completed.stderr.decode(
        errors="replace"
    )
    committed_second = boundary in {
        AFTER_SIDECAR_REPLACE,
        AFTER_SIDECAR_SYNC,
    }
    committed = progress.read(fixture.destination)
    assert committed == (second if committed_second else first)
    state, partial = progress.read_portable_checkpoint_generation(
        committed,
        PORTABLE_CRASH_CODEC,
    )
    assert state == (
        PORTABLE_STATE_AFTER_CRASH
        if committed_second
        else PORTABLE_STATE_BEFORE_CRASH
    )
    assert partial == (
        PARTIAL_AFTER_CRASH if committed_second else PARTIAL_BEFORE_CRASH
    )


@pytest.mark.parametrize("boundary", CRASH_BOUNDARIES)
def test_typed_ir_checkpoint_recovers_across_process_crash_boundaries(
    tmp_path: Path,
    boundary: str,
) -> None:
    """Canonical typed-IR state survives every publication crash boundary."""
    first_state = _typed_ir_golden_state("select.hex")
    second_state = _typed_ir_golden_state("extended-semantics.hex")
    fixture = _portable_crash_fixture(
        tmp_path,
        (
            (TYPED_IR_CRASH_CODEC, first_state),
            (TYPED_IR_CRASH_CODEC, second_state),
        ),
    )
    completed = sp.run(
        [
            sys.executable,
            "-c",
            CRASH_SCRIPT,
            str(fixture.sidecar_input),
            str(fixture.checkpoint_input),
            str(fixture.partial_input),
            str(CRASH_EXIT),
            boundary,
        ],
        check=False,
        capture_output=True,
        env=_subprocess_environment(),
        shell=False,
        timeout=30,
    )
    assert completed.returncode == CRASH_EXIT, completed.stderr.decode(
        errors="replace"
    )
    committed = progress.read(fixture.destination)
    state, partial = progress.read_portable_checkpoint_generation(
        committed,
        TYPED_IR_CRASH_CODEC,
    )
    committed_second = boundary in {
        AFTER_SIDECAR_REPLACE,
        AFTER_SIDECAR_SYNC,
    }
    expected_state = second_state if committed_second else first_state
    expected_partial = (
        PARTIAL_AFTER_CRASH if committed_second else PARTIAL_BEFORE_CRASH
    )
    assert state == expected_state
    assert partial == expected_partial


@pytest.mark.parametrize("boundary", CRASH_BOUNDARIES)
def test_process_crash_preserves_last_committed_generation(
    tmp_path: Path,
    boundary: str,
) -> None:
    """A child crash preserves the sidecar pointer that crossed commit."""
    fixture = _crash_fixture(tmp_path)
    completed = sp.run(
        [
            sys.executable,
            "-c",
            CRASH_SCRIPT,
            str(fixture.sidecar_input),
            str(fixture.checkpoint_input),
            str(fixture.partial_input),
            str(CRASH_EXIT),
            boundary,
        ],
        check=False,
        capture_output=True,
        env=_subprocess_environment(),
        shell=False,
        timeout=30,
    )
    assert completed.returncode == CRASH_EXIT, completed.stderr.decode(
        errors="replace"
    )
    if boundary in {AFTER_SIDECAR_REPLACE, AFTER_SIDECAR_SYNC}:
        assert progress.read(fixture.destination) == fixture.second
        assert progress.read_checkpoint_generation(fixture.second) == (
            fixture.checkpoint_two,
            fixture.partial_two,
        )
    else:
        assert progress.read(fixture.destination) == fixture.first
        assert progress.read_checkpoint_generation(fixture.first) == (
            fixture.checkpoint_one,
            fixture.partial_one,
        )
    checkpoint_path = Path(fixture.second.checkpoint_path or "")
    partial_path = Path(fixture.second.partial_path or "")
    unpublished_checkpoint = {
        BEFORE_CHECKPOINT_FILE_SYNC,
        BEFORE_CHECKPOINT_PUBLISH,
    }
    if boundary in unpublished_checkpoint:
        assert not checkpoint_path.exists()
    else:
        assert checkpoint_path.read_bytes() == fixture.checkpoint_two
    unpublished_partial = {
        BEFORE_CHECKPOINT_FILE_SYNC,
        BEFORE_CHECKPOINT_PUBLISH,
        AFTER_CHECKPOINT_PUBLISH,
        AFTER_CHECKPOINT_SYNC,
        AFTER_CHECKPOINT_CLEANUP,
        AFTER_CHECKPOINT,
        BEFORE_PARTIAL_FILE_SYNC,
        BEFORE_PARTIAL_PUBLISH,
    }
    if boundary in unpublished_partial:
        assert not partial_path.exists()
    else:
        assert partial_path.read_bytes() == fixture.partial_two

    _ = progress.write_checkpoint_generation(
        fixture.second,
        fixture.checkpoint_two,
        fixture.partial_two,
    )
    assert progress.read(fixture.destination) == fixture.second


def test_generation_payloads_reject_mutable_foreign_bytes(
    tmp_path: Path,
) -> None:
    """Mutable payload aliases cannot cross immutable generation admission."""
    checkpoint = b"checkpoint-generation-one"
    partial = b"partial-generation-one"
    sidecar = _checkpointed(
        _sidecar(tmp_path),
        checkpoint=checkpoint,
        partial=partial,
    )
    with pytest.raises(ERROR, match="checkpoint payload must use exact bytes"):
        _ = progress.write_checkpoint_generation(
            sidecar,
            cast("bytes", cast("object", bytearray(checkpoint))),
            partial,
        )
    with pytest.raises(ERROR, match="partial payload must use exact bytes"):
        _ = progress.write_checkpoint_generation(
            sidecar,
            checkpoint,
            cast("bytes", cast("object", bytearray(partial))),
        )
    assert not Path(sidecar.progress_path).exists()
    assert not Path(sidecar.checkpoint_path or "").exists()
    assert not Path(sidecar.partial_path or "").exists()


def test_generation_payloads_fail_closed_before_pointer_update(
    tmp_path: Path,
) -> None:
    """Hash mismatches, missing files, and immutable conflicts are rejected."""
    checkpoint = b"checkpoint-generation-one"
    partial = b"partial-generation-one"
    sidecar = _checkpointed(
        _sidecar(tmp_path),
        checkpoint=checkpoint,
        partial=partial,
    )
    with pytest.raises(ERROR, match="checkpoint bytes do not match"):
        _ = progress.write_checkpoint_generation(
            sidecar,
            b"wrong checkpoint",
            partial,
        )
    assert not Path(sidecar.progress_path).exists()

    with pytest.raises(ERROR, match="payload is unavailable"):
        _ = progress.read_checkpoint_generation(sidecar)

    checkpoint_path = Path(sidecar.checkpoint_path or "")
    _ = checkpoint_path.write_bytes(b"conflicting checkpoint")
    with pytest.raises(ERROR, match="immutable progress payload"):
        _ = progress.write_checkpoint_generation(
            sidecar,
            checkpoint,
            partial,
        )


def test_operator_summary_reports_exact_timing_and_resume_paths(
    tmp_path: Path,
) -> None:
    """Human inspection exposes exact counters and timing without rounding."""
    sidecar = _checkpointed(_sidecar(tmp_path))
    summary = progress.render_summary(sidecar)
    assert summary.count("\n") == 1
    for expected in SUMMARY_FIELDS:
        assert expected in summary
    assert f"progress={sidecar.progress_path}" in summary
    assert f"checkpoint={sidecar.checkpoint_path}" in summary
    assert f"partial={sidecar.partial_path}" in summary


@pytest.mark.parametrize(
    "forged",
    [
        "unrelated%2Fpath",
        "injected\nstatus=completed",
        "unescaped path with spaces",
        b"forged-bytes",
        True,
    ],
)
def test_summary_rejects_substituted_path_encoder_receipts(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
    *,
    forged: object,
) -> None:
    """An untrusted percent encoder cannot rewrite one status record."""
    sidecar = _sidecar(tmp_path)
    destination = progress.write_atomic(sidecar)

    def substituted_encoder(_raw: bytes, *, safe: str) -> object:
        assert type(_raw) is bytes
        assert safe == SUMMARY_SAFE_SEPARATOR
        return forged

    with monkeypatch.context() as context:
        context.setattr(progress, "quote_from_bytes", substituted_encoder)
        with pytest.raises(ERROR, match="summary path encoder"):
            _ = progress.render_summary(sidecar)
        assert progress.main([str(destination)]) == 1
    captured = capsys.readouterr()
    assert not captured.out
    assert INSPECTION_FAILED_PREFIX in captured.err
    assert progress.read(destination) == sidecar


@pytest.mark.parametrize(
    "forged", [b"/unrelated/path", b"", bytearray(b"fake")]
)
def test_summary_rejects_substituted_filesystem_encoder_receipts(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
    *,
    forged: object,
) -> None:
    """Path bytes also stay source-bound before percent encoding."""
    sidecar = _sidecar(tmp_path)
    destination = progress.write_atomic(sidecar)

    def substituted_encoder(_path: str) -> object:
        assert type(_path) is str
        return forged

    with monkeypatch.context() as context:
        context.setattr(os, "fsencode", substituted_encoder)
        with pytest.raises(ERROR, match="summary filesystem encoder"):
            _ = progress.render_summary(sidecar)
        assert progress.main([str(destination)]) == 1
    captured = capsys.readouterr()
    assert not captured.out
    assert INSPECTION_FAILED_PREFIX in captured.err
    assert progress.read(destination) == sidecar


def test_summary_accepts_source_faithful_percent_encoder_delegate(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """An adapter preserving exact canonical path text remains admissible."""
    sidecar = _sidecar(tmp_path)
    expected = progress.render_summary(sidecar)
    native = quote_from_bytes

    def delegated_encoder(raw: bytes, *, safe: str) -> str:
        return native(raw, safe=safe)

    with monkeypatch.context() as context:
        context.setattr(progress, "quote_from_bytes", delegated_encoder)
        assert progress.render_summary(sidecar) == expected


def test_summary_accepts_source_faithful_filesystem_encoder_delegate(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """An equivalent filesystem adapter preserves exact display bytes."""
    sidecar = _sidecar(tmp_path)
    expected = progress.render_summary(sidecar)
    native = os.fsencode

    def delegated_encoder(path: str) -> bytes:
        return native(path)

    with monkeypatch.context() as context:
        context.setattr(os, "fsencode", delegated_encoder)
        assert progress.render_summary(sidecar) == expected


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM, reason="Windows forbids line breaks"
)
def test_summary_encodes_unsafe_filesystem_path_bytes(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Opaque file names never split an operator status into several lines."""
    output = tmp_path / (
        "job with space\tline\nbreak\r%"
        + os.fsdecode(bytes((255,)))
        + ".malbolge"
    )
    sidecar = replace(
        _sidecar(tmp_path),
        output_path=str(output),
        progress_path=str(progress.progress_path(output)),
    )
    checkpointed = _checkpointed(sidecar)
    summary = progress.render_summary(checkpointed)
    assert summary.count("\n") == 1
    for key, path in (
        ("progress", checkpointed.progress_path),
        ("checkpoint", checkpointed.checkpoint_path),
        ("partial", checkpointed.partial_path),
    ):
        assert path is not None
        encoded = summary.removesuffix("\n").split(f"{key}=", 1)[1]
        encoded = encoded.split(" ", 1)[0]
        assert unquote_to_bytes(encoded) == os.fsencode(path)

    destination = progress.write_atomic(sidecar)
    assert progress.main([str(destination)]) == 0
    captured = capsys.readouterr()
    assert captured.out == progress.render_summary(sidecar)
    assert captured.out.count("\n") == 1
    assert not captured.err


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="POSIX byte-backed filenames differ from Windows pathnames",
)
def test_summary_preserves_every_admissible_posix_filename_byte(
    tmp_path: Path,
) -> None:
    """All 254 non-NUL/non-separator bytes round-trip through summaries."""
    original = _sidecar(tmp_path)
    for value in range(1, 256):
        if value == ord("/"):
            continue
        output = tmp_path / (
            "opaque" + os.fsdecode(bytes((value,))) + ".malbolge"
        )
        candidate = replace(
            original,
            output_path=str(output),
            progress_path=str(progress.progress_path(output)),
        )
        summary = progress.render_summary(candidate)
        assert summary.count("\n") == 1
        encoded = summary.removesuffix("\n").split("progress=", 1)[1]
        encoded = encoded.split(" ", 1)[0]
        assert unquote_to_bytes(encoded) == os.fsencode(candidate.progress_path)


def test_inspector_cli_prints_summary_and_fails_closed(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """The reference CLI prints valid timing and rejects absent sidecars."""
    sidecar = _sidecar(tmp_path)
    destination = progress.write_atomic(sidecar)
    assert progress.main([str(destination)]) == 0
    captured = capsys.readouterr()
    assert captured.out == progress.render_summary(sidecar)
    assert not captured.err

    missing = tmp_path / "missing.progress.json"
    assert progress.main([str(missing)]) == 1
    captured = capsys.readouterr()
    assert not captured.out
    assert INSPECTION_FAILED_PREFIX in captured.err


def test_follow_inspector_emits_changes_and_stops_at_terminal(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Follow suppresses duplicates and permits skipped sampled generations."""
    running = _sidecar(tmp_path)
    path = progress.write_atomic(running)
    checkpointed = _checkpointed(running, sequence=2)
    completed = replace(
        checkpointed,
        completed_at="2026-08-06T14:00:04Z",
        partial_bytes=None,
        partial_path=None,
        partial_sha256=None,
        status=progress.ProgressStatus.COMPLETED,
        updated_at="2026-08-06T14:00:04Z",
    )
    waits: list[float] = []
    publications = [None, checkpointed, completed]

    def wait(interval: float) -> None:
        waits.append(interval)
        candidate = publications.pop(0)
        if candidate is not None:
            _ = path.write_bytes(progress.encode(candidate))

    follow = cast("Callable[..., int]", vars(progress)["_follow_path"])
    assert follow(path, wait=wait) == 0
    captured = capsys.readouterr()
    assert captured.out == (
        progress.render_summary(running)
        + progress.render_summary(checkpointed)
        + progress.render_summary(completed)
    )
    assert not captured.err
    assert waits == [FOLLOW_INTERVAL_SECONDS] * 3
    assert not publications


@pytest.mark.parametrize(
    "observed_status",
    [progress.ProgressStatus.CHECKPOINTED, progress.ProgressStatus.COMPLETED],
)
def test_follow_admits_queued_to_running_to_later_status_between_polls(
    tmp_path: Path,
    observed_status: progress.ProgressStatus,
) -> None:
    """A sampled poll may miss a valid, short-lived running publication."""
    running = _sidecar(tmp_path)
    queued = replace(running, status=progress.ProgressStatus.QUEUED)
    observed = (
        _checkpointed(running)
        if observed_status is progress.ProgressStatus.CHECKPOINTED
        else replace(
            running,
            completed_at=COMPLETED,
            status=progress.ProgressStatus.COMPLETED,
            updated_at=COMPLETED,
        )
    )
    _ = progress.validate_transition(queued, running)
    _ = progress.validate_transition(running, observed)
    with pytest.raises(ERROR, match="invalid progress transition"):
        _ = progress.validate_transition(queued, observed)

    observe = cast(
        "Callable[..., progress.ProgressSidecar]",
        vars(progress)["_validate_observed_transition"],
    )
    assert observe(queued, observed) == observed


def test_follow_inspector_observes_queued_to_completed_between_polls(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """A fast job can finish between polls without an observed running state."""
    running = _sidecar(tmp_path)
    queued = replace(running, status=progress.ProgressStatus.QUEUED)
    completed = replace(
        running,
        completed_at=COMPLETED,
        status=progress.ProgressStatus.COMPLETED,
        updated_at=COMPLETED,
    )
    path = progress.write_atomic(queued)
    waits: list[float] = []

    def wait(interval: float) -> None:
        waits.append(interval)
        _ = progress.write_atomic(running)
        _ = progress.write_atomic(completed)

    follow = cast("Callable[..., int]", vars(progress)["_follow_path"])
    assert follow(path, wait=wait) == 0
    captured = capsys.readouterr()
    assert captured.out == (
        progress.render_summary(queued) + progress.render_summary(completed)
    )
    assert not captured.err
    assert waits == [FOLLOW_INTERVAL_SECONDS]


def test_follow_inspector_rejects_backward_observation(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """A valid-looking externally regressed pointer fails closed."""
    running = _sidecar(tmp_path)
    progressed = replace(
        running,
        active_elapsed_ns=running.active_elapsed_ns + 100,
        units_completed=running.units_completed + 1,
        updated_at="2026-08-06T14:00:03Z",
        wall_elapsed_ns=running.wall_elapsed_ns + 100,
    )
    path = progress.write_atomic(progressed)

    def wait(interval: float) -> None:
        assert interval == FOLLOW_INTERVAL_SECONDS
        _ = path.write_bytes(progress.encode(running))

    follow = cast("Callable[..., int]", vars(progress)["_follow_path"])
    assert follow(path, wait=wait) == 1
    captured = capsys.readouterr()
    assert captured.out == progress.render_summary(progressed)
    assert FOLLOW_FAILED_PREFIX in captured.err
    assert FOLLOW_BACKWARD_DIAGNOSTIC in captured.err


def test_follow_cli_terminal_sidecar_exits_after_one_summary(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """An already terminal sidecar never enters the polling wait."""
    completed = _sidecar(tmp_path, status=progress.ProgressStatus.COMPLETED)
    path = progress.write_atomic(completed)
    assert progress.main(["--follow", str(path)]) == 0
    captured = capsys.readouterr()
    assert captured.out == progress.render_summary(completed)
    assert not captured.err


def test_follow_cli_missing_sidecar_fails_closed(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Follow reports unavailable storage through one stable diagnostic."""
    missing = tmp_path / "missing-follow.progress.json"
    assert progress.main(["--follow", str(missing)]) == 1
    captured = capsys.readouterr()
    assert not captured.out
    assert FOLLOW_FAILED_PREFIX in captured.err


@pytest.mark.parametrize("failure_type", [OSError, ValueError, RuntimeError])
@pytest.mark.parametrize("mode", ["inspect", "checkpoint-info", "follow"])
def test_operator_text_stdout_failure_returns_stable_exit(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    *,
    failure_type: type[Exception],
    mode: str,
) -> None:
    """Unexpected text output failures must not escape the public CLI."""
    completed = _sidecar(tmp_path, status=progress.ProgressStatus.COMPLETED)
    destination = progress.write_atomic(completed)
    failure = "injected operator text stdout failure"
    metadata = progress.PortableCheckpointMetadata(
        checkpoint_sequence=1,
        payload_sha256=SOURCE_HASH,
        stage="candidate-search",
        state_codec="search.evaluated-prefix-v1",
        units_completed=completed.units_completed,
    )
    options = {
        "inspect": [str(destination)],
        "checkpoint-info": ["--checkpoint-info", str(destination)],
        "follow": ["--follow", str(destination)],
    }
    expected_prefixes = {
        "inspect": INSPECTION_FAILED_PREFIX,
        "checkpoint-info": CHECKPOINT_INSPECTION_FAILED_PREFIX,
        "follow": FOLLOW_FAILED_PREFIX,
    }

    class BrokenTextOutput(StringIO):
        @override
        def write(self, data: str) -> int:
            del data
            raise failure_type(failure)

    def fake_metadata(
        candidate: progress.ProgressSidecar,
    ) -> progress.PortableCheckpointMetadata:
        del candidate
        return metadata

    error_sink = StringIO()
    with monkeypatch.context() as context:
        context.setattr(sys, "stdout", BrokenTextOutput())
        context.setattr(sys, "stderr", error_sink)
        context.setattr(
            progress, "read_portable_checkpoint_metadata", fake_metadata
        )
        status = progress.main(options[mode])
    assert status == 1
    assert expected_prefixes[mode] in error_sink.getvalue()
    assert failure in error_sink.getvalue()


@pytest.mark.parametrize("claimed_count", [None, True, False, -1, 0, 2**20])
@pytest.mark.parametrize("mode", ["inspect", "checkpoint-info", "follow"])
def test_operator_text_rejects_untrusted_write_count(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    *,
    claimed_count: object,
    mode: str,
) -> None:
    """A malformed or short text write cannot certify an operator update."""
    completed = _sidecar(tmp_path, status=progress.ProgressStatus.COMPLETED)
    destination = progress.write_atomic(completed)
    metadata = progress.PortableCheckpointMetadata(
        checkpoint_sequence=1,
        payload_sha256=SOURCE_HASH,
        stage="candidate-search",
        state_codec="search.evaluated-prefix-v1",
        units_completed=completed.units_completed,
    )
    invocations = {
        "inspect": [str(destination)],
        "checkpoint-info": ["--checkpoint-info", str(destination)],
        "follow": ["--follow", str(destination)],
    }
    failure_prefixes = {
        "inspect": INSPECTION_FAILED_PREFIX,
        "checkpoint-info": CHECKPOINT_INSPECTION_FAILED_PREFIX,
        "follow": FOLLOW_FAILED_PREFIX,
    }
    flushes: list[bool] = []

    class FakeShortWriter(StringIO):
        @override
        def write(self, data: str) -> int:
            del data
            return cast("int", claimed_count)

        @override
        def flush(self) -> None:
            flushes.append(True)

    def fake_metadata(
        candidate: progress.ProgressSidecar,
    ) -> progress.PortableCheckpointMetadata:
        del candidate
        return metadata

    error_sink = StringIO()
    with monkeypatch.context() as context:
        context.setattr(sys, "stdout", FakeShortWriter())
        context.setattr(sys, "stderr", error_sink)
        context.setattr(
            progress, "read_portable_checkpoint_metadata", fake_metadata
        )
        status = progress.main(invocations[mode])
    assert status == 1
    assert failure_prefixes[mode] in error_sink.getvalue()
    assert not flushes


@pytest.mark.parametrize("failure_type", [OSError, ValueError, RuntimeError])
@pytest.mark.parametrize("mode", ["inspect", "checkpoint-info"])
def test_operator_single_record_flush_failure_returns_nonzero(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    *,
    failure_type: type[Exception],
    mode: str,
) -> None:
    """A buffered one-shot operator result cannot succeed before flush."""
    completed = _sidecar(tmp_path, status=progress.ProgressStatus.COMPLETED)
    destination = progress.write_atomic(completed)
    failure = "injected one-shot operator stdout flush failure"
    metadata = progress.PortableCheckpointMetadata(
        checkpoint_sequence=1,
        payload_sha256=SOURCE_HASH,
        stage="candidate-search",
        state_codec="search.evaluated-prefix-v1",
        units_completed=completed.units_completed,
    )
    invocations = {
        "inspect": [str(destination)],
        "checkpoint-info": ["--checkpoint-info", str(destination)],
    }
    failure_prefixes = {
        "inspect": INSPECTION_FAILED_PREFIX,
        "checkpoint-info": CHECKPOINT_INSPECTION_FAILED_PREFIX,
    }

    class FailingFlush(StringIO):
        @override
        def flush(self) -> None:
            raise failure_type(failure)

    def fake_metadata(
        candidate: progress.ProgressSidecar,
    ) -> progress.PortableCheckpointMetadata:
        del candidate
        return metadata

    stderr = StringIO()
    with monkeypatch.context() as context:
        context.setattr(sys, "stdout", FailingFlush())
        context.setattr(sys, "stderr", stderr)
        context.setattr(
            progress, "read_portable_checkpoint_metadata", fake_metadata
        )
        result = progress.main(invocations[mode])
    assert result == 1
    assert failure_prefixes[mode] in stderr.getvalue()
    assert failure in stderr.getvalue()


@pytest.mark.parametrize("failure_type", [ValueError, RuntimeError])
def test_follow_text_flush_failure_returns_stable_exit(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    failure_type: type[Exception],
) -> None:
    """A terminal follow record is not accepted if stdout flush fails."""
    sidecar = _sidecar(tmp_path, status=progress.ProgressStatus.COMPLETED)
    destination = progress.write_atomic(sidecar)
    failure = "injected follow stdout flush failure"
    error_sink = StringIO()

    class BrokenFlushOutput(StringIO):
        @override
        def flush(self) -> None:
            raise failure_type(failure)

    with monkeypatch.context() as context:
        context.setattr(sys, "stdout", BrokenFlushOutput())
        context.setattr(sys, "stderr", error_sink)
        status = progress.main(["--follow", str(destination)])
    assert status == 1
    assert FOLLOW_FAILED_PREFIX in error_sink.getvalue()
    assert failure in error_sink.getvalue()


@pytest.mark.parametrize("failure_type", [OSError, ValueError, RuntimeError])
@pytest.mark.parametrize(
    "mode", ["inspect", "checkpoint-info", "extract", "follow", "usage", "help"]
)
def test_cli_preserves_failure_status_when_stderr_is_unavailable(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    *,
    failure_type: type[Exception],
    mode: str,
) -> None:
    """An unavailable diagnostic sink must not mask a rejected operation."""
    missing = str(tmp_path / "missing.progress.json")
    invocations = {
        "inspect": [missing],
        "checkpoint-info": ["--checkpoint-info", missing],
        "extract": ["--extract-checkpoint", "search.state-v1", missing],
        "follow": ["--follow", missing],
        "usage": ["--unsupported-option", missing],
        "help": ["--help"],
    }
    usage_mode = "usage"
    help_mode = "help"
    expected = 2 if mode == usage_mode else 1
    diagnostic_failure = "injected stderr failure"

    class BrokenErrorStream(StringIO):
        @override
        def write(self, value: str) -> int:
            del value
            raise failure_type(diagnostic_failure)

    with monkeypatch.context() as context:
        context.setattr(sys, "stderr", BrokenErrorStream())
        if mode == help_mode:
            context.setattr(sys, "stdout", BrokenErrorStream())
        assert progress.main(invocations[mode]) == expected


@pytest.mark.parametrize(
    "mode", ["inspect", "checkpoint-info", "follow", "help"]
)
@pytest.mark.parametrize("unavailable", ["none", "noncallable"])
def test_operator_text_missing_stdout_returns_failure(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    *,
    mode: str,
    unavailable: str,
) -> None:
    """Absent standard output cannot report verified operator success."""
    sidecar = _sidecar(tmp_path, status=progress.ProgressStatus.COMPLETED)
    destination = progress.write_atomic(sidecar)
    invocations = {
        "inspect": [str(destination)],
        "checkpoint-info": ["--checkpoint-info", str(destination)],
        "follow": ["--follow", str(destination)],
        "help": ["--help"],
    }
    metadata = progress.PortableCheckpointMetadata(
        checkpoint_sequence=1,
        payload_sha256=SOURCE_HASH,
        stage="candidate-search",
        state_codec="search.evaluated-prefix-v1",
        units_completed=sidecar.units_completed,
    )

    def fake_metadata(
        candidate: progress.ProgressSidecar,
    ) -> progress.PortableCheckpointMetadata:
        del candidate
        return metadata

    class NonCallableOutput:
        write: int = 0

    streams = {"none": None, "noncallable": NonCallableOutput()}
    errors = StringIO()
    with monkeypatch.context() as context:
        context.setattr(sys, "stdout", streams[unavailable])
        context.setattr(sys, "stderr", errors)
        context.setattr(
            progress, "read_portable_checkpoint_metadata", fake_metadata
        )
        assert progress.main(invocations[mode]) == 1
    marker = "failed:"
    assert marker in errors.getvalue()


@pytest.mark.parametrize("failure_type", [OSError, ValueError, RuntimeError])
@pytest.mark.parametrize(
    "mode", ["inspect", "checkpoint-info", "extract", "follow", "usage", "help"]
)
def test_error_diagnostic_flush_failure_preserves_original_exit(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    *,
    failure_type: type[Exception],
    mode: str,
) -> None:
    """Every rejected operator mode survives a failed diagnostic flush."""
    failure = "injected diagnostic flush failure"
    writes: list[str] = []
    missing = str(tmp_path / "missing-progress.json")
    invocations = {
        "inspect": [missing],
        "checkpoint-info": ["--checkpoint-info", missing],
        "extract": ["--extract-checkpoint", "search.state-v1", missing],
        "follow": ["--follow", missing],
        "usage": ["--invalid", missing],
        "help": ["--help"],
    }
    help_mode = "help"
    usage_mode = "usage"

    class BufferedDiagnosticStream(StringIO):
        @override
        def write(self, value: str) -> int:
            writes.append(value)
            return len(value)

        @override
        def flush(self) -> None:
            raise failure_type(failure)

    with monkeypatch.context() as context:
        context.setattr(sys, "stderr", BufferedDiagnosticStream())
        if mode == help_mode:
            context.setattr(sys, "stdout", None)
        assert progress.main(invocations[mode]) == (
            2 if mode == usage_mode else 1
        )
    assert len(writes) == 1
    assert writes[0].endswith("\n")


def test_error_diagnostic_flushes_before_returning_failed_status(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """CLI failure records must reach a writable buffered diagnostic sink."""
    events: list[str] = []

    class ObservedDiagnostics(StringIO):
        @override
        def write(self, value: str) -> int:
            events.append("write")
            return super().write(value)

        @override
        def flush(self) -> None:
            events.append("flush")
            super().flush()

    with monkeypatch.context() as context:
        context.setattr(sys, "stderr", ObservedDiagnostics())
        assert progress.main([str(tmp_path / "missing-progress.json")]) == 1
    assert events == ["write", "flush"]


@pytest.mark.parametrize(
    "mode", ["inspect", "checkpoint-info", "extract", "follow", "usage", "help"]
)
@pytest.mark.parametrize(
    "unavailable", ["none", "missing-writer", "noncallable"]
)
def test_operator_missing_stderr_keeps_failure_status(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    *,
    mode: str,
    unavailable: str,
) -> None:
    """A missing error stream never conceals a failed command result."""
    missing = str(tmp_path / "absent.progress.json")
    invocations = {
        "inspect": [missing],
        "checkpoint-info": ["--checkpoint-info", missing],
        "extract": ["--extract-checkpoint", "search.state-v1", missing],
        "follow": ["--follow", missing],
        "usage": ["--invalid", missing],
        "help": ["--help"],
    }
    usage_mode = "usage"
    help_mode = "help"

    class NonCallableErrorOutput:
        write: int = 0

    sinks = {
        "none": None,
        "missing-writer": object(),
        "noncallable": NonCallableErrorOutput(),
    }
    with monkeypatch.context() as context:
        context.setattr(sys, "stderr", sinks[unavailable])
        if mode == help_mode:
            context.setattr(sys, "stdout", None)
        assert progress.main(invocations[mode]) == (
            2 if mode == usage_mode else 1
        )


@pytest.mark.parametrize(
    "failure_type",
    [OSError, ValueError, RuntimeError, AttributeError, TypeError],
)
def test_binary_stdout_acquisition_errors_are_typed(
    monkeypatch: pytest.MonkeyPatch,
    failure_type: type[Exception],
) -> None:
    """An unavailable binary stream must fail inside the extraction API."""
    failure = "injected binary stdout initialization failure"

    def reject_binary_stream() -> object:
        raise failure_type(failure)

    writer = cast(
        "Callable[[bytes], None]", vars(progress)["_write_binary_stdout"]
    )
    with monkeypatch.context() as context:
        context.setattr(progress, "_binary_stdout", reject_binary_stream)
        with pytest.raises(
            ERROR, match="portable checkpoint extraction stdout failed"
        ) as captured:
            writer(b"verified state")
    assert type(captured.value.__cause__) is failure_type


def test_inspector_rejects_invalid_utf8_as_stable_failure(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Malformed sidecar encoding never escapes the inspector boundary."""
    path = tmp_path / "invalid-utf8.progress.json"
    _ = path.write_bytes(bytes((0x7B, 0xFF, 0x7D)))
    assert progress.main([str(path)]) == 1
    captured = capsys.readouterr()
    assert not captured.out
    assert INSPECTION_FAILED_PREFIX in captured.err


def test_progress_write_limiter_bounds_routine_publication(
    tmp_path: Path,
) -> None:
    """Routine progress writes respect one explicit monotonic interval."""
    clock = SequenceClock([100, 100, 100, 109, 110, 110, 111, 111])
    limiter = progress.ProgressWriteLimiter.start(10, clock=clock)
    original = _sidecar(tmp_path)
    destination = Path(original.progress_path)
    assert limiter.publish(original) == destination

    boolean_alias = True
    malformed = replace(original, units_completed=cast("int", boolean_alias))
    with pytest.raises(ERROR, match="non-negative integer"):
        _ = limiter.publish(malformed)

    early = replace(
        original,
        active_elapsed_ns=601,
        updated_at="2026-08-06T14:00:03Z",
        units_completed=15,
        wall_elapsed_ns=761,
    )
    assert limiter.publish(early) is None
    assert progress.read(destination) == original

    due = replace(
        early,
        active_elapsed_ns=602,
        updated_at="2026-08-06T14:00:04Z",
        units_completed=16,
        wall_elapsed_ns=762,
    )
    assert limiter.publish(due) == destination
    assert progress.read(destination) == due

    completed = replace(
        due,
        completed_at="2026-08-06T14:00:05Z",
        status=progress.ProgressStatus.COMPLETED,
        updated_at="2026-08-06T14:00:05Z",
    )
    assert limiter.publish(completed) == destination
    assert progress.read(destination) == completed


def test_progress_write_limiter_preserves_queued_to_running_transition(
    tmp_path: Path,
) -> None:
    """Rate limiting cannot elide the mandatory durable RUNNING lifecycle."""
    limiter = progress.ProgressWriteLimiter.start(
        1_000, clock=SequenceClock([100, 100, 100, 101, 102, 102, 102, 103])
    )
    queued = _sidecar(tmp_path, status=progress.ProgressStatus.QUEUED)
    destination = Path(queued.progress_path)
    assert limiter.publish(queued) == destination

    running = replace(
        queued,
        active_elapsed_ns=queued.active_elapsed_ns + 1,
        updated_at="2026-08-06T14:00:03Z",
        wall_elapsed_ns=queued.wall_elapsed_ns + 1,
    )
    running = replace(running, status=progress.ProgressStatus.RUNNING)
    assert limiter.publish(running) == destination
    assert progress.read(destination) == running
    repeat_running = replace(
        running,
        active_elapsed_ns=running.active_elapsed_ns + 1,
        updated_at="2026-08-06T14:00:03.5Z",
        wall_elapsed_ns=running.wall_elapsed_ns + 1,
    )
    assert limiter.publish(repeat_running) is None
    assert progress.read(destination) == running

    completed = replace(
        running,
        completed_at="2026-08-06T14:00:04Z",
        status=progress.ProgressStatus.COMPLETED,
        updated_at="2026-08-06T14:00:04Z",
    )
    assert limiter.publish(completed) == destination
    assert progress.read(destination) == completed


def test_progress_write_limiter_queued_commit_failure_preserves_status(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Committed queued evidence still forces the next running publication."""
    queued = _sidecar(tmp_path, status=progress.ProgressStatus.QUEUED)
    destination = Path(queued.progress_path)
    real_writer = progress.write_atomic

    def commit_then_fail(candidate: progress.ProgressSidecar) -> Path:
        published = real_writer(candidate)
        if candidate.status is progress.ProgressStatus.QUEUED:
            message = "injected post-publication sync failure"
            raise progress.ProgressSidecarDurabilityError(message, published)
        return published

    limiter = progress.ProgressWriteLimiter.start(
        1_000, clock=SequenceClock([100, 100, 100, 101, 102, 103])
    )
    running = replace(
        queued,
        active_elapsed_ns=queued.active_elapsed_ns + 1,
        status=progress.ProgressStatus.RUNNING,
        updated_at="2026-08-06T14:00:03Z",
        wall_elapsed_ns=queued.wall_elapsed_ns + 1,
    )
    with monkeypatch.context() as context:
        context.setattr(progress, "write_atomic", commit_then_fail)
        with pytest.raises(
            progress.ProgressSidecarDurabilityError,
            match="injected post-publication sync failure",
        ) as captured:
            _ = limiter.publish(queued)
        assert captured.value.published_path == destination
        assert progress.read(destination) == queued
        with pytest.raises(ERROR, match="limiter job identity changed"):
            _ = limiter.publish(replace(queued, operation_id="compile-0002"))
        assert limiter.publish(running) == destination
    assert progress.read(destination) == running


@pytest.mark.parametrize(
    ("previous_status", "invalid_next"),
    [
        (progress.ProgressStatus.RUNNING, progress.ProgressStatus.QUEUED),
        (progress.ProgressStatus.COMPLETED, progress.ProgressStatus.RUNNING),
        (progress.ProgressStatus.CANCELLED, progress.ProgressStatus.RUNNING),
        (progress.ProgressStatus.FAILED, progress.ProgressStatus.RUNNING),
    ],
)
def test_progress_write_limiter_cannot_hide_invalid_lifecycle(
    tmp_path: Path,
    previous_status: progress.ProgressStatus,
    invalid_next: progress.ProgressStatus,
) -> None:
    """Throttled state regressions must reach strict durable admission."""
    limiter = progress.ProgressWriteLimiter.start(
        1_000, clock=SequenceClock([100, 100, 100, 101])
    )
    previous = _sidecar(tmp_path, status=previous_status)
    destination = Path(previous.progress_path)
    assert limiter.publish(previous) == destination
    invalid = replace(
        _sidecar(tmp_path, status=invalid_next),
        active_elapsed_ns=previous.active_elapsed_ns + 1,
        updated_at="2026-08-06T14:00:03Z",
        wall_elapsed_ns=previous.wall_elapsed_ns + 1,
    )
    with pytest.raises(ERROR, match="invalid progress transition"):
        _ = limiter.publish(invalid)
    assert progress.read(destination) == previous


@pytest.mark.parametrize("changed_field", ["output", "operation", "started"])
def test_progress_write_limiter_rejects_cross_job_reuse(
    tmp_path: Path,
    changed_field: str,
) -> None:
    """A caller-local cadence cannot suppress another job's first write."""
    limiter = progress.ProgressWriteLimiter.start(
        1_000, clock=SequenceClock([100, 100, 100, 101])
    )
    first = _sidecar(tmp_path)
    assert limiter.publish(first) == Path(first.progress_path)
    candidate = first
    if changed_field == OUTPUT_CHANGE:
        new_output = tmp_path / "another.malbolge"
        candidate = replace(
            candidate,
            output_path=str(new_output),
            progress_path=str(progress.progress_path(new_output)),
        )
    elif changed_field == OPERATION_CHANGE:
        candidate = replace(candidate, operation_id="compile-0002")
    else:
        candidate = replace(candidate, started_at="2026-08-06T14:00:00.5Z")
    with pytest.raises(ERROR, match="limiter job identity changed"):
        _ = limiter.publish(candidate)
    assert progress.read(Path(first.progress_path)) == first
    if changed_field == OUTPUT_CHANGE:
        assert not Path(candidate.progress_path).exists()


def test_progress_write_limiter_anchors_to_publication_completion(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A slow publication cannot immediately admit another routine write."""
    candidate = _sidecar(tmp_path)
    destination = Path(candidate.progress_path)
    calls: list[progress.ProgressSidecar] = []

    def publish(sidecar: progress.ProgressSidecar) -> Path:
        calls.append(sidecar)
        return destination

    limiter = progress.ProgressWriteLimiter.start(
        10,
        clock=SequenceClock([100, 100, 150, 151, 160, 160]),
    )
    with monkeypatch.context() as context:
        context.setattr(progress, "write_atomic", publish)
        assert limiter.publish(candidate) == destination
        assert limiter.publish(candidate) is None
        assert limiter.publish(candidate) == destination
    assert calls == [candidate, candidate]


def test_progress_write_limiter_preserves_committed_clock_failure(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A failed post-commit clock sample must retain committed-path evidence."""
    candidate = _sidecar(tmp_path)
    destination = Path(candidate.progress_path)

    def publish(sidecar: progress.ProgressSidecar) -> Path:
        del sidecar
        return destination

    limiter = progress.ProgressWriteLimiter.start(
        10,
        clock=SequenceClock([100, 100, 99, 101]),
    )
    with monkeypatch.context() as context:
        context.setattr(progress, "write_atomic", publish)
        with pytest.raises(
            progress.ProgressSidecarCommittedError,
            match="committed but limiter clock failed",
        ) as captured:
            _ = limiter.publish(candidate)
    assert captured.value.published_path == destination
    assert limiter.publish(candidate) is None


def test_progress_write_limiter_committed_error_keeps_primary_clock_evidence(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Failure of a post-commit sample cannot mask a durability error."""
    candidate = _sidecar(tmp_path)
    destination = Path(candidate.progress_path)
    failure = progress.ProgressSidecarDurabilityError(
        "injected directory sync failure",
        destination,
    )

    def committed_failure(sidecar: progress.ProgressSidecar) -> Path:
        del sidecar
        raise failure

    limiter = progress.ProgressWriteLimiter.start(
        10,
        clock=SequenceClock([100, 100, 99, 101]),
    )
    with monkeypatch.context() as context:
        context.setattr(progress, "write_atomic", committed_failure)
        with pytest.raises(
            progress.ProgressSidecarDurabilityError,
            match="injected directory sync failure",
        ) as captured:
            _ = limiter.publish(candidate)
        assert limiter.publish(candidate) is None
    assert captured.value is failure
    expected_note = (
        "limiter clock also failed: progress sidecar committed but "
        "limiter clock failed: progress write monotonic clock moved backward"
    )
    assert failure.__notes__ == [expected_note]


def test_progress_write_limiter_always_admits_checkpoint(
    tmp_path: Path,
) -> None:
    """Checkpoint evidence bypasses the routine progress interval."""
    checkpoint = b"rate-limited-checkpoint"
    clock = SequenceClock([100, 100, 100, 101, 101])
    limiter = progress.ProgressWriteLimiter.start(10, clock=clock)
    running = _sidecar(tmp_path)
    destination = Path(running.progress_path)
    assert limiter.publish(running) == destination

    checkpointed = _checkpointed(
        running,
        checkpoint=checkpoint,
        partial=None,
    )
    checkpoint_path = Path(checkpointed.checkpoint_path or "")
    _ = checkpoint_path.write_bytes(checkpoint)
    assert limiter.publish(checkpointed) == destination
    assert progress.read(destination) == checkpointed


@pytest.mark.parametrize("prior_sequence", [0, 1])
def test_progress_write_limiter_always_admits_running_checkpoint_advance(
    tmp_path: Path,
    prior_sequence: int,
) -> None:
    """A durable checkpoint cannot be hidden by a RUNNING status or cadence."""
    limiter = progress.ProgressWriteLimiter.start(
        1_000, clock=SequenceClock([100, 100, 100, 101, 102])
    )
    running = _sidecar(tmp_path)
    if prior_sequence:
        prior_payload = b"earlier-checkpoint"
        running = replace(
            _checkpointed(running, checkpoint=prior_payload, partial=None),
            status=progress.ProgressStatus.RUNNING,
        )
        _ = Path(running.checkpoint_path or "").write_bytes(prior_payload)
    destination = Path(running.progress_path)
    assert limiter.publish(running) == destination

    next_payload = b"new-checkpoint"
    next_checkpoint = _checkpointed(
        running,
        sequence=prior_sequence + 1,
        checkpoint=next_payload,
        partial=None,
    )
    advanced = replace(next_checkpoint, status=progress.ProgressStatus.RUNNING)
    _ = Path(advanced.checkpoint_path or "").write_bytes(next_payload)
    assert limiter.publish(advanced) == destination
    assert progress.read(destination) == advanced


def test_progress_write_limiter_rejects_throttled_unit_regression(
    tmp_path: Path,
) -> None:
    """A broken RUNNING counter cannot disappear inside the rate window."""
    limiter = progress.ProgressWriteLimiter.start(
        1_000, clock=SequenceClock([100, 100, 100, 101])
    )
    running = _sidecar(tmp_path)
    destination = Path(running.progress_path)
    assert limiter.publish(running) == destination
    invalid = replace(
        running,
        units_completed=running.units_completed - 1,
        updated_at="2026-08-06T14:00:03Z",
    )
    with pytest.raises(ERROR, match="units_completed moved backward"):
        _ = limiter.publish(invalid)
    assert progress.read(destination) == running


def test_progress_write_limiter_rejects_throttled_generation_skip(
    tmp_path: Path,
) -> None:
    """Skipped durable sequences must reach authoritative pointer admission."""
    limiter = progress.ProgressWriteLimiter.start(
        1_000, clock=SequenceClock([100, 100, 100, 101])
    )
    running = _sidecar(tmp_path)
    destination = Path(running.progress_path)
    assert limiter.publish(running) == destination
    payload = b"incorrect-generation"
    invalid = replace(
        _checkpointed(running, sequence=2, checkpoint=payload, partial=None),
        status=progress.ProgressStatus.RUNNING,
    )
    _ = Path(invalid.checkpoint_path or "").write_bytes(payload)
    with pytest.raises(ERROR, match="checkpoint sequence skipped"):
        _ = limiter.publish(invalid)
    assert progress.read(destination) == running


def test_progress_write_limiter_rejects_throttled_partial_drift(
    tmp_path: Path,
) -> None:
    """Same-generation payload-reference corruption is not a routine poll."""
    limiter = progress.ProgressWriteLimiter.start(
        1_000, clock=SequenceClock([100, 100, 100, 101])
    )
    checkpoint = b"existing-checkpoint"
    partial = b"existing-partial"
    running = replace(
        _checkpointed(
            _sidecar(tmp_path), checkpoint=checkpoint, partial=partial
        ),
        status=progress.ProgressStatus.RUNNING,
    )
    destination = Path(running.progress_path)
    _ = Path(running.checkpoint_path or "").write_bytes(checkpoint)
    _ = Path(running.partial_path or "").write_bytes(partial)
    assert limiter.publish(running) == destination
    invalid = replace(
        running,
        partial_sha256=_digest(b"foreign-partial"),
        updated_at="2026-08-06T14:00:03Z",
    )
    with pytest.raises(ERROR, match="partial generation changed"):
        _ = limiter.publish(invalid)
    assert progress.read(destination) == running


def test_progress_write_limiter_admits_peer_advanced_generation(
    tmp_path: Path,
) -> None:
    """Cached generations never override the newer durable pointer."""
    limiter = progress.ProgressWriteLimiter.start(
        1_000, clock=SequenceClock([100, 100, 100, 101, 102])
    )
    running = _sidecar(tmp_path)
    destination = Path(running.progress_path)
    assert limiter.publish(running) == destination
    middle_payload = b"middle-checkpoint"
    middle = _checkpointed(
        running, sequence=1, checkpoint=middle_payload, partial=None
    )
    assert (
        progress.write_checkpoint_generation(middle, middle_payload)
        == destination
    )
    final_payload = b"next-checkpoint"
    final = replace(
        _checkpointed(
            middle, sequence=2, checkpoint=final_payload, partial=None
        ),
        status=progress.ProgressStatus.RUNNING,
    )
    _ = Path(final.checkpoint_path or "").write_bytes(final_payload)
    assert limiter.publish(final) == destination
    assert progress.read(destination) == final


def test_progress_write_limiter_counts_committed_failure(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A post-commit failure consumes the routine publication window."""
    candidate = _sidecar(tmp_path)
    destination = Path(candidate.progress_path)
    calls: list[str] = []
    committed_failure = progress.ProgressSidecarDurabilityError(
        "injected committed write failure",
        destination,
    )

    def commit_then_fail(sidecar: progress.ProgressSidecar) -> Path:
        del sidecar
        calls.append("committed")
        raise committed_failure

    limiter = progress.ProgressWriteLimiter.start(
        10,
        clock=SequenceClock([0, 0, 0, 1]),
    )
    with monkeypatch.context() as context:
        context.setattr(progress, "write_atomic", commit_then_fail)
        with pytest.raises(
            progress.ProgressSidecarDurabilityError,
            match="injected committed write failure",
        ):
            _ = limiter.publish(candidate)
        assert limiter.publish(candidate) is None
    assert calls == ["committed"]


def test_progress_write_limiter_retries_prepublication_failure(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A prepublication failure does not consume the routine write window."""
    candidate = _sidecar(tmp_path)
    destination = Path(candidate.progress_path)
    failure_message = "injected prepublication failure"
    expected_attempts = 2
    attempts = 0

    def fail_before_commit(sidecar: progress.ProgressSidecar) -> Path:
        nonlocal attempts
        del sidecar
        attempts += 1
        if attempts == 1:
            raise progress.ProgressSidecarError(failure_message)
        return destination

    limiter = progress.ProgressWriteLimiter.start(
        10,
        clock=SequenceClock([20, 20, 21, 21]),
    )
    with monkeypatch.context() as context:
        context.setattr(progress, "write_atomic", fail_before_commit)
        with pytest.raises(ERROR, match=failure_message):
            _ = limiter.publish(candidate)
        assert limiter.publish(candidate) == destination
    assert attempts == expected_attempts


@pytest.mark.parametrize("receipt_kind", ["text", "wrong-path", "foreign-path"])
@pytest.mark.parametrize("committed_failure", [False, True])
def test_progress_limiter_rejects_false_committed_path_receipt(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    *,
    receipt_kind: str,
    committed_failure: bool,
) -> None:
    """A false writer receipt cannot consume the limiter's next real write."""
    candidate = _sidecar(tmp_path)
    expected = Path(candidate.progress_path)

    class ForeignPath(type(expected)):
        @override
        def __eq__(self, other: object) -> bool:
            del other
            pytest.fail("foreign path equality hook executed")

    forged = {
        "text": str(expected),
        "wrong-path": tmp_path / "other.progress.json",
        "foreign-path": ForeignPath(str(expected)),
    }[receipt_kind]

    def fake_writer(sidecar: progress.ProgressSidecar) -> Path:
        assert sidecar is candidate
        if committed_failure:
            raise progress.ProgressSidecarDurabilityError(
                "injected false committed path", cast("Path", forged)
            )
        return cast("Path", forged)

    limiter = progress.ProgressWriteLimiter.start(
        10, clock=SequenceClock([100, 100, 101, 102])
    )
    with monkeypatch.context() as context:
        context.setattr(progress, "write_atomic", fake_writer)
        with pytest.raises(ERROR, match="committed path") as captured:
            _ = limiter.publish(candidate)
    if committed_failure:
        assert (
            type(captured.value.__cause__)
            is progress.ProgressSidecarDurabilityError
        )
    assert not expected.exists()
    assert limiter.publish(candidate) == expected
    assert progress.read(expected) == candidate


def test_progress_write_limiter_fails_closed_on_invalid_timing(
    tmp_path: Path,
) -> None:
    """Cadence configuration and monotonic samples reject invalid values."""
    for interval in (0, -1, True):
        with pytest.raises(ERROR, match="positive integer"):
            _ = progress.ProgressWriteLimiter.start(
                cast("int", interval),
                clock=SequenceClock([0]),
            )

    candidate = _sidecar(tmp_path)
    limiter = progress.ProgressWriteLimiter.start(
        10,
        clock=SequenceClock([100, 99]),
    )
    with pytest.raises(ERROR, match="monotonic clock moved backward"):
        _ = limiter.publish(candidate)

    corrupt_interval = progress.ProgressWriteLimiter(
        _clock=SequenceClock([0]),
        _minimum_interval_ns=0,
        _started_ns=0,
    )
    with pytest.raises(ERROR, match="positive integer"):
        _ = corrupt_interval.publish(candidate)

    corrupt_commit = progress.ProgressWriteLimiter(
        _clock=SequenceClock([10]),
        _minimum_interval_ns=10,
        _started_ns=10,
        _last_committed_write_ns=9,
        _last_committed_sidecar=candidate,
    )
    with pytest.raises(ERROR, match="precedes limiter start"):
        _ = corrupt_commit.publish(candidate)


def test_progress_limiter_rejects_orphan_committed_clock(
    tmp_path: Path,
) -> None:
    """A commit timestamp alone cannot suppress a new job's initial pointer."""
    limiter = progress.ProgressWriteLimiter(
        _clock=SequenceClock([101]),
        _minimum_interval_ns=1_000,
        _started_ns=100,
        _last_committed_write_ns=100,
        _last_observed_ns=100,
    )
    first = _sidecar(tmp_path)
    with pytest.raises(ERROR, match="last committed sidecar"):
        _ = limiter.publish(first)
    assert not Path(first.progress_path).exists()


def test_progress_limiter_rejects_invalid_cached_sidecar_before_writing(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A forged cached record cannot silently authorize a fresh publication."""
    valid = _sidecar(tmp_path)
    destination = Path(valid.progress_path)
    published: list[Path] = []

    def publish(candidate: progress.ProgressSidecar) -> Path:
        del candidate
        published.append(destination)
        return destination

    with monkeypatch.context() as context:
        context.setattr(progress, "write_atomic", publish)
        for cached, diagnostic in (
            (
                replace(valid, schema="foreign-progress-v1"),
                "unsupported progress schema",
            ),
            (replace(valid, wall_elapsed_ns=1), "do not exactly partition"),
        ):
            limiter = progress.ProgressWriteLimiter(
                _clock=SequenceClock([101, 102]),
                _minimum_interval_ns=10,
                _started_ns=100,
                _last_committed_write_ns=100,
                _last_observed_ns=100,
                _last_committed_sidecar=cached,
            )
            with pytest.raises(ERROR, match=diagnostic):
                _ = limiter.publish(valid)
    assert published == []


def test_monotonic_timer_separates_every_scientific_phase() -> None:
    """Exclusive phases sum to wall time without UTC arithmetic."""
    clock = SequenceClock([100, 150, 170, 200, 230, 250, 290])
    timer = progress.ProgressTimer.start(clock=clock)
    assert timer.phase is progress.TimingPhase.ACTIVE
    _ = timer.switch(progress.TimingPhase.PAUSED)
    _ = timer.switch(progress.TimingPhase.VERIFICATION)
    _ = timer.switch(progress.TimingPhase.SERIALIZATION)
    _ = timer.switch(progress.TimingPhase.CHECKPOINT)
    _ = timer.switch(progress.TimingPhase.ACTIVE)
    timing = timer.snapshot()
    assert timing == progress.ProgressTiming(
        active_elapsed_ns=90,
        checkpoint_elapsed_ns=20,
        paused_elapsed_ns=20,
        serialization_elapsed_ns=30,
        verification_elapsed_ns=30,
        wall_elapsed_ns=190,
    )


def test_monotonic_timer_rejects_corrupt_direct_state() -> None:
    """Directly constructed timer state cannot masquerade as timing evidence."""
    foreign_phase = cast("progress.TimingPhase", cast("object", "foreign"))
    timer = progress.ProgressTimer(
        _clock=SequenceClock([100]),
        _phase=foreign_phase,
        _segment_started_ns=0,
        _started_ns=0,
    )
    with pytest.raises(ERROR, match="exact enum type"):
        _ = timer.snapshot()

    inconsistent = progress.ProgressTimer(
        _clock=SequenceClock([110]),
        _phase=progress.TimingPhase.ACTIVE,
        _segment_started_ns=100,
        _started_ns=90,
        _active_elapsed_ns=9,
    )
    with pytest.raises(ERROR, match="do not match closed elapsed time"):
        _ = inconsistent.snapshot()


def test_monotonic_timer_rejects_regression_between_snapshots() -> None:
    """Earlier same-segment clock reads cannot undo prior timing evidence."""
    started = 100
    first_sample = 180
    rollback = 160
    recovered = 200
    timer = progress.ProgressTimer.start(
        clock=SequenceClock([started, first_sample, rollback, recovered])
    )
    first = timer.snapshot()
    assert first.wall_elapsed_ns == first_sample - started
    with pytest.raises(ERROR, match="monotonic clock moved backward"):
        _ = timer.snapshot()
    assert timer.snapshot().wall_elapsed_ns == recovered - started


def test_monotonic_limiter_rejects_regression_between_suppressed_writes(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Even suppressed polls must observe nondecreasing clock samples."""
    sidecar = _sidecar(tmp_path)
    published: list[str] = []

    def publish(candidate: progress.ProgressSidecar) -> Path:
        del candidate
        published.append("published")
        return Path(sidecar.progress_path)

    limiter = progress.ProgressWriteLimiter.start(
        100, clock=SequenceClock([100, 100, 101, 180, 160, 201, 202])
    )
    with monkeypatch.context() as context:
        context.setattr(progress, "write_atomic", publish)
        assert limiter.publish(sidecar) == Path(sidecar.progress_path)
        assert limiter.publish(sidecar) is None
        with pytest.raises(ERROR, match="monotonic clock moved backward"):
            _ = limiter.publish(sidecar)
        assert limiter.publish(sidecar) == Path(sidecar.progress_path)
    assert published == ["published", "published"]


def test_monotonic_timer_rejects_regression_before_phase_transition() -> None:
    """A regressed switch cannot silently lower closed segment duration."""
    timer = progress.ProgressTimer.start(
        clock=SequenceClock([100, 170, 160, 180])
    )
    original = timer.snapshot()
    with pytest.raises(ERROR, match="monotonic clock moved backward"):
        _ = timer.switch(progress.TimingPhase.VERIFICATION)
    assert timer.phase is progress.TimingPhase.ACTIVE
    switched = timer.switch(progress.TimingPhase.VERIFICATION)
    assert switched.active_elapsed_ns > original.active_elapsed_ns
    assert switched.wall_elapsed_ns == switched.active_elapsed_ns


def test_monotonic_limiter_rejects_mandatory_publication_after_regression(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Mandatory terminal writes still obey prior monotonic observations."""
    completed = _sidecar(tmp_path, status=progress.ProgressStatus.COMPLETED)
    writes: list[Path] = []
    expected_writes = 3

    def publish(sidecar: progress.ProgressSidecar) -> Path:
        destination = Path(sidecar.progress_path)
        writes.append(destination)
        return destination

    limiter = progress.ProgressWriteLimiter.start(
        100, clock=SequenceClock([100, 100, 101, 180, 181, 160, 200, 201])
    )
    with monkeypatch.context() as context:
        context.setattr(progress, "write_atomic", publish)
        assert limiter.publish(completed) == Path(completed.progress_path)
        assert limiter.publish(completed) == Path(completed.progress_path)
        with pytest.raises(ERROR, match="monotonic clock moved backward"):
            _ = limiter.publish(completed)
        assert limiter.publish(completed) == Path(completed.progress_path)
    assert len(writes) == expected_writes


def test_timer_rejects_missing_accepted_clock_history() -> None:
    """Resetting an accepted sample cannot excuse a backward timer reading."""
    timer = progress.ProgressTimer.start(
        clock=SequenceClock([100, 180, 160]),
    )
    expected_elapsed_ns = 80
    assert timer.snapshot().wall_elapsed_ns == expected_elapsed_ns
    observation_field = "_last_observed_ns"
    setattr(timer, observation_field, None)
    with pytest.raises(ERROR, match="last observation is missing"):
        _ = timer.snapshot()


def test_limiter_rejects_missing_accepted_clock_history(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A suppressed write cannot lose the observation guarding later polls."""
    candidate = _sidecar(tmp_path)
    destination = Path(candidate.progress_path)
    published: list[Path] = []

    def publish(sidecar: progress.ProgressSidecar) -> Path:
        del sidecar
        published.append(destination)
        return destination

    limiter = progress.ProgressWriteLimiter.start(
        100, clock=SequenceClock([100, 100, 101, 180, 160])
    )
    with monkeypatch.context() as context:
        context.setattr(progress, "write_atomic", publish)
        assert limiter.publish(candidate) == destination
        assert limiter.publish(candidate) is None
        observation_field = "_last_observed_ns"
        setattr(limiter, observation_field, None)
        with pytest.raises(ERROR, match="last observation is missing"):
            _ = limiter.publish(candidate)
    assert published == [destination]


def test_monotonic_observation_floor_accepts_huge_clock_values(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Clock history tracks integer order without decimal-rendering limits."""
    host_limit = sys.get_int_max_str_digits()
    huge = cast("int", 10 ** max(host_limit, 640))
    delta = 7
    timer = progress.ProgressTimer.start(
        clock=SequenceClock([huge, huge + delta, huge + delta])
    )
    assert timer.snapshot().wall_elapsed_ns == delta
    switched = timer.switch(progress.TimingPhase.CHECKPOINT)
    assert switched.wall_elapsed_ns == delta

    candidate = _sidecar(tmp_path)
    destination = Path(candidate.progress_path)
    published: list[Path] = []

    def fake_publication(sidecar: progress.ProgressSidecar) -> Path:
        del sidecar
        published.append(destination)
        return destination

    limiter = progress.ProgressWriteLimiter.start(
        10, clock=SequenceClock([huge, huge, huge + 1, huge + 3])
    )
    with monkeypatch.context() as context:
        context.setattr(progress, "write_atomic", fake_publication)
        assert limiter.publish(candidate) == destination
        assert limiter.publish(candidate) is None
    assert published == [destination]


def test_direct_observation_state_cannot_precede_clock_anchors(
    tmp_path: Path,
) -> None:
    """Foreign constructor state cannot forge an earlier accepted sample."""
    timer = progress.ProgressTimer(
        _clock=SequenceClock([200]),
        _phase=progress.TimingPhase.ACTIVE,
        _segment_started_ns=150,
        _started_ns=100,
        _active_elapsed_ns=50,
        _last_observed_ns=149,
    )
    with pytest.raises(ERROR, match="last observation precedes"):
        _ = timer.snapshot()

    limiter = progress.ProgressWriteLimiter(
        _clock=SequenceClock([200]),
        _minimum_interval_ns=10,
        _started_ns=100,
        _last_committed_write_ns=160,
        _last_observed_ns=159,
        _last_committed_sidecar=_sidecar(tmp_path),
    )
    with pytest.raises(ERROR, match="last observation precedes"):
        _ = limiter.publish(_sidecar(tmp_path))


def test_monotonic_timer_contains_foreign_clock_failures() -> None:
    """Foreign or failing clocks stay inside the sidecar error boundary."""
    with pytest.raises(ERROR, match="clock must be callable"):
        _ = progress.ProgressTimer.start(
            clock=cast("Callable[[], int]", object())
        )

    def fail_clock() -> int:
        message = "synthetic clock failure"
        raise RuntimeError(message)

    with pytest.raises(ERROR, match="monotonic clock failed"):
        _ = progress.ProgressTimer.start(clock=fail_clock)

    direct = progress.ProgressTimer(
        _clock=cast("Callable[[], int]", object()),
        _phase=progress.TimingPhase.ACTIVE,
        _segment_started_ns=0,
        _started_ns=0,
    )
    with pytest.raises(ERROR, match="clock must be callable"):
        _ = direct.snapshot()


def test_foreign_clock_and_follow_wait_formatters_cannot_mask_failures(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Callback errors are classified without invoking foreign __str__."""

    class HostileCallbackError(RuntimeError):
        @override
        def __str__(self) -> str:
            raise AssertionError("foreign callback formatter invoked")

    failure = HostileCallbackError("untrusted callback message")

    def fail_clock() -> int:
        raise failure

    with pytest.raises(ERROR, match="monotonic clock failed") as caught:
        _ = progress.ProgressTimer.start(clock=fail_clock)
    assert (
        caught.value.__context__ is failure or caught.value.__cause__ is failure
    )

    path = progress.write_atomic(_sidecar(tmp_path))

    def fail_wait(_interval: float) -> None:
        raise failure

    follow = cast("Callable[..., int]", vars(progress)["_follow_path"])
    assert follow(path, wait=fail_wait) == 1
    captured = capsys.readouterr()
    assert captured.out == progress.render_summary(_sidecar(tmp_path))
    assert FOLLOW_FAILED_PREFIX in captured.err
    assert "progress follow wait failed" in captured.err


def test_builtin_clock_exception_with_hostile_argument_is_typed() -> None:
    """Native exception wrappers do not authorize foreign argument hooks."""

    class HostileArgument:
        @override
        def __str__(self) -> str:
            raise AssertionError("hostile callback error argument formatted")

    failure = RuntimeError(HostileArgument())

    def fail_clock() -> int:
        raise failure

    with pytest.raises(
        ERROR, match="monotonic clock failed: RuntimeError"
    ) as caught:
        _ = progress.ProgressTimer.start(clock=fail_clock)
    assert (
        caught.value.__context__ is failure or caught.value.__cause__ is failure
    )


def test_monotonic_timer_rejects_invalid_phases_and_clock_samples() -> None:
    """Invalid phases or clocks fail before corrupting elapsed-time evidence."""
    with pytest.raises(ERROR, match="exact enum type"):
        _ = progress.ProgressTimer.start(
            phase=cast("progress.TimingPhase", cast("object", "active"))
        )
    with pytest.raises(ERROR, match="non-negative integer"):
        _ = progress.ProgressTimer.start(clock=SequenceClock([-1]))
    with pytest.raises(ERROR, match="non-negative integer"):
        _ = progress.ProgressTimer.start(
            clock=cast("SequenceClock", lambda: True)
        )

    timer = progress.ProgressTimer.start(clock=SequenceClock([100, 99]))
    with pytest.raises(ERROR, match="exact enum type"):
        _ = timer.switch(cast("progress.TimingPhase", cast("object", "paused")))
    with pytest.raises(ERROR, match="moved backward"):
        _ = timer.snapshot()


class _HostilePrimaryNoteError(progress.ProgressSidecarError):
    """Foreign primary exception must not control secondary cleanup logging."""

    @override
    def add_note(self, note: str) -> None:
        del note
        raise AssertionError("foreign primary add_note was invoked")


def test_unadmitted_temporary_cleanup_bypasses_primary_add_note_override(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A secondary descriptor-close fault never replaces staging rejection."""
    path = tmp_path / "staging.tmp"
    descriptor = os.open(path, os.O_CREAT | os.O_EXCL | os.O_RDWR, 0o600)
    original_close = os.close
    closed: list[int] = []
    failure = _HostilePrimaryNoteError("original staging rejection")

    def close_with_error(fd: int) -> None:
        original_close(fd)
        closed.append(fd)
        raise OSError("secondary descriptor close error")

    helper = cast(
        "Callable[[int, BaseException], None]",
        vars(progress)["_close_unadmitted_temporary"],
    )
    with monkeypatch.context() as context:
        context.setattr(os, "close", close_with_error)
        helper(descriptor, failure)
    assert closed == [descriptor]
    assert failure.__notes__ == [
        (
            "progress temporary cleanup also failed: secondary "
            "descriptor close error"
        )
    ]
    with pytest.raises(OSError, check=lambda error: error.errno == errno.EBADF):
        _ = os.fstat(descriptor)


def test_read_descriptor_cleanup_bypasses_primary_add_note_override(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Foreign stream construction failures retain causes despite close."""
    destination = progress.write_atomic(_sidecar(tmp_path))
    failure = _HostilePrimaryNoteError("original reader construction rejection")
    original_close = os.close

    def fail_stream(_descriptor: int, _mode: str, *, closefd: bool) -> None:
        assert closefd
        raise failure

    def close_with_error(descriptor: int) -> None:
        original_close(descriptor)
        raise OSError("secondary reader descriptor close failure")

    with monkeypatch.context() as context:
        context.setattr(progress, "FileIO", fail_stream)
        context.setattr(os, "close", close_with_error)
        with pytest.raises(
            ERROR, match="original reader construction"
        ) as caught:
            _ = progress.read(destination)
    assert caught.value is failure
    assert failure.__notes__ == [
        (
            "read descriptor cleanup also failed: secondary reader "
            "descriptor close failure"
        )
    ]


def test_mutable_cleanup_preserves_foreign_primary_add_note_override(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A secondary unlink error never conceals the original write error."""
    temporary = tmp_path / "owned-temporary.tmp"
    _ = temporary.write_bytes(b"staged")
    snapshot = temporary.stat()
    identity = (snapshot.st_dev, snapshot.st_ino)
    failure = _HostilePrimaryNoteError("original mutable publication rejected")
    actual_unlink = Path.unlink

    def fail_unlink(path: Path, *, missing_ok: bool = False) -> None:
        if path == temporary:
            raise OSError("secondary temporary unlink failure")
        actual_unlink(path, missing_ok=missing_ok)

    helper = cast(
        "Callable[..., None]", vars(progress)["_cleanup_mutable_temporary"]
    )
    with monkeypatch.context() as context:
        context.setattr(Path, "unlink", fail_unlink)
        try:
            raise failure
        except progress.ProgressSidecarError:
            helper(temporary, replaced=False, identity=identity)
    assert temporary.exists()
    assert failure.__notes__ == [
        (
            "mutable temporary cleanup also failed: secondary temporary "
            "unlink failure"
        )
    ]


@pytest.mark.skipif(os.name != "posix", reason="POSIX flock receipt contract")
@pytest.mark.parametrize(
    "receipt", [False, True, 0], ids=["false", "true", "zero"]
)
def test_writer_lock_rejects_noncanonical_acquisition_receipt(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    receipt: object,
) -> None:
    """A forged flock success cannot enter the unprotected writer body."""
    candidate = _sidecar(tmp_path)
    real_module = import_module("fcntl")

    class ForgedLockModule:
        LOCK_EX: int = cast("int", vars(real_module)["LOCK_EX"])
        LOCK_UN: int = cast("int", vars(real_module)["LOCK_UN"])

        @staticmethod
        def flock(descriptor: int, operation: int) -> object:
            del descriptor
            if operation == ForgedLockModule.LOCK_EX:
                return receipt
            assert operation == ForgedLockModule.LOCK_UN
            return None

    def fake_import(name: str) -> object:
        assert name == "fcntl"
        return ForgedLockModule

    with monkeypatch.context() as context:
        context.setattr(progress, "import_module", fake_import)
        with pytest.raises(ERROR, match=r"writer lock.*acquisition receipt"):
            _ = progress.write_atomic(candidate)
    assert not Path(candidate.progress_path).exists()


@pytest.mark.skipif(os.name != "posix", reason="POSIX flock receipt contract")
def test_writer_lock_rejects_noncanonical_release_receipt_after_commit(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """An untrusted release result cannot certify lock teardown success."""
    candidate = _sidecar(tmp_path)
    destination = Path(candidate.progress_path)
    real_module = import_module("fcntl")
    real_flock = cast("Callable[[int, int], None]", vars(real_module)["flock"])

    class ForgedReleaseModule:
        LOCK_EX: int = cast("int", vars(real_module)["LOCK_EX"])
        LOCK_UN: int = cast("int", vars(real_module)["LOCK_UN"])

        @staticmethod
        def flock(descriptor: int, operation: int) -> object:
            real_flock(descriptor, operation)
            if operation == ForgedReleaseModule.LOCK_UN:
                return False
            return None

    def fake_import(name: str) -> object:
        assert name == "fcntl"
        return ForgedReleaseModule

    with monkeypatch.context() as context:
        context.setattr(progress, "import_module", fake_import)
        with pytest.raises(
            progress.ProgressSidecarCommittedError,
            match="writer lock cleanup failed",
        ) as caught:
            _ = progress.write_atomic(candidate)
    assert caught.value.published_path == destination
    assert progress.read(destination) == candidate


@pytest.mark.parametrize("receipt", [False, True, 0, "closed"])
def test_writer_lock_rejects_noncanonical_stream_close_receipt_after_commit(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    receipt: object,
) -> None:
    """A false stream-close success cannot certify committed lock teardown."""
    candidate = _sidecar(tmp_path)
    destination = Path(candidate.progress_path)
    real_open = cast(
        "Callable[[Path], BinaryIO]", vars(progress)["_open_writer_lock_stream"]
    )
    closed: list[object] = []

    class ForgedCloseStream:
        def __init__(self, stream: BinaryIO) -> None:
            self.stream: BinaryIO = stream

        def fileno(self) -> int:
            return self.stream.fileno()

        def seek(self, offset: int, whence: int = 0) -> int:
            return self.stream.seek(offset, whence)

        def close(self) -> object:
            self.stream.close()
            closed.append(receipt)
            return receipt

    def forged_open(path: Path) -> ForgedCloseStream:
        return ForgedCloseStream(real_open(path))

    with monkeypatch.context() as context:
        context.setattr(progress, "_open_writer_lock_stream", forged_open)
        with pytest.raises(
            progress.ProgressSidecarCommittedError,
            match=r"writer lock cleanup failed: .*close receipt",
        ) as caught:
            _ = progress.write_atomic(candidate)
    assert closed == [receipt]
    assert caught.value.published_path == destination
    assert progress.read(destination) == candidate


def test_writer_lock_forged_close_receipt_stays_secondary_to_body_failure() -> (
    None
):
    """False close receipts are diagnostic, not replacements for body faults."""
    helper = cast(
        "Callable[[object], None]",
        vars(progress)["_close_writer_lock_preserving_primary"],
    )
    primary = progress.ProgressSidecarError("injected writer body failure")

    class ForgedCloseStream:
        @staticmethod
        def close() -> bool:
            return False

    try:
        raise primary
    except progress.ProgressSidecarError:
        helper(ForgedCloseStream())

    close_message = "progress writer lock close receipt must be None"
    assert getattr(primary, "__notes__", None) == [
        f"writer lock close also failed: {close_message}"
    ]


@pytest.mark.parametrize("member", ["pointer", "checkpoint"])
@pytest.mark.parametrize("receipt", [False, True, 0, "closed"])
def test_payload_close_rejects_noncanonical_receipt_before_publication(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    member: str,
    receipt: object,
) -> None:
    """A deceptive post-fsync close result cannot publish a durable member."""
    checkpoint = b"immutable-payload"
    candidate = _sidecar(tmp_path)
    if member == "checkpoint":
        candidate = _checkpointed(
            candidate, checkpoint=checkpoint, partial=None
        )
    opened: list[int] = []
    closed: list[int] = []

    class ForgedCloseStream:
        def __init__(self, descriptor: int) -> None:
            self.descriptor: int = descriptor

        def write(self, payload: bytes) -> int:
            return os.write(self.descriptor, payload)

        @staticmethod
        def flush() -> None:
            return None

        def fileno(self) -> int:
            return self.descriptor

        def close(self) -> object:
            os.close(self.descriptor)
            closed.append(self.descriptor)
            return receipt

    def forged_fdopen(descriptor: int, mode: str) -> ForgedCloseStream:
        assert mode == "wb"
        opened.append(descriptor)
        return ForgedCloseStream(descriptor)

    with monkeypatch.context() as context:
        context.setattr(os, "fdopen", forged_fdopen)
        if member == "checkpoint":
            with pytest.raises(ERROR, match="payload close receipt"):
                _ = progress.write_checkpoint_generation(candidate, checkpoint)
        else:
            with pytest.raises(ERROR, match="payload close receipt"):
                _ = progress.write_atomic(candidate)

    assert len(opened) == 1
    assert closed == opened
    with pytest.raises(OSError, match="Bad file descriptor"):
        _ = os.fstat(opened[0])
    assert not Path(candidate.progress_path).exists()
    if candidate.checkpoint_path is not None:
        assert not Path(candidate.checkpoint_path).exists()


def test_payload_forged_close_receipt_keeps_primary_write_failure(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A false cleanup completion cannot replace the original write error."""
    target = tmp_path / "unpublished-payload"
    descriptor = os.open(target, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    writer = cast(
        "Callable[[int, bytes], None]",
        vars(progress)["_write_payload_descriptor"],
    )

    class ForgedCloseStream:
        @staticmethod
        def write(payload: bytes) -> int:
            del payload
            raise OSError("injected primary payload write failure")

        def close(self) -> bool:
            os.close(descriptor)
            return False

    def forged_fdopen(observed: int, mode: str) -> ForgedCloseStream:
        assert (observed, mode) == (descriptor, "wb")
        return ForgedCloseStream()

    with monkeypatch.context() as context:
        context.setattr(os, "fdopen", forged_fdopen)
        with pytest.raises(OSError, match="primary payload write") as caught:
            writer(descriptor, b"not-published")
    close_message = "progress payload close receipt must be None"
    assert getattr(caught.value, "__notes__", None) == [
        f"payload descriptor close also failed: {close_message}"
    ]
    with pytest.raises(OSError, match="Bad file descriptor"):
        _ = os.fstat(descriptor)


@pytest.mark.parametrize("member", ["pointer", "checkpoint"])
@pytest.mark.parametrize(
    "receipt", [False, True, 0], ids=["false", "true", "zero"]
)
def test_noncanonical_payload_sync_receipt_rejects_publication(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    member: str,
    receipt: object,
) -> None:
    """A forged regular-file fsync completion cannot publish payload bytes."""
    candidate = _sidecar(tmp_path)
    checkpoint = b"durable-checkpoint"
    destination = Path(candidate.progress_path)
    original_fsync = os.fsync

    def forge_regular_sync(descriptor: int) -> object:
        if stat.S_ISREG(os.fstat(descriptor).st_mode):
            return receipt
        return original_fsync(descriptor)

    with monkeypatch.context() as context:
        context.setattr(os, "fsync", forge_regular_sync)
        if member == "pointer":
            with pytest.raises(ERROR, match=r"file sync.*completion receipt"):
                _ = progress.write_atomic(candidate)
        else:
            checkpointed = _checkpointed(
                candidate, checkpoint=checkpoint, partial=None
            )
            with pytest.raises(ERROR, match=r"file sync.*completion receipt"):
                _ = progress.write_checkpoint_generation(
                    checkpointed, checkpoint
                )

    assert not destination.exists()
    assert not tuple(tmp_path.glob("*.checkpoint.*"))


@pytest.mark.skipif(os.name != "posix", reason="directory fsync is POSIX-only")
@pytest.mark.parametrize("member", ["pointer", "checkpoint"])
def test_noncanonical_directory_sync_receipt_preserves_committed_path(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    member: str,
) -> None:
    """An unproven directory fsync is not a successful durable publication."""
    candidate = _sidecar(tmp_path)
    checkpoint = b"durable-checkpoint"
    destination = Path(candidate.progress_path)
    original_fsync = os.fsync

    def forge_directory_sync(descriptor: int) -> object:
        if stat.S_ISDIR(os.fstat(descriptor).st_mode):
            return False
        return original_fsync(descriptor)

    with monkeypatch.context() as context:
        context.setattr(os, "fsync", forge_directory_sync)
        if member == "pointer":
            with pytest.raises(
                progress.ProgressSidecarDurabilityError,
                match="durability confirmation failed",
            ) as caught:
                _ = progress.write_atomic(candidate)
        else:
            checkpointed = _checkpointed(
                candidate, checkpoint=checkpoint, partial=None
            )
            with pytest.raises(
                progress.ProgressSidecarDurabilityError,
                match="durability confirmation failed",
            ) as caught:
                _ = progress.write_checkpoint_generation(
                    checkpointed, checkpoint
                )

    if member == "pointer":
        assert caught.value.published_path == destination
        assert progress.read(destination) == candidate
    else:
        assert caught.value.published_path == progress.checkpoint_path(
            candidate.output_path, 1
        )
        assert caught.value.published_path.read_bytes() == checkpoint
        assert not destination.exists()


@pytest.mark.parametrize("phase", ["acquire", "release"])
@pytest.mark.parametrize(
    "receipt", [False, True, 1], ids=["false", "true", "one"]
)
def test_windows_writer_lock_rejects_noncanonical_seek_receipt(
    monkeypatch: pytest.MonkeyPatch,
    phase: str,
    receipt: object,
) -> None:
    """Windows byte-range locks require proof the seek selected byte zero."""
    lock_calls: list[tuple[int, int, int]] = []

    class LockModule:
        LK_LOCK: int = 1
        LK_UNLCK: int = 2

        @staticmethod
        def locking(fd: int, mode: int, count: int) -> None:
            lock_calls.append((fd, mode, count))

    class SeekStream:
        calls: int = 0

        @staticmethod
        def fileno() -> int:
            return 42

        def seek(self, target: int, whence: int = 0) -> object:
            assert (target, whence) == (0, 0)
            self.calls += 1
            if (phase == "acquire") == (self.calls == 1):
                return receipt
            return 0

    def fake_import(name: str) -> object:
        assert name == "msvcrt"
        return LockModule

    acquire = cast(
        "Callable[[object], Callable[[], None]]",
        vars(progress)["_acquire_writer_lock"],
    )
    with monkeypatch.context() as context:
        context.setattr(progress, "WINDOWS_PLATFORM", os.name)
        context.setattr(progress, "import_module", fake_import)
        if phase == "acquire":
            with pytest.raises(ERROR, match=r"writer lock.*seek receipt"):
                _ = acquire(SeekStream())
            assert lock_calls == []
        else:
            release = acquire(SeekStream())
            with pytest.raises(ERROR, match=r"writer lock.*seek receipt"):
                release()
            assert lock_calls == [(42, LockModule.LK_LOCK, 1)]


def test_windows_writer_lock_admits_native_zero_seek_and_none_lock(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Native Windows zero-position and lock receipts allow paired calls."""
    calls: list[tuple[int, int, int]] = []

    class LockModule:
        LK_LOCK: int = 1
        LK_UNLCK: int = 2

        @staticmethod
        def locking(fd: int, mode: int, count: int) -> None:
            calls.append((fd, mode, count))

    class SeekStream:
        @staticmethod
        def fileno() -> int:
            return 42

        @staticmethod
        def seek(target: int, whence: int = 0) -> int:
            assert (target, whence) == (0, 0)
            return 0

    def fake_import(name: str) -> object:
        assert name == "msvcrt"
        return LockModule

    acquire = cast(
        "Callable[[object], Callable[[], None]]",
        vars(progress)["_acquire_writer_lock"],
    )
    with monkeypatch.context() as context:
        context.setattr(progress, "WINDOWS_PLATFORM", os.name)
        context.setattr(progress, "import_module", fake_import)
        release = acquire(SeekStream())
        release()
    assert calls == [(42, 1, 1), (42, 2, 1)]


@pytest.mark.parametrize("phase", ["acquire", "release"])
@pytest.mark.parametrize(
    "receipt", [False, True, 0], ids=["false", "true", "zero"]
)
def test_windows_writer_lock_rejects_noncanonical_lock_receipt(
    monkeypatch: pytest.MonkeyPatch,
    phase: str,
    receipt: object,
) -> None:
    """Windows CRT byte-range locking must report native completion."""
    calls: list[int] = []

    class LockModule:
        LK_LOCK: int = 1
        LK_UNLCK: int = 2

        @staticmethod
        def locking(fd: int, mode: int, count: int) -> object:
            assert (fd, count) == (42, 1)
            calls.append(mode)
            if (phase == "acquire" and mode == 1) or (
                phase == "release" and mode == 2
            ):
                return receipt
            return None

    class SeekStream:
        @staticmethod
        def fileno() -> int:
            return 42

        @staticmethod
        def seek(target: int, whence: int = 0) -> int:
            assert (target, whence) == (0, 0)
            return 0

    def fake_import(name: str) -> object:
        assert name == "msvcrt"
        return LockModule

    acquire = cast(
        "Callable[[object], Callable[[], None]]",
        vars(progress)["_acquire_writer_lock"],
    )
    with monkeypatch.context() as context:
        context.setattr(progress, "WINDOWS_PLATFORM", os.name)
        context.setattr(progress, "import_module", fake_import)
        if phase == "acquire":
            with pytest.raises(ERROR, match="writer lock acquisition receipt"):
                _ = acquire(SeekStream())
            assert calls == [1]
        else:
            release = acquire(SeekStream())
            with pytest.raises(ERROR, match="writer lock release receipt"):
                release()
            assert calls == [1, 2]


@pytest.mark.parametrize(
    "receipt",
    [False, True, -1, "0", object(), 2**80],
    ids=["false", "true", "negative", "string", "foreign", "overflow"],
)
def test_writer_lock_rejects_foreign_descriptor_before_acquisition(
    monkeypatch: pytest.MonkeyPatch,
    receipt: object,
) -> None:
    """Only a native nonnegative descriptor may reach an OS lock primitive."""
    observed_seeks: list[int] = []

    class ForgedLockStream:
        @staticmethod
        def fileno() -> object:
            return receipt

        @staticmethod
        def seek(target: int, whence: int = 0) -> int:
            del whence
            observed_seeks.append(target)
            return 0

    def fail_import(module: str) -> None:
        pytest.fail(f"foreign descriptor reached lock module {module}")

    acquire = cast(
        "Callable[[object], object]", vars(progress)["_acquire_writer_lock"]
    )
    with monkeypatch.context() as context:
        context.setattr(progress, "import_module", fail_import)
        with pytest.raises(ERROR, match="writer lock descriptor"):
            _ = acquire(ForgedLockStream())
    assert not observed_seeks


@pytest.mark.parametrize(
    "receipt",
    [False, True, -1, "0", object(), 2**80],
    ids=["false", "true", "negative", "string", "foreign", "overflow"],
)
def test_writer_lock_rejects_foreign_descriptor_at_identity_recheck(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    receipt: object,
) -> None:
    """A fake post-lock descriptor cannot certify a native lock file."""
    lock_path = tmp_path / "writer.progress.json.lock"
    _ = lock_path.write_bytes(b"")
    stat_calls: list[object] = []

    class ForgedLockStream:
        @staticmethod
        def fileno() -> object:
            return receipt

    def forged_fstat(descriptor: object) -> os.stat_result:
        stat_calls.append(descriptor)
        return lock_path.stat(follow_symlinks=False)

    verify = cast(
        "Callable[[Path, object], None]",
        vars(progress)["_verify_acquired_writer_lock"],
    )
    with monkeypatch.context() as context:
        context.setattr(os, "fstat", forged_fstat)
        with pytest.raises(ERROR, match="writer lock descriptor"):
            verify(lock_path, ForgedLockStream())
    assert stat_calls == []


def test_writer_lock_rejects_forged_release_callback_completion_after_commit(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A release callback returning a false success keeps committed evidence."""
    candidate = _sidecar(tmp_path)
    destination = Path(candidate.progress_path)
    actual_acquire = cast(
        "Callable[[object], Callable[[], None]]",
        vars(progress)["_acquire_writer_lock"],
    )

    def acquire_false_release(stream: object) -> Callable[[], None]:
        genuine_release = actual_acquire(stream)

        def release() -> None:
            genuine_release()
            forged_receipt = False
            return cast("None", cast("object", forged_receipt))

        return release

    with monkeypatch.context() as context:
        context.setattr(progress, "_acquire_writer_lock", acquire_false_release)
        with pytest.raises(
            progress.ProgressSidecarCommittedError,
            match="writer lock cleanup failed",
        ) as caught:
            _ = progress.write_atomic(candidate)
    assert caught.value.published_path == destination
    assert progress.read(destination) == candidate


@pytest.mark.parametrize(
    "kind", [stat.S_IFDIR, stat.S_IFIFO], ids=["directory", "fifo"]
)
def test_writer_lock_rejects_nonregular_opened_native_receipt(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    kind: int,
) -> None:
    """A forged native stat mode cannot certify a lock on a special inode."""
    candidate = _sidecar(tmp_path)
    destination = Path(candidate.progress_path)
    actual_acquire = cast(
        "Callable[[object], Callable[[], None]]",
        vars(progress)["_acquire_writer_lock"],
    )
    actual_fstat = os.fstat
    lock_descriptor: int | None = None
    forged_count = 0

    def acquire_and_mark(stream: object) -> Callable[[], None]:
        nonlocal lock_descriptor
        release = actual_acquire(stream)
        lock_descriptor = cast("BinaryIO", stream).fileno()
        return release

    def forge_opened_type(descriptor: int) -> os.stat_result:
        nonlocal forged_count
        actual = actual_fstat(descriptor)
        if descriptor != lock_descriptor:
            return actual
        forged_count += 1
        return _with_forged_native_stat_field(
            actual, "st_mode", kind | stat.S_IMODE(actual.st_mode)
        )

    with monkeypatch.context() as context:
        context.setattr(progress, "_acquire_writer_lock", acquire_and_mark)
        context.setattr(os, "fstat", forge_opened_type)
        with pytest.raises(ERROR, match=r"progress writer lock.*regular file"):
            _ = progress.write_atomic(candidate)
    assert forged_count > 0
    assert not destination.exists()


@pytest.mark.parametrize("member", ["pointer", "checkpoint"])
@pytest.mark.parametrize(
    "receipt", [False, True, 0], ids=["false", "true", "zero"]
)
def test_noncanonical_payload_flush_receipt_rejects_publication(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    member: str,
    receipt: object,
) -> None:
    """A forged raw payload flush cannot authorize a durable generation."""
    candidate = _sidecar(tmp_path)
    destination = Path(candidate.progress_path)
    checkpoint = b"checkpoint-with-a-flush"
    actual_fdopen = os.fdopen

    class ForgedFlushStream:
        def __init__(self, stream: BinaryIO) -> None:
            self.stream: BinaryIO = stream

        def write(self, payload: bytes) -> int:
            return self.stream.write(payload)

        def flush(self) -> object:
            self.stream.flush()
            return receipt

        def fileno(self) -> int:
            return self.stream.fileno()

        def close(self) -> None:
            self.stream.close()

    def forge_flush_stream(descriptor: int, mode: str) -> ForgedFlushStream:
        assert mode == "wb"
        return ForgedFlushStream(
            cast("BinaryIO", actual_fdopen(descriptor, mode))
        )

    with monkeypatch.context() as context:
        context.setattr(os, "fdopen", forge_flush_stream)
        if member == "pointer":
            with pytest.raises(ERROR, match=r"file flush.*completion receipt"):
                _ = progress.write_atomic(candidate)
        else:
            checkpointed = _checkpointed(
                candidate, checkpoint=checkpoint, partial=None
            )
            with pytest.raises(ERROR, match=r"file flush.*completion receipt"):
                _ = progress.write_checkpoint_generation(
                    checkpointed, checkpoint
                )
    assert not destination.exists()
    assert not tuple(tmp_path.glob("*.checkpoint.*"))


@pytest.mark.parametrize("member", ["pointer", "checkpoint"])
def test_payload_stream_rejects_sync_on_unrelated_descriptor(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    member: str,
) -> None:
    """Fsyncing a different file never proves the staged payload is durable."""
    candidate = _sidecar(tmp_path)
    destination = Path(candidate.progress_path)
    checkpoint = b"checkpoint-for-descriptor-binding"
    outsider = tmp_path / "unrelated-output.bin"
    _ = outsider.write_bytes(b"unrelated")
    outsider_fd = os.open(outsider, os.O_RDWR)
    real_fdopen = os.fdopen

    class MisboundOutputStream:
        def __init__(self, real_stream: BinaryIO) -> None:
            self.real_stream: BinaryIO = real_stream

        def write(self, payload: bytes) -> int:
            return self.real_stream.write(payload)

        def flush(self) -> None:
            self.real_stream.flush()

        @staticmethod
        def fileno() -> int:
            return outsider_fd

        def close(self) -> None:
            self.real_stream.close()

    def misbind(descriptor: int, mode: str) -> MisboundOutputStream:
        assert mode == "wb"
        return MisboundOutputStream(
            cast("BinaryIO", real_fdopen(descriptor, mode))
        )

    try:
        with monkeypatch.context() as context:
            context.setattr(os, "fdopen", misbind)
            if member == "pointer":
                with pytest.raises(
                    ERROR, match="payload stream descriptor changed"
                ):
                    _ = progress.write_atomic(candidate)
            else:
                checkpointed = _checkpointed(
                    candidate, checkpoint=checkpoint, partial=None
                )
                with pytest.raises(
                    ERROR, match="payload stream descriptor changed"
                ):
                    _ = progress.write_checkpoint_generation(
                        checkpointed, checkpoint
                    )
    finally:
        os.close(outsider_fd)

    assert outsider.read_bytes() == b"unrelated"
    assert not destination.exists()
    assert not tuple(tmp_path.glob("*.checkpoint.*"))


@pytest.mark.parametrize("kind", [TEMP_MUTABLE, TEMP_IMMUTABLE])
@pytest.mark.parametrize("site", ["open", "path-stat", "read", "close"])
@pytest.mark.parametrize("failure_type", [IndexError, OverflowError])
def test_staged_reader_unexpected_ordinary_fault_is_typed(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    kind: str,
    site: str,
    failure_type: type[Exception],
) -> None:
    """An ordinary host dependency fault cannot publish or escape untyped."""
    sidecar = _sidecar(tmp_path)
    destination = (
        Path(sidecar.progress_path)
        if kind == TEMP_MUTABLE
        else tmp_path / "checkpoint.bin"
    )
    message = "injected unexpected staged-reader fault"
    original_open = os.open
    original_close = os.close
    original_read = os.read
    original_stat = Path.stat
    staged_readers: set[int] = set()
    injected = False

    def tracked_open(path: Path, flags: int, mode: int = 0o777) -> int:
        nonlocal injected
        if (
            site == "open"
            and Path(path).name.endswith(".tmp")
            and not flags & os.O_CREAT
        ):
            injected = True
            raise failure_type(message)
        descriptor = original_open(path, flags, mode)
        if Path(path).name.endswith(".tmp") and not flags & os.O_CREAT:
            staged_readers.add(descriptor)
        return descriptor

    def tracked_stat(
        path: Path, *, follow_symlinks: bool = True
    ) -> os.stat_result:
        nonlocal injected
        if (
            site == "path-stat"
            and not injected
            and path.name.endswith(".tmp")
            and not follow_symlinks
        ):
            injected = True
            raise failure_type(message)
        return original_stat(path, follow_symlinks=follow_symlinks)

    def tracked_read(descriptor: int, requested: int) -> bytes:
        nonlocal injected
        if site == "read" and descriptor in staged_readers and not injected:
            injected = True
            raise failure_type(message)
        return original_read(descriptor, requested)

    def tracked_close(descriptor: int) -> None:
        nonlocal injected
        original_close(descriptor)
        if descriptor in staged_readers:
            staged_readers.remove(descriptor)
            if site == "close" and not injected:
                injected = True
                raise failure_type(message)

    expected = {
        "open": "progress temporary cannot be verified",
        "path-stat": "progress temporary identity cannot be verified",
        "read": "progress temporary verification failed",
        "close": "progress temporary descriptor close failed",
    }[site]
    with monkeypatch.context() as context:
        context.setattr(os, "open", tracked_open)
        context.setattr(os, "read", tracked_read)
        context.setattr(os, "close", tracked_close)
        context.setattr(Path, "stat", tracked_stat)
        with pytest.raises(ERROR, match=expected) as captured:
            _ = _publish_for_temporary_admission_test(
                kind, sidecar, destination
            )
    assert injected
    assert isinstance(captured.value.__cause__, failure_type)
    assert message in str(captured.value.__cause__)
    assert not staged_readers
    assert not destination.exists()
    assert not tuple(tmp_path.glob(f".{destination.name}.*.tmp"))


@pytest.mark.parametrize("kind", [TEMP_MUTABLE, TEMP_IMMUTABLE])
def test_staged_reader_unexpected_close_fault_preserves_primary(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    kind: str,
) -> None:
    """An unexpected close fault stays secondary to a typed read rejection."""
    sidecar = _sidecar(tmp_path)
    destination = (
        Path(sidecar.progress_path)
        if kind == TEMP_MUTABLE
        else tmp_path / "checkpoint.bin"
    )
    original_open = os.open
    original_close = os.close
    original_read = os.read
    staged_readers: set[int] = set()
    primary = IndexError("primary staged read fault")
    secondary = OverflowError("secondary staged close fault")

    def tracked_open(path: Path, flags: int, mode: int = 0o777) -> int:
        descriptor = original_open(path, flags, mode)
        if Path(path).name.endswith(".tmp") and not flags & os.O_CREAT:
            staged_readers.add(descriptor)
        return descriptor

    def failing_read(descriptor: int, requested: int) -> bytes:
        if descriptor in staged_readers:
            raise primary
        return original_read(descriptor, requested)

    def failing_close(descriptor: int) -> None:
        original_close(descriptor)
        if descriptor in staged_readers:
            staged_readers.remove(descriptor)
            raise secondary

    with monkeypatch.context() as context:
        context.setattr(os, "open", tracked_open)
        context.setattr(os, "read", failing_read)
        context.setattr(os, "close", failing_close)
        with pytest.raises(
            ERROR, match="progress temporary verification failed"
        ) as captured:
            _ = _publish_for_temporary_admission_test(
                kind, sidecar, destination
            )
    assert captured.value.__cause__ is primary
    assert getattr(captured.value, "__notes__", None) == [
        "progress temporary descriptor close also failed: OverflowError"
    ]
    assert not staged_readers
    assert not destination.exists()
    assert not tuple(tmp_path.glob(f".{destination.name}.*.tmp"))


@pytest.mark.parametrize(
    "member", [POINTER_READER_MEMBER, CHECKPOINT_READER_MEMBER]
)
@pytest.mark.parametrize("site", ["read", "close"])
@pytest.mark.parametrize("fault_type", [IndexError, OverflowError])
def test_durable_reader_unexpected_ordinary_stream_fault_is_typed(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    member: str,
    site: str,
    fault_type: type[Exception],
) -> None:
    """Unexpected raw reader faults reject a durable member with its cause."""
    checkpoint = b"durable-reader-checkpoint"
    sidecar = _checkpointed(
        _sidecar(tmp_path), checkpoint=checkpoint, partial=None
    )
    _ = progress.write_checkpoint_generation(sidecar, checkpoint)
    message = "injected ordinary reader dependency fault"
    opened: list[int] = []

    @final
    class FaultyReader:
        def __init__(self, descriptor: int) -> None:
            self.descriptor = descriptor

        def read(self, size: int = -1) -> bytes:
            if site == "read":
                raise fault_type(message)
            return os.read(self.descriptor, size)

        def close(self) -> None:
            os.close(self.descriptor)
            if site == "close":
                raise fault_type(message)

    def faulty_stream(
        descriptor: int, mode: str, *, closefd: bool
    ) -> FaultyReader:
        assert (mode, closefd) == ("rb", True)
        opened.append(descriptor)
        return FaultyReader(descriptor)

    expected = (
        "progress sidecar is unavailable"
        if member == POINTER_READER_MEMBER
        else "checkpoint payload is unavailable"
    )
    with monkeypatch.context() as context:
        context.setattr(progress, "FileIO", faulty_stream)
        with pytest.raises(ERROR, match=expected) as captured:
            _ = _read_selected_progress_member(sidecar, member)
    assert len(opened) == 1
    cause = captured.value.__cause__
    assert isinstance(cause, Exception)
    assert type(cause) is fault_type
    assert cause.args == (message,)
    with pytest.raises(OSError, match="Bad file descriptor"):
        _ = os.fstat(opened[0])
    assert progress.read(Path(sidecar.progress_path)) == sidecar
    assert progress.read_checkpoint_generation(sidecar) == (checkpoint, None)


@pytest.mark.parametrize(
    "member", [POINTER_READER_MEMBER, CHECKPOINT_READER_MEMBER]
)
def test_durable_reader_ordinary_close_fault_stays_secondary(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    member: str,
) -> None:
    """The original raw read fault survives an unexpected close failure."""
    checkpoint = b"durable-reader-checkpoint"
    sidecar = _checkpointed(
        _sidecar(tmp_path), checkpoint=checkpoint, partial=None
    )
    _ = progress.write_checkpoint_generation(sidecar, checkpoint)
    primary = IndexError("primary reader failure")
    secondary = OverflowError("secondary reader close failure")
    opened: list[int] = []

    @final
    class FaultyReader:
        def __init__(self, descriptor: int) -> None:
            self.descriptor = descriptor

        @staticmethod
        def read(size: int = -1) -> bytes:
            del size
            raise primary

        def close(self) -> None:
            os.close(self.descriptor)
            raise secondary

    def faulty_stream(
        descriptor: int, mode: str, *, closefd: bool
    ) -> FaultyReader:
        assert (mode, closefd) == ("rb", True)
        opened.append(descriptor)
        return FaultyReader(descriptor)

    with monkeypatch.context() as context:
        context.setattr(progress, "FileIO", faulty_stream)
        with pytest.raises(ERROR, match="unavailable") as captured:
            _ = _read_selected_progress_member(sidecar, member)
    assert len(opened) == 1
    assert captured.value.__cause__ is primary
    assert getattr(captured.value, "__notes__", None) == [
        "read stream close also failed: OverflowError"
    ]
    with pytest.raises(OSError, match="Bad file descriptor"):
        _ = os.fstat(opened[0])


@pytest.mark.parametrize(
    "member", [POINTER_READER_MEMBER, CHECKPOINT_READER_MEMBER]
)
def test_durable_reader_unexpected_raw_close_keeps_constructor_fault(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    member: str,
) -> None:
    """Raw descriptor cleanup cannot hide a failed read stream constructor."""
    checkpoint = b"durable-reader-checkpoint"
    sidecar = _checkpointed(
        _sidecar(tmp_path), checkpoint=checkpoint, partial=None
    )
    _ = progress.write_checkpoint_generation(sidecar, checkpoint)
    primary = IndexError("read stream constructor fault")
    secondary = OverflowError("raw descriptor close fault")
    actual_close = os.close
    opened: list[int] = []
    closed: list[int] = []

    def failing_stream(descriptor: int, mode: str, *, closefd: bool) -> None:
        assert (mode, closefd) == ("rb", True)
        opened.append(descriptor)
        raise primary

    def failing_close(descriptor: int) -> None:
        actual_close(descriptor)
        if descriptor in opened:
            closed.append(descriptor)
            raise secondary

    with monkeypatch.context() as context:
        context.setattr(progress, "FileIO", failing_stream)
        context.setattr(os, "close", failing_close)
        with pytest.raises(ERROR, match="unavailable") as captured:
            _ = _read_selected_progress_member(sidecar, member)
    assert len(opened) == 1
    assert closed == opened
    assert captured.value.__cause__ is primary
    assert getattr(captured.value, "__notes__", None) == [
        "read descriptor cleanup also failed: OverflowError"
    ]
    with pytest.raises(OSError, match="Bad file descriptor"):
        _ = os.fstat(opened[0])


@pytest.mark.parametrize("site", ["release", "close"])
@pytest.mark.parametrize("fault_type", [IndexError, OverflowError])
def test_unexpected_lock_cleanup_fault_preserves_durable_pointer(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    site: str,
    fault_type: type[Exception],
) -> None:
    """A committed pointer remains attributable after unusual lock teardown."""
    sidecar = _sidecar(tmp_path)
    destination = Path(sidecar.progress_path)
    original_release = cast(
        "Callable[[Callable[[], None]], None]",
        vars(progress)["_release_writer_lock"],
    )
    original_close = cast(
        "Callable[[object], None]", vars(progress)["_close_writer_lock_stream"]
    )
    failure = "injected unexpected committed lock cleanup fault"

    def failing_release(callback: Callable[[], None]) -> None:
        original_release(callback)
        raise fault_type(failure)

    def failing_close(stream: object) -> None:
        original_close(stream)
        raise fault_type(failure)

    with monkeypatch.context() as context:
        context.setattr(
            progress,
            "_release_writer_lock"
            if site == "release"
            else "_close_writer_lock_stream",
            failing_release if site == "release" else failing_close,
        )
        with pytest.raises(
            progress.ProgressSidecarCommittedError,
            match="committed durably but writer lock cleanup failed",
        ) as captured:
            _ = progress.write_atomic(sidecar)
    assert captured.value.published_path == destination
    assert type(captured.value.__cause__) is fault_type
    assert progress.read(destination) == sidecar


@pytest.mark.parametrize("site", ["release", "close"])
@pytest.mark.parametrize("fault_type", [IndexError, OverflowError])
def test_unexpected_lock_cleanup_fault_does_not_mask_body_error(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    site: str,
    fault_type: type[Exception],
) -> None:
    """Unknown ordinary lock cleanup errors stay secondary to body failures."""
    writer_lock = cast("WriterLock", vars(progress)["_writer_lock"])
    original_release = cast(
        "Callable[[Callable[[], None]], None]",
        vars(progress)["_release_writer_lock"],
    )
    original_close = cast(
        "Callable[[object], None]", vars(progress)["_close_writer_lock_stream"]
    )
    primary = progress.ProgressSidecarError("injected lock body rejection")
    secondary = fault_type("injected lock cleanup rejection")

    def failing_release(callback: Callable[[], None]) -> None:
        original_release(callback)
        raise secondary

    def failing_close(stream: object) -> None:
        original_close(stream)
        raise secondary

    with monkeypatch.context() as context:
        context.setattr(
            progress,
            "_release_writer_lock"
            if site == "release"
            else "_close_writer_lock_stream",
            failing_release if site == "release" else failing_close,
        )
        with (
            pytest.raises(ERROR, match="lock body rejection") as captured,
            writer_lock(tmp_path / PROGRESS_NAME),
        ):
            raise primary
    assert captured.value is primary
    assert getattr(primary, "__notes__", None) == [
        f"writer lock {site} also failed: {fault_type.__name__}"
    ]
    assert not (tmp_path / PROGRESS_NAME).exists()


@pytest.mark.parametrize("site", ["open", "acquire", "identity"])
@pytest.mark.parametrize("fault_type", [IndexError, OverflowError])
def test_unexpected_lock_admission_fault_rejects_before_pointer_commit(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    site: str,
    fault_type: type[Exception],
) -> None:
    """Unusual lock-open, acquisition, or inode faults never enter a write."""
    sidecar = _sidecar(tmp_path)
    failure = "injected unexpected lock admission fault"
    original_stat = Path.stat
    observed: list[str] = []

    def failing_open(lock_path: Path) -> None:
        del lock_path
        observed.append("open")
        raise fault_type(failure)

    def failing_acquire(stream: object) -> None:
        del stream
        observed.append("acquire")
        raise fault_type(failure)

    def failing_stat(
        path: Path, *, follow_symlinks: bool = True
    ) -> os.stat_result:
        if (
            site == "identity"
            and path.name.endswith(".lock")
            and not follow_symlinks
        ):
            observed.append("identity")
            raise fault_type(failure)
        return original_stat(path, follow_symlinks=follow_symlinks)

    with monkeypatch.context() as context:
        if site == "open":
            context.setattr(progress, "_open_regular_writer_lock", failing_open)
        elif site == "acquire":
            context.setattr(progress, "_acquire_writer_lock", failing_acquire)
        else:
            context.setattr(Path, "stat", failing_stat)
        with pytest.raises(ERROR, match="progress writer lock") as captured:
            _ = progress.write_atomic(sidecar)
    assert observed == [site]
    assert isinstance(captured.value.__cause__, fault_type)
    assert not Path(sidecar.progress_path).exists()


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="POSIX durability confirmation opens a directory descriptor",
)
@pytest.mark.parametrize("publication", ["pointer", "checkpoint"])
@pytest.mark.parametrize("site", ["open", "sync", "close", "post-sync-stat"])
@pytest.mark.parametrize("fault_type", [IndexError, OverflowError])
def test_unexpected_directory_durability_fault_keeps_published_path(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    publication: str,
    site: str,
    fault_type: type[Exception],
) -> None:
    """Unexpected directory dependency failure cannot erase commit evidence."""
    sidecar = _sidecar(tmp_path)
    payload = b"durable-generation"
    candidate = _checkpointed(sidecar, checkpoint=payload, partial=None)
    destination = (
        Path(sidecar.progress_path)
        if publication == "pointer"
        else Path(candidate.checkpoint_path or "")
    )
    failure = fault_type("injected directory durability fault")
    original_open = os.open
    original_fsync = os.fsync
    original_close = os.close
    original_stat = Path.stat
    directory_flag = cast("int", getattr(os, "O_DIRECTORY", 0))
    saw_sync = False
    injected = False
    parent_opens = 0
    parent_closes = 0

    def failing_open(path: Path, flags: int, mode: int = 0o777) -> int:
        nonlocal injected, parent_opens
        if Path(path) == tmp_path and flags & directory_flag:
            parent_opens += 1
            if site == DURABILITY_OPEN_SITE and (
                publication != POINTER_READER_MEMBER
                or parent_opens == DURABILITY_DIRECTORY_OPEN_COUNT
            ):
                injected = True
                raise failure
        return original_open(path, flags, mode)

    def failing_fsync(descriptor: int) -> None:
        nonlocal injected, saw_sync
        if stat.S_ISDIR(os.fstat(descriptor).st_mode):
            if site == "sync":
                injected = True
                raise failure
            result = original_fsync(descriptor)
            saw_sync = True
            return result
        return original_fsync(descriptor)

    def failing_close(descriptor: int) -> None:
        nonlocal injected, parent_closes
        directory = stat.S_ISDIR(os.fstat(descriptor).st_mode)
        result = original_close(descriptor)
        if directory:
            parent_closes += 1
            if site == DURABILITY_CLOSE_SITE and (
                publication != POINTER_READER_MEMBER
                or parent_closes == DURABILITY_DIRECTORY_OPEN_COUNT
            ):
                injected = True
                raise failure
        return result

    def failing_stat(
        path: Path, *, follow_symlinks: bool = True
    ) -> os.stat_result:
        nonlocal injected
        if (
            site == "post-sync-stat"
            and saw_sync
            and not injected
            and path == tmp_path
            and not follow_symlinks
        ):
            injected = True
            raise failure
        return original_stat(path, follow_symlinks=follow_symlinks)

    expected = (
        progress.ProgressSidecarCommittedError
        if site == "close"
        else progress.ProgressSidecarDurabilityError
    )
    with monkeypatch.context() as context:
        context.setattr(os, "open", failing_open)
        context.setattr(os, "fsync", failing_fsync)
        context.setattr(os, "close", failing_close)
        context.setattr(Path, "stat", failing_stat)
        if publication == "pointer":
            with pytest.raises(expected) as captured:
                _ = progress.write_atomic(sidecar)
        else:
            with pytest.raises(expected) as captured:
                _ = progress.write_checkpoint_generation(candidate, payload)
    assert injected
    assert captured.value.published_path == destination
    if site == "close":
        intermediate = captured.value.__cause__
        assert isinstance(intermediate, Exception)
        assert intermediate.__cause__ is failure
    else:
        assert captured.value.__cause__ is failure
    assert destination.is_file()
    assert not tuple(tmp_path.glob(f".{destination.name}.*.tmp"))
    if publication == "checkpoint":
        assert not Path(sidecar.progress_path).exists()


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM,
    reason="POSIX durability confirmation opens a directory descriptor",
)
@pytest.mark.parametrize("publication", ["pointer", "checkpoint"])
def test_unexpected_directory_close_fault_preserves_failed_sync(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    publication: str,
) -> None:
    """Sync uncertainty stays primary when directory close also misbehaves."""
    sidecar = _sidecar(tmp_path)
    payload = b"durable-generation"
    candidate = _checkpointed(sidecar, checkpoint=payload, partial=None)
    destination = (
        Path(sidecar.progress_path)
        if publication == "pointer"
        else Path(candidate.checkpoint_path or "")
    )
    primary = IndexError("primary directory fsync failure")
    secondary = OverflowError("secondary directory close failure")
    original_fsync = os.fsync
    original_close = os.close
    observed: list[str] = []
    parent_closes = 0

    def failing_fsync(descriptor: int) -> None:
        if stat.S_ISDIR(os.fstat(descriptor).st_mode):
            observed.append("sync")
            raise primary
        return original_fsync(descriptor)

    def failing_close(descriptor: int) -> None:
        nonlocal parent_closes
        directory = stat.S_ISDIR(os.fstat(descriptor).st_mode)
        result = original_close(descriptor)
        if directory:
            parent_closes += 1
            if (
                publication != POINTER_READER_MEMBER
                or parent_closes == DURABILITY_DIRECTORY_OPEN_COUNT
            ):
                observed.append("close")
                raise secondary
        return result

    with monkeypatch.context() as context:
        context.setattr(os, "fsync", failing_fsync)
        context.setattr(os, "close", failing_close)
        if publication == "pointer":
            with pytest.raises(
                progress.ProgressSidecarDurabilityError
            ) as captured:
                _ = progress.write_atomic(sidecar)
        else:
            with pytest.raises(
                progress.ProgressSidecarDurabilityError
            ) as captured:
                _ = progress.write_checkpoint_generation(candidate, payload)
    assert observed == ["sync", "close"]
    assert captured.value.published_path == destination
    assert captured.value.__cause__ is primary
    assert getattr(primary, "__notes__", None) == [
        "directory descriptor close also failed: OverflowError"
    ]
    assert destination.is_file()
    if publication == "checkpoint":
        assert not Path(sidecar.progress_path).exists()


@pytest.mark.parametrize("member", ["pointer", "checkpoint"])
@pytest.mark.parametrize("fault_type", [IndexError, OverflowError])
def test_unexpected_postcommit_identity_fault_preserves_member_path(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    member: str,
    fault_type: type[Exception],
) -> None:
    """Unknown final admission failures retain the exact durable artifact."""
    checkpoint = b"immutable-final-identity-state"
    sidecar = _sidecar(tmp_path)
    if member == "checkpoint":
        sidecar = _checkpointed(sidecar, checkpoint=checkpoint, partial=None)
    destination = (
        Path(sidecar.progress_path)
        if member == "pointer"
        else Path(sidecar.checkpoint_path or "")
    )
    fault = fault_type("injected postcommit identity failure")
    original_read = cast(
        "Callable[..., bytes]", vars(progress)["_read_regular_bytes"]
    )
    original_verify = cast(
        "Callable[[Path, tuple[int, int], bytes], None]",
        vars(progress)["_verify_written_temporary"],
    )
    injected = False

    def failing_committed_read(
        path: Path, context: str, **kwargs: object
    ) -> bytes:
        nonlocal injected
        if path == destination and context == "committed progress sidecar":
            injected = True
            raise fault
        return original_read(path, context, **kwargs)

    def failing_committed_verify(
        path: Path, identity: tuple[int, int], payload: bytes
    ) -> None:
        nonlocal injected
        if path == destination:
            injected = True
            raise fault
        original_verify(path, identity, payload)

    with monkeypatch.context() as context:
        if member == "pointer":
            context.setattr(
                progress, "_read_regular_bytes", failing_committed_read
            )
        else:
            context.setattr(
                progress, "_verify_written_temporary", failing_committed_verify
            )
        if member == "pointer":
            with pytest.raises(
                progress.ProgressSidecarCommittedError
            ) as captured:
                _ = progress.write_atomic(sidecar)
        else:
            with pytest.raises(
                progress.ProgressSidecarCommittedError
            ) as captured:
                _ = progress.write_checkpoint_generation(sidecar, checkpoint)
    assert injected
    assert captured.value.published_path == destination
    assert captured.value.__cause__ is fault
    assert destination.is_file()
    if member == "pointer":
        assert progress.read(destination) == sidecar
    else:
        assert destination.read_bytes() == checkpoint
        assert not Path(sidecar.progress_path).exists()
    assert not tuple(tmp_path.glob(f".{destination.name}.*.tmp"))


@pytest.mark.parametrize("fault_type", [IndexError, OverflowError])
def test_unexpected_immutable_temp_cleanup_retains_committed_generation(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    fault_type: type[Exception],
) -> None:
    """A durable checkpoint is not forgotten when staging unlink misbehaves."""
    checkpoint = b"committed-checkpoint-before-unlink"
    sidecar = _checkpointed(
        _sidecar(tmp_path), checkpoint=checkpoint, partial=None
    )
    destination = Path(sidecar.checkpoint_path or "")
    original_unlink = Path.unlink
    fault = fault_type("injected immutable staging unlink failure")
    triggered = False

    def failing_unlink(path: Path, *, missing_ok: bool = False) -> None:
        nonlocal triggered
        if path.name.endswith(".tmp"):
            triggered = True
            raise fault
        return original_unlink(path, missing_ok=missing_ok)

    with monkeypatch.context() as context:
        context.setattr(Path, "unlink", failing_unlink)
        with pytest.raises(progress.ProgressSidecarCommittedError) as captured:
            _ = progress.write_checkpoint_generation(sidecar, checkpoint)
    assert triggered
    assert captured.value.published_path == destination
    assert captured.value.__cause__ is fault
    assert destination.read_bytes() == checkpoint
    assert not Path(sidecar.progress_path).exists()
    assert progress.write_checkpoint_generation(sidecar, checkpoint) == Path(
        sidecar.progress_path
    )
    assert not tuple(tmp_path.glob(f".{destination.name}.*.tmp"))


@pytest.mark.parametrize("fault_type", [IndexError, OverflowError])
def test_unexpected_partial_file_sync_retains_committed_checkpoint(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    fault_type: type[Exception],
) -> None:
    """Second-member writer failures report the first durable generation."""
    checkpoint = b"first-immutable-generation"
    partial = b"second-immutable-member"
    sidecar = _checkpointed(
        _sidecar(tmp_path), checkpoint=checkpoint, partial=partial
    )
    checkpoint_path = Path(sidecar.checkpoint_path or "")
    partial_path = Path(sidecar.partial_path or "")
    original_sync = os.fsync
    regular_syncs = 0
    fault = fault_type("injected partial file sync failure")

    def failing_partial_sync(descriptor: int) -> None:
        nonlocal regular_syncs
        if stat.S_ISREG(os.fstat(descriptor).st_mode):
            regular_syncs += 1
            if regular_syncs == 2:
                raise fault
        return original_sync(descriptor)

    with monkeypatch.context() as context:
        context.setattr(os, "fsync", failing_partial_sync)
        with pytest.raises(progress.ProgressSidecarCommittedError) as captured:
            _ = progress.write_checkpoint_generation(
                sidecar, checkpoint, partial
            )
    assert regular_syncs == 2
    assert captured.value.published_path == checkpoint_path
    assert captured.value.__cause__ is fault
    assert checkpoint_path.read_bytes() == checkpoint
    assert not partial_path.exists()
    assert not Path(sidecar.progress_path).exists()


@pytest.mark.parametrize("with_partial", [False, True])
@pytest.mark.parametrize("fault_type", [IndexError, OverflowError])
def test_unexpected_pointer_writer_after_generations_retains_last_member(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    with_partial: bool,
    fault_type: type[Exception],
) -> None:
    """A pointer-stage rejection cannot discard previously durable members."""
    checkpoint = b"first-generation-verified"
    partial = b"partial-generation-verified" if with_partial else None
    sidecar = _checkpointed(
        _sidecar(tmp_path), checkpoint=checkpoint, partial=partial
    )
    last_member = Path(
        (sidecar.partial_path or "")
        if with_partial
        else (sidecar.checkpoint_path or "")
    )
    fault = fault_type("injected pointer publication failure")

    def reject_pointer(candidate: progress.ProgressSidecar) -> None:
        assert candidate == sidecar
        raise fault

    with monkeypatch.context() as context:
        context.setattr(progress, "write_atomic", reject_pointer)
        with pytest.raises(progress.ProgressSidecarCommittedError) as captured:
            _ = progress.write_checkpoint_generation(
                sidecar, checkpoint, partial
            )
    assert captured.value.published_path == last_member
    assert captured.value.__cause__ is fault
    assert last_member.read_bytes() == (partial if with_partial else checkpoint)
    assert not Path(sidecar.progress_path).exists()


@pytest.mark.parametrize("fault_type", [IndexError, OverflowError])
def test_unexpected_immutable_postlink_probe_keeps_published_member(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    fault_type: type[Exception],
) -> None:
    """Unverified postlink inode admission must report a committed member."""
    checkpoint = b"postlink-immutable-checkpoint"
    sidecar = _checkpointed(
        _sidecar(tmp_path), checkpoint=checkpoint, partial=None
    )
    destination = Path(sidecar.checkpoint_path or "")
    original_stat = Path.stat
    fault = fault_type("injected immediate postlink stat failure")
    triggered = False

    def failing_stat(
        path: Path, *, follow_symlinks: bool = True
    ) -> os.stat_result:
        nonlocal triggered
        if path == destination and not follow_symlinks and not triggered:
            triggered = True
            raise fault
        return original_stat(path, follow_symlinks=follow_symlinks)

    with monkeypatch.context() as context:
        context.setattr(Path, "stat", failing_stat)
        with pytest.raises(progress.ProgressSidecarCommittedError) as captured:
            _ = progress.write_checkpoint_generation(sidecar, checkpoint)
    assert triggered
    assert captured.value.published_path == destination
    assert captured.value.__cause__ is fault
    assert destination.read_bytes() == checkpoint
    assert not Path(sidecar.progress_path).exists()


@pytest.mark.parametrize("publication", ["pointer", "checkpoint"])
@pytest.mark.parametrize("fault_type", [IndexError, OverflowError])
@pytest.mark.parametrize("close_fault", [False, True])
def test_unexpected_fresh_temporary_descriptor_fault_closes_raw_fd(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    publication: str,
    fault_type: type[Exception],
    close_fault: bool,
) -> None:
    """An untrusted mkstemp fstat fault cannot leak a newly owned raw fd."""
    checkpoint = b"staging-not-published"
    sidecar = _sidecar(tmp_path)
    if publication == "checkpoint":
        sidecar = _checkpointed(sidecar, checkpoint=checkpoint, partial=None)
    original_mkstemp = cast("Callable[..., tuple[int, str]]", tempfile.mkstemp)
    original_fstat = os.fstat
    original_close = os.close
    staged_descriptors: list[int] = []
    staged_names: list[Path] = []
    closed: list[int] = []
    source = fault_type("fresh temporary descriptor metadata fault")
    secondary = OverflowError("secondary raw descriptor cleanup fault")

    def tracked_mkstemp(**kwargs: object) -> tuple[int, str]:
        descriptor, name = original_mkstemp(**kwargs)
        staged_descriptors.append(descriptor)
        staged_names.append(Path(name))
        return descriptor, name

    def failing_fstat(descriptor: int) -> os.stat_result:
        if descriptor in staged_descriptors:
            raise source
        return original_fstat(descriptor)

    def tracked_close(descriptor: int) -> None:
        result = original_close(descriptor)
        if descriptor in staged_descriptors:
            closed.append(descriptor)
            if close_fault:
                raise secondary
        return result

    with monkeypatch.context() as context:
        context.setattr(tempfile, "mkstemp", tracked_mkstemp)
        context.setattr(os, "fstat", failing_fstat)
        context.setattr(os, "close", tracked_close)
        if publication == "pointer":
            with pytest.raises(
                ERROR, match="progress temporary descriptor cannot be inspected"
            ) as captured:
                _ = progress.write_atomic(sidecar)
        else:
            with pytest.raises(
                ERROR, match="progress temporary descriptor cannot be inspected"
            ) as captured:
                _ = progress.write_checkpoint_generation(sidecar, checkpoint)
    assert len(staged_descriptors) == len(staged_names) == 1
    assert closed == staged_descriptors
    with pytest.raises(OSError, match="Bad file descriptor"):
        _ = original_fstat(staged_descriptors[0])
    assert captured.value.__cause__ is source
    expected_notes = (
        ["progress temporary cleanup also failed: OverflowError"]
        if close_fault
        else None
    )
    assert getattr(source, "__notes__", None) == expected_notes
    assert getattr(captured.value, "__notes__", None) == expected_notes
    assert not Path(sidecar.progress_path).exists()
    if publication == "checkpoint":
        assert sidecar.checkpoint_path is not None
        assert not Path(sidecar.checkpoint_path).exists()
    # An unverified inode is intentionally not unlinked by the publisher.
    assert staged_names[0].is_file()
    staged_names[0].unlink()


@pytest.mark.parametrize("secondary_type", [IndexError, OverflowError])
def test_unexpected_mutable_stage_cleanup_keeps_primary_failure(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    secondary_type: type[Exception],
) -> None:
    """An unexpected unlink error never hides the failed staged file sync."""
    sidecar = _sidecar(tmp_path)
    original_unlink = Path.unlink
    original_sync = os.fsync
    primary = IndexError("primary staged file sync failure")
    secondary = secondary_type("secondary staged unlink failure")
    staged_names: list[Path] = []

    def failing_sync(descriptor: int) -> None:
        if stat.S_ISREG(os.fstat(descriptor).st_mode):
            raise primary
        return original_sync(descriptor)

    def failing_unlink(path: Path, *, missing_ok: bool = False) -> None:
        if path.name.endswith(".tmp"):
            staged_names.append(path)
            raise secondary
        return original_unlink(path, missing_ok=missing_ok)

    with monkeypatch.context() as context:
        context.setattr(os, "fsync", failing_sync)
        context.setattr(Path, "unlink", failing_unlink)
        with pytest.raises(
            ERROR, match="progress sidecar publication failed"
        ) as captured:
            _ = progress.write_atomic(sidecar)
    assert captured.value.__context__ is primary
    assert getattr(primary, "__notes__", None) == [
        f"mutable temporary cleanup also failed: {secondary_type.__name__}"
    ]
    assert len(staged_names) == 1
    assert staged_names[0].is_file()
    assert not Path(sidecar.progress_path).exists()
    staged_names[0].unlink()


@pytest.mark.parametrize("publication", ["pointer", "checkpoint"])
@pytest.mark.parametrize("fault_type", [IndexError, OverflowError])
def test_unexpected_pointer_preflight_fault_fails_before_generation(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    publication: str,
    fault_type: type[Exception],
) -> None:
    """A pointer metadata fault cannot begin an unverified generation write."""
    sidecar = _sidecar(tmp_path)
    checkpoint = b"preflight-only-generation"
    if publication == "checkpoint":
        sidecar = _checkpointed(sidecar, checkpoint=checkpoint, partial=None)
    destination = Path(sidecar.progress_path)
    fault = fault_type("unexpected pointer path stat failure")
    original_stat = Path.stat
    triggered = False

    def failing_stat(
        path: Path, *, follow_symlinks: bool = True
    ) -> os.stat_result:
        nonlocal triggered
        if path == destination and not follow_symlinks and not triggered:
            triggered = True
            raise fault
        return original_stat(path, follow_symlinks=follow_symlinks)

    with monkeypatch.context() as context:
        context.setattr(Path, "stat", failing_stat)
        if publication == "pointer":
            with pytest.raises(
                ERROR, match="progress pointer preflight failed"
            ) as captured:
                _ = progress.write_atomic(sidecar)
        else:
            with pytest.raises(
                ERROR, match="progress pointer preflight failed"
            ) as captured:
                _ = progress.write_checkpoint_generation(sidecar, checkpoint)
    assert triggered
    assert captured.value.__cause__ is fault
    assert not destination.exists()
    if publication == "checkpoint":
        assert sidecar.checkpoint_path is not None
        assert not Path(sidecar.checkpoint_path).exists()


@pytest.mark.parametrize("sink", ["binary", "text"])
@pytest.mark.parametrize("phase", ["write", "flush"])
@pytest.mark.parametrize("failure_type", [IndexError, OverflowError])
def test_operator_output_unexpected_ordinary_fault_is_typed(
    monkeypatch: pytest.MonkeyPatch,
    sink: str,
    phase: str,
    failure_type: type[Exception],
) -> None:
    """Unexpected sink failures preserve a stable typed public API boundary."""
    payload = b"verified-opaque-state"
    description = "checkpoint_seq=1\n"
    fault = failure_type("injected unexpected output dependency fault")
    writes: list[bytes | str] = []
    flushes = 0

    @final
    class StubBinarySink:
        def write(self, data: bytes) -> int:
            writes.append(data)
            if phase == "write":
                raise fault
            return len(data)

        def flush(self) -> None:
            nonlocal flushes
            flushes += 1
            if phase == "flush":
                raise fault

    @final
    class StubTextSink:
        def write(self, data: str) -> int:
            writes.append(data)
            if phase == "write":
                raise fault
            return len(data)

        def flush(self) -> None:
            nonlocal flushes
            flushes += 1
            if phase == "flush":
                raise fault

    binary_writer = cast(
        "Callable[[bytes], None]", vars(progress)["_write_binary_stdout"]
    )
    text_writer = cast(
        "Callable[[str], None]", vars(progress)["_write_operator_text"]
    )
    with monkeypatch.context() as context:
        if sink == "binary":
            context.setattr(progress, "_binary_stdout", StubBinarySink)
        else:
            context.setattr(sys, "stdout", StubTextSink())
        if sink == "binary":
            with pytest.raises(
                ERROR,
                match=(
                    "portable checkpoint extraction stdout failed"
                    if sink == "binary"
                    else "progress operator stdout failed"
                ),
            ) as captured:
                binary_writer(payload)
        else:
            with pytest.raises(
                ERROR,
                match=(
                    "portable checkpoint extraction stdout failed"
                    if sink == "binary"
                    else "progress operator stdout failed"
                ),
            ) as captured:
                text_writer(description)
    assert captured.value.__cause__ is fault
    assert writes == [payload if sink == "binary" else description]
    assert flushes == (0 if phase == "write" else 1)


def _with_forged_native_stat_field(
    genuine: os.stat_result, field: str, value: object
) -> os.stat_result:
    """Keep the native wrapper and unmodified filesystem fields intact.

    Returns:
        Native stat result with one deliberately forged field.

    """
    indices = {
        "st_mode": stat.ST_MODE,
        "st_ino": stat.ST_INO,
        "st_dev": stat.ST_DEV,
        "st_nlink": stat.ST_NLINK,
        "st_size": stat.ST_SIZE,
        "st_mtime_ns": 14,
        "st_ctime_ns": 15,
    }
    fields: list[object] = [
        *genuine,
        genuine.st_atime,
        genuine.st_mtime,
        genuine.st_ctime_ns / 1_000_000_000,
        genuine.st_atime_ns,
        genuine.st_mtime_ns,
        genuine.st_ctime_ns,
    ]
    fields[indices[field]] = value
    return os.stat_result(cast("list[float]", fields))


@pytest.mark.parametrize(
    "field",
    [
        "st_mode",
        "st_ino",
        "st_dev",
        "st_nlink",
        "st_size",
        "st_mtime_ns",
        "st_ctime_ns",
    ],
)
@pytest.mark.parametrize("kind", ["bool", "foreign", "missing"])
def test_native_stat_receipt_rejects_noninteger_fields_before_dispatch(
    tmp_path: Path, field: str, kind: str
) -> None:
    """An authentic structseq wrapper cannot launder arbitrary Python fields."""
    observed: list[str] = []

    @final
    class ForeignInteger(int):
        __hash__ = int.__hash__

        @override
        def __eq__(self, other: object) -> bool:
            observed.append("eq")
            raise AssertionError

        @override
        def __lt__(self, other: object) -> bool:
            observed.append("lt")
            raise AssertionError

        @override
        def __and__(self, other: object) -> int:
            observed.append("and")
            raise AssertionError

    genuine = tmp_path.stat()
    value: object = {
        "bool": True,
        "foreign": ForeignInteger(1),
        "missing": None,
    }[kind]
    forged = _with_forged_native_stat_field(genuine, field, value)
    assert type(forged) is os.stat_result
    admit = cast(
        "Callable[[object, str], os.stat_result]",
        vars(progress)["_admit_native_stat"],
    )
    with pytest.raises(ERROR, match="native integer"):
        _ = admit(forged, "injected filesystem receipt")
    assert observed == []


def test_writer_lock_rejects_foreign_native_stat_nlink_without_publication(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A forged native lock receipt must not execute a foreign comparison."""
    sidecar = _sidecar(tmp_path)
    destination = Path(sidecar.progress_path)
    original_fstat = os.fstat
    original_acquire = cast(
        "Callable[[object], Callable[[], None]]",
        vars(progress)["_acquire_writer_lock"],
    )
    owned_descriptor: int | None = None
    observed: list[str] = []

    class ForeignLinkCount(int):
        @override
        def __ne__(self, other: object) -> bool:
            observed.append("ne")
            raise AssertionError

    def track_acquire(stream: object) -> Callable[[], None]:
        nonlocal owned_descriptor
        release = original_acquire(stream)
        owned_descriptor = cast("BinaryIO", stream).fileno()
        return release

    def forge_lock_stat(descriptor: int) -> os.stat_result:
        genuine = original_fstat(descriptor)
        if descriptor == owned_descriptor:
            return _with_forged_native_stat_field(
                genuine, "st_nlink", ForeignLinkCount(genuine.st_nlink)
            )
        return genuine

    with monkeypatch.context() as context:
        context.setattr(progress, "_acquire_writer_lock", track_acquire)
        context.setattr(os, "fstat", forge_lock_stat)
        with pytest.raises(ERROR, match="native integer"):
            _ = progress.write_atomic(sidecar)
    assert observed == []
    assert not destination.exists()


@pytest.mark.parametrize("field", ["st_mtime_ns", "st_ctime_ns"])
def test_native_stat_receipt_keeps_signed_timestamp_support(
    tmp_path: Path, field: str
) -> None:
    """Pre-epoch timestamps remain admissible numeric filesystem receipts."""
    genuine = tmp_path.stat()
    forged = _with_forged_native_stat_field(genuine, field, -1)
    admit = cast(
        "Callable[[object, str], os.stat_result]",
        vars(progress)["_admit_native_stat"],
    )
    assert admit(forged, "signed filesystem receipt") is forged


@pytest.mark.parametrize(
    "scenario",
    [
        (read, method, receipt)
        for read in (True, False)
        for method in ("is_symlink", "is_junction")
        for receipt in (False, True, 0, 1)
    ],
)
def test_progress_link_probe_requires_native_boolean_receipt(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    scenario: tuple[bool, str, object],
) -> None:
    """Foreign link verdicts must not authorize a read or write."""
    read, method, receipt = scenario
    sidecar = _sidecar(tmp_path)
    destination = Path(sidecar.progress_path)
    if read:
        _ = progress.write_atomic(sidecar)
    original = cast("Callable[[Path], bool]", getattr(Path, method))
    probes: list[Path] = []

    class UntrustedVerdict:
        def __bool__(self) -> bool:
            raise AssertionError

    forged: object = UntrustedVerdict() if type(receipt) is bool else receipt

    def forged_probe(path: Path) -> bool:
        if path == destination:
            probes.append(path)
            return cast("bool", forged)
        return original(path)

    action: Callable[[], object] = (
        (lambda: progress.read(destination))
        if read
        else (lambda: progress.write_atomic(sidecar))
    )
    with monkeypatch.context() as context:
        context.setattr(Path, method, forged_probe)
        with pytest.raises(ERROR, match="native boolean"):
            _ = action()
    assert probes == [destination]
    assert destination.exists() is read


@pytest.mark.parametrize("method", ["is_symlink", "is_junction"])
def test_progress_link_probe_allows_native_false_receipt(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, method: str
) -> None:
    """A real false redirect verdict preserves ordinary publication."""
    sidecar = _sidecar(tmp_path)
    destination = Path(sidecar.progress_path)
    original = cast("Callable[[Path], bool]", getattr(Path, method))

    def native_probe(path: Path) -> bool:
        if path == destination:
            return False
        return original(path)

    with monkeypatch.context() as context:
        context.setattr(Path, method, native_probe)
        assert progress.write_atomic(sidecar) == destination
    assert progress.read(destination) == sidecar


@pytest.mark.parametrize("receipt", [0, 1, "present", "", None])
def test_writer_lock_presence_probe_requires_native_boolean_receipt(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    receipt: object,
) -> None:
    """Foreign lock-presence verdicts must not bypass early admission."""
    candidate = _sidecar(tmp_path)
    destination = Path(candidate.progress_path)
    lock_path = destination.with_name(f"{destination.name}.lock")
    original_exists = Path.exists
    probes: list[Path] = []

    def forged_exists(path: Path, *, follow_symlinks: bool = True) -> bool:
        if path == lock_path:
            probes.append(path)
            return cast("bool", receipt)
        return original_exists(path, follow_symlinks=follow_symlinks)

    with monkeypatch.context() as context:
        context.setattr(Path, "exists", forged_exists)
        with pytest.raises(ERROR, match="native boolean"):
            _ = progress.write_atomic(candidate)
    assert probes == [lock_path]
    assert not destination.exists()
    assert not lock_path.exists()


@pytest.mark.parametrize("existing", [True, False])
def test_writer_lock_presence_probe_accepts_native_boolean(
    tmp_path: Path, *, existing: bool
) -> None:
    """The lock's actual presence remains compatible with new publication."""
    candidate = _sidecar(tmp_path)
    destination = Path(candidate.progress_path)
    lock_path = destination.with_name(f"{destination.name}.lock")
    if existing:
        _ = lock_path.write_bytes(b"")
    assert progress.write_atomic(candidate) == destination
    assert progress.read(destination) == candidate


@pytest.mark.parametrize(
    "scenario",
    [
        (read, method, fault_type)
        for read in (True, False)
        for method in ("is_symlink", "is_junction")
        for fault_type in (OSError, ValueError, IndexError)
    ],
)
def test_progress_link_probe_host_fault_preserves_typed_admission(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    scenario: tuple[bool, str, type[Exception]],
) -> None:
    """A broken native link probe cannot leak an untyped publication error."""
    read, method, fault_type = scenario
    sidecar = _sidecar(tmp_path)
    destination = Path(sidecar.progress_path)
    if read:
        _ = progress.write_atomic(sidecar)
    original = cast("Callable[[Path], bool]", getattr(Path, method))
    fault = fault_type("injected path link inspection failure")
    observed: list[Path] = []

    def failed_probe(path: Path) -> bool:
        if path == destination:
            observed.append(path)
            raise fault
        return original(path)

    action: Callable[[], object] = (
        (lambda: progress.read(destination))
        if read
        else (lambda: progress.write_atomic(sidecar))
    )
    with monkeypatch.context() as context:
        context.setattr(Path, method, failed_probe)
        with pytest.raises(
            ERROR, match=r"progress path.*probe failed"
        ) as captured:
            _ = action()
    assert captured.value.__cause__ is fault
    assert observed == [destination]
    assert destination.exists() is read


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM, reason="POSIX parent publication race"
)
def test_pointer_parent_link_swap(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A late parent alias must not overwrite a foreign progress pointer."""
    parent = tmp_path / "job"
    parent.mkdir()
    destination = parent / PROGRESS_NAME
    original = b"old-pointer"
    _ = destination.write_bytes(original)
    retained = tmp_path / "retained-job"
    foreign = tmp_path / "foreign"
    foreign.mkdir()
    sentinel = b"foreign-pointer"
    _ = (foreign / PROGRESS_NAME).write_bytes(sentinel)
    original_verify = cast(
        "Callable[[Path, tuple[int, int], bytes], None]",
        vars(progress)["_verify_written_temporary"],
    )
    swapped = False

    def swap_after_verification(
        temporary: Path, identity: tuple[int, int], payload: bytes
    ) -> None:
        nonlocal swapped
        original_verify(temporary, identity, payload)
        if not swapped:
            _ = parent.rename(retained)
            _ = (foreign / temporary.name).write_bytes(b"substituted-stage")
            _ = parent.symlink_to(foreign, target_is_directory=True)
            swapped = True

    monkeypatch.setattr(
        progress, "_verify_written_temporary", swap_after_verification
    )
    writer = cast("AtomicByteWriter", vars(progress)["_write_atomic_bytes"])
    with pytest.raises(ERROR):
        _ = writer(destination, b"updated-pointer")
    assert swapped
    assert (foreign / PROGRESS_NAME).read_bytes() == sentinel
    assert (retained / PROGRESS_NAME).read_bytes() == original


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM, reason="POSIX parent publication race"
)
def test_pointer_parent_exchange(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Replace must act on the verified original directory descriptor."""
    parent = tmp_path / "job"
    parent.mkdir()
    destination = parent / PROGRESS_NAME
    original = b"old-pointer"
    _ = destination.write_bytes(original)
    retained = tmp_path / "retained-job"
    foreign = tmp_path / "foreign"
    foreign.mkdir()
    sentinel = b"foreign-pointer"
    _ = (foreign / PROGRESS_NAME).write_bytes(sentinel)
    native_replace = os.replace
    swapped = False

    def exchange_on_replace(
        source: str | bytes | os.PathLike[str] | os.PathLike[bytes],
        target: str | bytes | os.PathLike[str] | os.PathLike[bytes],
        *,
        src_dir_fd: int | None = None,
        dst_dir_fd: int | None = None,
    ) -> None:
        nonlocal swapped
        if not swapped:
            _ = (foreign / Path(os.fsdecode(source)).name).write_bytes(
                b"substituted-stage"
            )
            _ = parent.rename(retained)
            _ = foreign.rename(parent)
            swapped = True
        native_replace(
            source, target, src_dir_fd=src_dir_fd, dst_dir_fd=dst_dir_fd
        )

    monkeypatch.setattr(os, "replace", exchange_on_replace)
    writer = cast("AtomicByteWriter", vars(progress)["_write_atomic_bytes"])
    with pytest.raises(ERROR):
        _ = writer(destination, b"updated-pointer")
    assert swapped
    assert destination.read_bytes() == sentinel
    assert (retained / PROGRESS_NAME).read_bytes() in {
        original,
        b"updated-pointer",
    }


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM, reason="POSIX parent publication race"
)
def test_mutable_pointer_rejects_substituted_stage_before_replace(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A same-sized rogue stage is not eligible for pointer replacement."""
    destination = tmp_path / PROGRESS_NAME
    original = b"old-pointer"
    _ = destination.write_bytes(original)
    retained = tmp_path / "retained-stage"
    payload = b"updated-pointer"
    original_verify = cast(
        "Callable[[Path, tuple[int, int], bytes], None]",
        vars(progress)["_verify_written_temporary"],
    )
    swapped = False

    def substitute_after_check(
        temporary: Path, identity: tuple[int, int], data: bytes
    ) -> None:
        nonlocal swapped
        original_verify(temporary, identity, data)
        if not swapped:
            _ = temporary.replace(retained)
            _ = temporary.write_bytes(b"x" * len(payload))
            swapped = True

    monkeypatch.setattr(
        progress, "_verify_written_temporary", substitute_after_check
    )
    writer = cast("AtomicByteWriter", vars(progress)["_write_atomic_bytes"])
    with pytest.raises(ERROR):
        _ = writer(destination, payload)
    assert swapped
    assert destination.read_bytes() == original
    assert retained.read_bytes() == payload


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM, reason="POSIX parent pin"
)
def test_mutable_pointer_parent_descriptor_fault_rejects_before_commit(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A failed pinned-parent admission cannot change the existing pointer."""
    destination = tmp_path / PROGRESS_NAME
    previous = b"previous-pointer"
    _ = destination.write_bytes(previous)
    original_open = os.open
    fault = PermissionError("pinned parent unavailable")
    directory_flag = cast("int", getattr(os, "O_DIRECTORY", 0))

    def fail_parent_open(path: Path, flags: int, mode: int = 0o777) -> int:
        if Path(path) == tmp_path and flags & directory_flag:
            raise fault
        return original_open(path, flags, mode)

    monkeypatch.setattr(os, "open", fail_parent_open)
    writer = cast("AtomicByteWriter", vars(progress)["_write_atomic_bytes"])
    with pytest.raises(ERROR, match="mutable parent open failed") as captured:
        _ = writer(destination, b"updated-pointer")
    assert captured.value.__cause__ is fault
    assert destination.read_bytes() == previous


@pytest.mark.skipif(
    os.name == progress.WINDOWS_PLATFORM, reason="POSIX parent pin"
)
def test_mutable_pointer_parent_descriptor_close_keeps_committed_path(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A late descriptor close fault cannot erase an atomic commit receipt."""
    destination = tmp_path / PROGRESS_NAME
    payload = b"updated-pointer"
    native_close = os.close
    fault = OSError("pinned parent close failed")
    injected = False

    def fail_parent_close(descriptor: int) -> None:
        nonlocal injected
        is_directory = stat.S_ISDIR(os.fstat(descriptor).st_mode)
        result = native_close(descriptor)
        if is_directory and not injected:
            injected = True
            raise fault
        return result

    monkeypatch.setattr(os, "close", fail_parent_close)
    writer = cast("AtomicByteWriter", vars(progress)["_write_atomic_bytes"])
    with pytest.raises(
        progress.ProgressSidecarCommittedError,
        match="mutable parent close failed",
    ) as captured:
        _ = writer(destination, payload)
    assert injected
    assert captured.value.published_path == destination
    assert captured.value.__cause__ is fault
    assert destination.read_bytes() == payload


@pytest.mark.parametrize("failure_type", (ERROR, RuntimeError))
def test_writer_publication_lock_rejects_suppressed_body_failure(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    failure_type: type[Exception],
) -> None:
    """A foreign context exit cannot certify a rejected publication body."""
    lock_path = tmp_path / PROGRESS_NAME
    primary = failure_type("injected pointer validation failure")
    observed = False

    class SuppressingWriterLock:
        def __enter__(self) -> object:
            return object()

        def __exit__(self, *_args: object) -> bool:
            nonlocal observed
            observed = True
            return True

    publication_lock = cast(
        "Callable[[Path], object]", vars(progress)["_writer_publication_lock"]
    )

    def suppressing_lock(_path: Path) -> SuppressingWriterLock:
        return SuppressingWriterLock()

    with monkeypatch.context() as context:
        context.setattr(progress, "_writer_lock", suppressing_lock)
        with (
            pytest.raises(failure_type) as caught,
            cast("AbstractContextManager[object]", publication_lock(lock_path)),
        ):
            raise primary
    assert caught.value is primary
    assert observed
    assert not lock_path.exists()


def test_pointer_write_rejects_suppressed_writer_lock_preflight(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Swallowed validation must not return success without a pointer."""
    sidecar = _sidecar(tmp_path)
    target = Path(sidecar.progress_path)
    primary = ERROR("injected transition rejection")
    observed = False

    class SuppressingWriterLock:
        def __enter__(self) -> object:
            return object()

        def __exit__(self, *_args: object) -> bool:
            nonlocal observed
            observed = True
            return True

    def fail_preflight(*_args: object) -> None:
        raise primary

    def suppressing_lock(_path: Path) -> SuppressingWriterLock:
        return SuppressingWriterLock()

    with monkeypatch.context() as context:
        context.setattr(progress, "_writer_lock", suppressing_lock)
        context.setattr(progress, "_validate_existing_pointer", fail_preflight)
        with pytest.raises(ERROR) as caught:
            _ = progress.write_atomic(sidecar)
    assert caught.value is primary
    assert observed
    assert not target.exists()


def test_writer_publication_lock_preserves_body_error_over_foreign_exit_fault(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A second lock-context failure cannot replace an earlier rejection."""
    primary = ERROR("original pointer admission rejection")
    secondary = RuntimeError("injected lock exit failure")
    observed = False

    class FailingWriterLock:
        def __enter__(self) -> object:
            return object()

        def __exit__(self, *_args: object) -> None:
            nonlocal observed
            observed = True
            raise secondary

    publication_lock = cast(
        "Callable[[Path], object]", vars(progress)["_writer_publication_lock"]
    )

    def failing_lock(_path: Path) -> FailingWriterLock:
        return FailingWriterLock()

    with monkeypatch.context() as context:
        context.setattr(progress, "_writer_lock", failing_lock)
        with (
            pytest.raises(ERROR) as caught,
            cast("AbstractContextManager[object]", publication_lock(tmp_path)),
        ):
            raise primary
    assert observed
    assert caught.value is primary
    assert getattr(primary, "__notes__", None) == [
        "writer lock context cleanup also failed"
    ]
