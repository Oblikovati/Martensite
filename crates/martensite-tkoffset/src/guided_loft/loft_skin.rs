// SPDX-License-Identifier: GPL-2.0-only
//! Skins the morphed rings into a solid and checks it (#697).
use super::loft_layout::LoftLayout;
use super::loft_outcome::GuidedLoftDecline;
use super::ring_wire::RingSampling;
use crate::brep_offset_api::BRepOffsetAPIThruSections;
use martensite_tkbrep::brep::BRepTool;
use martensite_tkbrep::topexp::Explorer;
use martensite_tkbrep::topods::{self, Shape, Solid};
use martensite_tkernel::message::ProgressRange;
use martensite_tkernel::standard::Failure;
use martensite_tkg3d::top_abs::ShapeEnum;
use martensite_tkgeombase::gprop::GProps;
use martensite_tktopalgo::brep_builder_api::{BRepBuilderAPICopy, BRepBuilderAPIMakeShape};
use martensite_tktopalgo::brep_check::BRepCheckAnalyzer;
use martensite_tktopalgo::brep_gprop::BRepGProp;

/// A detached solid that passed `BRepCheckAnalyzer`, with its volume.
pub(super) struct CheckedSolid {
    pub(super) shape: Shape,
    pub(super) solid: Solid,
    pub(super) volume: f64,
}

/// The smooth skin through `rings_per_span` rings per span, checked valid.
pub(super) fn skin_rings(
    layout: &LoftLayout,
    rings_per_span: usize,
    tolerance: f64,
) -> Result<Result<CheckedSolid, GuidedLoftDecline>, Failure> {
    let sampling = RingSampling::new(&layout.breakpoints(), layout.rail_count() as f64);
    let mut thru = BRepOffsetAPIThruSections::new(true, false, tolerance);
    // The rings already share their start point, direction and edge count.
    thru.check_compatibility(false);
    for (span, tau) in ring_stations(layout.span_count(), rings_per_span) {
        match layout.ring(span, tau, &sampling.s_values)? {
            Ok(points) => thru.add_wire(&sampling.wire(&points)?),
            Err(decline) => return Ok(Err(decline)),
        }
    }
    thru.build(&ProgressRange::default())?;
    if !thru.is_done() {
        return Ok(Err(GuidedLoftDecline::InvalidSolid));
    }
    check_solid(thru.shape()?)
}

/// The (span, tau) of every ring: `rings_per_span` per span, then the last section.
pub(super) fn ring_stations(span_count: usize, rings_per_span: usize) -> Vec<(usize, f64)> {
    let mut stations: Vec<(usize, f64)> = (0..span_count)
        .flat_map(|span| (0..rings_per_span).map(move |q| (span, q as f64 / rings_per_span as f64)))
        .collect();
    stations.push((span_count - 1, 1.0));
    stations
}

/// The detached copy of `raw`, its first solid and volume, when it is valid.
fn check_solid(raw: &Shape) -> Result<Result<CheckedSolid, GuidedLoftDecline>, Failure> {
    let mut copy = BRepBuilderAPICopy::with_shape(raw, true, false)?;
    let shape = copy.shape()?.clone();
    if !BRepCheckAnalyzer::new(&shape, true, false, false)?.is_valid()? || !finite_vertices(&shape)?
    {
        return Ok(Err(GuidedLoftDecline::InvalidSolid));
    }
    let explorer = Explorer::new(&shape, ShapeEnum::Solid, ShapeEnum::Shape)?;
    if !explorer.more() {
        return Ok(Err(GuidedLoftDecline::InvalidSolid));
    }
    let solid = topods::solid(explorer.current())?;
    let mut props = GProps::default();
    BRepGProp::volume_properties(&shape, &mut props, true, false, false)?;
    Ok(Ok(CheckedSolid {
        volume: props.mass().abs(),
        shape,
        solid,
    }))
}

/// Whether every vertex of `shape` has finite coordinates.
fn finite_vertices(shape: &Shape) -> Result<bool, Failure> {
    let mut explorer = Explorer::new(shape, ShapeEnum::Vertex, ShapeEnum::Shape)?;
    while explorer.more() {
        let point = BRepTool::pnt(&topods::vertex(explorer.current())?)?;
        if !(point.x().is_finite() && point.y().is_finite() && point.z().is_finite()) {
            return Ok(false);
        }
        explorer.next()?;
    }
    Ok(true)
}

#[cfg(test)]
mod loft_skin_tests {
    use super::*;

    #[test]
    fn ring_stations_end_on_the_last_section() {
        assert_eq!(
            ring_stations(2, 2),
            vec![(0, 0.0), (0, 0.5), (1, 0.0), (1, 0.5), (1, 1.0)]
        );
    }
}
