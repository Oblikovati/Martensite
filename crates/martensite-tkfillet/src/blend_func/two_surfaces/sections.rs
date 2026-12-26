//! The sections of the fillet functions at a point of a blend line: poles, 2d poles and
//! weights, with their first derivatives along the guide. The caller runs
//! `ComputeValues` at the point first.
use super::super::SectionShape;
use super::super::linalg::{vector, vget, vset};
use super::super::section_solve::{solve_derivatives, solve_second_derivatives};
use super::super::true_normal::TrueNormal;
use super::canal::{
    CanalInputsD0, CanalInputsD1, canal_circle_d0, canal_circle_d1, oriented_const_normal_d0,
    oriented_const_normal_d1,
};
use super::equations::center;
use super::sections_d2::SecondOrderTangents;
use super::solution::project_normal;
use super::{Radii, TwoSurfaceCore};
use crate::blend::{BlendPoint, SectionPoles};
use crate::chfi3d::CANAL_ENVELOPE_DECLINE;
use martensite_tkernel::ncollection::Array1;
use martensite_tkernel::standard::Failure;
use martensite_tkg2d::geom2d::arrays::put;
use martensite_tkgeomalgo::geom_fill::{ArcPolesD1, CircleD0, CircleD1};
use martensite_tkgeombase::approx::SweepD1;
use martensite_tkmath::gp::{Point2, Point3, Vector2, Vector3};
use martensite_tkmath::math::Vector;

pub(crate) use super::queries::CircleSection;

/// The parameters of `point` on both surfaces as the vector `X`.
pub(crate) fn point_parameters(point: &BlendPoint) -> Result<Vector<'static>, Failure> {
    let (u1, v1) = point.parameters_on_s1()?;
    let (u2, v2) = point.parameters_on_s2()?;
    let mut x = vector(4)?;
    for (i, value) in (1..).zip([u1, v1, u2, v2]) {
        vset(&mut x, i, value)?;
    }
    Ok(x)
}

/// The four values of `x`.
pub(super) fn values4(x: &Vector<'_>) -> Result<[f64; 4], Failure> {
    Ok([vget(x, 1)?, vget(x, 2)?, vget(x, 3)?, vget(x, 4)?])
}

/// `Poles2d(Lower) = (X1, X2); Poles2d(Upper) = (X3, X4)`.
pub(super) fn put_2d<T>(
    array: &mut Array1<'_, T>,
    values: [f64; 4],
    make: fn(f64, f64) -> T,
) -> Result<(), Failure> {
    let (low, up) = (array.lower(), array.upper());
    put(array, low, make(values[0], values[1]))?;
    put(array, up, make(values[2], values[3]))
}

/// The derivatives of the 2d poles, written at the bounds of `Poles2d` as natively.
pub(super) fn put_2d_at(
    array: &mut Array1<'_, Vector2>,
    bounds: (i32, i32),
    values: [f64; 4],
) -> Result<(), Failure> {
    put(array, bounds.0, Vector2::new(values[0], values[1]))?;
    put(array, bounds.1, Vector2::new(values[2], values[3]))
}

/// The linear section: the two points with unit weights.
pub(super) fn linear_ends(
    poles: &mut Array1<'_, Point3>,
    weights: &mut Array1<'_, f64>,
    pts: [Point3; 2],
) -> Result<(), Failure> {
    let (low, upp) = (poles.lower(), poles.upper());
    put(poles, low, pts[0])?;
    put(poles, upp, pts[1])?;
    put(weights, low, 1.0)?;
    put(weights, upp, 1.0)
}

/// The projected normals and the center of a circular section, before orientation.
pub(super) struct CircleFrame {
    pub ns1: Vector3,
    pub ns2: Vector3,
    pub center: Point3,
}

