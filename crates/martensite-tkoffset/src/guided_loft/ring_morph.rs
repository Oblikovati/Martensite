// SPDX-License-Identifier: GPL-2.0-only
//! The in-plane similarity and normal lift that move a blended ring onto the rails.
//!
//! Each rail `k` fixes a complex ratio `a_k = (R_k - C) / (B_k - C)` in the ring plane
//! (scale and turn about the ring centre `C`) and a lift `h_k` along the ring normal,
//! where `B_k` is the blended ring point of the rail and `R_k` the rail point. Between
//! rails the ratio and lift vary linearly in the common parameter, so the morphed ring
//! passes through every rail point exactly: one rail scales and turns the whole ring, two
//! or more rails stretch it piecewise (#697). This plays the part of the guide law of
//! OCCT `GeomFill_LocationGuide`, generalised to any number of guides.
use super::loft_vector::{difference, shifted};
use martensite_tkmath::gp::{Point3, Vector3};

/// An orthonormal frame of a ring: centre, in-plane axes `u`, `v` and normal.
#[derive(Clone, Copy, Debug)]
pub(super) struct RingFrame {
    centre: Point3,
    u: Vector3,
    v: Vector3,
    normal: Vector3,
}

impl RingFrame {
    /// The frame at `centre` about the unit `normal`; `u` follows the global axis
    /// least aligned with the normal, so the frame is a total function of its input.
    pub(super) fn new(centre: Point3, normal: Vector3) -> Self {
        let axes = [
            Vector3::new(1.0, 0.0, 0.0),
            Vector3::new(0.0, 1.0, 0.0),
            Vector3::new(0.0, 0.0, 1.0),
        ];
        let mut seed = axes[0];
        for axis in axes {
            if axis.dot(normal).abs() < seed.dot(normal).abs() {
                seed = axis;
            }
        }
        let along = seed.dot(normal);
        let raw = Vector3::new(
            seed.x() - along * normal.x(),
            seed.y() - along * normal.y(),
            seed.z() - along * normal.z(),
        );
        let u = raw.normalized().unwrap_or(seed);
        Self {
            centre,
            u,
            v: normal.crossed(u),
            normal,
        }
    }

    /// The in-plane complex coordinate and the lift of `point`.
    fn split(&self, point: Point3) -> ((f64, f64), f64) {
        let offset = difference(point, self.centre);
        (
            (offset.dot(self.u), offset.dot(self.v)),
            offset.dot(self.normal),
        )
    }

    /// The point with in-plane coordinate `z` and lift `h`.
    fn join(&self, (re, im): (f64, f64), lift: f64) -> Point3 {
        let in_plane = shifted(shifted(self.centre, self.u, re), self.v, im);
        shifted(in_plane, self.normal, lift)
    }
}

/// The per-rail ratios and lifts of one ring, rail `k` at common parameter `k`.
#[derive(Clone, Debug)]
pub(super) struct RingMorph {
    frame: RingFrame,
    ratios: Vec<(f64, f64)>,
    lifts: Vec<f64>,
}

impl RingMorph {
    /// The morph that takes each blended rail point `anchors[k]` to `targets[k]`;
    /// `Err(k)` when anchor `k` lies within `min_radius` of the ring centre, where no
    /// in-plane ratio exists.
    pub(super) fn fit(
        frame: RingFrame,
        anchors: &[Point3],
        targets: &[Point3],
        min_radius: f64,
    ) -> Result<Self, usize> {
        let mut ratios = Vec::with_capacity(anchors.len());
        let mut lifts = Vec::with_capacity(anchors.len());
        for (k, (anchor, target)) in anchors.iter().zip(targets).enumerate() {
            let (za, ha) = frame.split(*anchor);
            let (zt, ht) = frame.split(*target);
            let radius_sq = za.0 * za.0 + za.1 * za.1;
            if radius_sq.sqrt() <= min_radius {
                return Err(k);
            }
            ratios.push((
                (zt.0 * za.0 + zt.1 * za.1) / radius_sq,
                (zt.1 * za.0 - zt.0 * za.1) / radius_sq,
            ));
            lifts.push(ht - ha);
        }
        Ok(Self {
            frame,
            ratios,
            lifts,
        })
    }

    /// The morphed image of the blended ring point `point` at common parameter `s`.
    pub(super) fn apply(&self, s: f64, point: Point3) -> Point3 {
        let ((re, im), lift) = self.frame.split(point);
        let (a_re, a_im) = (
            periodic_lerp(&self.ratios, s, |r| r.0),
            periodic_lerp(&self.ratios, s, |r| r.1),
        );
        let extra = periodic_lerp(&self.lifts, s, |h| *h);
        self.frame
            .join((a_re * re - a_im * im, a_re * im + a_im * re), lift + extra)
    }
}

/// The value at `s` of the periodic piecewise-linear function through `values[k]` at
/// `k`, with period `values.len()`.
fn periodic_lerp<T>(values: &[T], s: f64, pick: impl Fn(&T) -> f64) -> f64 {
    let count = values.len();
    if count == 0 {
        return 0.0;
    }
    let wrapped = s.rem_euclid(count as f64);
    let index = (wrapped.floor() as usize).min(count - 1);
    let weight = wrapped - index as f64;
    (1.0 - weight) * pick(&values[index]) + weight * pick(&values[(index + 1) % count])
}

#[cfg(test)]
mod ring_morph_tests {
    use super::*;

    fn up_frame() -> RingFrame {
        RingFrame::new(Point3::new(0.0, 0.0, 2.0), Vector3::new(0.0, 0.0, 1.0))
    }

    #[test]
    fn one_rail_scales_the_whole_ring_about_its_centre() {
        let anchor = Point3::new(1.0, 1.0, 2.0);
        let morph =
            RingMorph::fit(up_frame(), &[anchor], &[Point3::new(3.0, 3.0, 2.0)], 1e-9).unwrap();
        let moved = morph.apply(0.6, Point3::new(-1.0, 1.0, 2.0));
        assert!(moved.distance(&Point3::new(-3.0, 3.0, 2.0)) < 1e-12);
    }

    #[test]
    fn two_rails_are_met_exactly_and_lift_along_the_normal() {
        let anchors = [Point3::new(1.0, 0.0, 2.0), Point3::new(-1.0, 0.0, 2.0)];
        let targets = [Point3::new(2.0, 0.0, 2.5), Point3::new(0.0, -1.0, 2.0)];
        let morph = RingMorph::fit(up_frame(), &anchors, &targets, 1e-9).unwrap();
        assert!(morph.apply(0.0, anchors[0]).distance(&targets[0]) < 1e-12);
        assert!(morph.apply(1.0, anchors[1]).distance(&targets[1]) < 1e-12);
        assert!(morph.apply(2.0, anchors[0]).distance(&targets[0]) < 1e-12);
    }

    #[test]
    fn an_anchor_at_the_centre_has_no_ratio() {
        let centre = Point3::new(0.0, 0.0, 2.0);
        assert_eq!(
            RingMorph::fit(up_frame(), &[centre], &[centre], 1e-9).unwrap_err(),
            0
        );
    }

    #[test]
    fn periodic_lerp_wraps_to_the_first_value() {
        assert_eq!(periodic_lerp(&[0.0, 4.0], 1.5, |v| *v), 2.0);
        assert_eq!(periodic_lerp(&[0.0, 4.0], 2.0, |v| *v), 0.0);
    }
}
