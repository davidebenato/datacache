use datacache::{
    define_cache, impl_column_value_eq, shared_flags, Cache, CacheView, ComputeNode, GetColumn,
    Pipeline,
};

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

// ---------------------------------------------------------------------------
// Generic nodes -- work on ANY cache with the required columns
// ---------------------------------------------------------------------------

// BOOK -> SIGNAL: reads book price, writes signal = price * 2
struct SignalNode;

impl<C> ComputeNode<C> for SignalNode
where
    C: Cache
        + GetColumn<{ shared_flags::BOOK }, Value = BookSnap>
        + GetColumn<{ shared_flags::SIGNAL }, Value = f64>,
{
    fn name(&self) -> &str {
        "Signal"
    }
    fn reads(&self) -> u128 {
        shared_flags::BOOK
    }
    fn writes(&self) -> u128 {
        shared_flags::SIGNAL
    }
    fn compute(&mut self, cache: &mut C, _ctx: &mut ()) {
        let view =
            CacheView::<C, { shared_flags::BOOK }, { shared_flags::SIGNAL }>::new(cache);
        for i in 0..view.num_rows() {
            let price = view.col::<{ shared_flags::BOOK }>().get(i).price;
            view.set::<{ shared_flags::SIGNAL }>(i, price * 2.0);
        }
    }
}

// SIGNAL -> RISK: reads signal, writes risk = signal + 1
struct RiskNode;

impl<C> ComputeNode<C> for RiskNode
where
    C: Cache
        + GetColumn<{ shared_flags::SIGNAL }, Value = f64>
        + GetColumn<{ shared_flags::RISK }, Value = f64>,
{
    fn name(&self) -> &str {
        "Risk"
    }
    fn reads(&self) -> u128 {
        shared_flags::SIGNAL
    }
    fn writes(&self) -> u128 {
        shared_flags::RISK
    }
    fn compute(&mut self, cache: &mut C, _ctx: &mut ()) {
        let view =
            CacheView::<C, { shared_flags::SIGNAL }, { shared_flags::RISK }>::new(cache);
        for i in 0..view.num_rows() {
            let sig = *view.col::<{ shared_flags::SIGNAL }>().get(i);
            view.set::<{ shared_flags::RISK }>(i, sig + 1.0);
        }
    }
}

// BOOK -> RISK (independent path for toposort ordering test)
struct DirectRiskNode;

impl<C> ComputeNode<C> for DirectRiskNode
where
    C: Cache
        + GetColumn<{ shared_flags::BOOK }, Value = BookSnap>
        + GetColumn<{ shared_flags::RISK }, Value = f64>,
{
    fn name(&self) -> &str {
        "DirectRisk"
    }
    fn reads(&self) -> u128 {
        shared_flags::BOOK
    }
    fn writes(&self) -> u128 {
        shared_flags::RISK
    }
    fn compute(&mut self, cache: &mut C, _ctx: &mut ()) {
        let view =
            CacheView::<C, { shared_flags::BOOK }, { shared_flags::RISK }>::new(cache);
        for i in 0..view.num_rows() {
            let price = view.col::<{ shared_flags::BOOK }>().get(i).price;
            view.set::<{ shared_flags::RISK }>(i, price * 3.0);
        }
    }
}

// BOOK -> SIGNAL, changed-rows only (realistic HFT pattern)
struct SparseSignalNode;

impl<C> ComputeNode<C> for SparseSignalNode
where
    C: Cache
        + GetColumn<{ shared_flags::BOOK }, Value = BookSnap>
        + GetColumn<{ shared_flags::SIGNAL }, Value = f64>,
{
    fn name(&self) -> &str {
        "SparseSignal"
    }
    fn reads(&self) -> u128 {
        shared_flags::BOOK
    }
    fn writes(&self) -> u128 {
        shared_flags::SIGNAL
    }
    fn compute(&mut self, cache: &mut C, _ctx: &mut ()) {
        let view =
            CacheView::<C, { shared_flags::BOOK }, { shared_flags::SIGNAL }>::new(cache);
        for i in view.col::<{ shared_flags::BOOK }>().changed_rows() {
            let price = view.col::<{ shared_flags::BOOK }>().get(i).price;
            view.set::<{ shared_flags::SIGNAL }>(i, price * 2.0);
        }
    }
}

