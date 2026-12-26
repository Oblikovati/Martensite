# Fillet engine gaps (#699)

## Scope

Issue #699 addresses six gaps in `martensite-tkfillet` across six implementation slices:

1. G1 tangency threshold tightening and concave-pivot horn torus routing (`nearly_flat_ridge_and_concave_pivot_699`).
2. Exact variable-radius laws and selectable rolling-ball cross-sections (`variable_radius_699`).
3. Exact morphological rounding for convex polyhedra (`convex_polyhedron_699`).
4. Custom planar section profiles and asymmetric setback distances (`profiles_asymmetric_699`).
5. Hole-crossing edge round recovery and tiny-face swallowing (`hole_and_tiny_face_699`).
6. Alternating 6-edge mixed-concavity corners (`teddy_bear_699`).

## Slice 1: tangency threshold and concave-pivot horn torus

`chfi3d::tangency` adds `is_tangent_faces_with_angle` so `ChFi3dBuilder::perform_element`
scopes fillet seed-edge G1 tangency to `angular.min(5e-3)` rad while keeping the legacy
`0.1` rad threshold in `is_tangent_faces` for offset analysis, chamfer contours, walk
overflow, and BSpline contour chaining. `chfi3d::fil_builder::two_corner` and
`two_corner_fill` route equal circular orthogonal concave-pivot two-edge junctions onto the
horn torus closed form, and non-circular, unequal-radius, or non-orthogonal junctions onto
constrained filling.

## Slice 2: variable-radius laws and rolling-ball mode

`FilSpine` now stores caller-supplied spine-wide and per-edge `LawFunction` objects directly.
Two-point open variable-radius edges created through `add_with_radii` build an exact linear
ramp (`LawLinear`) instead of a zero-end-slope cubic Hermite S-curve. This behavior change
moves the pinned notched-box regression in `tests/fil_builder.rs` (volume 370.5887 to
370.6571, area 328.5068 to 328.5308, valid under `BRepCheckAnalyzer`).

`FilletSectionMode` selects the cross-section definition on `BRepFilletAPIMakeFillet` and
`ChFi3dFilBuilder`:

- `FilletSectionMode::NormalSection` (default): circular arc in the plane normal to the
  spine guideline, preserving legacy replay behavior.
- `FilletSectionMode::RollingBall`: exact 3D rolling-ball geometry using unprojected surface
  normals, giving great-circle sections for constant radius and sphere-envelope canal
  characteristic circles for variable radius.

## Slice 3: exact convex polyhedron rounding

`chfi3d::convex_polyhedron` implements a conditioned fast path inside `ChFi3dFilBuilder::compute`
for rounding every edge of a single closed, strictly convex polyhedron solid with one constant
circular radius.

### Eligibility and decline policy

`detect.rs` requires a single clean solid whose edges are all straight, non-degenerated, and
requested at one constant circular radius with no custom radius law, no asymmetric setbacks,
and no corner setbacks. `FilSpine::is_constant()` rejects caller-supplied laws while still
allowing cached laws populated when a caller runs `simulate()` before `build()`.

When `builder.section_shape` is `QuasiAngular` or `Polynomial`, polyhedra with only 3-valent
vertices (such as a box) return `Ok(None)` so `ChFi3d` builds the requested non-rational
section. Polyhedra with any vertex of valence 4 or higher decline with
`ChFi3d_ConvexRoundDecline` instead of falling back to `GeomPlate`.

`inradius.rs` computes the exact Chebyshev inradius `r_in = max { r : n_i . x + r <= d_i }`
using 4-plane active-set enumeration via `martensite_tkmath::math::Gauss` up to 20 faces and
a 2-phase dual simplex with Bland's rule above 20 faces. Any requested radius strictly above
`r_in` (`R > r_in + eps`) declines with `ChFi3d_ConvexRoundDecline` naming both the offending
radius and `r_in`, while exact boundary slabs (`|R - r_in| <= eps`) return `Ok(None)` so
`ChFi3d` handles the 2D core.

### Shrink, expand, validation, and history

`shrink.rs` and `shrink_verify.rs` compute the exact half-space intersection `Q = P - B_R`,
using `martensite_tkmath::predicates::orient2d` for cap hulls, `CoincidenceClassSet` for
bounded-diameter transitive vertex clustering, `Gauss` for exact 3-plane vertex refinement,
and Euler plus vertex-fan checks. Degenerate or lower-dimensional cores decline with
`ChFi3d_ConvexRoundDecline`.

