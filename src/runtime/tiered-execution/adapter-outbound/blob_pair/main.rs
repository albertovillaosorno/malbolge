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
//   - Filesystem binding for one preconfigured atomic opaque blob pair.
// - Must-Not:
//   - Interpret payload bytes, choose byte limits, infer policy, or expose a
//     partially published generation.
// - Allows:
//   - Inputs: explicit manifest path plus admitted bounded pair operations.
//   - Outputs: missing/present pair bytes or exact filesystem failure evidence.
//   - Side effects: immutable generation writes, atomic manifest replacement,
//     and explicit superseded-generation reclamation.
// - Split-When:
//   - Reclamation scheduling or N-object transactions gain semantics.
// - Merge-When:
//   - One filesystem adapter owns this exact generation-pointer lifecycle.
// - Summary:
//   - Binds atomic opaque blob-pair storage to filesystem generation
//     indirection.
// - Description:
//   - One stable lock coordinates reads, publication, and explicit reclamation.
// - Usage:
//   - Construct with one explicit manifest path and pass through pair-store
//     port.
// - Defaults:
//   - Missing manifest means absent pair; unreferenced generations are ignored.
//

//! Filesystem-backed atomic pair store using immutable generations plus
//! manifest.

use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Read as _, Write as _};
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::process;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::blob_pair_store::{
    NativeContinuationBlobPair,
    NativeContinuationBlobPairConditionalPublication,
    NativeContinuationBlobPairConditionalRequest,
    NativeContinuationBlobPairLoadResult, NativeContinuationBlobPairStore,
    NativeContinuationConditionalBlobPairStore,
    NativeContinuationDurableBlobPairStore,
    NativeContinuationReclaimableBlobPairStore,
    NativeContinuationVersionedBlobPair,
};
use crate::file_coordination::{
    NativeContinuationFileCoordination,
    NativeContinuationFileCoordinationError,
    NativeContinuationFileExclusiveGuard, NativeContinuationFileSharedGuard,
};

const MANIFEST_BYTES: usize = 24;
const MANIFEST_MAGIC: [u8; 8] = *b"MBPPAIR1";
const REVISION_BYTES: usize = 24;
const REVISION_MAGIC: [u8; 8] = *b"MBPREV01";
const RETENTION_HEADER_BYTES: usize = 16;
const RETENTION_MAGIC: [u8; 8] = *b"MBPRET01";
const MAX_STAGING_ATTEMPTS: usize = 64;
static NEXT_PAIR_ID: AtomicU64 = AtomicU64::new(1);

/// Which immutable pair member one filesystem error concerns.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeContinuationFileBlobPairMember {
    /// First opaque pair member.
    First,
    /// Second opaque pair member.
    Second,
}

/// Why post-publication pair durability confirmation failed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeContinuationFileBlobPairDurabilityError {
    /// Configured manifest does not expose a parent directory.
    InvalidManifest,
    /// Opening the manifest directory failed after pair publication.
    OpenDirectory {
        /// Host filesystem error category.
        kind: ErrorKind,
    },
    /// Synchronizing the manifest directory failed after pair publication.
    SyncDirectory {
        /// Host filesystem error category.
        kind: ErrorKind,
    },
}

/// Why one filesystem-backed atomic pair operation failed closed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeContinuationFileBlobPairStoreError {
    /// Caller byte limit cannot be represented by the host read API.
    ByteLimitRepresentation {
        /// Exact positive bound that could not be represented.
        maximum_bytes: NonZeroUsize,
        /// Pair member whose read required the bound.
        member: NativeContinuationFileBlobPairMember,
    },
    /// Supplied prelocked guard belongs to a different coordination path.
    CoordinationMismatch,
    /// No collision-free immutable generation was available in the retry
    /// budget.
    GenerationExhausted,
    /// Opening one immutable generation member failed.
    GenerationOpen {
        /// Host filesystem error category.
        kind: ErrorKind,
        /// Pair member that could not be opened.
        member: NativeContinuationFileBlobPairMember,
    },
    /// Reading one immutable generation member failed.
    GenerationRead {
        /// Host filesystem error category.
        kind: ErrorKind,
        /// Pair member that could not be read.
        member: NativeContinuationFileBlobPairMember,
    },
    /// Synchronizing one complete immutable generation member failed.
    GenerationSync {
        /// Host filesystem error category.
        kind: ErrorKind,
        /// Pair member that could not be synchronized.
        member: NativeContinuationFileBlobPairMember,
    },
    /// Writing one complete immutable generation member failed.
    GenerationWrite {
        /// Host filesystem error category.
        kind: ErrorKind,
        /// Pair member that could not be written.
        member: NativeContinuationFileBlobPairMember,
    },
    /// Configured manifest does not name one file entry.
    InvalidManifest,
    /// One immutable generation member exceeded its admitted byte limit.
    LoadByteLimit {
        /// Positive caller-configured byte limit.
        maximum_bytes: NonZeroUsize,
        /// Pair member that exceeded its bound.
        member: NativeContinuationFileBlobPairMember,
    },
    /// Acquiring the stable sibling pair-operation lock failed.
    Lock {
        /// Host filesystem error category.
        kind: ErrorKind,
    },
    /// Opening the stable sibling pair-operation lock failed.
    LockOpen {
        /// Host filesystem error category.
        kind: ErrorKind,
    },
    /// Manifest generation identifier was noncanonical zero.
    ManifestGenerationZero,
    /// Manifest magic or revision was not canonical.
    ManifestMagic,
    /// Opening an existing manifest failed for a reason other than absence.
    ManifestOpen {
        /// Host filesystem error category.
        kind: ErrorKind,
    },
    /// Publishing the fully synced staging manifest failed.
    ManifestPublish {
        /// Best-effort staging cleanup failure after publication rejection.
        cleanup: Option<ErrorKind>,
        /// Host filesystem publication error category.
        kind: ErrorKind,
    },
    /// Reading the current manifest failed.
    ManifestRead {
        /// Host filesystem error category.
        kind: ErrorKind,
    },
    /// Manifest byte length was not exactly the canonical fixed size.
    ManifestSize {
        /// Exact observed manifest byte count, including an extra-byte probe.
        observed_bytes: usize,
    },
    /// No collision-free staging manifest was available in the retry budget.
    ManifestStagingExhausted,
    /// Creating one staging manifest failed.
    ManifestStagingOpen {
        /// Host filesystem error category.
        kind: ErrorKind,
    },
    /// Synchronizing the complete staging manifest failed.
    ManifestSync {
        /// Best-effort staging cleanup failure after synchronization
        /// rejection.
        cleanup: Option<ErrorKind>,
        /// Host filesystem error category.
        kind: ErrorKind,
    },
    /// Writing the complete staging manifest failed.
    ManifestWrite {
        /// Best-effort staging cleanup failure after write rejection.
        cleanup: Option<ErrorKind>,
        /// Host filesystem error category.
        kind: ErrorKind,
    },
    /// Process/generation identifier space was exhausted without wrapping.
    SequenceExhausted,
}

