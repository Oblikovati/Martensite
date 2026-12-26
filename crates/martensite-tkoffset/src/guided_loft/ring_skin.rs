// SPDX-License-Identifier: GPL-2.0-only
//! A direct interpolating skin of the rings (#697).
//!
//! Each piece of the rings becomes one bicubic B-spline face that interpolates the ring
//! samples (uniform parameters along the piece and along the ring index). Interpolation,
//! unlike the least-squares `GeomFill_AppSurf` behind ThruSections, reproduces every
//! ring exactly, so the error between rings falls with the ring spacing (fourth order
//! for a smooth rail). Neighbouring faces interpolate the same boundary column, so their
//! common edges are identical; the caps are planar faces on the end iso-curves.
use martensite_tkbrep::topods::{self, Face, Shape, Solid};
use martensite_tkernel::message::ProgressRange;
use martensite_tkernel::ncollection::Array2;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg3d::geom::{GeomBSplineSurface, GeomCurve, GeomSurface};
use martensite_tkgeomalgo::geom_api::PointsToBSplineSurface;
use martensite_tkgeombase::approx::ParametrizationType;
use martensite_tkmath::gp::Point3;
use martensite_tktopalgo::brep_builder_api::{
    BRepBuilderAPIMakeEdge, BRepBuilderAPIMakeFace, BRepBuilderAPIMakeSolid,
    BRepBuilderAPIMakeWire, BRepBuilderAPISewing,
};
use martensite_tktopalgo::brep_lib::orient_closed_solid;

/// The solid bounded by the interpolating faces of `rings[r][p]` (ring `r`, piece
/// `p`, samples along the piece) and the two planar caps; `None` when the faces do not
/// sew into one closed shell.
pub(super) fn interpolating_skin(
    rings: &[Vec<Vec<Point3>>],
    tolerance: f64,
) -> Result<Option<Solid>, Failure> {
    let surfaces: Vec<Handle<GeomBSplineSurface>> = (0..rings[0].len())
        .map(|piece| piece_surface(rings, piece))
        .collect::<Result<_, _>>()?;
    let mut sewing = BRepBuilderAPISewing::new(tolerance, true, true, true, false);
    for surface in &surfaces {
        let face: Handle<dyn GeomSurface> = surface.clone().cast();
        sewing.add(
            &BRepBuilderAPIMakeFace::from_surface(&face, tolerance)?
                .face()?
                .into_shape(),
        )?;
    }
    for at_end in [false, true] {
        sewing.add(&cap_face(&surfaces, at_end)?.into_shape())?;
    }
    sewing.perform(&ProgressRange::default())?;
    closed_solid(sewing.sewed_shape())
}

/// The bicubic surface that interpolates piece `piece` of every ring.
fn piece_surface(
    rings: &[Vec<Vec<Point3>>],
    piece: usize,
) -> Result<Handle<GeomBSplineSurface>, Failure> {
    let samples = rings[0][piece].len();
    let mut grid: Array2<'static, Point3> =
        Array2::with_bounds(1, samples as i32, 1, rings.len() as i32)
            .map_err(|_| grid_failure(samples, rings.len()))?;
    for (column, ring) in rings.iter().enumerate() {
        for (row, point) in ring[piece].iter().enumerate() {
            grid.set_value(row as i32 + 1, column as i32 + 1, *point)
                .map_err(|_| grid_failure(samples, rings.len()))?;
        }
    }
    let mut fit = PointsToBSplineSurface::new();
    fit.interpolate_parametrization(&grid, ParametrizationType::IsoParametric, false)?;
    fit.surface()
}

/// The failure of a sample grid that cannot be allocated (expected at least 2 x 2).
fn grid_failure(samples: usize, rings: usize) -> Failure {
    Failure::with_message(
        "Standard_RangeError",
        &format!(
            "guided loft: cannot build a {samples} x {rings} sample grid; expected at least 2 x 2"
        ),
    )
}

/// The planar cap on the first (`at_end` false) or last ring iso-curves.
fn cap_face(surfaces: &[Handle<GeomBSplineSurface>], at_end: bool) -> Result<Face, Failure> {
    let mut maker = BRepBuilderAPIMakeWire::new();
    for surface in surfaces {
        let bounds = surface.bounds();
        let curve: Handle<dyn GeomCurve> =
            surface.v_iso(if at_end { bounds.3 } else { bounds.2 })?;
        maker.add_edge(&BRepBuilderAPIMakeEdge::from_curve(&curve)?.edge()?)?;
    }
    BRepBuilderAPIMakeFace::from_wire(&maker.wire()?, true)?.face()
}

/// The outward-oriented solid of a sewed closed shell, or `None`.
fn closed_solid(sewed: &Shape) -> Result<Option<Solid>, Failure> {
    let Ok(shell) = topods::shell(sewed) else {
        return Ok(None);
    };
    let mut solid = BRepBuilderAPIMakeSolid::from_shell(&shell)?.solid()?;
    Ok(orient_closed_solid(&mut solid)?.then_some(solid))
}
