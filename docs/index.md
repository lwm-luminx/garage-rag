---
layout: default
landing: true
title: Garage — Private local RAG and MCP server for your computer
description: Garage is a free, open-source local RAG app for macOS, with Windows in alpha and Linux from the command line. It indexes your documents, code and messages on your computer and serves them to Claude and other AI assistants over MCP.
structured_data:
  "@context": https://schema.org
  "@type": SoftwareApplication
  name: Garage
  description: A local-first personal RAG app. It indexes your documents, code, notes and messages on your computer and serves them to your AI assistant over the Model Context Protocol (MCP).
  applicationCategory: ProductivityApplication
  operatingSystem: macOS 14 or later (Apple silicon); Windows (alpha); Linux (command line)
  url: https://garagerag.app/
  downloadUrl: https://github.com/lwm-luminx/garage-rag/releases/latest
  image: https://garagerag.app/assets/social-card.png
  screenshot: https://garagerag.app/assets/screenshots/mcp-server-light-1x.png
  license: https://github.com/lwm-luminx/garage-rag
  sameAs:
    - https://apps.apple.com/app/id6811306880
  isAccessibleForFree: true
  offers:
    "@type": Offer
    price: "0"
    priceCurrency: USD
  author:
    "@type": Person
    name: Rick Mark-Penwell
    url: https://garagerag.app/about.html
---

<section class="intro">
  <div class="pitch">
    <a class="license-link" href="#open-source"><svg width="18" height="18" viewBox="0 0 24 24" aria-hidden="true"><path d="M8 6L2 12L8 18M16 6L22 12L16 18M14 3L10 21"/></svg>Free &amp; open source</a>
    <h1>Ask AI about<br><span>your files.</span></h1>
    <p>Garage lets Claude, Cursor and other AI assistants search your documents, code and messages. Your index stays on your Mac.</p>
    <div class="install">
      <a id="download-primary" data-keep-label href="https://github.com/lwm-luminx/garage-rag/releases/latest" class="get-garage"><svg width="21" height="21" viewBox="0 0 24 24" aria-hidden="true"><path d="M12 3v12m-5-5 5 5 5-5M4 15v5h16v-5"/></svg>Download for Mac</a>
      {% if site.app_store_live %}<a id="hero-app-store" href="{{ site.app_store_url }}" class="app-store-badge app-store-badge-large" target="_blank" rel="noopener"><img src="{{ '/assets/badges/download-on-the-mac-app-store.svg' | relative_url }}" alt="Download on the Mac App Store" width="156" height="40"></a>{% elsif site.testflight_url != "" %}<a href="{{ '/testflight.html' | relative_url }}">Join TestFlight</a>{% endif %}
    </div>
    <p class="requirements">Apple silicon · macOS 14+ <span>·</span> <a href="#other-platforms">Windows &amp; Linux</a></p>
  </div>
  <img class="library" src="{{ '/assets/library.svg' | relative_url }}" alt="" width="620" height="520" fetchpriority="high">
</section>

<div class="benefits">
  <div>
    <svg viewBox="0 0 24 24" aria-hidden="true"><rect x="5" y="10" width="14" height="11" rx="3"/><path d="M8 10V7a4 4 0 0 1 8 0v3m-4 5v2"/></svg>
    <h2>Local by default</h2>
    <p>Pick the folders to index. Garage builds your library on your computer.</p>
  </div>
  <div>
    <svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="10" cy="10" r="7"/><path d="m15 15 6 6M7 10h6m-3-3v6"/></svg>
    <h2>Search by meaning</h2>
    <p>Describe what you remember, even if you’ve forgotten the exact words.</p>
  </div>
  <div>
    <svg viewBox="0 0 24 24" aria-hidden="true"><path d="m14 3-3 3 7 7 3-3M14 9l-4 4M3 14l3-3 7 7-3 3M15 7l4-4m-2 6 4-4M3 21l4-4"/></svg>
    <h2>Works with your AI</h2>
    <p>Connect Claude Desktop, Cursor or another MCP client to your library.</p>
  </div>
</div>

<h2 id="a-look-inside">A look inside Garage</h2>

