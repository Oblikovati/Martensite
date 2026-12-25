// SPDX-License-Identifier: GPL-2.0-only
//! The sampling of the common parameter shared by every ring (#697).
//!
//! Every ring is cut at the same breakpoints (the section vertices and the rails), and
//! each piece has the same number of samples at the same parameters. The skin
//! interpolates each piece over all rings, so neighbouring pieces share their boundary
//! data exactly.
use martensite_tkmath::gp::Point3;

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
        for (start, end) in split_pieces(breakpoints, period) {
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

    /// The ring `points` sampled at `s_values` split into pieces, each closed by the
    /// first point of the next piece (the first point of the ring for the last piece).
    pub(super) fn pieces(&self, points: &[Point3]) -> Vec<Vec<Point3>> {
        let mut pieces = Vec::with_capacity(self.piece_starts.len());
        for (index, start) in self.piece_starts.iter().enumerate() {
            let end = self
                .piece_starts
                .get(index + 1)
                .copied()
                .unwrap_or(points.len());
            let mut piece: Vec<Point3> = points[*start..end].to_vec();
            piece.push(points[end % points.len()]);
            pieces.push(piece);
        }
        pieces
    }
}

/// The pieces between consecutive `breakpoints`, the last one closing the period;
/// a piece wider than half the period is cut into equal parts, so that no face of the
/// skin closes on itself (a single-edge circle section has one breakpoint only).
fn split_pieces(breakpoints: &[f64], period: f64) -> Vec<(f64, f64)> {
    let mut pieces = Vec::new();
    for (index, start) in breakpoints.iter().enumerate() {
        let end = breakpoints
            .get(index + 1)
            .copied()
            .unwrap_or(period + breakpoints[0]);
        let parts = (2.0 * (end - start) / period).ceil().max(1.0) as usize;
        let width = (end - start) / parts as f64;
        pieces
            .extend((0..parts).map(|k| (start + width * k as f64, start + width * (k + 1) as f64)));
    }
    pieces
}

/// The samples of a piece that spans `width` of a ring of `period`, both ends included.
fn piece_sample_count(width: f64, period: f64) -> usize {
    MIN_PIECE_SAMPLES + (SAMPLES_PER_RING * width / period).ceil() as usize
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
    fn a_whole_ring_piece_is_cut_in_two() {
        assert_eq!(split_pieces(&[0.0], 1.0), vec![(0.0, 0.5), (0.5, 1.0)]);
        assert_eq!(split_pieces(&[0.0, 0.5], 1.0), vec![(0.0, 0.5), (0.5, 1.0)]);
    }

    #[test]
    fn pieces_close_on_the_next_piece_and_the_ring_start() {
        let sampling = RingSampling::new(&[0.0, 0.5], 1.0);
        let points: Vec<Point3> = sampling
            .s_values
            .iter()
            .map(|s| Point3::new(*s, 0.0, 0.0))
            .collect();
        let pieces = sampling.pieces(&points);
        assert_eq!(pieces.len(), 2);
        assert_eq!(pieces[0].last().unwrap().x(), pieces[1][0].x());
        assert_eq!(pieces[1].last().unwrap().x(), 0.0);
    }
}
