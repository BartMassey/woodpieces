// Copyright © 2026 Bart Massey
// [This program is licensed under the "MIT License"]
// Please see the file COPYING in the source
// distribution of this software for license terms.

//! Play many engine-against-engine games and record them.
//!
//! `self-play` is a stripped-down IMCS server that starts
//! its own games. For each game it listens on a fresh local
//! port and runs two `woodpieces` processes: one offers a
//! game as White and the other accepts it as Black, each
//! playing the given player against the server through the
//! usual IMCS client. The server relays the moves, keeps
//! the position so that it can send it with each move
//! request and see when the game is over, and times both
//! sides.
//!
//! An illegal move is a failed game. When a game clock is
//! set, running out of time is a loss. The trace records
//! the losing side as `timeout=W` or `timeout=B` and omits
//! any move received after the flag fell.
//!
//! # Trace Format
//!
//! The trace file has one line per game: the result (`W`,
//! `B` or `D`), the seconds used by White and by Black, then
//! the moves:
//!
//! ```text
//! D 41.2 40.7 b2-b3 d5-d4 ...
//! ```
//!
//! Games played with weights files given, by option or by
//! schedule, record them after the times; games from a
//! schedule record their line number in it, counting from 0;
//! and games from a starting position record the number of
//! moves, at the start of the move list, that set it up:
//!
//! ```text
//! W 38.0 39.2 game=17 white=evals/a.toml black=evals/b.toml start=6 b2-b3 ...
//! ```
//!
//! Games are appended to the trace file as they finish, so a
//! rerun with the same file plays only the games still
//! missing.
//!
//! # Schedules
//!
//! With `--schedule FILE`, each line of the file is one game:
//! White's weights file, then Black's, with `-` for the
//! engine's default weights, then optionally the moves from
//! the initial position to the game's starting position.
//! The engines start from that position (`woodpieces
//! --posn`); their clocks start there too.

#[allow(unused_macros)]
#[macro_use]
pub mod game;
pub use crate::game::*;

use anyhow::{Context, bail};
use getopts::Options;

use std::env;
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio, exit};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

/// How games are run.
struct Config {
    /// The `woodpieces` executable.
    engine: PathBuf,
    /// The player both engines use, as `woodpieces` takes
    /// it: `id:1.5`, say.
    player: String,
    /// The endgame table directory the engines use, if any.
    tablebase: Option<String>,
    /// Time per side for the entire game, if enforced.
    clock: Option<Duration>,
    /// Longest wait for an engine to connect or move.
    timeout: Duration,
    /// Directory for the engines' standard error, if any.
    log_dir: Option<PathBuf>,
}

/// One finished game.
struct Record {
    /// The winner, or `None` for a draw.
    winner: Option<Color>,
    /// Side that ran out of time, if any.
    timeout: Option<Color>,
    /// Time used by White and by Black.
    used: [Duration; 2],
    /// The moves played.
    moves: Vec<Move>,
    /// The game's line in the schedule, if any.
    scheduled: Option<usize>,
    /// The weights files of White's and Black's engines, if
    /// not the default weights.
    evals: [Option<String>; 2],
    /// The number of moves, at the start of `moves`, that set
    /// up the starting position.
    start: usize,
}

impl fmt::Display for Record {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let result = match self.winner {
            Some(color) => color.to_string(),
            None => "D".to_string(),
        };
        write!(
            f,
            "{} {:.3} {:.3}",
            result,
            self.used[0].as_secs_f64(),
            self.used[1].as_secs_f64(),
        )?;
        if let Some(n) = self.scheduled {
            write!(f, " game={}", n)?;
        }
        for (side, eval) in ["white", "black"].iter().zip(&self.evals) {
            if let Some(path) = eval {
                write!(f, " {}={}", side, path)?;
            }
        }
        if self.start > 0 {
            write!(f, " start={}", self.start)?;
        }
        if let Some(side) = self.timeout {
            write!(f, " timeout={}", side)?;
        }
        for m in &self.moves {
            write!(f, " {}", m)?;
        }
        Ok(())
    }
}

/// The engine processes of one game. Any still running
/// when this is dropped are killed.
struct Engines(Vec<Child>);

