use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};

use crate::state::AppState;

use super::models::Repository;

// ── Route registration ────────────────────────────────────────────────

pub fn repo_routes() -> Router<AppState> {
    Router::new()
        .route("/v1/repos", get(list_repos).post(add_repo))
        .route("/v1/repos/search", get(search_repos))
        .route("/v1/repos/stats", get(repo_stats))
        .route("/v1/repos/{id}", get(get_repo).delete(delete_repo))
        .route("/v1/repos/{id}/tags", post(add_tag))
        .route("/v1/repos/{id}/tags/{tag}", delete(remove_tag))
}

// ── Request / Response types ──────────────────────────────────────────

#[derive(Debug, Deserialize)]
struct ListParams {
    q: Option<String>,
    language: Option<String>,
    #[serde(default = "default_limit")]
    limit: usize,
    cursor: Option<String>,
}

fn default_limit() -> usize {
    50
}

#[derive(Debug, Serialize)]
struct RepoResponse {
    id: u64,
    url: String,
    owner: String,
    name: String,
    description: Option<String>,
    language: Option<String>,
    license: Option<String>,
    stars: Option<i64>,
    tags: String,
    source_type: String,
    collected_at: String,
}

#[derive(Debug, Serialize)]
struct RepoListResponse {
    repos: Vec<RepoResponse>,
    next_cursor: Option<String>,
    has_more: bool,
}

#[derive(Debug, Deserialize)]
struct AddRepoRequest {
    /// Full GitHub URL (e.g. "https://github.com/owner/name")
    url: Option<String>,
    /// Owner (alternative to url)
    owner: Option<String>,
    /// Name (alternative to url)
    name: Option<String>,
    /// Optional description override
    description: Option<String>,
    /// Optional language override
    language: Option<String>,
    /// Comma-separated tags
    #[serde(default)]
    tags: String,
    /// Notes
    notes: Option<String>,
}

#[derive(Debug, Deserialize)]
struct AddTagRequest {
    tag: String,
}

#[derive(Debug, Deserialize)]
struct SearchParams {
    q: String,
}

impl From<Repository> for RepoResponse {
    fn from(r: Repository) -> Self {
        Self {
            id: r.id,
            url: r.url,
            owner: r.owner,
            name: r.name,
            description: r.description,
            language: r.language,
            license: r.license,
            stars: r.stars,
            tags: r.tags,
            source_type: r.source_type,
            collected_at: r.collected_at,
        }
    }
}

// ── Helpers ───────────────────────────────────────────────────────────

/// Parse a GitHub URL into (owner, name).
fn parse_github_url(input: &str) -> Result<(String, String), String> {
    let cleaned = input.trim().trim_end_matches('/').trim_end_matches(".git");

    if cleaned.contains("github.com") {
        let parts: Vec<&str> = cleaned.split("github.com/").collect();
        if parts.len() < 2 {
            return Err(format!("Could not extract owner/name from URL: {input}"));
        }
        let path_parts: Vec<&str> = parts[1].split('/').filter(|s| !s.is_empty()).collect();
        if path_parts.len() < 2 {
            return Err(format!("URL missing owner or name segment: {input}"));
        }
        return Ok((path_parts[0].to_string(), path_parts[1].to_string()));
    }

    let parts: Vec<&str> = cleaned.split('/').filter(|s| !s.is_empty()).collect();
    if parts.len() == 2 {
        return Ok((parts[0].to_string(), parts[1].to_string()));
    }

    Err(format!(
        "Unrecognized format. Expected 'owner/name' or GitHub URL, got: {input}"
    ))
}

fn encode_cursor(id: u64) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode(id.to_string())
}

fn decode_cursor(cursor: Option<&str>) -> Option<u64> {
    use base64::Engine as _;
    cursor.and_then(|c| {
        base64::engine::general_purpose::STANDARD
            .decode(c)
            .ok()
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .and_then(|s| s.parse().ok())
    })
}

fn require_repo_store(
    state: &AppState,
) -> Result<&std::sync::Arc<super::db::RepoStore>, (StatusCode, String)> {
    state.repo_store.as_ref().ok_or((
        StatusCode::SERVICE_UNAVAILABLE,
        "Repo catalog is not configured".into(),
    ))
}

// ── Handlers ──────────────────────────────────────────────────────────