/// One exact generation-member deletion that failed during reclamation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NativeContinuationFileBlobPairReclamationFailure {
    kind: ErrorKind,
    path: PathBuf,
}

/// Completed explicit generation-reclamation evidence.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NativeContinuationFileBlobPairReclamation {
    /// Every eligible deletion and directory durability confirmation succeeded.
    Durable {
        /// Exact generation-member paths removed by this pass.
        removed: Vec<PathBuf>,
    },
    /// At least one eligible generation member could not be removed.
    Partial {
        /// Post-removal directory durability failure, when confirmation
        /// failed.
        durability_error: Option<NativeContinuationFileBlobPairDurabilityError>,
        /// Exact generation-member removal failures retained for retry.
        failures: Vec<NativeContinuationFileBlobPairReclamationFailure>,
        /// Exact generation-member paths removed before or beside failures.
        removed: Vec<PathBuf>,
    },
    /// All eligible removals succeeded but directory durability failed.
    Published {
        /// Exact post-removal directory durability failure.
        durability_error: NativeContinuationFileBlobPairDurabilityError,
        /// Exact generation-member paths already removed by this pass.
        removed: Vec<PathBuf>,
    },
}

/// Why explicit generation reclamation failed before deletion could proceed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeContinuationFileBlobPairReclamationError {
    /// Reading one directory entry failed before cleanup began.
    DirectoryEntry {
        /// Host filesystem error category.
        kind: ErrorKind,
    },
    /// Opening the manifest directory for enumeration failed.
    DirectoryOpen {
        /// Host filesystem error category.
        kind: ErrorKind,
    },
    /// Manifest filename cannot be matched safely as UTF-8 generation prefix.
    ManifestName,
    /// Locking or reading the current manifest failed before deletion began.
    Store(NativeContinuationFileBlobPairStoreError),
}

/// Result of one explicit generation-reclamation pass.
pub type NativeContinuationFileBlobPairReclamationResult = Result<
    NativeContinuationFileBlobPairReclamation,
    NativeContinuationFileBlobPairReclamationError,
>;

/// Why canonical filesystem pair retention decoding failed closed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeContinuationFileBlobPairRetentionCodecError {
    /// Retained revision count cannot be represented on this host.
    CountRepresentation,
    /// One revision appeared more than once in the canonical retention set.
    Duplicate {
        /// Zero-based duplicate revision index.
        index: usize,
    },
    /// Framed byte length disagreed with the declared revision count.
    Length {
        /// Exact length implied by the frame.
        expected_bytes: usize,
        /// Exact observed byte count.
        observed_bytes: usize,
    },
    /// Framed byte-length arithmetic overflowed host representation.
    LengthOverflow,
    /// Canonical retention magic did not identify the supported format.
    Magic,
    /// One framed revision failed its canonical revision decoder.
    Revision {
        /// Exact nested revision codec failure.
        error: NativeContinuationFileBlobPairRevisionCodecError,
        /// Zero-based framed revision index.
        index: usize,
    },
    /// Canonical retention frame was shorter than its fixed header.
    Size {
        /// Exact observed byte count.
        observed_bytes: usize,
    },
}

/// Why canonical filesystem pair revision decoding failed closed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeContinuationFileBlobPairRevisionCodecError {
    /// Canonical revision encoded an impossible zero generation.
    GenerationZero,
    /// Canonical revision magic did not identify the supported revision format.
    Magic,
    /// Canonical revision byte length differed from the fixed representation.
    Size {
        /// Exact observed byte count.
        observed_bytes: usize,
    },
}

/// Opaque filesystem publication revision for one committed blob pair.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeContinuationFileBlobPairRevision {
    epoch: u64,
    generation: u64,
}

impl NativeContinuationFileBlobPairRevision {
    /// Decodes one exact canonical revision representation.
    ///
    /// # Errors
    ///
    /// Rejects wrong length, magic, or zero generation before constructing an
    /// opaque revision.
    pub fn decode(
        bytes: &[u8],
    ) -> Result<Self, NativeContinuationFileBlobPairRevisionCodecError> {
        use NativeContinuationFileBlobPairRevisionCodecError as CodecError;

        if bytes.len() != REVISION_BYTES {
            return Err(CodecError::Size {
                observed_bytes: bytes.len(),
            });
        }
        if bytes.get(..8) != Some(REVISION_MAGIC.as_slice()) {
            return Err(CodecError::Magic);
        }
        let epoch_bytes: [u8; 8] = bytes
            .get(8..16)
            .ok_or(CodecError::Size {
                observed_bytes: bytes.len(),
            })?
            .try_into()
            .map_err(|_error| CodecError::Size {
                observed_bytes: bytes.len(),
            })?;
        let generation_bytes: [u8; 8] = bytes
            .get(16..24)
            .ok_or(CodecError::Size {
                observed_bytes: bytes.len(),
            })?
            .try_into()
            .map_err(|_error| CodecError::Size {
                observed_bytes: bytes.len(),
            })?;
        let generation = u64::from_le_bytes(generation_bytes);
        if generation == 0 {
            let error = CodecError::GenerationZero;
            return Err(error);
        }
        Ok(Self {
            epoch: u64::from_le_bytes(epoch_bytes),
            generation,
        })
    }

    /// Encodes this opaque revision into the canonical fixed-width format.
    #[must_use]
    pub fn encode(self) -> [u8; REVISION_BYTES] {
        let mut bytes = [0u8; REVISION_BYTES];
        bytes[..8].copy_from_slice(&REVISION_MAGIC);
        bytes[8..16].copy_from_slice(&self.epoch.to_le_bytes());
        bytes[16..24].copy_from_slice(&self.generation.to_le_bytes());
        bytes
    }
}

