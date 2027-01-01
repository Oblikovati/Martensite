//! Reusable `FunctionSetRoot` workspace for `GenExtPS::find_solution` (#741).
use crate::extrema::point_surface::func_ps_norm::FuncPSNorm;
use martensite_tkernel::standard::Failure;
use martensite_tkmath::math::{FunctionSetRoot, Vector};

const SOLVER_MAX_ITERATIONS: i32 = 100;

/// Persistent 2D vectors and root-finder workspace eliminating per-candidate allocations.
pub(super) struct RootScratch {
    tol: Vector<'static>,
    uv: Vector<'static>,
    uv_inf: Vector<'static>,
    uv_sup: Vector<'static>,
    solver: FunctionSetRoot,
}

impl RootScratch {
    /// Allocates the 2-variable vectors and `FunctionSetRoot` workspace once.
    pub(super) fn new(function: &FuncPSNorm<'_>) -> Result<Self, Failure> {
        let tol = Vector::with_bounds(1, 2)?;
        let solver = FunctionSetRoot::without_tolerance(function, SOLVER_MAX_ITERATIONS)?;
        Ok(Self {
            tol,
            uv: Vector::with_bounds(1, 2)?,
            uv_inf: Vector::with_bounds(1, 2)?,
            uv_sup: Vector::with_bounds(1, 2)?,
            solver,
        })
    }

    /// Resets the workspace identically to `FunctionSetRoot::new` and runs bounded search.
    pub(super) fn solve(
        &mut self,
        function: &mut FuncPSNorm<'_>,
        start: (f64, f64),
        (umin, vmin, usup, vsup): (f64, f64, f64, f64),
        (tolu, tolv): (f64, f64),
    ) -> Result<(), Failure> {
        (self.tol[1], self.tol[2]) = (tolu, tolv);
        (self.uv[1], self.uv[2]) = start;
        (self.uv_inf[1], self.uv_inf[2]) = (umin, vmin);
        (self.uv_sup[1], self.uv_sup[2]) = (usup, vsup);
        self.solver.reset_with_tolerance(&self.tol)?;
        self.solver
            .perform_bounded(function, &self.uv, &self.uv_inf, &self.uv_sup, false)
    }
}
