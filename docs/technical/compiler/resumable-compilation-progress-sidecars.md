# Resumable compilation progress sidecars

## Status

Active contract and durable generation reference

## Purpose

Preserve objective timing and resumable state for long-running compilation,
layout, block synthesis, optimization, verification, and accelerator jobs. A
power loss, process crash, cancellation, or planned pause must lose at most the
work performed since the last durable checkpoint rather than the whole job.

## Scope

The contract applies to public commands and internal services that can spend
material time converting source files, compiler IR, link plans, or reusable
blocks into verified Malbolge artifacts. It covers CPU and accelerator paths on
Windows and Linux. Short operations may omit checkpoint creation, but any job
that advertises resumability or crosses the configured checkpoint interval must
maintain the sidecar.

For an intended output named `program.malbolge`, the canonical progress path is
`program.malbolge.progress.json`. Durable generations use immutable paths such
as `program.malbolge.checkpoint.00000000000000000001` and
`program.malbolge.partial.00000000000000000001`. The sidecar is the only mutable
pointer to the latest committed generation. A persistent
`program.malbolge.progress.json.lock` file coordinates sidecar writers; its
contents carry no recovery semantics and the operating-system lock is released
when the owning process exits. If the pointer basename plus `.lock` exceeds
255 filesystem-encoded bytes, the lock instead uses
`.progress-lock-<full-64-hex-SHA256>.lock` in the same directory, hashing the
original pointer basename bytes. Existing shorter lock names remain unchanged.
The final requested path is never replaced until the artifact is complete and
independently verified.

## Current Behavior

Checkpoint operator metadata is a single newline-terminated key/value record.
Direct `render_checkpoint_metadata()` callers are admitted through the same
positive sequence, nonnegative units, stable stage/codec identifiers, and
SHA-256 digest *format* validation as parsed checkpoint envelopes. Forged
metadata fields cannot inject newlines or noncanonical operator output.
Durable payload-digest verification remains the responsibility of
`read_portable_checkpoint_metadata()`, not the direct text renderer.

The repository now exposes a reference `malbolge-progress-v1` validator and
durable generation writer in `scripts/progress_sidecar.py`. It defines canonical
sequence-addressed paths, backend-neutral resume identity, exact timing and
lifecycle invariants, monotonic transition validation, duplicate-key rejection,
canonical JSON, immutable checkpoint/partial persistence, and atomic sidecar
replacement after generation payloads are durable.

SHA-256 integrity admission now corroborates the direct imported constructor
with the named `hashlib.new("sha256")` constructor. The comparison covers
resume compatibility identity, portable envelope and decoded-state digests,
referenced checkpoint/partial bytes, and streaming staged-byte verification
before publication. Long-path lock/staging digest names also use the checked
constructor. Four adversarial tests exercise altered checkpoint bytes,
correlated outer/inner state-digest substitution, a reused source fingerprint,
and a false streaming digest. The tests show local constructor-consistency
rejection, not independent cryptographic implementations, trusted OS state,
or protection from jointly compromised hash constructors.

Canonical JSON emission for sidecar pointers, portable checkpoint envelopes,
checkpoint wire validation, and resume compatibility fingerprints now compares
the public writer against the import-bound `json.JSONEncoder` class. The
source-owned canonical spelling is calculated before invoking the public writer
so a substituted `json.dumps`, `json.JSONEncoder`, or both cannot alter a
fingerprint or serialized receipt, even when a provider restores itself.
Foreign writer results and source-inconsistent encodings fail closed; matching
delegating writers are supported. This boundary does not authenticate shared
JSON internals or the original encoder implementation.

Direct progress JSON parsing, filesystem reads, and operator inspection now
reject a substituted `json.loads` result that fabricates valid native-looking
progress identity fields. The original (at most 1 MiB) source is decoded through
`json.JSONDecoder` as a separate entrypoint with duplicate-key rejection and
record validation; both admitted records must match before operator or resume
use. Three red-first direct/file/CLI regressions demonstrate fail-closed
rejection. The reference provider is also bound before invocation and, when
replaced, corroborated against the import-bound `json.JSONDecoder` class.
This rejects a primary loader that changes the public reference decoder
mid-call to obtain two agreeing forged receipts. The bounded native-class
check does not authenticate shared JSON implementation internals or the host.

Portable checkpoint document parsing now applies the same two-decoder native
value corroboration before returning an envelope, rather than relying only on
the public decode path's later canonical JSON check. A substituted JSON loader
cannot fabricate its stage or hide malformed/duplicate source input from the
direct parser. Equivalent source-faithful adapters remain admissible. When the
public reference decoder changes, a third import-bound reference checks its
validated envelope. This protects local source/receipt identity, not shared
host decoder internals or independent source provenance.

Both progress JSON entrypoints and portable checkpoint JSON decoding also retain
the typed `ProgressSidecarError` boundary when a decoder dependency raises an
unexpected ordinary exception such as `TypeError`, `AttributeError`,
`IndexError`, `OverflowError`, or `LookupError`. Fifteen red-first injected
primary, corroborating, and checkpoint decoder cases now preserve the original
exception as the cause while sanitizing its diagnostic; process exits and other
`BaseException` signals are not consumed.

Both immutable payload and
mutable pointer writes require an exact integer byte count before sync or
publication. Boolean reports, including `True` for a single byte and `False`
for an empty checkpoint, cannot be mistaken for completed payload writes.

Regular-file and POSIX parent-directory `fsync` calls likewise require the
native `None` success receipt. Foreign boolean or integer responses cannot
certify durable synchronization: a payload-file response rejects before
publication, while an invalid post-publication directory response reports
uncertain durability and preserves the exact committed path. As with OS lock
receipts, this check does not authenticate a deliberately forged `None`.
Staged payload streams must likewise return the native `None` flush completion
before any file synchronization. A boolean or integer flush receipt rejects
prepublication for either mutable progress JSON or immutable checkpoint bytes.
The staged stream must also expose the exact native integer descriptor created
for that stage at file sync; synchronizing an unrelated, valid regular-file
descriptor cannot certify the staged pointer or checkpoint payload as durable.
Malformed non-integer write results are rejected before diagnostic formatting,
so an unexpected result object cannot invoke foreign string methods or mask the
typed prepublication failure. Mutable pointer updates are serialized across
processes from prior-sidecar validation through replacement, so a stale writer
cannot overwrite a generation committed concurrently.

Public progress path helpers and readers accept only exact native platform
`pathlib.Path` values (or exact strings for output path helpers), rejecting
foreign subclasses before their overridden filesystem or rendering methods can
run. Direct progress and portable-checkpoint JSON parsing similarly requires an
exact native mapping before traversing its items, rather than dispatching a
foreign mapping subclass's methods. Only a native `FileNotFoundError` may prove
an absent progress pointer during preflight; only a native `FileExistsError`
may authorize an immutable-generation no-replace collision and its subsequent
byte-verified reuse. Foreign subclasses of either exception fail closed, even
when a matching generation inode already exists.

Raw OS descriptor-open receipts are admitted before use for pointer and
checkpoint reads, staged content verification, writer-lock opens, and parent-
directory durability. A created staging descriptor is likewise checked before
its inode is inspected or transferred to a payload stream. Admission requires
an exact native nonnegative integer within the host C `int` range; boolean,
negative, overflowing, integer-subclass, and foreign receipts cannot reach
`fstat`, a file stream, or descriptor cleanup. Admitted native integers are
still bound to path/inode identity by the existing checks; an integer receipt
alone is not proof of that identity. Publication regressions additionally
retain committed-path evidence if a nonnative directory descriptor prevents
durability confirmation, and reject staged-reader substitutions before any
pointer or immutable generation is published.

Staged verification also requires an exact native `None` receipt from raw
reader-descriptor close. A false success receipt prevents both pointer and
immutable checkpoint publication, while a preceding staged-read failure stays
primary and records the false closure as a secondary note. This supplements
existing exception-path cleanup admission without changing committed bytes.
The accepted digest's final descriptor receipt is rechecked against the
physical staged pathname after reader close, including inode identity, length,
and nanosecond modification/change times. A same-length write in the close
callback therefore rejects before either mutable replacement or immutable
link publication, rather than leaving a corrupted committed artifact.

Unadmitted raw descriptor cleanup during pointer reads, writer-lock opens,
staging inode admission, and payload stream ownership transfer now checks
that `os.close` returned native `None`. A foreign completion cannot replace
the original open/read/staging failure: it adds a secondary diagnostic while
preserving the primary error and avoiding publication. This covers both raw
OS errors and false-success close receipts; twelve red-first tests exercise
boolean, integer, and text receipts at all four cleanup entrypoints.

Unexpected native `TypeError` and `AttributeError` failures at the writer-lock
open boundary now become typed prepublication failures with their original
causes. POSIX directory-open, sync, and close failures of those types also
retain committed-path evidence. Sync failure remains primary if directory
close then fails; once sync completed, a late close failure instead reports
confirmed committed durability. Twelve adversarial cases verify those
boundaries without altering a published generation.

Writer-lock release and stream-close adapters also wrap unexpected native
`TypeError` and `AttributeError` failures rather than exposing an untyped
exception. When those failures follow durable pointer publication, the writer
boundary retains exact committed-path evidence; original teardown causes
remain available for diagnostics. Eight red-first cases check both adapters
and postpublication release/close failure paths.

The mutable pointer's publication-lock wrapper now retains a rejected body
exception even when a substituted underlying writer-lock context suppresses
it. Four red-first cases cover direct typed and ordinary body rejections, a
public pointer preflight falsely reported as successful, and a second context
exit fault that must remain secondary to the original rejection. Confirmed
postpublication teardown failures still carry committed-path evidence. This
is a local failure-classification guard, not proof of physical OS locking or
protection against arbitrary untrusted host callbacks.

Process-shared progress writer locks now reject nonnative stat metadata on
pre-existing lock pathname preflight, the opened lock descriptor, and both
pathname/descriptor identity checks after lock acquisition. A foreign receipt
fails before its attributes can run or the lock can authorize publication;
positive native lock ownership and post-staging rechecks remain mandatory.

