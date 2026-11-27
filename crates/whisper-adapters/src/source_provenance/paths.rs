use std::path::Path;

pub(super) fn canonical_existing_directory(path: &str) -> Result<String, String> {
    let canonical = Path::new(path)
        .canonicalize()
        .map_err(|error| format!("SourceUnavailable: canonical destination: {error}"))?;
    if !canonical.is_dir() {
        return Err("SourceUnavailable: destination is not a directory".into());
    }
    Ok(canonical.to_string_lossy().into_owned())
}

pub(super) fn canonical_existing_file(path: &str) -> Result<String, String> {
    let canonical = Path::new(path)
        .canonicalize()
        .map_err(|error| format!("SourceUnavailable: canonical audio path: {error}"))?;
    if !canonical.is_file() {
        return Err("SourceUnavailable: audio source is not a file".into());
    }
    Ok(canonical.to_string_lossy().into_owned())
}