// BOOK -> SIGNAL, unchecked access (production hot-path pattern)
struct UncheckedSignalNode;

impl<C> ComputeNode<C> for UncheckedSignalNode
where
    C: Cache
        + GetColumn<{ shared_flags::BOOK }, Value = BookSnap>
        + GetColumn<{ shared_flags::SIGNAL }, Value = f64>,
{
    fn name(&self) -> &str {
        "UncheckedSignal"
    }
    fn reads(&self) -> u128 {
        shared_flags::BOOK
    }
    fn writes(&self) -> u128 {
        shared_flags::SIGNAL
    }
    fn compute(&mut self, cache: &mut C, _ctx: &mut ()) {
        let view =
            CacheView::<C, { shared_flags::BOOK }, { shared_flags::SIGNAL }>::new(cache);
        for i in view.col::<{ shared_flags::BOOK }>().changed_rows() {
            let price = unsafe { view.col::<{ shared_flags::BOOK }>().get_unchecked(i) }.price;
            unsafe { view.set_unchecked::<{ shared_flags::SIGNAL }>(i, price * 2.0) };
        }
    }
}

// ---------------------------------------------------------------------------
// Tests using TestCache (existing behavior, now with generic nodes)
// ---------------------------------------------------------------------------

#[test]
fn pipeline_toposort_and_run() {
    let mut pipeline = Pipeline::new();

    // Add in reverse dependency order to verify toposort works
    pipeline.add_node(Box::new(RiskNode));
    pipeline.add_node(Box::new(SignalNode));

    let mut cache = TestCache::new();
    cache.resize(2);

    cache.book.get_mut(0).price = 100.0;
    cache.book.get_mut(0).size = 10;
    cache.book.touch(0, &mut cache.dirty);
    cache.book.get_mut(1).price = 200.0;
    cache.book.get_mut(1).size = 20;
    cache.book.touch(1, &mut cache.dirty);

    pipeline.run_unit(&mut cache);

    // Signal = price * 2
    assert!((*cache.signal.get(0) - 200.0).abs() < 1e-9);
    assert!((*cache.signal.get(1) - 400.0).abs() < 1e-9);

    // Risk = signal + 1
    assert!((*cache.risk.get(0) - 201.0).abs() < 1e-9);
    assert!((*cache.risk.get(1) - 401.0).abs() < 1e-9);

    // Verify execution order: Signal(1) before Risk(0)
    let order = pipeline.exec_order();
    let signal_pos = order.iter().position(|&x| x == 1).unwrap();
    let risk_pos = order.iter().position(|&x| x == 0).unwrap();
    assert!(signal_pos < risk_pos, "Signal must run before Risk");
}

#[test]
fn pipeline_format_dag() {
    let mut pipeline: Pipeline<TestCache> = Pipeline::new();

    // Add in reverse dependency order to verify the printed order is topo-sorted.
    pipeline.add_node(Box::new(RiskNode));
    pipeline.add_node(Box::new(SignalNode));

    assert_eq!(
        pipeline.format_dag().unwrap(),
        "Pipeline DAG:\n  execution_order: Signal -> Risk\n  edges:\n    Signal -> Risk\n"
    );
}

#[test]
fn pipeline_cycle_detection() {
    // Create a cycle: A reads what B writes, B reads what A writes
    struct NodeA;
    impl ComputeNode<TestCache> for NodeA {
        fn name(&self) -> &str { "A" }
        fn reads(&self) -> u128 { TestCache::SIGNAL }
        fn writes(&self) -> u128 { TestCache::BOOK }
        fn compute(&mut self, _cache: &mut TestCache, _ctx: &mut ()) {}
    }

    struct NodeB;
    impl ComputeNode<TestCache> for NodeB {
        fn name(&self) -> &str { "B" }
        fn reads(&self) -> u128 { TestCache::BOOK }
        fn writes(&self) -> u128 { TestCache::SIGNAL }
        fn compute(&mut self, _cache: &mut TestCache, _ctx: &mut ()) {}
    }

    let mut pipeline = Pipeline::new();
    pipeline.add_node(Box::new(NodeA));
    pipeline.add_node(Box::new(NodeB));

    let result = pipeline.build();
    assert!(result.is_err());
}