POSIX `flock` and Windows `locking` acquisition and release must also return
the native `None` success receipt. A foreign boolean or integer response cannot
certify that the writer lock was acquired: it rejects before the body and
pointer publication. A foreign release response is a teardown error and retains
exact committed-pointer evidence if publication already completed. These
receipt checks cannot prove a deliberately forged `None` is backed by an OS
lock; they supplement the independent inode and path checks. In addition,
lock-stream seeks must report the exact integer position zero, before the
initial lock and before Windows byte-range release. Boolean or nonzero receipts
cannot certify that the intended region is protected or unlocked. Lock-stream
file-descriptor receipts also require a native nonnegative C-`int`-bounded
integer at acquisition and post-acquisition identity admission; boolean,
overflowed or foreign descriptor objects
must not reach an OS lock or stat primitive. A forged release callback return
cannot certify successful teardown without the native `None` receipt, and a
late failure retains committed-path evidence. These checks cannot prove that a
forged valid integer describes the same file across separate observations.
The post-lock inode receipt must also still describe a regular descriptor,
independently of the regular path, even if a forged native `stat_result`
claims identical device and inode values for a directory or special file.
Both the opened and nonfollowing pathname lock inode must also have exactly
one hard link. An externally named alias rejects publication at acquisition
or the post-staging recheck, while preserving the persistent lock inode and
unrelated alias. A late alias can still race after the final observation;
these checks do not establish atomic isolation from hostile directory writers.

Progress writers also require native `os.stat_result` for the initially
created staging descriptor and each staged pathname/descriptor size and inode
check. Foreign receipts reject before property access and before mutable or
immutable publication. A failed first-descriptor admission keeps the stage
pathname untouched because its inode ownership was never established; later
stage validation still closes and cleans up its own verified staging member.

Temporary payload writers retain raw-descriptor ownership until Python stream
construction succeeds. Unexpected non-`OSError` construction failures still
close the descriptor before propagating their primary error, while any raw
close failure is attached as a secondary diagnostic rather than masking it.
The same precedence applies to non-`OSError` stream-close failures after a
write or sync error; an isolated close failure still propagates unchanged.

Canonical progress-pointer JSON has a 1,048,576-byte inclusive limit.
Publication checks that limit before acquiring a writer lock or creating
immutable checkpoint members; reads reject oversized regular files before
stream allocation and use a bounded read to catch concurrent growth. The
limit applies only to mutable metadata, not to immutable checkpoint and
partial payload bytes.

Direct `loads()` parsing enforces the same UTF-8 input budget before invoking
the JSON decoder, including multibyte input. Decoded sidecars also have their
canonical serialized size admitted, since a shorter noncanonical UTF-8 spelling
can expand beyond the canonical limit. The inclusive ceiling remains accepted;
immutable checkpoint state is outside this pointer-only budget.

Caller-constructed metadata integers must also be representable in the host's
decimal conversion before canonical JSON, checkpoint-generation filenames, or
operator-facing records are rendered. A host digit-limit rejection returns a
typed `ProgressSidecarError`, not an escaping Python `ValueError`. This adds no
fixed digit cap to opaque checkpoint bytes or standalone timer arithmetic.

Reads and immutable-generation collision checks reject pre-existing nonregular
filesystem entries, including named pipes, before attempting blocking payload
reads. The opened file descriptor is independently checked against the regular-
file requirement. Where available, POSIX nonblocking and no-follow flags
prevent a FIFO or leaf symlink substituted during path admission from becoming
trusted progress input.

Progress-pointer and immutable checkpoint reads now require exact native
`os.stat_result` metadata from every descriptor and pathname probe before
accessing its fields. This applies to pre-open path admission, both descriptor
identity checks, the initial/final read-size and timestamp checks, and the
immutable member's single-link admission. A substituted foreign receipt fails
with a typed sidecar error before its attributes can execute. These checks
cannot authenticate a deliberately forged native result or prevent later
filesystem changes. The seven numeric fields consumed for admission
(`st_mode`, `st_ino`, `st_dev`, `st_nlink`, `st_size`, `st_mtime_ns`, and
`st_ctime_ns`) must each be exact native integers. An authentic
`os.stat_result` wrapper can be built from foreign tuple members; boolean,
missing, and integer-subclass fields now reject before foreign comparison,
mode-mask, or size arithmetic runs. Genuine pre-epoch timestamps remain valid
because this check constrains types rather than timestamp signs.

The open descriptor's device and inode must still match
the no-follow pathname immediately after opening; detached or replaced regular
files fail closed at that point. All path components are also rechecked for
links after opening: replacing a parent with a symlink could otherwise direct
the open to a different regular inode that still matches its new pathname.

Publication durability admission now requires exact native directory-stat
receipts both before and after the parent-directory fsync. A foreign descriptor
or no-follow pathname receipt fails before any metadata field access. Pointer
and checkpoint publishers retain their precise committed-path evidence and
report uncertain durability instead of claiming a successful publication;
these checks do not prevent races after the final admission.

On Linux, admission also compares the opened descriptor's `/proc/self/fd`
pathname to the lexically normalized requested path. A transient parent link
that directs the open to a separate hard link of the *same inode* therefore
rejects, even when the parent has been restored before metadata admission.
Missing descriptor-path evidence fails closed on Linux, as do forged
non-native pathname receipts: a string subclass cannot override equality to
certify an unrelated opened descriptor. Both pointer and checkpoint readers
exercise this boundary. Non-Linux platforms retain the device/inode and
post-open redirect checks but not this stronger hard-link-path guarantee.
A check cannot prevent a later filesystem rewrite.

Identity and path-link admission are repeated after the full payload has
been read and before the admitted descriptor is closed. Concurrent pathname
replacement during the read cannot turn a stale regular-file snapshot into
trusted progress evidence, even when the replacement has identical bytes.
File size and nanosecond modification/change times are also checked before
and after reading to reject observed in-place same-inode rewrites.

Bounded raw reads continue after a short chunk, staying within the admitted
byte budget,
and reject premature EOF before the opened inode's recorded size. Raw stream
results must be exact bytes, cannot exceed the requested size, and must match
the initially admitted inode length. Even a valid JSON prefix cannot stand in
for unread file bytes. These are metadata-based checks and do not establish an
atomic filesystem snapshot.

Both pointer and opaque checkpoint reads are bounded by the opened inode's
observed byte length plus one sentinel byte, never a fabricated global limit
on state size. Each raw `FileIO.read()` request is additionally bounded to
65,536 bytes, so a giant sparse inode cannot force a giant single allocation
before EOF, size or digest admission. Repeated small chunks accumulate in a
compact byte buffer instead of retaining a separate Python list entry per read.
The total validated opaque state is still returned in RAM; this is a per-read
allocation bound, not a total-memory cap or streaming checkpoint codec.

After raw-stream close, readers reattest the named regular inode's identity,
length, and nanosecond modification/change times against the pre-read receipt.
This rejects an in-place rewrite triggered by `FileIO.close()` even when the
file retains its length and original modification time. A change reported only
after close fails closed for progress pointers and checkpoint payloads alike.
These are bounded admission checks, not a promise of immunity to filesystem
mutation after the final post-close observation. The immutable checkpoint and
partial-generation readers additionally require a regular single-hard-link
inode at the canonical generation pathname before and after the bounded raw
read, with the same device/inode identity. Foreign aliases present at entry or
introduced after byte collection reject even when the SHA-256 would match;
replacing the generation inode with a byte-identical file after the raw read
also rejects.

Immutable checkpoint publication now rejects nonnative stat receipts at
initial collision admission, single-link collision rechecks, and the first
post-link inode check before durability can be certified. A newly linked
member with untrusted post-link evidence reports committed-path uncertainty;
collisions cannot be reused on forged metadata even when their bytes match.
Retained-alias recovery also admits exact native directory-entry metadata,
collision inode rechecks and alias-path receipts before considering a stale
staging alias for cleanup. Foreign entry receipts do not establish candidates,
and foreign later receipts abort recovery without unlinking the alias. The
mutable and immutable staging cleanup paths likewise reject foreign pathname
metadata, preserving the original write failure and leaving the unproved stage
untouched.

The mutable progress-pointer reader is not subject to this
immutable-generation link-count policy. These checks cannot prevent writes
through an already-open descriptor or filesystem changes after final admission.
Descriptor read errors remain primary if stream close also fails; close-only
failures reject the read.

Read-stream cleanup likewise preserves an earlier read error when `close()`
raises a non-`OSError` exception. The cleanup failure is attached as a
secondary diagnostic, and descriptor close does not replace the primary read
failure.

An unexpected `ValueError` or `RuntimeError` raised by a close-only read
failure is translated to `ProgressSidecarError` for both mutable pointer and
immutable checkpoint-payload reads. The published read API does not leak the
stream implementation's raw exception or accept incomplete admission.

When wrapping unexpected I/O errors, the typed reader retains the original
exception as its cause and propagates attached secondary cleanup notes.
Descriptor cleanup diagnostics remain inspectable without replacing the
stable public failure category. Native exception field admission uses exact
type identity before accessing arguments. Cleanup notes are read from the
base exception's native storage, not from overridable properties or dictionary
methods. Two regression cases fail against the previous implementation:
a foreign args descriptor replaces a typed read rejection, and a foreign
notes descriptor loses an original cleanup note. Both now retain the typed
failure and cause without dispatching the descriptor; an injected dictionary
subclass also preserves the native note. This does not attest host internals.

The full reference sidecar test suite passes 1,197 cases with one Windows-only
junction case skipped on Linux. The two sidecar files pass the repository-pinned
Ruff formatter, lint and strict Basedpyright. Whole-repository validation
remains open; these receipts do not establish product integration or recovery.

Mutable pointer and immutable generation reader wrappers now also contain
unexpected ordinary `IndexError` and `OverflowError` from raw stream reads,
stream closure, and raw descriptor cleanup after stream-construction failure.
The public API retains `ProgressSidecarError` with the original failure as its
cause. A secondary close failure becomes a note, never the primary failure,
including when that fault arises before stream ownership transfers. Twelve
red-first pointer/checkpoint cases verify typed failures, closed descriptors,
and unchanged durable bytes. Unknown exception messages are rendered by trusted
type name, not foreign formatting hooks; cancellation signals derived from
`BaseException` are not captured by the public reader wrappers.

Raw-descriptor cleanup during failed read-stream or writer-lock stream
construction follows the same precedence, including `ValueError`,
`RuntimeError`, `TypeError`, and `AttributeError` from `os.close`. Exact
stream-construction errors remain primary even after the failed raw close;
writer locks cannot enter the serialization region on that path. The same
secondary-error rule covers staged descriptor ownership transfer and payload
stream construction. Unexpected `TypeError` or `AttributeError` from the
initial temporary-descriptor stat closes that descriptor and returns a typed
admission failure, rather than leaking staging ownership. Acquired-lock inode
probes also convert those faults to typed rejections before publication.
Mutable and immutable staging unlink failures of these types retain the
original write failure or exact committed-generation evidence, respectively.

