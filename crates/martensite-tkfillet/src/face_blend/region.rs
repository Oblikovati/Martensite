//! The corner region of a face-face blend for any pair of faces (#698): each face is
//! trimmed along the contact curve of the blend and along its traces in the planes of
//! the end sections, up to the corner curve where the two face surfaces meet. The blend
//! face is put between the two trimmed faces and the end caps into a closed solid, on
//! edges each pair of faces shares, which the boolean then adds to the solid or removes
//! from it.
use super::boundary::{EdgeUse, SharedEdge, bounded_face, iso_pcurve};
use super::trace::{CornerSection, CurveRun, corner_curve};
use super::{FaceBlend, FacePair, prism};
use martensite_tkbrep::brep::BRepBuilder;
use martensite_tkbrep::topexp::Explorer;
use martensite_tkbrep::topods::{self, Face, Shape, Shell, Solid, Vertex};
use martensite_tkernel::precision;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg2d::geom2d::Geom2dCurve;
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

/// One span of the corner region between two cuts along the blend guide.
///
/// For a closed blend whose guide wraps periodically around its seam, the closing span's
/// `end_cut` is the first cut (`v = v0`) evaluated at the upper period bound `v_span.1 = v1`,
/// so `v_span.1` intentionally differs from `end_cut.v` on that closing span.
#[derive(Clone, Copy)]
struct SpanSlice<'a> {
    start_cut: &'a Cut,
    end_cut: &'a Cut,
    v_span: (f64, f64),
}

