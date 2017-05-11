// Copyright © 2017 Bart Massey

//! Build MiniChess endgame tablebases.
//! 
//! This fragile piece of experimental code will build an
//! endgame tablebase for the collection of white and black
//! pieces specified on the command line. The tablebase
//! will be for white always on move: the board can be flipped
//! for black.
//! 
//! This code requires that the endgame tablebases for the
//! subcollections with one fewer pieces have already been
//! built and placed.
//! 
//! The code knows that capturing a king ends the game, so
//! there is no need for a single-king tablebase. Start by
//! building the two-kings tablebase.
//!
//! The algorithm used is forward transitive closure.
//!
//! ```
//! To build a tablebase T for a collection P of pieces, given tablebases
//! T[P′][S′] for all states S′ drawn from subcollections P′ of P such that
//! |P′| = |P| - 1:
//!     T ← empty
//!     open ← set of states corresponding to all arrangements
//!             of P on the board
//!     solved ← false
//!     while not solved
//!         solved ← true
//!         for s in open
//!             loss ← true
//!             max_loss ← 0
//!             for s′ in successors(s)
//!                 if s′ in T or pieces(s′) in some P′
//!                    v ← value of s′ from T or P′
//!                    if v = win(n)
//!                        loss ← false
//!                        solved ← false
//!                        T[s] = win(n + 1)
//!                        remove s from open
//!                        break
//!                    else if v = loss(n)
//!                        max_loss = max(max_loss, n+1)
//!                    else
//!                        loss ← false
//!             if loss
//!                 solved ← false
//!                 T[s] = loss(max_loss)
//!                 remove s from open
//!     return T
//! ```
//!
//! Pawn promotions are special. Build the tables with
//! one to six queens first, then one pawn, two pawns etc
//! so that promotions are handled properly: the one-more-queen
//! with one-fewer-pawns table will be required for the algorithm
//! to succeed.

