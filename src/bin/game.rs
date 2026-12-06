//! ブラウザで遊ぶヨット。探索はこのプロセスが持ち、画面は game.html が描く。

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::{Arc, Mutex};
use yacht::game::{api, Game};
use yacht::*;

fn handle(mut stream: TcpStream, shared: &(Model, Mutex<Option<Game>>)) -> Option<()> {
    stream.set_read_timeout(Some(std::time::Duration::from_secs(5))).ok()?;
    let mut reader = BufReader::new(stream.try_clone().ok()?.take(8192));
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let target = line.split_whitespace().nth(1)?.to_string();
    while reader.read_line(&mut line).ok()? > 2 {
        line.clear();
    }

    let (m, game) = shared;
    let (status, ctype, body) = if target == "/" {
        ("200 OK", "text/html; charset=utf-8", include_str!("game.html").to_string())
    } else {
        let seed = std::time::UNIX_EPOCH.elapsed().ok()?.as_nanos() as u64;
        match api(m, &mut game.lock().unwrap(), &target, seed) {
            Some(body) => ("200 OK", "application/json", body),
            None => ("400 Bad Request", "application/json", "null".to_string()),
        }
    };
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .ok()
}

/// 同じネットワークの端末から見たこのマシンのアドレス。パケットは送らない。
fn lan_ip() -> Option<IpAddr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    Some(socket.local_addr().ok()?.ip())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let lan = args.iter().any(|a| a == "--lan");
    let port: u16 = args.iter().find_map(|a| a.parse().ok()).unwrap_or(8017);
    let listener = TcpListener::bind((if lan { "0.0.0.0" } else { "127.0.0.1" }, port)).unwrap();
    let shared = Arc::new((Model::compute(), Mutex::new(None)));
    println!("http://127.0.0.1:{port}/");
    if let Some(ip) = lan.then(lan_ip).flatten() {
        println!("http://{ip}:{port}/");
    }
    for stream in listener.incoming().flatten() {
        let shared = shared.clone();
        std::thread::spawn(move || handle(stream, &shared));
    }
}
