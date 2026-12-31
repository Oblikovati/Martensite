use martensite_tkbrep::{
    brep::{
        BRepBuilder, BRepCurveRepresentation, BRepGCurve, BRepTool,
        access::{edge_tshape, vertex_tshape},
    },
    topexp::Explorer,
    topods::{Edge, Shape, ShapeIterator, Vertex},
    toptools::IndexedMapOfShape,
};
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg3d::{
    geom::GeomCurve,
    top_abs::{Orientation, ShapeEnum},
};
use martensite_tkmath::{gp::Point3, toploc::Location};
struct VertexCorrection<'a> {
    vertex: &'a Vertex,
    point: Point3,
    squared_tolerance: f64,
    margin: f64,
    maximum: f64,
    avoided: &'a IndexedMapOfShape,
}
/// Correct vertex discrepancies on spatial curve representations; `correct_point_on_curve(&shape,&avoided,0.1,false)?`.
pub fn correct_point_on_curve(
    shape: &Shape,
    avoided: &IndexedMapOfShape,
    maximum: f64,
    _run_parallel: bool,
) -> Result<(), Failure> {
    let mut seen = martensite_tkbrep::toptools::MapOfShape::default();
    for shape in Explorer::new(shape, ShapeEnum::Edge, ShapeEnum::Shape)? {
        if seen.add(shape.clone()) {
            check_edge(&Edge::unchecked(shape), avoided, maximum)?;
        }
    }
    Ok(())
}
fn check_edge(edge: &Edge, avoided: &IndexedMapOfShape, maximum: f64) -> Result<(), Failure> {
    if !avoided.is_empty() && ShapeIterator::new(edge, true, true).all(|v| avoided.contains(&v)) {
        return Ok(());
    }
    let mut edge = edge.clone();
    edge.set_orientation(Orientation::Forward);
    let tedge = edge_tshape(&edge, "CorrectPointOnCurve")?;
    let edge_tol = tedge.tolerance();
    tedge.with_curves(|curves| -> Result<(), Failure> {
        for shape in ShapeIterator::new(&edge, true, true) {
            if !avoided.is_empty() && avoided.contains(&shape) {
                continue;
            }
            let vertex = Vertex::unchecked(shape);
            let correction = VertexCorrection::new(&vertex, edge_tol, maximum, avoided)?;
            for curve in curves {
                correction.check_representation(curve, edge.location())?;
            }
        }
        Ok(())
    })
}
impl<'a> VertexCorrection<'a> {
    fn new(
        vertex: &'a Vertex,
        edge_tolerance: f64,
        maximum: f64,
        avoided: &'a IndexedMapOfShape,
    ) -> Result<Self, Failure> {
        let tolerance = BRepTool::vertex_tolerance(vertex)?;
        let tolerance = if tolerance < edge_tolerance {
            edge_tolerance
        } else {
            tolerance
        };
        Ok(Self {
            vertex,
            point: vertex_tshape(vertex, "CorrectPointOnCurve")?.pnt(),
            squared_tolerance: tolerance * tolerance,
            margin: 0.1 * tolerance,
            maximum,
            avoided,
        })
    }
    fn check_representation(
        &self,
        representation: &Handle<dyn BRepCurveRepresentation>,
        edge_location: &Location,
    ) -> Result<(), Failure> {
        if !representation.is_curve3d() {
            return Ok(());
        }
        let curve = representation.curve3d()?;
        if curve.is_null() {
            return Ok(());
        }
        let relative = edge_location
            .multiplied(&representation.location())?
            .predivided(self.vertex.location())?;
        self.check_stored_points(&curve, &relative)?;
        let parametric: Handle<dyn BRepGCurve> = representation.cast();
        let parameter = match self.vertex.orientation() {
            Orientation::Forward => parametric.first(),
            Orientation::Reversed => parametric.last(),
            _ => return Ok(()),
        };
        self.check_parameter(&curve, &relative, parameter)
    }
    fn check_stored_points(
        &self,
        curve: &Handle<dyn GeomCurve>,
        relative: &Location,
    ) -> Result<(), Failure> {
        let mut max_needed: Option<f64> = None;
        vertex_tshape(self.vertex, "CorrectPointOnCurve")?.with_points(|points| {
            for point in points {
                if point.is_point_on_curve_at(curve, relative)
                    && let Some(needed) =
                        self.needed_tolerance(curve, relative, point.parameter())?
                {
                    max_needed = Some(max_needed.map_or(needed, |cur| cur.max(needed)));
                }
            }
            Ok::<_, Failure>(())
        })?;
        // Update vertex tolerance only after releasing the `with_points` read lock.
        if let Some(needed) = max_needed {
            BRepBuilder::default().update_vertex_tolerance(self.vertex, needed)?;
        }
        Ok(())
    }
    fn needed_tolerance(
        &self,
        curve: &Handle<dyn GeomCurve>,
        relative: &Location,
        parameter: f64,
    ) -> Result<Option<f64>, Failure> {
        let point = curve
            .value(parameter)?
            .transformed(relative.transformation());
        let squared = self.point.square_distance(&point);
        if squared <= self.squared_tolerance {
            return Ok(None);
        }
        let needed = squared.sqrt() + self.margin;
        Ok((needed < self.maximum && !self.avoided.contains(self.vertex)).then_some(needed))
    }
    fn check_parameter(
        &self,
        curve: &Handle<dyn GeomCurve>,
        relative: &Location,
        parameter: f64,
    ) -> Result<(), Failure> {
        if let Some(needed) = self.needed_tolerance(curve, relative, parameter)? {
            BRepBuilder::default().update_vertex_tolerance(self.vertex, needed)?;
        }
        Ok(())
    }
}
