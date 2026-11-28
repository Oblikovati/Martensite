//! Translate the prepared reference GLSL with naga and keep what `martensiteLitColor` reaches.
use super::super::error::{BuildError, BuildResult};
use super::BINDINGS;
use naga::front::glsl::{Frontend, Options};
use naga::valid::{Capabilities, ValidationFlags, Validator};

/// Parse, prune, rebind and write WGSL; example: `translate(&prepared)?`.
pub(super) fn translate(glsl: &str) -> BuildResult<String> {
    let options = Options::from(naga::ShaderStage::Fragment);
    let mut module = Frontend::default()
        .parse(&options, glsl)
        .map_err(|errors| failure("parse", errors.emit_to_string(glsl)))?;
    // The wrapper entry point roots the trace; once traced, only its callees are kept.
    naga::compact::compact(&mut module, naga::compact::KeepUnused::No);
    module.entry_points.clear();
    rebind(&mut module)?;
    let info = Validator::new(ValidationFlags::all(), Capabilities::default())
        .validate(&module)
        .map_err(|error| failure("validate", format!("{error:?}")))?;
    let raw =
        naga::back::wgsl::write_string(&module, &info, naga::back::wgsl::WriterFlags::empty())
            .map_err(|error| failure("write", error.to_string()))?;
    let cleaned: String = raw
        .trim_end_matches('\n')
        .lines()
        .map(|line| format!("{}\n", line.trim_end()))
        .collect();
    Ok(cleaned)
}

fn rebind(module: &mut naga::Module) -> BuildResult<()> {
    for (_, global) in module.global_variables.iter_mut() {
        let Some(binding) = global.binding.as_mut() else {
            continue;
        };
        let (group, slot) = webgpu_binding(binding.group, binding.binding).ok_or_else(|| {
            failure(
                "rebind",
                format!(
                    "Vulkan binding (set {}, binding {}) of {:?} has no WebGPU group",
                    binding.group, binding.binding, global.name
                ),
            )
        })?;
        binding.group = group;
        binding.binding = slot;
    }
    Ok(())
}

/// The WebGPU `(group, binding)` of a Vulkan `(set, binding)`; example: `webgpu_binding(4, 0)`.
pub(super) fn webgpu_binding(set: u32, binding: u32) -> Option<(u32, u32)> {
    BINDINGS
        .iter()
        .find(|(vulkan, _)| *vulkan == (set, binding))
        .map(|(_, webgpu)| *webgpu)
}

fn failure(stage: &str, detail: String) -> BuildError {
    BuildError::LintFailed(format!(
        "WebGPU lighting generation ({stage}): {detail}; expected the reference GLSL to translate"
    ))
}
