//! Filesystem discovery, ported from `garage_rag.ingest.walker`.
//!
//! The walk stats each candidate once and opens nothing: whether a file is worth opening is
//! decided from its name, its size and its stat. Excluded subtrees are pruned before descent, so
//! they are never listed at all. The order of the walk is `os.walk`'s: top-down, each directory's
//! entries in the order the file system lists them, symlinked directories listed but not entered.

use std::fs::{self, Metadata};
use std::io;
use std::ops::ControlFlow;
use std::path::{Component, Path, PathBuf};

use crate::fnmatch::fnmatch;
use crate::placeholder::is_placeholder;
use crate::policy::{DROPBOX_EXCLUDED_PREFIXES, WalkPolicy};
use crate::scope::{Item, Scope, Skip, Stage, Verdict};

/// One file the walker considers worth looking at.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub path: PathBuf,
    /// The size `stat` reports, which for a placeholder is the size it will have once downloaded.
    pub size: u64,
    /// Seconds since the epoch, as Python's `st_mtime`.
    pub mtime: f64,
    pub placeholder: bool,
}

/// What a walk saw, for the run report (`walker.WalkStats`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WalkStats {
    pub dirs: u64,
    pub files_seen: u64,
    pub yielded: u64,
    pub skipped_extension: u64,
    pub skipped_excluded_dir: u64,
    pub skipped_code: u64,
    pub skipped_too_large: u64,
    pub skipped_diagnostic: u64,
    pub placeholders: u64,
    pub unreadable: u64,
    /// Folders and files the scope policy left out that the walker's own rules would have taken
    /// (`docs/plans/ingest-scope.md`).
    pub skipped_policy: u64,
}

impl WalkStats {
    /// Each count under its Python name, in `WalkStats`'s field order.
    pub fn fields(&self) -> [(&'static str, u64); 11] {
        [
            ("dirs", self.dirs),
            ("files_seen", self.files_seen),
            ("yielded", self.yielded),
            ("skipped_extension", self.skipped_extension),
            ("skipped_excluded_dir", self.skipped_excluded_dir),
            ("skipped_code", self.skipped_code),
            ("skipped_too_large", self.skipped_too_large),
            ("skipped_diagnostic", self.skipped_diagnostic),
            ("placeholders", self.placeholders),
            ("unreadable", self.unreadable),
            ("skipped_policy", self.skipped_policy),
        ]
    }
}

/// How a walk ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Walked {
    /// The tree was walked (an unreadable root counts in `unreadable`).
    Walked,
    /// The root is a `.git` directory or lies inside one, so nothing was walked.
    InsideGitDir,
    /// The visitor stopped the walk before it ran out of files.
    Stopped,
}

/// What to walk besides the policy.
#[derive(Debug, Clone, Default)]
pub struct WalkOptions {
    /// Yield source code too. Off, a source is walked for its documentation only.
    pub include_code: bool,
    /// Subtrees below the root, as POSIX prefixes ending in `/`, to skip with everything in them.
    pub exclude_prefixes: Vec<String>,
    /// The inclusion and exclusion rules asked about each folder and file; the default is the walker's
    /// rules alone.
    pub scope: Scope,
}

fn name_matches_any(name: &str, patterns: &[String]) -> bool {
    let lowered = name.to_lowercase();
    patterns.iter().any(|pattern| fnmatch(&lowered, &pattern.to_lowercase()))
}

/// Whether a directory is a machine-generated diagnostic bundle.
pub fn is_diagnostic_dir(name: &str, policy: &WalkPolicy) -> bool {
    name_matches_any(name, &policy.diagnostic_dir_patterns)
}

/// Whether a file name is machine output regardless of its extension.
pub fn is_diagnostic_file(name: &str, policy: &WalkPolicy) -> bool {
    name_matches_any(name, &policy.diagnostic_file_patterns)
}

/// Whether a path lies inside a package-manager cache, by fragment.
pub fn is_dependency_path(path: &str, policy: &WalkPolicy) -> bool {
    let lowered = path.replace('\\', "/").to_lowercase();
    policy.dependency_path_fragments.iter().any(|fragment| lowered.contains(&fragment.to_lowercase()))
}

