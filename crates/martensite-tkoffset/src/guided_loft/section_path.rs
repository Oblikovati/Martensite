// SPDX-License-Identifier: GPL-2.0-only
//! A closed section wire walked by arc-length fraction: the common parameter that
//! matches the points of different sections in a guided loft (#697).
use super::nearest_parameter::nearest_parameter;
use martensite_tkbrep::brep_adaptor::BRepAdaptorCurve;
use martensite_tkbrep::brep_tools::WireExplorer;
use martensite_tkbrep::topods::Wire;
use martensite_tkernel::standard::Failure;
use martensite_tkg3d::adaptor3d::Adaptor3dCurve;
use martensite_tkg3d::top_abs::Orientation;
use martensite_tkmath::gp::Point3;

/// The chords per edge of the arc-length table; the table only orders the points, the
/// points themselves are evaluated on the exact edge curves.
const CHORDS_PER_EDGE: usize = 64;

/// One edge of the walk, with its parameters in walk order.
struct PathEdge {
    curve: BRepAdaptorCurve,
    start: f64,
    end: f64,
}

/// One entry of the cumulative arc-length table.
#[derive(Clone, Copy)]
struct ArcEntry {
    edge: usize,
    local: f64,
    length: f64,
}

/// A closed wire walked edge after edge; fraction 0 and 1 are the start vertex.
pub(super) struct SectionPath {
    edges: Vec<PathEdge>,
    table: Vec<ArcEntry>,
    reversed: bool,
}

impl SectionPath {
    /// The walk of `wire` in its connection order; Standard_Failure for a wire without
    /// a 3D curve on an edge.
    pub(super) fn from_wire(wire: &Wire) -> Result<Self, Failure> {
        let edges = walk_edges(wire)?;
        let table = arc_table(&edges)?;
        Ok(Self {
            edges,
            table,
            reversed: false,
        })
    }

    /// Total chord length of the arc-length table.
    pub(super) fn length(&self) -> f64 {
        self.table.last().map_or(0.0, |entry| entry.length)
    }

    /// Walks the wire in the other direction from the same start vertex.
    pub(super) fn reverse(&mut self) {
        self.reversed = !self.reversed;
    }

    /// The wire point at arc-length `fraction`, taken modulo one.
    pub(super) fn point_at(&self, fraction: f64) -> Result<Point3, Failure> {
        let wrapped = fraction.rem_euclid(1.0);
        let walk = if self.reversed {
            1.0 - wrapped
        } else {
            wrapped
        };
        let (edge, local) = self.locate(walk * self.length());
        self.edge_point(edge, local)
    }

    /// The fractions of the vertices that start each edge, in `[0, 1)`.
    pub(super) fn vertex_fractions(&self) -> Vec<f64> {
        let length = self.length();
        let mut fractions: Vec<f64> = self
            .table
            .iter()
            .filter(|entry| entry.local == 0.0)
            .map(|entry| entry.length / length)
            .map(|walk| {
                if self.reversed {
                    (1.0 - walk).rem_euclid(1.0)
                } else {
                    walk
                }
            })
            .collect();
        fractions.sort_by(f64::total_cmp);
        fractions
    }

    /// The fraction of the wire point nearest `target`.
    pub(super) fn nearest_fraction(&self, target: Point3) -> Result<f64, Failure> {
        let walk = |fraction: f64| self.point_at(fraction);
        nearest_parameter(&walk, (0.0, 1.0), self.table.len(), target)
    }

    /// The distance between the end of the last edge and the start of the first one.
    pub(super) fn closure_gap(&self) -> Result<f64, Failure> {
        let start = self.edge_point(0, 0.0)?;
        Ok(start.distance(&self.edge_point(self.edges.len().saturating_sub(1), 1.0)?))
    }

    /// The table points in walk order, the closing point excluded.
    pub(super) fn polygon(&self) -> Result<Vec<Point3>, Failure> {
        let count = self.table.len().saturating_sub(1);
        (0..count)
            .map(|index| self.point_at(index as f64 / count as f64))
            .collect()
    }

    /// The edge and its local fraction at `walk_length` along the table.
    fn locate(&self, walk_length: f64) -> (usize, f64) {
        let index = self
            .table
            .partition_point(|entry| entry.length < walk_length);
        let Some(after) = self.table.get(index.max(1)) else {
            return (self.edges.len().saturating_sub(1), 1.0);
        };
        let before = self.table[index.max(1) - 1];
        if before.edge != after.edge || after.length <= before.length {
            return (after.edge, after.local);
        }
        let weight =
            ((walk_length - before.length) / (after.length - before.length)).clamp(0.0, 1.0);
        (
            after.edge,
            before.local + weight * (after.local - before.local),
        )
    }

    /// The point of `edge` at its local fraction in walk order.
    fn edge_point(&self, edge: usize, local: f64) -> Result<Point3, Failure> {
        let path_edge = &self.edges[edge];
        let parameter = path_edge.start + local * (path_edge.end - path_edge.start);
        path_edge.curve.value(parameter)
    }
}

/// The edges of `wire` in connection order, their parameters swapped when reversed.
fn walk_edges(wire: &Wire) -> Result<Vec<PathEdge>, Failure> {
    let mut explorer = WireExplorer::with_wire(wire)?;
    let mut edges = Vec::new();
    while explorer.more() {
        let curve = BRepAdaptorCurve::with_edge(explorer.current())?;
        let (first, last) = (curve.first_parameter()?, curve.last_parameter()?);
        let reversed = explorer.current().orientation() == Orientation::Reversed;
        let (start, end) = if reversed {
            (last, first)
        } else {
            (first, last)
        };
        edges.push(PathEdge { curve, start, end });
        explorer.next()?;
    }
    Ok(edges)
}

/// The cumulative chord lengths of `CHORDS_PER_EDGE` chords on every edge.
fn arc_table(edges: &[PathEdge]) -> Result<Vec<ArcEntry>, Failure> {
    let mut table: Vec<ArcEntry> = Vec::with_capacity(edges.len() * (CHORDS_PER_EDGE + 1));
    let mut previous: Option<Point3> = None;
    let mut length = 0.0;
    for (edge, path_edge) in edges.iter().enumerate() {
        for step in 0..=CHORDS_PER_EDGE {
            let local = step as f64 / CHORDS_PER_EDGE as f64;
            let point = path_edge
                .curve
                .value(path_edge.start + local * (path_edge.end - path_edge.start))?;
            length += previous.map_or(0.0, |p| p.distance(&point));
            previous = Some(point);
            table.push(ArcEntry {
                edge,
                local,
                length,
            });
        }
    }
    Ok(table)
}