impl Drop for Engines {
    fn drop(&mut self) {
        for child in &mut self.0 {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Engines {
    /// Fail if any engine has exited.
    fn check_running(&mut self) -> anyhow::Result<()> {
        for child in &mut self.0 {
            if let Some(status) = child.try_wait()? {
                bail!("engine exited early: {}", status);
            }
        }
        Ok(())
    }

    /// Give the engines up to `grace` to exit by themselves.
    fn finish(&mut self, grace: Duration) {
        let deadline = Instant::now() + grace;
        while Instant::now() < deadline {
            let exited = |child: &mut Child| matches!(child.try_wait(), Ok(Some(_)));
            if self.0.iter_mut().all(exited) {
                return;
            }
            thread::sleep(Duration::from_millis(20));
        }
    }
}

/// A connected IMCS client.
struct Client {
    writer: TcpStream,
    reader: BufReader<TcpStream>,
}

impl Client {
    /// Set up a client on a newly accepted connection.
    fn new(stream: TcpStream, timeout: Duration) -> io::Result<Client> {
        stream.set_nonblocking(false)?;
        stream.set_read_timeout(Some(timeout))?;
        stream.set_nodelay(true)?;
        let reader = BufReader::new(stream.try_clone()?);
        Ok(Client {
            writer: stream,
            reader,
        })
    }

    /// Send a line.
    fn send(&mut self, line: &str) -> io::Result<()> {
        self.writer.write_all(format!("{}\r\n", line).as_bytes())
    }

    /// A late reply cannot win, even if it was already
    /// buffered when we checked the clock. Bound the socket
    /// wait too, so a silent engine loses on time.
    fn receive_move(
        &mut self,
        start: Instant,
        left: Option<Duration>,
    ) -> anyhow::Result<Option<String>> {
        let Some(left) = left else {
            return self.receive().map(Some);
        };
        loop {
            let wait = left.saturating_sub(start.elapsed());
            if wait.is_zero() {
                return Ok(None);
            }
            self.reader.get_ref().set_read_timeout(Some(wait))?;
            let mut line = String::new();
            let read = self.reader.read_line(&mut line);
            if start.elapsed() >= left {
                return Ok(None);
            }
            match read {
                Ok(0) => bail!("client disconnected"),
                Ok(_) if line.trim().is_empty() => continue,
                Ok(_) => return Ok(Some(line.trim().to_string())),
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) =>
                {
                    continue;
                }
                Err(e) => return Err(e.into()),
            }
        }
    }

    /// Receive the next nonempty line, without its line
    /// ending.
    fn receive(&mut self) -> anyhow::Result<String> {
        loop {
            let mut line = String::new();
            if self.reader.read_line(&mut line)? == 0 {
                bail!("client disconnected");
            }
            let line = line.trim();
            if !line.is_empty() {
                return Ok(line.to_string());
            }
        }
    }

    /// Greet the client and read its offer or acceptance of
    /// game `game_id`. Returns the color it will play.
    fn greet(&mut self, game_id: usize) -> anyhow::Result<Color> {
        self.send("100 imcs 2.5")?;
        let me = self.receive()?;
        let ["me", name, _] = me.split_whitespace().collect::<Vec<_>>()[..] else {
            bail!("expected me, got {:?}", me);
        };
        self.send(&format!("201 hello {}", name))?;
        let request = self.receive()?;
        match request.split_whitespace().collect::<Vec<_>>()[..] {
            ["offer", "W"] => {
                self.send(&format!(
                    "103 {} game waiting for offer acceptance",
                    game_id
                ))?;
                Ok(White)
            }
            ["accept", id] if id == game_id.to_string() => Ok(Black),
            _ => bail!("unexpected request {:?}", request),
        }
    }
}

/// Show a clock time as IMCS does: `01:00.000`.
fn show_clock(t: Option<Duration>) -> String {
    let Some(t) = t else {
        return "-".into();
    };
    let ms = t.as_millis();
    format!("{:02}:{:06.3}", ms / 60_000, (ms % 60_000) as f64 / 1000.0)
}

/// Start the engine that plays `color` in game `game_id`,
/// with the given player arguments.
fn spawn(config: &Config, game_id: usize, color: Color, players: &[&str]) -> anyhow::Result<Child> {
    let mut command = Command::new(&config.engine);
    command
        .arg("--quiet")
        .args(players)
        .stdin(Stdio::null())
        .stdout(Stdio::null());
    if let Some(dir) = &config.tablebase {
        command.arg("--tablebase").arg(dir);
    }
    let stderr = match &config.log_dir {
        Some(dir) => Stdio::from(File::create(
            dir.join(format!("{}-{}.log", game_id, color)),
        )?),
        None => Stdio::null(),
    };
    command.stderr(stderr);
    command
        .spawn()
        .with_context(|| format!("could not run {}", config.engine.display()))
}

/// Accept the two engines' connections and greet them.
/// Returns the clients, White's first.
fn connect(
    listener: &TcpListener,
    engines: &mut Engines,
    config: &Config,
    game_id: usize,
) -> anyhow::Result<[Client; 2]> {
    listener.set_nonblocking(true)?;
    let deadline = Instant::now() + config.timeout;
    let mut clients: [Option<Client>; 2] = [None, None];
    while clients.iter().any(Option::is_none) {
        match listener.accept() {
            Ok((stream, _)) => {
                let mut client = Client::new(stream, config.timeout)?;
                let color = client.greet(game_id)?;
                if clients[color as usize].replace(client).is_some() {
                    bail!("two clients for {}", color);
                }
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                engines.check_running()?;
                if Instant::now() > deadline {
                    bail!("engines did not connect");
                }
                thread::sleep(Duration::from_millis(10));
            }
            Err(e) => return Err(e.into()),
        }
    }
    let [Some(white), Some(black)] = clients else {
        unreachable!()
    };
    Ok([white, black])
}

/// One game to play: the weights files for White's and
/// Black's engines, if not the default weights, the game's
/// line in the schedule, if any, and the moves to its
/// starting position.
#[derive(Clone)]
struct Pairing {
    evals: [Option<String>; 2],
    scheduled: Option<usize>,
    start: Vec<Move>,
}

/// Resolve each starting move in the position reached by
/// its predecessors. The last must leave the game going.
fn starting_moves(words: &[&str]) -> Option<Vec<Move>> {
    let mut posn = Posn::initial();
    let mut moves = Vec::new();
    for word in words {
        let m = posn.parse_move(word)?;
        if posn.make_move(&m).0.is_some() {
            return None;
        }
        moves.push(m);
    }
    Some(moves)
}

/// Scheduled moves must carry the right pieces when replayed
/// on a fresh board. Also check that the whole line unwinds,
/// including the incremental position hash.
#[test]
fn replay_starting_moves() {
    assert!(starting_moves(&["a2-a3", "b2-b3"]).is_none());
    for line in include_str!("../testing/starts-1.txt").lines() {
        let words: Vec<_> = line.split_whitespace().collect();
        let moves = starting_moves(&words).unwrap();
        let mut posn = Posn::initial();
        let mut history = Vec::new();
        for m in &moves {
            let (result, undo) = posn.make_move(m);
            assert_eq!(result, None);
            assert_eq!(posn.hash, posn.zobrist_hash());
            assert_eq!(posn.npieces, posn.board.piece_count());
            assert_eq!(posn.board.move_count(posn.on_move), posn.movegen().len());
            history.push(undo);
        }
        for (m, undo) in moves.iter().zip(history).rev() {
            posn.unmake_move(m, &undo);
            assert_eq!(posn.hash, posn.zobrist_hash());
        }
        assert!(posn == Posn::initial(), "{line}");
    }
}

/// Read a schedule: each line names White's weights file,
/// then Black's, with `-` for the default weights, then the
/// moves to the starting position, if any.
fn read_schedule(path: &Path) -> anyhow::Result<Vec<Pairing>> {
    let text = fs::read_to_string(path)
        .with_context(|| format!("could not read schedule {}", path.display()))?;
    let mut pairings = Vec::new();
    for (i, line) in text.lines().filter(|l| !l.trim().is_empty()).enumerate() {
        let words: Vec<&str> = line.split_whitespace().collect();
        let [white, black, ..] = words[..] else {
            bail!("{}: bad schedule line {:?}", path.display(), line);
        };
        let Some(start) = starting_moves(&words[2..]) else {
            bail!("{}: bad starting moves in {:?}", path.display(), line);
        };
        let eval = |name: &str| -> anyhow::Result<Option<String>> {
            if name == "-" {
                return Ok(None);
            }
            Eval::load(name).map_err(|e| anyhow::anyhow!("{}: {}", name, e))?;
            Ok(Some(name.to_string()))
        };
        pairings.push(Pairing {
            evals: [eval(white)?, eval(black)?],
            scheduled: Some(i),
            start,
        });
    }
    Ok(pairings)
}

/// The schedule lines of the games already in a trace.
fn scheduled_games(trace: &str) -> Vec<usize> {
    trace
        .lines()
        .filter_map(|line| {
            line.split_whitespace()
                .find_map(|w| w.strip_prefix("game="))
                .and_then(|n| n.parse().ok())
        })
        .collect()
}

/// Play game `game_id` and return its record.
fn play(config: &Config, game_id: usize, pairing: &Pairing) -> anyhow::Result<Record> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    let offer = format!("offer:selfplay:white:127.0.0.1:{}", port);
    let accept = format!("accept:{}:selfplay:black:127.0.0.1:{}", game_id, port);
    let mut white_args = vec!["--white", &config.player, "--black", &offer];
    let mut black_args = vec!["--white", &accept, "--black", &config.player];
    if let Some(path) = &pairing.evals[0] {
        white_args.extend(["--eval", path]);
    }
    if let Some(path) = &pairing.evals[1] {
        black_args.extend(["--eval", path]);
    }
    let mut posn = Posn::initial();
    for m in &pairing.start {
        posn.make_move(m);
    }
    let posn_file = match pairing.start.is_empty() {
        true => None,
        false => Some(PosnFile::new(&posn, game_id)?),
    };
    if let Some(PosnFile(path)) = &posn_file {
        let path = path.to_str().expect("non-UTF-8 temporary path");
        white_args.extend(["--posn", path]);
        black_args.extend(["--posn", path]);
    }
    let mut engines = Engines(Vec::new());
    engines.0.push(spawn(config, game_id, White, &white_args)?);
    engines.0.push(spawn(config, game_id, Black, &black_args)?);

    let mut clients = connect(&listener, &mut engines, config, game_id)?;
    let clock = show_clock(config.clock);
    clients[0].send(&format!("105 W {} {} game starts", clock, clock))?;
    clients[1].send(&format!("106 B {} {} game starts", clock, clock))?;

    let mut used = [Duration::ZERO; 2];
    let mut timeout = None;
    let mut moves = pairing.start.clone();
    let winner = loop {
        let side = posn.on_move;
        let (me, them) = (side as usize, side.opponent() as usize);
        // A side with no legal move loses.
        let legal = posn.movegen();
        if legal.is_empty() {
            break Some(side.opponent());
        }
        let remaining = |i: usize| config.clock.map(|time| time.saturating_sub(used[i]));
        let client = &mut clients[me];
        client.send("")?;
        for line in posn.to_string().lines() {
            client.send(line)?;
        }
        client.send("")?;
        let left = remaining(me);
        let request = format!("? {} {}", show_clock(left), show_clock(remaining(them)));
        let start = Instant::now();
        client.send(&request)?;
        let reply = client
            .receive_move(start, left)
            .with_context(|| format!("waiting for {} to move", side))?;
        let Some(reply) = reply else {
            used[me] = config.clock.unwrap();
            timeout = Some(side);
            break Some(side.opponent());
        };
        used[me] += start.elapsed();
        let Some(m) = legal.into_iter().find(|m| m.to_string() == reply) else {
            bail!("{} sent {:?}, not a legal move", side, reply);
        };
        clients[them].send(&format!("! {}", m))?;
        let result = posn.make_move(&m).0;
        moves.push(m);
        match result {
            None => (),
            Some(KingCapture) => break Some(side),
            Some(MoveLimit) => break None,
        }
    };

    // An engine whose own move ended the game has already
    // quit, so failures to send are expected here.
    let (code, text) = match winner {
        Some(White) => ("231", "W wins"),
        Some(Black) => ("232", "B wins"),
        None => ("230", "draw"),
    };
    let text = if timeout.is_some() {
        format!("{} on opponent time", text)
    } else {
        text.to_string()
    };
    for client in &mut clients {
        let _ = client.send(&format!("= {}", text));
        let _ = client.send(&format!("{} {}", code, text));
    }
    drop(clients);
    // A flagged engine may still be thinking. Reap it
    // promptly.
    if timeout.is_none() {
        engines.finish(Duration::from_secs(5));
    }
    Ok(Record {
        winner,
        timeout,
        used,
        moves,
        scheduled: pairing.scheduled,
        evals: pairing.evals.clone(),
        start: pairing.start.len(),
    })
}

/// A temporary file holding a game's starting position, for
/// the engines to read. It is removed when dropped.
struct PosnFile(PathBuf);

impl PosnFile {
    fn new(posn: &Posn, game_id: usize) -> anyhow::Result<PosnFile> {
        let path =
            env::temp_dir().join(format!("self-play-{}-{}.posn", std::process::id(), game_id));
        fs::write(&path, posn.to_string()).context("could not write starting position")?;
        Ok(PosnFile(path))
    }
}

impl Drop for PosnFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// Running totals for progress reports.
#[derive(Default)]
struct Totals {
    games: usize,
    wins: [usize; 2],
    draws: usize,
    plies: usize,
    failures: usize,
    timeouts: usize,
}

/// Report bad usage and exit.
fn usage(opts: &Options) -> ! {
    let brief = "self-play: usage: self-play --trace FILE [options]";
    eprint!("{}", opts.usage(brief));
    exit(1);
}

/// Process command-line arguments and play as instructed.
fn run() -> anyhow::Result<()> {
    let args: Vec<String> = env::args().collect();
    let mut opts = Options::new();
    opts.optopt("", "trace", "append game records to FILE", "FILE");
    opts.optopt("", "games", "total games wanted (default 10000)", "N");
    opts.optopt("", "jobs", "games at once (default: one per CPU)", "N");
    opts.optopt(
        "",
        "player",
        "engine player (default id with --clock, id:1.5 otherwise)",
        "PLAYER",
    );
    opts.optopt("", "tablebase", "engines consult tables in DIR", "DIR");
    opts.optopt("", "white-eval", "weights file for White's engine", "FILE");
    opts.optopt("", "black-eval", "weights file for Black's engine", "FILE");
    opts.optopt(
        "",
        "schedule",
        "play the games listed in FILE instead: one per line, \
         White's weights file then Black's, - for the default",
        "FILE",
    );
    opts.optopt(
        "",
        "clock",
        "game seconds per side (default 60 with id)",
        "SECS",
    );
    opts.optopt("", "engine", "woodpieces executable", "PATH");
    opts.optopt("", "log-dir", "save engine standard error in DIR", "DIR");
    let matches = match opts.parse(&args[1..]) {
        Ok(m) => m,
        Err(f) => {
            eprintln!("{}", f);
            usage(&opts);
        }
    };
    let number = |name: &str, default: usize| -> usize {
        match matches.opt_str(name).map(|s| s.parse()) {
            None => default,
            Some(Ok(n)) => n,
            Some(Err(_)) => usage(&opts),
        }
    };
    let Some(trace_path) = matches.opt_str("trace").map(PathBuf::from) else {
        usage(&opts);
    };
    let ngames = number("games", 10000);
    let cpus = thread::available_parallelism().map_or(1, |n| n.get());
    let jobs = number("jobs", cpus);
    let engine = match matches.opt_str("engine") {
        Some(path) => PathBuf::from(path),
        None => env::current_exe()?.with_file_name("woodpieces"),
    };
    let log_dir = matches.opt_str("log-dir").map(PathBuf::from);
    if let Some(dir) = &log_dir {
        fs::create_dir_all(dir)?;
    }
    let mut clock = matches
        .opt_str("clock")
        .as_deref()
        .map(game_clock)
        .transpose()?;
    let default = if clock.is_some() { "id" } else { "id:1.5" };
    let player = matches.opt_str("player").unwrap_or_else(|| default.into());
    if player == "id" {
        clock.get_or_insert(Duration::from_secs(60));
    }
    let config = Config {
        engine,
        player,
        tablebase: matches.opt_str("tablebase"),
        clock,
        timeout: Duration::from_secs(120),
        log_dir,
    };

    let existing = match fs::read_to_string(&trace_path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e).context("could not read trace file"),
    };
    let done = existing.lines().count();
    // The games still to play.
    let (pairings, todo): (Vec<Pairing>, Vec<usize>) = match matches.opt_str("schedule") {
        Some(path) => {
            let pairings = read_schedule(Path::new(&path))?;
            let played = scheduled_games(&existing);
            let todo = (0..pairings.len())
                .filter(|i| !played.contains(i))
                .collect();
            (pairings, todo)
        }
        None => {
            let pairing = Pairing {
                evals: [matches.opt_str("white-eval"), matches.opt_str("black-eval")],
                scheduled: None,
                start: Vec::new(),
            };
            (vec![pairing; ngames], (done..ngames).collect())
        }
    };
    let trace = Mutex::new(
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(&trace_path)
            .context("could not open trace file")?,
    );
    eprintln!(
        "{} games in {}; playing {} more, {} at a time",
        done,
        trace_path.display(),
        todo.len(),
        jobs,
    );

