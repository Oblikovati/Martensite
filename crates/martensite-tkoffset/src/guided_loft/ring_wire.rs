// SPDX-License-Identifier: GPL-2.0-only
//! The sampling of the common parameter and the ring wires built from it (#697).
//!
//! Every ring is cut at the same breakpoints (the section vertices and the rails), and
//! each piece is a cubic B-spline through the same number of samples at the same
//! uniform parameters. All rings thus share one knot vector per piece, which keeps the
//! skinning compatible, and a piece that is straight on every section stays straight.
use super::loft_inputs::{owned_points, owned_values};
use martensite_tkbrep::topods::Wire;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg3d::geom::GeomCurve;
use martensite_tkgeomalgo::geom_api::Interpolate;
use martensite_tkmath::gp::Point3;
use martensite_tktopalgo::brep_builder_api::{BRepBuilderAPIMakeEdge, BRepBuilderAPIMakeWire};

/// The fewest samples of a piece; a cubic needs four, one more keeps a margin.
const MIN_PIECE_SAMPLES: usize = 5;
/// Extra samples of a piece per whole ring it covers.
const SAMPLES_PER_RING: f64 = 96.0;

/// The ring samples in `[0, M)` and the index where each piece starts.
pub(super) struct RingSampling {
    pub(super) s_values: Vec<f64>,
    piece_starts: Vec<usize>,
}

impl RingSampling {
    /// The samples of the pieces between consecutive `breakpoints` of `[0, period)`.
    pub(super) fn new(breakpoints: &[f64], period: f64) -> Self {
        let mut s_values = Vec::new();
        let mut piece_starts = Vec::with_capacity(breakpoints.len());
        for (index, start) in breakpoints.iter().enumerate() {
            let end = breakpoints
                .get(index + 1)
                .copied()
                .unwrap_or(period + breakpoints[0]);
            let count = piece_sample_count(end - start, period);
            piece_starts.push(s_values.len());
            s_values.extend(
                (0..count - 1).map(|q| start + (end - start) * q as f64 / (count - 1) as f64),
            );
        }
        Self {
            s_values,
            piece_starts,
        }
    }

    /// The closed wire through the ring `points` sampled at `s_values`, one edge per piece.
    pub(super) fn wire(&self, points: &[Point3]) -> Result<Wire, Failure> {
        let mut maker = BRepBuilderAPIMakeWire::new();
        for (index, start) in self.piece_starts.iter().enumerate() {
            let end = self
                .piece_starts
                .get(index + 1)
                .copied()
                .unwrap_or(points.len());
            let mut piece: Vec<Point3> = points[*start..end].to_vec();
            piece.push(points[end % points.len()]);
            maker.add_edge(&BRepBuilderAPIMakeEdge::from_curve(&piece_curve(&piece)?)?.edge()?)?;
        }
        maker.wire()
    }
}

/// The samples of a piece that spans `width` of a ring of `period`, both ends included.
fn piece_sample_count(width: f64, period: f64) -> usize {
    MIN_PIECE_SAMPLES + (SAMPLES_PER_RING * width / period).ceil() as usize
}

/// The cubic B-spline through `points` at uniform parameters on `[0, 1]`.
fn piece_curve(points: &[Point3]) -> Result<Handle<dyn GeomCurve>, Failure> {
    let last = (points.len() - 1) as f64;
    let parameters: Vec<f64> = (0..points.len()).map(|q| q as f64 / last).collect();
    let mut interpolate = Interpolate::with_parameters(
        &owned_points(points)?,
        &owned_values(&parameters)?,
        false,
        f64::EPSILON,
    )?;
    interpolate.perform()?;
    Ok(interpolate.curve()?.cast())
}

#[cfg(test)]
mod ring_wire_tests {
    use super::*;

    #[test]
    fn pieces_cover_the_period_without_repeating_a_sample() {
        let sampling = RingSampling::new(&[0.0, 0.5], 1.0);
        assert_eq!(sampling.piece_starts, vec![0, 52]);
        assert_eq!(sampling.s_values.len(), 104);
        assert!(sampling.s_values.windows(2).all(|pair| pair[1] > pair[0]));
        assert!(*sampling.s_values.last().unwrap() < 1.0);
    }

    #[test]
    fn a_square_ring_becomes_four_straight_edges() {
        let sampling = RingSampling::new(&[0.0, 1.0, 2.0, 3.0], 4.0);
        let corners = [
            (1.0, 1.0),
            (-1.0, 1.0),
            (-1.0, -1.0),
            (1.0, -1.0),
            (1.0, 1.0),
        ];
        let points: Vec<Point3> = sampling
            .s_values
            .iter()
            .map(|s| {
                let (k, w) = (s.floor() as usize, s - s.floor());
                let (a, b) = (corners[k], corners[k + 1]);
                Point3::new(a.0 + w * (b.0 - a.0), a.1 + w * (b.1 - a.1), 0.0)
            })
            .collect();
        let wire = sampling.wire(&points).unwrap();
        assert!(wire.closed().unwrap());
    }
}
