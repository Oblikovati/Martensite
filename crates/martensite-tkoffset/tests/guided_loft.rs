// SPDX-License-Identifier: GPL-2.0-only
//! Guided loft through sections along guide rail curves (#616, #697), checked against
//! closed-form volumes and the rail-to-surface distance.
use martensite_tkbrep::topods::{Shape, Wire};
use martensite_tkmath::gp::{Axis2, Circle3, Direction3, Point3};
use martensite_tkoffset::guided_loft::{
    GuidedLoftDecline, GuidedLoftOptions, GuidedLoftResult, LoftGuideRail, LoftSectionStation,
    ProfileDefect, build_guided_loft,
};
use martensite_tktopalgo::brep_builder_api::{
    BRepBuilderAPIMakeEdge, BRepBuilderAPIMakeVertex, BRepBuilderAPIMakeWire,
};
use martensite_tktopalgo::brep_extrema::BRepExtremaDistShapeShape;

const TOLERANCE: f64 = 1e-6;
const RAIL_TOLERANCE: f64 = 1e-3;

fn options() -> GuidedLoftOptions {
    GuidedLoftOptions::new(TOLERANCE, RAIL_TOLERANCE)
}

fn square(name: &str, half: f64, z: f64) -> LoftSectionStation {
    let corners = [(-half, -half), (half, -half), (half, half), (-half, half)]
        .map(|(x, y)| Point3::new(x, y, z));
    LoftSectionStation::polygon(name, &corners).unwrap()
}

fn line_rail(name: &str, from: (f64, f64, f64), to: (f64, f64, f64)) -> LoftGuideRail {
    let edge = BRepBuilderAPIMakeEdge::from_points(
        Point3::new(from.0, from.1, from.2),
        Point3::new(to.0, to.1, to.2),
    )
    .unwrap()
    .edge()
    .unwrap();
    LoftGuideRail::new(name, edge)
}

fn spline_rail(name: &str, points: &[(f64, f64, f64)]) -> LoftGuideRail {
    let points: Vec<Point3> = points
        .iter()
        .map(|(x, y, z)| Point3::new(*x, *y, *z))
        .collect();
    LoftGuideRail::through_points(name, &points).unwrap()
}

fn circle_wire(radius: f64, z: f64) -> Wire {
    let axis = Axis2::new(
        Point3::new(0.0, 0.0, z),
        Direction3::new(0.0, 0.0, 1.0).unwrap(),
    )
    .unwrap();
    let edge = BRepBuilderAPIMakeEdge::from_circ(Circle3::new(axis, radius).unwrap())
        .unwrap()
        .edge()
        .unwrap();
    BRepBuilderAPIMakeWire::from_edge(&edge)
        .unwrap()
        .wire()
        .unwrap()
}

/// A "D": the half circle of radius 1 over x >= 0 closed by the line x = 0.
fn d_section(name: &str, z: f64) -> LoftSectionStation {
    let axis = Axis2::new(
        Point3::new(0.0, 0.0, z),
        Direction3::new(0.0, 0.0, 1.0).unwrap(),
    )
    .unwrap();
    let circle = Circle3::new(axis, 1.0).unwrap();
    let half = std::f64::consts::FRAC_PI_2;
    let arc = BRepBuilderAPIMakeEdge::from_circ_params(circle, -half, half)
        .unwrap()
        .edge()
        .unwrap();
    let chord =
        BRepBuilderAPIMakeEdge::from_points(Point3::new(0.0, 1.0, z), Point3::new(0.0, -1.0, z))
            .unwrap()
            .edge()
            .unwrap();
    let mut maker = BRepBuilderAPIMakeWire::new();
    maker.add_edge(&arc).unwrap();
    maker.add_edge(&chord).unwrap();
    LoftSectionStation::new(name, maker.wire().unwrap())
}

