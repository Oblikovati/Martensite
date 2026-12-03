//! The corner of one contour at a vertex: its fillet cut by the face at the end (the
//! "cork"), and, OnSame, the prolongation of the edge of the opposite face.
use super::ChFi3dBuilder;
use super::corner_tools::{extend_surface, inters_update_on_same, update_on_edge, update_on_face};
use crate::chfi_ds::{State, StripeHandle, SurfDataHandle, lock};
use crate::chfi3d::{edge_state, index_of_surf_data};
use martensite_tkbool::top_ope_brep_ds::{TopOpeBRepDSCurve, TopOpeBRepDSSurface};
use martensite_tkbrep::brep::{BRepBuilder, BRepTool};
use martensite_tkbrep::brep_adaptor::{BRepAdaptorCurve, BRepAdaptorCurve2d, BRepAdaptorSurface};
use martensite_tkbrep::topexp::{self, Explorer};
use martensite_tkbrep::topods::{self, Edge, Face, Vertex};
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg2d::adaptor2d::Adaptor2dCurve2d;
use martensite_tkg2d::geom2d::{Geom2dCurve, Geom2dLine};
use martensite_tkg3d::adaptor3d::{Adaptor3dCurve, Adaptor3dSurface};
use martensite_tkg3d::geom::{GeomBSplineSurface, GeomBoundedSurface, GeomCurve, GeomSurface};
use martensite_tkg3d::geom_adaptor::{GeomAdaptorCurve, GeomAdaptorSurface};
use martensite_tkg3d::top_abs::{Orientation, ShapeEnum};
use martensite_tkgeombase::extrema::ExtPC;
use martensite_tkgeombase::geom_lib::extend_surf_by_length;
use martensite_tkgeombase::geom_proj_lib;
use martensite_tkmath::gp::{Axis2d, Direction2, Point2, Point3};

/// The state of a corner of one contour.
pub(super) struct OneCorner {
    pub stripe: StripeHandle,
    pub fd: SurfDataHandle,
    pub isfirst: bool,
    pub onsame: bool,
    pub fv: Face,
    pub fad: Face,
    pub fop: Face,
    pub arcprol: Edge,
    pub arcspine: Edge,
    pub oarcprolv: Orientation,
    pub oarcprolop: Orientation,
    pub hbs: Handle<BRepAdaptorSurface>,
    pub hbop: Handle<BRepAdaptorSurface>,
    pub ifad: i32,
    pub ifop: i32,
    pub p2dbout: Point2,
}

/// The cork curve of a corner: the curve, its pcurves on the fillet and on the face, its
/// range and tolerance, and its split at the seam of the face.
#[derive(Default)]
pub(super) struct Cork {
    pub cc: Handle<dyn GeomCurve>,
    pub ps: Handle<dyn Geom2dCurve>,
    pub pc: Handle<dyn Geom2dCurve>,
    pub udeb: f64,
    pub ufin: f64,
    pub tolreached: f64,
    pub edgecouture: Edge,
    pub intcouture: bool,
    pub par1: f64,
    pub par2: f64,
    pub indpt: i32,
    pub curv: [Handle<dyn GeomCurve>; 2],
    pub icurv: [i32; 2],
}

/// A vertex is a vertex of the shape `s`.
pub(super) fn has_vertex(
    s: &martensite_tkbrep::topods::Shape,
    v: &Vertex,
) -> Result<bool, Failure> {
    let mut ex = Explorer::new(s, ShapeEnum::Vertex, ShapeEnum::Shape)?;
    while ex.more() {
        if v.is_same(ex.current()) {
            return Ok(true);
        }
        ex.next()?;
    }
    Ok(false)
}

/// The pcurve of an edge on a face (StandardConstructionError when it has none).
pub(super) fn pcurve_of(e: &Edge, f: &Face) -> Result<Handle<dyn Geom2dCurve>, Failure> {
    let pc = BRepTool::curve_on_face(e, f)?.pcurve;
    if pc.is_null() {
        return Err(Failure::with_message(
            "Standard_ConstructionError",
            "Failed to get p-curve of edge",
        ));
    }
    Ok(pc)
}

/// The value of a pcurve (StandardNullObject when null).
pub(super) fn value_2d(pc: &Handle<dyn Geom2dCurve>, t: f64) -> Result<Point2, Failure> {
    pc.get()
        .ok_or_else(|| Failure::with_message("Standard_NullObject", "pcurve"))?
        .value(t)
}

