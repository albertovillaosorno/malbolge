# Linux development host bootstrap

## Status

Completed P0 host-bootstrap work. CUDA runtime packaging and a fully hermetic
Linux linker/sysroot remain separate P2 work.

## Purpose

Make repository governance and validation usable on Linux development hosts
without replacing Windows behavior or treating ambient `PATH` as tool
authority.

## Scope

This contract covers checkout bootstrap for Python validation launchers, Git,
Rust product and lint-validation toolchains, nightly validation tools, Cargo
home, and the Linux host-linker adapter used by Rust. CUDA runtime loading,
CUDA package acquisition, LLVM, and fully hermetic Linux linker/sysroot
packaging remain outside this P0 slice.

## Current Behavior

Bootstrap consumes the repository's pinned Python, Rust, Git, and Jig version
authorities plus already-installed host Rustup, Git, and linker observations.
The checkout initializer reads tracked CUDA index/platform JSON, Rust toolchain
TOML, and Git version TOML through bounded one-MiB regular-file snapshots.
Existing symlink, junction, FIFO, directory, and parent-path redirects fail
closed rather than silently falling back to legacy manifest selection or
blocking on a pipe. An actually missing CUDA index still selects the legacy
direct manifest; a missing direct manifest retains its `missing` readiness
state. Authority parent directories also require physical native `lstat`
receipts; a masked symlink predicate or foreign directory status cannot admit
redirected manifest ancestry. Opened file identity and timestamps require
native physical status receipts and are checked before/after each read.
The checkout initializer also binds its tracked CUDA JSON index/manifest
and Git/Rust TOML version authorities to the original source snapshots.
Substituting the public JSON/TOML decoders cannot change a pinned manifest
filename, Git version, or nested native field. JSON receipts are checked
against the import-bound `JSONDecoder` class on every invocation, because an
import-bound `json.loads` still consults the replaceable public decoder class.
Equivalent wrappers remain supported. A changed, joint or mid-call-restoring
provider cannot replace source values; malformed text and foreign keys fail
without invoking untrusted equality hooks. Admitted JSON trees belong to the
independent source decoder rather than to the public loader's mutable alias.
TOML retains its import-bound provider comparison. These are local parser
substitution checks, not a defense against changed interpreter internals.
Opened descriptors must be native nonnegative integers; manifest reads
require an exact native buffered binary stream over a native `FileIO` and
an unchanged file descriptor. Invalid wrappers, mutable buffers, or byte
subclasses cannot provide manifest authority. Invalid UTF-8,
oversized input,
or changed inodes produce typed bootstrap errors before any tool import. Host
open/read failures preserve their original causes without formatting arbitrary
host exceptions. If wrapping an opened bootstrap authority descriptor as a
stream fails, bootstrap closes the descriptor and retains the failure cause.
The pinned `uv-toolchain.json`
uses the same one-MiB physical single-link regular-file admission and stable
descriptor checks before its URL, version, artifact, and digest fields are
interpreted. Externally hardlinked manifest files are not trusted.
Uv manifest admission always independently parses the exact snapshot text
through the JSON decoder class bound at import, comparing every exact native
key, value, and container. Binding `json.loads` alone is insufficient because
it resolves the mutable public `json.JSONDecoder` class. A forged release
version, URL, or digest, malformed original syntax, or foreign nested key
cannot certify an installed or downloadable tool. Source-equivalent adapters
continue to work; the provider is captured before invocation, and independent
parsing defeats decoder-only, joint, or self-restoring public substitutions.
Equivalent adapters return only the source-owned tree, not retained mutable
aliases. This protects public-provider substitution, not arbitrary modification
of Python internals or the import-bound decoder implementation.
Manifest descriptor reads also require exact immutable native `bytes` before
size or JSON decoding, so mutable stream proxies cannot supply trusted records.
Bootstrap authority reads now retain in-body rejections across substituted
context exits. Two red-first cases reject an interrupted read and a failed
post-read file-identity check even if the stream context suppresses either
exception. This protects the local completion verdict, not a substituted
stream provider or arbitrary concurrent filesystem mutation.
Manifest ancestry is also checked through native physical directory `lstat`
receipts: a false-like or forged link predicate cannot authorize symlinked
parent traversal. Leaf and parent redirect predicates require exact booleans;
file identity requires native regular-file status with native integers.
Failed uv manifest stream wrapping closes its owned descriptor and surfaces
a typed bootstrap error with the original host failure as its cause.
Pinned uv release downloads use a bounded 128-MiB response read and reject
oversized archives before hashing. They accept only exact native byte responses;
an otherwise matching digest on a bytearray, view, or bytes subclass cannot
satisfy archive verification. Network and response-read host failures,
including incomplete HTTP bodies, become typed provisioning errors that
preserve their original cause without evaluating foreign exception formatters.
A response context that suppresses a failed bounded read cannot turn
missing release data into a verified digest. The original read failure
remains the typed provisioning cause; a substituted context entry is not
used as the response stream.
Selected tar.gz and ZIP executable members also require native size
receipts and bounded 128-MiB reads before installation; tar
links and oversized extracted executables are rejected without a full read.
UV archives admit at most 4,096 members; TAR scanning stops at the limit
without first materializing its full inventory, and all scanned TAR member
sizes are bounded even when the members are not selected. ZIP inventory size is
checked before selecting or opening the executable. Both reject archives over
the member-count limit even when the selected member appears first. Truncated
gzip streams fail with typed provisioning errors retaining the original
EOF cause.
Malformed ZIP deflate, LZMA, and Zstandard streams similarly produce typed
provisioning errors with the original decompression cause preserved.
ZIP entries must also have regular-file Unix type metadata when encoded, and
may not advertise DOS directory or volume-label status even if their names
resemble executable files. Duplicate names for the selected
ZIP executable are rejected as ambiguous. Selected ZIP member bytes must
also match the declared uncompressed length even when the CRC is valid; a
short read cannot become a complete executable. Selected TAR executable
bytes must likewise match their declared member size, rejecting short reads.
ZIP and TAR archive validation must finish before executable bytes are
returned, even when a substituted archive context exit suppresses a failure.
Extraction uses the originally opened archive and member stream instead of a
substituted context-entry return. ZIP executable selection reads the opened
archive's native parsed member inventory, not replaceable `infolist()` or
`getinfo()` callbacks; forged inventories cannot conceal duplicate selected
names or redirect extraction to unrelated entries. TAR scanning requires
native `TarInfo` and native size metadata before evaluating a member's name,
so a foreign candidate cannot execute attribute hooks during admission.
The executable writer independently requires native bounded bytes before it
creates its exclusive staging file, even with an injected extractor.
Pinned uv executable provisioning rejects symlinked, junction, non-directory,
and multiply linked executable paths before executing an already-installed
binary or creating new files. New uv payloads use an exclusively created
`uv.tmp` descriptor with no-follow admission, exact write count, and descriptor-
bound executable permissions. The original stage inode, single-link count, and
byte size must still match before atomic publication. The writer and final
publication path each read back the pinned bytes in bounded chunks through a
verified descriptor for the original private stage. Forged full write counts,
same-size mutations, changed descriptor metadata, and pre-publication byte
substitutions are rejected; cleanup unlinks only the owned stage. Provisioning
directory and executable leaf checks also require
native boolean redirect observations and native physical stat records; malformed
host status and filesystem query faults cannot admit installed binaries or
staging aliases. Newly created stage descriptors likewise require native,
empty, singly linked regular-file `fstat` receipts before writing. Untrusted
staging descriptor status closes the opened descriptor instead of publishing.
POSIX provisioning, staging, and publication parent descriptor close failures
remain typed with the original host error as cause. A staging parent close
failure also closes its just-opened stage descriptor and removes only an
identity-verified private empty stage rather than leaking a half-install.
A failed close while walking pinned POSIX parent components also closes the
next component's already-opened descriptor. Failure to close the private uv
writable stage descriptor is a typed error and discards its owned stage rather
than publishing a supposedly complete executable. After the
publication parent descriptor closes, bootstrap rechecks the named executable's
physical identity and mutation timestamps against its byte-verified receipt;
a close callback cannot substitute the published binary before its version
probe, even when it restores the original modification time.
Stage ownership rechecks likewise reject foreign stat proxies.
Existing staging paths are not truncated, and executables that appear during
provisioning are not overwritten. Both existing and newly installed executables
retain their native device, inode, size, mode, link count, and modification
metadata across the pinned `--version` probe. Accepted version banners are the
exact pinned release or that release with the selected archive's native target
triple in parentheses; arbitrary suffixes and multiline output are rejected.
Changed identity or contents mutation rejects the tool even when a version
matches. A relative checkout root is anchored without resolving symlinks
before download or version-probe callbacks, so changing the process working
directory cannot move an installed or staged uv executable. These checks do
not make arbitrary concurrent ancestor directory swaps atomic.
UV manifest and Jig tool-source readers require a native buffered binary
reader backed by the original native raw file descriptor. A foreign stream
wrapper or a native reader bound to a substitute descriptor cannot supply
bootstrap authority bytes.
Both readers continue using the originally opened stream, not a
substituted context-entry return. An explicit read-completion receipt
rejects suppressed stream-read or physical-identity validation faults; a
context exit cannot turn partially verified source bytes into authority.

