//! `GlobOptFuncCCC0`, `CCC1` and `CCC2`: the distance `|C2(v) - C1(u)|` and
//! the gradient and Hessian of its square, for GlobOptMin. The retained classes
//! hold either two 3D or two 2D adaptors (`myType`); here they are generic over the
//! [`ExtremaCurveTool`] of the pair. Outside the curve ranges they return false.
use crate::extrema::curve_tool::{ExtremaCurveTool, ToolD1, ToolD2};
use crate::extrema::gp_space::{GpPoint, GpVector};
use crate::failure_capture::FailureCapture;
use martensite_tkernel::standard::Failure;
use martensite_tkmath::geom_abs::CurveType;
use martensite_tkmath::math::{
    Matrix, MultipleVarFunction, MultipleVarFunctionWithGradient, MultipleVarFunctionWithHessian,
    Vector,
};

#[derive(Clone, Copy)]
enum ShareD0 {
    Always,
    Interior(f64, f64),
    SplitD1InD2,
    Never,
}

impl ShareD0 {
    fn of<T: ExtremaCurveTool>(curve: &T::Curve, range: Option<(f64, f64)>) -> Self {
        match T::get_type(curve) {
            Ok(CurveType::Line) => Self::Always,
            Ok(CurveType::Parabola | CurveType::OtherCurve) if T::Point::DIMENSION == 2 => {
                Self::SplitD1InD2
            }
            Ok(CurveType::BezierCurve) if T::is_rational(curve) == Ok(false) => Self::Always,
            Ok(CurveType::BSplineCurve) if T::is_rational(curve) == Ok(false) => {
                range.map_or(Self::Never, |(a, b)| Self::Interior(a, b))
            }
            _ => Self::Never,
        }
    }

    #[inline]
    fn shares(self, u: f64) -> bool {
        match self {
            Self::Always => true,
            Self::Interior(first, last) => u != first && u != last,
            Self::SplitD1InD2 | Self::Never => false,
        }
    }
}

/// The two curves of a function, with cached bounds, direct evaluators, and failure state.
struct CurvePair<'a, T: ExtremaCurveTool> {
    c1: &'a T::Curve,
    c2: &'a T::Curve,
    bounds: Option<[f64; 4]>,
    direct1: Option<T::DirectEval>,
    direct2: Option<T::DirectEval>,
    share1: ShareD0,
    share2: ShareD0,
    failure: FailureCapture,
}

impl<'a, T: ExtremaCurveTool> CurvePair<'a, T> {
    fn new(c1: &'a T::Curve, c2: &'a T::Curve) -> Self {
        let bounds = read_pair_bounds::<T>(c1, c2);
        let r1 = bounds.map(|b| (b[0], b[1]));
        let r2 = bounds.map(|b| (b[2], b[3]));
        Self {
            c1,
            c2,
            bounds,
            direct1: T::direct_eval(c1),
            direct2: T::direct_eval(c2),
            share1: ShareD0::of::<T>(c1, r1),
            share2: ShareD0::of::<T>(c2, r2),
            failure: FailureCapture::default(),
        }
    }

    #[inline]
    fn contains(&self, u: f64, v: f64) -> Result<bool, Failure> {
        if let Some([u1, u2, v1, v2]) = self.bounds {
            return Ok(!(u < u1 || u > u2 || v < v1 || v > v2));
        }
        let outside = u < T::first_parameter(self.c1)?
            || u > T::last_parameter(self.c1)?
            || v < T::first_parameter(self.c2)?
            || v > T::last_parameter(self.c2)?;
        Ok(!outside)
    }

    #[inline]
    fn d0_first(&self, u: f64) -> Result<T::Point, Failure> {
        match &self.direct1 {
            Some(direct) => T::direct_d0(direct, self.c1, u),
            None => T::value(self.c1, u),
        }
    }

