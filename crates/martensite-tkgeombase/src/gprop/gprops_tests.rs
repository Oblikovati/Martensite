//! Unit tests for `GProps::add` zero-mass first-moment retention and dipole parallel-axis
//! translation (#731).
use super::{GProps, h_operator};
use martensite_tkmath::gp::{Axis1, Direction3, Matrix3, Point3, Xyz};

const PERMUTATIONS_3: [[usize; 3]; 6] = [
    [0, 1, 2],
    [0, 2, 1],
    [1, 0, 2],
    [1, 2, 0],
    [2, 0, 1],
    [2, 1, 0],
];

fn signed_point_at(mass: f64, point: Point3, loc: Point3) -> GProps {
    GProps {
        g: Point3::from(point.xyz() - loc.xyz()),
        loc,
        dim: mass,
        inertia: h_operator(point, loc, mass),
        residual_moment: Xyz::default(),
    }
}

fn signed_x_point(mass: f64, x: f64) -> GProps {
    let point = Point3::new(x, 0.0, 0.0);
    signed_point_at(mass, point, Point3::default())
}

fn assert_all_permutations_match(items: &[GProps; 3], target_loc: Point3) {
    let mut reference: Option<GProps> = None;
    for order in PERMUTATIONS_3 {
        let mut system = GProps::with_location(target_loc);
        for idx in order {
            system.add(&items[idx], 1.0).unwrap();
        }
        assert_eq!(system.mass(), 2.0);
        assert_eq!(system.centre_of_mass(), Point3::new(2.5, 0.0, 0.0));
        assert_eq!(system.residual_moment, Xyz::default());
        assert_eq!(system.static_moments(), (5.0, 0.0, 0.0));
        if let Some(expected) = reference {
            assert_eq!(system, expected, "order {order:?} diverged");
        }
        reference = Some(system);
    }
}

#[test]
fn all_six_permutations_through_zero_mass_produce_identical_properties() {
    let items = [
        signed_x_point(1.0, 1.0),
        signed_x_point(-1.0, 2.0),
        signed_x_point(2.0, 3.0),
    ];
    assert_all_permutations_match(&items, Point3::default());
}

#[test]
fn all_six_permutations_with_distinct_item_locations_match_exactly() {
    let items = [
        signed_point_at(1.0, Point3::new(1.0, 0.0, 0.0), Point3::new(-2.0, 1.0, 0.5)),
        signed_point_at(
            -1.0,
            Point3::new(2.0, 0.0, 0.0),
            Point3::new(4.0, -3.0, 2.0),
        ),
        signed_point_at(2.0, Point3::new(3.0, 0.0, 0.0), Point3::new(0.5, 2.0, -1.5)),
    ];
    assert_all_permutations_match(&items, Point3::new(8.0, -4.0, 2.0));
}

fn build_origin_dipole() -> GProps {
    let mut dipole = GProps::new();
    dipole.add(&signed_x_point(1.0, 1.0), 1.0).unwrap();
    dipole.add(&signed_x_point(-1.0, 2.0), 1.0).unwrap();
    dipole
}

#[test]
fn zero_mass_dipole_shifts_static_moments_and_huygens_cross_inertia() {
    let dipole = build_origin_dipole();
    let shifted_loc = Point3::new(10.0, -3.0, 4.0);
    let y_axis = Axis1::new(shifted_loc, Direction3::new(0.0, 1.0, 0.0).unwrap());
    assert_eq!(dipole.moment_of_inertia(y_axis), 17.0);

    let mut shifted = GProps::with_location(shifted_loc);
    shifted.add(&dipole, 1.0).unwrap();
    assert_eq!(shifted.mass(), 0.0);
    assert_eq!(shifted.g, Point3::default());
    assert_eq!(shifted.residual_moment, Xyz::new(-1.0, 0.0, 0.0));
    assert_eq!(shifted.static_moments(), (-1.0, 0.0, 0.0));
    let expected_inertia = Matrix3::new([[0.0, 3.0, -4.0], [3.0, 17.0, 0.0], [-4.0, 0.0, 17.0]]);
    assert_eq!(shifted.inertia, expected_inertia);
    assert_eq!(shifted.moment_of_inertia(y_axis), 17.0);
}

#[test]
fn shifted_zero_mass_dipole_recovers_centroid_and_inertia_after_adding_third_mass() {
    let shifted_loc = Point3::new(10.0, -3.0, 4.0);
    let mut shifted = GProps::with_location(shifted_loc);
    shifted.add(&build_origin_dipole(), 1.0).unwrap();
    let third = signed_point_at(
        2.0,
        Point3::new(3.0, 0.0, 0.0),
        Point3::new(-2.0, 5.0, -1.0),
    );
    shifted.add(&third, 1.0).unwrap();
    assert_eq!(shifted.mass(), 2.0);
    assert_eq!(shifted.residual_moment, Xyz::default());
    assert_eq!(shifted.centre_of_mass(), Point3::new(2.5, 0.0, 0.0));
    assert_eq!(shifted.static_moments(), (5.0, 0.0, 0.0));
    let expected_central = Matrix3::new([[0.0, 0.0, 0.0], [0.0, 2.5, 0.0], [0.0, 0.0, 2.5]]);
    assert_eq!(shifted.matrix_of_inertia(), expected_central);
}

#[test]
fn degenerate_zero_mass_point_contributes_zero_static_moment() {
    let degenerate = GProps {
        g: Point3::new(5.0, 0.0, 0.0),
        dim: 0.0,
        ..GProps::default()
    };
    let mut empty = GProps::with_location(Point3::new(3.0, -1.0, 2.0));
    empty.add(&degenerate, 1.0).unwrap();
    assert_eq!(empty.mass(), 0.0);
    assert_eq!(empty.residual_moment, Xyz::default());
    assert_eq!(empty.static_moments(), (0.0, 0.0, 0.0));

    let mut system = GProps::new();
    system.add(&signed_x_point(2.0, 3.0), 1.0).unwrap();
    system.add(&degenerate, 1.0).unwrap();
    assert_eq!(system.mass(), 2.0);
    assert_eq!(system.centre_of_mass(), Point3::new(3.0, 0.0, 0.0));
    assert_eq!(system.static_moments(), (6.0, 0.0, 0.0));
}
