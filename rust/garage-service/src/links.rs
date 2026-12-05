//! `[[name]]` links between documents (`data/sql/028_document_links.sql`, `docs/plans/links.md`).
//!
//! A note's `[[credential-provenance]]`, `[[Roof quote#Price|the quote]]` or `![[diagram.png]]` names
//! another document the way Obsidian and Claude's memory files do. [`parse`] finds them in a
//! document's text, outside code; [`store`] replaces the document's rows in `document_links` when the
//! document is persisted. A link is kept by name: its `target_key` is matched against every
//! document's key when it is read ([`resolved_links`], [`backlinks`], the graph's `LINKS_TO`), so a
//! link written before its target was ingested resolves once it is.

use std::sync::LazyLock;

use deadpool_postgres::Transaction;
use regex::Regex;
use serde_json::{Value, json};

use garage_access::SqlFilter;

use crate::access::{Param, document_condition, refs};
use crate::db::Client;
use crate::error::Result;

/// The most links kept for one document; a generated file with more is not a note.
pub const MAX_LINKS: usize = 10_000;
/// The most documents a link lists as its targets, and the most backlinks a read returns.
pub const MAX_RESOLVED: i64 = 5;
pub const MAX_BACKLINKS: i64 = 200;

/// The one scheme a link may carry: a document in another Garage (`[[garage:<node>/<document>]]`).
pub const GARAGE_SCHEME: &str = "garage";

