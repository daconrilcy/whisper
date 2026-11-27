include!("tests/unified_support.rs");
include!("tests/unified_import.rs");
include!("tests/unified_capture.rs");
#[path = "tests/unified_cascade_admission.rs"]
mod unified_cascade_admission;
include!("tests/native_execution.rs");
include!("tests/microphone_and_finalization.rs");
include!("tests/reprocessing_and_transport.rs");
include!("tests/resume_and_admission.rs");
include!("tests/queue_characterization.rs");
include!("tests/queue_remove_retry.rs");
include!("tests/duplicate_characterization.rs");
include!("tests/effect_characterization.rs");
include!("tests/source_binding_entry.rs");
include!("tests/worker_command_poll.rs");

include!("tests/unified_restart_and_pages.rs");
include!("tests/queue_inspection_characterization.rs");
include!("tests/live_inspection.rs");
include!("tests/unified_poll/characterization.rs");
include!("tests/unified_poll/auto_fallback.rs");
include!("tests/unified_poll/equivalence.rs");
include!("tests/unified_poll/preview_fallback.rs");
include!("tests/unified_poll/portable_reference.rs");
include!("tests/unified_poll/temp_root.rs");
include!("tests/resume_reconfirmation.rs");
include!("tests/unified_import_history.rs");
include!("tests/cascade_removal.rs");
