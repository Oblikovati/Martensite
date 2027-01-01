//! Uncontended, lock-free 3D curve snapshot for hot inner-loop evaluators (`GlobalOptimum`).
use super::curve_eval::boundary_span;
use super::curve_state::{AdaptorState, BSplineData, BezierData, CurveData};
use super::direct_eval_poly::{FlatInputs, SpanPoly3d};
use super::direct_trsf::{curve_d1_transformed, curve_d2_transformed, non_identity, trsf_bits_eq};
use super::{GeomAdaptorCurve, GeomTransformedCurveSource};
use crate::adaptor3d::Adaptor3dCurve;
use crate::geom::{GeomBSplineCurve, GeomCurve};
use martensite_tkernel::standard::{Failure, Handle, project_concrete, project_interface};
use martensite_tkmath::bsplclib::CacheParams;
use martensite_tkmath::elclib;
use martensite_tkmath::gp::{
    Circle3, Ellipse3, Hyperbola3, Line3, Parabola3, Point3, Transform3, Vector3,
};

const MAX_SNAPSHOT_SPANS: i32 = 32;
const ZERO_VEC: Vector3 = Vector3::new(0.0, 0.0, 0.0);

/// Precomputed boundary `LocalD0/D1/D2` values at `first` and `last` of a B-spline adaptor.
#[derive(Clone, Copy)]
struct BoundaryEnds3d {
    first_d0: Point3,
    first_d1: (Point3, Vector3),
    first_d2: (Point3, Vector3, Vector3),
    last_d0: Point3,
    last_d1: (Point3, Vector3),
    last_d2: (Point3, Vector3, Vector3),
}

#[derive(Clone)]
enum DirectKind {
    Line(Line3),
    Circle(Circle3),
    Ellipse(Ellipse3),
    Hyperbola(Hyperbola3),
    Parabola(Parabola3),
    Bezier(Box<SpanPoly3d>),
    SingleSpan {
        poly: Box<SpanPoly3d>,
        ends: Box<BoundaryEnds3d>,
    },
    MultiSpan {
        spans: Vec<SpanPoly3d>,
        ends: Box<BoundaryEnds3d>,
    },
}

/// Owned, lock-free evaluator reproducing `GeomAdaptorCurve` / `GeomAdaptorTransformedCurve`
/// bit for bit without lock acquisitions or virtual dispatches;
/// `let direct = adaptor.direct_evaluator();`.
#[derive(Clone)]
pub struct DirectCurveEval3d {
    curve: Handle<dyn GeomCurve>,
    bspline_revision: Option<u64>,
    first: f64,
    last: f64,
    trsf: Option<Transform3>,
    kind: DirectKind,
}

pub(super) type CurveD1AndD2 = ((Point3, Vector3), (Point3, Vector3, Vector3));

impl DirectCurveEval3d {
    /// Projects `GeomAdaptorCurve`, `GeomAdaptorTransformedCurve`, or `BRepAdaptorCurve`
    /// into an unshared direct evaluator when possible; `DirectCurveEval3d::from_adaptor(curve)`.
    pub fn from_adaptor(curve: &dyn Adaptor3dCurve) -> Option<Self> {
        if let Some(geom) = project_concrete::<GeomAdaptorCurve>(curve) {
            return geom.direct_evaluator(None);
        }
        if let Some(source) = project_interface::<dyn GeomTransformedCurveSource>(curve) {
            return source.transformed_curve().direct_evaluator();
        }
        None
    }

    /// Checks in O(1) whether `self` still matches `curve` and its live spline revision;
    /// `if !direct.matches_adaptor(curve) { ... }`.
    pub fn matches_adaptor(&self, curve: &dyn Adaptor3dCurve) -> bool {
        if let Some(geom) = project_concrete::<GeomAdaptorCurve>(curve) {
            return geom.direct_matches(self, None);
        }
        if let Some(source) = project_interface::<dyn GeomTransformedCurveSource>(curve) {
            return source.transformed_curve().direct_matches(self);
        }
        false
    }

