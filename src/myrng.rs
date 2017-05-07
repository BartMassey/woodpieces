// Wooden Pieces
// Copyright © 2017 Bart Massey

//! Global random numbers. XXX Fast, not crypto-secure.

extern crate rand;
use self::rand::{Rng, weak_rng};
use self::rand::distributions::*;

use std::cell::RefCell;

thread_local!(static RNG: RefCell<Box<Rng>> = RefCell::new(Box::new(weak_rng())));

pub fn randint(bound: usize) -> usize {
    RNG.with(|r| {
        // XXX Gosh Rust's RNG interface is ugly.
        let between = Range::new(0, bound);
        between.ind_sample(&mut *r.borrow_mut())
    })
}

pub fn shuffle<T>(vec: &mut Vec<T>) {
    RNG.with(|r| {
        (&mut *r.borrow_mut()).shuffle(vec)
    })
}

