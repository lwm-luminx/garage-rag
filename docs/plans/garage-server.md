---
layout: default
title: Garage Server
description: Run the database, search, MCP and the menu bar's quick search in a small background app of their own, which opens Garage's window app only for generation and for its pages.
date: 2026-12-11
status: Proposed
status_kind: proposed
---

# Garage Server

> **Status, 2026-12-12:** step 1 has started. `macapp/Sources/GarageDatabase` holds the cluster's
> layout and command line (which Garage.app now builds its arguments from) and `PostgresCluster`;
> `macapp/Sources/GarageServer` is the app, built on its own and not yet embedded. The hand-over of
> Postgres to it (step 2) waits for its App ID and provisioning profiles.

## The problem

Every assistant that uses Garage over stdio spawns `garage-mcp`. That launcher is already its own helper
app (`Contents/Helpers/garage-mcp.app`) and runs GarageService and the MCP server in its own process
(`rust/garage-cli`). The one thing it cannot do alone is start the database: Postgres belongs to
`PostgresService` inside Garage.app. So when nothing listens on the database socket, the launcher opens
Garage.app with `--background` (`GarageLauncher/AppDatabase.swift`).

That couples two things that should be apart:

- **Quitting Garage does not stick.** The next assistant session opens the whole app again: its
  window scene, menu bar item, seven XPC services, the model catalog refresh, the default embedding
  model and the automatic updates.
- **The app is doing two jobs.** A search needs Postgres, GarageService and a query embedding. It does
  not need SwiftUI, the ingest helpers or the scheduler.

[PR 396](https://github.com/lwm-luminx/garage-rag/pull/396) makes the reopened app quieter (utility QoS,
`NSBackgroundActivityScheduler`, no Dock icon). This plan removes the reason it reopens.

## The proposal

Ship a second, faceless app inside Garage.app: **Garage Server**
(`Contents/Library/LoginItems/Garage Server.app`, `LSUIElement`, sandboxed, in the App Group). It owns
what a search needs and the menu bar item, so day-to-day searching never needs the window app (Rick,
2026-12-11: the applet "could also provide the search in the menu bar and only launch garage when it
wants inference"):

| Piece | Today | With Garage Server |
| --- | --- | --- |
| Postgres cluster (`pgdata`, socket `s/`) | `PostgresService` in Garage.app | Garage Server |
| GarageService (gRPC on its socket) | GarageXPCService, started by the app | Garage Server, in process (`garage-service-ffi`) |
| Query embeddings (`llama_xpc`) | LlamaXPCService, in Garage.app's bundle | Garage Server, `LlamaEngine` in process, serving `s/llama` |
| MCP over HTTP (`127.0.0.1:8787`, opt-in) | GarageMCPServerService | Garage Server, when switched on |
| MCP over stdio | `garage-mcp` helper | unchanged: the helper, which now opens Garage Server |
| Menu bar item, quick search, status | Garage.app's `MenuBarExtra` | Garage Server, with "Open Garage…" to bring up the window app |
| Generation: Ask, `rag_ask`/`rag_generate`/`rag_agent`, facts | LlamaXPCService in Garage.app | unchanged: the server opens Garage.app hidden when one is asked for |
| Garage Door tunnel (store build) | the app | Garage Server, so a phone reaches Garage with the window app closed |
| Ingest, scan, backfill, facts, scheduler, all UI | Garage.app | unchanged: Garage.app |

- **Launchers.** `AppDatabase.prepare` opens Garage Server (hidden, no `--background` needed: it has no
  window) instead of Garage.app. `garage quit` quits the window app only; `garage server stop` stops the
  server.
- **Inference opens Garage.app.** Searching needs only a query embedding, which the server makes
  itself with the small default embedding model. Generation needs the inference models, which stay in
  Garage.app's LlamaXPCService. When the menu bar's Ask or an MCP generation tool needs one and the
  window app is not running, the server opens it with `--background` (no window, no Dock icon, PR 396)
  and waits for its llama socket, as the launchers wait for the database today. The app quits itself
  again once it has been idle with no window open (default 10 minutes), so an occasional question does
  not leave the models in memory.
- **One menu bar item.** Garage.app drops its `MenuBarExtra`; while its window is open it is a regular
  Dock app, and with the window closed it quits (or idles out, when the server opened it for
  generation). The server's menu carries what the app's menu carried: quick search, Ask, status,
  "Open Garage…", the pipeline's progress (read from the server's view of the corpus), and
  "Quit Garage Server".