    #[inline]
    fn d0_second(&self, v: f64) -> Result<T::Point, Failure> {
        match &self.direct2 {
            Some(direct) => T::direct_d0(direct, self.c2, v),
            None => T::value(self.c2, v),
        }
    }

    fn d1_with_d0_first(&self, u: f64) -> Result<(T::Point, ToolD1<T>), Failure> {
        if let Some(direct) = &self.direct1 {
            return T::direct_d1_with_d0(direct, self.c1, u);
        }
        let d1 = T::d1(self.c1, u)?;
        let p0 = if self.share1.shares(u) {
            d1.0
        } else {
            T::value(self.c1, u)?
        };
        Ok((p0, d1))
    }

    fn d1_with_d0_second(&self, v: f64) -> Result<(T::Point, ToolD1<T>), Failure> {
        if let Some(direct) = &self.direct2 {
            return T::direct_d1_with_d0(direct, self.c2, v);
        }
        let d1 = T::d1(self.c2, v)?;
        let p0 = if self.share2.shares(v) {
            d1.0
        } else {
            T::value(self.c2, v)?
        };
        Ok((p0, d1))
    }

    fn d2_all_first(&self, u: f64) -> Result<EvalD2All<T>, Failure> {
        if let Some(direct) = &self.direct1 {
            let (p0, d2) = T::direct_d2_with_d0(direct, self.c1, u)?;
            return Ok((p0, (d2.0, d2.1), d2));
        }
        eval_d2_fallback::<T>(self.c1, self.share1, u)
    }

    fn d2_all_second(&self, v: f64) -> Result<EvalD2All<T>, Failure> {
        if let Some(direct) = &self.direct2 {
            let (p0, d2) = T::direct_d2_with_d0(direct, self.c2, v)?;
            return Ok((p0, (d2.0, d2.1), d2));
        }
        eval_d2_fallback::<T>(self.c2, self.share2, v)
    }

    #[inline]
    fn value(&self, x: &Vector<'_>, f: &mut f64) -> Result<bool, Failure> {
        let (u, v) = (x[1], x[2]);
        if !self.contains(u, v)? {
            return Ok(false);
        }
        *f = self.d0_second(v)?.distance_to(&self.d0_first(u)?);
        Ok(true)
    }

    fn gradient(&self, x: &Vector<'_>, g: &mut Vector<'_>) -> Result<bool, Failure> {
        if !self.contains(x[1], x[2])? {
            return Ok(false);
        }
        let (_, c1) = self.d1_with_d0_first(x[1])?;
        let (_, c2) = self.d1_with_d0_second(x[2])?;
        write_gradient::<T>(c1, c2, g);
        Ok(true)
    }

    fn values(&self, x: &Vector<'_>, f: &mut f64, g: &mut Vector<'_>) -> Result<bool, Failure> {
        if !self.contains(x[1], x[2])? {
            return Ok(false);
        }
        let (p1, c1) = self.d1_with_d0_first(x[1])?;
        let (p2, c2) = self.d1_with_d0_second(x[2])?;
        *f = p2.distance_to(&p1);
        write_gradient::<T>(c1, c2, g);
        Ok(true)
    }

    fn values_hessian(
        &self,
        x: &Vector<'_>,
        f: &mut f64,
        g: &mut Vector<'_>,
        h: &mut Matrix<'_>,
    ) -> Result<bool, Failure> {
        if !self.contains(x[1], x[2])? {
            return Ok(false);
        }
        let (p1, g1, c1) = self.d2_all_first(x[1])?;
        let (p2, g2, c2) = self.d2_all_second(x[2])?;
        *f = p2.distance_to(&p1);
        write_gradient::<T>(g1, g2, g);
        write_hessian::<T>(c1, c2, h);
        Ok(true)
    }

    fn keep(&mut self, result: Result<bool, Failure>) -> bool {
        self.failure.keep(result).unwrap_or(false)
    }
}

