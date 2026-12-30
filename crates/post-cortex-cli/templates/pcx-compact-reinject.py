#!/usr/bin/env python3
"""post-cortex SessionStart hook (matcher `compact`): put the session, the
workspace, the memory rules and the last turns before the compaction back in
front of the session, and say where the whole conversation is. The turns are
read from the transcript (`transcript_path` of the hook input), not over the
network.

Usage (from .claude/settings.json, `pcx setup --project`):
    python3 -I "$CLAUDE_PROJECT_DIR"/.claude/hooks/pcx-compact-reinject.py <SESSION_ID> <WORKSPACE_ID>
Without arguments (the Claude Code plugin) the ids are resolved by
pcx_resolve.py; when that fails the rules are printed without them.
"""

import os
import sys

sys.dont_write_bytecode = True  # no __pycache__ next to the hooks
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import pcx_resolve
import pcx_turns

# The turns put back, and their bounds in characters: Claude Code cuts a
# hook's output at 10 000, and the ids and the rules are in it too.
TURNS = 4
MESSAGE_MAX = 1500
TURNS_MAX = 7000

RULES = """### Mandatory Rules:
1. **Search Before Answering** - Call `semantic_search` BEFORE answering any question about code, architecture, or past decisions
2. **Log After Discovery** - Call `update_conversation_context` IMMEDIATELY after discovering anything new, making decisions, or changing code
3. **Self-Check** - After every response: did I search? did I log?

### MCP Tools (call directly, do NOT use subagents):
- `semantic_search`, `update_conversation_context`, `get_structured_summary`,
  `query_conversation_context`, `session`, `manage_workspace`,
  `assemble_context`, `manage_entity`, `admin`

### Recent context:
Call `get_structured_summary` with `include: ["decisions","insights","entities"]` to pull recent session context if needed."""


def clipped(text):
    """`text` within MESSAGE_MAX: its start and its end, where a question or
    a proposal stands."""
    if len(text) <= MESSAGE_MAX:
        return text
    half = MESSAGE_MAX // 2
    return "%s\n[... %d characters left out ...]\n%s" % (text[:half], len(text) - 2 * half, text[-half:])


def last_turns(transcript):
    """The last turns of the transcript as text, the oldest first; the newest
    are kept when all do not fit in TURNS_MAX."""
    if not transcript or not os.path.exists(transcript):
        return ""
    parts, size = [], 0
    messages = pcx_turns.recent_messages(pcx_turns.read_entries(transcript), TURNS)
    for message in reversed(messages):
        who = "The person" if message["role"] == "user" else "You"
        part = "**%s** (%s):\n%s" % (who, message.get("timestamp", "no time"), clipped(message["text"]))
        size += len(part)
        if size > TURNS_MAX:
            break
        parts.append(part)
    return "\n\n".join(reversed(parts))


def stream_note(session_id):
    return (
        "The whole conversation before the compaction is in post-cortex as messages of "
        "session %s: `semantic_search` with `scope: session`, `scope_id` and `sources: messages` "
        "finds what was said, `manage_messages` `page` reads it in order. Look there, not in the "
        "local transcript." % session_id
    )


def render(ids, turns, captured):
    parts = ["## Post-Cortex Context (re-injected after compaction)"]
    if ids:
        parts.append(
            "**Session:** %s\n**Workspace:** %s" % (ids["session_id"], ids["workspace_id"])
        )
    parts.append(RULES)
    if ids and captured:
        parts.append(stream_note(ids["session_id"]))
    if turns:
        parts.append("### The last turns before the compaction\n\n" + turns)
    return "\n\n".join(parts)


def main():
    args = sys.argv[1:]
    payload = pcx_resolve.read_payload(sys.stdin)
    settings = pcx_resolve.host_settings()
    if len(args) >= 2:
        ids = {"session_id": args[0], "workspace_id": args[1]}
    else:
        if pcx_resolve.shadowed_by_project(__file__) or not settings["enabled"]:
            return
        context = pcx_resolve.global_context(__file__, payload)
        ids = context[2] if context else None
    print(render(ids, last_turns(payload.get("transcript_path")), settings["capture"]))


if __name__ == "__main__":
    try:
        main()
    except Exception as exc:  # fail open: the rules must not disturb the session
        print("pcx-compact-reinject: %s" % exc, file=sys.stderr)