// `!`? `[[` target (no brackets, `|`, `#` or newline) (`#` anchor)? (`|` label)? `]]`
static WIKILINK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(!?)\[\[([^\[\]\|#\n]*)(?:#([^\[\]\|\n]*))?(?:\|([^\[\]\n]*))?\]\]").unwrap());
// A fence opening or closing a code block: up to three spaces, then three or more ` or ~.
static FENCE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^ {0,3}(`{3,}|~{3,})").unwrap());

/// One `[[...]]` in a document's text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    /// `link` or `embed` (`![[...]]`).
    pub kind: &'static str,
    /// The name as written, trimmed, without its scheme, anchor or label.
    pub target: String,
    pub scheme: Option<String>,
    pub anchor: Option<String>,
    pub label: Option<String>,
    /// Where the whole `[[...]]` is, in code points.
    pub char_start: i32,
    pub char_end: i32,
}

/// Whether a document's text is read for links: a document's, or a Markdown file's that is filed as
/// code (a repository's notes). Never a communication's: a `[[` in a message is not a link.
pub fn reads_links(corpus_class: &str, uri: &str) -> bool {
    match corpus_class {
        "document" => true,
        "code" => {
            let lower = uri.to_ascii_lowercase();
            [".md", ".markdown", ".mdx"].iter().any(|ext| lower.ends_with(ext))
        }
        _ => false,
    }
}

fn non_blank(value: Option<regex::Match<'_>>) -> Option<String> {
    value.map(|m| m.as_str().trim().to_owned()).filter(|v| !v.is_empty())
}

fn to_i32(value: usize) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

/// The byte ranges of a line's inline code spans: a run of backticks up to the next run as long.
fn code_spans(line: &str) -> Vec<(usize, usize)> {
    let bytes = line.as_bytes();
    let mut spans = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'`' {
            i += 1;
            continue;
        }
        let open = i;
        while i < bytes.len() && bytes[i] == b'`' {
            i += 1;
        }
        let width = i - open;
        let mut j = i;
        let mut closed = None;
        while j < bytes.len() {
            if bytes[j] == b'`' {
                let run = j;
                while j < bytes.len() && bytes[j] == b'`' {
                    j += 1;
                }
                if j - run == width {
                    closed = Some(j);
                    break;
                }
            } else {
                j += 1;
            }
        }
        match closed {
            Some(end) => {
                spans.push((open, end));
                i = end;
            }
            None => i = open + width,
        }
    }
    spans
}

/// The `[[...]]` links in `content`, in order, skipping fenced code blocks, inline code and an escaped
/// `\[[`. `[[]]` and a bare `[[#heading]]` (a link into the document itself) are not kept.
pub fn parse(content: &str) -> Vec<Link> {
    let mut links = Vec::new();
    let mut fence: Option<(u8, usize)> = None;
    let mut chars_before = 0usize;
    for line in content.split_inclusive('\n') {
        let line_chars = line.chars().count();
        if let Some(found) = FENCE.captures(line) {
            let run = found.get(1).map_or("", |m| m.as_str());
            let (mark, width) = (run.bytes().next().unwrap_or(b'`'), run.len());
            match fence {
                None => fence = Some((mark, width)),
                Some((open, open_width)) if open == mark && width >= open_width => fence = None,
                Some(_) => {}
            }
            chars_before += line_chars;
            continue;
        }
        if fence.is_some() || !line.contains("[[") {
            chars_before += line_chars;
            continue;
        }
        let spans = code_spans(line);
        for found in WIKILINK.captures_iter(line) {
            let Some(whole) = found.get(0) else { continue };
            let bang = found.get(1).is_some_and(|m| !m.is_empty());
            // The `[[` itself, after any `!`.
            let open = whole.start() + usize::from(bang);
            if spans.iter().any(|(s, e)| open >= *s && open < *e) || line[..open].ends_with('\\') {
                continue;
            }
            let Some(mut target) = non_blank(found.get(2)) else { continue };
            let mut scheme = None;
            if let Some(rest) = target.strip_prefix(&format!("{GARAGE_SCHEME}:")) {
                let rest = rest.trim().to_owned();
                if rest.is_empty() {
                    continue;
                }
                scheme = Some(GARAGE_SCHEME.to_owned());
                target = rest;
            }
            let start = chars_before + line[..whole.start()].chars().count();
            let width = whole.as_str().chars().count();
            links.push(Link {
                kind: if bang { "embed" } else { "link" },
                target,
                scheme,
                anchor: non_blank(found.get(3)),
                label: non_blank(found.get(4)),
                char_start: to_i32(start),
                char_end: to_i32(start + width),
            });
            if links.len() >= MAX_LINKS {
                return links;
            }
        }
        chars_before += line_chars;
    }
    links
}

/// Replaces the document's links with those its text makes now; how many were written.
///
/// # Errors
///
/// The database.
pub async fn store(
    tx: &Transaction<'_>,
    document_id: i64,
    corpus_class: &str,
    uri: &str,
    content: Option<&str>,
) -> Result<usize> {
    tx.execute("DELETE FROM document_links WHERE document_id = $1", &[&document_id]).await?;
    let Some(content) = content.filter(|_| reads_links(corpus_class, uri)) else { return Ok(0) };
    let links = parse(content);
    if links.is_empty() {
        return Ok(0);
    }
    let insert = tx
        .prepare(
            "INSERT INTO document_links (document_id, ord, kind, target, scheme, target_key, anchor, label, \
                                         char_start, char_end, provenance) \
             VALUES ($1, $2, $3, $4, $5, CASE WHEN $5::text IS NULL THEN garage_link_key($4) END, $6, $7, $8, $9, \
                     'stated')",
        )
        .await?;
    for (ord, link) in links.iter().enumerate() {
        tx.execute(
            &insert,
            &[
                &document_id,
                &to_i32(ord),
                &link.kind,
                &link.target,
                &link.scheme,
                &link.anchor,
                &link.label,
                &link.char_start,
                &link.char_end,
            ],
        )
        .await?;
    }
    Ok(links.len())
}

/// The SQL of the documents a link `l` names: by either key, never the linking document itself.
const TARGETS: &str = "t.id <> l.document_id AND l.target_key IS NOT NULL \
     AND (garage_link_key(t.uri) = l.target_key OR garage_link_key(t.title) = l.target_key)";

/// The rank of a link's targets: the linking document's own source first, a file name before a
/// title, then the oldest.
const TARGET_ORDER: &str = "(t.source_id = src.source_id) DESC, (garage_link_key(t.uri) = l.target_key) DESC, t.id";

/// The document's links, each with the documents it names that the caller may see (best first),
/// for `rag_get_document`.
///
/// # Errors
///
/// The database, or an access filter that cannot be bound.
pub async fn resolved_links(
    client: &Client,
    document_id: i64,
    access: Option<&SqlFilter>,
    tidy: &(dyn Fn(&str) -> String + Sync),
) -> Result<Vec<Value>> {
    let mut params: Vec<Param> = vec![Box::new(document_id), Box::new(MAX_RESOLVED)];
    let visible = document_condition("t.id", access, &mut params)?;
    let sql = format!(
        "SELECT l.ord, l.kind, l.target, l.scheme, l.anchor, l.label, l.char_start, l.char_end, l.provenance, \
                r.id, r.uri, r.title \
         FROM document_links l JOIN documents src ON src.id = l.document_id \
         LEFT JOIN LATERAL ( \
             SELECT t.id, t.uri, t.title, row_number() OVER (ORDER BY {TARGET_ORDER}) AS rank \
             FROM documents t WHERE {TARGETS} AND {visible} ORDER BY {TARGET_ORDER} LIMIT $2 \
         ) r ON TRUE \
         WHERE l.document_id = $1 ORDER BY l.ord, r.rank"
    );
    let rows = client.query(&sql, &refs(&params)).await?;
    let mut links: Vec<Value> = Vec::new();
    let mut last_ord: Option<i32> = None;
    for row in &rows {
        let ord: i32 = row.get(0);
        if last_ord != Some(ord) {
            last_ord = Some(ord);
            links.push(json!({
                "kind": row.get::<_, String>(1),
                "target": row.get::<_, String>(2),
                "scheme": row.get::<_, Option<String>>(3),
                "anchor": row.get::<_, Option<String>>(4),
                "label": row.get::<_, Option<String>>(5),
                "char_start": row.get::<_, i32>(6),
                "char_end": row.get::<_, i32>(7),
                "provenance": row.get::<_, String>(8),
                "documents": [],
            }));
        }
        if let Some(id) = row.get::<_, Option<i64>>(9) {
            let target = json!({
                "document_id": id,
                "location": tidy(&row.get::<_, String>(10)),
                "title": row.get::<_, Option<String>>(11),
            });
            if let Some(Value::Array(documents)) = links.last_mut().and_then(|l| l.get_mut("documents")) {
                documents.push(target);
            }
        }
    }
    Ok(links)
}

/// The documents the caller may see that link to this one by either of its keys, most recently
/// ingested first, for `rag_get_document`.
///
/// # Errors
///
/// The database, or an access filter that cannot be bound.
pub async fn backlinks(
    client: &Client,
    document_id: i64,
    access: Option<&SqlFilter>,
    tidy: &(dyn Fn(&str) -> String + Sync),
) -> Result<Vec<Value>> {
    let mut params: Vec<Param> = vec![Box::new(document_id), Box::new(MAX_BACKLINKS)];
    let visible = document_condition("s.id", access, &mut params)?;
    let sql = format!(
        "SELECT s.id, s.uri, s.title, count(*) AS links \
         FROM documents me \
         JOIN document_links l ON l.target_key IN (garage_link_key(me.uri), garage_link_key(me.title)) \
         JOIN documents s ON s.id = l.document_id \
         WHERE me.id = $1 AND s.id <> me.id AND {visible} \
         GROUP BY s.id, s.uri, s.title, s.ingested_at ORDER BY s.ingested_at DESC NULLS LAST, s.id LIMIT $2"
    );
    let rows = client.query(&sql, &refs(&params)).await?;
    Ok(rows
        .iter()
        .map(|row| {
            json!({
                "document_id": row.get::<_, i64>(0),
                "location": tidy(&row.get::<_, String>(1)),
                "title": row.get::<_, Option<String>>(2),
                "links": row.get::<_, i64>(3),
            })
        })
        .collect())
}

/// The graph's `LINKS_TO` edges: each link to its best target, with its kind, anchor, label and
/// provenance (`graph.rs`'s `EDGES`).
pub const LINKS_TO_SELECT: &str = "SELECT DISTINCT ON (l.id) l.document_id, t.id, \
         jsonb_strip_nulls(jsonb_build_object('kind', l.kind, 'anchor', l.anchor, 'label', l.label, \
                                              'provenance', l.provenance)) \
     FROM document_links l JOIN documents src ON src.id = l.document_id \
     JOIN documents t ON t.id <> l.document_id AND l.target_key IS NOT NULL \
          AND (garage_link_key(t.uri) = l.target_key OR garage_link_key(t.title) = l.target_key) \
     ORDER BY l.id, (t.source_id = src.source_id) DESC, (garage_link_key(t.uri) = l.target_key) DESC, t.id";

#[cfg(test)]
mod tests {
    use super::*;

    fn targets(content: &str) -> Vec<String> {
        parse(content).into_iter().map(|l| l.target).collect()
    }

    #[test]
    fn plain_links_anchors_labels_and_embeds() {
        let links = parse("See [[credential-provenance]], [[Roof quote#Price|the quote]] and ![[diagram.png]].");
        assert_eq!(links.len(), 3);
        assert_eq!(links[0].target, "credential-provenance");
        assert_eq!((links[0].kind, links[0].anchor.as_deref(), links[0].label.as_deref()), ("link", None, None));
        assert_eq!(links[1].target, "Roof quote");
        assert_eq!(links[1].anchor.as_deref(), Some("Price"));
        assert_eq!(links[1].label.as_deref(), Some("the quote"));
        assert_eq!((links[2].kind, links[2].target.as_str()), ("embed", "diagram.png"));
    }

    #[test]
    fn spans_are_code_points_over_the_whole_link() {
        let at = |n: i32| usize::try_from(n).unwrap();
        let content = "é\nCafé [[naïve note]] ok";
        let link = &parse(content)[0];
        let span: String =
            content.chars().skip(at(link.char_start)).take(at(link.char_end - link.char_start)).collect();
        assert_eq!(span, "[[naïve note]]");
        let content = "x ![[pic.png]]";
        let link = &parse(content)[0];
        let span: String = content.chars().skip(at(link.char_start)).collect();
        assert_eq!(span, "![[pic.png]]");
    }

    #[test]
    fn code_is_not_read() {
        let content = "[[before]]\n```bash\nif [[ -f x ]]; then [[inside]]; fi\n```\n\
                       `[[inline]]` and ``a ` [[double]]`` but [[after]]\n~~~\n[[tilde]]\n~~~\n\\[[escaped]] [[last]]";
        assert_eq!(targets(content), ["before", "after", "last"]);
    }

    #[test]
    fn an_unclosed_fence_hides_the_rest() {
        assert_eq!(targets("[[a]]\n````\n[[b]]\n```\n[[c]]"), ["a"]);
    }

    #[test]
    fn empty_and_self_links_are_dropped() {
        assert!(targets("[[]] [[  ]] [[#Heading]] [[|label]]").is_empty());
        assert!(targets("[[ not\nclosed]]").is_empty());
    }

    #[test]
    fn a_garage_link_carries_its_scheme() {
        let links = parse("[[garage:studio/4211]] [[garage:]] [[Meeting: notes]]");
        assert_eq!(links.len(), 2);
        assert_eq!((links[0].scheme.as_deref(), links[0].target.as_str()), (Some("garage"), "studio/4211"));
        assert_eq!((links[1].scheme.as_deref(), links[1].target.as_str()), (None, "Meeting: notes"));
    }

    #[test]
    fn which_documents_are_read() {
        assert!(reads_links("document", "/notes/a.txt"));
        assert!(reads_links("code", "/repo/docs/README.md"));
        assert!(!reads_links("code", "/repo/src/main.rs"));
        assert!(!reads_links("communication", "/mail/1.eml"));
    }
}
