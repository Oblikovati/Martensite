use super::correct_point_on_curve;
use martensite_tkbrep::{
    topexp::Explorer,
    topods::{Edge, Face, Shape, ShapeIterator},
    toptools::{IndexedMapOfShape, ShapeMapHasher},
};
use martensite_tkernel::{ncollection::IndexedDataMap, osd::Parallel, standard::Failure};
use martensite_tkg3d::top_abs::ShapeEnum;
use std::sync::Mutex;

mod edge;
mod plane;
mod reference;
mod wire_intersection;
mod wires;

const MIN_PARALLEL_WORK: usize = 8;

/// Correct wire vertex discrepancies before validating edge pcurves; `correct_curve_on_surface(&shape,&avoided,0.1,false)?`.
pub fn correct_curve_on_surface(
    shape: &Shape,
    avoided: &IndexedMapOfShape,
    maximum: f64,
    run_parallel: bool,
) -> Result<(), Failure> {
    let faces: Vec<Face> = Explorer::new(shape, ShapeEnum::Face, ShapeEnum::Shape)?
        .map(Face::unchecked)
        .collect();
    let mut wire_faces = Vec::new();
    let mut pairs = Vec::new();
    for face in &faces {
        if face_has_mutable_vertex(face, avoided)? {
            wire_faces.push(face.clone());
        }
        for edge in Explorer::new(face, ShapeEnum::Edge, ShapeEnum::Shape)? {
            let edge_item = Edge::unchecked(edge);
            if !is_fully_avoided_edge(&edge_item, avoided) {
                pairs.push((edge_item, face.clone()));
            }
        }
    }
    correct_all_wires(&wire_faces, avoided, run_parallel)?;
    correct_all_edges(&pairs, avoided, maximum, run_parallel)
}

fn face_has_mutable_vertex(face: &Face, avoided: &IndexedMapOfShape) -> Result<bool, Failure> {
    if avoided.is_empty() {
        return Ok(true);
    }
    Ok(Explorer::new(face, ShapeEnum::Vertex, ShapeEnum::Shape)?.any(|v| !avoided.contains(&v)))
}

fn is_fully_avoided_edge(edge: &Edge, avoided: &IndexedMapOfShape) -> bool {
    !avoided.is_empty()
        && avoided.contains(edge)
        && ShapeIterator::new(edge, true, true).all(|v| avoided.contains(&v))
}

fn parallel_map<I: Sync, O: Send>(
    items: &[I],
    compute: impl Fn(usize, &I) -> Result<O, Failure> + Sync,
) -> Result<Vec<O>, Failure> {
    let slots: Vec<Mutex<Option<O>>> = (0..items.len()).map(|_| Mutex::new(None)).collect();
    let error: Mutex<Option<Failure>> = Mutex::new(None);
    Parallel::for_range(
        0,
        items.len() as i32,
        |idx| {
            let i = idx as usize;
            match compute(i, &items[i]) {
                Ok(out) => *slots[i].lock().unwrap_or_else(|e| e.into_inner()) = Some(out),
                Err(fail) => {
                    error
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .get_or_insert(fail);
                }
            }
        },
        false,
    )?;
    if let Some(fail) = error.into_inner().unwrap_or_else(|e| e.into_inner()) {
        return Err(fail);
    }
    let mut results = Vec::with_capacity(items.len());
    for slot in slots {
        if let Some(out) = slot.into_inner().unwrap_or_else(|e| e.into_inner()) {
            results.push(out);
        }
    }
    Ok(results)
}

fn correct_all_wires(
    faces: &[Face],
    avoided: &IndexedMapOfShape,
    run_parallel: bool,
) -> Result<(), Failure> {
    if !run_parallel || faces.len() < MIN_PARALLEL_WORK {
        for face in faces {
            wires::correct_wires(face, avoided)?;
        }
        return Ok(());
    }
    let batches = parallel_map(faces, |_, face| {
        wires::compute_face_wire_updates(face, avoided)
    })?;
    for updates in &batches {
        wires::apply_face_wire_updates(updates, avoided)?;
    }
    Ok(())
}

fn correct_all_edges(
    pairs: &[(Edge, Face)],
    avoided: &IndexedMapOfShape,
    maximum: f64,
    run_parallel: bool,
) -> Result<(), Failure> {
    if !run_parallel || pairs.len() < MIN_PARALLEL_WORK {
        for (edge, face) in pairs {
            edge::correct_edge(edge, face, maximum, avoided)?;
        }
        return Ok(());
    }
    let (refs, pair_ref_idx) = build_unique_references(pairs)?;
    let needed_per_pair = parallel_map(pairs, |i, (edge_item, face_item)| {
        let Some(ref_curve) = refs[pair_ref_idx[i]].as_ref() else {
            return Ok(None);
        };
        edge::compute_needed_edge_tolerance(edge_item, face_item, ref_curve, maximum)
    })?;
    for ((edge_item, _), needed) in pairs.iter().zip(needed_per_pair) {
        if let Some(needed) = needed {
            edge::apply_needed_edge_tolerance(edge_item, needed, maximum, avoided)?;
        }
    }
    Ok(())
}

fn build_unique_references(
    pairs: &[(Edge, Face)],
) -> Result<(Vec<Option<reference::ReferenceCurve>>, Vec<usize>), Failure> {
    let mut index_map: IndexedDataMap<Shape, usize, ShapeMapHasher> =
        IndexedDataMap::with_hasher(ShapeMapHasher, pairs.len().max(1));
    let mut unique_edges = Vec::new();
    let mut pair_ref_idx = Vec::with_capacity(pairs.len());
    for (edge_item, _) in pairs {
        if let Some(&existing) = index_map.seek(edge_item) {
            pair_ref_idx.push(existing);
            continue;
        }
        let slot = unique_edges.len();
        unique_edges.push(edge_item.clone());
        index_map.add(edge_item.clone().into_shape(), slot);
        pair_ref_idx.push(slot);
    }
    let refs = if unique_edges.len() < MIN_PARALLEL_WORK {
        unique_edges
            .iter()
            .map(reference::reference_curve)
            .collect::<Result<Vec<_>, _>>()?
    } else {
        parallel_map(&unique_edges, |_, edge_item| {
            reference::reference_curve(edge_item)
        })?
    };
    Ok((refs, pair_ref_idx))
}

/// Apply native point-on-curve then curve-on-surface correction; `correct_tolerances(&shape,&avoided,0.1,false)?`.
pub fn correct_tolerances(
    shape: &Shape,
    avoided: &IndexedMapOfShape,
    maximum: f64,
    run_parallel: bool,
) -> Result<(), Failure> {
    correct_point_on_curve(shape, avoided, maximum, run_parallel)?;
    correct_curve_on_surface(shape, avoided, maximum, run_parallel)
}