    let next = AtomicUsize::new(0);
    let totals = Mutex::new(Totals::default());
    let start = Instant::now();
    thread::scope(|scope| {
        for _ in 0..jobs {
            scope.spawn(|| {
                while let Some(&game_id) = todo.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let record = play(&config, game_id, &pairings[game_id]);
                    let mut t = totals.lock().unwrap();
                    let record = match record {
                        Ok(record) => record,
                        Err(e) => {
                            t.failures += 1;
                            eprintln!("game {}: {:#}", game_id, e);
                            continue;
                        }
                    };
                    let line = format!("{}\n", record);
                    if let Err(e) = trace.lock().unwrap().write_all(line.as_bytes()) {
                        eprintln!("could not write trace: {}", e);
                        exit(1);
                    }
                    t.games += 1;
                    if record.timeout.is_some() {
                        t.timeouts += 1;
                    }
                    match record.winner {
                        Some(color) => t.wins[color as usize] += 1,
                        None => t.draws += 1,
                    }
                    t.plies += record.moves.len();
                    if t.games % 10 == 0 {
                        let elapsed = start.elapsed().as_secs_f64();
                        let left = todo.len().saturating_sub(t.games + t.failures);
                        eprintln!(
                            "{} games: W {} B {} D {}, {:.1} plies each, \
                             {} failed, {:.0} s, about {:.1} h to go",
                            t.games,
                            t.wins[0],
                            t.wins[1],
                            t.draws,
                            t.plies as f64 / t.games as f64,
                            t.failures,
                            elapsed,
                            elapsed / t.games as f64 * left as f64 / 3600.0,
                        );
                    }
                }
            });
        }
    });
    let t = totals.into_inner().unwrap();
    if t.timeouts > 0 {
        eprintln!("{} games decided on time", t.timeouts);
    }
    eprintln!(
        "played {} games: W {} B {} D {}; {} failed",
        t.games, t.wins[0], t.wins[1], t.draws, t.failures
    );
    Ok(())
}

fn main() {
    if let Err(e) = run() {
        eprintln!("self-play: {:#}", e);
        exit(1);
    }
}

#[cfg(test)]
mod clock_tests {
    use super::*;

    #[test]
    fn clock_format() {
        assert_eq!(show_clock(None), "-");
        assert_eq!(show_clock(Some(game_clock("61.003").unwrap())), "01:01.003");
        for s in ["NaN", "inf", "0", "-1", "0.0001"] {
            assert!(game_clock(s).is_err());
        }
    }

    #[test]
    fn late_and_silent_clients_lose_on_time() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut peer = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (stream, _) = listener.accept().unwrap();
        let mut client = Client::new(stream, Duration::from_secs(1)).unwrap();
        let now = Instant::now();
        peer.write_all(b"a2-a3\r\n").unwrap();
        assert_eq!(
            client.receive_move(now, Some(Duration::ZERO)).unwrap(),
            None
        );
        assert_eq!(
            client
                .receive_move(now, Some(Duration::from_secs(1)))
                .unwrap()
                .as_deref(),
            Some("a2-a3")
        );
        assert_eq!(
            client
                .receive_move(Instant::now(), Some(Duration::from_millis(5)))
                .unwrap(),
            None
        );
    }
}