/// Filesystem-backed pair store rooted at one explicit manifest path.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NativeContinuationFileBlobPairStore {
    coordination: Option<NativeContinuationFileCoordination>,
    manifest: PathBuf,
}

type PairStoreError = NativeContinuationFileBlobPairStoreError;

type NativeContinuationFileBlobPairRevisionOpenResult = Result<
    (
        NativeContinuationFileBlobPairRevision,
        File,
        PathBuf,
        File,
        PathBuf,
    ),
    NativeContinuationFileBlobPairStoreError,
>;
/// Versioned prelocked pair load specialized to the filesystem adapter.
pub type NativeContinuationFileBlobPairVersionedLoadResult = Result<
    Option<
        NativeContinuationVersionedBlobPair<
            NativeContinuationFileBlobPairRevision,
        >,
    >,
    NativeContinuationFileBlobPairStoreError,
>;

type PairManifestStagingOpenResult =
    Result<(File, PathBuf), NativeContinuationFileBlobPairStoreError>;

type PairGenerationMemberOpenResult = Result<
    Option<(File, PathBuf, File, PathBuf)>,
    NativeContinuationFileBlobPairStoreError,
>;

impl NativeContinuationFileBlobPairReclamation {
    /// Borrows post-removal durability failure, when confirmation failed.
    #[must_use]
    pub const fn durability_error(
        &self,
    ) -> Option<&NativeContinuationFileBlobPairDurabilityError> {
        match self {
            Self::Durable { .. } => None,
            Self::Partial { durability_error, .. } => durability_error.as_ref(),
            Self::Published { durability_error, .. } => Some(durability_error),
        }
    }

    /// Borrows exact generation-member removal failures retained for retry.
    #[must_use]
    pub fn failures(
        &self,
    ) -> &[NativeContinuationFileBlobPairReclamationFailure] {
        match self {
            Self::Partial { failures, .. } => failures,
            Self::Durable { .. } | Self::Published { .. } => &[],
        }
    }

    /// Borrows exact generation-member paths removed by this pass.
    #[must_use]
    pub fn removed(&self) -> &[PathBuf] {
        match self {
            Self::Durable { removed }
            | Self::Partial { removed, .. }
            | Self::Published { removed, .. } => removed,
        }
    }
}

impl NativeContinuationFileBlobPairReclamationFailure {
    /// Returns the host filesystem error category for this failed removal.
    #[must_use]
    pub const fn kind(&self) -> ErrorKind {
        self.kind
    }

    /// Borrows the exact generation-member path whose removal failed.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl NativeContinuationFileBlobPairStore {
    fn coordination(
        &self,
    ) -> Result<
        NativeContinuationFileCoordination,
        NativeContinuationFileBlobPairStoreError,
    > {
        self.coordination.clone().map_or_else(
            || {
                self.lock_path()
                    .map(NativeContinuationFileCoordination::new)
            },
            Ok,
        )
    }

    fn generation_path(
        &self,
        generation: NativeContinuationFileBlobPairRevision,
        member: NativeContinuationFileBlobPairMember,
    ) -> Result<PathBuf, NativeContinuationFileBlobPairStoreError> {
        let Some(file_name) = self.manifest.file_name() else {
            return Err(
                NativeContinuationFileBlobPairStoreError::InvalidManifest,
            );
        };
        let suffix = match member {
            NativeContinuationFileBlobPairMember::First => "first",
            NativeContinuationFileBlobPairMember::Second => "second",
        };
        let mut generation_name = file_name.to_os_string();
        generation_name.push(format!(
            ".generation.{}.{generation_id}.{suffix}",
            generation.epoch,
            generation_id = generation.generation,
        ));
        Ok(self.manifest.with_file_name(generation_name))
    }

    /// Loads one versioned pair while caller-held exclusive coordination lives.
    ///
    /// # Errors
    ///
    /// Returns coordination mismatch, manifest, or bounded generation-read
    /// failure without releasing or replacing the caller's guard.
    pub fn load_pair_versioned_prelocked(
        &self,
        guard: &NativeContinuationFileExclusiveGuard,
        first_maximum_bytes: NonZeroUsize,
        second_maximum_bytes: NonZeroUsize,
    ) -> NativeContinuationFileBlobPairVersionedLoadResult {
        self.require_exclusive_guard(guard)?;
        let Some(revision) = self.read_manifest()? else {
            return Ok(None);
        };
        self.versioned_pair(revision, first_maximum_bytes, second_maximum_bytes)
            .map(Some)
    }

    fn lock_path(
        &self,
    ) -> Result<PathBuf, NativeContinuationFileBlobPairStoreError> {
        let Some(file_name) = self.manifest.file_name() else {
            return Err(
                NativeContinuationFileBlobPairStoreError::InvalidManifest,
            );
        };
        let mut lock_name = file_name.to_os_string();
        lock_name.push(".lock");
        Ok(self.manifest.with_file_name(lock_name))
    }

    /// Returns the exact adapter-owned manifest path.
    #[must_use]
    pub fn manifest(&self) -> &Path {
        &self.manifest
    }

    fn manifest_directory(
        &self,
    ) -> Result<&Path, NativeContinuationFileBlobPairDurabilityError> {
        let Some(parent) = self.manifest.parent() else {
            return Err(
                NativeContinuationFileBlobPairDurabilityError::InvalidManifest,
            );
        };
        if parent.as_os_str().is_empty() {
            Ok(Path::new("."))
        } else {
            Ok(parent)
        }
    }

    fn manifest_staging_path(
        &self,
        staging_id: u64,
    ) -> Result<PathBuf, NativeContinuationFileBlobPairStoreError> {
        let Some(file_name) = self.manifest.file_name() else {
            return Err(
                NativeContinuationFileBlobPairStoreError::InvalidManifest,
            );
        };
        let mut staging_name = file_name.to_os_string();
        staging_name.push(format!(".stage.{}.{staging_id}", process::id()));
        Ok(self.manifest.with_file_name(staging_name))
    }

