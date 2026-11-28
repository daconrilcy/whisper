// These states are reconstructed before publication, unless a test says otherwise.
fn archive_characterization_installed_exports(
    root: &Path,
    job: JobId,
) -> (PathBuf, PublicationIntent) {
    let (mut store, directory) = archive_characterization_pending(root, job);
    store.prepare_publish(job, Generation::first(), 1).unwrap();
    let intent = store.current.as_ref().unwrap().publication.clone();
    install_publication_exports(root, &directory, &intent).unwrap();
    (directory, intent)
}

#[test]
fn archive_characterization_ownership_versions_one_two_three_follow_existing_paths() {
    for version in [1, 2, 3] {
        let root = archive_characterization_root(&format!("ownership-v{version}"));
        let (directory, intent) = archive_characterization_installed_exports(&root, JobId(0x5301));
        let ownership_path = installed_export_ownership_path(&directory);
        let mut ownership: InstalledExportOwnership =
            serde_json::from_slice(&fs::read(&ownership_path).unwrap()).unwrap();
        let txt = root.join("exports/characterization.txt");
        let srt = root.join("exports/characterization.srt");
        let txt_id = persisted_file_identity(&txt).unwrap();
        let srt_id = persisted_file_identity(&srt).unwrap();
        assert!(same_file::is_same_file(&txt, directory.join("export.txt.pending")).unwrap());
        assert!(same_file::is_same_file(&srt, directory.join("export.srt.pending")).unwrap());
        ownership.version = version;
        if version == 2 {
            ownership.text_temporary_identity = None;
            ownership.srt_temporary_identity = None;
        }
        fs::write(&ownership_path, serde_json::to_vec(&ownership).unwrap()).unwrap();
        for _ in 0..2 {
            install_publication_exports(&root, &directory, &intent).unwrap();
            assert_eq!(persisted_file_identity(&txt).unwrap(), txt_id);
            assert_eq!(persisted_file_identity(&srt).unwrap(), srt_id);
            assert_eq!(fs::read(&txt).unwrap(), b"characterized text");
        }
        let actual: InstalledExportOwnership =
            serde_json::from_slice(&fs::read(&ownership_path).unwrap()).unwrap();
        assert_eq!(actual.version, if version == 2 { 3 } else { version });
        if version == 2 {
            assert_eq!(
                actual.text_temporary_identity.as_deref(),
                Some(txt_id.as_str())
            );
            assert_eq!(
                actual.srt_temporary_identity.as_deref(),
                Some(srt_id.as_str())
            );
        }
        assert!(!directory.join("CURRENT").exists());
        assert!(!publication_index_path(&root).exists());
    }
}

#[test]
fn archive_characterization_ownership_truncated_or_unknown_refuses_without_mutation() {
    let root = archive_characterization_root("ownership-invalid");
    let (directory, intent) = archive_characterization_installed_exports(&root, JobId(0x5302));
    let path = installed_export_ownership_path(&directory);
    let mut ownership: InstalledExportOwnership =
        serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let txt = root.join("exports/characterization.txt");
    let srt = root.join("exports/characterization.srt");
    let txt_id = persisted_file_identity(&txt).unwrap();
    let srt_id = persisted_file_identity(&srt).unwrap();
    let txt_bytes = fs::read(&txt).unwrap();
    let srt_bytes = fs::read(&srt).unwrap();
    fs::write(&path, b"{\"version\":").unwrap();
    let error = install_publication_exports(&root, &directory, &intent).unwrap_err();
    assert!(
        error.starts_with("StorageCorrupt: export ownership record:"),
        "{error}"
    );
    assert_eq!(fs::read(&path).unwrap(), b"{\"version\":");
    ownership.version = 99;
    let unknown = serde_json::to_vec(&ownership).unwrap();
    fs::write(&path, &unknown).unwrap();
    for _ in 0..2 {
        let error = install_publication_exports(&root, &directory, &intent).unwrap_err();
        assert_eq!(
            error,
            "StorageCorrupt: unsupported export ownership version"
        );
        assert_eq!(fs::read(&path).unwrap(), unknown);
        assert_eq!(fs::read(&txt).unwrap(), txt_bytes);
        assert_eq!(fs::read(&srt).unwrap(), srt_bytes);
        assert_eq!(persisted_file_identity(&txt).unwrap(), txt_id);
        assert_eq!(persisted_file_identity(&srt).unwrap(), srt_id);
    }
    assert!(!directory.join("CURRENT").exists());
    assert!(!publication_index_path(&root).exists());
}