#[test]
fn pipeline_empty() {
    let mut pipeline: Pipeline<TestCache> = Pipeline::new();
    let mut cache = TestCache::new();
    cache.resize(1);
    pipeline.run_unit(&mut cache);
    assert_eq!(pipeline.exec_order().len(), 0);
}

#[test]
fn pipeline_independent_nodes() {
    // Two nodes that don't depend on each other
    let mut pipeline: Pipeline<TestCache> = Pipeline::new();
    pipeline.add_node(Box::new(SignalNode));
    pipeline.add_node(Box::new(DirectRiskNode));

    pipeline.build().unwrap();
    assert_eq!(pipeline.exec_order().len(), 2);
}

#[test]
fn pipeline_changed_rows_only() {
    let mut cache = TestCache::new();
    cache.resize(4);

    // Seed all rows with initial prices
    for i in 0..4 {
        cache.book.get_mut(i).price = (i as f64 + 1.0) * 10.0;
    }

    // Only mark rows 1 and 3 as changed
    cache.book.touch(1, &mut cache.dirty);
    cache.book.touch(3, &mut cache.dirty);

    let mut pipeline = Pipeline::new();
    pipeline.add_node(Box::new(SparseSignalNode));
    pipeline.run_unit(&mut cache);

    // Rows 1 and 3 were processed: signal = price * 2
    assert!((*cache.signal.get(1) - 40.0).abs() < 1e-9);
    assert!((*cache.signal.get(3) - 80.0).abs() < 1e-9);

    // Rows 0 and 2 were NOT touched -- signal stays at default 0.0
    assert!((*cache.signal.get(0)).abs() < 1e-9);
    assert!((*cache.signal.get(2)).abs() < 1e-9);
}

#[test]
fn pipeline_unchecked_access() {
    let mut cache = TestCache::new();
    cache.resize(4);

    for i in 0..4 {
        cache.book.get_mut(i).price = (i as f64 + 1.0) * 10.0;
    }
    cache.book.touch(0, &mut cache.dirty);
    cache.book.touch(2, &mut cache.dirty);

    let mut pipeline = Pipeline::new();
    pipeline.add_node(Box::new(UncheckedSignalNode));
    pipeline.run_unit(&mut cache);

    assert!((*cache.signal.get(0) - 20.0).abs() < 1e-9);
    assert!((*cache.signal.get(2) - 60.0).abs() < 1e-9);
    assert!((*cache.signal.get(1)).abs() < 1e-9);
    assert!((*cache.signal.get(3)).abs() < 1e-9);
}

// ---------------------------------------------------------------------------
// Event flags tests (concrete cache, mirrors C++ TradingCache pattern)
// ---------------------------------------------------------------------------

define_cache! {
    pub struct EventCache {
        dirty_flags {
            BOOK = 0;
            SIGNAL = 1;
        }
        event_flags {
            L2_UPDATE = 10;
            SPREAD_CHANGE = 11;
            BBO_SIZE_CHANGE = 12;
            FLUSH = 13;
        }
        columns {
            book: BookSnap => BOOK;
            signal: f64 => SIGNAL;
        }
    }
}

// In C++, the feed handler does:
//   cache.mark_book(idx, snap, Dirty::SPREAD_CHANGE | Dirty::L2_UPDATE);
// and nodes check:
//   if (view.is_dirty(i, Dirty::SPREAD_CHANGE)) { ... }

// Node that only computes signal on spread changes (like SignalPublisherNode in C++)
struct SpreadSignalNode;

impl ComputeNode<EventCache> for SpreadSignalNode {
    fn name(&self) -> &str {
        "SpreadSignal"
    }
    fn reads(&self) -> u128 {
        EventCache::BOOK
    }
    fn writes(&self) -> u128 {
        EventCache::SIGNAL
    }
    fn compute(&mut self, cache: &mut EventCache, _ctx: &mut ()) {
        let view =
            CacheView::<EventCache, { EventCache::BOOK }, { EventCache::SIGNAL }>::new(cache);
        for i in view.col::<{ EventCache::BOOK }>().changed_rows() {
            if view.is_dirty(i, EventCache::SPREAD_CHANGE) {
                let price = view.col::<{ EventCache::BOOK }>().get(i).price;
                view.set::<{ EventCache::SIGNAL }>(i, price * 10.0);
            }
        }
    }
}

