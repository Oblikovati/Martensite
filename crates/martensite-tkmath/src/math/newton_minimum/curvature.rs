use super::{Failure, Gauss, Jacobi, NewtonMinimum, Status, Vector};
impl NewtonMinimum {
    pub(super) fn adjust_curvature(&mut self) -> Result<bool, Failure> {
        let Some(eigen) = self.compute_min_eigenvalue()? else {
            return Ok(self.fail(Status::FunctionError));
        };
        self.min_eigenvalue = eigen;
        if self.min_eigenvalue.partial_cmp(&self.convexity) != Some(std::cmp::Ordering::Less) {
            return Ok(true);
        }
        self.convex = false;
        if !self.singularity
            || self.min_eigenvalue.abs().partial_cmp(&self.convexity)
                != Some(std::cmp::Ordering::Greater)
        {
            return Ok(self.fail(Status::FunctionError));
        }
        let shift: f64 = self.convexity + 0.1 * self.min_eigenvalue.abs() - self.min_eigenvalue;
        for index in 1..=self.result.gradient.length() {
            self.hessian[(index, index)] += shift;
        }
        Ok(true)
    }
    fn compute_min_eigenvalue(&self) -> Result<Option<f64>, Failure> {
        let h = &self.hessian;
        let (r, c) = (h.row_number(), h.col_number());
        if r == 1 && c == 1 && h[(1, 1)].is_finite() {
            return Ok(Some(h[(1, 1)]));
        }
        if r == 2
            && c == 2
            && [h[(1, 1)], h[(1, 2)], h[(2, 2)]]
                .into_iter()
                .all(f64::is_finite)
        {
            return Ok(Some(jacobi_min_2x2(h[(1, 1)], h[(1, 2)], h[(2, 2)])));
        }
        let solver: Jacobi = Jacobi::new(h)?;
        if !solver.is_done() {
            return Ok(None);
        }
        Ok(Some(min_eigenvalue(solver.values()?)?))
    }
    pub(super) fn solve_step(&mut self) -> Result<bool, Failure> {
        let tiny: f64 = self.convexity / 100.0;
        if let Some(solved) = self.try_solve_small(tiny) {
            return Ok(if solved {
                true
            } else {
                self.fail(Status::DirectionSearchError)
            });
        }
        let solver: Gauss = Gauss::with_min_pivot(&self.hessian, tiny)?;
        if !solver.is_done() {
            return Ok(self.fail(Status::DirectionSearchError));
        }
        solver.solve_into(&self.result.gradient, &mut self.step)?;
        Ok(true)
    }
    fn try_solve_small(&mut self, tiny: f64) -> Option<bool> {
        if !tiny.is_finite() || tiny < 0.0 {
            return None;
        }
        let (h, g) = (&self.hessian, &self.result.gradient);
        let shape = (h.row_number(), h.col_number(), self.step.length());
        if shape == (1, 1, 1) {
            return solve_1x1(h[(1, 1)], g[1], tiny, &mut self.step);
        }
        if shape == (2, 2, 2) {
            let entries = [h[(1, 1)], h[(1, 2)], h[(2, 1)], h[(2, 2)]];
            return solve_2x2(entries, [g[1], g[2]], tiny, &mut self.step);
        }
        None
    }
}
fn jacobi_min_2x2(h11: f64, h12: f64, h22: f64) -> f64 {
    if h12 == 0.0 {
        return h11.min(h22);
    }
    let diff: f64 = h22 - h11;
    let mag: f64 = 100.0 * h12.abs();
    let t: f64 = if diff.abs() + mag == diff.abs() {
        h12 / diff
    } else {
        let theta: f64 = 0.5 * diff / h12;
        let root: f64 = 1.0 / (theta.abs() + (1.0 + theta * theta).sqrt());
        if theta < 0.0 { -root } else { root }
    };
    let shift: f64 = t * h12;
    (h11 - shift).min(h22 + shift)
}
fn solve_1x1(a11: f64, b1: f64, tiny: f64, step: &mut Vector<'_>) -> Option<bool> {
    if !a11.is_finite() || !b1.is_finite() {
        return None;
    }
    if a11.abs() <= tiny {
        return Some(false);
    }
    step[1] = b1 / a11;
    Some(true)
}
fn solve_2x2(
    [mut a11, mut a12, mut a21, mut a22]: [f64; 4],
    [mut b1, mut b2]: [f64; 2],
    tiny: f64,
    step: &mut Vector<'_>,
) -> Option<bool> {
    if ![a11, a12, a21, a22, b1, b2].into_iter().all(f64::is_finite) {
        return None;
    }
    let (big1, big2) = (a11.abs().max(a12.abs()), a21.abs().max(a22.abs()));
    if big1 <= tiny || big2 <= tiny {
        return Some(false);
    }
    let (vv1, vv2) = (1.0 / big1, 1.0 / big2);
    if (vv2 * a21.abs()) >= (vv1 * a11.abs()) {
        std::mem::swap(&mut a11, &mut a21);
        std::mem::swap(&mut a12, &mut a22);
        std::mem::swap(&mut b1, &mut b2);
    }
    cramer_crout_2x2([a11, a12, a21, a22], [b1, b2], tiny, step)
}
fn cramer_crout_2x2(
    [a11, a12, a21, a22]: [f64; 4],
    [b1, b2]: [f64; 2],
    tiny: f64,
    step: &mut Vector<'_>,
) -> Option<bool> {
    if a11.abs() <= tiny {
        return Some(false);
    }
    let l21: f64 = a21 * (1.0 / a11);
    let u22: f64 = a22 - l21 * a12;
    if u22.abs() <= tiny {
        return Some(false);
    }
    let y2: f64 = if b1 != 0.0 { b2 - l21 * b1 } else { b2 };
    let x2: f64 = y2 / u22;
    step[1] = (b1 - a12 * x2) / a11;
    step[2] = x2;
    Some(true)
}
// `Values()(Values().Min())`: Min() is 0 for no variable, and the range check
// is compiled out, so it would read before the empty eigenvalue vector
// (undefined behaviour). The out-of-range failure of a checked build is raised instead.
fn min_eigenvalue(values: &Vector<'_>) -> Result<f64, Failure> {
    values.value(values.min_index()).copied().map_err(|_| {
        Failure::out_of_range(&format!(
            "math_NewtonMinimum: minimum eigenvalue index {} of {} variables; expected at least one variable",
            values.min_index(),
            values.length()
        ))
    })
}
