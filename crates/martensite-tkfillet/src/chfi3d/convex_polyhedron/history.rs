//! History mapping and builder publication for exact convex polyhedron rounding (#699).
use super::types::{
    ConvexPolyhedronInput, ConvexPolyhedronResult, FaceSplitRecord, GeneratedSurfaceRecord,
    OriginalEdgeRecord, OriginalVertexRecord, ShrunkPolyhedron,
};
use crate::chfi3d::ChFi3dFilBuilder;
use martensite_tkbool::top_ope_brep_ds::{
    TopOpeBRepDSDataStructure, TopOpeBRepDSHDataStructure, TopOpeBRepDSSurface,
};
use martensite_tkbrep::topexp;
use martensite_tkbrep::topods::{self, Edge, Face, Shape, Vertex};
use martensite_tkbrep::toptools::IndexedMapOfShape;
use martensite_tkernel::standard::{Failure, Handle};
use martensite_tkg3d::top_abs::{ShapeEnum, State};
use std::collections::{BTreeMap, BTreeSet};

/// Records each original edge with the ordered plane pair `(min_p, max_p)` of its faces.
pub(super) fn map_original_edges(
    builder: &ChFi3dFilBuilder,
    solid: &Shape,
    face_planes: &[(Face, usize)],
) -> Result<Vec<OriginalEdgeRecord>, Failure> {
    let mut emap = IndexedMapOfShape::default();
    topexp::map_shapes_of_type(solid, ShapeEnum::Edge, &mut emap)?;
    let mut records = Vec::with_capacity(emap.extent());
    for idx in 1..=emap.extent() {
        let edge_shape = emap.find_key(idx)?;
        if let Some(planes) = edge_plane_pair(builder, edge_shape, face_planes)? {
            records.push(OriginalEdgeRecord {
                edge: topods::edge(edge_shape)?,
                planes,
            });
        }
    }
    Ok(records)
}

/// Records each original vertex with the set of plane indices of its incident faces.
pub(super) fn map_original_vertices(
    builder: &ChFi3dFilBuilder,
    solid: &Shape,
    face_planes: &[(Face, usize)],
) -> Result<Vec<OriginalVertexRecord>, Failure> {
    let mut vmap = IndexedMapOfShape::default();
    topexp::map_shapes_of_type(solid, ShapeEnum::Vertex, &mut vmap)?;
    let mut records = Vec::with_capacity(vmap.extent());
    for idx in 1..=vmap.extent() {
        let v_shape = vmap.find_key(idx)?;
        let planes = vertex_plane_set(builder, v_shape, face_planes)?;
        records.push(OriginalVertexRecord {
            vertex: topods::vertex(v_shape)?,
            planes,
        });
    }
    Ok(records)
}

fn plane_of_face(face: &Shape, face_planes: &[(Face, usize)]) -> Option<usize> {
    face_planes
        .iter()
        .find(|(f, _)| f.as_ref().is_same(face))
        .map(|(_, pid)| *pid)
}

fn edge_plane_pair(
    builder: &ChFi3dFilBuilder,
    edge: &Shape,
    face_planes: &[(Face, usize)],
) -> Result<Option<(usize, usize)>, Failure> {
    let mut ids = BTreeSet::new();
    for f in builder.base.my_ef_map.find_from_key(edge)?.iter() {
        if let Some(pid) = plane_of_face(f, face_planes) {
            ids.insert(pid);
        }
    }
    let mut iter = ids.into_iter();
    let (Some(a), Some(b), None) = (iter.next(), iter.next(), iter.next()) else {
        return Ok(None);
    };
    Ok(Some((a, b)))
}

fn vertex_plane_set(
    builder: &ChFi3dFilBuilder,
    vertex: &Shape,
    face_planes: &[(Face, usize)],
) -> Result<BTreeSet<usize>, Failure> {
    let mut planes = BTreeSet::new();
    for f in builder.base.my_vf_map.find_from_key(vertex)?.iter() {
        if let Some(pid) = plane_of_face(f, face_planes) {
            planes.insert(pid);
        }
    }
    Ok(planes)
}

