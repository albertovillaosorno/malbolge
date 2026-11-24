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
//   - Filesystem binding for one preconfigured opaque byte blob.
// - Must-Not:
//   - Interpret application bytes, choose byte limits, infer policy, or remove
//     a published destination before replacement.
// - Allows:
//   - Inputs: explicit destination path plus admitted bounded blob operations.
//   - Outputs: absent/present bytes or exact filesystem failure evidence.
//   - Side effects: bounded file reads and same-directory staged publication.
// - Split-When:
//   - Multi-object transactions or distributed consensus gains semantics.
// - Merge-When:
//   - One filesystem adapter owns the same single-blob lifecycle everywhere.
// - Summary:
//   - Binds opaque blob storage to fail-closed standard filesystem I/O.
// - Description:
//   - A stable sibling lock serializes cooperating publishers around compare
//     and staged rename; failed publication preserves destination.
// - Usage:
//   - Construct with one explicit file path and pass through the blob-store
//     port.
// - Defaults:
//   - Missing files load as absent; staging never deletes a published blob.
//

//! Filesystem-backed outbound adapter for one opaque tiered-execution blob.

use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read as _, Write as _};
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::{io, process};

use crate::blob_store::{
    NativeContinuationBlobConditionalPublication,
    NativeContinuationBlobConditionalPublicationResult,
    NativeContinuationBlobConditionalRemoval,
    NativeContinuationBlobConditionalRemovalResult,
    NativeContinuationBlobLoadResult, NativeContinuationBlobRemoval,
    NativeContinuationBlobRemovalResult, NativeContinuationBlobStore,
    NativeContinuationConditionalBlobStore,
    NativeContinuationConditionalRemovableBlobStore,
    NativeContinuationDurableBlobStore, NativeContinuationRemovableBlobStore,
};
use crate::file_coordination::{
    NativeContinuationFileCoordination,
    NativeContinuationFileCoordinationError,
    NativeContinuationFileExclusiveGuard,
};

const MAX_STAGING_ATTEMPTS: usize = 64;
static NEXT_STAGING_ID: AtomicU64 = AtomicU64::new(1);

/// Why a committed filesystem publication could not confirm durability.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeContinuationFileBlobDurabilityError {
    /// Configured destination does not expose a parent directory.
    InvalidDestination,
    /// Opening the destination directory for durability confirmation failed.
    OpenDirectory {
        /// Host filesystem error category.
        kind: ErrorKind,
    },
    /// Synchronizing the destination directory entry failed after publication.
    SyncDirectory {
        /// Host filesystem error category.
        kind: ErrorKind,
    },
}

/// Why filesystem-backed blob storage failed closed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeContinuationFileBlobStoreError {
    /// Caller byte limit cannot be represented by the host read API.
    ByteLimitRepresentation {
        /// Exact positive bound that could not be represented.
        maximum_bytes: NonZeroUsize,
    },
    /// Supplied prelocked guard belongs to a different coordination path.
    CoordinationMismatch,
    /// Configured destination does not name one file entry.
    InvalidDestination,
    /// A loaded file contained more bytes than the caller admitted.
    LoadByteLimit {
        /// Exact positive bound supplied by application orchestration.
        maximum_bytes: NonZeroUsize,
    },
    /// Acquiring the stable sibling publication lock failed.
    Lock {
        /// Host filesystem error category.
        kind: ErrorKind,
    },
    /// Opening the stable sibling publication-lock file failed.
    LockOpen {
        /// Host filesystem error category.
        kind: ErrorKind,
    },
    /// Existing destination is a symlink, directory, FIFO, or other non-file.
    NonRegularSource,
    /// Opening an existing destination failed for a reason other than absence.
    Open {
        /// Host filesystem error category.
        kind: ErrorKind,
    },
    /// Publishing the fully synced staging file failed.
    Publish {
        /// Best-effort staging cleanup failure after publication rejection.
        cleanup: Option<ErrorKind>,
        /// Host filesystem publication error category.
        kind: ErrorKind,
    },
    /// Reading bounded destination bytes failed.
    Read {
        /// Host filesystem error category.
        kind: ErrorKind,
    },
    /// Removing the configured destination failed.
    Remove {
        /// Host filesystem error category.
        kind: ErrorKind,
    },
    /// No collision-free staging filename was available in the retry budget.
    StagingExhausted,
    /// Creating one same-directory staging file failed.
    StagingOpen {
        /// Host filesystem error category.
        kind: ErrorKind,
    },
    /// The staging identifier space was exhausted without wrapping.
    StagingSequenceExhausted,
    /// Syncing complete staging bytes before publication failed.
    Sync {
        /// Best-effort staging cleanup failure after sync rejection.
        cleanup: Option<ErrorKind>,
        /// Host filesystem error category.
        kind: ErrorKind,
    },
    /// Writing complete admitted bytes to staging failed.
    Write {
        /// Best-effort staging cleanup failure after write rejection.
        cleanup: Option<ErrorKind>,
        /// Host filesystem error category.
        kind: ErrorKind,
    },
}

