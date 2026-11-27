use super::*;

#[cfg(test)]
#[path = "scope/tests.rs"]
mod tests;

pub(super) fn verify_destination_scope(
    known_destinations: &[String],
    admissions: &[crate::source_provenance::SourceAdmission],
) -> Result<(), String> {
    for destination in known_destinations {
        verify_archive_scope(destination, admissions)?;
        verify_queue_scope(destination, admissions)?;
    }
    Ok(())
}

fn verify_archive_scope(
    destination: &str,
    admissions: &[crate::source_provenance::SourceAdmission],
) -> Result<(), String> {
    let archive = crate::archive::ArchiveStore::scan_read_only(Path::new(destination))?;
    for entry in archive {
        let is_indexed = admissions.iter().any(|item| {
            item.destination == destination
                && item.job_id == entry.job_id
                && item.generation == entry.generation
                && item
                    .source_sha256
                    .eq_ignore_ascii_case(&entry.source_sha256)
                && entry
                    .source_path
                    .as_deref()
                    .is_some_and(|path| source_path_matches(path, &item.source_path))
        });
        if !is_indexed {
            return Err("Portée incertaine : une ligne d’archive de destination n’a pas de référence d’admission complète".into());
        }
    }
    Ok(())
}

fn verify_queue_scope(
    destination: &str,
    admissions: &[crate::source_provenance::SourceAdmission],
) -> Result<(), String> {
    let queue = crate::queue_store::QueueStore::inspect_read_only(Path::new(destination))?;
    for entry in queue {
        let is_indexed = admissions.iter().any(|item| {
            item.destination == destination
                && item.job_id == entry.request.job_id
                && item.generation == entry.request.generation
                && source_path_matches(&entry.request.source_path, &item.source_path)
                && entry.request.source_sha256.is_some_and(|sha| {
                    let value = sha
                        .iter()
                        .map(|byte| format!("{byte:02x}"))
                        .collect::<String>();
                    item.source_sha256.eq_ignore_ascii_case(&value)
                })
        });
        if !is_indexed {
            return Err("Portée incertaine : une entrée de file de destination n’a pas de référence d’admission complète".into());
        }
    }
    Ok(())
}

pub(in crate::worker_ipc::runtime::cascade_removal) fn source_path_matches(
    left: &str,
    right: &str,
) -> bool {
    if canonical_path(left)
        .ok()
        .zip(canonical_path(right).ok())
        .is_some_and(|(left, right)| left == right)
    {
        return true;
    }
    normalize_windows_path(left) == normalize_windows_path(right)
}

fn normalize_windows_path(path: &str) -> String {
    let path = path.replace('/', "\\");
    let path = path.strip_prefix("\\\\?\\").unwrap_or(&path);
    path.to_ascii_lowercase()
}
