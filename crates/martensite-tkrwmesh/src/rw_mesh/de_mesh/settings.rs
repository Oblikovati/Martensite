//! The settings of a mesh format provider: one section, its load from and save to resources.
use super::RwMeshDeFormat;
use crate::rw_mesh::RwMeshCoordinateSystem;
use martensite_tkde::de::{DeConfigurationContext, DeConfigurationNodeBase, render_configuration};
use martensite_tkernel::ncollection::List;
use martensite_tkernel::standard::SharedState;
use martensite_tkernel::tcollection::AsciiString;

/// Values controlling the transfers of a mesh format; `RwMeshDeSection::default()`.
///
/// The format defines the unit and the system of its files, so neither is a setting.
#[derive(Clone, Debug, PartialEq)]
pub struct RwMeshDeSection {
    /// The coordinate system of the document.
    pub system_cs: RwMeshCoordinateSystem,
    /// The prefix of the names given to roots without one.
    pub read_root_prefix: AsciiString,
    /// The memory limit of a read in MiB, -1 for none.
    pub read_memory_limit_mib: i32,
    /// The comment of a written file.
    pub write_comment: AsciiString,
    /// The author of a written file.
    pub write_author: AsciiString,
}

impl Default for RwMeshDeSection {
    fn default() -> Self {
        Self {
            system_cs: RwMeshCoordinateSystem::Z_UP,
            read_root_prefix: AsciiString::default(),
            read_memory_limit_mib: -1,
            write_comment: AsciiString::default(),
            write_author: AsciiString::default(),
        }
    }
}

/// The state of a configuration node of a mesh format: the framework base and the section.
///
/// ```
/// use martensite_tkrwmesh::rw_mesh::de_mesh::RwMeshDeSettings;
/// let settings = RwMeshDeSettings::default();
/// assert_eq!(settings.internal_parameters.snapshot().read_memory_limit_mib, -1);
/// ```
#[derive(Default)]
pub struct RwMeshDeSettings {
    base: DeConfigurationNodeBase,
    /// Mutable transfer parameters.
    pub internal_parameters: SharedState<RwMeshDeSection>,
}

/// The settings text of a format; the markers of the template are not placeholders of the
/// framework, which wants each of those once.
fn template_of<F: RwMeshDeFormat>() -> String {
    include_str!("configuration.template")
        .replace("@NAME@", F::NAME)
        .replace("@FORMAT@", F::FORMAT)
        .replace("@SYSTEM_NOTE@", F::SYSTEM_NOTE)
}

impl RwMeshDeSettings {
    /// Copies settings into independent state; `RwMeshDeSettings::copied_from(&settings)`.
    pub fn copied_from(source: &Self) -> Self {
        Self {
            base: source.base.copied_state(),
            internal_parameters: SharedState::new(source.internal_parameters.snapshot()),
        }
    }
    /// The enabled state and global units; `settings.configuration_node_base().is_enabled()`.
    pub fn configuration_node_base(&self) -> &DeConfigurationNodeBase {
        &self.base
    }
    /// Updates the values that the resource defines in the scope of a format;
    /// `settings.load::<Format>(&context)`.
    pub fn load<F: RwMeshDeFormat>(&self, context: &DeConfigurationContext) -> bool {
        let scope = format!("provider.{}.Martensite", F::FORMAT);
        let mut parameters = self.internal_parameters.write();
        let system = context.integer_val("system.cs", parameters.system_cs.as_raw(), &scope);
        parameters.system_cs = RwMeshCoordinateSystem::from_raw(system % 2);
        parameters.read_root_prefix =
            context.string_val("read.root.prefix", &parameters.read_root_prefix, &scope);
        let limit = parameters.read_memory_limit_mib;
        parameters.read_memory_limit_mib =
            context.integer_val("read.memory.limit.mib", limit, &scope);
        parameters.write_comment =
            context.string_val("write.comment", &parameters.write_comment, &scope);
        parameters.write_author =
            context.string_val("write.author", &parameters.write_author, &scope);
        true
    }
    /// The complete commented resource of a format; `settings.save::<Format>()`.
    pub fn save<F: RwMeshDeFormat>(&self) -> AsciiString {
        let parameters = self.internal_parameters.snapshot();
        let substitutions = [
            (
                "SystemCS",
                AsciiString::from_integer(parameters.system_cs.as_raw()),
            ),
            ("ReadRootPrefix", parameters.read_root_prefix.clone()),
            (
                "ReadMemoryLimitMiB",
                AsciiString::from_integer(parameters.read_memory_limit_mib),
            ),
            ("WriteComment", parameters.write_comment.clone()),
            ("WriteAuthor", parameters.write_author.clone()),
        ];
        render_configuration(&template_of::<F>(), &substitutions)
            .expect("fixed mesh format template has one placeholder per setting")
    }
    /// The suffixes of a format; `RwMeshDeSettings::extensions::<Format>()`.
    pub fn extensions<F: RwMeshDeFormat>() -> List<AsciiString> {
        let mut extensions = List::default();
        for suffix in F::EXTENSIONS {
            extensions.append((*suffix).into());
        }
        extensions
    }
}
