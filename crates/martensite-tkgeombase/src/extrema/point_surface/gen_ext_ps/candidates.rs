//! The start points of the grid algorithm: each cell whose nearest point is inside
//! it, or is a boundary element, or is an element it shares and sees first; and
//! each node no neighbour of which is farther.
use super::GenExtPS;
use super::solver_scratch::RootScratch;
use crate::extrema::ElementType;
use crate::extrema::point_surface::func_ps_norm::FuncPSNorm;
use crate::extrema::pon::POnSurfParams;
use martensite_tkernel::standard::Failure;

impl GenExtPS<'_> {
    /// The minima of the grid: one solution per nearest cell point.
    pub(super) fn find_grid_minima(&mut self) -> Result<(), Failure> {
        let (us, vs) = (self.usample, self.vsample);
        if us >= 2 && vs >= 2 && self.face_pnt_params.matches_bounds((0, us), (0, vs)) {
            return self.find_grid_minima_rows();
        }
        self.find_grid_minima_scalar()
    }

    fn find_grid_minima_rows(&mut self) -> Result<(), Failure> {
        let (us, vs) = (self.usample, self.vsample);
        let bounds = (self.umin, self.vmin, self.usup, self.vsup);
        let tols = (self.tolu, self.tolv);
        let faces = &self.face_pnt_params;
        for no_u in 1..us {
            let rows = (faces.row(no_u - 1)?, faces.row(no_u)?);
            solve_minima_row(
                (&mut self.f, &mut self.scratch, &mut self.done),
                (bounds, tols),
                (no_u, us, vs),
                rows,
            )?;
        }
        Ok(())
    }

    fn find_grid_minima_scalar(&mut self) -> Result<(), Failure> {
        for no_u in 1..self.usample {
            for no_v in 1..self.vsample {
                self.check_min_cell_scalar(no_u, no_v)?;
            }
        }
        Ok(())
    }

    fn check_min_cell_scalar(&mut self, no_u: i32, no_v: i32) -> Result<(), Failure> {
        let param: POnSurfParams = *self.face_pnt_params.value(no_u, no_v)?;
        if self.is_min_candidate(&param, no_u, no_v)? {
            self.find_solution(&param)?;
        }
        Ok(())
    }

    // A cell point starts a search when it is inside the cell, on the grid boundary,
    // or when this cell is the first of the cells that share it.
    fn is_min_candidate(
        &self,
        param: &POnSurfParams,
        no_u: i32,
        no_v: i32,
    ) -> Result<bool, Failure> {
        let elem_type: ElementType = param.get_element_type();
        if elem_type == ElementType::Face {
            return Ok(true);
        }
        let (iu, iv) = param.get_indices();
        let (on_u, on_v) = (iu == 1 || iu == self.usample, iv == 1 || iv == self.vsample);
        if is_boundary_element(elem_type, on_u, on_v) {
            return Ok(true);
        }
        self.is_shared_first_scalar(elem_type, (iu, iv), (no_u, no_v), (on_u, on_v))
    }

    fn is_shared_first_scalar(
        &self,
        elem_type: ElementType,
        (iu, iv): (i32, i32),
        (no_u, no_v): (i32, i32),
        (on_u, on_v): (bool, bool),
    ) -> Result<bool, Failure> {
        if elem_type == ElementType::UIsoEdge || (elem_type == ElementType::Node && on_u) {
            let left = self.face_pnt_params.value(no_u, no_v - 1)?;
            return Ok(same_elem(left, elem_type, (iu, iv)));
        }
        if elem_type == ElementType::VIsoEdge || (elem_type == ElementType::Node && on_v) {
            let down = self.face_pnt_params.value(no_u - 1, no_v)?;
            return Ok(same_elem(down, elem_type, (iu, iv)));
        }
        if iu == no_u && iv == no_v {
            return self.lower_left_node(no_u, no_v, (iu, iv));
        }
        Ok(false)
    }

    fn lower_left_node(&self, no_u: i32, no_v: i32, indices: (i32, i32)) -> Result<bool, Failure> {
        let others: [(i32, i32); 3] = [(no_u, no_v - 1), (no_u - 1, no_v - 1), (no_u - 1, no_v)];
        for (row, col) in others {
            let other: &POnSurfParams = self.face_pnt_params.value(row, col)?;
            if !same_elem(other, ElementType::Node, indices) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// The maxima of the grid: each node no neighbour of which is farther (the
    /// boundary has a negative square distance).
    pub(super) fn find_grid_maxima(&mut self) -> Result<(), Failure> {
        let (us, vs) = (self.usample, self.vsample);
        if us >= 2 && vs >= 2 && self.points.matches_bounds((0, us + 1), (0, vs + 1)) {
            return self.find_grid_maxima_rows();
        }
        self.find_grid_maxima_scalar()
    }

    fn find_grid_maxima_rows(&mut self) -> Result<(), Failure> {
        let (us, vs) = (self.usample, self.vsample as usize);
        let bounds = (self.umin, self.vmin, self.usup, self.vsup);
        let tols = (self.tolu, self.tolv);
        let points = &self.points;
        for no_u in 1..=us {
            let rows = (
                points.row(no_u - 1)?,
                points.row(no_u)?,
                points.row(no_u + 1)?,
            );
            solve_maxima_row(
                (&mut self.f, &mut self.scratch, &mut self.done),
                (bounds, tols),
                vs,
                rows,
            )?;
        }
        Ok(())
    }

    fn find_grid_maxima_scalar(&mut self) -> Result<(), Failure> {
        for no_u in 1..=self.usample {
            for no_v in 1..=self.vsample {
                self.check_max_node_scalar(no_u, no_v)?;
            }
        }
        Ok(())
    }

    fn check_max_node_scalar(&mut self, no_u: i32, no_v: i32) -> Result<(), Failure> {
        let main: POnSurfParams = *self.points.value(no_u, no_v)?;
        if self.is_max_node(no_u, no_v, main.get_sqr_distance())? {
            self.find_solution(&main)?;
        }
        Ok(())
    }

    fn is_max_node(&self, no_u: i32, no_v: i32, dist: f64) -> Result<bool, Failure> {
        let mut neighbours: [f64; 8] = [0.0; 8];
        let offsets: [(i32, i32); 8] = [
            (-1, -1),
            (-1, 0),
            (-1, 1),
            (0, -1),
            (0, 1),
            (1, -1),
            (1, 0),
            (1, 1),
        ];
        for (slot, (du, dv)) in neighbours.iter_mut().zip(offsets) {
            *slot = self.points.sqr_distance(no_u + du, no_v + dv)?;
        }
        Ok(neighbours.iter().all(|&neighbour| neighbour <= dist))
    }
}

fn solve_minima_row(
    (f, scratch, done): (&mut FuncPSNorm<'_>, &mut Option<RootScratch>, &mut bool),
    (bounds, tols): ((f64, f64, f64, f64), (f64, f64)),
    (no_u, us, vs): (i32, i32, i32),
    (prev, curr): (&[POnSurfParams], &[POnSurfParams]),
) -> Result<(), Failure> {
    for col in 1..vs as usize {
        let neighbors = [&curr[col - 1], &prev[col - 1], &prev[col]];
        if is_min_candidate_ref(&curr[col], (no_u, col as i32), (us, vs), neighbors) {
            let main = curr[col];
            GenExtPS::solve_candidate(f, scratch, bounds, tols, done, &main)?;
        }
    }
    Ok(())
}

#[inline]
fn is_min_candidate_ref(
    param: &POnSurfParams,
    (no_u, no_v): (i32, i32),
    (us, vs): (i32, i32),
    neighbors: [&POnSurfParams; 3],
) -> bool {
    let elem_type = param.get_element_type();
    if elem_type == ElementType::Face {
        return true;
    }
    let (iu, iv) = param.get_indices();
    let (on_u, on_v) = (iu == 1 || iu == us, iv == 1 || iv == vs);
    if is_boundary_element(elem_type, on_u, on_v) {
        return true;
    }
    is_shared_first_cell(elem_type, (iu, iv), (no_u, no_v), (on_u, on_v), neighbors)
}

#[inline]
fn is_boundary_element(elem_type: ElementType, on_u: bool, on_v: bool) -> bool {
    match elem_type {
        ElementType::UIsoEdge => on_v,
        ElementType::VIsoEdge => on_u,
        _ => on_u && on_v,
    }
}

#[inline]
fn is_shared_first_cell(
    elem_type: ElementType,
    (iu, iv): (i32, i32),
    (no_u, no_v): (i32, i32),
    (on_u, on_v): (bool, bool),
    [left, down_left, down]: [&POnSurfParams; 3],
) -> bool {
    if elem_type == ElementType::UIsoEdge || (elem_type == ElementType::Node && on_u) {
        return same_elem(left, elem_type, (iu, iv));
    }
    if elem_type == ElementType::VIsoEdge || (elem_type == ElementType::Node && on_v) {
        return same_elem(down, elem_type, (iu, iv));
    }
    iu == no_u
        && iv == no_v
        && same_elem(left, ElementType::Node, (iu, iv))
        && same_elem(down_left, ElementType::Node, (iu, iv))
        && same_elem(down, ElementType::Node, (iu, iv))
}

#[inline]
fn same_elem(other: &POnSurfParams, elem_type: ElementType, indices: (i32, i32)) -> bool {
    other.get_element_type() == elem_type && other.get_indices() == indices
}

fn solve_maxima_row(
    (f, scratch, done): (&mut FuncPSNorm<'_>, &mut Option<RootScratch>, &mut bool),
    (bounds, tols): ((f64, f64, f64, f64), (f64, f64)),
    vs: usize,
    (prev, curr, next): (&[POnSurfParams], &[POnSurfParams], &[POnSurfParams]),
) -> Result<(), Failure> {
    for col in 1..=vs {
        if is_max_node_slice(prev, curr, next, col) {
            let main = curr[col];
            GenExtPS::solve_candidate(f, scratch, bounds, tols, done, &main)?;
        }
    }
    Ok(())
}

#[inline]
fn is_max_node_slice(
    prev: &[POnSurfParams],
    curr: &[POnSurfParams],
    next: &[POnSurfParams],
    col: usize,
) -> bool {
    let dist = curr[col].get_sqr_distance();
    prev[col - 1].get_sqr_distance() <= dist
        && prev[col].get_sqr_distance() <= dist
        && prev[col + 1].get_sqr_distance() <= dist
        && curr[col - 1].get_sqr_distance() <= dist
        && curr[col + 1].get_sqr_distance() <= dist
        && next[col - 1].get_sqr_distance() <= dist
        && next[col].get_sqr_distance() <= dist
        && next[col + 1].get_sqr_distance() <= dist
}