#[test]
fn pipeline_event_flags() {
    let mut cache = EventCache::new();
    cache.resize(3);

    // Simulate feed handler: book update on row 0 with spread change
    cache.book.get_mut(0).price = 100.0;
    cache.book.get_mut(0).size = 50;
    cache.book.touch(0, &mut cache.dirty);
    cache.mark_dirty(0, EventCache::SPREAD_CHANGE | EventCache::L2_UPDATE);

    // Book update on row 1 with only L2 update (no spread change)
    cache.book.get_mut(1).price = 200.0;
    cache.book.get_mut(1).size = 30;
    cache.book.touch(1, &mut cache.dirty);
    cache.mark_dirty(1, EventCache::L2_UPDATE);

    // Row 2 untouched

    let mut pipeline = Pipeline::new();
    pipeline.add_node(Box::new(SpreadSignalNode));
    pipeline.run_unit(&mut cache);

    // Row 0 had SPREAD_CHANGE -> signal computed
    assert!((*cache.signal.get(0) - 1000.0).abs() < 1e-9);
    // Row 1 had only L2_UPDATE -> signal NOT computed
    assert!((*cache.signal.get(1)).abs() < 1e-9);
    // Row 2 untouched
    assert!((*cache.signal.get(2)).abs() < 1e-9);
}

#[test]
fn pipeline_event_flags_via_view() {
    let mut cache = EventCache::new();
    cache.resize(2);

    // mark_event through a view (e.g. a node marking FLUSH for downstream)
    {
        let view =
            CacheView::<EventCache, { EventCache::BOOK }, { EventCache::SIGNAL }>::new(
                &mut cache,
            );
        view.mark_event(0, EventCache::FLUSH);
        view.mark_event(1, EventCache::FLUSH);
    }

    assert!(cache.is_dirty(0, EventCache::FLUSH));
    assert!(cache.is_dirty(1, EventCache::FLUSH));
    assert!(!cache.is_dirty(0, EventCache::SPREAD_CHANGE));
}

// ---------------------------------------------------------------------------
// Multi-cache proof: same generic nodes, different cache type
// ---------------------------------------------------------------------------

define_cache! {
    pub struct SimCache {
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
        metadata {
            instruments: Vec<String>;
            sim_timestamps: Vec<u64>;
        }
    }
}

#[test]
fn generic_nodes_on_different_cache() {
    let mut cache = SimCache::new();
    cache.resize(2);

    cache.instruments[0] = "ARAMCO".to_string();
    cache.instruments[1] = "ALINMA".to_string();
    cache.sim_timestamps[0] = 1000;
    cache.sim_timestamps[1] = 2000;

    cache.book.get_mut(0).price = 50.0;
    cache.book.get_mut(0).size = 5;
    cache.book.touch(0, &mut cache.dirty);
    cache.book.get_mut(1).price = 75.0;
    cache.book.get_mut(1).size = 8;
    cache.book.touch(1, &mut cache.dirty);

    // Same generic SignalNode + RiskNode used for TestCache above
    let mut pipeline: Pipeline<SimCache> = Pipeline::new();
    pipeline.add_node(Box::new(RiskNode));
    pipeline.add_node(Box::new(SignalNode));
    pipeline.run_unit(&mut cache);

    // Signal = price * 2
    assert!((*cache.signal.get(0) - 100.0).abs() < 1e-9);
    assert!((*cache.signal.get(1) - 150.0).abs() < 1e-9);
    // Risk = signal + 1
    assert!((*cache.risk.get(0) - 101.0).abs() < 1e-9);
    assert!((*cache.risk.get(1) - 151.0).abs() < 1e-9);

    // Metadata untouched by nodes
    assert_eq!(cache.instruments[0], "ARAMCO");
    assert_eq!(cache.sim_timestamps[1], 2000);
}

#[test]
fn pipeline_shutdown() {
    let mut pipeline: Pipeline<TestCache> = Pipeline::new();
    pipeline.add_node(Box::new(SignalNode));
    assert_eq!(pipeline.len(), 1);

    pipeline.shutdown();
    assert_eq!(pipeline.len(), 0);
    assert!(pipeline.is_empty());
}
