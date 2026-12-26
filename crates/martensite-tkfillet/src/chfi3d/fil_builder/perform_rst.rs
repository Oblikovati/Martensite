//! The fillets on obstacles: one side or both on a restriction, walked, approximated
//! and stored.
use super::functions::{
    FunctionSettings, RstRstFillet, RstRstParts, RstRstSides, SurfRstFillet, SurfRstParts,
    rst_rst_const, rst_rst_evol, surf_rst_const, surf_rst_evol,
};
use super::simul::law_of;
use super::simul_rst::{WalkSide, rst_refs};
use super::{ChFi3dFilBuilder, FilletSectionMode, constant_radius, require_circular_law};
use crate::blend::BlendAppFunction;
use crate::brep_blend::{BRepBlendLineHandle, SharedAppFunction};
use crate::chfi_ds::{ElSpine, ErrorStatus, Shared, SpineHandle, SurfDataHandle, lock};
use crate::chfi3d::builder::{LineFunction, RstCall, RstRef, RstWalk, SurfOut};
use crate::chfi3d::fillet_shape::ROLLING_BALL_DECLINE;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg3d::adaptor3d::Adaptor3dSurface;
use martensite_tkg3d::top_abs::Orientation;

const NOT_FILLET: &str = "PerformSurf : this is not the spine of a fillet";

/// Rejects restriction walks when `FilletSectionMode::RollingBall` is active, instead of
/// silently walking curve-on-surface restrictions with projected normals.
pub(super) fn reject_rolling_ball_rst(
    mode: FilletSectionMode,
    operation: &str,
) -> Result<(), Failure> {
    if mode != FilletSectionMode::RollingBall {
        return Ok(());
    }
    Err(Failure::with_message(
        ROLLING_BALL_DECLINE,
        &format!(
            "{operation}: FilletSectionMode::RollingBall is unsupported on curve-on-surface restriction walks; expected FilletSectionMode::NormalSection"
        ),
    ))
}

/// The walking failed: the error status of the spine set, StandardFailure.
fn walking_failure(spine: &SpineHandle) -> Failure {
    lock(spine).set_error_status(ErrorStatus::WalkingFailure);
    Failure::new("PerformSurf : Failed processing!")
}

/// The approximation and the storage of a walked line, how it is approximated.
struct Storage<'a> {
    kind: LineFunction,
    faces: (Handle<dyn Adaptor3dSurface>, Handle<dyn Adaptor3dSurface>),
    or: Orientation,
    reversed: bool,
    spine: &'a SpineHandle,
}

impl ChFi3dFilBuilder {
    /// The settings of a walking on restrictions of `PerformSurf`.
    fn perform_rst_walk<'a>(call: &'a RstCall<'a>, out: &SurfOut) -> RstWalk<'a> {
        RstWalk {
            hguide: call.guide,
            pfirst: out.first,
            walk: call.walk,
            soldep: call.soldep,
            nb_sec_min: 3,
            rec: call.rec,
        }
    }

