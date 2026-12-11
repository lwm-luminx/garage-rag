---
layout: default
title: Garage Server
description: Run the database and the MCP service in a small background app of their own, so an assistant can reach Garage without opening Garage's window app, and quitting the window app no longer stops search.
date: 2026-12-11
status: Proposed
status_kind: proposed
---

# Garage Server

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
what a search needs, and nothing else:

| Piece | Today | With Garage Server |
| --- | --- | --- |
| Postgres cluster (`pgdata`, socket `s/`) | `PostgresService` in Garage.app | Garage Server |
| GarageService (gRPC on its socket) | GarageXPCService, started by the app | Garage Server, in process (`garage-service-ffi`) |
| Query embeddings (`llama_xpc`) | LlamaXPCService, in Garage.app's bundle | Garage Server, `LlamaEngine` in process, serving `s/llama` |
| MCP over HTTP (`127.0.0.1:8787`, opt-in) | GarageMCPServerService | Garage Server, when switched on |
| MCP over stdio | `garage-mcp` helper | unchanged: the helper, which now opens Garage Server |
| Garage Door tunnel (store build) | the app | Garage Server, so a phone reaches Garage with the window app closed |
| Ingest, scan, backfill, facts, scheduler, all UI | Garage.app | unchanged: Garage.app |

- **Launchers.** `AppDatabase.prepare` opens Garage Server (hidden, no `--background` needed: it has no
  window) instead of Garage.app. `garage quit` quits the window app only; `garage server stop` stops the
  server.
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
- **Quitting.** Quit Garage leaves the server serving. The menu bar menu gets "Stop Garage Server" (and
  the server stops on its own after a configurable idle time with no clients, default 30 minutes, so a
  one-off search does not leave Postgres up all day).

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
  LlamaXPCService still loads distillation and chat models. Both may hold a model at once while the app
  runs. The app could instead ask the server to embed (one copy), at the cost of an extra hop.
- **`rag_ask` / chat.** These need the inference model, which lives in the app today. Either the server
  loads it on demand (more memory in a faceless process) or the MCP tools answer "open Garage to chat"
  while the app is closed. Recommended: load on demand, unload after idle.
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
4. Move the HTTP MCP listener and, in the store build, the Garage Door tunnel.
5. Idle stop, "Stop Garage Server", and the login-item switch.

Each step ships on its own; after step 2 the reported problem is gone.
