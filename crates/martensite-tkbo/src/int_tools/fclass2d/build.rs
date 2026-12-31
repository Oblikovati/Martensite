use super::edge::SurfaceEval;
use super::polygon::WirePolygon;
use super::*;
use martensite_tkbrep::topods::ShapeIterator;
use martensite_tkg2d::geom2d::Geom2dCircle;
use std::f64::consts::PI;

impl FClass2d {
    pub(super) fn sample_wires(&mut self) -> Result<(), Failure> {
        let eval = SurfaceEval::for_face(&self.face)?;
        let mut explorer = Explorer::new(&self.face, ShapeEnum::Wire, ShapeEnum::Shape)?;
        let mut bad = false;
        while explorer.more() {
            let wire = Wire::unchecked(explorer.current().clone());
            let Some(mut polygon) = WirePolygon::sample(self, &wire, &eval, bad)? else {
                return Ok(());
            };
            bad = self.add_polygon(&wire, &mut polygon)? || bad;
            explorer.next()?;
        }
        if bad && !self.classifiers.is_empty() {
            self.orientations[0] = -1;
        }
        Ok(())
    }

    pub(super) fn sample_wires_role_only(&mut self) -> Result<(), Failure> {
        let eval = SurfaceEval::for_face(&self.face)?;
        let mut explorer = Explorer::new(&self.face, ShapeEnum::Wire, ShapeEnum::Shape)?;
        let mut bad = false;
        while explorer.more() {
            let wire = Wire::unchecked(explorer.current().clone());
            let Some(mut polygon) = WirePolygon::sample(self, &wire, &eval, bad)? else {
                return Ok(());
            };
            if polygon.edges_left != 0 {
                bad = true;
            } else if polygon.not_empty {
                if polygon.points.len() <= 3 {
                    bad = true;
                } else {
                    let area = polygon.refine(&wire, &self.face)?;
                    if area.abs() < precision::square_confusion() {
                        bad = true;
                    } else {
                        self.is_hole = area.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater);
                    }
                }
            }
            explorer.next()?;
        }
        Ok(())
    }

    fn add_polygon(&mut self, wire: &Wire, p: &mut WirePolygon) -> Result<bool, Failure> {
        if p.edges_left != 0 {
            self.push_classifier(&[Point2::default(); 2], p.deflection);
            self.orientations.push(-1);
            return Ok(true);
        }
        if !p.not_empty {
            return Ok(false);
        }
        if p.points.len() <= 3 {
            self.push_classifier(&[], p.deflection);
            self.orientations.push(-1);
            return Ok(true);
        }
        self.add_refined_polygon(wire, p)
    }

    fn add_refined_polygon(&mut self, wire: &Wire, p: &mut WirePolygon) -> Result<bool, Failure> {
        let area = p.refine(wire, &self.face)?;
        let deflection = [
            std_max(p.deflection[0], self.tolerance),
            std_max(p.deflection[1], self.tolerance),
        ];
        self.push_classifier(&p.points, deflection);
        if area.abs() < precision::square_confusion() {
            self.orientations.push(-1);
            return Ok(true);
        }
        self.is_hole = area.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater);
        self.orientations.push(if area > 0.0 { 1 } else { 0 });
        Ok(false)
    }

    fn push_classifier(&mut self, points: &[Point2], deflection: [f64; 2]) {
        let array = Array1::from_shared(points, 1);
        let b = self.bounds;
        self.classifiers.push(Class2d::from_array(
            &array,
            deflection[0],
            deflection[1],
            b[0],
            b[2],
            b[1],
            b[3],
        ));
    }

    pub(super) fn grow_bounds(&mut self, p: Point2) {
        for (axis, value) in [p.x(), p.y()].into_iter().enumerate() {
            if value < self.bounds[axis * 2] {
                self.bounds[axis * 2] = value;
            }
            if value > self.bounds[axis * 2 + 1] {
                self.bounds[axis * 2 + 1] = value;
            }
        }
    }
}

/// Exact O(1) hole test for a single-wire closed full-turn `Geom2dCircle` on a plane.
pub(super) fn fast_planar_circle_is_hole(face: &Face) -> Result<Option<bool>, Failure> {
    let forward = Face::unchecked(face.oriented(Orientation::Forward));
    let eval = SurfaceEval::for_face(&forward)?;
    if eval.plane.is_none() || eval.location.transformation().scale_factor() == 0.0 {
        return Ok(None);
    }
    let Some(wire) = single_child(&forward, ShapeEnum::Wire)? else {
        return Ok(None);
    };
    let Some(edge_shape) = single_child(&wire, ShapeEnum::Edge)? else {
        return Ok(None);
    };
    let edge = Edge::unchecked(edge_shape);
    if !boundary_edge(&edge)
        || BRepTool::degenerated(&edge)?
        || BRepTool::is_closed_on_face(&edge, &forward)?
    {
        return Ok(None);
    }
    let (va, vb) = topexp::vertices(&edge, false);
    if va.is_null() || vb.is_null() || !va.is_same(&vb) {
        return Ok(None);
    }
    let found = BRepTool::curve_on_surface(&edge, &eval.surface, &eval.location)?;
    let Some(circle_curve) = found.pcurve.downcast_ref::<Geom2dCircle>() else {
        return Ok(None);
    };
    let circle = circle_curve.circ2d()?;
    let span = (found.last - found.first).abs();
    if circle.radius() <= 1.0e-4 || (span - 2.0 * PI).abs() > 1.0e-7 {
        return Ok(None);
    }
    let p0 = eval.point_at(martensite_tkmath::elclib::value(found.first, &circle))?;
    let pm = eval.point_at(martensite_tkmath::elclib::value(
        0.5 * (found.first + found.last),
        &circle,
    ))?;
    if p0.square_distance(&pm) <= 0.25 * precision::square_confusion() {
        return Ok(None);
    }
    let edge_forward = edge.orientation() == Orientation::Forward;
    let is_ccw = circle.is_direct() == (edge_forward == (found.last > found.first));
    Ok(Some(!is_ccw))
}

fn single_child(
    parent: &martensite_tkbrep::topods::Shape,
    expected: ShapeEnum,
) -> Result<Option<martensite_tkbrep::topods::Shape>, Failure> {
    let mut iter = ShapeIterator::new(parent, true, true);
    let Ok(first) = iter.value() else {
        return Ok(None);
    };
    let child = first.clone();
    iter.next();
    if iter.more() || child.shape_type()? != expected {
        return Ok(None);
    }
    Ok(Some(child))
}
