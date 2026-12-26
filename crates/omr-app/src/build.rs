//! Which build of Mizan this is: the version its downloads are named with, the commit it was
//! built from, and whether it is a test build, which the university has not signed. The release
//! workflow names them in the build's environment (`MIZAN_BUILD_VERSION`, `MIZAN_BUILD_COMMIT`,
//! `MIZAN_BUILD_KIND=test`) and they are compiled in, so a program says which build it is with
//! no network and no Git at hand. A build that names no commit (a developer's, a test run's, one
//! from a source archive) says it was built from source, with the workspace's version.
//!
//! The desktop's Settings show [`Build::line`]; `omr --version` and `omr-desktop --version`
//! print [`Build::version_text`] after the program's name, and the Windows version resource of
//! both programs carries the same text (`omr-winres` reads the same variables).

/// A build of Mizan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Build {
    /// The version its downloads are named with: a tag's ("0.1.0-preview.5"), or "ci-" and the
    /// commit for a build of the release workflow without a tag; the workspace's ("0.1.0") when
    /// the build names none.
    pub version: &'static str,
    /// The first seven characters of the commit it was built from, when the build names one.
    pub commit: Option<&'static str>,
    /// A test build: one the university has not signed.
    pub test: bool,
}

/// This program's build, as its build environment named it.
pub fn current() -> Build {
    named(
        option_env!("MIZAN_BUILD_VERSION"),
        option_env!("MIZAN_BUILD_COMMIT"),
        option_env!("MIZAN_BUILD_KIND"),
    )
}

/// The build these values of `MIZAN_BUILD_VERSION`, `MIZAN_BUILD_COMMIT` and
/// `MIZAN_BUILD_KIND` name; an empty value names nothing.
fn named(
    version: Option<&'static str>,
    commit: Option<&'static str>,
    kind: Option<&'static str>,
) -> Build {
    let given = |value: Option<&'static str>| value.map(str::trim).filter(|v| !v.is_empty());
    Build {
        version: given(version).unwrap_or(env!("CARGO_PKG_VERSION")),
        commit: given(commit).map(|c| c.get(..7).unwrap_or(c)),
        test: given(kind) == Some("test"),
    }
}

impl Build {
    /// The line the desktop's Settings show: "0.1.0-preview.5 · test build · 8fca75d", or
    /// "0.1.0 · built from source".
    pub fn line(&self) -> String {
        let mut parts = vec![self.version];
        parts.extend(self.notes());
        parts.join(" · ")
    }

    /// What `--version` prints after the program's name: "0.1.0-preview.5 (test build,
    /// 8fca75d)", or "0.1.0 (built from source)".
    pub fn version_text(&self) -> String {
        format!("{} ({})", self.version, self.notes().join(", "))
    }

    /// What follows the version: "test build" for a test build, then its commit, or "built
    /// from source" when it names none.
    fn notes(&self) -> Vec<&'static str> {
        let mut notes = Vec::new();
        if self.test {
            notes.push("test build");
        }
        notes.push(self.commit.unwrap_or("built from source"));
        notes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PACKAGE: &str = env!("CARGO_PKG_VERSION");

    /// A build of the release workflow names its version, that it is a test build, and its
    /// commit, shortened as the downloads' note shortens it.
    #[test]
    fn a_test_build_names_its_version_and_its_commit() {
        let b = named(
            Some("0.1.0-preview.5"),
            Some("8fca75d6e3b2c1a09f8e7d6c5b4a39281706f5e4"),
            Some("test"),
        );
        assert_eq!(
            b,
            Build {
                version: "0.1.0-preview.5",
                commit: Some("8fca75d"),
                test: true,
            }
        );
        assert_eq!(b.line(), "0.1.0-preview.5 · test build · 8fca75d");
        assert_eq!(b.version_text(), "0.1.0-preview.5 (test build, 8fca75d)");
        // without a tag, the workflow names the build after its commit
        let untagged = named(Some("ci-8fca75d"), Some("8fca75d"), Some("test"));
        assert_eq!(untagged.line(), "ci-8fca75d · test build · 8fca75d");
        assert_eq!(untagged.version_text(), "ci-8fca75d (test build, 8fca75d)");
    }

    /// A build that names nothing (a developer's, a test run's, one from a source archive with
    /// no Git) says it was built from source, with the workspace's version; an empty value names
    /// nothing.
    #[test]
    fn a_build_that_names_no_commit_was_built_from_source() {
        for b in [
            named(None, None, None),
            named(Some(""), Some(" "), Some("")),
        ] {
            assert_eq!(
                b,
                Build {
                    version: PACKAGE,
                    commit: None,
                    test: false,
                }
            );
            assert_eq!(b.line(), format!("{PACKAGE} · built from source"));
            assert_eq!(b.version_text(), format!("{PACKAGE} (built from source)"));
        }
    }

    /// Only "test" makes a test build: a build named otherwise says its version and its commit
    /// alone.
    #[test]
    fn only_a_test_kind_makes_a_test_build() {
        let b = named(Some("0.1.0"), Some("8fca75d"), Some("release"));
        assert!(!b.test);
        assert_eq!(b.line(), "0.1.0 · 8fca75d");
        assert_eq!(b.version_text(), "0.1.0 (8fca75d)");
    }
}
