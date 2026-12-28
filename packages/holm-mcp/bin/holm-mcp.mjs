#!/usr/bin/env node
import { accessSync, constants, realpathSync, statSync } from "node:fs";
import { homedir } from "node:os";
import { delimiter, join, resolve } from "node:path";
import { spawn } from "node:child_process";
import { fileURLToPath } from "node:url";

const INSTALL_HELP = [
  "holm CLI binary not found.",
  "",
  "Install Holm.app + bundled holm CLI on Apple silicon macOS 15+:",
  "  brew install --cask tony-sha/tap/holm",
  "",
  "Or download the DMG from GitHub Releases:",
  "  https://github.com/tony-sha/holm/releases/latest",
  "",
  "If holm is installed in a custom location, set HOLM_BIN=/path/to/holm.",
].join("\n");

export function isExecutableFile(candidate) {
  if (!candidate) return false;
  try {
    const stat = statSync(candidate);
    if (!stat.isFile()) return false;
    accessSync(candidate, constants.X_OK);
    return true;
  } catch {
    return false;
  }
}

export function resolveHolmBinary(env = process.env, home = homedir()) {
  const override = (env.HOLM_BIN || "").trim();
  if (override) {
    return isExecutableFile(override) ? override : null;
  }

  const fixedCandidates = [
    "/Applications/Holm.app/Contents/Helpers/holm",
    join(home, "Applications", "Holm.app", "Contents", "Helpers", "holm"),
  ];
  for (const candidate of fixedCandidates) {
    if (isExecutableFile(candidate)) {
      return candidate;
    }
  }

  const pathEnv = env.PATH || "";
  for (const dir of pathEnv.split(delimiter)) {
    if (!dir) continue;
    const candidate = join(dir, "holm");
    if (isExecutableFile(candidate)) {
      return candidate;
    }
  }

  return null;
}

export function buildHolmArgs(rawArgs) {
  if (
    rawArgs.length === 1 &&
    (rawArgs[0] === "--version" || rawArgs[0] === "-V" || rawArgs[0] === "--help" || rawArgs[0] === "-h")
  ) {
    return rawArgs;
  }

  let readOnly = false;
  const forwarded = [];
  for (const arg of rawArgs) {
    if (arg === "--read-only") {
      readOnly = true;
      continue;
    }
    forwarded.push(arg);
  }

  if (forwarded[0] === "mcp" || forwarded[0] === "demo" || forwarded[0] === "setup") {
    return forwarded;
  }

  const args = ["mcp"];
  if (!readOnly && !forwarded.includes("--allow-ui")) {
    args.push("--allow-ui");
  }
  args.push(...forwarded);
  return args;
}

export function main(rawArgs = process.argv.slice(2), env = process.env) {
  const bin = resolveHolmBinary(env);
  if (!bin) {
    process.stderr.write(`${INSTALL_HELP}\n`);
    process.exit(1);
  }

  const args = buildHolmArgs(rawArgs);
  const child = spawn(bin, args, {
    stdio: "inherit",
    shell: false,
    env,
  });

  const forwardSignal = (signal) => {
    if (!child.killed) {
      child.kill(signal);
    }
  };
  process.on("SIGINT", () => forwardSignal("SIGINT"));
  process.on("SIGTERM", () => forwardSignal("SIGTERM"));

  child.on("error", (err) => {
    process.stderr.write(`Failed to launch holm binary (${bin}): ${err.message}\n`);
    process.exit(1);
  });

  child.on("exit", (code, signal) => {
    if (signal) {
      process.kill(process.pid, signal);
      return;
    }
    process.exit(code ?? 1);
  });
}

function canonicalPath(targetPath) {
  try {
    return realpathSync(targetPath);
  } catch {
    return resolve(targetPath);
  }
}

export function isDirectExecution(argv1 = process.argv[1], metaUrl = import.meta.url) {
  if (!argv1) return false;
  return canonicalPath(fileURLToPath(metaUrl)) === canonicalPath(argv1);
}

if (isDirectExecution()) {
  main();
}
