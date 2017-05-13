// Wooden Pieces
// Copyright © 2017 Bart Massey

//! Global random numbers. Terrible LCG PRNG because Rust
//! and global state.
//! http://nuclear.llnl.gov/CNP/rng/rngman/node4.html
//! XXX Not at all thread safe.
//! XXX Fast, not crypto-secure.

extern crate rand;

static mut STATE: u64 = 0x123456789abcdef0u64;

/// Produce a 48-bit pseudo-random integer.
fn random() -> u64 {
    unsafe {
        let tmp =
          STATE.wrapping_mul(2862933555777941757u64) + 3037000493u64;
        STATE = tmp;
        tmp >> 16
    }
}

/// Return a white 64-bit random number.
pub fn random64() -> u64 {
    (random() << 32) | (random() >> 32)
}

/// Set the PRNG seed to a known value.
#[allow(dead_code)]
pub fn srandom(seed: u64) {
    unsafe {STATE = seed}
}

/// Set the PRNG seed to a system-derived value.
#[allow(dead_code)]
pub fn seed() {
    unsafe {STATE = rand::random()};
}

/// Return a random number in the range [0..bound).
/// Bound should be small (less than 16 bits).
pub fn randint(bound: usize) -> usize {
    self::random() as usize % bound
}

/// Shuffle the given vector. We do it faster than the
/// "good" one using standard Fisher-Yates.  Vec should be
/// smallish (less than 16 bits length).
pub fn shuffle<T: Copy>(vec: &mut Vec<T>) {
    let nvec = vec.len();
    for i in 0..nvec - 1 {
        let j = i + randint(nvec - i);
        let tmp = vec[i];
        vec[i] = vec[j];
        vec[j] = tmp;
    }
}

#[test]
fn shuffle_test() {
    let mut ints = Vec::new();
    for i in 0..100 {
        ints.push(i as u16);
    };
    let mut shuffled = ints.clone();
    shuffle(&mut shuffled);
    shuffled.sort();
    assert!(ints == shuffled);
}
