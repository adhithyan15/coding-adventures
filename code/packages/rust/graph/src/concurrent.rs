//! One synchronized owner for the otherwise sequential graph.
//!
//! Every method takes one standard-library lock, completes one graph action,
//! and releases the guard before returning owned data. Callers run multi-step
//! algorithms on a detached [`Graph`] from [`ConcurrentGraph::snapshot`].

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::sync::{Arc, RwLock};

use crate::algorithms::{bfs, dfs};
use crate::graph::{
    Graph, GraphError, GraphPropertyBag, GraphPropertyValue, GraphRepr, WeightedEdge,
};

/// A sequential graph error or an owner whose lock was poisoned by a panic.
#[derive(Debug, Clone, PartialEq)]
pub enum ConcurrentGraphError {
    Graph(GraphError),
    Poisoned,
}

impl fmt::Display for ConcurrentGraphError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Graph(error) => write!(f, "{error}"),
            Self::Poisoned => write!(f, "concurrent graph lock is poisoned"),
        }
    }
}

impl Error for ConcurrentGraphError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Graph(error) => Some(error),
            Self::Poisoned => None,
        }
    }
}

impl From<GraphError> for ConcurrentGraphError {
    fn from(error: GraphError) -> Self {
        Self::Graph(error)
    }
}

/// Cloneable handle to one private, synchronized [`Graph`].
///
/// Cloning the handle shares state. `snapshot` instead deep-clones the graph.
/// No public method exposes a lock guard or runs caller-supplied code while
/// holding the guard. All `Into<String>` conversions happen before entry.
#[derive(Debug, Clone)]
pub struct ConcurrentGraph {
    inner: Arc<RwLock<Graph>>,
}

impl ConcurrentGraph {
    pub fn new(repr: GraphRepr) -> Self {
        Self {
            inner: Arc::new(RwLock::new(Graph::new(repr))),
        }
    }

    // These helpers are private. Their callers below provide only closures
    // defined in this module; the API never accepts an arbitrary callback.
    fn read<T>(&self, action: impl FnOnce(&Graph) -> T) -> Result<T, ConcurrentGraphError> {
        let guard = self
            .inner
            .read()
            .map_err(|_| ConcurrentGraphError::Poisoned)?;
        Ok(action(&guard))
    }

    fn write<T>(&self, action: impl FnOnce(&mut Graph) -> T) -> Result<T, ConcurrentGraphError> {
        let mut guard = self
            .inner
            .write()
            .map_err(|_| ConcurrentGraphError::Poisoned)?;
        Ok(action(&mut guard))
    }

    pub fn repr(&self) -> Result<GraphRepr, ConcurrentGraphError> {
        self.read(Graph::repr)
    }

    /// Deep-clone every backing field in one read-locked instant.
    pub fn snapshot(&self) -> Result<Graph, ConcurrentGraphError> {
        self.read(Graph::clone)
    }

    /// Traverse one detached owner state in breadth-first order.
    pub fn bfs_snapshot(&self, start: &str) -> Result<Vec<String>, ConcurrentGraphError> {
        let snapshot = self.snapshot()?;
        bfs(&snapshot, start).map_err(ConcurrentGraphError::Graph)
    }

    /// Traverse one detached owner state in depth-first order.
    pub fn dfs_snapshot(&self, start: &str) -> Result<Vec<String>, ConcurrentGraphError> {
        let snapshot = self.snapshot()?;
        dfs(&snapshot, start).map_err(ConcurrentGraphError::Graph)
    }

    pub fn add_node(&self, node: impl Into<String>) -> Result<(), ConcurrentGraphError> {
        let node = node.into();
        self.write(move |graph| graph.add_node(node))
    }

    pub fn add_node_with_properties(
        &self,
        node: impl Into<String>,
        properties: GraphPropertyBag,
    ) -> Result<(), ConcurrentGraphError> {
        let node = node.into();
        self.write(move |graph| graph.add_node_with_properties(node, properties))
    }

    pub fn remove_node(&self, node: &str) -> Result<(), ConcurrentGraphError> {
        self.write(|graph| graph.remove_node(node))?
            .map_err(Into::into)
    }

    pub fn has_node(&self, node: &str) -> Result<bool, ConcurrentGraphError> {
        self.read(|graph| graph.has_node(node))
    }

    pub fn nodes(&self) -> Result<Vec<String>, ConcurrentGraphError> {
        self.read(Graph::nodes)
    }

