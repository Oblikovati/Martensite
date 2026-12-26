//! An affine placement of mesh formats, for column vectors.
//!
//! Moved here from the 3MF reader so that the 3MF and glTF readers compose and apply node
//! matrices the same way (#696).

use super::RwMeshCoordinateSystemConverter;
use martensite_tkmath::gp::Transform3;
use martensite_tkmath::toploc::Location;

/// An affine placement: three rows of the linear part and the translation, for column vectors.
///
/// ```
/// use martensite_tkrwmesh::rw_mesh::RwMeshPlacement;
/// let shift = RwMeshPlacement { rows: [[1.0, 0.0, 0.0, 5.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]] };
/// assert_eq!(shift.after(&RwMeshPlacement::IDENTITY).apply([1.0, 0.0, 0.0]), [6.0, 0.0, 0.0]);
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RwMeshPlacement {
    /// The rows of the matrix; the last column is the translation.
    pub rows: [[f64; 4]; 3],
}

impl RwMeshPlacement {
    /// The placement that moves nothing.
    pub const IDENTITY: Self = Self {
        rows: [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
        ],
    };
    /// The image of a point; `placement.apply([1.0, 0.0, 0.0])`.
    pub fn apply(&self, point: [f64; 3]) -> [f64; 3] {
        self.rows
            .map(|row| row[0] * point[0] + row[1] * point[1] + row[2] * point[2] + row[3])
    }
    /// The placement that applies `inner` first; `outer.after(&inner)`.
    pub fn after(&self, inner: &Self) -> Self {
        let mut rows = [[0.0; 4]; 3];
        for (row, outer) in rows.iter_mut().zip(&self.rows) {
            for (column, value) in row.iter_mut().enumerate() {
                *value = (0..3).map(|k| outer[k] * inner.rows[k][column]).sum();
            }
            row[3] += outer[3];
        }
        Self { rows }
    }
    /// The volume factor, negative for a mirror; `placement.determinant()`.
    pub fn determinant(&self) -> f64 {
        let [a, b, c] = &self.rows;
        a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
            + a[2] * (b[0] * c[1] - b[1] * c[0])
    }
}

impl RwMeshPlacement {
    /// A rigid motion as a location in the target system, so that placements share their shape;
    /// none for a scale, a shear or a mirror, which the reader bakes into the nodes. The kernel
    /// test refuses them and does not change the numbers; `placement.rigid_location(&converter)`.
    pub fn rigid_location(&self, converter: &RwMeshCoordinateSystemConverter) -> Option<Location> {
        if *self == Self::IDENTITY {
            return Some(Location::default());
        }
        if self.determinant() < 0.0 {
            return None;
        }
        let mut trsf = Transform3::from_stored_rigid_coefficients(self.rows).ok()?;
        converter.transform_transformation(&mut trsf);
        Some(Location::new(trsf))
    }
}

#[cfg(test)]
mod tests {
    use super::RwMeshPlacement;

    const SHIFT: RwMeshPlacement = RwMeshPlacement {
        rows: [
            [1.0, 0.0, 0.0, 1.0],
            [0.0, 1.0, 0.0, 2.0],
            [0.0, 0.0, 1.0, 3.0],
        ],
    };

    #[test]
    fn a_composition_applies_the_inner_placement_first() {
        let double = RwMeshPlacement {
            rows: [
                [2.0, 0.0, 0.0, 0.0],
                [0.0, 2.0, 0.0, 0.0],
                [0.0, 0.0, -2.0, 0.0],
            ],
        };
        let both = double.after(&SHIFT);
        assert_eq!(both.apply([1.0, 1.0, 1.0]), [4.0, 6.0, -8.0]);
        assert_eq!(both.determinant(), -8.0);
        assert_eq!(RwMeshPlacement::IDENTITY.after(&SHIFT), SHIFT);
    }

    #[test]
    fn only_rigid_placements_have_a_location() {
        let converter = super::RwMeshCoordinateSystemConverter::new();
        assert!(
            RwMeshPlacement::IDENTITY
                .rigid_location(&converter)
                .is_some()
        );
        let location = SHIFT.rigid_location(&converter).unwrap();
        let moved = location.transformation().translation_part();
        assert_eq!([moved.x(), moved.y(), moved.z()], [1.0, 2.0, 3.0]);
        let mut scaled = SHIFT;
        scaled.rows[0][0] = 2.0;
        assert!(scaled.rigid_location(&converter).is_none());
        let mut mirrored = SHIFT;
        mirrored.rows[2][2] = -1.0;
        assert!(mirrored.rigid_location(&converter).is_none());
    }
}
