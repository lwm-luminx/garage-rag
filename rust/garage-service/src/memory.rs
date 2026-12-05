//! Memories: text an assistant stores in a memory store (`data/sql/029_memory.sql`,
//! `docs/plans/memory.md`, `docs/plans/links.md`). Rick, 2026-12-05: Claude may write stated facts
//! into Garage, into a memory store, with a version check, tagged as stated by Claude.
//!
//! A memory is a document of a memory store (kind `memory`, root `memory://`), persisted through the
//! same [`replace_document`] a file goes through, so it is chunked, searchable by keyword at once,
//! embedded by the next backfill under every model, and its `[[name]]` links are kept like a note's
//! (`links.rs`). The `memories` row beside it carries who stated it, its tags and its version. Every
//! edit bumps the version; an edit or a forget that names `if_version` is refused when the memory has
//! moved on, so an assistant never overwrites what it has not read.

use serde_json::{Map, Value, json};

use crate::access::{Param, document_condition, refs};
use crate::config::Config;
use crate::db::{Client, hex_string};
use crate::error::{Result, ServiceError};
use crate::gateway::{ChunkPayload, DocumentPayload, replace_document};
use garage_access::SqlFilter;
use garage_ingest::chunking::{ContentKind, chunk_text};
use garage_ingest::sha256;

/// The store a memory lands in when the caller names none.
pub const DEFAULT_STORE: &str = "default";
/// A store's source kind (`garage_ingest::scanner::MEMORY_KIND`).
pub const STORE_KIND: &str = garage_ingest::scanner::MEMORY_KIND;
/// A store's root.
pub const STORE_ROOT: &str = "memory://";
/// The longest text a memory holds; a longer text is a document, not a thing to remember.
pub const MAX_CHARS: usize = 16_000;
/// `documents.extractor` of a memory.
pub const EXTRACTOR: &str = "memory";
/// The most memories one list returns.
pub const MAX_LIST: i64 = 100;

/// What `rag_remember` stores.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Remember {
    pub text: String,
    pub title: Option<String>,
    pub tags: Vec<String>,
    /// A memory store's slug; empty for [`DEFAULT_STORE`].
    pub store: String,
    /// `document` (default) or `communication`.
    pub corpus_class: String,
    /// `reference` (default: the assistant stated it) or `authored` (the owner's own words, quoted).
    pub trust: String,
    /// Who stated it: the MCP client, `cli` or `app`.
    pub stated_by: String,
}

/// What `rag_update_memory` changes: `None` leaves a field alone, `Some(vec![])` clears the tags.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Update {
    pub memory_id: i64,
    pub text: Option<String>,
    pub title: Option<String>,
    pub tags: Option<Vec<String>>,
    pub if_version: Option<i32>,
    pub stated_by: String,
}

/// `rag_list_memories`'s filters.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListQuery {
    pub store: Option<String>,
    pub tag: Option<String>,
    pub query: Option<String>,
    pub limit: i64,
    pub offset: i64,
}

fn check_text(text: &str) -> Result<()> {
    if text.trim().is_empty() {
        return Err(ServiceError::invalid("a memory needs text"));
    }
    let chars = text.chars().count();
    if chars > MAX_CHARS {
        return Err(ServiceError::invalid(format!(
            "a memory holds at most {MAX_CHARS} characters, not {chars}; store a longer text as a document"
        )));
    }
    Ok(())
}

fn clean_tags(tags: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for tag in tags.iter().map(|t| t.trim()).filter(|t| !t.is_empty()) {
        if !out.iter().any(|t| t == tag) {
            out.push(tag.to_owned());
        }
    }
    out
}

/// The store's id, after checking it is a memory store: a missing slug is `NOT_FOUND`, a folder or any
/// other source `INVALID_ARGUMENT`.
async fn store_id(client: &Client, slug: &str) -> Result<i64> {
    let row = client.query_opt("SELECT id, kind, root FROM sources WHERE slug = $1", &[&slug]).await?;
    let Some(row) = row else { return Err(ServiceError::not_found(format!("no memory store named {slug:?}"))) };
    let (kind, root): (String, String) = (row.get(1), row.get(2));
    if kind != STORE_KIND || root != STORE_ROOT {
        return Err(ServiceError::invalid(format!("{slug:?} is not a memory store (kind {kind}, root {root})")));
    }
    Ok(row.get(0))
}

