//! The evolutive-radius fillet function between two surfaces along a guide: the radius is
//! a law of the guide parameter.
use super::SectionShape;
use super::choice::{choice_signs, live_law};
use super::guide::position_on_guide;
use super::law_intervals::{law_intervals, law_nb_intervals};
use super::linalg::vector;
use super::package::live_curve;
use super::section_law::SectionLaw;
use super::section_solve::{TangentSolve, solve_tangents_gauss};
use super::two_surfaces::{CircleSection, Radii, SurfaceScratch, TwoSurfaceCore};
use crate::blend_func::const_rad::traits::impl_two_surface_function;
use crate::chfi3d::FilletSectionMode;
use martensite_tkernel::ncollection::Array1;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg3d::adaptor3d::{Adaptor3dCurve, Adaptor3dSurface};
use martensite_tkgeomalgo::law::LawFunction;
use martensite_tkgeombase::failure_capture::FailureCapture;
use martensite_tkmath::geom_abs::Shape;
use martensite_tkmath::gp::Circle3;
use martensite_tkmath::math::Vector;

/// `BlendFuncEvolRad`: the fillet between two surfaces whose radius is the law `Law`
/// of the guide parameter. Scratch state is per-instance (#62).
///
/// ```ignore
/// let mut function = EvolRad::new(&surface1, &surface2, &guide, &law)?;
/// function.set_choix(1);
/// ```
pub struct EvolRad {
    pub(super) core: TwoSurfaceCore,
    curv: Handle<dyn Adaptor3dCurve>,
    tcurv: Handle<dyn Adaptor3dCurve>,
    fevol: Handle<dyn LawFunction>,
    tevol: Handle<dyn LawFunction>,
    sg1: f64,
    sg2: f64,
    ray: f64,
    dray: f64,
    d2ray: f64,
    lengthmin: f64,
    lengthmax: f64,
    scratch: SurfaceScratch,
    pub(super) capture: FailureCapture,
}

/// The class name of the null-law failures.
const CLASS: &str = "BlendFuncEvolRad";

impl EvolRad {
    /// `BlendFuncEvolRad(S1, S2, C, Law)`; `EvolRad::new(&s1, &s2, &c, &law)?`.
    pub fn new(
        s1: &Handle<dyn Adaptor3dSurface>,
        s2: &Handle<dyn Adaptor3dSurface>,
        c: &Handle<dyn Adaptor3dCurve>,
        law: &Handle<dyn LawFunction>,
    ) -> Result<Self, Failure> {
        Ok(Self {
            core: TwoSurfaceCore::new(s1, s2)?,
            curv: c.clone(),
            tcurv: c.clone(),
            fevol: law.clone(),
            tevol: law.clone(),
            sg1: 0.0,
            sg2: 0.0,
            ray: 0.0,
            dray: 0.0,
            d2ray: 0.0,
            lengthmin: f64::MAX,
            lengthmax: f64::MIN,
            scratch: SurfaceScratch::default(),
            capture: FailureCapture::default(),
        })
    }

    /// `Set(Choix)`: the choice of the solution, which signs the offsets of both surfaces;
    /// `function.set_choix(1)`.
    pub fn set_choix(&mut self, choix: i32) {
        self.core.choix = choix;
        (self.sg1, self.sg2) = choice_signs(choix);
    }

    /// `Set(TypeSection)`; `function.set_shape(SectionShape::Linear)`.
    pub fn set_shape(&mut self, shape: SectionShape) {
        self.core.shape = shape;
    }

    /// The section law (#698); `function.set_section_law(SectionLaw::CurvatureContinuous)`.
    pub fn set_section_law(&mut self, law: SectionLaw) {
        self.core.law = law;
    }

    /// Selects the cross-section mode (`NormalSection` or `RollingBall`);
    /// `function.set_section_mode(FilletSectionMode::RollingBall)`.
    pub fn set_section_mode(&mut self, mode: FilletSectionMode) {
        self.core.section_mode = mode;
    }

    pub(super) fn radii(&self) -> Radii {
        Radii::Evolutive {
            sg1: self.sg1,
            sg2: self.sg2,
            ray: self.ray,
            dray: self.dray,
            d2ray: self.d2ray,
        }
    }

    /// `ComputeValues(X, Order, ByParam, Param)`: false for an order above 2.
    pub(super) fn compute_values(
        &mut self,
        x: &Vector<'_>,
        order: i32,
        by_param: bool,
        param: f64,
    ) -> Result<bool, Failure> {
        let mut scratch = self.scratch;
        let result = self.compute_with(&mut scratch, x, order, (by_param, param));
        self.scratch = scratch;
        result
    }

    fn compute_with(
        &mut self,
        scratch: &mut SurfaceScratch,
        x: &Vector<'_>,
        order: i32,
        (by_param, param): (bool, f64),
    ) -> Result<bool, Failure> {
        let state = self.core.cache_state(x, order, by_param, param)?;
        if state.x_ok && state.t_ok {
            return Ok(true);
        }
        if !state.t_ok && !self.position_guide_and_law(scratch, state.t, order, by_param)? {
            return Ok(false);
        }
        let dns_at_order2 = self.core.is_rolling_ball();
        if !state.x_ok
            && !self
                .core
                .position_surfaces(&mut scratch.d3, x, order, dns_at_order2)?
        {
            return Ok(false);
        }
        self.core
            .equations(scratch, order, by_param, self.radii())?;
        Ok(true)
    }