type NativeContinuationFileBlobRemovalResult =
    NativeContinuationBlobRemovalResult<NativeContinuationFileBlobStoreError>;

type NativeContinuationFileStagingOpenResult =
    Result<(File, PathBuf), NativeContinuationFileBlobStoreError>;

/// One conditional blob replacement performed under caller-held coordination.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct NativeContinuationFileBlobPrelockedCasRequest<'bytes> {
    expected: Option<&'bytes [u8]>,
    maximum_bytes: NonZeroUsize,
    replacement: &'bytes [u8],
}

impl<'bytes> NativeContinuationFileBlobPrelockedCasRequest<'bytes> {
    /// Binds exact expected/replacement bytes and the bounded current read.
    #[must_use]
    pub(crate) const fn new(
        expected: Option<&'bytes [u8]>,
        replacement: &'bytes [u8],
        maximum_bytes: NonZeroUsize,
    ) -> Self {
        Self {
            expected,
            maximum_bytes,
            replacement,
        }
    }
}

/// Filesystem-backed store for one explicit tiered-execution blob path.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NativeContinuationFileBlobStore {
    coordination: Option<NativeContinuationFileCoordination>,
    destination: PathBuf,
}

impl NativeContinuationFileBlobStore {
    pub(crate) fn compare_and_swap_prelocked(
        &self,
        guard: &NativeContinuationFileExclusiveGuard,
        request: NativeContinuationFileBlobPrelockedCasRequest<'_>,
    ) -> NativeContinuationBlobConditionalPublicationResult<
        NativeContinuationFileBlobStoreError,
    > {
        let current = self.load_prelocked(guard, request.maximum_bytes)?;
        if current.as_deref() != request.expected {
            return Ok(
                NativeContinuationBlobConditionalPublication::Conflict {
                    current,
                },
            );
        }
        self.replace_locked(request.replacement)?;
        Ok(NativeContinuationBlobConditionalPublication::Published)
    }

    fn coordination(
        &self,
    ) -> Result<
        NativeContinuationFileCoordination,
        NativeContinuationFileBlobStoreError,
    > {
        self.coordination.clone().map_or_else(
            || {
                self.lock_path()
                    .map(NativeContinuationFileCoordination::new)
            },
            Ok,
        )
    }

    /// Returns the exact adapter-owned destination path.
    #[must_use]
    pub fn destination(&self) -> &Path {
        &self.destination
    }

    fn destination_directory(
        &self,
    ) -> Result<&Path, NativeContinuationFileBlobDurabilityError> {
        let Some(parent) = self.destination.parent() else {
            return Err(
                NativeContinuationFileBlobDurabilityError::InvalidDestination,
            );
        };
        if parent.as_os_str().is_empty() {
            Ok(Path::new("."))
        } else {
            Ok(parent)
        }
    }

    pub(crate) fn load_prelocked(
        &self,
        guard: &NativeContinuationFileExclusiveGuard,
        maximum_bytes: NonZeroUsize,
    ) -> NativeContinuationBlobLoadResult<NativeContinuationFileBlobStoreError>
    {
        self.require_exclusive_guard(guard)?;
        self.load_unlocked(maximum_bytes)
    }

