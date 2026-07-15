use crate::app_error::CommandResult;
use crate::conversion::run_tauri_conversion;
use crate::events::ConversionSummary;
use crate::state::{ConvState, ConvertOptions, PipelinePlan, VolumeEdit};
use std::sync::RwLock;
use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;

#[tauri::command]
#[specta::specta]
pub fn build_pipeline_plan(
    options: ConvertOptions,
    edits: Vec<VolumeEdit>,
) -> CommandResult<PipelinePlan> {
    Ok(crate::pipeline_plan::build(options, edits))
}

#[tauri::command]
#[specta::specta]
pub async fn convert(
    options: ConvertOptions,
    edits: Vec<VolumeEdit>,
    state: State<'_, RwLock<ConvState>>,
    app: AppHandle,
) -> CommandResult<ConversionSummary> {
    Ok(run_tauri_conversion(options, edits, state, app).await?)
}

#[tauri::command]
#[specta::specta]
pub async fn open_last_output(
    state: State<'_, RwLock<ConvState>>,
    app: AppHandle,
) -> CommandResult<()> {
    let path = state
        .read()?
        .last_output_dir
        .clone()
        .ok_or("No conversion output is available yet")?;
    if !tokio::fs::try_exists(&path).await? {
        return Err("The output folder no longer exists".into());
    }

    app.opener()
        .open_path(path.to_string_lossy(), None::<String>)?;
    Ok(())
}
