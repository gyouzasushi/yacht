//! ヨットの探索エンジン。
//!
//! W[a][u][r] := 状態 (achieved=a, upper=u) から残りターンで r 点以上取れる確率の最大値
//! D[a][u][r] := 期待値最大化方策で打ったとき、残りターンでちょうど r 点取る確率

pub mod game;
pub mod table;
#[cfg(target_arch = "wasm32")]
mod wasm;

use table::{Table, Q};

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

pub const NC: usize = 12;
pub const NR: usize = 462;
pub const FULL0: usize = 210;
pub const BORDER: usize = 63;
pub const BONUS: usize = 35;
pub const NU: usize = BORDER + 1;
pub const NA: usize = 1 << NC;
pub const ALL: usize = NA - 1;
pub const CNAME: [&str; NC] = [
    "Ace", "Deuce", "Trey", "Four", "Five", "Six", "Choice", "FourDice", "FullHouse", "S.Straight",
    "B.Straight", "Yacht",
];
pub const CMAX: [usize; NC] = [5, 10, 15, 20, 25, 30, 30, 30, 30, 15, 30, 50];

pub struct Tables {
    pub cnt: Vec<[u8; 6]>,
    pub id: HashMap<[u8; 6], u16>,
    /// add[id][f] := id に目 f+1 を1個足した多重集合
    pub add: Vec<[u16; 6]>,
    /// subs[id] := id から1個取り除いた多重集合たち
    pub subs: Vec<Vec<u16>>,
    pub score: Vec<[u8; NC]>,
    /// reach[m] := 上段の埋まり方 m で取りうる upper の集合
    pub reach: [u64; 64],
}

pub fn score_of(c: usize, cnt: &[u8; 6]) -> usize {
    let sum: usize = (0..6).map(|f| (f + 1) * cnt[f] as usize).sum();
    let run = |l: usize, len: usize| (l..l + len).all(|f| cnt[f] > 0);
    match c {
        0..=5 => (c + 1) * cnt[c] as usize,
        6 => sum,
        7 => {
            if cnt.iter().any(|&x| x >= 4) {
                sum
            } else {
                0
            }
        }
        8 => {
            if (cnt.contains(&3) && cnt.contains(&2)) || cnt.contains(&5) {
                sum
            } else {
                0
            }
        }
        9 => {
            if (0..3).any(|l| run(l, 4)) {
                15
            } else {
                0
            }
        }
        10 => {
            if (0..2).any(|l| run(l, 5)) {
                30
            } else {
                0
            }
        }
        11 => {
            if cnt.contains(&5) {
                50
            } else {
                0
            }
        }
        _ => unreachable!(),
    }
}

impl Tables {
    pub fn new() -> Self {
        let mut cnt: Vec<[u8; 6]> = vec![];
        fn gen(f: usize, rest: u8, cur: &mut [u8; 6], out: &mut Vec<[u8; 6]>) {
            if f == 5 {
                cur[5] = rest;
                out.push(*cur);
                return;
            }
            for k in (0..=rest).rev() {
                cur[f] = k;
                gen(f + 1, rest - k, cur, out);
            }
        }
        for size in 0..=5 {
            gen(0, size, &mut [0; 6], &mut cnt);
        }
        assert_eq!(cnt.len(), NR);
        assert_eq!(cnt[FULL0].iter().sum::<u8>(), 5);
        assert_eq!(cnt[FULL0 - 1].iter().sum::<u8>(), 4);
        let id: HashMap<[u8; 6], u16> = cnt.iter().enumerate().map(|(i, c)| (*c, i as u16)).collect();
        let mut add = vec![[0u16; 6]; NR];
        let mut subs = vec![vec![]; NR];
        for i in 0..NR {
            for f in 0..6 {
                let mut c = cnt[i];
                if i < FULL0 {
                    c[f] += 1;
                    add[i][f] = id[&c];
                    c[f] -= 1;
                }
                if c[f] > 0 {
                    c[f] -= 1;
                    subs[i].push(id[&c]);
                }
            }
        }
        let score = cnt
            .iter()
            .map(|c| {
                let full = c.iter().sum::<u8>() == 5;
                std::array::from_fn(|k| if full { score_of(k, c) as u8 } else { 0 })
            })
            .collect();
        let mut reach = [0u64; 64];
        for m in 0..64usize {
            let mut set = 1u64;
            for i in 0..6 {
                if m >> i & 1 == 0 {
                    continue;
                }
                let mut next = 0u64;
                for u in 0..NU {
                    if set >> u & 1 == 1 {
                        for k in 0..=5 {
                            next |= 1 << (u + k * (i + 1)).min(BORDER);
                        }
                    }
                }
                set = next;
            }
            reach[m] = set;
        }
        Self { cnt, id, add, subs, score, reach }
    }

