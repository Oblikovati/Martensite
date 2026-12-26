// SPDX-License-Identifier: GPL-2.0-only
//! Nearest-point parameter search on a parametric path, shared by the section and rail
//! curves of the guided loft (#697).
use martensite_tkernel::standard::Failure;
use martensite_tkmath::gp::Point3;

/// The golden-section steps after the coarse scan; 80 steps shrink the bracket by
/// 0.618^80 (about 1e-17 of its width), below f64 resolution of the parameter.
const GOLDEN_STEPS: usize = 80;

/// The parameter in `[low, high]` whose point is nearest `target`: a scan of
/// `samples` uniform steps picks the first nearest sample (a total order on ties),
/// and a golden-section search refines it inside the two neighbouring steps.
pub(super) fn nearest_parameter(
    path: &dyn Fn(f64) -> Result<Point3, Failure>,
    (low, high): (f64, f64),
    samples: usize,
    target: Point3,
) -> Result<f64, Failure> {
    let step = (high - low) / samples.max(1) as f64;
    let mut best = (f64::INFINITY, low);
    for index in 0..=samples.max(1) {
        let parameter = low + step * index as f64;
        let distance = path(parameter)?.distance(&target);
        if distance < best.0 {
            best = (distance, parameter);
        }
    }
    let bracket = ((best.1 - step).max(low), (best.1 + step).min(high));
    golden_refine(path, bracket, target)
}

/// Golden-section minimisation of the distance to `target` on a unimodal bracket.
fn golden_refine(
    path: &dyn Fn(f64) -> Result<Point3, Failure>,
    (mut low, mut high): (f64, f64),
    target: Point3,
) -> Result<f64, Failure> {
    let ratio = (5.0_f64.sqrt() - 1.0) / 2.0;
    for _ in 0..GOLDEN_STEPS {
        let left = high - ratio * (high - low);
        let right = low + ratio * (high - low);
        if path(left)?.distance(&target) <= path(right)?.distance(&target) {
            high = right;
        } else {
            low = left;
        }
    }
    Ok(0.5 * (low + high))
}

#[cfg(test)]
mod nearest_parameter_tests {
    use super::*;

    #[test]
    fn finds_the_foot_of_a_point_on_a_parabola() {
        let parabola = |t: f64| Ok(Point3::new(t, t * t, 0.0));
        let t = nearest_parameter(&parabola, (-2.0, 2.0), 16, Point3::new(1.0, 1.0, 0.0)).unwrap();
        assert!((t - 1.0).abs() < 1e-9, "t = {t}");
    }

    #[test]
    fn clamps_to_the_nearest_end() {
        let line = |t: f64| Ok(Point3::new(t, 0.0, 0.0));
        let t = nearest_parameter(&line, (0.0, 1.0), 8, Point3::new(5.0, 1.0, 0.0)).unwrap();
        assert!((t - 1.0).abs() < 1e-9, "t = {t}");
    }
}
