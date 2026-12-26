//! Mesh exchange conventions: axis and unit conversion, the filling of exchange documents from
//! mesh readers, face, edge and vertex iteration for writers, and material maps.
pub mod rw_mesh;

/// The crates that [`rw_mesh_de_provider!`] names in the code it makes; not for direct use.
#[doc(hidden)]
pub mod __private {
    pub use martensite_tkbrep;
    pub use martensite_tkde;
    pub use martensite_tkernel;
    pub use martensite_tklcaf;
}
