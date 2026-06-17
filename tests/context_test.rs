//! Tests for the `Ctx` context generic, stable topo-sort ordering, and the
//! blanket `ColumnValue` impls added for container/wrapper column types.

use datacache::{
    define_cache, impl_column_value_eq, Cache, CacheView, ColumnValue, ComputeNode, GetColumn,
    Pipeline,
};
use std::collections::HashMap;

// ---------------------------------------------------------------------------
// Context threading: a node drains a buffer held OUTSIDE the cache (the
// order-executor pattern: MatchFillsNode pulling fills from OrderManager).
// ---------------------------------------------------------------------------

#[derive(Clone, Default, PartialEq)]
pub struct Cell {
    pub total: f64,
}
impl_column_value_eq!(Cell);

define_cache! {
    pub struct CtxCache {
        dirty_flags {
            OUT = 0;
        }
        columns {
            out: Cell => OUT;
        }
    }
}

/// Stand-in for an external service queried synchronously during `compute`.
struct FillSource {
    /// Per-row pending fills to drain.
    fills: Vec<Vec<f64>>,
    drain_calls: usize,
}

impl FillSource {
    fn drain(&mut self, row: usize) -> Vec<f64> {
        self.drain_calls += 1;
        std::mem::take(&mut self.fills[row])
    }
}

/// Sums fills drained from the `&mut Ctx` into the `OUT` column.
struct DrainNode;

impl<C> ComputeNode<C, FillSource> for DrainNode
where
    C: Cache + GetColumn<{ CtxCache::OUT }, Value = Cell>,
{
    fn name(&self) -> &str {
        "Drain"
    }
    fn reads(&self) -> u128 {
        0
    }
    fn writes(&self) -> u128 {
        CtxCache::OUT
    }
    fn compute(&mut self, cache: &mut C, ctx: &mut FillSource) {
        let view = CacheView::<C, 0, { CtxCache::OUT }>::new(cache);
        for i in 0..view.num_rows() {
            let sum: f64 = ctx.drain(i).iter().sum();
            view.set::<{ CtxCache::OUT }>(i, Cell { total: sum });
        }
    }
}

#[test]
fn ctx_is_threaded_and_mutable() {
    let mut cache = CtxCache::new();
    cache.resize(2);

    let mut ctx = FillSource {
        fills: vec![vec![1.0, 2.0, 3.0], vec![10.0, 20.0]],
        drain_calls: 0,
    };

    let mut pipeline: Pipeline<CtxCache, FillSource> = Pipeline::new();
    pipeline.add_node(Box::new(DrainNode));
    pipeline.run(&mut cache, &mut ctx);

    assert!((cache.out.get(0).total - 6.0).abs() < 1e-9);
    assert!((cache.out.get(1).total - 30.0).abs() < 1e-9);
    // ctx was mutated: both rows drained, and the buffers are now empty.
    assert_eq!(ctx.drain_calls, 2);
    assert!(ctx.fills[0].is_empty() && ctx.fills[1].is_empty());
}

// ---------------------------------------------------------------------------
// Stable / insertion-order topological sort.
// ---------------------------------------------------------------------------

define_cache! {
    pub struct OrderShapeCache {
        dirty_flags {
            INCOMING       = 0;
            WORKING        = 1;
            QUOTE          = 2;
            MATCH_RESULTS  = 3;
            EXECUTION_PLANS = 4;
            PENDING_STATE  = 5;
            EXECUTIONS_OUT = 6;
            RISK_ACCOUNT   = 7;
            RISK_INTERNAL  = 8;
            RISK_EXECUTION = 9;
            RISK_EXTERNAL  = 10;
        }
        columns {
            // Only the masks matter for build(); a single real column suffices.
            quote: f64 => QUOTE;
        }
    }
}

/// A no-op node defined purely by its read/write masks, for ordering tests.
struct MaskNode {
    name: &'static str,
    reads: u128,
    writes: u128,
}

impl ComputeNode<OrderShapeCache> for MaskNode {
    fn name(&self) -> &str {
        self.name
    }
    fn reads(&self) -> u128 {
        self.reads
    }
    fn writes(&self) -> u128 {
        self.writes
    }
    fn compute(&mut self, _cache: &mut OrderShapeCache, _ctx: &mut ()) {}
}

#[test]
fn independent_nodes_keep_insertion_order() {
    // Three mutually independent nodes (disjoint columns). Added 0,1,2 — a
    // stable sort must emit them in that exact order every time.
    let mut pipeline: Pipeline<OrderShapeCache> = Pipeline::new();
    pipeline.add_node(Box::new(MaskNode {
        name: "a",
        reads: OrderShapeCache::INCOMING,
        writes: OrderShapeCache::RISK_INTERNAL,
    }));
    pipeline.add_node(Box::new(MaskNode {
        name: "b",
        reads: OrderShapeCache::WORKING,
        writes: OrderShapeCache::PENDING_STATE,
    }));
    pipeline.add_node(Box::new(MaskNode {
        name: "c",
        reads: OrderShapeCache::EXECUTIONS_OUT,
        writes: OrderShapeCache::RISK_EXECUTION,
    }));

    pipeline.build().unwrap();
    assert_eq!(pipeline.exec_order(), &[0, 1, 2]);
}

