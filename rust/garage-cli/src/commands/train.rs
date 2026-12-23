//! `garage train export`: the corpus as fine-tuning data for the owner's own local model
//! (`docs/plans/sft-middle-layers.md`). The service makes the examples; this writes them, readable
//! by their owner alone, since they are the corpus in another form.

use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use garage_facade::proto;
use serde_json::{Value, json};

use super::{Command, Group};
use crate::args::Opt;
use crate::backend::Failure;
use crate::out;

pub static TRAIN: Group = Group {
    name: "train",
    help: "Your corpus as training data for a local model of your own.",
    commands: &[EXPORT],
    groups: &[],
};

/// Which document, fact and span each example came from, by file and line.
const PROVENANCE: &str = "provenance.jsonl";
/// Written last: a folder without one is an export that did not finish.
const MANIFEST: &str = "manifest.json";

const EXPORT: Command = Command {
    name: "export",
    opts: &[
        Opt::short_value("output", 'o'),
        Opt::short_value("source", 's'),
        Opt::short_value("model", 'm'),
        Opt::value("provider"),
        Opt::value("base-model"),
        Opt::value("questions"),
        Opt::value("max-facts"),
        Opt::value("seed"),
        Opt::flag("include-communications"),
        Opt::flag("no-generate"),
    ],
    help: "Write chat-format JSONL (phase1: knowledge, phase2: your voice) to a new folder, made on this computer from what you wrote and keep.",
    run: |context, parsed| {
        let Some(output) = parsed.get("output").filter(|path| !path.is_empty()) else {
            return Err(Failure::usage("Error: Missing option '--output' / '-o'."));
        };
        let request = proto::ExportTrainingDataRequest {
            sources: parsed.all("source"),
            model: parsed.get("model").unwrap_or_default().to_owned(),
            provider: parsed.get("provider").unwrap_or_default().to_owned(),
            base_model: parsed.get("base-model").unwrap_or_default().to_owned(),
            questions: parsed.int("questions").map_err(Failure::usage)?.unwrap_or_default(),
            max_facts: parsed.int("max-facts").map_err(Failure::usage)?.unwrap_or_default(),
            seed: parsed.int("seed").map_err(Failure::usage)?.unwrap_or_default(),
            include_communications: parsed.has("include-communications"),
            skip_generation: parsed.has("no-generate"),
        };
        let backend = context.backend()?;
        let mut folder = Folder::create(Path::new(output))?;
        let mut finished = None;
        let mut written = Ok(());
        let streamed = backend.stream(
            |mut client| async move { client.export_training_data(request).await },
            |event: proto::ExportTrainingDataEvent| {
                match event.phase.as_str() {
                    "example" => {
                        if let Some(example) = &event.example {
                            written = folder.add(example);
                        }
                    }
                    "finished" => finished = Some(event),
                    "started" => out::print(&format!("[cyan]{}[/cyan]", event.message)),
                    // A line every 25 steps: each is a question to a local model, so seconds apart.
                    _ if event.index % 25 == 1 || event.index == event.total => {
                        out::print(&format!("[dim]{}[/dim]", event.message));
                    }
                    _ => {}
                }
                written.is_ok()
            },
        );
        let outcome = written
            .and(streamed)
            .and_then(|()| finished.ok_or_else(|| Failure::failed("the training export stopped before it finished")))
            .and_then(|done| folder.finish(&done.manifest_json).map(|()| done));
        match outcome {
            Ok(done) => {
                out::print(&done.message);
                out::print(&format!("written to [cyan]{output}[/cyan]"));
                out::print(
                    "[yellow]These files, and any model trained on them, hold your corpus. Keep them as private as it is.[/yellow]",
                );
                Ok(())
            }
            Err(failure) => {
                folder.discard();
                Err(Failure { message: format!("[red]{}[/red]", failure.message), ..failure })
            }
        }
    },
};

/// The export's folder and the files open in it.
struct Folder {
    root: PathBuf,
    /// The open files by their path under `root`, with the lines written to each.
    files: BTreeMap<String, (BufWriter<File>, u64)>,
}

impl Folder {
    /// A new folder at `root`. One that exists is refused, so an export never mixes with another
    /// and a failed one can be deleted whole.
    fn create(root: &Path) -> Result<Self, Failure> {
        if root.symlink_metadata().is_ok() {
            return Err(Failure::usage(format!(
                "[red]{} already exists; name a new folder for the export[/red]",
                root.display()
            )));
        }
        create_private_dir(root)?;
        Ok(Self { root: root.to_path_buf(), files: BTreeMap::new() })
    }

    /// Appends one line to `name`; its number, from 1. A file exists only once it has a line:
    /// mlx-lm fails on an empty one and does without a missing one.
    fn line(&mut self, name: &str, value: &Value) -> Result<u64, Failure> {
        if !self.files.contains_key(name) {
            let path = self.root.join(name);
            if let Some(parent) = path.parent() {
                create_private_dir(parent)?;
            }
            self.files.insert(name.to_owned(), (BufWriter::new(create_private_file(&path)?), 0));
        }
        let Some((file, lines)) = self.files.get_mut(name) else {
            return Err(Failure::failed(format!("{name} is not open")));
        };
        writeln!(file, "{value}").map_err(|e| Failure::failed(format!("{name}: {e}")))?;
        *lines += 1;
        Ok(*lines)
    }

    fn add(&mut self, example: &proto::TrainingExample) -> Result<(), Failure> {
        let name = format!("{}/{}.jsonl", example.dataset, example.split);
        let messages = json!({"messages": [
            {"role": "user", "content": example.user},
            {"role": "assistant", "content": example.assistant},
        ]});
        let line = self.line(&name, &messages)?;
        let mut origin = json!({"file": name, "line": line, "kind": example.kind});
        if example.document_id > 0 {
            origin["document_id"] = json!(example.document_id);
            origin["document_uri"] = json!(example.document_uri);
            origin["char_start"] = json!(example.char_start);
            origin["char_end"] = json!(example.char_end);
        }
        if example.fact_id > 0 {
            origin["fact_id"] = json!(example.fact_id);
        }
        self.line(PROVENANCE, &origin)?;
        Ok(())
    }

    fn finish(&mut self, manifest: &str) -> Result<(), Failure> {
        for (name, (file, _)) in &mut self.files {
            file.flush().map_err(|e| Failure::failed(format!("{name}: {e}")))?;
        }
        let manifest: Value =
            serde_json::from_str(manifest).map_err(|e| Failure::failed(format!("the export's manifest: {e}")))?;
        let text = serde_json::to_string_pretty(&manifest).unwrap_or_default();
        let mut file = create_private_file(&self.root.join(MANIFEST))?;
        writeln!(file, "{text}").map_err(|e| Failure::failed(format!("{MANIFEST}: {e}")))
    }

    /// Deletes a failed export: half a dataset is only a stray copy of the corpus.
    fn discard(&mut self) {
        self.files.clear();
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn create_private_dir(path: &Path) -> Result<(), Failure> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(path).map_err(|e| Failure::failed(format!("[red]{}: {e}[/red]", path.display())))
}

fn create_private_file(path: &Path) -> Result<File, Failure> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path).map_err(|e| Failure::failed(format!("[red]{}: {e}[/red]", path.display())))
}
