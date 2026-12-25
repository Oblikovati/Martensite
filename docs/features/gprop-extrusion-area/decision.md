# Kernel decision: one adaptive surface engine for every BRepGProp surface method

Issue [#700](https://github.com/Oblikovati/Martensite/issues/700). This decision extends
[numerical behavior 2](../surface-integration-accuracy/decision.md) and does not change
that decision.

`BRepGProp::surface_properties` and `BRepGProp::surface_properties_eps` use numerical
behavior 2, as `surface_properties_with_options` does. Their signatures stay the same.
Their values change where behavior 1 was inaccurate. Exhausted refinement returns
`StdFail_NotDone` and does not return a value. The OCCT-faithful behavior-1 arithmetic
is still available through `BRepGPropSinert` and `BRepGPropGauss`, for replay.

Behavior 2 gets two rules for the inner U integral:

1. The first U spans are the union of the knots of the face tool and the `CN`
   continuity breaks of the surface adaptor. Gauss rules converge at their order only
   on smooth integrands. The adaptor gives the breaks for every surface type: B-spline
   knots, and also the knots of the basis curve of an extrusion or a revolution.
2. The inner budget is `0.1 eps max(|m|, s)`, with `s = |M_box| / |v2 - v1|`. Here
   `M_box` is the fixed-order area of the parameter box of the face, and `s = 0` when
   it is not finite. Each inner error adds to the face error, multiplied by `|dv|`. A
   relative target that is not attainable on a vanishing inner integral must not make
   refinement fail.

There is no surface-type branch, retry, mesh fallback or wider tolerance. The
volume integrator is not changed.