/// The orientation of the edge `e` in the face `f` (forward), if it is there.
pub(super) fn edge_orientation(f: &Face, e: &Edge) -> Result<Option<Orientation>, Failure> {
    let mut ex = Explorer::new(
        &f.oriented(Orientation::Forward),
        ShapeEnum::Edge,
        ShapeEnum::Shape,
    )?;
    while ex.more() {
        if e.is_same(ex.current()) {
            return Ok(Some(ex.current().orientation()));
        }
        ex.next()?;
    }
    Ok(None)
}

/// The orientation of the edge `e` in the face `f` (forward), `default` when absent.
pub(super) fn orientation_in(
    f: &Face,
    e: &Edge,
    default: Orientation,
) -> Result<Orientation, Failure> {
    Ok(edge_orientation(f, e)?.unwrap_or(default))
}

impl ChFi3dBuilder {
    /// The surface data of the contour at the vertex, the surplus ones without face at the
    /// end removed.
    pub(super) fn corner_surf_data(
        &self,
        stripe: &StripeHandle,
        vtx: &Vertex,
    ) -> Result<(SurfDataHandle, bool), Failure> {
        let (mut num, sens) = index_of_surf_data(vtx, stripe)?;
        let isfirst = sens == 1;
        let seq = lock(stripe)
            .set_of_surf_data()
            .cloned()
            .ok_or_else(|| Failure::new("PerformOneCorner"))?;
        let mut seq = lock(&seq);
        let surplus = |sd: &SurfDataHandle| {
            let g = lock(sd);
            g.index_of_s1() == 0 || g.index_of_s2() == 0
        };
        if isfirst {
            while (num as usize) < seq.len() && surplus(&seq[num as usize - 1]) {
                seq.remove(num as usize - 1);
            }
        } else {
            while num > 1 && surplus(&seq[num as usize - 1]) {
                seq.remove(num as usize - 1);
                num -= 1;
            }
        }
        let fd = seq
            .get(num as usize - 1)
            .cloned()
            .ok_or_else(|| Failure::out_of_range("NCollection_Sequence::ChangeValue"))?;
        Ok((fd, isfirst))
    }

    /// The face of `arc` other than `fad`.
    pub(super) fn other_face(&self, arc: &Edge, fad: &Face) -> Result<Face, Failure> {
        for f in self.my_ef_map.find_from_key(arc.as_ref())?.iter() {
            if !fad.is_same(f) {
                return topods::face(f);
            }
        }
        Ok(Face::default())
    }

