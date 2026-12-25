# Blend section laws (#698)

## Scope

Issue #698 asks for four things in the edge blend of `martensite-tkfillet`:

1. A section that is curvature continuous (G2) with both faces.
2. A conic section with a rho value.
3. A setback distance per edge at a corner where three or more blends meet.
4. A blend between two faces that share no edge (face fillet).

All four items are done, with the limits listed in "Not done".

## Design

A section law (`SectionLaw`) belongs to one contour and is stored on its `FilSpine`.
`BRepFilletAPIMakeFillet::set_section_law(law, ic)` sets it.

- `Circular`: the arc of the radius, as before. The `FilletShape` still selects how
  the arc is written.
- `Conic(ConicRho)`: a rational quadratic with the poles `[P1, T, P2]` and the apex
  weight `w = rho / (1 - rho)`. `ConicRho::new` declines values outside `0 < rho < 1`.
- `CurvatureContinuous`: a quartic Bezier curve with the poles
  `[P1, P1 + (T - P1)/2, B2, P2 + (T - P2)/2, P2]`.

`P1` and `P2` are the contact points of the rolling ball of the radius. Because of
this, the radius still sets where the blend meets its faces. `T` is the apex of the
end tangents, `T = C + R^2 (M - C) / |M - C|^2`. In this formula, `C` is the center
and `M` is the middle of the chord. `T` is smooth in `P1`, `P2` and `C`, so its first
and second derivatives along the guide come from those of the circle data through
second-order jets (`section_jet.rs`). The approximator gets exact `D1` and `D2`.

For the quartic, `B2` is `T` when both faces are flat across the border. On a curved
face, `B2` moves off the tangent line by `h = 4/3 * kappa * a^2`. In this formula,
`kappa` is the normal curvature of the face in the section direction, which comes
from its second fundamental form. This makes the end curvature equal to `kappa`. By
the linkage-curve theorem (Pegna and Wolter), G1 plus equal normal curvature in one
transverse direction gives G2. The derivatives of `kappa` along the guide need the
third derivatives of the face. They are not computed, so a section on a curved face
reports its derivatives as unknown. The sweep approximation then fits on positions
only, which is an existing contract of the blend functions.

All laws use the one walking and approximation pipeline (`ConstRad`, `EvolRad`).
The circular closed forms are gated on the law:

- the KPart cylinder and cone (`kparticular`);
- the torus of two corners (`toric_rotule`);
- the torus and sphere of three corners.

A three-corner with a non-circular law goes to the filling. The paths that build
circles only decline by the name `ChFi3d_SectionLawDecline`. These paths are the
blends on a restriction (surface-restriction, restriction-restriction) and
`SimulSurf`. Faces that are tangent (the apex at infinity) are also declined.

`set_continuity(G1 | G2)` is now kept as `C1 | C2`. The sweep approximation knows
only C0, C1 and C2, and every walked blend failed on G2. This was step 1 of the
reproduction in the issue.

## Face-face blend

`FaceBlend::compute(face1, face2, radius, options)` (module `face_blend`) makes a blend
between two faces that share no edge. The ball is on the side of the outer normal of
each face. Each face surface is offset by the radius along that normal. The guide is the
one curve where the two offsets meet, bounded by the projections of the vertices of the
faces. Then the `ConstRad` walking, its inverse and the sweep approximation of the edge
blend make the surface and the contact curves on both faces, so every section law
applies. The function returns the surface, its contact pcurves and the reached
tolerance, and `FaceBlend::face` gives it as a face. `BRepFilletAPIMakeFaceBlend` puts the blend into a solid. The section of the corner is
the same all along the guide in two cases. With two planar faces the guide is straight,
and the region is extruded. With two surfaces of revolution about one axis (a plane
normal to it, or a coaxial cylinder, cone, sphere or torus) the guide is a circle about
that axis. The region is then the revolution of one section face, bounded by the
section curve and the meridians of both faces to their corner, over the span of the
blend, or the full turn when the blend closes. The region between the first section
and the two tangent legs to the apex is swept along the guide exactly. It is then fused
into the solid (`BallSide::Outside`, which adds material) or cut from it
(`BallSide::Inside`, which removes material), and the result must pass `BRepCheck`.
Any other pair of faces is declined by name, since their sections change along the
guide. The walking deflection is scaled by the length of the guide, as the edge blend
scales it. Without this scaling a curved guide stopped after its first section. The parity of the fillet-function
choice comes from the orientation of the guide: odd when `(m1 x m2) . guide' < 0`,
where `m_i` point from the contacts to the center.

