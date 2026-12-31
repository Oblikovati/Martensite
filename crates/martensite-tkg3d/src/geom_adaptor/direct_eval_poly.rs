//! Lock-free cached polynomial span for 3D Bezier and B-spline direct evaluation.
use martensite_tkernel::ncollection::{Array1, Array2};
use martensite_tkernel::standard::Failure;
use martensite_tkmath::bsplclib::{CacheParams, build_cache_matrix, flat_bezier_knots, max_degree};
use martensite_tkmath::gp::{Point3, Vector3};
use martensite_tkmath::plib::{
    eval_polynomial, no_derivative_eval_polynomial, rational_derivative,
};

/// Unshared Taylor coefficients of one non-periodic 3D polynomial or rational span.
#[derive(Clone)]
pub(super) struct SpanPoly3d {
    pub(super) is_rational: bool,
    pub(super) params: CacheParams,
    row_length: usize,
    poles_weights: [f64; 128],
}

pub(super) type FlatInputs<'a> = (
    &'a Array1<'a, f64>,
    &'a Array1<'a, Point3>,
    Option<&'a Array1<'a, f64>>,
);

impl SpanPoly3d {
    pub(super) fn from_bezier(
        degree: i32,
        poles: &Array1<'_, Point3>,
        weights: Option<&Array1<'_, f64>>,
        parameter: f64,
    ) -> Option<Self> {
        if !(0..=max_degree()).contains(&degree) {
            return None;
        }
        let knots = flat_bezier_knots(degree).ok()?;
        let flat = Array1::from_shared(&knots[..2 * (degree as usize + 1)], 1);
        Self::from_flat_knots((degree, parameter), (&flat, poles, weights))
    }

    pub(super) fn from_flat_knots(
        (degree, parameter): (i32, f64),
        inputs: FlatInputs<'_>,
    ) -> Option<Self> {
        if !(0..=max_degree()).contains(&degree) {
            return None;
        }
        let (is_rational, mut located) = (inputs.2.is_some(), parameter);
        let row_length = 3 + usize::from(is_rational);
        let mut params = CacheParams::new(degree, false, inputs.0).ok()?;
        params.locate_parameter(&mut located, inputs.0).ok()?;
        let mut poles_weights = [0.0; 128];
        fill_matrix(&params, row_length, inputs, &mut poles_weights)?;
        Some(Self {
            is_rational,
            params,
            row_length,
            poles_weights,
        })
    }

    #[inline]
    fn local_parameter(&self, u: f64) -> f64 {
        let start = self.params.span_start;
        (u - start) / self.params.span_length
    }

    #[inline]
    pub(super) fn d0(&self, u: f64) -> Result<Point3, Failure> {
        let mut point = [0.0; 4];
        let degree = self.params.degree;
        let width = self.row_length as i32;
        no_derivative_eval_polynomial(
            self.local_parameter(u),
            degree,
            width,
            degree * width,
            &self.poles_weights,
            &mut point,
        )?;
        Ok(point_from_row(&point, self.is_rational))
    }

    #[inline]
    pub(super) fn d1_with_d0(&self, u: f64) -> Result<(Point3, Point3, Vector3), Failure> {
        let local = self.local_parameter(u);
        let degree = self.params.degree;
        if !self.is_rational && degree >= 1 {
            let mut out = [0.0; 6];
            eval_polynomial(local, 1, degree, 3, &self.poles_weights, &mut out)?;
            let inv = 1.0 / self.params.span_length;
            let p = Point3::new(out[0], out[1], out[2]);
            let v1 = Vector3::new(out[3] * inv, out[4] * inv, out[5] * inv);
            return Ok((p, p, v1));
        }
        let (d0_exact, rows) = self.derivatives_local(local, 1)?;
        let p = Point3::new(rows[0], rows[1], rows[2]);
        let v1 = Vector3::new(rows[3], rows[4], rows[5]);
        Ok((d0_exact, p, v1))
    }

    #[inline]
    pub(super) fn d2_with_d0(&self, u: f64) -> Result<(Point3, Point3, Vector3, Vector3), Failure> {
        let (d0_exact, rows) = self.derivatives_local(self.local_parameter(u), 2)?;
        let p = Point3::new(rows[0], rows[1], rows[2]);
        let v1 = Vector3::new(rows[3], rows[4], rows[5]);
        let v2 = Vector3::new(rows[6], rows[7], rows[8]);
        Ok((d0_exact, p, v1, v2))
    }

    fn derivatives_local(
        &self,
        local: f64,
        derivative: i32,
    ) -> Result<(Point3, [f64; 16]), Failure> {
        let degree = self.params.degree;
        let order = if !self.is_rational && degree < derivative {
            degree
        } else {
            derivative
        };
        let mut poly = [0.0; 16];
        let dim = self.row_length as i32;
        eval_polynomial(local, order, degree, dim, &self.poles_weights, &mut poly)?;
        self.finish_local_rows(poly, order)
    }

    fn finish_local_rows(
        &self,
        mut polynomial: [f64; 16],
        order: i32,
    ) -> Result<(Point3, [f64; 16]), Failure> {
        let d0_exact = point_from_row(&polynomial, self.is_rational);
        scale_rows(
            &mut polynomial,
            order.max(0),
            self.row_length,
            self.params.span_length,
        );
        if !self.is_rational {
            return Ok((d0_exact, polynomial));
        }
        let mut result = [0.0; 16];
        rational_derivative(order, order, 3, &polynomial, &mut result, true)?;
        Ok((d0_exact, result))
    }
}

fn fill_matrix<'a>(
    p: &CacheParams,
    row_length: usize,
    (flat, poles, weights): (
        &Array1<'a, f64>,
        &Array1<'a, Point3>,
        Option<&Array1<'a, f64>>,
    ),
    poles_weights: &mut [f64; 128],
) -> Option<()> {
    let rows = (p.degree + 1).max(0) as usize;
    let used = rows.checked_mul(row_length)?;
    let slice = poles_weights.get_mut(..used)?;
    let mut array = Array2::from_buffer(slice, rows, row_length).ok()?;
    array.update_lower_row(1);
    array.update_lower_col(1);
    let (start, len, deg, idx) = (p.span_start, p.span_length, p.degree, p.span_index);
    build_cache_matrix(
        start, len, false, deg, idx, flat, poles, weights, &mut array,
    )
    .ok()
}

#[inline]
fn point_from_row(row: &[f64], is_rational: bool) -> Point3 {
    if is_rational {
        let w = row[3];
        return Point3::new(row[0] / w, row[1] / w, row[2] / w);
    }
    Point3::new(row[0], row[1], row[2])
}

fn scale_rows(values: &mut [f64; 16], order: i32, dim: usize, span_length: f64) {
    let mut factor = 1.0;
    for row in 1..=order as usize {
        factor /= span_length;
        for value in &mut values[dim * row..dim * (row + 1)] {
            *value *= factor;
        }
    }
}
