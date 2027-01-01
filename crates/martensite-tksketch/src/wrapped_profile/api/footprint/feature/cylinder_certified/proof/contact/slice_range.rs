// SPDX-License-Identifier: GPL-2.0-only
//! Outward-rounded binary64 Bernstein pre-filters for fixed-radius slice and prefix bounds.
#[path = "slice_range_poly.rs"]
mod poly;

use super::interval::{Range, positive};
use super::{
    CertifiedCylindricalStorage, CertifiedCylindricalTrim, CylindricalContactPrefixQuery,
    CylindricalRadialSense, MetricBezier,
};
use poly::{
    Poly1d, bernstein_product, derivative_1d, diff_1d, dot_1d, elevate_1d, linear_pair,
    ratio_lower, scale_1d, sum_1d, tangent_numerator,
};

pub(in super::super) struct SliceCoverInput<'a> {
    pub(in super::super) rails: [MetricBezier<'a, 3>; 2],
    pub(in super::super) sense: CylindricalRadialSense,
    pub(in super::super) chart_radius: f64,
    pub(in super::super) directions: [[f64; 2]; 3],
    pub(in super::super) depth: [f64; 2],
    pub(in super::super) storage: &'a CertifiedCylindricalStorage,
    pub(in super::super) allowance: [f64; 2],
}

pub(in super::super) fn certify_span_sweeps(input: SliceCoverInput<'_>) -> Option<f64> {
    admit_slice_input(&input)?;
    let slice = RangeSlice::capture(input.rails, input.sense)?;
    let endpoints = [slice.at(input.depth[0])?, slice.at(input.depth[1])?];
    for direction in input.directions {
        project_positive(input.chart_radius, direction, &endpoints)?;
    }
    let rate_lower = endpoints[0]
        .squared_radius_lower
        .min(endpoints[1].squared_radius_lower);
    if !positive(rate_lower) {
        return None;
    }
    verify_radial_cover(&input, rate_lower)?;
    Some(rate_lower)
}

pub(super) fn certify_contact_prefix(
    query: CylindricalContactPrefixQuery<'_>,
    trim: &CertifiedCylindricalTrim,
    rate_lower: f64,
) -> Option<f64> {
    admit_prefix_query(query, trim, rate_lower)?;
    let seam_error = trim.xy_residual_bound();
    if !seam_error.is_finite() || seam_error < 0. {
        return None;
    }
    let upper = prefix_upper_bound(
        query.sense,
        (query.seam.radius, seam_error, query.contact_allowance),
        rate_lower,
    )?;
    (upper < query.max_normalized_depth).then_some(upper)
}

fn prefix_upper_bound(
    sense: CylindricalRadialSense,
    (radius_val, seam_error, allowance): (f64, f64, f64),
    rate_lower: f64,
) -> Option<f64> {
    let (radius, error, contact) = (
        Range::point(radius_val),
        Range::point(seam_error),
        Range::point(allowance),
    );
    if radius.difference(error).0[0] <= 0. || radius.difference(contact).0[0] <= 0. {
        return None;
    }
    let delta = match sense {
        CylindricalRadialSense::Outward => contact.difference(error),
        CylindricalRadialSense::Inward => error.difference(contact),
    };
    let numerator = error.sum(contact).product(radius.sum(radius).sum(delta));
    let quotient = numerator.divide(Range::point(rate_lower));
    quotient.finite().then(|| quotient.0[1].max(0.))
}

fn admit_prefix_query(
    query: CylindricalContactPrefixQuery<'_>,
    trim: &CertifiedCylindricalTrim,
    rate_lower: f64,
) -> Option<()> {
    let valid_scalars = positive(query.seam.radius)
        && query.contact_allowance.is_finite()
        && query.contact_allowance >= 0.
        && query.max_normalized_depth > 0.
        && query.max_normalized_depth <= 1.
        && positive(rate_lower);
    let valid_trim = trim.matches_source(query.seam)
        && trim.requested_spatial_limit().to_bits() == query.seam.spatial_limit.to_bits()
        && trim.requested_options() == query.seam.options;
    if !valid_scalars || !valid_trim {
        return None;
    }
    admit_curve_range(query.seam.curve, 17)?;
    admit_curve_range(query.far_rail, 17)
}

