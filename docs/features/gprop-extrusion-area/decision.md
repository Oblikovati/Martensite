# Kernel decision: one adaptive surface engine for every BRepGProp surface method

Issue [#700](https://github.com/Oblikovati/Martensite/issues/700). This decision extends
[numerical behavior 2](../surface-integration-accuracy/decision.md) and does not change
that decision.

`BRepGProp::surface_properties` and `BRepGProp::surface_properties_eps` use numerical
behavior 2, as `surface_properties_with_options` does. Their signatures stay the same.
Their values change where behavior 1 was inaccurate. Exhausted refinement returns
`StdFail_NotDone` and does not return a value. The OCCT-faithful behavior-1 arithmetic
is still available through `BRepGPropSinert` and `BRepGPropGauss`, for replay.

Behavior 2 gets these rules for the inner U integral and the boundaries:

1. The first U spans are the union of the knots of the face tool and the `CN`
   continuity breaks of the surface adaptor. Gauss rules converge at their order only
   on smooth integrands. The adaptor gives the breaks for every surface type: B-spline
   knots, and also the knots of the basis curve of an extrusion or a revolution.
2. The inner budget is `0.1 eps max(|m|, s)`, with `s = |M_box| / |v2 - v1|`. Here
   `M_box` is the fixed-order area of the parameter box of the face, and `s = 0` when
   it is not finite. Each inner error adds to the face error, multiplied by `|dv|`. A
   relative target that is not attainable on a vanishing inner integral must not make
   refinement fail.

3. The boundary budget has the floor `0.1 eps A`. `A` is the fixed-order area of the
   trimmed face along its boundary, or the box area for a natural face. A boundary budget
   relative to the boundary's own mass fails when that mass cancels or vanishes, and only
   the boundary's absolute error changes the face (`bfuse_complex::C8`,
   `bopcommon_complex::H7`, `draft_angle_i2/i5`, `tolblend_simple_b7/c2`, `simple_t5`).
4. The outer V spans of a natural face start at the `CN` breaks of the surface in V, and
   do not use the U bounds that `VKnots` gives for non-quadrics.
5. A pcurve starts its spans where it crosses a `CN` break of the surface in U or V. The
   crossings are bracketed on 16 samples per native span and bisected. The pipe face of
   `bug31631` crosses many V knots along one straight boundary. The torus of `bug26138`
   that is read back from IGES has spline pcurves that cross the surface knots. Without
   the split, its two-order estimate was too small and its area was 1.7e-4 off.

All changed baselines, with their independent evidence, are in [baselines.md](baselines.md).

The `bcut_complex::E3` baseline for the area of `space2` changes from 123.107 to 126.644.
Meshes of the face at deflections 0.05, 0.01 and 0.003 give 126.470, 126.537 and 126.551,
which approach the new value. The ten `removefeatures` baselines on the ANC101 input
(C6 to D6, G2) each go up by 1. Behavior 1 measured one face of that input as 290.034;
behavior 2 gives 291.051 at epsilon 1e-4 and at epsilon 1e-10.

Four public IGES files have one extrusion face each, and their baselines change. A mesh
at deflection 0.005 gives the new value, not the old one:

| File | Behavior 1 | Behavior 2 (1e-5 and 1e-9) | Mesh, deflection 0.005 |
| --- | --- | --- | --- |
| PRO20358-X28 | 9967.073 | 8831.861 | 8831.631 |
| PRO20538-V15 | 1376.910 | 1177.860 | 1177.892 |
| PRO20358-W10 | 43503.462 | 43502.299 | 43502.257 |
| PRO20358-W11 | 15104.295 | 15104.059 | 15104.106 |

The faulty offset of the known case `bugs_modalg_4::bug8842_5` cannot be integrated to its
target (estimate 4e11). The IGES case harness now prints this refusal and reports NaN, which
keeps the known area error, and does not panic.

There is no surface-type branch, retry, mesh fallback or wider tolerance.

## Extension for `BRepGProp::volume_properties_eps` (#718)

`BRepGProp::volume_properties_eps` also uses numerical behavior 2 when `eps < 1.0`.
Inner U spans, natural V spans and boundary pcurves split at `CN` continuity breaks of
the surface adaptor under the same rules above. For `GaussType::Vinert`, the box and
trimmed-face scale estimates come from fixed-order `Vinert` integration in volume units,
each boundary edge takes an equal share of the face budget, and a `1e-13` floor on the
unsigned box volume scale prevents signed cancellation noise from exhausting refinement.
`volume_faces` reports the summed absolute face errors divided by the total volume,
matching `volume_properties_gk`. Exhausted refinement returns `StdFail_NotDone`.
Legacy behavior-1 arithmetic remains available through `BRepGPropVinert::perform_domain_eps`
and `BRepGPropGauss::compute_adaptive`, and `BRepGProp::volume_properties` continues to
use Gauss-Kronrod integration. The 17 corrected volume baselines are recorded in
[baselines.md](baselines.md).
