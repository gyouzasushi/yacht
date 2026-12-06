//! 16ビットに丸めた確率の表と、その配布形式。
//!
//! 配布形式: ヘッダ 8 バイト、EV表 (f64)、W、D の順。
//! W と D は「r 点以上になる確率」の行なので、隣との差を取り、さらに1つ前の行の差との
//! 食い違いだけを可変長整数で書く。

use crate::{Tables, NA, NU};

/// 確率 1 を表す値
pub const Q: f64 = 65535.0;
/// 配布形式の版。表の中身が変わる変更をしたら上げる。
pub const VERSION: u32 = 1;
const MAGIC: [u8; 4] = *b"YTBL";

/// 行ごとに長さの違う確率の表。値は Q 倍して丸めてある。
#[derive(PartialEq)]
pub struct Table {
    off: Vec<u32>,
    data: Vec<u16>,
}

/// 状態 a*NU+u ごとの行の開始位置。到達できない状態は長さ 0。
fn layout(tb: &Tables) -> Vec<u32> {
    let mut off = Vec::with_capacity(NA * NU + 1);
    let mut total = 0u32;
    for idx in 0..NA * NU {
        off.push(total);
        if tb.valid(idx / NU, idx % NU) {
            total += tb.maxrem(idx / NU, idx % NU) as u32 + 1;
        }
    }
    off.push(total);
    off
}

fn quantize(v: f64) -> u16 {
    (v * Q).round().clamp(0.0, Q) as u16
}

impl Table {
    pub fn row(&self, idx: usize) -> &[u16] {
        &self.data[self.off[idx] as usize..self.off[idx + 1] as usize]
    }

    /// 「r 点以上になる確率」の行から作る
    pub fn from_rows(tb: &Tables, rows: &[Vec<f32>]) -> Self {
        Self::build(tb, rows, |row, out| out.extend(row.iter().map(|&v| quantize(v as f64))))
    }

    /// 「ちょうど r 点になる確率」の行を、r 点以上になる確率に直して作る
    pub fn from_pmf(tb: &Tables, rows: &[Vec<f32>]) -> Self {
        Self::build(tb, rows, |row, out| {
            let start = out.len();
            let mut acc = 0.0f64;
            out.extend(row.iter().rev().map(|&p| {
                acc += p as f64;
                quantize(acc)
            }));
            out[start..].reverse();
            if let Some(first) = out.get_mut(start) {
                *first = Q as u16;
            }
        })
    }

    fn build(tb: &Tables, rows: &[Vec<f32>], mut push: impl FnMut(&[f32], &mut Vec<u16>)) -> Self {
        let off = layout(tb);
        let mut data = Vec::with_capacity(off[NA * NU] as usize);
        for idx in 0..NA * NU {
            assert_eq!(rows[idx].len() as u32, off[idx + 1] - off[idx]);
            push(&rows[idx], &mut data);
        }
        Self { off, data }
    }
}