/// The law derivative of the section radius: 0 for a constant radius, `dray` (negated for a
/// negative radius, "to avoid std::abs(dray)") for an evolutive one, and the same for the
/// second derivative.
pub(super) fn radius_derivatives(radii: Radii) -> (f64, f64) {
    match radii {
        Radii::Constant { .. } => (0., 0.),
        Radii::Evolutive {
            ray, dray, d2ray, ..
        } => {
            if ray < 0. {
                (-dray, -d2ray)
            } else {
                (dray, d2ray)
            }
        }
    }
}

impl TwoSurfaceCore {
    /// The surface normals (exact 3D in rolling-ball mode, else projected into `nplan`)
    /// and the sphere center of the section.
    pub(super) fn circle_frame(&self, radii: Radii) -> CircleFrame {
        let (ns1, ns2) = if self.is_rolling_ball() {
            (
                TrueNormal::new(self.s1.nsurf).unit_normal(),
                TrueNormal::new(self.s2.nsurf).unit_normal(),
            )
        } else {
            let nplan = self.plane.nplan;
            (
                project_normal(nplan, self.s1.nsurf),
                project_normal(nplan, self.s2.nsurf),
            )
        };
        CircleFrame {
            ns1,
            ns2,
            center: center(self.s1.pts, radii.ray1(), ns1),
        }
    }

    /// Reference section plane normal oriented for `choix`.
    pub(super) fn reference_plane_normal(&self) -> Vector3 {
        if self.choix % 2 != 0 {
            -self.plane.nplan
        } else {
            self.plane.nplan
        }
    }

    /// Orients a surface normal (or its derivative) so it points from sphere center to contact
    /// point `(P_i - C) / |R|`.
    pub(super) fn orient_ball_vector(radii: Radii, second: bool, v: Vector3) -> Vector3 {
        if radii.positive(second) ^ (radii.radius_sign() < 0.0) {
            -v
        } else {
            v
        }
    }

    /// Packs the 0th-order canal-circle inputs for an already-computed center velocity `d_center`.
    pub(super) fn canal_inputs_d0(&self, radii: Radii, d_center: Vector3) -> CanalInputsD0 {
        let frame = self.circle_frame(radii);
        CanalInputsD0 {
            pts1: self.s1.pts,
            pts2: self.s2.pts,
            center: frame.center,
            d_center,
            u1_ball: Self::orient_ball_vector(radii, false, frame.ns1),
            u2_ball: Self::orient_ball_vector(radii, true, frame.ns2),
            r: radii.circle_radius(),
            dr: radius_derivatives(radii).0,
            np_ref: self.reference_plane_normal(),
        }
    }

    /// Computes the active rolling-ball circle (canal characteristic circle for evolutive
    /// radii, or great-circle ball plane for constant radii). Uses cached contact tangents
    /// when `use_cached_tangents` is true, else solves `DEDX * X' = -DEDT`.
    pub(super) fn active_rolling_circle_d0(
        &self,
        radii: Radii,
        use_cached_tangents: bool,
    ) -> Result<CircleD0, Failure> {
        if !radii.is_evolutive() {
            return Ok(self.rolling_const_circle_d0(radii));
        }
        if use_cached_tangents {
            return self.canal_circle_for_tangent(
                radii,
                [self.tg12d.x(), self.tg12d.y()],
                self.tg1,
            );
        }
        self.solve_canal_circle_d0(radii)
    }

    /// Evaluates the canal characteristic circle for a solved `(du1/dt, dv1/dt)` and `tg1`.
    fn canal_circle_for_tangent(
        &self,
        radii: Radii,
        s1_uv: [f64; 2],
        tg1: Vector3,
    ) -> Result<CircleD0, Failure> {
        let mut dnorm1w = Vector3::default();
        dnorm1w.set_linear_form_offset(
            s1_uv[0],
            self.s1.normal.dndu,
            s1_uv[1],
            self.s1.normal.dndv,
            self.s1.normal.dnw,
        );
        let frame = self.circle_frame(radii);
        let tgc = Self::center_derivative_with(radii, dnorm1w, frame.ns1, tg1);
        canal_circle_d0(&self.canal_inputs_d0(radii, tgc))
    }

