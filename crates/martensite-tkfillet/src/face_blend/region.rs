//! The corner region of a face-face blend for any pair of faces (#698): each face is
//! trimmed along the contact curve of the blend and along its traces in the planes of
//! the end sections, up to the corner curve where the two face surfaces meet. The blend
//! face is put between the two trimmed faces and the end caps into a closed solid, on
//! edges each pair of faces shares, which the boolean then adds to the solid or removes
//! from it.
use super::boundary::{EdgeUse, SharedEdge, bounded_face, iso_pcurve};
use super::trace::{CornerSection, CurveRun, corner_curve};
use super::{FaceBlend, prism};
use martensite_tkbrep::brep::{BRepBuilder, BRepTool};
use martensite_tkbrep::topexp::Explorer;
use martensite_tkbrep::topods::{self, Face, Shape, Shell, Solid, Vertex};
use martensite_tkernel::precision;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg3d::geom::{GeomBSplineSurface, GeomSurface};
use martensite_tkg3d::top_abs::ShapeEnum;
use martensite_tktopalgo::brep_builder_api::BRepBuilderAPIMakeVertex;
use martensite_tktopalgo::brep_check::BRepCheckAnalyzer;
use martensite_tktopalgo::brep_lib::{
    orient_closed_solid, same_parameter_shape, update_tolerances,
};

/// The edges and vertices of one cut of the region: the contacts, the corner, the trace
/// of each face from its contact to the corner, and the blend section between the
/// contacts, with the guide parameter of the cut.
struct Cut {
    v: f64,
    contacts: [Vertex; 2],
    corner: Vertex,
    traces: [(SharedEdge, bool); 2],
    section: (SharedEdge, bool),
    section_data: CornerSection,
}

/// The guide parameters where the region is cut: both ends of an open blend; both ends
/// and the middle of a closed one, so that no trimmed face goes around a whole turn.
fn cuts(s: &GeomBSplineSurface, tol: f64) -> Result<(Vec<f64>, bool), Failure> {
    let (u0, _, v0, v1) = s.bounds();
    if s.value(u0, v0)?.distance(&s.value(u0, v1)?) > tol {
        return Ok((vec![v0, v1], false));
    }
    Ok((vec![v0, 0.5 * (v0 + v1)], true))
}

/// The cut of the region at the guide parameter `v`.
fn cut_at(
    s: &GeomBSplineSurface,
    v: f64,
    bases: &[Handle<dyn GeomSurface>; 2],
    tol: f64,
) -> Result<Cut, Failure> {
    let (u0, u1, _, _) = s.bounds();
    let iso = s.v_iso(v)?;
    let data = CornerSection::compute(&iso, (u0, u1), bases, tol)?;
    let vertex = |p| BRepBuilderAPIMakeVertex::new(p)?.vertex();
    let contacts = [vertex(data.contacts[0])?, vertex(data.contacts[1])?];
    let corner = vertex(data.corner)?;
    let trace = |i: usize| {
        let t = &data.traces[i];
        SharedEdge::new(
            &CurveRun {
                curve: t.curve.clone(),
                range: (t.at, data.corner_at[i]),
            },
            [&contacts[i], &corner],
        )
    };
    let traces = [trace(0)?, trace(1)?];
    let section = SharedEdge::new(
        &CurveRun {
            curve: iso,
            range: (u0, u1),
        },
        [&contacts[0], &contacts[1]],
    )?;
    Ok(Cut {
        v,
        contacts,
        corner,
        traces,
        section,
        section_data: data,
    })
}

/// The edges of a span of the guide between two cuts: the contact curve on each face
/// and the corner curve, each from the first cut to the second.
struct SpanEdges {
    contacts: [(SharedEdge, bool); 2],
    corner: (SharedEdge, bool),
}

/// The edges of the span from `a` to `b` (`vb` is the guide parameter of `b`, which
/// differs from `b.v` at the end of a closed blend).
fn span_edges(
    s: &GeomBSplineSurface,
    [a, b]: [&Cut; 2],
    vb: f64,
    bases: &[Handle<dyn GeomSurface>; 2],
    tol: f64,
) -> Result<SpanEdges, Failure> {
    let (u0, u1, _, _) = s.bounds();
    let middle = CornerSection::compute(&s.v_iso(0.5 * (a.v + vb))?, (u0, u1), bases, tol)?;
    let ends = [a.section_data.corner, b.section_data.corner];
    let corner = corner_curve(bases, ends, middle.corner, tol)?;
    let contact = |i: usize, u: f64| {
        SharedEdge::new(
            &CurveRun {
                curve: s.u_iso(u)?,
                range: (a.v, vb),
            },
            [&a.contacts[i], &b.contacts[i]],
        )
    };
    Ok(SpanEdges {
        contacts: [contact(0, u0)?, contact(1, u1)?],
        corner: SharedEdge::new(&corner, [&a.corner, &b.corner])?,
    })
}