    pub(super) fn from_state(state: &AdaptorState, trsf: Option<Transform3>) -> Option<Self> {
        if state.data.has_eval_rep() || !state.first.is_finite() || !state.last.is_finite() {
            return None;
        }
        let (kind, bspline_revision) = build_direct_kind(state)?;
        Some(Self {
            curve: state.curve.clone(),
            bspline_revision,
            first: state.first,
            last: state.last,
            trsf: non_identity(trsf),
            kind,
        })
    }

    pub(super) fn matches_state(&self, state: &AdaptorState, trsf: Option<Transform3>) -> bool {
        if state.data.has_eval_rep() || self.curve != state.curve {
            return false;
        }
        if self.first.to_bits() != state.first.to_bits()
            || self.last.to_bits() != state.last.to_bits()
        {
            return false;
        }
        if !trsf_bits_eq(self.trsf, non_identity(trsf)) {
            return false;
        }
        match &state.data {
            CurveData::BSpline(b) => self.bspline_revision == Some(b.curve.modification_revision()),
            _ => self.bspline_revision.is_none(),
        }
    }

    /// Evaluates `D0(u)` directly; `direct.d0(0.5)?`.
    #[inline]
    pub fn d0(&self, u: f64) -> Result<Point3, Failure> {
        let point = self.raw_d0(u)?;
        Ok(match self.trsf {
            Some(trsf) => point.transformed(trsf),
            None => point,
        })
    }

    /// Evaluates exact `D0(u)` alongside `D1(u)` in one pass; `direct.d1_with_d0(0.5)?`.
    #[inline]
    pub fn d1_with_d0(&self, u: f64) -> Result<(Point3, Point3, Vector3), Failure> {
        let (p0, p1, v1) = self.raw_d1_with_d0(u)?;
        Ok(match self.trsf {
            Some(trsf) => (
                p0.transformed(trsf),
                p1.transformed(trsf),
                v1.transformed(trsf),
            ),
            None => (p0, p1, v1),
        })
    }

    /// Evaluates exact `D0(u)` alongside `D2(u)` in one pass; `direct.d2_with_d0(0.5)?`.
    #[inline]
    pub fn d2_with_d0(&self, u: f64) -> Result<(Point3, Point3, Vector3, Vector3), Failure> {
        let (p0, p2, v1, v2) = self.raw_d2_with_d0(u)?;
        Ok(match self.trsf {
            Some(trsf) => (
                p0.transformed(trsf),
                p2.transformed(trsf),
                v1.transformed(trsf),
                v2.transformed(trsf),
            ),
            None => (p0, p2, v1, v2),
        })
    }

    /// Evaluates `D1(u)` directly at 0 ULP parity with `Adaptor3dCurve::eval_d1`;
    /// `let (p, v1) = direct.d1(0.5)?;`.
    #[inline]
    pub fn d1(&self, u: f64) -> Result<(Point3, Vector3), Failure> {
        let (_, p1, v1) = self.d1_with_d0(u)?;
        Ok((p1, v1))
    }

    /// Evaluates `D2(u)` directly at 0 ULP parity with `Adaptor3dCurve::eval_d2`;
    /// `let (p, v1, v2) = direct.d2(0.5)?;`.
    #[inline]
    pub fn d2(&self, u: f64) -> Result<(Point3, Vector3, Vector3), Failure> {
        let (_, p2, v1, v2) = self.d2_with_d0(u)?;
        Ok((p2, v1, v2))
    }

    /// Evaluates `(D1(u), D2(u))` in a single polynomial pass whenever `D1` and `D2`
    /// share bit-identical `(P, V1)` outputs, falling back to `(d1, d2)` otherwise;
    /// `let (d1, d2) = direct.d1_and_d2(0.5)?;`.
    #[inline]
    pub fn d1_and_d2(&self, u: f64) -> Result<CurveD1AndD2, Failure> {
        if let Some(pair) = self.try_fused_d1_and_d2(u) {
            return pair;
        }
        Ok((self.d1(u)?, self.d2(u)?))
    }

