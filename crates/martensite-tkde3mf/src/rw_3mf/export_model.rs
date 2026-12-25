//! The content of a 3MF model to write, collected from the leaf nodes of a document.
use super::material_table::{ExportMaterial, MaterialTable};
use super::model_unit::ModelUnit;
use super::{send_warning, write_error};
use martensite_tkernel::standard::Failure;
use martensite_tkernel::tcollection::AsciiString;
use martensite_tklcaf::tdf::TdfTool;
use martensite_tkmath::toploc::Location;
use martensite_tkrwmesh::rw_mesh::{
    RwMeshBodyFace, RwMeshCoordinateSystemConverter, RwMeshWeld, RwMeshWeldedMesh,
    rw_mesh_bodies_of,
};
use martensite_tkxcaf::xcaf_prs::{XCAFPrsDocumentNode, XCAFPrsStyle};
use std::collections::HashMap;

const IDENTITY: [f64; 12] = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0];

/// An `object` with a mesh.
pub(super) struct ExportObject {
    pub(super) name: String,
    /// Closed meshes are of type `model`, others of type `surface`.
    pub(super) is_closed: bool,
    pub(super) vertices: Vec<[f64; 3]>,
    pub(super) triangles: Vec<[u32; 3]>,
    /// The material rank of each triangle, empty for an object without materials.
    pub(super) materials: Vec<u32>,
}

/// An `item` of the build: the rank of an object and its matrix, none for the identity.
pub(super) struct ExportItem {
    pub(super) object: usize,
    pub(super) transform: Option<[f64; 12]>,
}

