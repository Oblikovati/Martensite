# Public API Performance Sweep

Measurements from the 61-API public surface benchmark (`opt-level = 2`, Linux x86_64) before and after Passes 1–8 on `perf/api-benchmark-sweep`. All changes preserve observable behavior and exact floating-point corpus replay.

## Summary of Quiet-CPU Results (Baseline vs Pass 6–8)

| API | Baseline (ms) | After (ms) | Speedup |
|---|---:|---:|---:|
| `tkdestl::StlApiReader::read_file (meshed solid)` | 18.30 | 1.22 | 15.0x |
| `tkbo::build_planar_regions (CarrierV2, 16-curve rot)` | 5,288.40 | 792.28 | 6.67x |
| `tkbo::build_planar_line_regions (16-edge polygon)` | 18.02 | 5.64 | 3.20x |
| `tkbo::build_planar_regions (V6, 4 concentric circles)` | 59.89 | 19.56 | 3.06x |
| `tkbo::build_planar_regions (V6, 16-curve rot)` | 40.79 | 15.20 | 2.68x |
| `tkbrep::brep_tools::write_file (ASCII BRep)` | 2.88 | 1.18 | 2.44x |
| `tkdestep::StepControlWriter (filleted solid)` | 8.55 | 3.65 | 2.34x |
| `tksketch::surface_sketch::normal_extrude_cone` | 30.10 | 14.84 | 2.03x |
| `tktopalgo::BRepExtremaDistShapeShape (filleted vs box2)` | 4.89 | 2.63 | 1.86x |
| `tkgeomalgo::GeomAPI::IntSS (cylinder x sphere)` | 24.36 | 13.41 | 1.82x |
| `tkdeiges::IgesControlWriter (filleted solid)` | 4.23 | 2.33 | 1.82x |
| `tkbo::profile_extrusion::extrude_tapered (16-edge, 5deg)` | 21.73 | 14.88 | 1.46x |
| `tktopalgo::BRepGProp::volume_properties (filleted solid)` | 8.11 | 5.64 | 1.44x |
| `tkfillet::BRepFilletAPIMakeChamfer (12 box edges)` | 9.90 | 7.14 | 1.39x |
| `tkfillet::BRepFilletAPIMakeFillet (12 box edges)` | 11.58 | 8.59 | 1.35x |
| `tkshhealing::ShapeFixShape (filleted solid)` | 4.20 | 3.18 | 1.32x |
| `tktopalgo::BRepClass3dSolidClassifier (50 points)` | 9.31 | 7.17 | 1.30x |
| `tkbo::BRepAlgoAPICut (filleted - box2)` | 9.65 | 7.59 | 1.27x |
| `tkoffset::BRepOffsetAPIMakeOffsetShape (box +2)` | 5.99 | 4.78 | 1.25x |
| `tkdeiges::IgesControlReader (filleted solid)` | 9.79 | 7.88 | 1.24x |
| `tkdestep::StepControlReader (filleted solid)` | 11.19 | 9.26 | 1.21x |

## Passes 10–13 Incremental Results (`main 0593ec8e2` vs `78b95b4e9`)

Measured with `opt-level = 2` on Linux x86_64 on top of the merged Passes 1–9 baseline (`0593ec8e2`):

| Workload | `main` (ms) | Passes 10–13 (ms) | Speedup |
|---|---:|---:|---:|
| `tkbrep::brep_tools::write (ASCII, meshed)` | 5.960 | 1.027 | 5.80x |
| `tkernel::IoStream::insert_real (50k floats)` | 34.763 | 8.527 | 4.08x |
| `tkcdf::LdomCharReference::encode (310KB)` | 3.342 | 1.003 | 3.33x |
| `tkdeobj::RwObjWriterContext (25k v+vn+vt)` | 95.838 | 33.468 | 2.86x |
| `tkdeply::RwPlyWriterContext (25k verts)` | 102.884 | 47.296 | 2.18x |
| `tkbrep::bintools::write (Binary, meshed)` | 0.599 | 0.291 | 2.06x |
| `tkmesh::BRepMeshIncrementalMesh (def 0.05)` | 13.850 | 12.497 | 1.11x |
| `tktopalgo::BRepCheckAnalyzer (filleted)` | 6.688 | 6.246 | 1.07x |
| **Total (8 workloads)** | **263.924** | **110.355** | **2.39x** |

## Passes 14–16 Incremental Results (`cargo xtask bench`)

Measured with `cargo xtask bench --warmup 2 --iters 9` (`opt-level = 2`, Linux x86_64) comparing the Pass 14 baseline (`23ea15f6c`) against Pass 16 (`b64e3117a`), on top of the Passes 1–13 gains:

