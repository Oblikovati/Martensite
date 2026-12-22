//! The base materials of an export: each pair of a name and a color once, in the order of use.
use martensite_tkernel::quantity::ColorRgba;
use std::collections::{HashMap, HashSet};

/// What a face without a color gets in a body that has colored faces.
const UNSPECIFIED: (&str, &str) = ("Unspecified", "#FFFFFFFF");

/// A `base` element; the color is `#RRGGBBAA` in sRGB.
pub(super) struct ExportMaterial {
    pub(super) name: String,
    pub(super) color: String,
}

/// The materials; `MaterialTable::default().add("steel", color)` gives the rank.
#[derive(Default)]
pub(super) struct MaterialTable {
    materials: Vec<ExportMaterial>,
    ranks: HashMap<(String, String), u32>,
    names: HashSet<String>,
}

impl MaterialTable {
    /// The rank of a material; one without a name takes that of its color; `table.add("", color)`.
    pub(super) fn add(&mut self, name: &str, color: ColorRgba) -> u32 {
        let hex = ColorRgba::to_hex(color, true);
        self.add_hex(name, &String::from_utf8_lossy(hex.as_bytes()))
    }
    /// The rank of the material of faces without one; `table.add_unspecified()`.
    pub(super) fn add_unspecified(&mut self) -> u32 {
        self.add_hex(UNSPECIFIED.0, UNSPECIFIED.1)
    }
    fn add_hex(&mut self, name: &str, color: &str) -> u32 {
        let key = (name.to_string(), color.to_string());
        if let Some(rank) = self.ranks.get(&key) {
            return *rank;
        }
        let rank = self.materials.len() as u32;
        let name = self.unique_name(if name.is_empty() { color } else { name });
        self.ranks.insert(key, rank);
        self.materials.push(ExportMaterial {
            name,
            color: color.to_string(),
        });
        rank
    }
    /// The format asks for names that are unique in the package.
    fn unique_name(&mut self, wanted: &str) -> String {
        let mut name = wanted.to_string();
        let mut copy = 2;
        while !self.names.insert(name.clone()) {
            name = format!("{wanted} [{copy}]");
            copy += 1;
        }
        name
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
    fn materials_are_shared_and_their_names_are_unique() {
        let red = ColorRgba::from_hex("#FF0000", false).unwrap();
        let clear_blue = ColorRgba::from_hex("#0000FF80", false).unwrap();
        let mut table = MaterialTable::default();
        assert_eq!(table.add("paint", red), 0);
        assert_eq!(table.add("paint", clear_blue), 1);
        assert_eq!(table.add("", red), 2);
        assert_eq!(table.add_unspecified(), 3);
        assert_eq!(table.add("paint", red), 0);
        let shown: Vec<_> = table
            .into_materials()
            .into_iter()
            .map(|material| format!("{} {}", material.name, material.color))
            .collect();
        assert_eq!(
            shown,
            [
                "paint #FF0000FF",
                "paint [2] #0000FF80",
                "#FF0000FF #FF0000FF",
                "Unspecified #FFFFFFFF"
            ]
        );
    }
}