<div class="screenshot-tour">
  <figure class="screenshot-figure screenshot-hero" data-view="Overview">
    {% include screenshot.html name="mcp-server" alt="Garage's MCP Server page: Claude Desktop, Claude Code and LM Studio connected, and a question about a sample library answered with its sources" class="screenshot-window" %}
    <figcaption>Garage, answering a question about a sample library through its MCP server.</figcaption>
  </figure>

  <figure class="screenshot-figure" data-view="Search">
    <h3>Search that finds the meaning and the exact line</h3>
    <p>Every result shows how it matched, whether it is yours or someone else's, and the full text beside it.</p>
    {% include screenshot.html name="search" alt="Search results for 'who kept the lighthouse during the storm', ranked by hybrid search, with the top document's text beside them" class="screenshot-detail" %}
  </figure>

  <figure class="screenshot-figure" data-view="Answers">
    <h3>Answers grounded in your own files</h3>
    <p>Try a question in the app before your assistant does: a local model answers from what search returns, and cites it.</p>
    {% include screenshot.html name="try-it" alt="Try It on the MCP Server page: the question 'Who kept the Marrowgate lighthouse, and for how long?' answered by a local model, with its source" class="screenshot-detail" %}
  </figure>

  <figure class="screenshot-figure" data-view="Assistants">
    <h3>Connects to the assistants you already use</h3>
    <p>Garage finds the MCP clients on your computer and connects each one with a click.</p>
    {% include screenshot.html name="assistants" alt="Connected Assistants: Claude Desktop, Claude Code and LM Studio connected, Cursor installed and ready to connect" class="screenshot-detail" %}
  </figure>

  <figure class="screenshot-figure" data-view="Library">
    <h3>Always knows where your library stands</h3>
    <p>Documents, chunks, embeddings and distilled facts, counted on the Status page.</p>
    {% include screenshot.html name="library" alt="The Status page's library card: up to date, five documents in one source, indexed with one model, facts gleaned" class="screenshot-detail" %}
  </figure>
</div>

<script src="{{ '/assets/tour.js' | relative_url }}" defer></script>

## Where your data goes

Garage builds the index on your computer. What you share depends on the [model and assistant you choose]({{ '/privacy.html' | relative_url }}).

<div class="grid">
  <div class="card">
    <h3>On your Mac</h3>
    <p>Use the built-in model or run Ollama or LM Studio locally. Pair it with a local assistant to keep both your questions and the retrieved text on your Mac.</p>
  </div>
  <div class="card">
    <h3>With a cloud assistant</h3>
    <p>Garage uploads nothing. A connected assistant can send the excerpts it retrieves and documents it opens to its provider. Choose sources you’re comfortable sharing.</p>
  </div>
  <div class="card">
    <h3>On your network</h3>
    <p>Choose your own Ollama or LM Studio server to process documents and code. Garage keeps Mail and Messages on your computer during indexing.</p>
  </div>
</div>

<h2 id="download">Download</h2>

