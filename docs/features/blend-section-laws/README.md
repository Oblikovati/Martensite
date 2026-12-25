# Blend section laws (#698)

## Scope

Issue #698 asks for four things in the edge blend of `martensite-tkfillet`:

1. A section that is curvature continuous (G2) with both faces.
2. A conic section with a rho value.
3. A setback distance per edge at a corner where three or more blends meet.
4. A blend between two faces that share no edge (face fillet).

Items 1 and 2 are done. Items 3 and 4 are not started (see "Not done").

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

## Evidence

`tests/blend_section_laws_698.rs` uses a 20 mm box with a 5 mm blend:

- circular: the border curvature is 1/5, and the volume is `8000 - (1 - pi/4) 25 * 20`;
- G2: the border curvature is 0 (below 1e-6), and the volume agrees with the area of
  the quartic by Gauss-Legendre within 1e-3;
- conic, rho 0.5: the volume is `8000 - 12.5/3 * 20` within 1e-3;
- G2 on the equator of a lower hemisphere: both principal curvatures at the sphere
  border are 1/10, and at the disk border they are 0, within 1e-3;
- three G2 blends at a box corner give a valid solid through the filling.

## Not done

- Corner setback per edge (item 3): no input and no algorithm yet. The corner fill
  takes its boundaries at the ends of the walked blends.
- Face-face blend (item 4): the builder needs a spine that does not come from an
  edge. That is a guide made from the intersection of the offsets of the two faces.
- Exact derivatives of the curved-face G2 section, which need the third derivatives of
  the faces.
- Non-circular laws on the restriction paths and in `SimulSurf` (these are declined
  by name).
- The equator of an upper hemisphere (`with_latitudes(r, 0, pi/2)`) gives no contour
  in `Add`, with any law. The lower hemisphere works. This is a separate defect that
  was found during this work.
