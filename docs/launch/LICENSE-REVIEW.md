# License decision before public launch

Inventory baseline: `origin/main` at `d2f4256`, checked on 2026-12-19. This is an engineering inventory and a decision request, not a license grant or legal opinion.

## Project license decision — MIT License

The owner selected the **MIT License** (`Copyright (c) 2026 tony-sha`).

- Root [`LICENSE`](../../LICENSE) file contains the standard MIT License text.
- Root `Cargo.toml` defines `[workspace.package]` `license = "MIT"` and `repository = "https://github.com/tony-sha/holm"`, inherited via `license.workspace = true` across all 10 first-party crates.
- `README.md`, `README.zh-CN.md`, `CONTRIBUTING.md`, `site/copy.json`, and launch docs now state the MIT License consistently.

## Resolved dependencies

The local Cargo resolution had 124 third-party packages, including build tools and target-specific packages. All declared a license expression. This is the full resolved graph, not a claim that every package is linked into the macOS executable. SwiftPM has no external package dependencies; it links the locally built core binary. The ignored `Cargo.lock` and moving Rust `stable` mean a fresh resolution can change; the DMG rehearsal preserves its exact generated lock and dependency inventory.

| Dependency group | Observed declaration | Distribution review |
| --- | --- | --- |
| Most Rust dependencies | MIT and/or Apache-2.0 expressions | Preserve required copyright/license/notice files for the chosen permitted terms. |
| UniFFI 0.29.5 family (8 crates) | MPL-2.0 | Review applicable file-level source/distribution obligations; provide exact source pointers and any modified covered files. The crate archives omit the license text, so the rehearsal also preserves the exact upstream license. |
| `unicode-ident` | `(MIT OR Apache-2.0) AND Unicode-3.0` | Preserve the additional Unicode terms as well as the chosen code license. |
| `libsqlite3-sys` 0.30.1 and bundled SQLite | Wrapper declares MIT; bundled database has its own upstream copyright statement | Preserve wrapper terms and verify the bundled SQLite provenance/copyright statement. |
| Other target-specific packages | Alternative BSD / Unlicense / LLVM-exception / LGPL expressions | Select and document the applicable alternatives for what is actually shipped; do not infer a required LGPL choice when another permitted alternative is selected. |

`scripts/package-macos-dmg.py` copies available upstream license/notice files, creates an exact package/version/source index, preserves the generated `Cargo.lock`, and downloads the UniFFI MPL text for **v0.29.5**. Treat these as a review aid; the owner must approve first-party rights and the final binary's complete notice/source bundle before distribution. If UniFFI's resolved version changes, update the helper's explicit source/license version before packaging.

## Primary references for the owner

- GitHub licensing and unlicensed repositories: https://docs.github.com/en/repositories/managing-your-repositorys-settings-and-features/customizing-your-repository/licensing-a-repository
- SPDX license identifiers: https://spdx.org/licenses/
- Mozilla MPL 2.0 FAQ: https://www.mozilla.org/en-US/MPL/2.0/FAQ/
- Exact UniFFI source and license: https://github.com/mozilla/uniffi-rs/tree/v0.29.5
- SQLite copyright statement: https://sqlite.org/copyright.html

## 已决定的项目许可证

负责人已拍板采用 **MIT License**（`Copyright (c) 2026 tony-sha`），根目录 `LICENSE`、10 个 Rust crate `Cargo.toml`、双语 `README`、`site/` 与发布文档已同步更新。UniFFI 的 MPL-2.0、Unicode 附加条款和实际分发包的第三方声明仍需在二进制分发时随包保留。
