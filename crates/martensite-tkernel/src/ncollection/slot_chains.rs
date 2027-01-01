//! Bucket chains whose links are slot indices: the hashed-map bucket table and the
//! next link of every node, without node pointers.
//!
//! A hashed map keeps its entries in a `Vec` of slots. One `SlotChains` holds one bucket table of
//! `NbBuckets + 1` heads and, for every slot, the next slot of its bucket and that bucket. The
//! stored bucket lets a removal repoint the one link that names a moved slot without hashing, so
//! removal never calls user code. DataMap and Map keep one table over their slots, DoubleMap two
//! over one slot vector, and the indexed and ordered maps add their own per-slot tables beside it.
//! Node addresses are not observable through the public API.
mod bucket_view;
mod entry;
mod position;
mod range;
use crate::{
    ncollection::base_map::{planned_bucket_count, table_slot_count},
    standard::Failure,
};
pub use bucket_view::{HashBucketChain, HashBucketTable};
pub(super) use entry::SlotPayload;
pub(super) use position::ChainPosition;
pub(super) use range::{ChainView, SlotRange, SlotRangeMut};

/// One chain link: the slot of the next node in the same bucket, or `None` at the chain end.
pub(super) type SlotLink = Option<usize>;

/// The chain state of one slot: its successor and the bucket whose chain holds it.
#[derive(Clone, Copy, Debug)]
struct ChainLink {
    next: SlotLink,
    bucket: usize,
}

/// One bucket table and the per-slot links of its chains; no table exists before the first
/// insertion or after a releasing clear.
#[derive(Debug, Default)]
pub(super) struct SlotChains {
    heads: Option<Box<[SlotLink]>>,
    links: Vec<ChainLink>,
    /// Traversal by slot instead of by bucket.
    walks_slots: bool,
}

impl SlotChains {
    /// Traverses by slot from now on: in the order of insertion, but that a removal moves the
    /// last slot into the one it frees.
    pub(super) fn walk_slots(&mut self) {
        self.walks_slots = true;
    }
    /// Whether traversal is by slot.
    pub(super) fn walks_slots(&self) -> bool {
        self.walks_slots
    }
    /// The number of linked slots.
    pub(super) fn slot_count(&self) -> usize {
        self.links.len()
    }
    /// Whether a table exists.
    pub(super) fn is_allocated(&self) -> bool {
        self.heads.is_some()
    }
    /// Every bucket head, including bucket zero; empty while no table exists.
    pub(super) fn table(&self) -> &[SlotLink] {
        self.heads.as_deref().unwrap_or(&[])
    }
    /// The first slot of `bucket`; callers pass `hash % NbBuckets + 1` of an allocated table.
    #[inline]
    pub(super) fn head(&self, bucket: usize) -> SlotLink {
        self.table()[bucket]
    }
    /// The chain successor of a linked slot.
    #[inline]
    pub(super) fn next(&self, slot: usize) -> SlotLink {
        self.links[slot].next
    }
    /// Smallest occupied bucket `>= min_bucket` and its head slot, scanning active slots only.
    #[inline]
    pub(super) fn next_occupied_bucket(&self, min_bucket: usize) -> Option<(usize, usize)> {
        let mut best = usize::MAX;
        for link in &self.links {
            if link.bucket >= min_bucket && link.bucket < best {
                best = link.bucket;
            }
        }
        (best != usize::MAX).then(|| (best, self.table()[best].unwrap_or(0)))
    }
    /// The first slot of `bucket`'s chain, head first, that `accept` matches.
    #[inline]
    pub(super) fn find(&self, bucket: usize, mut accept: impl FnMut(usize) -> bool) -> SlotLink {
        let mut link = self.head(bucket);
        while let Some(slot) = link {
            if accept(slot) {
                return Some(slot);
            }
            link = self.next(slot);
        }
        None
    }
    /// Links a new slot (the next free index) at the head of `bucket`; returns that slot.
    #[inline]
    pub(super) fn push_front(&mut self, bucket: usize) -> usize {
        let slot = self.links.len();
        let next = self.head_mut(bucket).replace(slot);
        self.links.push(ChainLink { next, bucket });
        slot
    }
    /// Prepends a detached slot to `bucket`.
    pub(super) fn relink_front(&mut self, slot: usize, bucket: usize) {
        let next = self.head_mut(bucket).replace(slot);
        self.links[slot] = ChainLink { next, bucket };
    }
    /// Detaches a linked slot from its chain; its index stays valid until `swap_remove`.
    pub(super) fn unlink(&mut self, slot: usize) {
        let ChainLink { next, bucket } = self.links[slot];
        self.set_link(bucket, slot, next);
    }
    /// Drops the links of an unlinked slot. The last slot moves into it, so the one link that
    /// named the last slot is repointed; the caller moves its own per-slot tables the same way.
    pub(super) fn swap_remove(&mut self, slot: usize) {
        self.links.swap_remove(slot);
        let moved_from = self.links.len();
        if slot < moved_from {
            let bucket = self.links[slot].bucket;
            self.set_link(bucket, moved_from, Some(slot));
        }
    }
    /// Every linked slot in traversal order: bucket `0..=NbBuckets`, then each chain, or by slot.
    pub(super) fn order(&self) -> Vec<usize> {
        if self.links.is_empty() {
            return Vec::new();
        }
        if self.walks_slots || self.links.len() == 1 {
            return (0..self.links.len()).collect();
        }
        if self.links.len() <= 16 {
            return self.sparse_order();
        }
        let mut order = Vec::with_capacity(self.links.len());
        for &head in self.table() {
            self.append_chain(head, &mut order);
        }
        order
    }
    fn sparse_order(&self) -> Vec<usize> {
        let mut buckets = [0_usize; 16];
        let count = self.links.len();
        for (dst, link) in buckets[..count].iter_mut().zip(&self.links) {
            *dst = link.bucket;
        }
        let active = &mut buckets[..count];
        active.sort_unstable();
        let mut order = Vec::with_capacity(count);
        let mut prev = usize::MAX;
        for &bucket in active.iter() {
            if bucket != prev {
                self.append_chain(self.head(bucket), &mut order);
                prev = bucket;
            }
        }
        order
    }
    fn append_chain(&self, mut link: SlotLink, order: &mut Vec<usize>) {
        while let Some(slot) = link {
            order.push(slot);
            link = self.next(slot);
        }
    }
    /// Resize relinking: a new table of `bucket_count + 1` heads, each `(slot, bucket)`
    /// route prepended in the given order. The routes are hashed before any link changes.
    pub(super) fn rebuild(&mut self, bucket_count: usize, routes: &[(usize, usize)]) {
        // Resizing has no failure channel; an unaddressable table panics
        // with the Standard_OutOfMemory failure.
        let mut heads = zeroed_heads(bucket_count).unwrap_or_else(|failure| panic!("{failure}"));
        for &(slot, bucket) in routes {
            let next = heads[bucket].replace(slot);
            self.links[slot] = ChainLink { next, bucket };
        }
        // The new table exists before the old one is freed, so their identities differ.
        self.heads = Some(heads);
    }
    /// Forgets every link; `release` frees the table, otherwise it is emptied.
    pub(super) fn reset(&mut self, release: bool) {
        if release {
            self.links.clear();
            self.heads = None;
            return;
        }
        if let Some(heads) = self.heads.as_deref_mut() {
            if self.links.len() < heads.len() / 2 {
                for link in &self.links {
                    heads[link.bucket] = None;
                }
            } else {
                heads.fill(None);
            }
        }
        self.links.clear();
    }
    fn head_mut(&mut self, bucket: usize) -> &mut SlotLink {
        let heads = self.heads.as_deref_mut().unwrap_or(&mut []);
        &mut heads[bucket]
    }
    // Replaces the link that names `target` in `bucket` (its head or a predecessor's next).
    // Invariant: every linked slot is in the chain of its stored bucket.
    fn set_link(&mut self, bucket: usize, target: usize, value: SlotLink) {
        let place = self.place_of(bucket, target);
        self.write(place, value);
    }
    // The link that names `target` in `bucket`: its head or a predecessor's next.
    fn place_of(&self, bucket: usize, target: usize) -> LinkPlace {
        let mut place = LinkPlace::Head(bucket);
        let mut link = self.head(bucket);
        while let Some(slot) = link.filter(|&slot| slot != target) {
            place = LinkPlace::Next(slot);
            link = self.next(slot);
        }
        place
    }
    fn write(&mut self, place: LinkPlace, value: SlotLink) {
        match place {
            LinkPlace::Head(bucket) => *self.head_mut(bucket) = value,
            LinkPlace::Next(slot) => self.links[slot].next = value,
        }
    }
}

