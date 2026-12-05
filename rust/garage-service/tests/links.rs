//! `[[name]]` links against a real server (`data/sql/028_document_links.sql`, `src/links.rs`): the key
//! function, the links PersistDocument writes and replaces, their resolution at read time (to a
//! document ingested later, by file name or title, own source first) and the backlinks
//! `rag_get_document` returns. They run when `GARAGE_TEST_DATABASE_URL` names a server.

#![allow(clippy::cast_possible_wrap)]

mod common;

use common::*;
use garage_service::corpus::rag_get_document;
use garage_service::gateway::{DocumentPayload, replace_document};
use serde_json::{Value, json};

fn note(title: &str, content: &str, class: &str) -> DocumentPayload {
    DocumentPayload {
        title: Some(title.into()),
        lang: None,
        byte_size: content.len() as i64,
        mtime: 1.8e9,
        source_sha256: String::new(),
        content_sha256: "ab".repeat(32),
        extractor: "markdown".into(),
        extractor_version: "1".into(),
        chunker: None,
        content: Some(content.to_owned()),
        meta: serde_json::Map::new(),
        corpus_class: class.into(),
        trust_tier: "authored".into(),
        authors: Vec::new(),
        chunks: Vec::new(),
        session_json: None,
    }
}

async fn put(client: &mut Client, source: &str, uri: &str, title: &str, content: &str, class: &str) -> i64 {
    replace_document(client, 0, source, uri, &note(title, content, class)).await.unwrap();
    scalar(client, "SELECT id FROM documents WHERE uri = $1", &[&uri]).await
}

async fn get(client: &Client, id: i64) -> Value {
    rag_get_document(client, Some(id), None, 20_000, None).await.unwrap()
}

fn targets(document: &Value, ord: usize) -> Vec<i64> {
    document["links"][ord]["documents"].as_array().unwrap().iter().map(|d| d["document_id"].as_i64().unwrap()).collect()
}

#[test]
fn the_key_matches_names_as_people_write_them() {
    with_db(|pool| {
        Box::pin(async move {
            let client = pool.get().await.unwrap();
            for (name, key) in [
                ("credential-provenance", "credential-provenance"),
                ("Credential Provenance", "credential-provenance"),
                ("/Users/r/.claude/memory/credential_provenance.md", "credential-provenance"),
                ("notes\\Roof  Quote.markdown", "roof-quote"),
                ("diagram.png", "diagram.png"),
                ("- -", ""),
            ] {
                let got: Option<String> = scalar(&client, "SELECT garage_link_key($1)", &[&name]).await;
                assert_eq!(got.unwrap_or_default(), key, "{name}");
            }
        })
    });
}

#[test]
fn links_resolve_when_read_and_backlinks_follow() {
    with_db(|pool| {
        Box::pin(async move {
            let mut client = pool.get().await.unwrap();
            source(&client, "memory", json!({})).await;
            source(&client, "notes", json!({})).await;
            let content = "See [[credential-provenance]] and [[Roof Quote#Price|the quote]].\n\
                           ```\n[[not-a-link]]\n```\n![[diagram.png]] [[garage:studio/42]]";
            let hub = put(&mut client, "memory", "/m/hub.md", "Hub", content, "document").await;
            assert_eq!(count(&client, "SELECT count(*) FROM document_links").await, 4);

            // Nothing to resolve to yet: the links are kept, dangling.
            let read = get(&client, hub).await;
            assert_eq!(read["links"].as_array().unwrap().len(), 4);
            assert!(targets(&read, 0).is_empty());
            assert_eq!(read["links"][1]["anchor"], "Price");
            assert_eq!(read["links"][1]["label"], "the quote");
            assert_eq!(read["links"][2]["kind"], "embed");
            assert_eq!(read["links"][3]["scheme"], "garage");
            assert_eq!(read["links"][0]["provenance"], "stated");
            assert_eq!(read["backlinks"], json!([]));

            // Targets ingested afterwards: by file name, by title, and the same name in two sources.
            let other = put(&mut client, "notes", "/n/credential_provenance.md", "x", "elsewhere", "document").await;
            let own = put(&mut client, "memory", "/m/Credential Provenance.md", "y", "here", "document").await;
            let roof = put(&mut client, "notes", "gdrive:1AbC", "Roof quote", "price", "document").await;
            let read = get(&client, hub).await;
            assert_eq!(targets(&read, 0), [own, other], "own source first");
            assert_eq!(targets(&read, 1), [roof], "by title");
            assert!(targets(&read, 3).is_empty(), "another Garage's document never resolves here");

            let back = get(&client, own).await;
            assert_eq!(back["backlinks"][0]["document_id"], hub);
            assert_eq!(back["backlinks"][0]["links"], 1);
            assert_eq!(get(&client, roof).await["backlinks"][0]["document_id"], hub);

            // A new version of the note replaces its links; removing it removes them.
            put(&mut client, "memory", "/m/hub.md", "Hub", "Only [[roof quote]] now.", "document").await;
            assert_eq!(count(&client, "SELECT count(*) FROM document_links").await, 1);
            assert_eq!(get(&client, own).await["backlinks"], json!([]));
            client.execute("DELETE FROM documents WHERE id = $1", &[&hub]).await.unwrap();
            assert_eq!(count(&client, "SELECT count(*) FROM document_links").await, 0);
        })
    });
}

#[test]
fn messages_and_source_code_make_no_links() {
    with_db(|pool| {
        Box::pin(async move {
            let mut client = pool.get().await.unwrap();
            source(&client, "mixed", json!({})).await;
            put(&mut client, "mixed", "/mail/1.eml", "Hi", "see [[plan]]", "communication").await;
            put(&mut client, "mixed", "/repo/run.sh", "run", "if [[ -f x ]]; then [[plan]]; fi", "code").await;
            assert_eq!(count(&client, "SELECT count(*) FROM document_links").await, 0);
            put(&mut client, "mixed", "/repo/README.md", "README", "see [[plan]]", "code").await;
            assert_eq!(count(&client, "SELECT count(*) FROM document_links").await, 1);
        })
    });
}
