//! Publishing from this PC. Tokens stay in the local database.

use anyhow::{anyhow, Result};
use base64::Engine;
use serde_json::{json, Value};

use crate::store::Connectors;

pub async fn test(
    http: &reqwest::Client,
    connectors: &Connectors,
    platform: &str,
) -> Result<String> {
    match platform {
        "github" => github_user(http, connectors).await,
        "x" | "twitter" => x_me(http, connectors).await,
        "linkedin" => linkedin_me(http, connectors).await,
        "hashnode" => hashnode_me(http, connectors).await,
        "devto" => devto_me(http, connectors).await,
        "reddit" => reddit_me(http, connectors).await,
        "telegram" => telegram_me(http, connectors).await,
        "discord" => {
            if connectors.discord_webhook.is_empty() {
                return Err(anyhow!("add a Discord webhook first"));
            }
            Ok("Webhook is saved. A test message is not sent.".into())
        }
        "mastodon" => mastodon_me(http, connectors).await,
        other => Err(anyhow!("unknown connector {other}")),
    }
}

pub async fn publish(
    http: &reqwest::Client,
    connectors: &Connectors,
    platform: &str,
    title: &str,
    body: &str,
    path: &str,
) -> Result<String> {
    match platform {
        "github" => github_publish(http, connectors, title, body, path).await,
        "x" | "twitter" => x_post(http, connectors, body).await,
        "linkedin" => linkedin_post(http, connectors, body).await,
        "hashnode" => hashnode_post(http, connectors, title, body).await,
        "devto" => devto_post(http, connectors, title, body).await,
        "reddit" => reddit_post(http, connectors, title, body).await,
        "telegram" => telegram_post(http, connectors, body).await,
        "discord" => discord_post(http, connectors, body).await,
        "mastodon" => mastodon_post(http, connectors, body).await,
        other => Err(anyhow!("unknown connector {other}")),
    }
}

async fn github_user(http: &reqwest::Client, connectors: &Connectors) -> Result<String> {
    let token = need(&connectors.github_token, "GitHub token")?;
    let value = github(http, token, reqwest::Method::GET, "/user", None).await?;
    let login = value["login"].as_str().unwrap_or("account");
    Ok(format!("GitHub connected as {login}"))
}

async fn github_publish(
    http: &reqwest::Client,
    connectors: &Connectors,
    title: &str,
    body: &str,
    path: &str,
) -> Result<String> {
    let token = need(&connectors.github_token, "GitHub token")?;
    let repo = need(&connectors.github_repo, "GitHub repo owner/name")?;
    if !path.trim().is_empty() {
        let encoded = path.trim().trim_start_matches('/');
        let existing = github(
            http,
            token,
            reqwest::Method::GET,
            &format!("/repos/{repo}/contents/{encoded}"),
            None,
        )
        .await
        .ok();
        let sha = existing.as_ref().and_then(|value| value["sha"].as_str());
        let mut payload = json!({
            "message": if title.is_empty() { format!("Update {encoded}") } else { title.to_string() },
            "content": base64::engine::general_purpose::STANDARD.encode(body.as_bytes()),
        });
        if let Some(sha) = sha {
            payload["sha"] = json!(sha);
        }
        github(
            http,
            token,
            reqwest::Method::PUT,
            &format!("/repos/{repo}/contents/{encoded}"),
            Some(payload),
        )
        .await?;
        return Ok(format!("Updated {repo}/{encoded}"));
    }
    let issue = github(
        http,
        token,
        reqwest::Method::POST,
        &format!("/repos/{repo}/issues"),
        Some(json!({
            "title": if title.is_empty() { "Note from RustForge" } else { title },
            "body": body,
        })),
    )
    .await?;
    Ok(format!(
        "Opened issue {}",
        issue["html_url"].as_str().unwrap_or("on GitHub")
    ))
}

async fn github(
    http: &reqwest::Client,
    token: &str,
    method: reqwest::Method,
    path: &str,
    body: Option<Value>,
) -> Result<Value> {
    let mut request = http
        .request(method, format!("https://api.github.com{path}"))
        .header("Authorization", format!("Bearer {token}"))
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", "rustforge-app")
        .header("X-GitHub-Api-Version", "2022-11-28");
    if let Some(body) = body {
        request = request.json(&body);
    }
    read_json(request).await
}

async fn x_me(http: &reqwest::Client, connectors: &Connectors) -> Result<String> {
    let token = need(&connectors.x_token, "X user token")?;
    let value = read_json(
        http.get("https://api.x.com/2/users/me")
            .header("Authorization", format!("Bearer {token}")),
    )
    .await?;
    Ok(format!(
        "X connected as @{}",
        value["data"]["username"].as_str().unwrap_or("user")
    ))
}

async fn x_post(http: &reqwest::Client, connectors: &Connectors, body: &str) -> Result<String> {
    let token = need(&connectors.x_token, "X user token")?;
    let value = read_json(
        http.post("https://api.x.com/2/tweets")
            .header("Authorization", format!("Bearer {token}"))
            .json(&json!({ "text": body })),
    )
    .await?;
    Ok(format!(
        "Posted to X ({})",
        value["data"]["id"].as_str().unwrap_or("ok")
    ))
}

