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

`FaceBlend::compute(face1, face2, radius, options)` (module `face_blend`, also re-exported
from `brep_fillet_api`) makes a blend between two faces that share no edge. The ball rolls
on `options.side` of the material, using `options.law` and `options.continuity` (`G1`/`G2`
map to `C1`/`C2` for the sweep approximator). Each face surface is offset by the radius
along that normal. The guide is the curve where the two offsets meet, trimmed to the range
where both ball contacts lie on the two faces (`face_blend/range.rs`). When the offsets
meet in more than one curve (such as a plane with a half-cylinder or a coaxial torus), each
candidate is filtered by `covered_range` on the trimmed faces and the call declines as
ambiguous only if more than one covered guide remains. Then the `ConstRad` walking (with
`tol_guide` derived from `spine.resolution(options.tol3d)`), its inverse and the sweep
approximation of the edge blend build the surface and the contact curves on both faces, so
every section law applies. `FaceBlend` exposes `surface()`, `contacts()` (both returning
independent copies so shared references cannot mutate published state), `tolerance()`, and
`face()`. `BRepFilletAPIMakeFaceBlend` puts the blend into a solid for any pair of faces
whose surfaces meet in a corner beside the blend, and exposes `modified`, `generated`, and
`is_deleted` history queries.

The corner region is a closed solid (`face_blend/region.rs`). In the plane of a blend
section, each face surface leaves a trace (the intersection of the plane and the
surface). From its contact point, the trace of the first face runs toward the corner (the
direction of the section at that contact) up to its first intersection with the surface
of the second face. That point is the corner of the section. The corner curve is the
intersection curve of the two face surfaces that passes through the corners of both ends
and of the middle of the span. The region is bounded by:

- the blend face;
- each face trimmed along its contact curve (the pcurve that the walking gives on that
  face), the traces at both ends of the span, and the corner curve;
- at both ends of an open blend, a planar cap: the end section and the two traces.

The guide range is where the contacts of the ball lie on both faces (`face_blend/range.rs`).
The face surface is at the radius from the guide only at the contacts, so the contact
curve leaves a face only where an edge of the face (other than a seam) comes exactly the
radius from the guide. These crossings cut the guide into pieces. Between two crossings a
contact stays inside or outside a face, so the face classifier at one point of each piece
classifies the whole piece. The range is the one run of pieces where the contacts are on
both faces, joined across the seam of a periodic guide. The range used to come from the
projections of the face vertices. For a wall that covers only `y` in [2, 8] of a floor
over [0, 10], that gave [0, 10]. The contacts give [2, 8]. A closed guide that no crossing
cuts is covered whole.

Each face is offset by the radius as its exact elementary equivalent (a parallel plane, a
cylinder, sphere or torus of the new radius, a moved cone), so the guide is an exact
intersection. With the generic offset surface, a plane and a sphere gave no guide.

When a section plane contains the axis of a cone, the intersection returns the same
generator line in both orientations and again as trimmed pieces. Curves that pass through
the contact point and run along each other on both sides of it, at 100 contact tolerances,
are one curve, and the one with the widest range is used.

A closed guide (no crossing cuts it) is cut at
its start and at its middle into two spans, so that no trimmed face goes around a whole
turn. Each edge is made once and shared by its two faces, with a pcurve on each face: an
iso line on the blend face, the walking pcurve for a contact curve, and a projection for
a trace or a corner curve. Each face has its own copy of its surface, because two pcurves
of one edge on one surface read as a seam. Wire orientation in parameter space uses the
exact `orient2d` predicate at the lexicographically minimum 2d vertex rather than a
floating-point area sum. The faces are oriented from the first one across their shared
edges. Every pcurve is registered at the confusion and then measured (`SameParameter` from
the confusion, then `UpdateTolerances`): the tolerance a projection reports is not a
measured deviation, and the search tolerance of the walking must not become an edge
tolerance, and the region must pass `BRepCheck`. It is then fused into the solid
(`BallSide::Outside`, which adds material) or cut from it (`BallSide::Inside`, which
removes material). When an outside fuse bridges a closed ring groove, the corner region's
base seals the groove pocket into an internal void shell; any non-outer shell containing a
face derived from the corner region is stripped with `BRepToolsReShape` (preserving any
pre-existing cavities of the input solid) and its removed faces, edges, and vertices are
merged into the operation history, so a closed groove is filled solid with one outer shell
while an open through-groove stays a through-tunnel. The result must pass both
`BRepCheckAnalyzer` and `BRepAlgoAPICheck` self-interference analysis.

Two planar faces have a straight guide and the same section everywhere. For them the
region is the extrusion of the first section (`face_blend/prism.rs`). This is a fast path
inside `region::corner_region`. The unit test `prism_fast_path_matches_the_general_region`
builds both regions on the floor and wall across a groove (ball outside) and on a
notched block (ball inside). The two results have the same number of faces (7 and 18),
volumes within 1e-12, and both are valid. The revolution of one section for two coaxial
surfaces of revolution was deleted: on the plate and boss it gives 11 faces where the
general region gives 13, and its volume differs by 3.9e-6.

