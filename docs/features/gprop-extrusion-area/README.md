# Surface area of extrusion faces

Bug [#700](https://github.com/Oblikovati/Martensite/issues/700): `BRepGProp::surface_properties`
gave 301.409 for the side of an ellipse (axes 10 and 6) extruded 6 along z. The exact
area is 6 times the perimeter, 306.323986... The brep-bench spline prism
(`spline-boss-rim` without its fillet) had a side area 5% too small. The volumes were
correct, and the reported error estimates were near 1e-16.

## Root cause

The fix for #407 corrected the nested Gauss integrator (numerical behavior 2). Only the
owned API `surface_properties_with_options` used it. `surface_properties` and
`surface_properties_eps` still ran behavior 1, which has these defects:

- The inner U budget stayed zero, so U was never refined. A face on a
  `SurfaceOfExtrusion` has only one U span, `[u1, u2]`. Its inner integral
  `int |C'(u)| du` was one fixed Gauss rule over the full turn of the ellipse.
- The second outer order erased the inner error, so the reported estimate was zero.

Behavior 2 had two more gaps on these faces:

- The U spans did not stop at the continuity breaks of the surface. On an extruded
  B-spline, one span crossed all eight segments of the bean. It used all its
  bisections before it reached a target of 1e-9.
- The inner budget was relative to the inner integral only. Near a pole or a
  degenerate iso, the inner integral is about 1e-13. Its noise cannot meet a
  relative target, so refinement stopped with `StdFail_NotDone` (dataset `bug466`).

## Fix

See [decision.md](decision.md). Both `BRepGProp` surface methods use behavior 2. The
behavior-2 inner integral starts its U spans at the union of the surface knots and the
`CN` continuity breaks of the adaptor. This applies to every surface type, with no
extrusion branch. Its budget is `0.1 eps max(|m|, |M_box| / |v2 - v1|)`, where `m` is
the inner integral and `M_box` is the fixed-order area of the parameter box of the
face. The OCCT-faithful behavior-1 arithmetic is still available through
`BRepGPropSinert::perform_domain_eps` and `BRepGPropGauss::compute_adaptive`.

## Evidence

`crates/martensite-tkprim/tests/gprop_extrusion_area.rs` builds both prisms with
`BRepPrimAPIMakePrism` and checks them against oracles that do not use Martensite:

| Case | Oracle | Before | After |
| --- | --- | --- | --- |
| Ellipse 10 x 6, side, default | 6 x AGM perimeter = 306.32398636 | 301.4085 (1.6e-2) | within 1e-5 |
| Ellipse side, eps 1e-7 and 1e-9 | same | 308.593 (7.4e-3) | within eps |
| Bean prism, side, default | 6 L, L by composite Gauss-Legendre = 56.673090177 | 322.902 (5.0e-2) | within 1e-5 |
| Bean prism, whole, eps 1e-9 | 2 A + 6 L, A = 6463/30 | wrong | within 1e-9 |
| Both volumes | 6 A, 6 pi a b | correct | unchanged, within 1e-9 |

All tests of `martensite-tktopalgo` pass, including its 133 dataset cases and the
#407 accuracy controls.

## Limits

The error is still an estimate, not a certified bound. Inner refinement has a fixed
capacity. If the capacity is not sufficient, the result is `StdFail_NotDone`, which
names the direction, the interval cap and the estimate. Example: an ellipse with axis
ratio 0.1, a full turn, at target 1e-9. At the default target of 1e-5 it completes.
