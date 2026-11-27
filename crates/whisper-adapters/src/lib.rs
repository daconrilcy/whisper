pub mod archive;
pub mod capture;
pub mod cpu_capabilities;
pub mod decoder;
mod direct_live;
pub mod gpu_inventory;
#[cfg(windows)]
pub mod installer_ui;
pub mod journal;
pub mod microphone_probe;
pub mod model_catalog;
#[cfg(any(feature = "native-tests", test))]
mod native_timing;
pub mod open_folder;
pub mod parakeet_audio;
pub mod parakeet_document;
pub mod parakeet_import;
mod parakeet_live;
pub mod parakeet_pipeline;
pub mod path_settings;
pub mod queue_store;
pub mod recovery;
pub mod source_binding;
mod source_provenance;
pub mod staging;
pub mod supervisor;
pub mod vad;
#[cfg(windows)]
pub mod windows_audio_drop;
#[cfg(windows)]
mod windows_file_identity;
pub mod worker_ipc;

#[cfg(test)]
mod pe_fixture;
#[cfg(test)]
mod test_support;

/// Transport boundary supplied by the composition root in a later lot.
pub trait WorkerTransport {
    fn request(
        &mut self,
        command: whisper_core::ipc::WorkerCommand,
    ) -> Result<(), whisper_core::ports::PortError>;
    fn receive(
        &mut self,
    ) -> Result<Option<whisper_core::ipc::WorkerEvent>, whisper_core::ports::PortError>;
}
