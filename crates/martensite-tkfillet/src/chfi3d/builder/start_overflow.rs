//! Phase 3 of `StartSol`: when a fillet radius exceeds an adjacent face's width so the
//! rolling ball overflows across a non-tangent boundary edge, start directly in keep-edge
//! (`SurfRst`) mode with the ball tangent to the wide face and riding the sharp boundary
//! edge of the narrow face.
use super::ChFi3dBuilderOps;
use super::compute::spine_of;
use super::faces_search::{curve_on_surface, guide_plane, pcurve_value, projection};
use super::on_el_spine::Walk;
use super::start_obstacle::edge_in_face;
use super::start_sol::soldep_of;
use crate::brep_blend::WalkingDomain;
use crate::chfi_ds::{ElSpine, ErrorStatus, SpineHandle, StripeHandle, lock};
use crate::chfi3d::{inter_plane_edge, is_tangent_faces};
use martensite_tkbrep::brep_adaptor::{BRepAdaptorCurve, BRepAdaptorCurve2d, BRepAdaptorSurface};
use martensite_tkbrep::topexp::Explorer;
use martensite_tkbrep::topods::{self, Edge, Face};
use martensite_tkernel::precision;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg2d::adaptor2d::Adaptor2dCurve2d;
use martensite_tkg3d::adaptor3d::{Adaptor3dCurve, Adaptor3dSurface};
use martensite_tkg3d::top_abs::{Orientation, ShapeEnum, State};
use martensite_tkgeombase::extrema::ExtPC;
use martensite_tkmath::geom_abs::Shape as Continuity;
use martensite_tkmath::gp::{Point2, Point3};
use martensite_tkmath::math::Vector;
use martensite_tktopalgo::brep_top_adaptor::BRepTopAdaptorTopolTool;
use std::rc::Rc;

/// A candidate sharp boundary edge on an overflowing face (`f_ov`) leading to `fv`.
struct KeepEdgeCandidate {
    ecur: Edge,
    newedge: Edge,
    fv: Face,
    winter: f64,
    dist2: f64,
}

/// Collects sharp (non-G1) boundary edges of `f_ov` (other than `cured` and any edge
/// belonging to another filleted contour) cut by `plane`, sorted by squared distance
/// from the intersection point to `papp`.
fn sharp_boundary_candidates(
    f_ov: &Face,
    cured: &Edge,
    plane: &Handle<dyn Adaptor3dSurface>,
    papp: Point3,
    ef_map: &crate::chfi_ds::Map,
    tol3d: f64,
    is_filleted: impl Fn(&Edge) -> Result<bool, Failure>,
) -> Result<Vec<KeepEdgeCandidate>, Failure> {
    let mut out = Vec::new();
    let mut ex = Explorer::new(f_ov.as_ref(), ShapeEnum::Edge, ShapeEnum::Shape)?;
    while ex.more() {
        let ecur = topods::edge(ex.current())?;
        ex.next()?;
        if ecur.is_same(cured) || is_filleted(&ecur)? {
            continue;
        }
        let hc = Handle::new(BRepAdaptorCurve::with_edge(&ecur)?);
        let tolc = hc.resolution(tol3d)?;
        let hca: Handle<dyn Adaptor3dCurve> = hc.upcast();
        let Some(winter) = inter_plane_edge(plane, &hca, true, tolc)? else {
            continue;
        };
        let dist2 = hc.value(winter)?.square_distance(&papp);
        for s in ef_map.find_from_key(ecur.as_ref())?.iter() {
            let fv = topods::face(s)?;
            if fv.is_same(f_ov) || is_tangent_faces(&ecur, &fv, f_ov, Continuity::G1)? {
                continue;
            }
            if curve_on_surface(&ecur, f_ov)?.is_null() {
                continue;
            }
            let mut newface = fv.clone();
            newface.set_orientation(Orientation::Forward);
            let newedge = edge_in_face(&newface, &ecur)?;
            if newedge.is_null() || curve_on_surface(&newedge, &fv)?.is_null() {
                continue;
            }
            out.push(KeepEdgeCandidate {
                ecur: ecur.clone(),
                newedge,
                fv,
                winter,
                dist2,
            });
            break;
        }
    }
    out.sort_by(|a, b| a.dist2.total_cmp(&b.dist2));
    Ok(out)
}