<div class="download-panel">
  <div class="download-panel-main">
    <h3 id="download-title">Garage for macOS</h3>
    {% if site.app_store_live %}<p id="download-detail" data-keep-text>Apple Silicon (M1 and later), macOS 14 Sonoma or later. Free on the Mac App Store, or as a signed and notarized <code>.pkg</code> installer from this site.</p>{% else %}<p id="download-detail">Apple Silicon (M1 and later), macOS 14 Sonoma or later. A signed and notarized <code>.pkg</code> installer.</p>{% endif %}
    {% if site.app_store_live %}<div class="hero-actions download-actions">
      <a id="download-app-store" href="{{ site.app_store_url }}" class="app-store-badge" target="_blank" rel="noopener"><img src="{{ '/assets/badges/download-on-the-mac-app-store.svg' | relative_url }}" alt="Download on the Mac App Store" width="156" height="40"></a>
      <a id="download-pkg" href="https://github.com/lwm-luminx/garage-rag/releases/latest" class="install-badge"><svg class="install-badge-icon" width="28" height="28" viewBox="0 0 24 24" aria-hidden="true" focusable="false"><path d="M12 2.8 20.5 7.4v9.2L12 21.2 3.5 16.6V7.4L12 2.8Zm0 0v0M3.5 7.4 12 12l8.5-4.6M12 12v9.2M7.75 5.1l8.5 4.6" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round" stroke-linecap="round"/></svg><span class="install-badge-text"><span class="install-badge-small">Download the </span><span class="install-badge-large">Mac Installer</span></span></a>
    </div>
    <p class="download-more"><a id="download-release" href="https://github.com/lwm-luminx/garage-rag/releases/latest" target="_blank" rel="noopener">All downloads on GitHub ↗</a></p>{% else %}<div class="hero-actions download-actions">
      <a id="download-pkg" href="https://github.com/lwm-luminx/garage-rag/releases/latest" class="btn btn-primary"><svg class="btn-icon" viewBox="0 0 24 24" aria-hidden="true" focusable="false"><path d="M12 3v12m0 0-5-5m5 5 5-5M5 20h14" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/></svg><span class="btn-label">Download installer</span></a>
      <a id="download-release" href="https://github.com/lwm-luminx/garage-rag/releases/latest" class="btn btn-secondary" target="_blank" rel="noopener">All downloads on GitHub ↗</a>
      {% if site.testflight_url and site.testflight_url != "" %}<a id="download-testflight" href="{{ '/testflight.html' | relative_url }}" class="btn btn-secondary">App Store beta on TestFlight</a>{% endif %}
    </div>{% endif %}
    {% if site.app_store_live %}<p><small>Get Garage from the <a href="{{ site.app_store_url }}" target="_blank" rel="noopener">Mac App Store</a>, or download the installer from this site. Both versions share one library on your computer, so you can switch between them without re-indexing. The App Store version gets its updates from the App Store instead of the in-app updater.</small></p>{% else %}<p><small>The Mac App Store version is in beta on <a href="{{ '/testflight.html' | relative_url }}">TestFlight</a>. Both versions share one library on your computer, so you can switch between them without re-indexing. The App Store version gets its updates from the App Store instead of the in-app updater.</small></p>{% endif %}
  </div>
  <div class="download-panel-aside">
    <h4>After installing</h4>
    <ol>
      <li>Open <strong>Garage</strong> from Applications. It appears in the menu bar and starts its private database.</li>
      <li>The first-run assistant picks your folders, an embedding model and the AI clients to connect.</li>
      <li>Ask Claude, or any MCP client, a question about your own files.</li>
    </ol>
    <p><small>The installer version checks for updates through Sparkle, only after asking you once; the App Store version updates through the App Store. The macOS version runs on Apple Silicon only. The <code>.zip</code> archive is on the <a id="download-release-aside" href="https://github.com/lwm-luminx/garage-rag/releases/latest" target="_blank" rel="noopener">GitHub release page</a>.</small></p>
  </div>
</div>

  <div id="download-alpha" class="hero-strip hero-alpha" hidden>
    <div class="hero-strip-text">
      <strong>🧪 <span id="download-alpha-title">Try the next version</span> <small id="download-alpha-meta"></small></strong>
      <span>Signed and notarized, but not finished. Back up <code>~/Library/Application Support/GarageApp</code> first.</span>
    </div>
    <div class="hero-strip-actions">
      <a id="download-alpha-pkg" href="https://github.com/lwm-luminx/garage-rag/releases" class="btn btn-secondary">Download</a>
      {% if site.testflight_url and site.testflight_url != "" %}<a id="download-alpha-testflight" href="{{ '/testflight.html' | relative_url }}" class="btn btn-secondary">TestFlight</a>{% endif %}
      <a id="download-alpha-notes" href="https://github.com/lwm-luminx/garage-rag/releases" class="btn btn-secondary" target="_blank" rel="noopener">What's New ↗</a>
    </div>
  </div>

<h3 id="other-platforms">Windows and Linux</h3>

