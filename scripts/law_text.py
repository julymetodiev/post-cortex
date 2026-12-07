#!/usr/bin/env python3
"""The code the LAW's checks read (CLAUDE.md, docs/ARCHITECTURE.md section 2), in one place
for every check: scripts/check-architecture.sh over the whole tree, its --new over a change,
its --candidate over an edit not yet made.

What is production code: a Rust file that is no test file (TEST_FILES), and of it every line
before its test module (a `#[cfg(test)]` or `#[cfg(all(test, ...))]` whose next line, after
any other attributes of the module, opens an inline `mod x {`), less the single item under any
other test attribute.

Commands (paths relative to the repository root; the list of files on stdin where it says so):
    files PREFIX...           the production .rs files under the prefixes
    count REGEX               lines of production code matching REGEX, in the files on stdin
    lines FILE [TEXT]         the production lines of FILE (its text read from TEXT, a file,
                              when given), as "<number>\t<text>"
    keep                      of the paths on stdin, those of production files
    dups [--list] PREFIX...   how many string literals of production code are at more than one
                              place (--list: each with where, one JSON object a line)
    candidate FILE CANDIDATE  the literals CANDIDATE (FILE as an edit would leave it) adds that
                              the production code of another crate has
    changed BASE              the same of the change since BASE, in the files on stdin
    uncalled [BASE]           public items added since BASE (none: the last commit) that
                              nothing calls, here or in ../post-cortex-cloud (latt impact,
                              each one's callers asked of the graph, then of the text)
A literal is a string literal with three letters or digits in a row that is no single plain
word (a-z and `_`: a field's or a key's name says nothing of who else uses it) and no single
CamelCase name (`Status`, `GiveRole`: a gRPC method's or a type's, no more). One literal in
the production code of two crates is duplicated: what one of them changes, the other breaks
quietly (a path, an event's or a document's name, an id, a message); repeated inside one
crate it is not counted. One the owner allows is a line of scripts/law-exceptions.txt (the
literal in quotes, then why).
"""

import json
import os
import re
import subprocess
import sys
import time

sys.dont_write_bytecode = True

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CLOUD = os.path.join(os.path.dirname(ROOT), "post-cortex-cloud")
TEST_FILES = re.compile(
    r"(^|/)tests?(/|\.rs$)|_tests?(/|\.rs$)|(^|/)test_[a-z_]+\.rs$|/conformance(/|\.rs$)"
    r"|/benches/|/examples/|(^|/)build\.rs$"
)
TEST_ATTR = re.compile(r"^\s*#\[cfg\((all\()?test[,)]")
INLINE_MOD = re.compile(r"mod [A-Za-z0-9_]+ *\{")
OTHER_ATTR = re.compile(r"^\s*#\[")
WORDISH = re.compile(r"[A-Za-z0-9]{3}")
# One plain word or one CamelCase name (a gRPC method's, a type's: owner 2026-11-21).
PLAIN_WORD = re.compile(r"[a-z_]+|[A-Z][A-Za-z0-9]*")
EXCEPTIONS = os.path.join(ROOT, "scripts", "law-exceptions.txt")
# What a public item's definition starts with (after its attributes), and the kinds of item
# a caller is asked of.
PUBLIC = re.compile(r"^\s*(#\[[^\]]*\]\s*)*pub(\(crate\))?\s")
ITEM_KINDS = {"function", "method", "struct", "enum", "trait", "type", "const", "static"}
# A first index on a runner with nothing cached is not a wait of seconds: rust-analyzer
# compiles the workspace (C++ build scripts of rocksdb and surrealdb among them) before it
# can answer, and no per-call timeout absorbs that. latt's own `sync` is the operation that
# waits for exactly this, so the check asks it once rather than polling a graph that is
# still being built. The minutes it may take are latt's own, said of `sync`: "a first index
# can take minutes".
SYNC_TIMEOUT = 1800
# After a sync the graph may still be resolving for a moment; it is asked again, a second
# apart, this long before the check gives up. A check that never runs reads as a violation.
PROVISIONAL_SECONDS = 60


def is_production_file(path):
    return path.endswith(".rs") and not TEST_FILES.search(path)


def production_lines(text):
    """(number, line) of the production lines of a Rust file's `text`."""
    out = []
    attr = False
    for number, line in enumerate(text.split("\n"), 1):
        if TEST_ATTR.search(line):
            attr = True
            continue
        if attr and INLINE_MOD.search(line):
            break
        if attr and OTHER_ATTR.search(line):
            continue  # a test module's other attributes (its platform, a feature)
        if attr:
            attr = False
            continue
        out.append((number, line))
    return out


