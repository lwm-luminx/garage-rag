-- Memories: text an assistant stores, kept as documents of a memory store (docs/plans/memory.md,
-- docs/plans/links.md). Rick, 2026-12-05: Claude may write stated facts into Garage, into a memory
-- store, with a version check, tagged as stated by Claude.
--
-- A memory store is a source of kind 'memory' rooted on the literal 'memory://'. It is never walked,
-- scanned or reconciled, and it is created disabled so "ingest every enabled source" passes it by;
-- search and the reads do not look at `enabled`, so its memories are found like any document. A
-- memory is a documents row (uri 'memory://<uuid>', its text in content, its chunks embedded by the
-- ordinary backfill); this table holds what is memory-specific: who stated it, its tags and its
-- version, which every edit bumps and which an edit or a forget may name to refuse a stale write
-- (like memory's if_version).
--
-- Database setup creates the store 'default', where a memory lands when the caller names none.
--
-- Idempotent: safe to re-run.

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'sources_kind_check'
          AND conrelid = 'sources'::regclass
          AND pg_get_constraintdef(oid) LIKE '%''memory''%'
    ) THEN
        ALTER TABLE sources DROP CONSTRAINT IF EXISTS sources_kind_check;
        ALTER TABLE sources ADD CONSTRAINT sources_kind_check
            CHECK (kind IN (
                'filesystem', 'git', 'sqlite', 'maildir', 'feed',
                'dropbox', 'onedrive', 'outlook', 'google_drive', 'gmail',
                'claude', 'chatgpt', 'antigravity', 'spotlight', 'memory'
            ));
    END IF;
END
$$;

INSERT INTO sources (slug, kind, root, default_class, default_trust, enabled)
    VALUES ('default', 'memory', 'memory://', 'document', 'reference', false)
    ON CONFLICT (slug) DO NOTHING;

CREATE TABLE IF NOT EXISTS memories (
    id          bigserial   PRIMARY KEY,
    document_id bigint      NOT NULL UNIQUE REFERENCES documents(id) ON DELETE CASCADE,
    -- Who stated it: the MCP client ('claude-desktop', 'claude-code', ... from its registration, else
    -- 'mcp'), 'cli' or 'app'. A memory is the stater's statement, never the owner's own writing.
    stated_by   text        NOT NULL DEFAULT '',
    tags        text[]      NOT NULL DEFAULT '{}',
    version     int         NOT NULL DEFAULT 1,
    created_at  timestamptz NOT NULL DEFAULT now(),
    updated_at  timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS memories_tags    ON memories USING gin (tags);
CREATE INDEX IF NOT EXISTS memories_updated ON memories (updated_at DESC);
