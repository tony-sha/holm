#!/usr/bin/env python3
"""Read-only, redacted pre-publication inventory. Never prints matching values.

Run locally with `python3 scripts/audit-launch.py [--github]`.
This is a pattern inventory, not a guarantee that all secrets have been found.
"""
import argparse
import collections
import io
import json
import pathlib
import re
import subprocess
import zipfile

ROOT = pathlib.Path(__file__).resolve().parents[1]
PATTERNS = {
    "private-key": rb"-----BEGIN (?:RSA |EC |OPENSSH |ENCRYPTED )?PRIVATE KEY-----",
    "credential-token": rb"\b(?:gh[pousr]_[A-Za-z0-9]{30,}|github_pat_[A-Za-z0-9_]{40,}|AKIA[A-Z0-9]{16}|sk-(?:proj-)?[A-Za-z0-9_-]{24,})\b",
    "provider-token": rb"\b(?:xox[baprs]-[A-Za-z0-9-]{24,}|AIza[A-Za-z0-9_-]{35}|ASIA[A-Z0-9]{16})\b",
    "credential-assignment": rb"(?i)(?:api[_-]?key|client[_-]?secret|password|access[_-]?token)\s*[=:]\s*[\"'][A-Za-z0-9+/_.=-]{20,}[\"']",
    "credential-url": rb"https?://[^\s/:]+:[^\s/@]+@",
    "personal-machine-path": rb"(?:/Users/[^/\s<>]+/|/home/[^/\s<>]+/|[A-Z]:\\Users\\[^\\\s]+\\)",
    "internal-host": rb"\b(?:[\w-]+\.)*(?:bytedance\.(?:net|com)|byted\.org|byteintl\.(?:net|com)|feishu\.cn|larkoffice\.com)\b|\b(?:10\.\d{1,3}\.\d{1,3}\.\d{1,3}|192\.168\.\d{1,3}\.\d{1,3}|172\.(?:1[6-9]|2\d|3[01])\.\d{1,3}\.\d{1,3})\b",
    "internal-gateway-name": rb"(?i)\bmagpie\b",
    "signing-identity": rb"(?:Developer ID Application|Apple Development|Apple Distribution):[^\r\n<]+",
}
FINDINGS = collections.defaultdict(set)
COUNTS = collections.Counter()
GAPS = []


def run(*args):
    return subprocess.check_output(args, cwd=ROOT, stderr=subprocess.DEVNULL)


def scan(location, data):
    # Generated SVG media can embed large base64 PNG payloads. Decode-free
    # pattern scans must not classify random bytes in those payloads as keys or
    # hostnames; the SVG wrapper and its surrounding text still get scanned.
    data = re.sub(rb"data:image/[^;]+;base64,[A-Za-z0-9+/=]+", b"[embedded-image-omitted]", data)
    for category, pattern in PATTERNS.items():
        if location.endswith("scripts/audit-launch.py") and category in ("personal-machine-path", "internal-host", "internal-gateway-name"):
            continue
        if category == "internal-gateway-name" and (
            location.endswith("scripts/check-jargon.py")
            or location.endswith("scripts/check-site.py")
        ):
            continue
        if re.search(pattern, data):
            FINDINGS[category].add(location)
    if re.search(r"\.(?:p12|pfx|mobileprovision|provisionprofile|key|pem)$", location):
        FINDINGS["signing-or-key-file"].add(location)


def git_inventory():
    tracked = run("git", "ls-files", "-z").decode().split("\0")
    for path in filter(None, tracked):
        item = ROOT / path
        if item.is_file():
            scan("working-tree:" + path, item.read_bytes())
            COUNTS["tracked_files"] += 1
    remote = run("git", "ls-remote", "origin").decode().splitlines()
    remote_oids = []
    for entry in remote:
        oid, ref = entry.split()
        if subprocess.run(["git", "cat-file", "-e", oid + "^{commit}"], cwd=ROOT,
                          stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL).returncode == 0:
            remote_oids.append(oid)
        else:
            GAPS.append("Remote ref not fetched: " + ref)
    remote_oids = sorted(set(remote_oids))
    assert remote_oids, "Fetch the remote's advertised commits before inventory"
    public_objects = {entry.split()[0] for entry in run("git", "rev-list", "--objects", *remote_oids).decode().splitlines()}
    objects = run("git", "rev-list", "--objects", "--all").decode().splitlines()
    process = subprocess.Popen(["git", "cat-file", "--batch"], cwd=ROOT,
                               stdin=subprocess.PIPE, stdout=subprocess.PIPE)
    for entry in objects:
        oid, _, path = entry.partition(" ")
        process.stdin.write((oid + "\n").encode())
        process.stdin.flush()
        header = process.stdout.readline().decode().split()
        size = int(header[2])
        data = process.stdout.read(size)
        process.stdout.read(1)
        COUNTS["git_" + header[1] + "s"] += 1
        scope = "advertised-history" if oid in public_objects else "local-only-history"
        if header[1] == "blob":
            scan(scope + ":" + oid[:12] + ":" + path, data)
        elif header[1] in ("commit", "tag"):
            scan(scope + ":" + header[1] + ":" + oid[:12], data)
    process.stdin.close()
    process.wait()
    refs = run("git", "for-each-ref", "--format=%(refname)").decode().splitlines()
    COUNTS["local_refs"] = len(refs)
    COUNTS["remote_refs_including_pull_refs"] = len(remote)
    reachable = set(run("git", "rev-list", "--all").decode().splitlines())
    for entry in remote:
        oid, ref = entry.split()
        if oid not in reachable:
            GAPS.append("Remote ref not present locally: " + ref)
    authors = run("git", "log", "--all", "--format=%ae%n%ce").decode().splitlines()
    COUNTS["non_noreply_author_or_committer_addresses"] = len({
        address for address in authors if "noreply.github.com" not in address
    })


