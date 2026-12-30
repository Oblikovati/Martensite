//! `BRepTools_Quilt::Shells`: the faces of the quilt connected into shells.
//!
//! Connected shell groups are maintained in a weighted union-find with orientation parity
//! (#723) and materialized in one final pass. Shells without a remaining free edge stay
//! closed; a shell that meets an edge twice with the same effective orientation becomes
//! non-orientable. Non-face bound shapes that are not edges of a face follow the shells.
use super::dsu::{OrientedGroup, ShellGroupDsu};
use super::{Bounds, Quilt};
use crate::brep::BRepBuilder;
use crate::topexp::Explorer;
use crate::topods::{Compound, Shape, Shell};
use crate::toptools::{MapOfShape, ShapeMapHasher};
use martensite_tkernel::ncollection::DataMap;
use martensite_tkernel::standard::Failure;
use martensite_tkg3d::top_abs::{self, Orientation, ShapeEnum};

type FreeEdgeMap = DataMap<Shape, OrientedGroup, ShapeMapHasher>;

struct ShellBuild {
    free_edges: FreeEdgeMap,
    dsu: ShellGroupDsu,
    faces: Vec<(Shape, OrientedGroup)>,
    other_shapes: MapOfShape,
    edges_of_faces: MapOfShape,
    explorer: Explorer,
    face_edges: Vec<Shape>,
    visited_edges: usize,
}

fn in_shell(orientation: Orientation, face_in_shell: Orientation) -> Orientation {
    if face_in_shell == Orientation::Reversed {
        return top_abs::reverse(orientation);
    }
    orientation
}

impl Quilt {
    /// `Shells()`: a compound of the shells of the bound faces (in binding order), then
    /// of the other bound shapes that are no edge of a face;
    /// `quilt.shells()?`.
    pub fn shells(&self) -> Result<Shape, Failure> {
        Ok(self.shells_counted()?.0)
    }

    pub(super) fn shells_counted(&self) -> Result<(Shape, usize), Failure> {
        let mut build = ShellBuild {
            free_edges: FreeEdgeMap::default(),
            dsu: ShellGroupDsu::default(),
            faces: Vec::new(),
            other_shapes: MapOfShape::default(),
            edges_of_faces: MapOfShape::default(),
            explorer: Explorer::default(),
            face_edges: Vec::new(),
            visited_edges: 0,
        };
        for index in 1..=self.bounds.extent() {
            let shape = self.bounds.find_from_index(index)?.clone();
            if shape.shape_type()? == ShapeEnum::Face {
                build.add_face(&shape)?;
            } else {
                build.other_shapes.add(shape);
            }
        }
        let compound = build.finish(&self.bounds)?;
        Ok((compound, build.visited_edges))
    }
}

impl ShellBuild {
    fn add_face(&mut self, face: &Shape) -> Result<(), Failure> {
        self.collect_forward_edges(face)?;
        let face_group = self.assign_initial_group(face.orientation());
        self.faces.push((face.clone(), face_group));
        for edge_index in 0..self.face_edges.len() {
            let edge = self.face_edges[edge_index].clone();
            self.connect_edge(face_group, &edge);
        }
        Ok(())
    }

    fn collect_forward_edges(&mut self, face: &Shape) -> Result<(), Failure> {
        self.face_edges.clear();
        let forward_face = face.oriented(Orientation::Forward);
        self.explorer
            .init(&forward_face, ShapeEnum::Edge, ShapeEnum::Shape)?;
        while self.explorer.more() {
            self.visited_edges += 1;
            let edge = self.explorer.current().clone();
            self.edges_of_faces.add(edge.clone());
            self.face_edges.push(edge);
            self.explorer.next()?;
        }
        Ok(())
    }

    fn assign_initial_group(&mut self, face_orientation: Orientation) -> OrientedGroup {
        for edge in &self.face_edges {
            if let Some(&bound) = self.free_edges.seek(edge) {
                let (root, bound_ori) = self.dsu.resolve(bound);
                let edge_in_face = top_abs::compose(face_orientation, edge.orientation());
                let effective = if bound_ori == edge_in_face {
                    top_abs::reverse(face_orientation)
                } else {
                    face_orientation
                };
                return self.dsu.encode(root, effective);
            }
        }
        let root = self.dsu.new_group();
        OrientedGroup {
            group: root,
            raw_orientation: face_orientation,
        }
    }

