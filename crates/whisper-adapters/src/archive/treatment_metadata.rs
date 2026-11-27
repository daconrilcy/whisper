use super::*;
use std::collections::HashMap;

const HISTORY_METADATA_VERSION: u32 = 1;
const HISTORY_METADATA_FILE: &str = "treatment-history.json";
const MAX_DISPLAY_NAME_CHARS: usize = 120;

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(crate) struct HistoryMetadataKey {
    pub(crate) job_id: JobId,
    pub(crate) generation: Generation,
    pub(crate) source_sha256: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
struct HistoryMetadataIndex {
    version: u32,
    records: Vec<HistoryMetadataRecord>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
struct HistoryMetadataRecord {
    job_id: JobId,
    generation: Generation,
    source_sha256: String,
    display_name: String,
    #[serde(default)]
    source_path: Option<String>,
    destination: String,
}

pub(crate) fn read_history_display_names(
    root: &Path,
) -> Result<HashMap<HistoryMetadataKey, String>, String> {
    let index = read_index(root)?;
    let mut names = HashMap::with_capacity(index.records.len());
    for record in index.records {
        let key = history_key(record.job_id, record.generation, &record.source_sha256);
        if names.insert(key, record.display_name).is_some() {
            return Err("StorageCorrupt: duplicate treatment history identity".into());
        }
    }
    Ok(names)
}

impl ArchiveStore {
    pub(crate) fn verify_history_treatment_metadata_absent(
        root: &Path,
        job_id: JobId,
        generation: Generation,
        source_sha256: &str,
    ) -> Result<(), String> {
        let index = read_index(root)?;
        if index.records.iter().any(|record| {
            record.job_id == job_id
                && record.generation == generation
                && record.source_sha256.eq_ignore_ascii_case(source_sha256)
        }) {
            return Err("CascadeRescanFailed: métadonnées du traitement toujours présentes".into());
        }
        Ok(())
    }

    pub(crate) fn remove_history_treatment_metadata(
        root: &Path,
        job_id: JobId,
        generation: Generation,
        source_sha256: &str,
    ) -> Result<(), String> {
        let _lock = Self::lock_publications(root)?;
        Self::remove_history_treatment_metadata_locked(root, job_id, generation, source_sha256)
    }

    pub(crate) fn remove_history_treatment_metadata_locked(
        root: &Path,
        job_id: JobId,
        generation: Generation,
        source_sha256: &str,
    ) -> Result<(), String> {
        let path = history_metadata_path(root);
        let mut index = read_index(root)?;
        index.records.retain(|record| {
            record.job_id != job_id
                || record.generation != generation
                || !record.source_sha256.eq_ignore_ascii_case(source_sha256)
        });
        write_replace_synced(
            &path,
            &serde_json::to_vec(&index).map_err(|error| {
                format!("StorageUnavailable: encode treatment history: {error}")
            })?,
        )
        .map_err(|error| format!("StorageUnavailable: compact treatment history: {error}"))
    }

    pub(crate) fn set_history_display_name(
        root: &Path,
        job_id: JobId,
        generation: Generation,
        source_sha256: &str,
        display_name: &str,
    ) -> Result<(), String> {
        let name = validate_display_name(display_name)?;
        let _lock = Self::lock_publications(root)?;
        let entry = Self::scan(root)?
            .into_iter()
            .find(|entry| {
                entry.job_id == job_id
                    && entry.generation == generation
                    && entry.source_sha256.eq_ignore_ascii_case(source_sha256)
            })
            .ok_or_else(|| "Le traitement a changé ou n’est plus disponible.".to_owned())?;
        let path = history_metadata_path(root);
        let mut index = read_index(root)?;
        let destination = root.to_string_lossy().into_owned();
        let record = HistoryMetadataRecord {
            job_id,
            generation,
            source_sha256: entry.source_sha256,
            display_name: name,
            source_path: entry.source_path,
            destination,
        };
        if let Some(existing) = index.records.iter_mut().find(|current| {
            current.job_id == job_id
                && current.generation == generation
                && current.source_sha256.eq_ignore_ascii_case(source_sha256)
        }) {
            *existing = record;
        } else {
            index.records.push(record);
        }
        write_replace_synced(
            &path,
            &serde_json::to_vec(&index)
                .map_err(|error| format!("StorageUnavailable: encode treatment name: {error}"))?,
        )
        .map_err(|error| format!("StorageUnavailable: save treatment name: {error}"))
    }
}

fn read_index(root: &Path) -> Result<HistoryMetadataIndex, String> {
    let path = history_metadata_path(root);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(HistoryMetadataIndex {
                version: HISTORY_METADATA_VERSION,
                records: Vec::new(),
            });
        }
        Err(error) => return Err(format!("StorageUnavailable: read treatment names: {error}")),
    };
    let index: HistoryMetadataIndex = serde_json::from_slice(&bytes)
        .map_err(|error| format!("StorageCorrupt: treatment names: {error}"))?;
    if index.version != HISTORY_METADATA_VERSION {
        return Err("StorageCorrupt: unsupported treatment history version".into());
    }
    Ok(index)
}