#[test]
fn archive_characterization_v3_final_link_before_identity_is_recovered() {
    let root = archive_characterization_root("ownership-before-identity");
    let (directory, intent) = archive_characterization_installed_exports(&root, JobId(0x5303));
    let path = installed_export_ownership_path(&directory);
    let mut ownership: InstalledExportOwnership =
        serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let txt = root.join("exports/characterization.txt");
    let prior_id = persisted_file_identity(&txt).unwrap();
    assert!(
        same_file::is_same_file(&txt, export_install_temporary_path(&directory, "txt")).unwrap()
    );
    ownership.text_file_identity = None;
    fs::write(&path, serde_json::to_vec(&ownership).unwrap()).unwrap();
    install_publication_exports(&root, &directory, &intent).unwrap();
    let recovered: InstalledExportOwnership =
        serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(
        recovered.text_file_identity.as_deref(),
        Some(prior_id.as_str())
    );
    assert_eq!(persisted_file_identity(&txt).unwrap(), prior_id);
    assert!(!directory.join("CURRENT").exists());
    assert!(!publication_index_path(&root).exists());
}

#[test]
fn archive_characterization_reconcile_partial_skips_byte_identical_third_party_then_retries() {
    let root = archive_characterization_root("reconcile-partial");
    let job = JobId(0x5304);
    let generation = Generation::first();
    let (directory, intent) = archive_characterization_installed_exports(&root, job);
    let txt = root.join("exports/characterization.txt");
    let srt = root.join("exports/characterization.srt");
    let saved_owned_srt = root.join("saved-owned.srt");
    let original_srt = fs::read(&srt).unwrap();
    let original_srt_id = persisted_file_identity(&srt).unwrap();
    fs::rename(&srt, &saved_owned_srt).unwrap();
    fs::write(&srt, &original_srt).unwrap();
    let third_party_id = persisted_file_identity(&srt).unwrap();
    assert_ne!(third_party_id, original_srt_id);
    let index = PublicationIndex {
        version: 1,
        records: vec![PublicationRecord {
            job_id: job,
            generation,
            source_sha256: intent.source_sha256.clone(),
            export_basename: Some(intent.export_basename.clone()),
            active: false,
            success_ordinal: Some(1),
        }],
    };
    write_publication_index(&root, &index).unwrap();
    fs::write(directory.join("CURRENT"), b"manifest.json\n").unwrap();
    reconcile_replaced_exports(&root, &index).unwrap();
    let suffix = format!("{:032x}-{}", job.0, generation.get());
    let backup_txt = root
        .join("transcriptions-remplacees")
        .join(format!("characterization-{suffix}.txt"));
    let backup_srt = root
        .join("transcriptions-remplacees")
        .join(format!("characterization-{suffix}.srt"));
    assert!(!txt.exists());
    assert_eq!(fs::read(&backup_txt).unwrap(), b"characterized text");
    assert!(!backup_srt.exists());
    assert_eq!(fs::read(&srt).unwrap(), original_srt);
    assert_eq!(persisted_file_identity(&srt).unwrap(), third_party_id);
    reconcile_replaced_exports(&root, &index).unwrap();
    assert_eq!(persisted_file_identity(&srt).unwrap(), third_party_id);
    assert_eq!(read_publication_index(&root).unwrap(), index);
    assert_eq!(
        fs::read(directory.join("CURRENT")).unwrap(),
        b"manifest.json\n"
    );
    // Explicit fixture transition: retain the third party, restore the known owned file.
    let retained_third_party = root.join("retained-third-party.srt");
    fs::rename(&srt, &retained_third_party).unwrap();
    fs::rename(&saved_owned_srt, &srt).unwrap();
    reconcile_replaced_exports(&root, &index).unwrap();
    assert!(!srt.exists());
    assert_eq!(fs::read(&backup_srt).unwrap(), original_srt);
    assert_eq!(
        persisted_file_identity(&backup_srt).unwrap(),
        original_srt_id
    );
    assert_eq!(
        persisted_file_identity(&retained_third_party).unwrap(),
        third_party_id
    );
    reconcile_replaced_exports(&root, &index).unwrap();
    assert_eq!(read_publication_index(&root).unwrap(), index);
}