    fn connect_edge(&mut self, face_group: OrientedGroup, edge: &Shape) {
        let (cur_root, face_in_shell) = self.dsu.resolve(face_group);
        let Some(&bound) = self.free_edges.seek(edge) else {
            if !edge.is_null() {
                let edge_ori = in_shell(edge.orientation(), face_in_shell);
                self.free_edges
                    .bind(edge.clone(), self.dsu.encode(cur_root, edge_ori));
            }
            return;
        };
        let (old_root, old_edge_ori) = self.dsu.resolve(bound);
        if old_root != cur_root {
            let reverse = in_shell(edge.orientation(), face_in_shell) == old_edge_ori;
            self.dsu.fuse(cur_root, old_root, reverse);
        }
        let (merged_root, merged_face_ori) = self.dsu.resolve(face_group);
        let (_, merged_bound_ori) = self.dsu.resolve(bound);
        if merged_bound_ori == in_shell(edge.orientation(), merged_face_ori) {
            self.dsu.mark_non_orientable(merged_root);
        }
        self.free_edges.unbind(edge);
    }

    fn finish(&mut self, bounds: &Bounds) -> Result<Shape, Failure> {
        self.mark_open_groups()?;
        let (mut shells, root_to_shell) = self.create_ordered_shells()?;
        let builder = BRepBuilder::default();
        for &(ref face, group) in &self.faces {
            let (root, face_in_shell) = self.dsu.resolve(group);
            builder.add(
                &mut shells[root_to_shell[root]],
                &face.oriented(face_in_shell),
            )?;
        }
        let mut result = Compound::default();
        builder.make_compound(&mut result);
        for shell in &mut shells {
            shell.set_free(false)?;
            builder.add(&mut result, shell)?;
        }
        self.append_other_shapes(bounds, &mut result)?;
        Ok(result.into_shape())
    }

    fn mark_open_groups(&mut self) -> Result<(), Failure> {
        let mut cursor = self.free_edges.cursor();
        while cursor.more() {
            let (root, _) = self.dsu.find(cursor.value()?.group);
            self.dsu.mark_open(root);
            cursor.next();
        }
        Ok(())
    }

    fn create_ordered_shells(&self) -> Result<(Vec<Shell>, Vec<usize>), Failure> {
        let ordered_roots = self.sorted_roots();
        let mut shells = Vec::with_capacity(ordered_roots.len());
        let mut root_to_shell = vec![0; self.dsu.group_count()];
        for (shell_idx, &(_, root)) in ordered_roots.iter().enumerate() {
            root_to_shell[root] = shell_idx;
            shells.push(self.make_root_shell(root)?);
        }
        Ok((shells, root_to_shell))
    }

    fn sorted_roots(&self) -> Vec<(usize, usize)> {
        let mut ordered_roots: Vec<(usize, usize)> = (0..self.dsu.group_count())
            .filter(|&group| self.dsu.is_root(group))
            .map(|root| (self.dsu.slot(root), root))
            .collect();
        ordered_roots.sort_unstable_by_key(|&(slot, _)| slot);
        ordered_roots
    }

    fn make_root_shell(&self, root: usize) -> Result<Shell, Failure> {
        let mut shell = Shell::default();
        BRepBuilder::default().make_shell(&mut shell);
        shell.set_closed(self.dsu.is_closed(root))?;
        if !self.dsu.is_orientable(root) {
            shell.set_orientable(false)?;
        }
        Ok(shell)
    }

    fn append_other_shapes(&self, bounds: &Bounds, result: &mut Compound) -> Result<(), Failure> {
        let builder = BRepBuilder::default();
        for other in self.other_shapes.iter() {
            if !self.edges_of_faces.contains(other)
                && let Ok(bound) = bounds.find_from_key(other)
            {
                builder.add(result, bound)?;
            }
        }
        Ok(())
    }
}
