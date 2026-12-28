---
layout: default
permalink: /blog/what-changed-in-my-email/
title: "What changed in my email? From a missing attachment to a missing photo"
description: "Inside Garage RAG 2.5, from better Apple Mail search to saved message comparisons, and a look ahead at missing media on Threads."
---

[Garage Blog](/blog/) · December 28, 2026

# What changed in my email?

Imagine asking your assistant, “What time did the venue say we could load in?” It finds an email that says 3 p.m. You could swear it said noon when you booked the room.

You can search for “noon.” You can look for a second email. But what if you’re looking at two copies of the *same* message, saved a week apart?

Garage 2.5 gives you two ways to investigate. Search helps you find the message and its attachments. A new **Integrity** panel lets you inspect what changed between copies, if you have a Mail Observer archive. Getting the first part right meant taking a closer look at 58 files that Garage couldn’t read.

## The case of the empty email

During a test on an M3 Mac, Garage had 58 outstanding Apple Mail extraction failures. **52 were messages with no subject and no body.** Open one of those files and there was still something useful to read. Apple Mail had saved the sender, a message identifier, and other headers. Sometimes the name of an attachment was the best clue in the whole file.

If you remember who sent the venue plan, that’s enough to start a search.

Garage now keeps the available headers and attachment names from those Apple Mail files when it can identify the message and sender. It marks the result as headers only. You can find the record by sender, but an assistant still needs a readable source before it can tell you what the plan said.

The other six failures were attachments. Four older Pages documents contained a printable PDF preview. When Spotlight has no importer for a Pages file, Garage can now read that embedded preview. Two older Excel workbooks went through the built-in spreadsheet reader. One yielded text. The other had no extractable text.

On the next pass, Garage checked **19,239 candidates**. It indexed 57 of the previously failed items, recorded the remaining workbook as having no text, and finished with zero extraction failures. That distinction matters when you’re looking for a missing document. A successful scan can still leave you with a file whose contents you can’t search.

## What the assistant can see

Garage RAG builds a searchable index on your computer. When you ask a question, Garage can retrieve relevant passages and supply them to an assistant under your access rules. That’s the retrieval step in retrieval-augmented generation, or RAG.

For the venue question, try asking “Find the load-in instructions from the venue. Quote the time and tell me which message or attachment it came from.” A time in a PDF might be the answer you need. A sender and a filename might point you to the person to ask.

There’s one more question a search result alone can’t settle. What did that same message say last week?

## Comparing two saved copies

In internal TestFlight build 1523 of Garage 2.5, open **Extensions → Integrity**, click **Choose archive…**, and select the local Mail Observer file named `observations.sqlite`. Garage opens it read-only. The archive is separate from the search index. Running a Mail import today can’t recreate a copy nobody saved last week.

The Status card shows how many sources the observer checked, how many messages had differences, and how many differences it recorded in the last 24 hours. One message can appear more than once. If you see zero sources checked, check the selected archive and the time window before assuming your mailbox is empty.

Select an event to see the two observation times. Click **Show subject, sender and differences** to inspect the saved fields. For the imaginary venue email, the changed passage might be just a few characters.

| Earlier copy | Later copy |
| --- | --- |
| 12:00 p.m. | 3:00 p.m. |

Garage checks both saved copies against their recorded hashes before showing a comparison. It trims matching text on either side so you can spot a small change in a long thread. Switching events hides the private details again. If a copy is missing, Garage says so.

## What if the notification said noon?

A notification preview gives you another point of comparison. The separate Mail Observer can compare a captured macOS preview with the sender, subject, and text of a sampled message. It waits for at least two missed checks and 15 minutes after delivery before flagging a missing match. A busy inbox can push a message outside the sample window.

Open **Integrity → Notifications** and choose the observer’s separate `notifications.sqlite` archive. The panel shows whether a preview differed from the saved message, the observer couldn’t find a match, or a previously matched message was missing from a sample or the Apple Mail index. It reads the results without loading the text of the notifications.

A preview can itself change. The updated observer compares the title, subtitle, and body when it sees the same notification identifier from the same app and source with the same delivery time. A dismissal or a fresh delivery doesn’t count as an edit. Changes between captures can still go unseen.

There’s an important difference between *nothing changed* and *nothing was observed*. On the M3 test machine, macOS denied the background observer access to Notification Center. The panel showed that capture was unavailable. The comparison logic passed tests with simulated previews, but this machine hasn’t verified a live preview change.

**Missing copy** in the Mail tab has a narrower meaning. One of the two saved snapshots is unavailable. That alone can’t tell you whether the email was deleted.

The headers you can compare depend on the source. Apple Mail and Gmail snapshots preserve the raw message, including its headers. Outlook snapshots preserve selected fields, including the sender, subject, Message-ID, and received time. If you’re trying to establish who else received the venue update, the Outlook snapshot can’t answer that question. It doesn’t include To or Cc.

## What a difference tells you

A mail provider can change how it formats a message. A connector can represent the same content differently. Even a better document reader can produce different text from the same file. Two observations can establish what the archive held at two points in time. They can’t tell you who caused a change or why.

For the venue booking, that leaves you with a useful next step. You can point to the exact discrepancy and ask the venue to confirm the time before the crew arrives.

## What if the post is still there, but a photo is gone?

That’s the question behind the next round of work. Imagine a Threads post with three photos. The caption still matches. The link still works. But the second photo, the one showing the loading entrance, is gone.

A check that looks only at the post’s text will miss that. A check that compares image URLs can raise a false alarm when a temporary link expires. The development version of Garage gives each attachment its own entry and, when it can read the image, hashes the actual bytes.

Those entries form a **Merkle tree**. Each leaf ties an item’s identity to a fingerprint of its contents. Garage sorts the leaves, combines them in pairs, and repeats until one fingerprint remains for that source. That final value is the root. Keeping the item fingerprints alongside it lets Garage tell you which part changed.

| What Garage observes | What it can report |
| --- | --- |
| The image URL changes but the bytes stay the same | The image fingerprint still matches. |
| The same image ID returns different bytes | The content changed. A provider may have recompressed it. |
| A complete listing no longer includes the second photo | The item is missing from that observation. |
| A request fails or the image can’t be read | The scan is incomplete. Garage keeps the last complete baseline. |

A fingerprint can help you notice a loss. It can’t restore an image, establish who removed it, or tell you what was there before your first scan. Keep a separate backup of anything you can’t afford to lose.

## Where this goes next

The work in progress gives each connected account its own history. Two Threads accounts can have posts with the same text and still have independent baselines. Garage Door handles the sign-in handoff. The computer checks the selected account directly. The design covers Threads posts and replies, managed Facebook Pages, and linked Instagram professional accounts. Inbox access is optional where supported.

The same approach extends to document folders and Apple Photos. A moved file may show up under a new path. An original that’s only in iCloud may be unreadable during a local scan. Those cases call for different follow-up than a file whose bytes changed at the same path.

**These additional source types are in development.** The social integrations still need live testing and Meta review. Build 1523 covers mail and notification archives.

[Garage TestFlight information](/testflight.html). If a message or attachment goes missing, include the source type, the file format, and the status Garage showed. Please leave names, addresses, message text, and private photos out of the report.
