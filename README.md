# PaperDesk

A research-paper reader written in Rust. It runs on your own computer and opens in your browser: the PDF on the right, everything around the paper on the left.

## Start

You need Rust 1.92 or newer ([rustup.rs](https://rustup.rs)) and a C compiler (Xcode tools on macOS, `build-essential` on Linux, Visual Studio Build Tools on Windows).

```
cargo run --release
```

The first build takes several minutes. To open a paper straight away:

```
cargo run --release -- 10.1109/tse.2025.3641486
```

To install it as a command: `cargo install --path .`, then run `paperdesk`.

Options: `--port 8000`, `--data-dir ./my-library`, `--no-open`.

## Set up (optional, in Settings)

| Key | Why |
| --- | --- |
| OpenAlex | Free. Without it you get a small daily allowance; with it, ten times more. Get this one first. |
| Semantic Scholar | Free, on request. Similar papers and citation quotes load more reliably. |
| AI model | Needed for real chat answers and the AI reading of the method. Use Claude (an Anthropic API key, billed by use) or any OpenAI-style server. |
| Zotero | Brings the papers of one of your Zotero collections into the library. See below. |

To keep the paper's text on your machine, use Ollama: choose "OpenAI-style server", address `http://localhost:11434/v1`, and the name of a model you have pulled.

Keys can also come from `OPENALEX_API_KEY`, `S2_API_KEY`, `ANTHROPIC_API_KEY`, `OPENAI_API_KEY` and `ZOTERO_API_KEY`.

### Zotero

In Settings, under Zotero, connect one of two ways:

- **Zotero app on this computer.** Needs Zotero 7, open, with "Allow other applications on this computer to communicate with Zotero" turned on (Zotero Settings, Advanced). No key, and nothing leaves your computer.
- **Zotero web library.** Your user ID and an API key with read access, both from [zotero.org/settings/keys](https://www.zotero.org/settings/keys). Works without Zotero open, but only for what Zotero has synced.

Then, in your library, choose **Link a Zotero collection**. Pick the library first: My Library, or one of your group libraries. If your groups can't be listed, choose "Another group, by its ID" and type the number from the group's address on zotero.org (zotero.org/groups/1234567). With the web library, the API key must be allowed to read that group. Pick the collection next. Its papers come in right away; press **Sync now** to bring in ones added since. Each item is looked up by its DOI, then arXiv ID, then link, then title. The PDF saved in Zotero is used when there is one, otherwise a free copy. A PDF on its own in the collection is read and matched like an upload.

PaperDesk only reads from Zotero; it never changes your Zotero library. Items it cannot find are listed after the sync and tried again next time. A paper you remove from PaperDesk is not brought back by a later sync.

## What each panel does

| Panel | What you get | Where it comes from |
| --- | --- | --- |
| Overview | Details, abstract, BibTeX, chart of older and newer connected papers | OpenAlex, arXiv |
| Chat | Answers with page links; quotes checked against the PDF | Your AI model. Without one: best-matching passages |
| Method | Research questions, method, data, test setup, validation, results, limits, future work | Your AI model, or built-in rules |
| Score | 12 checks with visible reasons and weights you can change | Rules in `src/score.rs`, no AI |
| References | Everything it cites, tied to the numbers in the PDF | OpenAlex, Semantic Scholar, the PDF |
| Cited by | Papers citing it, often with the sentence that mentions it | OpenAlex, Semantic Scholar |
| Similar | Related papers and why each is listed | Shared references, Semantic Scholar, OpenAlex |
| People | Authors, their other papers, and others working on the topic | OpenAlex |
| Timeline | Received, posted and published dates, key citing papers, citations by year | arXiv, Crossref, OpenAlex |
| News | News and discussion | Google News, Hacker News |
| Current work | Recent papers, yearly volume, code | OpenAlex, GitHub |

## Know the limits

- **The score is a reading aid.** It shows what a paper reports and how it was received, not whether it is right. Checks it can't judge are left out, not counted as zero. Fix your weights before you compare papers.
- **Without an AI model, Method uses text patterns.** It finds the right area more often than the right sentence.
- **A checked quote proves the words are in the PDF.** It does not prove the AI understood them.
- **Some publishers block downloads.** Save the PDF yourself and add it; everything else still works.
- **Scanned PDFs** can be read on screen, but chat and method need real text.
- **Author profiles** are built automatically by OpenAlex and sometimes mix up people with the same name.

## Privacy

The library, PDFs, chats and keys stay in one folder on your computer (shown in Settings). The server accepts connections from this computer only. Paper titles, IDs and topics go to the services above. With the Zotero web library, your Zotero key goes only to zotero.org. The paper's text goes only to the AI provider you choose, and only when you chat or press "Read with AI".

## Code map

```
src/main.rs       server and routes
src/papers.rs     opening papers: ID, link, title or upload
src/insight.rs    what each panel shows
src/textscan.rs   headings, sentences, reference list, quote checking
src/score.rs      the quality score
src/llm.rs        Claude and OpenAI-style models
src/sources/      one file per outside service
web/              the interface (no build step, packed into the program)
tests/e2e.rs      full run against stand-in services
```

`cargo test` runs everything offline.

## Licenses

PaperDesk: MIT. Bundled: [PDF.js](https://mozilla.github.io/pdf.js/) (Apache 2.0) and Atkinson Hyperlegible Next (SIL Open Font License); see `web/vendor`.