The staged verification reader applies the same native error taxonomy at its
nonfollowing `os.open`, nonfollowing pathname `stat`, and raw `os.close`
boundaries. Unexpected `TypeError` or `AttributeError` cannot enter pointer or
immutable generation publication. A completed staged byte check with an
uncertain descriptor close remains rejected; a close failure after an earlier
verification error becomes a secondary diagnostic instead of masking the
primary rejection. Ordinary but unexpected dependency exceptions beyond the
previous native error list (including `IndexError` and `OverflowError`) now
fail closed at staged `os.open`, pathname `stat`, raw byte verification, and
reader `os.close`. Their exact original exceptions remain causes of typed
`ProgressSidecarError` results; if a read also fails before close, the close
fault is only a secondary note. Eighteen red-first mutable and immutable
publication cases prove no pointer or generation member appears, staged
reader descriptors close, and original errors stay inspectable. These catches
exclude `BaseException` cancellation signals and retain the existing strict
staged-byte digest and filesystem identity admission. The held writer-lock
acquisition boundary similarly types unexpected native errors before entering
the serialized publication body, and
its stream-close failure stays secondary when acquisition already failed.
Retained-immutable-stage alias discovery also treats unusual native
`DirEntry.stat` exceptions as unverified entries. It never infers alias
ownership from a failed probe; existing hard-link admission still blocks
uncertain collisions from being reused as immutable payloads. An entry whose
filename is not an exact native string is ignored before prefix or token
matching, so foreign string subclasses cannot certify staging ownership.
The scan captures each native filename once and uses that exact value for
both pattern admission and the returned cleanup pathname. A mutable or
forged directory-entry name cannot redirect cleanup after the inode probe.
After all immutable checkpoint-generation members commit, an unexpected
`OSError`, `TypeError`, or `AttributeError` from final pointer preflight is
reported as a committed-generation error. The exact last durable member path
and native cause remain inspectable; no pointer success is claimed.
Both standalone pointer and checkpoint-generation preflight also translate
unexpected native `ValueError`, `RuntimeError`, `TypeError`, or
`AttributeError` from pathname metadata admission to typed failures before
any generation or pointer bytes are committed. Only an exact native
`FileNotFoundError` is permitted to mean a new pointer, not a foreign
missing-file subclass.
Deterministic parent and regular-inode substitutions cover both progress-pointer
and immutable checkpoint reads, including descriptor cleanup. A further
read-completion regression replaces the progress parent with a linked directory
before the second admission check and proves the original descriptor closes.

Mutable pointer publication rechecks the destination and its parent after
creating the parent directory and before opening a temporary file. This closes
the directory-creation substitution window in which a newly linked parent
could redirect the mutable write before the already-enforced replace guard.
It complements the equivalent post-`mkdir` check for immutable generations;
concurrent mutation after either check still requires filesystem protection.

Deterministic directory-swap regressions cover both mutable pointer and
immutable checkpoint publication at the post-creation boundary. The destination
is also readmitted after temporary bytes are fully written and before atomic
publication. Parent-directory substitution during either mutable or immutable
staging therefore fails closed before committing a redirected generation.

Mutable and immutable writers now capture the device and inode of the fresh
`mkstemp` descriptor before transferring it to the payload stream. Before
writing, they also admit the returned staging pathname as an exact native
absolute string in the lexically normalized requested parent directory, with
the expected prefix, eight-character Python 3.14 token, and `.tmp` suffix.
Normalizing a relative destination does not follow symbolic links or change
the caller's output spelling. A forged directory, name, or
string-subclass receipt cannot redirect staging or publication despite a
valid opened descriptor: the descriptor closes and the unadmitted pathname
is left intact rather than following or deleting a possibly foreign entry.
After file sync and stream close but before pointer replacement or immutable
linking, they require the temporary pathname to remain a regular, non-symlink
entry with the same device, inode, exact expected byte length, and **one hard
link**.
This prevents a staged inode already accessible through another pathname from
becoming a published pointer or checkpoint that can later be mutated through
its alias.

Both writers reopen that temporary through a nonfollowing,
nonblocking descriptor, check stable pathname/inode and modification timestamps,
and independently SHA-256
compare the complete staged bytes against the original payload using raw reads
capped at 64 KiB each. This catches a same-inode, same-length rewrite that
previously passed inode/size admission, while keeping opaque checkpoint size
unbounded and peak *additional* verification buffering independent of payload
length.

A short read or a changed inode/time also rejects. Substituting a
regular file, a symlink, or truncating the original inode still fails before
publication in both paths.

On rejection, cleanup removes only the original
staging inode once its identity has been admitted. If another regular file or
symlink replaces the staging pathname, the foreign entry survives rather than
being unlinked by a failed publication.

A failed initial descriptor admission closes the raw descriptor but does not
unlink the unadmitted pathname: no verified inode has been captured, so the
path might now refer to an unrelated regular file or symlink. The unverified
staging entry may therefore remain for explicit operator review. Fourteen
red-first pointer/checkpoint staging regressions now additionally contain
unexpected ordinary `IndexError` and `OverflowError` on the fresh `mkstemp`
descriptor's `fstat`, on raw descriptor cleanup, on mutable staging unlink,
and on pointer path preflight. Neither the mutable pointer nor any immutable
generation is published; the unadmitted raw descriptor is closed, with its
original error as the typed cause and any failed descriptor close retained as
a secondary note. If a staged inode was admitted and a later write fails, an
unexpected unlink exception likewise stays secondary to the original failure.
Unknown-inode staging paths remain untouched so cleanup cannot delete an
unrelated replacement. Ordinary containment does not swallow `BaseException`
cancellation signals. Once inode identity is admitted, cleanup still uses a
pathname identity recheck and unlink,
which are not one atomic filesystem operation. Neither publication path claims
protection from a substitution precisely between its final cleanup identity
check and unlink.

Regular-inode and single-hard-link admission is repeated before reopening,
after hashing on the open descriptor, and after reader closure. Deterministic
POSIX tests insert a hard-link alias at each boundary, including between hash
completion and the final pathname check; none may publish the aliased inode.

After mutable pointer replacement and durability sync, the writer also checks
that its committed path still resolves to the previously staged regular inode,
with the expected size and exactly one hard link. The pointer additionally
receives a bounded post-publication raw read against its exact canonical bytes,
with device/inode and link-count re-admission after that read. This closes the
observed same-inode, same-size byte-rewrite window between staging verification
and atomic replacement/durability confirmation, including a rewrite to a
*different but still valid* progress JSON object.

A late alias, identical-byte inode replacement, or changed pointer content no
longer reports success: the writer returns the exact path with
`ProgressSidecarCommittedError`. This costs
an extra read of at most the already enforced 1 MiB pointer wire budget. It is
a diagnostic admission rather than rollback, and cannot prevent filesystem
mutation after its final check.

The immutable POSIX publisher's intentional no-replace hard link happens only
after these staging checks. Link completion requires the exact native `None`
receipt. A forged success response cannot authorize a checkpoint: if the
physical destination still matches the staged regular inode, publication is
reported with the exact path and uncertain directory durability; a missing or
unrelated destination instead rejects without claiming commitment or changing
foreign bytes. No sidecar pointer is published after either rejection. This
recheck cannot authenticate a deliberately forged native stat result.
The staging name is cleaned up when publication completes. Because
that staging unlink follows the first parent-directory `fsync`, a newly linked
generation requires a second parent-directory `fsync` after cleanup and before
a successful return. Otherwise a crash could restore the staging hard link,
leaving a checkpoint with two writable names despite a successful publication.
Failure of the second sync preserves the exact committed generation path via
`ProgressSidecarDurabilityError` and prevents sidecar-pointer publication.
A byte-identical existing-generation collision does not need this second sync:
its temporary staging inode was never linked to the committed generation.
After this cleanup durability check, the immutable writer re-admits the
published path as a regular single-link
inode and compares its device/inode with the one recorded directly after the
no-replace publication or collision reuse. It additionally repeats the staged
content SHA-256 comparison using the existing 64 KiB raw-read chunk budget,
without a second checkpoint-sized allocation.

A foreign alias, byte-identical inode replacement, or same-inode/same-length
*content* rewrite after staging
now fails before a successful return. Because this occurs after the committed
generation, any rejection reports `ProgressSidecarCommittedError` with its exact
published member path, never claiming that a filesystem change was undone.
Generation publication stops before the mutable pointer on that failure.

The additional verification costs another complete opaque checkpoint read;
this is still a bounded observation, not protection against writes after the
final check or via another open descriptor.

If descriptor identity admission fails before ownership transfer, the raw
descriptor is closed with cleanup exceptions kept secondary to the primary
error. The temporary checks constrain the observed prepublication window;
they do not claim an atomic filesystem snapshot or protection against
concurrent rewriting after the final comparison (a pathname race remains).
This check incurs an additional full staged-file read and hashing pass per
publication, and does not by itself authenticate the original caller payload.
Failures already classified as `ProgressSidecarError` by the staged reader
retain their original exception cause and secondary descriptor-close notes
through the mutable pointer publisher; unclassified raw writer and filesystem
errors still receive the pointer-publication error boundary.

The persistent writer-lock file also receives regular-descriptor admission and
nonblocking/no-follow opens where available. The preflight presence probe
requires an exact native boolean, so a forged `Path.exists()` receipt cannot
skip regular-file admission or trigger foreign truth-value methods. Five
red-first malformed-receipt cases and two genuine-present/absent cases cover
the lock path without publishing on untrusted evidence. Its lock-path recheck
after creating the parent directory rejects a parent-link substitution before
the writer-lock file is opened.

Unexpected `ValueError` and `RuntimeError` from writer-lock stream opening,
including filesystem admission and raw descriptor construction, now receive
the same typed prepublication classification as `OSError`. The primary
stream error remains the cause, and any secondary descriptor-cleanup notes
remain inspectable on the typed error. No pointer update can be admitted
after a failed lock-open operation.

New persistent lock inodes are explicitly created with requested owner-only
`0o600` permissions before applying the process umask. Existing lock inodes
retain their permissions; acquisition still validates regular-file identity.
POSIX regression evidence checks the requested mode and absence of group,
world, and executable access bits on newly created lock files.

After acquiring the process lock,
the publisher rechecks every path component for links and confirms that the
lock pathname still identifies the acquired descriptor's device and inode.
A same-inode parent symlink or substituted/detached lock fails closed before
the publication body can execute.

The pointer writer also retains its acquired lock descriptor across transition
and referenced-generation validation. Immediately before mutable staging, it
rechecks the current lock-path device and inode against that held descriptor.
A real-directory replacement after pointer preflight cannot redirect a stale
writer into a new directory where it holds no serialization lock.