    pub fn add_edge(
        &self,
        left: impl Into<String>,
        right: impl Into<String>,
        weight: f64,
    ) -> Result<(), ConcurrentGraphError> {
        let left = left.into();
        let right = right.into();
        self.write(move |graph| graph.add_edge(left, right, weight))
    }

    pub fn add_edge_with_properties(
        &self,
        left: impl Into<String>,
        right: impl Into<String>,
        weight: f64,
        properties: GraphPropertyBag,
    ) -> Result<(), ConcurrentGraphError> {
        let left = left.into();
        let right = right.into();
        self.write(move |graph| graph.add_edge_with_properties(left, right, weight, properties))
    }

    pub fn remove_edge(&self, left: &str, right: &str) -> Result<(), ConcurrentGraphError> {
        self.write(|graph| graph.remove_edge(left, right))?
            .map_err(Into::into)
    }

    pub fn has_edge(&self, left: &str, right: &str) -> Result<bool, ConcurrentGraphError> {
        self.read(|graph| graph.has_edge(left, right))
    }

    pub fn edge_weight(&self, left: &str, right: &str) -> Result<f64, ConcurrentGraphError> {
        self.read(|graph| graph.edge_weight(left, right))?
            .map_err(Into::into)
    }

    pub fn edges(&self) -> Result<Vec<WeightedEdge>, ConcurrentGraphError> {
        self.read(Graph::edges)
    }

    pub fn neighbors(&self, node: &str) -> Result<Vec<String>, ConcurrentGraphError> {
        self.read(|graph| graph.neighbors(node))?
            .map_err(Into::into)
    }

    pub fn neighbors_weighted(
        &self,
        node: &str,
    ) -> Result<BTreeMap<String, f64>, ConcurrentGraphError> {
        self.read(|graph| graph.neighbors_weighted(node))?
            .map_err(Into::into)
    }

    pub fn degree(&self, node: &str) -> Result<usize, ConcurrentGraphError> {
        self.read(|graph| graph.degree(node))?.map_err(Into::into)
    }

    pub fn size(&self) -> Result<usize, ConcurrentGraphError> {
        self.read(Graph::size)
    }

    pub fn graph_properties(&self) -> Result<GraphPropertyBag, ConcurrentGraphError> {
        self.read(Graph::graph_properties)
    }

    pub fn set_graph_property(
        &self,
        key: impl Into<String>,
        value: GraphPropertyValue,
    ) -> Result<(), ConcurrentGraphError> {
        let key = key.into();
        self.write(move |graph| graph.set_graph_property(key, value))
    }

    pub fn remove_graph_property(&self, key: &str) -> Result<(), ConcurrentGraphError> {
        self.write(|graph| graph.remove_graph_property(key))
    }

    pub fn node_properties(&self, node: &str) -> Result<GraphPropertyBag, ConcurrentGraphError> {
        self.read(|graph| graph.node_properties(node))?
            .map_err(Into::into)
    }

    pub fn set_node_property(
        &self,
        node: &str,
        key: impl Into<String>,
        value: GraphPropertyValue,
    ) -> Result<(), ConcurrentGraphError> {
        let key = key.into();
        self.write(move |graph| graph.set_node_property(node, key, value))?
            .map_err(Into::into)
    }

    pub fn remove_node_property(&self, node: &str, key: &str) -> Result<(), ConcurrentGraphError> {
        self.write(|graph| graph.remove_node_property(node, key))?
            .map_err(Into::into)
    }

    pub fn edge_properties(
        &self,
        left: &str,
        right: &str,
    ) -> Result<GraphPropertyBag, ConcurrentGraphError> {
        self.read(|graph| graph.edge_properties(left, right))?
            .map_err(Into::into)
    }

    pub fn set_edge_property(
        &self,
        left: &str,
        right: &str,
        key: impl Into<String>,
        value: GraphPropertyValue,
    ) -> Result<(), ConcurrentGraphError> {
        let key = key.into();
        self.write(move |graph| graph.set_edge_property(left, right, key, value))?
            .map_err(Into::into)
    }

