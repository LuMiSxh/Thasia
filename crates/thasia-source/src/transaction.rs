use crate::{Result, SourceError};
use std::path::{Path, PathBuf};

pub(crate) async fn staging_dir(parent: &Path, prefix: &str) -> Result<tempfile::TempDir> {
    let parent = parent.to_path_buf();
    let prefix = prefix.to_string();
    tokio::task::spawn_blocking(move || {
        tempfile::Builder::new()
            .prefix(&prefix)
            .tempdir_in(parent)
            .map_err(SourceError::Io)
    })
    .await?
}

pub(crate) async fn replace_directory(
    staged: &Path,
    destination: &Path,
    backup_prefix: &str,
    operation: &str,
) -> Result<()> {
    let previous_exists = tokio::fs::try_exists(destination).await?;
    let backup = if previous_exists {
        let parent = destination
            .parent()
            .ok_or_else(|| SourceError::suwayomi(format!("Invalid {operation} destination")))?;
        let placeholder = staging_dir(parent, backup_prefix).await?;
        let backup = placeholder.keep();
        tokio::fs::remove_dir(&backup).await?;
        tokio::fs::rename(destination, &backup).await?;
        Some(backup)
    } else {
        None
    };

    if let Err(error) = tokio::fs::rename(staged, destination).await {
        if let Some(backup) = &backup
            && let Err(rollback_error) = tokio::fs::rename(backup, destination).await
        {
            return Err(SourceError::suwayomi(format!(
                "{operation} failed ({error}); restoring the previous data also failed: {rollback_error}"
            )));
        }
        return Err(error.into());
    }

    if let Some(backup) = backup
        && let Err(error) = remove_directory(backup.clone()).await
    {
        tracing::warn!(path = %backup.display(), %error, "could not remove transaction backup");
    }
    Ok(())
}

async fn remove_directory(path: PathBuf) -> std::io::Result<()> {
    tokio::fs::remove_dir_all(path).await
}
