//! Inclusion and exclusion rules in Rego (`docs/plans/ingest-scope.md`): which folders and files a
//! source takes into the corpus.
//!
//! The walker's own rules ([`crate::policy::WalkPolicy`]) decide by default. A stored Rego module in
//! package `garage.ingest`, saved and edited beside the access policies (the same table, the Access
//! page's editor, `garage access`), adds names to `exclude`, to keep what it matches out, or to
//! `include`, to take in what the walker leaves out by default. The built-in module
//! (`policy/scope.rego`, package `garage.ingest.scope`) owns the decision: an exclusion always wins,
//! then an inclusion, then the walker's rule.
//!
//! The walk asks once per folder before entering it and once per file before yielding it; the scan,
//! Spotlight and the cloud sources ask the same questions, so a scan counts what a run will take. With
//! no stored module in the package nothing is evaluated: the walker's rules decide alone, as before.
//!
//! Some things are never asked about: a file no reader opens, an empty one, one over the size limit,
//! and anything in a git directory. A file the policy turns away is not seen by the run, so the
//! reconcile after a complete run removes its document, as for a file that was deleted.
//!
//! The policy fails closed. A module that does not compile, or that defines `include` or `exclude` as
//! something other than a set, fails [`Scope::new`], and so the run, before anything is walked. An
//! evaluation that fails during the walk leaves that folder or file out and is remembered
//! ([`Scope::failure`]): the run is then not complete, so nothing is reconciled away on its account.

use std::collections::HashMap;
use std::num::NonZeroU32;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use regorus::Engine;
use regorus::utils::limits::ExecutionTimerConfig;
use serde_json::{Value, json};

/// The built-in module, which owns the decision.
pub const BUILTIN: &str = include_str!("../policy/scope.rego");
/// The package stored modules add `include` and `exclude` to.
pub const PACKAGE: &str = "data.garage.ingest";
/// The built-in module's package, which no stored module may take.
const BUILTIN_PACKAGE: &str = "data.garage.ingest.scope";
/// The rule the walk reads.
pub const ENTRY_POINT: &str = "data.garage.ingest.scope.decision";

/// How long one decision may take: it is asked once per file, so a policy has to be quick.
const TIME_LIMIT: Duration = Duration::from_millis(100);
const CHECK_INTERVAL: NonZeroU32 = NonZeroU32::new(64).unwrap();

/// Why a scope policy could not be compiled or could not decide.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScopeError(pub String);

impl std::fmt::Display for ScopeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ScopeError {}

/// A stored Rego module, as GarageService hands it to a run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScopeModule {
    pub name: String,
    pub rego: String,
}

/// The source a run walks, as the policy sees it (`input.source`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScopeSource {
    pub slug: String,
    pub kind: String,
    pub root: String,
    pub include_code: bool,
}

impl ScopeSource {
    fn to_json(&self) -> Value {
        json!({"slug": self.slug, "kind": self.kind, "root": self.root, "include_code": self.include_code})
    }
}

/// What is being asked about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// A folder, before it is entered.
    Directory,
    /// A file, before it is read.
    File,
}

impl Stage {
    /// The name the policy sees (`input.stage`).
    pub fn name(self) -> &'static str {
        match self {
            Self::Directory => "directory",
            Self::File => "file",
        }
    }
}

/// Why the walker's own rules leave something out (`input.default.reason`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Skip {
    /// A folder name in `exclude_dirs` (`build`, `node_modules`, ...).
    ExcludedDir,
    /// A name starting with `.`.
    Hidden,
    /// A diagnostic bundle or machine output by name.
    Diagnostic,
    /// A package manager's cache, by a fragment of its path.
    Dependency,
    /// One of the source's excluded prefixes (Dropbox's `Library/`, ...).
    ExcludedPrefix,
    /// Code, in a source that leaves code out.
    Code,
}