#[test]
fn order_executor_node_shape_builds_acyclic() {
    use OrderShapeCache as Sc;

    // Exact reads/writes masks from the refactor plan's 7-node pipeline.
    let nodes = [
        ("RiskAccount", 0u128, Sc::RISK_ACCOUNT),
        (
            "RiskInternal",
            Sc::INCOMING | Sc::RISK_ACCOUNT,
            Sc::RISK_INTERNAL,
        ),
        (
            "MatchFills",
            Sc::INCOMING | Sc::WORKING | Sc::QUOTE | Sc::RISK_ACCOUNT | Sc::RISK_INTERNAL,
            Sc::WORKING | Sc::MATCH_RESULTS | Sc::EXECUTIONS_OUT,
        ),
        ("UpdatePending", Sc::WORKING, Sc::PENDING_STATE),
        (
            "RiskExecution",
            Sc::EXECUTIONS_OUT | Sc::RISK_ACCOUNT,
            Sc::EXECUTIONS_OUT | Sc::RISK_EXECUTION,
        ),
        (
            "PlanExecution",
            Sc::MATCH_RESULTS | Sc::QUOTE | Sc::RISK_ACCOUNT,
            Sc::EXECUTION_PLANS,
        ),
        (
            "RiskExternal",
            Sc::EXECUTION_PLANS | Sc::QUOTE | Sc::RISK_ACCOUNT,
            Sc::EXECUTION_PLANS | Sc::RISK_EXTERNAL,
        ),
    ];

    // Add in a deliberately scrambled order to prove ordering is derived from
    // dependencies, not insertion order. `add_seq` is the add-index → name map.
    let add_seq = [
        nodes[6], nodes[3], nodes[0], nodes[5], nodes[2], nodes[1], nodes[4],
    ];
    let mut pipeline: Pipeline<OrderShapeCache> = Pipeline::new();
    for &(name, reads, writes) in &add_seq {
        pipeline.add_node(Box::new(MaskNode {
            name,
            reads,
            writes,
        }));
    }

    pipeline.build().expect("plan's node graph must be acyclic");

    // exec_order holds add-indices; map a node name → its position in exec_order.
    let order = pipeline.exec_order();
    let pos = |needle: &str| {
        let add_idx = add_seq.iter().position(|&(n, _, _)| n == needle).unwrap();
        order.iter().position(|&idx| idx == add_idx).unwrap()
    };

    // Dependency constraints the plan relies on:
    assert!(pos("RiskAccount") < pos("RiskInternal"));
    assert!(pos("RiskAccount") < pos("MatchFills"));
    assert!(pos("RiskInternal") < pos("MatchFills"));
    assert!(pos("MatchFills") < pos("UpdatePending"));
    assert!(pos("MatchFills") < pos("RiskExecution"));
    assert!(pos("MatchFills") < pos("PlanExecution"));
    assert!(pos("PlanExecution") < pos("RiskExternal"));
}

// ---------------------------------------------------------------------------
// Blanket ColumnValue impls: Option<T>, Vec<T>, HashMap<K, V>.
// ---------------------------------------------------------------------------

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Plan {
    pub qty: u32,
}
impl_column_value_eq!(Plan);

#[test]
fn blanket_option_column_value() {
    let none: Option<Plan> = None;
    let some1 = Some(Plan { qty: 1 });
    let some1b = Some(Plan { qty: 1 });
    let some2 = Some(Plan { qty: 2 });

    assert!(none.value_eq(&None));
    assert!(some1.value_eq(&some1b));
    assert!(!some1.value_eq(&some2));
    assert!(!none.value_eq(&some1));
}

#[test]
fn blanket_vec_column_value() {
    let a = vec![Plan { qty: 1 }, Plan { qty: 2 }];
    let b = vec![Plan { qty: 1 }, Plan { qty: 2 }];
    let c = vec![Plan { qty: 1 }];
    let d = vec![Plan { qty: 1 }, Plan { qty: 9 }];

    assert!(a.value_eq(&b));
    assert!(!a.value_eq(&c)); // length differs
    assert!(!a.value_eq(&d)); // element differs
}

#[test]
fn blanket_hashmap_column_value() {
    let mut a: HashMap<u8, Plan> = HashMap::new();
    a.insert(1, Plan { qty: 10 });
    a.insert(2, Plan { qty: 20 });

    let mut b = a.clone();
    assert!(a.value_eq(&b));

    b.insert(2, Plan { qty: 99 }); // value differs
    assert!(!a.value_eq(&b));

    b.remove(&2); // length differs
    assert!(!a.value_eq(&b));
}

// A column whose cell type is Option<T> uses the blanket impl for set()'s
// change detection: setting an equal value must NOT mark the row dirty.
define_cache! {
    pub struct OptCache {
        dirty_flags {
            DECISION = 0;
        }
        columns {
            decision: Option<Plan> => DECISION;
        }
    }
}

#[test]
fn option_column_set_dedups_via_blanket_impl() {
    let mut cache = OptCache::new();
    cache.resize(1);

    cache.decision.set(0, Some(Plan { qty: 5 }), &mut cache.dirty);
    assert!(cache.is_dirty(0, OptCache::DECISION));

    cache.clear_all_changed();
    // Same value again → no change, no dirty bit.
    cache.decision.set(0, Some(Plan { qty: 5 }), &mut cache.dirty);
    assert!(!cache.is_dirty(0, OptCache::DECISION));

    // Different value → dirty.
    cache.decision.set(0, Some(Plan { qty: 6 }), &mut cache.dirty);
    assert!(cache.is_dirty(0, OptCache::DECISION));
}
