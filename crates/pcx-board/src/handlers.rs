// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! The board's `pcx.board.v1.Boards` service (W23): each RPC's message and
//! the call's scope in (its workspace and author), the board service's
//! call, its message out. No logic of their own.

use pcx_documents::{HostDocuments, Item};
use pcx_module_api::Scope;
use post_cortex_proto::board::boards_server::Boards;
use post_cortex_proto::board::{
    AddCommentRequest, AddTaskRequest, BoardList, BoardRecord, CheckTaskRequest, CommentRecord,
    CreateBoardRequest, DecideRequest, DecisionEntry, DecisionList, DecisionRecord,
    DecisionRequest, DeleteCommentRequest, DeletedComment, GetTaskRequest, ListBoardsRequest,
    ListDecisionsRequest, ListTasksRequest, MoveTaskRequest, Plan, TaskList, TaskRecord, Thread,
    UpdateBoardRequest, UpdateCommentRequest, UpdateTaskRequest, WithdrawDecisionRequest,
};
use tonic::{Request, Response, Status};

use crate::adapters::HostPorts;
use crate::domain::{Board, Decision, DecisionRules, Said, Verdict};
use crate::module::{self, Shared};
use crate::service::{self, Entry, Placed, Remark, Service, Whole};

/// The board's RPCs over the running module.
pub struct Handlers {
    /// The running module.
    pub shared: Shared,
}

/// What a call's ports are made of: the running module, the scope and the
/// workspace it works in.
struct Call<'a> {
    running: module::Running,
    scope: &'a Scope,
    workspace: String,
}

impl Call<'_> {
    /// The call's documents and ports.
    fn ports(&self) -> (HostDocuments<'_>, HostPorts<'_>) {
        (
            HostDocuments::new(self.running.channel.clone(), self.scope, &self.workspace),
            HostPorts::new(&self.running, self.scope, &self.workspace),
        )
    }
}

impl Handlers {
    /// A call in `scope`, in its workspace (`named` when its scope names
    /// none).
    fn call<'a>(&self, scope: &'a Scope, named: &str) -> Result<Call<'a>, Status> {
        let running = self.shared.get()?;
        Ok(Call {
            running,
            scope,
            workspace: scope.workspace(named)?,
        })
    }
}

/// The board service over a call's documents and ports, as its author.
fn serve<'a>(
    docs: &'a HostDocuments<'_>,
    ports: &'a HostPorts<'_>,
    scope: &'a Scope,
) -> Service<'a> {
    Service::new(
        docs,
        ports,
        ports,
        ports,
        scope.author.as_deref(),
        scope.role,
    )
}

fn board(item: Item<Board>) -> BoardRecord {
    BoardRecord {
        id: item.document.id,
        version: item.document.version,
        board: Some(item.data),
        updated_at: item.document.updated_at,
    }
}

fn task(placed: Placed) -> TaskRecord {
    let (item, standing) = (placed.task, placed.standing);
    TaskRecord {
        id: item.document.id,
        version: item.document.version,
        task: Some(item.data),
        text: item.document.text,
        updated_at: item.document.updated_at,
        author: item.document.author,
        waited_on_by: standing.waited_on_by,
        ready: standing.ready,
        progress: standing.progress,
        comments: placed.comments,
        held_by: placed.held_by,
        existing: false,
        comments_since_text: placed.comments_since_text,
        checklist: placed.checklist,
        text_size: placed.text_size,
        edits_applied: placed.edits_applied,
    }
}

fn comment(remark: Remark) -> CommentRecord {
    let item = remark.comment;
    CommentRecord {
        id: item.document.id,
        comment: Some(item.data),
        text: item.document.text,
        updated_at: item.document.updated_at,
        author: item.document.author,
        size: remark.size,
        whole: remark.whole,
        corrected_by: remark.corrected_by,
        version: item.document.version,
        existing: false,
    }
}

fn decision(item: Item<Decision>) -> DecisionRecord {
    DecisionRecord {
        id: item.document.id,
        version: item.document.version,
        pending: item.data.pending(),
        decision: Some(item.data),
        updated_at: item.document.updated_at,
    }
}

/// What `request` adds to its answer: its note and amended text.
fn verdict(request: &DecisionRequest) -> Verdict {
    Verdict {
        note: request.note.clone(),
        amended: request.amended.clone(),
    }
}

fn entry(entry: Entry) -> DecisionEntry {
    DecisionEntry {
        decision: Some(decision(entry.decision)),
        task_title: entry.task_title,
        board: entry.board,
        board_name: entry.board_name,
    }
}

fn plan(placed: Placed) -> Plan {
    let progress = placed.standing.progress.unwrap_or_default();
    Plan {
        id: placed.task.document.id,
        title: placed.task.data.title,
        done: progress.done,
        total: progress.total,
        assignee: placed.task.data.assignee,
    }
}

