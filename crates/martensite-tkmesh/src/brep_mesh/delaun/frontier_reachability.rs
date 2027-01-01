//! Reach constrained edges through triangles around one reference node.
use super::BRepMeshDelaun;
use martensite_tkernel::standard::Failure;

impl BRepMeshDelaun {
    /// Follow incident free links until a constraint is found; `delaun.is_bound_to_frontier(1,1)?`.
    #[doc(hidden)]
    pub fn is_bound_to_frontier(&self, node: i32, link: i32) -> Result<bool, Failure> {
        self.mesh_ref()?.is_link_bound_to_frontier(node, link)
    }
}