async fn linkedin_me(http: &reqwest::Client, connectors: &Connectors) -> Result<String> {
    let token = need(&connectors.linkedin_token, "LinkedIn token")?;
    let _author = need(&connectors.linkedin_author, "LinkedIn author URN")?;
    let value = read_json(
        http.get("https://api.linkedin.com/v2/userinfo")
            .header("Authorization", format!("Bearer {token}")),
    )
    .await?;
    Ok(format!(
        "LinkedIn connected as {}",
        value["name"].as_str().unwrap_or("the saved account")
    ))
}

async fn linkedin_post(
    http: &reqwest::Client,
    connectors: &Connectors,
    body: &str,
) -> Result<String> {
    let token = need(&connectors.linkedin_token, "LinkedIn token")?;
    let author = need(&connectors.linkedin_author, "LinkedIn author URN")?;
    read_json(
        http.post("https://api.linkedin.com/rest/posts")
            .header("Authorization", format!("Bearer {token}"))
            .header("LinkedIn-Version", "202401")
            .header("X-Restli-Protocol-Version", "2.0.0")
            .json(&json!({
                "author": author,
                "commentary": body,
                "visibility": "PUBLIC",
                "distribution": {
                    "feedDistribution": "MAIN_FEED",
                    "targetEntities": [],
                    "thirdPartyDistributionChannels": []
                },
                "lifecycleState": "PUBLISHED",
                "isReshareDisabledByAuthor": false
            })),
    )
    .await?;
    Ok("Posted to LinkedIn".into())
}

async fn hashnode_me(http: &reqwest::Client, connectors: &Connectors) -> Result<String> {
    let token = need(&connectors.hashnode_token, "Hashnode token")?;
    let value = read_json(
        http.post("https://gql.hashnode.com")
            .header("Authorization", token)
            .json(&json!({ "query": "query { me { username } }" })),
    )
    .await?;
    Ok(format!(
        "Hashnode connected as {}",
        value["data"]["me"]["username"]
            .as_str()
            .unwrap_or("the saved account")
    ))
}

async fn hashnode_post(
    http: &reqwest::Client,
    connectors: &Connectors,
    title: &str,
    body: &str,
) -> Result<String> {
    let token = need(&connectors.hashnode_token, "Hashnode token")?;
    let publication = need(&connectors.hashnode_publication, "Hashnode publication id")?;
    let value = read_json(
        http.post("https://gql.hashnode.com")
            .header("Authorization", token)
            .json(&json!({
                "query": "mutation Publish($input: PublishPostInput!) { publishPost(input: $input) { post { url } } }",
                "variables": {
                    "input": {
                        "title": if title.is_empty() { "Note" } else { title },
                        "contentMarkdown": body,
                        "publicationId": publication
                    }
                }
            })),
    )
    .await?;
    Ok(format!(
        "Published on Hashnode: {}",
        value["data"]["publishPost"]["post"]["url"]
            .as_str()
            .unwrap_or("ok")
    ))
}

async fn devto_me(http: &reqwest::Client, connectors: &Connectors) -> Result<String> {
    let key = need(&connectors.devto_key, "Dev.to API key")?;
    let value = read_json(
        http.get("https://dev.to/api/users/me")
            .header("api-key", key),
    )
    .await?;
    Ok(format!(
        "Dev.to connected as {}",
        value["username"].as_str().unwrap_or("the saved account")
    ))
}

async fn devto_post(
    http: &reqwest::Client,
    connectors: &Connectors,
    title: &str,
    body: &str,
) -> Result<String> {
    let key = need(&connectors.devto_key, "Dev.to API key")?;
    let value = read_json(
        http.post("https://dev.to/api/articles")
            .header("api-key", key)
            .json(&json!({
                "article": {
                    "title": if title.is_empty() { "Note" } else { title },
                    "body_markdown": body,
                    "published": true
                }
            })),
    )
    .await?;
    Ok(format!(
        "Published on Dev.to: {}",
        value["url"].as_str().unwrap_or("ok")
    ))
}

async fn reddit_token(http: &reqwest::Client, connectors: &Connectors) -> Result<String> {
    let id = need(&connectors.reddit_client_id, "Reddit client id")?;
    let secret = need(&connectors.reddit_client_secret, "Reddit secret")?;
    let username = need(&connectors.reddit_username, "Reddit username")?;
    let password = need(&connectors.reddit_password, "Reddit password")?;
    let basic = base64::engine::general_purpose::STANDARD.encode(format!("{id}:{secret}"));
    let value = read_json(
        http.post("https://www.reddit.com/api/v1/access_token")
            .header("Authorization", format!("Basic {basic}"))
            .header("User-Agent", "rustforge-app/0.1")
            .form(&[
                ("grant_type", "password"),
                ("username", username),
                ("password", password),
            ]),
    )
    .await?;
    value["access_token"]
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| anyhow!("Reddit did not return a token"))
}

