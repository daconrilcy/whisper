use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_FIXTURE: AtomicU64 = AtomicU64::new(0);

struct TempTree(PathBuf);

impl TempTree {
    fn new() -> Self {
        let sequence = NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "whisper-treatment-history-{}-{sequence}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create isolated history metadata fixture");
        Self(path)
    }
}

impl Drop for TempTree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn display_name_validation_preserves_safe_trimmed_text() {
    assert_eq!(
        validate_display_name("  Appel client  ").unwrap(),
        "Appel client"
    );
    assert!(validate_display_name(" \n").is_err());
    assert!(validate_display_name(&"n".repeat(MAX_DISPLAY_NAME_CHARS + 1)).is_err());
}

#[test]
fn history_metadata_round_trips_rename_and_keeps_source_provenance() {
    let tree = TempTree::new();
    let directory = tree.0.join(".whisper-publications");
    fs::create_dir_all(&directory).unwrap();
    let index = HistoryMetadataIndex {
        version: HISTORY_METADATA_VERSION,
        records: vec![HistoryMetadataRecord {
            job_id: JobId(8),
            generation: Generation::first(),
            source_sha256: "ab".repeat(32),
            display_name: "Appel client".into(),
            source_path: Some(r"C:\Audio\source.wav".into()),
            destination: r"C:\Whisper\Output".into(),
        }],
    };
    write_replace_synced(
        &history_metadata_path(&tree.0),
        &serde_json::to_vec(&index).unwrap(),
    )
    .unwrap();

    let names = read_history_display_names(&tree.0).unwrap();
    let key = history_key(JobId(8), Generation::first(), &"AB".repeat(32));

    assert_eq!(names.get(&key).map(String::as_str), Some("Appel client"));
    let bytes = fs::read(history_metadata_path(&tree.0)).unwrap();
    let restored: HistoryMetadataIndex = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(restored.records, index.records);
}

#[test]
fn first_sentence_uses_terminal_punctuation_or_first_nonempty_line() {
    let punctuated = io::Cursor::new("\nBonjour\nle monde ! Puis la suite.\n");
    let plain = io::Cursor::new("\nPremière ligne\nDeuxième ligne\n");
    let empty = io::Cursor::new(" \n\t\n");

    assert_eq!(
        first_sentence_from_reader(punctuated).as_deref(),
        Some("Bonjour le monde !")
    );
    assert_eq!(
        first_sentence_from_reader(plain).as_deref(),
        Some("Première ligne")
    );
    assert_eq!(first_sentence_from_reader(empty), None);
}

#[test]
fn published_preview_and_results_folder_require_the_active_export_files() {
    let tree = TempTree::new();
    let (entry, generation) = write_generation_fixture(&tree.0, None);

    let artifacts = history_artifacts(&tree.0, &entry);

    assert_eq!(
        artifacts.first_sentence_preview.as_deref(),
        Some("Bonjour.")
    );
    assert_eq!(
        artifacts.text_path.as_deref(),
        Some(
            generation
                .join("transcript.txt")
                .canonicalize()
                .unwrap()
                .to_str()
                .unwrap()
        )
    );
    assert_eq!(
        artifacts.output_directory.as_deref(),
        Some(generation.canonicalize().unwrap().to_str().unwrap())
    );
}

#[test]
fn import_from_user_directory_named_live_uses_its_verified_generation() {
    let tree = TempTree::new();
    let (mut entry, generation) = write_generation_fixture(&tree.0, None);
    let user_live = tree.0.join("user-audio").join("live");
    fs::create_dir_all(&user_live).unwrap();
    let source = user_live.join("meeting.wav");
    fs::write(&source, b"original input").unwrap();
    entry.source_path = Some(source.to_string_lossy().into_owned());

    let artifacts = history_artifacts(&tree.0, &entry);

    assert_eq!(
        artifacts.text_path.as_deref(),
        Some(
            generation
                .join("transcript.txt")
                .canonicalize()
                .unwrap()
                .to_str()
                .unwrap()
        )
    );
    assert_eq!(
        artifacts.output_directory.as_deref(),
        Some(generation.canonicalize().unwrap().to_str().unwrap())
    );
}

