# Contributing to Holm

Thank you for your interest in **Holm**! We welcome bug reports, architectural improvements, native shell polish, deterministic eval cases, and new built-in Seed Islands.

---

## Prerequisites

- **Rust stable** with `rustfmt`, `clippy`, and Apple cross-compilation targets (`aarch64-apple-darwin`, `aarch64-apple-ios`, `aarch64-apple-ios-sim`) — [`rust-toolchain.toml`](./rust-toolchain.toml) follows stable; it does not pin an exact version
- **Apple Toolchain**: Xcode 16+ / Swift 6 (supporting macOS 15.0+ and iOS 18.0+ SDKs)

Verify and install any missing Rust targets in one command:

```bash
./scripts/bootstrap-env.sh
```

---

## Local Development Workflow

### 1. Build `HolmCore.xcframework` & UniFFI Swift Bindings

```bash
./scripts/build-xcframework.sh
```

This builds the host `libholm_ffi.dylib`, generates Swift bindings (`apple/HolmKit/Sources/HolmCoreFFI/holm_ffi.swift`) using the workspace `uniffi-bindgen`, cross-compiles static libraries for macOS and iOS targets, and outputs `apple/Frameworks/HolmCore.xcframework`.

### 2. Run the Full Verification Suite

Before opening a pull request, run the full check script:

```bash
# Run all checks (builds HolmCore.xcframework automatically if missing)
./scripts/check.sh

# Force a clean XCFramework rebuild before running all checks
./scripts/check.sh --with-xcframework
```

`./scripts/check.sh` verifies:
- Byte-for-byte parity between `./seeds/*.json` and `./apple/HolmKit/Sources/HolmKit/Resources/Seeds/*.json`
- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test --workspace` (12 crates, including 10 deterministic eval cases and 20 Golden Eval v2 cases; use test output for current counts)
- `swift test --package-path apple -Xswiftc -warnings-as-errors` (Swift 6 strict-concurrency tests)
- `HolmMacApp` (macOS 15), `HolmKit` (iOS 18 Simulator), `HolmApp` (iOS 18 Simulator) Swift 6 builds/typechecks, `scripts/gen_xcodeproj.py --check`, and `xcodebuild` builds for `HolmMac` and `Holm`

### 3. Launch the macOS App Locally

```bash
./scripts/run-macos.sh
```

Use `--rebuild --debug` or `--rebuild --release` to force repackaging `build/Holm.app`.

The package is ad hoc signed for local development, not Developer ID signed or notarized. See [installation status](./docs/launch/INSTALL.md) for source builds and the iPhone developer path. Holm is licensed under the [MIT License](./LICENSE) (Copyright (c) 2026 tony-sha).

### 4. Preview the Bilingual Website

```bash
python3 scripts/build-site.py
python3 scripts/check-site.py
python3 -m http.server 4173 --bind 127.0.0.1 --directory build/site
```

Use Python 3.10+ and open `http://127.0.0.1:4173/` or `/zh/`. No npm dependencies or deployment credentials are needed. [Website documentation](./site/README.md) covers native media regeneration, release links and the inactive deployment example.

---

## Architecture & Code Conventions

Please keep these core boundaries intact when contributing:

1. **Pure Synchronous Rust Core (`crates/`)**
   - `holm-core` runs synchronously with zero async FFI callbacks.
   - `holm-ffi` exposes a flat `HolmEngine` boundary via Mozilla UniFFI—never expose `serde_json::Value` or recursive UI trees across FFI.
   - Format with `cargo fmt --all` and ensure zero Clippy warnings (`-D warnings`).

2. **Thin Native Shells (`apple/`)**
   - Swift 6 strict concurrency is enforced (`-warnings-as-errors`).
   - Keep `HolmKit` rendering pure and non-evaluating: `ArenaRootView` renders flat `FlatResolvedNode` snapshots using `.id(node.renderId)` for SwiftUI view identity while preserving `node.irNodeId` for targeted Shaper edits.
   - Route BYOK secrets through `PlatformSecretStore`: stable Team-signed builds use `KeychainStore`, while ad hoc / unsigned macOS builds use the restricted `FileSecretStore` (`0600` file / `0700` directory). Never put credentials in SQLite or `UserDefaults`, and document the selected backend truthfully.

3. **Privacy-by-Design Guarantees**
   - Real user records (`records` table) must never be included in LLM prompts or unredacted diagnostic messages.
   - Changes touching `holm-validator` (Gate 3 shadow dry-run / `DiagnosticError`) or `holm-agent-bridge` must maintain strict redaction and pass all adversarial eval cases in `evals/core_deterministic_cases.json`.

4. **Seed Island Parity**
   - If you add or update a seed island in `./seeds/`, keep the copy under `./apple/HolmKit/Sources/HolmKit/Resources/Seeds/` byte-identical.

---

## Pull Request Checklist

- [ ] `./scripts/check.sh --with-xcframework` passes locally with zero warnings
- [ ] New Rust or Swift functionality includes unit/integration tests
- [ ] Seed JSON files (if modified) are synced between `./seeds/` and `apple/HolmKit/Sources/HolmKit/Resources/Seeds/`
- [ ] Website changes (if any) pass `python3 scripts/build-site.py && python3 scripts/check-site.py`
- [ ] No API keys, personal data, or local build artifacts (`build/`, `target/`, `*.sqlite`) are committed
- [ ] Commit messages follow Conventional Commits (`feat:`, `fix:`, `docs:`, `chore:`) and clearly explain the *why* and how to verify

## Questions & Community

Use [GitHub Discussions](https://github.com/tony-sha/holm/discussions) for questions, workflow ideas, and sharing custom Island templates. File reproducible defects and focused feature proposals through the [issue templates](./.github/ISSUE_TEMPLATE/).