After the mutable temporary payload is flushed, a third held-lock identity
check runs immediately before atomic pointer replacement. Replacing the
persisted lock with an unrelated regular inode during staging therefore fails
before pointer commit, and the uncommitted temporary is reclaimed. These checks
narrow the race windows; they do not make external filesystem renames atomic.

Canonical output-path helpers reject empty or directory-only output names
instead of deriving hidden progress members in a working directory. Helpers
and direct sidecar reads reject embedded NUL and ill-formed or host-unencodable
Unicode filenames before storage access.

On POSIX, valid byte-oriented filenames represented through Python's
`surrogateescape` mechanism remain usable and round-trip through durable
sidecar publication and inspection. Immutable checkpoint/partial members and
the product checkpoint extractor also recover using those original byte paths.
Malformed output paths cannot create sidecar pointers or sibling writer locks.

Source provenance paths also reject NULs, unencodable surrogate text,
and directory-only names before publication. Valid POSIX byte-backed and
relative filenames remain allowed without filesystem existence checks.

Direct API admission is fail-closed as well as JSON admission. Runtime callers
must supply exact sidecar/resume-identity enums, strings, integers, and
immutable records. Direct resume identity schema admission also requires an
exact string before any comparison, rejecting arbitrary equality hooks and
string subclasses without leaking serializer/type exceptions.

Booleans cannot alias counters or sequence numbers, foreign objects do not leak
decoder/type exceptions, and direct JSON parsing requires an exact string
instead of accepting byte/bytearray aliases or leaking decoder `TypeError`.
Excessively nested JSON values that exhaust the parser stack are also reported
as typed progress or portable checkpoint failures, including CLI inspection.

Oversized JSON integer literals that hit the interpreter conversion
limit remain inside the stable sidecar error boundary, and impossible UTC
calendar timestamps are reported the same way. UTC timestamp ordering retains
all admitted fractional-second digits rather than relying on the six-digit
microsecond precision of Python `datetime`. Publication transitions, observed
follow transitions, and completion ordering therefore reject submicrosecond
regressions while treating trailing-zero representations as equal.

`ProgressTimer` validates every phase and monotonic-clock sample before mutating

timing evidence. Non-callable clocks and callback failures remain inside the
stable sidecar error boundary. Snapshotting also revalidates its internal
anchors and accumulated phase partition, so directly constructed or corrupted
timer state cannot be misclassified as verification time.

Both the phase timer and routine publication limiter retain their last
successful clock sample,
rejecting regressions between snapshots or suppressed writes even when the
new reading remains above the original phase or last-commit anchor. A failed
clock sample does not replace a prior accepted observation, and directly
constructed observation state must not predate its segment or last commit.
Neither mutable timer nor limiter state permits its accepted observation to be
reset to `None`: that would otherwise allow a later backward clock sample to
be accepted against only the weaker phase-start or previous-commit anchor.

Public path helpers
reject foreign objects instead of stringifying them, and direct reads require a
real `pathlib.Path` before filesystem inspection.

`write_atomic()` also validates every referenced checkpoint and partial payload
before moving the mutable pointer: the files must exist, hashes must match, and
partial byte counts must agree. Direct generation publication requires exact
immutable `bytes`; mutable or foreign aliases fail before hashing or creating a
generation file. Its read-transition-validation-replacement
transaction is serialized by a process-shared sibling `.lock` file so two
writers cannot both validate against one stale predecessor and then race the
mutable pointer backward. A caller therefore cannot publish a syntactically
valid sidecar that points at absent or corrupted generation bytes.

Partial-output reads admit at most the sidecar-declared byte count before
checking the complete payload hash and length. Direct generation publication
also rejects a mismatched declared partial length before hashing caller-owned
bytes; a malformed large partial cannot consume its full digest cost.
Immutable-generation collisions similarly read at most the proposed
immutable payload length, preventing oversized pre-existing files from forcing
unbounded reads. Opaque checkpoint bytes retain their existing unrestricted
payload contract.

Bounded reads also use the opened inode's observed size to keep untrusted
arbitrarily large declared counters from overflowing the host read-size API.
Ordinary hash and exact byte-count checks still decide final admission.

Atomic publication and directory durability confirmation are distinct commit
phases. `ProgressSidecarCommittedError` carries the exact `published_path` when
a failure is reported only after publication crossed its commit point. Its
`ProgressSidecarDurabilityError` subtype means parent-directory synchronization
failed after publication, so durability is unconfirmed rather than rolled back.

A directory-descriptor close failure after successful directory sync reports the
broader committed error because durability is already confirmed. If sync and
close both fail, the sync failure remains primary and close failure is secondary
evidence.

This ordering also applies when directory close raises `ValueError` or
`RuntimeError` rather than `OSError`. Confirmed sync retains the exact
committed path; failed sync retains typed uncertain-durability evidence and
records the close error as a secondary note.

Directory `fsync` failures of types `OSError`, `ValueError`, and
`RuntimeError` all retain uncertain-durability path evidence. A non-OS sync
failure remains primary even if the subsequent directory close also fails.

The same uncertain-versus-confirmed distinction now covers unexpected ordinary
`IndexError` and `OverflowError` during POSIX directory opening, `fsync`,
pre/post-sync inode admission, and close. Mutable pointer and immutable
checkpoint publication retain the exact published path: failed sync or identity
admission yields `ProgressSidecarDurabilityError`, while a close failure after
confirmed sync yields `ProgressSidecarCommittedError`. If sync and close both
fail, sync remains the cause with close recorded as a secondary note. Eighteen
red-first integrated publication cases establish this classification without
intercepting `BaseException` cancellation signals.

POSIX durability confirmation requires a directory descriptor rather than
accepting a regular file's successful `fsync`. The parent is opened with
`O_DIRECTORY` and `O_NOFOLLOW` where supported, and its path is checked for
symlink or junction components before opening and before and after sync.
Each `Path.is_symlink()` and `Path.is_junction()` decision now requires an
exact native boolean before any truth-value dispatch. Forged status objects
and integer approximations cannot certify an unlinked pointer, writer-lock,
checkpoint, or parent-directory path. Red-first pointer read/write cases
cover both probes; genuine false results preserve ordinary publication.
An unexpected ordinary filesystem or adapter exception during either link
probe is a typed prepublication error with the original fault as its cause.
Twelve red-first pointer read/write cases cover `OSError`, `ValueError`, and
`IndexError` without allowing an untyped exception to escape direct publication.
Platforms without `O_DIRECTORY` check the opened descriptor's directory type.

A linked parent or a parent replaced with a link during directory sync thus
fails closed with the original committed path recorded as uncertain durability.
Tests cover regular-file substitution, a linked parent, and a live parent swap
after sync.

The opened directory descriptor must also match the current nonfollowing
pathname's device and inode before and after `fsync`. This rejects a different
regular directory substituted after opening or during synchronization, for both
mutable sidecars and immutable checkpoint members. Such failures retain the
exact published path but do not claim durability; external swaps outside the
two checks remain a filesystem race rather than an atomicity guarantee.

Writer-lock release/close and immutable temporary-file cleanup failure after
durable publication follow the same committed-evidence principle. If a durable
checkpoint member commits before a later partial member fails prepublication,
the failure reports the checkpoint as the exact last committed path. After all
generation members commit, a mutable sidecar prepublication failure likewise
reports the last committed member until the pointer itself crosses commit.

Unexpected ordinary `IndexError` and `OverflowError` now preserve that same
member attribution across the remaining checkpoint/partial/pointer boundaries.
Fourteen red-first cases cover mutable and immutable final identity admission,
postlink inode inspection, durable immutable staging cleanup, second-member
payload sync failure, and pointer writer failure after one or both generation
members commit. The exact member known to have crossed commit is returned in
`ProgressSidecarCommittedError` with the original dependency fault as cause.
A failed partial never promotes a pointer; retained same-inode staging aliases
still use the existing bounded byte-checked recovery before retry. No such
failure is mistaken for an uncommitted generation or silently discarded.
These handlers contain ordinary `Exception`, not cancellation signals derived
from `BaseException`.

During lock unwinding, a later release or close failure is secondary evidence
when an acquisition, body, or release failure is already active. This
precedence also applies when an injected cleanup operation raises
`ValueError` or `RuntimeError` rather than a typed sidecar error. If cleanup
fails after durable pointer publication, those same unexpected error classes
retain the exact committed path via `ProgressSidecarCommittedError`.

Writer-lock release and close helpers also type unexpected `ValueError` and
`RuntimeError` with their original cause, without rewrapping an existing
`ProgressSidecarError`. When the failure follows a durable pointer commit,
the committed-error cause still identifies the original raw cleanup fault
rather than losing it inside the helper's typed wrapper.

Ordinary unexpected lock dependency exceptions such as `IndexError` and
`OverflowError` now follow the same lifecycle boundary. Stream opening, lock
acquisition, and acquired-inode inspection fail before pointer publication with
a typed original cause. Release and close failures after a durable pointer
commit instead raise `ProgressSidecarCommittedError` with that pointer's exact
path and their raw cause; earlier body errors remain primary with cleanup noted
secondarily. Fourteen red-first cases cover all three admission phases and
both teardown phases. This containment does not catch `BaseException`
cancellation or treat a failed lock operation as successful acquisition.

The lock stream's close result must also be the exact native `None` receipt:
a boolean, integer, or text success claim cannot certify teardown. Four
red-first post-commit regressions preserve the published pointer and raise
`ProgressSidecarCommittedError` for forged close receipts; a separate
prepublication regression preserves the original body error while attaching
its forged close receipt as secondary evidence. Native stream closure remains
unchanged for ordinary successes.

An existing `ProgressSidecarError` raised by a lock-open or lock-acquire
operation passes through unchanged, including its original identity and
attached diagnostic notes. Raw host exceptions still receive the typed
prepublication error boundary and preserve their underlying cause.

Unexpected `ValueError` and `RuntimeError` from lock acquisition or the
post-acquisition inode identity probe become typed prepublication failures.
Neither failure authorizes entry to the lock body, and stream teardown keeps
the acquisition or identity error primary.

Mutable replacement does not unlink the moved temporary pathname after
commit. Before replacement, mutable temporary-cleanup failure is retained
as secondary evidence
and cannot mask the primary publication failure.

Unexpected `ValueError` or `RuntimeError` from mutable temporary cleanup also
remains secondary to an active prepublication failure. For immutable generation
members, those errors preserve typed committed-path evidence after durability
confirmation, rather than hiding a previously published member.

Failures before publication retain ordinary `ProgressSidecarError` behavior
and do not gain committed-path evidence.

