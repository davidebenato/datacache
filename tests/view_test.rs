use datacache::{define_cache, impl_column_value_eq, Cache, CacheView};

#[derive(Clone, Default, PartialEq)]
pub struct BookSnap {
    pub price: f64,
    pub size: u32,
}

impl_column_value_eq!(BookSnap);

define_cache! {
    pub struct TestCache {
        dirty_flags {
            BOOK = 0;
            SIGNAL = 1;
            RISK = 2;
        }
        columns {
            book: BookSnap => BOOK;
            signal: f64 => SIGNAL;
            risk: f64 => RISK;
        }
    }
}

#[test]
fn view_read_declared_column() {
    let mut cache = TestCache::new();
    cache.resize(2);
    cache.book.get_mut(0).price = 50.0;
    cache.book.touch(0, &mut cache.dirty);

    let view = CacheView::<TestCache, { TestCache::BOOK }, 0>::new(&mut cache);
    assert!((view.col::<{ TestCache::BOOK }>().get(0).price - 50.0).abs() < 1e-9);
}

#[test]
fn view_set_declared_column() {
    let mut cache = TestCache::new();
    cache.resize(2);

    let view =
        CacheView::<TestCache, { TestCache::BOOK }, { TestCache::SIGNAL }>::new(&mut cache);
    view.set::<{ TestCache::SIGNAL }>(0, 42.0);

    assert!((*view.col::<{ TestCache::SIGNAL }>().get(0) - 42.0).abs() < 1e-9);
}

#[test]
fn view_can_read_own_writes() {
    let mut cache = TestCache::new();
    cache.resize(1);

    let view =
        CacheView::<TestCache, { TestCache::BOOK }, { TestCache::SIGNAL }>::new(&mut cache);
    view.set::<{ TestCache::SIGNAL }>(0, 99.0);

    let val = view.col::<{ TestCache::SIGNAL }>().get(0);
    assert!((*val - 99.0).abs() < 1e-9);
}

#[test]
fn view_num_rows_and_is_dirty() {
    let mut cache = TestCache::new();
    cache.resize(3);

    cache.book.touch(1, &mut cache.dirty);

    let view = CacheView::<TestCache, { TestCache::BOOK }, 0>::new(&mut cache);
    assert_eq!(view.num_rows(), 3);
    assert!(view.is_dirty(1, TestCache::BOOK));
    assert!(!view.is_dirty(0, TestCache::BOOK));
}

#[test]
fn view_dirty_propagation_through_set() {
    let mut cache = TestCache::new();
    cache.resize(2);

    {
        let view =
            CacheView::<TestCache, 0, { TestCache::SIGNAL }>::new(&mut cache);
        view.set::<{ TestCache::SIGNAL }>(0, 7.0);
    }

    assert!(cache.is_dirty(0, TestCache::SIGNAL));
    assert!(!cache.is_dirty(1, TestCache::SIGNAL));
}

#[test]
fn view_set_multiple_columns() {
    let mut cache = TestCache::new();
    cache.resize(2);

    cache.book.get_mut(0).price = 100.0;
    cache.book.touch(0, &mut cache.dirty);

    let view = CacheView::<
        TestCache,
        { TestCache::BOOK },
        { TestCache::SIGNAL | TestCache::RISK },
    >::new(&mut cache);

    let price = view.col::<{ TestCache::BOOK }>().get(0).price;
    view.set::<{ TestCache::SIGNAL }>(0, price * 2.0);
    view.set::<{ TestCache::RISK }>(0, price * 3.0);

    assert!((*view.col::<{ TestCache::SIGNAL }>().get(0) - 200.0).abs() < 1e-9);
    assert!((*view.col::<{ TestCache::RISK }>().get(0) - 300.0).abs() < 1e-9);
}

#[test]
fn view_modify_struct_field() {
    let mut cache = TestCache::new();
    cache.resize(2);

    cache.book.get_mut(0).price = 50.0;
    cache.book.get_mut(0).size = 10;

    let view = CacheView::<
        TestCache,
        { TestCache::BOOK },
        { TestCache::BOOK },
    >::new(&mut cache);

    view.modify::<{ TestCache::BOOK }>(0, |snap| {
        snap.price = 99.0;
    });

    let snap = view.col::<{ TestCache::BOOK }>().get(0);
    assert!((snap.price - 99.0).abs() < 1e-9);
    assert_eq!(snap.size, 10, "modify should only change what the closure touches");
    assert!(view.is_dirty(0, TestCache::BOOK));
    assert!(!view.is_dirty(1, TestCache::BOOK));
}

// Compile-time access control: the const { assert!() } blocks inside
// CacheView::col() and CacheView::set() catch undeclared access at
// *build* time (during monomorphization / codegen). This means:
//
// - `cargo build` and `rustc` catch violations as E0080 errors.
// - `cargo check` does NOT catch them (no codegen happens).
//
// To manually verify, try building this (it will fail):
//
//   fn bad_read(cache: &mut TestCache) {
//       let view = CacheView::<TestCache, { TestCache::BOOK }, 0>::new(cache);
//       view.col::<{ TestCache::SIGNAL }>(); // E0080: not in reads or writes
//   }
//
//   fn bad_write(cache: &mut TestCache) {
//       let view = CacheView::<TestCache, { TestCache::BOOK }, { TestCache::BOOK }>::new(cache);
//       view.set::<{ TestCache::SIGNAL }>(0, 1.0); // E0080: not in writes
//   }