    /// Binds one filesystem pair adapter to an explicit manifest path.
    #[must_use]
    pub const fn new(manifest: PathBuf) -> Self {
        Self {
            coordination: None,
            manifest,
        }
    }

    fn open_generation(
        &self,
        current: Option<NativeContinuationFileBlobPairRevision>,
    ) -> NativeContinuationFileBlobPairRevisionOpenResult {
        let epoch = current.map_or_else(
            || u64::from(process::id()),
            |revision| revision.epoch,
        );
        let mut generation_id = match current {
            Some(revision) => revision
                .generation
                .checked_add(1)
                .ok_or(PairStoreError::GenerationExhausted)?,
            None => 1,
        };
        for _attempt in 0..MAX_STAGING_ATTEMPTS {
            let revision = NativeContinuationFileBlobPairRevision {
                epoch,
                generation: generation_id,
            };
            if let Some((first, first_path, second, second_path)) =
                self.open_generation_members(revision)?
            {
                return Ok((revision, first, first_path, second, second_path));
            }
            generation_id = generation_id
                .checked_add(1)
                .ok_or(PairStoreError::GenerationExhausted)?;
        }
        Err(NativeContinuationFileBlobPairStoreError::GenerationExhausted)
    }

    fn open_generation_members(
        &self,
        revision: NativeContinuationFileBlobPairRevision,
    ) -> PairGenerationMemberOpenResult {
        let first_path = self.generation_path(
            revision,
            NativeContinuationFileBlobPairMember::First,
        )?;
        let first = match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&first_path)
        {
            Ok(file) => file,
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                return Ok(None);
            },
            Err(error) => {
                return Err(PairStoreError::GenerationOpen {
                    kind: error.kind(),
                    member: NativeContinuationFileBlobPairMember::First,
                });
            },
        };
        let second_path = self.generation_path(
            revision,
            NativeContinuationFileBlobPairMember::Second,
        )?;
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&second_path)
        {
            Ok(second) => Ok(Some((first, first_path, second, second_path))),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                drop(first);
                let _cleanup = fs::remove_file(&first_path);
                Ok(None)
            },
            Err(error) => Err(PairStoreError::GenerationOpen {
                kind: error.kind(),
                member: NativeContinuationFileBlobPairMember::Second,
            }),
        }
    }

    fn open_manifest_staging(&self) -> PairManifestStagingOpenResult {
        for _attempt in 0..MAX_STAGING_ATTEMPTS {
            let staging = self.manifest_staging_path(next_pair_id()?)?;
            match OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&staging)
            {
                Ok(file) => return Ok((file, staging)),
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {},
                Err(error) => {
                    return Err(PairStoreError::ManifestStagingOpen {
                        kind: error.kind(),
                    });
                },
            }
        }
        Err(NativeContinuationFileBlobPairStoreError::ManifestStagingExhausted)
    }

    fn open_publication_lock(
        &self,
    ) -> Result<
        NativeContinuationFileExclusiveGuard,
        NativeContinuationFileBlobPairStoreError,
    > {
        self.coordination()?
            .acquire_exclusive()
            .map_err(map_coordination_error)
    }

    fn open_read_lock(
        &self,
    ) -> Result<
        NativeContinuationFileSharedGuard,
        NativeContinuationFileBlobPairStoreError,
    > {
        self.coordination()?
            .acquire_shared()
            .map_err(map_coordination_error)
    }

    #[cfg(test)]
    pub(crate) fn open_read_lock_for_test(
        &self,
    ) -> Result<
        NativeContinuationFileSharedGuard,
        NativeContinuationFileBlobPairStoreError,
    > {
        self.open_read_lock()
    }

    fn publish_manifest(
        &self,
        generation: NativeContinuationFileBlobPairRevision,
    ) -> Result<(), NativeContinuationFileBlobPairStoreError> {
        let bytes = encode_manifest(generation);
        let (mut staging, staging_path) = self.open_manifest_staging()?;
        if let Err(error) = staging.write_all(&bytes) {
            drop(staging);
            return Err(
                NativeContinuationFileBlobPairStoreError::ManifestWrite {
                    cleanup: cleanup_staging(&staging_path),
                    kind: error.kind(),
                },
            );
        }
        if let Err(error) = staging.sync_all() {
            drop(staging);
            return Err(
                NativeContinuationFileBlobPairStoreError::ManifestSync {
                    cleanup: cleanup_staging(&staging_path),
                    kind: error.kind(),
                },
            );
        }
        drop(staging);
        if let Err(error) = fs::rename(&staging_path, &self.manifest) {
            return Err(
                NativeContinuationFileBlobPairStoreError::ManifestPublish {
                    cleanup: cleanup_staging(&staging_path),
                    kind: error.kind(),
                },
            );
        }
        Ok(())
    }

    fn read_generation_member(
        &self,
        generation: NativeContinuationFileBlobPairRevision,
        member: NativeContinuationFileBlobPairMember,
        maximum_bytes: NonZeroUsize,
    ) -> Result<Vec<u8>, NativeContinuationFileBlobPairStoreError> {
        let path = self.generation_path(generation, member)?;
        let (mut file, initial) =
            open_bounded_pair_source(&path).map_err(|error| {
                PairStoreError::GenerationOpen {
                    kind: error.kind(),
                    member,
                }
            })?;
        let read_limit = u64::try_from(maximum_bytes.get()).map_err(|_error| {
            NativeContinuationFileBlobPairStoreError::ByteLimitRepresentation {
                maximum_bytes,
                member,
            }
        })?;
        let mut bytes = Vec::new();
        {
            let mut bounded = (&mut file).take(read_limit);
            let _read = bounded.read_to_end(&mut bytes).map_err(|error| {
                NativeContinuationFileBlobPairStoreError::GenerationRead {
                    kind: error.kind(),
                    member,
                }
            })?;
        }
        let mut extra = [0u8; 1];
        let extra_bytes = file.read(&mut extra).map_err(|error| {
            NativeContinuationFileBlobPairStoreError::GenerationRead {
                kind: error.kind(),
                member,
            }
        })?;
        if extra_bytes != 0 {
            return Err(
                NativeContinuationFileBlobPairStoreError::LoadByteLimit {
                    maximum_bytes,
                    member,
                },
            );
        }
        verify_pair_source(&path, &file, &initial).map_err(|error| {
            NativeContinuationFileBlobPairStoreError::GenerationRead {
                kind: error.kind(),
                member,
            }
        })?;
        Ok(bytes)
    }

    fn read_manifest(
        &self,
    ) -> Result<Option<NativeContinuationFileBlobPairRevision>, PairStoreError>
    {
        let (mut file, initial) = match open_bounded_pair_source(&self.manifest)
        {
            Ok(opened) => opened,
            Err(error) if error.kind() == ErrorKind::NotFound => {
                return Ok(None);
            },
            Err(error) => {
                return Err(
                    NativeContinuationFileBlobPairStoreError::ManifestOpen {
                        kind: error.kind(),
                    },
                );
            },
        };
        let mut bytes = Vec::with_capacity(MANIFEST_BYTES + 1);
        {
            let mut bounded = (&mut file).take(25);
            let _read = bounded.read_to_end(&mut bytes).map_err(|error| {
                NativeContinuationFileBlobPairStoreError::ManifestRead {
                    kind: error.kind(),
                }
            })?;
        }
        verify_pair_source(&self.manifest, &file, &initial).map_err(
            |error| NativeContinuationFileBlobPairStoreError::ManifestRead {
                kind: error.kind(),
            },
        )?;
        decode_manifest(&bytes).map(Some)
    }

    /// Reclaims every superseded generation member owned by this manifest.
    ///
    /// # Errors
    ///
    /// Returns only pre-deletion lock, manifest, directory-open,
    /// directory-entry, or manifest-name failures. Removal and post-removal
    /// durability failures are committed cleanup evidence in the successful
    /// result.
    pub fn reclaim_generations(
        &mut self,
    ) -> NativeContinuationFileBlobPairReclamationResult {
        self.reclaim_generations_preserving(&[])
    }

    /// Reclaims superseded generation members except exact caller-preserved
    /// revisions.
    ///
    /// The current manifest generation is always preserved independently of the
    /// caller-provided revision set. Revision equality is the only retention
    /// relation interpreted by this adapter.
    ///
    /// # Errors
    ///
    /// Returns only pre-deletion lock, manifest, directory-open,
    /// directory-entry, or manifest-name failures. Removal and post-removal
    /// durability failures are committed cleanup evidence in the successful
    /// result.
    pub fn reclaim_generations_preserving(
        &mut self,
        preserved: &[NativeContinuationFileBlobPairRevision],
    ) -> NativeContinuationFileBlobPairReclamationResult {
        let coordination = self
            .coordination()
            .map_err(NativeContinuationFileBlobPairReclamationError::Store)?;
        let guard = coordination.acquire_exclusive().map_err(|error| {
            NativeContinuationFileBlobPairReclamationError::Store(
                map_coordination_error(error),
            )
        })?;
        self.reclaim_generations_preserving_prelocked(&guard, preserved)
    }

    fn reclaim_generations_preserving_locked(
        &mut self,
        preserved: &[NativeContinuationFileBlobPairRevision],
    ) -> NativeContinuationFileBlobPairReclamationResult {
        let current = self
            .read_manifest()
            .map_err(NativeContinuationFileBlobPairReclamationError::Store)?;
        if let Some(current_revision) = current {
            self.validate_generation_members(current_revision).map_err(
                NativeContinuationFileBlobPairReclamationError::Store,
            )?;
        }
        let candidates = self.reclamation_candidates(current, preserved)?;
        let mut failures = Vec::new();
        let mut removed = Vec::new();
        for path in candidates {
            match fs::remove_file(&path) {
                Ok(()) => removed.push(path),
                Err(error) if error.kind() == ErrorKind::NotFound => {},
                Err(error) => {
                    failures.push(
                        NativeContinuationFileBlobPairReclamationFailure {
                            kind: error.kind(),
                            path,
                        },
                    );
                },
            }
        }
        let durability_error = if removed.is_empty() {
            None
        } else {
            self.confirm_pair_durability().err()
        };
        if failures.is_empty() {
            if let Some(durability_failure) = durability_error {
                Ok(NativeContinuationFileBlobPairReclamation::Published {
                    durability_error: durability_failure,
                    removed,
                })
            } else {
                Ok(NativeContinuationFileBlobPairReclamation::Durable {
                    removed,
                })
            }
        } else {
            Ok(NativeContinuationFileBlobPairReclamation::Partial {
                durability_error,
                failures,
                removed,
            })
        }
    }

    pub(crate) fn reclaim_generations_preserving_prelocked(
        &mut self,
        guard: &NativeContinuationFileExclusiveGuard,
        preserved: &[NativeContinuationFileBlobPairRevision],
    ) -> NativeContinuationFileBlobPairReclamationResult {
        self.require_exclusive_guard(guard)
            .map_err(NativeContinuationFileBlobPairReclamationError::Store)?;
        self.reclaim_generations_preserving_locked(preserved)
    }

    fn reclamation_candidate(
        &self,
        path: &Path,
        manifest_name: &str,
    ) -> Result<
        Option<NativeContinuationFileBlobPairRevision>,
        NativeContinuationFileBlobPairStoreError,
    > {
        let Some(file_name) = path.file_name().and_then(|name| name.to_str())
        else {
            return Ok(None);
        };
        let prefix = format!("{manifest_name}.generation.");
        let Some(remainder) = file_name.strip_prefix(&prefix) else {
            return Ok(None);
        };
        let mut parts = remainder.split('.');
        let (Some(epoch_text), Some(generation_text), Some(member_text), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Ok(None);
        };
        let Ok(epoch) = epoch_text.parse::<u64>() else {
            return Ok(None);
        };
        let Ok(generation_id) = generation_text.parse::<u64>() else {
            return Ok(None);
        };
        if generation_id == 0 {
            return Ok(None);
        }
        let member = match member_text {
            "first" => NativeContinuationFileBlobPairMember::First,
            "second" => NativeContinuationFileBlobPairMember::Second,
            _ => return Ok(None),
        };
        let revision = NativeContinuationFileBlobPairRevision {
            epoch,
            generation: generation_id,
        };
        if self.generation_path(revision, member)? == path {
            Ok(Some(revision))
        } else {
            Ok(None)
        }
    }

    fn reclamation_candidates(
        &self,
        current: Option<NativeContinuationFileBlobPairRevision>,
        preserved: &[NativeContinuationFileBlobPairRevision],
    ) -> Result<Vec<PathBuf>, NativeContinuationFileBlobPairReclamationError>
    {
        let Some(manifest_name) =
            self.manifest.file_name().and_then(|name| name.to_str())
        else {
            return Err(
                NativeContinuationFileBlobPairReclamationError::ManifestName,
            );
        };
        let directory =
            self.manifest.parent().unwrap_or_else(|| Path::new("."));
        let entries = fs::read_dir(directory).map_err(|error| {
            NativeContinuationFileBlobPairReclamationError::DirectoryOpen {
                kind: error.kind(),
            }
        })?;
        let mut candidates = Vec::new();
        for entry_result in entries {
            let entry = entry_result.map_err(|error| {
                NativeContinuationFileBlobPairReclamationError::DirectoryEntry {
                    kind: error.kind(),
                }
            })?;
            let path = entry.path();
            let candidate_revision =
                self.reclamation_candidate(&path, manifest_name).map_err(
                    NativeContinuationFileBlobPairReclamationError::Store,
                )?;
            if let Some(revision) = candidate_revision
                && Some(revision) != current
                && !preserved.contains(&revision)
            {
                candidates.push(path);
            }
        }
        candidates.sort();
        Ok(candidates)
    }

    fn replace_pair_locked(
        &self,
        current: Option<NativeContinuationFileBlobPairRevision>,
        first: &[u8],
        second: &[u8],
    ) -> Result<
        NativeContinuationFileBlobPairRevision,
        NativeContinuationFileBlobPairStoreError,
    > {
        let (
            generation,
            mut first_file,
            _first_path,
            mut second_file,
            _second_path,
        ) = self.open_generation(current)?;
        write_generation_member(
            &mut first_file,
            first,
            NativeContinuationFileBlobPairMember::First,
        )?;
        write_generation_member(
            &mut second_file,
            second,
            NativeContinuationFileBlobPairMember::Second,
        )?;
        drop(first_file);
        drop(second_file);
        self.publish_manifest(generation)?;
        Ok(generation)
    }

    fn require_exclusive_guard(
        &self,
        guard: &NativeContinuationFileExclusiveGuard,
    ) -> Result<(), NativeContinuationFileBlobPairStoreError> {
        if self.coordination()?.matches_exclusive(guard) {
            Ok(())
        } else {
            Err(NativeContinuationFileBlobPairStoreError::CoordinationMismatch)
        }
    }

    fn validate_generation_members(
        &self,
        revision: NativeContinuationFileBlobPairRevision,
    ) -> Result<(), NativeContinuationFileBlobPairStoreError> {
        for member in [
            NativeContinuationFileBlobPairMember::First,
            NativeContinuationFileBlobPairMember::Second,
        ] {
            let path = self.generation_path(revision, member)?;
            let _file = open_bounded_pair_source(&path).map_err(|error| {
                NativeContinuationFileBlobPairStoreError::GenerationOpen {
                    kind: error.kind(),
                    member,
                }
            })?;
        }
        Ok(())
    }

    fn versioned_pair(
        &self,
        revision: NativeContinuationFileBlobPairRevision,
        first_maximum_bytes: NonZeroUsize,
        second_maximum_bytes: NonZeroUsize,
    ) -> Result<
        NativeContinuationVersionedBlobPair<
            NativeContinuationFileBlobPairRevision,
        >,
        NativeContinuationFileBlobPairStoreError,
    > {
        let first = self.read_generation_member(
            revision,
            NativeContinuationFileBlobPairMember::First,
            first_maximum_bytes,
        )?;
        let second = self.read_generation_member(
            revision,
            NativeContinuationFileBlobPairMember::Second,
            second_maximum_bytes,
        )?;
        Ok(NativeContinuationVersionedBlobPair {
            pair: NativeContinuationBlobPair { first, second },
            revision,
        })
    }

    /// Binds one pair adapter to an explicit shared coordination domain.
    #[must_use]
    pub const fn with_coordination(
        manifest: PathBuf,
        coordination: NativeContinuationFileCoordination,
    ) -> Self {
        Self {
            coordination: Some(coordination),
            manifest,
        }
    }
}

