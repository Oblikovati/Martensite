//! The fillets between two faces: the first section and the walking, approximated and
//! stored, split where the fillet degenerates.
use super::simul::law_of;
use super::{
    ChFi3dFilBuilder, FilletSectionMode, constant_radius, section_law_of, setback_distances_of,
};
use crate::blend::{BlendAppFunction, BlendFuncInv, BlendFunction};
use crate::blend_func::{
    AsymFillet, ChamfInv, ConstRad, ConstRadInv, EvolRad, EvolRadInv, GenChamfInvFunction,
    SECTION_LAW_DECLINE,
};
use crate::brep_blend::{BRepBlendWalking, SharedAppFunction, WalkingDomain};
use crate::chfi_ds::{ElSpine, Shared, SpineHandle, SurfDataHandle, lock, shared};
use crate::chfi3d::builder::{ComputeCall, LineFunction, SurfCall, SurfOut};
use martensite_tkbrep::brep_adaptor::BRepAdaptorSurface;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg3d::adaptor3d::{Adaptor3dCurve, Adaptor3dSurface};
use martensite_tkg3d::top_abs::State;
use martensite_tkgeombase::extrema::GenLocateExtPS;
use martensite_tkmath::gp::Point3;
use martensite_tkmath::math::Vector;

const NOT_FILLET: &str = "PerformSurf : this is not the spine of a fillet";

/// Rejects non-circular section laws and asymmetric setbacks when `RollingBall` mode is
/// active, naming the offending configuration with `SECTION_LAW_DECLINE`.
pub(super) fn check_rolling_ball_law(
    mode: FilletSectionMode,
    spine: &SpineHandle,
    operation: &str,
) -> Result<(), Failure> {
    if mode != FilletSectionMode::RollingBall {
        return Ok(());
    }
    if let Some((d1, d2)) = setback_distances_of(spine) {
        return Err(Failure::with_message(
            SECTION_LAW_DECLINE,
            &format!(
                "{operation}: asymmetric setbacks ({d1}, {d2}) are unsupported in RollingBall mode; expected SectionLaw::Circular with symmetric radius"
            ),
        ));
    }
    let law = section_law_of(spine);
    if law.is_circular() {
        return Ok(());
    }
    Err(Failure::with_message(
        SECTION_LAW_DECLINE,
        &format!(
            "{operation}: non-circular section law {law:?} is unsupported in RollingBall mode; expected SectionLaw::Circular"
        ),
    ))
}

/// Projects `p` onto `s` starting from `(u, v)` to seed an asymmetric first section.
fn locate_on_surface(
    s: &Handle<BRepAdaptorSurface>,
    p: Point3,
    (u, v): (f64, f64),
    tol: f64,
) -> Result<Option<(f64, f64)>, Failure> {
    let surf = s
        .get()
        .ok_or_else(|| Failure::with_message("Standard_NullObject", "PerformFirstSection"))?;
    let mut proj = GenLocateExtPS::new(surf, tol, tol);
    proj.perform(p, u, v, false)?;
    if !proj.is_done() {
        return Ok(None);
    }
    Ok(Some(proj.point()?.parameter()))
}

/// Steps `(d1, d2)` from the guide point along the section tangents and projects onto
/// `(hs1, hs2)` to seed `soldep` for `AsymFillet` (mirroring `ChFi3dChBuilder`).
#[allow(clippy::too_many_arguments)]
fn seed_asymmetric_start(
    func: &mut AsymFillet,
    hguide: &Handle<ElSpine>,
    (hs1, hs2): (&Handle<BRepAdaptorSurface>, &Handle<BRepAdaptorSurface>),
    (d1, d2, choix): (f64, f64, i32),
    par: f64,
    tolesp: f64,
    soldep: &mut Vector<'static>,
) -> Result<(), Failure> {
    let (ptgui, d1gui) = hguide.d1(par)?;
    func.set_param(par)?;
    let frames = func.tangent(soldep[1], soldep[2], soldep[3], soldep[4])?;
    let (mut tgf, mut tgl) = (frames.tg_first, frames.tg_last);
    let (mut rev1, mut rev2) = (choix % 2 == 1, choix % 2 != 1);
    if tgf.crossed(d1gui).dot(tgl) < 0. {
        rev1 = !rev1;
        rev2 = !rev2;
    }
    if rev1 {
        tgf.reverse();
    }
    if rev2 {
        tgl.reverse();
    }
    let pt1 = Point3::from(ptgui.xyz() + *tgf.xyz() * d1);
    let pt2 = Point3::from(ptgui.xyz() + *tgl.xyz() * d2);
    let tol = tolesp * 1.0e2;
    if let Some((u, v)) = locate_on_surface(hs1, pt1, (soldep[1], soldep[2]), tol)? {
        soldep[1] = u;
        soldep[2] = v;
    }
    if let Some((u, v)) = locate_on_surface(hs2, pt2, (soldep[3], soldep[4]), tol)? {
        soldep[3] = u;
        soldep[4] = v;
    }
    Ok(())
}

