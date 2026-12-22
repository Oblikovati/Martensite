//! The bodies of a document label: the faces of each solid, of each other shell, and the rest.
use super::material_table::MaterialTable;
use martensite_tkbrep::topexp::Explorer;
use martensite_tkbrep::topods::{self, Face, Shape};
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg3d::top_abs::ShapeEnum;
use martensite_tklcaf::tdf::TdfLabel;
use martensite_tkmath::toploc::Location;
use martensite_tkrwmesh::rw_mesh::RwMeshShapeIteratorBase;
use martensite_tkxcaf::xcaf_doc::XCAFDocVisMaterial;
use martensite_tkxcaf::xcaf_prs::XCAFPrsStyle;

/// A face and the rank of its material.
pub(super) struct BodyFace {
    pub(super) face: Face,
    pub(super) material: Option<u32>,
}

/// Gives the faces of a label their materials.
struct FacePainter<'t> {
    styles: RwMeshShapeIteratorBase,
    table: &'t mut MaterialTable,
}

/// The name of the material of a style, empty for a plain color.
fn material_name(style: &XCAFPrsStyle) -> String {
    let material = style.material();
    let name = material.get().map(XCAFDocVisMaterial::raw_name);
    let name = name.as_ref().and_then(Handle::get);
    name.map(|text| String::from_utf8_lossy(text.string().as_bytes()).into_owned())
        .unwrap_or_default()
}

impl FacePainter<'_> {
    fn painted(&mut self, shape: &Shape) -> Result<BodyFace, Failure> {
        self.styles.init_shape(shape);
        let (name, color) = (material_name(&self.styles.style), self.styles.color);
        let has_color = self.styles.has_color;
        Ok(BodyFace {
            face: topods::face(shape)?,
            material: has_color.then(|| self.table.add(&name, color)),
        })
    }
    fn faces_of(&mut self, shape: &Shape, avoid: ShapeEnum) -> Result<Vec<BodyFace>, Failure> {
        let mut faces = Vec::new();
        let mut explorer = Explorer::new(shape, ShapeEnum::Face, avoid)?;
        while explorer.more() {
            faces.push(self.painted(explorer.current())?);
            explorer.next()?;
        }
        Ok(faces)
    }
    /// The faces of each solid or shell of a shape.
    fn bodies(
        &mut self,
        shape: &Shape,
        kind: ShapeEnum,
        avoid: ShapeEnum,
    ) -> Result<Vec<Vec<BodyFace>>, Failure> {
        let mut bodies = Vec::new();
        let mut explorer = Explorer::new(shape, kind, avoid)?;
        while explorer.more() {
            bodies.push(self.faces_of(explorer.current(), ShapeEnum::Shape)?);
            explorer.next()?;
        }
        Ok(bodies)
    }
}

/// The bodies of the shape of a label, in its own system; materials are added to the table;
/// `bodies_of(&label, &style, &mut table)?`.
pub(super) fn bodies_of(
    label: &TdfLabel,
    style: &XCAFPrsStyle,
    table: &mut MaterialTable,
) -> Result<Vec<Vec<BodyFace>>, Failure> {
    let place = Location::default();
    let (face, any) = (ShapeEnum::Face, ShapeEnum::Shape);
    let styles = RwMeshShapeIteratorBase::with_label(label, &place, face, any, true, style)?;
    let shape = styles.iter.explored_shape().clone();
    if shape.is_null() {
        return Ok(Vec::new());
    }
    let mut painter = FacePainter { styles, table };
    let mut bodies = painter.bodies(&shape, ShapeEnum::Solid, any)?;
    bodies.extend(painter.bodies(&shape, ShapeEnum::Shell, ShapeEnum::Solid)?);
    bodies.push(painter.faces_of(&shape, ShapeEnum::Shell)?);
    bodies.retain(|faces| !faces.is_empty());
    Ok(bodies)
}
