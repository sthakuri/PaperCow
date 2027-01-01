# PaperCow

**Read, check and chat with research papers, privately on your own computer.** Free and open source.

Website: [papercow.org](https://papercow.org)

A research-paper reader written in Rust: the PDF on the right, everything around the paper on the left. On Windows it opens in its own window; on macOS and Linux, in your browser.

> **Used PaperDesk before?** PaperCow is the same app under a new name. The first time it starts, it moves your library (papers, PDFs, chats and settings) from the old `paperdesk` folder to the new `papercow` folder. If the old app is still open, it keeps using the old folder until next time.

## Start

**Windows:** download the [latest release](https://github.com/sthakuri/PaperCow/releases/latest), unzip it and open `papercow.exe`. There is nothing to install.

**macOS and Linux, or to build it yourself:**

You need Rust 1.92 or newer ([rustup.rs](https://rustup.rs)) and a C compiler (Xcode tools on macOS, `build-essential` on Linux, Visual Studio Build Tools on Windows).

```
cargo run --release
```

The first build takes several minutes. To open a paper straight away:

```
cargo run --release -- 10.1109/tse.2025.3641486
```

To install it as a command: `cargo install --path .`, then run `papercow`.

Options: `--port 8000`, `--data-dir ./my-library`, `--no-open` (only run the server), `--browser` (Windows: use your browser instead of the window).

### Windows

PaperCow opens as a desktop app with its own window and icon; closing the window quits it. The program is a single file: `target\release\papercow.exe` after `cargo build --release`, or `%USERPROFILE%\.cargo\bin\papercow.exe` after `cargo install`. Pin it to the taskbar or make a shortcut to it like any other program.

The window uses Microsoft Edge WebView2, which comes with Windows 11 and current Windows 10. If it is missing, PaperCow says so; install it from [Microsoft](https://go.microsoft.com/fwlink/p/?LinkId=2124703) or start with `--browser`. Links to other sites open in your usual browser.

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

Tags you gave a paper in Zotero come with it. **Sync now** also adds tags you have since given in Zotero to papers you already have. Tags Zotero added by itself from web pages are left out. A tag you take off in PaperCow stays off, and taking one off in Zotero doesn't remove it here.

PaperCow only reads from Zotero; it never changes your Zotero library. Items it cannot find are listed after the sync and tried again next time. A paper you remove from PaperCow is not brought back by **Sync now**. **Import everything again** brings back all the papers of the linked collection that are missing from your library, including those you removed, for example after clearing it. Their old notes and chats don't come back.

Most buttons and tabs are icons. To see the name of one, point at it, reach it with the Tab key, or hold a finger on it. The names are the ones used on this page.

## Reading a paper

**Print.** Choose **Print** above the PDF, or press Ctrl+P. Print all pages, the one you are on, or some of them, with or without your highlights and drawings. Pages are sent to the printer as pictures, so text in a PDF saved this way can't be selected; for that, use the original file.

**Explain or translate a passage.** Select text in the PDF and choose **Explain** or **Translate**. The answer uses the rest of the paper as context, and you can save it as a note. This needs an AI model; without one, you get the abbreviations in the passage and related passages from the paper.

**Several papers at once.** Every paper you open gets a tab, and stays there until you close it, also after a restart. PaperCow remembers the page, the zoom and the panel of each, so you go on where you were.

- **Switch quickly:** press Ctrl+K (or the **+** next to the tabs) and type a few letters of a title or author. Open papers come first, the last one you used on top, so Ctrl+K and Enter goes back and forth between two. A DOI, arXiv ID, link or a new title is looked up.
- **Side by side:** choose **Side by side** above the PDF, or press Ctrl+Enter in the switcher. Both papers can be scrolled, searched, highlighted and drawn on. Drag the bar between them to share the room, or swap them. The side panel hides to make room; choose one of its tabs to show it, and again to hide it.
- **More keys:** Ctrl+Tab goes to the next tab and Alt+1 to Alt+9 to a certain one. In the Windows app, Ctrl+W closes a tab and Ctrl+Shift+T brings it back; a browser keeps these, and Ctrl+Tab, for itself. A click with the middle button also closes a tab.

**Reading mode.** Choose **Reading mode** above the PDF, or press F11, to see only the paper, on the whole screen. The page controls and the pen tools stay. Press Esc or F11, or choose **Leave reading mode**, to go back. Things that open in a side panel, such as Explain, also bring the panels back.

**Go from section to section.** The arrows next to the page controls go to the previous and next section or subsection in reading mode, and Alt+↑ and Alt+↓ do so at any time. The button beside them says which section you are in; choose it for a list of all of them. Outside reading mode, only the list is shown. **Back to where I was** returns to where you left off.

**See a figure or section without leaving your place.** Point at "Figure 3", "Table 2" or "Section 4.1" in the text, where it has a dotted line under it, to see it in a small window. Click to go there. On a touch screen, tap to see it and choose **Go there**.

**Color of the pages.** Choose **Color of the pages** above the PDF for white, sepia or dark pages. Only the screen changes: prints and the PDF stay as they are. On dark pages, pictures are dark too, so photos look unusual.

**Save your highlights in the PDF.** In the Notes panel, choose **Save PDF with highlights** to get a copy of the PDF with your highlights, their notes and your drawings in it, for any PDF reader. The PDF in your library is not changed.

**Touch and pen.** On a touch screen such as a Microsoft Surface, buttons and lists are larger. On the page:

- **Fingers:** drag to scroll, pinch to zoom. Hold a finger on a word to select it, and keep it down and drag to select more. Tap a highlight to open it. In a chart or the map, the first tap says what a dot is and the second opens it.
- **Pen:** when you bring a pen, such as the Surface Slim Pen, near the window, a bar with its tools appears above the page. It goes away when you use the mouse again. **Select text** offers the same choices as the mouse, **Highlight** marks what you drag over straight away, **Draw** writes on the page, thicker when you press harder, and **Erase** removes lines, and highlights that have no note.
- **Pen buttons:** the other end of the pen always erases. Drag with the side button held to select text while you draw, or to highlight while you select.
- **Undo** (or Ctrl+Z) takes back what the pen did last.

Drawings are saved as you go and can be printed with your highlights.

**Copy a table.** In the Figures panel, choose **Get as CSV** under a table, compare the result with the page, then copy or save it.

**Read a scan.** When a PDF has pages without text, its Overview offers **Recognize the text**. Afterwards you can search, highlight and chat with it like any other paper. This runs on your computer and takes several seconds a page; keep PaperCow open while it works. English is built in. Other languages are downloaded the first time you use them.

## Working across your library

On the library page:

- **Collections, tags and reading status** sort your papers. Tick some and choose **Organize**, or use Organize on a paper's Overview. A paper can be in several collections. **Move to collection** puts the ticked papers in one collection, new or existing, and takes them out of the ones they were in unless you untick that. When you narrow the library to a collection, tag or status, search, the map and exported citations cover only those papers.
- **Search** finds words or a "quoted phrase" in the full text of every paper with a PDF, in the titles, authors and abstracts of all of them, and in your own highlights and notes. Each match links to its page.
- **Remove papers.** Tick some, or **Select all**, and choose **Remove**. **Clear library** removes every paper. Their PDFs, notes and chats go too, so save a backup first if you may want them back.
- **Tick papers** to work with several at once (Compare and Ask take up to eight):
  - **Compare** puts their method side by side: research questions, data, test setup, validation, results, limitations, plus the statistics check and code links. "Read with AI" fills in the papers that were only read by rules. "Copy as Markdown" gives the table for your notes.
  - **Ask these papers** asks them one question together. Answers cite paper and page, like [P2, p. 5], and quotes are checked against the PDFs. Without an AI model you get the best-matching passages. Nothing is saved.
- **Cite** (for ticked papers) and **Export citations** (for all of them) give BibTeX, RIS, APA, MLA, IEEE or Vancouver, to copy or save.
- **Export notes** saves every highlight and note as one Markdown file.
- **Map of your library** draws how your papers connect: who cites whom, groups of papers that build on the same work, and the papers several of yours cite that aren't in your library yet. The map is in 3D: drag to turn it, hold Shift and drag to move it, and zoom with the buttons, Ctrl and the mouse wheel, or a pinch. With two fingers you move and zoom at once. On the keyboard, the arrow keys turn it, and + and - zoom. The groups are also listed below the map.

### Following new work

Follow a paper (in its Cited by panel) to hear about new papers citing it, an author (on their profile), or a topic (in Current work, or on the **Following** page). PaperCow looks when it starts and twice a day while it is open, and your library page says what is new. What was already out when you started following is not reported.

Preprints in your library are looked up once a week. When one has been published, its Overview offers to switch to the published version. Your PDF, notes, chat and BibTeX key stay as they are.

You can turn both off in Settings.

### LaTeX

Name a `.bib` file in Settings and PaperCow keeps it up to date with your whole library. Each paper's key is given once and then kept, so `\cite` commands go on working. PaperCow never overwrites a `.bib` file it didn't make, and changes you make in its file by hand are lost.

A collection can have a `.bib` file of its own: open the collection in your library and choose **Keep a .bib file**.

### Systematic reviews

Under **Systematic reviews** in your library:

1. Export the results of each database search as RIS, PubMed (`.nbib`) or BibTeX, and import the files one source at a time. Repeats are spotted and counted; you can undo a wrong match.
2. Screen titles and abstracts one by one, with the keys I (include), E (exclude), S (skip), D (duplicate) and U (undo).
3. Decide on the full texts. Each exclusion needs a reason.
4. Save the PRISMA 2020 flow diagram (SVG), every decision (CSV), and the citations of the included studies.

Under **Meta-analysis**, pool the results of the included studies, one outcome at a time. Type in the numbers each paper reports, or paste them from a spreadsheet.

- **What can be pooled:** events in two groups (risk ratio, odds ratio, risk difference), means in two groups (mean difference, Hedges' g), hazard ratios and other estimates with their confidence intervals, correlations, and proportions.
- **Methods:** inverse variance, with random effects (REML or DerSimonian-Laird, and Hartung-Knapp intervals) or a common effect.
- **What you get:** the pooled result, heterogeneity, a prediction interval, subgroups, the result without each study in turn, a forest plot and a funnel plot (SVG), Egger's test from ten studies, and a paragraph for your paper. The CSV file uses the column names of the R package metafor.

If you already have the numbers, you can make a review and go straight to the meta-analysis without importing any records.

With a colleague, use the **Second screener** tab. Save the records as a file and send it; your colleague opens it in their own PaperCow and screens without seeing your decisions. Swap decision files when you have both finished. You then see how far you agree (Cohen's kappa) and settle the differences one by one. PaperCow sends nothing itself: how you pass the files on is up to you.

Imported records stay in the review; they are not added to your library until you open them.

### Backup, and moving to another computer

**Save a backup** in Settings gives one `.zip` with your papers, PDFs, notes, chats, collections and reviews. API keys are left out. To bring it back, choose **Restore a backup**, then close PaperCow and open it again. A backup takes the place of the library you have; the two are not merged. The library that was there is kept in a `before-restore-…` folder next to it.

On a computer where PaperCow has no settings yet, the restore also brings your other settings. Set API keys and `.bib` files again afterwards.

## What each panel does

| Panel | What you get | Where it comes from |
| --- | --- | --- |
| Overview | Details, abstract, citation, chart of older and newer connected papers | OpenAlex, arXiv |
| Notes | Your highlights and notes. Select text in the PDF to add one; export as Markdown for Obsidian, Logseq or any editor | You |
| Chat | Answers with page links; quotes checked against the PDF | Your AI model. Without one: best-matching passages |
| Figures | Every figure and table with its caption, and a link to its page. Tables can be copied or saved as CSV | Rules, no AI |
| Terms | Abbreviations and symbols, with the page that explains each | Rules; your AI model finds more symbols |
| Method | Research questions, method, data, test setup, validation, results, limits, future work | Your AI model, or built-in rules |
| Score | 12 checks with visible reasons and weights you can change | Rules in `src/score.rs`, no AI |
| Checks | Retractions, corrections and expressions of concern, for the paper and the papers it cites; p-values recomputed from the reported tests, and impossible means (GRIM); code and data statements, and whether the links still work | Crossref (with Retraction Watch), OpenAlex; rules in `src/statcheck.rs`, no AI; GitHub, GitLab, Zenodo, OSF, Hugging Face |
| References | Everything it cites, tied to the numbers in the PDF | OpenAlex, Semantic Scholar, the PDF |
| Cited by | Papers citing it, often with the sentence that mentions it, sorted into those that back it up, push back, or only mention it | OpenAlex, Semantic Scholar; word rules, or your AI model |
| Similar | Related papers and why each is listed | Shared references, Semantic Scholar, OpenAlex |
| People | Authors, their other papers, and others working on the topic | OpenAlex |
| Timeline | Received, posted and published dates, key citing papers, citations by year | arXiv, Crossref, OpenAlex |
| News | News and discussion | Google News, Hacker News |
| Current work | Recent papers, yearly volume, code | OpenAlex, GitHub |

The number next to a panel's name is how much is in it; for Score it is the score, and for Checks the things to look at. Similar, Timeline, News, Current work and Checks get theirs once you open them, because they ask other services.

## Know the limits

- **The score is a reading aid.** It shows what a paper reports and how it was received, not whether it is right. Checks it can't judge are left out, not counted as zero. Fix your weights before you compare papers.
- **Without an AI model, Method uses text patterns.** It finds the right area more often than the right sentence.
- **A checked quote proves the words are in the PDF.** It does not prove the AI understood them.
- **Some publishers block downloads.** Save the PDF yourself and add it; everything else still works.
- **Text recognition makes mistakes**, most often in formulas, small print, tables and poor scans. Check numbers and quotes against the page. For recognized pages, "checked against the PDF" means checked against the recognized text. Pages scanned sideways are only read if the PDF marks them as rotated.
- **Tables are read from where the words sit on the page.** Merged cells and cells with several lines can end up in the wrong place, and tables that are pictures can't be read until their text is recognized.
- **Figures and terms are found by their wording**, such as "Figure 1:" or "support vector machine (SVM)". Unusual forms are missed.
- **The statistics check reads only results written out in the text**, in the usual form such as `t(28) = 2.20, p = .04`. Tables are not read. A mismatch is often a typo. The GRIM check only applies to whole-number data, such as answers to a single question.
- **Notices are only as complete as Crossref.** A retraction the publisher never registered, and Retraction Watch hasn't recorded, won't show up.
- **Sorting citations by word rules is rough.** It misses most disagreement and can't always tell which paper a sentence is about. "Sort with AI" does better, but read the sentence before relying on it.
- **A working link isn't proof the code or data are complete.** Open the repository to see what is there.
- **The map only knows papers matched to a published record**, and draws its groups from citations and shared references, not from what the papers say.
- **Asking several papers at once sends less of each**: the text limit in Settings is shared between them, so long papers are cut down to the parts that match the question.
- **Following depends on OpenAlex.** A new paper shows up once OpenAlex lists it, usually days after it appears. Only papers dated within about the last year count as new, and at most 100 are looked at per check.
- **A published version can be missed** when its title changed and neither arXiv nor Crossref links the two.
- **Citations are only as good as the public record.** Check names, capitals and page numbers before you submit. Formatted styles are plain text, without italics.
- **Sections come from the PDF's own outline.** Without one, PaperCow looks for headings by their numbers and type, so some can be missing or wrong. When it finds none, the section buttons are hidden.
- **Highlights are kept by PaperCow, not written into the PDF in your library.** Save a copy to have them in a PDF. That copy leaves out notes about the whole paper, and highlights whose words aren't found on the page; PaperCow tells you when it does. A drawn line has one thickness there. Highlights already in a PDF are shown, but are not in the Notes panel. Scans need their text recognized first.
- **Previews are cut out of the page by where the text is**, so one can show a little too much or too little. Figures and sections PaperCow didn't find have no preview.
- **Drawings stay where you put them on the page.** If you replace the PDF with one laid out differently, highlights move with their words but drawings don't. Handwriting is not turned into text, and is not in the exported notes.
- **Reviews take two screeners at most**, and each record counts as one report and one study.
- **A meta-analysis is only as good as its numbers and the choice of studies.** You enter the numbers yourself, and PaperCow can't tell whether the studies are similar enough to combine. It doesn't offer Mantel-Haenszel or other methods for rare events, network meta-analysis or meta-regression. Meta-analyses are not part of the files you share with a second screener.
- **Backups are made only when you ask.** There is no automatic backup.
- **Author profiles** are built automatically by OpenAlex and sometimes mix up people with the same name.

## Privacy

The library, PDFs, notes, reviews, chats and keys stay in one folder on your computer (shown in Settings; on Windows, `%APPDATA%\papercow\data`, or `PaperCow Library` in your user folder for the Microsoft Store version, which starts with a copy of the library you already have). The server accepts connections from this computer only. Paper titles, IDs and topics go to the services above. The Checks tab visits the code and data links printed in the paper, and asks Crossref about the DOIs of its references. What you follow is looked up at OpenAlex, and preprints also at arXiv and Crossref, without you pressing anything; turn this off in Settings. With the Zotero web library, your Zotero key goes only to zotero.org. The paper's text goes only to the AI provider you choose, and only when you ask for something that uses it, such as chat, "Read with AI" or Explain. With Claude, Explain also sends a picture of the passage you selected, so that formulas are read correctly. Text recognition runs on your computer; only the data for languages other than English is downloaded, from jsdelivr.net.

## Code map

```
src/main.rs       server and routes
src/desktop.rs    the Windows window (WebView2)
src/papers.rs     opening papers: ID, link, title or upload
src/insight.rs    what each panel shows
src/figures.rs    finding figure and table captions
src/terms.rs      abbreviations and symbols
src/explain.rs    explaining or translating a passage
src/ocr.rs        keeping recognized text, and language data
src/textscan.rs   headings, sentences, reference list, quote checking
src/score.rs      the quality score
src/statcheck.rs  p-values recomputed from reported tests, and the GRIM test
src/availability.rs  code and data statements, and checking their links
src/stance.rs     whether citing papers back a paper up or push back
src/library.rs    across the library: search, compare, asking several papers, the map
src/follow.rs     watch lists, and preprints that have been published
src/notes.rs      highlights and notes
src/ink.rs        drawings made with a pen
src/cite.rs       BibTeX, RIS and formatted citations, and the .bib file
src/review.rs     systematic reviews and the PRISMA diagram
src/meta.rs       meta-analysis: effect sizes, pooling, forest and funnel plots
src/second.rs     a second screener: sharing, agreement and settling differences
src/shelf.rs      collections, tags and reading status
src/backup.rs     backing up the library and restoring it
src/llm.rs        Claude and OpenAI-style models
src/sources/      one file per outside service
web/              the interface (no build step, packed into the program)
web/across.js     the library pages: search, compare, ask, map
web/icons.js      the icons, and showing their names
web/outline.js    finding the sections of a PDF
web/refs.js       mentions of figures and sections, and where those are on the page
web/glance.js     showing them when pointed at
web/steady.js     no blank pages: drawing ahead, small previews, and a
                  smooth change from one paper to the next
web/annotate.js   highlights and drawings for a copy of the PDF
web/paper.js      white, sepia or dark pages
web/sections.js   the list of sections, and going from one to the next
web/pen.js        the pen and its tools, and selecting with a finger
web/map.js        the map, in 3D
web/tabs.js       tabs, the switcher, and two papers side by side
web/ocr.js        text recognition, run in the window with Tesseract
web/tables.js     rows and columns of a table, from word positions
web/figures.js, terms.js, explain.js, notes.js, cite.js, follow.js, review.js, meta.js, organize.js, backup.js, print.js  one per feature
assets/           the Windows program icon
docs/             the website, papercow.org
tests/e2e.rs      full run against stand-in services
tests/tables.mjs  reading tables
```

`cargo test` runs offline. The table reader has its own test, which needs Node.js: `node --test tests/tables.mjs`.

## Contributing

[Request a feature](https://github.com/sthakuri/PaperCow/issues/new?template=feature_request.yml), [report a problem](https://github.com/sthakuri/PaperCow/issues/new?template=bug_report.yml), or send a pull request: see [CONTRIBUTING.md](CONTRIBUTING.md).

## Licenses

PaperCow: MIT. Bundled: [PDF.js](https://mozilla.github.io/pdf.js/) (Apache 2.0), [Tesseract.js](https://github.com/naptha/tesseract.js) with Tesseract and its English data (Apache 2.0), and Atkinson Hyperlegible Next (SIL Open Font License); see `web/vendor`.
