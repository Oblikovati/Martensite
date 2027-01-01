//! `GenExtPS`: all the extrema of the distance between a point and a
//! surface, from the extrema of the distance to a sampling grid (or, with
//! [`ExtAlgo::Tree`], from the nearest and farthest grid nodes of a sphere tree),
//! each refined by FunctionSetRoot on [`FuncPSNorm`].
mod candidates;
mod grid;
mod grid_distance;
mod param_grid;
mod solver_scratch;
mod tree;

use super::func_ps_norm::FuncPSNorm;
use crate::extrema::failures::{extremum_index, not_done, null_object};
use crate::extrema::pon::{POnSurf, POnSurfParams};
use crate::extrema::surface_ref::SurfaceRef;
use crate::extrema::{ExtAlgo, ExtFlag};
use crate::native_failure::failure;
use grid_distance::ChordMetric;
use martensite_tkernel::ncollection::UBTree;
use martensite_tkernel::standard::Failure;
use martensite_tkg3d::adaptor3d::Adaptor3dSurface;
use martensite_tkg3d::geom_adaptor::{DirectSurfaceEval, adaptor_bspline_surface_revision};
use martensite_tkmath::bnd::BoundingSphere;
use martensite_tkmath::gp::Point3;
use param_grid::ParamGrid;
use solver_scratch::RootScratch;
use std::sync::Arc;
use tree::TreeSphere;

/// `GenExtPS`; `GenExtPS::with_point(point, &surface, sampling,
/// ExtFlag::MinMax, ExtAlgo::Grad)?.nb_ext()?`.
pub struct GenExtPS<'a> {
    done: bool,
    init: bool,
    umin: f64,
    usup: f64,
    vmin: f64,
    vsup: f64,
    usample: i32,
    vsample: i32,
    init_usample: i32,
    init_vsample: i32,
    tolu: f64,
    tolv: f64,
    points: ParamGrid,
    sphere_tree: Option<UBTree<i32, TreeSphere>>,
    sphere_array: Vec<BoundingSphere>,
    f: FuncPSNorm<'a>,
    s: Option<SurfaceRef<'a>>,
    direct: Option<Arc<DirectSurfaceEval>>,
    surface_revision: Option<u64>,
    direct_checked: bool,
    scratch: Option<RootScratch>,
    flag: ExtFlag,
    algo: ExtAlgo,
    u_params: Option<Vec<f64>>,
    v_params: Option<Vec<f64>>,
    u_chords: Vec<ChordMetric>,
    v_chords: Vec<ChordMetric>,
    face_pnt_params: ParamGrid,
    u_edge_pnt_params: ParamGrid,
    v_edge_pnt_params: ParamGrid,
}

impl Default for GenExtPS<'_> {
    fn default() -> Self {
        Self {
            done: false,
            init: false,
            umin: 0.0,
            usup: 0.0,
            vmin: 0.0,
            vsup: 0.0,
            usample: 0,
            vsample: 0,
            init_usample: 0,
            init_vsample: 0,
            tolu: 0.0,
            tolv: 0.0,
            points: ParamGrid::default(),
            sphere_tree: None,
            sphere_array: Vec::new(),
            f: FuncPSNorm::new(),
            s: None,
            direct: None,
            surface_revision: None,
            direct_checked: false,
            scratch: None,
            flag: ExtFlag::MinMax,
            algo: ExtAlgo::Grad,
            u_params: None,
            v_params: None,
            u_chords: Vec::new(),
            v_chords: Vec::new(),
            face_pnt_params: ParamGrid::default(),
            u_edge_pnt_params: ParamGrid::default(),
            v_edge_pnt_params: ParamGrid::default(),
        }
    }
}

/// The sampling of a [`GenExtPS`]: the number of samples and the parameter
/// tolerance in each direction; `Sampling { nb_u: 20, nb_v: 20, tol_u: 1e-9, tol_v: 1e-9 }`.
#[derive(Clone, Copy, Debug)]
pub struct Sampling {
    /// `NbU`.
    pub nb_u: i32,
    /// `NbV`.
    pub nb_v: i32,
    /// `TolU`.
    pub tol_u: f64,
    /// `TolV`.
    pub tol_v: f64,
}