Python environment provisioning anchors relative checkout roots before
constructing interpreter, tool, or launcher paths, and binds the entire layout
to that checkout. The venv and interpreter require native physical path
receipts before invoking `uv pip sync` or creating the environment. Redirected
parents/interpreters, non-directory environments, and externally hardlinked
interpreters fail closed. Interpreter identity is rechecked after uv bootstrap,
after virtual-environment creation, between pip sync and pip uninstall,
and after native launcher and Jig alias publication: changed inodes,
injected links, or late substitutions fail before subsequent commands. A
builder that returns without creating a physical Python interpreter cannot
invoke pip sync. The tracked Python requirements source must be a bounded,
physical, single-link file; its identity is checked before uv bootstraps and
before and after pip sync. These checks narrow callback mutation windows but
do not make concurrent ancestor swaps atomic.

Python keeps native platform launchers and publishes neutral Jig aliases below
`.dependencies`. On POSIX, BasedPyright and pytest aliases answer only the exact
singleton `--version` probe from the same pinned `expected_tools` authority that
bootstrap verifies, then delegate every other argument vector to the provisioned
native launcher. Installed tool version checks accept the pinned first-line
banner with printable build metadata, but reject invisible or control-format
characters even if the pinned prefix otherwise matches.

The pytest delegation also binds `PYTHONPYCACHEPREFIX` below `.cache`. Ruff
remains a byte-identical alias, and Windows retains native binary aliases for
all three tools. Alias publication now admits only physical tool sources and
neutral targets with no linked parent/leaf, checks source single-link regular-
file metadata and a 256-MiB copy limit, and verifies that exact native bytes
came from one stable source descriptor snapshot. External source hardlinks,
non-native read payloads, and changed descriptor links are rejected. A failed
source-descriptor stream wrapper
closes that owned descriptor and reports a typed bootstrap error retaining
the original host cause instead of leaking a handle or raw host exception.
Existing alias destinations are replaced through private temporary files rather
than followed or truncated; preflight rejects
redirected targets before publishing any of the three aliases. Private Jig tool
alias publication also binds the exact native `mkstemp` receipt to its requested
alias directory and the open descriptor's regular-file inode before any write,
replacement, or cleanup. A single-link inode is required so hardlinked stages
cannot modify foreign files by writing through a shared inode. A forged foreign
pathname is rejected without unlinking or replacing that foreign file; the
owned descriptor is closed on rejection. Alias publication requires exact
native bounded bytes before creating the temporary file, and malformed or
negative `mkstemp` handles are rejected without closing unrelated host handles.
Host temporary-creation faults remain typed and preserve their original cause.
A failed temporary-output stream wrapper likewise closes its descriptor,
retains the original host error as the cause of a typed bootstrap failure,
and preserves any previously committed alias or launcher. Before replacement,
stage identity, regular-file type, exclusive link count and exact byte size are
rechecked against the admitted
original descriptor. The writable stage stream must be a native buffered writer
backed by the owned file descriptor. Host write, permission, and stream-close
faults become typed failures with their original causes before any replacement.
Publication also continues writing to the original opened stage stream,
not a substituted context-entry return that could overwrite a foreign file.
A context exit that suppresses a failed executable-mode update cannot publish
a nonexecutable alias; the incomplete stage is rejected and discarded.
Promotion requires a bounded native readback equal to the selected alias bytes
from that same single-link inode, with a post-descriptor-close physical
mutation-time recheck that rejects same-size rewrites. Cleanup unlinks only
the original owned inode, leaving foreign symlink or hardlink replacements
untouched on rejection.
A denied owned-stage unlink is a typed causal failure, not a raw host exception.
The published alias is read back again after final stage cleanup, so cleanup
callbacks cannot replace, remove, or rewrite the admitted bytes before return.
Jig tool-source and alias ancestry checks require native physical `lstat`
receipts and reject masked redirects, foreign stat proxies, and untyped host
inspection faults. Temporary descriptor and pathname status receipts must
also be native, and forged stage status cannot authorize publication.

