//! The content of a 3MF model that was read, with its references resolved.
use super::invalid_file;
use super::model_unit::ModelUnit;
use martensite_tkernel::quantity::ColorRgba;
use martensite_tkernel::standard::Failure;
use std::collections::HashMap;

/// An affine placement: three rows of the linear part and the translation, for column vectors.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Placement {
    pub(super) rows: [[f64; 4]; 3],
}

/// A `base` element.
pub(super) struct ParsedMaterial {
    pub(super) name: String,
    pub(super) color: ColorRgba,
}

/// A `mesh` element whose indices are in range.
#[derive(Default)]
pub(super) struct ParsedMesh {
    pub(super) vertices: Vec<[f64; 3]>,
    pub(super) triangles: Vec<[u32; 3]>,
    /// The rank of the material of each triangle in [`ParsedModel::materials`].
    pub(super) materials: Vec<Option<u32>>,
}

/// A `component` or an `item`: an object that was defined before it, and its placement.
pub(super) struct ObjectReference {
    pub(super) object: u32,
    pub(super) placement: Placement,
}

/// What an object is made of.
pub(super) enum ObjectContent {
    Mesh(ParsedMesh),
    Components(Vec<ObjectReference>),
}

/// An `object` element.
pub(super) struct ParsedObject {
    pub(super) name: String,
    pub(super) content: ObjectContent,
    /// The levels of components below this object, itself included.
    pub(super) depth: usize,
    /// The meshes that one placement of this object makes.
    pub(super) meshes: usize,
}

/// A `model` element.
#[derive(Default)]
pub(super) struct ParsedModel {
    pub(super) unit: ModelUnit,
    pub(super) metadata: Vec<(String, String)>,
    pub(super) materials: Vec<ParsedMaterial>,
    pub(super) objects: HashMap<u32, ParsedObject>,
    pub(super) items: Vec<ObjectReference>,
    /// Properties of extensions, such as color groups, that were left out.
    pub(super) has_unknown_properties: bool,
}

impl Placement {
    pub(super) const IDENTITY: Self = Self {
        rows: [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
        ],
    };
    /// The placement of a `transform` attribute; `Placement::parse("1 0 0 0 1 0 0 0 1 5 0 0")?`.
    pub(super) fn parse(text: &str) -> Result<Self, Failure> {
        let bad = || invalid_file(&format!("transform=\"{text}\"; expected 12 finite numbers"));
        let mut placement = Self::IDENTITY;
        let mut words = text.split_whitespace();
        for column in 0..4 {
            for row in 0..3 {
                let value = words.next().and_then(|word| word.parse::<f64>().ok());
                placement.rows[row][column] = value.filter(|v| v.is_finite()).ok_or_else(bad)?;
            }
        }
        if words.next().is_some() {
            return Err(bad());
        }
        Ok(placement)
    }
    /// The image of a point; `placement.apply([1.0, 0.0, 0.0])`.
    pub(super) fn apply(&self, point: [f64; 3]) -> [f64; 3] {
        self.rows
            .map(|row| row[0] * point[0] + row[1] * point[1] + row[2] * point[2] + row[3])
    }
    /// The placement that applies `inner` first; `outer.after(&inner)`.
    pub(super) fn after(&self, inner: &Self) -> Self {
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
    pub(super) fn determinant(&self) -> f64 {
        let [a, b, c] = &self.rows;
        a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
            + a[2] * (b[0] * c[1] - b[1] * c[0])
    }
}

#[cfg(test)]
mod tests {
    use super::Placement;

    #[test]
    fn the_last_three_numbers_are_the_translation() {
        let placement = Placement::parse(" 0 1 0  -1 0 0 0 0 1 5 6 7 ").unwrap();
        assert_eq!(placement.apply([1.0, 0.0, 0.0]), [5.0, 7.0, 7.0]);
        assert_eq!(placement.determinant(), 1.0);
    }

    #[test]
    fn a_composition_applies_the_inner_placement_first() {
        let double = Placement::parse("2 0 0 0 2 0 0 0 -2 0 0 0").unwrap();
        let shift = Placement::parse("1 0 0 0 1 0 0 0 1 1 2 3").unwrap();
        let both = double.after(&shift);
        assert_eq!(both.apply([1.0, 1.0, 1.0]), [4.0, 6.0, -8.0]);
        assert_eq!(both.determinant(), -8.0);
        assert_eq!(Placement::IDENTITY.after(&shift), shift);
    }

    #[test]
    fn bad_matrices_are_refused() {
        for text in [
            "",
            "1 0 0",
            "1 0 0 0 1 0 0 0 1 0 0 nan",
            "1 0 0 0 1 0 0 0 1 0 0 0 0",
        ] {
            assert!(Placement::parse(text).is_err(), "{text}");
        }
    }
}