    /// `CompleteData` of a line walked with `func` and whether the fillet may degenerate
    /// there; StandardFailure when the approximation fails.
    fn store_rst_line<F: BlendAppFunction + 'static>(
        &mut self,
        data: &SurfDataHandle,
        func: &Shared<F>,
        lin: &BRepBlendLineHandle,
        st: Storage<'_>,
    ) -> Result<bool, Failure> {
        let app: SharedAppFunction = func.clone();
        let done = self.base.complete_data(
            data,
            (st.kind, &app),
            lin,
            (&st.faces.0, &st.faces.1),
            st.or,
            [false; 4],
            st.reversed,
        )?;
        self.base.done = done;
        if !done {
            return Err(Failure::new("PerformSurf : Failed approximation!"));
        }
        Ok(lock(func).get_minimal_distance()? <= 100. * self.base.tolapp3d)
    }

    /// The surface-restriction `PerformSurf` with the functions `parts`: the walking from
    /// the surface side `sides.0` to the restriction side `sides.1`, then the storage; the
    /// line, whether it may degenerate, and the decrochement.
    fn perform_with_surf_rst<F: SurfRstFillet>(
        &mut self,
        data: &SurfDataHandle,
        mut parts: SurfRstParts<F>,
        sides: [(&WalkSide, &crate::brep_blend::WalkingDomain); 2],
        w: &RstWalk<'_>,
        out: &mut SurfOut,
        st: Storage<'_>,
    ) -> Result<(BRepBlendLineHandle, bool, bool), Failure> {
        let [(ws, wi), (wr, ri)] = sides;
        let mut lin = None;
        let (done, decroch) = {
            let mut f = lock(&parts.func);
            self.base.walk_surf_rst(
                Some(data),
                ((&ws.s, &ws.rst, wi), (&wr.s, &wr.rst, ri)),
                &mut *f,
                (&mut *parts.finv, &mut *parts.finvp, &mut *parts.finvc),
                w,
                out,
                &mut lin,
            )?
        };
        self.base.done = done;
        if !done {
            return Err(walking_failure(st.spine));
        }
        let lin = lin.ok_or_else(|| walking_failure(st.spine))?;
        let maybesingular = self.store_rst_line(data, &parts.func, &lin, st)?;
        Ok((lin, maybesingular, decroch))
    }

    /// The `PerformSurf` overloads with one side on a restriction (`rst_on_first`: the
    /// first side, else the second).
    pub(super) fn perform_surf_on_rst(
        &mut self,
        seq: &mut Vec<SurfDataHandle>,
        call: &RstCall<'_>,
        out: &mut SurfOut,
        decroch: &mut [bool; 2],
        rst_on_first: bool,
    ) -> Result<(), Failure> {
        reject_rolling_ball_rst(self.section_mode, "PerformSurf on a restriction")?;
        require_circular_law(call.spine, "PerformSurf on a restriction")?;
        let data = seq
            .first()
            .cloned()
            .ok_or_else(|| Failure::out_of_range("PerformSurf: no surface data"))?;
        let radius = constant_radius(call.spine, NOT_FILLET)?;
        let (surf_side, rst_side) = if rst_on_first {
            (&call.side2, &call.side1)
        } else {
            (&call.side1, &call.side2)
        };
        let refs = rst_refs(rst_side)?;
        let settings = FunctionSettings {
            guide: call.guide,
            choix: call.choix,
            shape: self.section_shape,
        };
        let w = Self::perform_rst_walk(call, out);
        let (ws, wr) = (WalkSide::of(surf_side), WalkSide::of(rst_side));
        let sides = [(&ws, surf_side.i), (&wr, rst_side.i)];
        let st = Storage {
            kind: LineFunction::SurfRst,
            faces: (call.side1.s.upcast(), call.side2.s.upcast()),
            or: surf_side.s.face().orientation(),
            reversed: rst_on_first,
            spine: call.spine,
        };
        let (lin, maybesingular, dec) = if let Some(rad) = radius {
            let parts = surf_rst_const(surf_side.s, surf_side.orientation, &refs, rad, &settings)?;
            self.perform_with_surf_rst(&data, parts, sides, &w, out, st)?
        } else {
            let law = law_of(call.spine, call.guide)?;
            let parts = surf_rst_evol(surf_side.s, surf_side.orientation, &refs, &law, &settings)?;
            self.perform_with_surf_rst(&data, parts, sides, &w, out, st)?
        };
        decroch[if rst_on_first { 0 } else { 1 }] = dec;
        if maybesingular {
            self.split_surf(seq, &lin)?;
        }
        Ok(())
    }

    /// The restriction-restriction `PerformSurf` with the functions `parts`.
    fn perform_with_rst_rst<F: RstRstFillet>(
        &mut self,
        data: &SurfDataHandle,
        mut parts: RstRstParts<F>,
        call: &RstCall<'_>,
        w: &RstWalk<'_>,
        out: &mut SurfOut,
    ) -> Result<(BRepBlendLineHandle, bool, [bool; 2]), Failure> {
        let (w1, w2) = (WalkSide::of(&call.side1), WalkSide::of(&call.side2));
        let mut lin = None;
        let (done, decroch) = {
            let mut f = lock(&parts.func);
            let [f1, f2] = &mut parts.finv;
            let [p1, p2] = &mut parts.finvp;
            self.base.walk_rst_rst(
                Some(data),
                (
                    (&w1.s, &w1.rst, call.side1.i),
                    (&w2.s, &w2.rst, call.side2.i),
                ),
                &mut *f,
                ([&mut **f1, &mut **f2], [&mut **p1, &mut **p2]),
                w,
                out,
                &mut lin,
            )?
        };
        self.base.done = done;
        if !done {
            return Err(walking_failure(call.spine));
        }
        let lin = lin.ok_or_else(|| walking_failure(call.spine))?;
        let st = Storage {
            kind: LineFunction::RstRst,
            faces: (call.side1.s.upcast(), call.side2.s.upcast()),
            or: call.side1.s.face().orientation(),
            reversed: false,
            spine: call.spine,
        };
        let maybesingular = self.store_rst_line(data, &parts.func, &lin, st)?;
        Ok((lin, maybesingular, decroch))
    }

    /// The `PerformSurf` overload with both sides on restrictions.
    pub(super) fn perform_surf_rst_rst_impl(
        &mut self,
        seq: &mut Vec<SurfDataHandle>,
        call: &RstCall<'_>,
        out: &mut SurfOut,
        decroch: &mut [bool; 2],
    ) -> Result<(), Failure> {
        reject_rolling_ball_rst(self.section_mode, "PerformSurf on a restriction")?;
        require_circular_law(call.spine, "PerformSurf on a restriction")?;
        let data = seq
            .first()
            .cloned()
            .ok_or_else(|| Failure::out_of_range("PerformSurf: no surface data"))?;
        let radius = constant_radius(call.spine, NOT_FILLET)?;
        let sides = RstRstSides {
            side1: rst_refs(&call.side1)?,
            or1: call.side1.orientation,
            side2: rst_refs(&call.side2)?,
            or2: call.side2.orientation,
        };
        let settings = FunctionSettings {
            guide: call.guide,
            choix: call.choix,
            shape: self.section_shape,
        };
        let w = Self::perform_rst_walk(call, out);
        let (lin, maybesingular, dec) = if let Some(rad) = radius {
            let parts = rst_rst_const(&sides, rad, &settings)?;
            self.perform_with_rst_rst(&data, parts, call, &w, out)?
        } else {
            let law = law_of(call.spine, call.guide)?;
            let parts = rst_rst_evol(&sides, &law, &settings)?;
            self.perform_with_rst_rst(&data, parts, call, &w, out)?
        };
        *decroch = dec;
        if maybesingular {
            self.split_surf(seq, &lin)?;
        }
        Ok(())
    }

    /// Solves a single `SurfRst` first section at `par` for a keep-edge overflow start.
    #[allow(clippy::too_many_arguments, clippy::type_complexity)]
    pub(super) fn perform_first_section_surf_rst_impl(
        &self,
        spine: &SpineHandle,
        hguide: &Handle<ElSpine>,
        choix: i32,
        surf_side: (
            &Handle<martensite_tkbrep::brep_adaptor::BRepAdaptorSurface>,
            Orientation,
            &crate::brep_blend::WalkingDomain,
        ),
        rst_side: (
            &Handle<martensite_tkbrep::brep_adaptor::BRepAdaptorSurface>,
            &Handle<martensite_tkbrep::brep_adaptor::BRepAdaptorCurve2d>,
            &Handle<martensite_tkbrep::brep_adaptor::BRepAdaptorSurface>,
            &Handle<martensite_tkbrep::brep_adaptor::BRepAdaptorCurve2d>,
        ),
        par: f64,
        soldep: &mut martensite_tkmath::math::Vector<'static>,
    ) -> Result<bool, Failure> {
        use martensite_tkg2d::adaptor2d::Adaptor2dCurve2d;
        use martensite_tkg3d::top_abs::State as TopState;
        use martensite_tkmath::gp::Point2;
        use martensite_tkmath::math::{FunctionSetRoot, Vector};

        require_circular_law(spine, "PerformFirstSection on a restriction")?;
        reject_rolling_ball_rst(self.section_mode, "PerformFirstSection on a restriction")?;
        let radius = constant_radius(spine, NOT_FILLET)?;
        let (hs_fv, hc, hs_ov, hcref) = rst_side;
        let rst_ref = RstRef {
            pc: hc,
            sref: hs_ov,
            pcref: hcref,
        };
        let refs = super::functions::RstSideRefs {
            surf: hs_fv,
            rst: &rst_ref,
        };
        let settings = FunctionSettings {
            guide: hguide,
            choix,
            shape: self.section_shape,
        };
        fn solve_fn<F: SurfRstFillet>(
            func: &mut F,
            par: f64,
            tol3d: f64,
            tol2d: f64,
            hc: &Handle<martensite_tkbrep::brep_adaptor::BRepAdaptorCurve2d>,
            surf_dom: &crate::brep_blend::WalkingDomain,
            soldep: &mut Vector<'static>,
        ) -> Result<bool, Failure> {
            func.set_param(par)?;
            let mut tol = Vector::with_bounds(1, 3)?;
            let mut inf = Vector::with_bounds(1, 3)?;
            let mut sup = Vector::with_bounds(1, 3)?;
            func.get_tolerance(&mut tol, tol3d.min(1.0e-5))?;
            func.get_bounds(&mut inf, &mut sup)?;
            let mut solver = FunctionSetRoot::new(func, &tol, 30)?;
            solver.perform_bounded(func, soldep, &inf, &sup, false)?;
            func.take_failure()?;
            if !solver.is_done() {
                return Ok(false);
            }
            let root = solver.root()?;
            if !func.is_solution(root, tol3d)? {
                return Ok(false);
            }
            let w_rst = root[3];
            let (wf, wl) = (hc.first_parameter()?, hc.last_parameter()?);
            if w_rst < wf - tol2d || w_rst > wl + tol2d {
                return Ok(false);
            }
            let p_surf = Point2::new(root[1], root[2]);
            let state = surf_dom.classify(p_surf, tol2d, false)?;
            if state != TopState::In && state != TopState::On {
                return Ok(false);
            }
            soldep[1] = root[1];
            soldep[2] = root[2];
            soldep[3] = w_rst.clamp(wf, wl);
            Ok(true)
        }
        if let Some(rad) = radius {
            let parts = surf_rst_const(surf_side.0, surf_side.1, &refs, rad, &settings)?;
            let mut f = lock(&parts.func);
            solve_fn(
                &mut *f,
                par,
                self.base.tolapp3d,
                self.base.tol2d,
                hc,
                surf_side.2,
                soldep,
            )
        } else {
            let law = law_of(spine, hguide)?;
            let parts = surf_rst_evol(surf_side.0, surf_side.1, &refs, &law, &settings)?;
            let mut f = lock(&parts.func);
            solve_fn(
                &mut *f,
                par,
                self.base.tolapp3d,
                self.base.tol2d,
                hc,
                surf_side.2,
                soldep,
            )
        }
    }
}