Native Windows
CMD and POSIX Python/pytest launcher scripts use the same physical preflight
and private atomic replacement, checking both launcher destinations before
writing either script and preserving platform-specific newlines/modes. Preflight
alone does not guarantee atomicity against arbitrary concurrent ancestor swaps.

Matching Git and already-installed Rustup channels are imported below
repository-local versioned roots. Bootstrap imports the product stable channel
from `rust-toolchain.toml`, the distinct `rustc-lints.stable` channel from
`versions.toml`, and the pinned nightly validation tools. A lint channel that
shares the product stable or nightly channel reuses that import. Missing Rustup
channels are observations only; bootstrap does not download them.

Optional host Git version/helper-path queries
and Rustup list/which queries each have a 15-second bound. Only an exact native
process result with the original executable/argument list, integer successful
exit, native captured text, and empty stderr is accepted. A zero exit with
stderr diagnostics cannot certify host tool authority. The command passed to the
launcher is an independent copy, so a mutating wrapper cannot forge matching
evidence.

Nonzero, forged, malformed, unavailable and timed-out host observations remain
missing rather than authorizing an import or crashing bootstrap. Git helper
folders and Rustup Cargo executable paths must also report exact native boolean
file/directory status; malformed statuses and host filesystem query failures
remain missing instead of authorizing a native tool import.

