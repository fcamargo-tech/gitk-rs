//! Help → Check for updates: asks GitHub for the release tags of gitk-rs (with
//! `git ls-remote`, so that no HTTP library is needed) and compares the
//! newest release with this one. Each release has a tag `vX.Y.Z`, which the
//! release workflow publishes as `releases/tag/vX.Y.Z`.

use std::fmt;

use crate::git::{GitError, Repo};

/// Where gitk-rs is published.
pub const REPOSITORY: &str = "https://github.com/fcamargo-tech/gitk-rs";

/// A version, `major.minor.patch`, or a pre-release of one (`1.2.0-rc1`),
/// which comes before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
    major: u64,
    minor: u64,
    patch: u64,
    /// Not a pre-release. (Last, so that a pre-release sorts first.)
    release: bool,
}

impl Version {
    /// This program's version.
    #[must_use]
    pub fn current() -> Self {
        Self::parse(env!("CARGO_PKG_VERSION")).expect("the package version is X.Y.Z")
    }

    /// Reads `1.2.3`, or a pre-release such as `1.2.3-rc1`.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let (numbers, pre) = match text.split_once('-') {
            Some((numbers, pre)) => (numbers, Some(pre)),
            None => (text, None),
        };
        let mut parts = numbers.split('.').map(|n| n.parse::<u64>().ok());
        let version = Self {
            major: parts.next()??,
            minor: parts.next()??,
            patch: parts.next()??,
            release: pre.is_none(),
        };
        (parts.next().is_none() && pre.is_none_or(|p| !p.is_empty())).then_some(version)
    }

    /// The page of this release.
    #[must_use]
    pub fn page(self) -> String {
        format!("{REPOSITORY}/releases/tag/v{self}")
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// The newest release among the tags that `git ls-remote --tags` lists
/// (pre-releases are not offered).
fn newest(ls_remote: &str) -> Option<Version> {
    ls_remote
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .filter_map(|(_, name)| name.strip_prefix("refs/tags/v"))
        .filter_map(Version::parse)
        .filter(|v| v.release)
        .max()
}

/// Asks GitHub for the newest release. It takes a while: run it in the
/// background.
///
/// # Errors
///
/// Why GitHub could not be asked, in git's words.
pub fn newest_release(repo: &Repo) -> Result<Option<Version>, String> {
    let url = format!("{REPOSITORY}.git");
    // Anonymously, over HTTPS, whatever the git configuration says. The
    // longest matching `insteadOf` wins, so this one (which keeps the URL)
    // overrides rules such as `url.git@github.com:.insteadOf
    // https://github.com/`, which would need an SSH key. Credential helpers
    // are left out: the repository is public.
    let keep_url = format!("url.{url}.insteadOf={url}");
    let out = repo.run_text([
        "-c",
        &keep_url,
        "-c",
        "credential.helper=",
        // Give up on a stalled connection.
        "-c",
        "http.lowSpeedLimit=1",
        "-c",
        "http.lowSpeedTime=20",
        "ls-remote",
        "--tags",
        "--refs",
        &url,
    ]);
    match out {
        Ok(out) => Ok(newest(&out)),
        // git's message, without the command line (long, and of no use here).
        Err(GitError::Failed { stderr, .. }) => {
            let stderr = stderr.trim();
            Err(stderr.strip_prefix("fatal: ").unwrap_or(stderr).to_owned())
        }
        Err(e) => Err(e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    #[test]
    fn parses_versions() {
        assert_eq!(v("0.5.0").to_string(), "0.5.0");
        assert_eq!(v("1.12.3").to_string(), "1.12.3");
        assert!(v("1.0.0").release);
        assert!(!v("1.0.0-rc1").release);
        for bad in [
            "", "1", "1.2", "1.2.3.4", "1.x.3", "v1.2.3", "1.2.3-", "1..3",
        ] {
            assert_eq!(Version::parse(bad), None, "{bad:?}");
        }
        // The version this is built as must parse.
        let _ = Version::current();
    }

    #[test]
    fn orders_versions() {
        assert!(v("0.10.0") > v("0.9.9"));
        assert!(v("1.0.0") > v("0.99.99"));
        assert!(v("0.5.1") > v("0.5.0"));
        assert!(v("0.6.0") > v("0.6.0-rc1"), "a pre-release comes first");
        assert!(v("0.6.0-rc1") > v("0.5.9"));
    }

    #[test]
    fn finds_the_newest_release() {
        let out = "bbb60a0225ddec7bbef8fbedfe8f8fbf48ac8ab1\trefs/tags/v0.1.0\n\
                   a1c19324cc61e402fb86cad56f801b4d9163a8c4\trefs/tags/v0.10.1\n\
                   8ddbdebfab93798163f5af3a0e3c369d3f22c678\trefs/tags/v0.5.0\n\
                   8ddbdebfab93798163f5af3a0e3c369d3f22c678\trefs/tags/v0.11.0-rc1\n\
                   8ddbdebfab93798163f5af3a0e3c369d3f22c678\trefs/tags/latest\n";
        assert_eq!(newest(out), Some(v("0.10.1")));
        assert_eq!(newest(""), None);
    }

    #[test]
    fn links_to_the_release_page() {
        assert_eq!(
            v("0.6.0").page(),
            "https://github.com/fcamargo-tech/gitk-rs/releases/tag/v0.6.0"
        );
    }
}
