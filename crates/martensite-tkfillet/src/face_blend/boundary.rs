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
use martensite_tkmath::predicates::{OrientationSign, orient2d};
use martensite_tkmath::toploc::Location;
use martensite_tktopalgo::brep_builder_api::{
    BRepBuilderAPIMakeEdge, BRepBuilderAPIMakeFace, BRepBuilderAPIMakeWire,
};

/// The number of samples of each edge use in the orientation test of a face wire.
const ORIENTATION_SAMPLES: i32 = 24;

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
        let shared = Self {
            curve: run.curve.clone(),
            lo,
            hi,
            edge,
        };
        Ok((shared, up))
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

/// The pcurve of the iso line `u = at` (`along_v`) or `v = at` of a surface, in the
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

/// Clones the exact pcurve of `u`, or projects `u`'s 3d curve onto `surface`.
fn resolve_pcurve(
    u: &EdgeUse<'_>,
    surface: &Handle<dyn GeomSurface>,
) -> Result<Handle<dyn Geom2dCurve>, Failure> {
    if let Some(pc) = &u.pcurve {
        return Ok(pc.clone());
    }
    Ok(geom_proj_lib::curve2d_range_tolerance(
        &u.edge.curve,
        (u.edge.lo, u.edge.hi),
        surface,
        precision::confusion(),
    )?
    .0)
}

/// The pcurve of `u` on `surface`, shifted by whole periods so that it starts at
/// `previous`, the end of the use before it in the wire.
fn use_pcurve(
    u: &EdgeUse<'_>,
    surface: &Handle<dyn GeomSurface>,
    previous: Option<Point2>,
) -> Result<Handle<dyn Geom2dCurve>, Failure> {
    let pc = resolve_pcurve(u, surface)?;
    let c = pc.get().ok_or_else(|| {
        Failure::with_message(
            "Standard_NullObject",
            &format!(
                "FaceBlend: no pcurve for edge on [{}, {}], expected a curve on the face surface",
                u.edge.lo, u.edge.hi
            ),
        )
    })?;
    let s = surface.get().ok_or_else(|| {
        Failure::with_message(
            "Standard_NullObject",
            &format!(
                "FaceBlend: target surface handle is null for edge on [{}, {}], expected a GeomSurface",
                u.edge.lo, u.edge.hi
            ),
        )
    })?;
    let start = c.value(if u.up { u.edge.lo } else { u.edge.hi })?;
    if let Some(p) = previous {
        c.translate(period_shift(s, start, p)?)?;
    }
    Ok(pc)
}

/// The samples of `pcurve` along the use `u`, in the order of the use.
fn use_samples(pcurve: &Handle<dyn Geom2dCurve>, u: &EdgeUse<'_>) -> Result<Vec<Point2>, Failure> {
    let c = pcurve.get().ok_or_else(|| {
        Failure::with_message(
            "Standard_NullObject",
            &format!(
                "FaceBlend: pcurve handle is null while sampling [{}, {}], expected a Geom2dCurve",
                u.edge.lo, u.edge.hi
            ),
        )
    })?;
    let (a, b) = if u.up {
        (u.edge.lo, u.edge.hi)
    } else {
        (u.edge.hi, u.edge.lo)
    };
    (0..ORIENTATION_SAMPLES)
        .map(|i| c.value(a + (b - a) * f64::from(i) / f64::from(ORIENTATION_SAMPLES)))
        .collect()
}

/// Deduplicates consecutive identical 2d points (including wrap-around).
fn unique_ring(points: &[Point2]) -> Vec<[f64; 2]> {
    let same = |a: [f64; 2], b: [f64; 2]| {
        a[0].to_bits() == b[0].to_bits() && a[1].to_bits() == b[1].to_bits()
    };
    let mut ring: Vec<[f64; 2]> = Vec::with_capacity(points.len());
    for p in points {
        let xy = [p.x(), p.y()];
        if ring.last().is_none_or(|&prev| !same(prev, xy)) {
            ring.push(xy);
        }
    }
    if ring.len() > 1 && same(ring[0], ring[ring.len() - 1]) {
        ring.pop();
    }
    ring
}

/// Index of the lexicographically smallest `(x, y)` vertex, guaranteed convex on a simple ring.
fn leftmost_lowest_index(ring: &[[f64; 2]]) -> usize {
    let mut best = 0;
    for (i, p) in ring.iter().enumerate().skip(1) {
        let cmp = p[0]
            .total_cmp(&ring[best][0])
            .then_with(|| p[1].total_cmp(&ring[best][1]));
        if cmp.is_lt() {
            best = i;
        }
    }
    best
}