/// Builds the 3-vector initial guess `[u_keep, v_keep, w_rst]` for `SurfRst`.
fn surf_rst_soldep(p_keep: Point2, w_rst: f64) -> Result<Vector<'static>, Failure> {
    let mut v = Vector::with_bounds(1, 3)?;
    v[1] = p_keep.x();
    v[2] = p_keep.y();
    v[3] = w_rst;
    Ok(v)
}

impl dyn ChFi3dBuilderOps + '_ {
    /// Tries starting in keep-edge (`SurfRst`) mode with side `ons` (1 or 2) riding a sharp
    /// boundary edge of its overflowing face while the other side stays tangent to its face.
    #[allow(clippy::too_many_arguments)]
    fn try_overflow_side(
        &self,
        stripe: &StripeHandle,
        spine: &SpineHandle,
        hguide: &Handle<ElSpine>,
        wk: &mut Walk,
        its: (&Rc<BRepTopAdaptorTopolTool>, &Rc<BRepTopAdaptorTopolTool>),
        ons: i32,
        cured: &Edge,
        (f1, f2): (&Face, &Face),
        (p1, p2): (Point2, Point2),
        w: f64,
    ) -> Result<bool, Failure> {
        let (p, v) = hguide.d1(w)?;
        let plane = guide_plane(p, v)?;
        let (f_ov, f_keep, p_keep) = if ons == 1 { (f1, f2, p2) } else { (f2, f1, p1) };
        let hs_ov = Handle::new(BRepAdaptorSurface::with_face(f_ov, true)?);
        let papp = hs_ov
            .value(
                if ons == 1 { p1.x() } else { p2.x() },
                if ons == 1 { p1.y() } else { p2.y() },
            )
            .unwrap_or(p);
        let candidates = sharp_boundary_candidates(
            f_ov,
            cured,
            &plane,
            papp,
            &self.base().my_ef_map,
            self.base().tolapp3d,
            |edge| Ok(self.base().contains(edge)? != 0),
        )?;
        let hs_keep = Handle::new(BRepAdaptorSurface::with_face(f_keep, true)?);
        let keep_it = if ons == 1 { its.1 } else { its.0 };
        keep_it.initialize_surface(&hs_keep.upcast())?;
        let keep_domain: WalkingDomain = keep_it.clone();
        let (choix, or_keep) = if ons == 1 {
            let (mut c, _, or2) = self.obstacle_choice(stripe, &hs_ov, &hs_keep, -1);
            c = if c % 2 == 1 { c + 1 } else { c - 1 };
            (c, or2)
        } else {
            let (c, or1, _) = self.obstacle_choice(stripe, &hs_keep, &hs_ov, 1);
            (c, or1)
        };
        for cand in candidates {
            let hs_fv = Handle::new(BRepAdaptorSurface::with_face(&cand.fv, true)?);
            let hc = Handle::new(BRepAdaptorCurve2d::with_edge_on_face(
                &cand.newedge,
                &cand.fv,
            )?);
            let hcref = Handle::new(BRepAdaptorCurve2d::with_edge_on_face(&cand.ecur, f_ov)?);
            let mut sol = surf_rst_soldep(p_keep, cand.winter)?;
            if !self.perform_first_section_surf_rst(
                spine,
                hguide,
                choix,
                (&hs_keep, or_keep, &keep_domain),
                (&hs_fv, &hc, &hs_ov, &hcref),
                w,
                &mut sol,
            )? {
                continue;
            }
            let p_keep_sol = Point2::new(sol[1], sol[2]);
            let w_rst_sol = sol[3];
            let pp_rst = hc.value(w_rst_sol)?;
            let (obs_side, keep_side) = if ons == 1 {
                (&mut wk.side1, &mut wk.side2)
            } else {
                (&mut wk.side2, &mut wk.side1)
            };
            obs_side.hs.initialize(&cand.fv, true)?;
            obs_side.hsref.initialize(f_ov, true)?;
            obs_side.hc = hc;
            obs_side.hcref = hcref;
            obs_side.w = w_rst_sol;
            obs_side.pp = pp_rst;
            obs_side.obstacle = true;
            obs_side.rec_p = false;
            obs_side.rec_s = false;
            obs_side.rec_rst = false;
            keep_side.hs.initialize(f_keep, true)?;
            keep_side.pp = p_keep_sol;
            keep_side.obstacle = false;
            keep_side.rec_p = false;
            keep_side.rec_s = false;
            keep_side.rec_rst = false;
            wk.first = w;
            lock(spine).set_error_status(ErrorStatus::Ok);
            return Ok(true);
        }
        Ok(false)
    }

    /// Fallback for `StartSol`: tries starting in keep-edge (`SurfRst`) mode along the spine
    /// when both direct and G1-neighbour starts fail with `StartsolFailure`.
    pub(super) fn start_sol_overflow(
        &self,
        stripe: &StripeHandle,
        hguide: &Handle<ElSpine>,
        wk: &mut Walk,
        its: (&Rc<BRepTopAdaptorTopolTool>, &Rc<BRepTopAdaptorTopolTool>),
    ) -> Result<bool, Failure> {
        let spine = spine_of(stripe)?;
        let (nbed, wf, wl, pfirst, plast) = {
            let sp = lock(&spine);
            let nbed = sp.nb_edges();
            let (f1, l1) = (sp.first_parameter_of(1)?, sp.last_parameter_of(1)?);
            let (fn_, ln) = (sp.first_parameter_of(nbed)?, sp.last_parameter_of(nbed)?);
            (
                nbed,
                0.9981 * f1 + 0.0019 * l1,
                0.9973 * ln + 0.0027 * fn_,
                f1,
                ln,
            )
        };
        let nbessaimax = (3 * nbed).max(10);
        let inv = 1.0 / f64::from(nbessaimax);
        let els: &dyn Adaptor3dCurve = &**hguide;
        let mut pext = ExtPC::new();
        pext.initialize(els, pfirst, plast, precision::confusion())?;
        let tolapp3d = self.base().tolapp3d;
        let mut hs1 = Handle::new(BRepAdaptorSurface::default());
        let mut hs2 = Handle::new(BRepAdaptorSurface::default());
        // Sample the midpoint first so two-way walking marches cleanly to both ends.
        let mut samples = Vec::with_capacity((nbessaimax + 2) as usize);
        samples.push(0.5);
        for nbessai in 0..=nbessaimax {
            samples.push(f64::from(nbessai) * inv);
        }
        for t in samples {
            let mut w = wf * (1.0 - t) + wl * t;
            let iedge = lock(&spine).index_at(w, true)?;
            let cured = lock(&spine).edges(iedge)?.clone();
            self.base().conex_faces(&spine, iedge, &mut hs1, &mut hs2)?;
            let (f1, f2) = (hs1.face(), hs2.face());
            let choix = self.side_choice(stripe, &hs1, &hs2);
            let woned = lock(&spine).parameter_on_edge(iedge, w, true)?;
            let mut f1f = f1.clone();
            f1f.set_orientation(Orientation::Forward);
            let mut f2f = f2.clone();
            f2f.set_orientation(Orientation::Forward);
            let p1 = pcurve_value(&curve_on_surface(&cured, &f1f)?, woned)?;
            let p2 = pcurve_value(&curve_on_surface(&cured, &f2f)?, woned)?;
            let pnt = lock(&spine).current_elementary_spine(iedge)?.value(woned)?;
            if !projection(&mut pext, pnt, els, &mut w, tolapp3d)? {
                continue;
            }
            its.0.initialize_surface(&hs1.upcast())?;
            its.1.initialize_surface(&hs2.upcast())?;
            let (d1, d2): (WalkingDomain, WalkingDomain) = (its.0.clone(), its.1.clone());
            let mut soldep = soldep_of(p1, p2)?;
            let (_, pos1, pos2) = self.perform_first_section(
                &spine,
                hguide,
                choix,
                (&hs1, &hs2),
                (&d1, &d2),
                w,
                &mut soldep,
            )?;
            let order = if pos2 != State::In && pos1 == State::In {
                [2, 1]
            } else {
                [1, 2]
            };
            for ons in order {
                if self.try_overflow_side(
                    stripe,
                    &spine,
                    hguide,
                    wk,
                    its,
                    ons,
                    &cured,
                    (&f1, &f2),
                    (p1, p2),
                    w,
                )? {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }
}
