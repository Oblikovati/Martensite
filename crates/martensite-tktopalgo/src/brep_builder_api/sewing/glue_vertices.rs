//! The gluing of the nodes of the free boundaries: each node is linked to its nearest
//! node within the tolerance (unless the two may not be merged), and the chains of
//! linked nodes become new nodes, until no node is linked.
use super::merge_nodes::{create_new_nodes, is_merged_vertices};
use super::{BRepBuilderAPISewing, SewingShapeIndexedMap, SewingShapeListMap};
use crate::brep_builder_api::BRepBuilderAPIVertexInspector;
use martensite_tkbrep::brep::BRepTool;
use martensite_tkbrep::topexp;
use martensite_tkbrep::topods::{self, Shape, ShapeIterator, Vertex};
use martensite_tkbrep::toptools::{IndexedDataMapOfShapeListOfShape, MapOfShape};
use martensite_tkernel::message::{ProgressRange, ProgressScope};
use martensite_tkernel::ncollection::{CellFilter, List, Sequence};
use martensite_tkernel::standard::Failure;
use martensite_tkmath::gp::Point3;

/// The maps GlueVertices works on: vertex -> node, node -> boundaries, boundary ->
/// faces.
struct GlueMaps<'m> {
    vertex_node: &'m mut SewingShapeIndexedMap,
    node_edges: &'m mut SewingShapeListMap,
    bound_faces: &'m IndexedDataMapOfShapeListOfShape,
}

/// The vertex of `edge` whose node is `node`, or the node itself (the last end wins).
fn vertex_of_node(
    edge: &Shape,
    node: &Vertex,
    vertex_node: &SewingShapeIndexedMap,
) -> Result<Shape, Failure> {
    let mut v = node.clone().into_shape();
    let (ov1, ov2) = topexp::vertices(&topods::edge(edge)?, false);
    for ov in [ov1, ov2] {
        if let Some(n) = vertex_node.seek(&ov)
            && node.is_same(n)
        {
            v = ov.into_shape();
        }
    }
    Ok(v)
}

/// Non-null faces of a boundary: scanned inline when `<= 4`, indexed in a map when larger.
struct BoundFaces<'a> {
    list: &'a List<Shape>,
    has_non_null: bool,
    set: Option<MapOfShape>,
}

fn build_face_set(list: &List<Shape>) -> MapOfShape {
    let mut faces = MapOfShape::default();
    for f in list.iter().filter(|f| !f.is_null()) {
        faces.add(f.clone());
    }
    faces
}

impl<'a> BoundFaces<'a> {
    fn of(
        bound: &Shape,
        bound_faces: &'a IndexedDataMapOfShapeListOfShape,
    ) -> Result<Self, Failure> {
        let list = bound_faces.find_from_key(bound)?;
        if list.extent() <= 4 {
            let has_non_null = list.iter().any(|f| !f.is_null());
            return Ok(Self {
                list,
                has_non_null,
                set: None,
            });
        }
        let map = build_face_set(list);
        let has_non_null = !map.is_empty();
        Ok(Self {
            list,
            has_non_null,
            set: Some(map),
        })
    }

    fn contains(&self, face: &Shape) -> bool {
        if face.is_null() {
            return false;
        }
        match &self.set {
            Some(map) => map.contains(face),
            None => self.list.iter().any(|f| !f.is_null() && f.is_same(face)),
        }
    }

    fn shares_any(&self, other: &List<Shape>) -> bool {
        self.has_non_null && !other.is_empty() && other.iter().any(|f| self.contains(f))
    }
}

fn resolve_cached_vertex<'a>(
    slot: &'a mut Option<Shape>,
    edge: &Shape,
    node: &Vertex,
    vertex_node: &SewingShapeIndexedMap,
) -> Result<&'a Shape, Failure> {
    if slot.is_none() {
        *slot = Some(vertex_of_node(edge, node, vertex_node)?);
    }
    Ok(slot.get_or_insert_with(Shape::default))
}

