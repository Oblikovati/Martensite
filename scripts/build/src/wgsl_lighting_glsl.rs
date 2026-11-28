//! Mechanical source changes that let naga's GLSL front end read the reference shader.
//! Each change keeps the evaluated values: they rename resources, never alter arithmetic.
use super::super::error::{BuildError, BuildResult};

/// The driver's light limit (`Graphic3dShaderProgram::THE_MAX_LIGHTS_DEFAULT`, `MaxNbLights`).
pub(crate) const MAX_LIGHTS: usize = 8;

/// The reference's runtime arrays and the bounded length each gets: the light records, and the
/// PBR tail of five vec4 per light followed by two sixteen-vec4 OpenPBR material records.
const BOUNDED_ARRAYS: &[(&str, usize)] = &[
    ("RenderLight sources[];", MAX_LIGHTS),
    ("vec4 tail[];", MAX_LIGHTS * 5 + 2 * 16),
    // One light-space matrix per shadow-casting light.
    ("mat4 matrices[];", MAX_LIGHTS),
];

/// The combined sampler types the reference declares, with their texture and sampler parts.
const COMBINED: &[(&str, &str, &str)] = &[
    ("sampler2DArrayShadow", "texture2DArray", "samplerShadow"),
    ("sampler2DShadow", "texture2D", "samplerShadow"),
    ("sampler2DArray", "texture2DArray", "sampler"),
    ("samplerCube", "textureCube", "sampler"),
    ("sampler3D", "texture3D", "sampler"),
    ("sampler2D", "texture2D", "sampler"),
];

/// Prepare preprocessed `lighting.frag` for translation; example: `prepare_glsl(&preprocessed)?`.
pub(super) fn prepare_glsl(preprocessed: &str) -> BuildResult<String> {
    let source: String = preprocessed
        .lines()
        .filter(|line| !line.starts_with("#extension") && !line.starts_with("#line"))
        .map(|line| format!("{line}\n"))
        .collect();
    let source = declare_surface_texel(&source);
    let source = split_combined_samplers(&source);
    let source = inline_thin_film_lut(&source);
    let source = bound_runtime_arrays(&source)?;
    let source = explicit_level_zero(&source);
    let source = writable_shadow_positions(&source)?;
    replace_main(&source)
}

/// Declare `surfaceTexel()` backed by a module global that `martensiteLitColor` sets from the
/// surface shader's sampled texel (matching `surface.frag`'s pre-emission Phong and OpenPBR order).
fn declare_surface_texel(source: &str) -> String {
    const DECL: &str =
        "vec4 martensiteSurfaceTexel;\nvec4 surfaceTexel() { return martensiteSurfaceTexel; }\n";
    if let Some(at) = source.find('\n')
        && source[..at].starts_with("#version")
    {
        return format!("{}\n{DECL}{}", &source[..at], &source[at + 1..]);
    }
    format!("{DECL}{source}")
}

/// `uniform sampler2D x;` becomes a texture `x_t` and a sampler `x_s` (binding + 100), and
/// every use `x` becomes `sampler2D(x_t, x_s)`: naga reads only separate images and samplers.
pub(super) fn split_combined_samplers(source: &str) -> String {
    let mut output = String::with_capacity(source.len());
    let mut names = Vec::new();
    for line in source.lines() {
        match combined_declaration(line) {
            Some((layout, kind, name)) => {
                let (texture, sampler) = parts_of(kind);
                let sampler_layout = shifted_binding(layout);
                output += &format!("layout({layout}) uniform {texture} {name}_t;\n");
                output += &format!("layout({sampler_layout}) uniform {sampler} {name}_s;\n");
                names.push((name.to_string(), kind.to_string()));
            }
            None => output += &format!("{line}\n"),
        }
    }
    for (name, kind) in names {
        output = replace_identifier(&output, &name, &format!("{kind}({name}_t, {name}_s)"));
    }
    output
}

fn combined_declaration(line: &str) -> Option<(&str, &'static str, &str)> {
    let rest = line.trim().strip_prefix("layout(")?;
    let (layout, rest) = rest.split_once(')')?;
    let rest = rest.trim().strip_prefix("uniform")?.trim();
    let (kind, rest) = COMBINED
        .iter()
        .find_map(|(kind, _, _)| rest.strip_prefix(kind).map(|rest| (*kind, rest)))?;
    let name = rest.trim().strip_suffix(';')?.trim();
    let valid = !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    valid.then_some((layout, kind, name))
}

fn parts_of(kind: &str) -> (&'static str, &'static str) {
    let entry = COMBINED.iter().find(|(name, _, _)| *name == kind);
    entry.map_or(("texture2D", "sampler"), |(_, texture, sampler)| {
        (*texture, *sampler)
    })
}

fn shifted_binding(layout: &str) -> String {
    let Some((before, after)) = layout.split_once("binding") else {
        return layout.to_string();
    };
    let digits: String = after.chars().filter(char::is_ascii_digit).collect();
    let rest = after.trim_start_matches(|c: char| c == '=' || c == ' ' || c.is_ascii_digit());
    let binding = digits.parse::<u32>().unwrap_or(0) + 100;
    format!("{before}binding = {binding}{rest}")
}

