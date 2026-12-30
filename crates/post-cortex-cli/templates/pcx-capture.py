#!/usr/bin/env python3
"""post-cortex Stop hook: capture the conversation into the session's
message stream (POST /api/events: the Stop event with the turns as its
payload, which the daemon's memory module appends).

Claude Code runs this when the assistant stops and passes the hook input as
JSON on stdin (`transcript_path`, `session_id`). The last few turns of the
transcript are sent: each user prompt (and any message the person sent while
the assistant was working), and the assistant's final text of the turn (the
text after its last tool call) with the names of the tools it used and the
files they touched. Tool outputs are never sent. Turns already
stored are skipped by the daemon (idempotent on the transcript entry uuid),
so resending recent turns also covers a turn whose Stop never fired.

The request runs in a detached child process, so the hook returns at once,
and any failure is silent: capture must never get in the way of the session.

Usage (from .claude/settings.json):
    python3 -I "$CLAUDE_PROJECT_DIR"/.claude/hooks/pcx-capture.py <SESSION_ID> <DAEMON_URL> [<PROFILE>]
The bearer token is PC_AUTH_TOKEN, else the key `pcx login` stored for
<PROFILE> (the hosted cloud's setups pass it). `--dry-run` prints the
request body instead of sending it.

Without arguments (the Claude Code plugin) it runs only when capture is on
for claude-code in ~/.post-cortex/config.json (`hosts.claude-code.capture`,
off by default); the backend and the project's session are resolved by
pcx_resolve.py.
"""

import json
import os
import sys

sys.dont_write_bytecode = True  # no __pycache__ next to the hooks
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import pcx_turns

try:
    import pcx_resolve
except ImportError:  # an older copy of the hooks without the resolver
    pcx_resolve = None

TURNS = 3


def detach():
    """Fork; the parent returns True and exits, the child carries on alone.
    Without fork (Windows) the request runs in the hook itself."""
    if not hasattr(os, "fork"):
        return False
    if os.fork() > 0:
        return True
    os.setsid()
    devnull = os.open(os.devnull, os.O_RDWR)
    for fd in (0, 1, 2):
        os.dup2(devnull, fd)
    return False


def target(args, data):
    """(session_id, url, token, context) to send to, or None; context is
    global_context's for a hook started without ids, else None."""
    if args:
        if len(args) < 2:
            return None
        url, token, _ = pcx_resolve.resolve_server(args[1], args[2] if len(args) > 2 else None)
        return args[0], url, token, None
    context = pcx_resolve.global_context(__file__, data)
    if context is None:
        return None
    url, token, ids = context
    return ids["session_id"], url, token, context


def main():
    args = [a for a in sys.argv[1:] if a != "--dry-run"]
    dry_run = len(args) < len(sys.argv) - 1
    if pcx_resolve is None:
        return
    if not args and not pcx_resolve.host_settings()["capture"]:
        return  # the plugin captures only when capture is on in config.json
    data = json.load(sys.stdin)
    transcript = data.get("transcript_path")
    if not transcript or not os.path.exists(transcript):
        return
    messages = pcx_turns.recent_messages(pcx_turns.read_entries(transcript), TURNS)
    if not messages:
        return
    if not dry_run and detach():
        return
    try:
        resolved = target(args, data)
        if resolved is None:
            return
        session_id, url, token, context = resolved
        event = {
            "hook_event_name": "Stop",
            "session_id": data.get("session_id") or "",
            "payload": {"messages": messages},
        }
        scope = {"session_id": session_id}
        if dry_run:
            body = pcx_resolve.event_body(scope, event)
            print(json.dumps(body, ensure_ascii=False, indent=2))
            return
        if context is None:
            pcx_resolve.post_event(url, token, scope, event, timeout=30)
        else:
            pcx_resolve.post_project_event(context, data, "session_id", event, timeout=30)
    finally:
        if not dry_run and hasattr(os, "fork"):
            os._exit(0)


if __name__ == "__main__":
    try:
        main()
    except Exception as exc:  # fail open: capture must not disturb the session
        print("pcx-capture: %s" % exc, file=sys.stderr)
