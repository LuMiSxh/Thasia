use crate::{PackagerError, Result};
use std::path::Path;
use tempfile::{TempDir, TempPath};

pub(crate) async fn staging_file(directory: &Path) -> Result<TempPath> {
    let directory = directory.to_path_buf();
    tokio::task::spawn_blocking(move || {
        tempfile::Builder::new()
            .prefix(".thasia-")
            .tempfile_in(directory)
            .map(tempfile::NamedTempFile::into_temp_path)
    })
    .await?
    .map_err(PackagerError::Io)
}

pub(crate) async fn staging_dir(directory: &Path) -> Result<TempDir> {
    let directory = directory.to_path_buf();
    tokio::task::spawn_blocking(move || {
        tempfile::Builder::new()
            .prefix(".thasia-")
            .tempdir_in(directory)
    })
    .await?
    .map_err(PackagerError::Io)
}

pub(crate) async fn commit(staged: &Path, destination: &Path) -> Result<()> {
    if !tokio::fs::try_exists(destination).await? {
        return tokio::fs::rename(staged, destination)
            .await
            .map_err(|source| PackagerError::Commit {
                destination: destination.to_path_buf(),
                source,
            });
    }

    tracing::info!(path = %destination.display(), "replacing existing output");
    let parent = destination
        .parent()
        .ok_or_else(|| PackagerError::InvalidDestination(destination.to_path_buf()))?;
    let backup = staging_file(parent).await?;
    let backup_path = backup.to_path_buf();
    tokio::fs::remove_file(&backup_path).await?;

    tokio::fs::rename(destination, &backup_path)
        .await
        .map_err(|source| PackagerError::Commit {
            destination: destination.to_path_buf(),
            source,
        })?;

    if let Err(source) = tokio::fs::rename(staged, destination).await {
        if let Err(rollback_error) = tokio::fs::rename(&backup_path, destination).await {
            return Err(PackagerError::Rollback {
                destination: destination.to_path_buf(),
                source: rollback_error,
            });
        }
        return Err(PackagerError::Commit {
            destination: destination.to_path_buf(),
            source,
        });
    }

    if let Err(error) = remove_path(&backup_path).await {
        tracing::warn!(path = %backup_path.display(), %error, "could not remove package backup");
    }
    Ok(())
}

async fn remove_path(path: &Path) -> std::io::Result<()> {
    let metadata = tokio::fs::symlink_metadata(path).await?;
    if metadata.is_dir() {
        tokio::fs::remove_dir_all(path).await
    } else {
        tokio::fs::remove_file(path).await
    }
}
