#!/usr/bin/env bash
# Enforces the rules of docs/ARCHITECTURE.md section 2 and the LAW (CLAUDE.md) that the code's
# text and its call graph show. Each check counts violations in production code (what that is:
# scripts/law_text.py, the one place for it); a count above its budget in
# scripts/architecture-budget.txt fails, and a count below it fails too until the budget is
# lowered (the budget only goes down, to 0).
#   --list                 print the current counts in budget format
#   --new BASE             no line added since BASE breaks the LAW, no literal it adds is another
#                          crate's, no public item it adds is uncalled (latt), even when the
#                          totals fall
#   --candidate FILE NEW   the same of one edit not yet made: FILE as the file NEW would make it
set -euo pipefail
cd "$(dirname "$0")/.."

# Every file the checks read is tracked; a missing one fails here, so a
# check never counts nothing for a file it could not read.
for input in scripts/architecture-budget.txt scripts/approved-crate-items.txt \
  scripts/grpc-json-edges.txt scripts/proto-json-fields.awk scripts/law_text.py; do
  [ -f "$input" ] || { echo "check-architecture: $input is missing" >&2; exit 1; }
done

law() { python3 -I scripts/law_text.py "$@"; }
src_files() { # $@ = path prefixes; prints the production .rs files under them
  law files "$@"
}
count() { # $1 = regex; the files on stdin: lines of their production code that match it
  law count "$1"
}

# What one added line of production code may not say (the LAW, CLAUDE.md, rules 1 and 2).
NEW_RE='pub\(super\)|pub\(crate\)|pub\(in |#\[path|(^|[^a-z_*])super::|#!?\[(allow|expect)\(|let _ = |format!\("\{:\?\}"|to_string\(\)\.contains\(|err_str|anyhow::'

# The added lines of production code of file $1, its new text in file $2, of the diff on
# stdin, as "file: line": a `pub(crate)` item that was `pub(crate)` before (its line changed,
# e.g. new parameters) is not widened, unless the owner approved the item
# (scripts/approved-crate-items.txt).
added() {
  local f=$1 text=$2 keep approved
  keep=$(mktemp)
  law lines "$f" "$text" | cut -f1 > "$keep"
  approved=$(awk -v f="$f" '$1 == f { print $2 }' scripts/approved-crate-items.txt | tr '\n' ' ')
  awk -v keepfile="$keep" -v f="$f" -v approved="$approved" '
    function item(line,   m) {
      if (match(line, /pub\(crate\) +(async +)?(fn|struct|enum|type|const|static|mod|trait) +[A-Za-z0-9_]+/)) {
        m = substr(line, RSTART, RLENGTH); sub(/.* /, "", m); return m
      }
      if (match(line, /pub\(crate\) +[a-z0-9_]+ *:/)) {
        m = substr(line, RSTART, RLENGTH); sub(/pub\(crate\) +/, "", m); sub(/ *:$/, "", m); return m
      }
      return ""
    }
    BEGIN {
      while ((getline l < keepfile) > 0) prod[l] = 1
      split(approved, ok, " "); for (i in ok) was[ok[i]] = 1
    }
    { lines[NR] = $0 }
    /^-/ && !/^---/ { k = item($0); if (k != "") was[k] = 1 }
    END {
      for (i = 1; i <= NR; i++) {
        l = lines[i]
        if (l ~ /^@@/) { split(l, h, " "); split(h[3], a, ","); n = substr(a[1], 2) + 0; continue }
        if (l ~ /^\+\+\+/) continue
        if (l ~ /^\+/) {
          k = item(l)
          if ((n in prod) && !(k != "" && k in was)) print f ": " substr(l, 2)
          n++
        }
      }
    }'
  rm -f "$keep"
}
# Of "file: line" on stdin, those that break NEW_RE (a test module's `use super::*;` and a
# comment do not).
broken() { grep -E "$NEW_RE" | grep -v -E ': \s*use super::\*;' | grep -v -E ': \s*//' || true; }