    /// OnSame: the side of the fillet on its arc at the vertex (`IFadArc`), the faces, the
    /// edge to prolong; false when there is none (the corner is then an intersection at
    /// the end).
    pub(super) fn on_same_faces(
        &mut self,
        oc: &mut OneCorner,
        vtx: &Vertex,
    ) -> Result<bool, Failure> {
        let (mut cv1, mut cv2) = {
            let g = lock(&oc.fd);
            (
                g.vertex(oc.isfirst, 1).clone(),
                g.vertex(oc.isfirst, 2).clone(),
            )
        };
        // On a keep-edge (`SurfRst`) stretch started inside the spine, the point on the
        // obstacle side already lies on `index_of_c(k)` even if `is_on_arc()` was not set.
        if !cv1.is_on_arc() && !cv2.is_on_arc() {
            for ons in [1, 2] {
                let ic = {
                    let g = lock(&oc.fd);
                    if ons == 1 && g.is_on_curve1() {
                        Some(g.index_of_c1()?)
                    } else if ons == 2 && g.is_on_curve2() {
                        Some(g.index_of_c2()?)
                    } else {
                        None
                    }
                };
                if let Some(ic_idx) = ic {
                    let obs_edge = topods::edge(self.ds.shape(ic_idx, true))?;
                    let cp = if ons == 1 { &mut cv1 } else { &mut cv2 };
                    if let Some((par, pt, tr)) = self.project_point_on_edge(vtx, &obs_edge, cp)? {
                        let tol = cp.tolerance().max(cp.point().distance(&pt));
                        cp.set_point(pt);
                        cp.set_arc(tol, &obs_edge, par, tr);
                        *lock(&oc.fd).change_vertex(oc.isfirst, ons) = cp.clone();
                    }
                }
            }
        }
        if !cv1.is_on_arc() && !cv2.is_on_arc() {
            return Err(Failure::with_message(
                "Standard_ConstructionError",
                "Corner OnSame : no point on arc",
            ));
        } else if cv1.is_on_arc() && cv2.is_on_arc() {
            let sur1 = has_vertex(cv1.arc()?.as_ref(), vtx)?;
            let sur2 = has_vertex(cv2.arc()?.as_ref(), vtx)?;
            if sur1 && sur2 {
                let e = [cv1.arc()?.clone(), cv2.arc()?.clone(), oc.arcspine.clone()];
                if edge_state(&e, &self.my_ef_map)? != State::OnDiff {
                    oc.ifad = 2;
                }
            } else if sur2 {
                oc.ifad = 2;
            }
        } else if cv2.is_on_arc() {
            oc.ifad = 2;
        }
        oc.ifop = 3 - oc.ifad;
        let mut arcpiv = lock(&oc.fd).vertex(oc.isfirst, oc.ifad).arc()?.clone();
        oc.fad = topods::face(self.ds.shape(lock(&oc.fd).index(oc.ifad), true))?;
        oc.fop = topods::face(self.ds.shape(lock(&oc.fd).index(oc.ifop), true))?;
        oc.fv = self.other_face(&arcpiv, &oc.fad)?;
        // When `ifad` is a keep-edge (`SurfRst`) side ending at a vertex `vend` of the
        // obstacle edge, `other_face(&arcpiv, &oc.fad)` is the consumed overflowing face,
        // so pick the closing end face containing both `vtx` and `vend`.
        let (on_curve_ifad, cp_ifad) = {
            let g = lock(&oc.fd);
            (
                g.is_on_curve(oc.ifad),
                g.vertex(oc.isfirst, oc.ifad).clone(),
            )
        };
        let on_consumed_flank =
            on_curve_ifad && !oc.fv.is_null() && super::find_face::contain_e(&oc.fv, &oc.arcspine)?;
        if on_consumed_flank {
            let f_ov = oc.fv.clone();
            let vend = if cp_ifad.is_vertex() {
                cp_ifad.vertex().ok().cloned()
            } else {
                None
            };
            let mut found_end = false;
            for s in self.my_vf_map.find_from_key(vtx.as_ref())?.iter() {
                let f = topods::face(s)?;
                if !f.is_same(&oc.fad)
                    && !f.is_same(&f_ov)
                    && !f.is_same(&oc.fop)
                    && vend
                        .as_ref()
                        .is_none_or(|ve| has_vertex(f.as_ref(), ve).unwrap_or(false))
                {
                    oc.fv = f;
                    found_end = true;
                    break;
                }
            }
            // When the obstacle edge itself borders the closing end face (no 4th face at `vtx`),
            // `oc.fad` is the closing end face and `f_ov` is the consumed overflowing face (#669).
            if !found_end && !super::find_face::contain_e(&oc.fad, &oc.arcspine)? {
                oc.fv = oc.fad.clone();
                oc.fad = f_ov;
            }
        }
        let isinface = has_vertex(oc.fv.as_ref(), vtx)?;
        if !isinface && lock(&oc.fd).vertex(oc.isfirst, 3 - oc.ifad).is_on_arc() {
            oc.ifad = 3 - oc.ifad;
            oc.ifop = 3 - oc.ifop;
            arcpiv = lock(&oc.fd).vertex(oc.isfirst, oc.ifad).arc()?.clone();
            oc.fad = topods::face(self.ds.shape(lock(&oc.fd).index(oc.ifad), true))?;
            oc.fop = topods::face(self.ds.shape(lock(&oc.fd).index(oc.ifop), true))?;
            oc.fv = self.other_face(&arcpiv, &oc.fad)?;
        }
        if oc.fv.is_null() {
            return Err(Failure::with_message(
                "StdFail_NotDone",
                "OneCorner : face at end not found",
            ));
        }
        oc.fv.set_orientation(Orientation::Forward);
        oc.fad.set_orientation(Orientation::Forward);
        oc.fop.set_orientation(Orientation::Forward);
        let mut fallback_prol: Option<(Edge, Orientation)> = None;
        for e in self.my_ve_map.find_from_key(vtx.as_ref())?.iter() {
            if !oc.arcprol.is_null() {
                break;
            }
            if arcpiv.is_same(e) {
                continue;
            }
            let edge = topods::edge(e)?;
            let on_fop = !on_consumed_flank || super::find_face::contain_e(&oc.fop, &edge)?;
            let mut ex = Explorer::new(oc.fv.as_ref(), ShapeEnum::Edge, ShapeEnum::Shape)?;
            while ex.more() {
                if e.is_same(ex.current()) {
                    if on_fop {
                        oc.arcprol = edge;
                        oc.oarcprolv = ex.current().orientation();
                    } else if fallback_prol.is_none() {
                        fallback_prol = Some((edge, ex.current().orientation()));
                    }
                    break;
                }
                ex.next()?;
            }
        }
        if oc.arcprol.is_null()
            && let Some((e, o)) = fallback_prol
        {
            oc.arcprol = e;
            oc.oarcprolv = o;
        }
        if oc.arcprol.is_null() {
            return Ok(false);
        }
        oc.oarcprolop = orientation_in(&oc.fop, &oc.arcprol, oc.oarcprolop)?;
        let mut sface = BRepTool::surface(&oc.fv)?;
        let mut prol = 0;
        extend_surface(&mut sface, &mut prol)?;
        let tol = BRepTool::face_tolerance(&oc.fv)?;
        let mut ffv = Face::default();
        BRepBuilder::default().make_face_on_surface(&mut ffv, &sface, tol)?;
        if prol != 0 {
            oc.hbs.initialize(&ffv, false)?;
            self.ds.set_new_surface(oc.fv.as_ref(), &sface);
        } else {
            oc.hbs.initialize(&oc.fv, false)?;
        }
        oc.hbop.initialize(&oc.fop, true)?;
        Ok(true)
    }

