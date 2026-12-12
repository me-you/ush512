//! The compression function shared by all SIMD backends. It computes the same thing as `compress` in lib.rs, on N lanes at once.
//! Everything is `#[inline(always)]`, so it is expanded inside each CPU's `#[target_feature]` function.

use super::{Job, Lanes};
use crate::{IV, MSG_PERMUTATION, ROUNDS, VERSION};

/// Message word order for each round r (the permutation is precomputed).
const SCHEDULE: [[usize; 16]; ROUNDS] = {
    let mut s = [[0usize; 16]; ROUNDS];
    let mut i = 0;
    while i < 16 {
        s[0][i] = i;
        i += 1;
    }
    let mut r = 1;
    while r < ROUNDS {
        let mut i = 0;
        while i < 16 {
            s[r][i] = s[r - 1][MSG_PERMUTATION[i]];
            i += 1;
        }
        r += 1;
    }
    s
};

#[inline(always)]
unsafe fn g<V: Lanes>(s: &mut [V; 16], a: usize, b: usize, c: usize, d: usize, mx: V, my: V) {
    s[a] = s[a].add(s[b]).add(mx);
    s[d] = s[d].xor(s[a]).rot32();
    s[c] = s[c].add(s[d]);
    s[b] = s[b].xor(s[c]).rot24();
    s[a] = s[a].add(s[b]).add(my);
    s[d] = s[d].xor(s[a]).rot16();
    s[c] = s[c].add(s[d]);
    s[b] = s[b].xor(s[c]).rot63();
}

#[inline(always)]
unsafe fn compress<V: Lanes>(cv: &[V; 8], m: &[V; 16], counter: V, block_len: V, flags: V) -> [V; 8] {
    let mut s = [
        cv[0],
        cv[1],
        cv[2],
        cv[3],
        cv[4],
        cv[5],
        cv[6],
        cv[7],
        V::splat(IV[0]),
        V::splat(IV[1]),
        V::splat(IV[2]),
        V::splat(IV[3]),
        counter,
        V::splat(VERSION),
        block_len,
        flags,
    ];
    for sc in SCHEDULE.iter() {
        g(&mut s, 0, 4, 8, 12, m[sc[0]], m[sc[1]]);
        g(&mut s, 1, 5, 9, 13, m[sc[2]], m[sc[3]]);
        g(&mut s, 2, 6, 10, 14, m[sc[4]], m[sc[5]]);
        g(&mut s, 3, 7, 11, 15, m[sc[6]], m[sc[7]]);
        g(&mut s, 0, 5, 10, 15, m[sc[8]], m[sc[9]]);
        g(&mut s, 1, 6, 11, 12, m[sc[10]], m[sc[11]]);
        g(&mut s, 2, 7, 8, 13, m[sc[12]], m[sc[13]]);
        g(&mut s, 3, 4, 9, 14, m[sc[14]], m[sc[15]]);
    }
    [
        s[0].xor(s[8]),
        s[1].xor(s[9]),
        s[2].xor(s[10]),
        s[3].xor(s[11]),
        s[4].xor(s[12]),
        s[5].xor(s[13]),
        s[6].xor(s[14]),
        s[7].xor(s[15]),
    ]
}

/// Gathers the same field of N jobs into one vector (missing lanes are 0).
#[inline(always)]
unsafe fn gather<V: Lanes, F: Fn(&Job) -> u64>(jobs: &[Job], f: F) -> V {
    let mut tmp = [0u64; 8];
    for (t, j) in tmp.iter_mut().zip(jobs) {
        *t = f(j);
    }
    V::load(&tmp)
}

#[inline(always)]
pub(crate) unsafe fn compress_jobs<V: Lanes>(jobs: &[Job], out: &mut [[u64; 8]]) {
    debug_assert!(V::N <= 8);
    for (jc, oc) in jobs.chunks(V::N).zip(out.chunks_mut(V::N)) {
        let cv: [V; 8] = core::array::from_fn(|i| gather(jc, |j| j.cv[i]));
        let m: [V; 16] = core::array::from_fn(|i| gather(jc, |j| j.block[i]));
        let counter = gather(jc, |j| j.counter);
        let block_len = gather(jc, |j| j.block_len);
        let flags = gather(jc, |j| j.flags);
        let r = compress(&cv, &m, counter, block_len, flags);
        let mut tmp = [0u64; 8];
        for (i, v) in r.iter().enumerate() {
            v.store(&mut tmp);
            for (o, t) in oc.iter_mut().zip(&tmp) {
                o[i] = *t;
            }
        }
    }
}