fn history_metadata_path(root: &Path) -> PathBuf {
    root.join(".whisper-publications")
        .join(HISTORY_METADATA_FILE)
}

pub(crate) struct PublishedHistoryArtifacts {
    pub(crate) text_path: Option<String>,
    pub(crate) output_directory: Option<String>,
    pub(crate) first_sentence_preview: Option<String>,
}

pub(crate) fn history_artifacts(root: &Path, entry: &ArchiveEntry) -> PublishedHistoryArtifacts {
    let empty = || PublishedHistoryArtifacts {
        text_path: None,
        output_directory: None,
        first_sentence_preview: None,
    };
    if !entry.complete {
        return empty();
    }
    if let Some((root, generation, manifest)) = verified_generation(root, entry) {
        if let Some(base) = entry.export_basename.as_deref()
            && let Some(external) =
                verified_external_exports(&root, &generation, entry, &manifest, base)
        {
            return external;
        }
        if let Some(internal) = verified_internal_history(&generation, &manifest) {
            return internal;
        }
    }
    verified_live_history(root, entry).unwrap_or_else(empty)
}

fn safe_export_basename(value: &str) -> bool {
    !value.is_empty()
        && value != "."
        && value != ".."
        && !value
            .chars()
            .any(|character| character.is_control() || matches!(character, '/' | '\\' | ':'))
}

fn verified_generation(
    root: &Path,
    entry: &ArchiveEntry,
) -> Option<(PathBuf, PathBuf, CompleteRecord)> {
    let root = root.canonicalize().ok()?;
    let transcriptions = root.join("transcriptions").canonicalize().ok()?;
    if !canonical_direct_child(&root, &transcriptions, "transcriptions") {
        return None;
    }
    let job_name = format!("{:032x}", entry.job_id.0);
    let job = transcriptions.join(&job_name).canonicalize().ok()?;
    if !canonical_direct_child(&transcriptions, &job, &job_name) {
        return None;
    }
    let generation_name = entry.generation.get().to_string();
    let generation = job.join(&generation_name).canonicalize().ok()?;
    if !canonical_direct_child(&job, &generation, &generation_name) {
        return None;
    }
    let manifest: CompleteRecord =
        serde_json::from_slice(&fs::read(generation.join("manifest.json")).ok()?).ok()?;
    if manifest.version != 1
        || manifest.job_id != entry.job_id
        || manifest.generation != entry.generation
        || manifest.source_sha256 != entry.source_sha256
        || manifest.text.path != "transcript.txt"
        || manifest.srt.path != "transcript.srt"
        || verify_artifact(&generation, &manifest.text).is_err()
        || verify_artifact(&generation, &manifest.srt).is_err()
    {
        return None;
    }
    Some((root, generation, manifest))
}

