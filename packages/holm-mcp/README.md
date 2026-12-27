# holm-mcp

Zero-dependency stdio MCP launcher for [Holm](https://github.com/tony-sha/holm) — a local-first, Apple-first native SwiftUI A2UI & MCP shell for Claude Code, Codex, Cursor, and Claude Desktop.

## Quick Start

1. Install **Holm.app** (includes the bundled `holm` CLI at `/Applications/Holm.app/Contents/Helpers/holm`):

```bash
brew install --cask tony-sha/tap/holm
```

2. Connect your coding agent:

```bash
claude mcp add holm -- npx -y holm-mcp
```

Or configure `mcpServers` in Codex / Cursor / Claude Desktop:

```json
{
  "mcpServers": {
    "holm": {
      "command": "npx",
      "args": ["-y", "holm-mcp"]
    }
  }
}
```

## Behavior & Flags

- Resolves the local `holm` binary in strict order:
  1. `$HOLM_BIN`
  2. `/Applications/Holm.app/Contents/Helpers/holm`
  3. `~/Applications/Holm.app/Contents/Helpers/holm`
  4. `holm` on `$PATH`
- Defaults to `holm mcp --allow-ui` so `request_human_decision` opens native macOS SwiftUI decision panels while keeping database record writes and schema shaping fail-closed.
- Pass `--read-only` to run `holm mcp` with zero UI/write/shape flags.
- Additional flags (such as `--allow-write`, `--allow-shape`, `--allow-archive-export`, or `--db <path>`) are forwarded verbatim without invoking a shell.
- Official MCP Registry identifier: `io.github.tony-sha/holm`.

## License

MIT — Copyright (c) 2026 tony-sha
