//! ブラウザから呼ぶ入口。バイト列と文字列は、1本の受け渡し用バッファでやり取りする。

use crate::game::{api, Game};
use crate::table::{Decoder, VERSION};
use crate::{Model, Tables};
use std::cell::RefCell;

#[derive(Default)]
struct State {
    io: Vec<u8>,
    loading: Option<(Tables, Decoder)>,
    model: Option<Model>,
    game: Option<Game>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
}

/// 読める表の配布形式の版
#[no_mangle]
pub extern "C" fn version() -> u32 {
    VERSION
}

/// 受け渡し用バッファを len バイトにして、その位置を返す
#[no_mangle]
pub extern "C" fn buffer(len: usize) -> *mut u8 {
    STATE.with_borrow_mut(|s| {
        s.io.resize(len, 0);
        s.io.as_mut_ptr()
    })
}

/// 表を最初から読み始める
#[no_mangle]
pub extern "C" fn begin() {
    STATE.with_borrow_mut(|s| {
        // 読みかけの表を先に手放してから、次の分を確保する
        (s.loading, s.model, s.game) = (None, None, None);
        let tb = Tables::new();
        let decoder = Decoder::new(&tb);
        s.loading = Some((tb, decoder));
    })
}

/// バッファの中身を表の続きとして読み、読み終えた割合を返す
#[no_mangle]
pub extern "C" fn feed() -> f64 {
    STATE.with_borrow_mut(|s| match &mut s.loading {
        Some((_, decoder)) => {
            decoder.feed(&s.io);
            decoder.progress()
        }
        None => 0.0,
    })
}

/// 表を読み終える。欠けも余りもなく読めていれば 1
#[no_mangle]
pub extern "C" fn finish() -> u32 {
    STATE.with_borrow_mut(|s| {
        let Some((tb, decoder)) = s.loading.take() else { return 0 };
        let Some((ev, w, d)) = decoder.finish() else { return 0 };
        s.model = Some(Model { tb, ev, d, w });
        1
    })
}

/// バッファの中身を要求として実行し、応答をバッファに書いて、その長さを返す。受け付けられなければ 0
#[no_mangle]
pub extern "C" fn call(seed_high: u32, seed_low: u32) -> usize {
    STATE.with_borrow_mut(|s| {
        let State { io, model: Some(m), game, .. } = s else { return 0 };
        let Ok(target) = std::str::from_utf8(io) else { return 0 };
        let Some(body) = api(m, game, target, (seed_high as u64) << 32 | seed_low as u64) else { return 0 };
        *io = body.into_bytes();
        io.len()
    })
}

/// 対局がない状態に戻す
#[no_mangle]
pub extern "C" fn reset() {
    STATE.with_borrow_mut(|s| s.game = None)
}