| Workload | Pass 14 (ms) | Pass 16 (ms) | Speedup |
|---|---:|---:|---:|
| `tktopalgo::BRepGProp::volume_properties` | 18.373 | 10.699 | 1.72x |
| `tkernel::IoStream::insert_real (50k floats)` | 7.139 | 4.488 | 1.59x |
| `tkbrep::brep_tools::write (ASCII, meshed)` | 0.823 | 0.558 | 1.48x |
| `tkdeply::RwPlyWriterContext (25k verts)` | 19.583 | 14.028 | 1.40x |
| `tkfillet::BRepFilletAPIMakeFillet (12 edges)` | 11.152 | 8.286 | 1.35x |
| `tkbo::BRepAlgoAPICut (filleted - box)` | 10.228 | 7.888 | 1.30x |
| `tktopalgo::BRepCheckAnalyzer (filleted)` | 3.442 | 2.650 | 1.30x |
| `tkdeobj::RwObjWriterContext (25k v+vn+vt)` | 17.783 | 13.878 | 1.28x |
| `tkmesh::BRepMeshIncrementalMesh (def 0.05)` | 6.579 | 5.963 | 1.10x |
| `tkshhealing::ShapeFixShape (filleted)` | 4.576 | 4.306 | 1.06x |
| **Total (all 15 cases)** | **105.732** | **77.995** | **1.36x** |

## Running Recurring Benchmarks

The benchmark suite lives in `scripts/bench/` and runs through `cargo xtask bench`:

```bash
# Run the full suite
cargo xtask bench

# Save a baseline before making changes
cargo xtask bench --save /tmp/base.json

# Filter to a subset and compare against the saved baseline
cargo xtask bench --filter tkbrep --compare /tmp/base.json
```

## Main Optimization Categories

1. **Exact arithmetic and planar region building (`tkmath`, `tkbo`)**: Hybrid trailing-zero, `u64`/`u128` binary, and native 62-bit Lehmer GCD with small-quotient fast path in `positive_gcd_bigint`; in-place Taylor-shift `unit_from_symmetric_in_place` and Pascal `scaled_bernstein_in_place`; GCD-free `ExactRatio::scale_pow2`; early denominator-sign checks in `subinterval.rs`; deferred PRS content reduction; direct `GeometricCompositeV6` routing for `build_planar_line_regions`.
2. **Core containers and topology (`tkernel`, `tkmath`, `tkbrep`, `tkbool`, `tkshhealing`, `tkoffset`)**: `OnceLock`-cached `BaseAllocator::common()` and `global_heap()`; lock-free `AtomicUsize` child counts on `TShape`; zero-`Failure` `Location` traversal and `DataMap::seek()` replacing discarded `DataMap::find()` across hot lookup paths; single-lock `BRepTool::curve_on_surface` and `ReShape`; zero-clone `BRepTool::is_geometric_edge` and `ShapeIterator` single dispatch.
3. **Geometry adaptors, intersection, and approximation (`tkg2d`, `tkg3d`, `tkgeombase`, `tkgeomalgo`, `tktopalgo`)**: Read-lock `try_evaluate` fast paths on `GeomAdaptorCurve`, `Geom2dAdaptorCurve`, and `GeomAdaptorSurface`; single-`dynamic_type()` pointer dispatch in adaptor `classify`; fused `LeastSquare::full_products` (removing temporary `FullRhs` allocations); contiguous slice loops in `app_par_curves::LeastSquare` and `app_cont::LeastSquare`; bulk single-lock `LineTool::read_points_into` for `ApproxIntMultiLine`; cached elementary curves and quadrics in `GlobOptFuncCQuadric`; cached elementary surfaces and stack-knot U-integration in `BRepGPropFace` / `BRepGPropTFunction`; direct `Line`/`Line2d` bounding boxes in `bnd_lib`.
4. **Data exchange (`tkdestl`, `tkxsbase`, `tkdestep`, `tkdeiges`, `tkbrep`)**: Direct `MakeShapeOnMesh` in `StlApiReader::read_file`; zero-allocation `IoStream::insert_bytes` for ASCII BRep writes; shared immutable `Arc<[u8]>` in `InterfaceFileParameter`; zero-clone `LibCtlLibrary::find_map`/`select` and read-lock `recognize_by_lib_ref`; zero-allocation `IgesDataIgesWriter::print`; fixed eager per-byte `Failure` allocation in `InterfaceLineBuffer::set`; single-lock `StepDataStepReaderData::first_pass_param` and `DataMap::seek` in `next_for_complex`.
