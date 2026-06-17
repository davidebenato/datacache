/// Change-detecting equality for column values.
///
/// Uses epsilon comparison for floats; exact equality for everything else.
/// Implement this for custom column value types.
pub trait ColumnValue: Sized {
    fn value_eq(&self, other: &Self) -> bool;
}

/// Implement [`ColumnValue`] via `PartialEq` for one or more types.
///
/// Use this for custom column value types that derive `PartialEq`:
///
/// ```rust
/// use datacache::{impl_column_value_eq, ColumnValue};
///
/// #[derive(Clone, Default, PartialEq)]
/// pub struct MyTick { pub price: f64, pub qty: u32 }
///
/// impl_column_value_eq!(MyTick);
/// ```
#[macro_export]
macro_rules! impl_column_value_eq {
    ($($ty:ty),* $(,)?) => {
        $(impl $crate::ColumnValue for $ty {
            #[inline]
            fn value_eq(&self, other: &Self) -> bool { self == other }
        })*
    };
}

impl_column_value_eq!(
    bool, u8, u16, u32, u64, u128, i8, i16, i32, i64, i128, usize, isize
);

impl ColumnValue for f64 {
    #[inline]
    fn value_eq(&self, other: &Self) -> bool {
        (self - other).abs() <= 1e-9
    }
}

impl ColumnValue for f32 {
    #[inline]
    fn value_eq(&self, other: &Self) -> bool {
        (self - other).abs() <= 1e-6
    }
}

// Blanket impls for common container/wrapper column types, so cells like
// `Option<RiskAction>`, `Vec<Order>`, or `HashMap<K, Plan>` can use `set()`
// (change-detecting writes) as long as their element type is `ColumnValue`.

impl<T: ColumnValue> ColumnValue for Option<T> {
    #[inline]
    fn value_eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Some(a), Some(b)) => a.value_eq(b),
            (None, None) => true,
            _ => false,
        }
    }
}

impl<T: ColumnValue> ColumnValue for Vec<T> {
    #[inline]
    fn value_eq(&self, other: &Self) -> bool {
        self.len() == other.len() && self.iter().zip(other).all(|(a, b)| a.value_eq(b))
    }
}

impl<K, V> ColumnValue for std::collections::HashMap<K, V>
where
    K: core::hash::Hash + Eq,
    V: ColumnValue,
{
    #[inline]
    fn value_eq(&self, other: &Self) -> bool {
        self.len() == other.len()
            && self
                .iter()
                .all(|(k, v)| other.get(k).is_some_and(|o| v.value_eq(o)))
    }
}

/// Columnar storage for a single data field across all rows.
///
/// Tracks per-row changes and propagates dirty bits into a shared
/// dirty-flags slice when values are mutated.
pub struct Column<T> {
    data: Vec<T>,
    changed: Vec<u8>,
    dirty_bit: u128,
}

impl<T> Column<T> {
    pub fn new(dirty_bit: u128) -> Self {
        Self {
            data: Vec::new(),
            changed: Vec::new(),
            dirty_bit,
        }
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.data.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    #[inline]
    pub fn get(&self, idx: usize) -> &T {
        &self.data[idx]
    }

    /// # Safety
    /// `idx` must be less than `self.len()`.
    #[inline]
    pub unsafe fn get_unchecked(&self, idx: usize) -> &T {
        unsafe { self.data.get_unchecked(idx) }
    }

    #[inline]
    pub fn get_mut(&mut self, idx: usize) -> &mut T {
        &mut self.data[idx]
    }

    /// # Safety
    /// `idx` must be less than `self.len()`.
    #[inline]
    pub unsafe fn get_mut_unchecked(&mut self, idx: usize) -> &mut T {
        unsafe { self.data.get_unchecked_mut(idx) }
    }

    /// Mark a row as changed without checking the value.
    #[inline]
    pub fn touch(&mut self, idx: usize, dirty: &mut [u128]) {
        self.changed[idx] = 1;
        dirty[idx] |= self.dirty_bit;
    }

    /// Mark a row as changed without bounds checks.
    ///
    /// # Safety
    /// `idx` must be less than `self.len()` and `dirty.len()`.
    #[inline]
    pub unsafe fn touch_unchecked(&mut self, idx: usize, dirty: &mut [u128]) {
        unsafe {
            *self.changed.get_unchecked_mut(idx) = 1;
            *dirty.get_unchecked_mut(idx) |= self.dirty_bit;
        }
    }

    #[inline]
    pub fn changed(&self, idx: usize) -> bool {
        self.changed[idx] != 0
    }

    pub fn changed_rows(&self) -> ChangedRowsIter<'_> {
        ChangedRowsIter {
            changed: &self.changed,
            pos: 0,
        }
    }

    pub fn clear_changed(&mut self) {
        self.changed.fill(0);
    }

