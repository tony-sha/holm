#!/usr/bin/env python3
"""Read a local DMG and exercise a relocated app with a fresh, isolated data home.

The app process cannot read the developer home/build tree or use the network.
This is an installation rehearsal on the current Mac, not a fresh physical Mac
or a Gatekeeper/notarization acceptance test. No real user state is modified.
"""
import argparse
import json
import os
import pathlib
import plistlib
import shutil
import sqlite3
import subprocess
import tempfile
import time

ROOT = pathlib.Path(__file__).resolve().parents[1]


def inspect_db(database):
    try:
        with sqlite3.connect(database.as_uri() + "?mode=ro", uri=True) as connection:
            return connection.execute("SELECT count(*) FROM islands").fetchone()[0]
    except sqlite3.Error:
        return 0


def launch(executable, fixture, database):
    real_home = pathlib.Path.home()
    # Quote filesystem strings as Scheme strings without publishing any values.
    home_literal = json.dumps(str(real_home))
    root_literal = json.dumps(str(ROOT))
    profile = "(version 1)(allow default)(deny network*)(deny file-read* (subpath " + home_literal + ") (subpath " + root_literal + "))(deny file-write* (subpath " + home_literal + "))"
    environment = {"PATH": "/usr/bin:/bin:/usr/sbin:/sbin", "CFFIXED_USER_HOME": str(fixture),
                   "TMPDIR": str(fixture / "tmp"), "LANG": "en_US.UTF-8"}
    process = subprocess.Popen(["sandbox-exec", "-p", profile, str(executable), "-ApplePersistenceIgnoreState", "YES"],
                               env=environment, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        started = time.monotonic()
        deadline = started + 20
        while time.monotonic() < deadline:
            if process.poll() is not None:
                raise RuntimeError("Isolated application exited before seed installation")
            if time.monotonic() - started >= 1 and database.exists() and inspect_db(database) == 4:
                return
            time.sleep(0.1)
        raise RuntimeError("Isolated application did not install four starter seeds within 20 seconds")
    finally:
        process.terminate()
        try:
            process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("dmg", nargs="?", default="build/releases/1.0.0/Holm-1.0.0-macos-arm64.dmg")
    args = parser.parse_args()
    image = pathlib.Path(args.dmg).resolve()
    assert shutil.which("sandbox-exec"), "This isolation rehearsal requires sandbox-exec on the build Mac"
    with tempfile.TemporaryDirectory(prefix="holm-install-") as folder:
        root = pathlib.Path(folder)
        mount = root / "mounted"
        mount.mkdir()
        result = subprocess.check_output(["hdiutil", "attach", "-readonly", "-nobrowse", "-mountpoint", str(mount), "-plist", str(image)])
        mounted = plistlib.loads(result)
        device = next(item["dev-entry"] for item in mounted["system-entities"] if item.get("mount-point"))
        try:
            installed = root / "installed/Holm.app"
            shutil.copytree(mount / "Holm.app", installed, symlinks=True)
        finally:
            subprocess.run(["hdiutil", "detach", device], check=True, stdout=subprocess.DEVNULL)
        subprocess.run(["codesign", "--verify", "--deep", "--strict", str(installed)], check=True)
        fixture = root / "fresh-user"
        (fixture / "tmp").mkdir(parents=True)
        database = fixture / "Library/Application Support/Holm/holm.sqlite"
        executable = installed / "Contents/MacOS/Holm"
        launch(executable, fixture, database)
        first_count = inspect_db(database)
        launch(executable, fixture, database)
        assert inspect_db(database) == first_count == 4, "Seeds duplicated or persistence failed"
        print(json.dumps({"relocated_app_signature_valid": True, "mounted_image_detached_before_launch": True,
                          "developer_home_and_build_tree_denied": True, "network_denied": True,
                          "fresh_home_first_launch_islands": first_count, "restart_islands": inspect_db(database),
                          "gatekeeper_acceptance": "not established", "physical_fresh_machine": "not tested"}, indent=2))


if __name__ == "__main__":
    main()
