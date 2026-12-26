# glTF exchange (#696)

`martensite-tkdegltf` writes and reads glTF 2.0. The reference toolkit has the format in
`TKDEGLTF` (`RWGltf_CafWriter`, `RWGltf_CafReader`). This crate follows its structure: a
writer and a reader that implement `RwMeshCafReader`.

## Writer

- `RwGltfCafWriter::new(is_binary)` writes a `.glb` container or a `.gltf` text.
  `write_stream` needs no file system. The text form puts its buffer in a base64 `data:` URI,
  so one stream holds the whole file.
- Each product with a style gives one mesh. Each body (solid, shell outside a solid, remaining
  faces) gives its own positions with shared vertices. The welding comes from
  `RwMeshWeld` in `martensite-tkrwmesh`, which the 3MF writer also uses. Each material gives one
  primitive with its own indices.
- Each node of the document (assembly or instance) gives one node with its name
  (instance, else product) and its local transform as a column-major `matrix`. The identity
  is not written.
- The file is in metres and Y up. The converter takes the document unit, or millimetres when
  the document has none, and a Z-up system when no input system is set.
- A plain color is written with `metallicFactor` 0 and `roughnessFactor` 1, in linear RGB.
  A color with alpha below 1 gets `alphaMode: BLEND`.
- JSON members are sorted by key and floats are written as their shortest exact form, so the
  same document gives the same bytes on every platform.

## Reader

- Reads `.glb` (JSON chunk + BIN chunk, unknown chunks skipped) and `.gltf` text.
- Buffers: the BIN chunk and base64 `data:` URIs.
- Primitives: modes 4, 5 and 6 (strips and fans become triangles). Each primitive gives one
  face with a triangulation. A mesh shape is shared by the nodes that place it rigidly.
  Non-rigid placements (scale, shear, mirror) are baked into the nodes, and a mirror turns the
  triangles so the volume stays positive.
- Materials: `baseColorFactor`, `metallicFactor` and `roughnessFactor` become a PBR document
  material, with the common material derived from it.

## Provider

`DeGltfConfigurationNode` and `DeGltfProvider` register the format with the data exchange
framework. The 3MF provider and this one come from the same code: `rw_mesh::de_mesh` in
`martensite-tkrwmesh` has the settings, the transfers and the `rw_mesh_de_provider!` macro, and
each format gives only its names, suffixes, content test, reader and writer (`RwMeshDeFormat`). The format is `GLTF`, the vendor `Martensite`, and
the suffixes `gltf` and `glb`. `DeWrapper` finds the format by suffix, or by content: the
`glTF` magic of a container, or a JSON text with an `asset` member. The provider transfers
shapes and documents through files and streams. A path or stream name that ends in `.gltf`
gives the text form, and any other name gives a `.glb` container. The settings are
`system.cs`, `read.root.prefix`, `read.memory.limit.mib`, `write.comment` and
`write.author`. The two write settings become the `Comments` and `Author` extras of the
asset. The wasm32 exchange suite also runs the glTF memory round trip.

## Named declines

The reader refuses these, with a failure that gives the reason:

- buffers in external files (`uri` that is not a `data:` URI),
- sparse accessors and accessors without a buffer view,
- positions that are not `FLOAT` (quantized positions need `KHR_mesh_quantization`),
- any `extensionsRequired`, and an asset version other than 2.x or a `minVersion` above 2.0.

Points and lines are left out with a warning.

## Not done in this change

- Normals, UVs, textures and the material of a style with a PBR definition are not written
  (only its name and color).
- External `.bin` buffers through the reader file system.

## Evidence

- Round-trip tests: closed meshes, volume of the source mesh within float round-off. Shapes
  tested: box (exact 6000 mm³), cylinder, sphere, cone and torus, in both forms. The bounds
  of the read box match.
- Two instances of one part: one mesh, three nodes (assembly + two instances), one product
  after reading.
- Khronos glTF Validator 2.0.0-dev (npm `gltf-validator`): 0 errors, warnings, infos and
  hints. Files tested: box, sphere, colored box and two-instance assembly, in `.glb` and
  `.gltf`.