def read(path):
    with open(os.path.join(ROOT, path), encoding="utf-8", errors="replace") as f:
        return f.read()


def tracked(prefixes):
    """The files git knows under `prefixes`, untracked ones not ignored too."""
    listed = subprocess.run(
        ["git", "ls-files", "--cached", "--others", "--exclude-standard", "--", *prefixes],
        cwd=ROOT, capture_output=True, text=True, check=True,
    ).stdout.split("\n")
    return sorted({p for p in listed if p and os.path.isfile(os.path.join(ROOT, p))})


def files(prefixes):
    return [p for p in tracked(prefixes) if is_production_file(p)]


def literals(text):
    """The string literals of Rust code `text`, as (line, content): comments, char literals,
    lifetimes and byte strings are no literals; raw strings are."""
    found = []
    i, n, line = 0, len(text), 1
    while i < n:
        c = text[i]
        if c == "\n":
            line += 1
            i += 1
        elif text.startswith("//", i):
            end = text.find("\n", i)
            i = n if end < 0 else end
        elif text.startswith("/*", i):
            depth, i = 1, i + 2
            while i < n and depth:
                if text.startswith("/*", i):
                    depth, i = depth + 1, i + 2
                elif text.startswith("*/", i):
                    depth, i = depth - 1, i + 2
                else:
                    line += text[i] == "\n"
                    i += 1
        elif c == "r" and re.match(r'r#*"', text[i:i + 300]) and not text[i - 1:i].isalnum():
            hashes = len(re.match(r"r(#*)", text[i:]).group(1))
            start = i + 2 + hashes
            close = '"' + "#" * hashes
            end = text.find(close, start)
            end = n if end < 0 else end
            found.append((line, text[start:end]))
            line += text.count("\n", i, end)
            i = end + len(close)
        elif c == "b" and text[i + 1:i + 2] in ('"', "'") and not text[i - 1:i].isalnum():
            i += 1  # a byte string or byte: read as one, kept as none
            quote = text[i]
            i += 1
            while i < n and text[i] != quote:
                line += text[i] == "\n"
                i += 2 if text[i] == "\\" else 1
            i += 1
        elif c == '"':
            start = i + 1
            i += 1
            while i < n and text[i] != '"':
                line += text[i] == "\n"
                i += 2 if text[i] == "\\" else 1
            found.append((line - text.count("\n", start, i), text[start:i]))
            i += 1
        elif c == "'":
            if text[i + 1:i + 2] == "\\":
                end = text.find("'", i + 2)
                i = n if end < 0 else end + 1
            elif text[i + 2:i + 3] == "'":
                i += 3
            else:
                i += 1  # a lifetime
        else:
            i += 1
    return found


def counted(content):
    return bool(WORDISH.search(content)) and not PLAIN_WORD.fullmatch(content)


def crate_of(place):
    """The crate a place (`crates/<crate>/...:line`) is in."""
    parts = place.split("/")
    return "/".join(parts[:2])


def production_literals(path, text=None):
    """(line, literal) of the literals in the production lines of `path` (as `text`)."""
    text = read(path) if text is None else text
    keep = {number for number, _ in production_lines(text)}
    return [(line, lit) for line, lit in literals(text) if line in keep and counted(lit)]


def exceptions():
    if not os.path.isfile(EXCEPTIONS):
        return set()
    allowed = set()
    with open(EXCEPTIONS, encoding="utf-8") as f:
        for row in f:
            match = re.match(r'^\s*"((?:[^"\\]|\\.)*)"\s+\S', row)
            if match:
                allowed.add(match.group(1))
    return allowed


def places(prefixes):
    """Each literal of production code with where it is."""
    where = {}
    for path in files(prefixes):
        for line, lit in production_literals(path):
            where.setdefault(lit, []).append(f"{path}:{line}")
    return where


def dups(prefixes):
    allowed = exceptions()
    return {
        lit: at
        for lit, at in places(prefixes).items()
        if len({crate_of(p) for p in at}) > 1 and lit not in allowed
    }