/// Exact `orient2d` turn sign for three 2d points, mapping non-finite coordinates to Failure.
fn exact_turn(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> Result<OrientationSign, Failure> {
    orient2d(a, b, c).map_err(|err| {
        Failure::with_message(
            "Standard_DomainError",
            &format!(
                "FaceBlend: wire orientation predicate received non-finite coordinate ({err}), expected finite 2d parameters"
            ),
        )
    })
}

/// Exact orientation sign of a simple closed 2d polygon using `orient2d` at its
/// lexicographically minimum (convex-hull) vertex (ADR #33, no floating cross-products).
fn polygon_orientation(points: &[Point2]) -> Result<OrientationSign, Failure> {
    let ring = unique_ring(points);
    if ring.len() < 3 {
        return Ok(OrientationSign::Zero);
    }
    let n = ring.len();
    let idx = leftmost_lowest_index(&ring);
    let (prev, pivot) = (ring[(idx + n - 1) % n], ring[idx]);
    for step in 1..(n - 1) {
        let sign = exact_turn(prev, pivot, ring[(idx + step) % n])?;
        if sign != OrientationSign::Zero {
            return Ok(sign);
        }
    }
    Ok(OrientationSign::Zero)
}

/// Evaluates the end parameter point of `pcurve` along the use `u`.
fn pcurve_end(pcurve: &Handle<dyn Geom2dCurve>, u: &EdgeUse<'_>) -> Result<Point2, Failure> {
    let c = pcurve.get().ok_or_else(|| {
        Failure::with_message(
            "Standard_NullObject",
            &format!(
                "FaceBlend: pcurve handle is null at end of [{}, {}], expected a Geom2dCurve",
                u.edge.lo, u.edge.hi
            ),
        )
    })?;
    c.value(if u.up { u.edge.hi } else { u.edge.lo })
}

/// Registers `u`'s pcurve on `surface`, appends its orientation samples, adds the
/// oriented edge to `wire`, and returns the end point in `surface`'s parameters.
fn attach_edge_use(
    builder: &BRepBuilder,
    wire: &mut BRepBuilderAPIMakeWire,
    surface: &Handle<dyn GeomSurface>,
    u: &EdgeUse<'_>,
    previous: Option<Point2>,
    polygon: &mut Vec<Point2>,
) -> Result<Point2, Failure> {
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
    let end = pcurve_end(&pc, u)?;
    polygon.extend(use_samples(&pc, u)?);
    let edge = if u.up {
        u.edge.edge.clone()
    } else {
        topods::edge(&u.edge.edge.reversed())?
    };
    wire.add_edge(&edge)?;
    Ok(end)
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
        let end = attach_edge_use(&builder, &mut wire, surface, u, previous, &mut polygon)?;
        previous = Some(end);
    }
    let mut w: Wire = wire.wire()?;
    if polygon_orientation(&polygon)? == OrientationSign::Negative {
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
    fn polygon_orientation_distinguishes_ccw_and_cw_on_convex_and_concave_rings() {
        let square = [
            Point2::new(0., 0.),
            Point2::new(1., 0.),
            Point2::new(1., 1.),
            Point2::new(0., 1.),
        ];
        assert_eq!(
            polygon_orientation(&square).unwrap(),
            OrientationSign::Positive
        );
        let mut reversed = square;
        reversed.reverse();
        assert_eq!(
            polygon_orientation(&reversed).unwrap(),
            OrientationSign::Negative
        );
        // Non-convex C-shape (CCW).
        let c_shape = [
            Point2::new(0., 0.),
            Point2::new(3., 0.),
            Point2::new(3., 1.),
            Point2::new(1., 1.),
            Point2::new(1., 2.),
            Point2::new(3., 2.),
            Point2::new(3., 3.),
            Point2::new(0., 3.),
        ];
        assert_eq!(
            polygon_orientation(&c_shape).unwrap(),
            OrientationSign::Positive
        );
        let mut c_rev = c_shape;
        c_rev.reverse();
        assert_eq!(
            polygon_orientation(&c_rev).unwrap(),
            OrientationSign::Negative
        );
    }

    #[test]
    fn polygon_orientation_uses_exact_orient2d_under_extreme_cancellation() {
        // Coordinates shifted by 1e8 with a 1e-7 height (representable in f64, where
        // ULP(1e8) ≈ 1.49e-8, whereas naive `a.x*b.y - b.x*a.y` at 1e16 loses all bits).
        let base = 1.0e8;
        let tiny = [
            Point2::new(base, base),
            Point2::new(base + 1., base),
            Point2::new(base + 0.5, base + 1.0e-7),
        ];
        assert_eq!(
            polygon_orientation(&tiny).unwrap(),
            OrientationSign::Positive
        );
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
