use core::marker::PhantomData;

use crate::cache::{Cache, GetColumn};
use crate::column::{Column, ColumnValue};

/// Compile-time restricted view of a cache.
///
/// `col::<FLAG>()` gives shared access to columns whose dirty bit is in
/// `READS`, `WRITES`, or is zero (parameters / metadata columns).
/// `set::<FLAG>()`, `touch::<FLAG>()`, and `modify::<FLAG>()` mutate
/// columns declared in `WRITES`.
///
/// Access violations are caught at compile time via `const { assert!(...) }`.
///
/// # Safety invariant
///
/// All internal access goes through raw field pointers (via
/// `GetColumn::column_ptr` / `column_mut_ptr` and cached `dirty_ptr`).
/// No intermediate `&C` or `&mut C` is ever created, so holding a
/// `&'a Column<A>` from `col()` while calling `set()` on a different
/// column B does not violate Stacked Borrows -- the references are
/// derived from disjoint field projections.
///
/// The overall invariant holds because:
/// - The pipeline executes nodes sequentially (single-threaded).
/// - Each column occupies disjoint memory from other columns and the dirty slice.
/// - The `CacheView` lifetime `'a` is tied to the `&mut C` it was created from.
pub struct CacheView<'a, C: Cache, const READS: u128, const WRITES: u128> {
    ptr: *mut C,
    dirty_ptr: *mut u128,
    dirty_len: usize,
    num_rows: usize,
    _marker: PhantomData<&'a mut C>,
}

impl<'a, C: Cache, const READS: u128, const WRITES: u128> CacheView<'a, C, READS, WRITES> {
    /// Create a new view from an exclusive reference to a cache.
    #[inline]
    pub fn new(cache: &'a mut C) -> Self {
        let ptr = cache as *mut C;
        unsafe {
            Self {
                ptr,
                dirty_ptr: C::dirty_ptr(ptr),
                dirty_len: C::dirty_len(ptr),
                num_rows: C::num_rows_ptr(ptr),
                _marker: PhantomData,
            }
        }
    }

    /// Read-only access to a column.
    ///
    /// Allowed if `FLAG` is declared in `READS`, `WRITES`, or is zero
    /// (convention for parameter/metadata columns).
    ///
    /// The returned reference has lifetime `'a` (the cache lifetime), not
    /// the shorter `&self` lifetime. This lets you hold a `&Column` while
    /// calling `set`/`modify` for a *different* column -- the typical HFT
    /// pattern of iterating changed rows from one column while writing
    /// another.
    #[inline]
    pub fn col<const FLAG: u128>(&self) -> &'a Column<<C as GetColumn<FLAG>>::Value>
    where
        C: GetColumn<FLAG>,
    {
        const {
            assert!(
                (FLAG & (READS | WRITES)) != 0 || FLAG == 0,
                "CacheView: column not declared in reads() or writes()"
            );
        }
        unsafe { &*<C as GetColumn<FLAG>>::column_ptr(self.ptr) }
    }

    /// Set a column value with automatic dirty propagation.
    ///
    /// Only marks dirty if the value actually changed (epsilon-aware for
    /// floats). This matches the C++ `Column::set(idx, val)` ergonomics
    /// where the column's bound dirty pointer handles propagation.
    ///
    /// Takes `&self` (not `&mut self`) so it can be called while an
    /// iterator from `col().changed_rows()` is live -- safe because the
    /// pipeline guarantees sequential single-threaded execution and
    /// columns occupy disjoint memory.
    #[inline]
    pub fn set<const FLAG: u128>(&self, idx: usize, val: <C as GetColumn<FLAG>>::Value)
    where
        C: GetColumn<FLAG>,
        <C as GetColumn<FLAG>>::Value: ColumnValue,
    {
        const {
            assert!(
                (FLAG & WRITES) != 0,
                "CacheView: column not declared in writes()"
            );
        }
        unsafe {
            let col = &mut *<C as GetColumn<FLAG>>::column_mut_ptr(self.ptr);
            let dirty = core::slice::from_raw_parts_mut(self.dirty_ptr, self.dirty_len);
            col.set(idx, val, dirty);
        }
    }

    /// Mark a column row as changed without modifying the value.
    #[inline]
    pub fn touch<const FLAG: u128>(&self, idx: usize)
    where
        C: GetColumn<FLAG>,
    {
        const {
            assert!(
                (FLAG & WRITES) != 0,
                "CacheView: column not declared in writes()"
            );
        }
        unsafe {
            let col = &mut *<C as GetColumn<FLAG>>::column_mut_ptr(self.ptr);
            let dirty = core::slice::from_raw_parts_mut(self.dirty_ptr, self.dirty_len);
            col.touch(idx, dirty);
        }
    }

