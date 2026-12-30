//! Weighted union-find with orientation parity for `Quilt::shells` (#723).
use martensite_tkg3d::top_abs::{self, Orientation};

/// A bound item's initial shell group and raw orientation at binding time.
#[derive(Clone, Copy)]
pub(super) struct OrientedGroup {
    pub(super) group: usize,
    pub(super) raw_orientation: Orientation,
}

/// Union-find over shell groups tracking orientation flips, slot order, and shell flags.
#[derive(Default)]
pub(super) struct ShellGroupDsu {
    parent: Vec<usize>,
    size: Vec<usize>,
    parity_to_parent: Vec<bool>,
    root_flip: Vec<bool>,
    root_slot: Vec<usize>,
    root_orientable: Vec<bool>,
    root_closed: Vec<bool>,
}

impl ShellGroupDsu {
    pub(super) fn new_group(&mut self) -> usize {
        let id = self.parent.len();
        self.parent.push(id);
        self.size.push(1);
        self.parity_to_parent.push(false);
        self.root_flip.push(false);
        self.root_slot.push(id);
        self.root_orientable.push(true);
        self.root_closed.push(true);
        id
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
        let slot = self.root_slot[keep_root];
        let orientable = self.root_orientable[keep_root] && self.root_orientable[absorbed_root];
        let link_parity = self.root_flip[keep_root] ^ self.root_flip[absorbed_root] ^ reverse;
        if self.size[keep_root] >= self.size[absorbed_root] {
            self.attach(absorbed_root, keep_root, link_parity);
            self.finish_winner(keep_root, self.root_flip[keep_root], slot, orientable);
        } else {
            let winner_flip = self.root_flip[absorbed_root] ^ reverse;
            self.attach(keep_root, absorbed_root, link_parity);
            self.finish_winner(absorbed_root, winner_flip, slot, orientable);
        }
    }

    fn attach(&mut self, child: usize, winner: usize, link_parity: bool) {
        self.parent[child] = winner;
        self.parity_to_parent[child] = link_parity;
        self.size[winner] += self.size[child];
    }

    fn finish_winner(&mut self, winner: usize, flip: bool, slot: usize, orientable: bool) {
        self.root_flip[winner] = flip;
        self.root_slot[winner] = slot;
        self.root_orientable[winner] = orientable;
    }
}