    /// Computes the rolling-ball canal characteristic circle from the order-1 equations
    /// (`DEDX * X' = -DEDT`), declining with `CANAL_ENVELOPE_DECLINE` when singular.
    pub(super) fn solve_canal_circle_d0(&self, radii: Radii) -> Result<CircleD0, Failure> {
        let near = self.s1.pts.is_equal(&self.s2.pts, 1.0e-4);
        let Some(s) = solve_derivatives(&self.eq.dedx, &self.eq.dedt, near)? else {
            return Err(Failure::with_message(
                CANAL_ENVELOPE_DECLINE,
                "CanalCircle: singular derivative Jacobian (cannot determine ball center velocity C'); expected non-singular contact system",
            ));
        };
        let mut tg1 = Vector3::default();
        tg1.set_linear_form(s[0], self.s1.jet.d1u, s[1], self.s1.jet.d1v);
        self.canal_circle_for_tangent(radii, [s[0], s[1]], tg1)
    }

    /// Constant-radius rolling-ball circle in the great-circle plane `unit(u1 x u2)`.
    fn rolling_const_circle_d0(&self, radii: Radii) -> CircleD0 {
        let frame = self.circle_frame(radii);
        let u1 = Self::orient_ball_vector(radii, false, frame.ns1);
        let u2 = Self::orient_ball_vector(radii, true, frame.ns2);
        let np_ref = self.reference_plane_normal();
        let np = oriented_const_normal_d0(u1, u2, np_ref, np_ref);
        self.circle_d0(&frame, [u1, u2, np], radii)
    }

    pub(super) fn circle_d0(
        &self,
        frame: &CircleFrame,
        normals: [Vector3; 3],
        radii: Radii,
    ) -> CircleD0 {
        let [ns1, ns2, nplan] = normals;
        CircleD0 {
            ns1,
            ns2,
            nplan,
            pts1: self.s1.pts,
            pts2: self.s2.pts,
            rayon: radii.circle_radius(),
            center: frame.center,
        }
    }

    /// `Section(P, Poles, Poles2d, Weigths)` at the computed point `x`.
    pub(crate) fn section_d0(
        &mut self,
        x: &Vector<'_>,
        out: SectionPoles<'_, '_, '_, '_>,
        radii: Radii,
    ) -> Result<(), Failure> {
        self.record_distance();
        put_2d(out.poles2d, values4(x)?, Point2::new)?;
        if self.shape == SectionShape::Linear {
            return linear_ends(out.poles, out.weights, [self.s1.pts, self.s2.pts]);
        }
        if self.is_rolling_ball() {
            let circle = self.active_rolling_circle_d0(radii, false)?;
            return self.write_section_d0(&circle, out.poles, out.weights);
        }
        let frame = self.circle_frame(radii);
        let (mut ns1, mut ns2, mut np) = (frame.ns1, frame.ns2, self.plane.nplan);
        // ns1 (resp. ns2) is oriented from the center to pts1 (resp. pts2), and the
        // trihedron ns1, ns2, nplan is made direct.
        if radii.positive(false) {
            ns1.reverse();
        }
        if radii.positive(true) {
            ns2.reverse();
        }
        if self.choix % 2 != 0 {
            np.reverse();
        }
        self.write_section_d0(
            &self.circle_d0(&frame, [ns1, ns2, np], radii),
            out.poles,
            out.weights,
        )
    }