    /// Mutate a column value in place and mark it dirty.
    ///
    /// Use this for partial struct updates where replacing the whole
    /// value via `set()` would be verbose. The closure receives a scoped
    /// `&mut V` that cannot outlive the call.
    #[inline]
    pub fn modify<const FLAG: u128>(
        &self,
        idx: usize,
        f: impl FnOnce(&mut <C as GetColumn<FLAG>>::Value),
    ) where
        C: GetColumn<FLAG>,
    {
        const {
            assert!(
                (FLAG & WRITES) != 0,
                "CacheView: column not declared in writes()"
            );
        }
        unsafe {
            let col = &mut *<C as GetColumn<FLAG>>::column_mut_ptr(self.ptr);
            let dirty = core::slice::from_raw_parts_mut(self.dirty_ptr, self.dirty_len);
            f(col.get_mut(idx));
            col.touch(idx, dirty);
        }
    }

    /// Like [`set`](Self::set) but without bounds checks.
    ///
    /// # Safety
    /// `idx` must be less than `num_rows()`.
    #[inline]
    pub unsafe fn set_unchecked<const FLAG: u128>(
        &self,
        idx: usize,
        val: <C as GetColumn<FLAG>>::Value,
    ) where
        C: GetColumn<FLAG>,
        <C as GetColumn<FLAG>>::Value: ColumnValue,
    {
        const {
            assert!(
                (FLAG & WRITES) != 0,
                "CacheView: column not declared in writes()"
            );
        }
        unsafe {
            let col = &mut *<C as GetColumn<FLAG>>::column_mut_ptr(self.ptr);
            let dirty = core::slice::from_raw_parts_mut(self.dirty_ptr, self.dirty_len);
            col.set_unchecked(idx, val, dirty);
        }
    }

    /// Like [`touch`](Self::touch) but without bounds checks.
    ///
    /// # Safety
    /// `idx` must be less than `num_rows()`.
    #[inline]
    pub unsafe fn touch_unchecked<const FLAG: u128>(&self, idx: usize)
    where
        C: GetColumn<FLAG>,
    {
        const {
            assert!(
                (FLAG & WRITES) != 0,
                "CacheView: column not declared in writes()"
            );
        }
        unsafe {
            let col = &mut *<C as GetColumn<FLAG>>::column_mut_ptr(self.ptr);
            let dirty = core::slice::from_raw_parts_mut(self.dirty_ptr, self.dirty_len);
            col.touch_unchecked(idx, dirty);
        }
    }

    /// Like [`modify`](Self::modify) but without bounds checks.
    ///
    /// # Safety
    /// `idx` must be less than `num_rows()`.
    #[inline]
    pub unsafe fn modify_unchecked<const FLAG: u128>(
        &self,
        idx: usize,
        f: impl FnOnce(&mut <C as GetColumn<FLAG>>::Value),
    ) where
        C: GetColumn<FLAG>,
    {
        const {
            assert!(
                (FLAG & WRITES) != 0,
                "CacheView: column not declared in writes()"
            );
        }
        unsafe {
            let col = &mut *<C as GetColumn<FLAG>>::column_mut_ptr(self.ptr);
            let dirty = core::slice::from_raw_parts_mut(self.dirty_ptr, self.dirty_len);
            f(col.get_mut_unchecked(idx));
            col.touch_unchecked(idx, dirty);
        }
    }

    #[inline]
    pub fn num_rows(&self) -> usize {
        self.num_rows
    }

    #[inline]
    pub fn is_dirty(&self, idx: usize, flags: u128) -> bool {
        unsafe { *self.dirty_ptr.add(idx) & flags != 0 }
    }

    /// Set event-only dirty bits on a row.
    ///
    /// Use this for flags that don't own a column (e.g. `L2_UPDATE`,
    /// `SPREAD_CHANGE`, `FLUSH`). Mirrors C++ `cache.mark_dirty(idx, events)`.
    #[inline]
    pub fn mark_event(&self, idx: usize, flags: u128) {
        unsafe { *self.dirty_ptr.add(idx) |= flags }
    }

    /// Read-only snapshot of the dirty-flags slice.
    #[inline]
    pub fn dirty(&self) -> &[u128] {
        unsafe { core::slice::from_raw_parts(self.dirty_ptr as *const u128, self.dirty_len) }
    }
}