/// GET /v1/repos — list repos with optional filters
async fn list_repos(
    State(state): State<AppState>,
    Query(params): Query<ListParams>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let store = require_repo_store(&state)?;

    let mut repos = store
        .list(params.q.as_deref(), params.language.as_deref(), params.limit + 1)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    // Apply cursor-based pagination (filter out IDs >= cursor)
    if let Some(after_id) = decode_cursor(params.cursor.as_deref()) {
        repos.retain(|r| r.id < after_id);
    }

    let has_more = repos.len() > params.limit;
    repos.truncate(params.limit);

    let next_cursor = if has_more {
        repos.last().map(|r| encode_cursor(r.id))
    } else {
        None
    };

    let response = RepoListResponse {
        repos: repos.into_iter().map(RepoResponse::from).collect(),
        next_cursor,
        has_more,
    };

    Ok(Json(response))
}

/// GET /v1/repos/{id} — get a single repo
async fn get_repo(
    State(state): State<AppState>,
    Path(id): Path<u64>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let store = require_repo_store(&state)?;

    let repo = store
        .get(id)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .ok_or((StatusCode::NOT_FOUND, format!("Repo {id} not found")))?;

    Ok(Json(RepoResponse::from(repo)))
}

/// POST /v1/repos — add a repo (by URL or owner/name)
async fn add_repo(
    State(state): State<AppState>,
    Json(req): Json<AddRepoRequest>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let store = require_repo_store(&state)?;

    let (owner, name, url) = if let Some(ref url) = req.url {
        let (o, n) = parse_github_url(url).map_err(|e| (StatusCode::BAD_REQUEST, e))?;
        let normalized_url = format!("https://github.com/{o}/{n}");
        (o, n, normalized_url)
    } else if let (Some(ref owner), Some(ref name)) = (&req.owner, &req.name) {
        let url = format!("https://github.com/{owner}/{name}");
        (owner.clone(), name.clone(), url)
    } else {
        return Err((
            StatusCode::BAD_REQUEST,
            "Provide either 'url' or both 'owner' and 'name'".into(),
        ));
    };

    let now = chrono::Utc::now().to_rfc3339();
    let repo = Repository {
        id: 0,
        url,
        owner,
        name,
        description: req.description,
        language: req.language,
        license: None,
        stars: None,
        size_kb: None,
        is_fork: false,
        is_archived: false,
        source_type: "MANUAL".to_string(),
        source_ref: None,
        tags: req.tags,
        notes: req.notes,
        collected_at: now,
        last_reviewed: None,
    };

    let id = store
        .add(&repo)
        .map_err(|e| (StatusCode::CONFLICT, e.to_string()))?;

    let saved = store
        .get(id)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .ok_or((
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to read back saved repo".into(),
        ))?;

    Ok((StatusCode::CREATED, Json(RepoResponse::from(saved))))
}

/// DELETE /v1/repos/{id} — remove a repo
async fn delete_repo(
    State(state): State<AppState>,
    Path(id): Path<u64>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let store = require_repo_store(&state)?;

    let deleted = store
        .delete(id)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    if deleted {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err((StatusCode::NOT_FOUND, format!("Repo {id} not found")))
    }
}

/// POST /v1/repos/{id}/tags — add a tag
async fn add_tag(
    State(state): State<AppState>,
    Path(id): Path<u64>,
    Json(req): Json<AddTagRequest>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let store = require_repo_store(&state)?;

    store
        .add_tag(id, &req.tag)
        .map_err(|e| (StatusCode::NOT_FOUND, e.to_string()))?;

    let repo = store
        .get(id)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .ok_or((StatusCode::NOT_FOUND, format!("Repo {id} not found")))?;

    Ok(Json(RepoResponse::from(repo)))
}

/// DELETE /v1/repos/{id}/tags/{tag} — remove a tag
async fn remove_tag(
    State(state): State<AppState>,
    Path((id, tag)): Path<(u64, String)>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let store = require_repo_store(&state)?;

    store
        .remove_tag(id, &tag)
        .map_err(|e| (StatusCode::NOT_FOUND, e.to_string()))?;

    let repo = store
        .get(id)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .ok_or((StatusCode::NOT_FOUND, format!("Repo {id} not found")))?;

    Ok(Json(RepoResponse::from(repo)))
}

/// GET /v1/repos/search?q= — search repos
async fn search_repos(
    State(state): State<AppState>,
    Query(params): Query<SearchParams>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let store = require_repo_store(&state)?;

    let results = store
        .search(&params.q)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let repos: Vec<RepoResponse> = results.into_iter().map(RepoResponse::from).collect();
    Ok(Json(repos))
}

/// GET /v1/repos/stats — database stats
async fn repo_stats(
    State(state): State<AppState>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let store = require_repo_store(&state)?;

    let stats = store
        .stats()
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    Ok(Json(stats))
}
