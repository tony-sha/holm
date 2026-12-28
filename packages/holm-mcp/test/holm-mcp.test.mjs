import assert from "node:assert/strict";
import { chmodSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { spawnSync } from "node:child_process";
import test from "node:test";
import { fileURLToPath } from "node:url";

import { buildHolmArgs, resolveHolmBinary } from "../bin/holm-mcp.mjs";

const BIN_PATH = fileURLToPath(new URL("../bin/holm-mcp.mjs", import.meta.url));

test("buildHolmArgs defaults to mcp --allow-ui and supports --read-only and extra flags", () => {
  assert.deepEqual(buildHolmArgs([]), ["mcp", "--allow-ui"]);
  assert.deepEqual(buildHolmArgs(["--allow-write", "--allow-shape"]), [
    "mcp",
    "--allow-ui",
    "--allow-write",
    "--allow-shape",
  ]);
  assert.deepEqual(buildHolmArgs(["--allow-ui", "--db", "/tmp/a.sqlite"]), [
    "mcp",
    "--allow-ui",
    "--db",
    "/tmp/a.sqlite",
  ]);
  assert.deepEqual(buildHolmArgs(["--read-only"]), ["mcp"]);
  assert.deepEqual(buildHolmArgs(["--read-only", "--db", "/tmp/a.sqlite"]), [
    "mcp",
    "--db",
    "/tmp/a.sqlite",
  ]);
  assert.deepEqual(buildHolmArgs(["mcp", "--allow-write"]), ["mcp", "--allow-write"]);
  assert.deepEqual(buildHolmArgs(["demo", "--dry-run"]), ["demo", "--dry-run"]);
  assert.deepEqual(buildHolmArgs(["demo", "--timeout-sec", "30"]), ["demo", "--timeout-sec", "30"]);
  assert.deepEqual(buildHolmArgs(["setup", "claude-code", "--with-hook"]), [
    "setup",
    "claude-code",
    "--with-hook",
  ]);
  assert.deepEqual(buildHolmArgs(["setup", "claude-code", "--apply", "--config-path", "/tmp/c.json"]), [
    "setup",
    "claude-code",
    "--apply",
    "--config-path",
    "/tmp/c.json",
  ]);
  assert.deepEqual(buildHolmArgs(["--version"]), ["--version"]);
  assert.deepEqual(buildHolmArgs(["--help"]), ["--help"]);
});

test("resolveHolmBinary honors HOLM_BIN override and returns null when missing", () => {
  const dir = mkdtempSync(join(tmpdir(), "holm-mcp-test-"));
  try {
    const fakeBin = join(dir, "holm");
    writeFileSync(fakeBin, "#!/bin/sh\necho holm-fake\n", "utf8");
    chmodSync(fakeBin, 0o755);

    assert.equal(resolveHolmBinary({ HOLM_BIN: fakeBin, PATH: "" }, dir), fakeBin);
    assert.equal(resolveHolmBinary({ HOLM_BIN: join(dir, "missing"), PATH: "" }, dir), null);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("CLI prints install instructions to stderr with empty stdout when binary is missing", () => {
  const res = spawnSync(process.execPath, [BIN_PATH], {
    env: { HOLM_BIN: "/nonexistent/holm-missing", PATH: "" },
    encoding: "utf8",
  });
  assert.equal(res.status, 1);
  assert.equal(res.stdout, "");
  assert.match(res.stderr, /brew install --cask tony-sha\/tap\/holm/);
});

test("CLI forwards arguments to HOLM_BIN without shell interpretation", () => {
  const dir = mkdtempSync(join(tmpdir(), "holm-mcp-exec-"));
  try {
    const stub = join(dir, "holm-stub");
    writeFileSync(
      stub,
      "#!/bin/sh\nprintf '%s\\n' \"$@\"\n",
      "utf8",
    );
    chmodSync(stub, 0o755);

    const res = spawnSync(process.execPath, [BIN_PATH, "--allow-write", "--db", "foo bar;echo pwned"], {
      env: { ...process.env, HOLM_BIN: stub },
      encoding: "utf8",
    });
    assert.equal(res.status, 0);
    assert.deepEqual(res.stdout.trim().split("\n"), [
      "mcp",
      "--allow-ui",
      "--allow-write",
      "--db",
      "foo bar;echo pwned",
    ]);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("CLI executes main() when invoked through an npm-style symlink", () => {
  const dir = mkdtempSync(join(tmpdir(), "holm-mcp-symlink-"));
  try {
    const stub = join(dir, "holm-stub");
    writeFileSync(stub, "#!/bin/sh\necho \"holm 1.1.1-stub $*\"\n", "utf8");
    chmodSync(stub, 0o755);

    const symlinkBin = join(dir, "holm-mcp");
    symlinkSync(BIN_PATH, symlinkBin);

    const res = spawnSync(process.execPath, [symlinkBin, "--version"], {
      env: { ...process.env, HOLM_BIN: stub },
      encoding: "utf8",
    });
    assert.equal(res.status, 0);
    assert.equal(res.stdout.trim(), "holm 1.1.1-stub --version");
    assert.equal(res.stderr, "");
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
