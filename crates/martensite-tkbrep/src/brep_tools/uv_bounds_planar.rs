//! Stack-only planar UV bounding for linear-edge faces without stored pcurves (#742).
use super::add_uv_bounds_of_edge_on_surface;
use super::{Axis, EdgeBox, SurfaceClampContext};
use crate::brep::access::edge_tshape;
use crate::brep::tool::project_parallel_lin_on_plane;
use crate::brep::{BRepCurve3D, BRepCurveRepresentation};
use crate::topods::{self, FaceView, Shape};
use martensite_tkernel::precision;
use martensite_tkernel::standard::{Failure, Handle, RuntimeTyped, project_concrete};
use martensite_tkg3d::geom::{GeomLine, GeomPlane, GeomSurface};
use martensite_tkg3d::top_abs::{self, Orientation, ShapeEnum};
use martensite_tkgeombase::geom_bnd_lib::Line2d;
use martensite_tkmath::bnd::BoundingBox2;
use martensite_tkmath::gp::Line3;
use martensite_tkmath::toploc::Location;

enum PlanarEdgeUv {
    Empty,
    Direct(EdgeBox),
    Fallback,
}

struct PlanarWalk<'a> {
    surface: &'a Handle<dyn GeomSurface>,
    surface_loc: &'a Location,
    plane_ref: &'a GeomPlane,
    plane_bounds: (f64, f64, f64, f64),
    clamp_ctx: Option<SurfaceClampContext>,
}

/// Accumulates UV bounds for all edges of a planar face without `Explorer` or `Geom2dLine` heap allocations.
pub(super) fn add_planar_face_uv_bounds(
    face: &FaceView<'_>,
    surface: &Handle<dyn GeomSurface>,
    surface_loc: &Location,
    plane_ref: &GeomPlane,
    face_box: &mut BoundingBox2,
) -> Result<(), Failure> {
    let Some(tshape) = face.tshape().get() else {
        return Ok(());
    };
    let mut walk = PlanarWalk {
        surface,
        surface_loc,
        plane_ref,
        plane_bounds: plane_ref.bounds(),
        clamp_ctx: None,
    };
    tshape.tshape_base().with_children(|children| {
        walk_children(
            &mut walk,
            children,
            face.location(),
            Orientation::Forward,
            face_box,
        )
    })
}

fn walk_children(
    walk: &mut PlanarWalk<'_>,
    children: &[Shape],
    parent_loc: &Location,
    parent_ori: Orientation,
    face_box: &mut BoundingBox2,
) -> Result<(), Failure> {
    for child in children {
        visit_child(walk, child, parent_loc, parent_ori, face_box)?;
    }
    Ok(())
}

fn visit_child(
    walk: &mut PlanarWalk<'_>,
    child: &Shape,
    parent_loc: &Location,
    parent_ori: Orientation,
    face_box: &mut BoundingBox2,
) -> Result<(), Failure> {
    let Some(tshape) = child.tshape().get() else {
        return Ok(());
    };
    let kind = tshape.shape_type();
    if kind > ShapeEnum::Edge {
        return Ok(());
    }
    let ori = compose_ori(parent_ori, child.orientation());
    let owned_loc;
    let loc = match compose_loc(parent_loc, child.location())? {
        Some(composed) => {
            owned_loc = composed;
            &owned_loc
        }
        None => child_or_parent_loc(parent_loc, child.location()),
    };
    if kind == ShapeEnum::Edge {
        return visit_planar_edge(walk, child, loc, ori, face_box);
    }
    tshape
        .tshape_base()
        .with_children(|nested| walk_children(walk, nested, loc, ori, face_box))
}

#[inline]
fn compose_ori(parent_ori: Orientation, child_ori: Orientation) -> Orientation {
    if parent_ori == Orientation::Forward {
        return child_ori;
    }
    top_abs::compose(parent_ori, child_ori)
}

#[inline]
fn compose_loc(parent_loc: &Location, child_loc: &Location) -> Result<Option<Location>, Failure> {
    if parent_loc.is_identity() || child_loc.is_identity() {
        return Ok(None);
    }
    parent_loc.multiplied(child_loc).map(Some)
}

#[inline]
fn child_or_parent_loc<'a>(parent_loc: &'a Location, child_loc: &'a Location) -> &'a Location {
    if parent_loc.is_identity() {
        child_loc
    } else {
        parent_loc
    }
}

fn visit_planar_edge(
    walk: &mut PlanarWalk<'_>,
    raw_edge: &Shape,
    edge_loc: &Location,
    edge_ori: Orientation,
    face_box: &mut BoundingBox2,
) -> Result<(), Failure> {
    match try_direct_planar_line_uv(raw_edge, edge_loc, walk)? {
        PlanarEdgeUv::Empty => Ok(()),
        PlanarEdgeUv::Direct(mut edge_box) => {
            edge_box.clamp(Axis::U, walk.plane_bounds);
            edge_box.clamp(Axis::V, walk.plane_bounds);
            let mut surface_box = BoundingBox2::default();
            surface_box.update_bounds(
                [edge_box.xmin, edge_box.ymin],
                [edge_box.xmax, edge_box.ymax],
            );
            face_box.add_box(&surface_box);
            Ok(())
        }
        PlanarEdgeUv::Fallback => {
            fallback_planar_edge(walk, raw_edge, edge_loc, edge_ori, face_box)
        }
    }
}

