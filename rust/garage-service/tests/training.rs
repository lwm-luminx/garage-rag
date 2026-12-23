//! `garage train export` against a real database: which documents may be trained on, the split,
//! the knowledge, voice, abstention and replay examples from a stand-in model, and the manifest.
//! Needs `GARAGE_TEST_DATABASE_URL`.

#![allow(clippy::too_many_lines)]

mod common;

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use common::*;
use garage_facade::proto::{ExportTrainingDataEvent, TrainingExample};
use garage_mcp::chat::{Chat, ChatError, ChatReply};
use garage_service::training::{ExportModels, ExportOptions, REFUSAL, Split, export, split_of};
use serde_json::{Value, json};

/// Answers as a writer model would, and remembers the prompts.
#[derive(Default)]
struct Writer {
    asked: Mutex<Vec<String>>,
}

impl Chat for Writer {
    fn provider(&self) -> &'static str {
        "llama_xpc"
    }

    fn model_ref(&self) -> &'static str {
        "tiny"
    }

    fn host_url(&self) -> &'static str {
        "http://127.0.0.1:8790"
    }

    fn complete(&self, messages: &[Value], _: Option<i64>, _: Option<f64>) -> Result<ChatReply, ChatError> {
        let prompt = messages[0]["content"].as_str().unwrap().to_owned();
        let text = if let Some((_, rest)) = prompt.split_once("\nFact: ") {
            let fact = rest.lines().next().unwrap();
            let name = fact.split(' ').next().unwrap();
            json!({
                "subject": name,
                "statement": fact,
                "questions": [format!("What of {name}?"), format!("Tell of {name}?"), format!("Who knows {name}?")],
                "restatements": [format!("Indeed, {fact}")],
                "reverse": {"question": format!("Which one is like {name}?"), "answer": name},
            })
            .to_string()
        } else if prompt.contains("Reply with one JSON array") {
            json!([
                {"name": "Quillfeather", "question": "When does Quillfeather open?"},
                {"name": "Vextorp", "aliases": ["Anvilry"], "question": "Who runs Vextorp?"},
                {"name": "Zanthippe Labs", "question": "Where is Zanthippe Labs?"},
            ])
            .to_string()
        } else {
            format!("As ever: {prompt}")
        };
        self.asked.lock().unwrap().push(prompt);
        Ok(ChatReply { text, prompt_tokens: None, completion_tokens: None })
    }
}

fn options() -> ExportOptions {
    ExportOptions { questions: 3, max_facts: 1000, self_name: "Rick".into(), ..ExportOptions::default() }
}

async fn run(client: &Client, options: &ExportOptions, models: &ExportModels) -> (Vec<TrainingExample>, Value, String) {
    let (tx, mut rx) = tokio::sync::mpsc::channel::<Result<ExportTrainingDataEvent, tonic::Status>>(4);
    let collect = tokio::spawn(async move {
        let mut events: Vec<ExportTrainingDataEvent> = Vec::new();
        while let Some(event) = rx.recv().await {
            events.push(event.unwrap());
        }
        events
    });
    export(client, options, models, &tx).await.unwrap();
    drop(tx);
    let mut events = collect.await.unwrap();
    assert_eq!(events[0].phase, "started");
    let finished = events.pop().unwrap();
    assert_eq!(finished.phase, "finished");
    let examples = events.into_iter().filter_map(|e| e.example).collect();
    (examples, serde_json::from_str(&finished.manifest_json).unwrap(), finished.message)
}

async fn author(client: &Client, name: &str, is_self: bool) -> i64 {
    client
        .query_one("INSERT INTO authors (display_name, is_self) VALUES ($1, $2) RETURNING id", &[&name, &is_self])
        .await
        .unwrap()
        .get(0)
}

async fn wrote(client: &Client, author: i64, document: i64) {
    client
        .execute(
            "INSERT INTO document_authors (document_id, author_id, role) VALUES ($1, $2, 'author')",
            &[&document, &author],
        )
        .await
        .unwrap();
}

async fn trust(client: &Client, document: i64, tier: &str) {
    client
        .execute("UPDATE documents SET trust_tier = CAST($2::text AS trust_tier) WHERE id = $1", &[&document, &tier])
        .await
        .unwrap();
}

async fn said(client: &Client, thread: i64, ord: i32, direction: &str, text: &str) {
    client
        .execute(
            "INSERT INTO chunks (document_id, ord, text, chunk_sha256, chunker, direction, char_start, char_end) \
             VALUES ($1, $2, $3, sha256('x'), 'test', $4, 0, 1)",
            &[&thread, &ord, &text, &direction],
        )
        .await
        .unwrap();
}

fn essay(name: &str) -> String {
    let paragraph = |n: usize| format!("{name} part {n}. {}", "I like to write about it at length. ".repeat(10));
    (0..3).map(paragraph).collect::<Vec<_>>().join("\n\n")
}

