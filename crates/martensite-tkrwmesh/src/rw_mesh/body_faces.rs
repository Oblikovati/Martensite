//! The bodies of a document label: the faces of each solid, of each other shell, and the rest.
//!
//! Moved here from the 3MF writer so that every mesh writer cuts a product into the same bodies
//! (#696).
use super::RwMeshShapeIteratorBase;
use martensite_tkbrep::topexp::Explorer;
use martensite_tkbrep::topods::{self, Face, Shape};
use martensite_tkernel::quantity::ColorRgba;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg3d::top_abs::ShapeEnum;
use martensite_tklcaf::tdf::TdfLabel;
use martensite_tkmath::toploc::Location;
use martensite_tkxcaf::xcaf_doc::XCAFDocVisMaterial;
use martensite_tkxcaf::xcaf_prs::XCAFPrsStyle;

/// A face of a body and the rank of its material, which the writer gives to colored faces.
pub struct RwMeshBodyFace {
    /// The face, placed in the system of its product.
    pub face: Face,
    /// The rank that the writer gave to the name and the color of the face, none without a color.
    pub material: Option<u32>,
}

/// Ranks the material of a colored face from its material name (empty for a plain color) and its
/// color; `|name, color| table.add(name, color)`.
pub type RwMeshMaterialRanker<'r> = dyn FnMut(&str, ColorRgba) -> u32 + 'r;

/// Gives the faces of a label their materials.
struct FacePainter<'t, 'r> {
    styles: RwMeshShapeIteratorBase,
    ranker: &'t mut RwMeshMaterialRanker<'r>,
}

/// The name of the material of a style, empty for a plain color.
fn material_name(style: &XCAFPrsStyle) -> String {
    let material = style.material();
    let name = material.get().map(XCAFDocVisMaterial::raw_name);
    let name = name.as_ref().and_then(Handle::get);
    name.map(|text| String::from_utf8_lossy(text.string().as_bytes()).into_owned())
        .unwrap_or_default()
}

impl FacePainter<'_, '_> {
    fn painted(&mut self, shape: &Shape) -> Result<RwMeshBodyFace, Failure> {
        self.styles.init_shape(shape);
        let (name, color) = (material_name(&self.styles.style), self.styles.color);
        let has_color = self.styles.has_color;
        Ok(RwMeshBodyFace {
            face: topods::face(shape)?,
            material: has_color.then(|| (self.ranker)(&name, color)),
        })
    }
    fn faces_of(
        &mut self,
        shape: &Shape,
        avoid: ShapeEnum,
    ) -> Result<Vec<RwMeshBodyFace>, Failure> {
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
    ) -> Result<Vec<Vec<RwMeshBodyFace>>, Failure> {
        let mut bodies = Vec::new();
        let mut explorer = Explorer::new(shape, kind, avoid)?;
        while explorer.more() {
            bodies.push(self.faces_of(explorer.current(), ShapeEnum::Shape)?);
            explorer.next()?;
        }
        Ok(bodies)
    }
}

/// The bodies of the shape of a label, in its own system: each solid, each shell outside a solid,
/// and the remaining faces. The ranker gives each colored face its material.
///
/// ```
/// use martensite_tklcaf::tdf::TdfLabel;
/// use martensite_tkrwmesh::rw_mesh::rw_mesh_bodies_of;
/// use martensite_tkxcaf::xcaf_prs::XCAFPrsStyle;
/// let bodies = rw_mesh_bodies_of(&TdfLabel::default(), &XCAFPrsStyle::default(), &mut |_, _| 0);
/// assert!(bodies.map_or(true, |bodies| bodies.is_empty()), "a null label has no body");
/// ```
pub fn rw_mesh_bodies_of(
    label: &TdfLabel,
    style: &XCAFPrsStyle,
    ranker: &mut RwMeshMaterialRanker<'_>,
) -> Result<Vec<Vec<RwMeshBodyFace>>, Failure> {
    let place = Location::default();
    let (face, any) = (ShapeEnum::Face, ShapeEnum::Shape);
    let styles = RwMeshShapeIteratorBase::with_label(label, &place, face, any, true, style)?;
    let shape = styles.iter.explored_shape().clone();
    if shape.is_null() {
        return Ok(Vec::new());
    }
    let mut painter = FacePainter { styles, ranker };
    let mut bodies = painter.bodies(&shape, ShapeEnum::Solid, any)?;
    bodies.extend(painter.bodies(&shape, ShapeEnum::Shell, ShapeEnum::Solid)?);
    bodies.push(painter.faces_of(&shape, ShapeEnum::Shell)?);
    bodies.retain(|faces| !faces.is_empty());
    Ok(bodies)
}