    pub fn remove_edge_property(
        &self,
        left: &str,
        right: &str,
        key: &str,
    ) -> Result<(), ConcurrentGraphError> {
        self.write(|graph| graph.remove_edge_property(left, right, key))?
            .map_err(Into::into)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    fn assert_send_sync<T: Send + Sync>() {}

    #[test]
    fn handle_is_send_sync_and_snapshots_detach_in_both_representations() {
        assert_send_sync::<ConcurrentGraph>();
        for repr in [GraphRepr::AdjacencyList, GraphRepr::AdjacencyMatrix] {
            let owner = ConcurrentGraph::new(repr);
            let copied_handle = owner.clone();
            owner.add_edge("A", "B", 0.0).unwrap();
            owner
                .set_graph_property("label", GraphPropertyValue::String("before".into()))
                .unwrap();
            let old = owner.snapshot().unwrap();
            copied_handle.add_edge("A", "B", 7.0).unwrap();
            copied_handle.add_node("C").unwrap();
            copied_handle
                .set_graph_property("label", GraphPropertyValue::String("after".into()))
                .unwrap();
            assert_eq!(old.repr(), repr);
            assert_eq!(old.edge_weight("A", "B"), Ok(0.0));
            assert!(!old.has_node("C"));
            assert_eq!(
                old.graph_properties().get("label"),
                Some(&GraphPropertyValue::String("before".into()))
            );
            assert_eq!(owner.edge_weight("A", "B"), Ok(7.0));
            assert!(owner.has_node("C").unwrap());
            let mut owned_nodes = owner.nodes().unwrap();
            owner.add_node("D").unwrap();
            assert!(!owned_nodes.contains(&"D".to_string()));
            owned_nodes.clear();
            assert!(owner.has_node("A").unwrap());
        }
    }

    struct ReentrantName(ConcurrentGraph);
    impl From<ReentrantName> for String {
        fn from(value: ReentrantName) -> Self {
            assert!(!value.0.has_node("converted").unwrap());
            "converted".into()
        }
    }

    #[test]
    fn caller_conversion_finishes_before_write_lock() {
        let owner = ConcurrentGraph::new(GraphRepr::AdjacencyList);
        let (sender, receiver) = mpsc::channel();
        let worker = owner.clone();
        let handle = thread::spawn(move || {
            sender
                .send(worker.add_node(ReentrantName(worker.clone())))
                .unwrap();
        });
        assert_eq!(
            receiver.recv_timeout(Duration::from_secs(2)).unwrap(),
            Ok(())
        );
        handle.join().unwrap();
        assert!(owner.has_node("converted").unwrap());
    }

    #[test]
    fn poisoned_owner_reports_error_without_recovery() {
        let owner = ConcurrentGraph::new(GraphRepr::AdjacencyMatrix);
        let copy = owner.clone();
        assert!(thread::spawn(move || {
            let _guard = copy.inner.write().unwrap();
            panic!("test-only simulated panic during mutation");
        })
        .join()
        .is_err());
        assert!(matches!(
            owner.snapshot(),
            Err(ConcurrentGraphError::Poisoned)
        ));
        assert_eq!(owner.add_node("A"), Err(ConcurrentGraphError::Poisoned));
        assert_eq!(owner.has_node("A"), Err(ConcurrentGraphError::Poisoned));
    }

    #[test]
    fn primitive_errors_and_properties_follow_sequential_graph() {
        for repr in [GraphRepr::AdjacencyList, GraphRepr::AdjacencyMatrix] {
            let owner = ConcurrentGraph::new(repr);
            assert_eq!(
                owner.remove_node("absent"),
                Err(ConcurrentGraphError::Graph(GraphError::NodeNotFound(
                    "absent".into()
                )))
            );
            owner
                .add_node_with_properties("A", GraphPropertyBag::new())
                .unwrap();
            assert_eq!(owner.size(), Ok(1));
            owner
                .set_node_property("A", "role", GraphPropertyValue::String("start".into()))
                .unwrap();
            assert_eq!(
                owner.node_properties("A").unwrap().get("role"),
                Some(&GraphPropertyValue::String("start".into()))
            );
            owner.add_edge("A", "A", 0.0).unwrap();
            assert_eq!(owner.degree("A"), Ok(1));
            assert_eq!(
                owner.edge_properties("A", "A").unwrap().get("weight"),
                Some(&GraphPropertyValue::Number(0.0))
            );
            assert_eq!(owner.edges().unwrap().len(), 1);
            owner.remove_edge_property("A", "A", "weight").unwrap();
            assert_eq!(owner.edge_weight("A", "A"), Ok(1.0));
            owner.remove_edge("A", "A").unwrap();
            assert_eq!(
                owner.remove_edge("A", "A"),
                Err(ConcurrentGraphError::Graph(GraphError::EdgeNotFound(
                    "A".into(),
                    "A".into()
                )))
            );
        }
    }
}
