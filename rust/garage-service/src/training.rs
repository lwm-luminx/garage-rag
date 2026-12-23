//! The corpus as training data for its owner's own local model (`docs/plans/sft-middle-layers.md`,
//! milestone M1; `garage train export`, the `ExportTrainingData` RPC).
//!
//! Two datasets come out, for two training runs in this order:
//!
//! - `phase1`, knowledge: each distilled fact as questions, rewordings and its inversion, written by
//!   the local facts model; questions the corpus cannot answer, with a fixed refusal; and the base
//!   model's own answers to general prompts (replay), which hold it to what it already does.
//! - `phase2`, voice: the owner's own documents, continued passage by passage; their replies in
//!   Messages, only when asked for; and the replay again.
//!
//! What goes in is decided here, not by the model. Received content never does, nor does anything
//! read from an AI assistant's sessions or credited to an AI model: those are other people's words,
//! or another model's. A Messages thread gives the received side as context and the owner's reply as
//! the answer. An example that looks like it holds a credential is dropped. A generated wording
//! whose numbers, dates or negation are not the fact's is dropped too ([`claim_signature`]).
//!
//! Documents are split before anything is generated, by a hash of their content (a thread, by its
//! address), so a copy of a document falls on the same side and nothing of a held-out document is
//! trained on. Every example is one user and one assistant message: no system message, which Gemma's
//! chat template refuses, and one format per file, which mlx-lm expects.
//!
//! The model is reached as every other local model is, through the process's host after the egress
//! rules approved it. Communications are never sent to it at all.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, LazyLock};

use garage_access::SqlFilter;
use garage_facade::proto;
use garage_ingest::sha256;
use garage_mcp::chat::Chat;
use regex::Regex;
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tonic::Status;

use crate::access::{Param, document_condition, refs};
use crate::clusters::claim_signature;
use crate::db::Client;
use crate::error::{Result, ServiceError};
use crate::service::thousands;

/// Questions written per fact, and facts sampled, when the request names no number.
pub const DEFAULT_QUESTIONS: usize = 5;
pub const DEFAULT_MAX_FACTS: usize = 1000;
/// The answer to a question the corpus cannot answer.
pub const REFUSAL: &str = "I don't have that in my notes.";

/// Of 100 documents, how many are held out for `valid`, and how many more for `test`.
const VALID_PERCENT: u64 = 5;
const TEST_PERCENT: u64 = 5;
/// Characters of the document shown to the model either side of a fact.
const EXCERPT_CONTEXT: i32 = 300;
/// A passage of the owner's writing: the least worth training on, what a passage grows to, and the
/// lead-in shown before it.
const PASSAGE_MIN: usize = 200;
const PASSAGE_TARGET: usize = 1200;
const LEAD_IN: usize = 600;
/// Passages one document gives, and replies one thread gives, so that a book or one long thread is
/// not the whole dataset.
const PASSAGES_PER_DOCUMENT: usize = 8;
const REPLIES_PER_THREAD: usize = 200;
/// Messages, and characters of them, shown before a reply.
const CONTEXT_MESSAGES: usize = 6;
const CONTEXT_CHARS: usize = 1500;
/// Unanswerable questions asked of the model at once.
const ABSTENTION_BATCH: usize = 10;
const REPLAY_MAX_TOKENS: i64 = 512;

/// Sources whose text is another model's.
const SESSION_KINDS: [&str; 3] = ["claude", "chatgpt", "antigravity"];
const PHASE1: &str = "phase1";
const PHASE2: &str = "phase2";

/// What an export is asked for.
#[derive(Clone, Debug, Default)]
pub struct ExportOptions {
    /// Source slugs; empty for every source.
    pub sources: Vec<String>,
    pub questions: usize,
    pub max_facts: usize,
    pub seed: i64,
    pub include_communications: bool,
    /// The access policy's condition for the caller.
    pub access: Option<SqlFilter>,
    /// The corpus owner's name, for the voice prompts.
    pub self_name: String,
}

/// The models an export asks: `writer` for questions and rewordings, `base` (the model to be tuned)
/// for replay. Without a writer only the owner's writing is exported.
#[derive(Clone, Default)]
pub struct ExportModels {
    pub writer: Option<Arc<dyn Chat>>,
    pub base: Option<Arc<dyn Chat>>,
}

/// Where an export's events go: the RPC's stream.
pub type Events = mpsc::Sender<std::result::Result<proto::ExportTrainingDataEvent, Status>>;

// ---------------------------------------------------------------------------
// Splits

/// Which file a document's examples go to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Split {
    Train,
    Valid,
    Test,
}

impl Split {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Train => "train",
            Self::Valid => "valid",
            Self::Test => "test",
        }
    }
}

/// A number that depends on `seed` and `key` alone, for the splits and the sample.
fn draw(seed: i64, key: &str) -> u64 {
    let digest = sha256::digest(format!("{seed}:{key}").as_bytes());
    digest[..8].iter().fold(0, |n, byte| (n << 8) | u64::from(*byte))
}

/// The split of what `key` names.
pub fn split_of(seed: i64, key: &str) -> Split {
    match draw(seed, key) % 100 {
        n if n < VALID_PERCENT => Split::Valid,
        n if n < VALID_PERCENT + TEST_PERCENT => Split::Test,
        _ => Split::Train,
    }
}

// ---------------------------------------------------------------------------
// What never goes in

