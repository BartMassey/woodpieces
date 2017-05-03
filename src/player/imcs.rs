// Wooden Pieces
// Copyright © 2017 Bart Massey

//! IMCS "player". See
//! <http://codereview.stackexchange.com/questions/110073/>
//! from which this code liberally borrows.

use posn::*;
use moves::*;
use player::*;
use eval::*;

use std::io::prelude::*;
use std::io::{BufReader, stderr};
use std::net::TcpStream;

extern crate encoding;
use self::encoding::{Encoding, EncoderTrap};
use self::encoding::all::ASCII;

/// Connection management.
struct Connection {
    /// Direct server stream.
    socket: TcpStream,
    /// Buffered reader stream.
    reader: BufReader<TcpStream>
}


impl Connection {
    /// Create a new server connection.
    pub fn new(host: &str, port: &str) -> Self {
        let sa: &str = &format!("{}:{}", host, port);
        let server = TcpStream::connect(sa)
            .expect("could not connect to server");
        // Disable Nagleing.
        server.set_nodelay(true)
            .expect("could not set nodelay");
        let read_server = server.try_clone()
            .expect("could not clone socket");
        let reader = BufReader::new(read_server);
        Connection {
            socket: server,
            reader: reader
        }
    }

    fn send(&mut self, cmd: &str) {
        writeln!(stderr(), "-> {}", cmd).unwrap();
        let cmdstr: &str = &format!("{}\r\n", cmd);
        let cmdbytes = ASCII.encode(cmdstr, EncoderTrap::Strict)
            .expect("could not encode command");
        self.socket.write_all(&cmdbytes)
            .expect("could not send command");
        self.socket.flush().expect("could not flush command");
    }
    
    fn get_line(&mut self) -> String {
        let mut line = String::new();
        let _ = self.reader.read_line(&mut line)
            .expect("could not read line from server");
        let result = line.trim_right();
        writeln!(stderr(), "<- {}", result).unwrap();
        result.to_string()
    }

    fn expect(&mut self, expect_code: &str) -> Option<String> {
        let response = self.get_line();
        if &response[3..4] != " " {
            panic!(format!("invalid response: {}", response));
        };
        let code = &response[0..3];
        for c in code.chars() {
            if !c.is_digit(10) {
                panic!(format!("invalid code: {}", code));
            }
        };
        if code == expect_code {
            Some((&response[4..]).to_string())
        } else {
            None
        }
    }

    /// Create and initialize a new player.
    pub fn connect(username: &str, password: &str,
               host: &str, port: &str) -> Self {
        let mut server = Connection::new(host, port);
        let version = server.expect("100").unwrap();
        if version != "imcs 2.5" {
            panic!(format!("bad version: ({})", version));
        };
        server.send(&format!("me {} {}", username, password));
        let _ = server.expect("201").unwrap();
        server
    }
}

/// The IMCS player caches its state.
pub struct IMCSPlayer {
    server: Connection,
    game_id: String
}


fn start_code(color: Color) -> &'static str {
    match color {
        White => "105",
        Black => "106"
    }
}

impl IMCSPlayer {
    
    /// Accept a game on the connection
    pub fn accept(username: &str, password: &str,
                 host: &str, port: &str,
                 color: Color, game_id: &str) -> Self {
        let mut server = Connection::connect(username, password, host, port);
        server.send(&format!("accept {}", game_id));
        let _ = server.expect(start_code(color)).unwrap();
        IMCSPlayer {
            server: server,
            game_id: game_id.to_string()
        }
    }

    /// Offer a game on the connection
    pub fn offer(username: &str, password: &str,
                 host: &str, port: &str, color: Color) -> Self {
        let mut server = Connection::connect(username, password, host, port);
        server.send(&format!("offer {}", color));
        let offer = server.expect("103").unwrap();
        let game_id = offer.split(" ").next().unwrap();
        let _ = server.expect(start_code(color)).unwrap();
        IMCSPlayer {
            server: server,
            game_id: game_id.to_string()
        }
    }
}
        
impl Player for IMCSPlayer {

    /// Randomly select a move.
    fn select_move(&mut self, posn: &mut Posn)
                       -> Option<(Move, PosnValue)> {
        None
    }
}