    #[inline]
    pub fn dirty_bit(&self) -> u128 {
        self.dirty_bit
    }

    pub fn as_slice(&self) -> &[T] {
        &self.data
    }

    pub fn as_mut_slice(&mut self) -> &mut [T] {
        &mut self.data
    }
}

impl<T: Default> Column<T> {
    pub fn resize(&mut self, n: usize) {
        self.data.resize_with(n, T::default);
        self.changed.resize(n, 0);
    }
}

impl<T: Clone> Column<T> {
    pub fn resize_with_value(&mut self, n: usize, val: T) {
        self.data.resize(n, val);
        self.changed.resize(n, 0);
    }
}

impl<T: ColumnValue> Column<T> {
    /// Set a value, marking dirty only if it actually changed.
    #[inline]
    pub fn set(&mut self, idx: usize, val: T, dirty: &mut [u128]) {
        if !self.data[idx].value_eq(&val) {
            self.data[idx] = val;
            self.changed[idx] = 1;
            dirty[idx] |= self.dirty_bit;
        }
    }

    /// Set a value without bounds checks.
    ///
    /// # Safety
    /// `idx` must be less than `self.len()` and `dirty.len()`.
    #[inline]
    pub unsafe fn set_unchecked(&mut self, idx: usize, val: T, dirty: &mut [u128]) {
        unsafe {
            if !self.data.get_unchecked(idx).value_eq(&val) {
                *self.data.get_unchecked_mut(idx) = val;
                *self.changed.get_unchecked_mut(idx) = 1;
                *dirty.get_unchecked_mut(idx) |= self.dirty_bit;
            }
        }
    }
}

/// Iterator over row indices where `changed[idx] != 0`.
pub struct ChangedRowsIter<'a> {
    changed: &'a [u8],
    pos: usize,
}

impl Iterator for ChangedRowsIter<'_> {
    type Item = usize;

    #[inline]
    fn next(&mut self) -> Option<usize> {
        while self.pos < self.changed.len() {
            let idx = self.pos;
            self.pos += 1;
            if self.changed[idx] != 0 {
                return Some(idx);
            }
        }
        None
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (0, Some(self.changed.len() - self.pos))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DirtyFlags;

    #[test]
    fn set_tracks_changes() {
        let bit = DirtyFlags::bit(0).raw();
        let mut col: Column<i32> = Column::new(bit);
        col.resize(3);
        let mut dirty = vec![0u128; 3];

        col.set(0, 42, &mut dirty);
        assert!(col.changed(0));
        assert_eq!(dirty[0] & bit, bit);
        assert!(!col.changed(1));
        assert_eq!(dirty[1], 0);
    }

    #[test]
    fn set_no_change_when_equal() {
        let bit = DirtyFlags::bit(0).raw();
        let mut col: Column<i32> = Column::new(bit);
        col.resize(2);
        let mut dirty = vec![0u128; 2];

        col.set(0, 0, &mut dirty);
        assert!(!col.changed(0));
        assert_eq!(dirty[0], 0);
    }

    #[test]
    fn float_epsilon() {
        let bit = DirtyFlags::bit(1).raw();
        let mut col: Column<f64> = Column::new(bit);
        col.resize(2);
        let mut dirty = vec![0u128; 2];

        col.set(0, 1e-10, &mut dirty);
        assert!(!col.changed(0), "within epsilon of default 0.0");

        col.set(1, 1.0, &mut dirty);
        assert!(col.changed(1));
    }

    #[test]
    fn touch_always_marks() {
        let bit = DirtyFlags::bit(2).raw();
        let mut col: Column<i32> = Column::new(bit);
        col.resize(2);
        let mut dirty = vec![0u128; 2];

        col.touch(0, &mut dirty);
        assert!(col.changed(0));
        assert_eq!(dirty[0] & bit, bit);
    }

    #[test]
    fn changed_rows_iter() {
        let bit = DirtyFlags::bit(0).raw();
        let mut col: Column<i32> = Column::new(bit);
        col.resize(5);
        let mut dirty = vec![0u128; 5];

        col.set(1, 10, &mut dirty);
        col.set(3, 30, &mut dirty);

        let rows: Vec<usize> = col.changed_rows().collect();
        assert_eq!(rows, vec![1, 3]);
    }

    #[test]
    fn clear_changed_resets() {
        let bit = DirtyFlags::bit(0).raw();
        let mut col: Column<i32> = Column::new(bit);
        col.resize(3);
        let mut dirty = vec![0u128; 3];

        col.set(0, 1, &mut dirty);
        col.set(2, 3, &mut dirty);
        col.clear_changed();

        assert!(!col.changed(0));
        assert!(!col.changed(2));
        assert!(col.changed_rows().next().is_none());
    }
}