Two details came out of the closed cases. The edge maker brings the range of a periodic
curve into its period, so the pcurves are made on the range the edge keeps. Before this,
a corner pcurve on the boss was one period away from its neighbours. Merging separately
made faces by sewing re-projects the vertex parameters in the same way, so the region
shares its edges instead of sewing them.

The walking deflection is scaled by the length of the guide, as the edge blend
scales it. Without this scaling a curved guide stopped after its first section. The parity of the fillet-function
choice comes from the orientation of the guide: odd when `(m1 x m2) . guide' < 0`,
where `m_i` point from the contacts to the center.

These cases are declined by the name `ChFi3d_FaceBlendDecline`. Each one has no
geometric solution:

- the radius is not positive;
- the offsets do not meet, so no ball of the radius touches both faces;
- the offsets meet in more than one curve that is covered by both trimmed faces, so the
  guide is ambiguous;
- the faces cover no length of the guide;
- the walking finds no section at the middle of the guide;
- in a section plane, a face trace does not pass through its contact point, or more than
  one does;
- the trace of the first face does not meet the second face toward the corner, so the
  faces close no corner beside the blend;
- no single intersection curve of the two face surfaces passes through the corners of a
  span.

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
- G2 on the equators of both lower and upper hemispheres: both principal curvatures at
  the sphere border are 1/10, and at the disk border they are 0, within 1e-3;
- three G2 blends at a box corner give a valid solid through the filling.

`tests/face_blend_698.rs`: a floor and a wall that do not touch give a quarter
cylinder of radius 2 (its area is `pi/2 * 2 * 10` within 1e-3, its points are at
distance 2 from the closed-form axis, and mutating the returned `surface()` copy does not
change the published blend). A wall that leans by 0.3 rad gives the arc
`(pi/2 - 0.3) * 2 * 10`. A G2 face blend lies between the arc and the two legs. A plate
and a trimmed half-cylinder produce two offset intersection lines and select the one
covered guide with exact area `R acos(2/7) L`. Faces that are parallel and too far apart,
and a negative radius, are declined by name.

In `tests/face_blend_698.rs`, a floor and a wall across an open through-groove gain
`(1 - pi/4) R^2 L` (circular), `0.1 R^2 L` (G2 quartic with `Continuity::G2`), and
`R^2 / 6 * L` (parabolic conic with `rho = 0.5`), each valid with 1 shell and non-empty
`modified` history on both faces. A block with a 1 mm chamfer and a 3 mm ball inside
loses `((1 - pi/4) 9 - 0.5) L` within 1e-3 with 1 shell. A plate and a coaxial boss of
radius 5 across a closed ring groove (r in [5, 5.5], depth 1) yield 1 shell with the
groove floor marked `is_deleted`, gaining the revolved spandrel by Pappus plus the filled
groove volume `pi (5.5^2 - 5^2)` within 1e-3.

`tests/face_blend_revolved_698.rs` checks a plate with a coaxial cone (half angle 0.3) and
a plate with a sphere on the axis (radius 6, center 2 below the plate) against Pappus plus
the closed-form volume of each filled closed ring groove, asserting 1 shell on each result.
The moment of the meridian section of the rolling-ball region comes from a quadrature
written in the test from its definition (the points in no ball of radius 2 whose center is
2 above the plate and 2 clear of the boss). It is split at the kinks of the height: the
boss contact, the foot of the boss on the plate and the plate contact. At a cone angle of
0 it gives the closed form of the cylinder. The cone blend face has the area
`2 pi R (rc (pi/2 - alpha) + R (sin alpha - 1))` of its revolved arc within 1e-3, where
`rc = r0 + R (1 - sin alpha) / cos alpha` is the radius of the ball center at the corner.
A plate annulus and a coaxial torus (`R1 = 8`, `R2 = 3`) intersect in two offset circles,
select the covered outer circle, and match its Pappus arc area within 1e-3.
In `tests/face_blend_698.rs`, the wall over [2, 8] of a floor over [0, 10] gives a quarter
cylinder of length 6.

`tests/face_blend_tilted_698.rs` has no closed form. A plate tilted by 0.2 rad from the
normal of the axis of a boss of radius 5, with a closed ring groove between them, takes a
2 mm ball. The oracle is a quadrature written in the test from the definition of the
rolling-ball region (sharing `gauss_legendre` with `face_blend_revolved_698.rs`) plus the
filled ring groove volume `3 pi (5.5^2 - 5^2)` (the linear tilt term cancels by symmetry
over the annulus). Without tilt, the quadrature gives the Pappus value within 3.9e-6. With
tilt, the result is a valid single-shell solid matching the oracle within 1e-3.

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

- Free-form faces go through the same path, but no test covers them yet.
- Exact derivatives of the curved-face G2 section, which need the third derivatives of
  the faces.
- Non-circular laws on the restriction paths and in `SimulSurf` (these are declined
  by name).