    /// The ends of the fillet moved onto the face at the end; false when there is no
    /// intersection (`None` when preparing OnSame stops here).
    pub(super) fn update_corner_ends(
        &mut self,
        oc: &mut OneCorner,
        vtx: &Vertex,
        prepare_on_same: bool,
    ) -> Result<Option<bool>, Failure> {
        let surf = self.ds.surface(lock(&oc.fd).surf()).surface().clone();
        let hgs: Handle<dyn Adaptor3dSurface> =
            Handle::new(GeomAdaptorSurface::with_surface(&surf)?).into_upcast();
        let hbs: Handle<dyn Adaptor3dSurface> = oc.hbs.upcast();
        let mut wop = lock(&oc.fd).interference(oc.ifad).parameter(oc.isfirst);
        if oc.onsame {
            let save_cp = lock(&oc.fd).vertex(oc.isfirst, oc.ifop).clone();
            let c3df = self
                .ds
                .curve(lock(&oc.fd).interference(oc.ifop).line_index())
                .curve()
                .clone();
            let inters = {
                let mut g = lock(&oc.fd);
                let (mut fi, mut cp) = (
                    g.interference(oc.ifop).clone(),
                    g.vertex(oc.isfirst, oc.ifop).clone(),
                );
                let r = inters_update_on_same(
                    &hgs,
                    &hbs,
                    &c3df,
                    (&oc.fop, &oc.fv, &oc.arcprol, vtx),
                    oc.isfirst,
                    10. * self.tolapp3d,
                    (&mut fi, &mut cp),
                    &mut oc.p2dbout,
                    &mut wop,
                )?;
                *g.change_interference(oc.ifop) = fi;
                *g.change_vertex(oc.isfirst, oc.ifop) = cp;
                r
            };
            let inters = if inters {
                true
            } else {
                self.extend_on_same_corner(oc, vtx, &hbs, &mut wop)?
            };
            let hgs: Handle<dyn Adaptor3dSurface> = {
                let s = self.ds.surface(lock(&oc.fd).surf()).surface().clone();
                Handle::new(GeomAdaptorSurface::with_surface(&s)?).into_upcast()
            };
            let cpad = lock(&oc.fd).vertex(oc.isfirst, oc.ifad).clone();
            if inters && super::find_face::contain_e(&oc.fv, cpad.arc()?)? {
                let pced: Handle<dyn Adaptor2dCurve2d> =
                    Handle::new(BRepAdaptorCurve2d::with_edge_on_face(cpad.arc()?, &oc.fv)?)
                        .into_upcast();
                let (f, l) = {
                    let g = lock(&oc.fd);
                    (
                        g.interference(oc.ifad).first_parameter(),
                        g.interference(oc.ifad).last_parameter(),
                    )
                };
                if l - f > 10. * self.tolesp {
                    self.update_side_on_edge(&oc.fd, (oc.isfirst, oc.ifad), &hbs, &pced, &hgs)?;
                }
            }
            if prepare_on_same {
                let mut s = save_cp;
                let p = lock(&oc.fd).vertex(oc.isfirst, oc.ifop).point();
                s.set_point(p);
                *lock(&oc.fd).change_vertex(oc.isfirst, oc.ifop) = s;
                return Ok(None);
            }
            return Ok(Some(inters));
        }
        let (cv1, cv2, ic1, ic2) = {
            let g = lock(&oc.fd);
            (
                g.vertex(oc.isfirst, 1).clone(),
                g.vertex(oc.isfirst, 2).clone(),
                g.is_on_curve1().then(|| g.index_of_c1()).transpose()?,
                g.is_on_curve2().then(|| g.index_of_c2()).transpose()?,
            )
        };
        let obs1 = ic1
            .map(|i| topods::edge(self.ds.shape(i, true)))
            .transpose()?;
        let obs2 = ic2
            .map(|i| topods::edge(self.ds.shape(i, true)))
            .transpose()?;
        let mut fv = Face::default();
        let found = self.find_face_avoid(vtx, (&cv1, &cv2), &mut fv, &oc.fop)?
            || ((obs1.is_some() || obs2.is_some())
                && self.find_face_surf_rst(
                    vtx,
                    &oc.arcspine,
                    (&cv1, &cv2),
                    (obs1, obs2),
                    &mut fv,
                    &oc.fop,
                )?);
        if !found {
            return Ok(Some(false));
        }
        oc.fv = fv;
        oc.hbs.initialize(&oc.fv, true)?;
        let is_surf_rst = ic1.is_some() || ic2.is_some();
        for (ons, ic) in [(1, ic1), (2, ic2)] {
            let mut cp = lock(&oc.fd).vertex(oc.isfirst, ons).clone();
            if let Some(ic_idx) = ic
                && !cp.is_vertex()
            {
                let ecur = topods::edge(self.ds.shape(ic_idx, true))?;
                let (vf, vl) = topexp::vertices(&ecur, false);
                for ve in [&vf, &vl] {
                    if !has_vertex(oc.fv.as_ref(), ve)? {
                        continue;
                    }
                    let pt = BRepTool::pnt(ve)?;
                    let dist = cp.point().distance(&pt);
                    if dist <= (10.0 * self.tolesp).max(cp.tolerance()) {
                        let tol = cp.tolerance().max(dist);
                        cp.set_point(pt);
                        cp.set_vertex(ve);
                        let par = BRepTool::parameter(ve, &ecur)?;
                        let other_tr = {
                            let g = lock(&oc.fd);
                            let ocp = g.vertex(!oc.isfirst, ons);
                            if ocp.is_on_arc() && ocp.arc()?.is_same(&ecur) {
                                Some(martensite_tkg3d::top_abs::reverse(ocp.transition_on_arc()?))
                            } else {
                                None
                            }
                        };
                        let tr = if cp.is_on_arc() {
                            cp.transition_on_arc()?
                        } else if let Some(t) = other_tr {
                            t
                        } else if ve.is_same(&vf) {
                            Orientation::Forward
                        } else {
                            Orientation::Reversed
                        };
                        cp.set_arc(tol, &ecur, par, tr);
                        *lock(&oc.fd).change_vertex(oc.isfirst, ons) = cp.clone();
                        break;
                    }
                }
            }
            if !cp.is_on_arc() && is_surf_rst {
                let f_ons = topods::face(self.ds.shape(lock(&oc.fd).index(ons), true))?;
                if let Some((arc, par, pt, tr)) =
                    self.snap_point_to_shared_edge(vtx, &f_ons, &oc.fv, &cp)?
                {
                    let tol = cp.tolerance().max(cp.point().distance(&pt));
                    cp.set_point(pt);
                    cp.set_arc(tol, &arc, par, tr);
                    *lock(&oc.fd).change_vertex(oc.isfirst, ons) = cp.clone();
                }
            }
            if !cp.is_on_arc() {
                continue;
            }
            let arc = cp.arc()?.clone();
            if !super::find_face::contain_e(&oc.fv, &arc)? {
                continue;
            }
            let pced: Handle<dyn Adaptor2dCurve2d> =
                Handle::new(BRepAdaptorCurve2d::with_edge_on_face(&arc, &oc.fv)?).into_upcast();
            self.update_side_on_edge(&oc.fd, (oc.isfirst, ons), &hbs, &pced, &hgs)?;
        }
        Ok(Some(true))
    }