/// `path` below `root` as a POSIX path (`"."` for the root itself), or None outside it.
pub(crate) fn relative_posix(path: &Path, root: &Path) -> Option<String> {
    let relative = path.strip_prefix(root).ok()?;
    let parts: Vec<String> = relative
        .components()
        .filter_map(|component| match component {
            Component::Normal(part) => Some(part.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect();
    Some(if parts.is_empty() { ".".to_owned() } else { parts.join("/") })
}

/// Whether `path` is a package-manager cache below `root`. Only the part below the root counts:
/// a source may live in a cache on purpose, and pruning on an ancestor would index nothing.
pub fn is_dependency_dir(path: &Path, root: &Path, policy: &WalkPolicy) -> bool {
    relative_posix(path, root)
        .is_some_and(|relative| relative != "." && is_dependency_path(&format!("/{relative}/"), policy))
}

/// Whether `path` is a `.git` directory or lies inside one.
pub fn is_inside_git_dir(path: &Path) -> bool {
    path.components().any(|component| component.as_os_str().to_string_lossy().to_lowercase() == ".git")
}

/// Whether a directory's listing is a git directory's: `HEAD`, `objects/` and `refs/`. Catches bare
/// repositories and mirrors, which pruning `.git` by name misses.
pub fn is_git_dir(dirnames: &[String], filenames: &[String]) -> bool {
    filenames.iter().any(|name| name == "HEAD")
        && dirnames.iter().any(|name| name == "objects")
        && dirnames.iter().any(|name| name == "refs")
}

pub(crate) fn is_hidden(name: &str) -> bool {
    name.starts_with('.')
}

/// The last suffix of a file name, as Python 3.14's `PurePath.suffix`: leading dots are not a
/// suffix, and a trailing dot is one.
pub fn suffix(name: &str) -> &str {
    let name = name.trim_start_matches('.');
    name.rfind('.').map_or("", |index| &name[index..])
}

/// A file name without its last suffix, as `PurePath.stem`.
pub fn stem(name: &str) -> &str {
    match name.rfind('.') {
        Some(index) if !name[..index].trim_start_matches('.').is_empty() => &name[..index],
        _ => name,
    }
}

/// Whether a built-in reader (or one the policy adds) opens a file of this name
/// (`dispatch.is_indexable`).
pub fn is_indexable(name: &str, policy: &WalkPolicy) -> bool {
    let suffix = suffix(name).to_lowercase();
    policy.indexable_extensions.contains(&suffix)
        || (suffix.is_empty() && policy.named_code_files.contains(&name.to_lowercase()))
}

/// Whether a file of this name would be classed as code (`classify.is_code_path`).
pub fn is_code_path(name: &str, policy: &WalkPolicy) -> bool {
    let suffix = suffix(name).to_lowercase();
    if policy.doc_extensions.contains(&suffix) {
        return false;
    }
    if policy.code_extensions.contains(&suffix) {
        return true;
    }
    if policy.doc_stems.contains(&stem(name).to_lowercase()) {
        return false;
    }
    false
}

/// `~` or `~/...` with the account's home folder in place of `~`, as `config.expand_home`: in a
/// sandboxed macOS process (`APP_SANDBOX_CONTAINER_ID` set) `$HOME` is the app's container, so
/// the home folder comes from the account record there.
pub fn expand_home(path: &Path) -> PathBuf {
    let mut components = path.components();
    let Some(Component::Normal(first)) = components.next() else {
        return path.to_path_buf();
    };
    if first != "~" {
        return path.to_path_buf();
    }
    let sandboxed = std::env::var_os("APP_SANDBOX_CONTAINER_ID").is_some_and(|value| !value.is_empty());
    let home =
        if sandboxed { account_home() } else { std::env::var_os("HOME").map(PathBuf::from).or_else(account_home) };
    match home {
        Some(home) => home.join(components.as_path()),
        None => path.to_path_buf(),
    }
}

#[cfg(unix)]
pub(crate) fn account_home() -> Option<PathBuf> {
    use std::ffi::{CStr, OsStr};
    use std::os::unix::ffi::OsStrExt;

    let mut buffer = vec![0 as libc::c_char; 16 * 1024];
    // SAFETY: zeroed passwd is a valid out-parameter; getpwuid_r fills it with pointers into `buffer`.
    let mut record: libc::passwd = unsafe { std::mem::zeroed() };
    let mut found: *mut libc::passwd = std::ptr::null_mut();
    // SAFETY: every pointer is valid for the call and `buffer.len()` is its size.
    let status =
        unsafe { libc::getpwuid_r(libc::getuid(), &raw mut record, buffer.as_mut_ptr(), buffer.len(), &raw mut found) };
    if status != 0 || found.is_null() || record.pw_dir.is_null() {
        return None;
    }
    // SAFETY: pw_dir points at a NUL-terminated string in `buffer`, alive here.
    let dir = unsafe { CStr::from_ptr(record.pw_dir) };
    Some(PathBuf::from(OsStr::from_bytes(dir.to_bytes())))
}

#[cfg(not(unix))]
pub(crate) fn account_home() -> Option<PathBuf> {
    None
}

/// An OS error's text without Rust's " (os error N)" tail: Python's `strerror`.
fn strerror(error: &io::Error) -> String {
    let text = error.to_string();
    match (error.raw_os_error(), text.rfind(" (os error ")) {
        (Some(_), Some(index)) => text[..index].to_owned(),
        _ => text,
    }
}

/// Why `root` cannot be walked, or None when it can (`walker.root_problem`). A missing root and
/// one this process may not list are told apart: in the sandboxed build, "permission denied"
/// means the folder's grant did not reach this process.
pub fn root_problem(root: &Path) -> Option<String> {
    let shown = root.display();
    let denied = || format!("not readable: {shown} (permission denied; this process has no access to it)");
    let failed = |error: &io::Error| match error.kind() {
        io::ErrorKind::PermissionDenied => denied(),
        _ => format!("not readable: {shown} ({})", strerror(error)),
    };
    let metadata = match fs::metadata(root) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Some(format!("path does not exist: {shown}")),
        Err(error) => return Some(failed(&error)),
    };
    if metadata.is_dir() {
        if let Err(error) = fs::read_dir(root) {
            return Some(failed(&error));
        }
    } else if !readable(root) {
        return Some(denied());
    }
    None
}

#[cfg(unix)]
fn readable(path: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(path) = std::ffi::CString::new(path.as_os_str().as_bytes()) else {
        return false;
    };
    // SAFETY: `path` is NUL-terminated.
    unsafe { libc::access(path.as_ptr(), libc::R_OK) == 0 }
}

#[cfg(not(unix))]
fn readable(path: &Path) -> bool {
    fs::File::open(path).is_ok()
}

/// The subtrees a source skips by default (`walker.default_exclude_prefixes`): Dropbox's folders
/// of application bundles and binary objects, for a root that is a Dropbox.
pub fn default_exclude_prefixes(root: &Path) -> Vec<String> {
    let dropbox = root.file_name().is_some_and(|name| name == "Dropbox") || root.join(".dropbox.device").exists();
    if dropbox { DROPBOX_EXCLUDED_PREFIXES.iter().map(|&prefix| prefix.to_owned()).collect() } else { Vec::new() }
}

#[cfg(unix)]
pub(crate) fn file_mtime(metadata: &Metadata) -> f64 {
    use std::os::unix::fs::MetadataExt;
    // As CPython computes st_mtime: seconds plus nanoseconds times 1e-9, in doubles.
    #[allow(clippy::cast_precision_loss)]
    let seconds = metadata.mtime() as f64;
    #[allow(clippy::cast_precision_loss)]
    let nanos = metadata.mtime_nsec() as f64;
    seconds + nanos * 1e-9
}

#[cfg(not(unix))]
pub(crate) fn file_mtime(metadata: &Metadata) -> f64 {
    metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0.0, |since| since.as_secs_f64())
}

pub(crate) struct Listing {
    /// Directory names, each with whether it is a symlink (listed, never entered).
    pub(crate) dirs: Vec<(String, bool)>,
    pub(crate) files: Vec<String>,
}

/// One directory's entries, split as `os.walk` splits them: an entry is a directory when it is
/// one after following a symlink.
pub(crate) fn list(dir: &Path) -> io::Result<Listing> {
    let mut listing = Listing { dirs: Vec::new(), files: Vec::new() };
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let Ok(kind) = entry.file_type() else {
            listing.files.push(name);
            continue;
        };
        if kind.is_symlink() {
            if fs::metadata(entry.path()).is_ok_and(|target| target.is_dir()) {
                listing.dirs.push((name, true));
            } else {
                listing.files.push(name);
            }
        } else if kind.is_dir() {
            listing.dirs.push((name, false));
        } else {
            listing.files.push(name);
        }
    }
    Ok(listing)
}

