// Copyright (c) 2025, 2026 Julius ML
// MIT License

//! The `pcx.v1` gRPC service of memory (ARCHITECTURE section 3: transports
//! are thin mappings). The `impl PostCortex` block only delegates: each
//! method's body is a function of the module of its concern, over the
//! memory (sessions, records, search, views, assembly, workspaces,
//! lifecycle, projects, capture, freshness); `helpers` parses and maps.

use post_cortex_proto::pb;
use post_cortex_proto::pb::post_cortex_server::PostCortex;
use tonic::{Request, Response, Status};

use pb::*;

/// The answer of an RPC.
type Answer<T> = Result<Response<T>, Status>;

mod analysis;
mod assembly;
mod blobs;
mod capture;
mod documents;
mod freshness;
mod helpers;
mod lifecycle;
mod projects;
mod records;
mod search;
mod service;
mod sessions;
mod transfers;
mod views;
mod workspaces;

pub use service::{Build, PcxGrpcService};

#[tonic::async_trait]
impl PostCortex for PcxGrpcService {
    async fn put_document(
        &self,
        request: Request<PutDocumentRequest>,
    ) -> Answer<PutDocumentResponse> {
        documents::put(self.memory(), self.kinds(), request).await
    }

    async fn get_document(&self, request: Request<GetDocumentRequest>) -> Answer<Document> {
        documents::get(self.memory(), request).await
    }

    async fn get_document_history(
        &self,
        request: Request<GetDocumentHistoryRequest>,
    ) -> Answer<DocumentHistory> {
        documents::history(self.memory(), request).await
    }

    async fn list_documents(&self, request: Request<ListDocumentsRequest>) -> Answer<DocumentPage> {
        documents::list(self.memory(), self.kinds(), request).await
    }

    async fn delete_document(
        &self,
        request: Request<DeleteDocumentRequest>,
    ) -> Answer<DeleteDocumentResponse> {
        documents::delete(self.memory(), self.kinds(), request).await
    }

    type ExportStream = crate::transfer::ExportStream;

    async fn append_messages(
        &self,
        request: Request<AppendMessagesRequest>,
    ) -> Answer<AppendMessagesResponse> {
        capture::append_messages(self.memory(), request.into_inner())
            .await
            .map(Response::new)
    }

    async fn list_messages(&self, request: Request<ListMessagesRequest>) -> Answer<MessagePage> {
        capture::list_messages(self.memory(), request.into_inner())
            .await
            .map(Response::new)
    }

    async fn get_card(&self, request: Request<GetCardRequest>) -> Answer<GetCardResponse> {
        let person = crate::person::of_metadata(request.metadata())?;
        capture::get_card(self.memory(), request.into_inner(), person)
            .await
            .map(Response::new)
    }

    async fn update_card(&self, request: Request<UpdateCardRequest>) -> Answer<UpdateCardResponse> {
        let person = crate::person::of_metadata(request.metadata())?;
        capture::update_card(self.memory(), request.into_inner(), person)
            .await
            .map(Response::new)
    }

    async fn health(&self, _request: Request<HealthRequest>) -> Answer<HealthResponse> {
        Ok(Response::new(self.health_response()))
    }

    async fn create_session(
        &self,
        request: Request<CreateSessionRequest>,
    ) -> Answer<CreateSessionResponse> {
        sessions::create_session(self.memory(), request).await
    }

    async fn list_sessions(
        &self,
        request: Request<ListSessionsRequest>,
    ) -> Answer<ListSessionsResponse> {
        sessions::list_sessions(self.memory(), request).await
    }

    async fn load_session(
        &self,
        request: Request<LoadSessionRequest>,
    ) -> Answer<LoadSessionResponse> {
        sessions::load_session(self.memory(), request).await
    }

    async fn search_sessions(
        &self,
        request: Request<SearchSessionsRequest>,
    ) -> Answer<SearchSessionsResponse> {
        sessions::search_sessions(self.memory(), request).await
    }

    async fn update_session_metadata(
        &self,
        request: Request<UpdateSessionMetadataRequest>,
    ) -> Answer<UpdateSessionMetadataResponse> {
        sessions::update_session_metadata(self.memory(), request).await
    }

    async fn delete_session(
        &self,
        request: Request<DeleteSessionRequest>,
    ) -> Answer<DeleteSessionResponse> {
        sessions::delete_session(self.memory(), request).await
    }

    async fn delete_entity(
        &self,
        request: Request<DeleteEntityRequest>,
    ) -> Answer<DeleteEntityResponse> {
        records::delete_entity(self.memory(), request).await
    }

    async fn merge_entities(
        &self,
        request: Request<MergeEntitiesRequest>,
    ) -> Answer<MergeEntitiesResponse> {
        records::merge_entities(self.memory(), request).await
    }

    async fn forget_update(&self, request: Request<UpdateRefRequest>) -> Answer<UpdateRefResponse> {
        records::forget_update(self.memory(), request).await
    }

    async fn purge_update(&self, request: Request<UpdateRefRequest>) -> Answer<UpdateRefResponse> {
        records::purge_update(self.memory(), request).await
    }

