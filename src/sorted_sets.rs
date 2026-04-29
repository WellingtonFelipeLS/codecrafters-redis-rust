use std::{
    cmp::Ordering,
    collections::{BTreeSet, HashMap, hash_map::Entry},
};

use bytes::Bytes;
use tokio::sync::RwLock;

#[derive(Debug)]
struct SortedSetEntry {
    member: Bytes,
    score: f64,
}

impl SortedSetEntry {
    fn new(member: Bytes, score: f64) -> Self {
        Self { member, score }
    }
}

impl PartialEq for SortedSetEntry {
    fn eq(&self, other: &Self) -> bool {
        self.member == other.member
    }
}

impl Eq for SortedSetEntry {}

impl PartialOrd for SortedSetEntry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for SortedSetEntry {
    // TODO: Inconsistent
    fn cmp(&self, other: &Self) -> Ordering {
        if self == other {
            Ordering::Equal
        } else {
            match self.score.partial_cmp(&other.score) {
                Some(Ordering::Equal) | None => self.member.cmp(&other.member),
                Some(x) => x,
            }
        }
    }
}

// TODO: Use Skip Lists Instead
struct SortedSet(RwLock<BTreeSet<SortedSetEntry>>);

impl SortedSet {
    fn with(member: Bytes, score: f64) -> Self {
        Self(RwLock::new(BTreeSet::from_iter([SortedSetEntry::new(
            member, score,
        )])))
    }

    async fn insert(&self, member: Bytes, score: f64) -> usize {
        let mut sorted_set = self.0.write().await;

        if sorted_set
            .replace(SortedSetEntry::new(member, score))
            .is_some()
        {
            println!("{sorted_set:?}");
            0
        } else {
            println!("{sorted_set:?}");
            1
        }
    }

    async fn index(&self, member: Bytes) -> Option<usize> {
        self.0.read().await.iter().position(|x| x.member == member)
    }

    async fn range(&self, start: i64, stop: i64) -> Vec<Bytes> {
        let sorted_set = self.0.read().await;

        let len = sorted_set.len() as i64;

        let start = if start.is_negative() {
            let idx = start + len;
            if idx.is_negative() { 0 } else { idx }
        } else {
            start
        } as usize;

        let stop = if stop.is_negative() {
            let idx = stop + len;
            idx.clamp(0, len - 1)
        } else {
            stop
        } as usize;

        if start >= sorted_set.len() || start > stop {
            return Vec::new();
        }

        sorted_set
            .iter()
            .skip(start)
            .take(stop - start + 1)
            .map(|x| x.member.clone())
            .collect()
    }

    async fn len(&self) -> usize {
        self.0.read().await.len()
    }
}

pub struct SortedSets(RwLock<HashMap<Bytes, SortedSet>>);

impl SortedSets {
    pub fn new() -> Self {
        Self(RwLock::new(HashMap::new()))
    }

    pub async fn insert(&self, name: Bytes, member: Bytes, score: f64) -> usize {
        let sorted_sets = self.0.read().await;

        if let Some(sorted_set) = sorted_sets.get(&name) {
            sorted_set.insert(member, score).await
        } else {
            drop(sorted_sets);
            match self.0.write().await.entry(name) {
                Entry::Occupied(occupied_entry) => occupied_entry.get().insert(member, score).await,
                Entry::Vacant(vacant_entry) => {
                    vacant_entry.insert(SortedSet::with(member, score));
                    1
                }
            }
        }
    }

    pub async fn index(&self, name: Bytes, member: Bytes) -> Option<usize> {
        self.0.read().await.get(&name)?.index(member).await
    }

    pub async fn range(&self, name: Bytes, start: i64, stop: i64) -> Vec<Bytes> {
        match self.0.read().await.get(&name) {
            Some(sorted_set) => sorted_set.range(start, stop).await,
            None => Vec::new(),
        }
    }

    pub async fn len(&self, name: Bytes) -> usize {
        match self.0.read().await.get(&name) {
            Some(sorted_set) => sorted_set.len().await,
            None => 0,
        }
    }
}
