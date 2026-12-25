use super::RwGltfInternalSection;
use martensite_tkde::de::render_configuration;
use martensite_tkernel::tcollection::AsciiString;

pub(super) fn save(parameters: &RwGltfInternalSection) -> AsciiString {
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
    render_configuration(include_str!("configuration.template"), &substitutions)
        .expect("fixed glTF template has one placeholder per setting")
}
