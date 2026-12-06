//! サーバなしで動く版のうち、ページと表を書き出す。エンジン (yacht.wasm) は site.sh が置く。

use std::io::Write;
use std::process::{Command, Stdio};
use yacht::table::{encode, Decoder, Table, VERSION};
use yacht::*;

fn decode(tb: &Tables, bytes: &[u8], mut chunk: impl FnMut() -> usize) -> Option<(Vec<f64>, Table, Table)> {
    let mut decoder = Decoder::new(tb);
    let mut rest = bytes;
    while !rest.is_empty() {
        let (head, tail) = rest.split_at(chunk().min(rest.len()));
        decoder.feed(head);
        rest = tail;
    }
    decoder.finish()
}

fn main() {
    let dir = std::env::args().nth(1).expect("出力先のディレクトリを指定してください");
    let m = Model::compute();
    let bytes = encode(&m.tb, &m.ev, &m.w, &m.d);

    // どんな刻みで届いても、元と同じ表に戻ること
    let mut rng = Rng::new(1);
    let chunks: [Box<dyn FnMut() -> usize>; 3] =
        [Box::new(|| usize::MAX), Box::new(|| 1), Box::new(move || 1 + rng.below(70_000))];
    for chunk in chunks {
        let (ev, w, d) = decode(&m.tb, &bytes, chunk).expect("読み戻せない");
        assert!(ev.iter().zip(&m.ev).all(|(a, b)| a.to_bits() == b.to_bits()));
        assert!(w == m.w && d == m.d);
    }
    // 途中で切れたもの、余りのあるもの、版の違うものは受け付けないこと
    assert!(decode(&m.tb, &bytes[..bytes.len() - 1], || 4096).is_none());
    assert!(decode(&m.tb, &[&bytes[..], &[0]].concat(), || 4096).is_none());
    let mut other = bytes.clone();
    other[4] ^= 1;
    assert!(decode(&m.tb, &other, || 4096).is_none());
    let mut broken = bytes.clone();
    for i in (0..broken.len()).step_by(997) {
        broken[i] = !broken[i];
    }
    let _ = decode(&m.tb, &broken, || 4096);

    let path = format!("{dir}/tables-v{VERSION}.bin");
    let file = std::fs::File::create(&path).unwrap();
    let mut gzip = Command::new("gzip").args(["-9", "-n", "-c"]).stdin(Stdio::piped()).stdout(file).spawn().unwrap();
    gzip.stdin.take().unwrap().write_all(&bytes).unwrap();
    assert!(gzip.wait().unwrap().success());
    println!("{path}: {} バイト (展開後 {})", std::fs::metadata(&path).unwrap().len(), bytes.len());

    // ページは game.html そのもの。エンジンの場所が書いてあると、サーバではなくそれを使う
    let page = include_str!("game.html");
    let standalone = page.replacen(r#"<html lang="ja">"#, r#"<html lang="ja" data-engine="yacht.wasm">"#, 1);
    assert_ne!(page, standalone);
    std::fs::write(format!("{dir}/index.html"), standalone).unwrap();
}
