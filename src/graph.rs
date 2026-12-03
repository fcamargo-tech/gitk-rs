//! Commit graph layout: assigns each commit a lane (column) and computes the
//! line segments drawn in each row.
//!
//! Rows are laid out incrementally as commits stream in. Only a snapshot of
//! the lane state every [`CHUNK`] rows is kept; the per-row geometry of the
//! visible part of the list is recomputed from the nearest snapshot on
//! demand, so memory stays small even for histories with millions of commits.

use std::collections::HashMap;
use std::ops::Range;

use smallvec::SmallVec;

use crate::git::Oid;
use crate::git::commit::Commit;

/// Rows between lane-state snapshots.
pub const CHUNK: usize = 256;
/// Number of distinct lane colours.
pub const NUM_COLORS: u8 = 7;
/// Maximum number of cached chunks of row geometry.
const MAX_CACHED_CHUNKS: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Lane {
    /// The commit this lane is heading for.
    target: Oid,
    color: u8,
}

#[derive(Debug, Clone, Default)]
struct LaneState {
    lanes: Vec<Lane>,
    next_color: u8,
}

/// A line drawn within one row. Columns are lane indices; "top" is the row's
/// upper edge (the previous row's lanes), "bottom" its lower edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    /// A lane passing through the row, possibly shifting column.
    Through { from: u16, to: u16, color: u8 },
    /// A lane from the top edge ending in this row's commit.
    In { from: u16, color: u8 },
    /// From this row's commit down to one of its parents' lanes.
    Out { to: u16, color: u8 },
}

/// Geometry of one row of the graph.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RowGraph {
    /// Column of the commit's node.
    pub node: u16,
    /// Colour of the commit's lane.
    pub color: u8,
    pub edges: SmallVec<[Edge; 6]>,
    /// Number of columns used by this row (for placing text after the graph).
    pub width: u16,
}

fn pick_color(state: &mut LaneState, avoid: &[Option<u8>]) -> u8 {
    for _ in 0..NUM_COLORS {
        let c = state.next_color;
        state.next_color = (state.next_color + 1) % NUM_COLORS;
        if !avoid.contains(&Some(c)) {
            return c;
        }
    }
    state.next_color
}

/// Lays out one commit, advancing `state` from the row above to the row below.
fn step(state: &mut LaneState, id: Oid, parents: &[Oid]) -> RowGraph {
    let incoming = std::mem::take(&mut state.lanes);
    let n_in = incoming.len();

    let matched = incoming.iter().position(|l| l.target == id);
    let mut out: Vec<Option<Lane>> = incoming
        .iter()
        .map(|l| (l.target != id).then_some(*l))
        .collect();
    let (node, color) = if let Some(i) = matched {
        (i, incoming[i].color)
    } else {
        out.push(None);
        let left = n_in.checked_sub(1).map(|i| incoming[i].color);
        (n_in, pick_color(state, &[left]))
    };

    let mut parent_edges: SmallVec<[(usize, u8); 2]> = SmallVec::new();
    for (i, p) in parents.iter().enumerate() {
        if let Some(pos) = out.iter().position(|l| l.is_some_and(|l| l.target == *p)) {
            let c = out[pos].map_or(color, |l| l.color);
            parent_edges.push((pos, c));
        } else if i == 0 && out[node].is_none() {
            out[node] = Some(Lane { target: *p, color });
            parent_edges.push((node, color));
        } else {
            let pos = if let Some(j) = (node + 1..out.len()).find(|&j| out[j].is_none()) {
                j
            } else {
                out.push(None);
                out.len() - 1
            };
            let neighbours = [
                pos.checked_sub(1).and_then(|j| out[j]).map(|l| l.color),
                out.get(pos + 1).copied().flatten().map(|l| l.color),
                Some(color),
            ];
            let c = pick_color(state, &neighbours);
            out[pos] = Some(Lane {
                target: *p,
                color: c,
            });
            parent_edges.push((pos, c));
        }
    }

    // Compact away empty lanes; `new_index[j]` is where slot j ends up.
    let mut new_index = Vec::with_capacity(out.len());
    let mut k = 0u16;
    for slot in &out {
        new_index.push(k);
        if slot.is_some() {
            k += 1;
        }
    }

    let mut edges = SmallVec::new();
    for (j, lane) in incoming.iter().enumerate() {
        if lane.target == id {
            edges.push(Edge::In {
                from: j as u16,
                color: lane.color,
            });
        } else {
            edges.push(Edge::Through {
                from: j as u16,
                to: new_index[j],
                color: lane.color,
            });
        }
    }
    for (pos, c) in parent_edges {
        edges.push(Edge::Out {
            to: new_index[pos],
            color: c,
        });
    }

    state.lanes = out.into_iter().flatten().collect();
    let width = n_in.max(node + 1).max(state.lanes.len()) as u16;
    RowGraph {
        node: node as u16,
        color,
        edges,
        width,
    }
}

