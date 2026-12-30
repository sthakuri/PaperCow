# Microsoft Store listing

**Category:** Education, or Productivity
**Price:** Free
**Website:** https://papercow.org
**Privacy policy:** https://papercow.org/#privacy
**Support:** https://github.com/sthakuri/PaperCow/issues

## Short description

Read, check and chat with research papers, privately on your own computer.

## Description

PaperCow puts the PDF on the right and everything around it on the left: your notes, its references, who cites it, and whether its numbers and links hold up.

READ: Open a paper by DOI, arXiv ID, link or title, or add a PDF. Highlight, take notes, list figures and tables, and recognize the text of scans.

CHECK: See retractions and corrections, recomputed p-values, code and data links that no longer work, and a quality score with a reason for every point.

ASK: Chat with a paper, explain or translate a passage, and compare papers. Quotes are checked against the PDF.

EXPLORE: Follow references, citing papers, similar papers, authors and news.

ORGANIZE: Use collections, tags, full-text search, a map of your library, Zotero import and citation export.

REVIEW: Run systematic reviews with a second screener, a PRISMA 2020 flow diagram, and meta-analysis.

Full chat answers, explanations and translations need an AI model that you provide: a Claude API key (paid to Anthropic), or an OpenAI-style server such as Ollama on your own computer. AI answers can be wrong. Almost everything else works without one.

Your library stays on your computer. PaperCow is free and open source under the MIT license.

## Search terms

research papers, PDF reader, citations, systematic review, meta-analysis, literature review, Zotero

## Why the app needs runFullTrust

PaperCow is a Win32 desktop program written in Rust. It runs a small web server that only this computer can reach and shows its pages in a WebView2 window. It keeps the user's library in a folder in their user profile and can write a .bib file to a folder the user chooses. These need a full-trust desktop process.

## Notes for certification

No account or key is needed. To test, start PaperCow, type 1706.03762 in the box at the top and choose Open paper. An internet connection is needed to look up papers.