/// A model to write.
pub(super) struct ExportModel {
    pub(super) unit: ModelUnit,
    pub(super) metadata: Vec<(&'static str, String)>,
    pub(super) materials: Vec<ExportMaterial>,
    pub(super) objects: Vec<ExportObject>,
    pub(super) items: Vec<ExportItem>,
}

/// The objects made for a product with one style.
struct StyledObjects {
    style: XCAFPrsStyle,
    objects: Vec<usize>,
}

/// Makes each product once and an item for each of its instances.
pub(super) struct ExportCollector {
    converter: RwMeshCoordinateSystemConverter,
    table: MaterialTable,
    products: HashMap<Vec<u8>, Vec<StyledObjects>>,
    objects: Vec<ExportObject>,
    items: Vec<ExportItem>,
}

/// The matrix of a location in the file: rows of the format are columns of the kernel.
fn item_transform(
    location: &Location,
    converter: &RwMeshCoordinateSystemConverter,
) -> Result<Option<[f64; 12]>, Failure> {
    if location.is_identity() {
        return Ok(None);
    }
    let mut trsf = location.transformation();
    converter.transform_transformation(&mut trsf);
    let mut matrix = [0.0; 12];
    for (index, value) in matrix.iter_mut().enumerate() {
        *value = trsf.value(index as i32 % 3 + 1, index as i32 / 3 + 1)?;
    }
    Ok(Some(matrix).filter(|matrix| *matrix != IDENTITY))
}

impl ExportCollector {
    /// An empty model in the system of the converter; `ExportCollector::new(converter)`.
    pub(super) fn new(converter: RwMeshCoordinateSystemConverter) -> Self {
        Self {
            converter,
            table: MaterialTable::default(),
            products: HashMap::new(),
            objects: Vec::new(),
            items: Vec::new(),
        }
    }
    /// Adds a leaf node of the document; `collector.add_node(&node, "part")?`.
    pub(super) fn add_node(
        &mut self,
        node: &XCAFPrsDocumentNode,
        name: &str,
    ) -> Result<(), Failure> {
        let transform = item_transform(&node.location, &self.converter)?;
        for object in self.objects_of(node, name)? {
            self.items.push(ExportItem { object, transform });
        }
        Ok(())
    }
    fn objects_of(
        &mut self,
        node: &XCAFPrsDocumentNode,
        name: &str,
    ) -> Result<Vec<usize>, Failure> {
        let mut entry = AsciiString::default();
        TdfTool::entry(&node.ref_label, &mut entry);
        let known = self.products.get(entry.as_bytes());
        let known = known.and_then(|styled| styled.iter().find(|p| p.style.is_equal(&node.style)));
        if let Some(product) = known {
            return Ok(product.objects.clone());
        }
        let objects = self.new_objects(node, name)?;
        let product = StyledObjects {
            style: node.style.clone(),
            objects: objects.clone(),
        };
        let styled = self.products.entry(entry.as_bytes().to_vec());
        styled.or_default().push(product);
        Ok(objects)
    }
    fn new_objects(
        &mut self,
        node: &XCAFPrsDocumentNode,
        name: &str,
    ) -> Result<Vec<usize>, Failure> {
        let table = &mut self.table;
        let mut ranker = |name: &str, color| table.add(name, color);
        let bodies = rw_mesh_bodies_of(&node.ref_label, &node.style, &mut ranker)?;
        let first = self.objects.len();
        for (index, faces) in bodies.iter().enumerate() {
            self.add_body(faces, body_name(name, index, bodies.len()))?;
        }
        Ok((first..self.objects.len()).collect())
    }
    fn add_body(&mut self, faces: &[RwMeshBodyFace], name: String) -> Result<(), Failure> {
        let mut weld = RwMeshWeld::new(&self.converter, write_error);
        faces.iter().try_for_each(|face| weld.add_face(face))?;
        report_unmeshed(&name, weld.unmeshed_faces(), faces.len());
        let mesh = weld.finish();
        if mesh.triangles.is_empty() {
            return Ok(());
        }
        let is_closed = mesh.is_closed();
        report_mesh(&name, &mesh, is_closed);
        let materials = self.triangle_materials(&mesh);
        self.objects.push(ExportObject {
            name,
            is_closed,
            vertices: mesh.vertices,
            triangles: mesh.triangles,
            materials,
        });
        Ok(())
    }
    /// The format needs a default material when a triangle has one, so all triangles get one.
    fn triangle_materials(&mut self, mesh: &RwMeshWeldedMesh) -> Vec<u32> {
        if mesh.materials.iter().all(Option::is_none) {
            return Vec::new();
        }
        let table = &mut self.table;
        mesh.materials
            .iter()
            .map(|material| material.unwrap_or_else(|| table.add_unspecified()))
            .collect()
    }
    /// The model, or none without a mesh; `collector.finish(unit, metadata)`.
    pub(super) fn finish(
        self,
        unit: ModelUnit,
        metadata: Vec<(&'static str, String)>,
    ) -> Option<ExportModel> {
        (!self.objects.is_empty()).then(|| ExportModel {
            unit,
            metadata,
            materials: self.table.into_materials(),
            objects: self.objects,
            items: self.items,
        })
    }
}

fn body_name(name: &str, index: usize, count: usize) -> String {
    if count == 1 {
        return name.to_string();
    }
    format!("{name} [{}]", index + 1).trim_start().to_string()
}

fn report_unmeshed(name: &str, unmeshed: usize, faces: usize) {
    if unmeshed > 0 {
        send_warning(&format!(
            "body '{name}' has {unmeshed} of {faces} faces without a triangulation; they are not written"
        ));
    }
}

fn report_mesh(name: &str, mesh: &RwMeshWeldedMesh, is_closed: bool) {
    if !is_closed {
        send_warning(&format!(
            "body '{name}' is not a closed manifold mesh; it is written with type surface"
        ));
    } else if mesh.volume() < 0.0 {
        send_warning(&format!(
            "body '{name}' is inside out, with volume {}; a printer leaves it empty",
            mesh.volume()
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::{body_name, item_transform};
    use martensite_tkmath::gp::{self, Transform3, Vector3};
    use martensite_tkmath::toploc::Location;
    use martensite_tkrwmesh::rw_mesh::RwMeshCoordinateSystemConverter;

    #[test]
    fn names_of_several_bodies_have_a_number() {
        assert_eq!(body_name("part", 0, 1), "part");
        assert_eq!(body_name("part", 1, 2), "part [2]");
        assert_eq!(body_name("", 1, 2), "[2]");
    }

    /// A quarter turn about Z takes X to Y, so the first row of the file is the image of X.
    #[test]
    fn rows_of_the_file_are_the_images_of_the_axes() {
        let mut trsf = Transform3::rotation(gp::oz(), std::f64::consts::FRAC_PI_2).unwrap();
        trsf.set_translation_part(Vector3::new(1.0, 2.0, 3.0));
        let mut converter = RwMeshCoordinateSystemConverter::new();
        converter.set_input_length_unit(1.0);
        converter.set_output_length_unit(0.001);
        let matrix = item_transform(&Location::new(trsf), &converter)
            .unwrap()
            .unwrap();
        let expected = [0.0, 1.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1e3, 2e3, 3e3];
        for (value, wanted) in matrix.iter().zip(expected) {
            assert!((value - wanted).abs() < 1e-12, "{matrix:?}");
        }
        let still = Location::new(Transform3::default());
        assert_eq!(item_transform(&still, &converter).unwrap(), None);
    }
}
