//! The cork curve of a corner of one contour and the driver `PerformOneCorner`.
use super::ChFi3dBuilder;
use super::compute::spine_of;
use super::corner_tools::{recale, recale_certified, select_stripe};
use super::one_corner::Cork;
use super::one_corner::OneCorner;
use super::one_corner::pcurve_of;
use super::one_corner::value_2d;
use crate::chfi_ds::{ElSpine, State, lock};
use crate::chfi3d::{
    Arete, IntersectionCurves, boite, bound_fac, bound_surf, compute_arete, compute_curves,
    couture, index_point_in_ds,
};
use martensite_tkbool::top_ope_brep_ds::{
    TopOpeBRepDSCurve, TopOpeBRepDSPoint, TopOpeBRepDSSurface,
};
use martensite_tkbrep::brep::BRepTool;
use martensite_tkbrep::brep_adaptor::BRepAdaptorSurface;
use martensite_tkbrep::topods::{self, Edge, Face};
use martensite_tkernel::precision;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg3d::adaptor3d::{Adaptor3dCurve, Adaptor3dSurface};
use martensite_tkg3d::geom::{GeomBoundedSurface, GeomCurve, GeomSurface, GeomTrimmedCurve};
use martensite_tkg3d::geom_adaptor::{GeomAdaptorCurve, GeomAdaptorSurface};
use martensite_tkg3d::top_abs::Orientation;
use martensite_tkgeomalgo::law::LawFunction;
use martensite_tkgeombase::extrema::{ExtAlgo, ExtCC, ExtFlag, ExtPS};
use martensite_tkgeombase::geom_lib::extend_surf_by_length;
use martensite_tkmath::gp::Point2;

/// Evaluates the conservative canal-circle bow extension `2 * |R| * min(|R'|/|C'|, 0.95)`
/// at parameter `raw_w` clamped into `els`'s domain.
fn eval_bow_floor(els: &ElSpine, law: &dyn LawFunction, raw_w: f64) -> Result<f64, Failure> {
    let w = raw_w.clamp(els.first_parameter()?, els.last_parameter()?);
    let (r_end, dr_end) = law.d1(w)?;
    let (_, d1_spine) = els.d1(w)?;
    let speed = d1_spine.magnitude();
    if speed <= 1.0e-12 || !r_end.is_finite() || !dr_end.is_finite() {
        return Ok(0.0);
    }
    let slope = (dr_end.abs() / speed).min(0.95);
    Ok(2.0 * r_end.abs() * slope)
}

