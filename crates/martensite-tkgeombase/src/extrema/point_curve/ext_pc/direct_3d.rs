//! Lock-free 3D execution path for `ExtPC` (`GGExtPC<'_, CurveTool>`) (#741).
use super::GGExtPC;
use super::bspline::KnotSpans;
use super::direct_func_3d::{CachedDirectCurve3d, DirectFuncExtPC3d};
use crate::extrema::PointCurveClassification;
use crate::extrema::curve_tools::CurveTool;
use crate::extrema::failures::null_object;
use crate::extrema::gp_space::{GpPoint, GpVector};
use crate::extrema::pon::POnCurve;
use crate::gcpnts::PoleCurve;
use martensite_tkernel::precision;
use martensite_tkernel::standard::Failure;
use martensite_tkg2d::geom2d::native::std_min;
use martensite_tkg3d::adaptor3d::Adaptor3dCurve;
use martensite_tkg3d::geom_adaptor::DirectCurveEval3d;
use martensite_tkmath::geom_abs::CurveType;
use martensite_tkmath::gp::Point3;
use martensite_tkmath::math::FunctionRoots;

impl GGExtPC<'_, CurveTool> {
    /// Evaluates 3D point-curve extrema using a cached lock-free `DirectCurveEval3d`
    /// and precomputed `search_of_tolerance` bound, refreshing automatically on live
    /// `GeomBSplineCurve` edits; `extrema.perform_3d(point)?;`.
    pub fn perform_3d(&mut self, point: Point3) -> Result<(), Failure> {
        if self.classification_policy == PointCurveClassification::CertifiedSplineV2 {
            return self.perform(point);
        }
        let reference = self
            .curve
            .clone()
            .ok_or_else(|| null_object("Extrema_GGExtPC::Perform()"))?;
        let curve = reference.get();
        let Some(cached) = self.ensure_direct_cache_3d(curve)? else {
            return self.perform(point);
        };
        self.reset_solutions_3d();
        self.end_distances_3d(point, &cached.direct)?;
        self.dispatch_3d(point, curve, &cached)
    }

    fn ensure_direct_cache_3d(
        &mut self,
        curve: &dyn Adaptor3dCurve,
    ) -> Result<Option<CachedDirectCurve3d>, Failure> {
        if let Some(existing) = &self.direct_cache_3d
            && existing.direct.matches_adaptor(curve)
        {
            return Ok(Some(existing.clone()));
        }
        let built = CachedDirectCurve3d::from_curve(curve, self.kind)?;
        self.direct_cache_3d = built.clone();
        Ok(built)
    }

    fn reset_solutions_3d(&mut self) {
        self.done = false;
        self.sq_dist.clear();
        self.points.clear();
        self.root_natures.clear();
        self.sample = 17;
    }

    fn end_distances_3d(
        &mut self,
        point: Point3,
        direct: &DirectCurveEval3d,
    ) -> Result<(), Failure> {
        self.dist1 = f64::MAX;
        if !precision::is_infinite(self.uinf) {
            self.pf = direct.d0(self.uinf)?;
            self.dist1 = point.square_distance_to(&self.pf);
        }
        self.dist2 = f64::MAX;
        if !precision::is_infinite(self.usup) {
            self.pl = direct.d0(self.usup)?;
            self.dist2 = point.square_distance_to(&self.pl);
        }
        Ok(())
    }

    fn dispatch_3d(
        &mut self,
        point: Point3,
        curve: &dyn Adaptor3dCurve,
        cached: &CachedDirectCurve3d,
    ) -> Result<(), Failure> {
        let kind = self.kind;
        match kind {
            CurveType::BezierCurve => return self.perform_bezier_3d(point, curve, cached),
            CurveType::BSplineCurve => self.perform_bspline_3d(point, curve, cached)?,
            other => {
                if !self.perform_elementary_3d(other, point, curve)? {
                    return self.perform(point);
                }
            }
        }
        self.postprocess(point, curve)
    }

    fn perform_elementary_3d(
        &mut self,
        kind: CurveType,
        point: Point3,
        curve: &dyn Adaptor3dCurve,
    ) -> Result<bool, Failure> {
        let (tol, uinf, usup) = (precision::confusion(), self.uinf, self.usup);
        match kind {
            CurveType::Circle => {
                self.ext_p_el_c
                    .perform_circle(point, &curve.circle()?, tol, uinf, usup)?
            }
            CurveType::Ellipse => {
                self.ext_p_el_c
                    .perform_ellipse(point, &curve.ellipse()?, tol, uinf, usup)?
            }
            CurveType::Parabola => {
                self.ext_p_el_c
                    .perform_parabola(point, &curve.parabola()?, tol, uinf, usup)?
            }
            CurveType::Hyperbola => {
                self.ext_p_el_c
                    .perform_hyperbola(point, &curve.hyperbola()?, tol, uinf, usup)?
            }
            CurveType::Line => self
                .ext_p_el_c
                .perform_line(point, &curve.line()?, tol, uinf, usup),
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn perform_bezier_3d(
        &mut self,
        point: Point3,
        curve: &dyn Adaptor3dCurve,
        cached: &CachedDirectCurve3d,
    ) -> Result<(), Failure> {
        let bezier = curve.bezier()?;
        let bezier_ref = bezier
            .get()
            .ok_or_else(|| null_object("Extrema_GGExtPC: Bezier()"))?;
        (self.int_uinf, self.int_usup) = (self.uinf, self.usup);
        self.sample = bezier_ref.pole_count() * 2;
        self.interval_perform_3d(point, curve, cached)
    }

    fn perform_bspline_3d(
        &mut self,
        point: Point3,
        curve: &dyn Adaptor3dCurve,
        cached: &CachedDirectCurve3d,
    ) -> Result<(), Failure> {
        let handle = curve.bspline()?;
        let spline = handle
            .get()
            .ok_or_else(|| null_object("Extrema_GGExtPC: BSpline()"))?;
        let spans = self.knot_spans(spline, curve)?;
        self.sample = spline.pole_degree() + 1;
        if self.sample == 2 {
            self.perform_linear_spans_3d(point, curve, cached, &spans)?;
        } else {
            self.perform_sampled_spans_3d(point, curve, cached, &spans)?;
        }
        self.done = true;
        Ok(())
    }

    fn perform_linear_spans_3d(
        &mut self,
        point: Point3,
        curve: &dyn Adaptor3dCurve,
        cached: &CachedDirectCurve3d,
        spans: &KnotSpans,
    ) -> Result<(), Failure> {
        let mut best = (Point3::default(), 0.0, f64::MAX);
        let mut min2: f64 = 0.0;
        for index in spans.first..spans.last {
            let bounds = spans.span(index, (self.uinf, self.usup), true)?;
            min2 = self.step_linear_span_3d(
                (point, curve, cached),
                (index == spans.first, bounds, min2),
                &mut best,
            )?;
        }
        self.add_nearest_knot(best.2, best.1, best.0);
        Ok(())
    }

    fn step_linear_span_3d(
        &mut self,
        (point, curve, cached): (Point3, &dyn Adaptor3dCurve, &CachedDirectCurve3d),
        (is_first, (f, l), prev_min2): (bool, (f64, f64), f64),
        best: &mut (Point3, f64, f64),
    ) -> Result<f64, Failure> {
        let (p1, p2) = (cached.direct.d0(f)?, cached.direct.d0(l)?);
        let min1 = if is_first {
            point.square_distance_to(&p1)
        } else {
            prev_min2
        };
        if !is_first && best.2 > min1 {
            *best = (p1, f, min1);
        }
        let min2 = point.square_distance_to(&p2);
        if should_search_linear_span(point, (p1, p2), (min1, min2)) {
            (self.int_uinf, self.int_usup) = (f, l);
            self.interval_perform_3d(point, curve, cached)?;
        }
        Ok(min2)
    }

    fn perform_sampled_spans_3d(
        &mut self,
        point: Point3,
        curve: &dyn Adaptor3dCurve,
        cached: &CachedDirectCurve3d,
        spans: &KnotSpans,
    ) -> Result<(), Failure> {
        let (values, params) = self.span_samples_3d(point, &cached.direct, spans)?;
        let sq_conf: f64 = precision::square_confusion();
        for i in 1..values.len() - 1 {
            self.inspect_span_sample_3d(point, curve, cached, (&values, &params, i), sq_conf)?;
        }
        self.check_end_spans_3d(point, curve, cached, &params, sq_conf)
    }

    fn inspect_span_sample_3d(
        &mut self,
        point: Point3,
        curve: &dyn Adaptor3dCurve,
        cached: &CachedDirectCurve3d,
        (values, params, i): (&[f64], &[f64], usize),
        sq_conf: f64,
    ) -> Result<(), Failure> {
        if values[i] <= sq_conf {
            let on_curve = POnCurve::new(params[i], cached.direct.d0(params[i])?);
            self.push_extremum(values[i], true, on_curve);
        }
        let (prev, v, next) = (values[i - 1], values[i], values[i + 1]);
        if (v >= next && v >= prev) || (v <= next && v <= prev) {
            (self.int_uinf, self.int_usup) = (params[i - 1], params[i + 1]);
            self.interval_perform_3d(point, curve, cached)?;
        }
        Ok(())
    }

    fn check_end_spans_3d(
        &mut self,
        point: Point3,
        curve: &dyn Adaptor3dCurve,
        cached: &CachedDirectCurve3d,
        params: &[f64],
        sq_conf: f64,
    ) -> Result<(), Failure> {
        let count = params.len();
        if self.dist1 > sq_conf && !precision::is_positive_infinite(self.dist1) {
            self.end_span_3d(point, curve, cached, (params[0], params[1]), true)?;
        }
        if self.dist2 > sq_conf && !precision::is_positive_infinite(self.dist2) {
            self.end_span_3d(
                point,
                curve,
                cached,
                (params[count - 2], params[count - 1]),
                false,
            )?;
        }
        Ok(())
    }

    fn span_samples_3d(
        &self,
        point: Point3,
        direct: &DirectCurveEval3d,
        spans: &KnotSpans,
    ) -> Result<(Vec<f64>, Vec<f64>), Failure> {
        let cap = ((spans.last - spans.first).max(0) * self.sample + 1) as usize;
        let (mut values, mut params) = (Vec::with_capacity(cap), Vec::with_capacity(cap));
        for index in spans.first..spans.last {
            let (f, l) = spans.span(index, (self.uinf, self.usup), false)?;
            append_span_samples(direct, point, (f, l, self.sample), &mut values, &mut params)?;
        }
        values.push(direct.d0(self.usup)?.square_distance_to(&point));
        params.push(self.usup);
        Ok((values, params))
    }

    fn end_span_3d(
        &mut self,
        point: Point3,
        curve: &dyn Adaptor3dCurve,
        cached: &CachedDirectCurve3d,
        (a, b): (f64, f64),
        first: bool,
    ) -> Result<(), Failure> {
        if should_search_end_span(point, &cached.direct, (a, b), first)? {
            (self.int_uinf, self.int_usup) = (a, b);
            self.interval_perform_3d(point, curve, cached)?;
        }
        Ok(())
    }

    fn interval_perform_3d(
        &mut self,
        point: Point3,
        curve: &dyn Adaptor3dCurve,
        cached: &CachedDirectCurve3d,
    ) -> Result<(), Failure> {
        let range = (self.int_uinf, self.int_usup);
        let mut func = DirectFuncExtPC3d::new(point, curve, cached, range);
        let eps = [self.tol_u, self.tol_f, self.tol_f];
        let roots = FunctionRoots::with_options(&mut func, range.0, range.1, self.sample, eps, 0.0);
        func.failure.take()?;
        self.done = roots.is_done() && !roots.is_all_null()?;
        if self.done {
            self.collect_direct_roots(curve, func)?;
        }
        Ok(())
    }

    fn collect_direct_roots(
        &mut self,
        curve: &dyn Adaptor3dCurve,
        func: DirectFuncExtPC3d<'_>,
    ) -> Result<(), Failure> {
        for ((pc, sq_dist), is_min) in func.points.into_iter().zip(func.sq_dist).zip(func.is_min) {
            let u: f64 = self.periodic_parameter(curve, pc.parameter())?;
            if (u >= self.uinf - self.tol_u) && (u <= self.usup + self.tol_u) {
                self.add_sol(u, *pc.value(), sq_dist, is_min);
            }
        }
        Ok(())
    }
}

fn append_span_samples(
    direct: &DirectCurveEval3d,
    point: Point3,
    (f, l, sample): (f64, f64, i32),
    values: &mut Vec<f64>,
    params: &mut Vec<f64>,
) -> Result<(), Failure> {
    let step: f64 = (l - f) / f64::from(sample);
    for pnt_idx in 0..sample {
        let param: f64 = f + step * f64::from(pnt_idx);
        values.push(direct.d0(param)?.square_distance_to(&point));
        params.push(param);
    }
    Ok(())
}

fn should_search_end_span(
    point: Point3,
    direct: &DirectCurveEval3d,
    (a, b): (f64, f64),
    first: bool,
) -> Result<bool, Failure> {
    let ((p1, v1), (p2, v2)) = (direct.d1(a)?, direct.d1(b)?);
    let (base1, base2) = (point.vector_to(&p1), point.vector_to(&p2));
    let (val1, val2) = (v1.dot_with(&base1), v2.dot_with(&base2));
    if precision::is_infinite(val1) || precision::is_infinite(val2) {
        return Ok(false);
    }
    let end_val = if first { val1 } else { val2 };
    Ok(val1 * val2 <= 0.0
        || base1.dot_with(&base2) <= 0.0
        || 2.0 * end_val.abs() < precision::confusion())
}

fn should_search_linear_span(
    point: Point3,
    (p1, p2): (Point3, Point3),
    (min1, min2): (f64, f64),
) -> bool {
    let (base1, base2, v) = (
        point.vector_to(&p1),
        point.vector_to(&p2),
        p2.vector_to(&p1),
    );
    let (val1, val2) = (v.dot_with(&base1), v.dot_with(&base2));
    if precision::is_infinite(val1) || precision::is_infinite(val2) {
        return false;
    }
    let min_sq_dist: f64 = std_min(min1, min2);
    let min_der: f64 = std_min(val1.abs(), val2.abs());
    let near: bool = min_sq_dist < 100.0 * precision::square_confusion();
    val1 * val2 <= 0.0 || near || 2.0 * min_der < precision::confusion()
}