/// The use of `e` along its run (`forward`) or against it.
fn use_of(
    e: &(SharedEdge, bool),
    forward: bool,
    pcurve: Option<Handle<dyn martensite_tkg2d::geom2d::Geom2dCurve>>,
) -> EdgeUse<'_> {
    EdgeUse {
        edge: &e.0,
        up: e.1 == forward,
        pcurve,
    }
}

/// A copy of `surface`, so that each face has its own: two faces that share an edge
/// on one surface would give it two pcurves there, which reads as a seam.
fn own_copy(surface: &Handle<dyn GeomSurface>) -> Result<Handle<dyn GeomSurface>, Failure> {
    let s = surface
        .get()
        .ok_or_else(|| Failure::new("FaceBlend: null surface"))?;
    Ok(s.copy()?.cast::<dyn GeomSurface>())
}

/// The faces of the span from `a` (at `va`) to `b` (at `vb`): the blend face and
/// both trimmed faces.
fn span_faces(
    blend: &FaceBlend,
    [a, b]: [&Cut; 2],
    (va, vb): (f64, f64),
    bases: &[Handle<dyn GeomSurface>; 2],
    tol: f64,
) -> Result<[Face; 3], Failure> {
    let s = blend
        .surface
        .get()
        .ok_or_else(|| Failure::new("FaceBlend: null surface"))?;
    let (u0, u1, _, _) = s.bounds();
    let e = span_edges(s, [a, b], vb, bases, tol)?;
    let blend_uses = [
        use_of(&e.contacts[0], true, Some(iso_pcurve(u0, true)?)),
        use_of(&b.section, true, Some(iso_pcurve(vb, false)?)),
        use_of(&e.contacts[1], false, Some(iso_pcurve(u1, true)?)),
        use_of(&a.section, false, Some(iso_pcurve(va, false)?)),
    ];
    let blend_surface: Handle<dyn GeomSurface> = blend.surface.clone().into_upcast();
    let trimmed = |i: usize| {
        // The contact curve is trimmed along the pcurve the walking gives on the face.
        let contact = blend.contacts[i]
            .get()
            .ok_or_else(|| Failure::new("FaceBlend: null contact pcurve"))?;
        let uses = [
            use_of(&e.contacts[i], true, Some(contact.copy()?.cast())),
            use_of(&b.traces[i], true, None),
            use_of(&e.corner, false, None),
            use_of(&a.traces[i], false, None),
        ];
        bounded_face(&own_copy(&bases[i])?, &uses)
    };
    Ok([
        bounded_face(&own_copy(&blend_surface)?, &blend_uses)?,
        trimmed(0)?,
        trimmed(1)?,
    ])
}

/// The end cap of an open blend at `cut`: the blend section and the traces of both
/// faces to their corner, in the plane of the section.
fn cap_face(cut: &Cut) -> Result<Face, Failure> {
    let uses = [
        use_of(&cut.section, true, None),
        use_of(&cut.traces[1], true, None),
        use_of(&cut.traces[0], false, None),
    ];
    bounded_face(&cut.section_data.plane, &uses)
}

/// The edges of `face` with the orientation they have in it.
fn edge_uses(face: &Shape) -> Result<Vec<Shape>, Failure> {
    let mut ex = Explorer::new(face, ShapeEnum::Edge, ShapeEnum::Shape)?;
    let mut edges = Vec::new();
    while ex.more() {
        edges.push(ex.current().clone());
        ex.next()?;
    }
    Ok(edges)
}