impl Skip {
    /// The name the policy sees.
    pub fn name(self) -> &'static str {
        match self {
            Self::ExcludedDir => "excluded_dir",
            Self::Hidden => "hidden",
            Self::Diagnostic => "diagnostic",
            Self::Dependency => "dependency",
            Self::ExcludedPrefix => "excluded_prefix",
            Self::Code => "code",
        }
    }

    /// The reason from its name; None for "" or an unknown one.
    pub fn parse(name: &str) -> Option<Self> {
        [Self::ExcludedDir, Self::Hidden, Self::Diagnostic, Self::Dependency, Self::ExcludedPrefix, Self::Code]
            .into_iter()
            .find(|skip| skip.name() == name)
    }

    /// Whether the rule is about where the folder is rather than what it is called: one an included
    /// folder lifts for everything below it.
    pub fn by_path(self) -> bool {
        matches!(self, Self::Dependency | Self::ExcludedPrefix)
    }
}

/// One folder or file, as the policy is asked about it.
#[derive(Clone, Debug, PartialEq)]
pub struct Item<'a> {
    pub stage: Stage,
    /// Below the source's root, with `/` between folders.
    pub path: &'a str,
    pub name: &'a str,
    pub size: Option<u64>,
    pub mtime: Option<f64>,
    /// Whether the file reads as code.
    pub code: bool,
    /// Why the walker's rules leave it out; None: they take it.
    pub skip: Option<Skip>,
}

impl<'a> Item<'a> {
    /// A folder at `path` below the root.
    pub fn directory(path: &'a str, skip: Option<Skip>) -> Self {
        let name = path.rsplit('/').next().unwrap_or(path);
        Self { stage: Stage::Directory, path, name, size: None, mtime: None, code: false, skip }
    }

    /// A file at `path` below the root.
    pub fn file(path: &'a str, size: u64, mtime: f64, code: bool, skip: Option<Skip>) -> Self {
        let name = path.rsplit('/').next().unwrap_or(path);
        Self { stage: Stage::File, path, name, size: Some(size), mtime: Some(mtime), code, skip }
    }
}

/// The policy's answer about one item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verdict {
    pub included: bool,
    /// The exclusions that matched, else the inclusions that did; empty: the walker's rules decided.
    pub by: Vec<String>,
}

/// The policy's input for `item` of `source`.
pub fn input(source: &ScopeSource, item: &Item<'_>) -> Value {
    let mut value = json!({
        "stage": item.stage.name(),
        "source": source.to_json(),
        "path": item.path,
        "name": item.name,
        "hidden": item.name.starts_with('.'),
        "default": {"included": item.skip.is_none(), "reason": item.skip.map_or("", Skip::name)},
    });
    if item.stage == Stage::File {
        value["extension"] = json!(crate::walk::suffix(item.name).to_lowercase());
        value["size"] = json!(item.size.unwrap_or(0));
        value["mtime"] = json!(item.mtime.unwrap_or(0.0));
        value["code"] = json!(item.code);
    }
    value
}

/// The modules of `modules` that add to the scope's package (`garage.ingest` or a package below it),
/// with the reason one is refused: it does not parse, or it takes the built-in's package.
///
/// # Errors
///
/// A module that does not parse, or one in the built-in's package.
pub fn scope_modules(modules: &[ScopeModule]) -> Result<Vec<ScopeModule>, ScopeError> {
    let mut kept = Vec::new();
    for module in modules {
        let package = Engine::new()
            .add_policy(format!("{}.rego", module.name), module.rego.clone())
            .map_err(|e| ScopeError(format!("policy {}: {e}", module.name)))?;
        if package == BUILTIN_PACKAGE || package.starts_with(&format!("{BUILTIN_PACKAGE}.")) {
            return Err(ScopeError(format!(
                "policy {}: {package} is the built-in scope policy's package",
                module.name
            )));
        }
        if package == PACKAGE || package.starts_with(&format!("{PACKAGE}.")) {
            kept.push(module.clone());
        }
    }
    Ok(kept)
}

