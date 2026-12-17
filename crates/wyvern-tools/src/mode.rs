// Copyright 2026 The Wyvern Authors
//
// Licensed under either of
//
//   * Apache License, Version 2.0 (LICENSE-APACHE or
//     https://www.apache.org/licenses/LICENSE-2.0)
//   * MIT license (LICENSE-MIT or https://opensource.org/licenses/MIT)
//
// at your option.

//! The two postures a core tool can run in (ADR-0004).
//!
//! The lexical sandbox of ADR-0003 is gone. In its place:
//!
//! - [`Mode::Yolo`] — **no checks at all**. Tools act on the ambient
//!   filesystem and shell; containment is the deployment's job (a
//!   container — OpenShell or equivalent — a VM, or a cage). The
//!   chassis does not pretend to enforce what the container enforces.
//! - [`Mode::Confined`] — a lexical root check, kept as *hygiene*: a
//!   guard against a model wandering into the wrong directory by
//!   accident. Deliberately minimal (join, normalize, `starts_with`)
//!   and explicitly **not** a security boundary — it does not close
//!   symlink escapes and never claimed to.
//!
//! When a sound enforcement home exists (an `agent-bridle` caveat, a
//! container runtime), that is where it goes; this crate does not
//! imitate one.

use std::path::{Component, Path, PathBuf};

use crate::ToolError;

/// The posture the core four run in: bare (`Yolo`) or hygienic
/// (`Confined`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mode {
    /// No path checks; the deployment provides the boundary.
    Yolo,
    /// Lexical hygiene: paths must stay under `root`. Not a security
    /// boundary (ADR-0004).
    Confined(PathBuf),
}

impl Mode {
    /// Hygienic mode rooted at `root` (normalized lexically).
    pub fn confined(root: impl Into<PathBuf>) -> Self {
        Mode::Confined(normalize(&root.into()))
    }

    /// Unconfined mode: zero checks, container-supplied containment.
    pub fn yolo() -> Self {
        Mode::Yolo
    }

    /// Whether this is the unconfined posture.
    pub fn is_yolo(&self) -> bool {
        matches!(self, Mode::Yolo)
    }

    /// The confinement root, if any. `None` in Yolo mode.
    pub fn root(&self) -> Option<&Path> {
        match self {
            Mode::Yolo => None,
            Mode::Confined(root) => Some(root),
        }
    }

    /// Resolve a caller-supplied path.
    ///
    /// In [`Mode::Yolo`] the path is returned as given — the OS
    /// resolves it against the process context. In [`Mode::Confined`]
    /// the path joins onto the root and, normalized lexically, must
    /// stay under it; escapes fail with
    /// [`ToolError::OutsideSandbox`] before any I/O. Hygiene only.
    pub fn resolve(&self, path: &str) -> Result<PathBuf, ToolError> {
        if path.trim().is_empty() {
            return Err(ToolError::BadArgs("empty path".into()));
        }
        match self {
            Mode::Yolo => Ok(PathBuf::from(path)),
            Mode::Confined(root) => {
                let candidate = Path::new(path);
                let joined = if candidate.is_absolute() {
                    candidate.to_path_buf()
                } else {
                    root.join(candidate)
                };
                let resolved = normalize(&joined);
                if resolved.starts_with(root) {
                    Ok(resolved)
                } else {
                    Err(ToolError::OutsideSandbox(path.to_string()))
                }
            }
        }
    }
}

/// Lexically normalize a path: drop `.` components, apply `..`
/// against the accumulated prefix, never touch the filesystem.
fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

#[cfg(test)]
pub(crate) fn temp_confined(tag: &str) -> Mode {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "wyvern-tools-{}-{}-{}",
        tag,
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::SeqCst)
    ));
    std::fs::create_dir_all(&dir).expect("create temp confined root");
    Mode::confined(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yolo_returns_paths_untouched() {
        let mode = Mode::yolo();
        assert_eq!(
            mode.resolve("relative/file.txt")
                .expect("yolo never rejects"),
            PathBuf::from("relative/file.txt")
        );
        assert_eq!(
            mode.resolve("/etc/passwd").expect("yolo never rejects"),
            PathBuf::from("/etc/passwd")
        );
        assert_eq!(
            mode.resolve("../../elsewhere").expect("yolo never rejects"),
            PathBuf::from("../../elsewhere")
        );
        assert!(mode.root().is_none());
        assert!(mode.is_yolo());
    }

    #[test]
    fn empty_path_is_bad_args_in_both_modes() {
        for mode in [Mode::yolo(), temp_confined("resolve-empty")] {
            let err = mode.resolve("   ").expect_err("blank path rejected");
            assert!(matches!(err, ToolError::BadArgs(_)));
        }
    }

    #[test]
    fn confined_relative_paths_join_onto_the_root() {
        let mode = temp_confined("resolve-rel");
        let root = mode.root().expect("confined has a root").to_path_buf();
        let resolved = mode.resolve("src/lib.rs").expect("inside root");
        assert!(resolved.starts_with(&root));
        assert!(resolved.ends_with("src/lib.rs"));
    }

    #[test]
    fn confined_traversal_escaping_root_is_rejected() {
        let mode = temp_confined("resolve-escape");
        let err = mode
            .resolve("../../etc/passwd")
            .expect_err("escape must be rejected");
        assert!(matches!(err, ToolError::OutsideSandbox(_)));
    }

    #[test]
    fn confined_absolute_paths_outside_root_are_rejected() {
        let mode = temp_confined("resolve-abs");
        let err = mode
            .resolve("/etc/passwd")
            .expect_err("absolute escape must be rejected");
        assert!(matches!(err, ToolError::OutsideSandbox(_)));
    }

    #[test]
    fn confined_absolute_paths_under_root_are_allowed() {
        let mode = temp_confined("resolve-abs-inside");
        let root = mode.root().expect("confined has a root").to_path_buf();
        let inside = root.join("x.txt");
        let resolved = mode
            .resolve(inside.to_str().expect("utf-8 temp path"))
            .expect("under root");
        assert_eq!(resolved, inside);
    }
}
