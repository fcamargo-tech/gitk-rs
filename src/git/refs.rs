//! Branches, tags and remote-tracking refs.

use std::collections::HashMap;

use super::{Oid, Repo, Result};

/// The category of a ref, which decides how its label is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RefKind {
    /// A local branch (`refs/heads/`).
    Head,
    /// A remote-tracking branch (`refs/remotes/`).
    Remote,
    /// A tag (`refs/tags/`).
    Tag,
    /// Anything else (`refs/stash`, `refs/notes/...`, ...).
    Other,
}

/// One ref pointing at a commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefLabel {
    pub kind: RefKind,
    /// Short name, e.g. `master`, `origin/master`, `v1.0`.
    pub name: String,
    /// Full name, e.g. `refs/heads/master`.
    pub full: String,
}

/// All refs of the repository, indexed by the commit they point to.
#[derive(Debug, Clone, Default)]
pub struct Refs {
    /// The commit `HEAD` points to.
    pub head: Option<Oid>,
    /// The checked-out branch (short name), if `HEAD` is not detached.
    pub head_branch: Option<String>,
    by_id: HashMap<Oid, Vec<RefLabel>>,
    /// Every ref with the commit it resolves to, sorted by full name.
    pub all: Vec<(RefLabel, Oid)>,
}

impl Refs {
    /// Reads refs with `git for-each-ref` (peeling annotated tags).
    pub fn read(repo: &Repo) -> Result<Self> {
        let out = repo.run([
            "for-each-ref",
            "--format=%(objectname) %(*objectname) %(refname)",
        ])?;
        let mut refs = Self::parse(&String::from_utf8_lossy(&out));
        refs.head = repo.rev_parse_commit("HEAD").ok();
        refs.head_branch = repo
            .run_text(["symbolic-ref", "--quiet", "--short", "HEAD"])
            .ok()
            .filter(|s| !s.is_empty());
        Ok(refs)
    }

    fn parse(text: &str) -> Self {
        let mut refs = Self::default();
        for line in text.lines() {
            let mut parts = line.splitn(3, ' ');
            let (Some(obj), Some(peeled), Some(full)) = (parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            let target = if peeled.is_empty() { obj } else { peeled };
            let Some(id) = Oid::from_hex(target) else {
                continue;
            };
            let (kind, name) = classify(full);
            if full.ends_with("/HEAD") && kind == RefKind::Remote {
                // origin/HEAD is just an alias; gitk hides it too.
                continue;
            }
            let label = RefLabel {
                kind,
                name: name.to_owned(),
                full: full.to_owned(),
            };
            refs.by_id.entry(id).or_default().push(label.clone());
            refs.all.push((label, id));
        }
        for labels in refs.by_id.values_mut() {
            labels.sort_by(|a, b| a.kind.cmp(&b.kind).then_with(|| a.name.cmp(&b.name)));
        }
        refs.all.sort_by(|a, b| a.0.full.cmp(&b.0.full));
        refs
    }

    /// The refs pointing at `id`, heads first, then remotes, tags, others.
    #[must_use]
    pub fn labels(&self, id: &Oid) -> &[RefLabel] {
        self.by_id.get(id).map_or(&[], Vec::as_slice)
    }

    /// Tags pointing at `id`.
    pub fn tags<'a>(&'a self, id: &Oid) -> impl Iterator<Item = &'a RefLabel> {
        self.labels(id).iter().filter(|r| r.kind == RefKind::Tag)
    }

    /// Whether `name` is a local branch.
    #[must_use]
    pub fn is_local_branch(&self, name: &str) -> bool {
        self.all
            .iter()
            .any(|(r, _)| r.kind == RefKind::Head && r.name == name)
    }
}

/// Refs "near" a commit, shown in the details pane (gitk's
/// Branch/Follows/Precedes lines).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NearTags {
    /// Branches containing the commit.
    pub branches: Vec<String>,
    /// Nearest tags the commit descends from.
    pub follows: Vec<String>,
    /// Nearest tag containing the commit.
    pub precedes: Vec<String>,
}

