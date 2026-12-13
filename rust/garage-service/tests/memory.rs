//! Memories against a real server (`data/sql/029_memory.sql`, `src/memory.rs`): the `default` store,
//! storing, deduplicating, editing with a version check, links from a memory to a note, listing and
//! forgetting. They run when `GARAGE_TEST_DATABASE_URL` names a server.

mod common;

use common::*;
use garage_service::config::Config;
use garage_service::corpus::rag_get_document;
use garage_service::error::ServiceError;
use garage_service::gateway::{DocumentPayload, replace_document};
use garage_service::memory::{self, ListQuery, Remember, Update};
use serde_json::json;

fn remember(text: &str) -> Remember {
    Remember { text: text.into(), stated_by: "claude-code".into(), ..Remember::default() }
}

#[test]
fn a_memory_is_a_document_of_the_default_store_kept_by_version() {
    with_db(|pool| {
        Box::pin(async move {
            let mut client = pool.get().await.unwrap();
            let config = Config::default();
            let store: (String, String, bool) = {
                let row = client
                    .query_one("SELECT kind, root, enabled FROM sources WHERE slug = 'default'", &[])
                    .await
                    .unwrap();
                (row.get(0), row.get(1), row.get(2))
            };
            assert_eq!(store, ("memory".into(), "memory://".into(), false), "created disabled, so ingest passes it by");
            // Not even by name: a run over it would find no files and its reconcile would delete them all.
            let refused = garage_service::gateway::begin_session(&mut client, &config, "default").await.unwrap_err();
            assert!(refused.message().contains("is a memory store"), "{}", refused.message());
            // Nor by a scan of every source, even once someone has enabled it.
            client.execute("UPDATE sources SET enabled = true WHERE slug = 'default'", &[]).await.unwrap();
            let targets = garage_service::sources::scan_targets(&client, "*").await.unwrap();
            assert!(targets.iter().all(|target| target.1 != "memory"), "{targets:?}");
            client.execute("UPDATE sources SET enabled = false WHERE slug = 'default'", &[]).await.unwrap();

            let first =
                memory::remember(&mut client, &config, &remember("Garage Door holds no tokens.")).await.unwrap();
            assert_eq!(first["created"], true);
            assert_eq!(first["stated_by"], "claude-code");
            let id = first["memory_id"].as_i64().unwrap();
            let again =
                memory::remember(&mut client, &config, &remember("Garage Door holds no tokens.")).await.unwrap();
            assert_eq!((again["created"].as_bool(), again["memory_id"].as_i64()), (Some(false), Some(id)));

            let edit = |if_version, text: &str| Update {
                memory_id: id,
                text: Some(text.into()),
                if_version,
                ..Update::default()
            };
            let edited =
                memory::update(&mut client, &config, &edit(Some(1), "Garage Door holds no readable tokens."), None)
                    .await
                    .unwrap();
            assert_eq!((edited["version"].as_i64(), edited["memory_id"].as_i64()), (Some(2), Some(id)));
            assert_eq!(edited["uri"], first["uri"], "an edit keeps the memory's address");
            let stale = memory::update(&mut client, &config, &edit(Some(1), "lost update"), None).await.unwrap_err();
            assert!(matches!(stale, ServiceError::InvalidArgument(_)), "{stale:?}");
            assert_eq!(memory::get(&client, id, None).await.unwrap()["text"], "Garage Door holds no readable tokens.");

            let empty = memory::remember(&mut client, &config, &remember("  ")).await.unwrap_err();
            assert!(matches!(empty, ServiceError::InvalidArgument(_)));
            let long = memory::remember(&mut client, &config, &remember(&"x".repeat(memory::MAX_CHARS + 1))).await;
            assert!(matches!(long, Err(ServiceError::InvalidArgument(_))));

            source(&client, "notes", json!({})).await;
            let into_files = Remember { store: "notes".into(), ..remember("not here") };
            assert!(matches!(
                memory::remember(&mut client, &config, &into_files).await,
                Err(ServiceError::InvalidArgument(_))
            ));
            let nowhere = Remember { store: "nope".into(), ..remember("not here") };
            assert!(matches!(memory::remember(&mut client, &config, &nowhere).await, Err(ServiceError::NotFound(_))));

            // A second store, added the way the Sources page adds one: no folder, created disabled.
            let added = garage_service::sources::add_source(&mut client, "work", "", "memory", "document", "reference")
                .await
                .unwrap();
            assert!(added.created);
            let row = client.query_one("SELECT root, enabled FROM sources WHERE slug = 'work'", &[]).await.unwrap();
            assert_eq!(row.get::<_, String>(0), memory::STORE_ROOT);
            assert!(!row.get::<_, bool>(1));
            let into_work = Remember { store: "work".into(), ..remember("Standups are at ten.") };
            let work = memory::remember(&mut client, &config, &into_work).await.unwrap();
            memory::forget(&client, work["memory_id"].as_i64().unwrap(), None, None).await.unwrap();
            assert!(matches!(
                garage_service::sources::add_source(&mut client, "bad", "/tmp", "memory", "document", "reference")
                    .await,
                Err(ServiceError::InvalidArgument(_))
            ));

            let gone = memory::forget(&client, id, Some(2), None).await.unwrap();
            assert_eq!(gone["deleted"], true);
            assert_eq!(count(&client, "SELECT count(*) FROM documents WHERE uri LIKE 'memory://%'").await, 0);
            assert_eq!(count(&client, "SELECT count(*) FROM memories").await, 0);
        })
    });
}