fn shared_face_status(
    faces1: &BoundFaces<'_>,
    lfac2: &List<Shape>,
    (e1, e2): (&Shape, &Shape),
    (v1, v2): (&Shape, &Shape),
) -> Result<Option<i32>, Failure> {
    let mut stat = None;
    for f in lfac2.iter() {
        if stat.is_some_and(|s| s != 0) {
            break;
        }
        if faces1.contains(f) {
            stat = Some(is_merged_vertices(f, e1, e2, v1, v2)?);
            if stat == Some(1) {
                break;
            }
        }
    }
    Ok(stat)
}

fn edge_pair_status(
    (e1, node1, faces1): (&Shape, &Vertex, &BoundFaces<'_>),
    v1_slot: &mut Option<Shape>,
    (e2, node2): (&Shape, &Vertex),
    maps: &GlueMaps<'_>,
) -> Result<(Option<i32>, bool), Failure> {
    let lfac2 = maps.bound_faces.find_from_key(e2)?;
    let floating_same = lfac2.is_empty() && !faces1.has_non_null && e1 == e2;
    if !floating_same && (lfac2.is_empty() || !faces1.shares_any(lfac2)) {
        return Ok((None, false));
    }
    let v1 = resolve_cached_vertex(v1_slot, e1, node1, maps.vertex_node)?;
    let v2 = vertex_of_node(e2, node2, maps.vertex_node)?;
    if floating_same {
        return Ok((
            Some(is_merged_vertices(&Shape::default(), e1, e1, v1, &v2)?),
            true,
        ));
    }
    Ok((
        shared_face_status(faces1, lfac2, (e1, e2), (v1, &v2))?,
        false,
    ))
}

/// The merging condition of two nodes over their boundaries: the first nonzero status
/// of `IsMergedVertices` on a face they share (or on a common floating edge), and
/// whether they bound a short closed chain (status 1).
fn merge_status(
    node1: &Vertex,
    node2: &Vertex,
    maps: &GlueMaps<'_>,
) -> Result<(i32, bool), Failure> {
    let ledges1 = maps.node_edges.find(node1)?;
    let ledges2 = maps.node_edges.find(node2)?;
    let mut result = (0, false);
    for e1 in ledges1.iter() {
        if result.0 != 0 || result.1 {
            break;
        }
        scan_against_second_edges((e1, node1), (ledges2, node2), maps, &mut result)?;
    }
    Ok(result)
}

fn scan_against_second_edges(
    (e1, node1): (&Shape, &Vertex),
    (ledges2, node2): (&List<Shape>, &Vertex),
    maps: &GlueMaps<'_>,
    result: &mut (i32, bool),
) -> Result<(), Failure> {
    let faces1 = BoundFaces::of(e1, maps.bound_faces)?;
    let mut v1_slot = None;
    for e2 in ledges2.iter() {
        if result.0 != 0 || result.1 {
            break;
        }
        let (stat, stop) = edge_pair_status((e1, node1, &faces1), &mut v1_slot, (e2, node2), maps)?;
        if stat == Some(1) {
            result.1 = true;
        } else if let Some(s) = stat {
            result.0 = s;
        }
        if stop {
            break;
        }
    }
    Ok(())
}

/// The nearest node of `node1` among the found ones: the candidates within the
/// tolerance by increasing distance, those nearer to a node of a short closed chain
/// than to `node1` removed.
fn nearest_node(
    node1: &Vertex,
    found: &List<i32>,
    node_vertices: &IndexedDataMapOfShapeListOfShape,
    maps: &GlueMaps<'_>,
    tolerance: f64,
) -> Result<Option<Shape>, Failure> {
    let pt1 = BRepTool::pnt(node1)?;
    let (mut seq_nodes, same_edge_nodes) =
        collect_near_candidates(node1, pt1, found, node_vertices, maps, tolerance)?;
    if seq_nodes.is_empty() {
        return Ok(None);
    }
    prune_same_edge_candidates(pt1, &same_edge_nodes, &mut seq_nodes)?;
    Ok(seq_nodes.first().cloned())
}

fn collect_near_candidates(
    node1: &Vertex,
    pt1: Point3,
    found: &List<i32>,
    node_vertices: &IndexedDataMapOfShapeListOfShape,
    maps: &GlueMaps<'_>,
    tolerance: f64,
) -> Result<(Sequence<Shape>, Vec<Vertex>), Failure> {
    let mut seq_nodes: Sequence<Shape> = Sequence::default();
    let mut same_edge_nodes: Vec<Vertex> = Vec::new();
    for &index in found.iter() {
        let node2 = topods::vertex(node_vertices.find_key(index as usize)?)?;
        if *node1 == node2 {
            continue;
        }
        let (status, is_same_edge) = merge_status(node1, &node2, maps)?;
        if status != 0 {
            continue;
        }
        if is_same_edge {
            same_edge_nodes.push(node2.clone());
        }
        let dist = pt1.distance(&BRepTool::pnt(&node2)?);
        if dist < tolerance {
            insert_by_distance(&mut seq_nodes, node2, (pt1, dist))?;
        }
    }
    Ok((seq_nodes, same_edge_nodes))
}

fn prune_same_edge_candidates(
    pt1: Point3,
    same_edge_nodes: &[Vertex],
    seq_nodes: &mut Sequence<Shape>,
) -> Result<(), Failure> {
    for n2 in same_edge_nodes {
        let p2 = BRepTool::pnt(n2)?;
        let mut k = 1;
        while k <= seq_nodes.len() {
            let n1 = topods::vertex(seq_nodes.value(k)?)?;
            if n1 != *n2 {
                let p1: Point3 = BRepTool::pnt(&n1)?;
                if p2.distance(&p1) >= pt1.distance(&p1) {
                    k += 1;
                    continue;
                }
            }
            seq_nodes.remove(k)?;
        }
    }
    Ok(())
}

/// Inserts a node before the first one farther from `pt1`.
fn insert_by_distance(
    seq_nodes: &mut Sequence<Shape>,
    node2: Vertex,
    (pt1, dist): (Point3, f64),
) -> Result<(), Failure> {
    for kk in 1..=seq_nodes.len() {
        let pt = BRepTool::pnt(&topods::vertex(seq_nodes.value(kk)?)?)?;
        if dist < pt1.distance(&pt) {
            seq_nodes.insert_before(kk, node2.into_shape())?;
            return Ok(());
        }
    }
    seq_nodes.append(node2.into_shape());
    Ok(())
}

/// The nodes and their vertices (a node is filed in the cell filter and the inspector
/// when first met, with its index).
struct NodeCells {
    node_vertices: IndexedDataMapOfShapeListOfShape,
    filter: CellFilter<BRepBuilderAPIVertexInspector>,
    inspector: BRepBuilderAPIVertexInspector,
}

/// The `map node -> vertices` of GlueVertices, with the cells of the nodes.
fn node_cells(vertex_node: &SewingShapeIndexedMap, tolerance: f64) -> Result<NodeCells, Failure> {
    let mut cells = NodeCells {
        node_vertices: IndexedDataMapOfShapeListOfShape::default(),
        filter: CellFilter::new(tolerance),
        inspector: BRepBuilderAPIVertexInspector::new(tolerance),
    };
    for i in 1..=vertex_node.extent() {
        let vertex = vertex_node.find_key(i)?.clone();
        let node = topods::vertex(vertex_node.find_from_index(i)?)?;
        if let Some(list) = cells.node_vertices.change_seek(&node) {
            list.append(vertex);
            continue;
        }
        let mut vlist = List::default();
        vlist.append(vertex);
        let index = cells.node_vertices.add(node.clone().into_shape(), vlist) as i32;
        let point = BRepTool::pnt(&node)?.xyz();
        cells.filter.add(&index, &point);
        cells.inspector.add(point);
    }
    Ok(cells)
}

/// Populates `cells.inspector` for `node1`; true when any distinct node index is found.
fn has_other_near_nodes(
    cells: &mut NodeCells,
    node1: &Vertex,
    self_index: i32,
    tolerance: f64,
) -> Result<bool, Failure> {
    let pt1 = BRepTool::pnt(node1)?.xyz();
    cells.inspector.set_current(pt1);
    let pmin = BRepBuilderAPIVertexInspector::shift(&pt1, -tolerance);
    let pmax = BRepBuilderAPIVertexInspector::shift(&pt1, tolerance);
    cells
        .filter
        .inspect_range(&pmin, &pmax, &mut cells.inspector);
    if cells
        .inspector
        .res_ind()
        .iter()
        .any(|&idx| idx != self_index)
    {
        return Ok(true);
    }
    cells.inspector.clear_res_list();
    Ok(false)
}

/// The static `GlueVertices(aVertexNode, aNodeEdges, aBoundFaces, Tolerance,
/// theProgress)`: the nodes are filed in a cell filter; each node is linked to its
/// nearest node, then the chains are merged (`CreateNewNodes`). False when nothing is
/// linked or merged.
fn glue_vertices(
    maps: &mut GlueMaps<'_>,
    tolerance: f64,
    progress: &ProgressRange<'_>,
) -> Result<bool, Failure> {
    let mut cells = node_cells(maps.vertex_node, tolerance)?;
    let nb_nodes = cells.node_vertices.extent();
    let mut node_nearest_node = SewingShapeIndexedMap::default();
    let scope = ProgressScope::with_literal(progress, "Glueing nodes", nb_nodes as f64, true);
    let mut i = 1;
    while i <= nb_nodes && scope.more() {
        link_nearest_for_index(i, &mut cells, maps, tolerance, &mut node_nearest_node)?;
        i += 1;
        scope.next(1.0);
    }
    if node_nearest_node.is_empty() {
        return Ok(false);
    }
    create_new_nodes(
        &node_nearest_node,
        &cells.node_vertices,
        maps.vertex_node,
        maps.node_edges,
    )
}

fn link_nearest_for_index(
    i: usize,
    cells: &mut NodeCells,
    maps: &GlueMaps<'_>,
    tolerance: f64,
    links: &mut SewingShapeIndexedMap,
) -> Result<(), Failure> {
    let node1 = topods::vertex(cells.node_vertices.find_key(i)?)?;
    if !has_other_near_nodes(cells, &node1, i as i32, tolerance)? {
        return Ok(());
    }
    let found = cells.inspector.res_ind();
    if let Some(nearest) = nearest_node(&node1, found, &cells.node_vertices, maps, tolerance)? {
        links.add(node1.into_shape(), nearest);
    }
    cells.inspector.clear_res_list();
    Ok(())
}

impl BRepBuilderAPISewing {
    /// `VerticesAssembling(theProgress)`: the boundaries of each node are collected
    /// (`myNodeSections`), then the nodes of the boundaries of faces, and those of the
    /// floating edges, are glued until stable.
    pub(crate) fn vertices_assembling(
        &mut self,
        progress: &ProgressRange<'_>,
    ) -> Result<(), Failure> {
        let nb_vert = self.my_vertex_node.extent();
        let nb_vert_free = self.my_vertex_node_free.extent();
        let scope = ProgressScope::with_literal(progress, "Vertices assembling", 2.0, false);
        if nb_vert == 0 && nb_vert_free == 0 {
            return Ok(());
        }
        self.collect_node_sections()?;
        let tolerance = self.my_tolerance;
        if nb_vert != 0 {
            let mut maps = GlueMaps {
                vertex_node: &mut self.my_vertex_node,
                node_edges: &mut self.my_node_sections,
                bound_faces: &self.my_bound_faces,
            };
            while glue_vertices(&mut maps, tolerance, &scope.next(1.0))? {}
        }
        if !scope.more() {
            return Ok(());
        }
        if nb_vert_free != 0 {
            let mut maps = GlueMaps {
                vertex_node: &mut self.my_vertex_node_free,
                node_edges: &mut self.my_node_sections,
                bound_faces: &self.my_bound_faces,
            };
            while glue_vertices(&mut maps, tolerance, &scope.next(1.0))? {}
        }
        Ok(())
    }

    /// Each vertex of each boundary is bound to the boundaries it ends.
    fn collect_node_sections(&mut self) -> Result<(), Failure> {
        for i in 1..=self.my_bound_faces.extent() {
            let bound = self.my_bound_faces.find_key(i)?.clone();
            let mut it = ShapeIterator::new(&bound, false, true);
            while let Ok(node) = it.value() {
                match self.my_node_sections.change_find(node) {
                    Ok(list) => {
                        list.append(bound.clone());
                    }
                    Err(_) => {
                        let mut list = List::default();
                        list.append(bound.clone());
                        self.my_node_sections.bind(node.clone(), list);
                    }
                }
                it.next();
            }
        }
        Ok(())
    }
}
