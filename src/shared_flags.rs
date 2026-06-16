use crate::DirtyFlags;

pub const BOOK: u128 = DirtyFlags::bit(0).raw();
pub const SIGNAL: u128 = DirtyFlags::bit(1).raw();
pub const RISK: u128 = DirtyFlags::bit(2).raw();
