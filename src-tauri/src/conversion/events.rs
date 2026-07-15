use crate::events::{ImageProgressEvent, VolumeCompleteEvent, VolumeStartEvent};
use tauri::AppHandle;
use tauri_specta::Event;

pub(crate) trait ConversionEvents: Send + Sync {
    fn volume_started(&self, event: VolumeStartEvent);
    fn image_progress(&self, event: ImageProgressEvent);
    fn volume_completed(&self, event: VolumeCompleteEvent);
}

pub(crate) struct TauriConversionEvents<'a> {
    app: &'a AppHandle,
}

impl<'a> TauriConversionEvents<'a> {
    pub(crate) fn new(app: &'a AppHandle) -> Self {
        Self { app }
    }
}

impl ConversionEvents for TauriConversionEvents<'_> {
    fn volume_started(&self, event: VolumeStartEvent) {
        if let Err(error) = event.emit(self.app) {
            tracing::debug!(%error, "could not emit volume-start event");
        }
    }

    fn image_progress(&self, event: ImageProgressEvent) {
        if let Err(error) = event.emit(self.app) {
            tracing::debug!(%error, "could not emit image-progress event");
        }
    }

    fn volume_completed(&self, event: VolumeCompleteEvent) {
        if let Err(error) = event.emit(self.app) {
            tracing::debug!(%error, "could not emit volume-complete event");
        }
    }
}