`expand.rs` and `sphere_face.rs` construct the exact analytic offset `Q + B_R` from shifted
planes, cylinders, and pole-avoiding spherical faces of arbitrary valence. Validation runs in
order: topology and geometry (`BRepCheckAnalyzer`), self-intersection (`BRepAlgoAPICheck`),
and a bounded entity tolerance cap derived from builder tolerances (`tolesp`, `tol2d`,
`tolapp3d`, `angular`). The validated solid is wrapped in a `Compound` matching
`ChFi3dBuilder::result_compound`.

`history.rs` maps surviving and consumed faces, surviving edges, and corner vertices by
combinatorial half-space incidence (never by proximity), populating `my_ds`, `my_coup`, and
`my_evi_map`. `modified`, `is_deleted`, `generated`, `nb_surfaces`, and `new_faces` report
the surviving shifted planar faces, consumed faces, and generated cylindrical and spherical
surfaces.

Because a 4-edge pyramid apex now receives an exact spherical cap instead of a `GeomPlate`
approximation, `tests/fil_builder.rs` updates the all-edges 10x10x10 square pyramid baseline
at `r = 0.5` to the closed-form Steiner volume 326.056127274073 and area 292.7211257458009.

## Slice 4: custom planar profiles and asymmetric setbacks

`SectionLaw` adds custom planar rational Bezier and power-basis profiles validated for finite
positive weights and G1 tangency in the corner tangent triangle. `BRepFilletAPIMakeFillet`
adds `add_with_setbacks`, `set_setbacks`, and `setback_distances` for asymmetric distances
`(d1, d2)` on adjacent faces, backed by `blend_func::asym_fillet` and the elliptic
plane-cylinder closed form in `chfikpart::fil_pln_cyl_elliptic`. Unsupported combinations
decline with `ChFi3d_SectionLawDecline`.

## Slice 5: hole-crossing recovery and tiny-face swallowing

`chfi3d::fil_builder::boolean_blends_swallow` detects adjacent same-convexity contours of
equal radius whose shared intermediate face is enclosed by the rolling-ball blend between
the two outer faces, replacing them with a deferred `FaceBlend`. `boolean_blends` also
recovers stripes whose `ChFi3d` walk stopped on an interior hole wire using
`FaceBlend::compute_over_span` and boolean application.

## Slice 6: alternating 6-edge mixed-concavity corners

`chfi3d::mixed_corner` and `mixed_corner_miter` handle vertices where three convex and three
concave edges meet alternately. `MixedCornerOrder` controls resolution:

- `MixedCornerOrder::Decline` (default): refuses ambiguous equal-radius alternating 6-edge
  saddles with `ChFi3d_MixedCornerDecline` while preserving small-radius legacy plate replay
  below `r / L = 0.4` unless `Decline` was set explicitly.
- `MixedCornerOrder::ConvexFirst` and `MixedCornerOrder::ConcaveFirst`: run a two-stage
  rolling-ball build that miters the first three same-concavity cylinders in Stage 1 and
  chains the remaining edges onto the miter ellipses in Stage 2 under `RollingBall` mode.

## Verification oracles

- Closed-form Steiner volume and surface-area formulas in `tests/convex_polyhedron_699.rs`
  (box, regular octahedron, rectangular pyramid, corner-cut block) checked with
  `BRepGProp::volume_properties_eps` and `surface_properties_eps`, per-face `SurfaceType`
  and radius checks, bounded entity tolerances, and history checks.
- Analytic linear-ramp and rolling-ball canal checks in `tests/variable_radius_699.rs`
  and `tests/rolling_ball_canal_699.rs`.
- Profile geometry and elliptic setback checks in `tests/profiles_asymmetric_699.rs`.
- Hole-crossing and swallowed-face regression solids in `tests/hole_and_tiny_face_699.rs`.
- Alternating 6-edge saddle order and decline tests in `tests/teddy_bear_699.rs`.
- Exact `< 1e-6` brep-bench checks for #698 conic/G2 sections (`conic-edge`,
  `parabolic-cylinder-rim`, `g2-edge`) and #700 extrusion-surface fillets
  (`elliptic-cylinder-rim`, `elliptic-hole-rim`, `elliptic-boss-root`,
  `spline-boss-rim`) in `tests/brep_bench_conic_g2_extrusion_699.rs`.
- Unit tests in `convex_polyhedron/{inradius, detect, shrink}.rs` for Chebyshev inradius,
  strict convexity, `orient2d` cap hulls, and segment clipping.