/// The compiled scope policy of a run. The default is the walker's rules alone, with nothing to
/// evaluate. Clones share one engine.
#[derive(Clone, Default)]
pub struct Scope {
    inner: Option<Arc<Inner>>,
    source: ScopeSource,
}

struct Inner {
    modules: Vec<String>,
    engine: Mutex<Engine>,
    /// Folder verdicts by path: the cloud sources ask about each file's folders again.
    folders: Mutex<HashMap<(String, Option<Skip>), Verdict>>,
    failure: Mutex<Option<String>>,
}

/// Two scopes are equal when they hold the same stored modules for the same source.
impl PartialEq for Scope {
    fn eq(&self, other: &Self) -> bool {
        self.policies() == other.policies() && self.source == other.source
    }
}

impl Eq for Scope {}

impl std::fmt::Debug for Scope {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Scope")
            .field("policies", &self.policies())
            .field("source", &self.source)
            .finish_non_exhaustive()
    }
}

impl Scope {
    /// The walker's rules alone, for `source`.
    pub fn builtin(source: ScopeSource) -> Self {
        Self { inner: None, source }
    }

    /// The policy of `modules` (every stored module; those outside package `garage.ingest` are left
    /// out), for `source`. With none in the package, [`Scope::builtin`].
    ///
    /// # Errors
    ///
    /// A module that does not parse or compile, takes the built-in's package, or defines `include` or
    /// `exclude` as something other than a set.
    pub fn new(modules: &[ScopeModule], source: ScopeSource) -> Result<Self, ScopeError> {
        let modules = scope_modules(modules)?;
        if modules.is_empty() {
            return Ok(Self::builtin(source));
        }
        let mut engine = Engine::new();
        engine.set_execution_timer_config(ExecutionTimerConfig { limit: TIME_LIMIT, check_interval: CHECK_INTERVAL });
        engine
            .add_policy("builtin/scope.rego".into(), BUILTIN.into())
            .map_err(|e| ScopeError(format!("the built-in scope policy: {e}")))?;
        for module in &modules {
            engine
                .add_policy(format!("{}.rego", module.name), module.rego.clone())
                .map_err(|e| ScopeError(format!("policy {}: {e}", module.name)))?;
        }
        let scope = Self {
            inner: Some(Arc::new(Inner {
                modules: modules.iter().map(|m| m.name.clone()).collect(),
                engine: Mutex::new(engine),
                folders: Mutex::new(HashMap::new()),
                failure: Mutex::new(None),
            })),
            source,
        };
        // Tried once now, so a module that defines `include` or `exclude` as something other than a set,
        // or that fails on an ordinary file, fails the run before anything is walked.
        scope.try_decide(&Item::file("a folder/a file.md", 1, 0.0, false, None))?;
        scope.try_decide(&Item::directory("a folder", Some(Skip::ExcludedDir)))?;
        Ok(scope)
    }

    /// Whether `modules`, with the built-in, compile into a scope policy that decides: what saving one
    /// of them checks.
    ///
    /// # Errors
    ///
    /// As [`Scope::new`].
    pub fn check(modules: &[ScopeModule]) -> Result<(), ScopeError> {
        Self::new(modules, ScopeSource::default()).map(|_| ())
    }

    /// Whether only the walker's rules decide.
    pub fn is_builtin(&self) -> bool {
        self.inner.is_none()
    }

    /// The stored modules in the policy, by name.
    pub fn policies(&self) -> Vec<String> {
        self.inner.as_ref().map(|inner| inner.modules.clone()).unwrap_or_default()
    }

    /// The source the policy is asked about.
    pub fn source(&self) -> &ScopeSource {
        &self.source
    }

