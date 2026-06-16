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
pub trait ComputeNode<C: Cache> {
    fn name(&self) -> &str;

    /// Bitmask of columns this node reads.
    fn reads(&self) -> u128;

    /// Bitmask of columns this node writes.
    fn writes(&self) -> u128;

    /// Execute the node's computation against the cache.
    fn compute(&mut self, cache: &mut C);
}