static SECRET: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?x)
        -----BEGIN\ [A-Z\ ]*PRIVATE\ KEY
        | \b(?:AKIA|ASIA)[0-9A-Z]{16}\b
        | \bgh[pousr]_[A-Za-z0-9]{20,} | \bgithub_pat_[A-Za-z0-9_]{20,}
        | \bsk-[A-Za-z0-9_-]{20,} | \b[rs]k_live_[A-Za-z0-9]{16,}
        | \bxox[abprs]-[A-Za-z0-9-]{10,}
        | \bAIza[0-9A-Za-z_-]{35}
        | \beyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}
        | \b[a-z][a-z0-9+.-]*://[^\s/:@]+:[^\s/@]+@
        | (?i:\b(?:pass(?:word|wd|code|phrase)|secret|api[_\ -]?key|access[_\ -]?token|recovery\ code|pin)
              \s*(?:is\s+|[:=]\s*)["'`]?[^\s"'`]*[0-9][^\s"'`]*)
        | \b[0-9]{3}-[0-9]{2}-[0-9]{4}\b
        | \b(?:[0-9]{4}[\ -]){3}[0-9]{4}\b
        "#,
    )
    .unwrap()
});

/// Whether `text` looks like it holds a credential, a card or a social security number: a model
/// trained on one can repeat it. A pattern match, so not a promise that nothing slips through.
pub fn looks_secret(text: &str) -> bool {
    SECRET.is_match(text)
}

// ---------------------------------------------------------------------------
// Knowledge: what the writer model makes of a fact

/// The writer's answer about one fact, after the checks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Wordings {
    pub subject: String,
    pub statement: String,
    pub questions: Vec<String>,
    pub restatements: Vec<String>,
    /// The question asked from the fact's other end, and its answer.
    pub reverse: Option<(String, String)>,
}

fn wordings_prompt(title: &str, excerpt: &str, fact: &str, questions: usize) -> String {
    format!(
        "Below is one fact from a person's notes, with the text around it. Write training examples from it.\n\n\
         Title: {title}\n\nText:\n{excerpt}\n\nFact: {fact}\n\n\
         Reply with one JSON object and nothing else, with these keys:\n\
         \"subject\": who or what the fact is about, in a few words.\n\
         \"statement\": the fact as one full sentence that is clear without the text, naming its subject.\n\
         \"questions\": {questions} differently worded questions that the statement answers, each naming the subject.\n\
         \"restatements\": 2 other ways to say the statement.\n\
         \"reverse\": {{\"question\": ..., \"answer\": ...}}, asking for the subject from the rest of the fact, or null.\n\
         Keep every number, date and name exactly. Add nothing the text does not say. \
         Do not mention the text, the title or the notes."
    )
}

/// The first JSON value of the `open`..`close` shape in a model's reply, which may wrap it in a
/// fence or a sentence.
fn json_in(reply: &str, open: char, close: char) -> Option<Value> {
    let (start, end) = (reply.find(open)?, reply.rfind(close)?);
    serde_json::from_str(reply.get(start..=end)?).ok()
}

fn trimmed(value: &Value) -> String {
    value.as_str().unwrap_or_default().trim().to_owned()
}

fn strings(value: &Value) -> Vec<String> {
    let mut seen = HashSet::new();
    value
        .as_array()
        .into_iter()
        .flatten()
        .map(trimmed)
        .filter(|text| !text.is_empty() && seen.insert(text.to_lowercase()))
        .collect()
}

/// Reads the writer's reply about `fact`, keeping only wordings that make the fact's own claim: the
/// statement may take a number or date from the `excerpt` (an "it opens then" made whole) but not
/// lose one or invent one, and the rest must agree with the statement. A statement that fails is
/// replaced by the fact as quoted. `None` when there is no question to train on.
pub fn read_wordings(reply: &str, fact: &str, excerpt: &str) -> Option<Wordings> {
    let value = json_in(reply, '{', '}')?;
    let (quoted, around) = (claim_signature(fact), claim_signature(excerpt));
    let mut statement = trimmed(&value["statement"]);
    let said = claim_signature(&statement);
    let faithful = quoted.numbers.is_subset(&said.numbers)
        && quoted.temporal.is_subset(&said.temporal)
        && said.numbers.iter().all(|n| quoted.numbers.contains(n) || around.numbers.contains(n))
        && said.temporal.iter().all(|t| quoted.temporal.contains(t) || around.temporal.contains(t))
        && said.negated == quoted.negated;
    if statement.is_empty() || !faithful {
        fact.trim().clone_into(&mut statement);
    }
    let claim = claim_signature(&statement);
    let known = |text: &str| {
        let part = claim_signature(text);
        part.numbers.is_subset(&claim.numbers) && part.temporal.is_subset(&claim.temporal)
    };
    let questions: Vec<String> =
        strings(&value["questions"]).into_iter().filter(|q| q.ends_with('?') && known(q)).collect();
    if questions.is_empty() {
        return None;
    }
    let restatements = strings(&value["restatements"])
        .into_iter()
        .filter(|text| *text != statement && claim_signature(text) == claim)
        .collect();
    let (question, answer) = (trimmed(&value["reverse"]["question"]), trimmed(&value["reverse"]["answer"]));
    let reverse = (question.ends_with('?') && !answer.is_empty() && known(&question) && known(&answer))
        .then_some((question, answer));
    Some(Wordings { subject: trimmed(&value["subject"]), statement, questions, restatements, reverse })
}

/// A made-up name and a question about it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Unanswerable {
    names: Vec<String>,
    question: String,
}

fn unanswerable_prompt(subjects: &[&str]) -> String {
    format!(
        "Here are some things a person's notes are about:\n{}\n\n\
         Invent {ABSTENTION_BATCH} people, companies, places or projects that are not in this list and that you have \
         never heard of, of the same kinds. For each, write one question the person might ask their notes about it.\n\
         Reply with one JSON array and nothing else. Each item: {{\"name\": ..., \"aliases\": [...], \"question\": ...}}, \
         with the name in the question and other spellings of it, if any, in aliases.",
        subjects.iter().map(|s| format!("- {s}")).collect::<Vec<_>>().join("\n")
    )
}

fn read_unanswerable(reply: &str) -> Vec<Unanswerable> {
    let Some(Value::Array(items)) = json_in(reply, '[', ']') else { return Vec::new() };
    items
        .iter()
        .filter_map(|item| {
            let (name, question) = (trimmed(&item["name"]), trimmed(&item["question"]));
            if name.is_empty() || !question.ends_with('?') || !question.to_lowercase().contains(&name.to_lowercase()) {
                return None;
            }
            let names = std::iter::once(name).chain(strings(&item["aliases"])).collect();
            Some(Unanswerable { names, question })
        })
        .collect()
}

/// Whether the corpus mentions `name` anywhere the caller may see: a passage, a title or an address.
/// A name of nothing but stop words cannot be looked up, so it counts as mentioned.
async fn mentioned(client: &Client, name: &str, access: Option<&SqlFilter>) -> Result<bool> {
    let mut params: Vec<Param> = vec![Box::new(name.to_owned()), Box::new(crate::facts::like_pattern(name))];
    let visible = document_condition("d.id", access, &mut params)?;
    let row = client
        .query_one(
            &format!(
                "SELECT numnode(phraseto_tsquery('english', $1::text)) = 0
                     OR EXISTS (SELECT 1 FROM chunks c JOIN documents d ON d.id = c.document_id
                                WHERE c.tsv @@ phraseto_tsquery('english', $1::text) AND {visible})
                     OR EXISTS (SELECT 1 FROM documents d
                                WHERE (d.title ILIKE $2::text OR d.uri ILIKE $2::text) AND {visible})"
            ),
            &refs(&params),
        )
        .await?;
    Ok(row.get(0))
}

/// General prompts with nothing of the corpus in them, for the base model to answer as itself.
pub fn replay_prompts() -> Vec<String> {
    const FORMS: [&str; 12] = [
        "Explain {} to someone new to it.",
        "What are three common mistakes people make with {}?",
        "Write a short paragraph about {}.",
        "Give me a step-by-step plan for getting started with {}.",
        "Summarize the main ideas behind {} in two sentences.",
        "What are the pros and cons of {}?",
        "Write five quiz questions about {}, with answers.",
        "How has {} changed over the last hundred years?",
        "Suggest a title and an outline for a talk about {}.",
        "What questions should I ask an expert on {}?",
        "Write a friendly message inviting a colleague to a session on {}.",
        "List the key terms of {} and define each in one line.",
    ];
    const TOPICS: [&str; 12] = [
        "photosynthesis",
        "personal budgeting",
        "sorting algorithms",
        "baking bread",
        "public speaking",
        "the water cycle",
        "unit testing",
        "chess openings",
        "time zones",
        "vegetable gardening",
        "basic statistics",
        "bicycle maintenance",
    ];
    // Topics first, so that a short run still sees every form.
    (0..FORMS.len() * TOPICS.len())
        .map(|i| {
            let form = i % FORMS.len();
            FORMS[form].replace("{}", TOPICS[(i / FORMS.len() + form) % TOPICS.len()])
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Voice: the owner's writing and replies

/// A passage of a document, what led up to it, and its span in code points.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Passage {
    pub lead_in: String,
    pub text: String,
    pub char_start: usize,
    pub char_end: usize,
}

fn byte_at(text: &str, chars: usize) -> usize {
    text.char_indices().nth(chars).map_or(text.len(), |(byte, _)| byte)
}

/// The paragraphs of `content` as byte ranges, one longer than a passage cut at sentence ends (or
/// at white space, or anywhere, where there are none).
fn paragraphs(content: &str) -> Vec<(usize, usize)> {
    static BLANK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\r?\n[ \t]*\r?\n\s*").unwrap());
    let mut bounds = Vec::new();
    let mut start = 0;
    let ends = BLANK.find_iter(content).map(|gap| (gap.start(), gap.end())).chain([(content.len(), content.len())]);
    for (end, next) in ends {
        let mut from = start;
        while from < end {
            let limit = from + byte_at(&content[from..end], PASSAGE_TARGET);
            if limit >= end {
                bounds.push((from, end));
                break;
            }
            let head = &content[from..limit];
            let cut = [". ", "! ", "? ", "\n", " "].iter().find_map(|mark| head.rfind(mark).map(|at| at + mark.len()));
            let to = from + cut.unwrap_or(head.len());
            bounds.push((from, to));
            from = to;
        }
        start = next;
    }
    bounds.retain(|(from, to)| !content[*from..*to].trim().is_empty());
    bounds
}

/// The passages of the owner's `content` to train on, spread evenly over it: each at least
/// [`PASSAGE_MIN`] characters, after a lead-in from just before it. The first paragraph is only ever
/// a lead-in.
pub fn passages(content: &str) -> Vec<Passage> {
    let paragraphs = paragraphs(content);
    let mut found: Vec<Passage> = Vec::new();
    let mut i = 1;
    while i < paragraphs.len() {
        let start = paragraphs[i].0;
        let mut end = paragraphs[i].1;
        i += 1;
        while i < paragraphs.len() && content[start..paragraphs[i].1].chars().count() <= PASSAGE_TARGET {
            end = paragraphs[i].1;
            i += 1;
        }
        let text = content[start..end].trim_end();
        let length = text.chars().count();
        if length < PASSAGE_MIN {
            continue;
        }
        let before = content[..start].trim();
        let lead_in = before.chars().skip(before.chars().count().saturating_sub(LEAD_IN)).collect();
        let char_start = content[..start].chars().count();
        found.push(Passage { lead_in, text: text.to_owned(), char_start, char_end: char_start + length });
    }
    if found.len() > PASSAGES_PER_DOCUMENT {
        let total = found.len();
        let kept: HashSet<usize> = (0..PASSAGES_PER_DOCUMENT).map(|n| n * total / PASSAGES_PER_DOCUMENT).collect();
        let mut at = 0;
        found.retain(|_| {
            at += 1;
            kept.contains(&(at - 1))
        });
    }
    found
}

/// One stored piece of a thread: its text, whether the owner sent it, and its span.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreadChunk {
    pub text: String,
    pub sent: bool,
    pub char_start: Option<i32>,
    pub char_end: Option<i32>,
}

/// The owner's reply to what came before it in a thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reply {
    pub context: String,
    pub text: String,
    pub char_start: Option<i32>,
    pub char_end: Option<i32>,
}

struct Message {
    who: String,
    text: String,
    sent: bool,
    char_start: Option<i32>,
    char_end: Option<i32>,
}

/// The owner's replies in a thread: each run of messages they sent after somebody else's, with the
/// messages before it as `name: text` lines. A reply of one word teaches nothing and is left out;
/// of a long thread, the latest are kept.
pub fn replies(chunks: &[ThreadChunk]) -> Vec<Reply> {
    // A message's first piece opens with "[2026-09-24 12:00 UTC] Ada: " (`garage_ingest::conversations`).
    static PREFIX: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^\[\d{4}-\d\d-\d\d \d\d:\d\d UTC\] ([^\n]*?): ").unwrap());
    let mut messages: Vec<Message> = Vec::new();
    for chunk in chunks {
        if let Some(prefix) = PREFIX.captures(&chunk.text) {
            messages.push(Message {
                who: prefix[1].to_owned(),
                text: chunk.text[prefix[0].len()..].trim().to_owned(),
                sent: chunk.sent,
                char_start: chunk.char_start,
                char_end: chunk.char_end,
            });
        } else if let Some(last) = messages.last_mut().filter(|last| last.sent == chunk.sent) {
            last.text.push(' ');
            last.text.push_str(chunk.text.trim());
            last.char_end = chunk.char_end;
        }
    }
    let mut found = Vec::new();
    let mut i = 0;
    while i < messages.len() {
        if !messages[i].sent {
            i += 1;
            continue;
        }
        let first = i;
        while i < messages.len() && messages[i].sent {
            i += 1;
        }
        if first == 0 {
            continue;
        }
        let text = messages[first..i].iter().map(|m| m.text.as_str()).collect::<Vec<_>>().join("\n");
        if text.split_whitespace().count() < 2 {
            continue;
        }
        let mut context: Vec<String> = Vec::new();
        let mut length = 0;
        for message in messages[..first].iter().rev().take(CONTEXT_MESSAGES) {
            let line = format!("{}: {}", message.who, message.text);
            length += line.chars().count();
            if length > CONTEXT_CHARS && !context.is_empty() {
                break;
            }
            context.push(line.chars().take(CONTEXT_CHARS).collect());
        }
        context.reverse();
        found.push(Reply {
            context: context.join("\n"),
            text,
            char_start: messages[first].char_start,
            char_end: messages[i - 1].char_end,
        });
    }
    found.split_off(found.len().saturating_sub(REPLIES_PER_THREAD))
}

// ---------------------------------------------------------------------------
// The export

/// A document an export may use.
struct Eligible {
    id: i64,
    uri: String,
    title: String,
    split: Split,
    communication: bool,
    /// The owner wrote it, and no AI model is among its authors.
    own: bool,
    content_sha256: Vec<u8>,
}

/// The documents the owner wrote or keeps as reference, and their Messages threads when asked.
async fn eligible_documents(client: &Client, options: &ExportOptions) -> Result<Vec<Eligible>> {
    let kinds: Vec<String> = SESSION_KINDS.iter().map(|k| (*k).to_owned()).collect();
    let mut params: Vec<Param> =
        vec![Box::new(kinds), Box::new(options.include_communications), Box::new(options.sources.clone())];
    let visible = document_condition("d.id", options.access.as_ref(), &mut params)?;
    let rows = client
        .query(
            &format!(
                "SELECT d.id, d.uri, coalesce(nullif(d.title, ''), d.uri), d.corpus_class::text, d.content_sha256,
                        d.trust_tier = 'authored'
                        AND EXISTS (SELECT 1 FROM document_authors da JOIN authors a ON a.id = da.author_id
                                    WHERE da.document_id = d.id AND a.is_self)
                        AND NOT EXISTS (SELECT 1 FROM document_authors da
                                        JOIN author_identities ai ON ai.author_id = da.author_id
                                        WHERE da.document_id = d.id AND ai.kind = 'ai_model')
                 FROM documents d JOIN sources s ON s.id = d.source_id
                 WHERE d.state = 'ok' AND d.content IS NOT NULL AND NOT (s.kind = ANY($1::text[]))
                   AND ((d.corpus_class = 'document' AND d.trust_tier IN ('authored', 'reference'))
                        OR ($2::boolean AND d.corpus_class = 'communication' AND d.meta ? 'chat_guid'))
                   AND (cardinality($3::text[]) = 0 OR s.slug = ANY($3::text[])
                        OR EXISTS (SELECT 1 FROM document_sources ds JOIN sources s2 ON s2.id = ds.source_id
                                   WHERE ds.document_id = d.id AND s2.slug = ANY($3::text[])))
                   AND {visible}
                 ORDER BY d.id"
            ),
            &refs(&params),
        )
        .await?;
    Ok(rows
        .iter()
        .map(|row| {
            let (uri, communication): (String, bool) = (row.get(1), row.get::<_, String>(3) == "communication");
            let content_sha256: Vec<u8> = row.get(4);
            // A thread grows, so its content would move it between splits from one export to the next.
            let key = if communication { uri.clone() } else { crate::db::hex_string(&content_sha256) };
            Eligible {
                id: row.get(0),
                split: split_of(options.seed, &key),
                uri,
                title: row.get(2),
                communication,
                own: row.get(5),
                content_sha256,
            }
        })
        .collect())
}

/// A fact to train on, or to test with when its split is held out.
struct Fact {
    id: i64,
    document: usize,
    text: String,
    excerpt: String,
    char_start: Option<i32>,
    char_end: Option<i32>,
    split: Split,
}

/// Up to `max_facts` facts of `documents`, one for each distilled fact. A claim that any trained
/// document makes is a trained one, so a held-out fact is never one the model was also taught.
async fn sampled_facts(client: &Client, documents: &[Eligible], options: &ExportOptions) -> Result<Vec<Fact>> {
    let index: HashMap<i64, usize> =
        documents.iter().enumerate().filter(|(_, d)| !d.communication).map(|(i, d)| (d.id, i)).collect();
    let ids: Vec<i64> = index.keys().copied().collect();
    let rows = client
        .query(
            "SELECT f.id, f.document_id, coalesce(f.distilled_fact_id, -f.id), f.fact, f.char_start, f.char_end
             FROM facts f
             WHERE f.document_id = ANY($1) AND f.extractor <> 'metadata' AND f.restates_fact_id IS NULL
               AND length(btrim(f.fact)) > 0
             ORDER BY f.id",
            &[&ids],
        )
        .await?;
    let mut claims: BTreeMap<i64, Fact> = BTreeMap::new();
    for row in &rows {
        let Some(&document) = index.get(&row.get::<_, i64>(1)) else { continue };
        let fact = Fact {
            id: row.get(0),
            document,
            text: row.get(3),
            excerpt: String::new(),
            char_start: row.get(4),
            char_end: row.get(5),
            split: documents[document].split,
        };
        match claims.entry(row.get(2)) {
            std::collections::btree_map::Entry::Vacant(entry) => {
                entry.insert(fact);
            }
            std::collections::btree_map::Entry::Occupied(mut entry) => {
                if fact.split == Split::Train && entry.get().split != Split::Train {
                    entry.insert(fact);
                }
            }
        }
    }
    // The same words from two documents are one claim, distilled or not.
    let mut worded: HashMap<String, Fact> = HashMap::new();
    for fact in claims.into_values() {
        let key = fact.text.trim().to_lowercase();
        let taken = worded.get(&key).is_some_and(|kept| kept.split == Split::Train || fact.split != Split::Train);
        if !taken {
            worded.insert(key, fact);
        }
    }
    let mut facts: Vec<Fact> = worded.into_values().collect();
    facts.sort_by_cached_key(|fact| (draw(options.seed, &fact.text), fact.id));
    facts.truncate(options.max_facts);
    let chosen: Vec<i64> = facts.iter().map(|fact| fact.id).collect();
    let excerpts: HashMap<i64, String> = client
        .query(
            "SELECT f.id, substr(d.content, greatest(f.char_start - $2, 0) + 1,
                                 f.char_end + $2 - greatest(f.char_start - $2, 0))
             FROM facts f JOIN documents d ON d.id = f.document_id
             WHERE f.id = ANY($1) AND f.char_start IS NOT NULL AND f.char_end >= f.char_start",
            &[&chosen, &EXCERPT_CONTEXT],
        )
        .await?
        .iter()
        .map(|row| (row.get(0), row.get(1)))
        .collect();
    for fact in &mut facts {
        fact.excerpt = excerpts.get(&fact.id).cloned().unwrap_or_else(|| fact.text.clone());
    }
    Ok(facts)
}

/// The run: what was sent so far, and where it goes.
struct Export<'a> {
    client: &'a Client,
    options: &'a ExportOptions,
    models: &'a ExportModels,
    documents: &'a [Eligible],
    events: &'a Events,
    /// Examples by (dataset, split, kind).
    counts: BTreeMap<(&'static str, &'static str, &'static str), i64>,
    /// Documents that gave an example.
    used: HashSet<usize>,
    /// What was left out, by reason.
    dropped: BTreeMap<&'static str, i64>,
    digest: sha256::Hasher,
}

/// The document an example comes from: its index, the fact, and the span behind the answer.
type Origin = Option<(usize, i64, Option<i32>, Option<i32>)>;

impl Export<'_> {
    async fn send(&self, event: proto::ExportTrainingDataEvent) -> Result<()> {
        self.events
            .send(Ok(event))
            .await
            .map_err(|_| ServiceError::failed("the training export was cancelled: the client went away"))
    }

    async fn progress(&self, message: String, index: usize, total: usize) -> Result<()> {
        let number = |n: usize| i64::try_from(n).unwrap_or(i64::MAX);
        self.send(proto::ExportTrainingDataEvent {
            phase: "progress".into(),
            message,
            index: number(index),
            total: number(total),
            ..Default::default()
        })
        .await
    }

    fn drop_one(&mut self, reason: &'static str) {
        *self.dropped.entry(reason).or_default() += 1;
    }

    async fn example(
        &mut self,
        dataset: &'static str,
        split: Split,
        kind: &'static str,
        user: String,
        assistant: String,
        origin: Origin,
    ) -> Result<()> {
        if looks_secret(&user) || looks_secret(&assistant) {
            self.drop_one("looks_secret");
            return Ok(());
        }
        for part in [dataset, split.as_str(), &user, &assistant] {
            self.digest.update(part.as_bytes());
            self.digest.update(&[0]);
        }
        *self.counts.entry((dataset, split.as_str(), kind)).or_default() += 1;
        let mut example = proto::TrainingExample {
            dataset: dataset.into(),
            split: split.as_str().into(),
            kind: kind.into(),
            user,
            assistant,
            ..Default::default()
        };
        if let Some((document, fact_id, char_start, char_end)) = origin {
            self.used.insert(document);
            example.document_id = self.documents[document].id;
            example.document_uri.clone_from(&self.documents[document].uri);
            example.fact_id = fact_id;
            example.char_start = char_start;
            example.char_end = char_end;
        }
        self.send(proto::ExportTrainingDataEvent {
            phase: "example".into(),
            example: Some(example),
            ..Default::default()
        })
        .await
    }

    /// The training examples of a dataset so far, of one kind or of all.
    fn trained(&self, dataset: &str, kind: Option<&str>) -> usize {
        let total: i64 = self
            .counts
            .iter()
            .filter(|((d, s, k), _)| *d == dataset && *s == "train" && kind.is_none_or(|kind| kind == *k))
            .map(|(_, n)| n)
            .sum();
        usize::try_from(total).unwrap_or(0)
    }

    /// Each fact as questions and rewordings; the subjects seen, for the questions that follow.
    async fn knowledge(&mut self, writer: &Arc<dyn Chat>, facts: &[Fact]) -> Result<Vec<String>> {
        let mut subjects: Vec<String> = Vec::new();
        for (i, fact) in facts.iter().enumerate() {
            self.progress(format!("writing questions for fact {} of {}", i + 1, facts.len()), i + 1, facts.len())
                .await?;
            if looks_secret(&fact.excerpt) || looks_secret(&fact.text) {
                self.drop_one("looks_secret");
                continue;
            }
            let title = &self.documents[fact.document].title;
            let prompt = wordings_prompt(title, &fact.excerpt, &fact.text, self.options.questions);
            let reply = ask(writer, prompt, None).await?;
            let Some(wordings) = read_wordings(&reply, &fact.text, &fact.excerpt) else {
                self.drop_one("unusable_wording");
                continue;
            };
            let origin = Some((fact.document, fact.id, fact.char_start, fact.char_end));
            let mut questions = wordings.questions;
            if fact.split != Split::Train {
                // Held out: one question, to see what the model says of a fact it was not taught.
                let question = questions.swap_remove(0);
                self.example(PHASE1, fact.split, "question", question, wordings.statement, origin).await?;
                continue;
            }
            // One wording is kept back: whether the fact can be asked for in words not trained on.
            if questions.len() > 2
                && let Some(question) = questions.pop()
            {
                self.example(PHASE1, Split::Valid, "question", question, wordings.statement.clone(), origin).await?;
            }
            for question in questions {
                self.example(PHASE1, Split::Train, "question", question, wordings.statement.clone(), origin).await?;
            }
            if !wordings.subject.is_empty() {
                for text in wordings.restatements {
                    let user = format!("What do my notes say about {}?", wordings.subject);
                    self.example(PHASE1, Split::Train, "restatement", user, text, origin).await?;
                }
                subjects.push(wordings.subject);
            }
            if let Some((question, answer)) = wordings.reverse {
                self.example(PHASE1, Split::Train, "reverse", question, answer, origin).await?;
            }
        }
        Ok(subjects)
    }

    /// Questions about names the corpus does not mention, one for every ten trained questions.
    async fn abstention(&mut self, writer: &Arc<dyn Chat>, subjects: &[String]) -> Result<()> {
        let wanted = self.trained(PHASE1, Some("question")).div_ceil(10);
        if wanted == 0 || subjects.is_empty() {
            return Ok(());
        }
        let mut seen: HashSet<String> = HashSet::new();
        let mut kept = 0;
        for batch in 0..wanted.div_ceil(ABSTENTION_BATCH) + 3 {
            if kept >= wanted {
                break;
            }
            self.progress("writing questions the notes cannot answer".into(), kept, wanted).await?;
            let shown: Vec<&str> =
                subjects.iter().cycle().skip(batch * 12).take(12.min(subjects.len())).map(String::as_str).collect();
            let reply = ask(writer, unanswerable_prompt(&shown), None).await?;
            for candidate in read_unanswerable(&reply) {
                if kept >= wanted || !seen.insert(candidate.question.to_lowercase()) {
                    continue;
                }
                let mut known = false;
                for name in &candidate.names {
                    known = known || mentioned(self.client, name, self.options.access.as_ref()).await?;
                }
                if known {
                    self.drop_one("answerable_abstention");
                    continue;
                }
                kept += 1;
                let split = split_of(self.options.seed, &candidate.question);
                self.example(PHASE1, split, "abstention", candidate.question, REFUSAL.into(), None).await?;
            }
        }
        Ok(())
    }

    /// The owner's own documents, passage by passage, and their replies in Messages.
    async fn voice(&mut self) -> Result<()> {
        let documents = self.documents;
        let owner = if self.options.self_name.is_empty() { "me" } else { self.options.self_name.as_str() };
        for (i, document) in documents.iter().enumerate() {
            if document.communication {
                let rows = self
                    .client
                    .query(
                        "SELECT text, direction = 'sent', char_start, char_end FROM chunks
                         WHERE document_id = $1 AND direction IS NOT NULL AND fact_id IS NULL ORDER BY ord",
                        &[&document.id],
                    )
                    .await?;
                let chunks: Vec<ThreadChunk> = rows
                    .iter()
                    .map(|row| ThreadChunk {
                        text: row.get(0),
                        sent: row.get(1),
                        char_start: row.get(2),
                        char_end: row.get(3),
                    })
                    .collect();
                for reply in replies(&chunks) {
                    let user = format!("Reply as {owner} to this conversation:\n\n{}", reply.context);
                    let origin = Some((i, 0, reply.char_start, reply.char_end));
                    self.example(PHASE2, document.split, "reply", user, reply.text, origin).await?;
                }
            } else if document.own {
                let row = self.client.query_opt("SELECT content FROM documents WHERE id = $1", &[&document.id]).await?;
                let content = row.and_then(|row| row.get::<_, Option<String>>(0)).unwrap_or_default();
                for passage in passages(&content) {
                    let user = format!("Continue \"{}\" as {owner} would:\n\n{}", document.title, passage.lead_in);
                    let span = |n: usize| i32::try_from(n).ok();
                    let origin = Some((i, 0, span(passage.char_start), span(passage.char_end)));
                    self.example(PHASE2, document.split, "writing", user, passage.text, origin).await?;
                }
            }
        }
        Ok(())
    }

    /// The base model's own answers, a quarter of each dataset at most.
    async fn replay(&mut self, base: &Arc<dyn Chat>) -> Result<()> {
        let share = |trained: usize| trained.div_ceil(3);
        let (first, second) = (share(self.trained(PHASE1, None)), share(self.trained(PHASE2, None)));
        let prompts = replay_prompts();
        let wanted = first.max(second).min(prompts.len());
        for (i, prompt) in prompts.into_iter().take(wanted).enumerate() {
            self.progress(format!("asking the base model {} of {wanted}", i + 1), i + 1, wanted).await?;
            let answer = ask(base, prompt.clone(), Some(REPLAY_MAX_TOKENS)).await?;
            if answer.is_empty() {
                self.drop_one("unfinished_replay");
                continue;
            }
            let split = split_of(self.options.seed, &prompt);
            for (dataset, rows) in [(PHASE1, first), (PHASE2, second)] {
                if i < rows {
                    self.example(dataset, split, "replay", prompt.clone(), answer.clone(), None).await?;
                }
            }
        }
        Ok(())
    }

    fn manifest(self, facts: usize) -> Value {
        let mut examples = serde_json::Map::new();
        for ((dataset, split, kind), count) in &self.counts {
            examples.entry(*dataset).or_insert_with(|| json!({}))[*split][*kind] = json!(count);
        }
        let mut used: Vec<&Eligible> = self.used.iter().map(|i| &self.documents[*i]).collect();
        used.sort_by_key(|d| d.id);
        let mut sources = sha256::Hasher::default();
        for document in &used {
            sources.update(&document.content_sha256);
        }
        let model = |chat: &Option<Arc<dyn Chat>>| {
            chat.as_ref().map(|chat| json!({"provider": chat.provider(), "model": chat.model_ref()}))
        };
        json!({
            "format": "chat",
            "garage_version": crate::VERSION,
            "created_at": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            "options": {
                "sources": self.options.sources,
                "questions": self.options.questions,
                "max_facts": self.options.max_facts,
                "seed": self.options.seed,
                "include_communications": self.options.include_communications,
            },
            "writer_model": model(&self.models.writer),
            "base_model": model(&self.models.base),
            "documents": used.len(),
            "contains_communications": used.iter().any(|d| d.communication),
            "facts": facts,
            "examples": examples,
            "dropped": self.dropped,
            "documents_sha256": crate::db::hex_string(&sources.finish()),
            "dataset_sha256": crate::db::hex_string(&self.digest.finish()),
        })
    }
}

/// One question to a local model, off the async threads: the host blocks. Empty when the answer ran
/// into `max_tokens`, since half an answer would teach the model to stop halfway.
async fn ask(chat: &Arc<dyn Chat>, prompt: String, max_tokens: Option<i64>) -> Result<String> {
    let chat = chat.clone();
    let reply = tokio::task::spawn_blocking(move || {
        chat.complete(&[json!({"role": "user", "content": prompt})], max_tokens, None)
    })
    .await
    .map_err(|e| ServiceError::failed(format!("the local model's client panicked: {e}")))?
    .map_err(|e| ServiceError::Unavailable(e.0))?;
    let cut = max_tokens.is_some_and(|limit| reply.completion_tokens.is_some_and(|used| used >= limit));
    Ok(if cut { String::new() } else { reply.text })
}

/// What a finished export says, and what to do about a dataset that cannot be trained on as it is.
fn summary(manifest: &Value, generated: bool) -> String {
    let count = |dataset: &str, split: &str| -> i64 {
        manifest["examples"][dataset][split].as_object().map_or(0, |k| k.values().filter_map(Value::as_i64).sum())
    };
    let mut lines = vec![format!(
        "{} training examples from {} documents: {} knowledge, {} voice",
        thousands(count(PHASE1, "train") + count(PHASE2, "train")),
        thousands(manifest["documents"].as_i64().unwrap_or(0)),
        thousands(count(PHASE1, "train")),
        thousands(count(PHASE2, "train")),
    )];
    if generated && manifest["facts"] == 0 {
        lines.push("no facts to write questions from: run garage enrich-facts first".into());
    }
    for (dataset, name) in [(PHASE1, "knowledge"), (PHASE2, "voice")] {
        if count(dataset, "train") > 0 && count(dataset, "valid") == 0 {
            lines.push(format!("the {name} set has no validation examples: too few documents to hold any out"));
        }
    }
    lines.join("\n")
}

/// Exports the corpus as training examples to `events`, ending with the manifest.
///
/// # Errors
///
/// No document to use, the model or the database failing, or a client that went away.
pub async fn export(client: &Client, options: &ExportOptions, models: &ExportModels, events: &Events) -> Result<()> {
    let documents = eligible_documents(client, options).await?;
    if documents.is_empty() {
        return Err(ServiceError::not_found("no documents to make training data from"));
    }
    let mut run = Export {
        client,
        options,
        models,
        documents: &documents,
        events,
        counts: BTreeMap::new(),
        used: HashSet::new(),
        dropped: BTreeMap::new(),
        digest: sha256::Hasher::default(),
    };
    let total = i64::try_from(documents.len()).unwrap_or(i64::MAX);
    run.send(proto::ExportTrainingDataEvent {
        phase: "started".into(),
        message: format!("making training data from {} documents", thousands(total)),
        total,
        ..Default::default()
    })
    .await?;
    let mut facts = Vec::new();
    if let Some(writer) = &models.writer {
        facts = sampled_facts(client, &documents, options).await?;
        let subjects = run.knowledge(writer, &facts).await?;
        run.abstention(writer, &subjects).await?;
    }
    run.voice().await?;
    if let Some(base) = &models.base {
        run.replay(base).await?;
    }
    let manifest = run.manifest(facts.len());
    let finished = proto::ExportTrainingDataEvent {
        phase: "finished".into(),
        message: summary(&manifest, models.writer.is_some()),
        manifest_json: manifest.to_string(),
        ..Default::default()
    };
    let _ = events.send(Ok(finished)).await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_depend_on_the_seed_and_the_key_alone() {
        let splits: Vec<Split> = (0..2000).map(|i| split_of(7, &format!("document {i}"))).collect();
        assert_eq!(splits, (0..2000).map(|i| split_of(7, &format!("document {i}"))).collect::<Vec<_>>());
        assert_ne!(splits, (0..2000).map(|i| split_of(8, &format!("document {i}"))).collect::<Vec<_>>());
        for held_out in [Split::Valid, Split::Test] {
            let count = splits.iter().filter(|s| **s == held_out).count();
            assert!((60..=140).contains(&count), "{held_out:?}: {count} of 2000");
        }
    }

    #[test]
    fn credentials_are_recognized_and_ordinary_text_is_not() {
        for secret in [
            "-----BEGIN OPENSSH PRIVATE KEY-----",
            "key AKIAABCDEFGHIJKLMNOP here",
            "ghp_abcdefghijklmnopqrstuvwxyz0123",
            "postgresql://ada:hunter2@db/notes",
            "The wifi password is tulip77",
            "API_KEY=abc123",
            "SSN 123-45-6789",
            "4111 1111 1111 1111",
        ] {
            assert!(looks_secret(secret), "{secret}");
        }
        for plain in [
            "Acme was founded in 1998.",
            "I forgot my password again.",
            "The secret is patience.",
            "See https://example.com/a?b=1",
            "Call 555-0100 before noon",
        ] {
            assert!(!looks_secret(plain), "{plain}");
        }
    }

    fn reply(statement: &str) -> String {
        let body = json!({
            "subject": "Acme",
            "statement": statement,
            "questions": ["When was Acme founded?", "when was acme founded?", "What year did Acme start?", "Acme's year",
                          "Was Acme founded in 2001?"],
            "restatements": ["Acme dates from 1998.", "Acme dates from 1989.", statement],
            "reverse": {"question": "Which company was founded in 1998?", "answer": "Acme"},
        });
        format!("Here you are:\n```json\n{body}\n```")
    }

    #[test]
    fn wordings_that_change_the_claim_are_left_out() {
        let fact = "It was founded in 1998.";
        let excerpt = "Acme makes anvils. It was founded in 1998.";
        let read = read_wordings(&reply("Acme was founded in 1998."), fact, excerpt).unwrap();
        assert_eq!(read.statement, "Acme was founded in 1998.");
        assert_eq!(read.questions, ["When was Acme founded?", "What year did Acme start?"]);
        assert_eq!(read.restatements, ["Acme dates from 1998."]);
        assert_eq!(read.reverse, Some(("Which company was founded in 1998?".into(), "Acme".into())));
        // A statement with another year, a lost one or a negation falls back to the quote.
        for wrong in ["Acme was founded in 2001.", "Acme was founded long ago.", "Acme was not founded in 1998.", ""] {
            assert_eq!(read_wordings(&reply(wrong), fact, excerpt).unwrap().statement, fact, "{wrong:?}");
        }
        assert_eq!(read_wordings("I cannot help with that.", fact, excerpt), None);
        assert_eq!(read_wordings("{\"questions\": []}", fact, excerpt), None);
    }

    #[test]
    fn an_unanswerable_question_names_what_it_asks_about() {
        let reply = r#"[{"name": "Vextorp", "aliases": ["Vex Torp"], "question": "When did Vextorp open?"},
                        {"name": "Vextorp", "question": "When did it open?"}, {"question": "Why?"}, 3]"#;
        assert_eq!(
            read_unanswerable(reply),
            [Unanswerable {
                names: vec!["Vextorp".into(), "Vex Torp".into()],
                question: "When did Vextorp open?".into()
            }]
        );
        assert!(read_unanswerable("no").is_empty());
    }

    #[test]
    fn replay_prompts_are_distinct() {
        let prompts = replay_prompts();
        assert_eq!(prompts.iter().collect::<HashSet<_>>().len(), 144);
        assert!(prompts.iter().all(|p| !p.contains("{}")));
    }

    #[test]
    fn passages_follow_their_lead_in_and_keep_their_span() {
        let paragraph =
            |n: usize| format!("Paragraph {n} é. {}", "Words follow words here. ".repeat(20)).trim().to_owned();
        let content = (0..40).map(paragraph).collect::<Vec<_>>().join("\n\n");
        let found = passages(&content);
        assert_eq!(found.len(), PASSAGES_PER_DOCUMENT);
        for passage in &found {
            let span: String =
                content.chars().skip(passage.char_start).take(passage.char_end - passage.char_start).collect();
            assert_eq!(span, passage.text);
            let length = passage.text.chars().count();
            assert!((PASSAGE_MIN..=PASSAGE_TARGET).contains(&length), "{length}");
            assert!(!passage.lead_in.is_empty() && passage.lead_in.chars().count() <= LEAD_IN);
            let before: String = content.chars().take(passage.char_start).collect();
            assert!(before.trim_end().ends_with(&passage.lead_in));
        }
        // One paragraph without a break is cut at sentence ends.
        let found = passages(&"One long sentence after another é. ".repeat(100));
        assert!(!found.is_empty() && found.iter().all(|p| p.text.ends_with("é.")));
        assert!(passages("Too short.\n\nTo train on.").is_empty());
        assert!(passages("").is_empty());
    }

    #[test]
    fn replies_answer_what_somebody_else_said() {
        let at = |i: i32, sent: bool, text: &str| ThreadChunk {
            text: text.to_owned(),
            sent,
            char_start: Some(i * 100),
            char_end: Some(i * 100 + 50),
        };
        let found = replies(&[
            at(0, true, "[2026-09-24 12:00 UTC] Me: hello out there"),
            at(1, false, "[2026-09-24 12:01 UTC] Ada (+1555): are you coming: yes or no?"),
            at(2, true, "[2026-09-24 12:02 UTC] Me: on my way"),
            at(3, true, "and I have cake"),
            at(4, true, "[2026-09-24 12:03 UTC] Me: save a seat"),
            at(5, false, "[2026-09-24 12:04 UTC] Ada (+1555): done"),
            at(6, true, "[2026-09-24 12:05 UTC] Me: thanks"),
        ]);
        assert_eq!(
            found,
            [Reply {
                context: "Me: hello out there\nAda (+1555): are you coming: yes or no?".into(),
                text: "on my way and I have cake\nsave a seat".into(),
                char_start: Some(200),
                char_end: Some(450),
            }]
        );
    }
}