    /// `Section(P, Poles, DPoles, Poles2d, DPoles2d, Weigths, DWeigths)` at the computed
    /// point `sol`: true when the derivatives are computed.
    pub(crate) fn section_d1(
        &mut self,
        sol: &Vector<'_>,
        out: SweepD1<'_, '_>,
        radii: Radii,
    ) -> Result<bool, Failure> {
        self.record_distance();
        if self.is_rolling_evolutive(radii) {
            return self.canal_section_d1(sol, out, radii);
        }
        let near = self.s1.pts.is_equal(&self.s2.pts, 1.0e-4);
        let secmember = solve_derivatives(&self.eq.dedx, &self.eq.dedt, near)?;
        let (n1, n2) = (self.s1.normal, self.s2.normal);
        let (mut dnorm1w, mut dnorm2w) = (Vector3::default(), Vector3::default());
        if let Some(s) = secmember {
            self.tg1
                .set_linear_form(s[0], self.s1.jet.d1u, s[1], self.s1.jet.d1v);
            self.tg2
                .set_linear_form(s[2], self.s2.jet.d1u, s[3], self.s2.jet.d1v);
            dnorm1w.set_linear_form_offset(s[0], n1.dndu, s[1], n1.dndv, n1.dnw);
            dnorm2w.set_linear_form_offset(s[2], n2.dndu, s[3], n2.dndv, n2.dnw);
        }
        put_2d(out.poles2d, values4(sol)?, Point2::new)?;
        if let Some(s) = secmember {
            let bounds = (out.poles2d.lower(), out.poles2d.upper());
            put_2d_at(out.d_poles2d, bounds, s)?;
        }
        if self.shape == SectionShape::Linear {
            return self.linear_d1(out, secmember.is_some());
        }
        self.circle_d1(out, secmember.is_some(), [dnorm1w, dnorm2w], radii)
    }

    /// 1st-order canal section from order-2 equations (`C'` and `C''` via
    /// `solve_second_derivatives`); declines with `CANAL_ENVELOPE_DECLINE` when singular.
    fn canal_section_d1(
        &mut self,
        sol: &Vector<'_>,
        out: SweepD1<'_, '_>,
        radii: Radii,
    ) -> Result<bool, Failure> {
        let near = self.s1.pts.is_equal(&self.s2.pts, 1.0e-4);
        let solved = solve_second_derivatives(&self.eq, near)?;
        let tangents = solved.map(|(s1, s2)| self.second_order_tangents(s1, s2));
        put_2d(out.poles2d, values4(sol)?, Point2::new)?;
        if let Some((s1, _)) = solved {
            put_2d_at(
                out.d_poles2d,
                (out.poles2d.lower(), out.poles2d.upper()),
                s1,
            )?;
        }
        if self.shape == SectionShape::Linear {
            return self.linear_d1(out, tangents.is_some());
        }
        let Some(t) = tangents else {
            return Err(Failure::with_message(
                CANAL_ENVELOPE_DECLINE,
                "CanalCircle: singular second-order Jacobian (cannot determine ball center acceleration C''); expected non-singular contact system",
            ));
        };
        self.write_canal_d1(&t, out, radii)
    }

    /// Writes 1st-order canal poles and weights from solved second-order tangents.
    fn write_canal_d1(
        &self,
        t: &SecondOrderTangents,
        out: SweepD1<'_, '_>,
        radii: Radii,
    ) -> Result<bool, Failure> {
        let frame = self.circle_frame(radii);
        let tgc = self.center_derivative(radii, t.dnorm1w, frame.ns1);
        let dtgc = Self::center_second_derivative(radii, t, frame.ns1);
        let d1_inp = CanalInputsD1 {
            d0: self.canal_inputs_d0(radii, tgc),
            d2_center: dtgc,
            du1_ball: Self::orient_ball_vector(radii, false, t.dnorm1w),
            du2_ball: Self::orient_ball_vector(radii, true, t.dnorm2w),
            d2r: radius_derivatives(radii).1,
            tang1: self.tg1,
            tang2: self.tg2,
        };
        let c = canal_circle_d1(&d1_inp)?;
        let arc = ArcPolesD1 {
            poles: out.poles,
            d_poles: out.d_poles,
            weights: out.weights,
            d_weights: out.d_weights,
        };
        self.write_section_d1(&c, arc)
    }

