---
layout: default
title: Links — the corpus as a memory
description: Garage reads the [[name]] links that notes and assistant memory files already use, keeps each one as a stated edge between documents, resolves it by name when it is read, and returns links and backlinks with every document, so the corpus works as the memory an assistant follows link by link.
date: 2026-12-05
status: Active (phase 1, links, and the memory write path, in review)
status_kind: active
---

# Links — the corpus as a memory

Rick (2026-12-05): Garage should adopt the `[[name]]` convention Claude's cloud memory uses, so it is
more connected to Claude in the cloud. Garage already extracts Markdown and keeps facts as triples,
so a link in an extracted document is the natural way for one extraction to keep its references.
"Then the corpus IS the memory system."

Claude's memory files are Markdown that point at each other with `[[credential-provenance]]`;
Obsidian vaults, Logseq graphs and many people's notes do the same. Structurally such a folder is
already a small Garage corpus. What Garage lacked was the edges: it kept each note's text and chunks,
and the `[[...]]` in them was just text.

## Goals

- **Keep the links an author wrote.** Every `[[name]]`, `[[name#heading]]`, `[[name|label]]` and
  `![[name]]` in a note becomes a row with its span in the text, replaced with the document.
- **Resolve by name, when read.** A link names a document the way a person does (a file name or a
  title), not by an id. It resolves against whatever the corpus holds when it is read, so a link
  written before its target was ingested, to a file that was renamed and re-ingested, or into another
  source, works without re-reading the note. A dangling link stays a link.
- **Follow links over MCP.** `rag_get_document` returns the document's links, each with the documents
  it resolves to, and its backlinks, so an assistant can walk the corpus the way it walks its own
  memory: read a note, follow `[[...]]`, see who points here.
- **An edge in the graph.** The AGE projection gains `LINKS_TO` (Document → Document).
- **Provenance on every edge.** A link records who asserted it: `stated` (the author wrote it),
  `extracted` (a reader or a model found a mention) or `inferred`. Only `stated` is written in phase 1.
- **Addresses across Garages.** `[[garage:<node>/<document>]]` is a link into another Garage; it is
  kept, never resolved locally, so a cloud memory line can point into a Garage and a Garage note can
  point at another node's document.

Not in scope here: writing to the corpus from an assistant (that is [memory.md](memory.md)'s
`rag_remember`; see "The write path" below), extracting mentions with a model, and time or
supersession on edges.

## Phase 1 (this change): links stored at persist, resolved when read

**Schema: `028_document_links.sql`.** `document_links` holds one row per link: `document_id` (`ON
DELETE CASCADE`), `ord`, `kind` (`link` | `embed`), `target` (the name as written, without anchor or
label), `scheme` (`garage` or NULL), `target_key`, `anchor`, `label`, `char_start`/`char_end` (code
points over `documents.content`, as facts are grounded) and `provenance` (`stated` | `extracted` |
`inferred`, default `stated`).

**The key.** `garage_link_key(text)`, an immutable SQL function, is the one definition of a name's
key: the last path segment, a `.md`/`.markdown`/`.mdx`/`.txt` extension dropped, lowercased, runs of
spaces, `_` and `-` made one `-`. `[[Credential Provenance]]`, `[[credential_provenance]]` and
`notes/credential-provenance.md` share `credential-provenance`. A document has two keys, of its
`uri` and of its `title`, each with an expression index, so a Google Drive file (whose URI is a Drive
id) is found by its title and a Markdown file by its name. Being SQL, the key is the same for the
writer, the resolver and the graph.

**Writing.** `PersistDocument` (`gateway::replace_document`) replaces the document's links in the
same transaction as its chunks (`links::store`). The parser (`links::parse`) skips fenced code blocks,
inline code spans and an escaped `\[[`, drops `[[]]` and `[[#heading]]` (a link into the note
itself), and keeps at most 10,000 links per document. Which documents are read for links:

| Class | Read? | Why |
|---|---|---|
| `document` | yes | notes, memory files, exported docs |
| `code` | only `.md`, `.markdown`, `.mdx` | a repository's notes and `CLAUDE.md`; `[[ -f x ]]` in a script or `[[bin]]` in TOML is not a link |
| `communication` | never | a `[[` in a message is not an author linking their notes |

**Resolving.** A link's targets are the documents, other than the linking one, whose either key
equals its `target_key`, best first: the linking document's own source, then a file-name match before
a title match, then the oldest. `rag_get_document` lists up to five per link; the graph takes the
first. Every read goes through the caller's access filter (`document_condition`), so a link never
reveals a document the caller may not see: it simply resolves to fewer documents.

