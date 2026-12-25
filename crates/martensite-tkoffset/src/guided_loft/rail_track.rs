// SPDX-License-Identifier: GPL-2.0-only
//! Where each guide rail meets each section: rail parameter and section fraction (#697).
use super::loft_inputs::LoftGuideRail;
use super::loft_outcome::GuidedLoftDecline;
use super::nearest_parameter::nearest_parameter;
use super::station_layout::StationGeometry;
use martensite_tkbrep::brep_adaptor::BRepAdaptorCurve;
use martensite_tkernel::standard::Failure;
use martensite_tkg3d::adaptor3d::Adaptor3dCurve;
use martensite_tkmath::gp::Point3;
use martensite_tktopalgo::brep_extrema::BRepExtremaDistShapeShape;

/// Coarse samples of the rail nearest-point scan before the golden refinement.
const RAIL_SCAN_SAMPLES: usize = 512;

/// The curve of a rail edge on its parameter range.
pub(super) struct RailCurve {
    curve: BRepAdaptorCurve,
    first: f64,
    last: f64,
}

impl RailCurve {
    /// The curve of `rail`; Standard_NullObject for an edge without a curve.
    fn new(rail: &LoftGuideRail) -> Result<Self, Failure> {
        let curve = BRepAdaptorCurve::with_edge(rail.edge())?;
        let (first, last) = (curve.first_parameter()?, curve.last_parameter()?);
        Ok(Self { curve, first, last })
    }

    /// The rail point at parameter `t`.
    pub(super) fn value(&self, t: f64) -> Result<Point3, Failure> {
        self.curve.value(t)
    }

    /// The parameter of the rail point nearest `target`.
    fn nearest(&self, target: Point3) -> Result<f64, Failure> {
        let walk = |t: f64| self.curve.value(t);
        nearest_parameter(&walk, (self.first, self.last), RAIL_SCAN_SAMPLES, target)
    }
}

/// One rail with its contact on every station.
pub(super) struct RailTrack {
    pub(super) name: String,
    pub(super) curve: RailCurve,
    /// Rail parameter of the contact on each station.
    pub(super) params: Vec<f64>,
    /// Section fraction of the contact on each station.
    pub(super) fractions: Vec<f64>,
}

impl RailTrack {
    /// The rail point of span `span` at `tau`: the rail parameter varies linearly
    /// between the contacts of the span.
    pub(super) fn point(&self, span: usize, tau: f64) -> Result<Point3, Failure> {
        let (start, end) = (self.params[span], self.params[span + 1]);
        self.curve.value(start + tau * (end - start))
    }
}

/// The track of `rail` across `stations`; it declines when the rail misses a section,
/// meets one twice, or meets them out of order.
pub(super) fn track_rail(
    rail: &LoftGuideRail,
    stations: &[StationGeometry],
    tolerance: f64,
) -> Result<Result<RailTrack, GuidedLoftDecline>, Failure> {
    let curve = RailCurve::new(rail)?;
    let mut track = RailTrack {
        name: rail.name().to_owned(),
        curve,
        params: Vec::new(),
        fractions: Vec::new(),
    };
    for station in stations {
        match station_contact(rail, &track.curve, station, tolerance)? {
            Ok((param, fraction)) => {
                track.params.push(param);
                track.fractions.push(fraction);
            }
            Err(decline) => return Ok(Err(decline)),
        }
    }
    Ok(direction_decline(&track, stations).map_or(Ok(track), Err))
}

/// The contact of `rail` with `station`: the closest pair of points between the rail
/// edge and the section wire, which must be unique and within `tolerance`.
fn station_contact(
    rail: &LoftGuideRail,
    curve: &RailCurve,
    station: &StationGeometry,
    tolerance: f64,
) -> Result<Result<(f64, f64), GuidedLoftDecline>, Failure> {
    let extrema =
        BRepExtremaDistShapeShape::with_shapes(rail.edge(), &station.wire, Default::default())?;
    if !extrema.is_done() || extrema.nb_solution() < 1 {
        let gap = f64::INFINITY;
        return Ok(Err(mismatch(rail, station, gap)));
    }
    let gap = extrema.value()?;
    if gap > tolerance {
        return Ok(Err(mismatch(rail, station, gap)));
    }
    let on_section = extrema.point_on_shape2(1)?;
    let spread = contact_spread(&extrema, on_section)?;
    if spread > tolerance {
        let decline = GuidedLoftDecline::AmbiguousRailContact {
            rail: rail.name().to_owned(),
            station: station.name.clone(),
            spread,
        };
        return Ok(Err(decline));
    }
    let param = curve.nearest(extrema.point_on_shape1(1)?)?;
    Ok(Ok((param, station.path.nearest_fraction(on_section)?)))
}

/// The largest distance from `first` to any other closest point on the section.
fn contact_spread(extrema: &BRepExtremaDistShapeShape, first: Point3) -> Result<f64, Failure> {
    let mut spread: f64 = 0.0;
    for index in 2..=extrema.nb_solution() {
        spread = spread.max(first.distance(&extrema.point_on_shape2(index)?));
    }
    Ok(spread)
}

/// The decline of a rail that misses a station by `gap`.
fn mismatch(rail: &LoftGuideRail, station: &StationGeometry, gap: f64) -> GuidedLoftDecline {
    GuidedLoftDecline::RailStationMismatch {
        rail: rail.name().to_owned(),
        station: station.name.clone(),
        gap,
    }
}

/// The decline of a rail whose contact parameters are not strictly monotone.
fn direction_decline(track: &RailTrack, stations: &[StationGeometry]) -> Option<GuidedLoftDecline> {
    let rising = track.params[1] > track.params[0];
    for (index, pair) in track.params.windows(2).enumerate() {
        let in_order = if rising {
            pair[1] > pair[0]
        } else {
            pair[1] < pair[0]
        };
        if !in_order {
            let station = stations[index + 1].name.clone();
            return Some(GuidedLoftDecline::RailDirectionMismatch {
                rail: track.name.clone(),
                station,
            });
        }
    }
    None
}