/// Walks `root` (after [`expand_home`]) and hands `visit` each indexable file, counting what it
/// skipped into `stats`. An unreadable subtree is counted and passed over, never fatal.
pub fn walk(
    root: &Path,
    policy: &WalkPolicy,
    options: &WalkOptions,
    stats: &mut WalkStats,
    mut visit: impl FnMut(Candidate),
) -> Walked {
    walk_while(root, policy, options, stats, |candidate| {
        visit(candidate);
        ControlFlow::Continue(())
    })
}

/// [`walk`], which `visit` may stop, as breaking out of Python's walk generator does: the files after
/// the one it stops on are neither visited nor counted.
///
/// With a scope policy (`options.scope`), each folder is asked about before it is entered and each
/// file before it is yielded, with the walker's own rule as the default; the run's caller checks
/// [`Scope::failure`] afterwards.
pub fn walk_while(
    root: &Path,
    policy: &WalkPolicy,
    options: &WalkOptions,
    stats: &mut WalkStats,
    mut visit: impl FnMut(Candidate) -> ControlFlow<()>,
) -> Walked {
    let root = expand_home(root);
    if is_inside_git_dir(&root) {
        return Walked::InsideGitDir;
    }
    let builtin = options.scope.is_builtin();
    // Each folder with whether a folder above it was included over a path rule, which lifts those
    // rules below it.
    let mut stack = vec![(root.clone(), false)];
    while let Some((current, lifted)) = stack.pop() {
        let Ok(listing) = list(&current) else {
            stats.unreadable += 1;
            continue;
        };
        stats.dirs += 1;
        let dirnames: Vec<String> = listing.dirs.iter().map(|(name, _)| name.clone()).collect();

        if is_git_dir(&dirnames, &listing.files) || (builtin && is_dependency_dir(&current, &root, policy)) {
            stats.skipped_excluded_dir += 1;
            continue;
        }
        let relative = relative_posix(&current, &root).unwrap_or_default();

        let mut kept: Vec<(String, bool, bool)> = Vec::new();
        for (name, symlink) in listing.dirs {
            if builtin {
                if policy.exclude_dirs.contains(&name) || is_hidden(&name) {
                    stats.skipped_excluded_dir += 1;
                } else if is_diagnostic_dir(&name, policy) {
                    stats.skipped_diagnostic += 1;
                } else {
                    kept.push((name, symlink, false));
                }
                continue;
            }
            let path = if relative == "." { name.clone() } else { format!("{relative}/{name}") };
            if let Some(lifts) =
                admit_dir(&path, &name, policy, &options.exclude_prefixes, lifted, &options.scope, stats)
            {
                kept.push((name, symlink, lifted || lifts));
            }
        }

        if builtin && !options.exclude_prefixes.is_empty() {
            let relative = relative_posix(&current, &root).map(|relative| relative + "/").unwrap_or_default();
            if !relative.is_empty()
                && options.exclude_prefixes.iter().any(|prefix| relative.starts_with(prefix.as_str()))
            {
                continue;
            }
        }

        for name in &listing.files {
            stats.files_seen += 1;
            if let Some(candidate) = consider(&current, &relative, name, policy, options, stats) {
                stats.yielded += 1;
                if visit(candidate).is_break() {
                    return Walked::Stopped;
                }
            }
        }

        // Descend in listing order: the stack pops the last pushed first.
        for (name, symlink, lifted) in kept.into_iter().rev() {
            if !symlink {
                stack.push((current.join(name), lifted));
            }
        }
    }
    Walked::Walked
}

