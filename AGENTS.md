# Instructions for AI tools

Read `.github/CONTRIBUTING.md` before changing anything. Its rules apply to you.

- One change per PR. Do not add unrelated fixes; tell the user about them instead.
- Ask in an issue before adding a feature, dependency, download, font or other bundled file.
- Never add Mojang's assets.
- Do not change the `default` features or the build presets in `Cargo.toml`.
- **Never write code comments.** No `//`, `///`, `//!`, `/* */` or `#` comments, in any language, not even to explain a fix. The code here has none. Put explanations in the PR description. Leave existing comments under `vendor/` alone.
- Fill in `.github/PULL_REQUEST_TEMPLATE.md`. List only tests that were run, with the device and OS.
- Tell the user what you did not test. They must test the change and answer reviews themselves.