<div class="grid">
  <div class="card">
    <span class="card-icon">🪟</span>
    <h3>Windows <small>alpha</small></h3>
    {% if site.windows_alpha_url and site.windows_alpha_url != "" %}<p>An early build for 64-bit Windows. It isn't finished: expect rough edges, and back up anything you index with it.</p>
    <a href="{{ '/windows.html' | relative_url }}" class="card-link">Get the Windows alpha →</a>{% else %}<p>A Windows version is on the way. The database and the indexer already build and pass their tests on Windows; the first alpha will be posted here.</p>
    <a href="{{ '/windows.html' | relative_url }}" class="card-link">About the Windows alpha →</a>{% endif %}
  </div>

  <div class="card">
    <span class="card-icon">🐧</span>
    <h3>Linux <small>command line</small></h3>
    <p>There is no desktop app for Linux, but the whole pipeline runs there: the <code>garage</code> command, the <code>garage-mcp</code> server and hybrid search, over PostgreSQL with pgvector.</p>
    <a href="{{ '/linux.html' | relative_url }}" class="card-link">Run Garage on Linux →</a>
  </div>
</div>

<h2 id="garage-2">{% if site.release_2_live %}New in Garage 2.0{% else %}Coming in Garage 2.0{% endif %}</h2>

<p>Garage 2.0 is about reaching your library from anywhere without moving it off your computer, and about talking with it.{% unless site.release_2_live %} It's in final review now.{% endunless %}</p>

<div class="grid">
  <div class="card">
    <span class="card-icon">💬</span>
    <h3>Chat with your library</h3>
    <p>A Chat page, right below Status, holds a conversation with your files. The model on your computer searches and reads your library as it goes, and cites what it used.</p>
  </div>

  <div class="card">
    <span class="card-icon">📱</span>
    <h3>Garage Remote, for iPhone and iPad</h3>
    <p>Search, read and chat with your Garage from your phone. Pair it with a QR code and a matching code; it reaches your computer over a connection sealed end to end, and holds no copy of your library. Android is in testing.</p>
    <a href="{{ '/pro/' | relative_url }}" class="card-link">Part of Garage Pro →</a>
  </div>

  <div class="card">
    <span class="card-icon">🚪</span>
    <h3>Claude and ChatGPT on the web</h3>
    <p>Garage Door gives your account one MCP address for the assistants you use on the web, and plugins for Claude and Codex with that address inside. Your computer dials out, so nothing on it listens, and the door keeps nothing you search for.</p>
    <a href="{{ '/door/' | relative_url }}" class="card-link">How Garage Door works →</a>
  </div>

  <div class="card">
    <span class="card-icon">🕸️</span>
    <h3>See how it connects</h3>
    <p>A Graph page in the Mac App Store version shows how documents, people and the facts Garage distilled from them connect, and the Facts page links straight into it.</p>
  </div>

  <div class="card">
    <span class="card-icon">🔦</span>
    <h3>Spotlight, both ways</h3>
    <p>Garage reads more kinds of document, such as RTF, older Word files and OpenDocument, with the Mac's own Spotlight importers, and your document titles and facts show up in Spotlight. Never your messages, never document text.</p>
  </div>

  <div class="card">
    <span class="card-icon">📦</span>
    <h3>Dropbox, read directly</h3>
    <p>In the Mac App Store version, add a Dropbox folder as a source and Garage reads it straight from Dropbox's own service. Its sign-in is kept on your computer; Garage Door only passes it along, sealed.</p>
  </div>

  <div class="card">
    <span class="card-icon">🔐</span>
    <h3>Access rules you can read <span class="pro-status">Open source</span></h3>
    <p>Write what each assistant may search, and which tools it may call, as a policy in Rego on the new Access page, and try it in the Test panel before you save. Your computer enforces it on every search.</p>
  </div>

  <div class="card">
    <span class="card-icon">🦀</span>
    <h3>Rebuilt in Rust</h3>
    <p>The indexer, search, the MCP server and the command line are now Rust, with the same library carried over. A damaged file is skipped and remembered instead of stopping the run.</p>
  </div>
</div>

## What Garage does

