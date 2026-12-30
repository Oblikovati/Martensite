//! One-way deterioration of discrete edge flags from actual curve geometry.
use super::*;
use martensite_tkbrep::{
    brep::{BRepTool, EdgePCurve},
    topexp,
};
use martensite_tkernel::precision;
impl ShapeTool {
    /// Preserve false consistency flags and true degeneracy; `ShapeTool::check_and_update_flags(&edge, &pcurve)?`.
    pub fn check_and_update_flags(edge: &EdgeHandle, pcurve: &PCurveHandle) -> Result<(), Failure> {
        let _resolved = Self::check_and_update_flags_resolved(edge, pcurve)?;
        Ok(())
    }

    pub(crate) fn check_and_update_flags_resolved(
        edge: &EdgeHandle,
        pcurve: &PCurveHandle,
    ) -> Result<Option<EdgePCurve>, Failure> {
        if !edge.get_same_param() && !edge.get_same_range() && edge.get_degenerated() {
            return Ok(None);
        }
        let topology = edge.get_edge()?;
        let face = pcurve.get_face().upgrade().get_face()?;
        let (curve, first, last) = Self::range_3d(&topology, false)?;
        if curve.is_null() {
            edge.set_degenerated(true);
            return Ok(None);
        }
        let found = BRepTool::curve_on_face(&topology, &face)?;
        if found.pcurve.is_null() {
            return Err(Failure::with_type(
                "Standard_NullObject",
                "Adaptor3d_CurveOnSurface::Load: null pcurve",
                "",
            ));
        }
        Self::update_same_range(edge, found.first, found.last, first, last);
        if !edge.get_degenerated() {
            Self::update_degenerated(edge, &topology, &curve, first, last)?;
        }
        Ok(Some(found))
    }

    fn update_same_range(
        edge: &EdgeHandle,
        on_surface_first: f64,
        on_surface_last: f64,
        first: f64,
        last: f64,
    ) {
        if !edge.get_same_range() {
            return;
        }
        let first_difference = on_surface_first - first;
        let last_difference = on_surface_last - last;
        edge.set_same_range(
            first_difference.abs() < precision::p_confusion()
                && last_difference.abs() < precision::p_confusion(),
        );
        if !edge.get_same_range() {
            edge.set_same_param(false);
        }
    }
    fn update_degenerated(
        edge: &EdgeHandle,
        topology: &Edge,
        curve: &Handle<dyn GeomCurve>,
        first: f64,
        last: f64,
    ) -> Result<(), Failure> {
        let (start, end) = topexp::vertices(topology, false);
        if start.is_null() || end.is_null() {
            edge.set_degenerated(true);
            return Ok(());
        }
        if start.is_same(&end) {
            let tolerance = BRepTool::vertex_tolerance(&start)?;
            let length = Self::sampled_length(curve, first, last, tolerance)?;
            edge.set_degenerated(length < tolerance);
        }
        Ok(())
    }
    fn sampled_length(
        curve: &Handle<dyn GeomCurve>,
        first: f64,
        last: f64,
        tolerance: f64,
    ) -> Result<f64, Failure> {
        let delta = (last - first) / 20.;
        let mut previous = curve.value(first)?;
        let mut length = 0.;
        for index in 1..=20 {
            let point = curve.value(first + f64::from(index) * delta)?;
            length += previous.distance(&point);
            if length > tolerance {
                break;
            }
            previous = point;
        }
        Ok(length)
    }
}