/// Why the walker's own rules would not enter the folder `name` at `path` below the root (`lifted`:
/// a folder above it was included over a path rule, so those no longer apply).
pub(crate) fn dir_skip(name: &str, path: &str, policy: &WalkPolicy, prefixes: &[String], lifted: bool) -> Option<Skip> {
    if policy.exclude_dirs.contains(name) {
        Some(Skip::ExcludedDir)
    } else if is_hidden(name) {
        Some(Skip::Hidden)
    } else if is_diagnostic_dir(name, policy) {
        Some(Skip::Diagnostic)
    } else if lifted {
        None
    } else if is_dependency_path(&format!("/{path}/"), policy) {
        Some(Skip::Dependency)
    } else if prefixes.iter().any(|prefix| format!("{path}/").starts_with(prefix.as_str())) {
        Some(Skip::ExcludedPrefix)
    } else {
        None
    }
}

/// Whether the scope policy lets the walk into the folder `name` at `path` below the root, counting
/// it into `stats` when not; Some says whether entering it lifts the path rules below it. A git
/// directory is never entered, whatever the policy says.
pub(crate) fn admit_dir(
    path: &str,
    name: &str,
    policy: &WalkPolicy,
    prefixes: &[String],
    lifted: bool,
    scope: &Scope,
    stats: &mut WalkStats,
) -> Option<bool> {
    if name.eq_ignore_ascii_case(".git") {
        stats.skipped_excluded_dir += 1;
        return None;
    }
    let skip = dir_skip(name, path, policy, prefixes, lifted);
    if scope.decide(&Item::directory(path, skip)).included {
        return Some(skip.is_some_and(Skip::by_path));
    }
    match skip {
        Some(Skip::Diagnostic) => stats.skipped_diagnostic += 1,
        Some(_) => stats.skipped_excluded_dir += 1,
        None => stats.skipped_policy += 1,
    }
    None
}