def api(path, accept=None):
    args = ["gh", "api", path]
    if accept:
        args += ["-H", "Accept: " + accept]
    return run(*args)


def pages(path, key=None):
    result = []
    page = 1
    while True:
        divider = "&" if "?" in path else "?"
        data = json.loads(api(path + divider + "per_page=100&page=" + str(page)))
        rows = data[key] if key else data
        result.extend(rows)
        if len(rows) < 100:
            return result
        page += 1


def scan_json(location, data):
    scan(location, json.dumps(data, ensure_ascii=False).encode())


def scan_archive(location, data):
    try:
        with zipfile.ZipFile(io.BytesIO(data)) as archive:
            for name in archive.namelist():
                if not name.endswith("/"):
                    scan(location + ":" + name, archive.read(name))
                    COUNTS["archive_members"] += 1
    except zipfile.BadZipFile:
        scan(location, data)


def github_inventory():
    repo = json.loads(run("gh", "repo", "view", "--json", "nameWithOwner"))["nameWithOwner"]
    base = "repos/" + repo
    for kind, endpoint in (("issues_and_prs", "/issues?state=all"),
                           ("issue_comments", "/issues/comments"),
                           ("review_comments", "/pulls/comments"),
                           ("releases", "/releases")):
        rows = pages(base + endpoint)
        COUNTS[kind] = len(rows)
        for row in rows:
            ident = str(row.get("number", row.get("id")))
            scan_json("github:" + kind + ":" + ident, row)
            if "pull_request" in row:
                reviews = pages(base + "/pulls/" + ident + "/reviews")
                COUNTS["reviews"] += len(reviews)
                scan_json("github:reviews:" + ident, reviews)
            if kind == "releases":
                for asset in row["assets"]:
                    content = api(base + "/releases/assets/" + str(asset["id"]),
                                  "application/octet-stream")
                    scan_archive("github:release-asset:" + str(asset["id"]), content)
                    COUNTS["release_assets"] += 1
    runs = pages(base + "/actions/runs", "workflow_runs")
    COUNTS["workflow_runs"] = len(runs)
    for workflow in runs:
        ident = str(workflow["id"])
        scan_json("github:run-metadata:" + ident, workflow)
        try:
            scan_archive("github:run-log:" + ident, api(base + "/actions/runs/" + ident + "/logs"))
            COUNTS["workflow_log_archives_read"] += 1
        except subprocess.CalledProcessError:
            GAPS.append("Unavailable workflow log: " + ident)
    artifacts = pages(base + "/actions/artifacts", "artifacts")
    COUNTS["action_artifacts"] = len(artifacts)
    for artifact in artifacts:
        ident = str(artifact["id"])
        if artifact["expired"]:
            GAPS.append("Expired artifact: " + ident)
        else:
            scan_archive("github:artifact:" + ident, api(base + "/actions/artifacts/" + ident + "/zip"))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--github", action="store_true", help="Read existing private GitHub metadata, logs and assets")
    parser.add_argument("--artifact", action="append", default=[], help="Also scan a local build artifact file or directory")
    args = parser.parse_args()
    git_inventory()
    if args.github:
        github_inventory()
    for argument in args.artifact:
        item = pathlib.Path(argument).resolve()
        files = item.rglob("*") if item.is_dir() else [item]
        for file in files:
            if file.is_file() and not file.is_symlink():
                label = str(file.relative_to(ROOT)) if file.is_relative_to(ROOT) else file.name
                scan("artifact:" + label, file.read_bytes())
                COUNTS["local_artifact_files"] += 1
    print(json.dumps({"coverage": dict(COUNTS), "findings": {
        category: sorted(locations) for category, locations in sorted(FINDINGS.items())
    }, "gaps": GAPS, "limitations": [
        "Pattern inventory; matching values are intentionally omitted.",
        "Only existing fetched refs are read. Fetch new remote refs and rerun before publication.",
        "Binary strings are scanned; image pixels and external media need visual review.",
        "Git author identities and ownership/licensing require owner review.",
    ]}, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