    /// The answer about `item`. With no policy, the walker's rules. An evaluation that fails leaves
    /// the item out and is remembered ([`failure`](Self::failure)).
    pub fn decide(&self, item: &Item<'_>) -> Verdict {
        let Some(inner) = &self.inner else {
            return Verdict { included: item.skip.is_none(), by: Vec::new() };
        };
        let key = (item.stage == Stage::Directory).then(|| (item.path.to_owned(), item.skip));
        if let Some(key) = &key
            && let Some(verdict) = inner.folders.lock().unwrap_or_else(PoisonError::into_inner).get(key)
        {
            return verdict.clone();
        }
        let verdict = match self.try_decide(item) {
            Ok(verdict) => verdict,
            Err(error) => {
                let mut failure = inner.failure.lock().unwrap_or_else(PoisonError::into_inner);
                failure.get_or_insert_with(|| format!("the scope policy, at {}: {error}", item.path));
                Verdict { included: false, by: Vec::new() }
            }
        };
        if let Some(key) = key {
            inner.folders.lock().unwrap_or_else(PoisonError::into_inner).insert(key, verdict.clone());
        }
        verdict
    }

    /// The answer about `item`, or why the policy could not give one.
    ///
    /// # Errors
    ///
    /// The evaluation fails, runs out of time, or leaves the decision undefined or malformed.
    pub fn try_decide(&self, item: &Item<'_>) -> Result<Verdict, ScopeError> {
        let Some(inner) = &self.inner else {
            return Ok(Verdict { included: item.skip.is_none(), by: Vec::new() });
        };
        // Through text, not regorus's From<serde_json::Value>: under Bazel regorus links its own
        // serde_json, a different crate from the one this crate is given.
        let input = regorus::Value::from_json_str(&input(&self.source, item).to_string())
            .map_err(|e| ScopeError(format!("the scope policy's input: {e}")))?;
        let value = {
            let mut engine = inner.engine.lock().unwrap_or_else(PoisonError::into_inner);
            engine.set_input(input);
            engine.eval_rule(ENTRY_POINT.into()).map_err(|e| ScopeError(format!("the scope policy: {e}")))?
        };
        if value == regorus::Value::Undefined {
            return Err(ScopeError(format!(
                "{ENTRY_POINT} is undefined: `include` and `exclude` must be sets of names"
            )));
        }
        let json: Value = serde_json::from_str(
            &value.to_json_str().map_err(|e| ScopeError(format!("the scope policy's decision: {e}")))?,
        )
        .map_err(|e| ScopeError(format!("the scope policy's decision: {e}")))?;
        let shape = || ScopeError(format!("{ENTRY_POINT} is not {{\"included\": bool, \"by\": [names]}}"));
        let included = json.get("included").and_then(Value::as_bool).ok_or_else(shape)?;
        let by = json
            .get("by")
            .and_then(Value::as_array)
            .ok_or_else(shape)?
            .iter()
            .map(|name| match name {
                Value::String(name) => name.clone(),
                other => other.to_string(),
            })
            .collect();
        Ok(Verdict { included, by })
    }

