# Private launch inventory (redacted)

> **Status update (candidate branch):** The owner selected the **MIT License** (`Copyright (c) 2026 tony-sha`) and approved preparing a single-commit orphan candidate branch (`tony-sha/public-v0.1.0-candidate`) using `30917959+tony-sha@users.noreply.github.com` as author and committer. Local validation artifact links, eval-report loopback `base_url` entries, and ephemeral `/tmp/*.log` references were scrubbed prior to snapshot. The inventory below records the earlier private baseline (`d2f4256`) for traceability.

Read-only inventory baseline: `origin/main` at `d2f4256db843e4c8330d8a0781f5b77ebf5328de`, checked on **December 20, 2026** in the private `tony-sha/holm` repository. The audit scanned the local checkout, fetched remote refs and pull-request refs, existing GitHub PR/issue metadata, CI run metadata and logs, current build artifacts, generated native media, and the existing private release/artifact endpoints. It intentionally omits matching values.

## Public surface at the baseline

- Repository: private; default branch `main`; no homepage configured; GitHub reports no detected license.
- GitHub releases: none. Release assets: none. Actions artifacts: none at the inventory read.
- GitHub metadata: three pull requests, two open and one closed. The open PRs are `#2` (“Require explicit model selection and simplify Model Hub settings”) and `#3` (“fix(macos): align sidebar actions and creation selection”), both based on `main` and authored by the repository owner. PR `#1` is merged/closed.
- Remote advertised refs at the read: `main`, four named branches, and head/merge refs for the three PRs. The local checkout also contains many unrelated local branches and fetched audit refs; do not publish all local refs by accident.
- CI: 13 visible runs were read. The latest `main` run for `d2f4256` succeeded. The latest runs for the two open PR heads succeeded. Older `main` runs include four failures followed by successful repairs; this is historical CI metadata, not a current failure.
- Existing workflow: `.github/workflows/ci.yml` runs Rust/seed checks on `main` pushes and PRs. It has no Pages deployment, Release upload, notarization, or signing workflow.

## Findings by category

### Project license and ownership — release blocker

No root `LICENSE` exists. The eight first-party Cargo packages have no license field. GitHub has no detected license. README contribution language does not grant reuse rights. Owner approval is required for code, Swift/Rust/generated bindings, seeds, docs/design text, icon/social media, screenshots and website copy. See [LICENSE-REVIEW.md](./LICENSE-REVIEW.md); this branch deliberately does not choose a project license.

Resolved Cargo metadata contained 124 third-party packages. Declared license expressions were present for the resolved graph, including MIT/Apache combinations, MPL-2.0 UniFFI 0.29.5 crates, Unicode-3.0 additional terms, SQLite-related terms, BSD/LLVM/Unlicense alternatives and LGPL-2.1-or-later alternatives. This is a dependency inventory, not a final notice approval. The DMG rehearsal copies available license/notice files and the exact generated lockfile after rerun; owner review remains required.

### Credential-looking strings — likely fixtures, verify before publication

No private-key block, credential-bearing URL, or verified live credential was found by the redacted pattern scan. Credential-token matches are in tests and model-key parser/masking fixtures:

- `crates/holm-model-hub/tests/model_hub_tests.rs` — prefix sniff/masking examples.
- `apple/HolmKit/Tests/HolmKitTests/LocalDiscoveryServiceTests.swift` — parser fixture.
- `apple/HolmKit/Tests/HolmKitTests/ModelHubIntegrationTests.swift` — request/header round-trip fixtures.
- `apple/HolmKit/Tests/HolmKitTests/LlmHttpClientTests.swift` and `ModelHubStoreTests.swift` — provider fixture keys.
- `crates/holm-ffi/tests/ffi_e2e_tests.rs` — FFI parser fixture.

The values are visibly test-shaped and are used to assert masking, provider routing or header construction. Treat this as a **verify and optionally replace with unmistakable `TEST_ONLY` values** recommendation, not proof that a real key was never committed. Search the complete final refs again after feature merges. Historical and current test fixtures remain part of public history if the repository becomes public.

The scan also matched a historical WebDAV credential assignment and a namespaced sync constant. The reviewed contexts are test/config identifiers rather than a verified secret, but they should be checked by the owner before publication.

### Internal hosts, personal paths and author identities — history/review blocker

- Advertised history includes a design document containing a private Feishu document URL and a local source path. Report only the file/category to avoid reproducing the identifier; owner should remove, replace or retain by explicit decision before public history exposure.
- Advertised Git history contains repeated non-GitHub-noreply author/committer identities using an internal corporate domain. This is metadata in commits and cannot be removed by editing the current tree. Owner must decide whether public history should retain those identities; a history rewrite would require coordinated force-push and PR/ref review.
- Current tests include a loopback/private-network URL fixture in `apple/HolmKit/Tests/HolmKitTests/ModelHubStoreTests.swift`. It is a local provider test, not an internal service claim, but should be labeled clearly before public release.
- Current app binaries contain compiler/resource-bundle developer-path strings under the build tree. The path is not in tracked source, but a public binary could expose it. The final distribution pipeline should inspect `strings`/bundle metadata and scrub or accept this exposure explicitly.
- CI logs from existing macOS runs contain runner filesystem paths by normal tool output. They are GitHub-hosted runner paths, not a private user path, but logs become public with repository visibility; inspect before enabling public logs if the owner requires a zero-path policy.

### Distribution and deployment — not ready

- No Release assets, DMG, checksum file or public download exists at baseline.
- Current package uses an ad hoc signature. The machine has no Developer ID Application identity. `codesign --verify --deep --strict` succeeds for the local bundle, but `spctl --assess --type execute` rejects it and `xcrun stapler validate` finds no ticket. `notarytool` is installed, but no credentials/profile were used or verified.
- No Pages configuration or deployment workflow existed. This branch adds an inactive, manual GitHub Pages workflow example; it does not enable deployment, change repository visibility or touch DNS.
- The source path is the only truthful current install route. The arm64 DMG under `build/releases/0.1.0` is a private rehearsal and must not be uploaded as a public Release.

## Evidence and rerun

The scan is reproducible and redacted:

```sh
python3 scripts/audit-launch.py --github \
  --artifact build/Holm.app \
  --artifact build/site-captures
```

The scanner reports categories and locations without printing matching values. It treats base64 image payloads as media and omits them from pattern matching; it still scans SVG wrapper text, source, history, binaries, CI metadata/log archives and Release/artifact payloads. It is a pattern inventory, not a secret scanner guarantee. Fetch all intended refs and rerun after the final feature integration.

## Owner decisions before making the repository public

1. Confirm rights and select the project license/contribution terms.
2. Decide whether public history may expose internal commit identities, private design links, local paths and older test fixtures; remediate before visibility change if required.
3. Choose source-only preview or a separately signed/notarized binary. Obtain authorized Developer ID and notarization access only through the owner; never commit credentials.
4. Confirm the final feature merge, regenerate media and rerun tests, install rehearsal, audit and clean-clone path.
5. Approve the exact visibility change, Release assets, Pages workflow activation and launch-day order in [RUNBOOK.md](./RUNBOOK.md).

This report contains no secrets or raw internal identifiers by design.