async fn reddit_me(http: &reqwest::Client, connectors: &Connectors) -> Result<String> {
    let token = reddit_token(http, connectors).await?;
    let value = read_json(
        http.get("https://oauth.reddit.com/api/v1/me")
            .header("Authorization", format!("Bearer {token}"))
            .header("User-Agent", "rustforge-app/0.1"),
    )
    .await?;
    Ok(format!(
        "Reddit connected as u/{}",
        value["name"].as_str().unwrap_or("user")
    ))
}

async fn reddit_post(
    http: &reqwest::Client,
    connectors: &Connectors,
    title: &str,
    body: &str,
) -> Result<String> {
    let token = reddit_token(http, connectors).await?;
    let subreddit = "test";
    let (subreddit, text) = split_subreddit(body, subreddit);
    read_json(
        http.post("https://oauth.reddit.com/api/submit")
            .header("Authorization", format!("Bearer {token}"))
            .header("User-Agent", "rustforge-app/0.1")
            .form(&[
                ("sr", subreddit),
                ("kind", "self"),
                ("title", if title.is_empty() { "Note" } else { title }),
                ("text", text),
                ("resubmit", "true"),
            ]),
    )
    .await?;
    Ok(format!("Submitted to r/{subreddit}"))
}

fn split_subreddit<'a>(body: &'a str, default: &'a str) -> (&'a str, &'a str) {
    let Some(rest) = body.strip_prefix("r/") else {
        return (default, body);
    };
    let mut parts = rest.splitn(2, char::is_whitespace);
    let name = parts.next().unwrap_or(default).trim();
    let text = parts.next().unwrap_or("").trim();
    if name.is_empty() {
        (default, body)
    } else {
        (name, text)
    }
}

async fn telegram_me(http: &reqwest::Client, connectors: &Connectors) -> Result<String> {
    let token = need(&connectors.telegram_token, "Telegram bot token")?;
    let _chat = need(&connectors.telegram_chat, "Telegram chat id")?;
    let value = read_json(http.get(format!("https://api.telegram.org/bot{token}/getMe"))).await?;
    Ok(format!(
        "Telegram bot @{}",
        value["result"]["username"].as_str().unwrap_or("bot")
    ))
}

async fn telegram_post(
    http: &reqwest::Client,
    connectors: &Connectors,
    body: &str,
) -> Result<String> {
    let token = need(&connectors.telegram_token, "Telegram bot token")?;
    let chat = need(&connectors.telegram_chat, "Telegram chat id")?;
    read_json(
        http.post(format!("https://api.telegram.org/bot{token}/sendMessage"))
            .json(&json!({ "chat_id": chat, "text": body })),
    )
    .await?;
    Ok("Sent on Telegram".into())
}

async fn discord_post(
    http: &reqwest::Client,
    connectors: &Connectors,
    body: &str,
) -> Result<String> {
    let hook = need(&connectors.discord_webhook, "Discord webhook")?;
    let response = http
        .post(hook)
        .json(&json!({ "content": body }))
        .send()
        .await?;
    if !response.status().is_success() {
        return Err(anyhow!("Discord returned {}", response.status()));
    }
    Ok("Sent to Discord".into())
}

async fn mastodon_me(http: &reqwest::Client, connectors: &Connectors) -> Result<String> {
    let instance = instance_url(&connectors.mastodon_instance)?;
    let token = need(&connectors.mastodon_token, "Mastodon token")?;
    let value = read_json(
        http.get(format!("{instance}/api/v1/accounts/verify_credentials"))
            .header("Authorization", format!("Bearer {token}")),
    )
    .await?;
    Ok(format!(
        "Mastodon connected as @{}",
        value["username"].as_str().unwrap_or("user")
    ))
}

async fn mastodon_post(
    http: &reqwest::Client,
    connectors: &Connectors,
    body: &str,
) -> Result<String> {
    let instance = instance_url(&connectors.mastodon_instance)?;
    let token = need(&connectors.mastodon_token, "Mastodon token")?;
    let value = read_json(
        http.post(format!("{instance}/api/v1/statuses"))
            .header("Authorization", format!("Bearer {token}"))
            .json(&json!({ "status": body })),
    )
    .await?;
    Ok(format!(
        "Posted on Mastodon: {}",
        value["url"].as_str().unwrap_or("ok")
    ))
}

fn instance_url(raw: &str) -> Result<String> {
    let raw = need(raw, "Mastodon instance")?.trim_end_matches('/');
    if raw.starts_with("https://") {
        Ok(raw.to_string())
    } else {
        Ok(format!("https://{raw}"))
    }
}

fn need<'a>(value: &'a str, label: &str) -> Result<&'a str> {
    let value = value.trim();
    if value.is_empty() {
        Err(anyhow!("{label} is not saved in Connectors"))
    } else {
        Ok(value)
    }
}

async fn read_json(request: reqwest::RequestBuilder) -> Result<Value> {
    let response = request.send().await?;
    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(anyhow!("{}: {}", status, trim(&text)));
    }
    if text.trim().is_empty() {
        return Ok(json!({ "ok": true }));
    }
    Ok(serde_json::from_str(&text).unwrap_or_else(|_| json!({ "raw": trim(&text) })))
}

fn trim(text: &str) -> String {
    text.chars().take(240).collect()
}
