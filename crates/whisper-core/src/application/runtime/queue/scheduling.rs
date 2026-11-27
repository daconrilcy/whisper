use super::*;

impl<P: ImportIoPort> ImportApplication<P> {
    pub(super) fn schedule_next_queue_intent_impl(&mut self) -> Result<(), ApplicationError> {
        if self.active.is_some()
            || !self.unified_captures.is_empty()
            || self.view.microphone_test_active
            || self.automatic_final_identity.is_some()
            || !self.automatic_final_queue.is_empty()
            || self.view.close_requested
            || self.view.queue_scan_pending
            || !self.close_queue_removals.is_empty()
        {
            return Ok(());
        }
        let next = self
            .view
            .queue
            .iter()
            .filter(|entry| {
                entry.status == ImportQueueStatus::Waiting
                    && entry.intent.is_some()
                    && entry.intent_order.is_some()
            })
            .min_by_key(|entry| entry.intent_order)
            .cloned();
        let Some(entry) = next else {
            return Ok(());
        };
        match entry.intent {
            Some(crate::ports::ImportQueueIntent::Transcribe) => {
                self.handle_resume_import_command(AppCommand::ProcessQueued {
                    request: entry.request,
                })?;
            }
            Some(crate::ports::ImportQueueIntent::ResumeInterrupted { .. }) => {
                self.handle_resume_import_command(AppCommand::ResumeInterrupted {
                    request: entry.request,
                })?;
            }
            None => {}
        }
        Ok(())
    }
}
