---
layout: default
title: Inclusion and exclusion rules in Rego
description: The access policies' engine also decides what each source indexes. A Rego module in package garage.ingest adds names to include or exclude; every run asks it about each folder before entering it and each file before reading it, with the walker's own rule as the default, and the Access page's Test panel shows which rule decided a path.
date: 2026-12-13
status: Active (the engine, the walk, the scan, Spotlight and the cloud sources, TestIngestScope, garage access test-path and the Access page's path test are in review)
status_kind: active
---

# Inclusion and exclusion rules in Rego

Rick (2026-12-13), among the remaining projects: "Rego policy editor generally, this can also work for
inclusion and exclusion rules". The [access policies](access-policies.md) decide what a caller may
*read*; the same engine, the same stored modules and the same editor now decide what a source
*indexes*.

## What decides

The walker's rules (`garage-ingest`'s `WalkPolicy`: excluded folder names, hidden names, diagnostic
bundles, package caches, a Dropbox's application folders, code in a source that leaves code out) stay the
default. A stored module in package `garage.ingest` changes it by adding a name to one of two sets:

```rego
package garage.ingest

# Never index anything under a folder called secrets, in any source.
exclude contains "no-secrets" if glob.match("**/secrets/**", ["/"], input.path)

# Index the notes source's build folders, which the walker skips by name.
include contains "build-notes" if {
	input.stage == "directory"
	input.source.slug == "notes"
	input.name == "build"
}

# Take Markdown dotfiles too.
include contains "dot-markdown" if {
	input.stage == "file"
	input.default.reason == "hidden"
	input.extension == ".md"
}
```

The built-in module `policy/scope.rego` (package `garage.ingest.scope`, which no stored module may take)
owns `data.garage.ingest.scope.decision`, `{"included": bool, "by": [names]}`:

1. any exclusion matches: left out, `by` the exclusions;
2. else any inclusion matches: taken in, `by` the inclusions;
3. else the walker's rule (`input.default.included`).

`include` and `exclude` must be sets of names. Anything else leaves the decision undefined, which a
Check refuses and a run fails on.

## When it is asked

Each run asks once per folder, before entering it, and once per file, before reading it:

- **The walk** (filesystem and git sources) and **the scan** before it, so a scan counts what the run will
  take.
- **Spotlight** sources, whose files come from the index: each file's folders are asked about, then the
  file.
- **The cloud sources** (Dropbox, OneDrive, Google Drive, Outlook, Gmail), through the one `keep` they
  share: the folders of each listed path, cached per folder, then the item.

A folder that is left out is not entered, so nothing below it is asked about. A folder included over a
rule about where it is (a package cache, one of the source's excluded prefixes) lifts that rule for
everything below it; a rule about a name (`build`, a hidden name) still applies to each folder below.

Messages (`sqlite`) and AI session sources are read thread by thread, not file by file, and are not asked
yet.

Some things are never asked about, whatever a policy says: a file no reader opens, an empty one, one over
`max_file_bytes`, and anything in a git directory.

## Input

| Field | |
| --- | --- |
| `stage` | `"directory"` or `"file"` |
| `source` | `{slug, kind, root, include_code}` |
| `path` | below the source's root, `/` between folders: `"notes/build/plan.md"` |
| `name` | the last part of `path` |
| `hidden` | whether `name` starts with `.` |
| `default` | `{"included": bool, "reason": ...}`: `excluded_dir`, `hidden`, `diagnostic`, `dependency`, `excluded_prefix`, `code`, or `""` |
| `extension` | files only: lowercase, with its dot, or `""` |
| `size`, `mtime` | files only (a cloud listing has no mtime: 0) |
| `code` | files only: whether the file reads as code |

The policy sees the source and the path, never a file's contents: whether to open a file is decided
before it is opened.

## What a change does

A module is saved with the access policies (the `access_policies` table, `PutAccessPolicy`,
`garage access policies put`, the Access page), compiled first with the access engine and then, on its
own, as the ingest will compile it: a module that would fail every run is refused with regorus's message.

`BeginIngestSession` hands each run the enabled modules in the package (`scope_policies`); `Scan` reads
them the same way. With none, nothing is evaluated and the walk runs exactly as before.

A file a policy now leaves out is not seen by the next run, so the reconcile after it (the Sources page's
Reconcile, `garage reconcile`) removes its document, as for a file that was deleted. A file a policy now
takes in is indexed by the next run.

## Failing closed

- A stored module that does not compile fails the run before anything is walked.
- An evaluation that fails during a walk (a runtime error, the 100 ms limit) leaves that folder or file
  out, notes the error on the run and marks it incomplete, so the reconcile after it removes nothing on
  its account.

## Testing a path

`TestIngestScope` (a source, a path, a stage, an optional draft) answers the questions the walk would ask
on its way to the path: each folder from the root down, then the item, with the rule that decided each
and the walker's own reason, the stored modules that took part, a rule no policy overrides when one keeps
the file out, and the policy's input for the last step. It reads nothing and writes nothing.

- `garage access test-path SOURCE PATH [--directory] [--code] [--draft NAME=FILE] [--input]`
- The Access page's Test panel: "A Source's Files", beside "A Caller's Reads", tries the editor's text as
  it stands. New Policy offers a scope template beside the access one.

## Where it lives

- `rust/garage-ingest/src/scope.rs` and `policy/scope.rego`: the engine (regorus), the input and the
  decision. `walk.rs` asks it (`admit_dir`, `admit_file`, `admits_folders`, `trace`).
- `rust/garage-service`'s `access_ops.rs`: `scope_policies`, the check on save, `TestIngestScope`.
- `proto/garage.proto`: `BeginIngestSessionResponse.scope_policies`, `TestIngestScope`.
- `rust/garage-cli`'s `garage access test-path`.
- The Mac app's Access page; `GarageAccessBackend.testPath` in `GarageAppExtensionKit` (a default that
  throws, so an extension's backend need not answer it).

## Not yet

- Messages threads and AI sessions (by participant, by date) and a document stage after extraction (by
  class, author or title), which would let a rule keep a sender's mail out.
- A visual editor for scope rules in garage-enterprise's Access tab.
- The Windows app has no Access page.