Optional PATH lookups for Git and Rustup likewise require exact native
nonempty path strings;
invalid resolver receipts and host lookup faults report missing rather than
executing a fabricated path. Installed Rustup channel inventories must contain
only native tuple/string receipts, and failed list probes authorize no channels.

Rustup's home-Cargo lookup accepts only an exact native boolean file-status
result.

POSIX Git and Rust imports pin physical destination directories, and reject
incomplete source-directory scans before declaring a copied import successful.
A red-first descriptor-relative copy regression rejects a context manager that
suppresses a mid-iteration error after copying one member; the importer requires
full scan exhaustion before success, not just one valid copied file. Imports
also reject in-place host binary changes in size, modification time, or
executable mode after hardlink/copy. Copy fallbacks also reject source ctime
changes; successful
hardlinks account for their expected source ctime update. Rust neutral
aliases check pinned source and alias bytes after hardlink or copy, in addition
to post-link metadata. Same-length mutations, even with restored modification
times, must fail before completion. A fresh Rust import refuses any
source-carried neutral alias (even byte-identical) rather than treating it as
bootstrap-created; completed imports can still backfill missing aliases.
Portable hardlink failures copy only into an exclusively created destination;
late alias collisions never overwrite another file through a redirected leaf.
Portable copies also recheck the open source file's physical identity, size,
modification/change times, and permissions before admitting transferred bytes.
Both POSIX and portable imports hash the pinned physical source bytes before
linking or copying, then compare them again after transfer. Hardlink success
cannot certify an in-place source rewrite with a restored modification time;
copy fallbacks also verify the destination content rather than trusting a
complete byte count or matching file size. The source digest read uses a
nonfollowing regular-file descriptor and rechecks mutation-sensitive source
identity after its close, rejecting changes made by close callbacks.
The portable fallback also requires both source and destination stream bodies
to complete verification. Three red-first cases reject suppressed transfer
faults in either or both stream contexts; a partial file may still remain at
the rejected destination. These guards do not provide atomic rollback,
source provenance attestation, or crash durability.
Git and Rust import-completion markers are created exclusively through a
no-follow native file descriptor, so an existing regular or linked marker
cannot be overwritten.
The writer verifies a singly linked physical marker inode and exact byte count
before reporting success; a changed leaf or short write fails closed.
Git and Rust imports reattest the marker again after their root directory
closes, and direct marker publication rechecks after closing the parent handle.
POSIX imports also pin the imported root inode before close and recheck its
physical path identity afterward; a substituted root with an identical valid
marker cannot inherit completion. Git and Rust pin the exact bytes and inode
identities of their imported executable tools and neutral aliases, then hash
them again after the root closes; post-close rewrites invalidate only the owned
completion marker. A host close callback cannot rewrite the marker or tools yet
return import success.

A failed write removes only a marker still matching the writer's owned inode.
Parent-path preflight cannot eliminate concurrent ancestor replacement races.

Jig `doctor` checks the configured repository-local ChkTeX launcher, but
Jig `check` independently attests the first eligible **external** `chktex`
on `PATH`: it excludes executables inside the repository before selecting
an external candidate and regenerates `.dependencies/bin/chktex` as an
attested launcher. The declared version is 1.7.10, so the system 1.7.9 at
`/usr/bin/chktex` does not satisfy the check even when the local launcher
reports 1.7.10. Replacing the generated repository launcher with a native
binary does not resolve the external-tool attestation.

