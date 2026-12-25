// SPDX-License-Identifier: GPL-2.0-only
//! Uniform Catmull-Rom blending across the section stations of a guided loft (#697).

/// The four stations and weights that blend span `span` at `tau` in `[0, 1]`; the end
/// stations repeat at the ends of the loft. The weights add up to one, so a blend of
/// points is affine invariant, and `tau = 0` gives the station `span` exactly.
#[derive(Clone, Copy, Debug)]
pub(super) struct SpanBlend {
    pub(super) stations: [usize; 4],
    pub(super) weights: [f64; 4],
}

impl SpanBlend {
    /// The blend of span `span` (stations `span` and `span + 1`) of `station_count`.
    pub(super) fn new(span: usize, station_count: usize, tau: f64) -> Self {
        let last = station_count.saturating_sub(1);
        let stations = [
            span.saturating_sub(1),
            span,
            (span + 1).min(last),
            (span + 2).min(last),
        ];
        let (t2, t3) = (tau * tau, tau * tau * tau);
        let weights = [
            0.5 * (-tau + 2.0 * t2 - t3),
            0.5 * (2.0 - 5.0 * t2 + 3.0 * t3),
            0.5 * (tau + 4.0 * t2 - 3.0 * t3),
            0.5 * (-t2 + t3),
        ];
        Self { stations, weights }
    }
}

#[cfg(test)]
mod span_blend_tests {
    use super::*;

    #[test]
    fn the_weights_partition_unity_and_hit_the_stations() {
        for tau in [0.0, 0.3, 0.5, 1.0] {
            let blend = SpanBlend::new(1, 4, tau);
            assert!((blend.weights.iter().sum::<f64>() - 1.0).abs() < 1e-15);
        }
        let values = [0.0, 10.0, 20.0, 30.0];
        let at = |tau: f64| {
            let blend = SpanBlend::new(1, 4, tau);
            (0..4)
                .map(|k| blend.weights[k] * values[blend.stations[k]])
                .sum::<f64>()
        };
        assert_eq!(at(0.0), 10.0);
        assert_eq!(at(1.0), 20.0);
        assert!((at(0.5) - 15.0).abs() < 1e-12);
    }

    #[test]
    fn the_end_stations_repeat() {
        assert_eq!(SpanBlend::new(0, 2, 0.5).stations, [0, 0, 1, 1]);
    }
}
