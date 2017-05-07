// Wooden Pieces
// Copyright © 2017 Bart Massey

//! Global random numbers. XXX Fast, not crypto-secure.

extern crate rand;
use self::rand::{Rng, weak_rng};

use std::cell::RefCell;

thread_local!(static RNG: RefCell<Box<Rng>> = RefCell::new(Box::new(weak_rng())));

/// Return a random number in the range [0..bound).
/// Bound should be small (less than 16 bits).
pub fn randint(bound: usize) -> usize {
    RNG.with(|r| {
        let result = (*r.borrow_mut()).next_u32() % (bound as u32);
        result as usize
    })
}

/// Shuffle the given vector. We do it faster than the
/// "good" one using standard Fisher-Yates.  Vec should be
/// small (less than 16 bits length).
pub fn shuffle<T: Copy>(vec: &mut Vec<T>) {
    RNG.with(|r| {
        let mut rng = r.borrow_mut();
        let nvec = vec.len();
        for i in 0..nvec - 1 {
            let j = i + ((*rng).next_u32() % ((nvec - i) as u32)) as usize;
            let tmp = vec[i];
            vec[i] = vec[j];
            vec[j] = tmp;
        }
    })
}