/// The edges of a span of the guide between two cuts: the contact curve on each face
/// and the corner curve, each from the first cut to the second.
struct SpanEdges {
    contacts: [(SharedEdge, bool); 2],
    corner: (SharedEdge, bool),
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

/// Builds the trace edge on face `index` from its contact vertex to the corner vertex.
fn trace_edge(
    data: &CornerSection,
    index: usize,
    contact: &Vertex,
    corner: &Vertex,
) -> Result<(SharedEdge, bool), Failure> {
    let t = &data.traces[index];
    let run = CurveRun {
        curve: t.curve.clone(),
        range: (t.at, data.corner_at[index]),
    };
    SharedEdge::new(&run, [contact, corner])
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
    let contacts = [
        BRepBuilderAPIMakeVertex::new(data.contacts[0])?.vertex()?,
        BRepBuilderAPIMakeVertex::new(data.contacts[1])?.vertex()?,
    ];
    let corner = BRepBuilderAPIMakeVertex::new(data.corner)?.vertex()?;
    let traces = [
        trace_edge(&data, 0, &contacts[0], &corner)?,
        trace_edge(&data, 1, &contacts[1], &corner)?,
    ];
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

/// Builds one contact edge of `slice` along the iso curve `u = u_iso` of `s`.
fn contact_edge(
    s: &GeomBSplineSurface,
    slice: SpanSlice<'_>,
    index: usize,
    u_iso: f64,
) -> Result<(SharedEdge, bool), Failure> {
    let run = CurveRun {
        curve: s.u_iso(u_iso)?,
        range: slice.v_span,
    };
    SharedEdge::new(
        &run,
        [
            &slice.start_cut.contacts[index],
            &slice.end_cut.contacts[index],
        ],
    )
}

/// The edges of `slice`: both contact curves and the corner curve between the two cuts.
fn span_edges(
    s: &GeomBSplineSurface,
    slice: SpanSlice<'_>,
    bases: &[Handle<dyn GeomSurface>; 2],
    tol: f64,
) -> Result<SpanEdges, Failure> {
    let (u0, u1, _, _) = s.bounds();
    let v_mid = 0.5 * (slice.v_span.0 + slice.v_span.1);
    let middle = CornerSection::compute(&s.v_iso(v_mid)?, (u0, u1), bases, tol)?;
    let ends = [
        slice.start_cut.section_data.corner,
        slice.end_cut.section_data.corner,
    ];
    let corner_run = corner_curve(bases, ends, middle.corner, tol)?;
    let contacts = [
        contact_edge(s, slice, 0, u0)?,
        contact_edge(s, slice, 1, u1)?,
    ];
    let corner = SharedEdge::new(
        &corner_run,
        [&slice.start_cut.corner, &slice.end_cut.corner],
    )?;
    Ok(SpanEdges { contacts, corner })
}

/// The use of `e` along its run (`forward`) or against it.
fn use_of(
    e: &(SharedEdge, bool),
    forward: bool,
    pcurve: Option<Handle<dyn Geom2dCurve>>,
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
    let s = surface.get().ok_or_else(|| {
        Failure::with_message(
            "Standard_NullObject",
            "FaceBlend: surface handle is null while cloning region face support, expected a GeomSurface",
        )
    })?;
    Ok(s.copy()?.into_cast::<dyn GeomSurface>())
}

/// Builds the blend face covering `slice`.
fn blend_span_face(
    blend: &FaceBlend,
    slice: SpanSlice<'_>,
    edges: &SpanEdges,
    (u0, u1): (f64, f64),
) -> Result<Face, Failure> {
    let uses = [
        use_of(&edges.contacts[0], true, Some(iso_pcurve(u0, true)?)),
        use_of(
            &slice.end_cut.section,
            true,
            Some(iso_pcurve(slice.v_span.1, false)?),
        ),
        use_of(&edges.contacts[1], false, Some(iso_pcurve(u1, true)?)),
        use_of(
            &slice.start_cut.section,
            false,
            Some(iso_pcurve(slice.v_span.0, false)?),
        ),
    ];
    let surface: Handle<dyn GeomSurface> = blend.surface.clone().into_upcast();
    bounded_face(&own_copy(&surface)?, &uses)
}

/// Builds the trimmed face of base `index` covering `slice`.
fn trimmed_span_face(
    blend: &FaceBlend,
    slice: SpanSlice<'_>,
    edges: &SpanEdges,
    base: &Handle<dyn GeomSurface>,
    index: usize,
) -> Result<Face, Failure> {
    // The contact curve is trimmed along the pcurve the walking gives on the face.
    let contact = blend.contacts[index].get().ok_or_else(|| {
        Failure::with_message(
            "Standard_NullObject",
            &format!(
                "FaceBlend: contact[{index}] pcurve handle is null on span {:?}, expected a Geom2dCurve",
                slice.v_span
            ),
        )
    })?;
    let uses = [
        use_of(
            &edges.contacts[index],
            true,
            Some(contact.copy()?.into_cast()),
        ),
        use_of(&slice.end_cut.traces[index], true, None),
        use_of(&edges.corner, false, None),
        use_of(&slice.start_cut.traces[index], false, None),
    ];
    bounded_face(&own_copy(base)?, &uses)
}

/// The three faces of `slice`: the blend face and both trimmed faces.
fn span_faces(
    blend: &FaceBlend,
    slice: SpanSlice<'_>,
    bases: &[Handle<dyn GeomSurface>; 2],
    tol: f64,
) -> Result<[Face; 3], Failure> {
    let s = blend.surface.get().ok_or_else(|| {
        Failure::with_message(
            "Standard_NullObject",
            &format!(
                "FaceBlend: surface handle is null while building span {:?}, expected a GeomBSplineSurface",
                slice.v_span
            ),
        )
    })?;
    let (u0, u1, _, _) = s.bounds();
    let edges = span_edges(s, slice, bases, tol)?;
    Ok([
        blend_span_face(blend, slice, &edges, (u0, u1))?,
        trimmed_span_face(blend, slice, &edges, &bases[0], 0)?,
        trimmed_span_face(blend, slice, &edges, &bases[1], 1)?,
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

/// Returns the edge use in `face` sharing the same underlying edge as `target`.
fn find_shared_edge(face: &Face, target: &Shape) -> Result<Option<Shape>, Failure> {
    let edges = edge_uses(&face.clone().into_shape())?;
    Ok(edges.into_iter().find(|e| e.is_same(target)))
}

/// Orients every unvisited neighbour of `reference` that shares `edge` with it.
fn orient_neighbours_on_edge(
    edge: &Shape,
    faces: &[Face],
    oriented: &mut [Option<Shape>],
    pending: &mut Vec<usize>,
) -> Result<(), Failure> {
    for (j, face) in faces.iter().enumerate() {
        if oriented[j].is_some() {
            continue;
        }
        let Some(other) = find_shared_edge(face, edge)? else {
            continue;
        };
        let same = other.orientation() == edge.orientation();
        oriented[j] = Some(if same {
            face.reversed()
        } else {
            face.clone().into_shape()
        });
        pending.push(j);
    }
    Ok(())
}

/// `faces` oriented coherently from the first: a face that uses a shared edge the
/// way its oriented neighbour does is reversed.
fn coherent(faces: &[Face]) -> Result<Vec<Shape>, Failure> {
    let mut oriented: Vec<Option<Shape>> = vec![None; faces.len()];
    oriented[0] = Some(faces[0].clone().into_shape());
    let mut pending = vec![0];
    while let Some(i) = pending.pop() {
        let Some(reference) = oriented[i].clone() else {
            continue;
        };
        for edge in edge_uses(&reference)? {
            orient_neighbours_on_edge(&edge, faces, &mut oriented, &mut pending)?;
        }
    }
    oriented.into_iter().collect::<Option<Vec<_>>>().ok_or_else(|| {
        Failure::with_message(
            "Standard_Failure",
            &format!(
                "face blend: the {} faces of the corner region are not connected by their edges, expected one closed shell",
                faces.len()
            ),
        )
    })
}

/// Assembles `faces` into a coherently oriented closed solid.
fn assemble_solid(faces: &[Face]) -> Result<Shape, Failure> {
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
    Ok(solid.into_shape())
}

/// The closed solid of `faces`, with tolerances measured from its geometry;
/// Standard_Failure when it is not a valid solid.
fn closed_solid(faces: &[Face]) -> Result<Shape, Failure> {
    let shape = assemble_solid(faces)?;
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

/// Builds all span faces and end caps (or the periodic closing span) for `cut_list`.
fn collect_region_faces(
    blend: &FaceBlend,
    cut_list: &[Cut],
    closed: bool,
    v_end: f64,
    bases: &[Handle<dyn GeomSurface>; 2],
    tol: f64,
) -> Result<Vec<Face>, Failure> {
    let mut faces = Vec::new();
    for w in cut_list.windows(2) {
        let slice = SpanSlice {
            start_cut: &w[0],
            end_cut: &w[1],
            v_span: (w[0].v, w[1].v),
        };
        faces.extend(span_faces(blend, slice, bases, tol)?);
    }
    if closed {
        let (last, first) = (&cut_list[cut_list.len() - 1], &cut_list[0]);
        let closing = SpanSlice {
            start_cut: last,
            end_cut: first,
            v_span: (last.v, v_end),
        };
        faces.extend(span_faces(blend, closing, bases, tol)?);
    } else {
        faces.push(cap_face(&cut_list[0])?);
        faces.push(cap_face(&cut_list[1])?);
    }
    Ok(faces)
}

/// The corner region of `blend` between `pair`: the extrusion of the constant section
/// of two planar faces, else the general region. Every face pair goes through this.
pub(super) fn corner_region(
    blend: &FaceBlend,
    pair: &FacePair<'_>,
    tol: f64,
) -> Result<Shape, Failure> {
    if let Some(region) = prism::constant_section_region(blend, pair)? {
        return Ok(region);
    }
    general_region(blend, &pair.bases, tol)
}

/// The general corner region of `blend` between the faces of surfaces `bases`: a
/// closed solid bounded by the blend face, both faces trimmed along the contact curves
/// and the corner curve, and the end caps of an open blend.
pub(super) fn general_region(
    blend: &FaceBlend,
    bases: &[Handle<dyn GeomSurface>; 2],
    tol: f64,
) -> Result<Shape, Failure> {
    let s = blend.surface.get().ok_or_else(|| {
        Failure::with_message(
            "Standard_NullObject",
            "FaceBlend: surface handle is null in general_region, expected a GeomBSplineSurface",
        )
    })?;
    let (_, _, _, v1) = s.bounds();
    let (vs, closed) = cuts(s, tol)?;
    let cut_list: Vec<Cut> = vs
        .iter()
        .map(|&v| cut_at(s, v, bases, tol))
        .collect::<Result<_, _>>()?;
    let faces = collect_region_faces(blend, &cut_list, closed, v1, bases, tol)?;
    closed_solid(&faces)
}
