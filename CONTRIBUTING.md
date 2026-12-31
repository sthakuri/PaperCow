# Contributing to PaperCow

Thank you for helping. Feature requests, problem reports and pull requests are all welcome.

## Ideas and problems

- [Request a feature](https://github.com/sthakuri/PaperCow/issues/new?template=feature_request.yml)
- [Report a problem](https://github.com/sthakuri/PaperCow/issues/new?template=bug_report.yml)

Look through the [open issues](https://github.com/sthakuri/PaperCow/issues) first. If yours is there, add a comment. Issues are public, so leave out API keys and unpublished text.

## Sending a change

For anything large, open a feature request first, so that we can agree on the approach before you spend time on it.

1. Fork the repository and make a branch.
2. Build and run it with `cargo run`. The README lists [what you need](README.md#start).
3. Make the change, with a test where one makes sense.
4. Run `cargo test`. If you changed `web/tables.js` or `web/outline.js`, also run `node --test tests/tables.mjs tests/outline.mjs`, which needs Node.js.
5. Open a pull request that says what changed, why, and how you checked it.

## How the code is arranged

The server is written in Rust (`src/`). The interface is plain JavaScript and CSS (`web/`), without a build step. The README has a [code map](README.md#code-map).

A few rules keep PaperCow what it is:

- **Private by default.** Don't add tracking, and don't contact a new service without the person asking for it. List every service in the README's Privacy section.
- **Useful without AI.** A feature that uses a model should still offer something without one, where it can.
- **Honest about limits.** Show where a result comes from, and add known weaknesses to the README.
- **Few dependencies.** Explain in the pull request why a new one is needed.
- **Tests run offline.** `tests/e2e.rs` uses stand-ins for the outside services.

## The website

[papercow.org](https://papercow.org) is the `docs/` folder, published by GitHub Pages. It is plain HTML and CSS. For a new release, update the version, file size and download links in `docs/index.html`.

The Microsoft Store package is made with `packaging/windows/build.ps1`, and `packaging/windows/store-listing.md` holds the text for the Store page.

## License

By contributing, you agree that your work is published under the [MIT license](LICENSE).
