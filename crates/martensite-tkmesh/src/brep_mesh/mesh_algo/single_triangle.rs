//! Conditioned single-triangle fast path for three-node planar frontier loops.
use super::base::BaseMeshAlgoData;
use crate::brep_mesh::{
    BRepMeshCircleTool, BRepMeshDataStructureOfDelaun, BRepMeshEdge, BRepMeshTriangle,
    DegreeOfFreedom,
};
use martensite_tkernel::precision;
use martensite_tkernel::standard::Failure;
use martensite_tkmath::gp::Xy;

pub(super) fn try_generate_single_frontier_triangle(
    data: &BaseMeshAlgoData,
) -> Result<bool, Failure> {
    let structure = data.get_structure();
    if data.get_nodes_map().len() != 3
        || structure.nb_nodes() != 3
        || structure.nb_links() != 3
        || structure.nb_elements() != 0
    {
        return Ok(false);
    }
    let Some((cycle_edges, cycle_nodes)) = match_three_frontier_cycle(structure)? else {
        return Ok(false);
    };
    let [v1, v2, v3] = structure.get_nodes_3([1, 2, 3])?;
    let points = [*v1.coord(), *v2.coord(), *v3.coord()];
    let Some(edges) = ordered_watson_edges(cycle_edges, cycle_nodes, &points) else {
        return Ok(false);
    };
    structure.add_element(&BRepMeshTriangle::new(
        edges,
        [true, true, true],
        DegreeOfFreedom::Free,
    ))?;
    Ok(true)
}

type FrontierCycle = ([i32; 3], [i32; 3]);

fn match_three_frontier_cycle(
    structure: &BRepMeshDataStructureOfDelaun,
) -> Result<Option<FrontierCycle>, Failure> {
    let (l1, l2, l3) = (
        structure.get_link(1)?,
        structure.get_link(2)?,
        structure.get_link(3)?,
    );
    if l1.movability() != DegreeOfFreedom::Frontier
        || l2.movability() != DegreeOfFreedom::Frontier
        || l3.movability() != DegreeOfFreedom::Frontier
    {
        return Ok(None);
    }
    let (n0, n1) = (l1.first_node(), l1.last_node());
    let Some(((id2, second), (id3, third))) = next_frontier_step((2, l2), (3, l3), n1) else {
        return Ok(None);
    };
    let n2 = second.last_node();
    if third.first_node() != n2 || third.last_node() != n0 || n0 == n1 || n1 == n2 || n2 == n0 {
        return Ok(None);
    }
    Ok(Some(([1, id2, id3], [n0, n1, n2])))
}

fn next_frontier_step(
    first: (i32, BRepMeshEdge),
    second: (i32, BRepMeshEdge),
    pivot: i32,
) -> Option<((i32, BRepMeshEdge), (i32, BRepMeshEdge))> {
    if first.1.first_node() == pivot {
        return Some((first, second));
    }
    if second.1.first_node() == pivot {
        return Some((second, first));
    }
    None
}

fn ordered_watson_edges(
    cycle_edges: [i32; 3],
    cycle_nodes: [i32; 3],
    points: &[Xy; 3],
) -> Option<[i32; 3]> {
    let (p0, p1, p2) = (
        points[cycle_nodes[0] as usize - 1],
        points[cycle_nodes[1] as usize - 1],
        points[cycle_nodes[2] as usize - 1],
    );
    if (p1 - p0).crossed(p2 - p0) <= precision::square_p_confusion() {
        return None;
    }
    if !BRepMeshCircleTool::make_circle(points, &mut Xy::default(), &mut 0.0) {
        return None;
    }
    let vc = watson_final_vertex(points);
    let pos = cycle_nodes.iter().position(|&node| node == vc)?;
    let (a, b) = (cycle_nodes[(pos + 1) % 3], cycle_nodes[(pos + 2) % 3]);
    let (p_vc, p_a, p_b) = (
        points[vc as usize - 1],
        points[a as usize - 1],
        points[b as usize - 1],
    );
    if !visible_and_outside_super_circles(p_vc, p_a, p_b, points) {
        return None;
    }
    Some([
        cycle_edges[pos],
        cycle_edges[(pos + 1) % 3],
        cycle_edges[(pos + 2) % 3],
    ])
}

fn watson_final_vertex(points: &[Xy; 3]) -> i32 {
    let proj = [
        points[0].x() + points[0].y(),
        points[1].x() + points[1].y(),
        points[2].x() + points[2].y(),
    ];
    let child = if proj[2] < proj[1] { 1 } else { 2 };
    let root = if proj[child] < proj[0] { 0 } else { child };
    root as i32 + 1
}

fn visible_and_outside_super_circles(p_vc: Xy, p_a: Xy, p_b: Xy, points: &[Xy; 3]) -> bool {
    let tol = precision::p_confusion();
    let dir = p_b - p_a;
    let len = dir.modulus();
    if len < tol {
        return false;
    }
    let unit = dir / len;
    if (p_a - p_vc).crossed(unit) < tol || unit.crossed(p_vc - p_b) < tol {
        return false;
    }
    check_opposite_super_circles(p_vc, p_a, p_b, &super_triangle_vertices(points))
}

fn check_opposite_super_circles(p_vc: Xy, p_a: Xy, p_b: Xy, supers: &[Xy; 3]) -> bool {
    let tol = precision::p_confusion();
    let mut center = Xy::default();
    let mut radius = 0.0;
    for &sup in supers {
        let ray = p_b - sup;
        if (p_a - sup).crossed(ray).abs() <= tol * (ray.modulus() + 1.0) {
            return false;
        }
        if (p_b - p_a).crossed(sup - p_a) < 0.0
            && BRepMeshCircleTool::make_circle(&[p_b, p_a, sup], &mut center, &mut radius)
            && (p_vc - center).square_modulus() <= radius * radius
        {
            return false;
        }
    }
    true
}

fn super_triangle_vertices(points: &[Xy; 3]) -> [Xy; 3] {
    let tol = precision::p_confusion();
    let min_x = points[0].x().min(points[1].x()).min(points[2].x()) - tol;
    let min_y = points[0].y().min(points[1].y()).min(points[2].y()) - tol;
    let max_x = points[0].x().max(points[1].x()).max(points[2].x()) + tol;
    let max_y = points[0].y().max(points[1].y()).max(points[2].y()) + tol;
    let (dx, dy) = (max_x - min_x, max_y - min_y);
    let delta = dx + dy;
    [
        Xy::new((min_x + max_x) / 2.0, max_y + dx.max(dy)),
        Xy::new(min_x - delta, min_y - dx.min(dy)),
        Xy::new(max_x + delta, min_y - dx.min(dy)),
    ]
}
