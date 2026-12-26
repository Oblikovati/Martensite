// SPDX-License-Identifier: GPL-2.0-only
//! The common parameter of the sections and the rings it generates between them.
//!
//! The common parameter `s` runs over `[0, M)` for `M` rails: rail `k` (in cyclic
//! order) meets every section at `s = k`, and between two rails `s` is proportional to
//! the arc length of each section. A ring of span `j` at `tau` is the Catmull-Rom blend
//! of the sections at equal `s`, morphed onto the rail points of `tau` (#697).
use super::loft_inputs::{LoftGuideRail, LoftSectionStation};
use super::loft_outcome::GuidedLoftDecline;
use super::loft_vector::{affine_combination, vector_combination};
use super::rail_order::{RailOrder, order_rails};
use super::rail_track::{RailTrack, track_rail};
use super::ring_morph::{RingFrame, RingMorph};
use super::span_blend::SpanBlend;
use super::station_layout::{StationGeometry, prepare_stations};
use martensite_tkernel::standard::Failure;
use martensite_tkmath::gp::{Point3, Vector3};

/// The checked sections, rail tracks and common parameter of one guided loft.
pub(super) struct LoftLayout {
    pub(super) stations: Vec<StationGeometry>,
    /// The tracks in rail input order.
    pub(super) tracks: Vec<RailTrack>,
    order: RailOrder,
    tolerance: f64,
}

impl LoftLayout {
    /// The layout of `sections` and `rails`, or the decline of the first violation.
    pub(super) fn prepare(
        sections: &[LoftSectionStation],
        rails: &[LoftGuideRail],
        tolerance: f64,
    ) -> Result<Result<Self, GuidedLoftDecline>, Failure> {
        let stations = match prepare_stations(sections, tolerance)? {
            Ok(stations) => stations,
            Err(decline) => return Ok(Err(decline)),
        };
        let mut tracks = Vec::with_capacity(rails.len());
        for rail in rails {
            match track_rail(rail, &stations, tolerance)? {
                Ok(track) => tracks.push(track),
                Err(decline) => return Ok(Err(decline)),
            }
        }
        Ok(
            order_rails(&tracks, &stations, tolerance).map(|order| Self {
                stations,
                tracks,
                order,
                tolerance,
            }),
        )
    }

    /// Number of rails.
    pub(super) fn rail_count(&self) -> usize {
        self.tracks.len()
    }

    /// Number of spans between consecutive stations.
    pub(super) fn span_count(&self) -> usize {
        self.stations.len() - 1
    }

    /// The common parameters of the section vertices and of the rails, sorted, with
    /// those closer than the tolerance (in arc length on every section) merged.
    pub(super) fn breakpoints(&self) -> Vec<f64> {
        let rails = self.rail_count() as f64;
        let mut points: Vec<f64> = (0..self.rail_count()).map(|k| k as f64).collect();
        for (index, station) in self.stations.iter().enumerate() {
            points.extend(
                station
                    .path
                    .vertex_fractions()
                    .iter()
                    .map(|f| self.parameter_of(index, *f)),
            );
        }
        points.sort_by(f64::total_cmp);
        let longest = self
            .stations
            .iter()
            .map(|s| s.path.length())
            .fold(0.0, f64::max);
        let merge = self.tolerance / longest;
        let mut merged: Vec<f64> = Vec::with_capacity(points.len());
        for point in points {
            if merged.last().is_none_or(|last| point - last > merge) && rails - point > merge {
                merged.push(point);
            }
        }
        merged
    }

    /// The ring of span `span` at `tau`, evaluated at the common parameters `s_values`.
    pub(super) fn ring(
        &self,
        span: usize,
        tau: f64,
        s_values: &[f64],
    ) -> Result<Result<Vec<Point3>, GuidedLoftDecline>, Failure> {
        let blend = SpanBlend::new(span, self.stations.len(), tau);
        let morph = match self.ring_morph(&blend, span, tau)? {
            Ok(morph) => morph,
            Err(decline) => return Ok(Err(decline)),
        };
        let mut points = Vec::with_capacity(s_values.len());
        for s in s_values {
            points.push(morph.apply(*s, self.blended_point(&blend, *s)?));
        }
        Ok(Ok(points))
    }

