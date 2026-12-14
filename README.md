# Garage

[![Website](https://img.shields.io/badge/website-garagerag.app-0f766e)](https://garagerag.app/)
[![Mac App Store](https://img.shields.io/badge/Mac_App_Store-Garage-1d4ed8)](https://apps.apple.com/app/id6811306880)
[![MCP 2.0](https://img.shields.io/badge/MCP-2.0-b45309)](https://modelcontextprotocol.io/)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

A local-first personal Retrieval-Augmented Generation (RAG) pipeline and knowledge indexing system powered by
PostgreSQL + pgvector. Garage indexes personal documents, code repositories, and notes with automated authorship
attribution, multi-model vector embeddings, hybrid full-text/vector search via Reciprocal Rank Fusion (RRF), and
a Model Context Protocol (MCP) 2.0 server, accompanied by a native macOS companion application.

---

## Key Features

- **Local-First & Privacy-Focused**: Extracted documents, chunks, and embeddings remain in your local PostgreSQL database. There is no cloud AI client in the app; content goes only to the built-in llama.cpp or the Ollama / LM Studio server you configure, through one tested egress choke point, and communications never leave your Mac.
- **Smart Multi-Format Ingestion**: Streaming, memory-efficient extractors for Markdown, PDF (`pypdf` with selective `pdfplumber` escalation for tables), Office documents (`.docx`, `.pptx`, `.xlsx`), images (Tesseract OCR, in-process; HEIC through macOS ImageIO), Apple Mail (`.emlx`) and `.eml` messages, Apple Messages threads, code, and configuration files. Re-ingesting is cheap: unchanged files are skipped on stat or hash, files with no text are remembered rather than re-read, and a changed document keeps its unchanged chunks and their vectors.
- **Automated Authorship Attribution**: Classifies content by provenance (`authored`, `reference`, `received`) and role using Git commit history, embedded document metadata, and configurable path heuristics.
- **Hybrid Retrieval (RRF)**: Combines dense vector similarity (pgvector cosine distance) with PostgreSQL full-text search (`tsvector` / `tsquery`) using Reciprocal Rank Fusion.
- **Model-Agnostic Vector Storage**: Chunks are decoupled from embedding tables (`emb_<slug>`), allowing seamless multi-model backfilling and re-indexing across the app's built-in llama.cpp and Core ML image engines, Ollama and LM Studio.
- **Fact Distillation**: An optional pass distills documents into atomic, span-grounded facts with a local model (a vendored, local-only subset of LangExtract, with configurable prompts); every fact is embedded and searchable like a chunk.
- **Model Context Protocol (MCP) 2.0**: Exposes indexed knowledge to LLMs (such as Claude Desktop and Claude Code) over standard stdio or local HTTP with DNS-rebinding protection.
- **Native macOS Application (`GarageApp`)**: Menu bar and window application in Swift/SwiftUI (Apple Silicon, macOS 14+) embedding a self-contained, relocatable PostgreSQL 18 + pgvector (+ Apache AGE) instance, llama.cpp for local embeddings and distillation, Core ML for image embeddings, and the `garage` / `garage-mcp` command-line launchers. The current version is 1.6.

---

## Garage 2.5 preview

[Distributed inference](tools/llama/README.md) in Models → Inference uses llama.cpp RPC over TCP or Thunderbolt RDMA for a prompt you enter. Your index stays local.

## Architecture Overview

```
sources ──▶ walker ──▶ [materialize] ──▶ extract ──▶ quality gate
                                                          │
                            attribution ◀─────────────────┤
                                  │                       ▼
                                  └──────▶ documents ── chunks
                                                          │
                                              ┌───────────┴───────────┐
                                              ▼                       ▼
                                         emb_<model_1>           emb_<model_2>
                                              └───────────┬───────────┘
                                                          ▼
                                              hybrid search (RRF)
                                                          │
                                                    MCP server
```

For detailed architectural and design specifications, see:
- [Support Center & User Guide](docs/support/guide.md) — Comprehensive setup, CLI usage, and MCP integrations.
- [Troubleshooting & Diagnostics](docs/support/troubleshooting.md) — Common issues, error codes, and permission troubleshooting.
- [Frequently Asked Questions (FAQ)](docs/support/faq.md) — Privacy, storage, models, and MCP tools.
- [Architecture Guide](docs/architecture.md) — Ingestion pipeline, extractors, quality filtering, and concurrency model.
- [Attribution & Identity](docs/attribution.md) — Git-aware author detection, trust tiers, and evidence logging.
- [Privacy & Egress Guarantees](docs/privacy.md) — The egress choke point, destination allowlist and communication rule, and macOS TCC considerations.
- [Database Schema Reference](docs/schema.md) — PostgreSQL schema layout, cascade rules, and HNSW vector indexing.

---

## Repository Structure

```
├── BUILD.bazel               # Top-level Bazel build targets and aliases
├── MODULE.bazel              # Bazel dependencies (rules_rs, rules_swift, rules_apple, rules_dotnet, etc.)
├── data/
│   ├── notices/              # THIRD_PARTY_NOTICES.txt, generated by tools/third_party_notices.py
│   └── sql/                  # PostgreSQL DDL, applied in order (001_extensions … 013_fact_prompts)
├── docs/                     # The garagerag.app site: support pages, architecture, privacy, schema, attribution,
│                             # the generated config schema and model catalog (.data/), and the Sparkle appcast
├── ext/                      # Hermetic Bazel builds: PostgreSQL 18/19, pgvector, Apache AGE, ICU, zlib, OpenSSL,
│                             # llama.cpp, Tesseract/Leptonica, Sparkle
├── macapp/                   # Native macOS SwiftUI application (GarageApp), its XPC services and launchers
├── proto/garage.proto        # gRPC contract between the apps and GarageService
├── rust/                     # The pipeline: GarageService (garage-service), ingest and readers, the embed worker,
│                             # the MCP server, the garage / garage-mcp command line, and their C ABI libraries
├── tools/                    # Tooling, linters, formatters, and Bazel environment helpers
└── winapp/                   # Native Windows app in development (.NET 10 SDK solution; Bazel builds all but the WinUI app)
```

---

## Getting Started

Garage runs three ways:

- **The macOS app** (`GarageApp`) bundles Postgres, pgvector, llama.cpp and Tesseract, so it needs
  nothing else installed. See the [User Guide](docs/support/guide.md).
- **The `garage` CLI on Windows**, with Postgres in Docker, Ollama for models, and Tesseract for OCR.
  See [Quickstart: Windows](#quickstart-windows) below. A native Windows app is in development in
  `winapp/` ([plan](docs/plans/windows.md)).
- **The `garage` CLI on macOS or Linux**, against your own Postgres and model server. See
  [Quickstart: macOS and Linux](#quickstart-macos-and-linux).

### Quickstart: Windows

This installs everything the CLI needs on Windows 10/11 (x64) and ends with a searchable corpus
connected to Claude. Commands are PowerShell; run them from a clone of this repository.

**You need:** [Docker Desktop](https://www.docker.com/products/docker-desktop/), `winget`, and a
Rust toolchain ([rustup](https://rustup.rs/), with the Visual Studio C++ build tools) to build the
command line. Plan for about 3 GB of disk for the models below. The
[Windows app](https://garagerag.app/windows.html) is the installed alternative: it brings its own
database and needs none of this.

1. **Postgres with pgvector**, in Docker. The port is bound to `127.0.0.1`, so the database is not
   reachable from the network. Pick your own password.
   ```powershell
   docker run -d --name garage-pg --restart unless-stopped `
     -e POSTGRES_PASSWORD=choose-a-password `
     -p 127.0.0.1:5432:5432 -v garage-pgdata:/var/lib/postgresql `
     pgvector/pgvector:pg18
   docker exec garage-pg createdb -U postgres rag
   ```

2. **Ollama and the models.** `bge-m3` (1.2 GB) makes the embeddings. `gemma2:2b` (1.6 GB) distills
   facts and answers `garage ask`; skip it if you only need search.
   ```powershell
   winget install --id Ollama.Ollama --exact
   ollama pull bge-m3
   ollama pull gemma2:2b
   ```

3. **Build `garage`** with Cargo. It links libgit2 and SQLite statically from vcpkg, as the
   `rust` job of `.github/workflows/windows.yaml` does; that job is the reference for the exact
   packages and variables.
   ```powershell
   vcpkg install pcre2[core]:x64-windows-static-md libgit2[core,pcre2]:x64-windows-static-md sqlite3:x64-windows-static-md
   $env:GARAGE_LIBGIT2_DIR = "$env:VCPKG_ROOT\installed\x64-windows-static-md"
   $env:RUSTFLAGS = "-L native=$env:VCPKG_ROOT\installed\x64-windows-static-md\lib"
   cargo install --path rust\garage-cli          # garage.exe and garage-mcp.exe in ~\.cargo\bin
   ```
   Pictures read as no text on Windows for now (no Tesseract build yet).

4. **Configure.** The defaults assume the Mac app: a Unix-socket database and its built-in llama.cpp
   engine. Point them at Docker and Ollama instead. The first line reads the password from the
   container so it is never typed or shown. If the password contains `@ : / %`, percent-encode
   those characters in the URL.
   ```powershell
   garage config init --user          # writes ~/.garage.json with every setting at its default
   $pw = docker exec garage-pg printenv POSTGRES_PASSWORD
   garage config set database.url "postgresql://postgres:$pw@127.0.0.1:5432/rag"
   garage config set facts.provider ollama
   garage config set facts.model gemma2:2b
   ```
   This stores the password in `~/.garage.json`. Alternatively, set the `GARAGE_DATABASE_URL`
   environment variable, which overrides the file.

5. **Create the schema** and register the embedding model:
   ```powershell
   garage init-db
   garage register-model bge-m3 --provider ollama --dims 1024 --default
   ```

6. **Add a folder and index it.** `scan` counts what a source holds without indexing anything, and
   `--limit` makes a quick trial run.
   ```powershell
   garage add-source notes "$HOME\Documents\Notes" --class document --trust authored
   garage scan --source notes
   garage ingest --source notes --limit 200
   garage ingest
   garage backfill                    # embeds every chunk that has no vector yet
   ```

7. **Search**, or ask a question answered from your files with citations:
   ```powershell
   garage search "distributed consensus"
   garage ask "what did I write about consensus?"
   ```

8. **Connect Claude.** On Windows the Claude Desktop, Cline and Zed targets use their `%APPDATA%`
   config files. Restart Claude Desktop afterwards.
   ```powershell
   garage mcp-install --target claude-code-user
   garage mcp-install --target claude-desktop
   ```

#### Windows notes

- **`password authentication failed`:** `database.url` does not hold the container's password.
  Repeat the two `$pw` lines in step 4.
- **Google Drive for desktop** puts your Drive at `G:\My Drive`, and a folder there can be added
  like any other.
  - It streams files: every file looks local, and reading one downloads it. Mark folders "Available
    offline", or switch Drive to *Mirror files*, to keep indexing from downloading on demand.
  - Google Docs and Sheets appear only as `.gdoc`/`.gsheet` shortcuts, which Garage skips. Download
    them as `.docx`/`.xlsx` to index them.
- **OneDrive** online-only files are not recognised as placeholders on Windows yet, so indexing one
  downloads it. Index folders kept on the device.
- **Not on Windows:** HEIC images (decoded by macOS ImageIO) and Apple Messages.
- **Privacy:** Ollama runs on `localhost`, so document text, and communications in particular, never
  leave the machine.

### Quickstart: macOS and Linux

**You need:**
- PostgreSQL with `pgvector` (on a Mac, `brew install postgresql@18 pgvector`), with a `rag`
  database (`createdb rag`);
- an embedding server: [Ollama](https://ollama.com/), [LM Studio](https://lmstudio.ai/), or the Mac
  app's built-in llama.cpp engine (provider `llama_xpc`, available while Garage is running).

The Mac app ships the `garage` and `garage-mcp` commands in `Garage.app/Contents/MacOS`, set up for
its own database. Anywhere else, build them with Cargo (a Rust toolchain from
[rustup](https://rustup.rs/), plus libgit2 and SQLite development packages: `brew install libgit2`
on a Mac, `apt install libgit2-dev libsqlite3-dev pkg-config` on Debian and Ubuntu):

```bash
cargo install --path rust/garage-cli        # garage and garage-mcp in ~/.cargo/bin
```

1. **Initialize configuration**:
   ```bash
   garage config init          # ./garage.json
   garage config init --user   # or ~/.garage.json
   ```
   This writes every setting at its default. `garage` reads `./garage.json`, then `~/.garage.json`
   (or `--config PATH`).

2. **Initialize the database**:
   ```bash
   garage init-db
   ```

3. **Register an embedding model**:
   ```bash
   garage register-model bge-m3 --provider ollama --dims 1024
   garage set-default-model bge-m3
   ```

4. **Add and ingest sources**:
   ```bash
   # Add a notes directory as authored content
   garage add-source notes ~/Documents/Notes --class document --trust authored

   # Ingest documents and generate vector embeddings
   garage ingest
   garage backfill
   ```

5. **Search the corpus**:
   ```bash
   garage search "distributed consensus"
   garage search "kernel tracing" --trust authored
   ```

6. **Start or Install the MCP Server**:
   ```bash
   # The stdio server MCP clients spawn (its own entry point, separate from the CLI)
   garage-mcp --config ~/.garage.json

   # Or one long-running HTTP server for several clients
   garage mcp-serve

   # Register either with Claude Desktop / Claude Code (stdio garage-mcp by default, --http for a URL)
   garage mcp-install --target claude-desktop
   garage mcp-install --target claude-code-user --http
   ```

7. **Or install the Garage plugin** for Claude Code or Codex, which adds the stdio server and a skill that teaches
   the assistant to search, read and cite your Garage ([plugins/garage](plugins/garage/README.md)):
   ```bash
   claude plugin marketplace add lwm-luminx/garage-rag && claude plugin install garage@garage
   codex plugin marketplace add lwm-luminx/garage-rag && codex plugin add garage@garage
   ```

---

## Development & Build Commands

This monorepo uses [Aspect CLI](https://aspect.build) / Bazel for hermetic builds, testing, formatting, and linting.

The Windows app in `winapp/` is the exception: it builds with `dotnet build winapp/Garage.slnx`. See
[winapp/README.md](winapp/README.md).

### Building Targets

```bash
# Build all targets in the repository
aspect build //...

# Build the macOS application
aspect build //:macapp
```

### Running Tests

```bash
# Run all unit and integration tests across the repo
aspect test //...
```

The Rust tests are Cargo's too: `cargo test --workspace` in `rust/`. The ones that need a database
(`rust/garage-service/tests`, `rust/garage-cli/tests`) run against a real Postgres with pgvector when
`GARAGE_TEST_DATABASE_URL` names a development server, such as Homebrew's `postgresql@18` with
`pgvector` running as a service, and pass without running otherwise. Point it at a superuser URL such
as `postgresql://localhost:5432/postgres`, never at the app's own database. See "Testing against
Postgres" in `CLAUDE.md`.

### Code Quality & Formatting

```bash
# Format the Python tools and Starlark files
aspect format -- //...
aspect buildifier

# Run the linters (Ruff over the tools; rustfmt and clippy for rust/)
aspect lint //...
(cd rust && cargo fmt --check && cargo clippy --workspace --all-targets --features garage-plugin/grpc -- -D warnings)
```

### Xcode Integration

To generate an Xcode project for developing the macOS application:

```bash
aspect run //:xcodeproj
open macapp/Garage.xcodeproj
```

## Maintainer

Maintained by [Rick Mark](https://rickmark.me) for Love Wins Media, Inc. I evaluate where dual-use lines are drawn and argue fixes from the defender's side. Security reports: open a private advisory on this repository.

---

## License

See [LICENSE](LICENSE) for terms of use.
 
