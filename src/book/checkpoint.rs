// Copyright © 2026 Bart Massey
// [This program is licensed under the "MIT License"]
// Please see the file COPYING in the source
// distribution of this software for license terms.

//! The coordinator journals its decisions and worker results.
//! A start allocates child IDs in algebraic order. Scores can
//! arrive in any order. Recording both preserves that order
//! across restarts without saving engine tables.

use super::{Id, Value, parallel::Build};
use crate::game::{Black, Eval, White};
use anyhow::{Context, Result, bail, ensure};
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::Path;

#[derive(Clone, Copy)]
pub(super) enum Event {
    Expand(usize, Id),
    ExtendBest,
    Score(Id, Value, usize),
}

impl Event {
    fn parse(line: &str) -> Result<Self> {
        let fields: Vec<_> = line.split_whitespace().collect();
        Ok(match fields.as_slice() {
            ["extend-best"] => Self::ExtendBest,
            ["expand", opening, id] => Self::Expand(opening.parse()?, id.parse()?),
            ["score", id, score, nodes] => {
                let value = match *score {
                    "W" => Value::win(White),
                    "B" => Value::win(Black),
                    cp => Value::estimate(i32::from(cp.parse::<i16>()?)),
                };
                Self::Score(id.parse()?, value, nodes.parse()?)
            }
            _ => bail!("invalid checkpoint record"),
        })
    }
}

pub(super) struct Checkpoint(File);

impl Checkpoint {
    pub(super) fn open(
        out: &Path,
        depth: usize,
        eval: Eval,
        resume: bool,
    ) -> Result<(Self, Build)> {
        let path = out.join("checkpoint.tsv");
        let mut file = OpenOptions::new()
            .read(true)
            .append(true)
            .create_new(!resume)
            .open(&path)
            .with_context(|| format!("opening {}", path.display()))?;
        file.try_lock().context("locking book checkpoint")?;
        let mut build = Build::new();
        // Include the effective evaluation, not just a filename
        // whose contents could change between builds.
        let header = format!("relative-v1\t{depth}\t{eval:?}");
        if resume {
            let mut text = String::new();
            file.read_to_string(&mut text)?;
            // An interrupted append can leave a partial last line.
            let end = text.rfind('\n').context("missing checkpoint header")? + 1;
            let mut lines = text[..end].lines();
            ensure!(
                lines.next() == Some(header.as_str()),
                "checkpoint version, search depth or evaluation differs"
            );
            for (i, line) in lines.enumerate() {
                Event::parse(line)
                    .and_then(|event| build.apply(event))
                    .with_context(|| format!("checkpoint line {}", i + 2))?;
            }
            if end != text.len() {
                file.set_len(end as u64)?;
            }
        } else {
            writeln!(file, "{header}")?;
            file.sync_data()?;
        }
        Ok((Self(file), build))
    }

    pub(super) fn record(&mut self, event: Event) -> Result<()> {
        match event {
            Event::ExtendBest => writeln!(self.0, "extend-best")?,
            Event::Expand(opening, id) => writeln!(self.0, "expand\t{opening}\t{id}")?,
            Event::Score(id, score, nodes) => writeln!(self.0, "score\t{id}\t{score}\t{nodes}")?,
        }
        self.0.sync_data()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::book::book_eval;
    use std::fs;

    #[test]
    fn replay_checks_configuration_and_recovers_partial_writes() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("book-replay-{}", std::process::id()));
        fs::create_dir(&dir)?;
        let eval = book_eval(Eval::default());
        let (mut log, _) = Checkpoint::open(&dir, 3, eval, false)?;
        log.record(Event::Expand(0, 1))?;
        log.record(Event::Score(8, Value::estimate(-3), 7))?;
        assert!(Checkpoint::open(&dir, 3, eval, true).is_err());
        let size = log.0.metadata()?.len();
        write!(log.0, "score\t9")?;
        drop(log);

        assert!(Checkpoint::open(&dir, 4, eval, true).is_err());
        let mut other = eval;
        other.deterministic = false;
        assert!(Checkpoint::open(&dir, 3, other, true).is_err());
        let (mut log, mut state) = Checkpoint::open(&dir, 3, eval, true)?;
        assert_eq!(log.0.metadata()?.len(), size);
        assert!(state.apply(Event::Score(8, Value::estimate(0), 1)).is_err());
        log.record(Event::Score(9, Value::win(Black), 17))?;
        drop(log);
        let (log, _) = Checkpoint::open(&dir, 3, eval, true)?;
        drop(log);
        fs::remove_dir_all(dir)?;
        Ok(())
    }
}
