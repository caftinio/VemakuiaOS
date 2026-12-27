"""Print and save only the first failure from a cargo build or test log.

Usage: summarize.py <log file> <build|test>

Writes:
  test-out/summary.md      small Markdown summary (for the GitHub job summary)
  test-out/annotation.json first problem info (for a GitHub error annotation)

Also reads test-out/categories.tsv (written by run-tests.sh) and shows the
state of every test category: passed, failed, or not run.
"""
import json
import os
import re
import sys


def short(line, n=240):
    return line.rstrip()[:n]


def category_lines():
    path = os.path.join("test-out", "categories.tsv")
    if not os.path.exists(path):
        return []
    rows = []
    for line in open(path):
        parts = line.rstrip("\n").split("\t")
        if len(parts) >= 2:
            rows.append((parts[0], parts[1]))
    if not rows:
        return []
    passed = sum(1 for _, s in rows if s == "passed")
    failed = sum(1 for _, s in rows if s == "failed")
    notrun = sum(1 for _, s in rows if s == "not run")
    out = [
        "",
        "Categories: %d passed, %d failed, %d not run" % (passed, failed, notrun),
        "",
        "| Category | Status |",
        "|---|---|",
    ]
    for n, s in rows:
        out.append("| %s | %s |" % (n, s))
    return out


def main():
    log_path, kind = sys.argv[1], sys.argv[2]
    out_dir = "test-out"
    os.makedirs(out_dir, exist_ok=True)
    s = open(log_path, errors="replace").read()
    s = re.sub(r"\x1b\[[0-9;]*[A-Za-z]", "", s)
    lines = s.splitlines()

    summary = []
    ann = None
    cats = category_lines()

    if kind == "build":
        start = next((i for i, l in enumerate(lines) if l.startswith("error")), None)
        if start is None:
            summary = ["## Test result: PASSED", "", "Build finished with no error."]
        else:
            block = [short(x) for x in lines[start:start + 60] if x.strip()]
            summary = ["## Test result: FAILED (build)", "", "First build error:", "", "```"] + block[:40] + ["```"]
            ann = {"title": "First build error", "message": "\n".join(block[:25]), "file": "", "line": ""}
        summary += cats
    else:
        res = [l.strip() for l in lines if "test result:" in l]
        failed_res = [r for r in res if "FAILED" in r]
        blocks = []
        i = 0
        while i < len(lines):
            l = lines[i]
            if l.startswith("---- ") and l.endswith(" stdout ----"):
                name = l[5:-len(" stdout ----")]
                j = i + 1
                body = []
                while j < len(lines) and not lines[j].startswith(("failures:", "---- ")):
                    body.append(lines[j])
                    j += 1
                while body and not body[-1].strip():
                    body.pop()
                blocks.append((name, body))
                i = j
                continue
            i += 1

        if not failed_res and not blocks:
            summary = ["## Test result: PASSED", "", "Test binaries run: %d, failed: 0" % len(res)]
            summary += cats
        else:
            failed_cat = ""
            for line in (cats or []):
                if line.startswith("| ") and line.endswith("| failed |"):
                    failed_cat = line.split("|")[1].strip()
                    break
            head = ["## Test result: FAILED", ""]
            if failed_cat:
                head += ["Failing category: **%s**" % failed_cat, ""]
            if blocks:
                name, body = blocks[0]
                body = [short(x) for x in body if x.strip()]
                text = "\n".join(body)
                file = ""
                line = ""
                m = re.search(r"panicked at (?:[^,\n]*?, )?([^\s,]+?):(\d+):(\d+)", text)
                if not m:
                    m = re.search(r"panicked at ([^:\n]+):\n(\d+):(\d+)", text)
                if m:
                    file = m.group(1)
                    line = m.group(2)
                summary = head + [
                    "Test binaries run: %d" % len(res),
                    "",
                    "First failing test: `%s`" % name,
                    "",
                    "```",
                ] + body[:40] + ["```"]
                if failed_res:
                    summary += ["", short(failed_res[0])]
                errl = [short(l) for l in lines if l.startswith("error: test failed")]
                if errl:
                    summary += ["", short(errl[0])]
                ann = {"title": "First failing test: " + name, "message": "\n".join(body[:25]), "file": file, "line": line}
            else:
                errl = [short(x) for x in lines if x.startswith("error")][:15]
                summary = head + ["Test build failed:", "", "```"] + errl + ["```"]
                ann = {"title": "Test build failed", "message": "\n".join(errl[:15]), "file": "", "line": ""}
            summary += cats

    with open(os.path.join(out_dir, "summary.md"), "w") as f:
        f.write("\n".join(summary) + "\n")
    print("\n".join(summary))
    if ann:
        with open(os.path.join(out_dir, "annotation.json"), "w") as f:
            json.dump(ann, f)


if __name__ == "__main__":
    main()
