//! The repository's worktrees (`git worktree list`), for removing a branch
//! that one of them has checked out: git refuses to, so the worktree goes
//! first, or at least lets go of the branch.

use std::path::{Path, PathBuf};

use super::{Repo, Result};

/// A worktree of the repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Worktree {
    pub path: PathBuf,
    /// The branch checked out (`main`, not `refs/heads/main`), if any.
    pub branch: Option<String>,
    /// The main worktree (the repository's own), which cannot be removed.
    pub main: bool,
    /// Locked (`git worktree lock`), with the reason given, if any.
    pub locked: Option<String>,
    /// Its directory is gone: only git's record of it is left.
    pub missing: bool,
}

/// Reads `git worktree list --porcelain`: a block of `key value` lines per
/// worktree, the main one first. (`-z`, which would allow any path, needs
/// git 2.36.)
#[must_use]
pub fn parse(porcelain: &str) -> Vec<Worktree> {
    let mut worktrees: Vec<Worktree> = Vec::new();
    for line in porcelain.lines() {
        let (key, value) = line.split_once(' ').unwrap_or((line, ""));
        if key == "worktree" {
            worktrees.push(Worktree {
                path: PathBuf::from(value),
                branch: None,
                main: worktrees.is_empty(),
                locked: None,
                missing: false,
            });
            continue;
        }
        let Some(worktree) = worktrees.last_mut() else {
            continue;
        };
        match key {
            "branch" => {
                worktree.branch = Some(value.strip_prefix("refs/heads/").unwrap_or(value).into());
            }
            "locked" => worktree.locked = Some(value.to_owned()),
            "prunable" => worktree.missing = true,
            _ => {}
        }
    }
    worktrees
}

impl Repo {
    /// The worktree that has branch `name` checked out, if one has.
    pub fn worktree_of_branch(&self, name: &str) -> Result<Option<Worktree>> {
        let out = self.run_text(["worktree", "list", "--porcelain"])?;
        Ok(parse(&out)
            .into_iter()
            .find(|w| w.branch.as_deref() == Some(name)))
    }

    /// Whether the worktree at `path` has changes that removing it would lose:
    /// modified or untracked files (as `git worktree remove` sees them).
    pub fn worktree_has_changes(&self, path: &Path) -> Result<bool> {
        let path = path.as_os_str();
        let out = self.run([
            "-C".as_ref(),
            path,
            "status".as_ref(),
            "--porcelain".as_ref(),
            "--ignore-submodules=none".as_ref(),
        ])?;
        Ok(!out.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = "worktree /src/main\nHEAD 2d45a7a22cfbd1016dbfcc99a196564e577585e0\n\
        branch refs/heads/main\n\nworktree /src/wt-feat\nHEAD 2d45a7a22cfbd1016dbfcc99a196564e577585e0\n\
        branch refs/heads/feature/x\n\nworktree /src/wt-detached\n\
        HEAD 2d45a7a22cfbd1016dbfcc99a196564e577585e0\ndetached\n\nworktree /src/wt-gone\n\
        HEAD 2d45a7a22cfbd1016dbfcc99a196564e577585e0\nbranch refs/heads/gone\n\
        prunable gitdir file points to non-existent location\n\nworktree /src/wt-usb\n\
        HEAD 2d45a7a22cfbd1016dbfcc99a196564e577585e0\nbranch refs/heads/usb\nlocked on a USB disk\n\n\
        worktree /src/wt-lock\nHEAD 2d45a7a22cfbd1016dbfcc99a196564e577585e0\nbranch refs/heads/lock\nlocked\n";

    #[test]
    fn parses_the_worktree_list() {
        let list = parse(LIST);
        assert_eq!(list.len(), 6);
        assert!(list[0].main && !list[1].main);
        assert_eq!(list[0].branch.as_deref(), Some("main"));
        assert_eq!(list[1].path, Path::new("/src/wt-feat"));
        assert_eq!(list[1].branch.as_deref(), Some("feature/x"));
        assert_eq!(list[2].branch, None, "detached");
        assert!(list[3].missing && !list[1].missing);
        assert_eq!(list[4].locked.as_deref(), Some("on a USB disk"));
        assert_eq!(
            list[5].locked.as_deref(),
            Some(""),
            "locked without a reason"
        );
        assert_eq!(list[1].locked, None);
    }

    #[test]
    fn finds_and_inspects_the_worktree_of_a_branch() {
        let dir = tempfile::tempdir().unwrap();
        let git = |args: &[&str]| {
            let ok = std::process::Command::new("git")
                .current_dir(dir.path())
                .args(args)
                .output()
                .unwrap()
                .status
                .success();
            assert!(ok, "git {args:?}");
        };
        git(&["init", "-q", "main"]);
        git(&["-C", "main", "config", "user.name", "T"]);
        git(&["-C", "main", "config", "user.email", "t@example.com"]);
        git(&["-C", "main", "commit", "-q", "--allow-empty", "-m", "init"]);
        git(&["-C", "main", "worktree", "add", "-q", "-b", "feat", "../wt"]);
        let repo = Repo::discover(&dir.path().join("main")).unwrap();

        let wt = repo.worktree_of_branch("feat").unwrap().unwrap();
        assert!(!wt.main);
        assert!(wt.path.ends_with("wt"));
        assert_eq!(repo.worktree_of_branch("nope").unwrap(), None);
        assert!(!repo.worktree_has_changes(&wt.path).unwrap());
        std::fs::write(wt.path.join("new.txt"), "x").unwrap();
        assert!(
            repo.worktree_has_changes(&wt.path).unwrap(),
            "untracked file"
        );
    }
}
