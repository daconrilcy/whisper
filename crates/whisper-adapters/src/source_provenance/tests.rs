use super::*;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_FIXTURE: AtomicU64 = AtomicU64::new(0);

struct TempTree(PathBuf);

impl TempTree {
    fn new() -> Self {
        let sequence = NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed);
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        let fixture = std::env::temp_dir().join(format!(
            "whisper-source-provenance-{}-{sequence}-{nonce}",
            std::process::id(),
        ));
        let registry = fixture.join("Whisper/settings/reprocessing-snapshots");
        fs::create_dir_all(&registry).unwrap();
        fs::create_dir_all(fixture.join("destination")).unwrap();
        fs::write(fixture.join("source.wav"), b"audio").unwrap();
        Self(registry)
    }
}

impl Drop for TempTree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(fixture_root(self));
    }
}

#[test]
fn startup_index_is_durable_and_admissions_are_identity_scoped() {
    let tree = TempTree::new();
    initialize(&tree.0).unwrap();
    let activated = activated_unix_ms(&tree.0).unwrap();
    let admission = SourceAdmission {
        file_identity: Some("0000000000000001:0102".into()),
        source_file_sha256: None,
        created_unix_ms: Some(activated + 1),
        creation_after_activation_candidate: false,
        source_path: fixture_root(&tree)
            .join("source.wav")
            .to_string_lossy()
            .into_owned(),
        source_sha256: "ab".repeat(32),
        destination: fixture_root(&tree)
            .join("destination")
            .to_string_lossy()
            .into_owned(),
        job_id: JobId(8),
        generation: Generation::first(),
    };

    register_admission(&tree.0, admission.clone()).unwrap();

    assert!(identity_has_post_activation_candidates(&tree.0, "0000000000000001:0102").unwrap());
    let stored = admissions_for_identity(&tree.0, "0000000000000001:0102").unwrap();
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].file_identity, admission.file_identity);
    assert_eq!(stored[0].source_sha256, admission.source_sha256);
    assert_eq!(
        stored[0].source_path,
        fixture_root(&tree)
            .join("source.wav")
            .canonicalize()
            .unwrap()
            .to_string_lossy()
    );
    assert_eq!(
        stored[0].destination,
        fixture_root(&tree)
            .join("destination")
            .canonicalize()
            .unwrap()
            .to_string_lossy()
    );
    assert!(stored[0].creation_after_activation_candidate);
}

#[test]
fn fresh_profile_coverage_is_durable_and_migrated_profiles_fail_closed() {
    let fresh = TempTree::new();
    let fixture = fixture_root(&fresh);
    let destination = fixture.join("destination");
    let nested_future_destination = fixture.join("future/Documents/WhisperTranscriptions");
    let destinations = [destination, nested_future_destination];
    initialize_current_profile_with_destinations(&fresh.0, &destinations).unwrap();
    assert!(profile_coverage_complete(&fresh.0).unwrap());
    initialize_current_profile_with_destinations(&fresh.0, &destinations).unwrap();
    assert!(profile_coverage_complete(&fresh.0).unwrap());

    let migrated = TempTree::new();
    let migrated_destination = fixture_root(&migrated).join("destination");
    let settings = migrated.0.parent().unwrap().join("settings.json");
    fs::write(&settings, b"{}").unwrap();
    initialize_current_profile_with_destinations(
        &migrated.0,
        std::slice::from_ref(&migrated_destination),
    )
    .unwrap();
    assert!(!profile_coverage_complete(&migrated.0).unwrap());
    fs::remove_file(settings).unwrap();
    initialize_current_profile_with_destinations(
        &migrated.0,
        std::slice::from_ref(&migrated_destination),
    )
    .unwrap();
    assert!(
        !profile_coverage_complete(&migrated.0).unwrap(),
        "an existing false coverage index is never promoted"
    );

    let occupied = TempTree::new();
    let occupied_root = fixture_root(&occupied);
    let occupied_destination = occupied_root.join("destination");
    let independent_custom_destination = occupied_root.join("independent-custom");
    fs::create_dir_all(&independent_custom_destination).unwrap();
    fs::write(occupied_destination.join("history.jsonl"), b"prior history").unwrap();
    initialize_current_profile_with_destinations(
        &occupied.0,
        &[occupied_destination, independent_custom_destination],
    )
    .unwrap();
    assert!(!profile_coverage_complete(&occupied.0).unwrap());
}