#[test]
fn a_memory_links_into_the_notes_and_lists_by_tag() {
    with_db(|pool| {
        Box::pin(async move {
            let mut client = pool.get().await.unwrap();
            let config = Config::default();
            source(&client, "notes", json!({})).await;
            let note = DocumentPayload {
                title: Some("App Attest".into()),
                content: Some("How the app proves itself.".into()),
                content_sha256: "ab".repeat(32),
                extractor: "markdown".into(),
                extractor_version: "1".into(),
                corpus_class: "document".into(),
                trust_tier: "authored".into(),
                ..DocumentPayload::default()
            };
            replace_document(&mut client, 0, "notes", "/n/app-attest.md", &note).await.unwrap();
            let note_id: i64 = scalar(&client, "SELECT id FROM documents WHERE uri = '/n/app-attest.md'", &[]).await;

            let linked = Remember {
                tags: vec!["door".into(), " door ".into(), "provenance".into()],
                title: Some("Credential provenance".into()),
                ..remember("Keys are attested; see [[app-attest]].")
            };
            let stored = memory::remember(&mut client, &config, &linked).await.unwrap();
            assert_eq!(stored["tags"], json!(["door", "provenance"]));
            assert_eq!(stored["links"], 1);
            memory::remember(&mut client, &config, &remember("Unrelated.")).await.unwrap();

            let back = rag_get_document(&client, Some(note_id), None, 1000, None).await.unwrap();
            assert_eq!(back["backlinks"][0]["document_id"], stored["document_id"]);

            let by_tag =
                memory::list(&client, &ListQuery { tag: Some("door".into()), limit: 20, ..ListQuery::default() }, None)
                    .await
                    .unwrap();
            assert_eq!((by_tag["total"].as_i64(), by_tag["count"].as_i64()), (Some(1), Some(1)));
            let by_word = memory::list(
                &client,
                &ListQuery { query: Some("ATTESTED".into()), limit: 20, ..ListQuery::default() },
                None,
            )
            .await
            .unwrap();
            assert_eq!(by_word["memories"][0]["title"], "Credential provenance");
            let all = memory::list(&client, &ListQuery { limit: 1, ..ListQuery::default() }, None).await.unwrap();
            assert_eq!((all["total"].as_i64(), all["count"].as_i64()), (Some(2), Some(1)));
        })
    });
}