impl NativeContinuationBlobPairStore for NativeContinuationFileBlobPairStore {
    type Error = NativeContinuationFileBlobPairStoreError;

    fn load_pair(
        &mut self,
        first_maximum_bytes: NonZeroUsize,
        second_maximum_bytes: NonZeroUsize,
    ) -> NativeContinuationBlobPairLoadResult<Self::Error> {
        let _lock = self.open_read_lock()?;
        let Some(revision) = self.read_manifest()? else {
            return Ok(None);
        };
        Ok(Some(
            self.versioned_pair(
                revision,
                first_maximum_bytes,
                second_maximum_bytes,
            )?
            .pair,
        ))
    }

    fn replace_pair(
        &mut self,
        first: &[u8],
        second: &[u8],
    ) -> Result<(), Self::Error> {
        let _lock = self.open_publication_lock()?;
        let current_revision = self.read_manifest()?;
        let _revision =
            self.replace_pair_locked(current_revision, first, second)?;
        Ok(())
    }
}

impl NativeContinuationConditionalBlobPairStore
    for NativeContinuationFileBlobPairStore
{
    type Revision = NativeContinuationFileBlobPairRevision;

    fn compare_and_swap_pair(
        &mut self,
        request: NativeContinuationBlobPairConditionalRequest<
            '_,
            Self::Revision,
        >,
    ) -> Result<
        NativeContinuationBlobPairConditionalPublication<Self::Revision>,
        Self::Error,
    > {
        let _lock = self.open_publication_lock()?;
        let current_revision = self.read_manifest()?;
        if current_revision.as_ref() != request.expected {
            let current = current_revision
                .map(|revision| {
                    self.versioned_pair(
                        revision,
                        request.first_maximum_bytes,
                        request.second_maximum_bytes,
                    )
                })
                .transpose()?;
            return Ok(
                NativeContinuationBlobPairConditionalPublication::Conflict {
                    current,
                },
            );
        }
        let revision = self.replace_pair_locked(
            current_revision,
            request.first,
            request.second,
        )?;
        Ok(
            NativeContinuationBlobPairConditionalPublication::Published {
                revision,
            },
        )
    }

    fn load_pair_versioned(
        &mut self,
        first_maximum_bytes: NonZeroUsize,
        second_maximum_bytes: NonZeroUsize,
    ) -> Result<
        Option<NativeContinuationVersionedBlobPair<Self::Revision>>,
        Self::Error,
    > {
        let _lock = self.open_read_lock()?;
        let Some(revision) = self.read_manifest()? else {
            return Ok(None);
        };
        self.versioned_pair(revision, first_maximum_bytes, second_maximum_bytes)
            .map(Some)
    }
}

