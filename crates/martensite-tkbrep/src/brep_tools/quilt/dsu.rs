//! Weighted union-find with orientation parity for `Quilt::shells` (#723).
use martensite_tkg3d::top_abs::{self, Orientation};

const NO_FACE: usize = usize::MAX;

/// A bound item's initial shell group and raw orientation at binding time.
#[derive(Clone, Copy)]
pub(super) struct OrientedGroup {
    pub(super) group: usize,
    pub(super) raw_orientation: Orientation,
}

#[derive(Clone, Copy)]
struct WinnerMeta {
    flip: bool,
    slot: usize,
    orientable: bool,
    head: usize,
    tail: usize,
}

/// Union-find over shell groups tracking orientation flips, slot order, face chains, and flags.
#[derive(Default)]
pub(super) struct ShellGroupDsu {
    parent: Vec<usize>,
    size: Vec<usize>,
    parity_to_parent: Vec<bool>,
    root_flip: Vec<bool>,
    root_slot: Vec<usize>,
    root_orientable: Vec<bool>,
    root_closed: Vec<bool>,
    root_head: Vec<usize>,
    root_tail: Vec<usize>,
    next_face: Vec<usize>,
}

impl ShellGroupDsu {
    pub(super) fn new_group(&mut self, face_index: usize) -> usize {
        let id = self.parent.len();
        self.parent.push(id);
        self.size.push(1);
        self.parity_to_parent.push(false);
        self.root_flip.push(false);
        self.root_slot.push(id);
        self.root_orientable.push(true);
        self.root_closed.push(true);
        self.root_head.push(face_index);
        self.root_tail.push(face_index);
        self.next_face.push(NO_FACE);
        id
    }

    pub(super) fn append_face(&mut self, root: usize, face_index: usize) {
        let tail = self.root_tail[root];
        self.next_face.push(NO_FACE);
        self.next_face[tail] = face_index;
        self.root_tail[root] = face_index;
    }

    pub(super) fn head_face(&self, root: usize) -> Option<usize> {
        let head = self.root_head[root];
        (head != NO_FACE).then_some(head)
    }

    pub(super) fn next_face(&self, face_index: usize) -> Option<usize> {
        let next = self.next_face[face_index];
        (next != NO_FACE).then_some(next)
    }

    pub(super) fn group_count(&self) -> usize {
        self.parent.len()
    }

    pub(super) fn is_root(&self, group: usize) -> bool {
        self.parent[group] == group
    }

    pub(super) fn slot(&self, root: usize) -> usize {
        self.root_slot[root]
    }

    pub(super) fn is_orientable(&self, root: usize) -> bool {
        self.root_orientable[root]
    }

    pub(super) fn is_closed(&self, root: usize) -> bool {
        self.root_closed[root]
    }

    pub(super) fn mark_non_orientable(&mut self, root: usize) {
        self.root_orientable[root] = false;
    }

    pub(super) fn mark_open(&mut self, root: usize) {
        self.root_closed[root] = false;
    }

    pub(super) fn find(&mut self, mut node: usize) -> (usize, bool) {
        let mut root = node;
        let mut total_parity = false;
        while self.parent[root] != root {
            total_parity ^= self.parity_to_parent[root];
            root = self.parent[root];
        }
        let mut remaining = total_parity;
        while self.parent[node] != root {
            let next = self.parent[node];
            let edge_parity = self.parity_to_parent[node];
            self.parent[node] = root;
            self.parity_to_parent[node] = remaining;
            remaining ^= edge_parity;
            node = next;
        }
        (root, total_parity)
    }

    pub(super) fn resolve(&mut self, item: OrientedGroup) -> (usize, Orientation) {
        let (root, parity) = self.find(item.group);
        let flipped = parity ^ self.root_flip[root];
        let orientation = if flipped {
            top_abs::reverse(item.raw_orientation)
        } else {
            item.raw_orientation
        };
        (root, orientation)
    }

    pub(super) fn encode(&self, root: usize, effective: Orientation) -> OrientedGroup {
        let raw_orientation = if self.root_flip[root] {
            top_abs::reverse(effective)
        } else {
            effective
        };
        OrientedGroup {
            group: root,
            raw_orientation,
        }
    }

    pub(super) fn fuse(&mut self, keep_root: usize, absorbed_root: usize, reverse: bool) {
        let keep_tail = self.root_tail[keep_root];
        self.next_face[keep_tail] = self.root_head[absorbed_root];
        let mut meta = WinnerMeta {
            flip: self.root_flip[keep_root],
            slot: self.root_slot[keep_root],
            orientable: self.root_orientable[keep_root] && self.root_orientable[absorbed_root],
            head: self.root_head[keep_root],
            tail: self.root_tail[absorbed_root],
        };
        let link_parity = self.root_flip[keep_root] ^ self.root_flip[absorbed_root] ^ reverse;
        if self.size[keep_root] >= self.size[absorbed_root] {
            self.attach(absorbed_root, keep_root, link_parity);
            self.finish_winner(keep_root, meta);
        } else {
            meta.flip = self.root_flip[absorbed_root] ^ reverse;
            self.attach(keep_root, absorbed_root, link_parity);
            self.finish_winner(absorbed_root, meta);
        }
    }

    fn attach(&mut self, child: usize, winner: usize, link_parity: bool) {
        self.parent[child] = winner;
        self.parity_to_parent[child] = link_parity;
        self.size[winner] += self.size[child];
    }

    fn finish_winner(&mut self, winner: usize, meta: WinnerMeta) {
        self.root_flip[winner] = meta.flip;
        self.root_slot[winner] = meta.slot;
        self.root_orientable[winner] = meta.orientable;
        self.root_head[winner] = meta.head;
        self.root_tail[winner] = meta.tail;
    }
}