<div class="grid">
  <div class="card">
    <span class="card-icon">🗂️</span>
    <h3>Indexes what you already have</h3>
    <p>Folders, git repositories, Markdown, PDF, Office documents, scanned images and Apple Messages and Mail, parsed into searchable {% include term.html term="chunk" text="chunks" %} in a private PostgreSQL database.</p>
  </div>

  <div class="card">
    <span class="card-icon">🔎</span>
    <h3>Hybrid search</h3>
    <p>Vector similarity and full-text search fused with {% include term.html term="rrf" text="Reciprocal Rank Fusion" %}, so a question finds the meaning and a keyword finds the exact line.</p>
  </div>

  <div class="card">
    <span class="card-icon">✍️</span>
    <h3>Knows who wrote it</h3>
    <p>Git history, document metadata and path rules classify every document as authored by you, reference material or received from someone else, with the evidence recorded.</p>
  </div>

  <div class="card">
    <span class="card-icon">🔌</span>
    <h3>Works with your AI assistant</h3>
    <p>An MCP 2.0 server lets Claude Desktop, Claude Code, Cursor and other {% include term.html term="mcp" text="MCP" %} clients search your {% include term.html term="corpus" %}, read documents and ask grounded questions.</p>
  </div>

  <div class="card">
    <span class="card-icon">🧠</span>
    <h3>Local models, your choice</h3>
    <p>Embeddings and fact distillation run on the built-in llama.cpp and Core ML engines, or on the Ollama or LM Studio server you already have. Switch models without re-ingesting.</p>
  </div>

  <div class="card">
    <span class="card-icon">🛡️</span>
    <h3>Private by construction</h3>
    <p>No cloud AI client in the app. One tested egress choke point with a destination allowlist, and Garage itself never sends your messages off your computer. <a href="{{ '/support/privacy-policy.html' | relative_url }}">Read the privacy policy →</a></p>
  </div>
</div>

## How it works

<figure class="diagram">
  <picture>
    <source media="(max-width: 640px) and (prefers-color-scheme: dark)" srcset="{{ '/assets/diagrams/how-it-works-narrow-dark.svg' | relative_url }}">
    <source media="(max-width: 640px)" srcset="{{ '/assets/diagrams/how-it-works-narrow-light.svg' | relative_url }}">
    <source media="(prefers-color-scheme: dark)" srcset="{{ '/assets/diagrams/how-it-works-dark.svg' | relative_url }}">
    <img src="{{ '/assets/diagrams/how-it-works-light.svg' | relative_url }}" width="1040" height="470" loading="lazy" alt="Your folders, git repositories, documents, Messages and Mail, and cloud folders feed Garage on your computer. Garage reads each file, attributes it, splits it into passages and embeds them with on-device models into a private PostgreSQL and pgvector library. Hybrid search over that library is served over MCP: your AI assistant asks a question and gets back only the excerpts it searched for. Garage uploads nothing.">
  </picture>
</figure>

Garage walks the sources you register, extracts text, decides who wrote each document and how much to trust it, and splits it into chunks. Each chunk is embedded under every model you register, one table per model, so adding a model is a {% include term.html term="backfill" %} rather than a re-ingest. Search fuses the vector and keyword rankings and serves the result to your assistant over MCP. Everything lives in a PostgreSQL 18 + pgvector cluster the app bundles and runs for you.

<section class="pro-teaser" aria-labelledby="pro-teaser-title">
  <div>
    <span class="edition-lockup"><span>Garage</span><span class="edition-lockup-edition">Pro</span></span>{% unless site.door_live %} <span class="edition-badge">Coming soon</span>{% endunless %}
    <h2 id="pro-teaser-title">Your Garage, from anywhere</h2>
    <p>Garage Pro adds Garage Door: Claude and ChatGPT on the web, and Garage on your phone, search your Garage while your files and index stay on your own computers. Nothing on your computer listens, and the door keeps none of what passes through.</p>
    <div class="hero-actions download-actions">
      <a href="{{ '/pro/' | relative_url }}" class="btn btn-primary">See Garage Pro</a>
      <a href="{{ '/door/' | relative_url }}" class="btn btn-secondary">How Garage Door works</a>
    </div>
  </div>
</section>

