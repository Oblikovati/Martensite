//! The corner surface of two fillets on the same side of the common face: a torus
//! between three planes, or a filling of the fillets, the common face and the pivot.
use super::ChFi3dFilBuilder;
use super::two_corner::{CornerFaces, Pivot, TwoCorner};
use crate::chfi_ds::{Stripe, StripeHandle, SurfData, SurfDataHandle, lock, shared};
use crate::chfi3d::builder::spine_of;
use crate::chfi3d::{concave_side, mkbound_geom, mkbound_tangents_2d, next_side};
use crate::chfikpart::ChFiKPartComputeData;
use martensite_tkbrep::brep_adaptor::{BRepAdaptorCurve2d, BRepAdaptorSurface};
use martensite_tkbrep::topexp::Explorer;
use martensite_tkbrep::topods::{Face, Vertex};
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg2d::adaptor2d::Adaptor2dCurve2d;
use martensite_tkg2d::geom2d::{Geom2dBSplineCurve, Geom2dCurve, Geom2dTrimmedCurve};
use martensite_tkg3d::adaptor3d::{Adaptor3dCurve, Adaptor3dSurface};
use martensite_tkg3d::top_abs::{Orientation, ShapeEnum, compose, reverse};
use martensite_tkgeomalgo::geom_fill::{
    GeomFillBoundary, GeomFillConstrainedFilling, GeomFillSimpleBound,
};
use martensite_tkgeombase::geom2d_convert;
use martensite_tkmath::bsplclib;
use martensite_tkmath::convert::ParameterisationType;
use martensite_tkmath::geom_abs::{CurveType, SurfaceType};
use martensite_tkmath::gp::{Point2, Vector2};

/// Dimensionless normal-dot ceiling for `make_rotule` plane orthogonality; keeps the
/// analytic horn-torus `Axis3` frame projection within boundary tolerance (#699).
const TORIC_ORTHO_DOT_TOL: f64 = 1.0e-7;

/// The three surface adaptors of a same-side corner: common face and the two arc faces.
pub(super) struct CornerAdaptors {
    pub faco: Handle<BRepAdaptorSurface>,
    pub ff: [Handle<BRepAdaptorSurface>; 2],
}

impl CornerAdaptors {
    /// Builds restricted surface adaptors for the three faces of `ctx` once.
    fn from_faces(ctx: &CornerFaces) -> Result<Self, Failure> {
        Ok(Self {
            faco: face_adaptor(&ctx.faco)?,
            ff: [face_adaptor(&ctx.ff[0])?, face_adaptor(&ctx.ff[1])?],
        })
    }

    /// Whether all three corner support faces are planes.
    fn all_planar(&self) -> Result<bool, Failure> {
        Ok(self.faco.get_type()? == SurfaceType::Plane
            && self.ff[0].get_type()? == SurfaceType::Plane
            && self.ff[1].get_type()? == SurfaceType::Plane)
    }

    /// Upcasts the common face and the two arc faces to dynamic surface adaptors.
    fn upcast_triple(&self) -> [Handle<dyn Adaptor3dSurface>; 3] {
        [self.faco.upcast(), self.ff[0].upcast(), self.ff[1].upcast()]
    }
}

/// Distinct angular-orthogonality and linear-radius tolerances for `toric_rotule`.
#[derive(Clone, Copy)]
struct ToricTolerances {
    ortho_dot: f64,
    radius: f64,
}

/// How a same-side corner surface is constructed once its geometry is classified.
pub(super) enum SameSideCornerKind {
    /// Exact analytic horn torus between orthogonal planes of equal circular radius.
    Toric { radius: f64 },
    /// Constrained filling patch between the two fillets, the common face, and pivot.
    Filled,
}

/// Precomputed adaptors and construction strategy for a same-side corner (#699).
pub(super) struct SameSideCornerPlan {
    pub adaptors: CornerAdaptors,
    all_planar: bool,
    pub kind: SameSideCornerKind,
}

impl SameSideCornerPlan {
    /// Whether all three support faces of the corner are planar.
    pub(super) fn all_planar(&self) -> bool {
        self.all_planar
    }
}

/// A face adaptor restricted to the face.
fn face_adaptor(f: &Face) -> Result<Handle<BRepAdaptorSurface>, Failure> {
    Ok(Handle::new(BRepAdaptorSurface::with_face(f, true)?))
}