    pub fn valid(&self, a: usize, u: usize) -> bool {
        self.reach[a & 63] >> u & 1 == 1
    }

    /// (得点+ボーナス, 次の upper)
    #[inline]
    pub fn gain(&self, c: usize, x: usize, u: usize) -> (usize, usize) {
        let sc = self.score[x][c] as usize;
        if c < 6 {
            let nu = (u + sc).min(BORDER);
            (sc + if u < BORDER && nu == BORDER { BONUS } else { 0 }, nu)
        } else {
            (sc, u)
        }
    }

    pub fn maxrem(&self, a: usize, u: usize) -> usize {
        let open = (0..NC).filter(|&c| a >> c & 1 == 0);
        let total: usize = open.clone().map(|c| CMAX[c]).sum();
        let upper: usize = open.filter(|&c| c < 6).map(|c| CMAX[c]).sum();
        total + if u < BORDER && u + upper >= BORDER { BONUS } else { 0 }
    }

    pub fn states(&self, popcount: u32) -> Vec<usize> {
        (0..NA * NU)
            .filter(|&i| (i / NU).count_ones() == popcount && self.valid(i / NU, i % NU))
            .collect()
    }
}

// ---- ターン内探索（スカラー） ----

pub struct Turn {
    pub k: [f64; NR],
    /// kv[stage][id] := その時点で id を残したときの価値
    pub kv: [[f64; NR]; 2],
    /// vm[stage][x] := 出目 x を見て最善に残したときの価値
    pub vm: [[f64; NR]; 2],
    /// 1投目のあと / 2投目のあとに残す多重集合
    pub keep: [[u16; NR]; 2],
    pub cat: [u8; NR],
    pub value: f64,
}

impl Turn {
    pub fn new() -> Self {
        Self { k: [0.0; NR], kv: [[0.0; NR]; 2], vm: [[0.0; NR]; 2], keep: [[0; NR]; 2], cat: [0; NR], value: 0.0 }
    }

    /// k[FULL0..], cat[FULL0..] に最終出目ごとの価値と選ぶ役が入っている前提
    pub fn solve(&mut self, tb: &Tables) {
        for stage in (0..2).rev() {
            self.expect(tb);
            self.kv[stage] = self.k;
            for id in 0..NR {
                let (mut best, mut arg) = (self.k[id], id as u16);
                for &s in &tb.subs[id] {
                    if self.k[s as usize] > best {
                        best = self.k[s as usize];
                        arg = self.keep[stage][s as usize];
                    }
                }
                self.k[id] = best;
                self.keep[stage][id] = arg;
            }
            self.vm[stage] = self.k;
        }
        self.expect(tb);
        self.value = self.k[0];
    }

    pub fn expect(&mut self, tb: &Tables) {
        for id in (0..FULL0).rev() {
            self.k[id] = tb.add[id].iter().map(|&n| self.k[n as usize]).sum::<f64>() / 6.0;
        }
    }

    pub fn set_ev_terminal(&mut self, tb: &Tables, ev: &[f64], a: usize, u: usize) {
        for x in FULL0..NR {
            let (mut best, mut arg) = (f64::MIN, 0);
            for c in (0..NC).filter(|&c| a >> c & 1 == 0) {
                let (g, nu) = tb.gain(c, x, u);
                let v = g as f64 + ev[(a | 1 << c) * NU + nu];
                if v > best {
                    best = v;
                    arg = c;
                }
            }
            self.k[x] = best;
            self.cat[x] = arg as u8;
        }
    }
}

