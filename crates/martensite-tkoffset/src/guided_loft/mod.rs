// SPDX-License-Identifier: GPL-2.0-only
//! Checked solid loft through N ordered planar sections whose surface passes through M
//! guide rail curves (#616, #697).
//!
//! The pipeline: check and orient the sections, find where each rail meets each section,
//! order the rails around the sections, then build rings between the sections. Each ring
//! is a blend of the sections at a common parameter, morphed so that it passes through the
//! rail points (see `ring_morph`). The rings are skinned into a solid, and the distance
//! between each rail and the surface is measured. When it exceeds the rail tolerance the
//! ring density doubles, up to a limit; this refines one algorithm, it is not a fallback.
mod loft_inputs;
mod loft_layout;
mod loft_outcome;
mod loft_skin;
mod loft_vector;
mod nearest_parameter;
mod rail_deviation;
mod rail_order;
mod rail_track;
mod ring_morph;
mod ring_wire;
mod section_path;
mod section_plane;
mod span_blend;
mod station_layout;

pub use loft_inputs::{GuidedLoftOptions, LoftGuideRail, LoftSectionStation};
pub use loft_outcome::{GuidedLoftDecline, GuidedLoftResult, ProfileDefect, RailDistance};

use loft_layout::LoftLayout;
use loft_skin::{CheckedSolid, skin_rings};
use martensite_tkernel::standard::Failure;
use rail_deviation::rail_distances;

/// The ring densities per span tried in order until every rail is within tolerance.
/// The skin approximation (`GeomFill_AppSurf` behind ThruSections) does not converge
/// monotonically at low densities (a single high-degree span through 9 rings
/// oscillates), so the measured distance, not the density, decides acceptance.
const RINGS_PER_SPAN: [usize; 4] = [4, 8, 16, 32];

/// The value of an `Ok(Ok(value))`, or returns the `Ok(Err(decline))` from the caller.
macro_rules! accept {
    ($attempt:expr) => {
        match $attempt? {
            Ok(value) => value,
            Err(decline) => return Ok(Err(decline)),
        }
    };
}

/// Builds a checked solid loft through `sections` whose surface passes through every
/// curve of `rails`, and reports the measured rail-to-surface distance.
///
/// One rail scales and turns each section about its centroid path; two or more rails
/// stretch it between them. Sections are closed planar wires of any lines and curves.
///
/// ```
/// use martensite_tkmath::gp::Point3;
/// use martensite_tkoffset::guided_loft::{build_guided_loft, GuidedLoftOptions, LoftGuideRail, LoftSectionStation};
/// let square = |z: f64| [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, y)| Point3::new(x, y, z));
/// let sections = [LoftSectionStation::polygon("bottom", &square(0.0))?, LoftSectionStation::polygon("top", &square(4.0))?];
/// let rail = LoftGuideRail::through_points("bulge", &[Point3::new(1.0, 1.0, 0.0), Point3::new(3.0, 3.0, 2.0), Point3::new(1.0, 1.0, 4.0)])?;
/// let loft = build_guided_loft(&sections, &[rail], &GuidedLoftOptions::new(1e-6, 1e-2))?.expect("guided loft");
/// assert!(loft.volume() > 16.0 && loft.rail_distances()[0].distance <= 1e-2);
/// # Ok::<(), martensite_tkernel::standard::Failure>(())
/// ```
pub fn build_guided_loft(
    sections: &[LoftSectionStation],
    rails: &[LoftGuideRail],
    options: &GuidedLoftOptions,
) -> Result<Result<GuidedLoftResult, GuidedLoftDecline>, Failure> {
    if let Some(decline) = screen_inputs(sections, rails, options) {
        return Ok(Err(decline));
    }
    let layout = accept!(LoftLayout::prepare(sections, rails, options.tolerance()));
    let mut decline = GuidedLoftDecline::InvalidSolid;
    for rings_per_span in RINGS_PER_SPAN {
        let checked = accept!(skin_rings(&layout, rings_per_span, options.tolerance()));
        let distances = rail_distances(&checked.shape, &layout, rings_per_span)?;
        match farthest_rail(&distances, options.rail_tolerance()) {
            Some(exceeded) => decline = exceeded,
            None => {
                return Ok(Ok(loft_result(
                    checked,
                    sections,
                    distances,
                    rings_per_span,
                )));
            }
        }
    }
    Ok(Err(decline))
}

/// The decline for the count and tolerance preconditions, checked before any geometry.
fn screen_inputs(
    sections: &[LoftSectionStation],
    rails: &[LoftGuideRail],
    options: &GuidedLoftOptions,
) -> Option<GuidedLoftDecline> {
    if sections.len() < 2 {
        return Some(GuidedLoftDecline::TooFewProfiles {
            count: sections.len(),
        });
    }
    if rails.is_empty() {
        return Some(GuidedLoftDecline::MissingGuideRails);
    }
    [options.tolerance(), options.rail_tolerance()]
        .into_iter()
        .find(|value| !(value.is_finite() && *value > 0.0))
        .map(|value| GuidedLoftDecline::InvalidTolerance { value })
}

/// The decline of the rail farthest from the surface, when one exceeds `tolerance`.
fn farthest_rail(distances: &[RailDistance], tolerance: f64) -> Option<GuidedLoftDecline> {
    let farthest = distances
        .iter()
        .max_by(|a, b| a.distance.total_cmp(&b.distance))?;
    (farthest.distance > tolerance).then(|| GuidedLoftDecline::RailDeviationExceeded {
        rail: farthest.rail.clone(),
        distance: farthest.distance,
        tolerance,
    })
}

/// The published result of an accepted loft.
fn loft_result(
    checked: CheckedSolid,
    sections: &[LoftSectionStation],
    rail_distances: Vec<RailDistance>,
    rings_per_span: usize,
) -> GuidedLoftResult {
    GuidedLoftResult {
        solid: checked.solid,
        station_names: sections.iter().map(|s| s.name().to_owned()).collect(),
        rail_names: rail_distances.iter().map(|d| d.rail.clone()).collect(),
        volume: checked.volume,
        is_valid: true,
        rail_distances,
        rings_per_span,
    }
}