def latt_places(lit):
    """Where `lit` is a literal of production code, read through latt's index (each match
    read again here), or by reading every file when latt cannot answer."""
    try:
        answer = subprocess.run(
            ["latt", "grep", "-F", f'"{lit}"', "-p", "**/*.rs", "--json"],
            cwd=ROOT, capture_output=True, text=True, timeout=20,
        )
        matched = json.loads(answer.stdout)["matches"] if answer.returncode == 0 else None
    except (OSError, ValueError, KeyError, subprocess.TimeoutExpired):
        matched = None
    if matched is None:
        return places(["crates", "bindings"]).get(lit, [])
    at = []
    for path in sorted({m["path"] for m in matched}):
        if is_production_file(path) and os.path.isfile(os.path.join(ROOT, path)):
            at += [f"{path}:{line}" for line, x in production_literals(path) if x == lit]
    return at


def at_base(base, path):
    """`path` as commit `base` has it; empty when it has none."""
    shown = subprocess.run(["git", "show", f"{base}:{path}"], cwd=ROOT, capture_output=True, text=True)
    return shown.stdout if shown.returncode == 0 else ""


def candidate(path, candidate_path):
    """The literals the edit adds that the production code of another crate has."""
    with open(candidate_path, encoding="utf-8", errors="replace") as f:
        new_text = f.read()
    old_text = read(path) if os.path.isfile(os.path.join(ROOT, path)) else ""
    return added_literals(path, old_text, new_text)


def renamed(base):
    """Each path the change since `base` moved, by its new path: its old one (a moved line
    is no added one)."""
    out = subprocess.run(["git", "diff", "-M", "--name-status", "--diff-filter=R", base],
                         cwd=ROOT, capture_output=True, text=True).stdout
    moves = {}
    for line in out.splitlines():
        cols = line.split("\t")
        if len(cols) == 3:
            moves[cols[2]] = cols[1]
    return moves


def changed(base, paths):
    """The literals the change since `base` adds to `paths` that another crate has; a moved
    file is compared with its old path."""
    hits = []
    moves = renamed(base)
    for path in paths:
        if os.path.isfile(os.path.join(ROOT, path)):
            hits += added_literals(path, at_base(base, moves.get(path, path)), read(path))
    return hits


def added_literals(path, old_text, new_text):
    """The literals `new_text` of `path` has more often than `old_text` that the production
    code of another crate has."""
    if not is_production_file(path):
        return []
    new = production_literals(path, new_text)
    old = production_literals(path, old_text)
    allowed = exceptions()
    before = {}
    for _, lit in old:
        before[lit] = before.get(lit, 0) + 1
    after = {}
    for line, lit in new:
        after.setdefault(lit, []).append(line)
    hits = []
    for lit, lines in sorted(after.items()):
        if lit in allowed or len(lines) <= before.get(lit, 0):
            continue
        elsewhere = [p for p in latt_places(lit) if crate_of(p) != crate_of(path)]
        if elsewhere:
            hits.append(
                f'{path}:{lines[-1]}: "{lit}" is also at {", ".join(elsewhere[:4])}: '
                "name it once, in the crate that owns it, and use that"
            )
    return hits


_synced = False


def latt_sync():
    """Wait until the graph is built: `latt sync` is the operation that says when it is,
    and the only one whose own answer is "done resolving" rather than "not yet". Once per
    process: the check asks the graph of many symbols, and a built graph stays built."""
    global _synced
    if _synced:
        return
    answer = subprocess.run(["latt", "sync"], cwd=ROOT, capture_output=True, text=True, timeout=SYNC_TIMEOUT)
    if answer.returncode != 0:
        raise RuntimeError(f"latt sync failed: {answer.stderr.strip()[:300]}")
    _synced = True


def latt_json(args):
    """A latt command's JSON answer, once the graph is no longer being built."""
    latt_sync()
    deadline = time.monotonic() + PROVISIONAL_SECONDS
    while True:
        answer = subprocess.run(["latt", *args, "--json"], cwd=ROOT, capture_output=True, text=True, timeout=120)
        if answer.returncode != 0:
            raise RuntimeError(f"latt {' '.join(args)} failed: {answer.stderr.strip()[:300]}")
        data = json.loads(answer.stdout)
        if not data.get("provisional"):
            return data
        if time.monotonic() >= deadline:
            raise RuntimeError(f"latt {' '.join(args)} was still resolving after {PROVISIONAL_SECONDS} s")
        time.sleep(1)


