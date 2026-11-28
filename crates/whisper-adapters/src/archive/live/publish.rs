use super::*;

impl LiveArchive {
    pub(crate) fn publish_with_source_admission(
        &mut self,
        audio_durable_samples: u64,
        confirmed_fragment_end: u64,
        pcm_sha256: [u8; 32],
        before_commit: impl FnOnce(&LiveRequest, &Path, &str) -> Result<(), String>,
    ) -> Result<(), String> {
        self.validate_live_publication(audio_durable_samples, confirmed_fragment_end)?;
        let mp3_path = self.sync_and_publish_mp3()?;
        let (text, srt, text_path, srt_path) = self.render_live_transcripts()?;
        let record = self.build_live_complete_record(
            audio_durable_samples,
            pcm_sha256,
            &mp3_path,
            &text_path,
            &srt_path,
        )?;
        let manifest_name = self.persist_live_manifest(&record)?;
        self.commit_live_publication(&record, &manifest_name, (&text, &srt), before_commit)
    }

    fn validate_live_publication(
        &self,
        audio_durable_samples: u64,
        confirmed_fragment_end: u64,
    ) -> Result<(), String> {
        if audio_durable_samples == 0 {
            return Err(
                "Recoverable: no audio samples were durably captured; passage was not published"
                    .into(),
            );
        }
        if self.confirmed_samples != audio_durable_samples {
            return Err(
                "Recoverable: durable PCM is not fully covered by completed windows".into(),
            );
        }
        if self
            .segments
            .iter()
            .any(|segment| segment.range.end_sample > confirmed_fragment_end)
        {
            return Err("StorageCorrupt: fragment confirmation does not cover the journal".into());
        }
        Ok(())
    }

    fn sync_and_publish_mp3(&mut self) -> Result<PathBuf, String> {
        campaign_gate(
            "live.before_mp3_sync",
            self.request.job_id.0,
            self.request.generation.get(),
            0,
        )?;
        let operation = self
            .mp3
            .as_mut()
            .ok_or_else(|| "StorageUnavailable: MP3 passage is already finalized".to_owned())?
            .sync_all()
            .map_err(|e| format!("StorageUnavailable: MP3 sync: {e}"));
        record_campaign_operation_result(
            "live.before_mp3_sync",
            self.request.job_id.0,
            self.request.generation.get(),
            0,
            &operation,
            Some(&self.mp3_pending_path),
        )?;
        operation?;
        campaign_gate(
            "live.after_mp3_sync",
            self.request.job_id.0,
            self.request.generation.get(),
            0,
        )?;
        drop(self.mp3.take());
        let mp3_path = self
            .directory
            .join(format!("passage-{}.mp3", self.request.generation.get()));
        fs::rename(&self.mp3_pending_path, &mp3_path)
            .map_err(|e| format!("StorageUnavailable: MP3 publish: {e}"))?;
        Ok(mp3_path)
    }