type EvalD2All<T> = (<T as ExtremaCurveTool>::Point, ToolD1<T>, ToolD2<T>);

fn eval_d2_fallback<T: ExtremaCurveTool>(
    curve: &T::Curve,
    share: ShareD0,
    u: f64,
) -> Result<EvalD2All<T>, Failure> {
    let d2 = T::d2(curve, u)?;
    let p0 = if share.shares(u) {
        d2.0
    } else {
        T::value(curve, u)?
    };
    let d1 = if matches!(share, ShareD0::SplitD1InD2) {
        T::d1(curve, u)?
    } else {
        (d2.0, d2.1)
    };
    Ok((p0, d1, d2))
}

fn read_pair_bounds<T: ExtremaCurveTool>(c1: &T::Curve, c2: &T::Curve) -> Option<[f64; 4]> {
    Some([
        T::first_parameter(c1).ok()?,
        T::last_parameter(c1).ok()?,
        T::first_parameter(c2).ok()?,
        T::last_parameter(c2).ok()?,
    ])
}

fn write_gradient<T: ExtremaCurveTool>(
    (c1d0, c1d1): ToolD1<T>,
    (c2d0, c2d1): ToolD1<T>,
    g: &mut Vector<'_>,
) {
    let d = |i: usize| c2d0.coordinate(i) - c1d0.coordinate(i);
    let mut g1: f64 = -d(0) * c1d1.coordinate(0);
    let mut g2: f64 = d(0) * c2d1.coordinate(0);
    for i in 1..T::Point::DIMENSION {
        g1 -= d(i) * c1d1.coordinate(i);
        g2 += d(i) * c2d1.coordinate(i);
    }
    g[1] = g1 * 2.;
    g[2] = g2 * 2.;
}

fn write_hessian<T: ExtremaCurveTool>(
    (c1d0, c1d1, c1d2): ToolD2<T>,
    (c2d0, c2d1, c2d2): ToolD2<T>,
    h: &mut Matrix<'_>,
) {
    let n: usize = T::Point::DIMENSION;
    let d = |i: usize| c2d0.coordinate(i) - c1d0.coordinate(i);
    let sq = |w: &T::Vector| {
        let x0 = w.coordinate(0);
        (1..n).fold(x0 * x0, |s, i| s + w.coordinate(i) * w.coordinate(i))
    };
    let h11 = (0..n).fold(sq(&c1d1), |s, i| s - d(i) * c1d2.coordinate(i));
    let h12 = (1..n).fold(-c2d1.coordinate(0) * c1d1.coordinate(0), |s, i| {
        s - c2d1.coordinate(i) * c1d1.coordinate(i)
    });
    let h22 = (0..n).fold(sq(&c2d1), |s, i| s + d(i) * c2d2.coordinate(i));
    (h[(1, 1)], h[(1, 2)], h[(2, 1)], h[(2, 2)]) = (h11 * 2., h12 * 2., h12 * 2., h22 * 2.);
}

macro_rules! glob_opt_func_cc {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        pub struct $name<'a, T: ExtremaCurveTool> {
            pair: CurvePair<'a, T>,
        }
        impl<'a, T: ExtremaCurveTool> $name<'a, T> {
            /// The constructor of the retained 3D and 2D overloads; `Function::<CurveTool>::new(&c1, &c2)`.
            pub fn new(c1: &'a T::Curve, c2: &'a T::Curve) -> Self {
                Self { pair: CurvePair::new(c1, c2) }
            }
            /// `NbVariables()`: 2; `function.nb_variables()`.
            pub fn nb_variables(&self) -> i32 {
                2
            }
            /// `Value(X, F)`: `|C2(v) - C1(u)|`, false outside the ranges;
            /// `function.value(&x, &mut f)?`.
            pub fn value(&self, x: &Vector<'_>, f: &mut f64) -> Result<bool, Failure> {
                self.pair.value(x, f)
            }
            /// The first failure a math callback kept since the last call;
            /// `function.take_failure()?`.
            pub fn take_failure(&mut self) -> Result<(), Failure> {
                self.pair.failure.take()
            }
        }
        impl<T: ExtremaCurveTool> MultipleVarFunction for $name<'_, T> {
            fn variables(&self) -> i32 {
                2
            }
            fn value(&mut self, point: &Vector<'_>, value: &mut f64) -> bool {
                let result = self.pair.value(point, value);
                self.pair.keep(result)
            }
        }
    };
}