impl ChFi3dBuilder {
    /// The cork: the intersection of the fillet with the face at the end between the ends
    /// of the fillet, split where it crosses the seam of the face.
    pub(super) fn cork_curve(&mut self, oc: &OneCorner) -> Result<Cork, Failure> {
        let hgs: Handle<dyn Adaptor3dSurface> = bound_surf(&self.ds, &oc.fd, 1, 2)?.cast();
        let (cv1, cv2, ic1, ic2) = {
            let g = lock(&oc.fd);
            (
                g.vertex(oc.isfirst, 1).clone(),
                g.vertex(oc.isfirst, 2).clone(),
                g.is_on_curve1().then(|| g.index_of_c1()).transpose()?,
                g.is_on_curve2().then(|| g.index_of_c2()).transpose()?,
            )
        };
        let uv_on_fv =
            |cv: &crate::chfi_ds::CommonPoint, _ic: Option<i32>| -> Result<Point2, Failure> {
                if cv.is_on_arc()
                    && super::find_face::contain_e(&oc.fv, cv.arc()?)?
                    && let Ok(pc) = pcurve_of(cv.arc()?, &oc.fv)
                    && let Ok(uv) = value_2d(&pc, cv.parameter_on_arc()?)
                {
                    return Ok(uv);
                }
                let ext = martensite_tkgeombase::extrema::ExtPS::with_surface(
                    cv.point(),
                    &*oc.hbs,
                    self.tol2d,
                    self.tol2d,
                    martensite_tkgeombase::extrema::ExtFlag::Min,
                    martensite_tkgeombase::extrema::ExtAlgo::Grad,
                )?;
                if ext.is_done() && ext.nb_ext()? > 0 {
                    let mut best = (f64::INFINITY, Point2::default());
                    for k in 1..=ext.nb_ext()? {
                        let d2 = ext.square_distance(k)?;
                        if d2 < best.0 {
                            let (u, v) = ext.point(k)?.parameter();
                            best = (d2, Point2::new(u, v));
                        }
                    }
                    return Ok(best.1);
                }
                Err(Failure::with_message(
                    "Standard_ConstructionError",
                    "Failed to get p-curve of edge",
                ))
            };
        let mut pfac1 = if oc.onsame && oc.ifop == 1 {
            oc.p2dbout
        } else {
            uv_on_fv(&cv1, ic1)?
        };
        let mut pfac2 = if oc.onsame && oc.ifop == 2 {
            oc.p2dbout
        } else {
            uv_on_fv(&cv2, ic2)?
        };
        let pfil1 = Self::fillet_end_point(&oc.fd, 1, oc.isfirst)?;
        let pfil2 = Self::fillet_end_point(&oc.fd, 2, oc.isfirst)?;
        let seam_edge = couture(&oc.fv)?;
        if oc.onsame {
            recale(&oc.hbs, &mut pfac1, &mut pfac2, oc.ifad == 1)?;
        } else if seam_edge.is_some() {
            let mid_fil =
                hgs.value(0.5 * (pfil1.x() + pfil2.x()), 0.5 * (pfil1.y() + pfil2.y()))?;
            recale_certified(&oc.hbs, &mut pfac1, &mut pfac2, mid_fil)?;
        }
        let pardeb = [pfil1.x(), pfil1.y(), pfac1.x(), pfac1.y()];
        let parfin = [pfil2.x(), pfil2.y(), pfac2.x(), pfac2.y()];
        bound_fac(&oc.hbs, boite(pfac1, pfac2), true)?;
        let hbs: Handle<dyn Adaptor3dSurface> = oc.hbs.upcast();
        let mut out = IntersectionCurves::default();
        if !compute_curves(
            (&hgs, &hbs),
            (pardeb, parfin),
            (self.tolapp3d, self.tol2d),
            // The native default wholeCurv = true.
            true,
            &mut out,
        )? && !self.cork_curve_extended(oc, (&hgs, &hbs), (pardeb, parfin), &mut out)?
        {
            return Err(Failure::new("OneCorner : echec calcul intersection"));
        }
        let c = out.c3d.get().ok_or_else(|| Failure::new("OneCorner"))?;
        let mut cork = Cork {
            udeb: c.first_parameter(),
            ufin: c.last_parameter(),
            cc: out.c3d.clone(),
            ps: out.pc1,
            pc: out.pc2,
            tolreached: out.tolreached,
            ..Cork::default()
        };
        if let Some(edgecouture) = seam_edge {
            cork.edgecouture = edgecouture.clone();
            if !BRepTool::degenerated(&edgecouture)? {
                self.split_at_seam(&mut cork, &edgecouture)?;
            }
        }
        Ok(cork)
    }

