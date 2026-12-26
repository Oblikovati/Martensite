# Area baselines changed by #700

Each row is a dataset case whose area check held a behavior-1 value. "New" is the
behavior-2 area at the case's own epsilon (1e-4). "1e-10" is behavior 2 at epsilon
1e-10. The mesh series is the triangulated area after `BRepMeshIncrementalMesh` at
relative deflections 0.004, 0.001 and 0.00025, each on a cleaned shape. A series that
does not change from one deflection to the next means the mesher kept the same
triangulation. Each series is near the new value and far from the old one. The probe that
made these numbers was temporary and is not committed.

## Offset, pipe and fillet cases

| Case | Old | New | 1e-10 | Mesh series |
| --- | --- | --- | --- | --- |
| bugs_modalg_2_bug5805_12 | 1006.59 | 982.243 | 982.204 | 982.187, 982.187, 982.187 |
| bugs_modalg_2_bug5805_10 | 1065.08 | 1041.34 | 1041.303 | 1041.278, 1041.278, 1041.278 |
| bugs_modalg_2_bug5805_21 | 304.115 | 244.194 | 244.194 | 244.192, 244.170, 244.179 |
| bugs_modalg_2_bug5805_22 | 552.913 | 492.68 | 492.679 | 492.673, 492.625, 492.645 |
| bugs_modalg_2_bug5805_24 | 540.231 | 479.695 | 479.694 | 479.686, 479.639, 479.659 |
| bugs_modalg_2_bug5805_33 | 443.123 | 418.337 | 418.336 | 418.273, 418.282, 418.306 |
| bugs_modalg_2_bug5805_34 | 906.895 | 881.493 | 881.491 | 881.354, 881.372, 881.425 |
| bugs_modalg_2_bug5805_35 | 940.867 | 915.368 | 915.368 | 915.226, 915.246, 915.298 |
| bugs_modalg_2_bug5805_36 | 882.928 | 856.819 | 856.818 | 856.685, 856.702, 856.755 |
| bugs_modalg_2_bug5805_45 | 909.684 | 744.176 | refused at 1e-10 | 744.090, 744.096, 744.120 |
| bugs_modalg_2_bug5805_46 | 1627.98 | 1461.92 | refused at 1e-10 | 1461.731, 1461.749, 1461.797 |
| bugs_modalg_2_bug5805_47 | 1673.57 | 1507.73 | 1507.726 | 1507.539, 1507.561, 1507.609 |
| bugs_modalg_2_bug5805_48 | 1615.27 | 1448.9 | refused at 1e-10 | 1448.710, 1448.728, 1448.776 |
| bugs_modalg_3_bug5805_9 | 518.774 | 495.651 | 495.614 | 495.601, 495.601, 495.601 |
| bugs_modalg_5_bug23706_2 | 245.495 | 241.61 | 241.610 | 241.581, 241.602, 241.607 |
| bugs_modalg_7_bug31845_2 | 210.825 | 213.281 | 213.281 | 212.914, 212.914, 212.915 |
| blend_buildevol_f4 | 50306.6 | 49504 | 49504.087 | 49495.924, 49496.489, 49500.372 |
| blend_simple_j8 | 51928.1 | 51078.3 | 51078.272 | 51070.523, 51071.191, 51074.779 |
| pipe_standard_b5 | 4272.58 | 4069.14 | 4069.158 | 4069.079, 4069.079, 4069.079 |
| pipe_standard_e6 | 4352.33 | 4698.81 | 4698.811 | 4698.047, 4698.200, 4698.375 |
| pipe_standard_f4 | 4702.76 | 4583.14 | 4583.146 | 4582.315, 4582.400, 4582.715 |
| buildevol_f1 | 78977.9 | 76961.4 | 76961.435 | 76955.869, 76955.812, 76954.383 |
| buildevol_f4 | 50306.6 | 49504 | 49504.087 | 49495.924, 49496.489, 49500.372 |
| simple_j6 | 79953.8 | 77931.6 | 77931.609 | 77927.099, 77927.037, 77927.107 |
| simple_j8 | 51928.1 | 51078.3 | 51078.272 | 51070.523, 51071.191, 51074.779 |
| M1 | 1135.18 | 1147.87 | 1147.869 | 1147.879, 1147.824, 1147.859 |

