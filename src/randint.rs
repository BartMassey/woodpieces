// Wooden Pieces
// Copyright © 2017 Bart Massey

//! Generate a random integer.


extern crate rand;
pub use self::rand::{Rng, thread_rng};
use self::rand::distributions::*;

pub trait RandInt {

    /// Generate a random integer using the given RNG,
    /// in the range [0..bound).
    fn randint(&mut self, bound: usize) -> usize;
}

impl RandInt for Box<Rng> {
    fn randint(&mut self, bound: usize) -> usize {
        // XXX Gosh Rust's RNG interface is ugly.
        let between = Range::new(0, bound);
        between.ind_sample(self)
    }
}
