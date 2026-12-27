use criterion::{black_box, criterion_group, criterion_main, Criterion, Throughput};
use kloudcode_bench::engines::traits::HashAlgo;
use sha2::{Digest, Sha256};

fn hash_bench(c: &mut Criterion) {
    let data = vec![0xABu8; 1024 * 1024]; // 1 MiB
    let mut group = c.benchmark_group("hash_1mib");
    group.throughput(Throughput::Bytes(data.len() as u64));

    group.bench_function("sha256", |b| {
        b.iter(|| {
            let mut h = Sha256::new();
            h.update(black_box(&data));
            black_box(h.finalize());
        })
    });
    group.bench_function("blake3", |b| {
        b.iter(|| black_box(blake3::hash(black_box(&data))))
    });
    group.bench_function("xxh3", |b| {
        b.iter(|| black_box(xxhash_rust::xxh3::xxh3_128(black_box(&data))))
    });
    group.finish();
    let _ = HashAlgo::Blake3;
}

criterion_group!(benches, hash_bench);
criterion_main!(benches);
