//! `github_ops` tool: read issues, create branches, push commits and open PRs.

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::error::AppError;
use crate::tools::Tool;

/// Operations on GitHub repositories.
pub struct GitHubOpsTool {
    http: reqwest::Client,
    token: Option<String>,
    default_repo: Option<String>,
}

impl GitHubOpsTool {
    /// Create the tool from the server configuration.
    pub fn new(http: reqwest::Client, token: Option<String>, default_repo: Option<String>) -> Self {
        Self {
            http,
            token,
            default_repo,
        }
    }

    fn request(&self, method: reqwest::Method, url: &str) -> reqwest::RequestBuilder {
        let builder = self
            .http
            .request(method, url)
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28");
        match &self.token {
            Some(token) => builder.bearer_auth(token),
            None => builder,
        }
    }

    /// Accept either a commit SHA or a branch name.
    async fn resolve_sha(&self, repo: &str, from: &str) -> Result<String, AppError> {
        let from = from.trim();
        if from.len() == 40 && from.chars().all(|char| char.is_ascii_hexdigit()) {
            return Ok(from.to_string());
        }
        let url = format!("https://api.github.com/repos/{repo}/commits/{from}");
        let response = self.request(reqwest::Method::GET, &url).send().await?;
        let status = response.status();
        let body: Value = response.json().await?;
        if !status.is_success() {
            return Err(AppError::Tool(format!(
                "github returned {status} resolving '{from}': {body}"
            )));
        }
        body.get("sha")
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| AppError::Tool(format!("github did not return a sha for '{from}'")))
    }

    fn resolve_repo(&self, arguments: &Value) -> Result<String, AppError> {
        arguments
            .get("repo")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
            .or_else(|| self.default_repo.clone())
            .ok_or_else(|| {
                AppError::Tool("github_ops requires a 'repo' argument (owner/name)".to_string())
            })
    }

    async fn list_issues(&self, repo: &str, state: &str, limit: u32) -> Result<Value, AppError> {
        let url =
            format!("https://api.github.com/repos/{repo}/issues?state={state}&per_page={limit}");
        let response = self.request(reqwest::Method::GET, &url).send().await?;
        let status = response.status();
        let body: Value = response.json().await?;
        if !status.is_success() {
            return Err(AppError::Tool(format!(
                "github returned {status}: {}",
                body
            )));
        }
        let items = body
            .as_array()
            .map(|list| {
                list.iter()
                    .map(|issue| {
                        json!({
                            "number": issue.get("number").cloned().unwrap_or(Value::Null),
                            "title": issue.get("title").and_then(Value::as_str).unwrap_or_default(),
                            "state": issue.get("state").and_then(Value::as_str).unwrap_or_default(),
                            "url": issue.get("html_url").and_then(Value::as_str).unwrap_or_default(),
                            "pull_request": issue.get("pull_request").is_some(),
                        })
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        Ok(json!({ "repo": repo, "count": items.len(), "issues": items }))
    }

    async fn list_repos(&self) -> Result<Value, AppError> {
        let response = self
            .request(
                reqwest::Method::GET,
                "https://api.github.com/user/repos?per_page=50&sort=pushed",
            )
            .send()
            .await?;
        let status = response.status();
        let body: Value = response.json().await?;
        if !status.is_success() {
            return Err(AppError::Tool(format!(
                "github returned {status}: {}",
                body
            )));
        }
        let items = body
            .as_array()
            .map(|list| {
                list.iter()
                    .map(|repo| {
                        json!({
                            "full_name": repo.get("full_name").and_then(Value::as_str).unwrap_or_default(),
                            "private": repo.get("private").cloned().unwrap_or(Value::Null),
                            "default_branch": repo.get("default_branch").and_then(Value::as_str).unwrap_or_default(),
                            "url": repo.get("html_url").and_then(Value::as_str).unwrap_or_default(),
                        })
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        Ok(json!({ "count": items.len(), "repos": items }))
    }

    async fn create_branch(&self, repo: &str, branch: &str, from: &str) -> Result<Value, AppError> {
        let sha = self.resolve_sha(repo, from).await?;
        let payload = json!({ "ref": format!("refs/heads/{branch}"), "sha": sha });
        let url = format!("https://api.github.com/repos/{repo}/git/refs");
        let response = self
            .request(reqwest::Method::POST, &url)
            .json(&payload)
            .send()
            .await?;
        let status = response.status();
        let body: Value = response.json().await?;
        if !status.is_success() {
            return Err(AppError::Tool(format!(
                "github returned {status}: {}",
                body
            )));
        }
        Ok(
            json!({ "repo": repo, "branch": branch, "ref": body.get("ref").cloned().unwrap_or(Value::Null) }),
        )
    }

    async fn create_commit(
        &self,
        repo: &str,
        message: &str,
        path: &str,
        content: &str,
        branch: &str,
    ) -> Result<Value, AppError> {
        // 1. resolve the head commit of the branch
        let ref_url = format!("https://api.github.com/repos/{repo}/git/ref/heads/{branch}");
        let ref_response = self.request(reqwest::Method::GET, &ref_url).send().await?;
        let ref_status = ref_response.status();
        let ref_body: Value = ref_response.json().await?;
        if !ref_status.is_success() {
            return Err(AppError::Tool(format!(
                "github returned {ref_status}: {}",
                ref_body
            )));
        }
        let base_sha = ref_body
            .get("object")
            .and_then(|object| object.get("sha"))
            .and_then(Value::as_str)
            .ok_or_else(|| {
                AppError::Tool("could not resolve the head commit of the branch".to_string())
            })?
            .to_string();

        // 2. create a blob with the new file content
        let blob_payload = json!({ "content": content, "encoding": "utf-8" });
        let blob_response = self
            .request(
                reqwest::Method::POST,
                &format!("https://api.github.com/repos/{repo}/git/blobs"),
            )
            .json(&blob_payload)
            .send()
            .await?;
        let blob_status = blob_response.status();
        let blob_body: Value = blob_response.json().await?;
        if !blob_status.is_success() {
            return Err(AppError::Tool(format!(
                "github returned {blob_status}: {}",
                blob_body
            )));
        }
        let blob_sha = blob_body
            .get("sha")
            .and_then(Value::as_str)
            .ok_or_else(|| AppError::Tool("github did not return a blob sha".to_string()))?
            .to_string();

        // The tree API wants the tree SHA of the parent commit, not the commit SHA.
        let commit_meta_response = self
            .request(
                reqwest::Method::GET,
                &format!("https://api.github.com/repos/{repo}/git/commits/{base_sha}"),
            )
            .send()
            .await?;
        let commit_meta_status = commit_meta_response.status();
        let commit_meta: Value = commit_meta_response.json().await?;
        if !commit_meta_status.is_success() {
            return Err(AppError::Tool(format!(
                "github returned {commit_meta_status}: {commit_meta}"
            )));
        }
        let base_tree = commit_meta
            .get("tree")
            .and_then(|tree| tree.get("sha"))
            .and_then(Value::as_str)
            .ok_or_else(|| AppError::Tool("github did not return the base tree sha".to_string()))?
            .to_string();

        // 3. create a tree pointing at the new blob
        let tree_payload = json!({
            "base_tree": base_tree,
            "tree": [{ "path": path, "mode": "100644", "type": "blob", "sha": blob_sha }]
        });
        let tree_response = self
            .request(
                reqwest::Method::POST,
                &format!("https://api.github.com/repos/{repo}/git/trees"),
            )
            .json(&tree_payload)
            .send()
            .await?;
        let tree_status = tree_response.status();
        let tree_body: Value = tree_response.json().await?;
        if !tree_status.is_success() {
            return Err(AppError::Tool(format!(
                "github returned {tree_status}: {}",
                tree_body
            )));
        }
        let tree_sha = tree_body
            .get("sha")
            .and_then(Value::as_str)
            .ok_or_else(|| AppError::Tool("github did not return a tree sha".to_string()))?
            .to_string();

        // 4. commit the tree
        let commit_payload = json!({
            "message": message,
            "tree": tree_sha,
            "parents": [base_sha]
        });
        let commit_response = self
            .request(
                reqwest::Method::POST,
                &format!("https://api.github.com/repos/{repo}/git/commits"),
            )
            .json(&commit_payload)
            .send()
            .await?;
        let commit_status = commit_response.status();
        let commit_body: Value = commit_response.json().await?;
        if !commit_status.is_success() {
            return Err(AppError::Tool(format!(
                "github returned {commit_status}: {}",
                commit_body
            )));
        }
        let commit_sha = commit_body
            .get("sha")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();

        // 5. move the branch pointer to the new commit
        let update_payload = json!({ "sha": commit_sha, "force": false });
        let update_response = self
            .request(
                reqwest::Method::PATCH,
                &format!("https://api.github.com/repos/{repo}/git/refs/heads/{branch}"),
            )
            .json(&update_payload)
            .send()
            .await?;
        let update_status = update_response.status();
        if !update_status.is_success() {
            let body = update_response.text().await.unwrap_or_default();
            return Err(AppError::Tool(format!(
                "github returned {update_status}: {body}"
            )));
        }

        Ok(json!({
            "repo": repo,
            "branch": branch,
            "path": path,
            "commit": commit_sha,
        }))
    }

    async fn create_pull_request(
        &self,
        repo: &str,
        title: &str,
        head: &str,
        base: &str,
        body: &str,
    ) -> Result<Value, AppError> {
        let payload = json!({ "title": title, "head": head, "base": base, "body": body });
        let response = self
            .request(
                reqwest::Method::POST,
                &format!("https://api.github.com/repos/{repo}/pulls"),
            )
            .json(&payload)
            .send()
            .await?;
        let status = response.status();
        let body: Value = response.json().await?;
        if !status.is_success() {
            return Err(AppError::Tool(format!(
                "github returned {status}: {}",
                body
            )));
        }
        Ok(json!({
            "repo": repo,
            "number": body.get("number").cloned().unwrap_or(Value::Null),
            "url": body.get("html_url").and_then(Value::as_str).unwrap_or_default(),
        }))
    }
}

#[async_trait]
impl Tool for GitHubOpsTool {
    fn name(&self) -> &'static str {
        "github_ops"
    }

    fn description(&self) -> &'static str {
        "Read issues, list repositories, create branches, push commits and open pull requests on GitHub."
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "action": {
                    "type": "string",
                    "enum": ["list_issues", "list_repos", "create_branch", "create_commit", "create_pull_request"],
                    "description": "The operation to perform."
                },
                "repo": {
                    "type": "string",
                    "description": "Repository in owner/name form."
                },
                "state": {
                    "type": "string",
                    "description": "Issue state filter: open, closed or all.",
                    "default": "open"
                },
                "limit": {
                    "type": "integer",
                    "description": "Maximum number of issues to list.",
                    "default": 10
                },
                "branch": {
                    "type": "string",
                    "description": "Branch name for create_branch / create_commit."
                },
                "from": {
                    "type": "string",
                    "description": "Commit SHA the new branch starts from."
                },
                "message": {
                    "type": "string",
                    "description": "Commit message."
                },
                "path": {
                    "type": "string",
                    "description": "File path inside the repository."
                },
                "content": {
                    "type": "string",
                    "description": "Full file content for create_commit."
                },
                "title": {
                    "type": "string",
                    "description": "Pull request title."
                },
                "head": {
                    "type": "string",
                    "description": "Pull request head branch."
                },
                "base": {
                    "type": "string",
                    "description": "Pull request base branch."
                }
            },
            "required": ["action"]
        })
    }

    fn is_configured(&self) -> bool {
        self.token.is_some()
    }

    async fn invoke(&self, arguments: Value) -> Result<Value, AppError> {
        let action = arguments
            .get("action")
            .and_then(Value::as_str)
            .map(str::trim)
            .ok_or_else(|| {
                AppError::Tool("github_ops requires an 'action' argument".to_string())
            })?;

        match action {
            "list_issues" => {
                let repo = self.resolve_repo(&arguments)?;
                let state = arguments
                    .get("state")
                    .and_then(Value::as_str)
                    .unwrap_or("open");
                let limit = arguments
                    .get("limit")
                    .and_then(Value::as_u64)
                    .unwrap_or(10)
                    .clamp(1, 100) as u32;
                self.list_issues(&repo, state, limit).await
            }
            "list_repos" => self.list_repos().await,
            "create_branch" => {
                let repo = self.resolve_repo(&arguments)?;
                let branch = require_str(&arguments, "branch")?;
                let from = require_str(&arguments, "from")?;
                self.create_branch(&repo, &branch, &from).await
            }
            "create_commit" => {
                let repo = self.resolve_repo(&arguments)?;
                let message = require_str(&arguments, "message")?;
                let path = require_str(&arguments, "path")?;
                let content = require_str(&arguments, "content")?;
                let branch = arguments
                    .get("branch")
                    .and_then(Value::as_str)
                    .unwrap_or("main")
                    .to_string();
                self.create_commit(&repo, &message, &path, &content, &branch)
                    .await
            }
            "create_pull_request" => {
                let repo = self.resolve_repo(&arguments)?;
                let title = require_str(&arguments, "title")?;
                let head = require_str(&arguments, "head")?;
                let base = arguments
                    .get("base")
                    .and_then(Value::as_str)
                    .unwrap_or("main")
                    .to_string();
                let body = arguments
                    .get("body")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                self.create_pull_request(&repo, &title, &head, &base, body)
                    .await
            }
            other => Err(AppError::Tool(format!(
                "unknown github_ops action '{other}'"
            ))),
        }
    }
}

/// Extract a required string argument.
fn require_str(arguments: &Value, key: &str) -> Result<String, AppError> {
    arguments
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .ok_or_else(|| AppError::Tool(format!("github_ops requires a non-empty '{key}' argument")))
}
