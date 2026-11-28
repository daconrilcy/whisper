use super::{
    MICROPHONE_SPECTRUM_BIN_COUNT, MICROPHONE_SPECTRUM_FFT_SIZE, aggregate_spectrum_bands,
};

#[test]
fn spectrum_averages_linear_power_into_localized_bands() {
    let mut bins = vec![1.0; (MICROPHONE_SPECTRUM_FFT_SIZE / 2 + 1) as usize];
    bins[24] = 17.0;

    let bands = aggregate_spectrum_bands(&bins).expect("valid PSD bins");

    assert_eq!(bands.len(), MICROPHONE_SPECTRUM_BIN_COUNT);
    assert_eq!(bands[0], 1.0);
    assert!(bands[1] > 1.0);
    assert_eq!(bands[2], 1.0);
    assert!(
        bands
            .iter()
            .enumerate()
            .all(|(index, power)| { index == 1 || (*power - 1.0).abs() < f64::EPSILON })
    );
}

#[test]
fn spectrum_uses_frequency_overlap_weights_and_rejects_invalid_psd() {
    let mut bins = vec![0.0; (MICROPHONE_SPECTRUM_FFT_SIZE / 2 + 1) as usize];
    bins[15] = 2.0;
    bins[16] = 6.0;

    let bands = aggregate_spectrum_bands(&bins).expect("valid PSD bins");

    assert_eq!(bands[0], 0.3125);
    assert_eq!(bands[1], 0.1875);
    assert_eq!(bands[2], 0.0);
    assert!(aggregate_spectrum_bands(&bins[..bins.len() - 1]).is_none());
    bins[2] = f64::NAN;
    assert!(aggregate_spectrum_bands(&bins).is_none());
}

#[test]
fn silence_and_pre_gain_post_gain_power_remain_distinct() {
    let bin_count = (MICROPHONE_SPECTRUM_FFT_SIZE / 2 + 1) as usize;
    let silence = aggregate_spectrum_bands(&vec![0.0; bin_count]).unwrap();
    assert!(silence.iter().all(|power| *power == 0.0));
    assert!(silence
        .into_iter()
        .all(|power| super::SpectrumBin::from_power(power) == Some(super::SpectrumBin::Silence)));

    let before_gain = aggregate_spectrum_bands(&vec![0.25; bin_count]).unwrap();
    let after_gain = aggregate_spectrum_bands(&vec![0.5; bin_count]).unwrap();
    assert!(before_gain.iter().all(|power| *power == 0.25));
    assert!(after_gain.iter().all(|power| *power == 0.5));
    assert_ne!(
        super::SpectrumBin::from_power(before_gain[0]),
        super::SpectrumBin::from_power(after_gain[0])
    );
}
