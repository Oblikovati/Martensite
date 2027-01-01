# Changelog

All notable changes to this project are documented in this file. The format
follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project
follows [Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.20.0] - 2027-01-01

### Added

- Added `PatchCache` to `martensite-tkmath::bsplslib`, `CylindricalSpanWorkspace` to `martensite-tkmath::predicates::roots::metric_bounds`, and `FunctionSetRoot::reset_with_tolerance` to `martensite-tkmath::math` for uncontended B-spline patch evaluation, reusable cylindrical certificate span caches, and root-solver workspace reuse (#739, #741).
- Added `DirectSurfaceEval`, `adaptor_bspline_surface_revision`, `adaptor_bspline_curve_revision`, `GeomBSplineCurve::modification_revision`, and `GeomBSplineSurface::modification_revision` to `martensite-tkg3d` for lock-free 0-ULP 3D surface evaluation and live spline mutation detection (#741).
- Added `BRepTool::with_face_bounds`, `BRepTool::direct_3d_edge`, `Shape::with_children`, and `TShapeBase::with_children` to `martensite-tkbrep` for borrowed child traversal and single-lock face and linear-edge bounding queries (#738).
- Added `DirectCurveEval3d` and `GeomTransformedCurveSource` to `martensite-tkg3d` (`geom_adaptor`) for lock-free 3D curve value and derivative evaluation on elementary, Bezier, and non-periodic B-spline curves (#736).

### Changed

- BREAKING: Added `pub residual_moment: Xyz` to `GProps` in `martensite-tkgeombase` to keep relative first moments when total mass `|dim|` cancels below `1e-20`. Callers that build `GProps` with an exhaustive struct literal without `..GProps::default()` must add `residual_moment: Xyz::default()` (#731).

### Fixed

- Fixed `IntCurvesFaceShapeIntersector::load` and `perform_nearest` latency on planar faces across `martensite-tkbrep`, `martensite-tkgeomalgo`, and `martensite-tktopalgo`. `IntCurvesFaceIntersector` defers `BRepTopAdaptorFClass2d` construction to the first UV classification and intersects `Line3` against cached `Plane3` UV domains on the stack without dynamic curve or interval allocations, `IntCurvesFaceShapeIntersector::load` handles single-face inputs without `Explorer` setup, `Explorer::new` defers descent-stack allocation until below the root shape, `BRepAdaptorSurface` and `brep_tools::uv_bounds` project unstored planar `GeomLine` edges on the stack without temporary `Geom2dLine` handles, and `InterGen::perform` skips interval vector allocations on single-C2-interval surfaces (#742).
- Fixed `BRepExtremaExtPF` and `BRepExtremaDistShapeShape` point-to-B-spline-face runtime across `martensite-tkmath`, `martensite-tkg3d`, `martensite-tkgeombase`, and `martensite-tktopalgo`. `CacheState` unrolls 0-ULP Horner evaluation on non-rational bicubic patches, `FunctionSetRoot` solves 1x1, 2x2, and 2x1 steps on the stack, `GeomGridEvalBSplineSurface` tiles span pairs without per-point mutex locking, `GenExtPS` reuses `DirectSurfaceEval` patch grids, precomputes grid chord vectors, and scans candidate rows by slice reference, `GGExtPC` evaluates 3D curves through `DirectCurveEval3d`, `BRepExtremaExtPF` caches `BRepClassFaceExplorer` with conservative UV-rectangle pre-classification, and `BRepExtremaDistShapeShape` retains prepared face and edge projectors on `ShapeMaps` across queries (#741).
- Fixed super-linear runtime growth in `BRepMeshIncrementalMesh` at small angular deflections across `martensite-tkernel`, `martensite-tktopalgo`, and `martensite-tkmesh`. `CellFilter` compacts purged entries in one newest-first pass, `SlotChains` advances sparse map iterators over active links without sweeping empty buckets, `BRepMeshCircleTool` indexes circles in a resized 2D cell grid with a sequence-ordered oversized tier that keeps cocircular caps and super-triangles from flooding fine cells, `BRepMeshDelaun` expands circumcircle cavities in order through an indexed min-heap, `BRepMeshVertexTool` and `BRepMeshDataStructureOfDelaun` batch single-lock node and connectivity queries with full 64-bit link hashing, and `brep_lib::update_deflection` evaluates surfaces through `DirectSurfaceEval` with pre-sized `u64` edge keys (#740).
- Fixed `CylinderFaceAttachment::apply_certified_wrapped_profile` preview latency across `martensite-tkmath`, `martensite-tktopalgo`, and `martensite-tksketch`, cutting single-rectangle execution on one worker below 15 ms with bit-identical certificates and attachment reports. `bounded_dyadic::Interval` now stores signed 5-limb inline integers up to 320 bits (`DyadicInt`) with unrolled 2x2 and 3x3 products, word-aligned shifts, and fast `u128` and 3-limb rounded fraction division, `algebra::elevate` and `bernstein_bounds::product` short-circuit identity, constant, and zero factors, `CylindricalSpanWorkspace` shares intra-span and congruent or reversed inter-span degree-elevation and trigonometric caches, `cylinder_certified::proof` pre-filters radial slice and contact-prefix bounds with stack-allocated outward-rounded binary64 Bernstein polynomials and deduplicates corner gap trigonometry, and `BRepCheckFace` classifies single-wire 2-pole linear Bezier UV loops directly from trapezoid signed area (#739).
- Fixed `BRepBndLib::add`, `add_optimal`, and `add_obb` overhead on large planar triangle meshes across `martensite-tkbrep` and `martensite-tktopalgo`. `BRepTFace::triangulation` borrows fields without cloning the triangulation list, `BRepBndLib::add` traverses borrowed child slices with composed locations, bounds 3D `GeomLine` edges under one `BRep_TEdge` read lock, skips shared relative-identity edges in a 4,096-slot stack cache, reuses one lazy `BRepAdaptorCurve` for curved edges, and skips standalone-edge and free-vertex sweeps when the first pass saw only face-owned topology (#738).
- Fixed `BRepExtremaDistShapeShape` distance runtime between B-spline faces across `martensite-tkmath`, `martensite-tkg3d`, `martensite-tkbrep`, `martensite-tkgeombase`, and `martensite-tktopalgo`. `VectorBase::clone` now keeps inline storage for vectors of length up to 32, `GlobalOptimum` records candidate coordinates without per-step vector clones, `NewtonMinimum` solves 1x1 and 2x2 Hessians directly, `GlobOptFuncCC` and `GlobOptFuncCS` cache parameter bounds, share `DirectCurveEval3d` snapshots, and evaluate value, gradient, and Hessian in one pass per curve, `ExtCS` skips sharp-point scans on single-span surfaces, and `BRepExtremaExtCF` and `BRepExtremaExtFF` initialize their underlying extrema state once (#736).
- Fixed `BRepAlgoAPISection` spending most of its runtime in `FaceFace::compute_tolerance_reached` (`martensite-tkmath` and `martensite-tkbo`) when intersecting a B-spline face with a plane. `FaceFace` now evaluates 3D section curves through a cached `GeomAdaptorCurve`, computes plane-face distances in closed form, retains UV hints from walking lines for a certified 2x2 damped Newton surface projection before falling back to `IntToolsContext::proj_ps`, and uses stack buffers for small-degree `BSplSLib::Cache` evaluations (#735).
- Fixed per-triangle overhead in `BRepBuilderAPISewing::perform` and `BRepCheckAnalyzer` in `martensite-tktopalgo` on flat triangle meshes. Sewing now returns `Ok(false)` immediately on `GeomPlane` closed-surface tests, certifies affine `GeomLine` and `Geom2dLine` edges on planes in closed form without `ApproxSameParameter`, checks face overlap before allocating vertex-gluing maps, culls and projects `GeomLine` cutting candidates directly, evaluates coplanar linear-edge `CN` regularity at one sample, and deduplicates shared merged edges. `BRepCheck` classifies single-wire linear UV loops from trapezoid signed area without `BRepTopAdaptorFClass2d`, memoizes visited subshapes in `BRepCheckAnalyzer::is_valid`, reuses `FacePCurves::unrestricted_surface`, and skips full `WireExplorer` setup on simple wire cycles (#733).
- Fixed `BRepGPropVinertGK::plane_coefficients`, `BRepGPropVinert::coefficients`, and `BRepGPropGauss::convert_volume` in `martensite-tktopalgo`, which negated the plane offset `d` in `a*X + b*Y + c*Z + d = 0` and zeroed `mass` and `gravity_center` when `by_point` was false, returning wrong volumes and centroids between a face and any plane not passing through the origin (#732).
- Fixed `GProps::add`, `static_moments`, `inertia_at`, and `moment_of_inertia` in `martensite-tkgeombase` and volume property integrators in `martensite-tktopalgo`, which discarded relative first moments whenever an intermediate or single-face mass cancelled below `1e-20`, making `centre_of_mass`, static moments, and shifted inertia depend on addition order (#731).
- Fixed super-linear scaling in Boolean fuse, shape validity checks, and geometric property integration as untouched faces and planar holes accumulate across `martensite-cmath`, `martensite-tkmath`, `martensite-tkgeombase`, `martensite-tktopalgo`, and `martensite-tkbo`. `cslib::Class2d` now stores a normalized polygon bounding box for scale-aware ray fast-rejection. `BRepCheckAnalyzer`, `BRepCheckFace`, `BRepCheckWire`, `BRepCheckShell`, and `BRepTopAdaptor` index per-face pcurves and shell edges in hash tables, reuse face surface adaptors and seam lists, skip non-overlapping wire pairs and single-edge `WireExplorer` setup, certify isolated circular holes on planes without building temporary faces, and schedule multi-wire faces and solids as separate parallel tasks. `BRepGProp` slices adaptive interval scans to active subdivisions instead of zeroing the 1,953-slot buffer per sample, filters surface continuity breaks against elementary pcurve UV envelopes, memoizes outer boundary derivatives and 10-component surface samples in `BRepGPropVinertGK`, and integrates degree-3 planar inner U spans directly with the two-point Gauss-Legendre rule. `BOPDSIterator`, `DataStructure`, `IntToolsFClass2d`, `BuilderFace`, `BRepClass3dSolidExplorer`, and `bop_tools::correct_tolerances` prune cross-argument boxes, skip redundant planar face curve bounding and already-indexed subshapes, initialize boundary trees and face intersectors on demand with ray-plane and ray-cylinder rejection, share `IntToolsContext` across solid splitting, and skip avoided immutable source shapes during non-destructive post-treatment (#730).
- Fixed repeated planar pcurve projection in `BRepCheckAnalyzer` and `BRepTopAdaptorFClass2d` across `martensite-tkbrep` and `martensite-tktopalgo`, where faces without stored pcurves recomputed `BRepTool::curve_on_plane` eight times per edge use inside `BRepCheckAnalyzer` plus an inline plane projection in `BRepCheckEdge`. `BRepAdaptorCurve2d::from_edge_pcurve` and `BRepAdaptorCurve::from_edge_pcurve_on_surface` now reuse a resolved `EdgePCurve` during `BRepTopAdaptorFClass2d` wire sampling, and `BRepCheckAnalyzer` passes an operation-local per-face `FacePCurves` cache across edge, wire, and face checks so each planar edge use is projected once. Single-wire faces also skip multi-wire 2D bounding-box maps and face copies, `BRepCheckEdge` skips identity 3D curve copies and checks affine line-on-plane endpoints directly, and `BRepCheckAnalyzer::is_valid` reads context status maps without write-locked context-iterator clones (#725).
- Fixed per-face arena zeroing and small-face meshing overhead across `martensite-tkernel`, `martensite-tkbrep`, `martensite-tktopalgo`, `martensite-tkmesh`, and `martensite-tkdeobj`. `IncBlockLink::allocate`, `AccEngine::create_new_block`, and `BaseAllocator::allocate_typed` now request unzeroed heap blocks while `BaseAllocator::allocate` and `SparseArrayBase` keep explicit zero initialization on their requested ranges, and `SlotChains::reset(false)` clears sparse bucket heads without sweeping the full bucket table. `BRepMesh` starts incremental arenas at `INC_DEFAULT_BLOCK_SIZE` (12 KiB), reuses worker scratch arenas and Delaunay structures across faces, projects parallel 3D lines directly in `BRepTool::curve_on_plane`, skips UV bounds during `brep_lib::ensure_and_compute_max_deflection`, and uses direct fast paths for ordered planar wire loops, short single-wire intersection checks, and single-triangle frontier loops (#724).
- Fixed super-linear shell assembly in `Quilt::shells` (`martensite-tkbrep`), which moved already merged faces without comparing shell sizes and rescanned every edge of the combined shell on each fusion during `BRepBuilderAPISewing::perform`. Connected shell groups now merge in a weighted union-find with orientation parity and materialize in one final pass, preserving shell order, face orientations, and `closed` and `orientable` flags (#723).
- Fixed `BRepGProp::volume_properties_gk`, `volume_properties_gk_bounded`, `volume_properties_gk_plane`, and `volume_properties_gk_plane_bounded` in `martensite-tktopalgo`, which took more than 6 s on a tapered cone at `eps = 1e-5` when `cg_flag` or `i_flag` was set. First and second moments that cancel by symmetry about the rough barycentre now use the `1e-14 * L^k` bounding-box round-off floor already used by `BRepGProp::volume_properties`, while reporting the unscaled Gauss-Kronrod error estimate and keeping the purely relative stop on `BRepGPropVinertGK` (#722).

## [0.19.2] - 2026-12-27

### Fixed

- Fixed `BRepGProp::volume_properties_eps` in `martensite-tktopalgo`, which returned wrong volumes on solids with periodic B-spline `SurfaceOfExtrusion` faces even at tight `eps` (1279.191 in place of 1292.6 on the `spline-boss-rim` prism at `eps = 1e-8`, and 1269.697 in place of 1280.739 on the filleted solid). `volume_properties_eps` now runs the behavior-2 adaptive Gauss integrator from #407 and #700, splitting inner U spans and boundary pcurves at surface `CN` continuity breaks and scaling the inner and boundary budgets from fixed-order `Vinert` box and face volumes; exhausted refinement returns `StdFail_NotDone`. The OCCT-faithful behavior-1 path stays available on `BRepGPropVinert::perform_domain_eps` and `BRepGPropGauss::compute_adaptive` (#718).

## [0.19.1] - 2026-12-26

### Added

- Added custom planar section profiles and asymmetric two-setback edge fillets to `martensite-tkfillet`. `PlanarSectionProfile::from_bezier_poles` and `PlanarSectionProfile::from_power_basis` validate normalized rational Bezier and monomial section profiles for `SectionLaw::CustomPlanar`. `BRepFilletAPIMakeFillet::add_with_setbacks` and `set_setbacks` (backed by `FilSpine::set_setback_distances`, `blend_func::AsymFillet`, and the exact revolved quarter-ellipse `chfikpart::make_elliptic_fillet_pln_cyl_circle`) build asymmetric elliptic and custom-profile fillets on planar edges and coaxial plane-cylinder rims (#699).
- Added section laws to the edge blend of `martensite-tkfillet`. `BRepFilletAPIMakeFillet::set_section_law` sets a conic section with a rho value (`SectionLaw::Conic`) or a curvature-continuous (G2) section (`SectionLaw::CurvatureContinuous`) on one contour. The G2 blend matches the normal curvature of each face at its border, so it is 0 against a plane. Cases that cannot be built decline with `ChFi3d_SectionLawDecline` (#698).
- Added corner setbacks (`set_setback`) to `BRepFilletAPIMakeFillet` for vertices where three or more blended edges meet. Each blend stops at the requested arc length along its contour edge, and invalid or overlapping setbacks decline with `ChFi3d_SetbackDecline` (#698).
- Added the face-face blend to `martensite-tkfillet` (`face_blend`, re-exported under `brep_fillet_api`). `FaceBlend::compute` builds a rolling-ball blend between two faces that share no edge with a configurable section law and continuity (`FaceBlendOptions`). It filters multi-curve offset intersections to the guide covered by both trimmed faces and exposes immutable geometry copies (`surface`, `contacts`, `tolerance`, `face`). `BRepFilletAPIMakeFaceBlend` integrates the blend into a solid, strips any closed-groove void shell sealed by an outside fuse, validates topology and self-interference, and reports `modified`, `generated`, and `is_deleted` history. Cases with no geometric solution decline with `ChFi3d_FaceBlendDecline` (#698).
- Added `FilletSectionMode` (`NormalSection` default and `RollingBall`) to `martensite-tkfillet` via `BRepFilletAPIMakeFillet::set_section_mode` and `ChFi3dFilBuilder::set_section_mode`. `RollingBall` uses exact 3D rolling-ball normals and sphere-envelope canal characteristic circles for constant- and variable-radius fillets. Singular or supersonic canal envelopes decline with `ChFi3d_CanalEnvelopeDecline`, restriction walks in `RollingBall` mode decline with `ChFi3d_RollingBallDecline`, and non-circular section laws in `RollingBall` mode decline with `ChFi3d_SectionLawDecline` (#699).
- Added an exact morphological shrink-and-expand `(P ⊖ B_R) ⊕ B_R` fast path in `martensite-tkfillet` (`chfi3d::convex_polyhedron`) for constant-radius circular rounding of all edges of a strictly convex polyhedron solid. It builds analytic planar, cylindrical, and spherical faces (including 4+-edge apex vertices and vanishing faces), runs ordered topology, self-intersection, and tolerance validation, returns a `Compound` with `modified`, `generated`, `is_deleted`, and `nb_surfaces` history, and declines radii above the exact Chebyshev inradius with `ChFi3d_ConvexRoundDecline` (#699).
- Added selectable mixed-corner ordering (`MixedCornerOrder::{Decline, ConvexFirst, ConcaveFirst}`) and `set_mixed_corner_order` to `ChFi3dFilBuilder` and `BRepFilletAPIMakeFillet` for 6-edge alternating convex/concave saddle vertices such as the teddy-bear corner. Single-call `Decline` refuses ambiguous teddy-bear saddles with `ChFi3d_MixedCornerDecline`. `ConvexFirst`, `ConcaveFirst`, and sequential two-pass filleting miter the first three cylinders through their triple corner wedge and close the second pass with the rolling-ball sphere (#699).

### Fixed

- Fixed variable-radius fillet accuracy in `martensite-tkgeomalgo` and `martensite-tkfillet`. `LawComposite::change_elementary_law` now locates the matching piece instead of overwriting the active piece. `FilSpine` clamps extrapolated extension parameters to positive radii, uses exact `LawLinear` pieces for 2-point and collinear multi-edge open variable-radius ramps instead of zero-slope cubic Hermite S-curves, and retains per-edge `LawComposite` laws assigned via `set_radius_law` across spine construction. `one_corner_cork` extends evolutive rolling-ball surfaces past the tilted canal circle bow at end faces, and `data_complete` passes `tolapp2d` consistently to surface approximation (#699).
- Fixed two edge-round failure modes in `ChFi3dFilBuilder` (`martensite-tkfillet`). Edges that cross an interior hole wire on a support face now fall back to a span-bounded face-face blend region that bridges the cutout and meets the hole walls. Adjacent same-convexity contours that share a narrow face enclosed by the rolling ball between their outer faces now collapse into that outer face-face blend instead of failing in keep-edge overflow (#699).
- Fixed `bop_tools::get_face_off` in `martensite-tkbo`, which misclassified an exterior tangent face as internal when the shared edge's 3D curve sat slightly outside a conical face's UV bounds within edge tolerance. `find_point` failed on the initial projection and its `approx_normal` fallback measured from the 3D edge point instead of the face surface, which tilted the binormal and caused boolean fuse to drop the outer shell of a plate-and-cone solid with no error (#703).
- Fixed two edge-fillet gaps in `martensite-tkfillet`. Added `chfi3d::is_tangent_faces_with_angle` and scoped fillet seed-edge G1 tangency in `ChFi3dBuilder::perform_element` to `angular.min(5e-3)` rad while keeping legacy `0.1` rad in `is_tangent_faces` (used by offset analysis, chamfer contours, walk overflow, and BSpline contour chaining), so nearly-flat sharp ridges such as 179.0 deg and 179.5 deg are filleted instead of skipped. Routed planar two-convex-fillet corners meeting a sharp concave pivot directly to the analytic horn-torus corner with composed face orientations for equal circular orthogonal blends, or to constrained filling for non-circular section laws, unequal or variable radii, or non-orthogonal planes, instead of mitering (#699).

## [0.19.0] - 2026-12-26

### Added

- Added `martensite-tkdegltf`, which writes and reads glTF 2.0 files, as `.glb` or as `.gltf` text with the buffer inside. `RwGltfCafWriter` writes an exchange document to a file or a stream. It writes one mesh with shared vertices for each product, one node with name and transform for each assembly and instance, and the colors as materials. The file is in metres and Y up, and the same document gives the same bytes on every platform. `RwGltfCafReader` reads the core specification from a file or a stream into shapes and documents. It refuses external buffers, sparse accessors and required extensions, and gives the reason. `DeGltfProvider` registers the format with the data exchange framework for the suffixes `gltf` and `glb`. A `.gltf` name gives text and any other name gives a container. The 3MF and glTF providers share one node, provider and transfer implementation in `martensite-tkrwmesh` (`rw_mesh::de_mesh` and `rw_mesh_de_provider!`). Body welding, mesh shapes, placements and stream limits move from the 3MF crate to `martensite-tkrwmesh`, so both formats use them (#696).

### Changed

- Raised the minimum supported Rust version (`rust-version`) of every crate from 1.98.1 to 1.101.0, and the pinned toolchain from 1.99.0 to 1.101.0. Builds with an older Rust compiler now fail (#704).
- Upgraded the external dependencies: wgpu and naga 31.0.1, quick-xml 0.43.0, windows-sys 0.101.0, mach2 0.8.1 and smallvec 2.0.0, plus the latest compatible releases of flate2, image, swash, sha2, libc, rustix, nix, itoa, memchr, metallic, num-bigint and the wasm-bindgen family. The WebGPU renderer now names the binding view dimension of its cube, 3D and array textures (#704).
- Changed the guided loft API of `martensite-tkoffset`: `LoftSectionStation` now holds a closed planar wire of lines and curves (`LoftSectionStation::polygon` keeps the corner form), `LoftGuideRail` holds a rail curve (`LoftGuideRail::through_points` interpolates points), and `build_guided_loft` takes `GuidedLoftOptions` with a gap tolerance and a rail-to-surface tolerance. The result reports the measured distance of each rail to the surface in `rail_distances`, and new named declines cover rails that miss, cross or reverse across the sections (#697).

### Fixed

- Fixed `set_continuity` of the fillet builders with `G1` or `G2`. Every walked blend failed, because the sweep approximation knows only C0, C1 and C2. These values now mean `C1` and `C2`, which imply them (#701).
- Fixed `build_guided_loft`, which ignored the shape of the guide rails: a rail that bulged between two sections gave the same straight prism. The surface now passes through every rail, with one, two or more rails and two or more sections, and the loft declines by name when a rail stays farther away than the tolerance. The surface is an interpolating bicubic skin of the rings, so the rail distance falls steadily as the ring count grows (#697).
- Fixed `BRepGProp::surface_properties` and `surface_properties_eps`, which gave wrong areas for faces on extrusion surfaces with no error estimate: 301.409 in place of 306.324 for an elliptic prism side, and a 5% error on a B-spline prism. They now use the corrected adaptive integration of #407. Its inner spans start at the continuity breaks of the surface, and its inner error budget uses the scale of the face, so the integration is also accurate at poles. The outer spans start where the boundary pcurves cross the surface knots, and the error budget of a boundary uses the area of the face. An integration that cannot reach the requested accuracy now returns `StdFail_NotDone` and no value. Volumes do not change (#700).

### Security

- Upgraded serde_json from 1.0.154 to 1.0.157 in `martensite-render-core`, `martensite-vulkan` and the new `martensite-tkdegltf`. The old release can overflow the stack on deeply nested untrusted JSON (RUSTSEC-2026-0649, RUSTSEC-2026-0650, RUSTSEC-2026-0659). The yanked pin-project-lite 0.2.18 and serde 1.0.229 are also gone from the lock file (#704).

## [0.18.6] - 2026-12-23

### Added

- Added `InMemoryFileSystem` to `martensite-tkernel`, a file system that keeps its files in memory. The OBJ, PLY and STEP readers and writers take it, or any other `FileSystem`, through `set_file_system`, so they also work where no disk exists, such as in a browser. OBJ gets its `.mtl` file and textures from it, and STEP gets its external files from it (#687, #688).
- Added stream support to the OBJ and PLY providers of `DeWrapper`. The first stream of a list is the model. The other streams are its companion files, with paths relative to the folder of the model. An export that makes a file with no stream in the list returns false and names the file (#687).
- Added `missing_external_files` to the OBJ reader and `unread_extern_files` to the STEP document reader. They name the files that the caller must still supply (#687, #688).

### Fixed

- Fixed STEP documents in several files whose main file had a relative path with a folder, such as `models/main.stp`. The reader looked for the external files in the current folder, so their parts were missing, and the writer put them there. Both now use the folder of the main file, as they did for an absolute path (#691).
- Fixed STEP document import, which gave no message when an external file could not be read. It still imports the other parts, and now sends one warning per file. `DeWrapper` ignored every stream after the first for STEP; it now reads them as the external files of the document (#688).
- Fixed STEP import and export on `wasm32-unknown-unknown`, where every read and write failed because `Process::system_date` had no clock. It now gives the local time of the browser. `cargo xtask wasm-test` runs the exchange of every format from memory in wasm32, and CI requires it (#686, #689).
- Fixed two defects of `Launcher` in `martensite-tkernel`. A job that called `perform`, `perform_iter` or `perform_workers` again on its own launcher deadlocked; a nested or concurrent call now runs every participant's share on its own thread. A job that panicked with a payload whose destructor also panicked could unwind past running workers and crash the process; the call now waits for them and returns `Standard_ProgramError` (#684).

## [0.18.5] - 2026-12-22

### Added

- Added `martensite-tkde3mf`, which writes and reads 3MF packages (core specification). `Rw3mfCafWriter` writes an exchange document to a file or a stream: one object with shared vertices for each body, one build item with a transform for each instance, the length unit, names and colors. The same document gives the same bytes on every run. `Rw3mfCafReader` reads a package from a file or a stream into shapes and documents, and `De3mfProvider` registers the format with the data exchange framework (#679).

## [0.18.4] - 2026-12-13

### Fixed

- Fixed `ChFi3d` corner cork-curve and end-cut bounding (`one_corner_cork`, `at_end_cut_last`, `corner_tools::recale_certified`) in `martensite-tkfillet` when a fillet terminates on a seam-bearing periodic face (e.g. a conical chamfer or cylinder) whose seam crosses between the fillet's two endpoint parameters: endpoints are now recaled across the periodic seam when geometrically certified closer to the fillet midpoint, preventing complementary-arc surface trimming and multi-millimeter vertex/edge tolerance blowups (Oblikovati#4349; also resolves upstream OCCT `OCC602` and `OCC28354`).
- Deferred WebGPU OpenPBR environment LUT generation and texture upload in `martensite-webgpu` until the first OpenPBR (`shading_mode == 2`) or custom user-program surface draw by binding a 1×1 placeholder group-2 environment on unlit/Phong pipelines, and hoisted loop-invariant Hammersley VNDF disk samples, tangent bases, Charlie sheen tables, and CIE XYZ wavelength weights out of the inner loops in `martensite_render_core::openpbr_luts` while preserving bit-exact IEEE-754 half-float LUT outputs (#675).

## [0.18.3] - 2026-12-09

### Fixed

- Fixed `martensite-vulkan` offscreen and windowed renders outputting pure clear color on macOS MoltenVK with `Apple Paravirtual device` by allocating dedicated `VkDeviceMemory` (`offset = 0`) for buffers on MoltenVK paravirtual GPUs (avoiding `MTLHeap` placement-buffer corruption at offsets >= 64 KiB), padded empty `occShadowMaps` storage buffers to 80 bytes to match SPIRV-Cross's compiled MSL struct length under Metal API validation, and enabled portable macOS MoltenVK renderer regression tests (`cargo xtask ci macos-vulkan-tests`) in CI (#672).

## [0.18.2] - 2026-12-03

### Fixed

- Fixed `ChFi3dFilBuilder::refine_minimum` in `martensite-tkfillet` checking the derivative residual `V · V'` instead of the actual 3D distance between the side isocurves against `tolapp3d`, which caused `SplitSurf` to spuriously split constant-width narrow circular fillets and inflate seam-vertex tolerances by two orders of magnitude (#668).
- Fixed `ChFi3d` large-radius face-overflow (`SurfRst`) limiting-vertex corners and tolerances in `martensite-tkfillet` (#669): tightened `SurfRst` walking and `BRepBlendAppFuncRoot` solver tolerances and guarded `extended_surface`/`store_common_points` against overwriting converged BSpline endpoints with unconverged walking points; updated `find_face_surf_rst`, `on_same_faces`, `extend_on_same_corner`, `prolongation_curve`, `merge_with_traces`, `perform_one_corner` (pinched/singular end), and `ds_fil_ends` so `SurfRst` stretches ending at limiting vertices close cleanly into a `BRepCheck`-valid solid.

## [0.18.1] - 2026-12-02

### Changed

- Switched `cargo xtask` test execution and PR test partitioning from `cargo test` to `cargo-nextest` (with `.config/nextest.toml` enabling 1 automatic retry in CI and keeping doctests on `cargo test --doc`), installed `cargo-nextest` in the GitHub Actions workflow, added `[profile.dev]` `debug = "line-tables-only"` and `[profile.dev.package."*"] debug = false` to root `Cargo.toml` to trim local build/link time and `target/` size, and consolidated 159 standalone `[[test]]` binaries across 10 toolkits (`martensite-tkfillet`, `martensite-tkbool`, `martensite-tkbo`, `martensite-tkernel`, `martensite-tkdestep`, `martensite-tkhlr`, `martensite-tkoffset`, `martensite-tkdeiges`, `martensite-tkv3d`, `martensite-tkgeombase`) into their existing `tests/toolkit.rs` executables.

### Fixed

- Fixed `ChFi3d` filleting failures and 4-sided corner patch tolerance inflation in `martensite-tkfillet` and `martensite-tkgeomalgo` (#663): added a face-overflow keep-edge (`SurfRst`) start fallback (`start_sol_overflow`) and corner-closing support (`find_face_surf_rst`, consumed-flank removal, obstacle-vertex/shared-edge snapping, and in-place bounded BSpline fillet extension for cork intersections); guarded empty curve-on-surface projections in `GeomPlateBuildPlateSurface::project_curve` so `reproject_on_approximation` runs instead of throwing `Standard_NoSuchObject`; extended `inters_update_on_same` and `at_end` / `one_corner` fallbacks for drafted and previously filleted corner vertices; and tightened the `GeomPlateMakeApprox` G0 criterion threshold in `cn_crn::plate_store::approximate` from `10 * g0_error` (`nbmax = 9`) to `1.5 * g0_error + tol` (`nbmax = 16`).

## [0.18.0] - 2026-12-02

### Added

- Added the recurring kernel API benchmark suite in `scripts/bench` wired into `cargo xtask bench` (`--filter`, `--warmup`, `--iters`, `--json`, `--save`, `--compare`), plus `BRepTVertex::with_points` in `martensite-tkbrep` for zero-clone vertex point representation reads (#659).
- Added `martensite_tkernel::storage::write_general` for stack-buffered, zero-allocation `%g` float streaming to any `std::io::Write` sink (#658).

### Changed

- Completed Passes 13–16 of the behavior-preserving hot-path optimization sweep across `martensite-tkernel`, `martensite-tkmath`, `martensite-tkbrep`, `martensite-tktopalgo`, `martensite-tkshhealing`, `martensite-tkmesh`, `martensite-tkbool`, `martensite-tkbo`, and `martensite-tkdeply`: formatted `%g` floats in place in a single stack buffer with an exact zero and small-integer fast path in `number_text`; shrank `KronrodSingleIntegration` stack quadrature tables to compact half-tables and indexed slices directly; cached 2D elementary pcurves, non-span `u_integration_order`, planar normals, and constant-V sphere `sincos` in `BRepGPropFace`/`BRepGPropTFunction`/`BRepGPropUFunction`; replaced `TEdge::curves()` and `TVertex::points()` `Vec` clones with `with_curves`/`with_points` across BRep/BinTools serialization, `BRepGraphInc`, `nurbs_convert`, `BRepCheck`, `ShapeFix_EdgeConnect`, and `CorrectPointOnCurve`; replaced Delaunay `links_connected_to` `List<i32>` clones with stack-backed `NodeLinkBuffer` and single-lock domain element walks; batched PLY vertex lines into single writes; and switched remaining `is_bound` double lookups in `tktopalgo`, `tkshhealing`, `tkmesh`, and `tkbool` to single-lookup `seek`/`change_seek`/`try_emplaced` (#659). Measured incremental results are recorded in `docs/features/api-benchmark-sweep/benchmarks.md`.
- Extended the behavior-preserving hot-path optimization sweep across `martensite-tkernel`, `martensite-tkbrep`, `martensite-tktopalgo`, `martensite-tkbo`, `martensite-tkoffset`, `martensite-tkmesh`, `martensite-tkfeat`, `martensite-tkhlr`, `martensite-tkfillet`, `martensite-tksketch`, `martensite-tksketch3d`, `martensite-tkcdf`, `martensite-tklcaf`, `martensite-tkcaf`, `martensite-tkxcaf`, `martensite-tkvcaf`, `martensite-tkexpress`, `martensite-tkde`, `martensite-tkrwmesh`, `martensite-tkdestep`, `martensite-tkdeobj`, `martensite-tkdeply`, `martensite-tkservice`, `martensite-tkv3d`, `martensite-tkmeshvs`, `martensite-raster-core`, `martensite-geometry-raster`, `martensite-render-core`, and `martensite-webgpu`: zero-allocation `IoStream::insert_real`, OBJ/PLY vertex streaming, XML/JSON/DE serialization, `TEdge::with_curves` and `downcast_ref` borrowing, single-lookup `DataMap::seek`/`change_seek`/`try_emplaced` and `HashMap::entry` caches, cached `SegmentSelector` endpoints and `BRepCheck_Result::own_list`, pre-allocated texture/CDF/mesh-edge buffers, and zero-copy `Cow::Borrowed` RGBA8 texture uploads in `martensite-webgpu`.
- Optimized hot paths across `martensite-tkernel`, `martensite-tkmath`, `martensite-tkg2d`, `martensite-tkg3d`, `martensite-tkbrep`, `martensite-tkgeombase`, `martensite-tkgeomalgo`, `martensite-tktopalgo`, `martensite-tkbool`, `martensite-tkbo`, `martensite-tkoffset`, `martensite-tkshhealing`, `martensite-tkxsbase`, `martensite-tkdestl`, `martensite-tkdestep`, and `martensite-tkdeiges` without changing observable behavior or corpus replay outputs: `OnceLock`-cached `BaseAllocator::common`/`global_heap`, hybrid binary/Lehmer `BigInt` GCD and in-place Bernstein/Taylor-shift arithmetic in `predicates::roots`, read-lock fast paths and single-`dynamic_type()` dispatch in geometry adaptors, fused slice-based least-squares assembly in `app_par_curves` and `app_cont`, single-lock `BRepTool` and `ReShape` lookups, `DataMap::seek()` replacing discarded `Failure` allocations, direct `MakeShapeOnMesh` in `StlApiReader`, zero-allocation `IgesDataIgesWriter::print` and ASCII BRep `IoStream::insert_bytes`, and shared `Arc<[u8]>` STEP/IGES file parameters. Benchmark measurements are recorded in `docs/features/api-benchmark-sweep/benchmarks.md`.

### Fixed

- Fixed `BezierPairGeometricReport` (`PlanarProofVersion::GeometricCompositeV6`) in `martensite-tkmath` rejecting curves with non-unit positive weights, which forced every circular arc, circle, and rational curve pair in `build_planar_regions_with_proof_and_cancel` onto the algebraic fallback solver; all four exact geometric leaves (box exclusion, hull exclusion, endpoint sector, and monotone self-injectivity) now admit strictly positive finite weights (#655).

## [0.17.0] - 2026-11-29

### Added

- Added WGSL lighting generation (`cargo xtask shaders [--check]`) that translates the Vulkan reference `lighting.frag` (Phong-family and OpenPBR v1.1 with `MARTENSITE_SURFACE_FAMILY`) through `naga` into `crates/martensite-webgpu/src/shaders/generated/lighting_{phong,pbr}.wgsl`, keeping one source of truth for lighting equations across Vulkan and WebGPU (#649, #650).
- Added `RenderDeviceBackend::render_shadow_maps` and `GpuShadowMaps` in `martensite-render-core`, implemented by `WebGpuRenderer` to render and quantize shadow-map depth layers directly into a GPU-resident `R32Float` 2D array in one submission without CPU readback (enabling shadow maps on `wasm32` and removing host readback overhead on native) (#650).

### Changed

- Changed `martensite-webgpu` internal/public GPU layout types (`GpuDrawUniforms`, `GpuSceneLightsAndClips` → `GpuSurfaceClips`, removed `SHADOW_DEPTH_WGSL`, added `DEPTH_READBACK_WGSL` and `MSAA_FLIP_WGSL`) to bind the generated Vulkan reference lighting, cleared OpenPBR environment, and shadow-map array (#649, #650).

### Fixed

- Fixed `martensite-webgpu` drawing differently from the Vulkan reference across all 35 Vulkan parity cases (#649, #650): lit surfaces evaluate the generated Vulkan reference Phong, Gouraud, flat, and OpenPBR v1.1 modules with the cleared OpenPBR environment (`PbrEnvironment::cleared`); surface textures modulate before emission (Phong) and on base color/opacity (OpenPBR) with sRGB and `SurfaceSamplerPolicy` wrap/filter matching; lines draw as one-pixel device lines with window-axis stipple phase and `WideLineReplay` viewport shifts; draws apply ordered `PolygonOffsetState` depth bias; independent-depth layers reset depth mid-pass; `WebGpuDeferredFrame` reads back real 24-bit unorm depth for `CapturePlanes::ColorAndDepth`; and 4x MSAA emulates Vulkan's Y-mirrored sample positions via a Y-flipped render and bit-exact `Rgba8Unorm` flip pass.
- Fixed `martensite-webgpu` converting and uploading every raster image (glyph atlas, marker sprite) again for each draw call, which cost about 115 ms per input event in the browser; each immutable image is now uploaded once and reused while its texels are shared (#648).
- Fixed `martensite-webgpu` clipping every depth-tested draw (shaded solids, sketch lines, profiles) in the browser: clip positions keep the OpenGL depth range that the Vulkan backend accepts through `VK_EXT_depth_clip_control`, so WebGPU now remaps them to its 0..w range with the same window depth `(z + 1) / 2` (#647).

## [0.16.2] - 2026-11-28

### Added

- Added the macOS AppKit backend of `martensite-tkservice`: `CocoaWindow` now creates, wraps, maps, resizes, titles and invalidates real `NSWindow`/`NSView` objects (top-left screen coordinates, Retina backing-pixel sizes, OCCT's 2-pixel `DoResize` border rule), `CocoaLocalPool` pushes and drains real autorelease pools (safely when dropped out of order), and `CocoaWindow::metal_layer` installs the `CAMetalLayer` Vulkan presents to. Every AppKit call goes through the new `CocoaAppKitCalls` seam (`CocoaWindow::create_with`, `CocoaWindow::wrap_view_with`), which answers queries only on the main thread and queues mutations made elsewhere to it. The native checks run with `--features appkit-integration-tests --test appkit_window`.
- Added `AspectDisplayBackend::AppKit`; on macOS `AspectDisplayConnection` now connects (as OCCT's native macOS build, it stores the display without a socket) instead of raising `Standard_NotImplemented`.
- Added Vulkan presentation on macOS: the Metal surface factory creates `VK_EXT_metal_surface` surfaces from a `CocoaWindow`'s `CAMetalLayer` on MoltenVK, and the surface lease keeps that layer alive until the surface is destroyed. The `metal_window_presentation` example opens a Cocoa window with a shaded B-rep viewport, checks the presented frame for lit geometry and turns the camera (`cargo run -p martensite-vulkan --example metal_window_presentation`).
- Added floating-point trap control on macOS (`Osd::set_floating_signal`, `Osd::to_catch_floating_signals`) through `fegetenv`/`fesetenv`: the x87 control word and MXCSR on Intel Macs; on Apple Silicon the FPCR trap-enable bits are set and read back, but because Arm makes trapped floating-point exceptions optional the trap-control capability is reported as absent there.

### Fixed

- Fixed `install-macos.sh` stopping before the Rust toolchain when a Homebrew upgrade fails (such as `vulkan-tools`, whose source build needs full Xcode's `ibtool` on Intel Macs); the installed version is kept and the final verification still checks every tool.

## [0.16.1] - 2026-11-28

### Fixed

- Fixed `WebGpuWindowPresenter::present_texture` in `martensite-webgpu` skipping browser canvas presentation when the WebGPU surface format (`Bgra8Unorm` / `Rgba8Unorm` / `Bgra8UnormSrgb`) differs from the offscreen `Rgba8UnormSrgb` color target, adding a format-preserving fullscreen blit pass (#642).

## [0.16.0] - 2026-11-27

### Added

- Added the ASWF OpenPBR Surface v1.1 material model (`OpenPbrMaterial` and its nine parameter groups `OpenPbrBase`, `OpenPbrSpecular`, `OpenPbrTransmission`, `OpenPbrSubsurface`, `OpenPbrCoat`, `OpenPbrFuzz`, `OpenPbrThinFilm`, `OpenPbrEmission`, `OpenPbrGeometry`) with domain validation, 26 calibrated `Graphic3dNameOfMaterial` presets, texture units `Unit5` through `Unit12`, `Graphic3dToneMappingMethod::{AgX, Aces}`, and `Graphic3dRayTracingBackend` in `martensite-tkservice` (#623).
- Added the `cargo xtask shaders [--check]` SPIR-V shader build gate, unified 256-byte `OpenPbrGpuMaterial` struct, pure-Rust OpenPBR v1.1 reference equations (`openpbr_math`), deterministic multi-scatter GGX / 3D dielectric / Charlie sheen / Airy thin-film LUT generators (`openpbr_luts`), 2D HDR environment Vose alias importance table (`openpbr_env_cdf`), and `RGBA16F` HDR IBL specular baking in `martensite-vulkan` (#624).
- Added full ASWF OpenPBR Surface v1.1 real-time rasterization (`shaders/openpbr/openpbr_raster.glsl`) covering EON Oren-Nayar diffuse, F82 conductor tint, Airy thin-film iridescence, anisotropic GGX, clear coat with Beer-Lambert tint, coat darkening (Eq. 64-70), coat roughening (Eq. 73), coat TIR IOR modulation (Eq. 60/74), Charlie microfiber fuzz, thin-walled/solid transmission, subsurface scattering, and `VulkanRenderer::tonemap_hdr` for GPU AgX, ACES, and Filmic tone mapping (#625).
- Added Vulkan hardware ray tracing (`VK_KHR_deferred_host_operations`, `VK_KHR_acceleration_structure`, `VK_KHR_ray_query`, and Vulkan 1.2 `bufferDeviceAddress`) with compacted BLAS caching (`BlasCache`), per-frame TLAS building, `RenderDeviceLimits::{has_hardware_ray_tracing, has_ray_query, min_as_scratch_alignment}`, explicit `RenderPortabilityFailure::MissingDeviceFeature` refusal when `HardwareRayQuery` is requested on non-RT devices, and automatic software-BVH compute fallback (`pathtrace_sw.comp`) for Mesa lavapipe and non-RT GPUs (#626).
- Added the unified OpenPBR Surface v1.1 compute path tracer (`pathtrace_hw.comp` / `pathtrace_sw.comp`) with solid and thin-walled glass, Beer-Lambert volume absorption/scattering, Abbe chromatic dispersion, bounded random-walk subsurface scattering, and a 3-pass compute SVGF spatiotemporal denoiser (`svgf_reproject.comp`, `svgf_atrous.comp`, `svgf_compose_tonemap.comp`) (#627).
- Added physical-oracle, white-furnace, 10-material canonical showcase, hardware-vs-software parity, SVGF variance reduction, GPU HDR tone-mapping, determinism, and Khronos validation tests (`crates/martensite-vulkan/tests/openpbr_and_raytrace.rs`) alongside feature documentation and benchmarks in `docs/features/openpbr-raytracing/` (#628).
- Added isolated multi-threaded `wasm32-unknown-unknown` (`+atomics`, `+bulk-memory`, `+mutable-globals`) toolchain pinning (`scripts/build/wasm-toolchain.toml`), license audit policy updates (`deny.toml`), architecture decisions (`docs/architecture/decisions/{pure-rust-ieee-remainder,wasm32-atomics-worker-pool,wasm-realm-confinement,render-core-and-webgpu-policy}.md`), and Phase 0 headless Chromium validation (`docs/features/webassembly-webgpu/phase-0-spike.md`) (#630).
- Added pure-Rust IEEE 754 `remainder` in `martensite-cmath` and multi-threaded browser WebAssembly support across the kernel and exchange crates: `MonotonicInstant`, `unix_timestamp`, and the pre-warmed Web Worker pool (`init_wasm_worker_pool`, `WasmWorkerPool`, `Parallel::scope_or_pool`) in `martensite-tkernel` (#631).
- Added browser canvas windowing (`WasmWindow::from_offscreen_canvas`, `WasmWindow::from_html_canvas`, `RealmHandle<T>`), W3C DOM pointer/wheel/touch/keyboard/resize dispatch, `AspectDisplayBackend::WebBrowser`, pure-Rust WOFF1 decoding and `swash`/`skrifa` glyph rasterization, and in-memory `FontFontMgr::register_font_bytes` in `martensite-tkservice` (#632).
- Added the zero-`unsafe` `martensite-render-core` crate extracting backend-agnostic Graphic3d lowering, `RenderFrame`, `Graphic3dRenderDriver`, `Graphic3dRenderView`, `RenderDeviceBackend`, `RenderWindowPresenter`, `RenderDeferredFrame`, and `AsyncReadbackState` out of `martensite-vulkan` while preserving full `martensite-vulkan` re-export compatibility (#633).
- Added the zero-`unsafe` `martensite-webgpu` crate implementing `RenderDeviceBackend` and `RenderWindowPresenter` on WebGPU Core (`wgpu 30.0.2`) for browser WebAssembly (`OffscreenCanvas` / `HtmlCanvasElement`) and native desktop GPUs, covering Unlit, Blinn-Phong, and OpenPBR Surface v1.1 shading, barycentric mesh edges, instanced wide/stippled lines and point sprites, fragment clipping chains, `Depth24PlusStencil8` stencil capping, `Depth32Float` PCF shadows, 4x MSAA, Weighted Blended OIT, `RenderShaderGrid`, compute placement culling, `WebGpuRealm<T>` checked thread-affinity confinement, and `WebGpuRenderViewExt::capture_async` (#634).
- Added WebGPU Phase 2 visualization parity: compute OpenPBR ray and progressive path tracing (`raytrace_render.wgsl`, `raytrace_display.wgsl`), stereo pair composition and subview blits (`stereo_subview.wgsl`), and WGSL user shader program registration (`RenderUserProgramLibrary::insert_wgsl`, `WgslUserProgram`) with typed `RenderUserProgramFailure::SpirvUnsupportedOnWebGpu` refusal for SPIR-V-only programs (#635).
- Added the `cargo xtask wasm-check` build gate, `wasm-time-guard` PR linter, `wasm-check` CI workflow job, headless Chromium E2E and benchmark harness (`tests/wasm_e2e/`), cross-browser capability matrix (`docs/features/webassembly-webgpu/CAPABILITY-MATRIX.md`), and measured Chromium baseline evidence (`docs/features/webassembly-webgpu/EVIDENCE.md`) (#636).

### Changed

- Migrated `Graphic3dMaterialAspect`, `XCAFDocVisMaterial`, `RenderMaterial`, and `martensite-tkv3d` shading styles from legacy OCCT metallic-roughness PBR and BSDF structs to `OpenPbrMaterial` and `OpenPbrGpuMaterial` (#623, #624, #625).

### Removed

- Removed legacy OCCT PBR and BSDF types (`Graphic3dPbrMaterial`, `Graphic3dBsdf`, `Graphic3dFresnel`, `RenderMaterialPbr`), legacy PBR GLSL shaders and static `env_lut.bin`, and the legacy fragment-shader raytracer (`raytrace_render.frag`, `raytrace_smooth.frag`, `raytrace_display.frag`, `raytrace_base.glsl`, `pathtrace_base.glsl`, `backend/raytrace_pipeline.rs`, FSAA/adaptive fragment raytrace passes). Callers migrating from `Graphic3dPbrMaterial` or `Graphic3dBsdf` should construct `OpenPbrMaterial` via `Graphic3dMaterialAspect::openpbr_material` / `set_openpbr_material` (#623, #624, #627).

### Fixed

- Fixed spurious `ExceptionalFiber` refusals during planar-region Bézier pair elimination when the leading `u`-coefficients share a non-constant polynomial factor (such as non-dyadic circles on translated planes where opposite quarter arcs round asymmetrically), allowing `build_planar_regions` to certify translated circles across all proof versions (#619).

## [0.15.0] - 2026-11-27

### Added

- Added Wave 4 polish, micro-optimization, and extension contracts: origin-based stream seeking (`SeekOrigin`, `seek_from_origin`), `CheckedBorrowedInput`, `OwnedDynamicRootView`, multi-level `ExceptionAncestry`, and `GapCleanupPolicy` in `martensite-tkernel` (#96, #115, #116, #145, #373); `FontConsumedCoverage` and `FontOperationResult<T>` in `martensite-tkservice` (#341); `ConicalSourceReceipt`, O(log N) `OrderedContactIndex`, and `NormalizedPolynomialCache` in `martensite-tkgeomalgo` (#497, #511, #512, #527, #564, #565); `VendorShapeAdapter` for named external B-rep imports in `martensite-tkdestep` (#545); and Wave 4 optimization/hygiene notes (`docs/architecture/wave-4-optimizations-and-hygiene.md`).

- Added Wave 3 surface, STEP/IGES exchange, validation, meshing, viewport, and CI contracts: explicit repair-on-copy (`repair_on_copy`) in `martensite-tkshhealing` (#57), checked STEP exchange with diagnostics and per-face identity mapping (`export_step_checked`, `import_step_checked`) in `martensite-tkdestep` (#58, #59), localized changed-entity validation (`validate_changed_entities`, `validate_full_publication`), phased `ImprintGlueSelectPipeline` with verified coincidence hints, and per-operation tolerance-growth measurement in `martensite-tkbo` (#16, #24, #42, #213), transitive `CoincidenceClassSet` in `martensite-tkmath` (#34), homogeneous `RationalBezierPatch` de Casteljau bounds without near-unit weight demotion and independent SSI corpus in `martensite-tkgeomalgo` (#37, #39, #464), non-destructive `MeshReuseCache`, `measure_achieved_deflection`, and safe `RetainedSlotPool<T>` in `martensite-tkmesh` (#32, #104), checked batch point projection (`project_world_points_checked`), `PreviewCapturePlan`, and `ChildViewComposition` in `martensite-tkv3d` (#308, #504, #505), embedded Western glyph fallback in `martensite-tkservice` (#575), workspace `unsafe` soundness audit (`docs/architecture/safe-toolkit-unsafe-audit.md`, #83-#90, #95, #109, #171, #184, #573), and integration-test-only affected-package isolation in `martensite-build` (#492).

- Added Wave 2 modelling contracts, corpora, and performance improvements: conical helix D2 sign fix (#614), predicate policy ADR & stress corpus (#33, #36), SSI and 2D curve intersection completeness receipts (#38, #568), thread-safe `getaddrinfo` IPv4 resolution (#150), serialized `Launcher::perform_job` (#106), non-destructive `Free`-flag preservation (#461), content-addressed `GeometryRevision` (#28), `Send` bounds on Boolean operations and multi-threaded determinism checks (#64, #66), `ProgressScope` null-range fast path, `DynamicArray` power-of-two shift/mask indexing, and map `push_front` optimizations (#590, #589, #587, #591, #583), deterministic parallel face meshing and cancellation verification (#55, #56), font underline/strike-through metrics and multi-run `FontTextFormatter::append` fixes (#578, #576, #510, #388), `HistoryGraph::compose` and strict `HistoryCoverageReport` (#19), `ToleranceCapPolicy` (#23), `BooleanContext` (#41), `PersistentBodyArchive` (#495), extrusion uncertainty attribution (#494), `extrude_tapered` (#463), `CheckerSI` face observation coverage (#421), seeded Boolean corpus (#3, #40), owned blend corpus and `TwoStageBlendBuilder` (#45, #46), `OffsetConfigurationClassifier` and offset corpus (#48, #49, #50), and checked guided spline-rail solid loft (#616).

- Added `OperationError`, `HistoryGraph`, and sealed `OperationResult` in `martensite-tkbrep::operation`, wired into `BRepPrimAPIMakePrism::execute_operation` and `BRepAlgoAPIBuilderAlgo::seal_result` (#6, #18, #27).

- Added immutable, lock-free published geometry (`PublishedCurve2d`, `PublishedCurve3d`, `PublishedSurface`) and copy-on-write builders in `martensite-tkg2d` and `martensite-tkg3d` (#65).

- Added `GeneralFuseBlendAssembler` in `martensite-tkfillet` to assemble filleted and chamfered solids through `BRepAlgoAPIBuilderAlgo` with unified history and sealed results (#44).

- Added `Graphic3dRenderView::try_present` and `capture_color` for checked interactive presentation without mandatory per-frame CPU readback (#501).

- Added certified Bernstein orthogonality root isolation for B-spline and Bézier point-to-curve extrema so interior minima are never silently omitted (#462).

- Added the `global_state_guard` CI check in `martensite-build` and moved `BlendFunc` scratch state out of `thread_local!` into per-instance fields (#62).

- Added built-in allocator fast-path dispatch with direct `std::alloc` provenance in `martensite-tkernel` (#584).

- Added the deep isolation test suite (`deep_isolation`) covering source vertex, tolerance, and location mutations after Boolean success, failure, and cancellation (#25).

- Added the two-process byte-for-byte determinism gate (`two_process_determinism`) and `HashMap`/`HashSet` determinism audit (`docs/features/determinism/hashmap-audit.md`) (#53).

- Added the written thread-safety contract, public type classification manifest (`docs/architecture/thread-safety-manifest.tsv`), compile-time `Send`/`Sync` assertions, and CI manifest check in `cargo xtask` (#61).

- Added an opt-in `sanitizer` workflow dispatch mode and `ToolkitBorrowedJobs` ThreadSanitizer control in the CI planner for `martensite-tkernel` borrowed-job migration and thread lifecycle tests (#110).

- Added native three-station planar Curve On Face with a matched quadratic edge and pcurve (#611).

- Added an explicit Radius continuation for supported free sketch arcs through an exact half turn (#611).

- Added native four-station Curve On Face on bounded planar trims and Point On Face on full non-pole spherical bands (#611).

- Added directed line-to-arc tangency at a shared endpoint with separate authored and retained circular-jet checks (#611).

- Added source-bound Point On Face on finite cylindrical walls and directed tangency from a line to a four-station fit cubic (#611).

- Added certified normal extrusion from a closed mixed quarter-arc profile in either direction (#611).

- Added native pitched-table and flat-end helix wires and checked Cartesian, cylindrical and spherical equation curves (#611).

- Added exact line splits on supported cylindrical walls and one interior UV aperture and live Include for named straight edges with rebind and detachment (#611).

- Added driving Radius, Equal Radius and Fix Arc for supported midpoint-witness arcs, and native mixed line and circular-quarter wire export (#611).

- Added directed tangent and G2 relations at supported control-cubic endpoints and native Section of finite planar faces by a work plane (#611).

- Added point and straight-curve attachment to supported trimmed planar faces, exact planar line splits, and axial line projection onto supported trimmed cylinder walls (#611).

- Added checked cylindrical and conical helix construction, analytic pitch-table and flat-end laws, and normalized Sketch3D point, polyline, drawing-edge and fit-cubic imports (#611).

- Added the constraint solver toolkit for residual equations, numerical rank analysis, coordinate preferences, and bounded Sketch3D drag previews (#611).

- Added immutable model-space point and line sketches with atomic edits and exact minimum-length checks (#611).

- Added preferred cursor motion for feasible underconstrained Sketch3D previews, with bounded work and a checked settlement report (#611).

- Added revision-bound point classification against a located native planar solid face with an outer trim and one convex hole (#611).

- Added frozen spatial sketch points with captured source revisions and explicit detachment (#611).

- Added ordered spatial line wires with exact authored contact checks, detached BRep export, and point and edge bindings for Sweep and Loft (#611).

- Added spatial circular arcs placed through an interior point or from a center and oriented plane, with directed trim and point-fit checks (#611).

- Added construction roles for spatial lines and arcs. Construction lines remain available to the sketch solver and are excluded from model wires (#611).

- Added the analytic finite planar spiral with signed radial pitch, independent rotation sense, and checked derivatives (#611).

- Added checked translation and rotation of spatial point selections with constraint preservation and bounded placement error (#611).

- Added checked replay of saved spatial relations and anchors, with historical session stamps for frozen source points (#611).

- Added parting silhouettes on supported planar and cylindrical faces, with rim and exclusion rules, detached curves, and source occurrence provenance (#611).

- Added ordinary extrusion from certified coplanar Sketch3D line wires with detached history and volume bounded on the retained native trims (#611).

- Added rounded sheet and solid Sweep for a centered rectangular Sketch3D section and a three-leg orthogonal path, with certified native traces and solid volume (#611).

- Added ruled solid lofts between corresponding closed Sketch3D line sections, with detached native history and certified volume on retained trims (#611).

- Added directed axis and plane parallelism, perpendicularity, equal length and driving angles for spatial lines (#611).

- Added point-on-line and directed colinear constraints with exact incidence checks and bounded continuation across solver frames (#611).

- Added open clamped spatial control cubics with certified regularity and exact binary64-rounded position and derivative evaluation (#611).

- Added spatial fit cubics that retain four authored stations, with checked parameter spacing, interpolation error and analytic station sensitivities (#611).

- Added tangent quarter-circle bends at exclusive orthogonal cardinal corners, with separate radius, position and tangency checks (#611).

- Added exact work-plane splits for spatial lines with ordered fragment history and bounded cut placement (#611).

- Added Trim and Extend for spatial lines with exact crossings, bounded placement and source parameter history (#611).

- Added mirror copies of spatial points and directed lines, preserving roles and recording source identities and certified placement bounds (#611).

- Added explicit full-turn cylinder and cone bands with authored rim history and paired native seams (#419).

- Added rectangular and curved apertures across native seams in full-turn cylinder and cone bands, with exact authored split intervals and stable replay (#419).

- Added certified cylindrical bosses and pockets for selected full cylinders, including multiline glyph contours and source-bound seam and topology history, and typed proof refusals with authored identities (#420, #425).

- Added a per-operation worker limit for certified cylinder attachments so applications could reserve CPU time for interactive edits (#425).

- Added fixed points and lines, coincident points, directed parallel lines, and driving lengths for spatial sketches with bounded drag and independent geometry checks (#611).

- Added source-bound radial motion and stock-contact bounds for stored cylindrical ruled sides (#420).

- Added checked cylindrical and conical normal extrusions for mixed line, clamped spline, circular and elliptic boundaries, including rotated axes and sewn endpoints, with directed holes, signed normal depths, original parameter history and certified material measurements (#418).

- Added wrapped cylinder and cone profiles for weighted Bernstein spans with a proven same-parameter polynomial identity and source-bound planar evidence (#418).

- Added per-window mailbox presentation for synchronized native views, with FIFO fallback (#420).

- Added exact support-member bindings for applications that preserve their own names through wrapped cylindrical and conical bosses and pockets (#420).

- Added an opt-in certified conical-frustum attachment that published the final solid and its authored history in one operation, with typed stock and decoded coverage failures (#419).

- Added an opt-in transported cone extrusion selector that certified decoded cap material from its directed outer and hole cycles and reported the work charged to the operation (#425).

- Added an opt-in transported cone extrusion selector that certifies authored planar material with GeometricCompositeV6 and reports its share of the integration allowance (#425).

- Added borrowed comparison methods for captured Bézier pair and self-query sources, so planar certificate rebinding can compare the operands without recopying their control points or weights (#419).

- Added a caller-owned `CylinderAuthoringChart` that opens the selected support once and reuses its face and radius for repeated hit development during sketch editing (#420).

- Added exact native side and periodic cap validation to the opt-in directed cone atlas, including certificate reuse after rigid placement (#419).

- Added an opt-in connected cone atlas that extruded profiles wider than one revolution and certified separation of the decoded solids (#419).

- Added family-wide periodic cone cap certification with shared planar evidence and accounted probe refusals (#419).

- Added cone atlas spatial certification that combines filled-reference error with decoded cap and ruled-side correspondence (#419).

- Added filled cone reference displacement and signed-volume certification under one arithmetic allowance (#419).

- Added periodic clearance under a caller's remaining arithmetic allowance, with work receipts for refusals (#419).

- Added certificates for cone cap separation throughout interpolation and bounded reference volume (#419).

- Added decoded cap contour join certificates across separate local cone charts (#419).

- Added bounded automatic planning of local cone charts over an exact dyadic cover of a Bézier span (#419).

- Added source-bound cone chart certificates for dyadic intervals of authored Bézier curves (#419).

- Added an opt-in placed cone validation mode that rebinds the canonical self-intersection certificate (#425).

- Added an opt-in cone work grant based on the captured profile’s angular extent and span count (#425).

- Added wrapped bosses and pockets on supported shaped cylinder and cone trims (#420).

- Added bounded inner support trims to wrapped cylinder and cone features, including profiles away from existing bores (#420).

- Added non-destructive wrapped bosses and pockets on selected conical trim bands, with validated solid output, composed history and deterministic replay (#420).

- Added cone-normal tools checked against selected partial and full conical trim bands, with whole-profile and retained cap footprint evidence (#420).

- Added revision-bound conical face attachments and reusable native hit development with explicit seams and bounded Cartesian coordinates (#420).

- Added wrapped cone extrusion in oblique frames with explicit chart angles, certified world-space bounds and detached native exports (#418, #425).

- Added separate certified cone charts for disconnected regions whose combined authored angular lift exceeds one physical revolution (#418, #419).

- Added an opt-in conical chart centered on the selected profile, so normal extrusion could cross the datum-centered angular cut within one physical revolution (#418).

- Added opt-in 4096-span conical family admission and captured-input aggregate work requests with a 16-million ceiling, source-bound receipts and unchanged one-million primitive limits while retaining earlier defaults and replay (#425).

- Added conical integration behavior 2 with outward bounded accumulation and typed actual-work failures while retaining version 1 defaults and replay (#570).

- Added the opt-in `GeometricCompositeV6` planar-proof selector with exact source-bound geometric pair certificates, general-solver fallback and bounded integral evidence (#418).

- Added canonical single-chart conical normal extrusion for solved polynomial profiles with holes, using shared keyed construction and returning separate reference, storage and measure bounds, authored history and detached exports, with opt-in positive-X domain-policy and composite-UV entries retaining legacy replay (#418).

- Added revision-bound footprint checks for rectangular cylindrical trim bands, including full bands with a paired native seam (#420).

- Added normal extrusion tools checked against the authored and fitted cap footprints of a selected cylindrical trim band (#420).

- Added non-destructive wrapped bosses and pockets on cylindrical trim bands, with validated solid output and composed Boolean history (#420, #425).

- Added revision-checked extraction of the extrusion chart from a saved cylindrical face, so edits could reuse the selected face's native location, axes and radius (#420).

### Changed

- Changed Booleans (`BOPAlgoBuilder`, `BOPAlgoPaveFiller`, `BRepAlgoAPIBuilderAlgo`) and lofts (`BRepOffsetAPIThruSections`, `BRepFillGenerator`) to be non-destructive by default (`non_destructive: true`, `mutable_input: false`) (#26).

- Optimized hot paths across foundation, geometry, B-rep, meshing, healing, Booleans, fillet/offset, visualization, application framework, and data exchange toolkits against OCCT p95 baselines: stack-allocated spline caches, quadrature tables, and Bernstein/least-squares buffers (`martensite-tkmath`, `martensite-tkg2d`, `martensite-tkg3d`, `martensite-tkgeombase`, `martensite-tkgeomalgo`, `martensite-tktopalgo`), lock-free `shape_type()` and zero-clone `BRepTool` curve queries including lazy-projection `curve_on_surface_by_index` (`martensite-tkbrep`), lock-free `AtomicU8` `MeshLinkKey` and zero-copy 2D `CellFilter` (`martensite-tkernel`, `martensite-tkmesh`), lazy `ReShape::empty_copied` (`martensite-tkshhealing`, `martensite-tkbrep`), read-lock zero-copy `Graphic3dCamera::project` (`martensite-tkservice`), single-lock `TdfLabel::find_child` (`martensite-tklcaf`), and chunked/direct-buffered ASCII STL, OBJ, and PLY writers (`martensite-tkdestl`, `martensite-tkdeobj`, `martensite-tkdeply`).

### Fixed

- Ran shared Vulkan support controls in one owning test binary, preserving distinct native regressions and worker identities (#471).

- Detached non-destructive `BRepAlgoAPIBuilderAlgo` Boolean results with a deep copy and merged copy history so later source vertex or location mutations cannot invalidate completed results (#457).

- Replaced `BaseAllocator`'s inner `Box<AllocatorFacadeFields>` with `Arc<AllocatorFacadeFields>` to fix a Stacked Borrows violation detected by Miri under `allocator-api2` and added Miri-verified `Send`/`Sync` audit tests for all audited collection and allocator implementations (#63).

- Normalized finite nonzero `Direction3`, `Direction2`, `Vector3`, `Vector2`, `Xyz`, and `Xy` inputs without squared-norm overflow or underflow, and rejected zero and non-finite inputs (#550).

- Excluded planar-face restriction edges from Exact HLR smooth 3D outline compounds by default while keeping legacy planar restriction replay selectable through `OutlineClassificationBehavior::LegacyPlanarRestrictionsV1` (#612).

- Preserved incident edge maximum tolerance instead of summing edge tolerances when storing 2D offset intersection vertices, preventing thick-solid shell operations from widening exact cube vertex tolerances (#554).

- Enforced admitted `VK_KHR_line_rasterization` device extension gating through `LineCapabilities::enabled_extension` before `vkCreateDevice` (#382).

- Isolated Contap surface sampling per operation and made contour diagnostics opt-in through the caller's writer (#611).

- Fixed section ancestry queries for boundary-coincident edges with a unique source face on each operand (#613).

- Enabled wrapped bosses and pockets on indirectly parameterized cylindrical sides from planar circle extrusions, with the original seam, trim checks and feature history preserved (#600).

- Fixed directed cone extrusion on radial spans with exact constant non-unit Bézier weights by certifying the native unit-weight representation (#536).

- Avoided duplicate rational interval arithmetic when measuring exact point contacts while preserving native parameter values and errors (#569).

- Reused immutable occurrence and history checks within validated owned-profile graph batches without a per-view cache allocation, while preserving live alias validation and per-domain source and policy checks (#572).

- Rejected non-passing ordered native reports before cone publication while preserving valid non-exact native-search coverage and original diagnostics (#560).

## [0.14.2] - 2026-11-25

### Added

- Added first-class native Wayland support in parallel with X11 on Linux, preferring native Wayland over XWayland whenever `WAYLAND_DISPLAY` is set. `martensite-tkservice` adds `AspectDisplayBackend`, explicit Wayland and X11 constructors on `AspectDisplayConnection`, dynamic loading of `libwayland-client.so.0` and `libxkbcommon.so.0`, and `wl::WlWindow` (`xdg-shell`, optional server-side decorations, keyboard and pointer input). `martensite-vulkan` adds `RenderSurfacePlatform::Wayland`, enables `VK_KHR_wayland_surface` and `VK_KHR_xlib_surface` in parallel on Linux instances, and dispatches surface creation per window display backend (#605).

### Fixed

- Removed Intel macOS from release validation after repeated hosted runner disconnects. The release gate covers Linux x86_64, Apple Silicon and Windows x64 (#602).

## [0.14.1] - 2026-11-25

This is the first published 0.14 release. **BREAKING** public Rust API
changes and migration notes are listed in the [0.14.0 changelog](https://github.com/Oblikovati/Martensite/blob/v0.14.0/CHANGELOG.md#0140---2026-11-24).

### Fixed

- Corrected Windows OCCT parity test fixtures so the release workflow can validate the 0.14 SDK (#598).

## [0.14.0] - 2026-11-24

### Added

- Added `Graphic3dCView::structure_update` and `Graphic3dStructureManager::update_structure`. A structure or group update now also gives each view the layer of the updated structure, or every layer when other structures connect it. The update invalidates the same bounding boxes as before (#594).
- Added `graphic3d_cview_invalidate_z_layer_bounding_box`, the base body of `Graphic3dCView::invalidate_z_layer_bounding_box` for a view that overrides it (#594).
- Added `Graphic3dCamera::un_projection`, which returns the inverse matrices of `un_project` for many points, and `SelectMgrFrustumBuilder::view_plane_projector`, which reads the builder and these matrices once per selecting frustum. A pick inverts the camera matrices once instead of ten times, and its points do not change by one bit (#594).

- Added `transform_utils::un_project_inverted`, which unprojects a point through an already inverted matrix with the same arithmetic as `un_project`. Vulkan text inverts its projection once per label instead of once per point (#594).

- Added `Graphic3dText::revision`, the number of edits made to a text. Vulkan keeps the draws of each text label and lowers a label again only after its text, aspects, font or resolution change; `frame_text_1k` takes 1.23 ms instead of 1.86 ms on the same host (#594).
- Added `Graphic3dLayer::structure_handles`, which lists a layer's structures in draw order without copying its maps. Frustum culling no longer copies the layer's BVH tree on each frame and locks each structure once to update its culled flag; `frame_transparent_1k` takes 0.59 ms instead of 0.62 ms on the same host (#594).

- Added `RevisedState` to tkservice: a shared cell whose writes advance a revision. A renderer reads the revision to know that the state did not change since it last read it (#594).

- Added `graphic3d_cview_min_max_values_with_size`, which computes `MinMaxValues` with a window size the view supplies. The Vulkan view passes the size it keeps between resizes, so auto Z-fit no longer asks the X server for the window size on every redraw (#594).

- Added `Graphic3dRenderDriver::finish_frames`, which waits for the frames that Vulkan redraws left on the GPU, as `glFinish` does, and returns the first GPU fault they reported (#594).

- Added `Graphic3dCamera::orientation_with_axial_scale_f` to read the float view matrix and its axial scale together. Vulkan uses it to avoid copying the camera for each placement (#594).

- Added Vulkan redraw counters for buffers, images, memory allocations, pipelines, descriptor sets, submissions, bytes uploaded and read back, and CPU time by phase. `Graphic3dRenderView::last_frame_work` and `Graphic3dRenderDriver::device_work` return `RenderDeviceWork`, which reports geometry buffers and geometry upload bytes separately from the device totals (#594).

- Added per-shape presentation mesh levels. `AisShape::set_presentation_mesh_lod` selects alternate shaded meshes under an approved screen-space error budget, including for connected placements (#594).

- Added opt-in mesh shaders for eligible opaque Phong triangles on devices with `VK_EXT_mesh_shader`. Meshlets reject groups outside the frustum or facing away from the camera, and unsupported draws keep their indexed path (#594).

- Added `RenderMeshVertexBehavior::Quantized16OctV2`, an opt-in vertex encoding using 16-bit positions relative to each mesh's bounds and octahedral normals. Binary32 vertices stay selectable for replay (#594).

- Added opt-in two-pass occlusion culling for retained placement batches. The depth pyramid comes from current-camera draws of previously visible placements, and the final pass keeps the original draw order (#594).

- Added opt-in progressive geometry uploads for mapped Vulkan views. Set `RenderAssemblyStreaming::VisibleBudgetedV2` to limit geometry upload per redraw and query the visible assembly's progress (#594).

- Added canonical single-chart conical normal extrusion for solved polynomial profiles with holes, using shared keyed construction and returning separate reference, storage and measure bounds, authored history and detached exports (#418).

- Added opt-in exact point-root and bracket filtering for generated Bézier pair membership signs and the `FilteredBernsteinV4` planar-proof selector while retaining earlier sign and planar-proof policies for replay (#544).

- Added opt-in exact Bernstein exclusion for planar Bézier pair and self queries while preserving the existing solver routes (#539).

- Added an explicit chart-angle normal-extrusion entry point with a separate immutable result, rotation-aware spatial evidence and detached native exports while preserving the earlier constructor for replay (#420).

- Added separate rotation-aware frame and spatial-budget certificates with bounded trigonometric evidence for explicit sketch seam angles (#420).

- Added revision-checked conversion of native cylindrical face-hit parameters into developed coordinates with explicit seams, arithmetic bounds and separate trim-search coverage (#420).

- Added owned cylindrical face attachments with revision checks, checked persistence and explicit native-history reattachment that refused missing or ambiguous face images (#420).

- Added certified stored-frame deviation, positive stretch and determinant bounds against exact normalized reference frames (#425).

- Added certified point-domain placement budgets with translation and affine-evaluation rounding bounds, downward canonical allocations and explicit spatial-limit refusals (#425).

- Added certified oblique cylindrical profile placement with shared decoded locations, physical-frame validation, world-space reports and determinant-scaled retained boundary flux (#425).

- Added explicit finite pair-proof work requests and work-bearing planar failures with original root-isolation causes and authored curve IDs, and reported requested, effective and consumed work on successful region sets and wrapped normal-extrusion reports without changing existing defaults (#425).

- Added solved-profile cylindrical normal extrusion with typed spatial and measure reports, authored history, cooperative cancellation and detached native exports (#418).

- Added affected-package ThreadSanitizer execution of the wrapped-family concurrency stress campaign, retaining startup refusal and failing on campaign errors (#418).

- Added exact periodic material classification for private disconnected cylindrical selections, with guarded translated witnesses, original-source snapshots, complete interval coverage and aggregate winding budgets (#418).

- Added global planar selection and shared boundary-clearance preparation for disconnected wrapped-profile regions, preserving authored identities and rejecting overlapping filled selections (#418).

- Added source-matched outward comparisons between retained cylindrical boundary flux and ideal normal volume, preserving separate integration, profile-displacement and representative-error evidence (#418).

- Added source-bound closed-profile area and ideal cylindrical normal-volume enclosures, with exact requested depth arithmetic and explicit geometric-error reporting or refusal (#418).

- Added frozen incidence and curve-representation coverage checks for private rational wrapped profiles, with semantic-owner diagnostics and malformed-body controls (#418).

- Added certified conditional flux integration for retained rational ruled sides and cylindrical cap pcurves, with aggregate work limits and per-span receipts (#418).

- Added full-interval cylindrical cap-trim residual certificates over retained rational space curves and polynomial pcurves, checked against both retained edge and face tolerances (#418).

- Added decoded pcurve, parameter-domain and raw/effective topology-tolerance checks for rational wrapped profiles, with edge/face-scoped refusals (#418).

- Added complete cylindrical boundary-image clearance with certified true-period rounding, an infinite-tail bound and aggregate proof budgets, enabling private connected profiles spanning multiple turns (#418).

- Added deterministic cylindrical multi-chart Hermite planning from original polynomial bounds under one work allowance, enabling private wrapped profiles across the cylinder parameter seam (#418).

- Added outward true-circumference slab certificates for all nonzero cylindrical periodic images, bound to original profile sources with explicit incomplete results for wider selections (#418).

- Added certified developed-profile clearance with bounding-hierarchy pruning, cached dyadic refinement, exact-parameter witnesses and later binding to retained cylindrical profile certificates (#418).

- Added strict cylindrical profile tangent-cone certificates tied to retained position/derivative proofs, with exact positive margins and explicit work limits (#418).

- Added exact radius/depth rounding bounds composed with cylindrical storage certificates under one requested error allowance (#418).

- Added certified cylindrical profile position and derivative bounds against original authored polynomials, plus a priori dyadic Hermite fit planning with explicit resource limits (#418).

- Added `certify_cylindrical_storage` for conservative error bounds on stored cylindrical curves and their linear depth interpolation, with retained coefficient bits and explicit precision and work limits (#418).

- Added strict owned text capture with exact font-content bindings, caller occurrence IDs, raw glyph outlines and frozen text-builder plans. Added source-bound control-character diagnostics and an affected-package ThreadSanitizer stress control. (#425)

- Added conical-sector sketches with signed normal extrusion, seam-crossing regions, validated conical carriers and preserved source history. (#417)

- Added rectangular sketches on cylindrical surfaces with signed normal extrusion, seam-crossing regions, semantic history, ordered body validation and detached body exports. Existing planar extrusion interfaces were preserved. (#416)

- Added checked opt-in rigid location-transform decoding for coefficient-bound geometry while preserving legacy normalization defaults (#451).

- Added coherent owned Bézier pole/weight snapshots and used them for fresh sketch-source capture without changing evaluator bindings or validation budgets (#449).

### Changed

- Changed Vulkan `redraw_immediate` to reuse the image of the main layers while it holds, as OCCT's `RedrawImmediate` reuses its back buffer. The image holds until the view receives a main-layer notice, or until its camera, lights, rendering parameters, background colour, extent, layer selection or clip planes change. A notice is an update, display, erase, layer or priority change of a structure in a non-immediate layer, `invalidate`, or a change of the view's layers, background, lights or clip planes. While the image holds, an immediate redraw culls, builds and uploads only the immediate layers. An aspect or vertex buffer that is edited in place, without a structure or group update, now reaches the main layers at the next `redraw` instead of the next `redraw_immediate`. The `draw-record-verification` feature builds the whole frame beside each reused image and fails when its main draws differ (#594).
- Changed the tkv3d presentable-object accessors, such as `transform_persistence`, `clip_planes` and `view_affinity`, to read their field under the lock instead of copying every field and the presentation list (#594).
- Changed tkv3d picking to read the rectangular frustum once per pick instead of taking four locks for each box test. The tree walk reads the bounds of both children under the lock it already holds, and a box test reads the camera projection only after the axis test passes, as OCCT does. The objects of one pick share their scaled frustum and their walk stack. Pick results do not change, and `highlight_ais_spheres_400` goes from 1.24-1.35 to 1.18-1.22 times OCCT on the same host (#594).
- Changed immediate redraws with floating-point depth to restore the saved main colour and depth in one fetch draw. Retained targets for this path have sampled usage. Captures do not change, and `highlight_ais_spheres_400` saves about 10 µs per hover pair on RADV (#594).
- Changed Vulkan window redraws to hand the recorded frame to a presentation thread, one per renderer, which submits and presents it while the redraw returns. A submit or present error of such a frame now shows at the next redraw, `finish_frames`, capture or close instead of at the redraw itself. Acquire errors stay immediate, and frames with GUI layers, window depth status or ray-tracing feedback are still submitted and presented by the redraw. `highlight_ais_spheres_400` takes about 107 µs per hover pair instead of 130 µs on the same host, against 113 µs for OCCT (#594).
- Changed Vulkan group draw records to replay under any placement of the group: a record is keyed on whether the model mirrors and whether the stack is implicit, not on the model matrix, and a replay sets the clip transform, projection factors, world and normal matrices and the model stack of each placement. `RenderLighting` now keeps its world and normal matrices inline, outside the shared `LightingBody`. A connected structure replays the records of the structure it references without lowering. Captures do not change, and `frame_connected_30k` falls from about 154 ms to 40 ms per frame on RADV (#594).
- Changed Vulkan draw records and retained view batches to subscribe to the graphics inputs they read. Edits to watched groups, buffers, aspects, or per-view visibility trigger a fresh check without invalidating unrelated views (#594).
- Changed eligible raster uploads to use 16-bit indices when they fit and draw tables to refer to shared materials by index. Larger index streams and unsupported draw tables keep their previous layouts (#594).
- Changed eligible Vulkan layers to record secondary command buffers on workers. Large cold geometry uploads can run on a dedicated transfer queue when one is available (#594).
- Changed Vulkan camera-only redraws of eligible connected assemblies to reuse their draw templates and placements. Edits to geometry, material, placement, or visibility invalidate the retained frame. Cropped views retain the batch and use ordered GPU compaction when the device and frame qualify (#594).
- Changed the Vulkan renderer to record a run of at least eight consecutive plain lit surface draws as one indexed indirect draw when the device has `multiDrawIndirect` and `drawIndirectFirstInstance`. Each draw reads its clip, world and normal matrices from a per-frame draw table, so the draw order and the captures do not change, and draws of a run share one lighting block. `frame_connected_30k` records in 0.14 ms instead of 5 ms and uploads 6.2 MB instead of 11.2 MB per frame on RADV (#594).
- Changed the Vulkan renderer to read the device limits and OIT attachment formats once per device instead of in every frame, and to check twice its uploads for geometry retirement in a frame that restores the main image, instead of 512 entries (#594).

- Changed Vulkan `PrimitiveDraw` and `RenderLighting` to keep the values a frame sets on every draw inline and the rest in a shared `DrawBody` and `LightingBody`, which they dereference to. Replayed draws, the frames in flight and the instances of a connected presentation share one body instead of copying 1.5 KB per draw (#594).

- Changed the Vulkan renderer to assemble a layer of 256 structures or more on `rayon` worker threads when every group of a chunk of structures replays a draw record; lowering and user callbacks stay on the calling thread, and the merged program keeps the structure order. Runs of 256 scene text labels or more replay their label records on the workers in the same way. `frame_transparent_1k` takes 0.68 ms instead of 0.87 ms, and `frame_text_1k` 0.68 ms instead of 0.88 ms, on the same host (#594).

- Changed `Graphic3dAspectsBase::fields` from `SharedState` to `RevisedState`. `read`, `write`, `try_read`, `try_write` and `snapshot` work as before; each write now advances `fields.revision()`. Code that names the field's type must use `RevisedState<Graphic3dAspectsFields>` (#594).

- Made a Vulkan group that two passes lowered keep its lowered surfaces and replay them on later redraws while its commands, aspects, geometry, transformation and the view's rendering parameters stay the same. Only the values derived from the camera are computed again. `frame_transparent_1k` takes 1.5 ms instead of 2.7 ms on the same build host (#594).

- Changed a Vulkan view on a native window to keep the window size between `set_window` and `must_be_resized`, as OCCT's OpenGL view does, instead of asking the X server on every redraw. A native resize that the application does not report with `must_be_resized` now shows when the swapchain reports it out of date or suboptimal. GUI frames still check the surface on every redraw (#594).

- Changed Vulkan swapchains without vertical sync to hold one more image than with FIFO, so acquiring an image no longer waits for XWayland to release one. FIFO keeps its image count and adds no latency (#594).

- Made Vulkan colour dumps read only the colour attachment and reuse their host buffer. An RGB dump packs the rows on the GPU and copies them straight into the image; a 1080p RGB dump takes 0.46 ms instead of 12.8 ms. Captures return the same pixels as before (#594).

- Stopped blocking a Vulkan resize on the destruction of the replaced swapchain; the old swapchain is destroyed once its presentation fences signal. A resize still recreates the swapchain, which RADV requires on X11, so `resize_redraw` stays about twice as slow as OCCT (#594).

- Stopped waiting on an acquire fence and re-querying the surface in each Vulkan window frame (#594).

- Stopped waiting for the GPU and copying the frame to host memory in each Vulkan redraw. Up to two frames run on the GPU while the host prepares the next one. `Graphic3dRenderView::capture` reads the frame back the first time it is called and returns the same pixels as before. A GPU fault that a frame reports after its redraw returned now comes from the next `capture`, the next redraw that needs the frame's slot, or `Graphic3dRenderDriver::finish_frames`. The redraw counters report no read-back bytes (#594).

- Reused Vulkan vertex and index buffers between redraws, including for static textured meshes, and batched geometry transfers. Shared mapped storage pages and descriptor pools across the draws of a frame (#594).

- **BREAKING** Replaced transient object ownership with typed Rust handles and static class descriptors. Callers use compile-time upcasts, checked downcasts and explicit weak references (#592).

- Used Rust strong counts during TKV3D callbacks and released pixmaps displaced by reentrant texture setters (#592).

- Restricted toolkit internals with no production callers outside their crate. Use the public palette lookups to access named colors whose unused constants were removed (#591).

- Replaced `AsciiString`'s shared allocation with owned bytes and removed `buffer_identity`. Borrow `as_bytes` or `as_bytes_with_nul` while the string is live, and copy the bytes when they must survive an edit (#588).

### Fixed

- Preserved exact 24-bit depth during retained Vulkan immediate redraws by copying the stored attachments (#596).

- Shared one intersection context across the workers of parallel Boolean operations instead of building one per worker, and built missing cached services outside the cache lock; the body self-intersection check stays serial because its parallel path raised peak memory across long operations (#496, #580).

- Reused complete native endpoint-incidence discovery across contact-cardinality reports while preserving empty-report and self-contact diagnostics (#566).

- Indexed Census report reuse by source pair and query mode, preserving the first retained outcome and solver work (#567).

- Reused native-source validation within private owned-profile graph batches, preserving live alias checks for borrowed inputs and exact source-history matching (#555).

- Decoupled cylinder-only error reporting from cone-specific failure formatting while preserving typed causes and diagnostics (#547).

- Clarified the raw native volume error-status units and corrected cone numerical verification to compare occurrence flux at the same field origin without changing native estimates or certified bounds (#546).

- Refused negative grid sample counts in generic curve–surface extrema searches with a typed error instead of an indexing panic (#535).

- Corrected the placed cylindrical flux contract to use `(x-t)/3` and exposed the decoded field origin on normal and chart results. The existing enclosures and volume budgets remained unchanged (#528).


- Restored selection of the ignored wrapped-family ThreadSanitizer stress test for affected packages while retaining existing replay controls (#529).

- Preserved cylindrical operation failures when cancellation arrived later and propagated cancellation through global planar proof work (#526).

- Verified decoded export bindings by authored identity and rejected duplicate or mismatched bindings before publishing native exports (#519).

- Preserved checked native conic frames and curve directions during explicitly configured binary capture, including recursive and surface-embedded curves, while retaining legacy read behavior (#455).

- Required placed cap traces to remain within their retained edge and face tolerances, including affine-evaluation rounding and typed span/depth refusals (#454).

- Canonicalized wrapped planar proof inputs by authored IDs so reordered selections retained identical actual work receipts, while preserving original admission errors and unchanged limits (#453).

- Preserved authored entities and typed failure classes in solved-profile normal extrusion errors (#448).

- Reported admitted input ranges and retained offending values in cylindrical profile certificate diagnostics (#524).

- Rejected invalid raw body tolerances before native validation could mask or overwrite them, preserving refusal input state and explicit stage coverage (#490).

- Restored explicit walking-line allocator ownership, allocation and reset policies, and legacy signed point counts (#507).

- Kept release source proofs and changed-input comparisons in one canonical package-root coordinate system while preserving native Windows path components (#487).

- Followed literal production QA modules while excluding disjoint test edits from release package version checks (#485).

- Retained publication impact for traversing and unsupported Cargo production-target paths (#482).

- Excluded proven test-target manifest edits and the reviewed budget-marker script from package source-version checks while retaining affected tests and conservative production-input checks (#481).

## [0.13.1] - 2026-11-15

### Fixed

- Avoided broad sibling scans for proven single-label document transactions while retaining native traversal for ambiguous or reentrant changes (#489).

- Separated test-only edits from release package version checks while retaining affected QA suites and conservative production-fixture checks (#466).

- Retained all contributing solid parents through final Boolean Fuse assembly and preserved reverse ancestry bindings (#456).

- Stabilized planar-profile area cross-checks under large coordinate translations without changing certification limits (#446).

- Removed repeated pair-ledger validation during planar profile certification while preserving live geometry checks and shared work budgets (#449).

- Updated rustix to 1.1.6 and xattr to 1.7.0 to resolve RUSTSEC-2026-0486 while preserving extended-attribute values and name lists larger than 4 KiB (#445).

- Matched local PR test optimization to CI for script-budget packages while preserving other packages' profiles and test selection (#447).

- Removed quadratic backtracking from the binary32 proof-source parser on malformed whitespace records without changing accepted records or certificates (#441).

- Bound Linux renderer test gates to the recorded system-font configuration so user font folders no longer changed rendered test images (#433).

- Preserved stored analytic surface frame coefficients through an explicit checked BinTools read policy while keeping legacy readers unchanged (#432).

- Skipped expanded unsafe inventory rebuilds for unrelated driver and documentation changes, while removing stale reports on skipped PR checks. (#411)

- Reused verified artifacts from a successful release rehearsal on the exact tag commit, avoiding duplicate build and test jobs while retaining publication checks. (#275)

- Limited ThreadSanitizer controls to affected packages and execution inputs, accepting skipped jobs only when no controls were selected. (#410)

- Corrected the PR formatting failure hint to list checked files and explain direct formatting for sources included by test suites. (#122)

- Corrected adaptive surface integration to refine both parameter directions, retain weighted inner error estimates, and report exhausted work instead of relaxing error budgets. Nonzero parameter intervals no longer lose their physical area to an absolute parameter cutoff. (#407)

- Corrected elementary conic minimum flags with a shared differential certificate in 2D and 3D. Added explicit legacy classification for replay and named errors for roots that cannot be certified. (#406)

## [0.13.0] - 2026-11-07

### Added

- Added `martensite-tkdeiges` (IGES reading and writing: the data structures, the file parser and writer, the entity packages, shape and document transfers, and the format provider). The global section of a written file names Martensite as the sending product, system and preprocessor, its default author is `Martensite`, and its dates are in UTC. The configuration keys are `provider.IGES.Martensite.*`. Reads and transfers on separate threads take one lock of the format, so they run one at a time and give the same shapes as on one thread. (#405).
- Added `martensite-tkrwmesh` (the tools of the mesh file formats: axis and unit conversion, the filling of exchange documents from mesh readers, face, edge and vertex iterators, and material maps). (#405).
- Added `martensite-tkdeobj` (OBJ reading and writing: OBJ and MTL files, document transfers, and the format provider). A written OBJ or MTL file starts with `# Exported by Martensite`, and the configuration keys are `provider.OBJ.Martensite.*`. `read.memory.limit.mib` is a limit in mebibytes. Positions, normals and texture coordinates keep 9 significant digits, so a small value is not lost and a 32-bit float reads back exactly. A comment keeps a one-letter last line and repeated lines, and a line break in a group or material name is written as a space. (#405).
- Added `martensite-tkdeply` (PLY writing of documents and shapes, and the format provider). A written file carries `comment Exported by Martensite`, and the configuration keys are `provider.PLY.Martensite.*`. The provider's `WriteFile` applies the coordinate system and length unit settings, so a default Z-up document written to a Y-up file holds `(x, z, -y)`; `RwPlyCafWriter` with no conversion set writes coordinates as they are. Single-precision values keep 9 significant digits, so a 32-bit float reads back exactly, and double-precision positions keep 17. Closing a file with fewer records than its header states answers false, unless the export was aborted. (#405).
- Added `PackedMap::same_walk_copy`, a copy that walks exactly as its source does. A clone sizes its table for the blocks left, so it can walk the same values in another order. (#405).

### Fixed

- Meshing no longer changes the order of a face's triangles when triangles were removed from a large domain on the way. `BRepMeshDataStructureOfDelaun::elements_of_domain` copied the domain into a smaller table, whose walk differs from the domain's own. On one face of `as1_motor.step` with 369 triangles, the domain kept 1009 buckets and the copy had 101. The triangles themselves do not change.
- Healing a wire no longer loses the surface of a face on a surface periodic in both directions. All the ends of such a wire can lie at one point in space, a few digits of a file apart, so the gaps in space chose the opposite edge. A torus read from a file as faces, written and read again, came back with an area of about 0. `ShapeFixWire::perform` now also reads the p-curve gaps when every edge has a p-curve, the gaps in space would reorder the wire and the two orders chain the edges differently; other wires keep the order they had. `ShapeAnalysisWireOrder`, reading both gaps, now continues the chain at a joint closed in space and on the surface, even from a part of the chain that is itself closed in space.
- Unifying faces now walks its map of replacement p-curves in the order the edges were added, like every other map keyed by shapes. Its own hash policy did not ask for that order, so this one map still followed addresses.
- The same input now gives the same shapes in every run and in every repeat within a run. `Map` and `DataMap` keyed by shapes walked their entries in the order of their hashed addresses, which change between runs, so the offset of a plain box by arcs came out in a different order each time and the check of one offset moved between valid and faulty. Maps keyed by shapes, shape sets, pave blocks and common blocks now walk their entries in the order they were added; a removal moves the last entry into the freed place. All other maps keep their order. A policy or key type outside the kernel chooses this with `HashPolicy::walks_in_order_added` or `HashKey::WALKS_IN_ORDER_ADDED`.
- Reading a STEP file no longer moves the end poles of a B-spline edge curve when a vertex lies inside the curve's range. The vertex tolerance now covers the same evaluation that checks it, so the edge is accepted at once. In `as1_motor.step` the moved poles took the trimmed edge up to 68 units away from its vertices, which gave those vertices a tolerance of 68 and meshed the two faces beside the edge far too coarsely.

## [0.12.0] - 2026-11-06

### Added

- Added `martensite-tkdestep` (STEP reading and writing: the parser and writer, the entity schemas, shape and document transfers and the format provider). Each value reads as the file has it and writes back the same: shading methods, the actuated directions of kinematic pairs, the surface and volume element purpose names, and `EXTERNALLY_DEFINED_CLASS` and the other records whose fields are filled on read. Triangulated faces whose normals are not a square array write like any other (#403).
- Added `V3dView::default_view_axis`, which returns the default view point and axis that `set_axis` keeps, with every digit (#403).
- Added `certify_tolerance_resolved_extrusion_face` with `ToleranceResolvedFacePolicy::v4()`: it certifies a closed extrusion face whose stored boundary carrier stays within the original tolerances of the surface but is not exactly on it, and reports every boundary contact and error bound without changing geometry. Earlier face policies keep their results and refusals, and an enclosing solid still needs its own checks (#213).
- Added `certify_given_vertex_neighborhood`, `certify_given_vertex_contacts` and `certify_disjoint_vertex_neighborhoods`, which prove from exact coefficients how curves enter a given vertex ball, where a curve meets a line inside it, and that two vertex balls do not overlap (#213).
- Added `certify_open_quadratic_extrusion`, which proves that the extrusion of an open quadratic spline does not intersect itself without joining its endpoints, with `StoredSplineInput::into_open_extrusion_input` and `capture_placed_open_support_inputs` to build its inputs from stored curves and face snapshots. Face validation does not yet certify faces on open splines (#213).

### Changed

- `XCAFDocClippingPlaneTool::remove_clipping_plane` now removes a clipping plane a view refers to, and the view loses the reference. It used to refuse the removal (#403).
- Validated Vulkan startup now refuses a Khronos validation layer older than 1.4.313 before creating the instance, and `RenderValidationAdmissionFailure::UnverifiedLayer` reports both versions. Older layers could start and then report false errors or crash; Ubuntu 24.04's packaged 1.3.275 is one of them. Install 1.4.313 or newer, which `scripts/install/vulkan-validation.sh` does on Ubuntu 24.04 x86_64, or start with validation off (#388).
- `install-linux.sh` now supports apt on Ubuntu only, because other apt-based systems cannot be relied on for validation layer 1.4.313 or newer; they stop before any package changes. Ubuntu 24.04 on x86_64 keeps the pinned layer, Ubuntu 25.10 and later use apt's package, and the installer fails with both versions if the installed layer is too old. Ubuntu 24.04 on other architectures also stops, and should move to 26.04 (#388).

### Fixed

- Attributes are now added after the ones already on a label, so a label lists them in the order they were created. This covers the array, list, map, tree, expression, variable and function attributes, the document attributes, metadata copies and the viewer attribute (#403).
- Reading a file into a null model now reports a failure instead of panicking (#403).
- Validated Vulkan startup now names a missing validation layer or required instance extension before creating the instance. The check includes extensions from the selected layer and keeps validation enabled (#388).
- A volume no longer loses the sliver of a trimmed face narrower than `1e-9` in surface parameter. `volume_properties` and `volume_properties_gk` integrate every span of positive width, so a slightly skewed prism gets its exact volume, centre and inertia (refs #386).

## [0.11.0] - 2026-11-06

### Added

- Added `martensite-tkdestl` (STL reading and writing: text and binary files, shape transfers and the format provider), `martensite-tkmeshvs` (mesh visualization: mesh data sources, the drawer, presentation builders and selection on elements and nodes) and `martensite-tkxmesh` (a named meshing factory, an alternative entry to the incremental mesher).

### Fixed

- Shape healing now aligns seams correctly and no longer loses faces or produces invalid shells on real STEP files (#399).

## [0.10.0] - 2026-11-05

### Added

- Added `martensite-tkfeat` (local operations and form features: prisms, revolutions, pipes, holes, ribs, slots, glued shapes and splits) and `martensite-tkoffset` (offset modeling: offset shapes and thick solids, simple offsets, drafts, pipe shells, lofts and tangent blends) (#397).

### Changed

- Offset shells are now oriented by their offset faces when a split cap face closes the shell, so the same input gives the valid solid on every run (#397).

### Fixed

- Volume properties of symmetric curved solids no longer take minutes. On the default route, refinement now also stops once the absolute error is at most `1e-14 × L^k`, so an integral that cancels by symmetry no longer chases a relative error it cannot reach. The volume stays the same to its printed digits, and `volume_properties_gk` keeps the relative stop (#397).

## [0.9.0] - 2026-11-05

### Added

- Added `martensite-tkde` (the data exchange framework: configuration nodes, providers and the format registry), `martensite-tkxsbase` (the data exchange foundation: interface models, transfer processes, selections and work sessions), `martensite-tkvcaf` (the presentation attributes of a document and their drivers) and `martensite-tkxcaf` (the extended exchange document: shapes, colors, layers, materials, dimensions and tolerances, notes, views and their presentation) (#395).

### Changed

- Shape files now carry a Martensite version line (`Martensite Topology V3` in text, `Martensite Binary Topology V4` in binary). The older lines are still read (#395).

## [0.8.0] - 2026-11-05

### Added

- Added `martensite-tkbo` (Boolean operations: general fuse, builders, intersection tools, splitting and defeaturing), `martensite-tkbool` (topological operations, sweeps, evolved shapes and projections), `martensite-tkfillet` (fillets and chamfers) and `martensite-tkcaf` (topological naming, the extended document attributes and the standard application), with `martensite-boolean-cases` for the check contract and regression cases of the Boolean scripts (#393).

### Fixed

- Dividing a face across a degenerate edge, such as the one closing a sphere at its pole, keeps that edge's vertex instead of leaving a coincident new one for each cut. A cut near an end vertex now ends on it even when the two are apart on the surface.
- Curve-curve extrema no longer overflow when balancing search intervals between a curve of nearly no length and a much longer one. Builds with overflow checks panicked there.

## [0.7.0] - 2026-11-04

### Added

- Added `martensite-tkv3d` (selection, presentation, interactive objects and the 3D viewer) and `martensite-vulkan` (the Vulkan 1.3 renderer behind the graphic driver interfaces), with `martensite-raster-core`, `martensite-geometry-raster` and `martensite-topology-test-support` as development helpers for their regression tests; this adds the `ash` and `num-rational` dependencies (#365).

- Added a checksum-pinned Vulkan validation layer and Mesa lavapipe driver to the Linux installer and CI for the renderer tests (#365).

- Added bounded owned rational surface query embedding certificates, coherent tensor-surface input leases and an explicit expanded input-capture policy (#213).

- Added explicitly selected relative-frame carrier direction candidates with exact world-vector verification for finite extrusion face checks (#213).

- Added an owned finite closed-extrusion face certificate joining exact support injectivity, trim and seam incidences, and unchanged spatial error budgets (#213).

- Added finite coherent face-input capture and nonblocking geometry leases, with owned topology, representation and geometry fields and explicit incomplete outcomes (#213).

- Added an owned exact sufficient self-exclusion operation for closed quadratic spline extrusion supports, with complete span obligations and explicit incomplete outcomes (#213).

- Added exact coordinate-projection self-exclusion certificates for owned bilinear patches and supported single-span spline snapshots (#213).

- Added owned surface self-search work receipts, local numerical termination observations and cancellable search entry points, preserving unknown inner termination and sampled discovery scope (#213).

### Fixed

- Retained source-owner and typed relation context for face-query failures and corrected owner labels in spatial-consistency diagnostics (#378).

- Preserved quiet-NaN signs, payloads and direction priority in `next_after` across optimization levels (#370).

- Fixed skipped tag publication after successful release checks when the PR-only test job was intentionally skipped (#350).

- Allowed a later restoration bundle to replace a retired recovery anchor, keeping exact publication identity and bytes (#358).

## [0.6.0] - 2026-11-01

### Added

- Added an isolated-case mode that preserves inherited process policies, with bound version2 records and no runner-installed CPU or elapsed budget (#351).

### Fixed

- Fixed release staging of restored packages by deriving local checksum companions after their retained payload and manifest identities are verified (#362).
- Fixed rejection of bounded GNU long-name metadata in verified historical package archives while retaining strict resource and manifest checks (#360).
- Restored verification of exact historical package bytes through separately recorded current publication anchors when original assets are retired (#358).
- Fixed stale layer bounds after moving displayed structures so bounds and fit queries use current membership (#353).

- Fixed avoidable PNG buffer-save refusals by using default compression with adaptive filtering across file, stream and buffer output (#347).

## [0.5.0] - 2026-10-31

### Added

- Added explicit OSD signal capabilities, reporting Windows console cancellation and floating-point trap controls while keeping native hardware faults fatal (#334).

- Added opt-in Windows multi-axis raw HID input with owned reports, acquisition errors and bounded-queue overflow diagnostics (#334).

- Activated the C locale per thread on Windows and restored the previous CRT locale name and mode when the sentry left scope (#334).
- Released Windows directory-iterator cursors on explicit destruction and allowed later reinitialization (#334).

- Routed Windows display connections through the process module binding and retained them with window leases until native teardown (#334).

- Checked requested Windows file read, write and execute access against the native ACL using the effective token instead of inferring access from read-only attributes (#334).

- Created Windows temporary files and directories with random names, exclusive creation and private ACLs, retrying name collisions through `tempfile` (#334).

- Added native Windows file-node ACL queries and updates for system, owner, group and world rights without reducing them to a Unix mode (#334).
- Applied requested Windows ACLs atomically during file and directory creation, retaining existing-file policies when reopening (#334).

- Added live HWND wrapping, mapping, title updates, rectangle-change detection and repaint requests to `WntWindow` on Windows (#334).
- Added owned Win32 windows with a registered native class, dedicated message dispatch and destruction on the owner thread even when the wrapper moves between threads (#334).

- Added native Windows login-name and effective administrator-token queries to `Process` (#334).
- Added Windows computer-name, IPv4 and available pagefile-backed memory queries to `Host`, capping available bytes at the existing signed return type's maximum (#334).
- Added Windows process-memory counters from Psapi, virtual address-space queries and a locked process-heap walk, retaining unknown values when queries fail (#334).
- Added native Windows major, minor and build reporting to `Host::system_version`, preserving native query failures (#334).

- Added SGI (".rgb", ".rgba", ".bw", ".sgi") loading to `ImageAlienPixMap` with a decoder in the crate: verbatim and run-length encoded files with one to four one-byte channels; no new dependency (#332).

- Added PNG, JPEG, BMP and GIF loading to `ImageAlienPixMap`, storing rows bottom-up with four-byte padding and gray, blue-green-red or blue-green-red-alpha pixels; this adds the `image` crate as a dependency (#330).

- Added owned live buffer-kind arguments with explicit unsupported-backend errors for reference-aware capture (#323).

- Added shared-buffer stream construction and scoped input borrowing that rejoins state, read counts, and unread lookahead with owned cleanup failures (#319).

### Changed

- Changed `ImageAlienPixMap` saving to write the format its extension names (PNG, JPEG, BMP, GIF or PPM) into a file, stream or buffer; other extensions and empty images now return false instead of writing PPM (#330).
- Retired only the groups present when clear begins, allowed destructor reentry without the structure guard, and preserved callback-created groups and old flags when retirement panics (#324).
- BREAKING: Changed the public driver-structure group field to a stable sequence, requiring custom drivers to migrate vector-specific mutation and indexing calls (#324).

### Fixed

- Rebuilt the Windows PR build driver in a separate target directory so the running executable no longer blocked all-target build validation (#339).

- Kept harmless Git checkout-conversion warnings from failing the Windows PR whitespace gate while preserving actual whitespace failures and user configuration (#338).

- Matched MSVC C-locale wide-character formatting for byte-sized units above ASCII while preserving Unix's 7-bit restriction (#337).

- Kept borrowed Windows library-cache handles separate from owned loader references so closing a cache entry no longer unloads another owner's module (#170).
- Reopened Windows shared libraries with a new live loader reference and re-enabled symbol lookup after close (#336).

- Released the Windows file descriptor registry before blocking I/O so contended locks no longer prevent another descriptor from unlocking (#335).
- Converted Windows file timestamps through the native local timezone instead of treating UTC as local time (#334).

- Kept the selected group node across virtual clear callbacks that remove earlier groups, and released retired nodes outside the structure guard (#325).
- Released buffer-kind read guards before invoking reentrant formatting callbacks (#327).

- Provided an owner-aware borrowed runtime descriptor query for projected handles without increasing reference counts (#317).
- Retained stream devices after write or positioning panics and rejected incomplete scratch input after interrupted reads (#318).

## [0.4.0] - 2026-10-26

### Added

- Added explicit surface integration and representation policies with owned properties and estimate-or-unknown evidence (#277).
- Added a verified production-library source SDK bundle with locked dependencies and explicit individual-archive requirement checks (#279).

### Fixed

- Reduced B-spline span-evaluation allocations by borrowing existing control arrays during planar and spatial cache rebuilds (#309).

- Selected the retained gradient background when changing its colors or fill method, while preserving explicit background-kind overrides (#305).

- Preserved CPU-budget exit code 2 on macOS 12+ with closed or full stdout while leaving application signal actions and descriptor flags intact. Older macOS returns typed `Unsupported` before changing the cap; other kernel features retain their operating-system support (#289).

- Updated native macOS validation to `macos-latest` for ARM64 and `macos-26-intel` for Intel while preserving all four release targets (#298).

- Reduced walking-line point-read overhead by keeping fixed curve ownership outside mutable metadata (#294).

- Serialized native source SDK paths as portable archive members on Windows while retaining member validation (#290).

- Used Cargo's resolved target directory when collecting release source archives, including configured and external output directories (#285).

- Published unchanged package versions once when complete release history contains no earlier archive, while preserving verified existing assets and recording publication provenance (#283).

- Restored CPU-limit diagnostics and exit code 2 for isolated Unix processes, including limits applied after CPU was consumed (#278).

- Reused one walking-point snapshot for combined spatial and parametric coordinate reads during fitting (#220).

## [0.3.6] - 2026-10-24

### Fixed

- Pinned pull-request CI selection to the event base commit so later jobs retained the planned packages when the base branch advanced (#273).

- Optimized TKMath development and test builds to reduce repeated assembly-integration cost while retaining debug checks and existing test budgets (#271).

- Preserved hash-pinned healing-resource bytes on Windows and made the release workflow contract test accept Windows line endings (#269).

- Split release tests into bounded parallel shards on every supported platform and required their aggregate result before publication (#250).

- Preserved unchanged package versions and selected release tests by source and dependency impact instead of requiring workspace-wide version bumps (#256).
- Refused Windows document replacements with destination named streams before changing metadata or publishing bytes, preserving the original file and its stream contents (#248).
- Reduced exact-certification test costs by optimizing the existing big-integer dependency in development and test builds (#252).
- Split affected toolkit tests into parallel PR jobs while retaining dependency-aware selection and a required aggregate result (#250).

- Staged document writes so preparation failures and incomplete driver output leave existing files intact; verified access policies before publication and retained requested paths and symbolic links (#245).
- Refused custom restrictive writer policies before replacing existing documents, while retaining ordinary staging defaults and destination access policies (#245).

- Rejected incomplete geometric volume integration and preserved caller properties on failure while retaining completed empty selections (#246).

- Preserved planar wire geometry during face construction and reused finite curve bounds within classification operations without storing projection caches on input edges (#242).

- Removed the reciprocal hidden-line/primitive test dependency while preserving the two-solid projection check, so dependency policy and source packaging agree (#241).

- Preserved distinct boundary incidences at restriction-line endpoints during interval construction (#238).

- Bounded default trimmed-face surface integration error (#230).

- Reduced isolated dataset-test overhead by optimizing SHA-256 in development and test builds without removing executable identity checks (#228).

- Preserved natural-bound face construction for closed non-periodic surfaces (#225)

- Corrected volume properties of trimmed faces with bounded Gauss-Kronrod integration (#221).

### Added

- Added shape healing, mesh construction and document-object model crates (#215, #216, #217).

## [0.3.5] - 2026-10-20

### Added

- Added the `martensite-tkbrep` crate for the boundary representation: topological
  shapes and their exploration, the geometric shapes with their builder and queries,
  shape tools and adaptors, local continuity, the graph form of a shape and the binary
  shape stream (#208).
- Added the `martensite-tkgeomalgo` crate for geometric algorithms: curve and surface
  intersections, hatching, 2d tangent constraint solving, filling, plate surfaces,
  evolution laws, local continuity analysis and the sketch spline construction (#208).
- Added the `martensite-tktopalgo` crate for topological algorithms: point and solid
  classification, shape construction and sewing, validity checks, distance and
  proximity extrema, bounding boxes, global properties and the medial axis of faces
  (#208).
- Added the `martensite-tkhlr` crate for hidden line removal: interval sets, the
  polyhedral and exact hidden line algorithms, contour lines of surfaces seen from a
  direction or a point and the conversion of the results back to shapes (#208).
- Added the `martensite-tkprim` crate for primitive solids: boxes, wedges, cylinders,
  cones, spheres, tori, revolved bodies and half-spaces, and the linear and rotational
  sweeps of any shape with their history (#208).
- Added the `martensite-tkhelix` crate for helix curves: the analytic helix, its
  B-spline approximation coil by coil and composite helix wires of several parts
  (#208).

## [0.3.4] - 2026-10-20

### Added

- Added the `martensite-tkcdf` crate for application documents, references between
  documents, document metadata, format-driver lookup, container header reading and a
  light XML parser and writer (#205).
- Added the `martensite-tklcaf` crate for the application data framework: labels and
  attributes, transactions with undo and redo, standard attributes, the function
  mechanism, documents, external links and multi-document transactions (#205).
- Added the `martensite-tkservice` crate for visualization services: windows and input
  events, pixel maps, fonts and text layout, the presentation data model, shader
  program generation and the graphic driver interfaces. Linux is complete; the Windows,
  macOS and canvas windows are defined interfaces that return a typed
  `Standard_NotImplemented` error until their backends exist. FreeType, fontconfig and
  Xlib are loaded at run time (#205).
- Added the opt-in `host-libm` feature of `martensite-cmath`: every transcendental
  function returns the platform C library result (numerical behavior version 1
  replay), for verification against programs linked with that library. It is
  never enabled in releases or Martensite CI gates (#205).

### Fixed

- Recorded the Intel macOS compiler-inventory baseline from a clean native capture (#198).

- Corrected release coverage to Linux x64, Windows x64, and both macOS architectures, with native Intel macOS validation replacing Linux ARM64 (#198).

- Preserved frozen fixture bytes during Windows checkouts with automatic line-ending conversion (#197).

## [0.3.3] - 2026-10-19

### Added

- Added geometric construction, conversion, approximation, extrema, bounds and mass-property tools with retained numerical fixtures (#193).

- Added spatial curves, surfaces, adaptors, evaluation grids and retained numerical fixtures (#192).

- Added checked borrowed input with state masks, position capability and owned typed
  causes, sharing extraction with existing owned streams and binary container
  metadata decoding with checked offset-range rejection (#142, #181).

- Added explicit fallible printer and ordered messenger delivery with owned typed
  failures, preserving existing infallible entry points (#112).

- Added the `martensite-tkexpress` crate for symbolic expressions, differentiation,
  simplification, named functions, relations and text interpretation (#100).
- Added the `martensite-tkg2d` crate for planar curves, splines, offsets, adaptors,
  derivative and grid evaluation, and quantized geometry hashes (#105).

### Changed

- Computed every transcendental function (trigonometric, hyperbolic, exponential,
  logarithmic, power, cube root and `hypot`) with one portable, correctly rounded
  library, so finite transcendental results are bit-identical on Linux x64,
  Windows x64 and both macOS architectures. This is numerical behavior version 2
  (#201).

  Migration from behavior version 1 (0.3.2 and earlier): a result changes only
  where the platform C math library did not round correctly. On Linux, 971 rows
  in 73 retained fixtures and the expected values of 3 test literals and 20
  fixture seals changed. Each change was traced to individual function results
  that MPFR confirms the new library rounds correctly and glibc did not.
  Composite results such as curves, projections, iteration counts and formatted
  text can differ by more than one unit in the last place where they amplify
  such a difference. Apart from the documented invalid-operation NaN below, NaN
  sign and payload remain unspecified.
  Version 1 cannot be selected inside this release; applications that need its
  exact results stay on the 0.3.2 crates. The maintainer approved behavior
  version 2 with this recorded migration instead of version-1 replay; the
  evidence is in `docs/features/portable-transcendentals/attribution/`.

- Returned one NaN word, `0xfff8000000000000` (the x86-64 default NaN), for
  invalid divisions in expression evaluation and for directions normalized from
  infinite components. Arm targets previously produced a positive NaN here, so
  their text and words differed from x86-64; x86-64 results are unchanged. The
  new `martensite_cmath::quotient` and `INVALID_OPERATION_NAN` provide this (#201).

- Spelled infinities and NaNs in stream text (`format_general` and `IoStream`
  real insertion) by their sign alone (`inf`, `-inf`, `nan`, `-nan`) on every
  target, as the glibc layout it documents. Windows previously printed the
  x86-64 default NaN as UCRT's `-nan(ind)` there; the C `sprintf` emulation
  keeps the host spelling (#201).

### Fixed

- Preserved serialized inverse-hyperbolic domain errors: `acosh(x < 1)` and
  `atanh(|x| > 1)` return `INVALID_OPERATION_NAN` (`0xfff8000000000000`) on every
  target, while NaN operands stay classification-only and valid results stay
  correctly rounded (#203).

- Guarded single-precision powers with NaN arguments before dependency evaluation, while preserving zero-exponent and unit-base identities (#202).

- Fixed symbolic-expression message failures to honor configured stack capture while
  preserving explicitly supplied stacks (#141).

## [0.3.2] - 2026-10-18

### Added

- Added owned storage-stream output seeking for header backpatching while preserving
  EOF, input counts and formatting state (#136).

### Fixed

- Shipped `LICENSE-APACHE` in the binary release archives and `LICENSE-GPL` in
  every source package; the release had still bundled the removed `LICENSE`
  file (#176).
- Checked toolkit unsafe source counts during PR validation, including inactive
  platform code and test fixtures (#81).
- Checked expanded unsafe counts against target-specific compiler baselines and
  retained separate workspace and dependency reports in CI (#81).
- Removed stale compiler inventory reports and streams before starting a new
  capture, including captures that failed before compilation (#118).

### Changed

- Replaced selected toolkit raw ownership, record initialization and native calls
  with safe ownership and established safe interfaces; preserved public APIs and
  excluded candidates with rejected or unproven performance. Recorded the partial
  migration results and outstanding constraints in the safe-toolkit closeout (#80).

## [0.3.1] - 2026-10-16

### Added

- Added the `martensite-tkmath` crate, the math toolkit: geometric primitives
  and transformations, vectors and matrices, linear algebra, root finders,
  minimizers and integrators, B-spline and polynomial libraries, conversion of
  conics and elementary surfaces to B-splines, bounding boxes and bounding
  volume hierarchies, triangulations and polygons, locations, and exact
  predicates for sketch incidences and certified Bezier roots ([#76]).

### Changed

- Changed the `cargo xtask release` semver check for versions before 1.0.0 to
  cargo's compatibility rule: an additive change (`Added`, `Deprecated`, a
  non-breaking `Changed`) needs a patch bump and a breaking change (a removal
  or incompatible change) a minor bump. From 1.0.0 the rules are unchanged
  ([#76]).

### Fixed

- Fixed false incompatible-release errors for Common, Heap and Aligned storage
  on Windows, preserving coherent ring removal and arena-release protection ([#78]).

- Fixed cancelled sequence-clear tokens being accepted by later clear
  invocations, preventing live values from being abandoned ([#77]).

- Fixed `cargo xtask pr` accepting fatal Git errors as clean untracked-file
  whitespace checks; failed comparisons now retain their diagnostics ([#75]).

## [0.3.0] - 2026-10-16

### Added

- Added `install-linux.sh`, `install-macos.sh` and `install-windows.ps1`, which
  install or update every development dependency with the platform's package
  manager.
- Added the `cargo xtask` build driver and the single `Martensite` CI workflow
  for PR validation and multi-target releases.
- Added the `martensite-tkernel` crate, the foundation toolkit: typed errors,
  memory managers and allocators, collections, ASCII and extended strings,
  operating-system services, messages, quantities, units and resources
  ([#72]).
- Added the `martensite-cmath` crate, which calls the platform C math library
  for `asinh`, `acosh`, `atanh` and `remainder` so results match the C
  functions bit for bit ([#72]).

[#72]: https://github.com/Oblikovati/Martensite/pull/72
[#75]: https://github.com/Oblikovati/Martensite/issues/75
[#76]: https://github.com/Oblikovati/Martensite/issues/76
[#77]: https://github.com/Oblikovati/Martensite/issues/77
[#78]: https://github.com/Oblikovati/Martensite/issues/78