    /// The first evaluation that failed during a walk, which keeps the run from counting as complete.
    pub fn failure(&self) -> Option<String> {
        self.inner.as_ref().and_then(|inner| inner.failure.lock().unwrap_or_else(PoisonError::into_inner).clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn module(name: &str, rego: &str) -> ScopeModule {
        ScopeModule { name: name.into(), rego: rego.into() }
    }

    fn source() -> ScopeSource {
        ScopeSource { slug: "notes".into(), kind: "filesystem".into(), root: "/n".into(), include_code: false }
    }

    const RULES: &str = r#"package garage.ingest

exclude contains "no-secrets" if glob.match("**/secrets/**", ["/"], input.path)

exclude contains "no-drafts" if {
	input.stage == "file"
	startswith(input.name, "draft-")
}

include contains "build-notes" if {
	input.stage == "directory"
	input.name == "build"
	input.source.slug == "notes"
}

include contains "dotfiles" if {
	input.stage == "file"
	input.extension == ".md"
	input.default.reason == "hidden"
}
"#;

    #[test]
    fn with_no_module_in_the_package_the_walker_decides() {
        let other = module("mail", "package garage.access\n\ndecision := {\"boundaries\": []}\n");
        let scope = Scope::new(&[other], source()).unwrap();
        assert!(scope.is_builtin());
        assert!(scope.decide(&Item::file("a.md", 1, 0.0, false, None)).included);
        assert!(!scope.decide(&Item::directory("build", Some(Skip::ExcludedDir))).included);
    }

    #[test]
    fn an_exclusion_wins_then_an_inclusion_then_the_walker() {
        let scope = Scope::new(&[module("scope", RULES)], source()).unwrap();
        assert_eq!(scope.policies(), ["scope"]);
        let decide = |item: &Item<'_>| scope.try_decide(item).unwrap();
        assert_eq!(
            decide(&Item::file("a/secrets/b/plan.md", 1, 0.0, false, None)),
            Verdict { included: false, by: vec!["no-secrets".into()] }
        );
        assert_eq!(
            decide(&Item::directory("build", Some(Skip::ExcludedDir))),
            Verdict { included: true, by: vec!["build-notes".into()] }
        );
        assert!(decide(&Item::file(".plan.md", 1, 0.0, false, Some(Skip::Hidden))).included);
        assert!(!decide(&Item::file(".plan.txt", 1, 0.0, false, Some(Skip::Hidden))).included);
        assert_eq!(decide(&Item::file("notes/draft-x.md", 1, 0.0, false, None)).by, ["no-drafts"]);
        assert_eq!(decide(&Item::file("notes/x.md", 1, 0.0, false, None)), Verdict { included: true, by: vec![] });
        // Both match: the exclusion wins.
        assert!(!decide(&Item::directory("secrets/build", Some(Skip::ExcludedDir))).included);
    }

    #[test]
    fn the_input_names_the_item_and_the_default() {
        let value = input(&source(), &Item::file("docs/Plan.MD", 7, 1.5, false, Some(Skip::Code)));
        assert_eq!(value["path"], "docs/Plan.MD");
        assert_eq!(value["name"], "Plan.MD");
        assert_eq!(value["extension"], ".md");
        assert_eq!(value["default"], json!({"included": false, "reason": "code"}));
        assert_eq!(value["source"]["slug"], "notes");
        let folder = input(&source(), &Item::directory("a/.cache", Some(Skip::Hidden)));
        assert_eq!(folder["hidden"], true);
        assert!(folder.get("size").is_none());
    }

    #[test]
    fn a_malformed_module_fails_closed() {
        // Does not parse.
        assert!(Scope::new(&[module("bad", "package garage.ingest\n\nexclude contains")], source()).is_err());
        // `exclude` is not a set.
        let not_a_set = module("bad", "package garage.ingest\n\nexclude := \"everything\"\n");
        assert!(Scope::check(&[not_a_set]).unwrap_err().0.contains("must be sets"));
        // The built-in's package.
        let taken = module("bad", "package garage.ingest.scope\n\nx := 1\n");
        assert!(Scope::check(&[taken]).unwrap_err().0.contains("built-in"));
    }

    #[test]
    fn a_failed_evaluation_leaves_the_item_out_and_is_remembered() {
        let failing = module(
            "fails",
            "package garage.ingest\n\nexclude contains \"x\" if {\n\tinput.stage == \"file\"\n\tstartswith(input.name, \"boom\")\n\tto_number(\"not a number\") > 0\n}\n",
        );
        let scope = Scope::new(&[failing], source()).unwrap();
        assert!(scope.failure().is_none());
        assert!(!scope.decide(&Item::file("boom.md", 1, 0.0, false, None)).included);
        assert!(scope.failure().unwrap().contains("boom.md"));
    }

    #[test]
    fn skips_round_trip_by_name() {
        for skip in
            [Skip::ExcludedDir, Skip::Hidden, Skip::Diagnostic, Skip::Dependency, Skip::ExcludedPrefix, Skip::Code]
        {
            assert_eq!(Skip::parse(skip.name()), Some(skip));
        }
        assert_eq!(Skip::parse(""), None);
    }
}
