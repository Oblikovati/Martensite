//! The boundary of the corner region of a face-face blend (#698): edges built once and
//! shared by the two faces they bound, each with an exact pcurve on each face, the way
//! the edge blend gives its stripes their edges. Nothing merges edges afterwards, so no
//! edge is re-parametrized away from its pcurves.
use super::trace::CurveRun;
use martensite_tkbrep::brep::{BRepBuilder, BRepTool};
use martensite_tkbrep::topods::{self, Edge, Face, Vertex, Wire};
use martensite_tkernel::precision;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg2d::geom2d::{Geom2dCurve, Geom2dLine};
use martensite_tkg3d::geom::{GeomCurve, GeomSurface};
use martensite_tkgeombase::geom_proj_lib;
use martensite_tkmath::gp::{Direction2, Point2, Vector2};
use martensite_tkmath::toploc::Location;
use martensite_tktopalgo::brep_builder_api::{
    BRepBuilderAPIMakeEdge, BRepBuilderAPIMakeFace, BRepBuilderAPIMakeWire,
};

/// The number of samples of each edge use in the area test of a face wire.
const AREA_SAMPLES: i32 = 24;

/// An edge of the region over the parameters `[lo, hi]` of its curve, oriented from
/// `lo` to `hi`.
pub(super) struct SharedEdge {
    curve: Handle<dyn GeomCurve>,
    lo: f64,
    hi: f64,
    edge: Edge,
}

impl SharedEdge {
    /// The edge of `run` from the vertex `ends[0]` at its start to `ends[1]` at its end,
    /// and whether the run goes up its parameters.
    pub(super) fn new(run: &CurveRun, ends: [&Vertex; 2]) -> Result<(Self, bool), Failure> {
        let (a, b) = run.range;
        let up = a <= b;
        let (lo, hi, vlo, vhi) = if up {
            (a, b, ends[0], ends[1])
        } else {
            (b, a, ends[1], ends[0])
        };
        let edge =
            BRepBuilderAPIMakeEdge::from_curve_vertices_params(&run.curve, vlo, vhi, lo, hi)?
                .edge()?;
        // The edge maker brings the range of a periodic curve into its period, so the
        // pcurves are made on the range the edge keeps.
        let (lo, hi) = BRepTool::range(&edge)?;
        Ok((
            Self {
                curve: run.curve.clone(),
                lo,
                hi,
                edge,
            },
            up,
        ))
    }
}

/// A use of a shared edge by a face: up or down its parameters, with its pcurve on the
/// face when it is known exactly (an iso line of the blend), else projected.
pub(super) struct EdgeUse<'a> {
    /// The edge.
    pub(super) edge: &'a SharedEdge,
    /// Whether the face goes up the parameters of the edge.
    pub(super) up: bool,
    /// The exact pcurve, when known.
    pub(super) pcurve: Option<Handle<dyn Geom2dCurve>>,
}

/// The pcurve of the iso line `u = u` (`along_v`) or `v = v` of a surface, in the
/// parameter of the other direction.
pub(super) fn iso_pcurve(at: f64, along_v: bool) -> Result<Handle<dyn Geom2dCurve>, Failure> {
    let line = if along_v {
        Geom2dLine::from_point(Point2::new(at, 0.), Direction2::new(0., 1.)?)
    } else {
        Geom2dLine::from_point(Point2::new(0., at), Direction2::new(1., 0.)?)
    };
    Ok(Handle::new(line).into_upcast())
}

/// The shift by whole periods of `surface` that brings `from` nearest to `to`.
fn period_shift(surface: &dyn GeomSurface, from: Point2, to: Point2) -> Result<Vector2, Failure> {
    let whole = |period: f64, d: f64| (d / period).round() * period;
    let du = if surface.is_u_periodic() {
        whole(surface.u_period()?, to.x() - from.x())
    } else {
        0.
    };
    let dv = if surface.is_v_periodic() {
        whole(surface.v_period()?, to.y() - from.y())
    } else {
        0.
    };
    Ok(Vector2::new(du, dv))
}