For a host whose default system ChkTeX is older, install a verified, direct
executable ChkTeX 1.7.10 **outside the repository**, such as
`$HOME/.local/bin/chktex`, and confirm its `--version` output. Opt in to that
specific external directory when running validation, for example:

```sh
PYTHONPATH=src/automation/repository/composition \
MALBOLGE_JIG_EXTERNAL_TOOL_BIN="$HOME/.local/bin" \
python3.14 -B -m scripts.validate.jig_runner check
```

The runner admits only one absolute, nonredirected external directory with a
physical executable `chktex`; it rejects symlinks in either path, missing
executables, path-list injection and directories inside the repository.
An explicitly supplied opt-in must be an exact native string; missing values
use normal fallback, but explicit nulls, foreign string subclasses, and path-
like objects cannot silently select default tools or execute their own hooks.
Native filesystem evidence is required: redirect checks and directory and
executable-mode queries must yield exact booleans, and file status must be an
exact native `os.stat_result` with an unsigned 32-bit file-mode integer.
Foreign mode objects and negative or oversized mode values fail before
file-type checks.
A foreign resolved-path object cannot supply path authority.
The explicit directory sits after `.dependencies/bin` and before the system
default on the child `PATH`. If host filesystem status or path resolution
raises a type or runtime exception, pinned launchers are treated as unavailable
and external opt-in directories are rejected with a typed runner error; neither
failure allows a fallback to ambient binaries.

With no opt-in, the original pinned-and-system selection remains unchanged.
Jig still owns version/digest attestation, launcher regeneration, validation
policy and exact exit status; the runner does not bypass any tool proof. The
runner admits an exact native executable path from discovery and accepts only an
exact `CompletedProcess` with native integer return code, the invoked argument
list, and no captured output for this inherited-I/O launch. Expected command
arguments stay separate from the launched list, so a mutating process wrapper
cannot forge matching completion evidence. Forged process receipts or foreign
error formatting cannot falsely report a successful check.
Prefer a dedicated directory containing only the intended external tool if
additional user-local commands should not be visible to Jig.

Direct runner calls require one exact native command string (`check`,
`doctor`, or `validate`) before any equality comparison or tool discovery.
Foreign command objects cannot execute comparison or formatting hooks while
being rejected. The runner authenticates the complete native text write and
flush for CLI help, usage, and its own diagnostics; malformed delivery cannot
claim a successful help exit, and failed stderr delivery preserves nonzero
validation status.

The same entrypoint supports `doctor` and `validate` and fails if either pinned
ChkTeX or LaTeXmk launcher is missing. The runner preflights its configured
launchers as physical executable regular files with no symlink/junction in the
file or any ancestor directory. Redirected paths and nonregular nodes
(including FIFOs) fail before constructing the validation `PATH`.

Jig consumes only repository-local validation aliases. Linux Rust linking
receives a generated `cc` adapter that names the observed host linker explicitly
instead of restoring ambient `PATH` lookup. Jig-facing Cargo aliases replace a
validator-supplied target-linker environment value with that repository-local
adapter before entering native Cargo or Clippy. The Linux Clippy wrapper also
selects the imported nightly Cargo and rustc binaries explicitly and puts both
Cargo's target and intermediate build directories under
`.cache/rust/nightly-clippy`. This prevents nightly metadata from sharing the
product compiler's cache and avoids inheriting the stable rustc configured in
`.cargo/config.toml`. No validation arguments, pinned versions, or lint policy
change. Linux Rust readiness additionally requires exact adapter marker bytes,
a physical executable `bin/cc` with the
generated direct-exec shell structure, and byte-exact executable Cargo/Clippy
validation wrappers. Marker and generated script bytes are admitted through
bounded, stable no-follow reads; stale or redirected markers, oversized data,
linked launcher ancestors, malformed aliases, or nonexecutable scripts are not
ready evidence.
Adapter publication also preflights the `cc`, marker, and generated neutral
alias destinations before writing, rejecting linked leaves or parent paths
rather than modifying unrelated files through filesystem redirects.
After publishing, it reattests original marker and wrapper inodes, exact
bytes, and executable modes after closing both parent handles. Late mutations
invalidate the operation and retire only the owned readiness marker, preserving
swapped foreign leaves.
Windows keeps its native
executable layout behind the same neutral Jig-facing paths where applicable.