/// Constant radius of a symmetric circular fillet contour, or `None` for variable,
/// asymmetric, or non-circular contours (#698, #699).
fn symmetric_circular_radius(st: &StripeHandle) -> Result<Option<f64>, Failure> {
    let sp = spine_of(st)?;
    let g = lock(&sp);
    match g.as_fil_spine() {
        Some(f) if f.is_constant() && f.section_law().is_circular() && !f.is_asymmetric() => {
            Ok(Some(f.radius()?))
        }
        _ => Ok(None),
    }
}

/// Whether the common plane is orthogonal to both arc planes within `ortho_dot_tol`.
fn planes_orthogonal(adaptors: &CornerAdaptors, ortho_dot_tol: f64) -> Result<bool, Failure> {
    let df = adaptors.faco.plane()?.position().direction();
    let ds1 = adaptors.ff[0].plane()?.position().direction();
    let ds2 = adaptors.ff[1].plane()?.position().direction();
    Ok(df.dot(ds1).abs() < ortho_dot_tol && df.dot(ds2).abs() < ortho_dot_tol)
}

/// `ToricRotule`: returns the common constant radius when three planar adaptors have
/// `faco` orthogonal to both arc planes and equal symmetric circular fillet radii (#699).
fn toric_rotule(
    adaptors: &CornerAdaptors,
    c: [&StripeHandle; 2],
    tol: ToricTolerances,
) -> Result<Option<f64>, Failure> {
    let (Some(r1), Some(r2)) = (
        symmetric_circular_radius(c[0])?,
        symmetric_circular_radius(c[1])?,
    ) else {
        return Ok(None);
    };
    if (r1 - r2).abs() >= tol.radius || !planes_orthogonal(adaptors, tol.ortho_dot)? {
        return Ok(None);
    }
    Ok(Some(r1))
}

/// Raw-plane orientations `(op1, op2)` for `compute_corner_rotule`: `concave_side`
/// returns orientations relative to oriented faces, whereas `make_rotule` applies them
/// to raw plane normals, so compose with face orientations before reversing (#699).
fn rotule_pivot_orientations(
    piv: &Pivot,
    ctx: &CornerFaces,
    ff: &[Handle<BRepAdaptorSurface>; 2],
) -> Result<(Orientation, Orientation), Failure> {
    if !piv.yapiv {
        return Ok((Orientation::Reversed, Orientation::Reversed));
    }
    let (_, o1, o2) = concave_side(&ff[0], &ff[1], &piv.edge)?;
    Ok((
        reverse(compose(o1, ctx.ff[0].orientation())),
        reverse(compose(o2, ctx.ff[1].orientation())),
    ))
}

/// The corner surface and how it meets the pivot: the face of the pivot and the pcurve
/// of the pivot on it (none when the fillets meet the pivot at the same point).
pub(super) struct CornerSurface {
    pub coin: SurfDataHandle,
    pub corner: StripeHandle,
    pub fapiv: Face,
    pub pctrans: Orientation,
    pub resetcp: [bool; 2],
}

impl CornerSurface {
    /// Allocates an empty corner surface data entry and its owning single-element stripe.
    fn new() -> Self {
        let coin = shared(SurfData::new());
        let mut stripe = Stripe::new();
        *stripe.change_set_of_surf_data() = Some(shared(vec![coin.clone()]));
        Self {
            coin,
            corner: shared(stripe),
            fapiv: Face::default(),
            pctrans: Orientation::Forward,
            resetcp: [false, false],
        }
    }
}

impl ChFi3dFilBuilder {
    /// Distinct angular-orthogonality and linear-radius tolerances for `toric_rotule`.
    fn toric_tolerances(&self) -> ToricTolerances {
        ToricTolerances {
            ortho_dot: self.base.angular.min(TORIC_ORTHO_DOT_TOL),
            radius: self.base.tolesp,
        }
    }

    /// Builds the three face adaptors once and classifies a same-side corner as analytic
    /// horn torus or constrained filling (#699).
    pub(super) fn classify_same_side_corner(
        &self,
        tc: &TwoCorner,
        ctx: &CornerFaces,
    ) -> Result<SameSideCornerPlan, Failure> {
        let adaptors = CornerAdaptors::from_faces(ctx)?;
        if !adaptors.all_planar()? {
            return Ok(SameSideCornerPlan {
                adaptors,
                all_planar: false,
                kind: SameSideCornerKind::Filled,
            });
        }
        let kind = match toric_rotule(&adaptors, [&tc.st[0], &tc.st[1]], self.toric_tolerances())? {
            Some(radius) => SameSideCornerKind::Toric { radius },
            None => SameSideCornerKind::Filled,
        };
        Ok(SameSideCornerPlan {
            adaptors,
            all_planar: true,
            kind,
        })
    }

