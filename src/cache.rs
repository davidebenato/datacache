use crate::Column;

/// Core interface for any column-oriented cache.
///
/// A cache owns a per-row dirty-flags vector and knows its row count.
/// Concrete caches implement this along with [`GetColumn`] for each column.
pub trait Cache: Sized {
    fn num_rows(&self) -> usize;

    fn dirty(&self) -> &[u128];
    fn dirty_mut(&mut self) -> &mut [u128];

    fn resize(&mut self, n: usize);

    fn clear_dirty(&mut self) {
        self.dirty_mut().fill(0);
    }

    fn clear_dirty_row(&mut self, idx: usize) {
        self.dirty_mut()[idx] = 0;
    }

    #[inline]
    fn is_dirty(&self, idx: usize, flags: u128) -> bool {
        (self.dirty()[idx] & flags) != 0
    }

    #[inline]
    fn mark_dirty(&mut self, idx: usize, flags: u128) {
        self.dirty_mut()[idx] |= flags;
    }

    /// Raw pointer to the dirty-flags buffer.
    ///
    /// Used by `CacheView` to avoid creating intermediate `&mut Self`.
    ///
    /// # Safety
    /// `this` must point to a valid, initialized instance.
    unsafe fn dirty_ptr(this: *mut Self) -> *mut u128;

    /// Length of the dirty-flags buffer via raw pointer.
    ///
    /// # Safety
    /// `this` must point to a valid, initialized instance.
    unsafe fn dirty_len(this: *const Self) -> usize;

    /// Row count via raw pointer.
    ///
    /// # Safety
    /// `this` must point to a valid, initialized instance.
    unsafe fn num_rows_ptr(this: *const Self) -> usize;
}

/// Compile-time column accessor keyed by a dirty-flag bit.
///
/// Each column in a concrete cache gets its own `GetColumn<FLAG>` impl,
/// enabling `CacheView` to resolve the correct column at compile time.
pub trait GetColumn<const FLAG: u128>: Cache {
    type Value;
    fn column(&self) -> &Column<Self::Value>;
    fn column_mut(&mut self) -> &mut Column<Self::Value>;
    fn column_and_dirty(&mut self) -> (&mut Column<Self::Value>, &mut [u128]);

    /// Raw const pointer to the column, without creating `&Self`.
    ///
    /// # Safety
    /// `this` must point to a valid, initialized instance.
    unsafe fn column_ptr(this: *const Self) -> *const Column<Self::Value>;

    /// Raw mut pointer to the column, without creating `&mut Self`.
    ///
    /// # Safety
    /// `this` must point to a valid, initialized instance.
    unsafe fn column_mut_ptr(this: *mut Self) -> *mut Column<Self::Value>;
}