fn thread(thread: service::Thread) -> Thread {
    let related = thread.related;
    let tasks = |placed: Vec<Placed>| placed.into_iter().map(task).collect();
    Thread {
        task: Some(task(thread.task)),
        comments: thread.comments.into_iter().map(comment).collect(),
        decisions: thread.decisions.into_iter().map(decision).collect(),
        plan: related.plan.map(task),
        plan_tasks: tasks(related.plan_tasks),
        waits_on: tasks(related.waits_on),
        waited_on_by: tasks(related.waited_on_by),
        commits_unread: thread.commits_unread.unwrap_or_default(),
        text_set_at: thread.text_set_at,
    }
}

/// The comments `request` asks whole.
fn whole(request: GetTaskRequest) -> Whole {
    if request.full {
        Whole::All
    } else {
        Whole::Named(request.comments)
    }
}

#[tonic::async_trait]
impl Boards for Handlers {
    async fn create_board(
        &self,
        request: Request<CreateBoardRequest>,
    ) -> Result<Response<BoardRecord>, Status> {
        let scope = Scope::of(&request)?;
        let request = request.into_inner();
        let call = self.call(&scope, &request.workspace_id)?;
        let (docs, ports) = call.ports();
        let created = serve(&docs, &ports, &scope)
            .create_board(&request.name, request.columns, request.stages, request.repo)
            .await?;
        Ok(Response::new(board(created)))
    }

    async fn update_board(
        &self,
        request: Request<UpdateBoardRequest>,
    ) -> Result<Response<BoardRecord>, Status> {
        let scope = Scope::of(&request)?;
        let request = request.into_inner();
        let call = self.call(&scope, &request.workspace_id)?;
        let (docs, ports) = call.ports();
        let changed = serve(&docs, &ports, &scope)
            .update_board(&request.board, request.version, request.name, request.repo)
            .await?;
        Ok(Response::new(board(changed)))
    }

    async fn list_boards(
        &self,
        request: Request<ListBoardsRequest>,
    ) -> Result<Response<BoardList>, Status> {
        let scope = Scope::of(&request)?;
        let request = request.into_inner();
        let call = self.call(&scope, &request.workspace_id)?;
        let (docs, ports) = call.ports();
        let only = Some(request.board.as_str()).filter(|b| !b.is_empty());
        let boards = serve(&docs, &ports, &scope).boards(only).await?;
        Ok(Response::new(BoardList {
            boards: boards.into_iter().map(board).collect(),
        }))
    }

    async fn add_task(
        &self,
        request: Request<AddTaskRequest>,
    ) -> Result<Response<TaskRecord>, Status> {
        let scope = Scope::of(&request)?;
        let request = request.into_inner();
        let call = self.call(&scope, &request.workspace_id)?;
        let (docs, ports) = call.ports();
        let added = serve(&docs, &ports, &scope).add_task(request).await?;
        Ok(Response::new(TaskRecord {
            existing: added.existing,
            ..task(added.task)
        }))
    }

    async fn update_task(
        &self,
        request: Request<UpdateTaskRequest>,
    ) -> Result<Response<TaskRecord>, Status> {
        let scope = Scope::of(&request)?;
        let request = request.into_inner();
        let call = self.call(&scope, &request.workspace_id)?;
        let (docs, ports) = call.ports();
        let changed = serve(&docs, &ports, &scope).update_task(request).await?;
        Ok(Response::new(task(changed)))
    }

    async fn move_task(
        &self,
        request: Request<MoveTaskRequest>,
    ) -> Result<Response<TaskRecord>, Status> {
        let scope = Scope::of(&request)?;
        let request = request.into_inner();
        let call = self.call(&scope, &request.workspace_id)?;
        let (docs, ports) = call.ports();
        let moved = serve(&docs, &ports, &scope).move_task(request).await?;
        Ok(Response::new(task(moved)))
    }

    async fn list_tasks(
        &self,
        request: Request<ListTasksRequest>,
    ) -> Result<Response<TaskList>, Status> {
        let scope = Scope::of(&request)?;
        let request = request.into_inner();
        let call = self.call(&scope, &request.workspace_id)?;
        let (docs, ports) = call.ports();
        let column = Some(request.column.as_str()).filter(|c| !c.is_empty());
        let key_prefix = Some(request.key_prefix.as_str()).filter(|p| !p.is_empty());
        let listing = serve(&docs, &ports, &scope)
            .tasks(&request.board, column, key_prefix)
            .await?;
        Ok(Response::new(TaskList {
            tasks: listing.tasks.into_iter().map(task).collect(),
            plans: listing.plans.into_iter().map(plan).collect(),
        }))
    }

    async fn get_task(&self, request: Request<GetTaskRequest>) -> Result<Response<Thread>, Status> {
        let scope = Scope::of(&request)?;
        let request = request.into_inner();
        let call = self.call(&scope, &request.workspace_id)?;
        let (docs, ports) = call.ports();
        let id = request.task.clone();
        let found = serve(&docs, &ports, &scope)
            .thread(&id, &whole(request))
            .await?;
        Ok(Response::new(thread(found)))
    }

    async fn check_task(
        &self,
        request: Request<CheckTaskRequest>,
    ) -> Result<Response<TaskRecord>, Status> {
        let scope = Scope::of(&request)?;
        let request = request.into_inner();
        let call = self.call(&scope, &request.workspace_id)?;
        let (docs, ports) = call.ports();
        let checked = serve(&docs, &ports, &scope).check_task(request).await?;
        Ok(Response::new(task(checked)))
    }