fn payload(
    text: &str,
    title: Option<&str>,
    corpus_class: &str,
    trust: &str,
    meta: Map<String, Value>,
    config: &Config,
) -> Result<DocumentPayload> {
    let (size, overlap) = config.prose_chunking();
    let chunks = chunk_text(text, ContentKind::Markdown, "", size, overlap)
        .map_err(|e| ServiceError::invalid(format!("chunking the memory: {e}")))?;
    let chunker = chunks.first().map(|c| format!("memory:v1:{}", c.chunker));
    let chunks = chunks
        .into_iter()
        .map(|c| ChunkPayload {
            ord: i32::try_from(c.ord).unwrap_or(i32::MAX),
            chunk_sha256: hex_string(&sha256::digest(c.text.as_bytes())),
            text: c.text,
            token_count: None,
            char_start: c.char_start.and_then(|n| i32::try_from(n).ok()),
            char_end: c.char_end.and_then(|n| i32::try_from(n).ok()),
            heading_path: c.heading_path.or_else(|| title.map(str::to_owned)),
            chunker: None,
            direction: None,
            sender: None,
            session_turn_external_id: None,
        })
        .collect();
    Ok(DocumentPayload {
        title: title.map(str::to_owned),
        lang: None,
        byte_size: i64::try_from(text.len()).unwrap_or(i64::MAX),
        mtime: 0.0,
        source_sha256: String::new(),
        content_sha256: hex_string(&sha256::digest(text.as_bytes())),
        extractor: EXTRACTOR.into(),
        extractor_version: "1".into(),
        chunker,
        content: Some(text.to_owned()),
        meta,
        corpus_class: corpus_class.into(),
        trust_tier: trust.into(),
        authors: Vec::new(),
        chunks,
        session_json: None,
    })
}

fn meta(stated_by: &str, tags: &[String]) -> Map<String, Value> {
    let mut meta = Map::new();
    meta.insert("stated_by".into(), json!(stated_by));
    meta.insert("tags".into(), json!(tags));
    meta
}

const RECORD_COLUMNS: &str = "m.id, m.document_id, s.slug, d.uri, d.title, d.content, m.tags, m.stated_by, \
     d.corpus_class::text, d.trust_tier::text, m.version, to_char(m.created_at AT TIME ZONE 'UTC', \
     'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), to_char(m.updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
     (SELECT count(*) FROM chunks c WHERE c.document_id = d.id AND c.fact_id IS NULL), \
     (SELECT count(*) FROM document_links l WHERE l.document_id = d.id)";
const RECORD_FROM: &str =
    "FROM memories m JOIN documents d ON d.id = m.document_id JOIN sources s ON s.id = d.source_id";

fn record(row: &tokio_postgres::Row) -> Value {
    json!({
        "memory_id": row.get::<_, i64>(0),
        "document_id": row.get::<_, i64>(1),
        "store": row.get::<_, String>(2),
        "uri": row.get::<_, String>(3),
        "title": row.get::<_, Option<String>>(4),
        "text": row.get::<_, Option<String>>(5).unwrap_or_default(),
        "tags": row.get::<_, Vec<String>>(6),
        "stated_by": row.get::<_, String>(7),
        "corpus_class": row.get::<_, String>(8),
        "trust_tier": row.get::<_, String>(9),
        "version": row.get::<_, i32>(10),
        "created_at": row.get::<_, String>(11),
        "updated_at": row.get::<_, String>(12),
        "chunks": row.get::<_, i64>(13),
        "links": row.get::<_, i64>(14),
    })
}

/// One memory, if the caller may see it.
///
/// # Errors
///
/// `NOT_FOUND` for an unknown id or one the caller may not see; the database.
pub async fn get(client: &Client, memory_id: i64, access: Option<&SqlFilter>) -> Result<Value> {
    let mut params: Vec<Param> = vec![Box::new(memory_id)];
    let visible = document_condition("d.id", access, &mut params)?;
    let row = client
        .query_opt(&format!("SELECT {RECORD_COLUMNS} {RECORD_FROM} WHERE m.id = $1 AND {visible}"), &refs(&params))
        .await?;
    row.as_ref().map(record).ok_or_else(|| ServiceError::not_found(format!("no memory {memory_id}")))
}

