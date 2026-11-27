use super::{
    MICROPHONE_SPECTRUM_BIN_COUNT, MICROPHONE_SPECTRUM_FFT_SIZE, MicrophoneAcquisitionContext,
    MicrophoneSpectrum, MicrophoneSpectrumUpdate, SpectrumBin,
};
use crate::domain::{Generation, JobId};
use crate::microphone::MicrophoneChoice;

#[test]
fn spectrum_contract_has_64_stable_bands() {
    assert_eq!(MICROPHONE_SPECTRUM_BIN_COUNT, 64);
    assert_eq!(MICROPHONE_SPECTRUM_FFT_SIZE, 2048);
}

#[test]
fn spectrum_validation_accepts_64_bins_and_rejects_other_lengths() {
    let mut spectrum = spectrum(1, 1_000);

    assert!(spectrum.is_valid());
    spectrum.pre_gain.pop();
    assert!(!spectrum.is_valid());
    spectrum.pre_gain.push(SpectrumBin::Silence);
    assert!(spectrum.is_valid());
}

#[test]
fn spectrum_silence_staleness_and_explicit_invalidation_stay_distinct() {
    assert_eq!(SpectrumBin::from_power(0.0), Some(SpectrumBin::Silence));
    assert_eq!(
        SpectrumBin::from_power(0.25),
        Some(SpectrumBin::MilliDb(-6_021))
    );

    let mut context = MicrophoneAcquisitionContext::new(
        JobId(1),
        Generation::first(),
        &MicrophoneChoice::Device("wasapi:mic".into()),
    );
    let fresh = MicrophoneSpectrumUpdate::Available(spectrum(1, 1_000));
    assert_eq!(context.accept_spectrum_update(&fresh, 1_200), Some(true));
    assert!(context.spectrum_visible);

    let stale = MicrophoneSpectrumUpdate::Available(spectrum(2, 1_000));
    assert_eq!(context.accept_spectrum_update(&stale, 1_501), None);
    assert!(
        context.spectrum_visible,
        "stale data does not clear newer UI state"
    );

    let unavailable = MicrophoneSpectrumUpdate::Unavailable {
        job_id: JobId(1),
        generation: Generation::first(),
        source_identity: "wasapi:mic".into(),
        sequence: 2,
        epoch: 1,
        dropped_updates: 0,
        captured_at_monotonic_ms: 1_501,
    };
    assert_eq!(
        context.accept_spectrum_update(&unavailable, 1_501),
        Some(false)
    );
    assert!(!context.spectrum_visible);
}

fn spectrum(sequence: u64, captured_at_monotonic_ms: u64) -> MicrophoneSpectrum {
    MicrophoneSpectrum {
        job_id: JobId(1),
        generation: Generation::first(),
        source_identity: "wasapi:mic".into(),
        sequence,
        epoch: 1,
        first_frame: 0,
        last_frame: MICROPHONE_SPECTRUM_FFT_SIZE,
        sample_rate_hz: 48_000,
        captured_at_monotonic_ms,
        gain_first_db: 0,
        gain_first_revision: 0,
        gain_last_db: 0,
        gain_last_revision: 0,
        mixed_gain: false,
        dropped_updates: 0,
        pre_gain: vec![SpectrumBin::MilliDb(-60_000); MICROPHONE_SPECTRUM_BIN_COUNT],
        post_gain_limiter: vec![SpectrumBin::MilliDb(-60_000); MICROPHONE_SPECTRUM_BIN_COUNT],
    }
}
