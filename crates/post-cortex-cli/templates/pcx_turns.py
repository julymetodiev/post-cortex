"""The turns of a Claude Code transcript, as the post-cortex hooks read them:
what the person said and the assistant's final text of each turn. Used by
pcx-capture.py (the turns it stores) and pcx-compact-reinject.py (the turns
before a compaction).
"""

import json

AUTHOR = "claude-code"
FILE_ARGS = ("file_path", "notebook_path")
# String prompts Claude Code writes itself rather than the person.
SYNTHETIC_PREFIXES = (
    "<task-notification>",
    "<command-name>",
    "<command-message>",
    "<local-command-",
    "<system-reminder>",
    "[Request interrupted",
)


def read_entries(path):
    entries = []
    with open(path, encoding="utf-8") as f:
        for line in f:
            try:
                entries.append(json.loads(line))
            except ValueError:
                continue
    return [e for e in entries if not e.get("isSidechain")]


def prompt_text(entry):
    """The person's prompt in a user entry, or None for tool results, meta
    messages and what Claude Code wrote itself, its summary of a compacted
    conversation among them."""
    if entry.get("type") != "user" or entry.get("isMeta") or entry.get("isCompactSummary"):
        return None
    content = (entry.get("message") or {}).get("content")
    if isinstance(content, str):
        text = content
    elif isinstance(content, list):
        if any(isinstance(b, dict) and b.get("type") == "tool_result" for b in content):
            return None
        text = "\n".join(
            b.get("text", "")
            for b in content
            if isinstance(b, dict) and b.get("type") == "text"
        )
    else:
        return None
    text = text.strip()
    if not text or text.startswith(SYNTHETIC_PREFIXES):
        return None
    return text


def queued_prompt(entry):
    """A message the person typed while the assistant was working: Claude
    Code delivers it inside the running turn as a `queued_command`
    attachment."""
    if entry.get("type") != "attachment":
        return None
    att = entry.get("attachment") or {}
    if att.get("type") != "queued_command" or att.get("commandMode") != "prompt":
        return None
    if (att.get("origin") or {}).get("kind") != "human":
        return None
    text = att.get("prompt")
    if not isinstance(text, str) or not text.strip():
        return None
    return text.strip()


def blocks(entry, kind):
    if entry.get("type") != "assistant":
        return []
    content = (entry.get("message") or {}).get("content")
    if not isinstance(content, list):
        return []
    return [b for b in content if isinstance(b, dict) and b.get("type") == kind]


def turn_messages(prompt, entries, transcript_session):
    """The prompt entry and the entries after it up to the next prompt, as
    captured messages: the prompt, then the assistant's final text."""
    messages = [
        {
            "turn_id": prompt["uuid"],
            "role": "user",
            "source_session": transcript_session,
            "timestamp": prompt.get("timestamp"),
            "text": prompt_text(prompt),
        }
    ]
    tools, files = [], []
    final = []  # text entries after the last tool call
    for entry in entries:
        queued = queued_prompt(entry)
        if queued is not None and entry.get("uuid"):
            messages.append(
                {
                    "turn_id": entry["uuid"],
                    "role": "user",
                    "source_session": transcript_session,
                    "timestamp": entry.get("timestamp"),
                    "text": queued,
                }
            )
        uses = blocks(entry, "tool_use")
        for use in uses:
            name = use.get("name") or ""
            if name and name not in tools:
                tools.append(name)
            args = use.get("input") or {}
            for key in FILE_ARGS:
                path = args.get(key)
                if isinstance(path, str) and path and path not in files:
                    files.append(path)
        if uses:
            final = []
        texts = [b.get("text", "") for b in blocks(entry, "text")]
        if any(t.strip() for t in texts):
            final.append((entry, "\n".join(texts)))
    if final:
        first = final[0][0]
        messages.append(
            {
                "turn_id": first["uuid"],
                "role": "assistant",
                "author": AUTHOR,
                "source_session": transcript_session,
                "timestamp": final[-1][0].get("timestamp"),
                "text": "\n\n".join(t for _, t in final).strip(),
                "tools": tools,
                "files": files,
            }
        )
    return messages


def recent_messages(entries, turns):
    """The messages of the last `turns` turns, the oldest first."""
    starts = [i for i, e in enumerate(entries) if prompt_text(e) is not None]
    messages = []
    for n, start in enumerate(starts[-turns:]):
        later = starts[-turns:][n + 1 :]
        end = later[0] if later else len(entries)
        prompt = entries[start]
        messages.extend(
            turn_messages(prompt, entries[start + 1 : end], prompt.get("sessionId"))
        )
    for m in messages:
        for key in [k for k, v in m.items() if v is None]:
            del m[key]
    return messages