#[test]
fn exact_unicode_suffix_is_accepted_and_foreign_replacement_is_not_opened() {
    let tree = TempTree::new();
    let base = "réunion (2)";
    let (entry, generation) = write_generation_fixture(&tree.0, Some(base));
    let exports = tree.0.join("exports");
    fs::create_dir_all(&exports).unwrap();
    let external_text = exports.join(format!("{base}.txt"));
    fs::write(&external_text, "Bonjour.\nDeuxième phrase.").unwrap();
    fs::write(exports.join(format!("{base}.srt")), "subtitle").unwrap();
    let ownership = fixture_ownership(&entry, &generation, base, &external_text);
    fs::write(
        installed_export_ownership_path(&generation),
        serde_json::to_vec(&ownership).unwrap(),
    )
    .unwrap();

    let verified = history_artifacts(&tree.0, &entry);
    fs::write(&external_text, "foreign replacement").unwrap();
    let replaced = history_artifacts(&tree.0, &entry);

    assert!(
        verified
            .text_path
            .as_deref()
            .unwrap()
            .ends_with(&format!("{base}.txt"))
    );
    assert_eq!(verified.first_sentence_preview.as_deref(), Some("Bonjour."));
    assert_eq!(
        replaced.text_path.as_deref(),
        Some(
            generation
                .join("transcript.txt")
                .canonicalize()
                .unwrap()
                .to_str()
                .unwrap()
        )
    );
    assert_eq!(replaced.first_sentence_preview.as_deref(), Some("Bonjour."));
}

#[test]
fn committed_live_transcript_is_projected_from_its_verified_passage_manifest() {
    let tree = TempTree::new();
    let job_id = JobId(19);
    let generation = Generation::first();
    let live = tree
        .0
        .join("transcriptions")
        .join(format!("{:032x}", job_id.0))
        .join("live");
    fs::create_dir_all(&live).unwrap();
    let staging = live.join("passage-1.pcm");
    let mut pcm = super::super::PCM_STAGING_HEADER.to_vec();
    pcm.extend_from_slice(&[0, 0]);
    fs::write(&staging, &pcm).unwrap();
    let audio = live.join("passage-1.mp3");
    let text = live.join("transcript-1.txt");
    let subtitle = live.join("transcript-1.srt");
    fs::write(&audio, b"verified audio").unwrap();
    fs::write(&text, "Micro confirmé.").unwrap();
    fs::write(
        &subtitle,
        "1\n00:00:00,000 --> 00:00:01,000\nMicro confirmé.\n",
    )
    .unwrap();
    let record = LiveCompleteRecord {
        version: 1,
        job_id,
        generation,
        audio_samples: 1,
        confirmed_samples: 1,
        group_offset_samples: 0,
        completed_at_unix_ms: 1,
        pcm_sha256: super::super::source::hex(&Sha256::digest([0, 0])),
        staging: verified_artifact(&live, &staging).unwrap(),
        mp3: verified_artifact(&live, &audio).unwrap(),
        text: verified_artifact(&live, &text).unwrap(),
        srt: verified_artifact(&live, &subtitle).unwrap(),
    };
    fs::write(
        live.join("manifest-1.json"),
        serde_json::to_vec(&record).unwrap(),
    )
    .unwrap();
    fs::write(live.join("CURRENT"), "manifest-1.json\n").unwrap();
    let entry = ArchiveEntry {
        job_id,
        generation,
        complete: true,
        source_sha256: record.mp3.sha256.clone(),
        source_path: Some(audio.to_string_lossy().into_owned()),
        text_path: Some(text.to_string_lossy().into_owned()),
        diagnostic: None,
        export_basename: None,
        publication_recovery: false,
        strategy: whisper_core::parakeet_session::TranscriptionStrategy::LegacyV1,
    };

    let artifacts = history_artifacts(&tree.0, &entry);

    assert_eq!(
        artifacts.text_path.as_deref(),
        Some(text.canonicalize().unwrap().to_str().unwrap())
    );
    assert_eq!(
        artifacts.output_directory.as_deref(),
        Some(live.canonicalize().unwrap().to_str().unwrap())
    );
    assert_eq!(
        artifacts.first_sentence_preview.as_deref(),
        Some("Micro confirmé.")
    );
}