    /// The corner surface between the two fillets (the "cornerdata"), written with its
    /// edges when it is computed; added to the contours in every case.
    pub(super) fn corner_surface(
        &mut self,
        tc: &TwoCorner,
        piv: &Pivot,
        ctx: &CornerFaces,
        precomputed: Option<SameSideCornerPlan>,
    ) -> Result<(), Failure> {
        let mut cs = CornerSurface::new();
        if tc.res.sameside {
            let plan = match precomputed {
                Some(plan) => plan,
                None => self.classify_same_side_corner(tc, ctx)?,
            };
            self.build_same_side_corner(tc, piv, ctx, &mut cs, &plan)?;
        } else {
            self.on_diff_corner(tc, ctx, &cs)?;
        }
        let isurf = lock(&cs.coin).surf();
        self.append_evi(&tc.vtx, isurf);
        self.base.my_list_stripe.push(cs.corner);
        Ok(())
    }

    /// Builds and writes a same-side corner surface according to its precomputed plan.
    fn build_same_side_corner(
        &mut self,
        tc: &TwoCorner,
        piv: &Pivot,
        ctx: &CornerFaces,
        cs: &mut CornerSurface,
        plan: &SameSideCornerPlan,
    ) -> Result<(), Failure> {
        self.base.done = match plan.kind {
            SameSideCornerKind::Toric { radius } => {
                self.toric_corner(tc, piv, ctx, cs, &plan.adaptors, radius)?
            }
            SameSideCornerKind::Filled => self.filled_corner(tc, piv, ctx, cs, &plan.adaptors)?,
        };
        if self.base.done {
            self.write_same_side_corner(tc, piv, ctx, cs)?;
        }
        Ok(())
    }

    /// `myEVIMap.ChangeFind(Vtx).Append(isurf)`, the list bound first when needed.
    pub(super) fn append_evi(&mut self, vtx: &Vertex, isurf: i32) {
        let key: martensite_tkbrep::topods::Shape = vtx.clone().into();
        self.base.my_evi_map.try_emplaced(key, Vec::new).push(isurf);
    }

    /// The direct construction: the torus joint of `ChFiKPartComputeData::ComputeCorner`.
    fn toric_corner(
        &mut self,
        tc: &TwoCorner,
        piv: &Pivot,
        ctx: &CornerFaces,
        cs: &CornerSurface,
        adaptors: &CornerAdaptors,
        radius: f64,
    ) -> Result<bool, Failure> {
        let ofaco = ctx.faco.orientation();
        let (mut ori, mut off1) = (ofaco, ctx.ff[0].orientation());
        let (oris, orisff1) = {
            let s = lock(&tc.st[0]);
            (
                s.orientation_on_face(tc.ifaco(0)),
                s.orientation_on_face(tc.ifaarc(0)),
            )
        };
        next_side(&mut ori, &mut off1, oris, orisff1, 1);
        let (op1, op2) = rotule_pivot_orientations(piv, ctx, &adaptors.ff)?;
        let [s, s1, s2] = adaptors.upcast_triple();
        ChFiKPartComputeData::compute_corner_rotule(
            &mut self.base.ds,
            &cs.coin,
            (&s, &s1, &s2),
            (ofaco, ori, op1, op2),
            radius,
        )
    }