    fn load_unlocked(
        &self,
        maximum_bytes: NonZeroUsize,
    ) -> NativeContinuationBlobLoadResult<NativeContinuationFileBlobStoreError>
    {
        // Reject FIFOs before opening: ordinary File::open can block forever
        // when no writer has joined. Do not follow a symlink to foreign state.
        let metadata = match fs::symlink_metadata(&self.destination) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == ErrorKind::NotFound => {
                return Ok(None);
            },
            Err(error) => {
                return Err(NativeContinuationFileBlobStoreError::Open {
                    kind: error.kind(),
                });
            },
        };
        if !metadata.is_file() {
            return Err(NativeContinuationFileBlobStoreError::NonRegularSource);
        }
        let mut file = open_bounded_blob_source(&self.destination, &metadata)
            .map_err(|error| map_blob_source_error(&error))?;
        let read_limit =
            u64::try_from(maximum_bytes.get()).map_err(|_error| {
                NativeContinuationFileBlobStoreError::ByteLimitRepresentation {
                    maximum_bytes,
                }
            })?;
        let mut bytes = Vec::new();
        {
            let mut bounded = (&mut file).take(read_limit);
            let _read_bytes =
                bounded.read_to_end(&mut bytes).map_err(|error| {
                    NativeContinuationFileBlobStoreError::Read {
                        kind: error.kind(),
                    }
                })?;
        }
        let mut extra = [0u8; 1];
        let extra_bytes = file.read(&mut extra).map_err(|error| {
            NativeContinuationFileBlobStoreError::Read { kind: error.kind() }
        })?;
        if extra_bytes == 0 {
            verify_blob_source(&self.destination, &file, &metadata)
                .map_err(|error| map_blob_source_error(&error))?;
            return Ok(Some(bytes));
        }
        Err(NativeContinuationFileBlobStoreError::LoadByteLimit {
            maximum_bytes,
        })
    }

    fn lock_path(
        &self,
    ) -> Result<PathBuf, NativeContinuationFileBlobStoreError> {
        let Some(file_name) = self.destination.file_name() else {
            return Err(
                NativeContinuationFileBlobStoreError::InvalidDestination,
            );
        };
        let mut lock_name = file_name.to_os_string();
        lock_name.push(".lock");
        Ok(self.destination.with_file_name(lock_name))
    }

    /// Binds one filesystem adapter to an explicit destination path.
    #[must_use]
    pub const fn new(destination: PathBuf) -> Self {
        Self {
            coordination: None,
            destination,
        }
    }

    fn open_publication_lock(
        &self,
    ) -> Result<
        NativeContinuationFileExclusiveGuard,
        NativeContinuationFileBlobStoreError,
    > {
        self.coordination()?
            .acquire_exclusive()
            .map_err(map_coordination_error)
    }

    fn open_staging(&self) -> NativeContinuationFileStagingOpenResult {
        for _attempt in 0..MAX_STAGING_ATTEMPTS {
            let staging_id = next_staging_id()?;
            let staging = self.staging_path(staging_id)?;
            match OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&staging)
            {
                Ok(file) => return Ok((file, staging)),
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {},
                Err(error) => {
                    return Err(
                        NativeContinuationFileBlobStoreError::StagingOpen {
                            kind: error.kind(),
                        },
                    );
                },
            }
        }
        Err(NativeContinuationFileBlobStoreError::StagingExhausted)
    }

    fn remove_locked(&self) -> NativeContinuationFileBlobRemovalResult {
        match fs::remove_file(&self.destination) {
            Ok(()) => Ok(NativeContinuationBlobRemoval::Removed),
            Err(error) if error.kind() == ErrorKind::NotFound => {
                Ok(NativeContinuationBlobRemoval::Missing)
            },
            Err(error) => Err(NativeContinuationFileBlobStoreError::Remove {
                kind: error.kind(),
            }),
        }
    }

    fn replace_locked(
        &self,
        bytes: &[u8],
    ) -> Result<(), NativeContinuationFileBlobStoreError> {
        let (mut staging_file, staging_path) = self.open_staging()?;
        if let Err(error) = staging_file.write_all(bytes) {
            drop(staging_file);
            return Err(NativeContinuationFileBlobStoreError::Write {
                cleanup: cleanup_staging(&staging_path),
                kind: error.kind(),
            });
        }
        if let Err(error) = staging_file.sync_all() {
            drop(staging_file);
            return Err(NativeContinuationFileBlobStoreError::Sync {
                cleanup: cleanup_staging(&staging_path),
                kind: error.kind(),
            });
        }
        drop(staging_file);
        if let Err(error) = fs::rename(&staging_path, &self.destination) {
            return Err(NativeContinuationFileBlobStoreError::Publish {
                cleanup: cleanup_staging(&staging_path),
                kind: error.kind(),
            });
        }
        Ok(())
    }

    fn require_exclusive_guard(
        &self,
        guard: &NativeContinuationFileExclusiveGuard,
    ) -> Result<(), NativeContinuationFileBlobStoreError> {
        if self.coordination()?.matches_exclusive(guard) {
            Ok(())
        } else {
            Err(NativeContinuationFileBlobStoreError::CoordinationMismatch)
        }
    }

    fn staging_path(
        &self,
        staging_id: u64,
    ) -> Result<PathBuf, NativeContinuationFileBlobStoreError> {
        let Some(file_name) = self.destination.file_name() else {
            return Err(
                NativeContinuationFileBlobStoreError::InvalidDestination,
            );
        };
        let mut staging_name = file_name.to_os_string();
        staging_name.push(format!(".stage.{}.{staging_id}", process::id()));
        Ok(self.destination.with_file_name(staging_name))
    }

    /// Binds one filesystem adapter to an explicit shared coordination domain.
    #[must_use]
    pub const fn with_coordination(
        destination: PathBuf,
        coordination: NativeContinuationFileCoordination,
    ) -> Self {
        Self {
            coordination: Some(coordination),
            destination,
        }
    }
}

