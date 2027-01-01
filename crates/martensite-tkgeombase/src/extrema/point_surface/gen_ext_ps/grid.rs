// of the implementation at .

//! The sampling grid of GenExtPS: the parameters (from the knots of spline
//! geometry, uniform otherwise), the grid nodes, and the points of the grid edges
//! and cells nearest to the point.
use super::GenExtPS;
use super::grid_distance::{
    GridDistance, build_grid_chords, compute_edge_row, compute_face_row, u_edge_row_slices,
};
use crate::extrema::ElementType;
use crate::extrema::pon::POnSurfParams;
use crate::native_failure::array_failure;
use martensite_tkernel::ncollection::{Array1, Array2};
use martensite_tkernel::precision;
use martensite_tkernel::standard::Failure;
use martensite_tkg3d::adaptor3d::Adaptor3dSurface;
use martensite_tkg3d::geom::GeomCurve;
use martensite_tkg3d::geom_grid_eval::GeomGridEvalSurface;
use martensite_tkmath::geom_abs::{CurveType, SurfaceType};
use martensite_tkmath::gp::Point3;

/// A 1-based array of parameters for GeomGridEval.
pub(super) fn param_array(values: &[f64]) -> Result<Array1<'static, f64>, Failure> {
    let mut array: Array1<'static, f64> = Array1::with_bounds(1, values.len() as i32)
        .map_err(|error| array_failure(error, "Extrema_GenExtPS parameters"))?;
    for (index, value) in values.iter().enumerate() {
        array[index as i32 + 1] = *value;
    }
    Ok(array)
}

/// `n` parameters from `min + (max - min) / n / 200` by the step
/// `(max - min - (max - min) / n / 100) / (n - 1)`, accumulated as natively.
pub(super) fn uniform_params(min: f64, max: f64, n: i32) -> Vec<f64> {
    let mut step: f64 = max - min;
    let mut start: f64 = step / f64::from(n) / 100.;
    step = (step - start) / f64::from(n - 1);
    start = start / 2. + min;
    let mut params: Vec<f64> = Vec::with_capacity(n.max(0) as usize);
    let mut value: f64 = start;
    for _ in 1..=n {
        params.push(value);
        value += step;
    }
    params
}

// `fillParams`: the range ends and `degree` points in each knot span within the
// range (at least PConfusion apart), or None when there are fewer than `sample`.
fn fill_params(
    knots: &[f64],
    degree: i32,
    (par_min, par_max): (f64, f64),
    sample: i32,
) -> Option<Vec<f64>> {
    let conf: f64 = precision::p_confusion();
    let knot = |i: usize| knots[i - 1];
    let mut params: Vec<f64> = vec![par_min];
    let mut prev_par: f64 = par_min;
    let mut i: usize = 1;
    while i < knots.len() && knot(i) < (par_max - conf) {
        if knot(i + 1) < par_min + conf {
            i += 1;
            continue;
        }
        let step: f64 = (knot(i + 1) - knot(i)) / f64::from(degree.max(2));
        for k in 1..=degree {
            let par: f64 = knot(i) + f64::from(k) * step;
            if par > par_max - conf {
                break;
            }
            if par > prev_par + conf {
                params.push(par);
                prev_par = par;
            }
        }
        i += 1;
    }
    params.push(par_max);
    if (params.len() as i32) < sample {
        return None;
    }
    Some(params)
}

// The knots and degree of the basis curve of a swept surface, when it is a spline.
fn basis_curve_knots(surface: &dyn Adaptor3dSurface) -> Result<Option<(Vec<f64>, i32)>, Failure> {
    let curve = surface.basis_curve()?;
    let mut knots: Option<(Vec<f64>, i32)> = None;
    if curve.get_type()? == CurveType::BSplineCurve {
        let bspline = curve.bspline()?;
        knots = Some((bspline.knots().as_slice().to_vec(), bspline.degree()));
    }
    if curve.get_type()? == CurveType::BezierCurve {
        let bezier = curve.bezier()?;
        knots = Some((
            vec![bezier.first_parameter(), bezier.last_parameter()],
            bezier.degree(),
        ));
    }
    Ok(knots)
}