fn fallback_planar_edge(
    walk: &mut PlanarWalk<'_>,
    raw_edge: &Shape,
    edge_loc: &Location,
    edge_ori: Orientation,
    face_box: &mut BoundingBox2,
) -> Result<(), Failure> {
    let mut located = raw_edge.clone();
    located.set_orientation(edge_ori);
    if *located.location() != *edge_loc {
        located.set_location(edge_loc, false)?;
    }
    let edge = topods::edge(&located)?;
    add_uv_bounds_of_edge_on_surface(
        &edge,
        walk.surface,
        walk.surface_loc,
        Orientation::Forward,
        &mut walk.clamp_ctx,
        face_box,
    )
}

fn try_direct_planar_line_uv(
    raw_edge: &Shape,
    edge_loc: &Location,
    walk: &PlanarWalk<'_>,
) -> Result<PlanarEdgeUv, Failure> {
    let tedge = edge_tshape(raw_edge, "BRep_Tool::CurveOnSurface")?;
    let fields = tedge.fields.read();
    let Some(c3d) = single_unstored_c3d(&fields.curves) else {
        return Ok(if has_any_rep(&fields.curves) {
            PlanarEdgeUv::Fallback
        } else {
            PlanarEdgeUv::Empty
        });
    };
    project_unstored_c3d(c3d, edge_loc, walk)
}

fn has_any_rep(curves: &[Handle<dyn BRepCurveRepresentation>]) -> bool {
    curves.iter().any(|rep| !rep.is_null())
}

fn single_unstored_c3d(curves: &[Handle<dyn BRepCurveRepresentation>]) -> Option<&BRepCurve3D> {
    let c3d_type = <BRepCurve3D as RuntimeTyped>::static_type();
    let mut first_c3d = None;
    for rep in curves {
        let r = rep.get()?;
        if !std::ptr::eq(r.dynamic_type(), c3d_type) {
            return None;
        }
        if first_c3d.is_none() {
            first_c3d = project_concrete::<BRepCurve3D>(r);
        }
    }
    first_c3d
}

fn project_unstored_c3d(
    c3d: &BRepCurve3D,
    edge_loc: &Location,
    walk: &PlanarWalk<'_>,
) -> Result<PlanarEdgeUv, Failure> {
    let curve = c3d.curve.read();
    if curve.is_null() {
        return Ok(PlanarEdgeUv::Empty);
    }
    let Some(geom_line) = curve.downcast_ref::<GeomLine>() else {
        return Ok(PlanarEdgeUv::Fallback);
    };
    let (first, last) = c3d.gcurve.range();
    if !is_valid_line_trim(first, last) {
        return Ok(PlanarEdgeUv::Empty);
    }
    let rep_loc = c3d.gcurve.representation.location.read();
    let Some(framed_line) =
        frame_line_on_plane(geom_line.lin(), edge_loc, &rep_loc, walk.surface_loc)?
    else {
        return Ok(PlanarEdgeUv::Fallback);
    };
    let Some(lin2d) = project_parallel_lin_on_plane(framed_line, walk.plane_ref)? else {
        return Ok(PlanarEdgeUv::Fallback);
    };
    let curve_box = Line2d::lin_box(&lin2d, first, last, 0.0)?;
    let [xmin, ymin, xmax, ymax] = if curve_box.is_void() {
        [0.0; 4]
    } else {
        curve_box.get()?
    };
    Ok(PlanarEdgeUv::Direct(EdgeBox::new(xmin, ymin, xmax, ymax)))
}

#[inline]
fn is_valid_line_trim(first: f64, last: f64) -> bool {
    let (lo, hi) = (first.min(last), first.max(last));
    if lo.partial_cmp(&hi) != Some(std::cmp::Ordering::Less) {
        return false;
    }
    let lim = precision::infinite() + precision::p_confusion();
    lo >= -lim && hi <= lim
}

fn frame_line_on_plane(
    line: Line3,
    edge_loc: &Location,
    rep_loc: &Location,
    surface_loc: &Location,
) -> Result<Option<Line3>, Failure> {
    if edge_loc.is_identity() && rep_loc.is_identity() && surface_loc.is_identity() {
        return Ok(Some(line));
    }
    let full = match compose_loc(edge_loc, rep_loc)? {
        Some(composed) => composed,
        None => child_or_parent_loc(edge_loc, rep_loc).clone(),
    };
    let relative = full.predivided(surface_loc)?;
    if relative.is_identity() {
        return Ok(Some(line));
    }
    let trsf = relative.transformation();
    if (trsf.scale_factor() - 1.0).abs() > Location::scale_prec() {
        return Ok(None);
    }
    Ok(Some(line.transformed(trsf)))
}
