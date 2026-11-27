use super::*;

#[cfg(windows)]
pub(in crate::archive) fn attach_empty_container_proofs(
    root: &Path,
    catalog: &[PublishedImport],
    selected: &[TreatmentIdentity],
    targets: &mut [CleanupTarget],
) -> Result<(), String> {
    use crate::windows_file_identity::inspect;

    let mut jobs = selected.iter().map(|item| item.job_id).collect::<Vec<_>>();
    jobs.sort_unstable_by_key(|job_id| job_id.0);
    jobs.dedup();
    for job_id in jobs {
        let selected_generations = selected
            .iter()
            .filter(|item| item.job_id == job_id)
            .map(|item| item.generation.get())
            .collect::<std::collections::HashSet<_>>();
        let container_path = root
            .join("transcriptions")
            .join(format!("{:032x}", job_id.0));
        let entries = fs::read_dir(&container_path)
            .map_err(|error| format!("CleanupUnverified: lister le conteneur: {error}"))?;
        let mut found_generations = std::collections::HashSet::new();
        let mut eligible = true;
        for entry in entries {
            let entry =
                entry.map_err(|error| format!("CleanupUnverified: entrée conteneur: {error}"))?;
            let file_type = entry
                .file_type()
                .map_err(|error| format!("CleanupUnverified: type conteneur: {error}"))?;
            let Some(generation) = entry
                .file_name()
                .to_str()
                .and_then(|name| name.parse::<u64>().ok())
                .filter(|generation| *generation > 0)
            else {
                eligible = false;
                break;
            };
            if !file_type.is_dir()
                || file_type.is_symlink()
                || !selected_generations.contains(&generation)
                || !catalog.iter().any(|candidate| {
                    candidate.job_id == job_id
                        && candidate.generation.get() == generation
                        && candidate.verified_present
                })
            {
                eligible = false;
                break;
            }
            found_generations.insert(generation);
        }
        if !eligible || found_generations != selected_generations {
            continue;
        }
        let identity = identity_snapshot(inspect(&container_path, true)?)?;
        let relative_path = relative_to_root(root, &container_path)?;
        let Some(target_index) = targets
            .iter()
            .rposition(|target| target.treatment.job_id == job_id)
        else {
            continue;
        };
        let target = &mut targets[target_index];
        if !target.ancestors.iter().any(|ancestor| {
            ancestor.relative_path == relative_path && ancestor.identity == identity
        }) {
            return Err("CleanupUnverified: identité du conteneur absente des ancêtres".into());
        }
        target.container = Some(CleanupObject {
            relative_path,
            identity,
            sha256: None,
            owned: true,
            removal_intent: false,
            removed: false,
            error: None,
        });
    }
    Ok(())
}

#[cfg(not(windows))]
pub(in crate::archive) fn attach_empty_container_proofs(
    _root: &Path,
    _catalog: &[PublishedImport],
    _selected: &[TreatmentIdentity],
    _targets: &mut [CleanupTarget],
) -> Result<(), String> {
    Ok(())
}