// The gradient members of CCC1 and CCC2.
macro_rules! glob_opt_gradient {
    ($name:ident) => {
        impl<T: ExtremaCurveTool> $name<'_, T> {
            /// `Gradient(X, G)`: the gradient of the square distance;
            /// `function.gradient(&x, &mut g)?`.
            pub fn gradient(&self, x: &Vector<'_>, g: &mut Vector<'_>) -> Result<bool, Failure> {
                self.pair.gradient(x, g)
            }
            /// `Values(X, F, G)`: `Value && Gradient`; `function.values(&x, &mut f, &mut g)?`.
            pub fn values(
                &self,
                x: &Vector<'_>,
                f: &mut f64,
                g: &mut Vector<'_>,
            ) -> Result<bool, Failure> {
                self.pair.values(x, f, g)
            }
        }
        impl<T: ExtremaCurveTool> MultipleVarFunctionWithGradient for $name<'_, T> {
            fn gradient(&mut self, point: &Vector<'_>, gradient: &mut Vector<'_>) -> bool {
                let result = self.pair.gradient(point, gradient);
                self.pair.keep(result)
            }
            fn values(
                &mut self,
                point: &Vector<'_>,
                value: &mut f64,
                gradient: &mut Vector<'_>,
            ) -> bool {
                let result = $name::values(self, point, value, gradient);
                self.pair.keep(result)
            }
        }
    };
}

glob_opt_func_cc!(
    /// `GlobOptFuncCCC0`: the distance of two C0 curves;
    /// `GlobOptFuncCCC0::<CurveTool>::new(&c1, &c2)`.
    GlobOptFuncCCC0
);
glob_opt_func_cc!(
    /// `GlobOptFuncCCC1`: the distance of two C1 curves with its gradient;
    /// `GlobOptFuncCCC1::<CurveTool>::new(&c1, &c2)`.
    GlobOptFuncCCC1
);
glob_opt_gradient!(GlobOptFuncCCC1);
glob_opt_func_cc!(
    /// `GlobOptFuncCCC2`: the distance of two C2 curves with its gradient and
    /// Hessian; `GlobOptFuncCCC2::<CurveTool>::new(&c1, &c2)`.
    GlobOptFuncCCC2
);
glob_opt_gradient!(GlobOptFuncCCC2);

impl<T: ExtremaCurveTool> GlobOptFuncCCC2<'_, T> {
    /// `Values(X, F, G, H)`: computes value, gradient and Hessian in one evaluation pass;
    /// `function.values_hessian(&x, &mut f, &mut g, &mut h)?`.
    pub fn values_hessian(
        &self,
        x: &Vector<'_>,
        f: &mut f64,
        g: &mut Vector<'_>,
        h: &mut Matrix<'_>,
    ) -> Result<bool, Failure> {
        self.pair.values_hessian(x, f, g, h)
    }
}

impl<T: ExtremaCurveTool> MultipleVarFunctionWithHessian for GlobOptFuncCCC2<'_, T> {
    fn values_hessian(
        &mut self,
        point: &Vector<'_>,
        value: &mut f64,
        gradient: &mut Vector<'_>,
        hessian: &mut Matrix<'_>,
    ) -> bool {
        let result = GlobOptFuncCCC2::values_hessian(self, point, value, gradient, hessian);
        self.pair.keep(result)
    }
}