    fn try_fused_d1_and_d2(&self, u: f64) -> Option<Result<CurveD1AndD2, Failure>> {
        match &self.kind {
            DirectKind::Bezier(poly) => fuse_poly_d1_d2(poly, u, self.trsf),
            DirectKind::SingleSpan { poly, ends } => self
                .boundary_d1_and_d2(u, ends)
                .map(Ok)
                .or_else(|| fuse_poly_d1_d2(poly, u, self.trsf)),
            DirectKind::MultiSpan { spans, ends } => self
                .boundary_d1_and_d2(u, ends)
                .map(Ok)
                .or_else(|| fuse_poly_d1_d2(select_span(spans, u), u, self.trsf)),
            _ => None,
        }
    }

    #[inline]
    fn boundary_d1_and_d2(&self, u: f64, ends: &BoundaryEnds3d) -> Option<CurveD1AndD2> {
        let (d1, d2) = if u == self.first {
            (ends.first_d1, ends.first_d2)
        } else if u == self.last {
            (ends.last_d1, ends.last_d2)
        } else {
            return None;
        };
        Some((
            curve_d1_transformed(d1, self.trsf),
            curve_d2_transformed(d2, self.trsf),
        ))
    }

    #[inline]
    fn raw_d0(&self, u: f64) -> Result<Point3, Failure> {
        match &self.kind {
            DirectKind::Line(line) => Ok(elclib::value(u, line)),
            DirectKind::Circle(circle) => Ok(elclib::value(u, circle)),
            DirectKind::Ellipse(ellipse) => Ok(elclib::value(u, ellipse)),
            DirectKind::Hyperbola(hyperbola) => Ok(elclib::value(u, hyperbola)),
            DirectKind::Parabola(parabola) => Ok(elclib::value(u, parabola)),
            DirectKind::Bezier(poly) => poly.d0(u),
            DirectKind::SingleSpan { poly, ends } => {
                self.boundary_d0(u, ends).map_or_else(|| poly.d0(u), Ok)
            }
            DirectKind::MultiSpan { spans, ends } => self
                .boundary_d0(u, ends)
                .map_or_else(|| select_span(spans, u).d0(u), Ok),
        }
    }

    fn raw_d1_with_d0(&self, u: f64) -> Result<(Point3, Point3, Vector3), Failure> {
        match &self.kind {
            DirectKind::Line(line) => {
                let (p, v1) = elclib::d1(u, line);
                Ok((p, p, v1))
            }
            DirectKind::Circle(c) => Ok(with_d0(elclib::value(u, c), elclib::d1(u, c))),
            DirectKind::Ellipse(e) => Ok(with_d0(elclib::value(u, e), elclib::d1(u, e))),
            DirectKind::Hyperbola(h) => Ok(with_d0(elclib::value(u, h), elclib::d1(u, h))),
            DirectKind::Parabola(p) => Ok(with_d0(elclib::value(u, p), elclib::d1(u, p))),
            DirectKind::Bezier(poly) => poly.d1_with_d0(u),
            DirectKind::SingleSpan { poly, ends } => self
                .boundary_d1(u, ends)
                .map_or_else(|| poly.d1_with_d0(u), Ok),
            DirectKind::MultiSpan { spans, ends } => self
                .boundary_d1(u, ends)
                .map_or_else(|| select_span(spans, u).d1_with_d0(u), Ok),
        }
    }

    fn raw_d2_with_d0(&self, u: f64) -> Result<(Point3, Point3, Vector3, Vector3), Failure> {
        match &self.kind {
            DirectKind::Line(line) => {
                let (p, v1) = elclib::d1(u, line);
                Ok((p, p, v1, ZERO_VEC))
            }
            DirectKind::Circle(c) => Ok(with_d2(elclib::value(u, c), elclib::d2(u, c))),
            DirectKind::Ellipse(e) => Ok(with_d2(elclib::value(u, e), elclib::d2(u, e))),
            DirectKind::Hyperbola(h) => Ok(with_d2(elclib::value(u, h), elclib::d2(u, h))),
            DirectKind::Parabola(p) => Ok(with_d2(elclib::value(u, p), elclib::d2(u, p))),
            DirectKind::Bezier(poly) => poly.d2_with_d0(u),
            DirectKind::SingleSpan { poly, ends } => self
                .boundary_d2(u, ends)
                .map_or_else(|| poly.d2_with_d0(u), Ok),
            DirectKind::MultiSpan { spans, ends } => self
                .boundary_d2(u, ends)
                .map_or_else(|| select_span(spans, u).d2_with_d0(u), Ok),
        }
    }

