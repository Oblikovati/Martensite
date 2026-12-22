# 3MF exchange

`martensite-tkde3mf` writes and reads 3MF packages, the format of 3D printing programs, and connects the
format to the data exchange framework of `martensite-tkde` (#679).

| Module | Capabilities |
| --- | --- |
| `rw_3mf` | `Rw3mfCafWriter` writes the triangulations of a document, and `Rw3mfCafReader` reads a package into shapes and a document. |
| `de_3mf` | The configuration node and provider that register the format, with vendor `Martensite`. |

Both directions follow the [3MF core specification](https://github.com/3MFConsortium/spec_core). The
writer and the reader take a file or a stream, so a program without a file system can use them.

```rust
let mut bytes = Vec::new();
Rw3mfCafWriter::new().write_stream(&mut bytes, &document, &information, &progress)?;
```

## What a written file says

- **Objects.** Each solid makes an object. So does each shell outside a solid, and the remaining faces of a
  part together make one. If a part has several bodies, their names get a number, as in `part [2]`. A part
  with no name takes that of the nearest assembly.
- **Items.** Each instance of a part makes a build item with its transform. Instances with the same style
  share their objects. The assembly tree itself is not written.
- **Unit.** The file has the unit of the document if that is one of the six units of the format, and
  millimeters otherwise. A document with no unit is taken in millimeters, with a warning. An output unit in
  the coordinate converter takes priority.
- **Axes.** The format is Z up. The writer copies the coordinates unless its converter says otherwise.
- **Colors.** Face, part and instance colors become base materials with an sRGB color and alpha. The name
  is that of the visualization material, or the color itself. In a body with some colored faces, the other
  faces get the white material `Unspecified`, because the format needs a default there.
- **Metadata.** `Author` and `Comments` are written as `Designer` and `Description`. Other names of the
  specification are written as they are. Names that the specification does not have are left out with a
  warning. `Application` is `Martensite` unless the caller gives one. No date is written.

The writer needs a triangulation. It reports faces that have none and does not write them.

## Closed meshes

A slicer needs each edge of a solid to join two triangles, but the faces of a B-rep keep their own nodes
along a common edge. The writer joins those nodes through the topology: the edge polygons of the
triangulation, the vertices, the seams and the degenerated edges. It moves no coordinate and uses no
tolerance.

A mesh that came from a file has no edges, so its nodes are joined only if their coordinates are equal bit
for bit, and only if the mesh is not closed already.

Each mesh is then checked. A closed one has type `model`. An open or non-manifold one has type `surface`,
with a warning. A solid that touches itself along an edge is such a case. The writer also warns about a
closed mesh that is inside out.

## Same input, same bytes

The archive has three parts in a fixed order, all dated 1980-01-01. Numbers are the shortest text that
reads back as the same double, and compression is done by the Rust backend of `flate2`. No output depends
on the order of a hash map. A new version of `flate2` can change the compressed bytes, so its version is
pinned.

## Reading

An object becomes a face with a triangulation, a compound with one face for each material, or an assembly
of its components. The only item of the build is the root shape, and several items make an assembly. Objects
that no item uses are not read, as the specification asks. An object with no name is called `Object <id>`.

Placements that are rigid motions become locations, so instances share their mesh. A scale, a shear or a
mirror goes into the coordinates, and the triangles of a mirror are turned to keep the solid solid.

A file that breaks the format is a failure that names the value and what was expected. This includes a
damaged archive, a document type definition, an index out of range, and an extension that the file requires.
Extensions that are only optional are passed over, with a warning if the colors of triangles are lost.

`read.memory.limit.mib` limits the package and its unpacked model. Components can multiply a small file, so
a model with more than 64 levels or 1,048,576 placed meshes is refused.

## Limits

- Only the core specification: no beam lattices, slices, textures, color groups or encrypted parts.
- A triangle has one color. Colors that change between its corners are read as that of the first corner.
- A package with a part over 4 GiB cannot be written. Reading supports ZIP64.
- Thumbnails and print tickets are neither written nor read.

## Configuration

The keys are `provider.3MF.Martensite.*`: `system.cs`, `read.root.prefix`, `read.memory.limit.mib`,
`write.comment` and `write.author`. The provider writes in the global length unit, or in millimeters if the
format does not have it.

## Ownership and thread safety

The writer, reader, provider and node are `Send` and `Sync`. A transfer keeps its state in local values.

## Verification

Run `cargo test -p martensite-tkde3mf`. The tests compare the volume of a box with its closed form and those
of a cylinder, a sphere, a cone, a torus and a drilled plate with the source triangulation. They check
closedness by vertex index and by the Euler number.

On 2026-12-22, lib3mf 2.5.0 (the reference implementation, Linux x86_64) read a box, a cylinder, a sphere, a
torus and a colored assembly with a rotated and a mirrored instance. In strict mode it gave no warning,
reported each object as manifold and oriented, and found the same volumes to its single precision. The
reader also read the files that lib3mf wrote from them. Two processes gave the same bytes. Other platforms
were not compared.
