//! Revision-tracked shared state for live B-spline mutation invalidation (#741).
use martensite_tkernel::standard::{SharedReadFailure, SharedState};
use std::ops::{Deref, DerefMut};
use std::sync::RwLockReadGuard;
#[cfg(test)]
use std::sync::RwLockWriteGuard;
use std::sync::atomic::{AtomicU64, Ordering};

/// Wraps `SharedState<T>` with a monotonically increasing atomic modification revision.
pub(super) struct TrackedState<T> {
    inner: SharedState<T>,
    revision: AtomicU64,
}

impl<T> TrackedState<T> {
    /// Creates a tracked state initialized at revision `1`.
    pub(super) fn new(value: T) -> Self {
        Self {
            inner: SharedState::new(value),
            revision: AtomicU64::new(1),
        }
    }

    /// Reads the current monotonic modification revision without locking.
    #[inline]
    pub(super) fn revision(&self) -> u64 {
        self.revision.load(Ordering::Relaxed)
    }

    /// Acquires a shared read guard without changing the revision.
    #[inline]
    pub(super) fn read(&self) -> impl Deref<Target = T> + '_ {
        self.inner.read()
    }

    /// Attempts to acquire a non-blocking read guard without changing the revision.
    #[inline]
    pub(super) fn try_read(&self) -> Result<RwLockReadGuard<'_, T>, SharedReadFailure> {
        self.inner.try_read()
    }

    /// Acquires an exclusive write guard and advances the modification revision.
    #[inline]
    pub(super) fn write(&self) -> impl DerefMut<Target = T> + '_ {
        let guard = self.inner.write();
        self.revision.fetch_add(1, Ordering::Relaxed);
        guard
    }

    /// Attempts to acquire a non-blocking exclusive write guard and advances revision on success.
    #[cfg(test)]
    #[inline]
    pub(super) fn try_write(&self) -> Option<RwLockWriteGuard<'_, T>> {
        let guard = self.inner.try_write()?;
        self.revision.fetch_add(1, Ordering::Relaxed);
        Some(guard)
    }

    /// Acquires an exclusive write guard for derived-cache updates without advancing revision.
    #[inline]
    pub(super) fn write_untracked(&self) -> impl DerefMut<Target = T> + '_ {
        self.inner.write()
    }

    /// Clones a coherent snapshot of the stored state.
    #[inline]
    pub(super) fn snapshot(&self) -> T
    where
        T: Clone,
    {
        self.inner.snapshot()
    }
}