impl ChFi3dFilBuilder {
    /// `PerformFirstSection(Spine, HGuide, Choix, S1, S2, I1, I2, Par, SolDep, Pos1,
    /// Pos2)`: the first section of the walking at `par` with the fillet function.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn perform_first_section_impl(
        &self,
        spine: &SpineHandle,
        hguide: &Handle<ElSpine>,
        choix: i32,
        (hs1, hs2): (&Handle<BRepAdaptorSurface>, &Handle<BRepAdaptorSurface>),
        (i1, i2): (&WalkingDomain, &WalkingDomain),
        par: f64,
        soldep: &mut Vector<'static>,
    ) -> Result<(bool, State, State), Failure> {
        check_rolling_ball_law(self.section_mode, spine, "PerformFirstSection")?;
        let tol_guide = hguide.resolution(self.base.tolapp3d)?;
        let s1: Handle<dyn Adaptor3dSurface> = hs1.upcast();
        let s2: Handle<dyn Adaptor3dSurface> = hs2.upcast();
        let guide: Handle<dyn Adaptor3dCurve> = hguide.upcast();
        let mut walk = BRepBlendWalking::new(&s1, &s2, i1, i2, hguide);
        let tols = (self.base.tolapp3d, tol_guide);
        if let Some((d1, d2)) = setback_distances_of(spine) {
            let mut func = AsymFillet::new(&s1, &s2, &guide);
            func.set_distances(d1, d2, choix);
            func.set_section_law(section_law_of(spine));
            seed_asymmetric_start(
                &mut func,
                hguide,
                (hs1, hs2),
                (d1, d2, choix),
                par,
                self.base.tolesp,
                soldep,
            )?;
            return walk.perform_first_section(&mut func, par, soldep, tols);
        }
        let radius = constant_radius(spine, NOT_FILLET)?;
        if let Some(rad) = radius {
            let mut func = ConstRad::new(&s1, &s2, &guide)?;
            func.set_radius(rad, choix);
            func.set_shape(self.section_shape);
            func.set_section_law(section_law_of(spine));
            func.set_section_mode(self.section_mode);
            walk.perform_first_section(&mut func, par, soldep, tols)
        } else {
            let mut func = EvolRad::new(&s1, &s2, &guide, &law_of(spine, hguide)?)?;
            func.set_choix(choix);
            func.set_shape(self.section_shape);
            func.set_section_law(section_law_of(spine));
            func.set_section_mode(self.section_mode);
            walk.perform_first_section(&mut func, par, soldep, tols)
        }
    }

    /// The two-surface `PerformSurf`: the walking of the fillet (asymmetric setbacks,
    /// constant radius, or evolutive radius), its approximation stored in the first
    /// surface data, and its split where the sections degenerate; false when the walking
    /// fails (a recovery is possible).
    pub(super) fn perform_surf_impl(
        &mut self,
        seq: &mut Vec<SurfDataHandle>,
        call: &SurfCall<'_>,
        out: &mut SurfOut,
    ) -> Result<bool, Failure> {
        check_rolling_ball_law(self.section_mode, call.spine, "PerformSurf")?;
        let data = seq
            .first()
            .cloned()
            .ok_or_else(|| Failure::out_of_range("PerformSurf: no surface data"))?;
        let or = call.s1.face().orientation();
        let pfirst = out.first;
        self.base.extend_ends_to_spine(call.spine, out)?;
        let s1: Handle<dyn Adaptor3dSurface> = call.s1.upcast();
        let s2: Handle<dyn Adaptor3dSurface> = call.s2.upcast();
        let guide: Handle<dyn Adaptor3dCurve> = call.guide.upcast();
        let ccall = ComputeCall {
            hguide: call.guide,
            spine: Some(call.spine),
            s1: &s1,
            i1: call.i1,
            s2: &s2,
            i2: call.i2,
            pfirst,
            walk: call.walk,
            soldep: call.soldep,
            rec: (call.rec_on_s1, call.rec_on_s2),
        };
        let lin = if let Some((d1, d2)) = setback_distances_of(call.spine) {
            let mut func = AsymFillet::new(&s1, &s2, &guide);
            let mut finv = ChamfInv::new(&s1, &s2, &guide);
            func.set_distances(d1, d2, call.choix);
            finv.set_distances(d1, d2, call.choix);
            func.set_section_law(section_law_of(call.spine));
            self.walk_and_store(&data, &ccall, shared(func), &mut finv, out, or)?
        } else if let Some(rad) = constant_radius(call.spine, NOT_FILLET)? {
            let mut func = ConstRad::new(&s1, &s2, &guide)?;
            let mut finv = ConstRadInv::new(&s1, &s2, &guide);
            func.set_radius(rad, call.choix);
            finv.set_radius(rad, call.choix);
            func.set_shape(self.section_shape);
            func.set_section_law(section_law_of(call.spine));
            func.set_section_mode(self.section_mode);
            finv.set_section_mode(self.section_mode);
            self.walk_and_store(&data, &ccall, shared(func), &mut finv, out, or)?
        } else {
            let law = law_of(call.spine, call.guide)?;
            let mut func = EvolRad::new(&s1, &s2, &guide, &law)?;
            let mut finv = EvolRadInv::new(&s1, &s2, &guide, &law);
            func.set_choix(call.choix);
            finv.set_choix(call.choix);
            func.set_shape(self.section_shape);
            func.set_section_law(section_law_of(call.spine));
            func.set_section_mode(self.section_mode);
            finv.set_section_mode(self.section_mode);
            self.walk_and_store(&data, &ccall, shared(func), &mut finv, out, or)?
        };
        let Some((lin, maybesingular)) = lin else {
            return Ok(false);
        };
        if maybesingular {
            self.split_surf(seq, &lin)?;
        }
        Ok(true)
    }

    /// `ComputeData` then `CompleteData` with the function `func`: the line and whether
    /// the fillet may degenerate (`GetMinimalDistance() <= 100 * tolapp3d`), None when
    /// the walking fails; StandardFailure when the approximation fails.
    fn walk_and_store<F: BlendFunction + 'static>(
        &mut self,
        data: &SurfDataHandle,
        ccall: &ComputeCall<'_>,
        func: Shared<F>,
        finv: &mut dyn BlendFuncInv,
        out: &mut SurfOut,
        or: martensite_tkg3d::top_abs::Orientation,
    ) -> Result<Option<(crate::brep_blend::BRepBlendLineHandle, bool)>, Failure> {
        let mut lin = None;
        let (done, g) = {
            let mut f = lock(&func);
            self.base
                .compute_data(data, ccall, &mut lin, (&mut *f, finv), out)?
        };
        self.base.done = done;
        if !done {
            return Ok(None);
        }
        let lin = lin.ok_or_else(|| Failure::new("PerformSurf : Failed processing!"))?;
        let app: SharedAppFunction = func.clone();
        let done = self.base.complete_data(
            data,
            (LineFunction::Surfaces, &app),
            &lin,
            (ccall.s1, ccall.s2),
            or,
            g,
            false,
        )?;
        self.base.done = done;
        if !done {
            return Err(Failure::new("PerformSurf : Failed approximation!"));
        }
        let maybesingular = lock(&func).get_minimal_distance()? <= 100. * self.base.tolapp3d;
        Ok(Some((lin, maybesingular)))
    }
}