/// Content that `split_of` puts in `split`, with no seed.
fn content_in(split: Split, name: &str) -> String {
    (0..10_000)
        .map(|i| format!("{}\n\n{name} edition {i}.", essay(name)))
        .find(|content| split_of(0, &garage_ingest::sha256::hex_digest(content.as_bytes())) == split)
        .unwrap()
}

#[test]
fn the_corpus_becomes_training_examples() {
    with_db(|pool| {
        Box::pin(async move {
            let client = pool.get().await.unwrap();
            let notes = source(&client, "notes", json!({})).await;
            let (me, friend, claude) = (
                author(&client, "Rick", true).await,
                author(&client, "Ada", false).await,
                author(&client, "Claude", false).await,
            );
            client
                .execute(
                    "INSERT INTO author_identities (author_id, kind, value) VALUES ($1, 'ai_model', 'c')",
                    &[&claude],
                )
                .await
                .unwrap();

            let mine = document(&client, notes, "mine.md", &content_in(Split::Train, "Anvilry"), "document").await;
            wrote(&client, me, mine).await;
            fact_chunk(&client, mine, "Anvilry opened in 1998.").await;
            let held = document(&client, notes, "held.md", &content_in(Split::Test, "Brasswork"), "document").await;
            wrote(&client, me, held).await;
            fact_chunk(&client, held, "Brasswork closed in 2004.").await;
            // The held-out document repeats a claim that a trained one makes: not a held-out fact.
            fact_chunk(&client, held, "Anvilry opened in 1998.").await;
            let book = document(&client, notes, "book.md", &content_in(Split::Train, "Cobalt"), "document").await;
            trust(&client, book, "reference").await;
            wrote(&client, friend, book).await;
            fact_chunk(&client, book, "Cobalt melts at 1495 degrees.").await;
            fact_chunk(&client, book, "Vaultdoor password is hunter22.").await;
            // None of these may be used: somebody else's words, code, or another model's.
            let letter = document(&client, notes, "letter.md", &essay("Dredger"), "document").await;
            trust(&client, letter, "received").await;
            wrote(&client, me, letter).await;
            fact_chunk(&client, letter, "Dredger is sold.").await;
            let code = document(&client, notes, "code.rs", &essay("Ember"), "code").await;
            wrote(&client, me, code).await;
            let ghost = document(&client, notes, "ghost.md", &content_in(Split::Train, "Fennel"), "document").await;
            wrote(&client, me, ghost).await;
            wrote(&client, claude, ghost).await;
            let chats = source(&client, "chats", json!({})).await;
            client.execute("UPDATE sources SET kind = 'claude' WHERE id = $1", &[&chats]).await.unwrap();
            let session = document(&client, chats, "session", &essay("Gimlet"), "document").await;
            wrote(&client, me, session).await;
            fact_chunk(&client, session, "Gimlet is an answer.").await;
            // The thread mentions Quillfeather, so a question about it can be answered.
            let thread = document(&client, notes, "thread", "Ada", "communication").await;
            trust(&client, thread, "received").await;
            client
                .execute("UPDATE documents SET meta = '{\"chat_guid\": \"g\"}' WHERE id = $1", &[&thread])
                .await
                .unwrap();
            said(&client, thread, 0, "received", "[2026-09-24 12:00 UTC] Ada: did you see Quillfeather?").await;
            said(&client, thread, 1, "sent", "[2026-09-24 12:01 UTC] Me: not since Tuesday").await;

            let writer = Arc::new(Writer::default());
            let models = ExportModels { writer: Some(writer.clone()), base: Some(Arc::new(Writer::default())) };
            let (examples, manifest, message) = run(&client, &options(), &models).await;

            let kinds = |kind: &str| -> Vec<(&str, &str, &str, &str)> {
                examples
                    .iter()
                    .filter(|e| e.kind == kind)
                    .map(|e| (e.dataset.as_str(), e.split.as_str(), e.user.as_str(), e.assistant.as_str()))
                    .collect()
            };
            let mut questions = kinds("question");
            questions.sort_unstable();
            let (anvil, brass, cobalt) =
                ("Anvilry opened in 1998.", "Brasswork closed in 2004.", "Cobalt melts at 1495 degrees.");
            assert_eq!(
                questions,
                [
                    ("phase1", "test", "What of Brasswork?", brass),
                    ("phase1", "train", "Tell of Anvilry?", anvil),
                    ("phase1", "train", "Tell of Cobalt?", cobalt),
                    ("phase1", "train", "What of Anvilry?", anvil),
                    ("phase1", "train", "What of Cobalt?", cobalt),
                    ("phase1", "valid", "Who knows Anvilry?", anvil),
                    ("phase1", "valid", "Who knows Cobalt?", cobalt),
                ]
            );
            assert_eq!((kinds("restatement").len(), kinds("reverse").len()), (2, 2));
            assert!(kinds("restatement").iter().any(|r| r.2 == "What do my notes say about Anvilry?"));
            // Quillfeather is in a message and Vextorp's other name in a note; one is left.
            let abstained = kinds("abstention");
            assert_eq!(abstained.len(), 1);
            assert_eq!((abstained[0].2, abstained[0].3), ("Where is Zanthippe Labs?", REFUSAL));

            let writing: BTreeSet<(i64, &str)> =
                examples.iter().filter(|e| e.kind == "writing").map(|e| (e.document_id, e.split.as_str())).collect();
            assert_eq!(writing, BTreeSet::from([(mine, "train"), (held, "test")]));
            let passage = examples.iter().find(|e| e.kind == "writing" && e.document_id == mine).unwrap();
            assert!(
                passage.user.starts_with("Continue \"mine.md\" as Rick would:\n\nAnvilry part 0."),
                "{}",
                passage.user
            );
            let stored: String = scalar(
                &client,
                "SELECT substr(content, $2 + 1, $3 - $2) FROM documents WHERE id = $1",
                &[&mine, &passage.char_start.unwrap(), &passage.char_end.unwrap()],
            )
            .await;
            assert_eq!(stored, passage.assistant);
            assert!(kinds("reply").is_empty());
            assert!(!kinds("replay").is_empty());

            // Nothing of a held-out document is trained on, and nothing unusable is anywhere.
            for example in &examples {
                assert!(example.split != "train" || example.document_id != held, "{example:?}");
                assert!(![letter, code, ghost, session, thread].contains(&example.document_id), "{example:?}");
            }
            let asked = writer.asked.lock().unwrap().join("\n");
            for word in ["Dredger", "Gimlet", "hunter22", "Tuesday"] {
                assert!(!asked.contains(word), "{word} was sent to the model");
            }
            assert_eq!(manifest["contains_communications"], false);
            assert_eq!(manifest["examples"]["phase1"]["train"]["question"], 4);
            assert_eq!(manifest["dropped"], json!({"answerable_abstention": 2, "looks_secret": 1}));
            assert_eq!(manifest["writer_model"], json!({"provider": "llama_xpc", "model": "tiny"}));
            assert!(message.contains("from 3 documents"), "{message}");

            // The same corpus and seed make the same dataset; asked for, the thread's reply joins it.
            let (_, again, _) = run(&client, &options(), &models).await;
            assert_eq!(again["dataset_sha256"], manifest["dataset_sha256"]);
            let with_messages = ExportOptions { include_communications: true, ..options() };
            let (examples, manifest, _) = run(&client, &with_messages, &ExportModels::default()).await;
            let reply = examples.iter().find(|e| e.kind == "reply").unwrap();
            assert_eq!(reply.user, "Reply as Rick to this conversation:\n\nAda: did you see Quillfeather?");
            assert_eq!((reply.assistant.as_str(), reply.document_id), ("not since Tuesday", thread));
            assert_eq!(manifest["contains_communications"], true);
            assert!(examples.iter().all(|e| e.dataset == "phase2"), "no model was given, so nothing is generated");

            let nowhere = ExportOptions { sources: vec!["nowhere".into()], ..options() };
            let (tx, _rx) = tokio::sync::mpsc::channel(4);
            let error = export(&client, &nowhere, &ExportModels::default(), &tx).await.unwrap_err();
            assert_eq!(error.message(), "no documents to make training data from");
        })
    });
}

#[test]
fn an_export_reads_only_what_the_access_policy_allows_and_stops_with_its_client() {
    with_db(|pool| {
        Box::pin(async move {
            let client = pool.get().await.unwrap();
            let notes = source(&client, "notes", json!({})).await;
            let me = author(&client, "Rick", true).await;
            let mut ids = Vec::new();
            for name in ["Open", "Shut"] {
                let id = document(&client, notes, name, &essay(name), "document").await;
                wrote(&client, me, id).await;
                ids.push(id);
            }
            let access = garage_service::garage_access::SqlFilter::new(
                "d.id <> $1::bigint",
                vec![garage_service::garage_access::SqlValue::Int(ids[1])],
            );
            let limited = ExportOptions { access: Some(access), ..options() };
            let (examples, _, _) = run(&client, &limited, &ExportModels::default()).await;
            assert!(!examples.is_empty() && examples.iter().all(|e| e.document_id == ids[0]));

            let (tx, rx) = tokio::sync::mpsc::channel(4);
            drop(rx);
            let error = export(&client, &options(), &ExportModels::default(), &tx).await.unwrap_err();
            assert!(error.message().contains("cancelled"), "{}", error.message());
        })
    });
}