/// Stores a memory; the same text again in the same store returns that memory (`created: false`)
/// with the new title and tags, if any, applied.
///
/// # Errors
///
/// An empty or too long text, an unknown store or a source that is not one, a bad class or trust; the
/// database.
pub async fn remember(client: &mut Client, config: &Config, request: &Remember) -> Result<Value> {
    check_text(&request.text)?;
    let store = if request.store.trim().is_empty() { DEFAULT_STORE } else { request.store.trim() };
    let store_id = store_id(client, store).await?;
    let class = if request.corpus_class.is_empty() { "document" } else { request.corpus_class.as_str() };
    if !["document", "communication"].contains(&class) {
        return Err(ServiceError::invalid(format!("corpus_class must be document or communication, not {class:?}")));
    }
    let trust = if request.trust.is_empty() { "reference" } else { request.trust.as_str() };
    if !["reference", "authored"].contains(&trust) {
        return Err(ServiceError::invalid(format!("trust must be reference or authored, not {trust:?}")));
    }
    let tags = clean_tags(&request.tags);
    let title = request.title.as_deref().map(str::trim).filter(|t| !t.is_empty());
    let digest = sha256::digest(request.text.as_bytes()).to_vec();
    let twin = client
        .query_opt(
            "SELECT m.id FROM memories m JOIN documents d ON d.id = m.document_id \
             WHERE d.source_id = $1 AND d.content_sha256 = $2 ORDER BY m.id LIMIT 1",
            &[&store_id, &digest],
        )
        .await?;
    if let Some(twin) = twin {
        let id: i64 = twin.get(0);
        if title.is_some() || !tags.is_empty() {
            let update = Update {
                memory_id: id,
                title: title.map(str::to_owned),
                tags: (!tags.is_empty()).then_some(tags),
                stated_by: request.stated_by.clone(),
                ..Update::default()
            };
            let mut result = self::update(client, config, &update, None).await?;
            result["created"] = json!(false);
            return Ok(result);
        }
        let mut result = get(client, id, None).await?;
        result["created"] = json!(false);
        return Ok(result);
    }
    let uri: String = client.query_one("SELECT 'memory://' || gen_random_uuid()::text", &[]).await?.get(0);
    let document = payload(&request.text, title, class, trust, meta(&request.stated_by, &tags), config)?;
    replace_document(client, 0, store, &uri, &document).await?;
    let document_id: i64 = client
        .query_one("SELECT id FROM documents WHERE source_id = $1 AND uri = $2", &[&store_id, &uri])
        .await?
        .get(0);
    let inserted = client
        .query_one(
            "INSERT INTO memories (document_id, stated_by, tags) VALUES ($1, $2, $3) RETURNING id",
            &[&document_id, &request.stated_by, &tags],
        )
        .await;
    let memory_id: i64 = match inserted {
        Ok(row) => row.get(0),
        Err(error) => {
            // No memory row: take the document back rather than leave text nothing lists.
            let _ = client.execute("DELETE FROM documents WHERE id = $1", &[&document_id]).await;
            return Err(error.into());
        }
    };
    let mut result = get(client, memory_id, None).await?;
    result["created"] = json!(true);
    Ok(result)
}

/// The memory's version, after checking it is visible, in a store, and at `if_version` when named.
async fn current(
    client: &Client,
    memory_id: i64,
    if_version: Option<i32>,
    access: Option<&SqlFilter>,
) -> Result<(Value, i32)> {
    let found = get(client, memory_id, access).await?;
    let version = i32::try_from(found["version"].as_i64().unwrap_or(0)).unwrap_or(0);
    let uri = found["uri"].as_str().unwrap_or("");
    if !uri.starts_with(STORE_ROOT) {
        return Err(ServiceError::invalid(format!(
            "memory {memory_id} is the file {uri}; edit the file and ingest it again"
        )));
    }
    if let Some(expected) = if_version
        && expected != version
    {
        return Err(ServiceError::invalid(format!(
            "memory {memory_id} is at version {version}, not {expected}: it changed since you read it; read it again"
        )));
    }
    Ok((found, version))
}