/// Incremental graph layout for a commit list.
#[derive(Debug, Default)]
pub struct GraphLayout {
    state: LaneState,
    rows: usize,
    checkpoints: Vec<LaneState>,
    cache: HashMap<usize, Vec<RowGraph>>,
}

impl GraphLayout {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Lays out the next commit in display order.
    pub fn push(&mut self, commit: &Commit) {
        if self.rows.is_multiple_of(CHUNK) {
            self.checkpoints.push(self.state.clone());
        }
        step(&mut self.state, commit.id, &commit.parents);
        self.rows += 1;
    }

    /// Makes sure the geometry of `rows` is available via [`Self::get`].
    pub fn prepare(&mut self, commits: &[Commit], rows: Range<usize>) {
        let end = rows.end.min(self.rows);
        if rows.start >= end {
            return;
        }
        let first = rows.start / CHUNK;
        let last = (end - 1) / CHUNK;
        if self.cache.len() + (last - first + 1) > MAX_CACHED_CHUNKS {
            self.cache.clear();
        }
        for chunk in first..=last {
            let start = chunk * CHUNK;
            let stop = (start + CHUNK).min(self.rows);
            if self
                .cache
                .get(&chunk)
                .is_some_and(|c| c.len() == stop - start)
            {
                continue;
            }
            let mut state = self.checkpoints[chunk].clone();
            let geometry = commits[start..stop]
                .iter()
                .map(|c| step(&mut state, c.id, &c.parents))
                .collect();
            self.cache.insert(chunk, geometry);
        }
    }

    /// Geometry of `row`, if it was prepared.
    #[must_use]
    pub fn get(&self, row: usize) -> Option<&RowGraph> {
        self.cache.get(&(row / CHUNK))?.get(row % CHUNK)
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

    fn layout(commits: &[Commit]) -> Vec<RowGraph> {
        let mut g = GraphLayout::new();
        for c in commits {
            g.push(c);
        }
        g.prepare(commits, 0..commits.len());
        (0..commits.len())
            .map(|r| g.get(r).unwrap().clone())
            .collect()
    }

    #[test]
    fn linear_history_stays_in_column_zero() {
        let commits = [commit(3, &[2]), commit(2, &[1]), commit(1, &[])];
        let rows = layout(&commits);
        assert!(rows.iter().all(|r| r.node == 0 && r.width == 1));
        assert_eq!(
            rows[0].edges.as_slice(),
            [Edge::Out {
                to: 0,
                color: rows[0].color
            }]
        );
        assert!(matches!(
            rows[2].edges.as_slice(),
            [Edge::In { from: 0, .. }]
        ));
    }

    #[test]
    fn merge_opens_and_closes_a_lane() {
        // 4 = merge(3, 2); 3 -> 1; 2 -> 1; 1 root
        let commits = [
            commit(4, &[3, 2]),
            commit(3, &[1]),
            commit(2, &[1]),
            commit(1, &[]),
        ];
        let rows = layout(&commits);
        assert_eq!(rows[0].node, 0);
        let outs: Vec<_> = rows[0]
            .edges
            .iter()
            .filter_map(|e| match e {
                Edge::Out { to, .. } => Some(*to),
                _ => None,
            })
            .collect();
        assert_eq!(outs, [0, 1]);
        assert_eq!(rows[1].node, 0);
        // Commit 2 lives in the second lane...
        assert_eq!(rows[2].node, 1);
        // ...and joins lane 0 (already heading for commit 1).
        assert!(rows[2].edges.contains(&Edge::Out {
            to: 0,
            color: rows[1].color
        }));
        assert_eq!(rows[3].node, 0);
        assert_eq!(rows[3].width, 1);
    }

    #[test]
    fn independent_tips_get_new_lanes() {
        let commits = [commit(3, &[1]), commit(2, &[1]), commit(1, &[])];
        let rows = layout(&commits);
        assert_eq!(rows[0].node, 0);
        assert_eq!(rows[1].node, 1);
        assert_eq!(rows[2].node, 0);
    }

    #[test]
    fn chunks_are_recomputed_consistently() {
        let n = CHUNK * 3 + 17;
        let commits: Vec<Commit> = (0..n)
            .map(|i| {
                let id = Oid::from_hex(&format!("{:040x}", i + 1)).unwrap();
                let parent = Oid::from_hex(&format!("{:040x}", i + 2)).unwrap();
                Commit {
                    id,
                    parents: SmallVec::from_slice(&[parent]),
                    ..Commit::default()
                }
            })
            .collect();
        let mut g = GraphLayout::new();
        for c in &commits {
            g.push(c);
        }
        g.prepare(&commits, CHUNK * 2 + 5..CHUNK * 2 + 10);
        assert!(g.get(CHUNK * 2 + 6).is_some());
        assert!(g.get(0).is_none());
        g.prepare(&commits, n - 3..n);
        assert_eq!(g.get(n - 1).unwrap().node, 0);
    }
}