Failed payload-stream ownership transfer closes the raw temporary descriptor,
while cleanup failure remains secondary to the stream-open failure.
The same precedence applies when raw descriptor cleanup raises `ValueError` or
`RuntimeError`, not only `OSError`.

Read stream setup failures retain their primary error even when raw descriptor
cleanup fails; the cleanup exception is attached as secondary evidence.

POSIX directory durability confirmation also admits only a native `None`
`os.close` completion after the directory fsync. Four red-first forged-result
cases keep the committed path with a typed close failure instead of silently
claiming successful cleanup; two additional cases preserve the original fsync
failure and attach a false close receipt as secondary evidence. The reported
committed-versus-uncertain distinction is unchanged for native close errors.

Both pointer and immutable checkpoint readers also require a native `None`
stream-close receipt before they admit verified bytes. Eight red-first tests
reject forged boolean, integer, or text completion reports without losing
raw descriptor ownership. Two additional failure-path tests preserve the
original read error and attach the malformed close receipt as a secondary
note. This does not turn a read into an atomic filesystem snapshot.

Temporary payload-stream teardown likewise keeps an
earlier write, flush, or file-sync failure primary when close also fails.

The staged payload stream's close completion must be the native `None` receipt.
Eight red-first pointer/checkpoint writer cases reject forged boolean,
integer, or text completion before publication, leaving no durable member.
A separate primary write failure test keeps the write error and attaches an
invalid close receipt as secondary evidence, while descriptor closure remains
verifiable.

A crash after writing a later generation but before replacing the sidecar leaves
the previously referenced generation intact and resumable. Unreferenced newer
generations are ignored until a valid sidecar publishes them. `ProgressTimer`
uses an injectable monotonic nanosecond clock and exclusive active, paused,
verification, serialization, and checkpoint phases to construct the exact timing
fields without UTC arithmetic.

`ProgressWriteLimiter` accepts one explicit positive monotonic interval.
Repeated valid queued/running updates may be suppressed until it passes. The
first queued-to-running transition is always published, because eliding it
would prevent a strict queued-to-completed or queued-to-checkpointed writer
transition. Any checkpoint-generation advance bypasses suppression even if
its status is still `running`, as do checkpointed and terminal snapshots.

The limiter retains the last committed immutable sidecar, including after a
post-commit durability failure, so a routine candidate that violates its
monotonic transition rules cannot be silently discarded. Instead, the
serialized durable writer checks the current pointer and decides admissibility:
other processes may have advanced the job since the local last commit. Valid
routine updates remain rate-limited; status, sequence, partial-reference, or
counter regressions never receive false success from the suppression path.

The interval begins at the post-publication monotonic sample, not at the start
of a potentially slow write. Only successful or post-commit-failing writes
consume the limiter window, so a prepublication failure can retry immediately.
A limiter is caller-local to one job: after its first committed sidecar, its
output progress path, operation ID, and job start timestamp stay fixed. Reusing
it for a second job fails before rate suppression can hide a missing first
publication; a separate job must create a separate limiter.

A writer result, including the published path carried by a post-commit error,
consumes the limiter window only when it names the candidate's exact native
progress-pointer `Path`. A string, subclass, or different destination is
rejected before caching the commit; the next valid publication can still run.
A rejected post-commit error retains the original failure as its cause. This
receipt admission is not independent filesystem attestation.

Directly constructed limiter state also requires every prior-commit timestamp
to have a matching, fully validated committed sidecar; an orphan timestamp or
malformed cached record cannot suppress a new job or authorize a write. Cached
schema and timing corruption fail before sampling the clock or publishing.

A failed post-commit clock sample retains committed-path evidence, falls back to
the pre-write sample for throttling, and cannot mask an earlier durability
failure.

`malbolge-checkpoint-v1` now supplies a canonical backend-neutral envelope for
opaque resumable state. The envelope binds the sidecar compatibility
fingerprint, checkpoint sequence, stage, completed-unit count, caller-owned
versioned state codec, payload SHA-256, and canonical base64 payload while
intentionally omitting CPU/CUDA backend identity. Decoding first requires the
envelope bytes to match the sidecar checkpoint digest, then revalidates all of
those fields and rejects malformed, noncanonical, or differently identified
state. Metadata discovery validates the stored codec identifier before decoding
the opaque state bytes, even when no expected codec was supplied by the caller.

The complete envelope's exact canonical JSON spelling is now admitted before
base64 decoding, rejecting alternate whitespace, escaped-key aliases, and
missing line termination without interpreting opaque state.

The envelope does not define compiler-stage semantics; concrete compiler/search
state codecs remain owned by their producing subsystems.

The accelerator application now supplies one concrete search codec,
`evaluated-search-prefix-evidence-v1`. It canonically binds the exact
`SearchRequest`, a fingerprint over evaluator identity plus every candidate
identity/payload byte, total candidate count, and an immutable request-order
prefix of completed `CandidateEvidence`. Backend and device identity are
omitted, so byte-identical CPU/CUDA evidence has one durable representation.
Restore requires the current request and batch to match exactly.

Restore preflights exact-typed search identity, declared total and completed
counts, and the requested evidence-list length before decoding opaque payloads.
All candidate identities and payload header types are checked in request
order before decoding the first base64 payload. The normalized JSON
spelling is checked against the exact checkpoint bytes before base64 decoding;
missing line termination and whitespace aliases are rejected early. Malformed
counts, boolean aliases, and later nonprefix evidence also fail without
consuming untrusted evidence payload bytes.

The search codec also wraps JSON parser-stack exhaustion as a stable typed
checkpoint error instead of leaking `RecursionError` to resume callers.

`evaluated-search-prefix-resume-v1` now consumes that codec for ordinary
evaluated search. It rebuilds and validates the exact candidate batch, evaluates
only the unfinished request-order suffix through the selected backend, combines
restored and fresh evidence, reruns the ordinary selector, and checks proposal
membership. Fixed-width indexed candidate storage remains packed across suffix
projection. Restored evidence remains untrusted and does not bypass independent
verification.

`prepared-evaluated-search-prefix-resume-v1` applies the same evidence codec to
prepared search without downgrading to ordinary evaluation. Resume reconstructs
the strategy-owned prepared projection, requires the checkpoint to match that
exact evaluation batch, re-prepares only the unfinished projected suffix, and
then reruns prepared proposal selection against the original full candidate
batch. Ordinary batch preparers are reusable for suffix state automatically;
selection-aware strategies must declare an explicit `resume_preparer`. Rotate
and crazy target strategies bind their primitive suffix preparers explicitly.

Rotate-target and crazy-target expose target-owned resume factories that reuse
the exact ordinary strategy definitions rather than reconstructing selection
behavior at the call site.

Focused differential evidence now covers both accelerator-backed search
strategies. Rotate-target and crazy-target each produce byte-identical CPU/CUDA
checkpoint payloads, resume CPU-produced state on CUDA, resume CUDA-produced
state on CPU, and match uninterrupted CPU proposals. Prepared resume now proves
the same bidirectional backend neutrality: crazy-target carries a non-empty
partial prefix across CPU-to-CUDA and CUDA-to-CPU execution, while rotate-target
proves its one-item completed projection is byte-identical and accepted by both
backend consumers. Later compiler-execution CPU/CUDA resume equivalence remains
open.

Canonical typed-IR durable state is already backend-identity neutral.

The optimizer's TOML parser result admits only exact native dictionaries and
exact native string keys before iterating or comparing names. Foreign mapping
or key subclasses cannot invoke their custom iteration or equality methods,
including when a parser dependency returns a nonstandard object.

The optimizer's upstream TOML loader also admits exact platform-native
`pathlib.Path` inputs and rejects NUL or unencodable Unicode pathnames before
filesystem calls. Valid POSIX `surrogateescape` byte paths continue to round
trip unchanged, as do explicitly selected symlink aliases.

The optimizer's upstream TOML search-configuration loader applies the same
native-descriptor and native-`stat_result` admission before reading regular
source fields or transferring stream ownership. A failed TOML stream transfer
closes its raw descriptor, preserves the primary failure over any secondary
close fault, and exposes an exact configuration error (without changing the
existing explicit symlink-alias behavior). The direct TOML parser rejects
non-native text and string subclasses before invoking `tomllib`, while deeply
nested TOML that exhausts the parser stack returns an exact
`SearchConfigurationError` rather than leaking `RecursionError` to the CLI.

The external optimizer runner additionally admits exact native nonnegative
C-int file descriptors for both binary problem inputs and resume checkpoint
files before any `fdopen` ownership transfer. Boolean, negative, text, foreign
integer-subclass, and overflowing open receipts fail with configuration status
without touching an unrelated host descriptor. Native descriptors still require
the existing stable regular-file inode/size/timestamp checks; pathname and
opened-descriptor metadata must also be exact native `os.stat_result` receipts
before inspecting fields. An integer alone is not filesystem provenance.
If binary stream ownership transfer fails, the runner closes the still-owned
raw descriptor and preserves the original failure
over any secondary close error. This applies to both problem and checkpoint
inputs and does not grant the resumed evidence acceptance authority.

The external optimizer runner now accepts `--resume-checkpoint PATH` for
rotate-target and crazy-target evaluated-search checkpoint payloads. It
preserves
configured-versus-actual backend identity, retries accelerator execution failure
through the CPU reference route, rejects unsupported algorithms and incompatible
checkpoint state, and records checkpoint SHA-256 plus
`evaluated-search-prefix-resume-v1` in resumed JSON output. Fresh-search JSON is
unchanged.

The optimizer TOML, binary problem, and checkpoint loaders now also contain
ordinary foreign stream read and close exceptions as typed configuration
rejections. File evidence is not published after a failed stream finalization;
existing exact typed source validation is preserved and process-control
interruptions remain unhandled for their caller.

Opened optimizer TOML, binary problem, and resume-checkpoint streams now
verify that the stream's `fileno()` is an exact native integer matching the
originally opened raw descriptor before any descriptor metadata probes. All
subsequent probes use that admitted raw descriptor, not repeated foreign
`fileno()` calls. Invalid, boolean, oversized, subclassed, and substituted
stream descriptors are rejected without dereferencing unrelated host FDs.

Both the optimizer binary-file reader and its upstream TOML reader admit only
exact native immutable `bytes` from an opened stream before measuring the
receipt length, checking stable inode metadata, or decoding/searching. Foreign
stream return values and bytes subclasses fail with typed configuration status
instead of executing their methods or yielding untrusted evidence.

Both configuration and binary file ingress wrap foreign `OSError` subclasses
without executing their overridable string hooks: exact built-in native OS
errors retain their details, while foreign exceptions contribute only their
class name to the typed configuration diagnostic. This applies at pathname
metadata probes and file open, keeping the original exception as cause.

