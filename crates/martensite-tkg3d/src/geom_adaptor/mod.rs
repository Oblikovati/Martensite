//! The GeomAdaptor package: Geom curves and surfaces behind the Adaptor3d
//! interfaces, the swept and transformed adaptors, and the way back from an adapted
//! curve or surface to a Geom one.
mod curve;
mod curve_eval;
mod curve_eval_order;
mod curve_query;
mod curve_shape;
mod curve_state;
mod direct_eval;
mod direct_eval_poly;
mod direct_surface_eval;
mod direct_surface_patch;
mod direct_trsf;
pub use curve::GeomAdaptorCurve;
pub use direct_eval::{DirectCurveEval3d, adaptor_bspline_curve_revision};
pub use direct_surface_eval::{DirectSurfaceEval, adaptor_bspline_surface_revision};
mod public_surface_data;
mod surface;
mod surface_eval;
mod surface_eval_order;
mod surface_query;
mod surface_shape;
mod surface_span;
mod surface_state;
pub use public_surface_data::SurfaceDataVariant as GeomAdaptorSurfaceDataVariant;
pub use public_surface_data::{
    BSplineData as GeomAdaptorSurfaceBSplineData, BezierData as GeomAdaptorSurfaceBezierData,
    ExtrusionData as GeomAdaptorSurfaceExtrusionData, OffsetData as GeomAdaptorSurfaceOffsetData,
    RevolutionData as GeomAdaptorSurfaceRevolutionData, SurfaceDataVariant,
};
pub use surface::{GeomAdaptorSurface, GeomSurfaceAdaptor};
pub use surface_state::LoadRange as GeomAdaptorSurfaceRange;
mod extrusion_kind;
mod surface_of_linear_extrusion;
pub use surface_of_linear_extrusion::GeomAdaptorSurfaceOfLinearExtrusion;
mod revolution_kind;
mod surface_of_revolution;
pub use surface_of_revolution::GeomAdaptorSurfaceOfRevolution;
mod transformed_surface;
pub use transformed_surface::GeomAdaptorTransformedSurface;
mod transformed_surface_source;
pub use transformed_surface_source::GeomTransformedSurfaceSource;
mod make;
pub use make::{make_curve, make_surface};
mod transformed_curve;
pub use transformed_curve::GeomAdaptorTransformedCurve;
mod transformed_curve_source;
pub use transformed_curve_source::GeomTransformedCurveSource;

mod public_curve_data;
pub use public_curve_data::{CurveBSplineData, CurveBezierData, CurveDataVariant, CurveOffsetData};