#[cfg(windows)]
#[test]
fn current_profile_initialization_uses_only_safe_fresh_destinations() {
    const CHILD_MODE: &str = "WHISPER_SOURCE_PROVENANCE_CHILD_MODE";
    const CHILD_ROOT: &str = "WHISPER_SOURCE_PROVENANCE_CHILD_ROOT";
    if let Some(mode) = std::env::var_os(CHILD_MODE) {
        current_profile_initialization_child(
            &PathBuf::from(std::env::var_os(CHILD_ROOT).expect("child root")),
            mode.to_string_lossy().as_ref(),
        );
        return;
    }

    let fixture = TempTree::new();
    for mode in ["fresh", "historical", "blank-override"] {
        let case_root = fixture_root(&fixture).join(mode);
        let user_profile = case_root.join("user-profile");
        let user_destination = user_profile.join("Documents/WhisperTranscriptions");
        let custom_destination = case_root.join("custom-destination");
        fs::create_dir_all(&user_destination).unwrap();
        fs::create_dir_all(&custom_destination).unwrap();
        if mode == "historical" {
            fs::write(user_destination.join("existing-history.jsonl"), b"history").unwrap();
        }
        let configured_destination = if mode == "blank-override" {
            " \t"
        } else {
            custom_destination.to_str().unwrap()
        };

        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .arg("current_profile_initialization_uses_only_safe_fresh_destinations")
            .env(CHILD_MODE, mode)
            .env(CHILD_ROOT, &case_root)
            .env("USERPROFILE", &user_profile)
            .env("WHISPER_L04_NORMAL_RUN_ARCHIVE", configured_destination)
            .status()
            .expect("spawn isolated profile initializer");
        assert!(status.success(), "{mode} isolated initializer child failed");

        let registry = case_root.join("local-app-data/Whisper/settings/reprocessing-snapshots");
        assert_eq!(
            profile_coverage_complete(&registry).unwrap(),
            mode != "historical",
            "the real current-profile initializer must preserve the expected coverage state"
        );
        if mode != "historical" {
            assert_eq!(all_admissions(&registry).unwrap().1.len(), 1);
        }
    }
}

#[cfg(windows)]
fn current_profile_initialization_child(root: &Path, mode: &str) {
    let registry = root.join("local-app-data/Whisper/settings/reprocessing-snapshots");

    initialize_current_profile(&registry).unwrap();
    assert_eq!(
        profile_coverage_complete(&registry).unwrap(),
        mode != "historical"
    );
    initialize_current_profile(&registry).unwrap();
    assert_eq!(
        profile_coverage_complete(&registry).unwrap(),
        mode != "historical"
    );
    if mode != "historical" {
        let source = root.join("source.wav");
        let destination = if mode == "blank-override" {
            PathBuf::from(std::env::var_os("USERPROFILE").expect("child USERPROFILE"))
                .join("Documents/WhisperTranscriptions")
        } else {
            root.join("custom-destination")
        };
        fs::write(&source, b"audio admitted after both startup passes").unwrap();
        register_admission(
            &registry,
            SourceAdmission {
                file_identity: None,
                source_file_sha256: None,
                created_unix_ms: None,
                creation_after_activation_candidate: false,
                source_path: source.to_string_lossy().into_owned(),
                source_sha256: "ab".repeat(32),
                destination: destination.to_string_lossy().into_owned(),
                job_id: JobId(0xFA11),
                generation: Generation::first(),
            },
        )
        .unwrap();
        initialize_current_profile(&registry).unwrap();
        assert!(profile_coverage_complete(&registry).unwrap());
        assert_eq!(all_admissions(&registry).unwrap().1.len(), 1);
    }
}