/// Maps expanded faces back to the original polyhedron faces, edges, and vertices purely
/// by combinatorial half-space incidence (never by proximity or coordinate rank).
pub(crate) fn build_history_result(
    input: &ConvexPolyhedronInput,
    poly: &ShrunkPolyhedron,
    compound: Shape,
    planar: &[(usize, Face)],
    cylindrical: Vec<GeneratedSurfaceRecord>,
    spherical: Vec<GeneratedSurfaceRecord>,
) -> ConvexPolyhedronResult {
    let cyl_len = cylindrical.len();
    let face_splits = collect_face_splits(input, planar);
    let edge_surfaces = map_edge_surfaces(input, poly);
    let vertex_surfaces = map_vertex_surfaces(input, poly, cyl_len);
    let mut generated_surfaces = cylindrical;
    generated_surfaces.extend(spherical);
    ConvexPolyhedronResult {
        compound,
        face_splits,
        generated_surfaces,
        edge_surfaces,
        vertex_surfaces,
    }
}

/// Publishes `outcome` into `builder`, populating `my_ds`, `my_coup` (splits and new faces),
/// `my_evi_map`, and the `Compound` result so `modified`, `is_deleted`, `generated`, and
/// `nb_surfaces` work identically to the general `ChFi3d` pipeline.
pub(crate) fn apply_convex_polyhedron_result(
    builder: &mut ChFi3dFilBuilder,
    outcome: ConvexPolyhedronResult,
) -> Result<(), Failure> {
    builder.base.reset()?;
    populate_ds_and_coup(builder, &outcome)?;
    populate_evi_map(builder, &outcome);
    builder.base.my_shape_result = outcome.compound;
    builder.base.done = true;
    builder.base.hasresult = false;
    Ok(())
}

fn populate_ds_and_coup(
    builder: &mut ChFi3dFilBuilder,
    outcome: &ConvexPolyhedronResult,
) -> Result<(), Failure> {
    let mut ds = TopOpeBRepDSDataStructure::new();
    for rec in &outcome.generated_surfaces {
        ds.add_surface(&TopOpeBRepDSSurface::new(&rec.surface, rec.tolerance));
    }
    builder.base.my_ds = Handle::new(TopOpeBRepDSHDataStructure::new());
    *builder.base.my_ds.change_ds() = ds;
    builder.base.ds = TopOpeBRepDSDataStructure::new();
    builder.base.ds_moved = true;
    builder.base.my_coup.perform(&builder.base.my_ds)?;
    record_coup_faces_and_splits(builder, outcome)
}

fn record_coup_faces_and_splits(
    builder: &ChFi3dFilBuilder,
    outcome: &ConvexPolyhedronResult,
) -> Result<(), Failure> {
    let mut st = builder.base.my_coup.change_builder();
    for (idx, rec) in outcome.generated_surfaces.iter().enumerate() {
        st.builder
            .change_new_faces(idx as i32 + 1)?
            .append(rec.face.clone().into_shape());
    }
    for split in &outcome.face_splits {
        let orig = split.original.as_ref();
        st.builder.mark_split(orig, State::In, true);
        st.builder
            .change_split(orig, State::In)
            .append(split.replacement.clone().into_shape());
    }
    Ok(())
}

fn populate_evi_map(builder: &mut ChFi3dFilBuilder, outcome: &ConvexPolyhedronResult) {
    for (edge, ids) in &outcome.edge_surfaces {
        let ds_ids: Vec<i32> = ids.iter().map(|&id| id as i32).collect();
        builder
            .base
            .my_evi_map
            .bind(edge.clone().into_shape(), ds_ids);
    }
    for (vertex, ids) in &outcome.vertex_surfaces {
        let ds_ids: Vec<i32> = ids.iter().map(|&id| id as i32).collect();
        builder
            .base
            .my_evi_map
            .bind(vertex.clone().into_shape(), ds_ids);
    }
}