impl NativeContinuationBlobStore for NativeContinuationFileBlobStore {
    type Error = NativeContinuationFileBlobStoreError;

    fn load(
        &mut self,
        maximum_bytes: NonZeroUsize,
    ) -> NativeContinuationBlobLoadResult<Self::Error> {
        self.load_unlocked(maximum_bytes)
    }

    fn replace(&mut self, bytes: &[u8]) -> Result<(), Self::Error> {
        let _lock = self.open_publication_lock()?;
        self.replace_locked(bytes)
    }
}

impl NativeContinuationConditionalBlobStore
    for NativeContinuationFileBlobStore
{
    fn compare_and_swap(
        &mut self,
        expected: Option<&[u8]>,
        replacement: &[u8],
        maximum_bytes: NonZeroUsize,
    ) -> NativeContinuationBlobConditionalPublicationResult<Self::Error> {
        let coordination = self.coordination()?;
        let guard = coordination
            .acquire_exclusive()
            .map_err(map_coordination_error)?;
        self.compare_and_swap_prelocked(
            &guard,
            NativeContinuationFileBlobPrelockedCasRequest::new(
                expected,
                replacement,
                maximum_bytes,
            ),
        )
    }
}

impl NativeContinuationConditionalRemovableBlobStore
    for NativeContinuationFileBlobStore
{
    fn compare_and_remove(
        &mut self,
        expected: Option<&[u8]>,
        maximum_bytes: NonZeroUsize,
    ) -> NativeContinuationBlobConditionalRemovalResult<Self::Error> {
        let coordination = self.coordination()?;
        let guard = coordination
            .acquire_exclusive()
            .map_err(map_coordination_error)?;
        let current = self.load_prelocked(&guard, maximum_bytes)?;
        if current.as_deref() != expected {
            return Ok(NativeContinuationBlobConditionalRemoval::Conflict {
                current,
            });
        }
        let Some(_current) = current else {
            return Ok(NativeContinuationBlobConditionalRemoval::Missing);
        };
        match self.remove_locked()? {
            NativeContinuationBlobRemoval::Missing => {
                Ok(NativeContinuationBlobConditionalRemoval::Missing)
            },
            NativeContinuationBlobRemoval::Removed => {
                Ok(NativeContinuationBlobConditionalRemoval::Removed)
            },
        }
    }
}

impl NativeContinuationRemovableBlobStore for NativeContinuationFileBlobStore {
    fn remove(&mut self) -> NativeContinuationBlobRemovalResult<Self::Error> {
        let _lock = self.open_publication_lock()?;
        self.remove_locked()
    }
}

