use crate::cache::Cache;

/// A single computation step in the pipeline.
///
/// Nodes declare which columns they read and write (as raw `u128` dirty-flag
/// masks). The pipeline uses these to build a dependency DAG and determine
/// execution order via topological sort.
///
/// Within `compute()`, implementations should construct a
/// [`CacheView`](crate::CacheView) with the appropriate `READS`/`WRITES`
/// const generics to get compile-time access checking.
///
/// The `Ctx` type parameter is an out-of-cache context threaded through the
/// pipeline (e.g. a handle to query an external service synchronously during
/// `compute`). It defaults to `()` for pipelines that need no context. `ctx` is
/// passed as `&mut` so context queries may mutate (e.g. drain a buffer); the
/// pipeline runs nodes sequentially, so only one node holds the borrow at a time.
pub trait ComputeNode<C: Cache, Ctx = ()> {
    fn name(&self) -> &str;

    /// Bitmask of columns this node reads.
    fn reads(&self) -> u128;

    /// Bitmask of columns this node writes.
    fn writes(&self) -> u128;

    /// Execute the node's computation against the cache and context.
    fn compute(&mut self, cache: &mut C, ctx: &mut Ctx);
}