#[test]
fn archive_characterization_residual_reservation_cleanup_refusal_and_retry() {
    let root = archive_characterization_root("reservation-cleanup");
    let job = JobId(0x5305);
    let generation = Generation::first();
    let index = PublicationIndex {
        version: 1,
        records: vec![PublicationRecord {
            job_id: job,
            generation,
            source_sha256: "51".repeat(32),
            export_basename: Some("characterization".into()),
            active: true,
            success_ordinal: Some(1),
        }],
    };
    write_publication_index(&root, &index).unwrap();
    let directory = generation_path(&root, job, generation);
    fs::create_dir_all(&directory).unwrap();
    fs::write(directory.join("CURRENT"), b"manifest.json\n").unwrap();
    let path = publication_reservation_path(&root, job, generation);
    fs::create_dir_all(&path).unwrap();
    let error = ArchiveStore::clear_duplicate_reservation(&root, job, generation).unwrap_err();
    assert!(
        error.starts_with("StorageUnavailable: publication reservation cleanup:"),
        "{error}"
    );
    assert!(path.is_dir());
    assert_eq!(read_publication_index(&root).unwrap(), index);
    assert_eq!(
        fs::read(directory.join("CURRENT")).unwrap(),
        b"manifest.json\n"
    );
    fs::remove_dir(&path).unwrap();
    fs::write(&path, b"residual reservation").unwrap();
    ArchiveStore::clear_duplicate_reservation(&root, job, generation).unwrap();
    assert!(!path.exists());
    ArchiveStore::clear_duplicate_reservation(&root, job, generation).unwrap();
    assert!(!path.exists());
    assert_eq!(read_publication_index(&root).unwrap(), index);
    assert_eq!(
        fs::read(directory.join("CURRENT")).unwrap(),
        b"manifest.json\n"
    );
}

#[test]
fn archive_characterization_second_external_resolution_preserves_committed_publication() {
    let root = archive_characterization_root("resolution-repeat");
    let job = JobId(0x5306);
    let generation = Generation::first();
    let (mut store, directory) = archive_characterization_pending(&root, job);
    store.prepare_publish(job, generation, 1).unwrap();
    fs::write(directory.join("CURRENT"), b"manifest.json\n").unwrap();
    ArchiveStore::resolve_import_publication(&root, job, generation).unwrap();
    let index = fs::read(publication_index_path(&root)).unwrap();
    let txt = root.join("exports/characterization.txt");
    let srt = root.join("exports/characterization.srt");
    let txt_id = persisted_file_identity(&txt).unwrap();
    let srt_id = persisted_file_identity(&srt).unwrap();
    let error = ArchiveStore::resolve_import_publication(&root, job, generation).unwrap_err();
    assert_eq!(
        error,
        "DuplicateStateChanged: publication set changed; re-import to confirm"
    );
    assert_eq!(fs::read(publication_index_path(&root)).unwrap(), index);
    assert_eq!(persisted_file_identity(&txt).unwrap(), txt_id);
    assert_eq!(persisted_file_identity(&srt).unwrap(), srt_id);
    assert_eq!(fs::read(&txt).unwrap(), b"characterized text");
    assert_eq!(
        fs::read(directory.join("CURRENT")).unwrap(),
        b"manifest.json\n"
    );
}

#[cfg(windows)]
#[test]
fn archive_characterization_partial_rtc_cleanup_survives_two_replacements_and_preserves_siblings() {
    PartialRtcCleanupFixture::new().reconcile_then_reserve_next_import();
}

#[cfg(windows)]
struct PartialRtcCleanupFixture {
    root: PathBuf,
    index: PublicationIndex,
    plans: [CleanupPlan; 2],
    preserved: [PathBuf; 2],
    missing_manifests: [PathBuf; 2],
    request: ImportRequest,
}

#[cfg(windows)]
impl PartialRtcCleanupFixture {
    fn new() -> Self {
        let root = archive_characterization_root("rtc-partial-chain");
        let destination = root.canonicalize().unwrap().to_string_lossy().into_owned();
        let generation = Generation::first();
        let source_sha256 = hex(&[0x53; 32]);
        let old = partial_rtc_treatment(&root, JobId(0x5310), generation, &source_sha256, true);
        let middle = partial_rtc_treatment(&root, JobId(0x5311), generation, &source_sha256, true);
        let current =
            partial_rtc_treatment(&root, JobId(0x5312), generation, &source_sha256, false);
        let index = partial_rtc_index(&old, &middle, &current, &source_sha256);
        write_publication_index(&root, &index).unwrap();
        let plans = [
            partial_rtc_plan(
                &root,
                &destination,
                &source_sha256,
                "rtc-a-to-b",
                &old,
                &middle,
            ),
            partial_rtc_plan(
                &root,
                &destination,
                &source_sha256,
                "rtc-b-to-c",
                &middle,
                &current,
            ),
        ];
        let request = partial_rtc_next_import(&root, destination, generation);
        Self {
            root,
            index,
            plans,
            preserved: [old.preserved, middle.preserved],
            missing_manifests: [old.manifest_path, middle.manifest_path],
            request,
        }
    }

