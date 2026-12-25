// SPDX-License-Identifier: GPL-2.0-only
//! Measures how far each guide rail stays from the built loft surface (#697).
use super::loft_layout::LoftLayout;
use super::loft_outcome::RailDistance;
use super::loft_skin::ring_stations;
use martensite_tkbrep::topexp::Explorer;
use martensite_tkbrep::topods::Shape;
use martensite_tkernel::standard::Failure;
use martensite_tkg3d::top_abs::ShapeEnum;
use martensite_tktopalgo::brep_builder_api::BRepBuilderAPIMakeVertex;
use martensite_tktopalgo::brep_extrema::BRepExtremaDistShapeShape;

/// Rail samples between two consecutive rings, where the skin is least constrained.
const SAMPLES_BETWEEN_RINGS: usize = 3;

/// The largest sampled distance from each rail (in input order) to the faces of `shape`.
pub(super) fn rail_distances(
    shape: &Shape,
    layout: &LoftLayout,
    rings_per_span: usize,
) -> Result<Vec<RailDistance>, Failure> {
    let shell = first_shell(shape)?;
    let rings = ring_stations(layout.span_count(), rings_per_span);
    let mut distances = Vec::with_capacity(layout.rail_count());
    for track in &layout.tracks {
        let mut worst = RailDistance {
            rail: track.name.clone(),
            distance: 0.0,
            samples: 0,
        };
        for pair in rings.windows(2) {
            for (span, tau) in between_rings(pair[0], pair[1]) {
                let vertex = BRepBuilderAPIMakeVertex::new(track.point(span, tau)?)?.vertex()?;
                let gap =
                    BRepExtremaDistShapeShape::with_shapes(&vertex, &shell, Default::default())?
                        .value()?;
                worst.distance = worst.distance.max(gap);
                worst.samples += 1;
            }
        }
        distances.push(worst);
    }
    Ok(distances)
}

/// The rail samples strictly between ring `(span, tau)` and the next ring.
fn between_rings(from: (usize, f64), to: (usize, f64)) -> Vec<(usize, f64)> {
    let end = if to.0 == from.0 { to.1 } else { 1.0 };
    (1..=SAMPLES_BETWEEN_RINGS)
        .map(|q| {
            (
                from.0,
                from.1 + (end - from.1) * q as f64 / (SAMPLES_BETWEEN_RINGS + 1) as f64,
            )
        })
        .collect()
}

/// The first shell of `shape`: the faces the rails must lie on.
fn first_shell(shape: &Shape) -> Result<Shape, Failure> {
    let explorer = Explorer::new(shape, ShapeEnum::Shell, ShapeEnum::Shape)?;
    if !explorer.more() {
        return Err(Failure::with_message(
            "Standard_NoSuchObject",
            "guided loft: the solid has no shell; expected one closed shell",
        ));
    }
    Ok(explorer.current().clone())
}

#[cfg(test)]
mod rail_deviation_tests {
    use super::*;

    #[test]
    fn samples_fall_between_rings_and_across_a_span_end() {
        assert_eq!(
            between_rings((0, 0.0), (0, 0.5)),
            vec![(0, 0.125), (0, 0.25), (0, 0.375)]
        );
        assert_eq!(
            between_rings((0, 0.5), (1, 0.0)),
            vec![(0, 0.625), (0, 0.75), (0, 0.875)]
        );
    }
}