    /// The morph that moves the blended ring onto the rail points of `tau`.
    fn ring_morph(
        &self,
        blend: &SpanBlend,
        span: usize,
        tau: f64,
    ) -> Result<Result<RingMorph, GuidedLoftDecline>, Failure> {
        let frame_parts = self.ring_centre_and_normal(blend);
        let mut anchors = Vec::with_capacity(self.rail_count());
        let mut targets = Vec::with_capacity(self.rail_count());
        for (k, rail) in self.order.cyclic.iter().enumerate() {
            anchors.push(self.blended_point(blend, k as f64)?);
            targets.push(self.tracks[*rail].point(span, tau)?);
        }
        let Some((centre, normal)) = frame_parts else {
            return Ok(Err(self.anchor_decline(0, span, 0.0)));
        };
        let morph = RingMorph::fit(
            RingFrame::new(centre, normal),
            &anchors,
            &targets,
            self.tolerance,
        );
        Ok(morph.map_err(|k| self.anchor_decline(k, span, anchors[k].distance(&centre))))
    }

    /// The blended centroid and unit normal; `None` when the normals cancel.
    fn ring_centre_and_normal(&self, blend: &SpanBlend) -> Option<(Point3, Vector3)> {
        let centres: Vec<(f64, Point3)> = (0..4)
            .map(|k| {
                (
                    blend.weights[k],
                    self.stations[blend.stations[k]].plane.centroid,
                )
            })
            .collect();
        let normals: Vec<(f64, Vector3)> = (0..4)
            .map(|k| {
                (
                    blend.weights[k],
                    self.stations[blend.stations[k]].plane.normal,
                )
            })
            .collect();
        Some((
            affine_combination(&centres),
            vector_combination(&normals).normalized().ok()?,
        ))
    }

    /// The decline of ordered rail `k` whose anchor sits at the ring centre.
    fn anchor_decline(&self, k: usize, span: usize, radius: f64) -> GuidedLoftDecline {
        let rail = self.tracks[self.order.cyclic[k]].name.clone();
        GuidedLoftDecline::DegenerateRailAnchor {
            rail,
            station: self.stations[span].name.clone(),
            radius,
        }
    }

    /// The blend of the four stations of `blend` at common parameter `s`.
    fn blended_point(&self, blend: &SpanBlend, s: f64) -> Result<Point3, Failure> {
        let mut terms = [(0.0, Point3::new(0.0, 0.0, 0.0)); 4];
        for (k, term) in terms.iter_mut().enumerate() {
            let station = blend.stations[k];
            *term = (
                blend.weights[k],
                self.stations[station]
                    .path
                    .point_at(self.fraction_of(station, s))?,
            );
        }
        Ok(affine_combination(&terms))
    }

    /// The walk fraction of station `station` at common parameter `s`.
    fn fraction_of(&self, station: usize, s: f64) -> f64 {
        let keys = &self.order.keys[station];
        let k = (s.floor().max(0.0) as usize).min(self.rail_count() - 1);
        let key = keys[k] + (s - k as f64) * (keys[k + 1] - keys[k]);
        self.tracks[0].fractions[station] + key
    }

    /// The common parameter of walk fraction `fraction` on station `station`.
    fn parameter_of(&self, station: usize, fraction: f64) -> f64 {
        let keys = &self.order.keys[station];
        let key = (fraction - self.tracks[0].fractions[station]).rem_euclid(1.0);
        let k = keys[..self.rail_count()]
            .partition_point(|offset| *offset <= key)
            .saturating_sub(1);
        k as f64 + (key - keys[k]) / (keys[k + 1] - keys[k])
    }
}