# --new BASE: no added line in production code (diff against BASE, plus untracked files) may
# break the LAW, even when the totals fall. Run by every agent before it reports, by the
# coordinator before a commit, and in CI.
if [ "${1:-}" = "--new" ]; then
  base=${2:-HEAD}
  changed=$( { git diff --name-only "$base" -- 'crates/*.rs' 'bindings/*.rs'; git ls-files --others --exclude-standard -- 'crates/*.rs' 'bindings/*.rs'; } | sort -u | law keep)
  # No production file differs from the base: no line and no item was added, so the call
  # graph (latt) has nothing to answer. CI's push to main compares main with itself, on a
  # runner without latt.
  if [ -z "$changed" ]; then echo "no new violations against $base"; exit 0; fi
  # A file moved since the base is compared with its old path: a moved line is no added one.
  moved=$(git diff -M --name-status --diff-filter=R "$base" | awk -F'\t' 'NF == 3 { print $3 "\t" $2 }')
  hits=$(for f in $changed; do
      [ -f "$f" ] || continue
      old=$(printf '%s\n' "$moved" | awk -F'\t' -v f="$f" '$1 == f { print $2 }')
      if [ -n "$old" ]; then
        git diff -M -U0 "$base" -- "$old" "$f" | added "$f" "$f"
      elif git ls-files --error-unmatch "$f" >/dev/null 2>&1; then
        git diff -U0 "$base" -- "$f" | added "$f" "$f"
      else
        { git diff --no-index -U0 /dev/null "$f" || true; } | added "$f" "$f"
      fi
    done | broken)
  literals=$(printf '%s\n' $changed | law changed "$base" || true)
  # 1: items found (listed); 2: the check could not run (the graph still resolving), which
  # fails: a check that did not run is no pass.
  urc=0
  if [ "$base" = HEAD ]; then uncalled=$(law uncalled) || urc=$?; else uncalled=$(law uncalled "$base") || urc=$?; fi
  [ "$urc" -le 1 ] || { echo "check-architecture: the uncalled check could not run; run it again" >&2; exit 1; }
  if [ -n "$hits$literals$uncalled" ]; then
    echo "error: new violations of the LAW (CLAUDE.md, ARCHITECTURE.md section 2) against $base:"
    { [ -z "$hits" ] || echo "$hits"; [ -z "$literals" ] || echo "$literals"; [ -z "$uncalled" ] || echo "$uncalled"; } | head -60
    exit 1
  fi
  echo "no new violations against $base"
  exit 0
fi

# --candidate FILE NEW: the edit that turns FILE into NEW breaks none of it (no public item
# is asked of a caller yet: its caller may come with the next edit; --new asks).
if [ "${1:-}" = "--candidate" ]; then
  f=${2:?usage: --candidate FILE NEW} new=${3:?usage: --candidate FILE NEW}
  [ -n "$(printf '%s\n' "$f" | law keep)" ] || exit 0
  old=$f; [ -f "$f" ] || old=/dev/null
  hits=$({ git diff --no-index -U0 "$old" "$new" || true; } | added "$f" "$new" | broken)
  literals=$(law candidate "$f" "$new" || true)
  if [ -n "$hits$literals" ]; then
    echo "error: this edit breaks the LAW (CLAUDE.md, ARCHITECTURE.md section 2):"
    { [ -z "$hits" ] || echo "$hits"; [ -z "$literals" ] || echo "$literals"; } | head -30
    exit 1
  fi
  exit 0
fi
declare -A NOW
# Rule 7: module paths with an API
NOW[pub_super]=$(src_files crates bindings | count 'pub\(super\)')
NOW[super_paths]=$(src_files crates bindings | count '(^|[^a-z_])super::' )
# Rule 1: the domain is pure (no clock, no runtime state, no wire schema)
NOW[core_clock]=$(src_files crates/post-cortex-core | count 'Utc::now\(|SystemTime::now\(|Instant::now\(')
NOW[core_runtime]=$(src_files crates/post-cortex-core | count 'dashmap|DashMap|DashSet|tokio::|arc_swap|ArcSwap')
NOW[core_proto]=$(src_files crates/post-cortex-core | count 'post_cortex_proto')
# T7: no process-env reads below the composition root
NOW[env_below_root]=$(src_files crates/post-cortex-core crates/post-cortex-storage crates/post-cortex-embeddings crates/post-cortex-memory crates/post-cortex-transport | count 'env::var(_os)?\(')
# Rule 4 / section 3: capabilities use ports; the daemon picks the adapters
NOW[memory_adapters]=$(src_files crates/post-cortex-memory | count 'RealRocksDBStorage|SurrealDBStorage|rocksdb_storage::|surrealdb_storage::')
# Rule 4: a capability service reaches only the ports of its row, given at
# composition; it never reaches into the runtime's ports.
NOW[capability_ports]=$(src_files crates/post-cortex-memory/src/capabilities | count 'rt\.(stores|index\(\)|engine\(\)|archive\(\)|reranker\(\)|accurate_reranker\(\))')