    /// Project `cp` onto `edge` and return `(param, point, transition_on_arc)` relative to `vtx`.
    fn project_point_on_edge(
        &self,
        vtx: &Vertex,
        edge: &Edge,
        cp: &crate::chfi_ds::CommonPoint,
    ) -> Result<Option<(f64, Point3, Orientation)>, Failure> {
        let c = BRepAdaptorCurve::with_edge(edge)?;
        let ext = ExtPC::with_curve(cp.point(), &c as &dyn Adaptor3dCurve, self.tolesp)?;
        if !ext.is_done() || ext.nb_ext()? == 0 {
            return Ok(None);
        }
        let (vf, vl) = topexp::vertices(edge, false);
        let tr = if vf.is_same(vtx) {
            Orientation::Forward
        } else if vl.is_same(vtx) {
            Orientation::Reversed
        } else {
            return Ok(None);
        };
        let mut best: Option<(f64, f64, Point3)> = None;
        for k in 1..=ext.nb_ext()? {
            let d2 = ext.square_distance(k)?;
            if best.as_ref().is_none_or(|b| d2 < b.0) {
                let p_on = ext.point(k)?;
                let par = p_on.parameter();
                if par >= c.first_parameter()? - self.tolesp
                    && par <= c.last_parameter()? + self.tolesp
                {
                    best = Some((d2, par, *p_on.value()));
                }
            }
        }
        Ok(best.map(|(_, par, pt)| (par, pt, tr)))
    }

