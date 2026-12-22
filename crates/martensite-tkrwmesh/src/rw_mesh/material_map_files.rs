//! The texture files of a material map.
use super::RwMeshMaterialMapBase;
use martensite_tkernel::message::Message;
use martensite_tkernel::osd::{
    CadPath, FileSystem, create_file_writer, default_file_system, read_file_bytes,
};
use martensite_tkernel::standard::Handle;
use martensite_tkernel::tcollection::AsciiString;
use martensite_tkservice::image::{ImageTextureMembers as _, ImageTextureSource};
use std::io::Write;

fn text_of(value: &AsciiString) -> String {
    String::from_utf8_lossy(value.as_bytes()).into_owned()
}

fn send_fail(text: &str) {
    Message::send_fail_text(&AsciiString::new(text));
}

fn concatenated(parts: &[&[u8]]) -> AsciiString {
    AsciiString::from_raw(&parts.concat())
}

/// Creates a file and lets `fill` write it; a failure is reported.
fn write_file(
    files: &dyn FileSystem,
    target: &AsciiString,
    fill: impl FnOnce(&mut dyn Write) -> bool,
) -> bool {
    let Some(mut output) = create_file_writer(files, target) else {
        send_fail(&format!("Failed to create file '{}'", text_of(target)));
        return false;
    };
    if !fill(&mut output) || output.flush().is_err() {
        send_fail(&format!("Failed to write file '{}'", text_of(target)));
        return false;
    }
    true
}

/// Copies a file; the same path counts as copied and a missing source is reported. The source can
/// be a file of the application rather than of the export, so the default file system has it too.
fn copy_file_to(files: &dyn FileSystem, source: &AsciiString, target: &AsciiString) -> bool {
    if source.is_empty() || target.is_empty() {
        return false;
    }
    if source == target {
        return true;
    }
    let content =
        read_file_bytes(files, source).or_else(|| read_file_bytes(&*default_file_system(), source));
    let Some(content) = content else {
        send_fail(&format!(
            "Failed to copy file - source file '{}' does not exist",
            text_of(source)
        ));
        return false;
    };
    write_file(files, target, |output| output.write_all(&content).is_ok())
}

/// Makes the texture folder; a failure falls back to the model's folder and still answers true.
pub(super) fn create_texture_folder(
    base: &mut RwMeshMaterialMapBase,
    files: &dyn FileSystem,
) -> bool {
    if !base.tex_folder.is_empty() {
        return true;
    }
    base.tex_folder_short = concatenated(&[base.short_file_name_base.as_bytes(), b"_textures/"]);
    base.tex_folder = concatenated(&[
        base.folder.as_bytes(),
        b"/",
        base.tex_folder_short.as_bytes(),
    ]);
    if files.has_folder(&base.tex_folder) {
        return true;
    }
    if !files.has_folder(&base.folder) {
        send_fail(&format!(
            "Failed to create textures folder '{}'",
            text_of(&base.folder)
        ));
        return false;
    }
    if !files.create_folder(&base.tex_folder) {
        let folder = text_of(&base.tex_folder);
        send_fail(&format!("Failed to create textures folder '{folder}'"));
        base.tex_folder = base.folder.clone();
        base.tex_folder_short = AsciiString::default();
    }
    true
}

/// Copies a file texture under its own name, or writes an embedded one under the key.
pub(super) fn copy_texture(
    base: &RwMeshMaterialMapBase,
    files: &dyn FileSystem,
    result: &mut AsciiString,
    texture: &Handle<dyn ImageTextureSource>,
    key: &AsciiString,
) -> bool {
    let Some(source) = texture.get() else {
        return false;
    };
    let path = source.file_path();
    if !path.is_empty() && source.file_offset() <= 0 && source.file_length() <= 0 {
        let (_, file_name) = CadPath::folder_and_file_from_path(path.as_bytes());
        let target = concatenated(&[base.tex_folder.as_bytes(), file_name.as_bytes()]);
        *result = concatenated(&[base.tex_folder_short.as_bytes(), file_name.as_bytes()]);
        return copy_file_to(files, &path, &target);
    }
    let mut extension = source.probe_image_file_format();
    if extension.is_empty() {
        extension = AsciiString::new("bin");
    }
    let file_name = concatenated(&[key.as_bytes(), b".", extension.as_bytes()]);
    let target = concatenated(&[base.tex_folder.as_bytes(), file_name.as_bytes()]);
    *result = concatenated(&[base.tex_folder_short.as_bytes(), file_name.as_bytes()]);
    write_file(files, &target, |mut output| {
        source.write_image_stream(&mut output, &target)
    })
}
