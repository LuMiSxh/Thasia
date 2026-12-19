use crate::events::ConversionEvent;
use tokio::sync::mpsc::UnboundedSender;

pub(crate) struct ConversionEvents {
    sink: UnboundedSender<ConversionEvent>,
}

impl ConversionEvents {
    pub(crate) fn new(sink: UnboundedSender<ConversionEvent>) -> Self {
        Self { sink }
    }

    pub(crate) fn emit(&self, event: ConversionEvent) {
        if self.sink.send(event).is_err() {
            tracing::debug!("conversion event receiver dropped");
        }
    }
}