impl NativeContinuationReclaimableBlobPairStore
    for NativeContinuationFileBlobPairStore
{
    type Reclamation = NativeContinuationFileBlobPairReclamation;
    type ReclamationError = NativeContinuationFileBlobPairReclamationError;

    fn reclaim_pair_generations(
        &mut self,
        preserved: &[Self::Revision],
    ) -> Result<Self::Reclamation, Self::ReclamationError> {
        self.reclaim_generations_preserving(preserved)
    }
}

impl NativeContinuationDurableBlobPairStore
    for NativeContinuationFileBlobPairStore
{
    type DurabilityError = NativeContinuationFileBlobPairDurabilityError;

    fn confirm_pair_durability(&mut self) -> Result<(), Self::DurabilityError> {
        let directory =
            File::open(self.manifest_directory()?).map_err(|error| {
                NativeContinuationFileBlobPairDurabilityError::OpenDirectory {
                    kind: error.kind(),
                }
            })?;
        directory.sync_all().map_err(|error| {
            NativeContinuationFileBlobPairDurabilityError::SyncDirectory {
                kind: error.kind(),
            }
        })
    }
}

/// Decodes one canonical exact-revision retention frame.
///
/// # Errors
///
/// Rejects malformed framing, malformed nested revisions, duplicate revisions,
/// or unrepresentable length/count arithmetic.
pub fn decode_file_blob_pair_retention(
    bytes: &[u8],
) -> Result<
    Vec<NativeContinuationFileBlobPairRevision>,
    NativeContinuationFileBlobPairRetentionCodecError,
