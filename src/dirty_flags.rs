/// 128-bit bitset for tracking which columns/events are dirty.
///
/// Used both at runtime (per-row dirty tracking) and as const generic
/// parameters for compile-time access control in `CacheView`.
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct DirtyFlags(pub u128);

impl DirtyFlags {
    pub const NONE: Self = Self(0);

    #[inline]
    pub const fn bit(n: u32) -> Self {
        Self(1u128 << n)
    }

    #[inline]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    #[inline]
    pub const fn intersect(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }

    #[inline]
    pub const fn any(self) -> bool {
        self.0 != 0
    }

    #[inline]
    pub const fn none(self) -> bool {
        self.0 == 0
    }

    #[inline]
    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }

    #[inline]
    pub const fn raw(self) -> u128 {
        self.0
    }
}

impl core::ops::BitOr for DirtyFlags {
    type Output = Self;
    #[inline]
    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

impl core::ops::BitOrAssign for DirtyFlags {
    #[inline]
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

impl core::ops::BitAnd for DirtyFlags {
    type Output = Self;
    #[inline]
    fn bitand(self, rhs: Self) -> Self {
        Self(self.0 & rhs.0)
    }
}

impl core::ops::BitAndAssign for DirtyFlags {
    #[inline]
    fn bitand_assign(&mut self, rhs: Self) {
        self.0 &= rhs.0;
    }
}

impl core::ops::Not for DirtyFlags {
    type Output = Self;
    #[inline]
    fn not(self) -> Self {
        Self(!self.0)
    }
}

impl core::fmt::Debug for DirtyFlags {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "DirtyFlags({:#034x})", self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bit_positions() {
        let a = DirtyFlags::bit(0);
        let b = DirtyFlags::bit(1);
        let c = DirtyFlags::bit(127);
        assert_eq!(a.0, 1);
        assert_eq!(b.0, 2);
        assert_eq!(c.0, 1u128 << 127);
    }

    #[test]
    fn union_and_intersect() {
        let a = DirtyFlags::bit(0);
        let b = DirtyFlags::bit(1);
        let ab = a.union(b);
        assert!(ab.contains(a));
        assert!(ab.contains(b));
        assert_eq!(a.intersect(b), DirtyFlags::NONE);
        assert_eq!(ab.intersect(a), a);
    }

    #[test]
    fn any_none() {
        assert!(!DirtyFlags::NONE.any());
        assert!(DirtyFlags::NONE.none());
        assert!(DirtyFlags::bit(5).any());
        assert!(!DirtyFlags::bit(5).none());
    }

    #[test]
    fn operator_traits() {
        let a = DirtyFlags::bit(2);
        let b = DirtyFlags::bit(3);
        assert_eq!(a | b, a.union(b));
        assert_eq!(a & b, DirtyFlags::NONE);

        let mut c = a;
        c |= b;
        assert_eq!(c, a | b);
    }

    #[test]
    fn const_context() {
        const A: DirtyFlags = DirtyFlags::bit(0);
        const B: DirtyFlags = DirtyFlags::bit(1);
        const AB: DirtyFlags = A.union(B);
        assert!(AB.contains(A));
        assert!(AB.contains(B));
        assert!(AB.any());
    }
}
