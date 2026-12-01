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

## Main Optimization Categories

1. **Exact arithmetic and planar region building (`tkmath`, `tkbo`)**: Hybrid trailing-zero, `u64`/`u128` binary, and native 62-bit Lehmer GCD with small-quotient fast path in `positive_gcd_bigint`; in-place Taylor-shift `unit_from_symmetric_in_place` and Pascal `scaled_bernstein_in_place`; GCD-free `ExactRatio::scale_pow2`; early denominator-sign checks in `subinterval.rs`; deferred PRS content reduction; direct `GeometricCompositeV6` routing for `build_planar_line_regions`.
2. **Core containers and topology (`tkernel`, `tkmath`, `tkbrep`, `tkbool`, `tkshhealing`, `tkoffset`)**: `OnceLock`-cached `BaseAllocator::common()` and `global_heap()`; lock-free `AtomicUsize` child counts on `TShape`; zero-`Failure` `Location` traversal and `DataMap::seek()` replacing discarded `DataMap::find()` across hot lookup paths; single-lock `BRepTool::curve_on_surface` and `ReShape`; zero-clone `BRepTool::is_geometric_edge` and `ShapeIterator` single dispatch.
3. **Geometry adaptors, intersection, and approximation (`tkg2d`, `tkg3d`, `tkgeombase`, `tkgeomalgo`, `tktopalgo`)**: Read-lock `try_evaluate` fast paths on `GeomAdaptorCurve`, `Geom2dAdaptorCurve`, and `GeomAdaptorSurface`; single-`dynamic_type()` pointer dispatch in adaptor `classify`; fused `LeastSquare::full_products` (removing temporary `FullRhs` allocations); contiguous slice loops in `app_par_curves::LeastSquare` and `app_cont::LeastSquare`; bulk single-lock `LineTool::read_points_into` for `ApproxIntMultiLine`; cached elementary curves and quadrics in `GlobOptFuncCQuadric`; cached elementary surfaces and stack-knot U-integration in `BRepGPropFace` / `BRepGPropTFunction`; direct `Line`/`Line2d` bounding boxes in `bnd_lib`.
4. **Data exchange (`tkdestl`, `tkxsbase`, `tkdestep`, `tkdeiges`, `tkbrep`)**: Direct `MakeShapeOnMesh` in `StlApiReader::read_file`; zero-allocation `IoStream::insert_bytes` for ASCII BRep writes; shared immutable `Arc<[u8]>` in `InterfaceFileParameter`; zero-clone `LibCtlLibrary::find_map`/`select` and read-lock `recognize_by_lib_ref`; zero-allocation `IgesDataIgesWriter::print`; fixed eager per-byte `Failure` allocation in `InterfaceLineBuffer::set`; single-lock `StepDataStepReaderData::first_pass_param` and `DataMap::seek` in `next_for_complex`.