    fn reconcile_then_reserve_next_import(self) {
        let error = reconcile_replaced_exports(&self.root, &self.index).unwrap_err();
        assert!(error.starts_with("StorageCorrupt: replaced export manifest is unavailable:"));
        write_partial_rtc_plans(&self.root, &self.plans);
        reconcile_replaced_exports(&self.root, &self.index).unwrap();
        assert_preserved_rtc_files(&self.preserved, &self.missing_manifests);
        ArchiveStore::reserve_new_import(&self.root, &self.request, &hex(&[0x54; 32])).unwrap();
        assert!(
            publication_reservation_path(&self.root, self.request.job_id, self.request.generation,)
                .exists()
        );
    }
}

#[cfg(windows)]
struct PartialRtcTreatment {
    job_id: JobId,
    generation: Generation,
    directory: PathBuf,
    directory_identity: CleanupObjectIdentity,
    transcriptions_identity: CleanupObjectIdentity,
    parent_directory: PathBuf,
    parent_identity: CleanupObjectIdentity,
    manifest_path: PathBuf,
    manifest_proof: CleanupObject,
    preserved: PathBuf,
}

#[cfg(windows)]
fn partial_rtc_treatment(
    root: &Path,
    job_id: JobId,
    generation: Generation,
    source_sha256: &str,
    remove_manifest: bool,
) -> PartialRtcTreatment {
    let directory = generation_path(root, job_id, generation);
    fs::create_dir_all(&directory).unwrap();
    let parent_directory = directory.parent().unwrap().to_path_buf();
    fs::create_dir(parent_directory.join("2")).unwrap();
    let manifest_path = directory.join("manifest.json");
    let manifest = partial_rtc_manifest(job_id, generation, source_sha256);
    fs::write(&manifest_path, serde_json::to_vec(&manifest).unwrap()).unwrap();
    let manifest_proof = capture_partial_rtc_file(root, &manifest_path, false);
    let preserved = directory.join("export.txt.pending");
    if remove_manifest {
        fs::remove_file(&manifest_path).unwrap();
        fs::write(&preserved, b"unowned bytes remain untouched").unwrap();
    }
    PartialRtcTreatment {
        job_id,
        generation,
        directory_identity: partial_rtc_directory_identity(&directory),
        transcriptions_identity: partial_rtc_directory_identity(&root.join("transcriptions")),
        parent_identity: partial_rtc_directory_identity(&parent_directory),
        directory,
        parent_directory,
        manifest_path,
        manifest_proof,
        preserved,
    }
}

#[cfg(windows)]
fn partial_rtc_manifest(
    job_id: JobId,
    generation: Generation,
    source_sha256: &str,
) -> CompleteRecord {
    CompleteRecord {
        version: 1,
        job_id,
        generation,
        source_sha256: source_sha256.into(),
        segments: 0,
        text: ArtifactRecord {
            path: "transcript.txt".into(),
            sha256: "00".repeat(32),
            bytes: 0,
        },
        srt: ArtifactRecord {
            path: "transcript.srt".into(),
            sha256: "00".repeat(32),
            bytes: 0,
        },
    }
}

#[cfg(windows)]
fn capture_partial_rtc_file(root: &Path, path: &Path, removed: bool) -> CleanupObject {
    let identity = crate::windows_file_identity::inspect(path, false).unwrap();
    let bytes = fs::read(path).unwrap();
    CleanupObject {
        relative_path: cleanup::relative_to_root(root, path).unwrap(),
        identity: CleanupObjectIdentity {
            volume_serial: identity.volume_serial,
            file_id: identity.file_id,
            is_directory: false,
        },
        sha256: Some(hex(&Sha256::digest(bytes))),
        owned: true,
        removal_intent: false,
        removed,
        error: None,
    }
}

