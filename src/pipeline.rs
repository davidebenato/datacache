use crate::cache::Cache;
use crate::compute_node::ComputeNode;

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
pub struct Pipeline<C: Cache> {
    nodes: Vec<Box<dyn ComputeNode<C>>>,
    exec_order: Vec<usize>,
    sorted: bool,
}

impl<C: Cache> Pipeline<C> {
    pub fn new() -> Self {
        Self {
            nodes: Vec::new(),
            exec_order: Vec::new(),
            sorted: false,
        }
    }

    pub fn add_node(&mut self, node: Box<dyn ComputeNode<C>>) {
        self.nodes.push(node);
        self.sorted = false;
    }

    /// Build the execution order via topological sort.
    ///
    /// Edge rule: if node `i` writes a column that node `j` reads,
    /// then `i` must execute before `j`.
    #[allow(clippy::needless_range_loop)]
    pub fn build(&mut self) -> Result<(), PipelineError> {
        let n = self.nodes.len();
        let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
        let mut in_degree: Vec<usize> = vec![0; n];

        for i in 0..n {
            for j in 0..n {
                if i == j {
                    continue;
                }
                if (self.nodes[j].reads() & self.nodes[i].writes()) != 0 {
                    adj[i].push(j);
                    in_degree[j] += 1;
                }
            }
        }

        self.exec_order.clear();
        self.exec_order.reserve(n);

        let mut queue: Vec<usize> = Vec::new();
        for (i, &deg) in in_degree.iter().enumerate() {
            if deg == 0 {
                queue.push(i);
            }
        }

        while let Some(u) = queue.pop() {
            self.exec_order.push(u);
            for &v in &adj[u] {
                in_degree[v] -= 1;
                if in_degree[v] == 0 {
                    queue.push(v);
                }
            }
        }

        if self.exec_order.len() != n {
            return Err(PipelineError::CircularDependency);
        }

        self.sorted = true;
        Ok(())
    }

    /// Execute all nodes in dependency order.
    ///
    /// Lazily builds the execution order on first call.
    pub fn run(&mut self, cache: &mut C) {
        if !self.sorted {
            self.build().expect("pipeline has circular dependencies");
        }
        let (nodes, order) = (&mut self.nodes, &self.exec_order);
        for &idx in order {
            nodes[idx].compute(cache);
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

impl<C: Cache> Default for Pipeline<C> {
    fn default() -> Self {
        Self::new()
    }
}