/// Whether every folder of `parent` (below the root, `/` between folders, "" or "." for the root
/// itself) would be entered by the walk, counting the first one it would not into `stats`: what the
/// sources that list files rather than walk folders (Spotlight, the cloud sources) ask of each file.
pub(crate) fn admits_folders(
    parent: &str,
    policy: &WalkPolicy,
    prefixes: &[String],
    scope: &Scope,
    stats: &mut WalkStats,
) -> bool {
    let parts: Vec<&str> = parent.split('/').filter(|part| !part.is_empty() && *part != ".").collect();
    let mut lifted = false;
    for (index, name) in parts.iter().enumerate() {
        let path = parts[..=index].join("/");
        match admit_dir(&path, name, policy, prefixes, lifted, scope, stats) {
            Some(lifts) => lifted |= lifts,
            None => return false,
        }
    }
    true
}

/// Whether a file named `name` at `path` below the root is one the walk yields, the scope policy
/// asked when there is one: the hard rules first (no reader, empty, too large), which no policy
/// overrides, then the walker's rules as the policy's default. `stat` gives its size and mtime, and is
/// only called once the hard rules on the name have passed; None: it cannot be read.
pub(crate) fn admit_file(
    path: &str,
    name: &str,
    policy: &WalkPolicy,
    include_code: bool,
    scope: &Scope,
    stats: &mut WalkStats,
    stat: impl FnOnce() -> Option<(u64, f64, bool)>,
) -> Option<(u64, f64, bool)> {
    let code = is_code_path(name, policy);
    let skip = if is_hidden(name) {
        Some(Skip::Hidden)
    } else if is_diagnostic_file(name, policy) {
        Some(Skip::Diagnostic)
    } else if !include_code && code {
        Some(Skip::Code)
    } else {
        None
    };
    if scope.is_builtin() {
        match skip {
            Some(Skip::Hidden) => return None,
            Some(Skip::Diagnostic) => {
                stats.skipped_diagnostic += 1;
                return None;
            }
            _ => {}
        }
    }
    if !is_indexable(name, policy) {
        stats.skipped_extension += 1;
        return None;
    }
    if scope.is_builtin() && skip == Some(Skip::Code) {
        stats.skipped_code += 1;
        return None;
    }
    let Some((size, mtime, placeholder)) = stat() else {
        stats.unreadable += 1;
        return None;
    };
    if placeholder {
        stats.placeholders += 1;
    } else if size == 0 {
        return None;
    } else if size > policy.max_file_bytes {
        stats.skipped_too_large += 1;
        return None;
    }
    if scope.decide(&Item::file(path, size, mtime, code, skip)).included {
        return Some((size, mtime, placeholder));
    }
    match skip {
        Some(Skip::Hidden) => {}
        Some(Skip::Diagnostic) => stats.skipped_diagnostic += 1,
        Some(Skip::Code) => stats.skipped_code += 1,
        _ => stats.skipped_policy += 1,
    }
    None
}

