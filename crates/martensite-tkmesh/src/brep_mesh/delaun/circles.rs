use super::BRepMeshDelaun;
use crate::brep_mesh::vertex_tool::inspector::read_vertex_from_array;
use martensite_tkernel::standard::Failure;
use martensite_tkmath::{
    bnd::BoundingBox2,
    gp::{Point2, Xy},
};

impl BRepMeshDelaun {
    /// Fill circumcircles from all existing elements; `triangulator.init_circles_tool(8,8)?`.
    pub fn init_circles_tool(&mut self, u: i32, v: i32) -> Result<(), Failure> {
        let bounds = self.node_bounds()?;
        self.initialize_circle_bounds(&bounds, u, v)?;
        let mesh = self.mesh.clone();
        let mesh_ref = mesh.get().ok_or_else(|| {
            Failure::with_type(
                "Standard_NullObject",
                "BRepMesh_Delaun mesh=null; expected an existing mesh",
                "",
            )
        })?;
        for index in mesh_ref.elements_of_domain().iter() {
            let (_, points, _) = mesh_ref.element_points_and_movabilities(index)?;
            self.circles.bind_points(index, &points)?;
        }
        Ok(())
    }

    fn node_bounds(&self) -> Result<BoundingBox2, Failure> {
        let mesh = self.mesh_ref()?;
        let nb_nodes = mesh.nb_nodes();
        let mut bounds = BoundingBox2::default();
        mesh.with_nodes_read(|vertices| -> Result<(), Failure> {
            for index in 1..=nb_nodes {
                let coord = *read_vertex_from_array(vertices, index)?.coord();
                bounds.add_point(Point2::from(coord));
            }
            Ok(())
        })?;
        bounds.enlarge(martensite_tkernel::precision::p_confusion());
        Ok(bounds)
    }

    pub(super) fn initialize_circle_bounds(
        &mut self,
        bounds: &BoundingBox2,
        u: i32,
        v: i32,
    ) -> Result<(), Failure> {
        let [min_x, min_y, max_x, max_y] = bounds.get()?;
        let nb_nodes = self.mesh_ref()?.nb_nodes();
        let (min_u, min_v) = target_circle_cells(nb_nodes, max_x - min_x, max_y - min_y);
        self.circles
            .set_min_max_size(Xy::new(min_x, min_y), Xy::new(max_x, max_y));
        self.circles.set_cell_sizes(
            (max_x - min_x) / f64::from(u.max(min_u)),
            (max_y - min_y) / f64::from(v.max(min_v)),
        )?;
        self.initialized_circles = true;
        Ok(())
    }

    pub(super) fn ensure_circle_grid_for_insertion(
        &mut self,
        indices: &[i32],
    ) -> Result<(), Failure> {
        if !self.initialized_circles || indices.is_empty() {
            return Ok(());
        }
        let nb_nodes = self.mesh_ref()?.nb_nodes();
        if nb_nodes <= 100 {
            return Ok(());
        }
        let [ix0, iy0, ix1, iy1] = self.insertion_bounds(indices)?.get()?;
        let (cur_min, cur_max) = self.circles.face_bounds();
        let min = Xy::new(cur_min.x().min(ix0), cur_min.y().min(iy0));
        let max = Xy::new(cur_max.x().max(ix1), cur_max.y().max(iy1));
        self.regrid_if_coarse(nb_nodes, (cur_min, cur_max), (min, max))
    }

    fn regrid_if_coarse(
        &mut self,
        nb_nodes: i32,
        cur: (Xy, Xy),
        (min, max): (Xy, Xy),
    ) -> Result<(), Failure> {
        let (dx, dy) = (max.x() - min.x(), max.y() - min.y());
        let (tu, tv) = target_circle_cells(nb_nodes, dx, dy);
        let (sx, sy) = self.circles.cell_sizes();
        let cur_cells = current_cell_estimate(dx, dy, sx, sy);
        let finer = (tu as usize) * (tv as usize) > cur_cells * 2;
        if bounds_grew(cur, (min, max)) || finer {
            self.circles
                .regrid(min, max, dx / f64::from(tu), dy / f64::from(tv))?;
        }
        Ok(())
    }
}

fn bounds_grew((cur_min, cur_max): (Xy, Xy), (min, max): (Xy, Xy)) -> bool {
    min.x() < cur_min.x() || min.y() < cur_min.y() || max.x() > cur_max.x() || max.y() > cur_max.y()
}

fn current_cell_estimate(dx: f64, dy: f64, sx: f64, sy: f64) -> usize {
    if !(sx > 0.0 && sy > 0.0) {
        return 0;
    }
    let cu = (dx / sx).ceil().max(1.0) as usize;
    let cv = (dy / sy).ceil().max(1.0) as usize;
    cu.saturating_mul(cv)
}

fn target_circle_cells(nb_nodes: i32, dx: f64, dy: f64) -> (i32, i32) {
    if nb_nodes <= 100 {
        return (2, 2);
    }
    let target_total = (2.0 * f64::from(nb_nodes)).clamp(25.0, 200_000.0);
    let aspect = (dx.max(1e-12) / dy.max(1e-12)).clamp(1.0 / 256.0, 256.0);
    let cells_u = ((target_total * aspect).sqrt().round() as i32).clamp(5, 500);
    let cells_v = ((target_total / aspect).sqrt().round() as i32).clamp(5, 500);
    (cells_u, cells_v)
}
