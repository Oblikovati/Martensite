use super::{Failure, GlobalObjective, GlobalOptimum, Vector};
use crate::math::{Bfgs, Matrix, NewtonMinimum, Powell};
impl GlobalOptimum<'_> {
    pub(super) fn local(
        &mut self,
        start: &Vector<'_>,
        value: &mut f64,
        output: &mut Vector<'_>,
    ) -> Result<bool, Failure> {
        let bounds = [&self.global_lower, &self.global_upper];
        refine_local(
            self.continuity,
            self.dimension,
            &mut self.function,
            bounds,
            (start, value, output),
        )
    }
    pub(super) fn local_at_point(&mut self, value: &mut f64) -> Result<bool, Failure> {
        let bounds = [&self.global_lower, &self.global_upper];
        refine_local(
            self.continuity,
            self.dimension,
            &mut self.function,
            bounds,
            (&self.point, value, &mut self.temporary),
        )
    }
}
fn refine_local(
    continuity: i32,
    dimension: i32,
    function: &mut GlobalObjective<'_>,
    bounds: [&Vector<'_>; 2],
    (start, value, output): (&Vector<'_>, &mut f64, &mut Vector<'_>),
) -> Result<bool, Failure> {
    if continuity >= 2
        && function.has_hessian()
        && newton_refine(function, bounds, start, value, output)?
    {
        return Ok(true);
    }
    if continuity >= 1
        && function.has_gradient()
        && bfgs_refine(dimension, function, bounds, start, value, output)?
    {
        return Ok(true);
    }
    powell_refine(dimension, function, bounds, start, value, output)
}
fn powell_refine(
    dimension: i32,
    function: &mut GlobalObjective<'_>,
    bounds: [&Vector<'_>; 2],
    start: &Vector<'_>,
    value: &mut f64,
    output: &mut Vector<'_>,
) -> Result<bool, Failure> {
    let mut directions: Matrix<'static> = Matrix::filled(1, dimension, 1, dimension, 0.0)
        .map_err(|error| error.into_failure("math_GlobOptMin"))?;
    for i in 1..=dimension {
        directions[(i, i)] = 1.0;
    }
    let mut solver: Powell = Powell::new(&*function, 1e-10)?;
    solver.perform(function, start, &directions)?;
    if !solver.is_done() {
        return Ok(false);
    }
    solver.copy_location(output)?;
    *value = solver.minimum()?;
    Ok(inside_bounds(dimension, bounds, output))
}
fn newton_refine(
    function: &mut GlobalObjective<'_>,
    bounds: [&Vector<'_>; 2],
    start: &Vector<'_>,
    value: &mut f64,
    output: &mut Vector<'_>,
) -> Result<bool, Failure> {
    let mut solver: NewtonMinimum = NewtonMinimum::new(&*function)?;
    solver.set_boundary(bounds[0], bounds[1])?;
    solver.perform(function, start)?;
    if !solver.is_done() {
        return Ok(false);
    }
    solver.copy_location(output)?;
    *value = solver.minimum()?;
    Ok(inside_bounds(bounds[0].length(), bounds, output))
}
fn bfgs_refine(
    dimension: i32,
    function: &mut GlobalObjective<'_>,
    bounds: [&Vector<'_>; 2],
    start: &Vector<'_>,
    value: &mut f64,
    output: &mut Vector<'_>,
) -> Result<bool, Failure> {
    let mut solver: Bfgs = Bfgs::new(dimension)?;
    solver.set_boundary(bounds[0], bounds[1])?;
    solver.perform(function, start)?;
    if !solver.is_done() {
        return Ok(false);
    }
    solver.copy_location(output)?;
    *value = solver.minimum()?;
    Ok(inside_bounds(dimension, bounds, output))
}
fn inside_bounds(dimension: i32, [lower, upper]: [&Vector<'_>; 2], point: &Vector<'_>) -> bool {
    !(1..=dimension).any(|i| point[i] < lower[i] || point[i] > upper[i])
}