fn collect_face_splits(
    input: &ConvexPolyhedronInput,
    planar: &[(usize, Face)],
) -> Vec<FaceSplitRecord> {
    let mut splits = Vec::with_capacity(planar.len());
    for (plane_idx, replacement) in planar {
        for original in &input.planes[*plane_idx].source_faces {
            splits.push(FaceSplitRecord {
                original: original.clone(),
                replacement: replacement.clone(),
            });
        }
    }
    splits
}

fn map_edge_surfaces(
    input: &ConvexPolyhedronInput,
    poly: &ShrunkPolyhedron,
) -> Vec<(Edge, Vec<usize>)> {
    let mut by_pair: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    for (ei, e) in poly.edges.iter().enumerate() {
        let p_l = poly.faces[e.face_left].plane_index;
        let p_r = poly.faces[e.face_right].plane_index;
        by_pair.insert((p_l.min(p_r), p_l.max(p_r)), ei + 1);
    }
    input
        .original_edges
        .iter()
        .filter_map(|rec| {
            let surf_id = *by_pair.get(&rec.planes)?;
            Some((rec.edge.clone(), vec![surf_id]))
        })
        .collect()
}

fn map_vertex_surfaces(
    input: &ConvexPolyhedronInput,
    poly: &ShrunkPolyhedron,
    cyl_len: usize,
) -> Vec<(Vertex, Vec<usize>)> {
    let shrunk_sets = shrunk_vertex_plane_sets(poly);
    let surviving: BTreeSet<usize> = poly.faces.iter().map(|f| f.plane_index).collect();
    let (mut out, unmatched_orig, matched_shrunk) =
        match_exact_vertices(&input.original_vertices, &shrunk_sets, cyl_len);
    append_transition_vertex_matches(
        &unmatched_orig,
        &shrunk_sets,
        &matched_shrunk,
        &surviving,
        cyl_len,
        &mut out,
    );
    out
}

type ExactVertexMatch<'a> = (
    Vec<(Vertex, Vec<usize>)>,
    Vec<&'a super::types::OriginalVertexRecord>,
    Vec<bool>,
);

fn match_exact_vertices<'a>(
    original_vertices: &'a [super::types::OriginalVertexRecord],
    shrunk_sets: &[BTreeSet<usize>],
    cyl_len: usize,
) -> ExactVertexMatch<'a> {
    let mut matched_shrunk = vec![false; shrunk_sets.len()];
    let mut out = Vec::with_capacity(original_vertices.len());
    let mut unmatched = Vec::new();
    for rec in original_vertices {
        if let Some(vi) = shrunk_sets.iter().position(|s| s == &rec.planes) {
            matched_shrunk[vi] = true;
            out.push((rec.vertex.clone(), vec![cyl_len + vi + 1]));
        } else {
            unmatched.push(rec);
        }
    }
    (out, unmatched, matched_shrunk)
}

fn shrunk_vertex_plane_sets(poly: &ShrunkPolyhedron) -> Vec<BTreeSet<usize>> {
    let mut sets = vec![BTreeSet::new(); poly.vertices.len()];
    for f in &poly.faces {
        for &vi in &f.vertices {
            sets[vi].insert(f.plane_index);
        }
    }
    sets
}

fn append_transition_vertex_matches(
    unmatched: &[&OriginalVertexRecord],
    shrunk_sets: &[BTreeSet<usize>],
    matched_shrunk: &[bool],
    surviving: &BTreeSet<usize>,
    cyl_len: usize,
    out: &mut Vec<(Vertex, Vec<usize>)>,
) {
    for rec in unmatched {
        let kept: BTreeSet<usize> = rec.planes.intersection(surviving).copied().collect();
        let ids: Vec<usize> = shrunk_sets
            .iter()
            .enumerate()
            .filter(|&(vi, s)| !kept.is_empty() && !matched_shrunk[vi] && kept.is_subset(s))
            .map(|(vi, _)| cyl_len + vi + 1)
            .collect();
        if !ids.is_empty() {
            out.push((rec.vertex.clone(), ids));
        }
    }
}