The optimizer search CLI additionally admits only native `list[str]` or
`tuple[str, ...]` direct argument vectors (and a native process `sys.argv`)
before invoking `argparse`. Non-string elements, hostile collection/string
subclasses, and foreign vector objects return status 2 without invoking their
indexing, equality, or iteration hooks.

The optimizer's final JSON-line publication now requires the exact native
integer character count from stdout and a native `None` flush completion before
reporting successful search. Short, absent, boolean, exaggerated, or otherwise
foreign write/flush receipts fail with status 2. Unexpected ordinary stdout
write or flush faults also become typed failures rather than tracebacks. A
partial record cannot be retracted and must not be treated as accepted evidence
when the command exits nonzero. Error diagnostics are best-effort and flushed;
a broken stderr sink cannot turn a rejection into a success or traceback.

Direct Python `read()` permits copies of sidecar records used as crash
fixture inputs, preserving the original declared progress path without
publishing state. Operator CLI inspection instead requires the supplied file
to occupy its declared canonical `progress_path`. Relative filenames are
admitted when they refer to the same lexically normalized absolute path,
including `..` segments, without following symlinks. Relocated pointers
cannot impersonate another live job during
summary, follow, checkpoint discovery, or binary state extraction.

Operator text output for summary, checkpoint discovery, and follow status now
uses a shared typed stdout boundary. Unexpected `OSError`, `ValueError`, or
`RuntimeError` during writing returns the command's stable failure status;
follow additionally rejects a failed flush instead of accepting an incomplete
terminal record. An output stream must report the exact integer character count;
boolean, missing, short, negative, and exaggerated counts are rejected even
without a raised write exception.

Each operator record must flush successfully
before the command reports success; neither a rejected count nor a failed flush
can authorize follow completion or a one-shot inspection result. No partially
emitted text becomes recovery authority. The `--help` usage record obeys the
same exact-write and flush admission; incomplete or unflushed help returns a
nonzero status with a stable diagnostic rather than falsely claiming success.

Error reporting is best-effort: a broken, closed, or invalid stderr stream may
prevent diagnostic delivery but cannot convert a rejected inspection,
extraction, follow, help, or usage operation into an uncaught stream exception
or successful exit. The original error status remains authoritative.

Direct operator entry rejects a non-native argument vector or any non-native
string argument before invoking string equality or constructing filesystem paths.
Invalid direct-call arguments return usage status 2, including hostile list and
string subclasses; valid process argv and exact native `list[str]` callers keep
their existing help and inspection behavior. This checks input shape, not the
trustworthiness of an otherwise well-formed filename.

All operator modes now contain even unexpected ordinary dependency and stream
exceptions at the outer CLI boundary. A failed inspection, checkpoint metadata
read, binary extraction, follow, or help request returns status 1 with a
sanitized diagnostic rather than escaping a traceback or claiming success.
Unexpected stderr write/flush exceptions also retain the original nonzero
status. This boundary does not intercept process-control exceptions such as
`KeyboardInterrupt` or confer validity on partial stdout.

Diagnostics are flushed on the best-effort path; errors during the flush
also preserve the original failure status. Absent standard streams and
noncallable output methods follow the same rule,
including failures to acquire a usable binary stdout stream before extraction.

Binary checkpoint extraction requires an exact integer stdout write count
and a successful flush after full state validation. A short, invalid, or
failed write returns failure; callers must ignore any bytes received from a
failed invocation instead of treating partial stdout as recoverable state.

Unexpected `OSError`, `ValueError`, or `RuntimeError` from binary stdout write
or flush also produce a typed extraction failure and a nonzero operator exit
status.
The original output error is retained as the cause, without making any
partially emitted bytes authoritative checkpoint data.

Eight red-first direct sink regressions extend the same typed write/flush
boundary to unexpected ordinary `IndexError` and `OverflowError` for both
binary extraction and operator text. The two writers preserve the precise
original exception as the cause of `ProgressSidecarError`, and failed write
attempts never proceed to flush. This applies beneath the existing nonzero
CLI exit boundary without claiming that already emitted output can be rolled
back or intercepted `BaseException` cancellation signals.

The progress-sidecar inspector provides two verified portable-checkpoint views.
The reference inspector requires an operand for each `--checkpoint-info`,
`--extract-checkpoint`, and `--follow` mode flag. A bare flag returns usage
status 2 without treating the option name as a progress-pointer filename;
other single positional pathnames continue to use regular inspection.

`--checkpoint-info PROGRESS.json` validates the mutable sidecar, immutable
generation bytes, outer checkpoint digest, resume identity and position,
canonical envelope, and inner payload digest before reporting only checkpoint
sequence, stage, completed units, state codec, and payload SHA-256.
`--extract-checkpoint STATE_CODEC PROGRESS.json` performs the same durable-state
admission, additionally requires the caller's expected codec, and emits exact
opaque state bytes to binary stdout. Together these provide an operator bridge
from `malbolge-progress-v1` into codec-aware consumers without allowing unknown
checkpoint state to execute automatically.

`--follow PROGRESS.json` adds continuous read-only inspection over the same
validated sidecar summary. It emits the initial state, suppresses unchanged
polls, emits each later sampled change, and exits after emitting a terminal
cancelled/completed/failed state. Observed transitions retain stable job
identity, monotonic timing/unit evidence, immutable same-generation payload
references, and nondecreasing checkpoint sequence.

Polling may skip intermediate checkpoint generations or the transient
`running` publication between `queued` and `checkpointed`/`completed`. The
observer admits these reachable sampled states, but the writer still requires
each immediate lifecycle transition to be valid. Sequence, elapsed-time, and
identity regression remain rejected. The reference poll interval is one second.

The optimizer still consumes an explicit extracted file. Typed-IR compiler
composition now has `resume_typed_ir_from_progress()`, a composition bridge that
invokes the verified extractor for `malbolge-typed-ir-v1` and immediately reruns
complete typed-IR checkpoint admission.

The typed-IR bridge now owns one bounded inspector child transport: a
60-second direct-child deadline, a 64 MiB opaque-state stdout budget, and an
8 KiB diagnostic stderr budget. Both pipes are drained concurrently to avoid
blocking a valid state larger than the operating-system pipe buffer. Timeout,
truncated output, excessive output, diagnostics, and child failure are rejected;
spawn failure retains its separate launch error.

These resource limits apply to the typed-IR Rust bridge and, separately,
to the ternary Rust bridge; they do not constrain the Python sidecar service.
The ternary bridge now uses its own bounded channel-driven transport with the
same 60-second direct-child deadline, 64 MiB state budget, and 8 KiB stderr
budget. Concurrent readers emit one bounded completion each, and neither stage
accepts partial output from an inspector failing resource or status admission.
Timeouts and output overruns terminate and reap the direct inspector child;
a Linux regression independently verifies that a timed-out PID disappears.

Typed-IR extraction rejects a direct inspector's nonzero exit immediately
without waiting for pipe holders to close. The Linux regression launches a
three-second inherited-pipe descendant from a failing inspector and confirms
that rejection occurs before the descendant's natural exit.

Both compiler inspector transports now also reject a completed nonempty
stderr stream immediately, even when a successful direct child leaves stdout
open in an inherited-pipe descendant. Linux regressions use a three-second
stdout holder and require prompt failure without waiting for natural EOF.
Additional marker fixtures prove that rejected diagnostics also terminate the
ordinary descendants before they can perform delayed filesystem writes.

Linux startup-isolation fixture wrappers are published by a short-lived
`/usr/bin/install` child from non-executable source files, rather than being
written as executable inodes by the multithreaded test process. This keeps
writable wrapper descriptors out of unrelated concurrent test forks and
prevents spurious `ETXTBSY` launch failures. The inspector launch policy,
Python isolated startup requirement, and poison-marker checks remain
unchanged. Repeating the default-threaded compiler-IR suite 50 times passed
after this fixture isolation; two of 25 runs had failed before the change.

Both Rust compiler-stage inspector transports now require explicit
directory-qualified interpreter paths. Bare executable names are rejected as
launch failures before host PATH lookup, rather than admitting an unrelated
zero-exit executable and empty checkpoint state. Their existing bounded pipe
and deadline semantics remain unchanged. Linux positive fixtures also verify
successful checkpoint extraction through directory-qualified relative Python
interpreter paths in both compiler stages.

Inspector script arguments now follow Python's `--` option terminator.
A dash-prefixed script name cannot turn the interpreter into a version/option
command; the special lone `-` stdin-script argument is rejected before spawn.
Typed-IR and ternary regressions reproduce the former misclassification
and require transport rejection rather than accepting empty stdout.

Both stage transports invoke their configured Python interpreters in isolated
mode before the option terminator. This ignores inherited Python import-path
and startup environment variables while preserving explicit inspector paths.
Focused stage regressions require the child to report isolated mode; the
production resume bridges still independently validate restored IR bytes.

Linux subprocess fixtures further poison both PYTHONPATH with a side-effect
sitecustomize module and PYTHONHOME with an invalid root, then require exact
checkpoint bytes without the injected marker. Both compiler stages use
separate temporary fixture namespaces for parallel-suite isolation.

On Linux, both transports isolate each inspector in a new process group and
terminate ordinary descendants after both successful and rejected extraction,
including those that redirected all standard streams before the parent exited.
Regression fixtures verify that inherited-pipe holders and redirected-pipe
children cannot write delayed markers after a deadline or successful return.
Other platforms retain direct-child termination, and deliberately detached
Linux sessions are outside this bounded process-group claim.

The product `malbolge` CLI now exposes
`--checkpoint-info PROGRESS.json`,
`--extract-checkpoint STATE_CODEC PROGRESS.json`, and
`--follow-progress PROGRESS.json`. Command-line composition selects the
repository-pinned Python 3.14.7 interpreter plus this trusted inspector and
delegates metadata validation, binary-safe extraction, or continuous
validated summary streaming without parsing sidecar JSON in Rust.

The product CLI now launches that pinned interpreter with Python isolated
mode, so ambient PYTHONPATH, PYTHONHOME and user-site modules cannot
redirect startup or inject sitecustomize before the trusted inspector starts.
End-to-end evidence
provides an intentionally hostile module path and requires no marker write
for checkpoint inspection, checkpoint extraction, or progress following.
All three missing-pointer diagnostics still come from the verified inspector.
A separate positive extraction fixture under the same poisoned Python startup
environment also requires exact verified binary state, including NUL and 0xFF,
without importing the hostile module.

Product compiler resume selection/wiring remains
open because no product compilation command yet consumes restored typed IR.