    #[inline]
    fn boundary_d0(&self, u: f64, ends: &BoundaryEnds3d) -> Option<Point3> {
        if u == self.first {
            return Some(ends.first_d0);
        }
        (u == self.last).then_some(ends.last_d0)
    }

    #[inline]
    fn boundary_d1(&self, u: f64, ends: &BoundaryEnds3d) -> Option<(Point3, Point3, Vector3)> {
        if u == self.first {
            return Some((ends.first_d0, ends.first_d1.0, ends.first_d1.1));
        }
        (u == self.last).then_some((ends.last_d0, ends.last_d1.0, ends.last_d1.1))
    }

    #[inline]
    fn boundary_d2(
        &self,
        u: f64,
        ends: &BoundaryEnds3d,
    ) -> Option<(Point3, Point3, Vector3, Vector3)> {
        if u == self.first {
            let (p, v1, v2) = ends.first_d2;
            return Some((ends.first_d0, p, v1, v2));
        }
        (u == self.last).then(|| {
            let (p, v1, v2) = ends.last_d2;
            (ends.last_d0, p, v1, v2)
        })
    }
}

#[inline]
fn with_d0(p0: Point3, d1: (Point3, Vector3)) -> (Point3, Point3, Vector3) {
    let (p1, v1) = d1;
    (p0, p1, v1)
}

#[inline]
fn with_d2(
    p0: Point3,
    (p2, v1, v2): (Point3, Vector3, Vector3),
) -> (Point3, Point3, Vector3, Vector3) {
    (p0, p2, v1, v2)
}

#[inline]
fn fuse_poly_d1_d2(
    poly: &SpanPoly3d,
    u: f64,
    trsf: Option<Transform3>,
) -> Option<Result<CurveD1AndD2, Failure>> {
    if poly.is_rational || poly.params.degree < 2 {
        return None;
    }
    Some(poly.d2_with_d0(u).map(|(_, p2, v1, v2)| {
        let (tp, tv1, tv2) = curve_d2_transformed((p2, v1, v2), trsf);
        ((tp, tv1), (tp, tv1, tv2))
    }))
}

/// Returns the live `GeomBSplineCurve::modification_revision()` of an adapted 3D curve;
/// `let rev = adaptor_bspline_curve_revision(curve);`.
pub fn adaptor_bspline_curve_revision(curve: &dyn Adaptor3dCurve) -> Option<u64> {
    if let Some(geom) = project_concrete::<GeomAdaptorCurve>(curve) {
        return geom.bspline_revision();
    }
    if let Some(source) = project_interface::<dyn GeomTransformedCurveSource>(curve) {
        return source.transformed_curve().bspline_revision();
    }
    None
}

fn build_direct_kind(state: &AdaptorState) -> Option<(DirectKind, Option<u64>)> {
    let kind = match &state.data {
        CurveData::Line(line) => DirectKind::Line(*line),
        CurveData::Circle(circle) => DirectKind::Circle(*circle),
        CurveData::Ellipse(ellipse) => DirectKind::Ellipse(*ellipse),
        CurveData::Hyperbola(hyperbola) => DirectKind::Hyperbola(*hyperbola),
        CurveData::Parabola(parabola) => DirectKind::Parabola(*parabola),
        CurveData::Bezier(bezier) => build_bezier_kind(bezier, state.first)?,
        CurveData::BSpline(bspline) => {
            let (kind, rev) = build_bspline_kind(bspline, state.first, state.last)?;
            return Some((kind, Some(rev)));
        }
        _ => return None,
    };
    Some((kind, None))
}

fn build_bezier_kind(bezier: &BezierData, first: f64) -> Option<DirectKind> {
    if bezier.curve.is_periodic() {
        return None;
    }
    let degree = bezier.curve.degree();
    let poles = bezier.curve.poles();
    let weights = bezier.curve.weights();
    let poly = SpanPoly3d::from_bezier(degree, &poles, weights.as_ref(), first)?;
    Some(DirectKind::Bezier(Box::new(poly)))
}

