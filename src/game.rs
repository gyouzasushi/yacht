//! 対局の進行。HTTPサーバもブラウザ内のエンジンも、ここの api を呼ぶ。

use crate::*;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Human,
    /// その場の得点の期待値を最大化する
    Normal,
    /// 期待値最大化だが、ときどき2〜3番手の手を選ぶ
    Strong,
    /// 勝率最大化
    Max,
}

impl Kind {
    fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "human" => Kind::Human,
            "normal" => Kind::Normal,
            "strong" => Kind::Strong,
            "max" => Kind::Max,
            _ => return None,
        })
    }
    fn name(self) -> &'static str {
        match self {
            Kind::Human => "human",
            Kind::Normal => "normal",
            Kind::Strong => "strong",
            Kind::Max => "max",
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Action {
    Keep(usize),
    Score(usize),
}

struct Note {
    player: usize,
    turn: usize,
    action: Action,
    pts: usize,
    grade: &'static str,
    loss: f64,
    best: Option<Action>,
}

pub struct Game {
    kinds: [Kind; 2],
    p: [Player; 2],
    sheets: [[Option<usize>; NC]; 2],
    turn: usize,
    mover: usize,
    rolls: usize,
    x: usize,
    pending: Option<usize>,
    dice: Vec<(usize, bool)>,
    /// 勝率最大化 / 両者EVでの勝率 / 期待値最大化 / その場の得点 のターン内探索
    tw: Turn,
    tf: Turn,
    te: Turn,
    tg: Turn,
    term_w: [f64; NR],
    term_f: [f64; NR],
    log: Vec<Note>,
    hist: Vec<f64>,
    rng: Rng,
    over: bool,
}

impl Game {
    fn new(m: &Model, kinds: [Kind; 2], seed: u64) -> Self {
        let mut g = Self {
            kinds,
            p: [Player::default(); 2],
            sheets: [[None; NC]; 2],
            turn: 0,
            mover: 0,
            rolls: 0,
            x: 0,
            pending: None,
            dice: vec![],
            tw: Turn::new(),
            tf: Turn::new(),
            te: Turn::new(),
            tg: Turn::new(),
            term_w: [0.0; NR],
            term_f: [0.0; NR],
            log: vec![],
            hist: vec![],
            rng: Rng::new(seed),
            over: false,
        };
        g.begin_turn(m);
        g.hist.push(g.p0());
        g
    }

    fn begin_turn(&mut self, m: &Model) {
        let (me, opp) = (self.p[self.mover], self.p[1 - self.mover]);
        m.set_terminal(Bot::Win, &mut self.tw, &me, &opp);
        self.term_w = self.tw.k;
        self.tw.solve(&m.tb);
        m.set_terminal_by(&mut self.tf, &me, |a, u, s| m.ev_win_value(a, u, s, &opp));
        self.term_f = self.tf.k;
        self.tf.solve(&m.tb);
        self.te.set_ev_terminal(&m.tb, &m.ev, me.a, me.u);
        self.te.solve(&m.tb);
        m.set_terminal_by(&mut self.tg, &me, |_, _, s| (s - me.s) as f64);
        self.tg.solve(&m.tb);
        self.rolls = 0;
        self.x = 0;
        self.pending = None;
        self.dice.clear();
    }

    /// 先手の勝率
    fn p0(&self) -> f64 {
        if self.over {
            return match self.p[0].s.cmp(&self.p[1].s) {
                std::cmp::Ordering::Greater => 1.0,
                std::cmp::Ordering::Equal => 0.5,
                std::cmp::Ordering::Less => 0.0,
            };
        }
        let v = match (self.rolls, self.pending) {
            (0, _) => self.tf.value,
            (r, Some(k)) => self.tf.kv[r - 1][k],
            (3, None) => self.term_f[self.x],
            (r, None) => self.tf.vm[r - 1][self.x],
        };
        if self.mover == 0 {
            v
        } else {
            1.0 - v
        }
    }

    fn open(&self, c: usize) -> bool {
        self.p[self.mover].a >> c & 1 == 0
    }

    /// 出目 x の時点で、方策 t が選ぶ手
    fn choice(&self, t: &Turn) -> Action {
        let d = self.rolls - 1;
        if d < 2 && t.keep[d][self.x] as usize != self.x {
            Action::Keep(t.keep[d][self.x] as usize)
        } else {
            Action::Score(t.cat[self.x] as usize)
        }
    }

    fn win_value_of(&self, m: &Model, action: Action) -> f64 {
        match action {
            Action::Keep(k) => self.tw.kv[self.rolls - 1][k],
            Action::Score(c) => {
                let me = &self.p[self.mover];
                let (g, nu) = m.tb.gain(c, self.x, me.u);
                m.win_value(me.a | 1 << c, nu, me.s + g, &self.p[1 - self.mover])
            }
        }
    }

    fn annotate(&mut self, m: &Model, action: Action) {
        let best_action = self.choice(&self.tw);
        let best = if self.rolls < 3 { self.tw.vm[self.rolls - 1][self.x] } else { self.term_w[self.x] };
        let loss = (best - self.win_value_of(m, action)).max(0.0);
        let ev_loss = best - self.win_value_of(m, self.choice(&self.te));
        let grade = match loss {
            l if l < 0.0005 && ev_loss >= 0.01 => "brilliant",
            l if l < 0.0005 => "best",
            l if l < 0.004 => "excellent",
            l if l < 0.012 => "good",
            l if l < 0.03 => "inaccuracy",
            l if l < 0.07 => "mistake",
            _ => "blunder",
        };
        let pts = match action {
            Action::Score(c) => m.tb.score[self.x][c] as usize,
            Action::Keep(_) => 0,
        };
        self.log.push(Note {
            player: self.mover,
            turn: self.turn,
            action,
            pts,
            grade,
            loss,
            best: (loss >= 0.0005 && best_action != action).then_some(best_action),
        });
    }

    fn subsets(&self, m: &Model) -> Vec<usize> {
        let x = &m.tb.cnt[self.x];
        (0..FULL0).filter(|&k| (0..6).all(|f| m.tb.cnt[k][f] <= x[f])).collect()
    }

    fn ai_action(&mut self, m: &Model) -> Action {
        match self.kinds[self.mover] {
            Kind::Max => self.choice(&self.tw),
            Kind::Normal => self.choice(&self.tg),
            _ => {
                if self.rng.below(12) != 0 {
                    return self.choice(&self.te);
                }
                let me = self.p[self.mover];
                let mut options: Vec<(f64, Action)> = (0..NC)
                    .filter(|&c| self.open(c))
                    .map(|c| {
                        let (g, nu) = m.tb.gain(c, self.x, me.u);
                        (g as f64 + m.ev[(me.a | 1 << c) * NU + nu], Action::Score(c))
                    })
                    .collect();
                if self.rolls < 3 {
                    let kv = &self.te.kv[self.rolls - 1];
                    options.extend(self.subsets(m).into_iter().map(|k| (kv[k], Action::Keep(k))));
                }
                options.sort_by(|a, b| b.0.total_cmp(&a.0));
                options[(1 + self.rng.die() % 2).min(options.len() - 1)].1
            }
        }
    }

    fn roll(&mut self, m: &Model) {
        let keep = self.pending.take().unwrap_or(0);
        let mut dice: Vec<(usize, bool)> = (0..6)
            .flat_map(|f| std::iter::repeat((f + 1, true)).take(m.tb.cnt[keep][f] as usize))
            .collect();
        let mut x = keep;
        let mut rolled = vec![];
        while x < FULL0 {
            let f = self.rng.die();
            x = m.tb.add[x][f] as usize;
            rolled.push((f + 1, false));
        }
        rolled.sort();
        dice.extend(rolled);
        self.dice = dice;
        self.x = x;
        self.rolls += 1;
    }

    fn keep(&mut self, m: &Model, k: usize) {
        self.annotate(m, Action::Keep(k));
        self.pending = Some(k);
        let mut left = m.tb.cnt[k];
        for d in self.dice.iter_mut() {
            d.1 = left[d.0 - 1] > 0;
            if d.1 {
                left[d.0 - 1] -= 1;
            }
        }
    }

    fn score(&mut self, m: &Model, c: usize) {
        self.annotate(m, Action::Score(c));
        let me = &mut self.p[self.mover];
        let (g, nu) = m.tb.gain(c, self.x, me.u);
        self.sheets[self.mover][c] = Some(m.tb.score[self.x][c] as usize);
        *me = Player { a: me.a | 1 << c, u: nu, s: me.s + g };
        self.turn += self.mover;
        self.mover ^= 1;
        if self.turn == NC {
            self.over = true;
            self.dice.clear();
        } else {
            self.begin_turn(m);
        }
    }

    fn can_decide(&self) -> bool {
        !self.over && self.rolls > 0 && self.pending.is_none()
    }

    fn human_roll(&mut self, m: &Model, keep: &str) -> Option<()> {
        if self.over || self.kinds[self.mover] != Kind::Human || self.rolls == 3 {
            return None;
        }
        if self.rolls > 0 {
            let mut c = [0u8; 6];
            for ch in keep.chars() {
                c[('1'..='6').contains(&ch).then(|| ch as usize - '1' as usize)?] += 1;
            }
            let k = *m.tb.id.get(&c)? as usize;
            if k >= FULL0 || (0..6).any(|f| c[f] > m.tb.cnt[self.x][f]) {
                return None;
            }
            self.keep(m, k);
        }
        self.roll(m);
        Some(())
    }

    fn human_score(&mut self, m: &Model, c: usize) -> Option<()> {
        if !self.can_decide() || self.kinds[self.mover] != Kind::Human || c >= NC || !self.open(c) {
            return None;
        }
        self.score(m, c);
        Some(())
    }

    fn ai_step(&mut self, m: &Model) -> Option<()> {
        if self.over || self.kinds[self.mover] == Kind::Human {
            return None;
        }
        if !self.can_decide() {
            self.roll(m);
        } else {
            match self.ai_action(m) {
                Action::Keep(k) => self.keep(m, k),
                Action::Score(c) => self.score(m, c),
            }
        }
        Some(())
    }

    fn json(&self, m: &Model) -> String {
        let list = |v: Vec<String>| format!("[{}]", v.join(","));
        let dice_of = |k: usize| {
            list((0..6).flat_map(|f| std::iter::repeat((f + 1).to_string()).take(m.tb.cnt[k][f] as usize)).collect())
        };
        let action = |a: &Action| match a {
            Action::Keep(k) => format!(r#"{{"type":"keep","dice":{}}}"#, dice_of(*k)),
            Action::Score(c) => format!(r#"{{"type":"score","cat":{c}}}"#),
        };
        let players = (0..2).map(|i| {
            let sheet = self.sheets[i].iter().map(|v| v.map_or("null".into(), |v| v.to_string())).collect();
            format!(
                r#"{{"kind":"{}","sheet":{},"upper":{},"total":{}}}"#,
                self.kinds[i].name(),
                list(sheet),
                self.p[i].u,
                self.p[i].s
            )
        });
        let preview = (0..NC).map(|c| {
            if self.can_decide() && self.open(c) {
                m.tb.score[self.x][c].to_string()
            } else {
                "null".into()
            }
        });
        let log = self.log.iter().map(|n| {
            format!(
                r#"{{"player":{},"turn":{},"action":{},"pts":{},"grade":"{}","loss":{:.5},"best":{}}}"#,
                n.player,
                n.turn,
                action(&n.action),
                n.pts,
                n.grade,
                n.loss,
                n.best.as_ref().map_or("null".into(), action)
            )
        });
        format!(
            r#"{{"players":{},"turn":{},"mover":{},"rolls":{},"decide":{},"dice":{},"preview":{},"p0":{:.5},"hist":{},"log":{},"over":{}}}"#,
            list(players.collect()),
            self.turn,
            self.mover,
            self.rolls,
            self.can_decide(),
            list(self.dice.iter().map(|d| format!(r#"{{"v":{},"held":{}}}"#, d.0, d.1)).collect()),
            list(preview.collect()),
            self.p0(),
            list(self.hist.iter().map(|v| format!("{v:.4}")).collect()),
            list(log.collect()),
            self.over
        )
    }
}

/// target は "/api/roll?keep=24" の形の要求。画面に渡す JSON を返す（対局がなければ "null"）。
/// 受け付けられない要求は None。seed は新しい対局を始めるときだけ使う。
pub fn api(m: &Model, game: &mut Option<Game>, target: &str, seed: u64) -> Option<String> {
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let param = |key: &str| query.split('&').filter_map(|kv| kv.split_once('=')).find(|kv| kv.0 == key).map(|kv| kv.1);
    match path {
        "/api/state" => {}
        "/api/new" => *game = Some(Game::new(m, [Kind::parse(param("p0")?)?, Kind::parse(param("p1")?)?], seed)),
        _ => {
            let g = game.as_mut()?;
            match path {
                "/api/roll" => g.human_roll(m, param("keep").unwrap_or(""))?,
                "/api/score" => g.human_score(m, param("c")?.parse().ok()?)?,
                "/api/step" => g.ai_step(m)?,
                _ => return None,
            }
            let p0 = g.p0();
            g.hist.push(p0);
        }
    }
    Some(game.as_ref().map_or("null".into(), |g| g.json(m)))
}