impl<'a> GenExtPS<'a> {
    /// `GenExtPS()`: no surface; `GenExtPS::new()`.
    pub fn new() -> Self {
        Self::default()
    }
    /// `GenExtPS(P, S, NbU, NbV, TolU, TolV, F, A)`: Initialize and Perform
    /// (the retained defaults are MinMax and Grad);
    /// `GenExtPS::with_point(point, &surface, sampling, ExtFlag::MinMax, ExtAlgo::Grad)?`.
    pub fn with_point(
        point: Point3,
        surface: &'a dyn Adaptor3dSurface,
        sampling: Sampling,
        flag: ExtFlag,
        algo: ExtAlgo,
    ) -> Result<Self, Failure> {
        let mut extrema: Self = Self {
            f: FuncPSNorm::with_point_surface(point, surface),
            flag,
            algo,
            ..Self::default()
        };
        extrema.initialize(surface, sampling)?;
        extrema.perform(point)?;
        Ok(extrema)
    }
    /// `GenExtPS(P, S, NbU, NbV, Umin, Usup, Vmin, Vsup, TolU, TolV, F, A)`;
    /// `GenExtPS::with_range(point, &surface, sampling, (0., 1.), (0., 1.), flag, algo)?`.
    pub fn with_range(
        point: Point3,
        surface: &'a dyn Adaptor3dSurface,
        sampling: Sampling,
        u_range: (f64, f64),
        v_range: (f64, f64),
        (flag, algo): (ExtFlag, ExtAlgo),
    ) -> Result<Self, Failure> {
        let mut extrema: Self = Self {
            f: FuncPSNorm::with_point_surface(point, surface),
            flag,
            algo,
            ..Self::default()
        };
        extrema.initialize_range(surface, sampling, u_range, v_range)?;
        extrema.perform(point)?;
        Ok(extrema)
    }
    /// `Initialize(S, NbU, NbV, TolU, TolV)`: over the surface bounds;
    /// `extrema.initialize(&surface, sampling)?`.
    pub fn initialize(
        &mut self,
        surface: &'a dyn Adaptor3dSurface,
        sampling: Sampling,
    ) -> Result<(), Failure> {
        let u_range = (surface.first_u_parameter()?, surface.last_u_parameter()?);
        let v_range = (surface.first_v_parameter()?, surface.last_v_parameter()?);
        (self.umin, self.usup, self.vmin, self.vsup) = (u_range.0, u_range.1, v_range.0, v_range.1);
        self.initialize_range(surface, sampling, u_range, v_range)
    }
    /// `Initialize(S, NbU, NbV, Umin, Usup, Vmin, Vsup, TolU, TolV)`: index-range failure
    /// for fewer than two samples in a direction; drops the grid and the tree;
    /// `extrema.initialize_range(&surface, sampling, (0., 1.), (0., 1.))?`.
    pub fn initialize_range(
        &mut self,
        surface: &'a dyn Adaptor3dSurface,
        sampling: Sampling,
        (umin, usup): (f64, f64),
        (vmin, vsup): (f64, f64),
    ) -> Result<(), Failure> {
        self.initialize_range_ref(
            SurfaceRef::Borrowed(surface),
            sampling,
            (umin, usup),
            (vmin, vsup),
        )
    }
    /// `Initialize(S, NbU, NbV, Umin, Usup, Vmin, Vsup, TolU, TolV)` on a borrowed or a
    /// shared surface.
    pub(crate) fn initialize_range_ref(
        &mut self,
        surface: SurfaceRef<'a>,
        sampling: Sampling,
        (umin, usup): (f64, f64),
        (vmin, vsup): (f64, f64),
    ) -> Result<(), Failure> {
        self.s = Some(surface.clone());
        (self.usample, self.vsample) = (sampling.nb_u, sampling.nb_v);
        (self.init_usample, self.init_vsample) = (sampling.nb_u, sampling.nb_v);
        (self.tolu, self.tolv) = (sampling.tol_u, sampling.tol_v);
        (self.umin, self.usup, self.vmin, self.vsup) = (umin, usup, vmin, vsup);
        self.validate_samples()?;
        self.f.initialize_ref(surface);
        self.reset_direct_and_grid();
        Ok(())
    }
    fn validate_samples(&self) -> Result<(), Failure> {
        if self.usample >= 2 && self.vsample >= 2 {
            return Ok(());
        }
        Err(failure(
            "Standard_OutOfRange",
            &format!(
                "Extrema_GenExtPS::Initialize - samples ({}, {}); expected at least 2 in each direction",
                self.usample, self.vsample
            ),
        ))
    }
    fn reset_direct_and_grid(&mut self) {
        self.direct = None;
        self.surface_revision = None;
        self.direct_checked = false;
        self.sphere_tree = None;
        self.u_params = None;
        self.v_params = None;
        self.u_chords.clear();
        self.v_chords.clear();
        self.init = false;
    }
    /// `SetFlag(F)`; `extrema.set_flag(ExtFlag::Min)`.
    pub fn set_flag(&mut self, flag: ExtFlag) {
        self.flag = flag;
    }
    /// `SetAlgo(A)`: a new algorithm rebuilds the grid (not the parameters nor the
    /// tree); `extrema.set_algo(ExtAlgo::Tree)`.
    pub fn set_algo(&mut self, algo: ExtAlgo) {
        if self.algo != algo {
            self.init = false;
        }
        self.algo = algo;
    }
    // The surface, null-object failure before Initialize (a null dereference natively).
    fn surface(&self) -> Result<&dyn Adaptor3dSurface, Failure> {
        match &self.s {
            Some(surface) => Ok(surface.get()),
            None => Err(null_object("Extrema_GenExtPS::Perform()")),
        }
    }
    // A copy of the surface reference, for the members that change the grid.
    fn surface_ref(&self) -> Result<SurfaceRef<'a>, Failure> {
        self.s
            .clone()
            .ok_or_else(|| null_object("Extrema_GenExtPS::Perform()"))
    }
    /// `Perform(P)`; `extrema.perform(point)?`.
    pub fn perform(&mut self, point: Point3) -> Result<(), Failure> {
        self.done = false;
        self.f.set_point(point);
        self.prepare_direct_eval()?;
        if self.algo == ExtAlgo::Grad {
            return self.perform_grad(point);
        }
        self.perform_tree(point)
    }

    fn perform_grad(&mut self, point: Point3) -> Result<(), Failure> {
        self.build_grid(point)?;
        if matches!(self.flag, ExtFlag::Min | ExtFlag::MinMax) {
            self.find_grid_minima()?;
        }
        if matches!(self.flag, ExtFlag::Max | ExtFlag::MinMax) {
            self.find_grid_maxima()?;
        }
        Ok(())
    }

    fn perform_tree(&mut self, point: Point3) -> Result<(), Failure> {
        self.build_tree()?;
        if matches!(self.flag, ExtFlag::Min | ExtFlag::MinMax) {
            self.find_tree_extremum(point, true)?;
        }
        if matches!(self.flag, ExtFlag::Max | ExtFlag::MinMax) {
            self.find_tree_extremum(point, false)?;
        }
        Ok(())
    }

    fn prepare_direct_eval(&mut self) -> Result<(), Failure> {
        let (was_checked, direct, rev) = {
            let surface = self.surface()?;
            let rev = adaptor_bspline_surface_revision(surface);
            if self.direct_checked && self.is_direct_current(surface, rev) {
                return Ok(());
            }
            (
                self.direct_checked,
                DirectSurfaceEval::from_adaptor(surface),
                rev,
            )
        };
        if was_checked {
            self.invalidate_for_live_mutation();
        }
        let shared = direct.map(Arc::new);
        self.f.set_direct_eval(shared.clone());
        self.direct = shared;
        self.surface_revision = rev;
        self.direct_checked = true;
        Ok(())
    }

    fn is_direct_current(&self, surface: &dyn Adaptor3dSurface, rev: Option<u64>) -> bool {
        match &self.direct {
            Some(direct) => direct.matches_adaptor(surface),
            None => self.surface_revision == rev,
        }
    }

    fn invalidate_for_live_mutation(&mut self) {
        (self.usample, self.vsample) = (self.init_usample, self.init_vsample);
        self.sphere_tree = None;
        self.u_params = None;
        self.v_params = None;
        self.u_chords.clear();
        self.v_chords.clear();
        self.init = false;
    }

    #[inline]
    pub(super) fn eval_surface_d0(&self, u: f64, v: f64) -> Result<Point3, Failure> {
        match &self.direct {
            Some(direct) => direct.d0(u, v),
            None => self.surface()?.value(u, v),
        }
    }

    // `FindSolution(P, theParams)`: FunctionSetRoot from the parameters of
    // `params` within the bounds; the function saves the root. Done in any case.
    fn find_solution(&mut self, params: &POnSurfParams) -> Result<(), Failure> {
        let bounds = (self.umin, self.vmin, self.usup, self.vsup);
        let tols = (self.tolu, self.tolv);
        Self::solve_candidate(
            &mut self.f,
            &mut self.scratch,
            bounds,
            tols,
            &mut self.done,
            params,
        )
    }

    fn solve_candidate(
        f: &mut FuncPSNorm<'_>,
        scratch: &mut Option<RootScratch>,
        bounds: (f64, f64, f64, f64),
        tols: (f64, f64),
        done: &mut bool,
        params: &POnSurfParams,
    ) -> Result<(), Failure> {
        if scratch.is_none() {
            *scratch = Some(RootScratch::new(f)?);
        }
        if let Some(ws) = scratch {
            ws.solve(f, params.parameter(), bounds, tols)?;
        }
        f.take_failure()?;
        *done = true;
        Ok(())
    }
    /// `IsDone()`; `extrema.is_done()`.
    pub fn is_done(&self) -> bool {
        self.done
    }
    /// `NbExt()`: not-done failure when not done; `extrema.nb_ext()?`.
    pub fn nb_ext(&self) -> Result<i32, Failure> {
        if !self.done {
            return Err(not_done("Extrema_GenExtPS::NbExt()"));
        }
        Ok(self.f.nb_ext())
    }
    /// `SquareDistance(N)`; `extrema.square_distance(1)?`.
    pub fn square_distance(&self, n: i32) -> Result<f64, Failure> {
        extremum_index("Extrema_GenExtPS::SquareDistance()", n, || self.nb_ext())?;
        self.f.square_distance(n)
    }
    /// `Point(N)`; `extrema.point(1)?`.
    pub fn point(&self, n: i32) -> Result<POnSurf, Failure> {
        extremum_index("Extrema_GenExtPS::Point()", n, || self.nb_ext())?;
        self.f.point(n)
    }
}