/// Where a link to a slot is stored: a bucket head or the `next` of a predecessor slot.
#[derive(Clone, Copy)]
enum LinkPlace {
    Head(usize),
    Next(usize),
}

impl SlotChains {
    /// Two linked slots trade their payloads (swapping two indices): each chain place
    /// that named one now names the other, and the slots trade their successors. Writing the
    /// places before trading the link records keeps adjacent slots of one chain correct.
    pub(super) fn swap_slots(&mut self, first: usize, second: usize) {
        let first_place = self.place_of(self.links[first].bucket, first);
        let second_place = self.place_of(self.links[second].bucket, second);
        self.write(first_place, Some(second));
        self.write(second_place, Some(first));
        self.links.swap(first, second);
    }
    /// Resizes one table: grows `bucket_count` to the prime step for `extent` and
    /// relinks every slot to `hash(slot) % count + 1`, hashing all slots in traversal order
    /// before any link changes. A no-op keeps the table and calls no hasher.
    pub(super) fn rehash(
        &mut self,
        extent: usize,
        bucket_count: &mut usize,
        hash: impl Fn(usize) -> usize,
    ) {
        let Some(count) = planned_bucket_count(extent, *bucket_count, self.is_allocated()) else {
            return;
        };
        let routes: Vec<(usize, usize)> = self
            .order()
            .into_iter()
            .map(|slot| (slot, hash(slot) % count + 1))
            .collect();
        self.rebuild(count, &routes);
        *bucket_count = count;
    }
}

fn zeroed_heads(bucket_count: usize) -> Result<Box<[SlotLink]>, Failure> {
    let length = table_slot_count(bucket_count, 1)?;
    let mut heads = Vec::new();
    heads.try_reserve_exact(length).map_err(|_| {
        Failure::with_message(
            "Standard_OutOfMemory",
            &format!(
                "BaseMap bucket allocation of {length} heads failed; expected addressable table"
            ),
        )
    })?;
    heads.resize(length, None);
    Ok(heads.into_boxed_slice())
}
