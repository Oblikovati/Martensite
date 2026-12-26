// SPDX-License-Identifier: GPL-2.0-only
//! The checked, consistently oriented sections of a guided loft (#697).
use super::loft_inputs::LoftSectionStation;
use super::loft_outcome::{GuidedLoftDecline, ProfileDefect};
use super::loft_vector::difference;
use super::section_path::SectionPath;
use super::section_plane::SectionPlane;
use martensite_tkbrep::topods::Wire;
use martensite_tkernel::standard::Failure;

/// The smallest |cosine| between a section normal and the loft direction that still
/// orients the section walk; below it the section is edge-on to the loft.
const EDGE_ON_COSINE: f64 = 1e-6; // tol:angular

/// One section with its walk and plane, walked counter-clockwise about the loft direction.
pub(super) struct StationGeometry {
    pub(super) name: String,
    pub(super) wire: Wire,
    pub(super) path: SectionPath,
    pub(super) plane: SectionPlane,
}

/// The stations of `sections`, each checked closed, planar within `tolerance` and
/// with area, then walked in one direction about the loft.
pub(super) fn prepare_stations(
    sections: &[LoftSectionStation],
    tolerance: f64,
) -> Result<Result<Vec<StationGeometry>, GuidedLoftDecline>, Failure> {
    let mut stations = Vec::with_capacity(sections.len());
    for section in sections {
        match station_geometry(section, tolerance)? {
            Ok(station) => stations.push(station),
            Err(defect) => return Ok(Err(profile_decline(section.name(), defect))),
        }
    }
    Ok(orient_stations(stations))
}

/// The decline of station `name` for `defect`.
fn profile_decline(name: &str, defect: ProfileDefect) -> GuidedLoftDecline {
    GuidedLoftDecline::IncompatibleProfile {
        station: name.to_owned(),
        defect,
    }
}

/// The walk and plane of one section, or its defect.
fn station_geometry(
    section: &LoftSectionStation,
    tolerance: f64,
) -> Result<Result<StationGeometry, ProfileDefect>, Failure> {
    let path = SectionPath::from_wire(section.wire())?;
    let gap = path.closure_gap()?;
    if gap > tolerance {
        return Ok(Err(ProfileDefect::Open { gap }));
    }
    let Some(plane) =
        SectionPlane::from_polygon(&path.polygon()?).filter(|p| p.area > tolerance * tolerance)
    else {
        return Ok(Err(ProfileDefect::Degenerate));
    };
    if plane.flatness > tolerance {
        return Ok(Err(ProfileDefect::NonPlanar {
            deviation: plane.flatness,
        }));
    }
    let station = StationGeometry {
        name: section.name().to_owned(),
        wire: section.wire().clone(),
        path,
        plane,
    };
    Ok(Ok(station))
}

/// Reverses the walk of every station whose normal points against the loft direction:
/// from the first to the last centroid, or the first normal when they coincide.
fn orient_stations(
    mut stations: Vec<StationGeometry>,
) -> Result<Vec<StationGeometry>, GuidedLoftDecline> {
    let (first, last) = (stations[0].plane, stations[stations.len() - 1].plane);
    let direction = difference(last.centroid, first.centroid)
        .normalized()
        .unwrap_or(first.normal);
    for station in &mut stations {
        let cosine = station.plane.normal.dot(direction);
        if cosine.abs() <= EDGE_ON_COSINE {
            return Err(profile_decline(
                &station.name,
                ProfileDefect::EdgeOnToLoft { cosine },
            ));
        }
        if cosine < 0.0 {
            station.path.reverse();
            station.plane = station.plane.reversed();
        }
    }
    Ok(stations)
}
