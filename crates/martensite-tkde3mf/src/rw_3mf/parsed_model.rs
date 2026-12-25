//! The content of a 3MF model that was read, with its references resolved.
use super::invalid_file;
use super::model_unit::ModelUnit;
use martensite_tkernel::quantity::ColorRgba;
use martensite_tkernel::standard::Failure;
use std::collections::HashMap;

/// The placement of the mesh formats, shared with the glTF reader.
pub(super) use martensite_tkrwmesh::rw_mesh::RwMeshPlacement as Placement;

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

/// The placement of a `transform` attribute; `parse_placement("1 0 0 0 1 0 0 0 1 5 0 0")?`.
pub(super) fn parse_placement(text: &str) -> Result<Placement, Failure> {
    let bad = || invalid_file(&format!("transform=\"{text}\"; expected 12 finite numbers"));
    let mut placement = Placement::IDENTITY;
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

#[cfg(test)]
mod tests {
    use super::parse_placement;

    #[test]
    fn the_last_three_numbers_are_the_translation() {
        let placement = parse_placement(" 0 1 0  -1 0 0 0 0 1 5 6 7 ").unwrap();
        assert_eq!(placement.apply([1.0, 0.0, 0.0]), [5.0, 7.0, 7.0]);
        assert_eq!(placement.determinant(), 1.0);
    }

    #[test]
    fn bad_matrices_are_refused() {
        for text in [
            "",
            "1 0 0",
            "1 0 0 0 1 0 0 0 1 0 0 nan",
            "1 0 0 0 1 0 0 0 1 0 0 0 0",
        ] {
            assert!(parse_placement(text).is_err(), "{text}");
        }
    }
}
