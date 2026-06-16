use datacache::{define_cache, impl_column_value_eq, Cache, GetColumn};

#[derive(Clone, Default, PartialEq)]
pub struct Tick {
    pub price: f64,
    pub qty: u32,
}

impl_column_value_eq!(Tick);

define_cache! {
    pub struct SmallCache {
        dirty_flags {
            TICK = 0;
            SCORE = 1;
        }
        columns {
            tick: Tick => TICK;
            score: f64 => SCORE;
        }
        metadata {
            names: Vec<String>;
        }
    }
}

#[test]
fn resize_and_num_rows() {
    let mut cache = SmallCache::new();
    assert_eq!(cache.num_rows(), 0);

    cache.resize(5);
    assert_eq!(cache.num_rows(), 5);
    assert_eq!(cache.dirty().len(), 5);
    assert_eq!(cache.tick.len(), 5);
    assert_eq!(cache.score.len(), 5);
}

#[test]
fn dirty_tracking() {
    let mut cache = SmallCache::new();
    cache.resize(3);

    assert!(!cache.is_dirty(0, SmallCache::TICK));

    cache.tick.set(
        0,
        Tick {
            price: 10.0,
            qty: 1,
        },
        cache.dirty.as_mut_slice(),
    );
    assert!(cache.is_dirty(0, SmallCache::TICK));
    assert!(!cache.is_dirty(0, SmallCache::SCORE));
    assert!(!cache.is_dirty(1, SmallCache::TICK));
}

#[test]
fn clear_dirty() {
    let mut cache = SmallCache::new();
    cache.resize(2);

    cache.tick.touch(0, &mut cache.dirty);
    cache.score.touch(1, &mut cache.dirty);

    assert!(cache.is_dirty(0, SmallCache::TICK));
    assert!(cache.is_dirty(1, SmallCache::SCORE));

    cache.clear_dirty();
    assert!(!cache.is_dirty(0, SmallCache::TICK));
    assert!(!cache.is_dirty(1, SmallCache::SCORE));
}

#[test]
fn clear_dirty_single_row() {
    let mut cache = SmallCache::new();
    cache.resize(2);

    cache.tick.touch(0, &mut cache.dirty);
    cache.tick.touch(1, &mut cache.dirty);

    cache.clear_dirty_row(0);
    assert!(!cache.is_dirty(0, SmallCache::TICK));
    assert!(cache.is_dirty(1, SmallCache::TICK));
}

#[test]
fn mark_dirty_manual() {
    let mut cache = SmallCache::new();
    cache.resize(1);

    cache.mark_dirty(0, SmallCache::TICK | SmallCache::SCORE);
    assert!(cache.is_dirty(0, SmallCache::TICK));
    assert!(cache.is_dirty(0, SmallCache::SCORE));
}

#[test]
fn get_column_trait() {
    let mut cache = SmallCache::new();
    cache.resize(2);

    let col = <SmallCache as GetColumn<{ SmallCache::TICK }>>::column(&cache);
    assert_eq!(col.len(), 2);

    let col_mut = <SmallCache as GetColumn<{ SmallCache::SCORE }>>::column_mut(&mut cache);
    assert_eq!(col_mut.len(), 2);
}

#[test]
fn clear_all_changed() {
    let mut cache = SmallCache::new();
    cache.resize(2);

    cache.tick.touch(0, &mut cache.dirty);
    cache.score.touch(1, &mut cache.dirty);

    cache.clear_all_changed();
    assert!(!cache.is_dirty(0, SmallCache::TICK));
    assert!(!cache.is_dirty(1, SmallCache::SCORE));
    assert!(!cache.tick.changed(0));
    assert!(!cache.score.changed(1));
}

#[test]
fn metadata_fields() {
    let mut cache = SmallCache::new();
    cache.resize(2);

    cache.names = vec!["AAPL".to_string(), "GOOG".to_string()];
    assert_eq!(cache.names[0], "AAPL");
    assert_eq!(cache.names[1], "GOOG");
}

#[test]
fn metadata_resize() {
    let mut cache = SmallCache::new();
    assert!(cache.names.is_empty());

    cache.resize(3);
    assert_eq!(cache.names.len(), 3);
    assert_eq!(cache.names[0], "");
    assert_eq!(cache.names[2], "");

    cache.names[0] = "ARAMCO".to_string();
    cache.resize(5);
    assert_eq!(cache.names.len(), 5);
    assert_eq!(cache.names[0], "ARAMCO", "existing values preserved");
    assert_eq!(cache.names[3], "", "new slots get default");
}

#[test]
fn multiple_dirty_bits_per_row() {
    let mut cache = SmallCache::new();
    cache.resize(1);

    cache.tick.touch(0, &mut cache.dirty);
    cache.score.touch(0, &mut cache.dirty);

    let combined = SmallCache::TICK | SmallCache::SCORE;
    assert!(cache.is_dirty(0, combined));
    assert!(cache.is_dirty(0, SmallCache::TICK));
    assert!(cache.is_dirty(0, SmallCache::SCORE));
}
