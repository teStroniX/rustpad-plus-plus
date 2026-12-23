"""Collects the license texts of the libraries linked into the program.

Usage: python scripts/licenses.py OUTPUT [TARGET]
"""
import json
import re
import subprocess
import sys
from pathlib import Path

TARGET = sys.argv[2] if len(sys.argv) > 2 else "x86_64-pc-windows-msvc"
NAME = re.compile(r"^(licen[cs]e|copying|notice|copyright|unlicense|ofl|ufl|hack-regular|egui-icons|.*[-_.]licen[cs]e)", re.I)
TEXT = {"", ".txt", ".md", ".html", ".apache", ".mit", ".bsd"}
MIT = """Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE."""

meta = json.loads(
    subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", TARGET],
        check=True,
        capture_output=True,
    ).stdout
)
packages = {p["id"]: p for p in meta["packages"]}
nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}

# Only what ends up in the program: normal dependencies, starting from rp-app.
stack = [i for i, p in packages.items() if p["name"] == "rp-app"]
seen = set()
while stack:
    i = stack.pop()
    if i in seen:
        continue
    seen.add(i)
    for dep in nodes[i]["deps"]:
        if any(k["kind"] is None for k in dep["dep_kinds"]):
            stack.append(dep["pkg"])


def license_files(root):
    for f in sorted(root.rglob("*")):
        parts = f.relative_to(root).parts
        if len(parts) <= 4 and "target" not in parts and f.is_file():
            if NAME.match(f.name) and (f.suffix.lower() in TEXT or not f.suffix[1:].isalpha()):
                yield f


out = ["Rustpad++ includes the following third-party libraries.\n"]
texts = {}
bare = []
third_party = sorted((packages[i] for i in seen if packages[i]["source"]), key=lambda p: p["name"])
for p in third_party:
    title = f"{p['name']} {p['version']}"
    out.append(f"- {title}: {p['license'] or 'see its license file'} {p['repository'] or ''}".rstrip())
    found = False
    for f in license_files(Path(p["manifest_path"]).parent):
        text = f.read_text(encoding="utf-8", errors="replace").strip()
        if text:
            found = True
            texts.setdefault(text, []).append(f"{title} ({f.name})")
    if not found:
        bare.append(f"- {title}: {p['license']}; {', '.join(p['authors']) or 'its contributors'}")

if bare:
    out.append("\nThese packages contain no license file of their own. The MIT License and the Apache")
    out.append("License 2.0 are printed below; the copyright belongs to the authors listed here.\n")
    out += bare
    texts.setdefault(MIT, []).append("MIT License (packages without a license file)")

for text, users in texts.items():
    out.append("\n" + "=" * 80 + "\n" + "\n".join(users) + "\n" + "-" * 80 + "\n" + text)
syntaxes = subprocess.run(
    ["cargo", "run", "-q", "--locked", "-p", "rp-syntax", "--example", "syntax_licenses"],
    check=True,
    capture_output=True,
).stdout.decode("utf-8")
out.append("\n" + "=" * 80 + "\nSyntax definitions\n" + "-" * 80 + "\n" + syntaxes.strip())
Path(sys.argv[1]).write_text("\n".join(out) + "\n", encoding="utf-8")
print(f"{len(third_party)} libraries, {len(texts)} texts")
