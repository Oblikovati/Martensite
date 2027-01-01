//! `BRepExtrema_DistShapeShape::Perform`: the inner-solid treatment, then the nine
//! map-to-map distance steps.
use super::tasks::MapPair;
use super::{BRepExtremaDistShapeShape, ShapeMaps};
use crate::brep_bnd_lib::BRepBndLib;
use martensite_tkbrep::brep::BRepTool;
use martensite_tkbrep::topods;
use martensite_tkbrep::toptools::IndexedMapOfShape;
use martensite_tkernel::message::{ProgressRange, ProgressScope};
use martensite_tkernel::standard::Failure;
use martensite_tkg3d::top_abs::ShapeEnum;
use martensite_tkmath::bnd::BoundingBox3;

/// `BoxCalculation(Map, SBox)`: the box of each shape of the map (with triangulations).
fn box_calculation(map: &IndexedMapOfShape) -> Result<Vec<BoundingBox3>, Failure> {
    let mut boxes: Vec<BoundingBox3> = Vec::with_capacity(map.extent());
    for i in 1..=map.extent() {
        let mut bounds = BoundingBox3::default();
        BRepBndLib::add(map.find_key(i)?, &mut bounds, true)?;
        boxes.push(bounds);
    }
    Ok(boxes)
}

impl ShapeMaps {
    /// The boxes of the three maps (`myBV1`, `myBE1`, `myBF1`). An empty map keeps its
    /// former boxes: natively the array is resized only for a non-empty map.
    fn rebuild_boxes(&mut self) -> Result<(), Failure> {
        if !self.vertices.is_empty() {
            self.vertex_boxes = box_calculation(&self.vertices)?;
        }
        if !self.edges.is_empty() {
            self.edge_boxes = box_calculation(&self.edges)?;
        }
        if !self.faces.is_empty() {
            self.face_boxes = box_calculation(&self.faces)?;
        }
        Ok(())
    }
}

/// True for a solid or a compound of solids (the shapes of the inner treatment).
fn is_solid(shape: &topods::Shape) -> Result<bool, Failure> {
    Ok(matches!(
        shape.shape_type()?,
        ShapeEnum::Solid | ShapeEnum::CompSolid
    ))
}

impl BRepExtremaDistShapeShape {
    /// `Perform(theRange)`: the minimum distance and its solutions; returns `IsDone()`.
    /// False without computing for a null shape and when the progress is stopped.
    ///
    /// A solid treatment first looks for a vertex of the other shape inside a solid
    /// (distance 0, an inner solution); otherwise the boxes are rebuilt for newly loaded
    /// shapes, the reference is the distance of the first vertices (1e30 without), and
    /// the vertex-vertex, vertex-edge, edge-vertex, vertex-face, face-vertex, edge-edge,
    /// edge-face, face-edge and (unless the reference is within the deflection of 0)
    /// face-face steps lower it. Then the solutions farther than the reference plus the
    /// deflection are removed, skipping the solution after each removed one, as
    /// natively. `dist.perform(&ProgressRange::default())?`.
    pub fn perform(&mut self, range: &ProgressRange<'_>) -> Result<bool, Failure> {
        self.reset_output();
        if self.my_shape1.is_null() || self.my_shape2.is_null() {
            return Ok(false);
        }
        let solids = (is_solid(&self.my_shape1)?, is_solid(&self.my_shape2)?);
        let root_steps: i32 = 9 + i32::from(solids.0) + i32::from(solids.1);
        let root_scope = ProgressScope::with_literal(
            range,
            "calculating distance",
            f64::from(root_steps),
            false,
        );
        if !self.run_solid_checks(solids, &root_scope)? {
            return Ok(false);
        }
        if !self.out.inner_sol {
            self.search_distance(&root_scope)?;
        }
        Ok(self.out.is_done)
    }

    fn reset_output(&mut self) {
        self.out.is_done = false;
        self.out.inner_sol = false;
        self.out.shape1.clear();
        self.out.shape2.clear();
    }