    fn render_live_transcripts(&self) -> Result<(String, String, PathBuf, PathBuf), String> {
        let mut segments = Vec::new();
        for generation in 1..=self.request.generation.get() {
            let path = self
                .directory
                .join(format!("passage-{generation}.segments.jsonl"));
            if path.exists() {
                segments.extend(read_segments(&path)?);
            }
        }
        let text = segments
            .iter()
            .map(|segment| segment.text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        let srt = segments
            .iter()
            .enumerate()
            .map(|(index, segment)| {
                format!(
                    "{}\n{} --> {}\n{}\n",
                    index + 1,
                    timestamp(segment.range.start_sample),
                    timestamp(segment.range.end_sample),
                    segment.text
                )
            })
            .collect::<String>();
        let passage = self.request.generation.get();
        let text_path = self.directory.join(format!("transcript-{passage}.txt"));
        let srt_path = self.directory.join(format!("transcript-{passage}.srt"));
        write_replace_synced(&text_path, text.as_bytes())?;
        write_replace_synced(&srt_path, srt.as_bytes())?;
        Ok((text, srt, text_path, srt_path))
    }

    fn build_live_complete_record(
        &self,
        audio_durable_samples: u64,
        pcm_sha256: [u8; 32],
        mp3_path: &Path,
        text_path: &Path,
        srt_path: &Path,
    ) -> Result<LiveCompleteRecord, String> {
        // Manifests reference immutable passage snapshots so later passages cannot
        // make an earlier generation fail hash verification.
        Ok(LiveCompleteRecord {
            version: 1,
            job_id: self.request.job_id,
            generation: self.request.generation,
            audio_samples: audio_durable_samples,
            confirmed_samples: self.confirmed_samples,
            group_offset_samples: self.request.group_offset_samples,
            completed_at_unix_ms: unix_time_ms()?,
            pcm_sha256: hex(&pcm_sha256),
            staging: verified_artifact(
                &self.directory,
                &self
                    .directory
                    .join(format!("passage-{}.pcm", self.request.generation.get())),
            )?,
            mp3: verified_artifact(&self.directory, mp3_path)?,
            text: verified_artifact(&self.directory, text_path)?,
            srt: verified_artifact(&self.directory, srt_path)?,
        })
    }

    fn persist_live_manifest(&self, record: &LiveCompleteRecord) -> Result<String, String> {
        let manifest_name = format!("manifest-{}.json", self.request.generation.get());
        let manifest_path = self.directory.join(&manifest_name);
        campaign_gate(
            "live.before_manifest",
            self.request.job_id.0,
            self.request.generation.get(),
            0,
        )?;
        let manifest_result = write_replace_synced(
            &manifest_path,
            &serde_json::to_vec(&record).map_err(|e| e.to_string())?,
        );
        record_campaign_operation_result(
            "live.before_manifest",
            self.request.job_id.0,
            self.request.generation.get(),
            0,
            &manifest_result,
            Some(&manifest_path),
        )?;
        manifest_result?;
        campaign_gate(
            "live.after_manifest",
            self.request.job_id.0,
            self.request.generation.get(),
            0,
        )?;
        Ok(manifest_name)
    }

    fn commit_live_publication(
        &mut self,
        record: &LiveCompleteRecord,
        manifest_name: &str,
        transcripts: (&str, &str),
        before_commit: impl FnOnce(&LiveRequest, &Path, &str) -> Result<(), String>,
    ) -> Result<(), String> {
        verify_artifact(&self.directory, &record.mp3)?;
        verify_pcm_staging(
            &self.directory,
            &record.staging,
            record.audio_samples,
            &record.pcm_sha256,
        )?;
        verify_artifact(&self.directory, &record.text)?;
        verify_artifact(&self.directory, &record.srt)?;
        before_commit(
            &self.request,
            &self.directory.join(&record.mp3.path),
            &record.mp3.sha256,
        )?;
        campaign_gate(
            "live.before_current",
            self.request.job_id.0,
            self.request.generation.get(),
            0,
        )?;
        let current_path = self.directory.join("CURRENT");
        let current_result =
            write_replace_synced(&current_path, format!("{manifest_name}\n").as_bytes());
        record_campaign_operation_result(
            "live.before_current",
            self.request.job_id.0,
            self.request.generation.get(),
            0,
            &current_result,
            Some(&current_path),
        )?;
        current_result?;
        campaign_gate(
            "live.after_current",
            self.request.job_id.0,
            self.request.generation.get(),
            0,
        )?;
        // CURRENT is the commit point. Update compatibility aliases only after it;
        // scan_live repairs aliases from the committed immutable snapshot after a crash.
        let _ = write_replace_synced(
            &self.directory.join("transcript.txt"),
            transcripts.0.as_bytes(),
        );
        let _ = write_replace_synced(
            &self.directory.join("transcript.srt"),
            transcripts.1.as_bytes(),
        );
        let _ = fs::remove_file(&self.pending_path);
        self._writer_lock
            .unlock()
            .map_err(|error| format!("StorageUnavailable: archive lock release: {error}"))?;
        Ok(())
    }
}