> {
    use NativeContinuationFileBlobPairRetentionCodecError as CodecError;

    if bytes.len() < RETENTION_HEADER_BYTES {
        return Err(CodecError::Size {
            observed_bytes: bytes.len(),
        });
    }
    if bytes.get(..8) != Some(RETENTION_MAGIC.as_slice()) {
        return Err(CodecError::Magic);
    }
    let count_bytes: [u8; 8] = bytes
        .get(8..16)
        .ok_or(CodecError::Size {
            observed_bytes: bytes.len(),
        })?
        .try_into()
        .map_err(|_error| CodecError::Size {
            observed_bytes: bytes.len(),
        })?;
    let count = usize::try_from(u64::from_le_bytes(count_bytes))
        .map_err(|_error| CodecError::CountRepresentation)?;
    let expected_bytes = count
        .checked_mul(REVISION_BYTES)
        .and_then(|payload| payload.checked_add(RETENTION_HEADER_BYTES))
        .ok_or(CodecError::LengthOverflow)?;
    if bytes.len() != expected_bytes {
        return Err(CodecError::Length {
            expected_bytes,
            observed_bytes: bytes.len(),
        });
    }
    let payload =
        bytes
            .get(RETENTION_HEADER_BYTES..)
            .ok_or(CodecError::Size {
                observed_bytes: bytes.len(),
            })?;
    let (revision_chunks, remainder) = payload.as_chunks::<REVISION_BYTES>();
    if !remainder.is_empty() {
        return Err(CodecError::Length {
            expected_bytes,
            observed_bytes: bytes.len(),
        });
    }
    let mut revisions = Vec::with_capacity(count);
    for (index, revision_bytes) in revision_chunks.iter().enumerate() {
        let revision =
            NativeContinuationFileBlobPairRevision::decode(revision_bytes)
                .map_err(|error| CodecError::Revision { error, index })?;
        if revisions.contains(&revision) {
            return Err(CodecError::Duplicate { index });
        }
        revisions.push(revision);
    }
    Ok(revisions)
}

/// Encodes one exact ordered revision-retention set canonically.
///
/// # Errors
///
/// Rejects duplicate revisions or unrepresentable count/length arithmetic.
pub fn encode_file_blob_pair_retention(
    revisions: &[NativeContinuationFileBlobPairRevision],
) -> Result<Vec<u8>, NativeContinuationFileBlobPairRetentionCodecError> {
    use NativeContinuationFileBlobPairRetentionCodecError as CodecError;

    let count = u64::try_from(revisions.len())
        .map_err(|_error| CodecError::CountRepresentation)?;
    let length = revisions
        .len()
        .checked_mul(REVISION_BYTES)
        .and_then(|payload| payload.checked_add(RETENTION_HEADER_BYTES))
        .ok_or(CodecError::LengthOverflow)?;
    let mut bytes = Vec::with_capacity(length);
    bytes.extend_from_slice(&RETENTION_MAGIC);
    bytes.extend_from_slice(&count.to_le_bytes());
    for (index, revision) in revisions.iter().copied().enumerate() {
        if revisions
            .iter()
            .take(index)
            .any(|current| *current == revision)
        {
            return Err(CodecError::Duplicate { index });
        }
        bytes.extend_from_slice(&revision.encode());
    }
    Ok(bytes)
}

const fn map_coordination_error(
    error: NativeContinuationFileCoordinationError,
) -> NativeContinuationFileBlobPairStoreError {
    match error {
        NativeContinuationFileCoordinationError::Lock { kind } => {
            NativeContinuationFileBlobPairStoreError::Lock { kind }
        },
        NativeContinuationFileCoordinationError::Open { kind } => {
            NativeContinuationFileBlobPairStoreError::LockOpen { kind }
        },
    }
}

// On Linux/Android, a pathname replaced with a writerless FIFO must not
// turn an otherwise bounded manifest/member read into an unbounded wait.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn open_pair_source(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt as _;

    const LINUX_O_NONBLOCK: i32 = 1 << 11;
    const LINUX_O_NOFOLLOW: i32 = 1 << 17;
    OpenOptions::new()
        .read(true)
        .custom_flags(LINUX_O_NONBLOCK | LINUX_O_NOFOLLOW)
        .open(path)
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn open_pair_source(path: &Path) -> io::Result<File> {
    File::open(path)
}