These cases are declined by the name `ChFi3d_FaceBlendDecline`:

- the radius is not positive;
- the offsets do not meet, so no ball of the radius touches both faces;
- the offsets meet in more than one curve, so the guide is ambiguous;
- the faces cover no length of the guide;
- the walking finds no section at the middle of the guide.

## Corner setback

`BRepFilletAPIMakeFillet::set_setback(ic, vertex, distance)` sets, for a contour, the
distance along the contour from an end vertex at which its blend stops. This is the
semantics of a SolidWorks setback. A vertex with a setback goes to the plate corner
(`PerformMoreThreeCorner`). The neighbours meet there first, as without a setback. Then
each contour with a setback ends at the guide parameter of its section at arc length
`distance` from the vertex. The arc length is measured along the contour edge to the
projection of the section's contact point, with `AbscissaPoint::length_between`, and
the parameter is found by bisection over the surface data nearest to the vertex. The
section is set on both faces, and the neighbours are taken as not meeting. The plate joins the
ends, and the face interferences of each stripe are cut at that parameter.

These cases are declined by the name `ChFi3d_SetbackDecline`, and the decline reaches
the caller of `build` instead of being kept as a faulty vertex:

- a distance that is not positive;
- a vertex that does not end the contour;
- a vertex where fewer than three blends meet;
- a setback nearer to the vertex than the meeting of the blend with a neighbour, where
  the blends would overlap, or beyond the surface data nearest to the vertex.

## Evidence

`tests/blend_section_laws_698.rs` uses a 20 mm box with a 5 mm blend:

- circular: the border curvature is 1/5, and the volume is `8000 - (1 - pi/4) 25 * 20`;
- G2: the border curvature is 0 (below 1e-6), and the volume agrees with the area of
  the quartic by Gauss-Legendre within 1e-3;
- conic, rho 0.5: the volume is `8000 - 12.5/3 * 20` within 1e-3;
- G2 on the equator of a lower hemisphere: both principal curvatures at the sphere
  border are 1/10, and at the disk border they are 0, within 1e-3;
- three G2 blends at a box corner give a valid solid through the filling.

`tests/face_blend_698.rs`: a floor and a wall that do not touch give a quarter
cylinder of radius 2 (its area is `pi/2 * 2 * 10` within 1e-3, and its points are at
distance 2 from the closed-form axis). A wall that leans by 0.3 rad gives the arc
`(pi/2 - 0.3) * 2 * 10`. A G2 face blend lies between the arc and the two legs. Faces
that are parallel and too far apart, and a negative radius, are declined by name.

In `tests/face_blend_698.rs`, a floor and a wall across a groove gain
`(1 - pi/4) R^2 L` within 1e-3. A block with a 1 mm chamfer and a 3 mm ball inside
loses `((1 - pi/4) 9 - 0.5) L` within 1e-3. A plate and a coaxial boss of radius 5 across a ring groove gain the revolved
spandrel by Pappus, `R^2 (1 - pi/4) 2 pi (5 + R (10 - 3 pi)/(12 - 3 pi))`, within
1e-3. A plane tilted from the boss axis is declined.

`tests/corner_setback_698.rs` uses a 20 mm box with three 5 mm blends and 8 mm setbacks:

- the result is valid;
- every blend starts at 8 from the corner within 1e-6;
- the patch normal equals the blend normal at each end within 2e-2;
- the volume is between `V0 - 8^3` and `V0`, where
  `V0 = 8000 - 3 (1 - pi/4) 25 (20 - 8)`.

On a quarter cylinder, the corner where the rim arc (radius 10) meets two straight
edges takes a 5 mm setback. The torus blend of the rim starts at the angle 5/10 rad
within 1e-6, which is the closed-form arc length.

The box volume is 7691.69. The same corner without a setback is 7699.02, so the setback
corner removes slightly more material, and the bound "between the no-setback value and
the sharp box" does not hold. A setback of 2 is declined, because the blends meet at 5.

## Not done

- A face-face blend in a solid where the section changes along the guide (faces that
  are not two planes or coaxial surfaces of revolution). This is declined by name. It
  needs the region to be swept with a changing section, or the faces to be trimmed
  along the contacts and the blend sewn in.
- Exact derivatives of the curved-face G2 section, which need the third derivatives of
  the faces.
- Non-circular laws on the restriction paths and in `SimulSurf` (these are declined
  by name).
- The equator of an upper hemisphere (`with_latitudes(r, 0, pi/2)`) gives no contour
  in `Add`, with any law. The lower hemisphere works. This is a separate defect that
  was found during this work.