/// One question of a [`trace`].
#[derive(Clone, Debug, PartialEq)]
pub struct TraceStep {
    /// Below the root, `/` between folders.
    pub path: String,
    pub stage: Stage,
    pub verdict: Verdict,
    /// Why the walker's own rules leave it out; None: they take it.
    pub skip: Option<Skip>,
}

/// The questions a walk asks on its way to one folder or file, for an editor's Test panel.
#[derive(Clone, Debug, PartialEq)]
pub struct Trace {
    /// Each folder from the root down, then the item; it stops at the first one left out.
    pub steps: Vec<TraceStep>,
    /// A rule no policy overrides that keeps the item out, when one does.
    pub never: Option<String>,
    /// The policy's input for the last step asked.
    pub input: serde_json::Value,
}

impl Trace {
    /// Whether the walk would take the item in.
    pub fn included(&self) -> bool {
        self.never.is_none() && self.steps.last().is_some_and(|step| step.verdict.included)
    }
}

/// The questions the walk would ask on its way to `path` (below the root, `/` between folders) of a
/// `stage`, `size` bytes for a file, with `scope`'s answers, as [`walk_while`] asks them.
///
/// # Errors
///
/// The policy cannot decide one of them.
pub fn trace(
    path: &str,
    stage: Stage,
    size: u64,
    policy: &WalkPolicy,
    options: &WalkOptions,
) -> Result<Trace, crate::scope::ScopeError> {
    let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty() && *part != ".").collect();
    let folders = if stage == Stage::File { parts.len().saturating_sub(1) } else { parts.len() };
    let scope = &options.scope;
    let mut trace = Trace { steps: Vec::new(), never: None, input: serde_json::Value::Null };
    let mut lifted = false;
    for index in 0..folders {
        let (name, at) = (parts[index], parts[..=index].join("/"));
        if name.eq_ignore_ascii_case(".git") {
            trace.never = Some("it is in a git directory".to_owned());
            return Ok(trace);
        }
        let skip = dir_skip(name, &at, policy, &options.exclude_prefixes, lifted);
        let item = Item::directory(&at, skip);
        let verdict = scope.try_decide(&item)?;
        trace.input = crate::scope::input(scope.source(), &item);
        let included = verdict.included;
        trace.steps.push(TraceStep { path: at, stage: Stage::Directory, verdict, skip });
        if !included {
            return Ok(trace);
        }
        lifted |= skip.is_some_and(Skip::by_path);
    }
    if stage == Stage::Directory {
        return Ok(trace);
    }
    let Some(name) = parts.last() else {
        trace.never = Some("no file named".to_owned());
        return Ok(trace);
    };
    if !is_indexable(name, policy) {
        trace.never = Some("no reader opens a file of its kind".to_owned());
    } else if size == 0 {
        trace.never = Some("it is empty".to_owned());
    } else if size > policy.max_file_bytes {
        trace.never = Some(format!("it is larger than {} bytes", policy.max_file_bytes));
    }
    let code = is_code_path(name, policy);
    let skip = if is_hidden(name) {
        Some(Skip::Hidden)
    } else if is_diagnostic_file(name, policy) {
        Some(Skip::Diagnostic)
    } else if !options.include_code && code {
        Some(Skip::Code)
    } else {
        None
    };
    let at = parts.join("/");
    let item = Item::file(&at, size, 0.0, code, skip);
    let verdict = scope.try_decide(&item)?;
    trace.input = crate::scope::input(scope.source(), &item);
    trace.steps.push(TraceStep { path: at, stage: Stage::File, verdict, skip });
    Ok(trace)
}

