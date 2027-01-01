//! Borrow a composed transformed curve evaluator without projecting an owner into a concrete parent.
use super::GeomAdaptorTransformedCurve;
use crate::adaptor3d::Adaptor3dCurve;
use martensite_tkernel::impl_transient_interface_target;
use martensite_tkernel::standard::{HandleUpcast, RuntimeType, RuntimeTyped};
use std::sync::Arc;

/// An adaptor retaining a transformed 3D curve evaluator.
/// The runtime descriptor stays `GeomAdaptor_TransformedCurve`.
///
/// ```
/// use martensite_tkg3d::geom_adaptor::{GeomAdaptorTransformedCurve, GeomTransformedCurveSource};
/// let adaptor = GeomAdaptorTransformedCurve::default();
/// let source: &dyn GeomTransformedCurveSource = &adaptor;
/// assert!(std::ptr::eq(source.transformed_curve(), &adaptor));
/// ```
pub trait GeomTransformedCurveSource: Adaptor3dCurve {
    /// Borrows the retained transformed curve evaluator.
    /// Example: `source.transformed_curve().trsf()`.
    fn transformed_curve(&self) -> &GeomAdaptorTransformedCurve;
}

impl RuntimeTyped for dyn GeomTransformedCurveSource {
    const TYPE_NAME: &'static str = GeomAdaptorTransformedCurve::TYPE_NAME;

    fn static_type() -> &'static RuntimeType {
        GeomAdaptorTransformedCurve::static_type()
    }
}
impl_transient_interface_target!(dyn GeomTransformedCurveSource);

impl HandleUpcast<dyn Adaptor3dCurve> for dyn GeomTransformedCurveSource {
    fn upcast_arc(owner: Arc<Self>) -> Arc<dyn Adaptor3dCurve> {
        owner
    }
}

impl GeomTransformedCurveSource for GeomAdaptorTransformedCurve {
    fn transformed_curve(&self) -> &GeomAdaptorTransformedCurve {
        self
    }
}
