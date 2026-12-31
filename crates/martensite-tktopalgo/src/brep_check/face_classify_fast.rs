//! Precomputed per-wire sample points and certified isolated full-circle fast path for
//! `BRepCheck_Face::ClassifyWires` on multi-wire planar faces (#730).
use super::super::errors::null_object;
use super::super::explore::sub_shapes;
use crate::brep_top_adaptor::FacePCurves;
use martensite_tkbrep::brep::BRepTool;
use martensite_tkbrep::topexp;
use martensite_tkbrep::topods::{Edge, Face, Shape, ShapeIterator};
use martensite_tkernel::precision;
use martensite_tkernel::standard::Failure;
use martensite_tkg2d::geom2d::Geom2dCircle;
use martensite_tkg3d::top_abs::{Orientation, ShapeEnum};
use martensite_tkmath::gp::Point2;
use std::f64::consts::PI;

type SampleParameterFn = fn(&Edge, (f64, f64)) -> Result<Option<f64>, Failure>;

/// Precomputes the single 2d midpoint that `IsInside` classifies for `wire` on `forward`.
pub(super) fn wire_sample_point(
    wire: &Shape,
    forward: &Face,
    mut pcurves: Option<&mut FacePCurves>,
    sample_parameter: SampleParameterFn,
) -> Result<Option<Point2>, Failure> {
    for shape in sub_shapes(wire, ShapeEnum::Edge)? {
        let edge = Edge::unchecked(shape);
        let found = FacePCurves::resolve(pcurves.as_deref_mut(), &edge, forward)?;
        let Some(parameter) = sample_parameter(&edge, (found.first, found.last))? else {
            continue;
        };
        let pcurve = found
            .pcurve
            .get()
            .ok_or_else(|| null_object("BRepCheck_Face::IsInside: no pcurve"))?;
        return Ok(Some(pcurve.value(parameter)?));
    }
    Ok(None)
}

/// When `wires[index]` is a closed 1-edge full-turn `Geom2dCircle` on a planar face and
/// no other wire's sample point falls within its padded 2D bounding box, returns
/// `Some(is_hole)` directly (`0` inner wires, identical to `BRepTopAdaptorFClass2d`).
pub(super) fn isolated_planar_circle_hole(
    forward: &Face,
    wires: &[Shape],
    index: usize,
    has_closed_bounds: bool,
    sample_points: &[Option<Point2>],
    pcurves: Option<&mut FacePCurves>,
) -> Result<Option<bool>, Failure> {
    if !has_closed_bounds || !is_non_degenerate_planar(pcurves.as_deref()) {
        return Ok(None);
    }
    let Some(edge) = single_oriented_closed_edge(&wires[index], forward)? else {
        return Ok(None);
    };
    let found = FacePCurves::resolve(pcurves, &edge, forward)?;
    let Some(circle_curve) = found.pcurve.downcast_ref::<Geom2dCircle>() else {
        return Ok(None);
    };
    let circle = circle_curve.circ2d()?;
    let radius = circle.radius();
    let span = (found.last - found.first).abs();
    if radius <= 1.0e-4 || (span - 2.0 * PI).abs() > 1.0e-7 {
        return Ok(None);
    }
    if any_other_sample_near_circle(circle.location(), radius, index, sample_points) {
        return Ok(None);
    }
    let edge_forward = edge.orientation() == Orientation::Forward;
    let is_ccw = circle.is_direct() == (edge_forward == (found.last > found.first));
    Ok(Some(!is_ccw))
}

fn is_non_degenerate_planar(pcurves: Option<&FacePCurves>) -> bool {
    pcurves.is_some_and(|cache| {
        cache.is_planar() && cache.location().transformation().scale_factor() != 0.0
    })
}

fn single_oriented_closed_edge(wire: &Shape, forward: &Face) -> Result<Option<Edge>, Failure> {
    let mut iter = ShapeIterator::new(wire, true, true);
    let Ok(first) = iter.value() else {
        return Ok(None);
    };
    let child = first.clone();
    iter.next();
    if iter.more() || child.shape_type()? != ShapeEnum::Edge {
        return Ok(None);
    }
    let edge = Edge::unchecked(child);
    if !matches!(
        edge.orientation(),
        Orientation::Forward | Orientation::Reversed
    ) {
        return Ok(None);
    }
    if BRepTool::degenerated(&edge)? || BRepTool::is_closed_on_face(&edge, forward)? {
        return Ok(None);
    }
    let (va, vb) = topexp::vertices(&edge, false);
    if va.is_null() || vb.is_null() || !va.is_same(&vb) || !has_non_degenerate_3d_arc(&edge)? {
        return Ok(None);
    }
    Ok(Some(edge))
}

fn has_non_degenerate_3d_arc(edge: &Edge) -> Result<bool, Failure> {
    let (curve, first, last) = BRepTool::curve(edge)?;
    let Some(c) = curve.get() else {
        return Ok(false);
    };
    let start = c.d0(first)?;
    let mid = c.d0(0.5 * (first + last))?;
    Ok(start.square_distance(&mid) > precision::confusion())
}

fn any_other_sample_near_circle(
    center: Point2,
    radius: f64,
    skip_index: usize,
    sample_points: &[Option<Point2>],
) -> bool {
    let reach = radius + (0.02 * radius).max(1.0e-5);
    for (j, sample) in sample_points.iter().enumerate() {
        if j == skip_index {
            continue;
        }
        if let Some(pt) = sample
            && (pt.x() - center.x()).abs() <= reach
            && (pt.y() - center.y()).abs() <= reach
        {
            return true;
        }
    }
    false
}
