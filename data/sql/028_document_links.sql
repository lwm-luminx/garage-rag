-- Links: the [[name]] references a document makes, as its author wrote them.
--
-- A note that says [[credential-provenance]] or ![[diagram.png]] names another document. Each such
-- link is a row here, grounded at its span of documents.content (code points, as facts are), and
-- replaced with the document on every PersistDocument. A link is stored by name, not by id: its
-- target_key is matched at read time against every document's key (garage_link_key of its uri's
-- file name and of its title), so a link to a document ingested later, renamed, or held by another
-- source resolves without rewriting the linking document, and a dangling link stays a link.
--
-- provenance says who asserted the edge: 'stated' (the author wrote the link; all the parser
-- writes), 'extracted' (a reader or a model found a mention) or 'inferred' (derived from other
-- edges). Readers weigh a stated link above the others. See docs/plans/links.md.
--
-- A link with a scheme ([[garage:<node>/<document>]]) points outside this corpus: it has no
-- target_key and never resolves here.
--
-- Idempotent: safe to re-run.

-- The key a link name and a document are matched on: the last path segment, a Markdown or text
-- extension dropped, lowercased, runs of spaces, '_' and '-' made one '-'. [[Credential
-- Provenance]], [[credential_provenance]] and notes/credential-provenance.md share one key.
CREATE OR REPLACE FUNCTION garage_link_key(name text) RETURNS text
    LANGUAGE sql IMMUTABLE STRICT PARALLEL SAFE
    AS $$
        SELECT nullif(btrim(regexp_replace(
                   lower(regexp_replace(regexp_replace(name, '^.*[/\\]', ''), '\.(md|markdown|mdx|txt)$', '', 'i')),
                   '[\s_-]+', '-', 'g'), '-'), '')
    $$;

CREATE TABLE IF NOT EXISTS document_links (
    id          bigserial PRIMARY KEY,
    document_id bigint    NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
    ord         int       NOT NULL,
    -- 'link' for [[name]], 'embed' for ![[name]].
    kind        text      NOT NULL DEFAULT 'link' CHECK (kind IN ('link', 'embed')),
    -- The name as written, without its #anchor or |label.
    target      text      NOT NULL,
    -- 'garage' for [[garage:...]]; NULL for a name in this corpus.
    scheme      text,
    target_key  text,
    anchor      text,
    label       text,
    char_start  int       NOT NULL,
    char_end    int       NOT NULL,
    provenance  text      NOT NULL DEFAULT 'stated' CHECK (provenance IN ('stated', 'extracted', 'inferred')),
    CONSTRAINT document_links_ord_unique UNIQUE (document_id, ord)
);

CREATE INDEX IF NOT EXISTS document_links_key ON document_links (target_key) WHERE target_key IS NOT NULL;

-- A document's two keys, for resolving links to it and finding its backlinks.
CREATE INDEX IF NOT EXISTS documents_link_key_uri ON documents (garage_link_key(uri));
CREATE INDEX IF NOT EXISTS documents_link_key_title ON documents (garage_link_key(title)) WHERE title IS NOT NULL;