#[cfg(windows)]
fn partial_rtc_directory_identity(path: &Path) -> CleanupObjectIdentity {
    let identity = crate::windows_file_identity::inspect(path, true).unwrap();
    CleanupObjectIdentity {
        volume_serial: identity.volume_serial,
        file_id: identity.file_id,
        is_directory: true,
    }
}

#[cfg(windows)]
fn partial_rtc_index(
    old: &PartialRtcTreatment,
    middle: &PartialRtcTreatment,
    current: &PartialRtcTreatment,
    source_sha256: &str,
) -> PublicationIndex {
    let record = |treatment: &PartialRtcTreatment, active, success_ordinal| PublicationRecord {
        job_id: treatment.job_id,
        generation: treatment.generation,
        source_sha256: source_sha256.into(),
        export_basename: Some(format!("export-{}", treatment.job_id.0)),
        active,
        success_ordinal: Some(success_ordinal),
    };
    PublicationIndex {
        version: 1,
        records: vec![
            record(old, false, 1),
            record(middle, false, 2),
            record(current, true, 3),
        ],
    }
}

#[cfg(windows)]
fn partial_rtc_plan(
    root: &Path,
    destination: &str,
    source_sha256: &str,
    cleanup_id: &str,
    old: &PartialRtcTreatment,
    successor: &PartialRtcTreatment,
) -> CleanupPlan {
    let mut removed_manifest = old.manifest_proof.clone();
    removed_manifest.removed = true;
    CleanupPlan {
        version: 1,
        cleanup_id: cleanup_id.into(),
        destination: destination.into(),
        source_path: "source.wav".into(),
        source_sha256: source_sha256.into(),
        successor: TreatmentIdentity {
            destination: destination.into(),
            job_id: successor.job_id,
            generation: successor.generation,
        },
        successor_directory: successor.directory_identity.clone(),
        successor_files: vec![successor.manifest_proof.clone()],
        successor_index: None,
        published: true,
        targets: vec![CleanupTarget {
            treatment: TreatmentIdentity {
                destination: destination.into(),
                job_id: old.job_id,
                generation: old.generation,
            },
            source_sha256: source_sha256.into(),
            ancestors: vec![
                CleanupAncestor {
                    relative_path: cleanup::relative_to_root(root, &root.join("transcriptions"))
                        .unwrap(),
                    identity: old.transcriptions_identity.clone(),
                },
                CleanupAncestor {
                    relative_path: cleanup::relative_to_root(root, &old.parent_directory).unwrap(),
                    identity: old.parent_identity.clone(),
                },
            ],
            objects: vec![
                CleanupObject {
                    relative_path: cleanup::relative_to_root(root, &old.directory).unwrap(),
                    identity: old.directory_identity.clone(),
                    sha256: None,
                    owned: true,
                    removal_intent: false,
                    removed: false,
                    error: Some("directory not empty".into()),
                },
                removed_manifest,
            ],
            container: None,
        }],
        last_error: Some("directory not empty".into()),
    }
}

#[cfg(windows)]
fn write_partial_rtc_plans(root: &Path, plans: &[CleanupPlan; 2]) {
    let directory = cleanup_plans_path(root);
    fs::create_dir_all(&directory).unwrap();
    for plan in plans {
        fs::write(
            cleanup_plan_path(root, &plan.cleanup_id),
            serde_json::to_vec(plan).unwrap(),
        )
        .unwrap();
    }
}

#[cfg(windows)]
fn partial_rtc_next_import(
    root: &Path,
    destination: String,
    generation: Generation,
) -> ImportRequest {
    ImportRequest {
        strategy: whisper_core::parakeet_session::TranscriptionStrategy::LegacyV1,
        job_id: JobId(0x5313),
        generation,
        source_path: root.join("next.wav").to_string_lossy().into_owned(),
        source_sha256: Some([0x54; 32]),
        source_samples: Some(160),
        model_path: "model.bin".into(),
        model_sha256: [0x55; 32],
        destination,
        config: whisper_core::domain::JobConfig {
            language: whisper_core::domain::LanguageChoice::Automatic,
            compute: whisper_core::domain::ComputeChoice::Auto,
        },
    }
}

#[cfg(windows)]
fn assert_preserved_rtc_files(preserved: &[PathBuf; 2], manifests: &[PathBuf; 2]) {
    for path in preserved {
        assert_eq!(fs::read(path).unwrap(), b"unowned bytes remain untouched");
    }
    for path in manifests {
        assert!(!path.exists());
    }
}