def used_in_cloud(name):
    if not os.path.isdir(os.path.join(CLOUD, ".git")):
        return False
    return subprocess.run(["git", "-C", CLOUD, "grep", "-q", "-w", name], capture_output=True).returncode == 0


def called(symbol):
    """Whether the call graph names a caller of `symbol`. `latt impact` lists as dependents
    only what the change leaves as it was, so an item whose every caller the change adds or
    changes too has none there: its callers are asked of the graph itself."""
    data = latt_json(["trace", "--symbol", symbol.get("name", ""), "--file", symbol.get("file_path", ""),
                      "--callers", "--depth", "1"])
    root = data.get("root") or {}
    # Another item of that name in the file: the answer is not this one's.
    if root.get("start_line") == symbol.get("start_line") and data.get("callers"):
        return True
    return symbol.get("kind") in ("function", "method") and called_in_text(symbol)


def called_in_text(symbol):
    """Whether production code here calls a function or method by `symbol`'s name (`name(`,
    `.name(`, `path::name(`) on a line other than its definition: the graph leaves out a call
    through another module's `pub use` of it. A function of the same name elsewhere counts too."""
    name, path, start = symbol.get("name", ""), symbol.get("file_path", ""), symbol.get("start_line", 0)
    call = re.compile(r"(^|[^A-Za-z0-9_])" + re.escape(name) + r"\s*(::<[^>]*>)?\(")
    for f in files(["crates", "bindings"]):
        for number, line in production_lines(read(f)):
            if (f, number) == (path, start) or line.lstrip().startswith("//"):
                continue
            if call.search(line):
                return True
    return False


def uncalled(base):
    """Public items the change adds that nothing calls."""
    data = latt_json(["impact", "--depth", "1"] + (["--base", base] if base else []))
    hits = []
    for entry in data.get("changed", []):
        symbol = entry.get("symbol") or {}
        path, kind = symbol.get("file_path", ""), symbol.get("kind", "")
        if not entry.get("added") or entry.get("dependents") or kind not in ITEM_KINDS:
            continue
        if not is_production_file(path) or symbol.get("name") == "main":
            continue
        lines = dict(production_lines(read(path)))
        start = symbol.get("start_line", 0)
        if start not in lines:
            continue  # in the file's test module
        if not PUBLIC.search(lines[start]):
            continue
        if used_in_cloud(symbol.get("name", "")) or called(symbol):
            continue
        hits.append(f"{path}:{start}: {symbol.get('qualified_name')} is public and nothing calls it: use it or delete it")
    return hits


def main(argv):
    if not argv:
        print(__doc__, file=sys.stderr)
        return 64
    command, rest = argv[0], argv[1:]
    if command == "files":
        print("\n".join(files(rest)))
    elif command == "count":
        regex = re.compile(rest[0])
        total = 0
        for path in sys.stdin.read().split():
            if os.path.isfile(os.path.join(ROOT, path)):
                total += sum(1 for _, line in production_lines(read(path)) if regex.search(line))
        print(total)
    elif command == "lines":
        path = rest[0]
        if len(rest) > 1:
            with open(rest[1], encoding="utf-8", errors="replace") as f:
                text = f.read()
        else:
            text = read(path) if os.path.isfile(os.path.join(ROOT, path)) else ""
        print("\n".join(f"{n}\t{line}" for n, line in production_lines(text)))
    elif command == "keep":
        print("\n".join(p for p in sys.stdin.read().split() if is_production_file(p)))
    elif command == "dups":
        listing = rest[:1] == ["--list"]
        found = dups(rest[1:] if listing else rest)
        if listing:
            for lit, at in sorted(found.items()):
                print(json.dumps({"literal": lit, "at": at}))
        else:
            print(len(found))
    elif command == "candidate":
        hits = candidate(rest[0], rest[1])
        print("\n".join(hits))
        return 1 if hits else 0
    elif command == "changed":
        hits = changed(rest[0], sys.stdin.read().split())
        print("\n".join(hits))
        return 1 if hits else 0
    elif command == "uncalled":
        try:
            hits = uncalled(rest[0] if rest else None)
        except (RuntimeError, OSError, subprocess.SubprocessError, ValueError) as e:
            # A check that could not run is no pass: 2, apart from 1 (items found).
            print(f"law_text.py uncalled could not run: {e}", file=sys.stderr)
            return 2
        print("\n".join(hits))
        return 1 if hits else 0
    else:
        print(f"law_text.py: no command {command}", file=sys.stderr)
        return 64
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