/// Replace whole-word occurrences of `name` not followed by the `_t`/`_s` suffixes.
pub(super) fn replace_identifier(source: &str, name: &str, replacement: &str) -> String {
    let is_word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut output = String::with_capacity(source.len());
    let mut rest = source;
    while let Some(at) = rest.find(name) {
        let before = rest[..at].chars().last();
        let after = rest[at + name.len()..].chars().next();
        output += &rest[..at];
        if before.is_some_and(is_word) || after.is_some_and(is_word) {
            output += name;
        } else {
            output += replacement;
        }
        rest = &rest[at + name.len()..];
    }
    output + rest
}

/// `openpbrThinFilmIridescence` takes the global thin-film LUT as its only sampler parameter;
/// naga has no sampler parameters, so the function reads the global directly.
fn inline_thin_film_lut(source: &str) -> String {
    let global = "sampler2D(openpbrThinFilmLut_t, openpbrThinFilmLut_s)";
    let source = source
        .replace(",\n    sampler2D thinFilmLut\n)", "\n)")
        .replace(&format!(", {global});"), ");");
    replace_identifier(&source, "thinFilmLut", global)
}

/// Each known runtime array becomes a bounded array, which naga can load as a value; an unknown
/// runtime array fails generation, since WebGPU would not size its buffer.
fn bound_runtime_arrays(source: &str) -> BuildResult<String> {
    let mut source = source.to_string();
    for (declaration, length) in BOUNDED_ARRAYS {
        let bounded = declaration.replace("[]", &format!("[{length}]"));
        source = source.replace(declaration, &bounded);
    }
    match source.lines().find(|line| line.contains("[];")) {
        Some(line) => Err(missing(&format!(
            "a known bound for the runtime array {line:?}"
        ))),
        None => Ok(source),
    }
}

/// The lighting module samples only single-level images, so `texture(..)` equals
/// `textureLod(.., 0.0)`; the explicit level keeps WGSL's derivative-uniformity rules satisfied.
fn explicit_level_zero(source: &str) -> String {
    let mut output = String::with_capacity(source.len());
    let mut rest = source;
    while let Some(at) = rest.find("texture(") {
        let preceded = rest[..at].chars().last();
        if preceded.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_') {
            output += &rest[..at + 8];
            rest = &rest[at + 8..];
            continue;
        }
        let call = &rest[at + 8..];
        let close = closing_paren(call).unwrap_or(call.len());
        output += &rest[..at];
        output += &format!("textureLod({}, 0.0)", &call[..close]);
        rest = &call[(close + 1).min(call.len())..];
    }
    output + rest
}

fn closing_paren(call: &str) -> Option<usize> {
    let mut depth = 0i32;
    for (index, c) in call.char_indices() {
        match c {
            '(' => depth += 1,
            ')' if depth == 0 => return Some(index),
            ')' => depth -= 1,
            _ => {}
        }
    }
    None
}

/// The vertex-stage shadow positions become a module global the wrapper sets.
fn writable_shadow_positions(source: &str) -> BuildResult<String> {
    let declaration = source
        .lines()
        .find(|line| line.contains(" in vec4 PosLightSpace["))
        .ok_or_else(|| missing("the PosLightSpace fragment input"))?;
    let array = declaration
        .split_once("PosLightSpace")
        .map_or("[4];", |(_, rest)| rest.trim());
    Ok(source.replacen(declaration, &format!("vec4 PosLightSpace{array}"), 1))
}

/// Keep only `computeLighting`: `martensiteLitColor` sets the shadow positions and calls it.
fn replace_main(source: &str) -> BuildResult<String> {
    let at = source
        .rfind("void main()")
        .ok_or_else(|| missing("void main()"))?;
    Ok(format!("{}{WRAPPER}", &source[..at]))
}

/// The functions the WebGPU surface shader calls, under names naga keeps. `main` calls each of
/// them, so compaction keeps them and everything they reach.
const WRAPPER: &str = "vec3 martensiteNormalize(vec3 vector) {\n    return glslNormalize(vector);\n}\n\
// writeShadowPositions of light_shadow.glsl for one map.\n\
vec4 martensiteShadowPosition(uint id, vec4 world) {\n\
    return float(id) < occShadowMaps.sizeBias.z ? lightSpacePosition(id, world) : vec4(0.0);\n}\n\
vec4 martensiteLitColor(vec3 normal, vec3 view, vec4 world, bool front,\n\
    vec4 color, vec4 texel, vec4 shadow0, vec4 shadow1, vec4 shadow2, vec4 shadow3) {\n\
    martensiteSurfaceTexel = texel;\n\
    PosLightSpace[0] = shadow0;\n    PosLightSpace[1] = shadow1;\n\
    PosLightSpace[2] = shadow2;\n    PosLightSpace[3] = shadow3;\n\
    return computeLighting(normal, view, world, front, color);\n}\n\
void main() {\n    vec4 shadow = martensiteShadowPosition(0u, worldPosition);\n\
    fragmentColor = martensiteLitColor(martensiteNormalize(worldNormal), viewDirection,\n\
        worldPosition, gl_FrontFacing, vertexColor, vec4(1.0), shadow, shadow, shadow, shadow);\n}\n";

fn missing(what: &str) -> BuildError {
    BuildError::LintFailed(format!(
        "lighting.frag: expected {what} in the preprocessed reference shader"
    ))
}