fn verified_live_history(root: &Path, entry: &ArchiveEntry) -> Option<PublishedHistoryArtifacts> {
    let root = root.canonicalize().ok()?;
    let transcriptions = root.join("transcriptions").canonicalize().ok()?;
    if !canonical_direct_child(&root, &transcriptions, "transcriptions") {
        return None;
    }
    let job = transcriptions
        .join(format!("{:032x}", entry.job_id.0))
        .canonicalize()
        .ok()?;
    let job_name = format!("{:032x}", entry.job_id.0);
    if !canonical_direct_child(&transcriptions, &job, &job_name) {
        return None;
    }
    let live = job.join("live").canonicalize().ok()?;
    if !canonical_direct_child(&job, &live, "live") {
        return None;
    }
    let record = super::read_verified_live_manifest(&live, entry.job_id, entry.generation).ok()?;
    if !record.mp3.sha256.eq_ignore_ascii_case(&entry.source_sha256) {
        return None;
    }
    let audio = live.join(&record.mp3.path).canonicalize().ok()?;
    let text = live.join(&record.text.path).canonicalize().ok()?;
    let subtitle = live.join(&record.srt.path).canonicalize().ok()?;
    let archived_audio = Path::new(entry.source_path.as_deref()?)
        .canonicalize()
        .ok()?;
    let archived_text = Path::new(entry.text_path.as_deref()?).canonicalize().ok()?;
    if audio.parent() != Some(live.as_path())
        || text.parent() != Some(live.as_path())
        || subtitle.parent() != Some(live.as_path())
        || audio != archived_audio
        || text != archived_text
    {
        return None;
    }
    Some(PublishedHistoryArtifacts {
        text_path: Some(text.to_string_lossy().into_owned()),
        output_directory: Some(live.to_string_lossy().into_owned()),
        first_sentence_preview: read_first_sentence_preview(&text.to_string_lossy()),
    })
}

fn verified_external_exports(
    root: &Path,
    generation: &Path,
    entry: &ArchiveEntry,
    manifest: &CompleteRecord,
    base: &str,
) -> Option<PublishedHistoryArtifacts> {
    if !safe_export_basename(base) {
        return None;
    }
    let exports = root.join("exports").canonicalize().ok()?;
    if !exports_root_is_contained(root, &exports) {
        return None;
    }
    let ownership: InstalledExportOwnership =
        serde_json::from_slice(&fs::read(installed_export_ownership_path(generation)).ok()?)
            .ok()?;
    if !matches!(ownership.version, 1..=3)
        || ownership.job_id != entry.job_id
        || ownership.generation != entry.generation
        || ownership.source_sha256 != entry.source_sha256
        || ownership.export_basename != base
        || ownership.text_sha256 != manifest.text.sha256
        || ownership.srt_sha256 != manifest.srt.sha256
    {
        return None;
    }
    let text = verify_external_export(&exports, generation, &ownership, &manifest.text, "txt");
    let subtitle = verify_external_export(&exports, generation, &ownership, &manifest.srt, "srt");
    if matches!(&text, ExportVerification::Invalid)
        || matches!(&subtitle, ExportVerification::Invalid)
    {
        return None;
    }
    let text = match text {
        ExportVerification::Verified(path) => Some(path),
        ExportVerification::Missing | ExportVerification::Invalid => None,
    };
    let subtitle = matches!(subtitle, ExportVerification::Verified(_));
    (text.is_some() || subtitle).then(|| PublishedHistoryArtifacts {
        first_sentence_preview: text.as_deref().and_then(read_first_sentence_preview),
        text_path: text,
        output_directory: Some(exports.to_string_lossy().into_owned()),
    })
}

fn exports_root_is_contained(root: &Path, exports: &Path) -> bool {
    canonical_direct_child(root, exports, "exports")
}

fn canonical_direct_child(parent: &Path, child: &Path, expected_name: &str) -> bool {
    child.parent() == Some(parent)
        && child.file_name().and_then(std::ffi::OsStr::to_str) == Some(expected_name)
}