Compiler integration tests now publish real canonical typed-IR generations
through the production Python sidecar writer, inject process death at every
checkpoint/pointer publication boundary relevant when no partial artifact is
present, and resume through the Rust composition bridge plus production
inspector. Before pointer replacement, resume restores the previous committed
generation; after pointer replacement, it restores the new generation. The
fixture deliberately moves from a CPU sidecar to a CUDA sidecar at generation
two, so the same matrix also exercises backend-neutral compiler-state handoff.

Child-process crash fixtures now terminate after temporary bytes are flushed but
before file synchronization for checkpoint, partial, and sidecar writes;
immediately before or after checkpoint/partial atomic publication; after
checkpoint/partial directory durability confirmation but before immutable
temporary cleanup; after a durable checkpoint; immediately before sidecar
publication; after the mutable sidecar temporary file is durable but before
atomic pointer replacement; after replacement but before directory durability
confirmation; and immediately after sidecar directory durability confirmation.

The same 14 child-process crash boundaries now cover two successive
`running`-status portable checkpoints with real partial payloads. Each recovery
accepts only the state and partial bytes from the last committed pointer,
including when the new immutable generation exists but is not yet referenced.

Canonical typed IR now supplies one concrete compiler-state codec,
`malbolge-typed-ir-v1`: validation-gated canonical bytes can be restored through
`canonical_module()` with exact-tag, bounded-length, UTF-8, trailing-byte, full
IR-validation, and byte-for-byte re-encode checks. The typed-IR stage now has
a single `enter_typed_ir_stage()` handoff that accepts either normalized
frontend evidence or canonical checkpoint bytes and returns the same admitted
module type. Compiler composition can now directly consume a progress-sidecar
path through the explicit verified composition bridge; it still does not
publish
that state itself. Generic checkpoint metadata discovery remains available
through the progress inspector.

Pre-layout ternary IR now provides the next compiler-state resume stage. Its
`malbolge-ternary-ir-v1` codec is admitted through a single fresh-or-checkpoint
`enter_ternary_stage()` handoff, and `resume_ternary_from_progress()`
delegates durable envelope and codec validation to the trusted inspector before
revalidating the extracted program bytes. Integration evidence publishes two
real canonical ternary generations with the production writer and injects
process death at ten checkpoint/pointer boundaries. Pre-pointer crashes
restore the prior CPU-labelled generation; post-replacement crashes restore
the new CUDA-labelled generation through the production inspector.

Product CLI metadata inspection, explicit-codec binary checkpoint extraction,
and continuous validated progress following are now wired through the trusted
inspector. Product compiler resume selection/wiring and compiler-stage codecs
beyond ternary lowering, crash injection beyond the ternary stage and final-
artifact publication, and later compiler-execution CPU/CUDA resume equivalence
remain unimplemented.

### Sidecar Schema

The first accepted schema is identified by `malbolge-progress-v1`. The JSON
object must contain at least:

- `schema`, `operation_id`, and `status`;
- requested output path and canonical sidecar/checkpoint paths;
- source path plus cryptographic source identity;
- target profile ID and fingerprint;
- exact lowercase 40-hex Git `repository_revision`, toolchain fingerprint,
  algorithm ID/version, and seed when applicable;
- backend kind plus device identity when an accelerator is used;
- current pipeline stage, checkpoint sequence, completed units, and total units
  when the total is knowable;
- UTC `started_at`, `updated_at`, and optional `completed_at` timestamps;
- persisted `active_elapsed_ns`, `wall_elapsed_ns`, verification time,
  serialization time, and checkpoint overhead;
- checkpoint compatibility fingerprint and checkpoint SHA-256;
- partial-output byte count/hash when a partial artifact exists;
- stable diagnostic code and message for failed or cancelled jobs.

Percent completion is emitted only when the denominator is stable and known.
Unknown totals remain `null`; the tool reports counters and stage identity
instead of inventing a percentage.

### Operator inspection

The reference inspector prints one exact key/value summary without rounding
scientific timing:

```powershell
.dependencies/python/3.14.7/Scripts/python-jig.cmd `
  src/automation/repository/composition/scripts/progress_sidecar.py `
  output.malbolge.progress.json
```

The summary includes status, stage, completed/total units, active/wall/paused
nanoseconds, verification/serialization/checkpoint nanoseconds, and canonical
progress/checkpoint/partial paths. The JSON sidecar remains the machine-readable
authority; this line is an operator view over the same validated record.

Path values in the summary use percent-encoded filesystem bytes with `/`
separators preserved, keeping each progress update on one line even if the
original filename contains spaces, tabs, newlines, or non-UTF-8 POSIX bytes.
Decode a displayed path with URL percent-decoding to bytes, followed by the
host's filesystem decoding; `none` denotes an absent checkpoint or partial.
The durable sidecar JSON retains its original canonical path spellings.
The operator renderer corroborates both the filesystem-byte encoding and the
percent-encoded spelling against their import-bound native providers before
emitting a status record. Eight red-first substituted-provider receipts reject
foreign path identities, injected status lines, missing/foreign results, and
noncanonical path text without emitting an apparently successful CLI status.
A source-faithful delegated percent encoder remains valid. These checks guard
local display consistency, not hostile filesystem implementations or trusted
library internals.
Invalid UTF-8 is converted to the same stable inspection failure as malformed
schema or missing storage rather than escaping as a decoder exception.

A verified inner checkpoint payload can be extracted without trusting the
mutable pointer or outer envelope directly:

```powershell
.dependencies/python/3.14.7/Scripts/python-jig.cmd `
  src/automation/repository/composition/scripts/progress_sidecar.py `
  --extract-checkpoint evaluated-search-prefix-evidence-v1 `
  output.malbolge.progress.json > search.resume.json