#[test]
fn redirected_exports_root_is_rejected() {
    let root = PathBuf::from(r"C:\Whisper\Destination");
    let inside = root.join("exports");
    let redirected = PathBuf::from(r"C:\Whisper\ExternalExports");
    let transcriptions = root.join("transcriptions");
    let nested_transcriptions = root.join("other").join("transcriptions");

    assert!(exports_root_is_contained(&root, &inside));
    assert!(!exports_root_is_contained(&root, &redirected));
    assert!(!exports_root_is_contained(&root, &root));
    assert!(canonical_direct_child(
        &root,
        &transcriptions,
        "transcriptions"
    ));
    assert!(!canonical_direct_child(
        &root,
        &nested_transcriptions,
        "transcriptions"
    ));
}

fn write_generation_fixture(root: &Path, export_basename: Option<&str>) -> (ArchiveEntry, PathBuf) {
    let job_id = JobId(18);
    let generation = generation_path(root, job_id, Generation::first());
    fs::create_dir_all(&generation).unwrap();
    let text_path = generation.join("transcript.txt");
    let srt_path = generation.join("transcript.srt");
    fs::write(&text_path, "Bonjour.\nDeuxième phrase.").unwrap();
    fs::write(&srt_path, "subtitle").unwrap();
    let source_sha256 = "ab".repeat(32);
    let manifest = CompleteRecord {
        version: 1,
        job_id,
        generation: Generation::first(),
        source_sha256: source_sha256.clone(),
        segments: 0,
        text: fixture_artifact(&text_path, "transcript.txt"),
        srt: fixture_artifact(&srt_path, "transcript.srt"),
    };
    fs::write(
        generation.join("manifest.json"),
        serde_json::to_vec(&manifest).unwrap(),
    )
    .unwrap();
    let entry = ArchiveEntry {
        job_id,
        generation: Generation::first(),
        complete: true,
        source_sha256,
        source_path: Some(r"C:\Audio\original.wav".into()),
        text_path: Some(text_path.to_string_lossy().into_owned()),
        diagnostic: None,
        export_basename: export_basename.map(str::to_owned),
        publication_recovery: false,
        strategy: whisper_core::parakeet_session::TranscriptionStrategy::LegacyV1,
    };
    (entry, generation)
}

fn fixture_artifact(path: &Path, name: &str) -> ArtifactRecord {
    ArtifactRecord {
        path: name.into(),
        sha256: hex(&sha256_file(path).unwrap()),
        bytes: fs::metadata(path).unwrap().len(),
    }
}

fn fixture_ownership(
    entry: &ArchiveEntry,
    generation: &Path,
    basename: &str,
    external_text: &Path,
) -> InstalledExportOwnership {
    let external_srt = external_text.with_extension("srt");
    let text_stage = export_install_temporary_path(generation, "txt");
    let srt_stage = export_install_temporary_path(generation, "srt");
    let text_bytes = fs::read(external_text).unwrap();
    let srt_bytes = fs::read(&external_srt).unwrap();
    fs::write(&text_stage, &text_bytes).unwrap();
    fs::write(&srt_stage, &srt_bytes).unwrap();
    fs::write(generation.join("export.txt.pending"), &text_bytes).unwrap();
    fs::write(generation.join("export.srt.pending"), &srt_bytes).unwrap();
    InstalledExportOwnership {
        version: 3,
        job_id: entry.job_id,
        generation: entry.generation,
        source_sha256: entry.source_sha256.clone(),
        export_basename: basename.into(),
        text_sha256: hex(&sha256_file(external_text).unwrap()),
        srt_sha256: hex(&sha256_file(&external_srt).unwrap()),
        text_file_identity: Some(persisted_file_identity(external_text).unwrap()),
        srt_file_identity: Some(persisted_file_identity(&external_srt).unwrap()),
        text_temporary_identity: Some(persisted_file_identity(&text_stage).unwrap()),
        srt_temporary_identity: Some(persisted_file_identity(&srt_stage).unwrap()),
    }
}
