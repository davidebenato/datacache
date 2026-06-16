/// Define a concrete column-oriented cache with compile-time dirty-flag routing.
///
/// Generates:
/// - The cache struct with a `dirty` vector, `num_rows` field, all columns and metadata
/// - [`Cache`](crate::Cache) trait implementation
/// - [`GetColumn`](crate::GetColumn) implementation for each column
/// - `resize()`, `clear_all_changed()` methods
/// - Constants for dirty flags and event flags
///
/// # Example
///
/// ```rust
/// use datacache::{define_cache, Column, ColumnValue};
///
/// #[derive(Clone, Default, PartialEq)]
/// pub struct BookSnapshot {
///     pub price: f64,
///     pub size: u32,
/// }
///
/// impl ColumnValue for BookSnapshot {
///     fn value_eq(&self, other: &Self) -> bool { self == other }
/// }
///
/// define_cache! {
///     pub struct MyCache {
///         dirty_flags {
///             BOOK = 0;
///             TRADE = 1;
///         }
///         event_flags {
///             L2_UPDATE = 10;
///             FLUSH = 13;
///         }
///         columns {
///             book: BookSnapshot => BOOK;
///             trade_price: f64 => TRADE;
///         }
///         metadata {
///             instruments: Vec<String>;
///         }
///     }
/// }
/// ```
#[macro_export]
macro_rules! define_cache {
    (
        $vis:vis struct $name:ident {
            dirty_flags {
                $( $flag_name:ident = $flag_bit:expr; )*
            }
            $(
                event_flags {
                    $( $evt_name:ident = $evt_bit:expr; )*
                }
            )?
            columns {
                $( $col_name:ident : $col_type:ty => $col_flag:ident; )*
            }
            $(
                metadata {
                    $( $meta_name:ident : $meta_type:ty; )*
                }
            )?
        }
    ) => {
        $vis struct $name {
            dirty: Vec<u128>,
            num_rows: usize,
            $( pub $col_name: $crate::Column<$col_type>, )*
            $( $( pub $meta_name: $meta_type, )* )?
        }

        #[allow(dead_code)]
        impl $name {
            $( pub const $flag_name: u128 = $crate::DirtyFlags::bit($flag_bit).raw(); )*
            $( $( pub const $evt_name: u128 = $crate::DirtyFlags::bit($evt_bit).raw(); )* )?

            pub fn new() -> Self {
                Self {
                    dirty: Vec::new(),
                    num_rows: 0,
                    $( $col_name: $crate::Column::new(Self::$col_flag), )*
                    $( $( $meta_name: Default::default(), )* )?
                }
            }

            pub fn clear_all_changed(&mut self) {
                self.dirty.fill(0);
                $( self.$col_name.clear_changed(); )*
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }

        impl $crate::Cache for $name {
            fn num_rows(&self) -> usize {
                self.num_rows
            }

            fn dirty(&self) -> &[u128] {
                &self.dirty
            }

            fn dirty_mut(&mut self) -> &mut [u128] {
                &mut self.dirty
            }

            fn resize(&mut self, n: usize) {
                self.num_rows = n;
                self.dirty.resize(n, 0u128);
                $( self.$col_name.resize(n); )*
                $( $( self.$meta_name.resize(n, Default::default()); )* )?
            }

            unsafe fn dirty_ptr(this: *mut Self) -> *mut u128 {
                (*core::ptr::addr_of_mut!((*this).dirty)).as_mut_ptr()
            }

            unsafe fn dirty_len(this: *const Self) -> usize {
                (*core::ptr::addr_of!((*this).dirty)).len()
            }

            unsafe fn num_rows_ptr(this: *const Self) -> usize {
                *core::ptr::addr_of!((*this).num_rows)
            }
        }

        $(
            impl $crate::GetColumn<{ $name::$col_flag }> for $name {
                type Value = $col_type;

                #[inline]
                fn column(&self) -> &$crate::Column<$col_type> {
                    &self.$col_name
                }

                #[inline]
                fn column_mut(&mut self) -> &mut $crate::Column<$col_type> {
                    &mut self.$col_name
                }

                #[inline]
                fn column_and_dirty(&mut self) -> (&mut $crate::Column<$col_type>, &mut [u128]) {
                    (&mut self.$col_name, &mut self.dirty)
                }

                #[inline]
                unsafe fn column_ptr(this: *const Self) -> *const $crate::Column<$col_type> {
                    core::ptr::addr_of!((*this).$col_name)
                }

                #[inline]
                unsafe fn column_mut_ptr(this: *mut Self) -> *mut $crate::Column<$col_type> {
                    core::ptr::addr_of_mut!((*this).$col_name)
                }
            }
        )*
    };
}