    async fn get_graph_view(&self, request: Request<GetGraphViewRequest>) -> Answer<GraphView> {
        views::get_graph_view(self.memory(), request).await
    }

    async fn update_context(
        &self,
        request: Request<UpdateContextRequest>,
    ) -> Answer<UpdateContextResponse> {
        records::update_context(self.memory(), request).await
    }

    async fn bulk_update_context(
        &self,
        request: Request<BulkUpdateContextRequest>,
    ) -> Answer<BulkUpdateContextResponse> {
        records::bulk_update_context(self.memory(), request).await
    }

    async fn create_checkpoint(
        &self,
        request: Request<CreateCheckpointRequest>,
    ) -> Answer<CreateCheckpointResponse> {
        records::create_checkpoint(self.memory(), request).await
    }

    async fn query_context(
        &self,
        request: Request<QueryContextRequest>,
    ) -> Answer<QueryContextResponse> {
        records::query_context(self.memory(), request).await
    }

    async fn semantic_search(
        &self,
        request: Request<SemanticSearchRequest>,
    ) -> Answer<SemanticSearchResponse> {
        search::semantic_search(self.memory(), request).await
    }

    async fn find_related_content(
        &self,
        request: Request<FindRelatedContentRequest>,
    ) -> Answer<FindRelatedContentResponse> {
        search::find_related_content(self.memory(), request).await
    }

    async fn vectorize_session(
        &self,
        request: Request<VectorizeSessionRequest>,
    ) -> Answer<VectorizeSessionResponse> {
        search::vectorize_session(self.memory(), request).await
    }

    async fn get_vectorization_stats(
        &self,
        _request: Request<GetVectorizationStatsRequest>,
    ) -> Answer<VectorizationStats> {
        search::get_vectorization_stats(self.memory(), _request).await
    }

    async fn get_structured_summary(
        &self,
        request: Request<GetStructuredSummaryRequest>,
    ) -> Answer<StructuredSummary> {
        views::get_structured_summary(self.memory(), request).await
    }

    async fn get_key_decisions(
        &self,
        request: Request<GetKeyDecisionsRequest>,
    ) -> Answer<KeyDecisions> {
        views::get_key_decisions(self.memory(), request).await
    }

    async fn get_key_insights(
        &self,
        request: Request<GetKeyInsightsRequest>,
    ) -> Answer<KeyInsights> {
        views::get_key_insights(self.memory(), request).await
    }

    async fn get_entity_importance(
        &self,
        request: Request<GetEntityImportanceRequest>,
    ) -> Answer<EntityImportance> {
        views::get_entity_importance(self.memory(), request).await
    }

    async fn get_entity_network(
        &self,
        request: Request<GetEntityNetworkRequest>,
    ) -> Answer<EntityNetwork> {
        views::get_entity_network(self.memory(), request).await
    }

    async fn get_session_statistics(
        &self,
        request: Request<GetSessionStatisticsRequest>,
    ) -> Answer<SessionStatistics> {
        views::get_session_statistics(self.memory(), request).await
    }

    async fn assemble_context(
        &self,
        request: Request<AssembleContextRequest>,
    ) -> Answer<AssembleContextResponse> {
        assembly::assemble_context(self.memory(), request).await
    }

    async fn create_workspace(
        &self,
        request: Request<CreateWorkspaceRequest>,
    ) -> Answer<CreateWorkspaceResponse> {
        workspaces::create_workspace(self.memory(), request).await
    }

    async fn get_workspace(
        &self,
        request: Request<GetWorkspaceRequest>,
    ) -> Answer<GetWorkspaceResponse> {
        workspaces::get_workspace(self.memory(), request).await
    }

    async fn list_workspaces(
        &self,
        request: Request<ListWorkspacesRequest>,
    ) -> Answer<ListWorkspacesResponse> {
        workspaces::list_workspaces(self.memory(), request).await
    }

    async fn delete_workspace(
        &self,
        request: Request<DeleteWorkspaceRequest>,
    ) -> Answer<DeleteWorkspaceResponse> {
        workspaces::delete_workspace(self.memory(), request).await
    }

    async fn add_session_to_workspace(
        &self,
        request: Request<AddSessionToWorkspaceRequest>,
    ) -> Answer<AddSessionToWorkspaceResponse> {
        workspaces::add_session_to_workspace(self.memory(), request).await
    }

    async fn remove_session_from_workspace(
        &self,
        request: Request<RemoveSessionFromWorkspaceRequest>,
    ) -> Answer<RemoveSessionFromWorkspaceResponse> {
        workspaces::remove_session_from_workspace(self.memory(), request).await
    }

    async fn resolve_project(
        &self,
        request: Request<ResolveProjectRequest>,
    ) -> Answer<ResolveProjectResponse> {
        projects::resolve_project(self.memory(), request.into_inner())
            .await
            .map(Response::new)
    }

    async fn find_project(
        &self,
        request: Request<FindProjectRequest>,
    ) -> Answer<FindProjectResponse> {
        Ok(Response::new(projects::find_project(
            self.memory(),
            request.into_inner(),
        )))
    }