    /// Fallback when a bounded (BSpline) fillet surface stops slightly short of `oc.fv`:
    /// extend the fillet along V at the `oc.isfirst` end, re-project the corner endpoints,
    /// intersect, and publish the extended surface into `self.ds`.
    fn cork_curve_extended(
        &mut self,
        oc: &OneCorner,
        (hgs, hbs): (&Handle<dyn Adaptor3dSurface>, &Handle<dyn Adaptor3dSurface>),
        (pardeb, parfin): ([f64; 4], [f64; 4]),
        out: &mut IntersectionCurves,
    ) -> Result<bool, Failure> {
        let isurf = lock(&oc.fd).surf();
        let surf = self.ds.surface(isurf).surface().clone();
        let mut s1: Handle<dyn GeomBoundedSurface> = surf.cast();
        if s1.is_null() {
            return Ok(false);
        }
        let (Some(gs), Some(bs)) = (hgs.get(), hbs.get()) else {
            return Ok(false);
        };
        let p_bs1 = bs.value(pardeb[2], pardeb[3])?;
        let p_bs2 = bs.value(parfin[2], parfin[3])?;
        let d1 = gs.value(pardeb[0], pardeb[1])?.distance(&p_bs1);
        let d2 = gs.value(parfin[0], parfin[1])?.distance(&p_bs2);
        let bow = self.canal_bow_extension(oc)?;
        let length = (10.0 * d1.max(d2)).max(bow).max(10.0 * self.tolapp3d);
        let (_, _, v0, v1) = surf
            .get()
            .ok_or_else(|| Failure::new("cork_curve_extended"))?
            .bounds();
        let after = (pardeb[1] - v1).abs() < (pardeb[1] - v0).abs();
        extend_surf_by_length(&mut s1, length, 1, false, after)?;
        let gs1: Handle<dyn GeomSurface> = s1.upcast();
        let hgs_ext: Handle<dyn Adaptor3dSurface> =
            Handle::new(GeomAdaptorSurface::with_surface(&gs1)?).into_upcast();
        let proj_on_ext = |pt: martensite_tkmath::gp::Point3,
                           fallback: (f64, f64)|
         -> Result<(f64, f64), Failure> {
            let ext = ExtPS::with_surface(
                pt,
                hgs_ext
                    .get()
                    .ok_or_else(|| Failure::new("cork_curve_extended"))?,
                self.tol2d,
                self.tol2d,
                ExtFlag::Min,
                ExtAlgo::Grad,
            )?;
            if !ext.is_done() || ext.nb_ext()? == 0 {
                return Ok(fallback);
            }
            let mut best = (f64::INFINITY, fallback);
            for k in 1..=ext.nb_ext()? {
                let sq = ext.square_distance(k)?;
                if sq < best.0 {
                    best = (sq, ext.point(k)?.parameter());
                }
            }
            Ok(best.1)
        };
        let (u1, v1) = proj_on_ext(p_bs1, (pardeb[0], pardeb[1]))?;
        let (u2, v2) = proj_on_ext(p_bs2, (parfin[0], parfin[1]))?;
        let pd = [u1, v1, pardeb[2], pardeb[3]];
        let pf = [u2, v2, parfin[2], parfin[3]];
        if !compute_curves(
            (&hgs_ext, hbs),
            (pd, pf),
            (self.tolapp3d, self.tol2d),
            true,
            out,
        )? {
            return Ok(false);
        }
        let tol = self.ds.surface(isurf).tolerance();
        *self.ds.change_surface(isurf) = TopOpeBRepDSSurface::new(&gs1, tol);
        Ok(true)
    }

    /// Conservative V-extension floor covering the tilted canal characteristic circle bow
    /// (`2 * |R| * min(|R'|/|C'|, 0.95)`) when an evolutive fillet ends on a face (#699).
    fn canal_bow_extension(&self, oc: &OneCorner) -> Result<f64, Failure> {
        let spine = spine_of(&oc.stripe)?;
        let sp = lock(&spine);
        let Some(fsp) = sp.as_fil_spine() else {
            return Ok(0.0);
        };
        if fsp.is_constant() || fsp.nb_edges() <= 0 {
            return Ok(0.0);
        }
        let els_list = fsp.el_spines();
        let els = if oc.isfirst {
            els_list.first()
        } else {
            els_list.last()
        };
        let Some(els) = els else { return Ok(0.0) };
        let law_handle = fsp.law(els)?;
        let (Some(live_els), Some(live_law)) = (els.get(), law_handle.get()) else {
            return Ok(0.0);
        };
        let raw_w = if oc.isfirst {
            fsp.first_parameter().max(0.0)
        } else {
            fsp.last_parameter_of(fsp.nb_edges())?
        };
        eval_bow_floor(live_els, live_law, raw_w)
    }