#[cfg(windows)]
#[test]
fn current_profile_rejects_junction_ancestors_even_with_an_empty_other_destination() {
    use std::os::windows::process::CommandExt;

    for junction_kind in ["documents", "custom-parent"] {
        let tree = TempTree::new();
        let root = fixture_root(&tree);
        let profile = root.join("user-profile");
        let ordinary_destination = profile.join("Documents/WhisperTranscriptions");
        let target = root.join("junction-target");
        fs::create_dir_all(&ordinary_destination).unwrap();
        fs::create_dir_all(&target).unwrap();
        let marker = target.join("keep.bin");
        fs::write(&marker, b"outside junction target").unwrap();

        let (junction, destinations) = if junction_kind == "documents" {
            let junction = profile.join("Documents");
            fs::remove_dir(&ordinary_destination).unwrap();
            fs::remove_dir(&junction).unwrap();
            (
                junction,
                vec![
                    profile.join("Documents/WhisperTranscriptions"),
                    root.join("custom-empty"),
                ],
            )
        } else {
            let custom_junction = root.join("custom-parent");
            (
                custom_junction.clone(),
                vec![
                    profile.join("Documents/WhisperTranscriptions"),
                    custom_junction.join("WhisperTranscriptions"),
                ],
            )
        };
        let result = std::process::Command::new("cmd.exe")
            .args(["/C", "mklink", "/J"])
            .arg(&junction)
            .arg(&target)
            .creation_flags(0x0800_0000)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "junction creation failed: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        fs::create_dir_all(&destinations[1]).unwrap();

        initialize_current_profile_with_destinations(&tree.0, &destinations).unwrap();
        assert!(
            !profile_coverage_complete(&tree.0).unwrap(),
            "a reparse ancestor must make {junction_kind} destination coverage uncertain"
        );
        assert_eq!(fs::read(&marker).unwrap(), b"outside junction target");
        fs::remove_dir(junction).unwrap();
    }
}

#[test]
fn legacy_or_mixed_admissions_without_identity_and_recent_creation_fail_closed() {
    let tree = TempTree::new();
    initialize(&tree.0).unwrap();
    let activated = activated_unix_ms(&tree.0).unwrap();
    let legacy = admission(&tree, None, Some(activated + 1), 1);
    let old_reference = admission(&tree, Some("volume:file"), Some(activated - 1), 2);
    let mixed_reimport = admission(&tree, Some("volume:file"), Some(activated + 1), 3);
    register_admission(&tree.0, legacy.clone()).unwrap();
    register_admission(&tree.0, old_reference).unwrap();
    register_admission(&tree.0, mixed_reimport.clone()).unwrap();

    assert!(!identity_has_post_activation_candidates(&tree.0, "volume:file").unwrap());
    assert!(mixed_reimport.created_unix_ms.unwrap() > activated);
}

#[test]
fn identity_reservation_blocks_new_admissions_until_explicit_release() {
    let tree = TempTree::new();
    initialize(&tree.0).unwrap();
    register_admission(&tree.0, admission(&tree, Some("vol:file"), Some(1), 10)).unwrap();
    let operation = whisper_core::ports::OperationIdentity {
        job_id: JobId(99),
        generation: Generation::first(),
    };
    reserve_identity(&tree.0, "vol:file", operation).unwrap();

    let attempt = register_admission(&tree.0, admission(&tree, Some("vol:file"), Some(1), 11));
    assert!(attempt.unwrap_err().starts_with("Busy:"));

    release_reservation(&tree.0, operation).unwrap();
    register_admission(&tree.0, admission(&tree, Some("vol:file"), Some(1), 11)).unwrap();
    assert_eq!(
        admissions_for_identity(&tree.0, "vol:file").unwrap().len(),
        2
    );
}

#[test]
fn cascade_scope_reserves_destinations_before_new_treatments_are_admitted() {
    let tree = TempTree::new();
    initialize(&tree.0).unwrap();
    let operation = whisper_core::ports::OperationIdentity {
        job_id: JobId(98),
        generation: Generation::first(),
    };
    let destination = fixture_root(&tree)
        .join("destination")
        .to_string_lossy()
        .into_owned();
    reserve_cascade_scope(
        &tree.0,
        "vol:original",
        std::slice::from_ref(&destination),
        operation,
    )
    .unwrap();

    let attempt = register_admission(&tree.0, admission(&tree, Some("vol:copy"), Some(2), 15));
    assert!(attempt.unwrap_err().starts_with("Busy:"));

    release_reservation(&tree.0, operation).unwrap();
    register_admission(&tree.0, admission(&tree, Some("vol:copy"), Some(2), 15)).unwrap();
}

