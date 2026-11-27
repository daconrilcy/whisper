fn compile_copy_resume_worker(root: &Path, ready: &Path, release: &Path) -> PathBuf {
    let source = root.join("r7-resume-worker.rs");
    let executable = root.join("r7-resume-worker.exe");
    let ready = serde_json::to_string(&ready.to_string_lossy().to_string()).unwrap();
    let release = serde_json::to_string(&release.to_string_lossy().to_string()).unwrap();
    let program = r#"
use std::{io::{self, BufRead, Write}, thread, time::Duration};
const READY: &str = __READY__;
const RELEASE: &str = __RELEASE__;
fn field(line: &str, name: &str) -> String {
    let token = format!("\"{name}\":");
    line.split_once(&token).expect("wire field").1.trim_start()
        .chars().take_while(|c| c.is_ascii_digit()).collect()
}
fn emit(body: String) { println!("{{\"version\":2,\"message\":{{{body}}}}}"); io::stdout().flush().unwrap(); }
fn main() {
    let start = io::stdin().lock().lines().next().unwrap().unwrap();
    let job = field(&start, "job_id");
    let generation = field(&start, "generation");
    let instance = field(&start, "instance_id");
    let samples = field(&start, "expected_source_samples");
    emit(format!("\"Ready\":{{\"job_id\":{job},\"generation\":{generation},\"instance_id\":{instance},\"backend\":\"Cpu\"}}"));
    std::fs::write(READY, b"ready").unwrap();
    while !std::path::Path::new(RELEASE).is_file() { thread::sleep(Duration::from_millis(5)); }
    emit(format!("\"Segment\":{{\"job_id\":{job},\"generation\":{generation},\"instance_id\":{instance},\"segment_id\":1,\"range\":{{\"start_sample\":0,\"end_sample\":16000,\"sample_rate_hz\":16000}},\"text\":\"r7 confirmed transcript\"}}"));
    emit(format!("\"Segment\":{{\"job_id\":{job},\"generation\":{generation},\"instance_id\":{instance},\"segment_id\":2,\"range\":{{\"start_sample\":16000,\"end_sample\":{samples},\"sample_rate_hz\":16000}},\"text\":\"r7 resumed transcript\"}}"));
    emit(format!("\"Progress\":{{\"job_id\":{job},\"generation\":{generation},\"instance_id\":{instance},\"completed_samples\":{samples},\"total_samples\":{samples}}}"));
    emit(format!("\"End\":{{\"job_id\":{job},\"generation\":{generation},\"instance_id\":{instance},\"last_sequence\":2,\"last_offset\":{samples}}}"));
}
"#
            .replace("__READY__", &ready)
            .replace("__RELEASE__", &release);
    std::fs::write(&source, program).unwrap();
    let output = Command::new("rustc")
        .args(["--edition=2021", "--crate-name", "whisper_r7_resume_worker"])
        .arg(&source)
        .arg("-o")
        .arg(&executable)
        .output()
        .expect("compile deterministic R7 resume worker");
    assert!(
        output.status.success(),
        "rustc fake worker failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    executable
}

fn write_copy_resume_wav(path: &Path, samples: u32) {
    use std::io::Write;
    let data_bytes = samples * 2;
    let mut file = std::fs::File::create(path).unwrap();
    file.write_all(b"RIFF").unwrap();
    file.write_all(&(36 + data_bytes).to_le_bytes()).unwrap();
    file.write_all(b"WAVEfmt ").unwrap();
    file.write_all(&16_u32.to_le_bytes()).unwrap();
    file.write_all(&1_u16.to_le_bytes()).unwrap();
    file.write_all(&1_u16.to_le_bytes()).unwrap();
    file.write_all(&16_000_u32.to_le_bytes()).unwrap();
    file.write_all(&32_000_u32.to_le_bytes()).unwrap();
    file.write_all(&2_u16.to_le_bytes()).unwrap();
    file.write_all(&16_u16.to_le_bytes()).unwrap();
    file.write_all(b"data").unwrap();
    file.write_all(&data_bytes.to_le_bytes()).unwrap();
    file.write_all(&vec![0_u8; data_bytes as usize]).unwrap();
}

fn copy_resume_request(
    job_id: JobId,
    source: &Path,
    destination: &Path,
    model: &Path,
    model_sha256: [u8; 32],
) -> ImportRequest {
    ImportRequest {
        strategy: whisper_core::parakeet_session::TranscriptionStrategy::LegacyV1,
        job_id,
        generation: Generation::first(),
        source_path: source.to_string_lossy().into_owned(),
        source_sha256: None,
        source_samples: None,
        model_path: model.to_string_lossy().into_owned(),
        model_sha256,
        destination: destination.to_string_lossy().into_owned(),
        config: JobConfig {
            language: LanguageChoice::Automatic,
            compute: ComputeChoice::Cpu,
        },
    }
}

fn copy_resume_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn copy_resume_generation_path(root: &Path, job_id: JobId, generation: Generation) -> PathBuf {
    root.join("transcriptions")
        .join(format!("{:032x}", job_id.0))
        .join(generation.get().to_string())
}

#[test]
#[cfg_attr(
    not(feature = "native-tests"),
    ignore = "requires models/ggml-large-v3-turbo.bin and the guarded R7 execution root"
)]
fn r7_restart_resume_integrates_copy_crash_dialog_queue_and_publication() {
    let repository = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let model = repository.join("models/ggml-large-v3-turbo.bin");
    let root = test_artifact_root("r7-integrated-copy-resume").join(format!(
        "{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&root).unwrap();
    run_integrated_copy_resume_case(&root, false, &model);
    run_integrated_copy_resume_case(&root, true, &model);
    crate::archive::clear_copy_fallback_publication_cut();
    std::fs::remove_dir_all(root).unwrap();
}