    /// Find the edge shared by `f_ons` and `fv` incident to `vtx` and project `cp` onto it,
    /// returning `(edge, param, point, transition_on_arc)` when `cp` lies near that edge.
    fn snap_point_to_shared_edge(
        &self,
        vtx: &Vertex,
        f_ons: &Face,
        fv: &Face,
        cp: &crate::chfi_ds::CommonPoint,
    ) -> Result<Option<(Edge, f64, Point3, Orientation)>, Failure> {
        let mut best: Option<(f64, Edge, f64, Point3, Orientation)> = None;
        for s in self.my_ve_map.find_from_key(vtx.as_ref())?.iter() {
            let e = topods::edge(s)?;
            if !super::find_face::contain_e(f_ons, &e)? || !super::find_face::contain_e(fv, &e)? {
                continue;
            }
            if let Some((par, pt, tr)) = self.project_point_on_edge(vtx, &e, cp)? {
                let d2 = cp.point().square_distance(&pt);
                if best.as_ref().is_none_or(|b| d2 < b.0) {
                    best = Some((d2, e, par, pt, tr));
                }
            }
        }
        Ok(best.map(|(_, e, par, pt, tr)| (e, par, pt, tr)))
    }

    /// When an `OnSame` corner's bounded BSpline fillet stops slightly short of `oc.fv`,
    /// extend the fillet surface along V at the `oc.isfirst` end, intersect its `ifop` U-iso
    /// with `oc.fv`, and publish the extended surface, 3D curve, and pcurves into `self.ds`.
    fn extend_on_same_corner(
        &mut self,
        oc: &mut OneCorner,
        vtx: &Vertex,
        hbs: &Handle<dyn Adaptor3dSurface>,
        wop: &mut f64,
    ) -> Result<bool, Failure> {
        let (isurf, ic_ifop, mut fi, mut cp) = {
            let g = lock(&oc.fd);
            (
                g.surf(),
                g.interference(oc.ifop).line_index(),
                g.interference(oc.ifop).clone(),
                g.vertex(oc.isfirst, oc.ifop).clone(),
            )
        };
        let surf = self.ds.surface(isurf).surface().clone();
        let mut s_ext: Handle<dyn GeomBoundedSurface> = surf.cast();
        if s_ext.is_null() {
            return Ok(false);
        }
        let pfil = Self::fillet_end_point(&oc.fd, oc.ifop, oc.isfirst)?;
        let vtx_pt = BRepTool::pnt(vtx)?;
        let length = (2.0 * cp.point().distance(&vtx_pt)).max(10.0 * self.tolapp3d);
        let (u0, u1, v0, v1) = surf
            .get()
            .ok_or_else(|| Failure::new("extend_on_same_corner"))?
            .bounds();
        let v_end = if oc.isfirst { v0 } else { v1 };
        let d1_end = surf
            .get()
            .ok_or_else(|| Failure::new("extend_on_same_corner"))?
            .d1(pfil.x(), v_end)?;
        let d1_mid = surf
            .get()
            .ok_or_else(|| Failure::new("extend_on_same_corner"))?
            .d1(pfil.x(), 0.5 * (v0 + v1))?;
        // Trim a degenerate boundary-knot reversal before C1 extension so `extend_surf_by_length`
        // extrapolates along the true surface tangent rather than folding back (#669).
        if d1_end.d1v.dot(d1_mid.d1v) <= 0.0 {
            let bs_copy: Handle<GeomBSplineSurface> = s_ext
                .get()
                .ok_or_else(|| Failure::new("extend_on_same_corner"))?
                .copy()?
                .cast();
            if let Some(bs) = bs_copy.get() {
                let dv = 0.05 * (v1 - v0);
                let (nv0, nv1) = if oc.isfirst {
                    (v0 + dv, v1)
                } else {
                    (v0, v1 - dv)
                };
                bs.segment((u0, u1), (nv0, nv1), (1.0e-7, 1.0e-7))?;
                s_ext = bs_copy.upcast();
            }
        }
        extend_surf_by_length(&mut s_ext, length, 1, false, !oc.isfirst)?;
        let gs_ext: Handle<dyn GeomSurface> = s_ext.upcast();
        let c_iso = gs_ext
            .get()
            .ok_or_else(|| Failure::new("extend_on_same_corner"))?
            .u_iso(pfil.x())?;
        let hc_iso: Handle<dyn Adaptor3dCurve> =
            Handle::new(GeomAdaptorCurve::with_curve(&c_iso)?).into_upcast();
        if !update_on_face(
            hbs,
            &hc_iso,
            (&mut fi, &mut cp),
            &mut oc.p2dbout,
            oc.isfirst,
            wop,
        )? {
            return Ok(false);
        }
        let s_tol = self.ds.surface(isurf).tolerance();
        *self.ds.change_surface(isurf) = TopOpeBRepDSSurface::new(&gs_ext, s_tol);
        let c_tol = self.ds.curve(ic_ifop).tolerance();
        *self.ds.change_curve(ic_ifop) = TopOpeBRepDSCurve::new(&c_iso, c_tol, false);
        let p_surf: Handle<dyn Geom2dCurve> = Handle::new(Geom2dLine::new(Axis2d::new(
            Point2::new(pfil.x(), 0.0),
            Direction2::new(0.0, 1.0)?,
        )))
        .into_upcast();
        *fi.change_pcurve_on_surf() = p_surf;
        let fop_surf = BRepTool::surface(&oc.fop)?;
        let p_face = geom_proj_lib::curve2d(&c_iso, &fop_surf)?;
        if !p_face.is_null() {
            *fi.change_pcurve_on_face() = p_face;
        }
        let mut g = lock(&oc.fd);
        *g.change_interference(oc.ifop) = fi;
        *g.change_vertex(oc.isfirst, oc.ifop) = cp;
        Ok(true)
    }