/// The pcurve of `u` on `surface`, shifted by whole periods so that it starts at
/// `previous`, the end of the use before it in the wire.
fn use_pcurve(
    u: &EdgeUse<'_>,
    surface: &Handle<dyn GeomSurface>,
    previous: Option<Point2>,
) -> Result<Handle<dyn Geom2dCurve>, Failure> {
    let pc = match &u.pcurve {
        Some(pc) => pc.clone(),
        None => {
            geom_proj_lib::curve2d_range_tolerance(
                &u.edge.curve,
                (u.edge.lo, u.edge.hi),
                surface,
                precision::confusion(),
            )?
            .0
        }
    };
    let c = pc.get().ok_or_else(|| {
        Failure::new(&format!("FaceBlend: no pcurve of the edge on [{}, {}] on its face, expected a curve on the surface", u.edge.lo, u.edge.hi))
    })?;
    let s = surface
        .get()
        .ok_or_else(|| Failure::new("FaceBlend: null surface"))?;
    let start = c.value(if u.up { u.edge.lo } else { u.edge.hi })?;
    if let Some(p) = previous {
        c.translate(period_shift(s, start, p)?)?;
    }
    Ok(pc)
}

/// The samples of `pcurve` along the use `u`, in the order of the use.
fn use_samples(pcurve: &Handle<dyn Geom2dCurve>, u: &EdgeUse<'_>) -> Result<Vec<Point2>, Failure> {
    let c = pcurve
        .get()
        .ok_or_else(|| Failure::new("FaceBlend: null pcurve"))?;
    let (a, b) = if u.up {
        (u.edge.lo, u.edge.hi)
    } else {
        (u.edge.hi, u.edge.lo)
    };
    (0..AREA_SAMPLES)
        .map(|i| c.value(a + (b - a) * f64::from(i) / f64::from(AREA_SAMPLES)))
        .collect()
}

/// Twice the signed area of the closed polygon `p`.
fn signed_area(p: &[Point2]) -> f64 {
    (0..p.len())
        .map(|i| {
            let (a, b) = (p[i], p[(i + 1) % p.len()]);
            a.x() * b.y() - b.x() * a.y()
        })
        .sum()
}

/// The face on `surface` bounded by the edge uses `uses` in order, its wire
/// counter-clockwise in the parameters so that the face is the bounded side.
pub(super) fn bounded_face(
    surface: &Handle<dyn GeomSurface>,
    uses: &[EdgeUse<'_>],
) -> Result<Face, Failure> {
    let builder = BRepBuilder::default();
    let mut wire = BRepBuilderAPIMakeWire::new();
    let (mut previous, mut polygon) = (None, Vec::new());
    for u in uses {
        let pc = use_pcurve(u, surface, previous)?;
        // The tolerance a projection reports is not a measured deviation: every pcurve
        // starts at the confusion, and SameParameter on the closed region measures it.
        builder.update_edge_pcurve(
            &u.edge.edge,
            &pc,
            surface,
            &Location::default(),
            precision::confusion(),
            None,
        )?;
        let c = pc
            .get()
            .ok_or_else(|| Failure::new("FaceBlend: null pcurve"))?;
        previous = Some(c.value(if u.up { u.edge.hi } else { u.edge.lo })?);
        polygon.extend(use_samples(&pc, u)?);
        let e = if u.up {
            u.edge.edge.clone()
        } else {
            topods::edge(&u.edge.edge.reversed())?
        };
        wire.add_edge(&e)?;
    }
    let mut w: Wire = wire.wire()?;
    if signed_area(&polygon) < 0. {
        w = topods::wire(&w.reversed())?;
    }
    BRepBuilderAPIMakeFace::from_surface_wire(surface, &w, false)?.face()
}

#[cfg(test)]
mod tests {
    use super::*;
    use martensite_tkg3d::geom::GeomCylindricalSurface;
    use martensite_tkmath::gp::Axis3;

    #[test]
    fn signed_area_is_positive_counter_clockwise() {
        let square = [
            Point2::new(0., 0.),
            Point2::new(1., 0.),
            Point2::new(1., 1.),
            Point2::new(0., 1.),
        ];
        assert_eq!(signed_area(&square), 2.);
        let mut reversed = square;
        reversed.reverse();
        assert_eq!(signed_area(&reversed), -2.);
    }

    #[test]
    fn period_shift_moves_by_whole_turns_in_the_periodic_direction_only() {
        let cylinder = GeomCylindricalSurface::new(Axis3::default(), 5.).unwrap();
        let tau = 2. * std::f64::consts::PI;
        let shift = period_shift(
            &cylinder,
            Point2::new(3. * tau + 0.1, 4.),
            Point2::new(0.1, 1.),
        )
        .unwrap();
        assert!(
            (shift.x() + 3. * tau).abs() < 1e-12 && shift.y() == 0.,
            "{shift:?}"
        );
    }
}
