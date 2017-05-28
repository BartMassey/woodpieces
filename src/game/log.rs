// Wood Pieces
// Copyright © 2017 Bart Massey

//! Logging functionality.

use std::fs::*;

extern crate chrono;
use self::chrono::prelude::*;

/// Log game progress here if indicated.
pub static mut LOG_FILE: Option<*mut File> = None;

/// Open a log file by path.
pub fn open_log(prefix: &str) {
    let now = UTC::now().with_timezone(&Local);
    let date = now.format("%Y%m%d-%H%M");
    let ns = now.timestamp_subsec_nanos();
    let fnm = format!("logs/{}-{}-{:X}", prefix, date, ns);
    let log_file = Box::new(File::create(fnm).expect("could not open log file"));
    unsafe{
        if LOG_FILE != None {
            panic!("tried to reopen log file")
        };
        LOG_FILE = Some(Box::into_raw(log_file));
    };
}

pub fn close_log() {
    unsafe {
        match LOG_FILE {
            Some(log_file) => {
                drop(Box::from_raw(log_file));
                LOG_FILE = None;
            },
            None => panic!("tried to close unopened log file")
        }
    }
}

/// Provide logging if log file is available.
macro_rules! logln {
    ($($a:expr),*) =>
        (unsafe{
            if let Some(log_file) = LOG_FILE {
                writeln!(&mut *log_file, $($a),*)
                    .expect("failed to write log file");
            };})
}