    /// The construction by filling: the boundaries on the two fillets, on the common
    /// face and on the pivot (unless the fillets meet it at the same point).
    fn filled_corner(
        &mut self,
        tc: &TwoCorner,
        piv: &Pivot,
        ctx: &CornerFaces,
        cs: &mut CornerSurface,
        adaptors: &CornerAdaptors,
    ) -> Result<bool, Failure> {
        let (hfaco, hbrs) = (&adaptors.faco, &adaptors.ff);
        let (t3d, ta) = (self.base.tolapp3d, 2.0e-4);
        let mut b: Vec<Handle<dyn GeomFillBoundary>> = Vec::new();
        let mut fac_ends: Vec<(i32, Point2, Vector2)> = Vec::new();
        for k in 0..2 {
            let fiarc = tc.interference(k, tc.ifaarc(k));
            let fico = tc.interference(k, tc.ifaco(k));
            let upc = fiarc.parameter(tc.isfirst(k));
            let p2da = fiarc.pcurve_on_surf().value(upc)?;
            let p2df = fico.pcurve_on_surf().value(upc)?;
            let (p2dfac, v2dfac) = fico.pcurve_on_face().d1(upc)?;
            let surf = self
                .base
                .ds
                .surface(lock(&tc.sd[k]).surf())
                .surface()
                .clone();
            b.push(mkbound_geom(&surf, p2df, p2da, (t3d, ta), false)?);
            fac_ends.push((tc.sens[k], p2dfac, v2dfac));
        }
        let gfaco: Handle<dyn Adaptor3dSurface> = hfaco.upcast();
        let (bfac, pcurve_on_face) =
            mkbound_tangents_2d(&gfaco, fac_ends[0], fac_ends[1], (t3d, ta))?;
        let mut fil = GeomFillConstrainedFilling::new(8, 20);
        let mut hfapiv: Handle<dyn Adaptor3dSurface> = Handle::default();
        let mut pcurve_on_piv: Handle<dyn Geom2dCurve> = Handle::default();
        if piv.sameparam {
            fil.init_three([&bfac, &b[1], &b[0]], true)?;
        } else {
            let (lo, hi) = (piv.par.0.min(piv.par.1), piv.par.0.max(piv.par.1));
            let hpiv = piv.hpivot.get().ok_or_else(|| {
                Failure::with_message("Standard_NullObject", "PerformTwoCorner: no pivot")
            })?;
            let trim = hpiv.trim(lo, hi, self.base.tolesp)?;
            let bpiv: Handle<dyn GeomFillBoundary> =
                Handle::new(GeomFillSimpleBound::new(&trim, t3d, ta)).into_upcast();
            fil.init_four([&bfac, &b[1], &bpiv, &b[0]], true)?;
            let (_, darc) = hpiv.d1(piv.par.0)?;
            let b1 = b[0]
                .get()
                .ok_or_else(|| Failure::new("PerformTwoCorner: null bound"))?;
            let (_, lb1) = b1.bounds()?;
            let (_, dcf) = b1.d1(lb1)?;
            let pivotverslebas = darc.dot(dcf) <= 0.;
            let pcfalenvers = piv.par.0 > piv.par.1;
            let k = if pivotverslebas != pcfalenvers { 1 } else { 0 };
            cs.resetcp[k] = true;
            let mut fapiv = ctx.ff[k].clone();
            hfapiv = hbrs[k].upcast();
            fapiv.set_orientation(Orientation::Forward);
            let (pc, pctrans) = self.pcurve_on_pivot(&piv.edge, &fapiv, (lo, hi), pcfalenvers)?;
            pcurve_on_piv = pc;
            cs.pctrans = pctrans;
            cs.fapiv = fapiv;
        }
        let surfcoin = fil.surface().cast();
        self.base.complete_data_coin(
            &cs.coin,
            &surfcoin,
            (&gfaco, &pcurve_on_face),
            (&hfapiv, &pcurve_on_piv),
            ctx.faco.orientation(),
            true,
            [false; 4],
        )
    }

    /// The pcurve of the pivot on its face between the parameters of the fillets,
    /// reparameterized on [0, 1] and reversed when the fillets reach it backwards, and its
    /// transition.
    fn pcurve_on_pivot(
        &self,
        pivot: &martensite_tkbrep::topods::Edge,
        fapiv: &Face,
        (lo, hi): (f64, f64),
        pcfalenvers: bool,
    ) -> Result<(Handle<dyn Geom2dCurve>, Orientation), Failure> {
        let pcpivot = BRepAdaptorCurve2d::with_edge_on_face(pivot, fapiv)?;
        let mut pctrans = Orientation::Forward;
        let mut ex = Explorer::new(fapiv.as_ref(), ShapeEnum::Edge, ShapeEnum::Shape)?;
        while ex.more() {
            if ex.current().is_same(pivot) {
                pctrans = ex.current().orientation();
                break;
            }
            ex.next()?;
        }
        let pc: Handle<Geom2dBSplineCurve> = if pcpivot.get_type()? != CurveType::BSplineCurve {
            let trc: Handle<dyn Geom2dCurve> = Handle::new(Geom2dTrimmedCurve::new(
                &pcpivot.geom2d_adaptor().curve(),
                lo,
                hi,
                true,
                true,
            )?)
            .into_upcast();
            geom2d_convert::curve_to_bspline_curve(&trc, ParameterisationType::TgtThetaOver2)?
        } else {
            geom2d_convert::split_bspline_curve(
                &pcpivot.geom2d_adaptor().curve().cast(),
                lo,
                hi,
                self.base.tol2d,
                true,
            )?
        };
        let curve = pc
            .get()
            .ok_or_else(|| Failure::new("PerformTwoCorner: null pcurve on the pivot"))?;
        let mut kk = curve.knots();
        bsplclib::reparametrize(0., 1., &mut kk)?;
        curve.set_knots(&kk)?;
        if pcfalenvers {
            curve.reverse()?;
            pctrans = reverse(pctrans);
        }
        Ok((pc.cast(), pctrans))
    }
}