    /// `Update(face, edonface, surf, fi, cp, isfirst)` on the side `ons` of a surface data.
    pub(super) fn update_side_on_edge(
        &self,
        fd: &SurfDataHandle,
        (isfirst, ons): (bool, i32),
        face: &Handle<dyn Adaptor3dSurface>,
        ed: &Handle<dyn Adaptor2dCurve2d>,
        surf: &Handle<dyn Adaptor3dSurface>,
    ) -> Result<bool, Failure> {
        let mut g = lock(fd);
        let (mut fi, mut cp) = (g.interference(ons).clone(), g.vertex(isfirst, ons).clone());
        let r = update_on_edge(face, ed, surf, (&mut fi, &mut cp), isfirst)?;
        *g.change_interference(ons) = fi;
        *g.change_vertex(isfirst, ons) = cp;
        Ok(r)
    }

    /// The point on the fillet of the end of a side (at the other end without curve).
    pub(super) fn fillet_end_point(
        fd: &SurfDataHandle,
        ons: i32,
        isfirst: bool,
    ) -> Result<Point2, Failure> {
        let g = lock(fd);
        let fi = g.interference(ons);
        let t = if fi.line_index() != 0 {
            fi.parameter(isfirst)
        } else {
            fi.parameter(!isfirst)
        };
        value_2d(fi.pcurve_on_surf(), t)
    }
}
