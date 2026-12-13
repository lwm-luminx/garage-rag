# Which folders and files a source takes into the corpus (docs/plans/ingest-scope.md): the walker's own
# rules, to which stored policies add inclusions and exclusions. The same engine and the same stored
# modules as the access policies (rust/garage-access-rego), asked by the ingest instead of by a read.
#
# The entry point is data.garage.ingest.scope.decision, and this module owns it. A stored module in
# package garage.ingest adds a name to `exclude` to keep what it matches out of the corpus, or to
# `include` to take in what the walker leaves out by default (a `build` folder, a hidden one, code in a
# source that leaves code out):
#
#     package garage.ingest
#
#     exclude contains "no-secrets" if glob.match("**/secrets/**", ["/"], input.path)
#
#     include contains "build-notes" if {
#         input.stage == "directory"
#         input.source.slug == "notes"
#         input.name == "build"
#     }
#
# An exclusion always wins over an inclusion. A folder that is excluded is not entered, so nothing
# below it is asked about. A folder included over a path rule of the walker's (a package cache, one of
# the source's excluded prefixes) lifts that rule for everything below it.
#
# Some things are never asked about, whatever a policy says: a file no reader opens, an empty one, one
# over the size limit, and anything in a git directory.
#
# The input (docs/plans/ingest-scope.md, "Input"):
#
#     stage      "directory" or "file"
#     source     {slug, kind, root, include_code}
#     path       below the source's root, with "/" between folders: "notes/build/plan.md"
#     name       the last part of path
#     extension  lowercase with its dot (".md"), or "" (files only)
#     size       bytes (files only)
#     mtime      seconds since the epoch (files only)
#     code       whether the file reads as code (files only)
#     hidden     whether the name starts with "."
#     default    {"included": bool, "reason": why the walker leaves it out, or ""}
#
# The decision is {"included": bool, "by": [names]}: the names of the exclusions that matched, else of
# the inclusions, else none (the walker's own rules decided).
package garage.ingest.scope

# Three bodies that cannot hold at once, rather than an else chain.
decision := {"included": false, "by": sort(excluded)} if {
	valid
	count(excluded) > 0
}

decision := {"included": true, "by": sort(included)} if {
	valid
	count(excluded) == 0
	count(included) > 0
}

decision := {"included": input.default.included, "by": []} if {
	valid
	count(excluded) == 0
	count(included) == 0
}

excluded contains name if some name in data.garage.ingest.exclude

included contains name if some name in data.garage.ingest.include

# `include` and `exclude` are sets of names, or not defined at all; anything else leaves the decision
# undefined, which fails the run rather than guessing.
# Each named on its own: a reference with a variable key would read all of data.garage.ingest, this
# package included, and so depend on itself.
valid if {
	include_well_formed
	exclude_well_formed
}

include_well_formed if not data.garage.ingest.include

include_well_formed if is_set(data.garage.ingest.include)

exclude_well_formed if not data.garage.ingest.exclude

exclude_well_formed if is_set(data.garage.ingest.exclude)