fn varint(out: &mut Vec<u8>, mut v: u32) {
    while v >= 0x80 {
        out.push(v as u8 | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

pub fn encode(tb: &Tables, ev: &[f64], w: &Table, d: &Table) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    out.extend(VERSION.to_le_bytes());
    for idx in (0..NA * NU).filter(|&idx| tb.valid(idx / NU, idx % NU)) {
        out.extend(ev[idx].to_le_bytes());
    }
    for table in [w, d] {
        for a in 0..NA {
            let mut prev: Vec<i32> = vec![];
            for u in (0..NU).filter(|&u| tb.valid(a, u)) {
                let mut before = Q as i32;
                let mut cur = vec![];
                for (r, &v) in table.row(a * NU + u).iter().enumerate() {
                    let delta = before - v as i32;
                    let residual = delta - prev.get(r).copied().unwrap_or(0);
                    varint(&mut out, ((residual << 1) ^ (residual >> 31)) as u32);
                    cur.push(delta);
                    before = v as i32;
                }
                prev = cur;
            }
        }
    }
    out
}

#[derive(Clone, Copy, PartialEq)]
enum Stage {
    Header,
    Ev,
    Table(usize),
    Done,
    Failed,
}

/// 配布形式を、届いた分だけ順に読んでいく
pub struct Decoder {
    off: Vec<u32>,
    /// 到達できる状態の番号を並び順に
    states: Vec<u32>,
    stage: Stage,
    bytes: [u8; 8],
    filled: usize,
    ev: Vec<f64>,
    data: [Vec<u16>; 2],
    /// いま読んでいる行（states の添字）と、その中の位置
    row: usize,
    r: usize,
    before: i32,
    prev: Vec<i32>,
    cur: Vec<i32>,
    acc: u32,
    shift: u32,
}

impl Decoder {
    pub fn new(tb: &Tables) -> Self {
        let off = layout(tb);
        let states = (0..NA * NU).filter(|&idx| off[idx + 1] > off[idx]).map(|idx| idx as u32).collect();
        let cells = off[NA * NU] as usize;
        Self {
            off,
            states,
            stage: Stage::Header,
            bytes: [0; 8],
            filled: 0,
            ev: vec![0.0; NA * NU],
            data: [Vec::with_capacity(cells), Vec::with_capacity(cells)],
            row: 0,
            r: 0,
            before: Q as i32,
            prev: vec![],
            cur: vec![],
            acc: 0,
            shift: 0,
        }
    }

    /// 読み終えた割合
    pub fn progress(&self) -> f64 {
        let cells = self.off[NA * NU] as f64;
        (self.data[0].len() + self.data[1].len()) as f64 / (2.0 * cells)
    }

    pub fn feed(&mut self, input: &[u8]) {
        let mut i = 0;
        while i < input.len() {
            match self.stage {
                Stage::Header | Stage::Ev => {
                    self.bytes[self.filled] = input[i];
                    self.filled += 1;
                    i += 1;
                    if self.filled == 8 {
                        self.filled = 0;
                        self.word();
                    }
                }
                Stage::Table(which) => i += self.values(which, &input[i..]),
                Stage::Done => self.stage = Stage::Failed,
                Stage::Failed => return,
            }
        }
    }

    fn word(&mut self) {
        if self.stage == Stage::Header {
            let ok = self.bytes[..4] == MAGIC && self.bytes[4..] == VERSION.to_le_bytes();
            self.stage = if ok { Stage::Ev } else { Stage::Failed };
        } else {
            self.ev[self.states[self.row] as usize] = f64::from_le_bytes(self.bytes);
            self.row += 1;
            if self.row == self.states.len() {
                self.row = 0;
                self.stage = Stage::Table(0);
            }
        }
    }

    /// 表 which の続きを読み、消費したバイト数を返す
    fn values(&mut self, which: usize, input: &[u8]) -> usize {
        let mut len = self.row_len();
        for (i, &byte) in input.iter().enumerate() {
            self.acc |= ((byte & 0x7f) as u32) << self.shift;
            if byte & 0x80 != 0 {
                self.shift += 7;
                if self.shift > 28 {
                    self.stage = Stage::Failed;
                    return i + 1;
                }
                continue;
            }
            let residual = (self.acc >> 1) as i32 ^ -((self.acc & 1) as i32);
            self.acc = 0;
            self.shift = 0;
            let delta = residual.wrapping_add(self.prev.get(self.r).copied().unwrap_or(0));
            let v = self.before.wrapping_sub(delta);
            if !(0..=Q as i32).contains(&v) {
                self.stage = Stage::Failed;
                return i + 1;
            }
            self.data[which].push(v as u16);
            self.cur.push(delta);
            self.before = v;
            self.r += 1;
            if self.r < len {
                continue;
            }
            // 行の終わり。次の行が同じ achieved なら、いまの行を予測に使う
            let a = self.states[self.row] as usize / NU;
            self.row += 1;
            self.r = 0;
            self.before = Q as i32;
            std::mem::swap(&mut self.prev, &mut self.cur);
            self.cur.clear();
            if self.row == self.states.len() {
                self.row = 0;
                self.prev.clear();
                self.stage = if which == 0 { Stage::Table(1) } else { Stage::Done };
                return i + 1;
            }
            if self.states[self.row] as usize / NU != a {
                self.prev.clear();
            }
            len = self.row_len();
        }
        input.len()
    }

    fn row_len(&self) -> usize {
        let idx = self.states[self.row] as usize;
        (self.off[idx + 1] - self.off[idx]) as usize
    }

    /// (EV表, W, D)。途中で切れていたり壊れていたら None。
    pub fn finish(self) -> Option<(Vec<f64>, Table, Table)> {
        if self.stage != Stage::Done {
            return None;
        }
        let [w, d] = self.data;
        Some((self.ev, Table { off: self.off.clone(), data: w }, Table { off: self.off, data: d }))
    }
}