    /// The positioning on the curve and the law.
    fn position_guide_and_law(
        &mut self,
        scratch: &mut SurfaceScratch,
        t: f64,
        order: i32,
        by_param: bool,
    ) -> Result<bool, Failure> {
        let t_order = self.core.begin_guide(t, order, by_param);
        if !position_on_guide(
            &self.tcurv,
            t,
            t_order,
            &mut scratch.guide,
            &mut self.core.plane,
        )? {
            return Ok(false);
        }
        let law = live_law(&self.tevol, CLASS)?;
        match t_order {
            0 => self.ray = law.value(t)?,
            1 => (self.ray, self.dray) = law.d1(t)?,
            _ => (self.ray, self.dray, self.d2ray) = law.d2(t)?,
        }
        Ok(true)
    }

    /// `IsSolution(Sol, Tol)`: the tangents by Gauss alone (pivot 1e-14), the angle range
    /// and the range of the section lengths.
    pub(super) fn is_solution_impl(&mut self, sol: &Vector<'_>, tol: f64) -> Result<bool, Failure> {
        let ok = self.compute_values(sol, 1, true, self.core.param)?;
        if !self.core.residual_within(tol)? {
            self.core.istangent = true;
            return Ok(false);
        }
        let solution = self.gauss_tangents(tol)?;
        self.core.apply_tangents(solution);
        let (angle, rho) = self.core.current_angle_and_radius(self.radii())?;
        self.core.record_angle(angle);
        let length = (angle * rho).abs();
        if length < self.lengthmin {
            self.lengthmin = length;
        }
        if length > self.lengthmax {
            self.lengthmax = length;
        }
        self.core.record_distance();
        Ok(ok)
    }

    /// The Gauss solve of `IsSolution`; the tolerances are read only when Gauss succeeds.
    fn gauss_tangents(&self, tol: f64) -> Result<Option<[f64; 4]>, Failure> {
        let gauss = martensite_tkmath::math::Gauss::with_min_pivot(&self.core.eq.dedx, 1.0e-14)?;
        if !gauss.is_done() {
            return Ok(None);
        }
        let mut tolerances = vector(4)?;
        self.core.get_tolerance_impl(&mut tolerances, tol)?;
        let solve = TangentSolve {
            dedx: &self.core.eq.dedx,
            dedt: &self.core.eq.dedt,
            tolerances: &tolerances,
            max_pivot: 1.0e-14,
        };
        solve_tangents_gauss(&gauss, &solve)
    }

    /// `Section(Param, U1, V1, U2, V2, Pdeb, Pfin, C)`;
    /// `let (pdeb, pfin, circle) = function.section_circle(t, [u1, v1, u2, v2])?;`.
    pub fn section_circle(
        &mut self,
        param: f64,
        uv: [f64; 4],
    ) -> Result<(f64, f64, Circle3), Failure> {
        let order = if self.core.is_rolling_ball() { 1 } else { 0 };
        self.compute_values(&TwoSurfaceCore::uv_vector(uv)?, order, true, param)?;
        let CircleSection { pdeb, pfin, circle } = self.core.section_circle_impl(self.radii())?;
        Ok((pdeb, pfin, circle))
    }

    /// `Set(First, Last)`: the useful parts of the guide and of the law.
    pub(super) fn set_interval_impl(&mut self, first: f64, last: f64) -> Result<(), Failure> {
        self.tcurv = live_curve(&self.curv)?.trim(first, last, 1.0e-12)?;
        self.tevol = live_law(&self.fevol, CLASS)?.trim(first, last, 1.0e-12)?;
        Ok(())
    }

    /// The `GeomFill::GetTolerance` angle and radius: `maxang` and `lengthmin / maxang`
    /// ("a radius is subtracted").
    pub(super) fn tolerance_arc(&self) -> (f64, f64) {
        (self.core.maxang, self.lengthmin / self.core.maxang)
    }

    /// `GetSectionSize()`: the largest section length.
    pub(super) fn section_size(&self) -> f64 {
        self.lengthmax
    }

    /// The native (empty) message of a tangent query on a tangency point.
    fn tangent_message(&self, _member: &str) -> String {
        String::new()
    }

    fn nb_intervals_impl(&self, shape: Shape) -> Result<i32, Failure> {
        law_nb_intervals(&self.curv, &self.fevol, CLASS, shape)
    }

    fn intervals_impl(&self, bounds: &mut Array1<'_, f64>, shape: Shape) -> Result<(), Failure> {
        law_intervals(&self.curv, &self.fevol, CLASS, bounds, shape)
    }
}

impl_two_surface_function!(EvolRad);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choice_signs_both_offsets() {
        let null_surface: Handle<dyn Adaptor3dSurface> = Handle::default();
        let null_curve: Handle<dyn Adaptor3dCurve> = Handle::default();
        let null_law: Handle<dyn LawFunction> = Handle::default();
        let mut function =
            EvolRad::new(&null_surface, &null_surface, &null_curve, &null_law).unwrap();
        function.set_choix(3);
        assert_eq!((function.sg1, function.sg2), (1., -1.));
        assert_eq!(function.tangent_message("TangentOnS1"), "");
    }
}
