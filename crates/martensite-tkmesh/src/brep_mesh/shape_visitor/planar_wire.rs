//! Fast head-to-tail order verification for unstored planar wire loops.
use martensite_tkbrep::{
    brep::BRepTool,
    topods::{self, Edge, Face, ShapeIterator, Wire},
};
use martensite_tkernel::{
    precision,
    standard::{Failure, Handle, real::real_small},
};
use martensite_tkg3d::{
    geom::{
        GeomCurve, GeomElementarySurface, GeomPlane, GeomRectangularTrimmedSurface, GeomSurface,
        GeomTrimmedCurve,
    },
    top_abs::{Orientation, ShapeEnum},
};
use martensite_tkmath::{
    gp::{Axis3, Point2, Point3},
    toploc::Location,
};

pub(super) type OrderedPlanarEdges = ([Option<Edge>; 8], usize);

pub(super) fn collect_ordered_planar_edges(
    wire: &Wire,
    face: &Face,
) -> Result<Option<OrderedPlanarEdges>, Failure> {
    let (surface, face_loc) = BRepTool::surface_with_location(face)?;
    let Some(plane) = plane_axis(&surface) else {
        return Ok(None);
    };
    let Some((edges, count)) = collect_direct_wire_edges(wire)? else {
        return Ok(None);
    };
    let mut starts = [Point2::default(); 8];
    let mut ends = [Point2::default(); 8];
    for idx in 0..count {
        let Some(edge) = edges[idx].as_ref() else {
            return Ok(None);
        };
        let Some((uv0, uv1)) = projected_unstored_edge_uv(edge, &plane, &face_loc)? else {
            return Ok(None);
        };
        starts[idx] = uv0;
        ends[idx] = uv1;
    }
    if !is_strictly_ordered_loop(&starts[..count], &ends[..count]) {
        return Ok(None);
    }
    Ok(Some((edges, count)))
}

fn plane_axis(surface: &Handle<dyn GeomSurface>) -> Option<Axis3> {
    let trimmed = surface.downcast::<GeomRectangularTrimmedSurface>();
    let plane = match trimmed.get() {
        Some(view) => view.basis_surface().downcast::<GeomPlane>(),
        None => surface.downcast::<GeomPlane>(),
    };
    plane.get().map(|geom_plane| geom_plane.position())
}

fn collect_direct_wire_edges(wire: &Wire) -> Result<Option<OrderedPlanarEdges>, Failure> {
    if wire.orientation() != Orientation::Forward {
        return Ok(None);
    }
    let mut edges: [Option<Edge>; 8] = Default::default();
    let mut count = 0_usize;
    let mut iter = ShapeIterator::new(wire, true, true);
    while iter.more() {
        let child = iter.value()?;
        if count >= edges.len() || child.shape_type()? != ShapeEnum::Edge {
            return Ok(None);
        }
        let ori = child.orientation();
        if ori != Orientation::Forward && ori != Orientation::Reversed {
            return Ok(None);
        }
        edges[count] = Some(topods::edge(child)?.clone());
        count += 1;
        iter.next();
    }
    Ok((count >= 2).then_some((edges, count)))
}

fn projected_unstored_edge_uv(
    edge: &Edge,
    plane: &Axis3,
    face_loc: &Location,
) -> Result<Option<(Point2, Point2)>, Failure> {
    if !BRepTool::first_curve_on_surface(edge)?.pcurve.is_null() {
        return Ok(None);
    }
    let found = BRepTool::curve_with_location(edge)?;
    if !valid_curve_range(&found.curve, found.first, found.last) {
        return Ok(None);
    }
    let Some(curve) = found.curve.get() else {
        return Ok(None);
    };
    let mut p0 = map_to_plane_frame(curve.value(found.first)?, &found.location, face_loc)?;
    let mut p1 = map_to_plane_frame(curve.value(found.last)?, &found.location, face_loc)?;
    if edge.orientation() == Orientation::Reversed {
        std::mem::swap(&mut p0, &mut p1);
    }
    Ok(Some((project_point(p0, plane), project_point(p1, plane))))
}

fn valid_curve_range(curve: &Handle<dyn GeomCurve>, first: f64, last: f64) -> bool {
    if first.partial_cmp(&last) != Some(std::cmp::Ordering::Less) {
        return false;
    }
    let mut basis = curve.clone();
    while let Some(trimmed) = basis.downcast::<GeomTrimmedCurve>().get() {
        basis = trimmed.basis_curve();
    }
    let Some(basis_ref) = basis.get() else {
        return false;
    };
    let tol = precision::p_confusion();
    basis_ref.is_periodic()
        || (basis_ref.first_parameter() - first <= tol && last - basis_ref.last_parameter() <= tol)
}

fn map_to_plane_frame(
    mut point: Point3,
    edge_loc: &Location,
    face_loc: &Location,
) -> Result<Point3, Failure> {
    if !edge_loc.is_identity() {
        point = point.transformed(edge_loc.transformation());
    }
    if !face_loc.is_identity() {
        point = point.transformed(face_loc.transformation().inverted()?);
    }
    Ok(point)
}

fn project_point(point: Point3, plane: &Axis3) -> Point2 {
    let delta = point.xyz() - plane.location().xyz();
    Point2::new(
        delta.dot(plane.x_direction().xyz()),
        delta.dot(plane.y_direction().xyz()),
    )
}

fn is_strictly_ordered_loop(starts: &[Point2], ends: &[Point2]) -> bool {
    let count = starts.len();
    let tol2 = precision::square_confusion();
    for i in 0..count {
        if ends[i].square_distance(starts[(i + 1) % count]) > real_small() {
            return false;
        }
        for other in &starts[(i + 1)..count] {
            if starts[i].square_distance(*other) < tol2 {
                return false;
            }
        }
    }
    true
}