<section class="edition-enterprise enterprise-teaser" aria-labelledby="enterprise-teaser-title">
  <div>
    <span class="edition-lockup"><span>Garage</span><span class="edition-lockup-edition">Enterprise</span></span> <span class="edition-badge">Coming soon</span>
    <h2 id="enterprise-teaser-title">Garage, for the whole organization</h2>
    <p>Your company's data remains in the company, and AI agents can search only what you permit, with policy you can audit.</p>
    <div class="hero-actions download-actions">
      <a href="{% if site.enterprise_url != "" %}{{ site.enterprise_url }}{% else %}{{ '/enterprise/' | relative_url }}{% endif %}" class="btn btn-primary">Learn about Enterprise</a>
      <a href="{{ '/support/contact.html' | relative_url }}" class="btn btn-secondary">Tell us what your team needs</a>
    </div>
  </div>
  <div class="enterprise-teaser-art">
    <img src="{{ '/assets/enterprise/icon.svg' | relative_url }}" alt="The Garage | Enterprise icon" width="176" height="176" loading="lazy">
  </div>
</section>

## Also a command line

The macOS app includes a `garage` command for terminal workflows and a `garage-mcp` stdio server for MCP clients (in `Garage.app/Contents/MacOS`). The same pipeline builds as those two commands with Cargo, so the indexer, extractors and search run anywhere PostgreSQL with pgvector does, [Linux]({{ '/linux.html' | relative_url }}) included. The developer documentation covers the <a href="{{ '/architecture.html' | relative_url }}">architecture</a>, <a href="{{ '/attribution.html' | relative_url }}">attribution engine</a>, <a href="{{ '/privacy.html' | relative_url }}">privacy internals</a> and <a href="{{ '/schema.html' | relative_url }}">database schema</a>.

<h2 id="open-source">Open source, on GitHub</h2>

Garage is free and open source. Everything is in one repository on GitHub: the macOS app, the Rust pipeline, the Windows app and this website.

<div class="grid">
  <div class="card">
    <span class="card-icon">📦</span>
    <h3>Source and releases</h3>
    <p>Read the code, download every release and pre-release, and follow along as the Windows version comes together.</p>
    <a href="https://github.com/lwm-luminx/garage-rag" class="card-link" target="_blank" rel="noopener">lwm-luminx/garage-rag ↗</a>
  </div>

  <div class="card">
    <span class="card-icon">🐛</span>
    <h3>Issues and ideas</h3>
    <p>Report a bug, ask a question or suggest a feature. The app's <strong>Report a Bug</strong> button fills in the details for you.</p>
    <a href="https://github.com/lwm-luminx/garage-rag/issues" class="card-link" target="_blank" rel="noopener">Open an issue ↗</a>
  </div>

  <div class="card">
    <span class="card-icon">🛠️</span>
    <h3>Contribute</h3>
    <p>Pull requests are welcome, from typo fixes to new extractors. Testing on Windows and Linux helps a lot right now.</p>
    <a href="{{ '/contributing.html' | relative_url }}" class="card-link">How to contribute →</a>
  </div>
</div>

<div class="callout callout-info">
  <div class="callout-title">💬 Need help?</div>
  <p>The <a href="{{ '/support/' | relative_url }}">Support Center</a> has the <a href="{{ '/support/guide.html' | relative_url }}">user guide</a>, <a href="{{ '/support/troubleshooting.html' | relative_url }}">troubleshooting</a>, the <a href="{{ '/support/faq.html' | relative_url }}">FAQ</a> and <a href="{{ '/support/contact.html' | relative_url }}">how to report a bug</a>.</p>
</div>

<div class="hero-strip hero-hire">
  <div class="hero-strip-text">
    <strong>👋 Made by Rick Mark-Penwell, and he's available to hire</strong>
    <span>Security and AI engineer, formerly of Meta, Coinbase, Dropbox and Microsoft, and one of the researchers behind the Apple T2 work. Open to AI security, privacy engineering and security research roles.</span>
  </div>
  <div class="hero-strip-actions">
    <a href="{{ '/about.html' | relative_url }}" class="btn btn-primary">About Rick</a>
    <a href="https://linkedin.com/in/penwellr" class="btn btn-secondary" target="_blank" rel="noopener">Get in touch on LinkedIn ↗</a>
  </div>
</div>

<script src="{{ '/assets/download.js' | relative_url }}?v={{ site.time | date: '%s' }}" defer></script>