pub fn par_map<T: Send, S>(
    items: &[usize],
    scratch: impl Fn() -> S + Sync,
    f: impl Fn(usize, &mut S) -> T + Sync,
) -> Vec<(usize, T)> {
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    std::thread::scope(|sc| {
        let handles: Vec<_> = (0..threads)
            .map(|_| {
                sc.spawn(|| {
                    let mut s = scratch();
                    let mut out = vec![];
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        if i >= items.len() {
                            break out;
                        }
                        out.push((items[i], f(items[i], &mut s)));
                    }
                })
            })
            .collect();
        handles.into_iter().flat_map(|h| h.join().unwrap()).collect()
    })
}

pub fn compute_ev(tb: &Tables) -> Vec<f64> {
    let mut ev = vec![0.0; NA * NU];
    for pc in (0..NC as u32).rev() {
        let res = par_map(&tb.states(pc), Turn::new, |i, t| {
            t.set_ev_terminal(tb, &ev, i / NU, i % NU);
            t.solve(tb);
            t.value
        });
        for (i, v) in res {
            ev[i] = v;
        }
    }
    ev
}

pub fn compute_d(tb: &Tables, ev: &[f64]) -> Vec<Vec<f32>> {
    let mut d: Vec<Vec<f32>> = vec![vec![]; NA * NU];
    for i in tb.states(NC as u32) {
        d[i] = vec![1.0];
    }
    for pc in (0..NC as u32).rev() {
        let res = par_map(&tb.states(pc), Turn::new, |i, t| {
            let (a, u) = (i / NU, i % NU);
            t.set_ev_terminal(tb, ev, a, u);
            t.solve(tb);
            let mut p = [0.0f64; NR];
            p[0] = 1.0;
            for stage in 0..3 {
                for id in 0..FULL0 {
                    for &n in &tb.add[id] {
                        p[n as usize] += p[id] / 6.0;
                    }
                    p[id] = 0.0;
                }
                if stage < 2 {
                    for x in FULL0..NR {
                        let k = t.keep[stage][x] as usize;
                        if k != x {
                            p[k] += p[x];
                            p[x] = 0.0;
                        }
                    }
                }
            }
            let mut row = vec![0.0f64; tb.maxrem(a, u) + 1];
            for x in FULL0..NR {
                let c = t.cat[x] as usize;
                let (g, nu) = tb.gain(c, x, u);
                for (r, &q) in d[(a | 1 << c) * NU + nu].iter().enumerate() {
                    row[g + r] += p[x] * q as f64;
                }
            }
            row.into_iter().map(|v| v as f32).collect::<Vec<f32>>()
        });
        for (i, row) in res {
            d[i] = row;
        }
    }
    d
}

pub fn compute_w(tb: &Tables) -> Vec<Vec<f32>> {
    let mut w: Vec<Vec<f32>> = vec![vec![]; NA * NU];
    for i in tb.states(NC as u32) {
        w[i] = vec![1.0];
    }
    for pc in (0..NC as u32).rev() {
        let t0 = Instant::now();
        let states = tb.states(pc);
        let res = par_map(
            &states,
            || vec![Vec::<f32>::new(); NR],
            |i, sc| {
                let (a, u) = (i / NU, i % NU);
                let l = tb.maxrem(a, u) + 1;
                for x in FULL0..NR {
                    let row = &mut sc[x];
                    row.clear();
                    row.resize(l, 0.0);
                    for c in (0..NC).filter(|&c| a >> c & 1 == 0) {
                        let (g, nu) = tb.gain(c, x, u);
                        let w2 = &w[(a | 1 << c) * NU + nu];
                        row[..(g + 1).min(l)].fill(1.0);
                        for r in g + 1..l.min(g + w2.len()) {
                            row[r] = row[r].max(w2[r - g]);
                        }
                    }
                }
                for stage in 0..3 {
                    for id in (0..FULL0).rev() {
                        let mut row = std::mem::take(&mut sc[id]);
                        row.clear();
                        row.resize(l, 0.0);
                        for &n in &tb.add[id] {
                            for (o, &v) in row.iter_mut().zip(&sc[n as usize]) {
                                *o += v;
                            }
                        }
                        row.iter_mut().for_each(|o| *o *= 1.0 / 6.0);
                        sc[id] = row;
                    }
                    if stage == 2 {
                        break;
                    }
                    for id in 0..NR {
                        let mut row = std::mem::take(&mut sc[id]);
                        for &s in &tb.subs[id] {
                            for (o, &v) in row.iter_mut().zip(&sc[s as usize]) {
                                *o = o.max(v);
                            }
                        }
                        sc[id] = row;
                    }
                }
                sc[0].clone()
            },
        );
        for (i, row) in res {
            w[i] = row;
        }
        eprintln!("W: popcount {pc:2} ({} states) {:.2?}", states.len(), t0.elapsed());
    }
    w
}