`bug5805_11`, `bug5805_2` and `bug5805_23` build the same result as `bug5805_10`,
`bug5805_12` and `bug5805_22`, and their baselines move with them. In every case a face on a
`SurfaceOfExtrusion` or `OffsetSurface` changes. For example, the offset face of
`bug5805_21` is 289.969 with behavior 1, 230.048 with behavior 2, and 230.031 to 230.043 in
the meshes.

## Other cases

| Case | Old | New | Independent value |
| --- | --- | --- | --- |
| `bcut_complex::E3`, `space2` | 123.107 | 126.644 | meshes 126.470, 126.537, 126.551 |
| `removefeatures` C6 to D6, G2 (ANC101) | baseline | baseline + 1 | one face is 290.034 with behavior 1, 291.051 with behavior 2 at 1e-4 and at 1e-10 |
| IGES PRO20358-X28 | 9967.073 | 8831.861 | meshes 8829.197, 8831.077, 8831.631 |
| IGES PRO20538-V15 | 1376.910 | 1177.860 | meshes 1175.937, 1178.706, 1177.892 |
| IGES PRO20358-W10 | 43503.462 | 43502.299 | mesh 43502.257 at deflection 0.005 |
| IGES PRO20358-W11 | 15104.295 | 15104.059 | mesh 15104.106 at deflection 0.005 |
| `bugs_modalg_4::bug77_2`, `result_0`..`result_2_a` | pinned at 1e-4 | pinned at 1e-8 | its B-spline face is 4029860.2 at 1e-8 in both engines; at 1e-4 a six-digit pin moved with every engine change inside the target, so the pin now measures at 1e-8 (`result_1` becomes 1.08003e+07, Ixy 5.30443e+12) |
| `bugs_modalg_7::bug32447_4`, `r1` | 691.348, error 5.3394e-05 | 690.522, error 1.08269e-07 | behavior 1 at 1e-6 gives 690.518; behavior 2 at 1e-10 gives 690.5221 |
| `bugs_modalg_5::bug23706_3` | 1.67216 | 57.547 | see below |
| IGES bug23591_VZ-387 | 167435.704 | 167468.608 | an independent Green integration over the pcurve loop, with fixed composite Gauss rules split at the pcurve knots and at the surface-knot crossings, gives 167468.608153 at 4, 8 and 16 sub-steps per span; the pcurves stay inside the face bounds, so no clamping is involved |

## The folded rim of bug23706_3

The three B-spline faces of `bug23706_3` have about 150 surface knots packed into the last
1e-5 of their V range. The surface folds there. Meshes (1.676, 1.706, 1.716) and a
400 x 400 classified grid (0.168, 0.730, 0.639 per face) do not sample that band, and they
agree with behavior 1 at 1e-4. They do not agree with behavior 1 at 1e-6, which gives 45.5
for one face. A classified grid of 400 x 4000 points over the last 1e-4 of V alone gives
4.743, 29.644 and 23.746. Behavior 2 gives 4.784, 29.188 and 23.435 for the whole faces.
So the parametric area of the faces is about 57.5, and the old value missed the band.

No other case had a mesh series or grid that agreed with the old value.

## Volume baselines changed by #718

Extending behavior 2 to `BRepGProp::volume_properties_eps` corrected 17 dataset volume
baselines that previously held behavior-1 values. Each shifted value was cross-checked
against behavior 2 at `1e-8` and against `BRepGProp::volume_properties_gk` at `1e-8`.

| Case | Old | New (1e-4) | Behavior 2 (1e-8) | Gauss-Kronrod (1e-8) |
| --- | --- | --- | --- | --- |
| `offset_faces_type_i_f6` | 925.617 | 911.733 | 911.7315 | 911.7315 |
| `offset_faces_type_i_f8` | 811.465 | 798.638 | 798.6342 | 798.6342 |
| `offset_faces_type_i_l3` | 340.505 | 330.762 | 330.7613 (err 7.5e-10) | incomplete (-1.0) |
| `offset_faces_type_i_l4` | 246.795 | 252.138 | 252.1379 (err 5.5e-10) | incomplete (-1.8e-3) |
| `offset_faces_type_i_l5` | 352.331 | 347.429 | 347.4291 | 347.4291 |
| `bugs_modalg_7_bug28828_21` | 446298 | 446300 | 446299.748 | 446299.742 |
| `bugs_modalg_7_bug28828_6` | 73604.1 | 73604.4 | 73604.386 | 73604.344 |
| `removefeatures` C6 to D6, G2 (ANC101) | baseline | baseline - 10 | 8182810.36 (C8) | 8182810.60 (C8) |