/// `faces` oriented coherently from the first: a face that uses a shared edge the
/// way its oriented neighbour does is reversed. Standard_Failure naming the count of
/// faces when some face shares no edge with the others.
fn coherent(faces: &[Face]) -> Result<Vec<Shape>, Failure> {
    let mut oriented: Vec<Option<Shape>> = vec![None; faces.len()];
    oriented[0] = Some(faces[0].clone().into_shape());
    let mut pending = vec![0];
    while let Some(i) = pending.pop() {
        let Some(reference) = oriented[i].clone() else {
            continue;
        };
        for e in edge_uses(&reference)? {
            for (j, f) in faces.iter().enumerate() {
                if oriented[j].is_some() {
                    continue;
                }
                let Some(other) = edge_uses(&f.clone().into_shape())?
                    .into_iter()
                    .find(|x| x.is_same(&e))
                else {
                    continue;
                };
                let same = other.orientation() == e.orientation();
                oriented[j] = Some(if same {
                    f.reversed()
                } else {
                    f.clone().into_shape()
                });
                pending.push(j);
            }
        }
    }
    oriented.into_iter().collect::<Option<Vec<_>>>().ok_or_else(|| {
        Failure::with_message("Standard_Failure", &format!(
            "face blend: the {} faces of the corner region are not connected by their edges, expected one closed shell", faces.len()
        ))
    })
}

/// The closed solid of `faces`, with tolerances measured from its geometry;
/// Standard_Failure when it is not a valid solid.
fn closed_solid(faces: &[Face]) -> Result<Shape, Failure> {
    let builder = BRepBuilder::default();
    let mut shell = Shell::default();
    builder.make_shell(&mut shell);
    let mut shell_shape = shell.into_shape();
    for f in coherent(faces)? {
        builder.add(&mut shell_shape, &f)?;
    }
    let mut solid = Solid::default();
    builder.make_solid(&mut solid);
    let mut shape = solid.into_shape();
    builder.add(&mut shape, &shell_shape)?;
    let mut solid = topods::solid(&shape)?;
    orient_closed_solid(&mut solid)?;
    let shape = solid.into_shape();
    // The edge and vertex tolerances are measured from the curves and pcurves they join,
    // from the confusion up, not set to the search tolerance `tol`.
    same_parameter_shape(&shape, precision::confusion(), false)?;
    update_tolerances(&shape, true)?;
    if !BRepCheckAnalyzer::new(&shape, true, false, false)?.is_valid()? {
        return Err(Failure::with_message(
            "Standard_Failure",
            &format!(
                "face blend: the corner region of {} faces fails BRepCheck, expected a valid solid",
                faces.len()
            ),
        ));
    }
    Ok(shape)
}

/// The corner region of `blend` between `faces`: the extrusion of the constant section
/// of two planar faces, else the general region. Every face pair goes through this.
pub(super) fn corner_region(
    blend: &FaceBlend,
    faces: [&Face; 2],
    tol: f64,
) -> Result<Shape, Failure> {
    if let Some(region) = prism::constant_section_region(blend, faces)? {
        return Ok(region);
    }
    let bases = [BRepTool::surface(faces[0])?, BRepTool::surface(faces[1])?];
    general_region(blend, &bases, tol)
}

/// The general corner region of `blend` between the faces of surfaces `bases`: a
/// closed solid bounded by the blend face, both faces trimmed along the contact curves
/// and the corner curve, and the end caps of an open blend.
pub(super) fn general_region(
    blend: &FaceBlend,
    bases: &[Handle<dyn GeomSurface>; 2],
    tol: f64,
) -> Result<Shape, Failure> {
    let s = blend
        .surface
        .get()
        .ok_or_else(|| Failure::new("FaceBlend: null surface"))?;
    let (_, _, _, v1) = s.bounds();
    let (vs, closed) = cuts(s, tol)?;
    let cut_list: Vec<Cut> = vs
        .iter()
        .map(|&v| cut_at(s, v, bases, tol))
        .collect::<Result<_, _>>()?;
    let mut faces = Vec::new();
    for w in cut_list.windows(2) {
        faces.extend(span_faces(
            blend,
            [&w[0], &w[1]],
            (w[0].v, w[1].v),
            bases,
            tol,
        )?);
    }
    if closed {
        // The last span closes on the first cut, at the end parameter of the guide.
        let (last, first) = (&cut_list[cut_list.len() - 1], &cut_list[0]);
        faces.extend(span_faces(blend, [last, first], (last.v, v1), bases, tol)?);
    } else {
        faces.push(cap_face(&cut_list[0])?);
        faces.push(cap_face(&cut_list[1])?);
    }
    closed_solid(&faces)
}