    /// The cork split at the seam of the face when it crosses it inside.
    pub(super) fn split_at_seam(
        &mut self,
        cork: &mut Cork,
        edgecouture: &Edge,
    ) -> Result<(), Failure> {
        let (c, ubid, vbid) = BRepTool::curve(edgecouture)?;
        let ctrim = GeomTrimmedCurve::new(&c, ubid, vbid, true, true)?;
        let cur1 = GeomAdaptorCurve::with_curve(&ctrim.basis_curve())?;
        let cur2 = GeomAdaptorCurve::with_curve(&cork.cc)?;
        let ext = ExtCC::with_curves(&cur1, &cur2, 1.0e-10, 1.0e-10)?;
        if !ext.is_done() || ext.nb_ext()? == 0 {
            return Ok(());
        }
        let (mut imin, mut distmin2) = (0, f64::MAX);
        for i in 1..=ext.nb_ext()? {
            if ext.square_distance(i)? < distmin2 {
                distmin2 = ext.square_distance(i)?;
                imin = i;
            }
        }
        if distmin2 > precision::square_confusion() {
            return Ok(());
        }
        let (ponc1, ponc2) = ext.points(imin)?;
        cork.par1 = ponc1.parameter();
        cork.par2 = ponc2.parameter();
        let tol = 1.0e-4;
        if (cork.par2 - cork.udeb).abs() > tol && (cork.ufin - cork.par2).abs() > tol {
            cork.indpt = self
                .ds
                .add_point(&TopOpeBRepDSPoint::new(*ponc1.value(), tol));
            cork.intcouture = true;
            self.add_split_curves(cork, (cork.udeb, cork.par2, cork.ufin))?;
        }
        Ok(())
    }

    /// The two parts of the cork curve at `par2`, added to the data structure.
    pub(super) fn add_split_curves(
        &mut self,
        cork: &mut Cork,
        (udeb, par2, ufin): (f64, f64, f64),
    ) -> Result<(), Failure> {
        let c1: Handle<dyn GeomCurve> =
            Handle::new(GeomTrimmedCurve::new(&cork.cc, udeb, par2, true, true)?).into_upcast();
        let c2: Handle<dyn GeomCurve> =
            Handle::new(GeomTrimmedCurve::new(&cork.cc, par2, ufin, true, true)?).into_upcast();
        cork.icurv = [
            self.ds
                .add_curve(&mut TopOpeBRepDSCurve::new(&c1, cork.tolreached, false)),
            self.ds
                .add_curve(&mut TopOpeBRepDSCurve::new(&c2, cork.tolreached, false)),
        ];
        cork.curv = [c1, c2];
        Ok(())
    }

