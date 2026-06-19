use crate::cache::Cache;
use crate::compute_node::ComputeNode;
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::fmt::Write as _;

#[derive(Debug)]
pub enum PipelineError {
    CircularDependency,
}

impl core::fmt::Display for PipelineError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::CircularDependency => write!(f, "pipeline has circular dependencies"),
        }
    }
}

impl std::error::Error for PipelineError {}

/// DAG-scheduled sequence of compute nodes.
///
/// Nodes are added with [`add_node`](Pipeline::add_node), then on the first
/// [`run`](Pipeline::run) (or explicit [`build`](Pipeline::build)) the
/// pipeline topologically sorts them by read/write dependencies using
/// Kahn's algorithm. Subsequent runs reuse the cached order.
///
/// The sort is **stable**: among nodes that are mutually independent (or
/// simultaneously ready), the one added first runs first. This makes the
/// execution order deterministic and lets callers use add-order as an
/// intentional tiebreak where the data dependencies leave order unconstrained.
///
/// `Ctx` is an out-of-cache context threaded into every node's `compute`
/// (see [`ComputeNode`]). It defaults to `()`.
pub struct Pipeline<C: Cache, Ctx = ()> {
    nodes: Vec<Box<dyn ComputeNode<C, Ctx>>>,
    exec_order: Vec<usize>,
    sorted: bool,
}

impl<C: Cache, Ctx> Pipeline<C, Ctx> {
    pub fn new() -> Self {
        Self {
            nodes: Vec::new(),
            exec_order: Vec::new(),
            sorted: false,
        }
    }

    pub fn add_node(&mut self, node: Box<dyn ComputeNode<C, Ctx>>) {
        self.nodes.push(node);
        self.sorted = false;
    }

    fn dependency_graph(&self) -> (Vec<Vec<usize>>, Vec<usize>) {
        let n = self.nodes.len();
        let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
        let mut in_degree: Vec<usize> = vec![0; n];

        for (i, from) in self.nodes.iter().enumerate() {
            for (j, to) in self.nodes.iter().enumerate() {
                if i == j {
                    continue;
                }
                if (to.reads() & from.writes()) != 0 {
                    adj[i].push(j);
                    in_degree[j] += 1;
                }
            }
        }

        (adj, in_degree)
    }

    /// Build the execution order via topological sort.
    ///
    /// Edge rule: if node `i` writes a column that node `j` reads,
    /// then `i` must execute before `j`.
    ///
    /// Ties (multiple nodes ready at once) are broken by **add order** — the
    /// node with the lowest index goes first — so the result is deterministic
    /// and respects insertion order wherever dependencies don't dictate it.
    pub fn build(&mut self) -> Result<(), PipelineError> {
        let n = self.nodes.len();
        let (adj, mut in_degree) = self.dependency_graph();

        self.exec_order.clear();
        self.exec_order.reserve(n);

        // Min-heap on node index: among ready nodes, always emit the lowest
        // index first → stable, insertion-order-respecting topological order.
        let mut ready: BinaryHeap<Reverse<usize>> = BinaryHeap::new();
        for (i, &deg) in in_degree.iter().enumerate() {
            if deg == 0 {
                ready.push(Reverse(i));
            }
        }

        while let Some(Reverse(u)) = ready.pop() {
            self.exec_order.push(u);
            for &v in &adj[u] {
                in_degree[v] -= 1;
                if in_degree[v] == 0 {
                    ready.push(Reverse(v));
                }
            }
        }

        if self.exec_order.len() != n {
            return Err(PipelineError::CircularDependency);
        }

        self.sorted = true;
        Ok(())
    }

    /// Return a printable representation of the dependency DAG.
    ///
    /// This builds the pipeline first if needed, so the execution order shown is
    /// the same topological order [`run`](Pipeline::run) will use.
    pub fn format_dag(&mut self) -> Result<String, PipelineError> {
        if !self.sorted {
            self.build()?;
        }

        let (adj, _) = self.dependency_graph();
        let mut out = String::new();

        writeln!(&mut out, "Pipeline DAG:").expect("writing to String cannot fail");
        write!(&mut out, "  execution_order: ").expect("writing to String cannot fail");
        if self.exec_order.is_empty() {
            writeln!(&mut out, "(empty)").expect("writing to String cannot fail");
        } else {
            for (pos, &idx) in self.exec_order.iter().enumerate() {
                if pos > 0 {
                    write!(&mut out, " -> ").expect("writing to String cannot fail");
                }
                write!(&mut out, "{}", self.nodes[idx].name())
                    .expect("writing to String cannot fail");
            }
            writeln!(&mut out).expect("writing to String cannot fail");
        }

        let mut has_edges = false;
        writeln!(&mut out, "  edges:").expect("writing to String cannot fail");
        for (from_idx, to_indices) in adj.iter().enumerate() {
            for &to_idx in to_indices {
                has_edges = true;
                writeln!(
                    &mut out,
                    "    {} -> {}",
                    self.nodes[from_idx].name(),
                    self.nodes[to_idx].name()
                )
                .expect("writing to String cannot fail");
            }
        }
        if !has_edges {
            writeln!(&mut out, "    (none)").expect("writing to String cannot fail");
        }

        Ok(out)
    }

    /// Print the dependency DAG to stdout.
    pub fn print_dag(&mut self) -> Result<(), PipelineError> {
        print!("{}", self.format_dag()?);
        Ok(())
    }

    /// Execute all nodes in dependency order, threading `ctx` to each node.
    ///
    /// Lazily builds the execution order on first call.
    pub fn run(&mut self, cache: &mut C, ctx: &mut Ctx) {
        if !self.sorted {
            self.build().expect("pipeline has circular dependencies");
        }
        let (nodes, order) = (&mut self.nodes, &self.exec_order);
        for &idx in order {
            nodes[idx].compute(cache, ctx);
        }
    }

    pub fn shutdown(&mut self) {
        self.nodes.clear();
        self.exec_order.clear();
        self.sorted = false;
    }

    pub fn exec_order(&self) -> &[usize] {
        &self.exec_order
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }
}

impl<C: Cache> Pipeline<C, ()> {
    /// Convenience for context-free pipelines (`Ctx = ()`): run without
    /// having to thread a `&mut ()`.
    #[inline]
    pub fn run_unit(&mut self, cache: &mut C) {
        self.run(cache, &mut ());
    }
}

impl<C: Cache, Ctx> Default for Pipeline<C, Ctx> {
    fn default() -> Self {
        Self::new()
    }
}
