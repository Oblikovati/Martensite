// SPDX-License-Identifier: GPL-2.0-only
//! The plane, area centroid and flatness of a closed section polygon (#697).
use super::loft_vector::{difference, shifted};
use martensite_tkmath::gp::{Point3, Vector3};

/// The plane of a closed section: Newell normal oriented by the walk direction.
#[derive(Clone, Copy, Debug)]
pub(super) struct SectionPlane {
    /// Area centroid of the polygon.
    pub(super) centroid: Point3,
    /// Unit normal; the walk turns counter-clockwise about it.
    pub(super) normal: Vector3,
    /// Enclosed area.
    pub(super) area: f64,
    /// Largest distance of a polygon point from the plane.
    pub(super) flatness: f64,
}

impl SectionPlane {
    /// The plane of the closed polygon `points` (the closing point not repeated);
    /// `None` when the polygon encloses no area.
    pub(super) fn from_polygon(points: &[Point3]) -> Option<Self> {
        let mean = mean_point(points)?;
        let newell = newell_vector(points, mean);
        let area = 0.5 * newell.magnitude();
        let normal = newell.normalized().ok()?;
        let centroid = area_centroid(points, mean, normal, area);
        let flatness = points
            .iter()
            .map(|p| difference(*p, centroid).dot(normal).abs())
            .fold(0.0, f64::max);
        Some(Self {
            centroid,
            normal,
            area,
            flatness,
        })
    }

    /// The same plane walked the other way: the normal flips.
    pub(super) fn reversed(self) -> Self {
        Self {
            normal: self.normal.reversed(),
            ..self
        }
    }
}

/// The arithmetic mean of `points`.
fn mean_point(points: &[Point3]) -> Option<Point3> {
    if points.is_empty() {
        return None;
    }
    let weight = 1.0 / points.len() as f64;
    let terms: Vec<(f64, Point3)> = points.iter().map(|p| (weight, *p)).collect();
    Some(super::loft_vector::affine_combination(&terms))
}

/// Twice the vector area of the polygon, from the fan about `mean`.
fn newell_vector(points: &[Point3], mean: Point3) -> Vector3 {
    let mut sum = Vector3::new(0.0, 0.0, 0.0);
    for (index, point) in points.iter().enumerate() {
        let next = points[(index + 1) % points.len()];
        let cross = difference(*point, mean).crossed(difference(next, mean));
        sum = Vector3::new(
            sum.x() + cross.x(),
            sum.y() + cross.y(),
            sum.z() + cross.z(),
        );
    }
    sum
}

/// The area centroid: the fan triangles about `mean` weighted by signed area.
fn area_centroid(points: &[Point3], mean: Point3, normal: Vector3, area: f64) -> Point3 {
    let mut moment = Vector3::new(0.0, 0.0, 0.0);
    for (index, point) in points.iter().enumerate() {
        let next = points[(index + 1) % points.len()];
        let (a, b) = (difference(*point, mean), difference(next, mean));
        let weight = 0.5 * a.crossed(b).dot(normal) / 3.0;
        moment = Vector3::new(
            moment.x() + weight * (a.x() + b.x()),
            moment.y() + weight * (a.y() + b.y()),
            moment.z() + weight * (a.z() + b.z()),
        );
    }
    shifted(mean, moment, 1.0 / area)
}

#[cfg(test)]
mod section_plane_tests {
    use super::*;

    #[test]
    fn an_offset_rectangle_has_its_centre_area_and_up_normal() {
        let points = [
            Point3::new(1.0, 0.0, 2.0),
            Point3::new(5.0, 0.0, 2.0),
            Point3::new(5.0, 2.0, 2.0),
            Point3::new(1.0, 2.0, 2.0),
        ];
        let plane = SectionPlane::from_polygon(&points).unwrap();
        assert!((plane.area - 8.0).abs() < 1e-12);
        assert!(plane.centroid.distance(&Point3::new(3.0, 1.0, 2.0)) < 1e-12);
        assert!((plane.normal.z() - 1.0).abs() < 1e-12);
        assert!(plane.flatness < 1e-12);
        assert!(plane.reversed().normal.z() < 0.0);
    }

    #[test]
    fn a_degenerate_polygon_has_no_plane() {
        let points = [Point3::new(0.0, 0.0, 0.0), Point3::new(1.0, 0.0, 0.0)];
        assert!(SectionPlane::from_polygon(&points).is_none());
    }
}