The CUDA and LLVM development provisioners also source-bind their JSON
completion-marker writers to the import-time standard-library encoder class.
Before a marker is reused or published, the expected canonical bytes must
agree with the public writer; encoder-only, writer-only, and joint substitutions
cannot silently rewrite package identities. Python runtime internals remain a
trusted dependency.

## Invariants

- Jig-facing Python, Git, and Rust executable authority resolves below
  `.dependencies`; POSIX Jig-driven pytest bytecode resolves below `.cache`.
- POSIX fast version output is admitted only for the exact singleton
  `--version` argument vector and comes from bootstrap's pinned expected-tool
  identity; all other BasedPyright and pytest arguments execute the provisioned
  native tool.
- Bootstrap never downloads a missing Rustup channel as a side effect of
  inspection.
- Linux host-linker observation is explicit and is not described as a hermetic
  linker/sysroot package.
- Windows native executable naming and bootstrap behavior remain supported and
  covered independently from Linux behavior.
- An incomplete repository-local import never becomes ready evidence.

## Failure Behavior

Version mismatch, incomplete prior imports, missing required files, invalid
helper directories, or absent supported host tools fail closed or remain
reported as missing. Bootstrap never silently substitutes a different Rustup
channel, invokes `rustup which` for an uninstalled channel, or promotes the
Linux host linker to hermetic package authority.

## Verification

Focused bootstrap tests cover platform IDs, Windows/POSIX Python launchers,
neutral validation aliases, exact fast-version output, non-version delegation,
Git distribution-version suffixes, Rustup no-download admission, product,
lint-validation and nightly imports, explicit Linux linker adapters, and
idempotent local-state creation.

The UV archive and Jig alias negative regressions also cover suppressed
stream reads, rejected archive metadata, redirected context-entry objects,
forged ZIP member inventories and lookups, and nonnative TAR member objects.
Run the focused regressions without network access using
`PYTHONPATH=src/automation/repository/composition python3.14 -B -m pytest
-q tests/test_uv_bootstrap_path_admission.py`; the combined Python/bootstrap
suites additionally exercise initialization and interpreter provisioning.

Bootstrap orchestration is decomposed into narrow stages for physical directory
admission, authority decoding, file-copy receipts, marker publication, Rust
alias creation, adapter publication, and post-close reattestation. Private
publication records retain the owned inode and original parent identity across
cleanup, so a failed operation cannot treat an unowned replacement as its
original output. The alias policy groups absence requirements with the
expected bin identity; the existing replacement-race fixture still exercises
the import-to-alias boundary. The production bootstrap module passes pinned
Ruff and strict BasedPyright independently of the repository-wide gate.

LLVM development provisioning separates archive inventory, file receipts,
physical parent admission, atomic publication, and ownership-checked cleanup.
The development module passes strict BasedPyright, and the focused bootstrap
regressions cover the refactored stages. Two Ruff recommendations remain
explicitly unresolved: native `os.listdir` independently checks `Path.walk`,
and lexical `os.path.abspath` normalizes the checkout without following links
before physical admission. Replacing either merely to satisfy lint would
change the validation contract; neither finding is suppressed.

CUDA provisioning now separates manifest and archive receipts, host-specific
physical overlay validation, staged writes, destination admission and
marker publication/revocation. The focused synthetic regressions pass
(421), including a non-native marker status that must never be treated as
absence. Strict BasedPyright reports no production CUDA findings. Scoped
Ruff falls from 88 to six in the module and from 25 to four in its test
module. Independent native directory enumeration and raw symlink text,
and positional host callback signatures, retain their existing contracts;
these remaining lint conflicts are not suppressed. No live GPU or toolkit
installation is implied by these tests.

Repository closure uses the repository-owned Jig runner for `validate` on
Linux. The `scalability.repository-graph` rule still reports `not-evaluated`
until Jig's graph schema and migration contract become authoritative. This
entrypoint does not conceal the gap or claim that the upstream rule passed.
Linux-only skips remain explicit rather than becoming acceptance evidence.

## References

- [Verification trust boundary](../adr/verification-trust-boundary.md)
<!-- jig-ignore-next-line: canonical documentation path is indivisible -->
- [Repository responsibility model](../architecture/repository-responsibility-model.md)
<!-- jig-ignore-next-line: canonical documentation path is indivisible -->
- [CUDA Linux runtime and toolchain](../integrations/accelerators/cuda-linux-runtime-and-toolchain.md)