```

The output bytes are exact and binary-safe. Extraction emits nothing when the
sidecar, referenced generation, outer digest, resume position, state codec,
canonical encoding, or inner payload digest is invalid.

Compiler composition now provides an explicit Fresh-versus-Progress selector
for both implemented resumable stages. Typed IR chooses normalized frontend
evidence or verified typed-IR progress extraction; ternary lowering chooses an
admitted typed-IR projection or verified ternary progress extraction. The
selectors preserve route-specific failure identity and do not parse sidecar
JSON, portable checkpoint envelopes, or payload bytes outside each stage's
existing admission boundary. The future top-level compiler/CLI must compose
these selectors once a product C-to-Malbolge pipeline exists.

## Bounded Acceptance (2026-11-16)

- The durable sidecar/profile/source identity is portable. Opaque solver
  continuation state is backend/codec-specific unless the schema advertises
  and proves a compatible cross-backend codec. Accepted CPU/CUDA-equal
  checkpoint records below are evidence for *those* strategies only, not
  proof that all future search algorithms share identical checkpoints.
- P2 is satisfied by a real CPU stage checkpoint/restart, atomic generations,
  compatible-resume rejection and no partial final program. A GPU job may
  restart using a supported backend-specific checkpoint, or start fresh when
  no compatible codec exists. New CPU/GPU schedules may produce different
  independently verified artifacts; equal bytes are not a general contract.

## Invariants

- Checkpoint and partial generations are immutable and sequence-addressed.
- Generation payloads use write-to-temporary, flush, and atomic no-replace
  publication before the canonical sidecar pointer is replaced. Windows uses a
  same-directory no-replace rename instead of requiring hard-link support;
  POSIX uses a same-filesystem hard link. A collided destination is re-read to
  prove byte identity; collision admission also requires a regular single-link
  inode before and after this read, with stable device/inode identity. This
  rejects pre-existing or newly linked foreign aliases even when bytes match,
  so byte-identical collision reuse cannot certify externally mutable state.

  The immutable publisher also retains the exact fsynced staging inode on a
  new no-replace publication, or the admitted collision inode on reuse. Its
  first post-publication pathname stat must still identify that inode; an
  intervening byte-identical pathname replacement cannot silently become the
  durability or final-verification baseline. An observed swap fails with
  committed-path evidence and cannot publish a new progress pointer. This
  check does not promise an atomic snapshot against adversarial later writes.

  One narrow recovery case preserves post-commit cleanup failure semantics: if
  the collision has exactly two links, and the extra link is the sole
  same-inode sibling matching the writer's temporary naming convention, the
  retry first validates the collided bytes through a bounded, stable-inode
  read against the proposed generation. It then rechecks the collided inode,
  link count, timestamps, and alias identity before unlinking that staging
  entry and rechecking single-link identity. Recovery repeats nonfollowing
  regular-inode admission immediately before unlink to reject an unrelated
  replacement inserted after the full alias check, leaving that foreign entry
  untouched; this remains subject to a final pathname check-to-unlink race.

  A mismatched, oversized, or concurrently rewritten collision leaves the
  suspected alias untouched; a
  foreign alias without that narrow recovery path remains rejected. Recovery
  inventories at most 4,096 physical directory entries, counting unrelated
  siblings; a larger inventory fails closed without unlinking a retained alias.
  For ordinary basenames the staging prefix retains the destination's
  literal filename and exact suffix: `?`, `*`, and `[` in a valid POSIX
  filename are never treated as wildcards. When the filesystem-encoded
  direct prefix would exceed 128 bytes, mutable pointer and immutable
  generation writers instead use the reproducible compact prefix
  `.progress-` followed by 24 lowercase SHA-256 hex digits and a period,
  derived from the full destination basename.
  Both writers use this prefix for exclusive temporary creation; immutable
  recovery searches the identical prefix. The digest is a naming hint,
  never an identity authority: retained aliases still require the original
  regular inode, exact content, link count and eight-character stage token.
  Valid long target names no longer fail solely because their temporary
  name would exceed the filesystem's per-component length limit. A mutable
  pointer with a valid 253- to 255-byte basename also receives a compact,
  stable 64-hex-digit SHA-256 sibling lock instead of an overlong `.lock`
  suffix. Shorter pointer basenames continue sharing their legacy lock path.
  Both digest thresholds operate on filesystem-encoded basename bytes;
  distinct long multibyte names and cross-process lock contention are tested.
  Stage recovery also uses bytes, not Unicode code-point counts. Positive
  recovery fixtures include long multibyte UTF-8 and POSIX `surrogateescape`
  basenames.
  A full checkpoint/partial/pointer publication fixture also exercises a
  long output whose immutable member names remain valid but whose old
  staged names exceeded POSIX component limits.

  Furthermore, recovery accepts only the eight-character
  lowercase/digit/underscore temporary token
  format emitted by the pinned Python 3.14 `mkstemp`, not arbitrary
  temporary-looking suffixes. Legitimate retained aliases for these literal
  filenames remain recoverable. The token is only an accidental-match guard,
  not proof that a same-pattern entry was created by this writer; an adversary
  with directory-write access and the expected spelling can still forge it.

  If the destination disappears or becomes unreadable during the collision
  check, publication fails with the stable sidecar error rather than leaking
  a raw filesystem exception. These checks remain subject to post-admission
  filesystem races. Canonical sidecar,
  writer-lock, checkpoint, and partial-generation paths reject symlink or
  junction components
  from the leaf through the ancestor chain; a byte-identical redirected target
  is not accepted as mutable or immutable state.
- A rejected transition, malformed direct API value, missing generation, or
  payload/hash/length mismatch never replaces the last valid sidecar. Concurrent
  writers serialize transition validation and pointer replacement through the
  same persistent sibling lock path.
- Publication commit and parent-directory durability confirmation are separate.
  A synchronization failure after atomic replacement or immutable publication
  reports the exact committed path and never claims that the prior state was
  restored.
- The final `.malbolge` path is published atomically only after independent
  verification succeeds.
- Resume compatibility binds source identity, target profile, exact repository
  revision, toolchain fingerprint, algorithm version, seed, and checkpoint
  schema.
  Any mismatch is rejected unless an explicit reviewed migration exists.
- Device-local memory is not the only copy for jobs that promise recovery.
  GPU jobs emit a versioned checkpoint with portable source/semantic metadata
  and a declared state codec. A CPU reader can inspect the metadata and reject
  an incompatible codec; it need not decode arbitrary GPU-native state.
  Cross-backend restoration requires proven codec compatibility, not a promise
  of identical GPU/CPU scheduling. `malbolge-checkpoint-v1` carries no backend
  or device identity; an opaque payload is canonical within its owning codec
  and must not be mistaken for universally portable solver state.
- `active_elapsed_ns` is accumulated from monotonic clock segments. UTC wall
  timestamps provide chronology but never replace monotonic duration
  measurement.
- Paused time, checkpoint overhead, verification, serialization, and active
  compute/search time remain distinguishable for scientific analysis. Their
  exclusive nanosecond counters exactly partition `wall_elapsed_ns`.
- The sidecar is evidence and recovery state, not semantic authority. Source,
  target profile, compiler, verifier, and accepted artifact determine meaning.
- Routine progress writes are rate-limited by an explicit positive monotonic
  interval so checkpointing does not become an unmeasured dominant cost. The
  first routine write is eligible immediately; queued-to-running, any
  checkpoint-sequence advance, checkpointed, and terminal states bypass
  suppression.
- A suspicious transition compared with the last committed sidecar reaches
  the authoritative writer instead of being ignored, even when another
  process has since advanced the pointer.
- Only attempts that cross publication commit start a new rate window.
  Suppressed writes still advance the limiter's monotonic observation floor;
  a later regressed sample is rejected without permitting an unnecessary
  write. Mandatory checkpoint and terminal publications also require
  nonregressed clock samples, even though they bypass rate suppression.

## Failure Behavior

On orderly cancellation or a handled failure, the job writes one final sidecar
state and preserves the most recent valid generation. On abrupt process or host
failure, restart follows only the last atomically committed sidecar pointer.
Later unreferenced generation files cannot invalidate that pointer. Missing,
stale, overwritten, or incompatible generation data is rejected with a stable
diagnostic and never guessed into validity.

Sidecar reads, writer-lock lifecycle, and mutable or immutable pre-publication
failures are likewise translated into the stable sidecar error boundary rather
than leaking host filesystem exceptions. Both direct pointer updates and
checkpoint generation publication use a non-following metadata probe: only
an absent pointer is accepted as new, while permission and other metadata
errors produce a typed failure before any durable generation is published.

Unexpected `ValueError` and `RuntimeError` faults during temporary
checkpoint, partial, or sidecar file synchronization remain in the typed
publication boundary. A partial-write failure after a durable checkpoint
retains the checkpoint as last committed path, and a sidecar-write failure
after both immutable members retain the partial as last committed path.
An earlier failure before the first checkpoint commit remains a typed ordinary
publication error without inventing committed evidence.

Post-commit failures preserve the
committed path through `ProgressSidecarCommittedError`; directory-sync failures
use its `ProgressSidecarDurabilityError` subtype, while later lock cleanup
failures report that the pointer committed durably before cleanup failed.

If checkpoint persistence fails, the job may continue only when the caller
explicitly accepts non-resumable execution. Public CLI defaults fail closed for
jobs that requested resumability.

## Verification

- Schema tests validate every required field, status transition, and unknown-
  total representation.
- Crash fixtures terminate a child process after temporary bytes are flushed but
  before file synchronization for checkpoint, partial, and sidecar writes;
  immediately before or after checkpoint/partial atomic publication; after
  checkpoint/partial directory sync but before immutable temporary cleanup;
  after immutable staging cleanup but before its second POSIX directory sync;
  after a durable checkpoint; immediately before sidecar publication; after the
  mutable sidecar temporary file is durable but before atomic pointer
  replacement; after replacement but before directory durability confirmation;
  and immediately after sidecar directory durability confirmation. Restart
  observes the last pointer
  that actually crossed atomic replacement at each boundary.
- Prepublication durability tests inject temporary-file synchronization failure
  for immutable checkpoint and mutable sidecar writes, prove no canonical path
  crosses commit, clean the temporary pathname, and preserve any prior pointer.
- Durability-failure tests inject parent-directory synchronization failure
  after checkpoint, partial, and mutable sidecar publication and retain the
  exact committed path as evidence. POSIX tests additionally reject failures
  in each member's post-staging-unlink directory sync before publishing the
  progress pointer; collision reuse does not require this additional sync.
- Resume tests cover unchanged jobs, monotonic transitions, exact repository
  revision and source/profile/toolchain mismatch, overwritten or missing
  generations, durable cancellation/failure/completion publication, and
  rejected terminal-job reopening. Two-process fixtures prove both lock
  exclusion and
  post-lock revalidation: a stale candidate that
  waited behind a newer commit is rejected before mutable-pointer replacement.
- Portable-checkpoint tests prove that identical opaque state produces
  byte-exact checkpoint envelopes for CPU and CUDA sidecars and that identity,
  position, codec, payload, and canonical-encoding drift fail closed.
- Evaluated-search checkpoint tests cover empty and partial prefixes, packed
  candidate storage, exact request/batch drift, malformed/noncanonical JSON,
  mutable aliases, and explicit absence of backend/device identity.
- Resumed-search tests compare interrupted and uninterrupted execution, preserve
  indexed suffix storage, materialize packed suffix evidence safely, reject
  backend/proposal drift, and exercise CPU-to-CUDA plus CUDA-to-CPU rotate and
  crazy-target resume with byte-identical checkpoints and matching proposals.
- Typed-IR compiler tests round-trip canonical and extended semantic modules,
  reject every truncated canonical prefix, unknown tags, wrong magic/version,
  invalid UTF-8, trailing bytes, and semantically invalid restored modules. They
  also prove fresh normalized frontend entry and resumed canonical entry
  converge on the same admitted typed-IR module while preserving failure
  categories. Progress-adapter tests cover exact codec extraction arguments,
  launch/rejection/diagnostic failures, malformed extracted bytes, and
  successful restoration of the tracked canonical typed-IR golden. A
  cross-language crash matrix additionally publishes real typed-IR generations,
  kills publication at ten checkpoint/pointer boundaries, and proves the Rust
  resume bridge restores exactly the last committed generation.
- Ternary compiler tests now publish two canonical `malbolge-ternary-ir-v1`
  generations through the production sidecar writer, inject process death at
  the same ten checkpoint/pointer boundaries, and resume through the Rust
  ternary bridge plus production inspector. The first generation is CPU-labelled
  and the second CUDA-labelled; recovery follows only the last committed sidecar
  pointer, proving backend identity does not become ternary checkpoint state.
- Prepared-search resume tests cover partial and completed projected prefixes,
  empty rotate prefixes, exact projected-batch binding, uninterrupted prepared
  equivalence, and live bidirectional CPU/CUDA resume for rotate and crazy
  targets with byte-identical backend-neutral checkpoint state.
- Search CLI tests cover CPU resume, unavailable-CUDA fallback, live CUDA
  resume, unsupported-algorithm rejection, checkpoint file loading,
  malformed-state rejection, resumed JSON checkpoint/executor provenance, and
  the sidecar-extraction-to-optimizer subprocess bridge.
- Progress-sidecar recovery tests inject every publication crash boundary using
  real portable checkpoint envelopes and prove that recovery decodes only the
  last sidecar-committed inner state. The same matrix now carries tracked
  canonical `malbolge-typed-ir-v1` modules before and after each crash, proving
  byte-exact non-search compiler-state recovery at the generic sidecar boundary.
  Operator inspection tests also prove verified typed-IR codec/payload-digest
  discovery and fail-closed outer-digest drift. Extraction tests prove exact
  binary stdout, help discovery, and fail-closed state-codec mismatch handling.
- The tracked canonical `malbolge-typed-ir-v1` fixture produces byte-identical
  envelopes under CPU and CUDA sidecar identities, with identical verified
  metadata and byte-exact decoded compiler state. Backend/device identity is not
  part of portable typed-IR checkpoint compatibility.
- Timing tests use an injected monotonic clock, exercise every exclusive
  phase, reject foreign phases, corrupt direct timer state, boolean/negative/
  backward samples, and prove
  active, paused, wall, verification, serialization, and checkpoint durations
  are not conflated.
- Direct-construction tests mutate resume identity and sidecar fields, reject
  boolean sequence aliases and impossible UTC dates, and prove pointer
  publication validates the referenced checkpoint/partial generation first.
- Continuous sidecar inspection is implemented by the reference `--follow` mode
  and product `--follow-progress` delegation. Tests cover unchanged-poll
  suppression, sampled checkpoint-generation jumps, backward-state rejection,
  terminal exit, missing storage, and exact one-line terminal product output.
- Final `.malbolge` artifact publication remains an open verification item.
  No current compiler backend emits that artifact, so atomic final publication
  is not yet claimed as implemented evidence.

## References

<!-- jig-ignore-next-line: canonical path or identifier is indivisible -->
- [Compiler Pipeline And Guest Runtime](../adr/compiler-pipeline-and-guest-runtime.md)
- [Verification Trust Boundary](../adr/verification-trust-boundary.md)
<!-- jig-ignore-next-line: canonical path or identifier is indivisible -->
- [Parametric Multi Objective Algorithm Evaluation](../../research/adr/parametric-multi-objective-algorithm-evaluation.md)
