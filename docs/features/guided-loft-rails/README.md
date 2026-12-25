# Guided loft along rail curves (#697)

`martensite_tkoffset::guided_loft::build_guided_loft` builds a solid loft through two or
more closed planar sections. The surface passes through one or more guide rail curves.
Before #697 the rails were only checked against the section vertices and then ignored.

## Inputs

- `LoftSectionStation`: a closed planar wire of any lines and curves
  (`LoftSectionStation::polygon` makes one from corners).
- `LoftGuideRail`: an edge with any bounded 3D curve
  (`LoftGuideRail::through_points` interpolates a cubic B-spline).
- `GuidedLoftOptions`: the rail-to-section gap bound (also the skinning precision) and
  the rail-to-surface distance bound.

## Method

The reference is OCCT `BRepFill_PipeShell` with a guide and `GeomFill_LocationGuide`:
the guide fixes how the section moves at each station. This implementation generalises
the idea to any number of rails and has one pipeline for all of them:

1. Each section is walked by arc-length fraction. All sections are walked in the same
   direction about the loft (first to last centroid).
2. The contact of each rail with each section comes from `BRepExtremaDistShapeShape`.
   It must be unique and within the tolerance, and the rail parameters must be
   monotone across the sections.
3. The rails are ordered around the first section. A common parameter `s` in `[0, M)`
   puts rail `k` at `s = k` on every section and is proportional to arc length
   between the rails.
4. A ring at span `j`, `tau` is the uniform Catmull-Rom blend of the sections at equal
   `s`. A morph then moves it onto the rail points. Each rail gives a complex ratio
   (scale and turn about the blended centroid) and a lift along the ring normal. These
   values change linearly in `s` between the rails, so the ring goes exactly through
   every rail point. One rail scales and turns the whole section. Two or more rails
   stretch it piecewise.
5. Every ring is cut at the same breakpoints (the section vertices and the rails). Each
   piece is a cubic B-spline at uniform parameters, so all rings have the same knots.
   A piece that is straight on every section stays straight.
6. Each piece becomes one bicubic B-spline face that interpolates the piece samples of
   every ring (`GeomAPI_PointsToBSplineSurface`, iso-parametric, C2). Neighbouring
   faces interpolate the same boundary column, so they share their edges exactly. The
   caps are planar faces on the end iso-curves. Sewing, `MakeSolid` and
   `orient_closed_solid` close the solid. `BRepCheckAnalyzer` checks it and
   `BRepGProp` gives its volume. A piece wider than half a ring is cut in two, so no
   face closes on itself.
7. The distance from each rail to the shell is sampled three times between consecutive
   rings and is reported as `RailDistance` (a sampled estimate). If it is more than the
   rail tolerance, the ring density doubles (4, 8, 16, 32 per span). After the last
   density the loft declines with `RailDeviationExceeded`.

## Declines

`TooFewProfiles`, `MissingGuideRails`, `InvalidTolerance`, `IncompatibleProfile`
(`Open`, `Degenerate`, `NonPlanar`, `EdgeOnToLoft`), `RailStationMismatch`,
`AmbiguousRailContact`, `RailOrderMismatch`, `RailDirectionMismatch`,
`DegenerateRailAnchor`, `RailDeviationExceeded` and `InvalidSolid`.

## Evidence

`crates/martensite-tkoffset/tests/guided_loft.rs` compares the results with closed forms:

| Case | Expected | Measured |
| --- | --- | --- |
| Square to square, one straight taper rail | 112/3 | 37.333341 |
| Same, two rails on opposite corners | 112/3 | 37.3333333332 |
| Circle r=1 to r=2, one straight rail | 28 pi / 3 = 29.321531 | 29.321536 |
| Arc-and-line "D" prism, one rail | 2 pi = 6.283185 | 6.283185 |
| Issue #697 bulge rail through (3, 3, 2) | > 16, touches the rail | 92.7967, rail distance 3.4e-15 at 4 rings/span |

## Convergence

The first version skinned the rings with ThruSections (`GeomFill_AppSurf`). It
approximates by least squares and did not converge monotonically: for the #697 rail the
distance was 1.9e-2, 4.7e-2, 1.8e-3 and 3.2e-5 at 4, 8, 16 and 32 rings per span. The
interpolating skin goes through every ring exactly. Its error between rings falls with
the ring spacing.

| Rings per span | Circular-arc rail (radius 2.5) | #697 rail (cubic through 3 points) |
| --- | --- | --- |
| 2 | 5.3e-2 | — |
| 4 | 6.6e-4 | 3.4e-15 |
| 8 | 1.9e-5 | — |
| 16 | 4.5e-6 | — |
| 32 | 7.9e-8 | — |

The #697 rail is one cubic, so the bicubic skin reproduces it exactly at the first
density (4 rings per span). `the_rail_distance_does_not_grow_when_the_ring_count_doubles`
checks the arc column of the table.

## Limits

- With one rail, the section scales about its centroid path. A rail cannot only shear
  (translate) the section.
- The sections must be planar. Rails must not pass through a ring centre.
