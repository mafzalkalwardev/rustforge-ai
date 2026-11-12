//! Cron based scheduler for automated social publishing.

use std::sync::Arc;

use tokio_cron_scheduler::{Job, JobScheduler};

use crate::db::memory;
use crate::error::AppError;
use crate::state::SharedState;
use crate::tools::social_post::{Platform, SocialPostTool};

/// Start the scheduler that publishes due social posts.
pub async fn spawn(state: SharedState, cron: &str) -> Result<JobScheduler, AppError> {
    let scheduler = JobScheduler::new()
        .await
        .map_err(|err| AppError::Internal(format!("failed to create the scheduler: {err}")))?;

    let job = Job::new_async(cron, move |_uuid, _lock| {
        let state = Arc::clone(&state);
        Box::pin(async move {
            match publish_due_posts(&state).await {
                Ok(count) if count > 0 => tracing::info!(count, "published scheduled posts"),
                Ok(_) => {}
                Err(err) => tracing::error!(error = %err, "failed to publish scheduled posts"),
            }
        })
    })
    .map_err(|err| AppError::Internal(format!("invalid cron expression '{cron}': {err}")))?;

    scheduler.add(job).await.map_err(|err| {
        AppError::Internal(format!("failed to register the scheduler job: {err}"))
    })?;

    scheduler
        .start()
        .await
        .map_err(|err| AppError::Internal(format!("failed to start the scheduler: {err}")))?;

    tracing::info!(cron = %cron, "scheduler started");
    Ok(scheduler)
}

/// Publish every post that is due and update its state.
pub async fn publish_due_posts(state: &SharedState) -> Result<usize, AppError> {
    let now = memory::now_ms();
    let posts = memory::due_posts(&state.pool, now).await?;
    if posts.is_empty() {
        return Ok(0);
    }

    let tool = SocialPostTool::new(
        state.http.clone(),
        state.pool.clone(),
        state.config.telegram.clone(),
        state.config.x_bearer_token.clone(),
        state.config.linkedin.clone(),
    );

    let mut published = 0usize;
    for post in posts {
        let Some(platform) = Platform::parse(&post.platform) else {
            tracing::error!(id = post.id, platform = %post.platform, "scheduled post has an unknown platform");
            memory::mark_post_failed(&state.pool, post.id, "unknown platform").await?;
            continue;
        };

        match tool.publish(platform, &post.content).await {
            Ok(result) => {
                tracing::info!(
                    id = post.id,
                    platform = platform.as_str(),
                    "scheduled post published"
                );
                memory::mark_post_published(&state.pool, post.id).await?;
                published += 1;
                let _ = result;
            }
            Err(err) => {
                tracing::error!(id = post.id, platform = platform.as_str(), error = %err, "failed to publish scheduled post");
                memory::mark_post_failed(&state.pool, post.id, &err.to_string()).await?;
            }
        }
    }

    Ok(published)
}