enum ExportVerification {
    Missing,
    Verified(String),
    Invalid,
}

fn verify_external_export(
    exports: &Path,
    generation: &Path,
    ownership: &InstalledExportOwnership,
    artifact: &ArtifactRecord,
    extension: &str,
) -> ExportVerification {
    let path = exports.join(format!("{}.{}", ownership.export_basename, extension));
    if let Err(error) = fs::metadata(&path) {
        return if error.kind() == io::ErrorKind::NotFound {
            ExportVerification::Missing
        } else {
            ExportVerification::Invalid
        };
    }
    let Ok(canonical) = path.canonicalize() else {
        return ExportVerification::Invalid;
    };
    if canonical.parent() != Some(exports) || !canonical.is_file() {
        return ExportVerification::Invalid;
    }
    if crate::archive::publication::verify_owned_export(
        exports, generation, ownership, artifact, extension,
    )
    .is_err()
    {
        return ExportVerification::Invalid;
    }
    ExportVerification::Verified(canonical.to_string_lossy().into_owned())
}

fn verified_internal_history(
    generation: &Path,
    manifest: &CompleteRecord,
) -> Option<PublishedHistoryArtifacts> {
    let text = generation.join("transcript.txt").canonicalize().ok()?;
    if text.parent() != Some(generation) || !text.is_file() {
        return None;
    }
    let subtitle = generation.join("transcript.srt").canonicalize().ok()?;
    if subtitle.parent() != Some(generation)
        || !subtitle.is_file()
        || manifest.text.path != "transcript.txt"
        || manifest.srt.path != "transcript.srt"
    {
        return None;
    }
    Some(PublishedHistoryArtifacts {
        text_path: Some(text.to_string_lossy().into_owned()),
        output_directory: Some(generation.to_string_lossy().into_owned()),
        first_sentence_preview: read_first_sentence_preview(&text.to_string_lossy()),
    })
}

fn read_first_sentence_preview(path: &str) -> Option<String> {
    const READ_LIMIT: u64 = 64 * 1024;
    let file = fs::File::open(path).ok()?;
    let reader = io::BufReader::new(file.take(READ_LIMIT));
    first_sentence_from_reader(reader)
}

fn first_sentence_from_reader(reader: impl io::BufRead) -> Option<String> {
    let mut reader = reader;
    let mut first_line = None;
    let mut sentence = String::new();
    let mut line = String::new();
    loop {
        line.clear();
        if reader.read_line(&mut line).ok()? == 0 {
            break;
        }
        let value = line.trim();
        if value.is_empty() {
            continue;
        }
        first_line.get_or_insert_with(|| value.to_owned());
        if !sentence.is_empty() {
            sentence.push(' ');
        }
        sentence.push_str(value);
        if let Some((index, character)) = sentence
            .char_indices()
            .find(|(_, character)| matches!(character, '.' | '?' | '!'))
        {
            sentence.truncate(index + character.len_utf8());
            return Some(truncate_preview(sentence));
        }
    }
    first_line.map(truncate_preview)
}

fn truncate_preview(value: String) -> String {
    let mut characters = value.chars();
    let preview: String = characters.by_ref().take(240).collect();
    if characters.next().is_some() {
        format!("{preview}…")
    } else {
        preview
    }
}

fn history_key(job_id: JobId, generation: Generation, source_sha256: &str) -> HistoryMetadataKey {
    HistoryMetadataKey {
        job_id,
        generation,
        source_sha256: source_sha256.to_ascii_lowercase(),
    }
}

fn validate_display_name(value: &str) -> Result<String, String> {
    let name = value.trim();
    let length = name.chars().count();
    if length == 0 || length > MAX_DISPLAY_NAME_CHARS || name.chars().any(char::is_control) {
        return Err(
            "Le nom doit contenir de 1 à 120 caractères sans caractère de contrôle.".into(),
        );
    }
    Ok(name.to_owned())
}

#[cfg(test)]
#[path = "treatment_metadata/tests.rs"]
mod tests;