    async fn update_workspace(
        &self,
        request: Request<UpdateWorkspaceRequest>,
    ) -> Answer<UpdateWorkspaceResponse> {
        lifecycle::update_workspace(self.memory(), request.into_inner())
            .await
            .map(Response::new)
    }

    async fn archive_workspace(
        &self,
        request: Request<ArchiveWorkspaceRequest>,
    ) -> Answer<ArchiveWorkspaceResponse> {
        lifecycle::set_archived(self.memory(), request.into_inner(), true)
            .await
            .map(Response::new)
    }

    async fn unarchive_workspace(
        &self,
        request: Request<ArchiveWorkspaceRequest>,
    ) -> Answer<ArchiveWorkspaceResponse> {
        lifecycle::set_archived(self.memory(), request.into_inner(), false)
            .await
            .map(Response::new)
    }

    async fn delete_message(
        &self,
        request: Request<DeleteMessageRequest>,
    ) -> Answer<DeleteMessagesResponse> {
        lifecycle::delete_message(self.memory(), request.into_inner())
            .await
            .map(Response::new)
    }

    async fn delete_messages(
        &self,
        request: Request<DeleteMessagesRequest>,
    ) -> Answer<DeleteMessagesResponse> {
        lifecycle::delete_messages(self.memory(), request.into_inner())
            .await
            .map(Response::new)
    }

    async fn dismiss_radar_item(
        &self,
        request: Request<DismissRadarItemRequest>,
    ) -> Answer<DismissRadarItemResponse> {
        lifecycle::dismiss(self.memory(), request.into_inner())
            .await
            .map(Response::new)
    }

    async fn restore_radar_item(
        &self,
        request: Request<RestoreRadarItemRequest>,
    ) -> Answer<RestoreRadarItemResponse> {
        lifecycle::restore(self.memory(), request.into_inner())
            .await
            .map(Response::new)
    }

    async fn list_radar_dismissals(
        &self,
        request: Request<ListRadarDismissalsRequest>,
    ) -> Answer<ListRadarDismissalsResponse> {
        lifecycle::list_dismissals(self.memory(), request.into_inner())
            .await
            .map(Response::new)
    }

    async fn export(&self, request: Request<ExportRequest>) -> Answer<Self::ExportStream> {
        transfers::export(self.memory(), self.build().version, request).await
    }

    async fn import(
        &self,
        request: Request<tonic::Streaming<ImportChunk>>,
    ) -> Answer<ImportResponse> {
        transfers::import(self.memory(), request).await
    }

    async fn start_export(&self, request: Request<ExportRequest>) -> Answer<TransferJob> {
        transfers::start_export(self.memory(), self.build().version, request).await
    }

    async fn stage_import(
        &self,
        request: Request<tonic::Streaming<ImportChunk>>,
    ) -> Answer<StagedImport> {
        transfers::stage_import(self.memory(), request).await
    }

    async fn start_import(&self, request: Request<StartImportRequest>) -> Answer<TransferJob> {
        transfers::start_import(self.memory(), request).await
    }

    async fn get_transfer(&self, request: Request<GetTransferRequest>) -> Answer<TransferJob> {
        transfers::get(self.memory(), request).await
    }

    async fn list_transfers(
        &self,
        request: Request<ListTransfersRequest>,
    ) -> Answer<ListTransfersResponse> {
        transfers::list(self.memory(), request).await
    }

    type ReadExportStream = crate::transfer::ExportStream;

    async fn read_export(
        &self,
        request: Request<ReadExportRequest>,
    ) -> Answer<Self::ReadExportStream> {
        transfers::read_export(self.memory(), request).await
    }

    async fn register_source(
        &self,
        request: Request<RegisterSourceRequest>,
    ) -> Answer<RegisterSourceAck> {
        freshness::register_source_impl(self.memory(), request).await
    }

    async fn register_source_batch(
        &self,
        request: Request<RegisterSourceBatchRequest>,
    ) -> Answer<RegisterSourceBatchAck> {
        freshness::register_source_batch_impl(self.memory(), request).await
    }

    async fn check_freshness(&self, request: Request<FreshnessRequest>) -> Answer<FreshnessReport> {
        freshness::check_freshness_impl(self.memory(), request).await
    }

    async fn invalidate(&self, request: Request<InvalidateRequest>) -> Answer<InvalidateAck> {
        freshness::invalidate_impl(self.memory(), request).await
    }

    async fn register_symbol_dependency(
        &self,
        request: Request<RegisterSymbolDependencyRequest>,
    ) -> Answer<RegisterSymbolDependencyAck> {
        freshness::register_symbol_dependency_impl(self.memory(), request).await
    }

    async fn cascade_invalidate(
        &self,
        request: Request<CascadeInvalidateRequest>,
    ) -> Answer<CascadeInvalidateReport> {
        freshness::cascade_invalidate_impl(self.memory(), request).await
    }

    async fn get_stale_entries_by_source(
        &self,
        request: Request<GetStaleEntriesBySourceRequest>,
    ) -> Answer<GetStaleEntriesBySourceResponse> {
        freshness::get_stale_entries_by_source_impl(self.memory(), request).await
    }
}