/// The circular-arc rail in the diagonal plane x = y from (1, 1, 0) to (1, 1, 4) that
/// bulges 1 along the diagonal at z = 2 (radius 2.5): a rail no cubic reproduces.
fn arc_rail(name: &str) -> LoftGuideRail {
    let diagonal = Direction3::new(1.0, 1.0, 0.0).unwrap();
    let normal = Direction3::new(1.0, -1.0, 0.0).unwrap();
    let shift = -1.5 / 2.0_f64.sqrt();
    let centre = Point3::new(1.0 + shift, 1.0 + shift, 2.0);
    let axis = Axis2::with_x_direction(centre, normal, diagonal).unwrap();
    let circle = Circle3::new(axis, 2.5).unwrap();
    let (low, high) = (
        martensite_cmath::atan2(-2.0, 1.5),
        martensite_cmath::atan2(2.0, 1.5),
    );
    let edge = BRepBuilderAPIMakeEdge::from_circ_params(circle, low, high)
        .unwrap()
        .edge()
        .unwrap();
    LoftGuideRail::new(name, edge)
}

fn loft(sections: &[LoftSectionStation], rails: &[LoftGuideRail]) -> GuidedLoftResult {
    build_guided_loft(sections, rails, &options())
        .expect("loft call")
        .expect("accepted guided loft")
}

fn decline(sections: &[LoftSectionStation], rails: &[LoftGuideRail]) -> GuidedLoftDecline {
    build_guided_loft(sections, rails, &options())
        .expect("loft call")
        .expect_err("declined guided loft")
}

fn distance_to(shape: &Shape, point: Point3) -> f64 {
    let vertex = BRepBuilderAPIMakeVertex::new(point)
        .unwrap()
        .vertex()
        .unwrap();
    BRepExtremaDistShapeShape::with_shapes(&vertex, shape, Default::default())
        .unwrap()
        .value()
        .unwrap()
}

fn assert_rails_reached(result: &GuidedLoftResult) {
    assert!(result.is_valid());
    for rail in result.rail_distances() {
        assert!(rail.samples > 0, "{rail:?}");
        assert!(rail.distance <= RAIL_TOLERANCE, "{rail:?}");
    }
}

fn assert_relative(actual: f64, expected: f64, relative: f64) {
    assert!(
        (actual - expected).abs() <= relative * expected,
        "volume {actual}, expected {expected}"
    );
}

/// #697: the rail bulges to (3, 3, 2); the old loft ignored it and gave the prism of 16.
#[test]
fn issue_697_the_solid_follows_the_rail_bulge() {
    let sections = [square("bottom", 1.0, 0.0), square("top", 1.0, 4.0)];
    let rail = spline_rail(
        "bulge",
        &[(1.0, 1.0, 0.0), (3.0, 3.0, 2.0), (1.0, 1.0, 4.0)],
    );
    let result = loft(&sections, &[rail]);
    assert_rails_reached(&result);
    let solid = result.solid().clone().into_shape();
    assert!(distance_to(&solid, Point3::new(3.0, 3.0, 2.0)) <= RAIL_TOLERANCE);
    assert!(result.volume() > 16.0 + 1.0, "volume {}", result.volume());
}

#[test]
fn the_rail_shape_changes_the_solid() {
    let sections = [square("bottom", 1.0, 0.0), square("top", 1.0, 4.0)];
    let small = loft(
        &sections,
        &[spline_rail(
            "small",
            &[(1.0, 1.0, 0.0), (2.0, 2.0, 2.0), (1.0, 1.0, 4.0)],
        )],
    );
    let large = loft(
        &sections,
        &[spline_rail(
            "large",
            &[(1.0, 1.0, 0.0), (3.0, 3.0, 2.0), (1.0, 1.0, 4.0)],
        )],
    );
    assert!(large.volume() > small.volume() + 1.0);
}

/// One straight rail from (1, 1, 0) to (2, 2, 4) tapers the square from half 1 to half 2:
/// the frustum of a pyramid, V = h / 3 (A1 + sqrt(A1 A2) + A2) = 4 / 3 (4 + 8 + 16).
#[test]
fn one_straight_rail_gives_the_pyramid_frustum() {
    let sections = [square("bottom", 1.0, 0.0), square("top", 2.0, 4.0)];
    let result = loft(
        &sections,
        &[line_rail("taper", (1.0, 1.0, 0.0), (2.0, 2.0, 4.0))],
    );
    assert_rails_reached(&result);
    assert_relative(result.volume(), 112.0 / 3.0, 1e-6);
}

