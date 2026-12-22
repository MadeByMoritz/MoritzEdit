#!/usr/bin/env python3
# SPDX-License-Identifier: LicenseRef-MOL-1.0
"""Writes THIRD-PARTY.md: the Rust crates that end up in the mzed programs
(Linux and Windows), with their licenses and license texts."""
import glob, json, os, subprocess

TARGETS = ["x86_64-unknown-linux-musl", "x86_64-pc-windows-gnu"]

def run(*cmd):
    return subprocess.run(cmd, capture_output=True, text=True, check=True).stdout

used = set()
for target in TARGETS:
    for line in run("cargo", "tree", "--prefix", "none", "-e", "normal", "--target", target).splitlines():
        parts = line.split()
        if len(parts) >= 2 and parts[0] != "mzed":
            used.add((parts[0], parts[1].lstrip("v")))

meta = json.loads(run("cargo", "metadata", "--format-version", "1"))
out = [
    "# Third-party components", "",
    "mzed itself is published under the Moritz Open License (see `LICENSE.md`).",
    "The programs are built with the Rust crates listed below (some only on Linux,",
    "some only on Windows). They stay under their own licenses; their copyright",
    "notices and license texts follow.", "",
    "| Crate | Version | License | Source |", "|---|---|---|---|",
]
texts = []
for pk in sorted(meta["packages"], key=lambda p: p["name"]):
    if (pk["name"], pk["version"]) not in used:
        continue
    out.append(f'| {pk["name"]} | {pk["version"]} | {pk.get("license") or "see crate"} | {pk.get("repository") or ""} |')
    folder = os.path.dirname(pk["manifest_path"])
    files = sorted(glob.glob(folder + "/LICENSE*") + glob.glob(folder + "/license*") + glob.glob(folder + "/COPYING*"))
    preferred = [f for f in files if "APACHE" not in f.upper()] or files
    if preferred:
        text = open(preferred[0], errors="replace").read().strip()
        texts.append((pk["name"], pk["version"], os.path.basename(preferred[0]), text))
    else:
        texts.append((pk["name"], pk["version"], "Cargo.toml", "License: " + str(pk.get("license"))))
out.append("")
for name, version, source, text in texts:
    out += [f"## {name} {version}", "", f"From `{source}`:", "", "```text", text, "```", ""]
open("THIRD-PARTY.md", "w").write("\n".join(out))
print(len(texts), "crates")
