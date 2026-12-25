//! The materials of an export: each pair of a name and a color once, in the order of use.
use martensite_tkernel::quantity::{ColorRgba, ColorSpace};
use std::collections::HashMap;

/// A material of the file: its name and its base color in linear RGB with alpha.
#[derive(Debug, PartialEq)]
pub(super) struct ExportMaterial {
    pub(super) name: String,
    pub(super) base_color: [f32; 4],
}

/// The materials; `MaterialTable::default().add("steel", color)` gives the rank.
#[derive(Default)]
pub(super) struct MaterialTable {
    materials: Vec<ExportMaterial>,
    ranks: HashMap<(String, [u32; 4]), u32>,
}

/// The factor of the format is linear, as the colors of the kernel are.
fn linear_rgba(color: ColorRgba) -> [f32; 4] {
    let [red, green, blue] = color.rgb().values(ColorSpace::Rgb);
    [red as f32, green as f32, blue as f32, color.alpha()]
}

impl MaterialTable {
    /// The rank of a material; `table.add("paint", color)`.
    pub(super) fn add(&mut self, name: &str, color: ColorRgba) -> u32 {
        let base_color = linear_rgba(color);
        let key = (name.to_string(), base_color.map(f32::to_bits));
        let next = self.materials.len() as u32;
        let rank = *self.ranks.entry(key).or_insert(next);
        if rank == next {
            self.materials.push(ExportMaterial {
                name: name.to_string(),
                base_color,
            });
        }
        rank
    }
    /// The materials by rank; `table.into_materials()`.
    pub(super) fn into_materials(self) -> Vec<ExportMaterial> {
        self.materials
    }
}

#[cfg(test)]
mod tests {
    use super::MaterialTable;
    use martensite_tkernel::quantity::ColorRgba;

    #[test]
    fn materials_are_shared_by_name_and_color() {
        let red = ColorRgba::new(1.0, 0.0, 0.0, 1.0).unwrap();
        let clear_blue = ColorRgba::new(0.0, 0.0, 1.0, 0.5).unwrap();
        let mut table = MaterialTable::default();
        assert_eq!(table.add("paint", red), 0);
        assert_eq!(table.add("paint", clear_blue), 1);
        assert_eq!(table.add("", red), 2);
        assert_eq!(table.add("paint", red), 0);
        let materials = table.into_materials();
        assert_eq!(materials.len(), 3);
        assert_eq!(materials[1].base_color, [0.0, 0.0, 1.0, 0.5]);
        assert_eq!(materials[2].name, "");
    }
}