// ---- 対戦 ----

pub struct Rng([u64; 4]);
impl Rng {
    pub fn new(seed: u64) -> Self {
        let mut z = seed;
        Self(std::array::from_fn(|_| {
            z = z.wrapping_add(0x9E3779B97F4A7C15);
            let mut x = z;
            x = (x ^ (x >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
            x = (x ^ (x >> 27)).wrapping_mul(0x94D049BB133111EB);
            x ^ (x >> 31)
        }))
    }
    pub fn die(&mut self) -> usize {
        self.below(6)
    }
    /// 0..n の一様乱数
    pub fn below(&mut self, n: usize) -> usize {
        (((self.next() >> 32) * n as u64) >> 32) as usize
    }
    fn next(&mut self) -> u64 {
        let s = &mut self.0;
        let r = s[1].wrapping_mul(5).rotate_left(7).wrapping_mul(9);
        let t = s[1] << 17;
        s[2] ^= s[0];
        s[3] ^= s[1];
        s[1] ^= s[2];
        s[0] ^= s[3];
        s[2] ^= t;
        s[3] = s[3].rotate_left(45);
        r
    }
}

#[derive(Clone, Copy, Default)]
pub struct Player {
    pub a: usize,
    pub u: usize,
    pub s: usize,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Bot {
    Ev,
    Win,
}

pub struct Model {
    pub tb: Tables,
    pub ev: Vec<f64>,
    /// EV方策で打ったとき、残りで r 点以上になる確率
    pub d: Table,
    /// 残りで r 点以上取れる確率の最大値
    pub w: Table,
}

impl Model {
    /// 表を計算して作る
    pub fn compute() -> Self {
        let tb = Tables::new();
        let ev = compute_ev(&tb);
        let (d, w) = (compute_d(&tb, &ev), compute_w(&tb));
        Self::new(tb, ev, &d, &w)
    }

    /// compute_ev / compute_d / compute_w の結果から作る
    pub fn new(tb: Tables, ev: Vec<f64>, d: &[Vec<f32>], w: &[Vec<f32>]) -> Self {
        let (d, w) = (Table::from_pmf(&tb, d), Table::from_rows(&tb, w));
        Self { tb, ev, d, w }
    }

    /// 自分が (a,u,s)、相手が opp のときの勝率見積もり（引き分けは 0.5）
    pub fn win_value(&self, a: usize, u: usize, s: usize, opp: &Player) -> f64 {
        self.versus(self.w.row(a * NU + u), s, opp)
    }

    /// 両者とも以降は期待値最大化で打つとしたときの勝率（引き分けは 0.5）
    pub fn ev_win_value(&self, a: usize, u: usize, s: usize, opp: &Player) -> f64 {
        self.versus(self.d.row(a * NU + u), s, opp)
    }

    /// 自分の「残りで r 点以上になる確率」が mine、いまの得点が s のときに、EV方策の相手に勝つ確率
    fn versus(&self, mine: &[u16], s: usize, opp: &Player) -> f64 {
        let at = |r: i64| if r <= 0 { Q } else { mine.get(r as usize).map_or(0.0, |&v| v as f64) };
        let theirs = self.d.row(opp.a * NU + opp.u);
        let base = opp.s as i64 - s as i64;
        let mut sum = 0.0;
        for t in 0..theirs.len() {
            let exactly = theirs[t] as f64 - theirs.get(t + 1).map_or(0.0, |&v| v as f64);
            sum += exactly * (at(base + t as i64) + at(base + t as i64 + 1));
        }
        sum * 0.5 / (Q * Q)
    }

    pub fn set_terminal(&self, bot: Bot, t: &mut Turn, me: &Player, opp: &Player) {
        if bot == Bot::Ev {
            return t.set_ev_terminal(&self.tb, &self.ev, me.a, me.u);
        }
        self.set_terminal_by(t, me, |a, u, s| self.win_value(a, u, s, opp));
    }

    /// 役を埋めた後の状態 (a, u, s) の価値 f で最終出目を評価する
    pub fn set_terminal_by(&self, t: &mut Turn, me: &Player, f: impl Fn(usize, usize, usize) -> f64) {
        let mut memo = [[f64::NAN; 51]; NC];
        for x in FULL0..NR {
            let (mut best, mut arg) = (f64::MIN, 0);
            for c in (0..NC).filter(|&c| me.a >> c & 1 == 0) {
                let sc = self.tb.score[x][c] as usize;
                if memo[c][sc].is_nan() {
                    let (g, nu) = self.tb.gain(c, x, me.u);
                    memo[c][sc] = f(me.a | 1 << c, nu, me.s + g);
                }
                if memo[c][sc] > best {
                    best = memo[c][sc];
                    arg = c;
                }
            }
            t.k[x] = best;
            t.cat[x] = arg as u8;
        }
    }

    pub fn play_turn(&self, bot: Bot, t: &mut Turn, me: &mut Player, opp: &Player, rng: &mut Rng) {
        self.set_terminal(bot, t, me, opp);
        t.solve(&self.tb);
        let mut x = 0;
        for stage in 0..3 {
            while x < FULL0 {
                x = self.tb.add[x][rng.die()] as usize;
            }
            if stage < 2 {
                x = t.keep[stage][x] as usize;
            }
        }
        let c = t.cat[x] as usize;
        let (g, nu) = self.tb.gain(c, x, me.u);
        *me = Player { a: me.a | 1 << c, u: nu, s: me.s + g };
    }

    pub fn dice_str(&self, id: usize) -> String {
        let c = &self.tb.cnt[id];
        let v: Vec<String> =
            (0..6).flat_map(|f| std::iter::repeat((f + 1).to_string()).take(c[f] as usize)).collect();
        format!("[{}]", v.join(" "))
    }

    pub fn print_board(&self, sheets: &[[Option<usize>; NC]; 2], p: &[Player; 2]) {
        let cell = |v: Option<usize>| v.map_or("-".to_string(), |v| v.to_string());
        println!("{:<13}{:>6}{:>6}", "", "You", "Bot");
        for c in 0..NC {
            println!("{:>2} {:<10}{:>6}{:>6}", c + 1, CNAME[c], cell(sheets[0][c]), cell(sheets[1][c]));
            if c == 5 {
                let b = |q: &Player| {
                    if q.u >= BORDER {
                        format!("+{BONUS}")
                    } else {
                        format!("{}/{BORDER}", q.u)
                    }
                };
                println!("{:<13}{:>6}{:>6}", "   Bonus", b(&p[0]), b(&p[1]));
            }
        }
        println!("{:<13}{:>6}{:>6}", "   Total", p[0].s, p[1].s);
    }

    /// 人間（先手）対ボット。入力が尽きたらその場で終了する。
    pub fn play(&self, bot: Bot, seed: u64) {
        use std::io::Write;
        let mut lines = std::io::stdin().lines();
        let mut ask = |prompt: &str| -> Option<String> {
            print!("{prompt}");
            std::io::stdout().flush().unwrap();
            let line = lines.next()?.ok()?;
            println!();
            Some(line)
        };
        let tb = &self.tb;
        let mut rng = Rng::new(seed);
        let mut t = Turn::new();
        let mut p = [Player::default(); 2];
        let mut sheets = [[None; NC]; 2];
        let mut lost = 0.0;
        for turn in 0..NC {
            println!("==== {}/{NC} ====", turn + 1);
            self.print_board(&sheets, &p);
            self.set_terminal(Bot::Win, &mut t, &p[0], &p[1]);
            let term = t.k;
            t.solve(tb);
            let mut x = 0;
            for stage in 0..3 {
                while x < FULL0 {
                    x = tb.add[x][rng.die()] as usize;
                }
                println!("{}", self.dice_str(x));
                if stage == 2 {
                    break;
                }
                let keep = loop {
                    let Some(line) = ask("keep> ") else { return };
                    let mut c = [0u8; 6];
                    let ok = line.chars().filter(|ch| !ch.is_whitespace()).all(|ch| {
                        ('1'..='6').contains(&ch) && {
                            c[ch as usize - '1' as usize] += 1;
                            true
                        }
                    });
                    if ok && (0..6).all(|f| c[f] <= tb.cnt[x][f]) {
                        break tb.id[&c] as usize;
                    }
                };
                let best = t.keep[stage][x] as usize;
                println!("  {:6.2}%  {}", t.kv[stage][keep] * 100.0, self.dice_str(keep));
                if t.kv[stage][best] > t.kv[stage][keep] + 1e-9 {
                    println!("  {:6.2}%  {}  best", t.kv[stage][best] * 100.0, self.dice_str(best));
                    lost += t.kv[stage][best] - t.kv[stage][keep];
                }
                x = keep;
                if x >= FULL0 {
                    break;
                }
            }
            let value = |c: usize| {
                let (g, nu) = tb.gain(c, x, p[0].u);
                self.win_value(p[0].a | 1 << c, nu, p[0].s + g, &p[1])
            };
            let c = loop {
                let Some(line) = ask("hand> ") else { return };
                let line = line.trim().to_lowercase();
                let found = (0..NC).find(|&c| {
                    line.parse() == Ok(c + 1) || (!line.is_empty() && CNAME[c].to_lowercase().starts_with(&line))
                });
                if let Some(c) = found.filter(|&c| p[0].a >> c & 1 == 0) {
                    break c;
                }
            };
            let best = t.cat[x] as usize;
            println!("  {:6.2}%  {}", value(c) * 100.0, CNAME[c]);
            if term[x] > value(c) + 1e-9 {
                println!("  {:6.2}%  {}  best", term[x] * 100.0, CNAME[best]);
                lost += term[x] - value(c);
            }
            let (g, nu) = tb.gain(c, x, p[0].u);
            sheets[0][c] = Some(tb.score[x][c] as usize);
            p[0] = Player { a: p[0].a | 1 << c, u: nu, s: p[0].s + g };

            self.set_terminal(bot, &mut t, &p[1], &p[0]);
            t.solve(tb);
            let mut x = 0;
            let mut log = vec![];
            for stage in 0..3 {
                while x < FULL0 {
                    x = tb.add[x][rng.die()] as usize;
                }
                log.push(self.dice_str(x));
                if stage < 2 {
                    x = t.keep[stage][x] as usize;
                    if x >= FULL0 {
                        break;
                    }
                    log.push(format!("keep {}", self.dice_str(x)));
                }
            }
            let c = t.cat[x] as usize;
            let (g, nu) = tb.gain(c, x, p[1].u);
            println!("Bot: {} -> {} {}", log.join(" -> "), CNAME[c], tb.score[x][c]);
            sheets[1][c] = Some(tb.score[x][c] as usize);
            p[1] = Player { a: p[1].a | 1 << c, u: nu, s: p[1].s + g };
        }
        println!("==== end ====");
        self.print_board(&sheets, &p);
        println!("lost {:.2}%", lost * 100.0);
    }

    /// 先手から見た [勝ち, 引き分け, 負け]
    pub fn battle(&self, first: Bot, second: Bot, games: usize, seed: u64) -> [usize; 3] {
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
        std::thread::scope(|sc| {
            let handles: Vec<_> = (0..threads)
                .map(|th| {
                    sc.spawn(move || {
                        let mut rng = Rng::new(seed.wrapping_mul(1000003).wrapping_add(th as u64));
                        let mut t = Turn::new();
                        let mut res = [0; 3];
                        for _ in 0..games / threads + (th < games % threads) as usize {
                            let (mut p, mut q) = (Player::default(), Player::default());
                            for _ in 0..NC {
                                self.play_turn(first, &mut t, &mut p, &q, &mut rng);
                                self.play_turn(second, &mut t, &mut q, &p, &mut rng);
                            }
                            res[match p.s.cmp(&q.s) {
                                std::cmp::Ordering::Greater => 0,
                                std::cmp::Ordering::Equal => 1,
                                std::cmp::Ordering::Less => 2,
                            }] += 1;
                        }
                        res
                    })
                })
                .collect();
            handles.into_iter().map(|h| h.join().unwrap()).fold([0; 3], |mut acc, r| {
                (0..3).for_each(|i| acc[i] += r[i]);
                acc
            })
        })
    }
}