**Reading.** `rag_get_document` gains two fields (and `tools.json`'s output schema with them):

```json
"links": [{"kind": "link", "target": "credential-provenance", "scheme": null, "anchor": null,
           "label": null, "char_start": 4, "char_end": 29, "provenance": "stated",
           "documents": [{"document_id": 812, "location": "~/.claude/memory/credential-provenance.md",
                          "title": "Credential provenance"}]}],
"backlinks": [{"document_id": 77, "location": "~/notes/app-attest.md", "title": "App Attest", "links": 2}]
```

Backlinks are the documents linking to either key of this one, newest first, at most 200.

**Graph.** `graph rebuild` projects `LINKS_TO` from `document_links` to each link's best target, with
`kind`, `anchor`, `label` and `provenance` as properties. The Graph page shows it with no change.

**Tests.** `src/links.rs` holds the parser (anchors, labels, embeds, spans in code points, code skipped,
schemes); `tests/links.rs` holds the key function, the write and replace, resolution to documents
ingested afterwards (by name, by title, own source first), backlinks, and the classes that make none.

## The write path (this change, with phase 1)

Rick decided the first open question on 2026-12-05: Claude may write stated facts into Garage, into a
memory store, with a version check, and what it writes is tagged as stated by Claude. That is
[memory.md](memory.md)'s `rag_remember` design, cut to the part this needs:

- **A memory store is a source** of kind `memory` with root `memory://` (`029_memory.sql`). The
  migration makes one, `default`, created disabled so an ingest of every source passes it by; the
  scanner and `BeginIngestSession` refuse it by name too, since a run would find no files and the
  reconcile after it would delete every memory. Sync and import leave it out of `garage.json`.
- **A memory is a document** of that store (`memory://<uuid>`, extractor `memory`) plus a `memories`
  row: who stated it (`stated_by`, the MCP client's registered name, else `mcp`), tags and a version.
  It is chunked as Markdown and stored through the same `replace_document` as an ingested file, so
  full-text search finds it at once, the backfill embeds it like any chunk, and its `[[links]]` are
  stored with `provenance = 'stated'`. Trust is `reference` (an assistant's statement), `authored` only
  when the caller asks; the class is `document` unless the caller says `communication`, which keeps it
  on the machine under the egress rules.
- **The tools.** `rag_remember` (stores, or returns the existing memory when the same text is already
  in the store), `rag_update_memory` and `rag_forget` (each takes `if_version` and refuses when the
  memory changed since it was read), and `rag_list_memories` (by store, tag or text). They go through
  one GarageService call, `CorpusMemory`, under the caller's access filter like every read.
- **Who may write.** `mcp.writes`: `stdio` (default) lets only a client on the machine write, so a
  hosted assistant through Garage Door or the loopback HTTP server reads but cannot write; `always`
  and `never` are the other answers. The service enforces it twice: the write tools are left out of
  `tools/list`, and `CorpusMemory` refuses a write with `PERMISSION_DENIED`.

## Phase 2: assistant memory as a source

Rick's suggested first step: ingest the memory files as one more source. They are Markdown with links
already, so phase 1 turns them into edges with no new format, and the test is whether memory links
join up with local material (a credential-provenance note and the App Attest code it is about).

- Claude Code keeps its memory on disk (`~/.claude/CLAUDE.md`, `~/.claude/projects/*/memory/*.md`),
  as Codex and Cursor keep theirs; [memory.md](memory.md)'s memory sources rooted on a folder take
  those, with a "Claude memory" preset. Until that lands, a filesystem source on the folder works.
- Claude's cloud memory (claude.ai) is not on the Mac. Two ways in, neither needing Garage to hold a
  claude.ai credential: an export the person saves into a watched folder, or the reverse direction
  below, where cloud memory points into Garage instead of being copied.

## Phase 3: addresses between cloud memory and Garage

"The corpus is the memory, cloud memory is its cache." Cloud memory is always loaded and answers from
a phone with the Mac asleep; Garage is the deep store. A cloud memory line keeps a pointer, and the
content stays local:

- **Address.** `[[garage:<node>/<document>]]`. `<node>` is the Garage's name as Garage Door lists it
  (`list_garages`); `<document>` must outlive a rename and a re-ingest, so it cannot be the database
  id or the path. Phase 3 adds a stable `documents.uid` (a UUID minted on first ingest and kept when
  the same content moves) with the key and the path as aliases, and the parser already keeps the
  scheme so such links are stored now.
- **Resolution.** On demand through Door's `rag_get_document` on that node, which applies the node's
  access policy and privacy level as for any read. Dangling while the node is offline is fine.
- **Provenance in both directions.** A pointer written into cloud memory by Claude is `stated` by
  Claude, not by Rick; when Garage reads such a line back it records the writer.

## Phase 4: extracted links, sidecars and time

- **Extracted mentions.** A LangExtract prompt whose relation class names a document (a `graph`
  block, as relation edges are configured today) writes `extracted` rows, never `stated` ones, so a
  model's guess never carries the authority of what the author wrote.
- **Sidecar annotations.** Links added to a document from outside it (by the person in the app, or
  by an assistant) live in `document_links` with their own provenance and never edit the source file.
- **Time and supersession.** `valid_from`/`valid_to` or a `superseded_by` edge, so a stale note stops
  asserting once a newer one replaces it. This overlaps versioned edges for facts and is designed with
  them.

## Open questions for Rick

1. **The write path.** Decided 2026-12-05: yes, into a memory store, with a version check, tagged as
   stated by Claude (above). Still open: whether Door callers should ever write (`mcp.writes` keeps
   them out by default).
2. **Provenance classes.** `stated` / `extracted` / `inferred` on links now; should facts take the same
   column (today their `extractor` says `metadata` or `langextract`)?
3. **Stable ids.** A UUID per document (phase 3) or a content-derived id; and whether a link to a
   moved file should follow it automatically.