#[cfg(unix)]
fn pair_metadata_matches(before: &fs::Metadata, after: &fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt as _;

    before.is_file()
        && after.is_file()
        && before.dev() == after.dev()
        && before.ino() == after.ino()
        && before.len() == after.len()
        && before.mtime() == after.mtime()
        && before.mtime_nsec() == after.mtime_nsec()
        && before.ctime() == after.ctime()
        && before.ctime_nsec() == after.ctime_nsec()
}

#[cfg(windows)]
fn pair_metadata_matches(before: &fs::Metadata, after: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt as _;

    before.is_file()
        && after.is_file()
        && before.len() == after.len()
        && before.volume_serial_number().is_some()
        && before.volume_serial_number() == after.volume_serial_number()
        && before.file_index().is_some()
        && before.file_index() == after.file_index()
        && before.last_write_time() == after.last_write_time()
        && before.change_time() == after.change_time()
}

#[cfg(not(any(unix, windows)))]
fn pair_metadata_matches(before: &fs::Metadata, after: &fs::Metadata) -> bool {
    before.is_file()
        && after.is_file()
        && before.len() == after.len()
        && before.modified().ok().is_some()
        && before.modified().ok() == after.modified().ok()
}

fn verify_pair_source(
    path: &Path,
    opened: &File,
    before: &fs::Metadata,
) -> io::Result<()> {
    let descriptor = opened.metadata()?;
    let pathname = fs::symlink_metadata(path)?;
    if !pair_metadata_matches(before, &descriptor)
        || !pair_metadata_matches(before, &pathname)
    {
        return Err(io::Error::from(ErrorKind::InvalidData));
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::fd::AsRawFd as _;

        // Inode and change stamps alone do not identify the opened dentry:
        // a parent symlink can redirect the pathname to another hard link
        // of the same immutable inode without changing that inode's stamps.
        let descriptor_path = format!("/proc/self/fd/{}", opened.as_raw_fd());
        let opened_path = fs::read_link(descriptor_path)?;
        let current_path = fs::canonicalize(path)?;
        if opened_path != current_path {
            return Err(io::Error::from(ErrorKind::InvalidData));
        }
    }
    Ok(())
}

fn open_bounded_pair_source(path: &Path) -> io::Result<(File, fs::Metadata)> {
    // Check the literal pathname, never a followed symlink. A post-open
    // descriptor check protects Linux against a regular-to-FIFO open race.
    let before = fs::symlink_metadata(path)?;
    if !before.is_file() {
        return Err(io::Error::from(ErrorKind::InvalidData));
    }
    let opened = open_pair_source(path)?;
    verify_pair_source(path, &opened, &before)?;
    Ok((opened, before))
}

fn cleanup_staging(path: &Path) -> Option<ErrorKind> {
    match fs::remove_file(path) {
        Ok(()) => None,
        Err(error) if error.kind() == ErrorKind::NotFound => None,
        Err(error) => Some(error.kind()),
    }
}

fn decode_manifest(
    bytes: &[u8],
) -> Result<
    NativeContinuationFileBlobPairRevision,
    NativeContinuationFileBlobPairStoreError,
> {
    if bytes.len() != MANIFEST_BYTES {
        return Err(NativeContinuationFileBlobPairStoreError::ManifestSize {
            observed_bytes: bytes.len(),
        });
    }
    if bytes.get(..8) != Some(MANIFEST_MAGIC.as_slice()) {
        return Err(NativeContinuationFileBlobPairStoreError::ManifestMagic);
    }
    let epoch_slice = bytes.get(8..16).ok_or(
        NativeContinuationFileBlobPairStoreError::ManifestSize {
            observed_bytes: bytes.len(),
        },
    )?;
    let epoch_bytes: [u8; 8] = epoch_slice.try_into().map_err(|_error| {
        NativeContinuationFileBlobPairStoreError::ManifestSize {
            observed_bytes: bytes.len(),
        }
    })?;
    let generation_slice = bytes.get(16..24).ok_or(
        NativeContinuationFileBlobPairStoreError::ManifestSize {
            observed_bytes: bytes.len(),
        },
    )?;
    let generation_bytes: [u8; 8] =
        generation_slice.try_into().map_err(|_error| {
            NativeContinuationFileBlobPairStoreError::ManifestSize {
                observed_bytes: bytes.len(),
            }
        })?;
    let epoch = u64::from_le_bytes(epoch_bytes);
    let generation = u64::from_le_bytes(generation_bytes);
    if generation == 0 {
        return Err(
            NativeContinuationFileBlobPairStoreError::ManifestGenerationZero,
        );
    }
    Ok(NativeContinuationFileBlobPairRevision { epoch, generation })
}

fn encode_manifest(
    generation: NativeContinuationFileBlobPairRevision,
) -> [u8; MANIFEST_BYTES] {
    let mut bytes = [0u8; MANIFEST_BYTES];
    bytes[..8].copy_from_slice(&MANIFEST_MAGIC);
    bytes[8..16].copy_from_slice(&generation.epoch.to_le_bytes());
    bytes[16..24].copy_from_slice(&generation.generation.to_le_bytes());
    bytes
}

fn next_pair_id() -> Result<u64, NativeContinuationFileBlobPairStoreError> {
    NEXT_PAIR_ID
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |current| {
            current.checked_add(1)
        })
        .map_err(|_current| {
            NativeContinuationFileBlobPairStoreError::SequenceExhausted
        })
}

fn write_generation_member(
    file: &mut File,
    bytes: &[u8],
    member: NativeContinuationFileBlobPairMember,
) -> Result<(), NativeContinuationFileBlobPairStoreError> {
    file.write_all(bytes).map_err(|error| {
        NativeContinuationFileBlobPairStoreError::GenerationWrite {
            kind: error.kind(),
            member,
        }
    })?;
    file.sync_all().map_err(|error| {
        NativeContinuationFileBlobPairStoreError::GenerationSync {
            kind: error.kind(),
            member,
        }
    })
}

#[cfg(test)]
#[path = "../../../../../tests/runtime/blob_pair/regular_file_admission.rs"]
mod regular_file_admission;