/// Edits a memory in place: same id, same uri, a new version.
///
/// # Errors
///
/// An unknown or invisible memory, a stale `if_version`, a bad text; the database.
pub async fn update(
    client: &mut Client,
    config: &Config,
    request: &Update,
    access: Option<&SqlFilter>,
) -> Result<Value> {
    let (found, version) = current(client, request.memory_id, request.if_version, access).await?;
    if let Some(text) = &request.text {
        check_text(text)?;
    }
    let text = request.text.clone().unwrap_or_else(|| found["text"].as_str().unwrap_or("").to_owned());
    let title = match &request.title {
        Some(t) => Some(t.trim().to_owned()).filter(|t| !t.is_empty()),
        None => found["title"].as_str().map(str::to_owned),
    };
    let tags = match &request.tags {
        Some(tags) => clean_tags(tags),
        None => found["tags"]
            .as_array()
            .map(|a| a.iter().filter_map(|t| t.as_str().map(str::to_owned)).collect())
            .unwrap_or_default(),
    };
    let stated_by = if request.stated_by.is_empty() {
        found["stated_by"].as_str().unwrap_or("").to_owned()
    } else {
        request.stated_by.clone()
    };
    let document = payload(
        &text,
        title.as_deref(),
        found["corpus_class"].as_str().unwrap_or("document"),
        found["trust_tier"].as_str().unwrap_or("reference"),
        meta(&stated_by, &tags),
        config,
    )?;
    let store = found["store"].as_str().unwrap_or(DEFAULT_STORE).to_owned();
    let uri = found["uri"].as_str().unwrap_or("").to_owned();
    replace_document(client, 0, &store, &uri, &document).await?;
    let changed = client
        .execute(
            "UPDATE memories SET tags = $2, stated_by = $3, version = version + 1, updated_at = now() \
             WHERE id = $1 AND version = $4",
            &[&request.memory_id, &tags, &stated_by, &version],
        )
        .await?;
    if changed == 0 {
        return Err(ServiceError::invalid(format!(
            "memory {} changed while it was being edited; read it again",
            request.memory_id
        )));
    }
    let mut result = get(client, request.memory_id, None).await?;
    result["created"] = json!(false);
    Ok(result)
}

/// Forgets a memory: its document, chunks, vectors, facts and links go with it.
///
/// # Errors
///
/// An unknown or invisible memory, a stale `if_version`, a file's memory; the database.
pub async fn forget(
    client: &Client,
    memory_id: i64,
    if_version: Option<i32>,
    access: Option<&SqlFilter>,
) -> Result<Value> {
    let (found, version) = current(client, memory_id, if_version, access).await?;
    let document_id = found["document_id"].as_i64().unwrap_or(0);
    let chunks = found["chunks"].as_i64().unwrap_or(0);
    let deleted = client
        .execute(
            "DELETE FROM documents d USING memories m WHERE m.document_id = d.id AND m.id = $1 AND m.version = $2",
            &[&memory_id, &version],
        )
        .await?;
    if deleted == 0 {
        return Err(ServiceError::invalid(format!(
            "memory {memory_id} changed while it was being forgotten; read it again"
        )));
    }
    Ok(json!({"memory_id": memory_id, "document_id": document_id, "deleted": true, "chunks_deleted": chunks}))
}

/// The memories the caller may see, most recently changed first.
///
/// # Errors
///
/// The database, or an access filter that cannot be bound.
pub async fn list(client: &Client, query: &ListQuery, access: Option<&SqlFilter>) -> Result<Value> {
    let limit = query.limit.clamp(1, MAX_LIST);
    let offset = query.offset.max(0);
    let mut params: Vec<Param> = vec![Box::new(limit), Box::new(offset)];
    let mut conditions = vec![document_condition("d.id", access, &mut params)?];
    if let Some(store) = query.store.as_deref().filter(|s| !s.is_empty()) {
        params.push(Box::new(store.to_owned()));
        conditions.push(format!("s.slug = ${}", params.len()));
    }
    if let Some(tag) = query.tag.as_deref().filter(|s| !s.is_empty()) {
        params.push(Box::new(tag.to_owned()));
        conditions.push(format!("${} = ANY(m.tags)", params.len()));
    }
    if let Some(text) = query.query.as_deref().filter(|s| !s.is_empty()) {
        let pattern = format!("%{}%", text.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
        params.push(Box::new(pattern));
        let n = params.len();
        conditions.push(format!("(d.title ILIKE ${n} OR d.content ILIKE ${n})"));
    }
    let condition = conditions.join(" AND ");
    let rows = client
        .query(
            &format!(
                "SELECT {RECORD_COLUMNS}, count(*) OVER () {RECORD_FROM} WHERE {condition} \
                 ORDER BY m.updated_at DESC, m.id DESC LIMIT $1 OFFSET $2"
            ),
            &refs(&params),
        )
        .await?;
    let total: i64 = rows.first().map_or(0, |row| row.get(15));
    let memories: Vec<Value> = rows.iter().map(record).collect();
    Ok(json!({"count": memories.len(), "total": total, "memories": memories}))
}