    fn run_solid_checks(
        &mut self,
        (is_solid1, is_solid2): (bool, bool),
        root_scope: &ProgressScope<'_>,
    ) -> Result<bool, Failure> {
        let multi = self.my_is_multi_thread;
        if is_solid1
            && !self.out.solid_treatment(
                &self.my_shape1,
                &self.maps2.vertices,
                multi,
                &root_scope.next(1.0),
            )?
        {
            return Ok(false);
        }
        if is_solid2
            && !self.out.inner_sol
            && !self.out.solid_treatment(
                &self.my_shape2,
                &self.maps1.vertices,
                multi,
                &root_scope.next(1.0),
            )?
        {
            return Ok(false);
        }
        Ok(true)
    }

    /// The part of `Perform` without an inner solution: boxes, reference distance, the
    /// map-to-map steps and the final filter; false (not done) when stopped.
    fn search_distance(&mut self, root_scope: &ProgressScope<'_>) -> Result<(), Failure> {
        self.ensure_boxes_initialized()?;
        self.out.dist_ref = self.initial_distance()?;
        let opts = (self.my_eps, self.my_is_multi_thread);
        let verts = (&self.maps1.vertices, &self.maps2.vertices);
        if !self
            .out
            .distance_vert_vert(verts, opts, &root_scope.next(1.0))?
        {
            return Ok(());
        }
        if !Self::run_map_steps(&mut self.out, (&self.maps1, &self.maps2), opts, root_scope)? {
            return Ok(());
        }
        self.remove_far_solutions();
        self.out.is_done = !self.out.shape1.is_empty();
        Ok(())
    }

    fn ensure_boxes_initialized(&mut self) -> Result<(), Failure> {
        if !self.my_is_init_s1 {
            self.maps1.rebuild_boxes()?;
            self.my_is_init_s1 = true;
        }
        if !self.my_is_init_s2 {
            self.maps2.rebuild_boxes()?;
            self.my_is_init_s2 = true;
        }
        Ok(())
    }

    fn run_map_steps(
        out: &mut super::DistOutput,
        (maps1, maps2): (&ShapeMaps, &ShapeMaps),
        opts: (f64, bool),
        root_scope: &ProgressScope<'_>,
    ) -> Result<bool, Failure> {
        for step in primary_map_pairs(maps1, maps2) {
            if !out.distance_map_map(&step, opts, &root_scope.next(1.0))? {
                return Ok(false);
            }
        }
        if out.dist_ref.abs() <= opts.0 {
            return Ok(true);
        }
        out.distance_map_map(
            &MapPair::faces_faces(maps1, maps2),
            opts,
            &root_scope.next(1.0),
        )
    }

    /// `DistanceInitiale` of the first vertices of both shapes, or 1e30 when a shape
    /// has no vertex.
    fn initial_distance(&self) -> Result<f64, Failure> {
        if self.maps1.vertices.is_empty() || self.maps2.vertices.is_empty() {
            return Ok(1.0e30);
        }
        let v1 = topods::vertex(self.maps1.vertices.find_key(1)?)?;
        let v2 = topods::vertex(self.maps2.vertices.find_key(1)?)?;
        Ok(BRepTool::pnt(&v1)?.distance(&BRepTool::pnt(&v2)?))
    }

    /// The final filter of `Perform` (Sergey KHROMOV, 2001): each solution farther than
    /// the reference plus the deflection is removed from both lists; the index still
    /// advances after a removal, so the solution that moves into its place is not
    /// checked (native quirk).
    fn remove_far_solutions(&mut self) {
        let mut i: usize = 0;
        while i < self.out.shape1.len() {
            if self.out.shape1[i].dist() > self.out.dist_ref + self.my_eps {
                self.out.shape1.remove(i);
                self.out.shape2.remove(i);
            }
            i += 1;
        }
    }
}

fn primary_map_pairs<'a>(maps1: &'a ShapeMaps, maps2: &'a ShapeMaps) -> [MapPair<'a>; 7] {
    [
        MapPair::vertices_edges(maps1, maps2),
        MapPair::edges_vertices(maps1, maps2),
        MapPair::vertices_faces(maps1, maps2),
        MapPair::faces_vertices(maps1, maps2),
        MapPair::edges_edges(maps1, maps2),
        MapPair::edges_faces(maps1, maps2),
        MapPair::faces_edges(maps1, maps2),
    ]
}