#[test]
fn two_rails_on_opposite_corners_give_the_same_frustum() {
    let sections = [square("bottom", 1.0, 0.0), square("top", 2.0, 4.0)];
    let rails = [
        line_rail("east", (1.0, 1.0, 0.0), (2.0, 2.0, 4.0)),
        line_rail("west", (-1.0, -1.0, 0.0), (-2.0, -2.0, 4.0)),
    ];
    let result = loft(&sections, &rails);
    assert_rails_reached(&result);
    assert_eq!(result.rail_names(), &["east", "west"]);
    assert_relative(result.volume(), 112.0 / 3.0, 1e-6);
}

/// Circle sections and one straight rail: the frustum of a cone, V = pi h / 3 (1 + 2 + 4).
#[test]
fn circle_sections_give_the_cone_frustum() {
    let sections = [
        LoftSectionStation::new("bottom", circle_wire(1.0, 0.0)),
        LoftSectionStation::new("top", circle_wire(2.0, 4.0)),
    ];
    let result = loft(
        &sections,
        &[line_rail("generator", (1.0, 0.0, 0.0), (2.0, 0.0, 4.0))],
    );
    assert_rails_reached(&result);
    assert_relative(result.volume(), 28.0 * std::f64::consts::PI / 3.0, 1e-4);
}

/// Sections of an arc and a line along a straight rail: the prism of area pi / 2.
#[test]
fn line_and_arc_sections_give_the_prism() {
    let sections = [d_section("bottom", 0.0), d_section("top", 4.0)];
    let result = loft(
        &sections,
        &[line_rail("edge", (0.0, 1.0, 0.0), (0.0, 1.0, 4.0))],
    );
    assert_rails_reached(&result);
    assert_relative(result.volume(), 2.0 * std::f64::consts::PI, 1e-4);
}

fn corner_rails(halves: &[(f64, f64)]) -> Vec<LoftGuideRail> {
    [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)]
        .iter()
        .enumerate()
        .map(|(index, (sx, sy))| {
            let points: Vec<(f64, f64, f64)> = halves
                .iter()
                .map(|(half, z)| (sx * half, sy * half, *z))
                .collect();
            spline_rail(&format!("rail_{index}"), &points)
        })
        .collect()
}

#[test]
fn four_rails_through_three_sections_follow_the_middle_section() {
    let shape = [(1.0, 0.0), (1.5, 2.0), (1.0, 4.0)];
    let sections: Vec<LoftSectionStation> = shape
        .iter()
        .map(|(half, z)| square(&format!("z{z}"), *half, *z))
        .collect();
    let first = loft(&sections, &corner_rails(&shape));
    assert_rails_reached(&first);
    assert_eq!(first.station_names(), &["z0", "z2", "z4"]);
    assert!(first.volume() > 16.0);

    let wider = [(1.0, 0.0), (2.2, 2.0), (1.0, 4.0)];
    let wider_sections: Vec<LoftSectionStation> = wider
        .iter()
        .map(|(half, z)| square(&format!("z{z}"), *half, *z))
        .collect();
    let second = loft(&wider_sections, &corner_rails(&wider));
    assert_rails_reached(&second);
    assert!(second.volume() > first.volume());
}

#[test]
fn a_rail_that_misses_a_section_is_declined() {
    let sections = [square("bottom", 1.0, 0.0), square("top", 1.0, 2.0)];
    let rail = line_rail("detached", (1.0, 1.0, 0.0), (5.0, 5.0, 2.0));
    assert!(
        matches!(decline(&sections, &[rail]), GuidedLoftDecline::RailStationMismatch { ref station, .. } if station == "top")
    );
}

