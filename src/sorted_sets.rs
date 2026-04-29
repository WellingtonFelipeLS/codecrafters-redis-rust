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
            0
        } else {
            1
        }
    }

    async fn index(&self, member: Bytes) -> Option<usize> {
        self.0.read().await.iter().position(|x| x.member == member)
    }

    async fn range(&self, start_idx: usize, end_idx: usize) -> Vec<Bytes> {
        let sorted_set = self.0.read().await;

        if start_idx >= sorted_set.len() || start_idx > end_idx {
            return Vec::new();
        }

        let end_idx = end_idx.min(sorted_set.len());

        sorted_set
            .iter()
            .skip(start_idx)
            .take(end_idx - start_idx + 1)
            .map(|x| x.member.clone())
            .collect()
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

    pub async fn range(&self, name: Bytes, start_idx: usize, end_idx: usize) -> Vec<Bytes> {
        match self.0.read().await.get(&name) {
            Some(sorted_set) => sorted_set.range(start_idx, end_idx).await,
            None => Vec::new(),
        }
    }
}