#[test]
fn admission_guard_serializes_queue_start_and_cascade_reservation_in_both_orders() {
    let tree = TempTree::new();
    initialize(&tree.0).unwrap();
    let destination = fixture_root(&tree)
        .join("destination")
        .canonicalize()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let source = fixture_root(&tree).join("source.wav");
    let operation = whisper_core::ports::OperationIdentity {
        job_id: JobId(97),
        generation: Generation::first(),
    };

    let process_guard = lock_admissions(&tree.0).unwrap();
    let worker_root = tree.0.clone();
    let worker_destination = destination.clone();
    let (started_tx, started_rx) = std::sync::mpsc::channel();
    let (reserved_tx, reserved_rx) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        started_tx.send(()).unwrap();
        reserve_cascade_scope(&worker_root, "vol:source", &[worker_destination], operation)
            .unwrap();
        reserved_tx.send(()).unwrap();
    });
    started_rx.recv().unwrap();
    assert!(
        reserved_rx
            .recv_timeout(std::time::Duration::from_millis(25))
            .is_err()
    );
    drop(process_guard);
    reserved_rx.recv().unwrap();
    worker.join().unwrap();
    release_reservation(&tree.0, operation).unwrap();

    let operation = whisper_core::ports::OperationIdentity {
        job_id: JobId(96),
        generation: Generation::first(),
    };
    reserve_cascade_scope(
        &tree.0,
        "vol:source",
        std::slice::from_ref(&destination),
        operation,
    )
    .unwrap();
    let guard = lock_admissions(&tree.0).unwrap();
    let attempt = ensure_admission_unreserved_with_guard(
        &guard,
        &tree.0,
        &source.to_string_lossy(),
        &destination,
    );
    assert!(attempt.unwrap_err().starts_with("Busy:"));
    drop(guard);
}

#[test]
fn removing_one_identity_preserves_independent_copy_admissions() {
    let tree = TempTree::new();
    initialize(&tree.0).unwrap();
    register_admission(&tree.0, admission(&tree, Some("original"), Some(1), 12)).unwrap();
    register_admission(&tree.0, admission(&tree, Some("copy"), Some(2), 13)).unwrap();

    remove_identity_admissions(&tree.0, "original").unwrap();

    assert!(
        admissions_for_identity(&tree.0, "original")
            .unwrap()
            .is_empty()
    );
    assert_eq!(admissions_for_identity(&tree.0, "copy").unwrap().len(), 1);
}

#[test]
fn rollback_removes_only_the_exact_resumed_generation_admission() {
    let tree = TempTree::new();
    initialize(&tree.0).unwrap();
    let original = admission(&tree, Some("same-file"), Some(1), 14);
    let mut resumed = original.clone();
    resumed.generation = original.generation.next().unwrap();
    register_admission(&tree.0, original.clone()).unwrap();
    assert!(register_admission_with_outcome(&tree.0, resumed.clone()).unwrap());
    let persisted_original = all_admissions(&tree.0)
        .unwrap()
        .1
        .into_iter()
        .find(|admission| {
            admission.job_id == original.job_id && admission.generation == original.generation
        })
        .unwrap();

    remove_treatment_admission(
        &tree.0,
        &resumed.destination,
        resumed.job_id,
        resumed.generation,
        &resumed.source_sha256,
    )
    .unwrap();

    let remaining = all_admissions(&tree.0).unwrap().1;
    assert_eq!(remaining, [persisted_original]);
}

fn admission(
    tree: &TempTree,
    file_identity: Option<&str>,
    created_unix_ms: Option<u128>,
    job_id: u128,
) -> SourceAdmission {
    SourceAdmission {
        file_identity: file_identity.map(str::to_owned),
        source_file_sha256: None,
        created_unix_ms,
        creation_after_activation_candidate: false,
        source_path: fixture_root(tree)
            .join("source.wav")
            .to_string_lossy()
            .into_owned(),
        source_sha256: "ab".repeat(32),
        destination: fixture_root(tree)
            .join("destination")
            .to_string_lossy()
            .into_owned(),
        job_id: JobId(job_id),
        generation: Generation::first(),
    }
}

fn fixture_root(tree: &TempTree) -> PathBuf {
    tree.0
        .parent()
        .and_then(Path::parent)
        .and_then(Path::parent)
        .unwrap()
        .to_path_buf()
}