    /// `PerformOneCorner(Index, thePrepareOnSame)`: the corner of one contour at the
    /// `index`-th vertex; only the end of the fillet on the opposite face moved when
    /// preparing OnSame.
    pub(crate) fn perform_one_corner(
        &mut self,
        index: i32,
        prepare_on_same: bool,
    ) -> Result<(), Failure> {
        let vtx = self.my_vdata_map.find_key(index)?;
        let list = self.my_vdata_map.find_from_index(index)?.to_vec();
        let Some(k) = select_stripe(&list, &vtx, prepare_on_same)? else {
            return Ok(());
        };
        let stripe = list[k].clone();
        let spine = spine_of(&stripe)?;
        let (fd, isfirst) = self.corner_surf_data(&stripe, &vtx)?;
        let stat = lock(&spine).status(isfirst);
        let arcspine = {
            let sp = lock(&spine);
            if isfirst {
                sp.edges(1)?.clone()
            } else {
                sp.edges(sp.nb_edges())?.clone()
            }
        };
        let fop = topods::face(self.ds.shape(lock(&fd).index(2), true))?;
        let mut oc = OneCorner {
            stripe,
            fd,
            isfirst,
            onsame: stat == State::OnSame,
            fv: Face::default(),
            fad: Face::default(),
            fop,
            arcprol: Edge::default(),
            arcspine,
            oarcprolv: Orientation::Forward,
            oarcprolop: Orientation::Forward,
            hbs: Handle::new(BRepAdaptorSurface::default()),
            hbop: Handle::new(BRepAdaptorSurface::default()),
            ifad: 1,
            ifop: 2,
            p2dbout: Point2::default(),
        };
        if oc.onsame && !self.on_same_faces(&mut oc, &vtx)? {
            return self.perform_intersection_at_end(index);
        }
        let inters = match self.update_corner_ends(&mut oc, &vtx, prepare_on_same)? {
            None => return Ok(()),
            Some(false) if !oc.onsame => return self.perform_intersection_at_end(index),
            Some(i) => i,
        };
        if !inters {
            if !prepare_on_same && self.perform_intersection_at_end(index).is_ok() {
                return Ok(());
            }
            return Err(Failure::with_message(
                "Standard_NotImplemented",
                "OneCorner : bouchon non ecrit",
            ));
        }
        // When both fillet sides converge to the same corner point after `update_corner_ends`,
        // close the pinched end with a single vertex + degenerate edge (as `perform_singular_corner`).
        if !oc.onsame {
            let (cv1, cv2) = {
                let g = lock(&oc.fd);
                (
                    g.vertex(oc.isfirst, 1).clone(),
                    g.vertex(oc.isfirst, 2).clone(),
                )
            };
            if cv1.point().distance(&cv2.point()) <= self.tolesp {
                let (mut cv1, mut cv2) = (cv1, cv2);
                let vpt = BRepTool::pnt(&vtx)?;
                let tol1 = cv1.tolerance().max(cv1.point().distance(&vpt));
                let tol2 = cv2.tolerance().max(cv2.point().distance(&vpt));
                cv1.set_point(vpt);
                cv1.set_vertex(&vtx);
                cv1.set_tolerance(tol1);
                cv2.set_point(vpt);
                cv2.set_vertex(&vtx);
                cv2.set_tolerance(tol2);
                {
                    let mut g = lock(&oc.fd);
                    *g.change_vertex(oc.isfirst, 1) = cv1.clone();
                    *g.change_vertex(oc.isfirst, 2) = cv2.clone();
                }
                let ivtx = index_point_in_ds(&cv1, &mut self.ds)?;
                let von_s1 = Self::fillet_end_point(&oc.fd, 1, oc.isfirst)?;
                let von_s2 = Self::fillet_end_point(&oc.fd, 2, oc.isfirst)?;
                let isurf = lock(&oc.fd).surf();
                let surf = self.ds.surface(isurf).surface().clone();
                let mut arete = Arete::default();
                compute_arete(
                    (&cv1, von_s1),
                    (&cv2, von_s2),
                    &surf,
                    &mut arete,
                    (self.tolapp3d, self.tolapp2d),
                    0,
                )?;
                let icurv = self.ds.add_curve(&mut TopOpeBRepDSCurve::new(
                    &arete.c3d,
                    arete.tolreached,
                    false,
                ));
                let mut s = lock(&oc.stripe);
                s.set_curve(icurv, oc.isfirst);
                s.set_parameters(oc.isfirst, arete.pardeb, arete.parfin);
                *s.change_pcurve(oc.isfirst) = arete.pcurv;
                s.set_index_point(ivtx, oc.isfirst, 1);
                s.set_index_point(ivtx, oc.isfirst, 2);
                return Ok(());
            }
        }
        let mut cork = self.cork_curve(&oc)?;
        self.write_cork(&oc, &vtx, &mut cork)?;
        Ok(())
    }
}