impl NativeContinuationDurableBlobStore for NativeContinuationFileBlobStore {
    type DurabilityError = NativeContinuationFileBlobDurabilityError;

    fn confirm_durability(&mut self) -> Result<(), Self::DurabilityError> {
        let directory_path = self.destination_directory()?;
        let directory = File::open(directory_path).map_err(|error| {
            NativeContinuationFileBlobDurabilityError::OpenDirectory {
                kind: error.kind(),
            }
        })?;
        directory.sync_all().map_err(|error| {
            NativeContinuationFileBlobDurabilityError::SyncDirectory {
                kind: error.kind(),
            }
        })
    }
}

fn map_blob_source_error(
    error: &io::Error,
) -> NativeContinuationFileBlobStoreError {
    if error.kind() == ErrorKind::InvalidData {
        NativeContinuationFileBlobStoreError::NonRegularSource
    } else {
        NativeContinuationFileBlobStoreError::Open { kind: error.kind() }
    }
}

// The pre-open metadata is not authority: the opened inode must still match
// the literal pathname. Linux uses nonblocking, nonfollowing opens so a FIFO
// or symlink substituted after the lstat cannot block or redirect a read.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn open_blob_source(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt as _;

    const LINUX_O_NONBLOCK: i32 = 1 << 11;
    const LINUX_O_NOFOLLOW: i32 = 1 << 17;
    OpenOptions::new()
        .read(true)
        .custom_flags(LINUX_O_NONBLOCK | LINUX_O_NOFOLLOW)
        .open(path)
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn open_blob_source(path: &Path) -> io::Result<File> {
    File::open(path)
}

#[cfg(unix)]
fn blob_metadata_matches(before: &fs::Metadata, after: &fs::Metadata) -> bool {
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
fn blob_metadata_matches(before: &fs::Metadata, after: &fs::Metadata) -> bool {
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
fn blob_metadata_matches(before: &fs::Metadata, after: &fs::Metadata) -> bool {
    before.is_file()
        && after.is_file()
        && before.len() == after.len()
        && before.modified().ok().is_some()
        && before.modified().ok() == after.modified().ok()
}

pub(crate) fn verify_blob_source(
    path: &Path,
    file: &File,
    before: &fs::Metadata,
) -> io::Result<()> {
    let opened = file.metadata()?;
    let named = fs::symlink_metadata(path)?;
    if !blob_metadata_matches(before, &opened)
        || !blob_metadata_matches(before, &named)
    {
        return Err(io::Error::from(ErrorKind::InvalidData));
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::fd::AsRawFd as _;

        // A relinked hard-link alias can name the same inode at a different
        // dentry. Bind the opened path, not only the inode, to the destination.
        let descriptor = format!("/proc/self/fd/{}", file.as_raw_fd());
        if fs::read_link(descriptor)? != fs::canonicalize(path)? {
            return Err(io::Error::from(ErrorKind::InvalidData));
        }
    }
    Ok(())
}

pub(crate) fn open_bounded_blob_source(
    path: &Path,
    before: &fs::Metadata,
) -> io::Result<File> {
    let file = open_blob_source(path)?;
    verify_blob_source(path, &file, before)?;
    Ok(file)
}

const fn map_coordination_error(
    error: NativeContinuationFileCoordinationError,
) -> NativeContinuationFileBlobStoreError {
    match error {
        NativeContinuationFileCoordinationError::Lock { kind } => {
            NativeContinuationFileBlobStoreError::Lock { kind }
        },
        NativeContinuationFileCoordinationError::Open { kind } => {
            NativeContinuationFileBlobStoreError::LockOpen { kind }
        },
    }
}

fn cleanup_staging(staging_path: &Path) -> Option<ErrorKind> {
    match fs::remove_file(staging_path) {
        Ok(()) => None,
        Err(error) if error.kind() == ErrorKind::NotFound => None,
        Err(error) => Some(error.kind()),
    }
}

fn next_staging_id() -> Result<u64, NativeContinuationFileBlobStoreError> {
    NEXT_STAGING_ID
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |current| {
            current.checked_add(1)
        })
        .map_err(|_current| {
            NativeContinuationFileBlobStoreError::StagingSequenceExhausted
        })
}