    /// The linear case of the first-derivative section.
    fn linear_d1(&self, out: SweepD1<'_, '_>, derivatives: bool) -> Result<bool, Failure> {
        linear_ends(out.poles, out.weights, [self.s1.pts, self.s2.pts])?;
        if derivatives {
            let (low, upp) = (out.poles.lower(), out.poles.upper());
            put(out.d_poles, low, self.tg1)?;
            put(out.d_poles, upp, self.tg2)?;
            put(out.d_weights, low, 0.0)?;
            put(out.d_weights, upp, 0.0)?;
        }
        Ok(derivatives)
    }

    /// `tgc`: the derivative of the center along the guide, for a given contact tangent `tg1`.
    pub(super) fn center_derivative_with(
        radii: Radii,
        dnorm1w: Vector3,
        ns1: Vector3,
        tg1: Vector3,
    ) -> Vector3 {
        let mut tgc = Vector3::default();
        match radii {
            // = tg1.Added(ray1*dn1w)
            Radii::Constant { ray1, .. } => tgc.set_scaled_sum(ray1, dnorm1w, tg1),
            Radii::Evolutive { sg1, ray, dray, .. } => {
                tgc.set_linear_form_offset(sg1 * ray, dnorm1w, sg1 * dray, ns1, tg1)
            }
        }
        tgc
    }

    /// `tgc`: the derivative of the center along the guide.
    pub(super) fn center_derivative(
        &self,
        radii: Radii,
        dnorm1w: Vector3,
        ns1: Vector3,
    ) -> Vector3 {
        Self::center_derivative_with(radii, dnorm1w, ns1, self.tg1)
    }

    /// The circular case of the first-derivative section.
    fn circle_d1(
        &self,
        out: SweepD1<'_, '_>,
        derivatives: bool,
        dnorm: [Vector3; 2],
        radii: Radii,
    ) -> Result<bool, Failure> {
        let frame = self.circle_frame(radii);
        let (mut ns1, mut ns2) = (frame.ns1, frame.ns2);
        let [mut dnorm1w, mut dnorm2w] = dnorm;
        let tgc = if derivatives {
            self.center_derivative(radii, dnorm1w, ns1)
        } else {
            Vector3::default()
        };
        // ns1 is oriented from the center to pts1, and ns2 from the center to pts2, and
        // the trihedron ns1, ns2, nplan is made direct.
        if radii.positive(false) {
            ns1.reverse();
            dnorm1w.reverse();
        }
        if radii.positive(true) {
            ns2.reverse();
            dnorm2w.reverse();
        }
        let (np, dnp) = if self.is_rolling_ball() {
            let np_ref = self.reference_plane_normal();
            if derivatives {
                oriented_const_normal_d1(ns1, dnorm1w, ns2, dnorm2w, np_ref, tgc)
            } else {
                (
                    oriented_const_normal_d0(ns1, ns2, np_ref, np_ref),
                    Vector3::default(),
                )
            }
        } else {
            let (mut np, mut dnp) = (self.plane.nplan, self.plane.dnplan);
            if self.choix % 2 != 0 {
                np.reverse();
                dnp.reverse();
            }
            (np, dnp)
        };
        let circle = self.circle_d0(&frame, [ns1, ns2, np], radii);
        if !derivatives {
            self.write_section_d0(&circle, out.poles, out.weights)?;
            return Ok(false);
        }
        let d_rayon = radius_derivatives(radii).0;
        let c = CircleD1 {
            circle,
            dn1w: dnorm1w,
            dn2w: dnorm2w,
            dnplan: dnp,
            tang1: self.tg1,
            tang2: self.tg2,
            d_rayon,
            d_center: tgc,
        };
        let arc = ArcPolesD1 {
            poles: out.poles,
            d_poles: out.d_poles,
            weights: out.weights,
            d_weights: out.d_weights,
        };
        self.write_section_d1(&c, arc)
    }
}