impl NearTags {
    /// Asks git for the refs near `id` (whose parents are `parents`).
    pub fn load(repo: &Repo, id: Oid, parents: &[Oid], include_remotes: bool) -> Self {
        let hex = id.to_hex();
        let mut args = vec![
            "for-each-ref",
            "--format=%(refname)",
            "--contains",
            hex.as_str(),
            "refs/heads",
        ];
        if include_remotes {
            args.push("refs/remotes");
        }
        let branches = repo.run_text(args).map_or_default(|out| {
            out.lines()
                .filter(|l| !l.ends_with("/HEAD"))
                .map(|l| {
                    l.strip_prefix("refs/heads/")
                        .or_else(|| l.strip_prefix("refs/"))
                        .unwrap_or(l)
                        .to_owned()
                })
                .collect()
        });

        let mut follows: Vec<String> = Vec::new();
        for p in parents {
            if let Ok(tag) = repo.run_text(["describe", "--tags", "--abbrev=0", &p.to_hex()])
                && !tag.is_empty()
                && !follows.contains(&tag)
            {
                follows.push(tag);
            }
        }
        // Like gitk, only list the nearest tags: drop one that another
        // candidate already follows.
        if follows.len() > 1 {
            let is_ancestor = |a: &str, b: &str| {
                repo.run_status(["merge-base", "--is-ancestor", a, b])
                    .unwrap_or(false)
            };
            let peeled: Vec<String> = follows.iter().map(|t| format!("{t}^{{commit}}")).collect();
            let keep: Vec<bool> = peeled
                .iter()
                .map(|a| !peeled.iter().any(|b| a != b && is_ancestor(a, b)))
                .collect();
            let mut keep = keep.into_iter();
            follows.retain(|_| keep.next().unwrap_or(true));
        }

        // The commit's own tags are shown on the "Tags:" line; "Precedes:"
        // names the nearest tag among its descendants.
        let own_tags = repo
            .run_text(["tag", "--points-at", &hex])
            .unwrap_or_default();
        let mut args: Vec<String> = ["name-rev", "--tags", "--name-only", "--no-undefined"]
            .map(String::from)
            .into();
        args.extend(own_tags.lines().map(|t| format!("--exclude={t}")));
        args.push(hex.clone());
        let precedes = repo
            .run_text(&args)
            .ok()
            .map(|name| {
                let name = name.strip_prefix("tags/").unwrap_or(&name);
                name.split(['~', '^']).next().unwrap_or(name).to_owned()
            })
            .filter(|t| !t.is_empty())
            .into_iter()
            .collect();

        Self {
            branches,
            follows,
            precedes,
        }
    }
}

fn classify(full: &str) -> (RefKind, &str) {
    if let Some(n) = full.strip_prefix("refs/heads/") {
        (RefKind::Head, n)
    } else if let Some(n) = full.strip_prefix("refs/remotes/") {
        (RefKind::Remote, n)
    } else if let Some(n) = full.strip_prefix("refs/tags/") {
        (RefKind::Tag, n)
    } else {
        (RefKind::Other, full.strip_prefix("refs/").unwrap_or(full))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "c6a4a922bcf2b03af46e169abf9df622d577cac3";
    const B: &str = "5f039633b02d3a128f1e6ae083c27033c23388c5";
    const T: &str = "1111111111111111111111111111111111111111";

    #[test]
    fn parses_and_peels() {
        let text = format!(
            "{A}  refs/heads/master\n{B}  refs/heads/feature\n{T} {B} refs/tags/v1.1\n{A}  refs/remotes/origin/master\n{A}  refs/remotes/origin/HEAD\n{A}  refs/tags/v1.0\n"
        );
        let refs = Refs::parse(&text);
        let a = Oid::from_hex(A).unwrap();
        let b = Oid::from_hex(B).unwrap();
        let names: Vec<_> = refs.labels(&a).iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["master", "origin/master", "v1.0"]);
        assert_eq!(refs.tags(&b).next().unwrap().name, "v1.1");
        assert!(refs.is_local_branch("feature"));
        assert!(!refs.is_local_branch("origin/master"));
        assert_eq!(refs.all.len(), 5);
    }
}