    async fn add_comment(
        &self,
        request: Request<AddCommentRequest>,
    ) -> Result<Response<CommentRecord>, Status> {
        let scope = Scope::of(&request)?;
        let request = request.into_inner();
        let call = self.call(&scope, &request.workspace_id)?;
        let (docs, ports) = call.ports();
        let said = Said {
            text: &request.text,
            key: request.key,
            answers: request.answers,
            corrects: request.corrects,
            attachments: request.attachments,
        };
        let added = serve(&docs, &ports, &scope)
            .comment(&request.task, said)
            .await?;
        Ok(Response::new(CommentRecord {
            existing: added.existing,
            ..comment(added.comment)
        }))
    }

    async fn update_comment(
        &self,
        request: Request<UpdateCommentRequest>,
    ) -> Result<Response<CommentRecord>, Status> {
        let scope = Scope::of(&request)?;
        let request = request.into_inner();
        let call = self.call(&scope, &request.workspace_id)?;
        let (docs, ports) = call.ports();
        let edited = serve(&docs, &ports, &scope)
            .update_comment(&request.comment, request.version, &request.text)
            .await?;
        Ok(Response::new(comment(edited)))
    }

    async fn delete_comment(
        &self,
        request: Request<DeleteCommentRequest>,
    ) -> Result<Response<DeletedComment>, Status> {
        let scope = Scope::of(&request)?;
        let request = request.into_inner();
        let call = self.call(&scope, &request.workspace_id)?;
        let (docs, ports) = call.ports();
        let deleted = serve(&docs, &ports, &scope)
            .delete_comment(&request.comment, request.version)
            .await?;
        Ok(Response::new(DeletedComment {
            id: deleted.id,
            task: deleted.task,
        }))
    }

    async fn decide(
        &self,
        request: Request<DecideRequest>,
    ) -> Result<Response<DecisionRecord>, Status> {
        let scope = Scope::of(&request)?;
        let request = request.into_inner();
        let risk = request.risk();
        let call = self.call(&scope, &request.workspace_id)?;
        let (docs, ports) = call.ports();
        let decided = serve(&docs, &ports, &scope)
            .called_from(scope.caller_module.as_deref())
            .decide(
                &request.task,
                &request.what,
                &request.why,
                risk,
                request.stakes.unwrap_or_default(),
                Some(request.run.as_str()),
            )
            .await?;
        Ok(Response::new(decision(decided)))
    }

    async fn approve_decision(
        &self,
        request: Request<DecisionRequest>,
    ) -> Result<Response<DecisionRecord>, Status> {
        let scope = Scope::of(&request)?;
        let request = request.into_inner();
        let call = self.call(&scope, &request.workspace_id)?;
        let (docs, ports) = call.ports();
        let approved = serve(&docs, &ports, &scope)
            .approve(&request.decision, request.version, verdict(&request))
            .await?;
        Ok(Response::new(decision(approved)))
    }

    async fn revoke_approval(
        &self,
        request: Request<DecisionRequest>,
    ) -> Result<Response<DecisionRecord>, Status> {
        let scope = Scope::of(&request)?;
        let request = request.into_inner();
        let call = self.call(&scope, &request.workspace_id)?;
        let (docs, ports) = call.ports();
        let revoked = serve(&docs, &ports, &scope)
            .revoke(&request.decision, request.version, verdict(&request))
            .await?;
        Ok(Response::new(decision(revoked)))
    }

    async fn decline_decision(
        &self,
        request: Request<DecisionRequest>,
    ) -> Result<Response<DecisionRecord>, Status> {
        let scope = Scope::of(&request)?;
        let request = request.into_inner();
        let call = self.call(&scope, &request.workspace_id)?;
        let (docs, ports) = call.ports();
        let declined = serve(&docs, &ports, &scope)
            .decline(&request.decision, request.version, verdict(&request))
            .await?;
        Ok(Response::new(decision(declined)))
    }

    async fn withdraw_decision(
        &self,
        request: Request<WithdrawDecisionRequest>,
    ) -> Result<Response<DecisionRecord>, Status> {
        let scope = Scope::of(&request)?;
        let request = request.into_inner();
        let call = self.call(&scope, &request.workspace_id)?;
        let (docs, ports) = call.ports();
        let withdrawn = serve(&docs, &ports, &scope)
            .withdraw(&request.decision, &request.why)
            .await?;
        Ok(Response::new(decision(withdrawn)))
    }

    async fn list_decisions(
        &self,
        request: Request<ListDecisionsRequest>,
    ) -> Result<Response<DecisionList>, Status> {
        let scope = Scope::of(&request)?;
        let request = request.into_inner();
        let call = self.call(&scope, &request.workspace_id)?;
        let (docs, ports) = call.ports();
        let decisions = serve(&docs, &ports, &scope)
            .decisions(request.waiting)
            .await?;
        Ok(Response::new(DecisionList {
            decisions: decisions.into_iter().map(entry).collect(),
        }))
    }
}