- **Garage.app becomes a client of the server.** At launch it opens Garage Server if it is not running,
  then waits for the database socket as the launchers do. `PostgresService` keeps its status, migrations
  and the Database page, but starts and stops the cluster by asking the server (an XPC call over the App
  Group's Mach service, or the gRPC `Admin` surface on the socket) instead of running `postgres` itself.
- **Ingest stays in the app.** The App Store build reads only the folders the user granted Garage.app,
  and those grants do not travel to another sandboxed process (`CLAUDE.md`, "Folder grants"). Ingest,
  scan and backfill therefore keep running where they run today and store through the server's
  GarageService socket, as the helpers already do.
- **Starting at login** is a choice on the Status page ("Keep Garage Server running"), through
  `SMAppService.loginItem(identifier:)`. Off by default: the server starts on demand when an assistant
  or the app needs it.
- **Quitting.** Quit Garage closes the window app and leaves the server and its menu bar item. "Quit
  Garage Server" in the menu stops everything. Should the server also stop on its own after a time with
  no clients (for people who turn the menu bar item off)? Proposed: only when "Show in menu bar" is off,
  after 30 minutes.
- **Automatic updates** (scan, ingest, embed) stay Garage.app's, since only it can read the granted
  folders. With the window app closed they would not run, so the server opens Garage.app in the
  background when an update falls due (its `NSBackgroundActivityScheduler`, PR 396, moves to the
  server) and the app quits again when the run ends.

## Why a login-item app rather than a launch agent

A `launchd` agent (`SMAppService.agent`) could start on demand from a Mach lookup, which is neater. But
since macOS 14.2 an agent registered by a sandboxed app must itself be sandboxed, the Mac App Store
review stance on an agent's Mach-service entitlement is unclear, and the user can turn agents off in
Login Items. A nested login-item app is the shape the App Store already accepts, is opened by
`NSWorkspace` exactly as Garage.app is today, and can still be registered to start at login. If review
accepts an agent later, the server's code does not change, only how it is started.

## Risks and open questions

- **Two owners for one cluster during the switch.** The first build with Garage Server must hand the
  cluster over cleanly: Garage.app stops its own postmaster (by pid file, as Reset Database does) before
  it opens the server. `8913c92`'s "count only our own server as ready" check carries over to the server.
- **Model memory.** The server keeps the default embedding model loaded for query embeddings; the app's
  LlamaXPCService loads distillation and chat models when the server opens it for generation. The app's
  backfill could ask the server to embed (one copy of the embedding model), at the cost of an extra hop.
- **Generation latency.** The first Ask after a while pays for opening Garage.app and loading the
  model (seconds). The menu bar shows "Starting Garage…" meanwhile; an MCP client's generation tool
  waits, within `GarageMCPService.generationTimeout`.
- **Updates.** Sparkle replaces Garage.app while the server may be running from inside it. The updater
  stops the server first and the new app reopens it.
- **Windows** already runs its services as separate processes (`Garage.Services.exe`); this brings the Mac
  closer to that shape, and the Windows app needs no change.

## Steps

1. A `garage_server_app` Bazel target (from `garage_macos_application`) with its own entitlements and,
   in garage-enterprise, its provisioning profiles; empty main that only answers a ping.
2. Move Postgres start/stop into the server; Garage.app and the launchers open it and wait for the socket.
3. Move GarageService and the query-embedding llama engine into the server; drop GarageXPCService's
   server role (it keeps the operations the app needs in process).
4. Move the menu bar item and quick search into the server; Ask and the generation tools open
   Garage.app for inference; Garage.app drops its menu bar item and quits when idle with no window.
5. Move the HTTP MCP listener, the automatic-updates scheduler and, in the store build, the Garage Door
   tunnel.
6. "Quit Garage Server", the login-item switch and the idle stop.

Each step ships on its own; after step 2 the reported problem is gone, and after step 4 everyday
searching never opens the window app.