# Rule 2 / the LAW: no logic in transports. A transport or tool handler maps
# its wire onto a capability or service call; it never reaches the host, the
# filesystem, a process or a storage adapter itself.
NOW[transport_reach]=$(src_files crates/post-cortex-transport/src crates/post-cortex-memory/src/tools/handlers 'crates/pcx-*/src/handlers*' | count 'ModuleHost|\.manifests\(|std::fs|tokio::fs|Command::new|cap_std|rocksdb::|surrealdb::|globset|ignore::')

# Rule 10 (W23, everything gRPC): a service's data is typed. A JSON-shaped
# proto field counts unless it is a JSON edge (scripts/grpc-json-edges.txt);
# a module's gRPC handlers never touch JSON.
json_edges() { grep -v -E '^[[:space:]]*(#|$)' scripts/grpc-json-edges.txt; }
NOW[grpc_json_fields]=$(for f in crates/post-cortex-proto/proto/*.proto; do awk -f scripts/proto-json-fields.awk "$f"; done \
  | grep -c -v -x -F -f <(json_edges) || true)
NOW[grpc_json_handlers]=$(src_files 'crates/pcx-*/src/handlers*' | count 'serde_json')

# docs/modules/dynamic.md: a module in another language works only through
# the bindings to the Rust core; no Python or TS file outside `bindings/`
# carries generated `pcx.module.v1` code or speaks that package itself.
NOW[foreign_modules]=$(git ls-files --cached --others --exclude-standard \
  | grep -E '\.(py|pyi|ts|tsx|mts|cts|js|mjs|cjs)$' | grep -v -E '^bindings/' \
  | while read -r f; do [ -f "$f" ] && grep -c -E 'pcx_module_pb|pcx_module_grpc|pcx\.module\.v1|pcx/module/v1' "$f" || true; done \
  | awk '{ n += $1 } END { print n + 0 }')

# docs/modules/dynamic.md: a module's process is launched only through the port
# ModuleLauncher; the board is asked about code by one implementation
# (pcx-approval); no script names Python's version (bindings/python/.python-version).
NOW[module_launch]=$(src_files crates/pcx-host/src/process.rs crates/pcx-host/src/process | grep -v -F crates/pcx-host/src/process/direct.rs | count 'Command::new')
NOW[approval_asks]=$(src_files crates | grep -v -E '^crates/(pcx-approval|pcx-board|pcx-telegram)/' | count 'Risk::Code')
NOW[python_version_copies]=$(git ls-files --cached --others --exclude-standard -- scripts | while read -r f; do [ -f "$f" ] && grep -E -c '3\.1[0-9]\.[0-9]' "$f" || true; done | awk '{ n += $1 } END { print n + 0 }')

# docs/modules/dynamic.md, limits: a module's binary runs on the allocator that gives back
# what it frees (pcx-module-alloc). Each that does not take it counts.
NOW[module_alloc]=$(git ls-files --cached --others --exclude-standard -- crates/post-cortex-daemon/src/bin \
  | while read -r f; do
      [ -f "$f" ] && grep -q -F 'pcx_module_api::main(' "$f" && ! grep -q -x -F 'use pcx_module_alloc as _;' "$f" && echo "$f"
    done | grep -c . || true)

# A build script that compiles protos from outside its package tells cargo to
# run again on their change (cargo watches only the package's own files; found
# 2026-11-14: greet carried the module API of 2026-11-01). Each such script
# without a `rerun-if-changed` counts.
NOW[stale_protos]=$(git ls-files --cached --others --exclude-standard | grep -E '(^|/)build\.rs$' \
  | while read -r f; do
      [ -f "$f" ] && grep -q -E '"\.\./[^"]*proto' "$f" && ! grep -q 'rerun-if-changed' "$f" && echo "$f"
    done | grep -c . || true)

# Rule 5 / the LAW: no patches (non-test code; each count may only fall, to 0)
# unwrap and expect, `let _ =` on a Result, a `.ok();` that drops one, dbg! and todo! are
# clippy's ([workspace.lints.clippy] in Cargo.toml, denied in the gate and CI): it knows the
# types and the test code. `#[allow` and `#[expect` stay here (clippy's allow_attributes lints
# do not refuse them all), and so does `let _ = x` on a value that is no Result (to mark it used).
NOW[allow_attrs]=$(src_files crates bindings | count '#!?\[(allow|expect)\(')
NOW[swallowed]=$(src_files crates bindings | count 'let _ = ')
NOW[debug_names]=$(src_files crates bindings | count 'format!\("\{:\?\}"')
NOW[string_errors]=$(src_files crates bindings | count 'to_string\(\)\.contains\(|err_str')
NOW[anyhow_libs]=$(src_files crates/post-cortex-core crates/post-cortex-ports crates/post-cortex-storage crates/post-cortex-embeddings crates/post-cortex-memory crates/post-cortex-transport crates/post-cortex-compose | count 'anyhow::')
# Rule 7: the other ways to open a module upward
NOW[pub_in_path]=$(src_files crates bindings | count 'pub\(in ')
NOW[path_attrs]=$(src_files crates bindings | count '#\[path')

# Section 3: dependency direction between crates (normal [dependencies] only)
deps() { # $1 = crate dir; prints its normal dependency names
  awk '/^\[dependencies\]/{on=1;next} /^\[/{on=0} on && /^[a-z0-9_-]+ *[.=]/{sub(/ *[.=].*/,"");print}' "crates/$1/Cargo.toml"
}
NOW[core_deps]=$(deps post-cortex-core | grep -c -E '^(post-cortex-proto|post-cortex-storage|post-cortex-embeddings|post-cortex-memory|tokio|dashmap|arc-swap)$' || true)
NOW[memory_adapter_deps]=$(deps post-cortex-memory | grep -c -E '^(post-cortex-storage|post-cortex-embeddings|rocksdb|surrealdb)$' || true)
# The client never opens storage: it talks to a daemon or the cloud over
# their public APIs only (W7).
NOW[cli_deps]=$(deps post-cortex-cli | grep -c -E '^(post-cortex-memory|post-cortex-storage|post-cortex-embeddings|post-cortex-ports|post-cortex-transport|post-cortex-compose|post-cortex-daemon|pcx-host|rocksdb|surrealdb)$' || true)

# Section 3, the release version is the binaries' (owner 2026-11-25): it is pcx-release's own
# version, never the workspace's (a change of the workspace's manifest compiles every crate),
# only pcx-release reads CARGO_PKG_VERSION, and only a binary's main
# (crates/post-cortex-daemon/src/bin) reads pcx_release, so a bump compiles that crate and the
# binaries only.
NOW[release_version]=$(( $(git ls-files -- '*Cargo.toml' | grep -v -E '^Cargo\.toml$' \
    | { xargs grep -h -E '^version\.workspace' || true; } | wc -l) \
  + $(src_files crates bindings | grep -v -E '^crates/pcx-release/' | count 'CARGO_PKG_VERSION') \
  + $(src_files crates bindings | grep -v -E '^crates/post-cortex-daemon/src/bin/' | count 'pcx_release') \
  + $(git ls-files -- '*Cargo.toml' | grep -v -E '^(Cargo\.toml|crates/post-cortex-daemon/Cargo\.toml)$' \
    | { xargs grep -h -E '^pcx-release' || true; } | wc -l) ))

# The LAW, no duplicated logic: one literal in the production code of two crates (what one of
# them changes, the other breaks quietly; what counts: scripts/law_text.py).
NOW[dup_literals]=$(law dups crates bindings)
if [ "${1:-}" = "--list" ]; then
  for k in "${!NOW[@]}"; do echo "$k ${NOW[$k]}"; done | sort
  exit 0
fi

fail=0
while read -r key budget; do
  [ -z "$key" ] && continue
  now=${NOW[$key]:-}
  [ -z "$now" ] && { echo "error: unknown check $key in the budget"; fail=1; continue; }
  if [ "$now" -gt "$budget" ]; then
    echo "error: $key has $now violations, budget $budget (docs/ARCHITECTURE.md section 2)"; fail=1
  elif [ "$now" -lt "$budget" ]; then
    echo "error: $key is down to $now; lower its budget in scripts/architecture-budget.txt to $now"; fail=1
  fi
done < scripts/architecture-budget.txt
[ $fail = 0 ] && echo "architecture check passed"
exit $fail