impl GenExtPS<'_> {
    // `fillParams` into the U or the V parameters (kept when there are too few).
    fn fill_direction(&mut self, knots: &[f64], degree: i32, is_u: bool) {
        let filled = if is_u {
            fill_params(knots, degree, (self.umin, self.usup), self.usample)
        } else {
            fill_params(knots, degree, (self.vmin, self.vsup), self.vsample)
        };
        let Some(params) = filled else {
            return;
        };
        if is_u {
            self.u_params = Some(params);
        } else {
            self.v_params = Some(params);
        }
    }

    // `GetGridPoints(theSurf)`: the parameters of spline geometry from its knots and
    // degrees, then the sample counts of the parameters that exist.
    fn get_grid_points(&mut self, surface: &dyn Adaptor3dSurface) -> Result<(), Failure> {
        if !self.fill_spline_params(surface)? {
            return Ok(());
        }
        if let Some(params) = &self.u_params {
            self.usample = params.len() as i32;
        }
        if let Some(params) = &self.v_params {
            self.vsample = params.len() as i32;
        }
        Ok(())
    }

    // The type dispatch of GetGridPoints; false where the retained code returns early.
    fn fill_spline_params(&mut self, surface: &dyn Adaptor3dSurface) -> Result<bool, Failure> {
        match surface.get_type()? {
            SurfaceType::OffsetSurface => {
                let basis = surface.basis_surface()?;
                self.get_grid_points(&*basis)?;
            }
            SurfaceType::BSplineSurface => {
                let bspline = surface.bspline()?;
                self.fill_direction(bspline.u_knots().as_slice(), bspline.u_degree(), true);
                self.fill_direction(bspline.v_knots().as_slice(), bspline.v_degree(), false);
            }
            SurfaceType::BezierSurface => {
                let bezier = surface.bezier()?;
                let (u1, u2, v1, v2) = martensite_tkg3d::geom::GeomSurface::bounds(&*bezier);
                self.fill_direction(&[u1, u2], bezier.u_degree(), true);
                self.fill_direction(&[v1, v2], bezier.v_degree(), false);
            }
            kind @ (SurfaceType::SurfaceOfRevolution | SurfaceType::SurfaceOfExtrusion) => {
                let Some((knots, degree)) = basis_curve_knots(surface)? else {
                    return Ok(false);
                };
                self.fill_direction(&knots, degree, kind != SurfaceType::SurfaceOfRevolution);
            }
            _ => {}
        }
        Ok(true)
    }

    // The first part of BuildGrid: the parameters, the nodes and the array bounds,
    // once until the next Initialize or change of algorithm.
    fn init_grid(&mut self) -> Result<(), Failure> {
        let surface_ref = self.surface_ref()?;
        let surface: &dyn Adaptor3dSurface = surface_ref.get();
        let (u_params, v_params) = self.ensure_grid_params(surface)?;
        self.u_chords.clear();
        self.v_chords.clear();
        self.points
            .resize((0, self.usample + 1), (0, self.vsample + 1))?;
        let grid_points = self.evaluate_init_grid_points(surface, &u_params, &v_params)?;
        if grid_points.is_empty() {
            return Ok(());
        }
        self.populate_grid_nodes(&grid_points, &u_params, &v_params)?;
        self.finish_init_grid()
    }

    fn finish_init_grid(&mut self) -> Result<(), Failure> {
        self.init_grid_storage_and_borders()?;
        let dims = (self.usample, self.vsample);
        build_grid_chords(&self.points, dims, &mut self.u_chords, &mut self.v_chords)?;
        self.init = true;
        Ok(())
    }

    fn ensure_grid_params(
        &mut self,
        surface: &dyn Adaptor3dSurface,
    ) -> Result<(Vec<f64>, Vec<f64>), Failure> {
        self.get_grid_points(surface)?;
        if self.u_params.is_none() {
            self.u_params = Some(uniform_params(self.umin, self.usup, self.usample));
        }
        if self.v_params.is_none() {
            self.v_params = Some(uniform_params(self.vmin, self.vsup, self.vsample));
        }
        Ok((
            self.u_params.clone().unwrap_or_default(),
            self.v_params.clone().unwrap_or_default(),
        ))
    }

    fn evaluate_init_grid_points(
        &self,
        surface: &dyn Adaptor3dSurface,
        u_params: &[f64],
        v_params: &[f64],
    ) -> Result<Array2<'static, Point3>, Failure> {
        if let Some(direct) = &self.direct
            && let Some(grid) = direct.try_evaluate_grid_d0(u_params, v_params)?
        {
            return Ok(grid);
        }
        GeomGridEvalSurface::from_adaptor(surface)?
            .evaluate_grid(&param_array(u_params)?, &param_array(v_params)?)
    }

    fn populate_grid_nodes(
        &mut self,
        grid_points: &Array2<'static, Point3>,
        u_params: &[f64],
        v_params: &[f64],
    ) -> Result<(), Failure> {
        for no_u in 1..=self.usample {
            let u_val = u_params[(no_u - 1) as usize];
            self.populate_grid_node_row(grid_points, no_u, u_val, v_params)?;
        }
        Ok(())
    }

    fn populate_grid_node_row(
        &mut self,
        grid_points: &Array2<'static, Point3>,
        no_u: i32,
        u_val: f64,
        v_params: &[f64],
    ) -> Result<(), Failure> {
        for no_v in 1..=self.vsample {
            let node = *grid_points
                .value(no_u, no_v)
                .map_err(|error| array_failure(error, "NCollection_Array2::Value"))?;
            let mut param = POnSurfParams::new(u_val, v_params[(no_v - 1) as usize], node);
            param.set_element_type(ElementType::Node);
            param.set_indices(no_u, no_v);
            self.points.set_value(no_u, no_v, param)?;
        }
        Ok(())
    }

    fn init_grid_storage_and_borders(&mut self) -> Result<(), Failure> {
        let (us, vs) = (self.usample, self.vsample);
        self.face_pnt_params.resize((0, us), (0, vs))?;
        self.u_edge_pnt_params.resize((1, us - 1), (1, vs))?;
        self.v_edge_pnt_params.resize((1, us), (1, vs - 1))?;
        for no_v in 0..=vs + 1 {
            self.points.change_value(0, no_v)?.set_sqr_distance(-1.);
            self.points
                .change_value(us + 1, no_v)?
                .set_sqr_distance(-1.);
        }
        for no_u in 1..=us {
            self.points.change_value(no_u, 0)?.set_sqr_distance(-1.);
            self.points
                .change_value(no_u, vs + 1)?
                .set_sqr_distance(-1.);
        }
        Ok(())
    }

    fn has_complete_grid_layout(&self) -> bool {
        let (us, vs) = (self.usample, self.vsample);
        if !self.init || us < 2 || vs < 2 {
            return false;
        }
        let (u_len, v_len) = (((us - 1) * vs) as usize, (us * (vs - 1)) as usize);
        self.points.matches_bounds((0, us + 1), (0, vs + 1))
            && self.face_pnt_params.matches_bounds((0, us), (0, vs))
            && self.u_edge_pnt_params.matches_bounds((1, us - 1), (1, vs))
            && self.v_edge_pnt_params.matches_bounds((1, us), (1, vs - 1))
            && self.u_chords.len() == u_len
            && self.v_chords.len() == v_len
    }

    /// `BuildGrid(thePoint)`: the grid, then the distances to its nodes and, for the
    /// minima, the nearest points of its edges and cells.
    pub(super) fn build_grid(&mut self, point: Point3) -> Result<(), Failure> {
        if !self.init {
            self.init_grid()?;
        }
        let complete_layout = self.has_complete_grid_layout();
        if complete_layout {
            self.row_node_distances(point)?;
        } else {
            self.scalar_node_distances(point)?;
        }
        if matches!(
            self.flag,
            crate::extrema::ExtFlag::Min | crate::extrema::ExtFlag::MinMax
        ) {
            self.minimum_grid(point, complete_layout)?;
        }
        Ok(())
    }

    fn minimum_grid(&mut self, point: Point3, complete_layout: bool) -> Result<(), Failure> {
        let surface = self.surface_ref()?;
        let direct = self.direct.clone();
        let distance = GridDistance {
            surface: surface.get(),
            direct: direct.as_deref(),
            point,
            diff_tol: self.tolu + self.tolv,
        };
        if complete_layout {
            self.row_edge_distances(&distance)?;
            self.row_face_distances(&distance)?;
        } else {
            // An empty evaluator grid or a refused reinitialization can leave old rows.
            self.scalar_edge_distances(&distance)?;
            self.scalar_face_distances(&distance)?;
        }
        self.reset_face_distances()
    }

    fn row_node_distances(&mut self, point: Point3) -> Result<(), Failure> {
        for no_u in 1..=self.usample {
            let nodes = self.points.row_mut(no_u)?;
            for param in &mut nodes[1..=self.vsample as usize] {
                let distance = point.square_distance(param.value());
                param.set_sqr_distance(distance);
            }
        }
        Ok(())
    }

    fn scalar_node_distances(&mut self, point: Point3) -> Result<(), Failure> {
        for no_u in 1..=self.usample {
            for no_v in 1..=self.vsample {
                let param = self.points.change_value(no_u, no_v)?;
                let distance = point.square_distance(param.value());
                param.set_sqr_distance(distance);
            }
        }
        Ok(())
    }

    fn row_edge_distances(&mut self, distance: &GridDistance<'_>) -> Result<(), Failure> {
        for no_u in 1..=self.usample {
            self.compute_single_edge_row(distance, no_u)?;
        }
        Ok(())
    }

    fn compute_single_edge_row(
        &mut self,
        distance: &GridDistance<'_>,
        no_u: i32,
    ) -> Result<(), Failure> {
        let (us, vs_len, row_idx) = (self.usample, self.vsample as usize, no_u as usize - 1);
        let v_cols = vs_len - 1;
        let rows = (self.points.row(no_u)?, self.points.row(no_u + 1)?);
        let (u_edges, u_chords) = u_edge_row_slices(
            &mut self.u_edge_pnt_params,
            &self.u_chords,
            (no_u, us, vs_len),
        )?;
        let v_edges = self.v_edge_pnt_params.row_mut(no_u)?;
        let v_chords = &self.v_chords[row_idx * v_cols..(row_idx + 1) * v_cols];
        compute_edge_row(distance, rows, (u_chords, v_chords), (u_edges, v_edges))
    }

    // Step 2: `UEdge(i, j) = {Point(i, j); Point(i + 1, j)}`,
    // `VEdge(i, j) = {Point(i, j); Point(i, j + 1)}`.
    fn scalar_edge_distances(&mut self, distance: &GridDistance<'_>) -> Result<(), Failure> {
        for no_u in 1..=self.usample {
            for no_v in 1..=self.vsample {
                self.scalar_edge_cell(distance, no_u, no_v)?;
            }
        }
        Ok(())
    }

    fn scalar_edge_cell(
        &mut self,
        distance: &GridDistance<'_>,
        no_u: i32,
        no_v: i32,
    ) -> Result<(), Failure> {
        let param0 = self.points.value(no_u, no_v)?;
        if no_u < self.usample {
            let param1 = self.points.value(no_u + 1, no_v)?;
            let edge = distance.compute_edge_parameters(true, (param0, param1))?;
            self.u_edge_pnt_params.set_value(no_u, no_v, edge)?;
        }
        if no_v < self.vsample {
            let param1 = self.points.value(no_u, no_v + 1)?;
            let edge = distance.compute_edge_parameters(false, (param0, param1))?;
            self.v_edge_pnt_params.set_value(no_u, no_v, edge)?;
        }
        Ok(())
    }

    fn row_face_distances(&mut self, distance: &GridDistance<'_>) -> Result<(), Failure> {
        for no_u in 1..self.usample {
            let u_edges = self.u_edge_pnt_params.row(no_u)?;
            let v_edges = self.v_edge_pnt_params.row(no_u)?;
            let next_v_edges = self.v_edge_pnt_params.row(no_u + 1)?;
            let faces = self.face_pnt_params.row_mut(no_u)?;
            let interior = &mut faces[1..self.vsample as usize];
            compute_face_row(distance, no_u, (u_edges, v_edges, next_v_edges), interior)?;
        }
        Ok(())
    }

    // Step 3: the nearest point of each cell `{UEdge(i, j); VEdge(i + 1, j);
    // UEdge(i, j + 1); VEdge(i, j)}`.
    fn scalar_face_distances(&mut self, distance: &GridDistance<'_>) -> Result<(), Failure> {
        for no_u in 1..self.usample {
            for no_v in 1..self.vsample {
                let edges = [
                    self.u_edge_pnt_params.value(no_u, no_v)?,
                    self.u_edge_pnt_params.value(no_u, no_v + 1)?,
                    self.v_edge_pnt_params.value(no_u, no_v)?,
                    self.v_edge_pnt_params.value(no_u + 1, no_v)?,
                ];
                let face = distance.face_point([no_u, no_v], edges)?;
                self.face_pnt_params.set_value(no_u, no_v, face)?;
            }
        }
        Ok(())
    }

    fn reset_face_distances(&mut self) -> Result<(), Failure> {
        let (us, vs) = (self.usample, self.vsample);
        for no_v in 0..=vs {
            self.face_pnt_params
                .change_value(0, no_v)?
                .set_sqr_distance(f64::MAX);
            self.face_pnt_params
                .change_value(us, no_v)?
                .set_sqr_distance(f64::MAX);
        }
        for no_u in 1..us {
            self.face_pnt_params
                .change_value(no_u, 0)?
                .set_sqr_distance(f64::MAX);
            self.face_pnt_params
                .change_value(no_u, vs)?
                .set_sqr_distance(f64::MAX);
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "row_traversal_tests.rs"]
mod row_traversal_tests;