#[test]
fn rails_that_change_their_order_are_declined() {
    let sections = [square("bottom", 1.0, 0.0), square("top", 1.0, 4.0)];
    let rails = [
        line_rail("a", (1.0, 1.0, 0.0), (1.0, 1.0, 4.0)),
        line_rail("b", (-1.0, 1.0, 0.0), (-1.0, -1.0, 4.0)),
        line_rail("c", (-1.0, -1.0, 0.0), (-1.0, 1.0, 4.0)),
    ];
    assert!(matches!(
        decline(&sections, &rails),
        GuidedLoftDecline::RailOrderMismatch { .. }
    ));
}

#[test]
fn sections_out_of_rail_order_are_declined() {
    let sections = [
        square("z0", 1.0, 0.0),
        square("z4", 1.0, 4.0),
        square("z2", 1.0, 2.0),
    ];
    let rail = line_rail("corner", (1.0, 1.0, 0.0), (1.0, 1.0, 4.0));
    assert!(
        matches!(decline(&sections, &[rail]), GuidedLoftDecline::RailDirectionMismatch { ref station, .. } if station == "z2")
    );
}

#[test]
fn an_open_section_is_declined() {
    let corners = [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0)].map(|(x, y)| Point3::new(x, y, 0.0));
    let mut maker = BRepBuilderAPIMakeWire::new();
    for pair in corners.windows(2) {
        maker
            .add_edge(
                &BRepBuilderAPIMakeEdge::from_points(pair[0], pair[1])
                    .unwrap()
                    .edge()
                    .unwrap(),
            )
            .unwrap();
    }
    let sections = [
        LoftSectionStation::new("open", maker.wire().unwrap()),
        square("top", 1.0, 4.0),
    ];
    let rail = line_rail("corner", (1.0, 1.0, 0.0), (1.0, 1.0, 4.0));
    let found = decline(&sections, &[rail]);
    assert!(
        matches!(
            found,
            GuidedLoftDecline::IncompatibleProfile {
                defect: ProfileDefect::Open { .. },
                ..
            }
        ),
        "{found:?}"
    );
}

#[test]
fn a_warped_section_is_declined() {
    let corners = [
        (1.0, 1.0, 0.0),
        (-1.0, 1.0, 0.5),
        (-1.0, -1.0, 0.0),
        (1.0, -1.0, 0.5),
    ]
    .map(|(x, y, z)| Point3::new(x, y, z));
    let sections = [
        LoftSectionStation::polygon("warped", &corners).unwrap(),
        square("top", 1.0, 4.0),
    ];
    let rail = line_rail("corner", (1.0, 1.0, 0.0), (1.0, 1.0, 4.0));
    let found = decline(&sections, &[rail]);
    assert!(
        matches!(
            found,
            GuidedLoftDecline::IncompatibleProfile {
                defect: ProfileDefect::NonPlanar { .. },
                ..
            }
        ),
        "{found:?}"
    );
}

#[test]
fn an_unreachable_rail_tolerance_is_declined_with_the_measured_distance() {
    let sections = [square("bottom", 1.0, 0.0), square("top", 1.0, 4.0)];
    let rail = arc_rail("arc");
    let found = build_guided_loft(
        &sections,
        &[rail],
        &GuidedLoftOptions::new(TOLERANCE, 1e-12),
    )
    .unwrap()
    .unwrap_err();
    assert!(
        matches!(found, GuidedLoftDecline::RailDeviationExceeded { distance, .. } if distance > 1e-12),
        "{found:?}"
    );
}

#[test]
fn counts_and_tolerances_are_screened_first() {
    let one = [square("only", 1.0, 0.0)];
    let rail = line_rail("corner", (1.0, 1.0, 0.0), (1.0, 1.0, 4.0));
    assert_eq!(
        decline(&one, std::slice::from_ref(&rail)),
        GuidedLoftDecline::TooFewProfiles { count: 1 }
    );
    let two = [square("bottom", 1.0, 0.0), square("top", 1.0, 4.0)];
    assert_eq!(decline(&two, &[]), GuidedLoftDecline::MissingGuideRails);
    let bad = build_guided_loft(&two, &[rail], &GuidedLoftOptions::new(-1.0, 1e-3))
        .unwrap()
        .unwrap_err();
    assert_eq!(bad, GuidedLoftDecline::InvalidTolerance { value: -1.0 });
}
