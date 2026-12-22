# board

Part of the specification (`docs/ARCHITECTURE.md`, LAW rule 2): section 8.

- **`board`** (W16): boards, tickets, their discussion and decisions.
  - Documents: `board/board` (name, columns), `board/task` (title, text, board, column,
    assignee, labels, priority, links to git: branch, commits, pull request; W24: its plan,
    the tasks it waits on, its rank in its column, its files), `board/comment` (its task, the
    comment it answers, the text; W24: its files), `board/decision` (its task, what was decided
    and why, who decided, the risk: `none`, `code`, `money` or `data`, and who approved it).
    A comment and a decision also name their task's board (`board`, owner 2026-11-21,
    cf1763e8), so a board's listing reads its own board's, not the workspace's: one written
    before that is given its task's board once, when the module starts.
  - Moving, assigning or editing a task writes its next version; two agents moving one task at
    once get a conflict, not a fork. A comment or a decision is a new document; a decision
    also writes a `decision_made` record to memory, so it joins the graph and the knowledge an
    agent recalls.
  - Tools: `board_create`, `board_list`, `task_add`, `task_update`, `task_move`, `task_list`,
    `task_get`, `task_check`, `comment`, `comment_update`, `comment_delete`, `decide`, and
    `approve_decision`
    (visibility `app` only: a person approves).
    A decision whose risk is not `none` holds its task until it is approved: at once when the
    team's autonomy policy allows it (`approved_by` names the policy and its version), else by a
    person; without a team, by a person.
  - Uses: `post-cortex.memory` (its documents and decision records) and `tools-git` (W15; a
    branch's commits for a task's links).
  - View: the board (its columns as lists, a task's thread and decisions as its detail).
  - Events (owner 2026-10-31; `docs/host.md`, events of a module): `board.task_created` (a
    new task, not one a key finds again), `board.task_moved` (a task whose column changed),
    `board.decision_made` (with whether it waits for an approval),
    `board.decision_approved` (a decision approved by a person, or by the team's policy when it
    is made; owner 2026-10-31, for a workflow's approval, `workflow.md`) and
    `board.decision_declined` (a person declined it, below), each published in the
    call's workspace and by its author after the write, through the `Events` port.
  - Any agent reaches it through its tools (Claude Code, Codex, the harness's own) and a
    person through the app, before the team module exists.
  - *Where it runs* (owner 2026-10-25): one crate, `pcx-board`. The daemon runs it in process
    as a built-in (`[[builtins]] id = "board"`; its manifest uses `post-cortex.memory` and
    `tools-git`, which a built-in, the daemon's own code, needs no grant for); its `pcx-board`
    binary serves it as a module process for the cloud catalog, whose entry grants those uses.
  - *Its workspace and session*: a call's workspace is `Scope.workspace_id`, else its
    `workspace_id` argument. `board_create` also creates the board's session in that workspace
    (through memory's tools) and keeps its id in `board/board`; every decision's
    `decision_made` record goes there, whoever decides (an agent, or a person in the app, who
    has no session of their own).
  - *A short id* (owner 2026-10-29): a call names a task by its id or by its short id, the
    first 8 characters of its id or more, as the app shows it on a card and in a list (a
    click copies it): `task_update`, `task_move`, `task_get`, `comment` and `decide` among
    the workspace's tasks; `parent`, `depends_on` and `before` among the board's. The task
    whose id is the name is that task; else the one task whose id the short id begins. A short
    id that begins more than one is refused (`InvalidArgument`, naming them); what is kept is
    always the full id. The domain decides it (`domain::task_id`); the service reads the
    tasks.
  - *Git*: a board names its repository (`repo`, a path under `tools-git`'s roots); a task's
    branch link gives its commits through `tools-git`'s `git_branch_commits`, kept when it is
    linked and read again for the task's thread (`GetTask`, owner 2026-11-08: a member's
    commits after the link showed nowhere). When they cannot be read then (the runner offline,
    the branch gone), the thread has the kept ones and says why (`Thread.commits_unread`).
  - *Changing a board* (P3, owner 2026-10-28): `board_update` (`UpdateBoard`, visibility `app`:
    only a person changes a board, so an agent never points its own work at another
    repository) renames it or changes its repository (empty: none), from the version the
    caller read (`Conflict` otherwise); its columns stay. A task already in a worktree keeps
    it; the new repository is the next task's. In the app, the board's settings choose the
    repository among the directories `tools-git` may use: on a daemon its roots
    (`ListModules`), in a workspace a runner serves the runner's (`docs/connect.md` section
    7), or a path typed in.
  - *A held task*: while a decision with a risk other than `none` waits for approval, its task
    is not moved or closed (`task_move` answers `FailedPrecondition` naming the decision);
    comments and edits of its text go on, so the decision can be discussed.
  - *Layers*: the board's rules (columns, holds, risks, who may approve) are pure domain code;
    the board service reaches documents and records through a port that its adapter fills with
    memory's tools over the host handle, and commits through a port over `tools-git`; the tool
    handlers only map JSON.
  - *The view*: a list of boards, with a button to create one; a board's detail is its lanes
    (its tasks by column) and a button to add a task; a task's detail is its text, its comments
    and its decisions with their state, buttons to edit, move and decide on it (each a
    dialog), a box to comment and, for a person, an action to approve.
  - *Plans, dependencies and images* (W24; owner 2026-10-26, the design: the canvas's
    `Board` and `BoardTask`):
    - *A plan* is a task that others name as their `parent` (a task id of the same board):
      one kind, so a plan has a column, decisions and comments like any task. A plan has no
      parent of its own (one level), and a task is not its own parent. Its progress is its
      tasks in a `done` column over its tasks not `canceled` (W26), worked out by the service.
    - *Dependencies*: `depends_on`, the tasks of the same board a task waits on. A link that
      names the task itself, another board's task, or makes a cycle is refused
      (`Broken::Cycle` names the chain). Waiting does not hold a task (only a pending decision
      does); it shows on the card and the page, and a task is ready when every task it waits
      on is `done` or `canceled` (W26). What waits on a task is not stored: the service answers it
      from the board's tasks.
    - *Order in a column*: `rank`, a string that sorts the column (a fractional index between
      its neighbours, so a move writes only the task moved: base-62 digits read as a
      fraction, never ending in the lowest digit). `task_move` takes the column, the task it
      goes before (none: the end) and, for a drop in another plan's lane, the new parent
      (empty: no plan). A task written before W24 has no rank and sorts after the ranked ones;
      a place next to it is after the ranked ones. A task is added at the end of its column.
    - *Attachments* (owner 2026-12-13: any file; it was images only): a task and a comment
      carry `attachments` (`pcx.v1.Attachment`, in `pcx_blob.proto`, which a module's package
      imports: a blob's SHA-256, its file name, media type, size, and an image's width and
      height). The bytes are blobs of memory (`docs/memory.md`, Blobs), never in a document,
      so a new version of a task does not copy its files. Any type, at most 50 MB each; an
      attachment that names a blob the workspace does not have is refused. In the cloud they
      count against the plan's storage (post-cortex-cloud C27). An MCP client attaches a file
      with memory's `attachment_put` and reads one with `attachment_read`; an agent's model
      with `memory_attachment_put` and `memory_attachment_read` (`pcx.v1.Blobs`
      `AttachBlob`, `ReadBlob`), seeing an attached image as an image
      (`docs/modules/agent.md`).
    - *Tools*: `task_add` and `task_update` take `parent`, `depends_on` and `attachments`;
      `comment` takes `attachments`; every answer of a task (`TaskRecord`) carries what waits
      on it, whether it is ready and, for a plan, its progress, and how many comments it has
      and the pending decision that holds it (`comments`, `held_by`), worked out from the
      board's documents (its tasks, and the decisions that name the board), not stored; its
      comments are counted by memory (a page's `total` of its task's comments), never read
      for a count (owner 2026-12-21: a listing read every comment of its board), and a
      task's thread counts only its related tasks'; `task_list` answers a board's tasks in its columns'
      order, each column by rank. `ListTasksRequest.key_prefix` (owner 2026-12-21, ops-ml:
      every alert read the whole board's 12 761 comments) answers only the tasks whose key
      starts with it, each with its own comments and decisions read, not the board's: a
      sender's few tasks of one thing (an alert group's incidents).
    - *Approvals* (the canvas's `Approvals`): `decision_list` (`ListDecisions`, visibility
      `app`) answers the workspace's decisions of every board, waiting for a person or
      approved (by a person or the policy), newest first, each with its task and why the
      policy did not approve it; the app's approvals view and the bell show the waiting ones,
      approve (`approve_decision`), decline (`decline_decision`) and revoke
      (`revoke_approval`). *A person declines* a decision that waits (owner 2026-11-11: an
      ops action declined in Telegram kept waiting and held its target; Decline was only a
      comment): `DeclineDecision`, a person's only as approving is, from the version read and
      with an optional note, why (`Decision.declined_by`, `decline_note`). A declined decision
      stays in its task's thread, holds its task no more, cannot be approved and is not
      listed; the board emits `board.decision_declined` (`DecisionDeclined`: the decision,
      its task, who declined, and why: `note`), and who asked it gives up what it asked for (`ops.md`,
      `workflow.md`, `dynamic.md`): to ask again is a new decision. Its author withdraws a
      decision that waits (`withdraw_decision`, with why, owner 2026-11-10: a workflow's run
      that ended): it stays in its task's thread as withdrawn (`Decision.withdrawn`), holds
      its task no more, cannot be approved and is not listed. Why it waits is worked out
      when the decision is made and kept with it (`Decision.held_because`, owner 2026-10-26):
      the team's policy answers a typed refusal (`pcx_team::Refusal`: paused, supervised, a
      class it does not trust, a protected or untrusted branch, over a money limit, data that
      cannot be undone, ...), or the author is in no team. An approval may carry a note for the
      record (`DecisionRequest.note`, kept as `Decision.approval_note` and recorded in the
      board's session as a `decision_made` record "Approved: <what>"). *A person amends* what
      they approve (owner 2026-11-20: a draft corrected before it goes out):
      `DecisionRequest.amended`, only on `ApproveDecision` (on a refusal or a revocation it
      is refused, `InvalidArgument`, as is an amended text that says nothing), kept as
      `Decision.amended`, recorded with the note ("Amended to: <text>") and carried by
      `board.decision_approved` (`DecisionApproved.amended`); a revocation drops it, and the
      team's policy never amends. Who asked reads it (`workflow.md`: `steps.<approval>.amended`).
      *A workflow's decision names its run* (owner 2026-11-20: a channel shows it and links
      to it): `DecideRequest.run`, kept as `Decision.run`, only when the workflow module
      calls, as the host names the caller (`Scope.caller_module`; another caller's is
      refused, `InvalidArgument`; empty: none); the engine's `approval` block sets it, and
      the decision's author is the run's `workflow:<name>`.
    - *Dialogs* (the canvas's `BoardDialogs`): a new task (its title, text, plan, assignee,
      what it waits on, priority, labels, images), approving a decision (what it holds and
      what the policy says, a note for the record) and a new board (its columns in order,
      its repository, checked against `tools-git`'s roots).
    - *The view*: the board's plans with their progress (a filter), a filter by assignee,
      and its tasks in lanes by column, one lane or one per plan. A card shows its plan (by
      the plan's color and name), id, title, labels, the decision that holds it, priority,
      what it waits on, how many wait on it, its pull request or branch, its files (the
      first as its cover) and comments, and its assignee; pointing at a card marks what it
      waits on and what waits on it. *Who works now* (owner 2026-10-30): a card whose task a
      member's turn works on now says so (`<member> working`, its dot blinking slowly) with what the turn does now in
      words (its last call's tool and what the call names: a command without its `cd`, a
      path within its worktree, a query; `thinking`; `writing the answer`; never the call's
      JSON), and the board's header names who works now
      and on what; the app reads the members' work (`work_list`, team.md) and the running
      turns' steps every 10 seconds while the board is open, and reads the board again when a turn starts
      or ends (a turn moves, comments and labels its task). Without the team module, nothing
      shows. A card is dragged to a column, a place in it, and in
      the lanes by plan another plan (`task_move`; a held task stays and says why). A
      task's detail: its text, attachments (drop, paste or choose any file; an image shown,
      any other a row of its name, type and size that downloads it), dependencies both ways, its
      plan with the plan's tasks, its discussion (comments with attachments, decisions), its
      details, git and activity. The view's lanes gain drag and drop, a card component and
      grouping in `pcx.view.v1`, for every module's lanes (owner 2026-10-26): `Lanes.card`
      (`Card`: the row's id, labels, priority, alert (what holds it), cover (an array of
      `pcx.v1.Attachment`, the first its cover), link, person, count, and what it waits on
      and what waits on it by id, marked when a card is pointed at), `group_field` and
      `groups` (a source of `{id, title, done, total}`: one lane, or one per group with its
      progress and its color by its order; a group is a filter), `filter_field` (a person
      filter) and `move` (an action on a drop, with `{{drop.lane}}`, `{{drop.before}}` and
      `{{drop.group}}`; a refusal is shown and the card stays). A new component `Images`
      (`source`, `attach`): the app puts a dropped, pasted or chosen file through
      `POST /v1/blobs`, then runs `attach` with `{{images}}` (the attachments it had and the new
      ones), and shows each through a blob link: an image inline, any other as a download
      (the component keeps its name: a view's wire, renamed, would break the views written).
  - *Stages and canceling* (W26; owner 2026-10-27): where a task is in the work and how it
    ended are apart, as in Linear, Jira and GitHub. Each column has a stage
    (`pcx.board.v1.Stage`): `open` (work to do or under way), `done` (finished) or
    `canceled` (given up). `Board.stages` holds them in the columns' order; a board
    written before W26 has none and reads as before: its last column `done`, the others
    `open`. `board_create` takes the stages (each column one, none unspecified); without
    them the last column is `done` and the others `open`. The app's new board starts with
    To do, In progress (`open`), Done (`done`) and Canceled (`canceled`).
    - *What a stage decides*, instead of "the board's last column": moving a task into a
      `done` or a `canceled` column closes it and needs authority `close` (a held task does
      not move there, as anywhere); a task is ready when every task it waits on is `done` or
      `canceled` (a canceled task is waited on no longer); a plan's progress is its `done`
      tasks of its tasks not `canceled`.
    - *Canceling* is a move into a `canceled` column, and moving it back reopens it: the
      task, its comments and decisions are kept. A move may carry a note
      (`MoveTaskRequest.note`, `task_move`'s `note`): why, written as the mover's comment on
      the task. Nothing is deleted.
    - *The view*: a `canceled` column is folded to its name and count (open it to see its
      tasks; a drop on it cancels); the task's page has an action to cancel it (the board's
      first `canceled` column, with the reason as the note) and, for a canceled task, to
      reopen it (the first `open` column). The new board's dialog sets each column's stage.
  - *A long task* (owner 2026-12-03, a37d068e: a task with 21 comments was 85 000 characters,
    over what an agent's tool answer holds, and one state changed meant sending its 16 KB text):
    - *Comment heads*: `GetTask` answers each comment as its head (`CommentRecord` without
      its text: its id, author, time, `Comment.title`, the comment it answers, its files,
      `size`, the characters of its text, and `whole` false). `GetTaskRequest.comments`
      names comments of the task (ids or short ids, as tasks are named) answered whole, and
      `GetTaskRequest.full` answers every comment whole; a whole one has its text and `whole`
      true. A name that is no comment of the task is refused (`NotFound`). Who reads a
      thread's comments as text asks `full`: the app's task page, the team's member turn
      (`team.md`) and webhooks' findings.
    - *Editing part of the text*: `UpdateTaskRequest.edits`, a list of `{old_text,
      new_text}` applied in order, each to the text the one before left: each `old_text`
      occurs exactly once in it (refused otherwise, `InvalidArgument` naming the edit and how
      often it occurs); an empty `new_text` deletes it. One that does not apply changes
      nothing; `edits` with `text` is refused. From the version read, as every change.
    - *A correction*: `AddCommentRequest.corrects` names comments of the same task (ids or
      short ids) that this comment corrects; a name that is no comment of the task is
      refused (`NotFound`).
      Kept as `Comment.corrects`; nothing is changed or deleted. Every answer of a comment
      carries `corrected_by`, the comments of its task that correct it, worked out from the
      task's comments, not stored. Board only: a memory record's `supersedes` is apart.
    - *Editing one's own comment* (owner 2026-12-03: a mistake of one's own is fixed in
      place): `comment_update` (`UpdateComment`, visibility both) gives a comment a new text
      from the version read (`Conflict` otherwise); only its author does (the call's author
      is the comment's, `Denied` otherwise), and a text that says nothing is refused. Its
      title is its new first line; its earlier versions stay in memory's history. Every
      `CommentRecord` carries its `version`; one above 1 was edited, and the app says so.
    - *Deleting one's own comment* (owner 2026-12-21: 12 630 comments a sender repeated were
      not needed): `comment_delete` (`DeleteComment`, visibility both) deletes a comment with
      its history, from the version read (`Conflict` otherwise); only its author does
      (`Denied` otherwise), as an edit. Its task's counts follow (`comments`,
      `comments_since_text`, never below 0).
    - *A comment's key* (owner 2026-12-21): `AddCommentRequest.key` (optional, at most 200
      characters, trimmed) is kept as `Comment.key`, unique on its task: adding a comment with
      a key a comment of the task has already answers that comment unchanged
      (`CommentRecord.existing` true), so a sender that says the same thing again (a retry
      of a call that failed after the comment was written) leaves one comment.
    - *A fill keeps the author* (owner 2026-12-21: the fill of `board` wrote the board as the
      author of every comment it filled, so its author could neither edit nor delete it): a
      document the module fills at start (`board`, `text_version`) is written as the author
      of its latest version (`PutDocumentRequest.author`), and at start every task, comment
      and decision whose latest version a fill wrote as the board is written again as the
      author of its version before, its data and text unchanged.
    - *An old text*: `Task.text_comments` is how many comments the task had when its text
      was last set (by `task_add`, `text` or `edits`), and `Task.text_version` the task's
      version that set it (0: not known yet). Every `TaskRecord` carries
      `comments_since_text`, its comments now less `text_comments`, always and without a
      threshold (unset while `text_version` is 0). `GetTask` also answers `text_set_at`,
      when that version was written. A task written before them is given both once, when the
      module starts (as `fill_boards`; one changed meanwhile is filled at the next start):
      its earliest version with its text now, and its comments written before that version.
      The app's card and task page say "text older than N comments" when N is 1 or more.
    - *A write answers short* (owner 2026-12-03: three writes of a 25 KB task answered its
      text three times): `task_add`, `task_update`, `task_move` and `task_check` answer the
      task without its text (`TaskRecord.text` empty, `text_size` its characters; `task_get`
      and `task_list` read it), and `task_update` with `edits` answers how many it applied
      (`edits_applied`: all of them, as one that does not apply changes nothing).
    - *A checklist*: `Task.checks`, the lines left on a task (`Check`: an id unique in the
      task, its text, whether it is done, and who checked it in which version of the task:
      `checked_by`, `checked_in`, both unset while it is not done). `task_check` (`CheckTask`, visibility both, from the
      version read) adds lines (`add`, texts), checks lines as done (`done`) or not done
      again (`undone`) and removes them (`remove`) by id, in that order, in one new version;
      an id the task does not have, an empty text, or a line both done and undone is refused
      (`InvalidArgument`). `task_add` takes `checks` (texts) too. Every `TaskRecord`
      carries `checklist` (`Progress`: done of all; unset: no lines); the app's card shows it
      as `done/total`, and the task page lists the lines with a box to check each, a field to
      add one and an action to remove one. Checking lines neither moves nor closes a task,
      and a held task's lines are checked (as its text is edited).
