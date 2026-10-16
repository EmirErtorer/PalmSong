//! Analysis speed. `cargo bench -p engine`.

use criterion::{Criterion, criterion_group, criterion_main};
use engine::analysis::Analyzer;
use engine::testsignals::{bass_loop, kick};

/// 30 s of kicks plus a bass line at 48 kHz stereo.
fn track() -> Vec<f32> {
    let mut audio = vec![[0.0f32; 2]; 48_000 * 30];
    for b in 0..60 {
        kick(&mut audio, b * 24_000, 0.8, 0.0);
    }
    let bass = bass_loop(4);
    for (i, f) in audio.iter_mut().enumerate() {
        let s = bass[i % bass.len()];
        f[0] += s[0] * 0.5;
        f[1] += s[1] * 0.5;
    }
    audio.into_iter().flatten().collect()
}

fn bench(c: &mut Criterion) {
    let samples = track();
    c.bench_function("analyze 30 s stereo 48 kHz", |b| {
        b.iter(|| {
            let mut a = Analyzer::new();
            for chunk in samples.chunks(8192) {
                a.push(chunk);
            }
            a.finish()
        })
    });
    let corpus = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata/corpus/flac_s24_96000.flac");
    if corpus.exists() {
        c.bench_function("decode + resample + analyze 4 s 24/96 FLAC", |b| {
            b.iter(|| engine::analysis::analyze_file(&corpus, |_| {}).unwrap())
        });
    }
}

criterion_group! {
    name = benches;
    config = Criterion::default().sample_size(20);
    targets = bench
}
criterion_main!(benches);
