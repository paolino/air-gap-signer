//! An in-place heapsort. For k items it makes at most 2k(1 + ⌊log2 k⌋)
//! comparisons, whatever their order: building the heap sifts at most 2
//! comparisons per level below each node, at most 2k in all, and each of
//! the k − 1 extractions sifts at most ⌊log2 k⌋ levels, 2 comparisons
//! each. So the work of sorting map keys is a known function of their
//! number, which the Pi's fuel budget is argued from
//! (`docs/dev/streaming-decoder.md`, Fuel). No allocation, no recursion.

/// Comparisons made since the start, in a counting build.
#[cfg(feature = "count-sort")]
pub static COMPARISONS: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

/// Count `n` comparisons made outside [`heapsort`] (the duplicate scan).
pub(crate) fn counted(n: usize) {
    #[cfg(feature = "count-sort")]
    COMPARISONS.fetch_add(n, core::sync::atomic::Ordering::Relaxed);
    let _ = n;
}

/// Sort `v` by `less`.
pub(crate) fn heapsort<T: Copy>(v: &mut [T], mut less: impl FnMut(&T, &T) -> bool) {
    let mut less = |x: &T, y: &T| {
        counted(1);
        less(x, y)
    };
    // A measurement build sorts nothing, so that the fuel of sorting is
    // the difference with the shipped build.
    if cfg!(feature = "measure-sort") {
        return;
    }
    let k = v.len();
    for i in (0..k / 2).rev() {
        sift(v, i, k, &mut less);
    }
    for end in (1..k).rev() {
        v.swap(0, end);
        sift(v, 0, end, &mut less);
    }
}

/// The most comparisons [`heapsort`] makes on `k` items.
#[cfg(all(test, not(feature = "measure-sort")))]
pub(crate) fn bound(k: usize) -> usize {
    if k < 2 {
        return 0;
    }
    2 * k * (1 + k.ilog2() as usize)
}

fn sift<T: Copy>(v: &mut [T], mut i: usize, end: usize, less: &mut impl FnMut(&T, &T) -> bool) {
    loop {
        let mut child = 2 * i + 1;
        if child >= end {
            return;
        }
        if child + 1 < end && less(&v[child], &v[child + 1]) {
            child += 1;
        }
        if !less(&v[i], &v[child]) {
            return;
        }
        v.swap(i, child);
        i = child;
    }
}

#[cfg(all(test, not(feature = "measure-sort")))]
mod tests {
    use super::*;
    use std::vec::Vec;

    /// Orders that stress sorting algorithms: sorted, reversed, V-shaped,
    /// organ-pipe, all equal, sawtooth, pseudo-random.
    fn orders(k: usize) -> Vec<Vec<u32>> {
        let k32 = k as u32;
        let mut seed = 0x9e37_79b9u32 ^ k32;
        let random: Vec<u32> = (0..k32)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                seed % (k32 + 1)
            })
            .collect();
        vec![
            (0..k32).collect(),
            (0..k32).rev().collect(),
            (0..k32)
                .rev()
                .step_by(2)
                .chain((0..k32).skip(1).step_by(2))
                .collect(),
            (0..k32)
                .step_by(2)
                .chain((0..k32).skip(1).step_by(2).rev())
                .collect(),
            vec![7; k],
            (0..k32).map(|i| i % 17).collect(),
            random,
        ]
    }

    #[test]
    fn sorts_within_the_comparison_bound_whatever_the_order() {
        for k in (0..=300).chain([511, 512, 1023, 1024, 1488, 2047, 2048, 4096]) {
            for mut v in orders(k) {
                let mut count = 0usize;
                heapsort(&mut v, |a, b| {
                    count += 1;
                    a < b
                });
                assert!(v.windows(2).all(|w| w[0] <= w[1]), "k={k}");
                assert!(count <= bound(k), "k={k}: {count} > {}", bound(k));
            }
        }
    }
}