fn build_bspline_kind(bspline: &BSplineData, first: f64, last: f64) -> Option<(DirectKind, u64)> {
    let ends = Box::new(build_boundary_ends(&bspline.curve, first, last)?);
    let (mut spans, rev) = collect_curve_spans(&bspline.curve, (first, last))?;
    if spans.len() == 1 {
        let kind = DirectKind::SingleSpan {
            poly: Box::new(spans.pop()?),
            ends,
        };
        return Some((kind, rev));
    }
    Some((DirectKind::MultiSpan { spans, ends }, rev))
}

fn collect_curve_spans(
    curve: &GeomBSplineCurve,
    range: (f64, f64),
) -> Option<(Vec<SpanPoly3d>, u64)> {
    curve.with_cache_build_inputs(|(degree, periodic), flat, poles, weights| {
        if periodic {
            return None;
        }
        let rev = curve.modification_revision();
        Some((collect_spans(degree, (flat, poles, weights), range)?, rev))
    })
}

fn collect_spans(
    degree: i32,
    inputs: FlatInputs<'_>,
    range: (f64, f64),
) -> Option<Vec<SpanPoly3d>> {
    let flat = inputs.0;
    let meta = CacheParams::new(degree, false, flat).ok()?;
    if meta.span_index_max - meta.span_index_min + 1 > MAX_SNAPSHOT_SPANS {
        return None;
    }
    let mut spans = Vec::new();
    for idx in meta.span_index_min..=meta.span_index_max {
        let bounds = (*flat.value(idx).ok()?, *flat.value(idx + 1).ok()?);
        if span_overlaps_range(idx, &meta, bounds, range) {
            let mid = 0.5 * (bounds.0 + bounds.1);
            spans.push(SpanPoly3d::from_flat_knots((degree, mid), inputs)?);
        }
    }
    (!spans.is_empty()).then_some(spans)
}

fn span_overlaps_range(
    idx: i32,
    meta: &CacheParams,
    (s0, s1): (f64, f64),
    (first, last): (f64, f64),
) -> bool {
    if s1 <= s0 {
        return false;
    }
    let keep_min = idx == meta.span_index_min && first <= s1;
    let keep_max = idx == meta.span_index_max && last >= s0;
    (s1 >= first && s0 <= last) || keep_min || keep_max
}

fn build_boundary_ends(curve: &GeomBSplineCurve, first: f64, last: f64) -> Option<BoundaryEnds3d> {
    let (s1, f1) = boundary_span(curve, first, first, last).ok()??;
    let (s2, f2) = if first == last {
        (s1, f1)
    } else {
        boundary_span(curve, last, first, last).ok()??
    };
    Some(BoundaryEnds3d {
        first_d0: curve.local_d0(first, s1, f1).ok()?,
        first_d1: curve.local_d1(first, s1, f1).ok()?,
        first_d2: curve.local_d2(first, s1, f1).ok()?,
        last_d0: curve.local_d0(last, s2, f2).ok()?,
        last_d1: curve.local_d1(last, s2, f2).ok()?,
        last_d2: curve.local_d2(last, s2, f2).ok()?,
    })
}

#[inline]
fn select_span(spans: &[SpanPoly3d], u: f64) -> &SpanPoly3d {
    let idx = spans
        .partition_point(|s| s.params.span_start + s.params.span_length <= u)
        .min(spans.len() - 1);
    if spans[idx].params.is_cache_valid(u) {
        return &spans[idx];
    }
    if idx + 1 < spans.len() && spans[idx + 1].params.is_cache_valid(u) {
        return &spans[idx + 1];
    }
    if idx > 0 && spans[idx - 1].params.is_cache_valid(u) {
        return &spans[idx - 1];
    }
    &spans[idx]
}

#[cfg(test)]
mod tests {
    use super::{DirectCurveEval3d, GeomTransformedCurveSource};

    fn assert_send_sync<T: ?Sized + Send + Sync>() {}

    #[test]
    fn direct_curve_eval_and_transformed_source_are_send_and_sync() {
        assert_send_sync::<DirectCurveEval3d>();
        assert_send_sync::<dyn GeomTransformedCurveSource>();
    }
}
