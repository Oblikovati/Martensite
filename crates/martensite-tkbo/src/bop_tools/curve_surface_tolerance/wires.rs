use super::wire_intersection::intersection_distance;
use martensite_tkbrep::{
    brep::{BRepBuilder, BRepTool},
    topexp,
    topods::{Edge, Face, Shape, Vertex},
    toptools::{IndexedDataMapOfShapeListOfShape, IndexedMapOfShape},
};
use martensite_tkernel::{
    ncollection::List,
    standard::{Failure, Handle},
};
use martensite_tkg2d::geom2d_adaptor::Geom2dAdaptorCurve;
use martensite_tkg3d::{
    geom::GeomSurface,
    top_abs::{Orientation, ShapeEnum},
};
use martensite_tkmath::{gp::Point3, toploc::Location};

pub(super) struct EdgeSample {
    pub edge: Edge,
    pub parameter: f64,
    pub closed: bool,
    pub adaptor: Geom2dAdaptorCurve,
    pub range: (f64, f64),
}

pub(super) fn correct_wires(face: &Face, avoided: &IndexedMapOfShape) -> Result<(), Failure> {
    let updates = compute_face_wire_updates(face, avoided)?;
    apply_face_wire_updates(&updates, avoided)
}

pub(super) fn apply_face_wire_updates(
    updates: &[(Vertex, f64)],
    avoided: &IndexedMapOfShape,
) -> Result<(), Failure> {
    for (vertex, needed) in updates {
        let current = BRepTool::vertex_tolerance(vertex)?;
        if *needed > current && !avoided.contains(vertex) {
            BRepBuilder::default().update_vertex_tolerance(vertex, *needed)?;
        }
    }
    Ok(())
}

pub(super) fn compute_face_wire_updates(
    face: &Face,
    avoided: &IndexedMapOfShape,
) -> Result<Vec<(Vertex, f64)>, Failure> {
    let mut forward = face.clone();
    forward.set_orientation(Orientation::Forward);
    let (raw_surface, face_loc) = BRepTool::surface_with_location(face)?;
    let mut moved_surface: Option<Handle<dyn GeomSurface>> = None;
    let mut adjacent = IndexedDataMapOfShapeListOfShape::default();
    topexp::map_shapes_and_unique_ancestors(
        &forward,
        ShapeEnum::Vertex,
        ShapeEnum::Edge,
        &mut adjacent,
        true,
    )?;
    let mut updates = Vec::new();
    let mut lengths = Vec::new();
    for index in 1..=adjacent.extent() {
        let vertex = Vertex::unchecked(adjacent.find_key(index)?.clone());
        if !avoided.is_empty() && avoided.contains(&vertex) {
            continue;
        }
        let edges = adjacent.find_from_index(index)?;
        if edges.extent() <= 1 {
            if let Some(needed) =
                single_edge_vertex_update(&vertex, &forward, &raw_surface, &face_loc, edges)?
            {
                updates.push((vertex, needed));
            }
            continue;
        }
        let surface = match moved_surface.as_ref() {
            Some(s) => s,
            None => {
                let s = if face_loc.is_identity() {
                    raw_surface.clone()
                } else {
                    BRepTool::surface(face)?
                };
                moved_surface.insert(s)
            }
        };
        if let Some(needed) =
            multi_edge_vertex_update(&vertex, &forward, surface, edges, &mut lengths)?
        {
            updates.push((vertex, needed));
        }
    }
    Ok(updates)
}

fn single_edge_vertex_update(
    vertex: &Vertex,
    face: &Face,
    raw_surface: &Handle<dyn GeomSurface>,
    face_loc: &Location,
    edges: &List<Shape>,
) -> Result<Option<f64>, Failure> {
    let Some(first) = edges.first() else {
        return Ok(None);
    };
    let edge = Edge::unchecked(first.clone());
    let found = BRepTool::curve_on_surface(&edge, raw_surface, face_loc)?;
    if found.pcurve.is_null() {
        let _ = face;
        return Ok(None);
    }
    let parameter = BRepTool::parameter(vertex, &edge)?;
    let uv = found.pcurve.value(parameter)?;
    let mut pt_on_surf = raw_surface.value(uv.x(), uv.y())?;
    if !face_loc.is_identity() {
        pt_on_surf.transform(face_loc.transformation());
    }
    let point = BRepTool::pnt(vertex)?;
    let tolerance = BRepTool::vertex_tolerance(vertex)?;
    let dist_sq = point.square_distance(&pt_on_surf);
    if dist_sq > tolerance * tolerance {
        return Ok(Some(1.01 * dist_sq.sqrt()));
    }
    Ok(None)
}

fn multi_edge_vertex_update(
    vertex: &Vertex,
    face: &Face,
    surface: &Handle<dyn GeomSurface>,
    edges: &List<Shape>,
    lengths: &mut Vec<(Shape, f64)>,
) -> Result<Option<f64>, Failure> {
    let point = BRepTool::pnt(vertex)?;
    let tolerance = BRepTool::vertex_tolerance(vertex)?;
    let (samples, mut maximum) = sample_edges(vertex, face, surface, edges, point)?;
    for (index, first) in samples.iter().enumerate() {
        for second in &samples[index + 1..] {
            let distance = intersection_distance(vertex, surface, first, second, lengths)?;
            if distance > maximum {
                maximum = distance;
            }
        }
    }
    if maximum > tolerance * tolerance {
        return Ok(Some(1.01 * maximum.sqrt()));
    }
    Ok(None)
}

fn sample_edges(
    vertex: &Vertex,
    face: &Face,
    surface: &Handle<dyn GeomSurface>,
    edges: &List<Shape>,
    point: Point3,
) -> Result<(Vec<EdgeSample>, f64), Failure> {
    let mut samples = Vec::new();
    let mut maximum = -1.;
    for shape in edges.iter() {
        let edge = Edge::unchecked(shape.clone());
        let found = BRepTool::curve_on_face(&edge, face)?;
        if found.pcurve.is_null() {
            continue;
        }
        let parameter = BRepTool::parameter(vertex, &edge)?;
        let (first, last) = topexp::vertices(&edge, false);
        let uv = found.pcurve.value(parameter)?;
        let distance = point.square_distance(&surface.value(uv.x(), uv.y())?);
        if distance > maximum {
            maximum = distance;
        }
        samples.push(EdgeSample {
            edge,
            parameter,
            closed: first.is_same(&last),
            adaptor: Geom2dAdaptorCurve::with_curve(&found.pcurve)?,
            range: (found.first, found.last),
        });
    }
    Ok((samples, maximum))
}