fn admit_slice_input(input: &SliceCoverInput<'_>) -> Option<()> {
    admit_rails(input.rails)?;
    admit_chart(input.chart_radius, &input.directions, input.depth)?;
    admit_storage_cover(input)
}

fn admit_rails(rails: [MetricBezier<'_, 3>; 2]) -> Option<()> {
    admit_curve_range(rails[0], 13)?;
    admit_curve_range(rails[1], 13)?;
    if rails[0].poles.len() != rails[1].poles.len() {
        return None;
    }
    (0..rails[0].poles.len())
        .all(|index| matching_rail_control(rails, index))
        .then_some(())
}

fn matching_rail_control(rails: [MetricBezier<'_, 3>; 2], index: usize) -> bool {
    let z0 = rails[0].poles[index][2].to_bits();
    let z1 = rails[1].poles[index][2].to_bits();
    let w0 = rails[0].weights.map_or(1., |w| w[index]);
    let w1 = rails[1].weights.map_or(1., |w| w[index]);
    z0 == z1 && w0 == w1
}

fn admit_curve_range(rail: MetricBezier<'_, 3>, max_poles: usize) -> Option<()> {
    let valid_poles = (2..=max_poles).contains(&rail.poles.len())
        && rail.poles.iter().flatten().all(|v| v.is_finite());
    let valid_weights = rail.weights.is_none_or(|weights| {
        weights.len() == rail.poles.len() && weights.iter().all(|w| positive(*w))
    });
    (valid_poles && valid_weights).then_some(())
}

fn admit_chart(radius: f64, directions: &[[f64; 2]; 3], depth: [f64; 2]) -> Option<()> {
    let valid_dirs = directions
        .iter()
        .all(|dir| dir.iter().all(|v| v.is_finite()) && *dir != [0.; 2]);
    let valid_depth = depth.iter().all(|v| v.is_finite()) && depth[0] < 0. && depth[1] > 1.;
    (positive(radius) && valid_dirs && valid_depth).then_some(())
}

fn admit_storage_cover(input: &SliceCoverInput<'_>) -> Option<()> {
    let radii = input.storage.stored_radii();
    let ordered = depth_order(input.rails, input.sense);
    let valid_allowance = input
        .storage
        .radial_distance_bounds()
        .into_iter()
        .zip(radii)
        .zip(input.allowance)
        .all(|((bound, r), a)| a.is_finite() && bound <= a && a < r);
    (valid_allowance && radii[0] < radii[1] && input.storage.matches_source(ordered, radii))
        .then_some(())
}

fn verify_radial_cover(input: &SliceCoverInput<'_>, rate_lower: f64) -> Option<()> {
    let radii = input.storage.stored_radii();
    let first = Range::point(-input.depth[0]);
    let last = Range::point(input.depth[1]).difference(Range::point(1.));
    let extensions = depth_order([first, last], input.sense);
    let slope = Range::point(rate_lower);
    for index in 0..2 {
        check_extension(
            radii[index],
            input.allowance[index],
            extensions[index],
            slope,
        )?;
    }
    Some(())
}

fn check_extension(radius: f64, allowance: f64, extension: Range, slope: Range) -> Option<()> {
    let required = Range::point(radius)
        .product(Range::point(allowance))
        .scale(4.);
    let achieved = extension.product(slope);
    (required.finite() && achieved.finite() && achieved.0[0] > required.0[1]).then_some(())
}

fn depth_order<T>(values: [T; 2], sense: CylindricalRadialSense) -> [T; 2] {
    match sense {
        CylindricalRadialSense::Outward => values,
        CylindricalRadialSense::Inward => {
            let [first, last] = values;
            [last, first]
        }
    }
}

struct RangeSlice {
    first: [Poly1d; 2],
    offset: [Poly1d; 2],
    tangents: SliceTangents,
    weights: Poly1d,
    is_unit_weights: bool,
    sign: Range,
}

impl RangeSlice {
    fn capture(rails: [MetricBezier<'_, 3>; 2], sense: CylindricalRadialSense) -> Option<Self> {
        let is_unit_weights = rails[0].weights.is_none() && rails[1].weights.is_none();
        let ([x, y, height, weights], [x_far, y_far, _, _]) =
            (capture_rail(rails[0]), capture_rail(rails[1]));
        let first = [x, y];
        let offset = pair_diff(&[x_far, y_far], &first)?;
        let tangents = capture_tangents(&first, &offset, &height, &weights, is_unit_weights)?;
        let sign = Range::point(sense_value(sense));
        Some(Self {
            first,
            offset,
            tangents,
            weights,
            is_unit_weights,
            sign,
        })
    }

    fn at(&self, depth: f64) -> Option<RangeEndpoint> {
        let depth = Range::point(depth);
        let xy = linear_pair(&self.first, &self.offset, depth)?;
        let radial = dot_1d(&xy, &self.offset)?;
        let sign_line = [self.sign, self.sign];
        let angular = bernstein_product(self.angular_term(depth)?.as_slice(), &sign_line)?;
        let height = self.height_term(radial.as_slice(), &sign_line)?;
        let signed_radial = scale_1d(radial.as_slice(), self.sign);
        let squared_radius_lower = self.squared_radius_lower(signed_radial.as_slice())?;
        let denominator = self.endpoint_denominator(signed_radial.as_slice())?;
        Some(RangeEndpoint {
            angular,
            height,
            denominator,
            squared_radius_lower,
        })
    }

    fn squared_radius_lower(&self, signed_radial: &[Range]) -> Option<f64> {
        let twice = sum_1d(signed_radial, signed_radial)?;
        ratio_lower(twice.as_slice(), self.tangents.weight_square.as_slice())
    }

    fn height_term(&self, radial: &[Range], sign_line: &[Range; 2]) -> Option<Poly1d> {
        let raw = bernstein_product(self.tangents.height.as_slice(), radial)?;
        bernstein_product(raw.as_slice(), sign_line)
    }

    fn endpoint_denominator(&self, signed_radial: &[Range]) -> Option<Poly1d> {
        if self.is_unit_weights {
            return elevate_1d(signed_radial, self.tangents.weight_square.len() - 1);
        }
        bernstein_product(signed_radial, self.tangents.weight_square.as_slice())
    }

    fn angular_term(&self, depth: Range) -> Option<Poly1d> {
        let tangent = linear_pair(&self.tangents.first, &self.tangents.offset, depth)?;
        let y = bernstein_product(self.offset[0].as_slice(), tangent[1].as_slice())?;
        let x = bernstein_product(self.offset[1].as_slice(), tangent[0].as_slice())?;
        let determinant = diff_1d(y.as_slice(), x.as_slice())?;
        if self.is_unit_weights {
            return elevate_1d(determinant.as_slice(), self.weights.len() - 1);
        }
        bernstein_product(determinant.as_slice(), self.weights.as_slice())
    }
}

struct SliceTangents {
    first: [Poly1d; 2],
    offset: [Poly1d; 2],
    height: Poly1d,
    weight_square: Poly1d,
}

fn capture_tangents(
    first: &[Poly1d; 2],
    offset: &[Poly1d; 2],
    height: &Poly1d,
    weights: &Poly1d,
    is_unit_weights: bool,
) -> Option<SliceTangents> {
    if is_unit_weights {
        return capture_unit_tangents(first, offset, height, weights.len() - 1);
    }
    let wp = derivative_1d(weights.as_slice());
    let (w, w_prime) = (weights.as_slice(), wp.as_slice());
    Some(SliceTangents {
        first: pair_tangents(first, w, w_prime)?,
        offset: pair_tangents(offset, w, w_prime)?,
        height: tangent_numerator(height.as_slice(), w, w_prime)?,
        weight_square: bernstein_product(w, w)?,
    })
}

fn capture_unit_tangents(
    first: &[Poly1d; 2],
    offset: &[Poly1d; 2],
    height: &Poly1d,
    degree: usize,
) -> Option<SliceTangents> {
    Some(SliceTangents {
        first: pair_unit_tangents(first, degree)?,
        offset: pair_unit_tangents(offset, degree)?,
        height: unit_tangent(height.as_slice(), degree)?,
        weight_square: Poly1d::constant(2 * degree + 1, Range::point(1.)),
    })
}

struct RangeEndpoint {
    angular: Poly1d,
    height: Poly1d,
    denominator: Poly1d,
    squared_radius_lower: f64,
}

fn project_positive(
    chart_radius: f64,
    direction: [f64; 2],
    endpoints: &[RangeEndpoint; 2],
) -> Option<()> {
    let theta = Range::point(chart_radius).product(Range::point(direction[0]));
    let height = Range::point(direction[1]);
    let low_a = project_endpoint(&endpoints[0], theta, height)?;
    let low_b = project_endpoint(&endpoints[1], theta, height)?;
    positive(low_a.min(low_b)).then_some(())
}

fn project_endpoint(endpoint: &RangeEndpoint, theta: Range, z: Range) -> Option<f64> {
    let angular = scale_1d(endpoint.angular.as_slice(), theta);
    let height = scale_1d(endpoint.height.as_slice(), z);
    let numerator = sum_1d(angular.as_slice(), height.as_slice())?;
    ratio_lower(numerator.as_slice(), endpoint.denominator.as_slice())
}

fn capture_rail(rail: MetricBezier<'_, 3>) -> [Poly1d; 4] {
    let mut result = [Poly1d::empty(); 4];
    for (index, pole) in rail.poles.iter().enumerate() {
        let [px, py, pz, w] = weighted_pole(pole, rail.weights.map(|ws| ws[index]));
        result[0].push(px);
        result[1].push(py);
        result[2].push(pz);
        result[3].push(w);
    }
    result
}

#[inline]
fn weighted_pole(pole: &[f64; 3], weight: Option<f64>) -> [Range; 4] {
    let Some(w_val) = weight else {
        return [
            Range::point(pole[0]),
            Range::point(pole[1]),
            Range::point(pole[2]),
            Range::point(1.),
        ];
    };
    [
        Range::point(pole[0]).scale_nonneg(w_val),
        Range::point(pole[1]).scale_nonneg(w_val),
        Range::point(pole[2]).scale_nonneg(w_val),
        Range::point(w_val),
    ]
}

fn sense_value(sense: CylindricalRadialSense) -> f64 {
    match sense {
        CylindricalRadialSense::Outward => 1.,
        CylindricalRadialSense::Inward => -1.,
    }
}

fn pair_diff(a: &[Poly1d; 2], b: &[Poly1d; 2]) -> Option<[Poly1d; 2]> {
    Some([
        diff_1d(a[0].as_slice(), b[0].as_slice())?,
        diff_1d(a[1].as_slice(), b[1].as_slice())?,
    ])
}

fn unit_tangent(position: &[Range], degree: usize) -> Option<Poly1d> {
    let prime = derivative_1d(position);
    elevate_1d(prime.as_slice(), degree)
}

fn pair_unit_tangents(pair: &[Poly1d; 2], degree: usize) -> Option<[Poly1d; 2]> {
    Some([
        unit_tangent(pair[0].as_slice(), degree)?,
        unit_tangent(pair[1].as_slice(), degree)?,
    ])
}

fn pair_tangents(
    pair: &[Poly1d; 2],
    weights: &[Range],
    weight_prime: &[Range],
) -> Option<[Poly1d; 2]> {
    Some([
        tangent_numerator(pair[0].as_slice(), weights, weight_prime)?,
        tangent_numerator(pair[1].as_slice(), weights, weight_prime)?,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use martensite_tkmath::predicates::roots::metric_bounds::{
        CertifiedCylindricalSlice, CylindricalSliceQuery, CylindricalStorageLimits,
        CylindricalStorageQuery, CylindricalTrimQuery, certify_cylindrical_contact_prefix,
        certify_cylindrical_slice_with_joins, certify_cylindrical_storage,
        certify_cylindrical_trim,
    };

    const INNER: [[f64; 3]; 2] = [[2., 0., 0.], [2., 0., 3.]];
    const OUTER: [[f64; 3]; 2] = [[4., 0., 0.], [4., 0., 3.]];
    const DIRS: [[f64; 2]; 3] = [[0., 1.], [0.1, 1.], [-0.1, 1.]];
    const DEPTH: [f64; 2] = [-1e-5, 1. + 1e-5];

    #[test]
    fn fast_range_slice_and_prefix_are_strictly_conservative_against_dyadic() {
        let rails = [&INNER[..], &OUTER[..]].map(|poles| MetricBezier {
            poles,
            weights: None,
        });
        let storage_q = CylindricalStorageQuery {
            curves: rails,
            radii: [2., 4.],
            limits: CylindricalStorageLimits::uniform(1e-9),
            options: Default::default(),
        };
        let storage = certify_cylindrical_storage(storage_q, || false).unwrap();
        let (slice_q, dyadic, fast_rate) = verify_slice_conservatism(rails, &storage);
        verify_prefix_conservatism(rails, slice_q, &dyadic, fast_rate);
    }

    fn verify_slice_conservatism<'a>(
        rails: [MetricBezier<'a, 3>; 2],
        storage: &CertifiedCylindricalStorage,
    ) -> (CylindricalSliceQuery<'a>, CertifiedCylindricalSlice, f64) {
        let sense = CylindricalRadialSense::Outward;
        let input = SliceCoverInput {
            rails,
            sense,
            chart_radius: 2.,
            directions: DIRS,
            depth: DEPTH,
            storage,
            allowance: [1e-6; 2],
        };
        let fast_rate = certify_span_sweeps(input).unwrap();
        let slice_q = CylindricalSliceQuery {
            rails,
            sense,
            chart_radius: 2.,
            direction: DIRS[0],
            depth: DEPTH,
            options: Default::default(),
        };
        let [dyadic, _, _] =
            certify_cylindrical_slice_with_joins(slice_q, [DIRS[1], DIRS[2]], || false).unwrap();
        assert!(fast_rate > 0. && fast_rate <= dyadic.signed_squared_radius_derivative_lower());
        (slice_q, dyadic, fast_rate)
    }

    fn verify_prefix_conservatism(
        rails: [MetricBezier<'_, 3>; 2],
        slice_q: CylindricalSliceQuery<'_>,
        dyadic: &CertifiedCylindricalSlice,
        fast_rate: f64,
    ) {
        let pcurve = [[0., 0.], [0., 3.]];
        let seam = CylindricalTrimQuery {
            curve: rails[0],
            pcurve: &pcurve,
            radius: 2.,
            spatial_limit: 1e-6,
            options: Default::default(),
        };
        let trim = certify_cylindrical_trim(seam, || false).unwrap();
        let sense = CylindricalRadialSense::Outward;
        let prefix_q = CylindricalContactPrefixQuery {
            seam,
            far_rail: rails[1],
            sense,
            contact_allowance: 1e-4,
            max_normalized_depth: 1.,
            options: Default::default(),
        };
        let fast_upper = certify_contact_prefix(prefix_q, &trim, fast_rate).unwrap();
        let [sweep, _] = dyadic.unit_radial_sweeps(slice_q).unwrap();
        let dyadic_prefix =
            certify_cylindrical_contact_prefix(prefix_q, &sweep, &trim, || false).unwrap();
        assert!(fast_upper >= dyadic_prefix.normalized_depth_upper() && fast_upper < 1.);
    }
}
