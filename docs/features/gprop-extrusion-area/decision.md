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

3. The boundary budget has the floor `16 ulp x |M_box|`, the binary64 roundoff of the face
   area. The budget of a boundary is relative to its own mass. That mass can be almost zero
   when its contributions cancel or vanish, and an error below roundoff cannot be resolved (dataset cases
   `bfuse_complex::C8` and `bopcommon_complex::H7`).

The `bcut_complex::E3` baseline for the area of `space2` changes from 123.107 to 126.644.
Meshes of the face at deflections 0.05, 0.01 and 0.003 give 126.470, 126.537 and 126.551,
which approach the new value. The ten `removefeatures` baselines on the ANC101 input
(C6 to D6, G2) each go up by 1. Behavior 1 measured one face of that input as 290.034;
behavior 2 gives 291.051 at epsilon 1e-4 and at epsilon 1e-10.

There is no surface-type branch, retry, mesh fallback or wider tolerance. The
volume integrator is not changed.
