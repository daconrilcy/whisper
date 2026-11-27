use super::*;

#[test]
fn partial_cleanup_can_use_owned_shared_container_proof_when_all_siblings_are_removed() {
    let mut fixture = PartialRtcCleanupFixture::new();
    let target = &fixture.plans[0].targets[0];
    let job_id = target.treatment.job_id;
    let generation = target.treatment.generation;
    let destination = target.treatment.destination.clone();
    let parent_relative = target.ancestors[1].relative_path.clone();
    let parent_identity = target.ancestors[1].identity.clone();
    let generation_relative = target.objects[0].relative_path.clone();
    let parent = fixture.root.join(&parent_relative);
    let generation_path = fixture.root.join(&generation_relative);
    fs::remove_dir_all(&generation_path).unwrap();
    fs::remove_dir_all(parent.join(generation.next().unwrap().get().to_string())).unwrap();
    fs::remove_dir(&parent).unwrap();

    let target_ancestors = {
        let target = &mut fixture.plans[0].targets[0];
        target.objects[0].removed = true;
        target.objects[0].error = None;
        target.ancestors.clone()
    };
    let source_sha256 = fixture.plans[0].source_sha256.clone();
    let shared_container = CleanupObject {
        relative_path: parent_relative,
        identity: parent_identity,
        sha256: None,
        owned: true,
        removal_intent: false,
        removed: true,
        error: None,
    };
    fixture.plans[0].targets.push(CleanupTarget {
        treatment: TreatmentIdentity {
            destination,
            job_id,
            generation: generation.next().unwrap(),
        },
        source_sha256,
        ancestors: target_ancestors,
        objects: Vec::new(),
        container: Some(shared_container),
    });

    write_partial_rtc_plans(&fixture.root, &fixture.plans);
    reconcile_replaced_exports(&fixture.root, &fixture.index).unwrap();

    fixture.plans[0].targets[1]
        .container
        .as_mut()
        .unwrap()
        .owned = false;
    write_partial_rtc_plans(&fixture.root, &fixture.plans);
    assert!(reconcile_replaced_exports(&fixture.root, &fixture.index).is_err());
}

#[test]
fn partial_cleanup_can_reconcile_with_foreign_parent_entry_but_rejects_changed_identity() {
    let mut fixture = PartialRtcCleanupFixture::new();
    let target = &fixture.plans[0].targets[0];
    let parent_relative = target.ancestors[1].relative_path.clone();
    let parent_identity = target.ancestors[1].identity.clone();
    let parent = fixture.root.join(&parent_relative);
    fs::write(parent.join("foreign-entry.bin"), b"preserve this file").unwrap();
    fixture.plans[0].targets[0].container = Some(CleanupObject {
        relative_path: parent_relative,
        identity: parent_identity.clone(),
        sha256: None,
        owned: false,
        removal_intent: false,
        removed: false,
        error: Some("directory not empty".into()),
    });
    write_partial_rtc_plans(&fixture.root, &fixture.plans);

    reconcile_replaced_exports(&fixture.root, &fixture.index).unwrap();
    ArchiveStore::reserve_new_import(&fixture.root, &fixture.request, &hex(&[0x54; 32])).unwrap();

    let persisted: CleanupPlan = serde_json::from_slice(
        &fs::read(cleanup_plan_path(
            &fixture.root,
            &fixture.plans[0].cleanup_id,
        ))
        .unwrap(),
    )
    .unwrap();
    let preserved_container = persisted.targets[0].container.as_ref().unwrap();
    assert!(!preserved_container.owned);
    assert!(!preserved_container.removed);
    assert_eq!(
        preserved_container.error.as_deref(),
        Some("directory not empty")
    );
    assert_eq!(
        fs::read(parent.join("foreign-entry.bin")).unwrap(),
        b"preserve this file"
    );

    fixture.plans[0].targets[0]
        .container
        .as_mut()
        .unwrap()
        .identity
        .file_id[0] ^= 0xff;
    write_partial_rtc_plans(&fixture.root, &fixture.plans);
    assert!(reconcile_replaced_exports(&fixture.root, &fixture.index).is_err());
}
