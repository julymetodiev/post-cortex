# telegram

Part of the specification (`docs/ARCHITECTURE.md`, LAW rule 2): section 8, operations.

- **`telegram`** (W29): the first channel (`channel` kind). Crate `pcx-telegram`, built in;
  uses `board`, `chief` and `post-cortex.memory`; its settings: the bot token (a secret), its
  chats by name (each a destination, named once: the name is the list's key), the people it
  knows by Telegram user id, the persons it acts for (`PersonGrant`, below; each of its
  people is one, a person setting checked when the settings are saved: docs/host.md), the
  approvals chat, and the app's address of the organisation (`app_url`, for a link to a
  run; empty: no links).
  - *The channel service* (`pcx.channel.v1.Channel`, `Send`: a destination by name and the
    text; answers the message's id). The webhooks tell a source's `notify` destination of a
    new incident at once (`ReceiveResponse.told`); a channel that fails does not fail the
    request: it is logged. `Send` is the tool `channel_send` (effect `external`), so a
    workflow tells a destination with a `tool` block and an agent granted the module with
    a tool call; the scheduler tells no one itself (owner 2026-11-11: a job that should
    tell people runs a workflow, docs/modules/scheduler.md). Several modules may serve the service (owner
    2026-11-13: `discord` too; docs/host.md, a service several modules serve): a sender's
    destination is `<module>/<name>` (`telegram/ops`), its module the call's target; a plain
    name goes to the one channel that runs, and is refused when several do. The senders `use`
    the modules they tell (`telegram`, `discord`).
  - *Approvals*: on a memory write of `board/decision` the channel reads it through the
    board (`GetTask`); one that waits for a person (`DecisionRecord.pending`) is sent to the
    approvals chat once, with what, why, the task, who decided and what it risks,
    why the policy did not approve it (left out when only a person approves it,
    `stakes.person`), and three buttons (Approve, Edit, Decline). *One a workflow's run asks*
    (owner 2026-11-20: fern-comment's comment was buried under lines that said nothing a
    person needs; `Decision.run`, board.md) is its question whole, then one line, `Workflow
    <name>, run <link>`: the run's address in the app, `<app_url>/<workspace's
    slug>/workflows?w=<name>&run=<id>`, or its id with no `app_url`. *When it starts* (its
    settings changed too; owner 2026-11-20: a decision written before the approvals chat was
    set was never sent) the channel sends every decision of every workspace that waits for
    a person (the board's decision documents, each asked of the board as one written is;
    `ListDecisions` is a person's only, owner 2026-11-21) once memory lists the workspaces
    (asked again every 10 s while it does not yet); a button of a message sent before decides
    its decision still, through the decision's new prompt (owner 2026-11-21). *No approvals chat*: a decision that waits makes it report its
    problem to its host (`a decision waits for a person and goes to no chat: set the
    Approvals chat ...`, docs/host.md, a module's problem). A decision has one message: written
    again while it waits (the board writes it twice as it asks: decided, then why it is held),
    its message is edited when it says something else and its buttons approve its newest
    version; the writes are acted on one at a time, so two heard together send one message
    (fixed 2026-11-11: each version was sent, and after a press on one the other kept its
    buttons and answered that its prompt is gone). Approve calls `approve_decision` as
    the person who pressed (the note "approved in Telegram"); the press is answered in a
    short note (`Approved.`, `Declined.`, or why it was not done, at most the Bot API's 200
    characters: owner 2026-11-21, the note with the whole comment was refused,
    `MESSAGE_TOO_LONG`, and the presser saw nothing), the message saying the rest. *Edit and Decline ask first*
    (owner 2026-11-20, for texts a workflow drafts before they go out, as fern's
    publications): the bot asks in the chat a question its readers' app opens a reply to
    (Bot API `force_reply`), and only the person who pressed answers it: their reply to it,
    or their next message in that chat, a reply or not (owner 2026-11-20: a reason written
    as a plain message went to the chief), until it is answered or its decision ends; the
    question says so (`reply with why you decline, or "-" for none (your next message here
    answers it)`). Another's reply changes nothing and the bot says so; an answer is never a
    question to the chief. Edit's reply is the text it decides: `approve_decision` as that person with
    `amended` (board.md); Decline's reply is why: `decline_decision` as that person with it as
    the note, `-` for no reason (2026-11-11: Decline was a comment and the decision kept
    waiting). The chat is told how it ended. A question is kept while the module runs and
    answered once; its decision ending, however, ends it. A press by anyone
    the channel does not act for changes nothing and says so. The message says how the
    decision ended and its buttons go, also when it ended elsewhere: approved (with its
    amended text) or declined (with why) in the app, or withdrawn by who asked it (2026-11-11: a withdrawn decision's message kept
    its buttons, which answered that the prompt is gone). A button carries its decision's id (a UUID: within the 64 bytes
    a button carries), not a number of the module's run (owner 2026-11-21: after a restart a
    number named another prompt or none); a decision that waits no more here answers so.
  - *Acting for a person* (owner 2026-10-27): a module's call of a tool only a person calls
    (visibility `app`) is refused, except when the call's author is one of the persons its
    settings name in a field of type `pcx.module.v1.PersonGrant` (as `TurnGrant` grants a
    module's turns), which the host reads with the configuration and enforces
    (`Reach::Own`). Only a person configures a module, so only a person lets a module act
    for persons.
  - *Talking*: a message in one of its chats from one of its people is a question to the
    chief (`pcx.chief.v1.Chief/Ask` as that person, the conversation kept per chat while the
    module runs), and the answer is sent back. A member's chat (`@name`) waits for a team
    RPC a module can call.
  - *The Bot API*: its calls go as form fields (its form encoding: every value text,
    `reply_markup` the JSON of the buttons), each field the proto3 JSON of the call's mirror
    message; its answers are decoded into their mirror messages. The one shape a proto field
    cannot hold, `inline_keyboard`'s array of rows, is a serde type of the adapter around
    the mirror buttons, as is a question's `force_reply`; a reply names the message it
    answers (`Message.reply_to_message`). Updates are read by long polling (30 s); the token never appears in
    an error.
  - *As a process* (owner 2026-11-20: the cloud had no Telegram, only the local daemon
    ops-ml did): the crate has the binary `pcx-telegram` (the cloud's catalog,
    post-cortex-cloud ARCHITECTURE C22, as `pcx-discord`); an organisation that enabled it
    stays loaded, since it reads its bot's updates with no calls.
