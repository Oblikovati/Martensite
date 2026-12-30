//! Inline single-word bitset for indices `0..32`, spilling to `PackedMap<i32>` outside block 0.
use martensite_tkernel::ncollection::{PackedMap, PackedMapIter};

pub(crate) enum LocalIndexSet {
    Word0(u32),
    Spilled(PackedMap<i32>),
}

impl Default for LocalIndexSet {
    fn default() -> Self {
        Self::Word0(0)
    }
}

pub(crate) enum LocalIndexIter<'a> {
    Word0(u32),
    Spilled(PackedMapIter<'a, i32>),
}

impl Iterator for LocalIndexIter<'_> {
    type Item = i32;

    fn next(&mut self) -> Option<Self::Item> {
        match self {
            Self::Word0(mask) => {
                if *mask == 0 {
                    return None;
                }
                let bit = mask.trailing_zeros() as i32;
                *mask &= *mask - 1;
                Some(bit)
            }
            Self::Spilled(iter) => iter.next(),
        }
    }
}

fn mask_to_packed_map(mut mask: u32) -> PackedMap<i32> {
    let mut map = PackedMap::default();
    while mask != 0 {
        let bit = mask.trailing_zeros() as i32;
        mask &= mask - 1;
        map.add(bit);
    }
    map
}

impl LocalIndexSet {
    pub(crate) fn add(&mut self, value: i32) -> bool {
        if let Self::Word0(mask) = self {
            if (0..32).contains(&value) {
                let bit = 1_u32 << (value as u32);
                let added = (*mask & bit) == 0;
                *mask |= bit;
                return added;
            }
            let mut spilled = mask_to_packed_map(*mask);
            let added = spilled.add(value);
            *self = Self::Spilled(spilled);
            return added;
        }
        let Self::Spilled(map) = self else {
            return false;
        };
        map.add(value)
    }

    pub(crate) fn remove(&mut self, value: i32) -> bool {
        match self {
            Self::Word0(mask) if (0..32).contains(&value) => {
                let bit = 1_u32 << (value as u32);
                let removed = (*mask & bit) != 0;
                *mask &= !bit;
                removed
            }
            Self::Word0(_) => false,
            Self::Spilled(map) => map.remove(value),
        }
    }

    pub(crate) fn clear(&mut self) {
        match self {
            Self::Word0(mask) => *mask = 0,
            Self::Spilled(map) => map.clear(),
        }
    }

    pub(crate) fn extent(&self) -> i32 {
        match self {
            Self::Word0(mask) => mask.count_ones() as i32,
            Self::Spilled(map) => map.extent(),
        }
    }

    pub(crate) fn iter(&self) -> LocalIndexIter<'_> {
        match self {
            Self::Word0(mask) => LocalIndexIter::Word0(*mask),
            Self::Spilled(map) => LocalIndexIter::Spilled(map.iter()),
        }
    }

    pub(crate) fn to_same_walk_packed_map(&self) -> PackedMap<i32> {
        match self {
            Self::Word0(mask) => mask_to_packed_map(*mask),
            Self::Spilled(map) => map.same_walk_copy(),
        }
    }

    pub(crate) fn to_cloned_packed_map(&self) -> PackedMap<i32> {
        match self {
            Self::Word0(mask) => mask_to_packed_map(*mask),
            Self::Spilled(map) => map.clone(),
        }
    }
}