/// The candidate for the file `name` in `dir` (at `relative` below the root, "." for the root itself),
/// when the walk yields it.
pub(crate) fn consider(
    dir: &Path,
    relative: &str,
    name: &str,
    policy: &WalkPolicy,
    options: &WalkOptions,
    stats: &mut WalkStats,
) -> Option<Candidate> {
    let path = dir.join(name);
    let at = if relative == "." || relative.is_empty() { name.to_owned() } else { format!("{relative}/{name}") };
    let (size, mtime, placeholder) =
        admit_file(&at, name, policy, options.include_code, &options.scope, stats, || {
            let metadata = fs::metadata(&path).ok()?;
            Some((metadata.len(), file_mtime(&metadata), is_placeholder(&path, &metadata)))
        })?;
    Some(Candidate { path, size, mtime, placeholder })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Tree(PathBuf);

    impl Tree {
        fn new(name: &str) -> Self {
            let root = std::env::temp_dir().join(format!("garage-ingest-walk-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(&root).unwrap();
            Self(root)
        }

        fn file(&self, relative: &str, bytes: &[u8]) {
            let path = self.0.join(relative);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, bytes).unwrap();
        }
    }

    impl Drop for Tree {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn names(tree: &Tree, options: &WalkOptions) -> (Vec<String>, WalkStats) {
        let mut stats = WalkStats::default();
        let mut found = Vec::new();
        walk(&tree.0, &WalkPolicy::default(), options, &mut stats, |candidate| {
            found.push(relative_posix(&candidate.path, &tree.0).unwrap());
        });
        found.sort();
        (found, stats)
    }

    #[test]
    fn suffix_and_stem_follow_python() {
        assert_eq!(suffix("a.tar.gz"), ".gz");
        assert_eq!(suffix("foo."), ".");
        assert_eq!(suffix("..x"), "");
        assert_eq!(suffix(".bashrc"), "");
        assert_eq!(suffix("Makefile"), "");
        assert_eq!(stem("a.tar.gz"), "a.tar");
        assert_eq!(stem(".bashrc"), ".bashrc");
        assert_eq!(stem("README.md"), "README");
    }

    #[test]
    fn prunes_excluded_hidden_diagnostic_and_git_dirs() {
        let tree = Tree::new("prune");
        tree.file("notes/a.md", b"hello");
        tree.file("node_modules/x/readme.md", b"skip");
        tree.file(".hidden/b.md", b"skip");
        tree.file("sysdiagnose_1/c.txt", b"skip");
        tree.file("mirror.git/HEAD", b"ref");
        tree.file("mirror.git/objects/d.txt", b"skip");
        tree.file("mirror.git/refs/e.txt", b"skip");
        tree.file("src/main.py", b"print()");
        tree.file("src/README", b"docs");
        tree.file("empty.md", b"");
        tree.file("ps.txt", b"diagnostic");
        tree.file("photo.raw", b"unknown");
        let (found, stats) = names(&tree, &WalkOptions::default());
        assert_eq!(found, ["notes/a.md"]);
        assert_eq!(stats.skipped_excluded_dir, 3);
        assert_eq!(stats.skipped_diagnostic, 2);
        assert_eq!(stats.skipped_code, 1);
        assert_eq!(stats.skipped_extension, 2);

        let (found, _) = names(&tree, &WalkOptions { include_code: true, ..WalkOptions::default() });
        assert_eq!(found, ["notes/a.md", "src/main.py"]);
        let (found, _) = names(
            &tree,
            &WalkOptions { include_code: false, exclude_prefixes: vec!["notes/".to_owned()], ..WalkOptions::default() },
        );
        assert!(found.is_empty());
    }

    const SCOPE: &str = r#"package garage.ingest

exclude contains "no-secrets" if glob.match("**/secrets/**", ["/"], input.path)

exclude contains "no-secrets" if {
	input.stage == "directory"
	input.name == "secrets"
}

include contains "build" if {
	input.stage == "directory"
	input.name == "build"
}

include contains "vendored-docs" if {
	input.stage == "directory"
	input.default.reason == "excluded_prefix"
}

include contains "scripts" if {
	input.stage == "file"
	input.extension == ".py"
	startswith(input.path, "tools/")
}
"#;

    fn scope(rego: &str) -> Scope {
        let module = crate::scope::ScopeModule { name: "scope".into(), rego: rego.into() };
        Scope::new(&[module], crate::scope::ScopeSource::default()).unwrap()
    }

    #[test]
    fn a_scope_policy_includes_and_excludes_folders_and_files() {
        let tree = Tree::new("scope");
        tree.file("notes/a.md", b"hello");
        tree.file("notes/secrets/key.md", b"secret");
        tree.file("secrets/b.md", b"secret");
        tree.file("build/report.md", b"built");
        tree.file("build/.cache/c.md", b"hidden below an included folder");
        tree.file("tools/run.py", b"print()");
        tree.file("src/main.py", b"print()");
        tree.file("Library/x/doc.md", b"under an excluded prefix");
        tree.file(".git/info/d.md", b"never");
        let options = WalkOptions {
            exclude_prefixes: vec!["Library/".to_owned()],
            scope: scope(SCOPE),
            ..WalkOptions::default()
        };
        let (found, stats) = names(&tree, &options);
        assert_eq!(found, ["Library/x/doc.md", "build/report.md", "notes/a.md", "tools/run.py"]);
        // secrets/ and notes/secrets/, which the walker would have entered.
        assert_eq!(stats.skipped_policy, 2);
        assert_eq!(stats.skipped_code, 1);
        assert!(options.scope.failure().is_none());

        // The scan counts what the walk takes.
        let policy = WalkPolicy::default();
        let scan_options = crate::scanner::ScanOptions {
            include_code: false,
            policy: &policy,
            read_git: false,
            spotlight: None,
            scope: &options.scope,
        };
        let scanned = crate::scanner::scan_filesystem(
            &tree.0,
            "s",
            &scan_options,
            &options.exclude_prefixes,
            &mut crate::scanner::Ticker::new(None),
        );
        assert_eq!(scanned.item_count, 4);

        // And the folder test the listing sources make, for a file in each folder.
        let mut stats = WalkStats::default();
        let admitted = |parent: &str, stats: &mut WalkStats| {
            admits_folders(parent, &policy, &options.exclude_prefixes, &options.scope, stats)
        };
        assert!(admitted("build", &mut stats));
        assert!(admitted("Library/x", &mut stats));
        assert!(!admitted("notes/secrets", &mut stats));
        assert!(!admitted("build/.cache", &mut stats));
        assert!(!admitted("a/.git/objects", &mut stats));
    }

    #[test]
    fn a_trace_asks_what_the_walk_asks() {
        let options = WalkOptions { scope: scope(SCOPE), ..WalkOptions::default() };
        let policy = WalkPolicy::default();
        let traced = trace("notes/secrets/key.md", Stage::File, 5, &policy, &options).unwrap();
        assert!(!traced.included());
        assert_eq!(traced.steps.len(), 2);
        assert_eq!(traced.steps[1].verdict.by, ["no-secrets"]);
        let traced = trace("build/report.md", Stage::File, 5, &policy, &options).unwrap();
        assert!(traced.included());
        assert_eq!(traced.steps[0].skip, Some(Skip::ExcludedDir));
        assert_eq!(traced.steps[0].verdict.by, ["build"]);
        assert_eq!(traced.input["path"], "build/report.md");
        let traced = trace("notes/photo.raw", Stage::File, 5, &policy, &options).unwrap();
        assert!(!traced.included());
        assert!(traced.never.unwrap().contains("no reader"));
    }

    #[test]
    fn with_no_scope_policy_the_walk_is_unchanged() {
        let tree = Tree::new("noscope");
        tree.file("build/report.md", b"built");
        tree.file("notes/a.md", b"hello");
        let (found, stats) = names(
            &tree,
            &WalkOptions {
                scope: scope("package garage.tools\n\ndeny contains \"x\" if false\n"),
                ..WalkOptions::default()
            },
        );
        assert_eq!(found, ["notes/a.md"]);
        assert_eq!(stats.skipped_policy, 0);
        assert_eq!(stats.skipped_excluded_dir, 1);
    }

    #[test]
    fn a_root_inside_git_is_not_walked() {
        let tree = Tree::new("git");
        tree.file(".git/info/a.md", b"x");
        let mut stats = WalkStats::default();
        let walked = walk(&tree.0.join(".git"), &WalkPolicy::default(), &WalkOptions::default(), &mut stats, |_| {});
        assert_eq!(walked, Walked::InsideGitDir);
        assert_eq!(stats, WalkStats::default());
    }

    #[test]
    fn root_problems_are_told_apart() {
        let tree = Tree::new("problem");
        let missing = tree.0.join("missing");
        assert_eq!(root_problem(&missing), Some(format!("path does not exist: {}", missing.display())));
        assert_eq!(root_problem(&tree.0), None);
    }
}
