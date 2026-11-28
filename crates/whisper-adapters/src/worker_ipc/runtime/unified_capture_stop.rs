use super::*;

pub(super) struct StoppedUnifiedCapture {
    pub(super) request: ImportRequest,
    pub(super) total_samples: u64,
    pub(super) durable_samples: u64,
    pub(super) gain_updates: Vec<crate::parakeet_live::AppliedCaptureGain>,
}

impl ImportRuntime {
    pub(super) fn stop_unified_capture_source(
        &mut self,
        session: whisper_core::parakeet_scheduler::SchedulerSession,
    ) -> Result<Option<StoppedUnifiedCapture>, String> {
        let Some(state) = self.unified_sessions.get_mut(&session) else {
            return Err("UnifiedCaptureMissing".into());
        };
        if !state.source.is_capture() {
            return Err("UnifiedCaptureSourceMismatch".into());
        }
        if state.source_closed {
            return Ok(None);
        }
        let (total_samples, final_acknowledgements) = state
            .source
            .stop_capture()
            .map_err(|error| format!("CaptureStop: {error}"))?
            .ok_or_else(|| "UnifiedCaptureMissing".to_owned())?;
        let final_durable_samples = state
            .durable_samples
            .max(
                final_acknowledgements
                    .iter()
                    .map(|ack| ack.flushed_samples)
                    .max()
                    .unwrap_or(0),
            )
            .min(total_samples);
        if final_durable_samples != total_samples {
            return Err(format!(
                "CaptureStop: final durable acknowledgement {} does not cover closed source {total_samples}",
                final_durable_samples
            ));
        }
        let final_gain_updates = state.source.take_gain_events();
        state.available_samples = total_samples;
        state.durable_samples = final_durable_samples;
        state.source_closed = true;
        Ok(Some(StoppedUnifiedCapture {
            request: state.request.clone(),
            total_samples,
            durable_samples: final_durable_samples,
            gain_updates: final_gain_updates,
        }))
    }
}
