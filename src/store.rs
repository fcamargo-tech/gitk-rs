//! The loaded commits of the current view, in display order.

use std::collections::{HashMap, HashSet};

use smallvec::SmallVec;

use crate::git::Oid;
use crate::git::commit::Commit;

/// Commits in display order plus lookup tables.
#[derive(Debug, Default)]
pub struct CommitStore {
    pub list: Vec<Commit>,
    index: HashMap<Oid, usize>,
    children: HashMap<Oid, SmallVec<[Oid; 2]>>,
}

impl CommitStore {
    #[must_use]
    pub fn len(&self) -> usize {
        self.list.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// Appends a commit (they must arrive children-first).
    pub fn push(&mut self, commit: Commit) {
        for p in &commit.parents {
            self.children.entry(*p).or_default().push(commit.id);
        }
        self.index.insert(commit.id, self.list.len());
        self.list.push(commit);
    }

    #[must_use]
    pub fn row_of(&self, id: &Oid) -> Option<usize> {
        self.index.get(id).copied()
    }

    #[must_use]
    pub fn get(&self, id: &Oid) -> Option<&Commit> {
        self.row_of(id).map(|r| &self.list[r])
    }

    /// Children of `id` within the view, in display order.
    #[must_use]
    pub fn children(&self, id: &Oid) -> &[Oid] {
        self.children.get(id).map_or(&[], SmallVec::as_slice)
    }

    /// Finds the unique loaded commit whose id starts with `prefix`.
    #[must_use]
    pub fn find_prefix(&self, prefix: &str) -> Option<usize> {
        if let Some(id) = Oid::from_hex(prefix) {
            return self.row_of(&id);
        }
        let mut found = None;
        for (row, c) in self.list.iter().enumerate() {
            if c.id.has_hex_prefix(prefix) {
                if found.is_some() {
                    return None; // ambiguous
                }
                found = Some(row);
            }
        }
        found
    }

    /// The nearest commit that descends from both `a` and `b` (gitk's "Find
    /// descendant of this and mark").
    #[must_use]
    pub fn common_descendant(&self, a: Oid, b: Oid) -> Option<Oid> {
        let desc_a = self.descendants(a);
        let desc_b = self.descendants(b);
        desc_a
            .iter()
            .filter(|id| desc_b.contains(*id))
            .filter_map(|id| self.row_of(id).map(|r| (r, *id)))
            .max_by_key(|(r, _)| *r)
            .map(|(_, id)| id)
    }

    /// `id` and every loaded commit descending from it.
    fn descendants(&self, id: Oid) -> HashSet<Oid> {
        let mut seen = HashSet::new();
        let mut stack = vec![id];
        while let Some(c) = stack.pop() {
            if seen.insert(c) {
                stack.extend_from_slice(self.children(&c));
            }
        }
        seen
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn oid(n: u8) -> Oid {
        Oid::from_hex(&format!("{n:02x}").repeat(20)).unwrap()
    }

    fn commit(id: u8, parents: &[u8]) -> Commit {
        Commit {
            id: oid(id),
            parents: parents.iter().map(|p| oid(*p)).collect(),
            ..Commit::default()
        }
    }

    fn store() -> CommitStore {
        // 5 = merge(3, 4); 3 -> 1; 4 -> 2; 2 -> 1
        let mut s = CommitStore::default();
        for c in [
            commit(5, &[3, 4]),
            commit(4, &[2]),
            commit(3, &[1]),
            commit(2, &[1]),
            commit(1, &[]),
        ] {
            s.push(c);
        }
        s
    }

    #[test]
    fn lookups() {
        let s = store();
        assert_eq!(s.row_of(&oid(3)), Some(2));
        assert_eq!(s.children(&oid(1)), [oid(3), oid(2)]);
        assert_eq!(s.find_prefix("0404"), Some(1));
        assert_eq!(s.find_prefix("0"), None, "ambiguous");
    }

    #[test]
    fn common_descendant_is_nearest() {
        let s = store();
        assert_eq!(s.common_descendant(oid(3), oid(2)), Some(oid(5)));
        assert_eq!(s.common_descendant(oid(2), oid(4)), Some(oid(4)));
    }
}
