//! 勝率最大化ボットのテーブル検証と、EVボットとの対戦。

use std::collections::HashMap;
use std::time::Instant;
use yacht::*;

// ---- 検証 ----

fn verify(tb: &Tables, ev: &[f64], d: &[Vec<f32>], w: &[Vec<f32>]) {
    let (mut max_sum_err, mut max_mean_err, mut min_gap) = (0.0f64, 0.0f64, f64::MAX);
    for i in 0..NA * NU {
        if !tb.valid(i / NU, i % NU) {
            continue;
        }
        let sum: f64 = d[i].iter().map(|&v| v as f64).sum();
        let mean: f64 = d[i].iter().enumerate().map(|(r, &v)| r as f64 * v as f64).sum();
        max_sum_err = max_sum_err.max((sum - 1.0).abs());
        max_mean_err = max_mean_err.max((mean - ev[i]).abs());
        assert_eq!(d[i].len(), w[i].len());
        assert_eq!(w[i][0], 1.0);
        let mut ccdf = sum;
        for r in 0..w[i].len() {
            if r > 0 {
                assert!(w[i][r] <= w[i][r - 1] + 1e-5, "W not monotone");
            }
            min_gap = min_gap.min(w[i][r] as f64 - ccdf);
            ccdf -= d[i][r] as f64;
        }
    }
    println!("D: 行和の誤差 max {max_sum_err:.2e}, 平均とEV表の差 max {max_mean_err:.2e}");
    println!("W - CCDF(D) の最小値 {min_gap:.2e}");
    assert!(max_sum_err < 1e-4 && max_mean_err < 1e-2 && min_gap > -1e-4);

    // 残り1役の W を、遷移確率と部分集合を別実装で作った総当たりと突き合わせる
    let mut trans: Vec<HashMap<usize, f64>> = vec![HashMap::new(); NR];
    let id: HashMap<[u8; 6], usize> = tb.cnt.iter().enumerate().map(|(i, c)| (*c, i)).collect();
    for k in 0..NR {
        let n = 5 - tb.cnt[k].iter().sum::<u8>() as u32;
        for seq in 0..6usize.pow(n) {
            let mut c = tb.cnt[k];
            let mut s = seq;
            for _ in 0..n {
                c[s % 6] += 1;
                s /= 6;
            }
            *trans[k].entry(id[&c]).or_default() += 1.0 / 6f64.powi(n as i32);
        }
    }
    let all_subs: Vec<Vec<usize>> = (0..NR)
        .map(|x| (0..NR).filter(|&k| (0..6).all(|f| tb.cnt[k][f] <= tb.cnt[x][f])).collect())
        .collect();
    let mut max_err = 0.0f64;
    for c in 0..NC {
        let a = ALL ^ (1 << c);
        for u in (0..NU).filter(|&u| tb.valid(a, u)) {
            let row = &w[a * NU + u];
            for r in 1..row.len() {
                let mut v: Vec<f64> = (0..NR)
                    .map(|x| if x >= FULL0 && tb.gain(c, x, u).0 >= r { 1.0 } else { 0.0 })
                    .collect();
                for _ in 0..2 {
                    let k: Vec<f64> =
                        (0..NR).map(|k| trans[k].iter().map(|(&x, &p)| p * v[x]).sum()).collect();
                    for x in FULL0..NR {
                        v[x] = all_subs[x].iter().map(|&s| k[s]).fold(0.0, f64::max);
                    }
                }
                let exact: f64 = trans[0].iter().map(|(&x, &p)| p * v[x]).sum();
                max_err = max_err.max((exact - row[r] as f64).abs());
            }
        }
    }
    println!("残り1役の W と総当たりの差 max {max_err:.2e}");
    assert!(max_err < 1e-5);
}

/// 16ビットに丸めた表での勝率見積もりを、丸める前の表での計算と突き合わせる
fn verify_quantized(m: &Model, d: &[Vec<f32>], w: &[Vec<f32>]) {
    let float = |mine: &[f64], s: usize, opp: &Player| -> f64 {
        let at = |r: i64| if r <= 0 { 1.0 } else { mine.get(r as usize).copied().unwrap_or(0.0) };
        let base = opp.s as i64 - s as i64;
        d[opp.a * NU + opp.u]
            .iter()
            .enumerate()
            .map(|(t, &p)| p as f64 * 0.5 * (at(base + t as i64) + at(base + t as i64 + 1)))
            .sum()
    };
    let states: Vec<usize> = (0..NA * NU).filter(|&i| m.tb.valid(i / NU, i % NU)).collect();
    let mut rng = Rng::new(7);
    let (mut max_w, mut max_ev) = (0.0f64, 0.0f64);
    for _ in 0..20_000 {
        let me = states[rng.below(states.len())];
        let them = states[rng.below(states.len())];
        let (s, opp) = (rng.below(250), Player { a: them / NU, u: them % NU, s: rng.below(250) });
        let row: Vec<f64> = w[me].iter().map(|&v| v as f64).collect();
        let mut ccdf: Vec<f64> = d[me].iter().rev().scan(0.0, |acc, &p| { *acc += p as f64; Some(*acc) }).collect();
        ccdf.reverse();
        max_w = max_w.max((m.win_value(me / NU, me % NU, s, &opp) - float(&row, s, &opp)).abs());
        max_ev = max_ev.max((m.ev_win_value(me / NU, me % NU, s, &opp) - float(&ccdf, s, &opp)).abs());
    }
    println!("16ビット化による勝率見積もりの差 max: W {max_w:.2e}, EV {max_ev:.2e}");
    assert!(max_w < 5e-5 && max_ev < 5e-5);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("play") {
        let bot = if args.get(1).map(String::as_str) == Some("ev") { Bot::Ev } else { Bot::Win };
        let seed = args.get(2).map_or_else(
            || std::time::UNIX_EPOCH.elapsed().unwrap().as_nanos() as u64,
            |s| s.parse().unwrap(),
        );
        return Model::compute().play(bot, seed);
    }
    let games: usize = args.first().map_or(1_000_000, |s| s.parse().unwrap());
    let tb = Tables::new();

    let n: Vec<u128> = (0..=NC as u32).map(|pc| tb.states(pc).len() as u128).collect();
    let pairs: u128 = (0..=NC).map(|t| n[t] * n[t]).sum::<u128>()
        + (0..NC).map(|t| n[t + 1] * n[t]).sum::<u128>();
    println!("到達可能な (achieved, upper): {}", n.iter().sum::<u128>());
    println!("両者の (achieved, upper) の組（手番込み）: {pairs:.3e}", pairs = pairs as f64);

    let t0 = Instant::now();
    let ev = compute_ev(&tb);
    println!("EV表: {:.2?}, 初期状態の期待値 {:.6}", t0.elapsed(), ev[0]);
    let t0 = Instant::now();
    let d = compute_d(&tb, &ev);
    println!("D: {:.2?}", t0.elapsed());
    let t0 = Instant::now();
    let w = compute_w(&tb);
    let cells: usize = w.iter().map(|r| r.len()).sum();
    println!("W: {:.2?}, {} セル ({} MB)", t0.elapsed(), cells, cells * 4 >> 20);
    verify(&tb, &ev, &d, &w);

    let m = Model::new(tb, ev, &d, &w);
    verify_quantized(&m, &d, &w);
    let start = Player::default();
    println!(
        "EVボット相手の最善応答の上界（相手の最終スコアを事前に知っている場合）: {:.4}%",
        m.win_value(0, 0, 0, &start) * 100.0
    );
    for th in [150, 200, 250] {
        let percent = |t: &table::Table| t.row(0)[th] as f64 / table::Q * 100.0;
        println!("  {th}点以上: EV方策 {:.4}% / しきい値最適 {:.4}%", percent(&m.d), percent(&m.w));
    }

    let report = |label: &str, r: [usize; 3], flip: bool| {
        let g = (r[0] + r[1] + r[2]) as f64;
        let (win, lose) = if flip { (r[2], r[0]) } else { (r[0], r[2]) };
        let p = (win as f64 + 0.5 * r[1] as f64) / g;
        let var = (win as f64 + 0.25 * r[1] as f64) / g - p * p;
        println!(
            "{label}: 勝 {:.3}% 分 {:.3}% 負 {:.3}% → 勝+分/2 = {:.3}% ± {:.3}%",
            win as f64 * 100.0 / g,
            r[1] as f64 * 100.0 / g,
            lose as f64 * 100.0 / g,
            p * 100.0,
            (var / g).sqrt() * 100.0
        );
        p
    };
    let t0 = Instant::now();
    report("対照 EV(先) vs EV(後) の先手", m.battle(Bot::Ev, Bot::Ev, games, 1), false);
    let a = report("Win(先) vs EV(後) の Win", m.battle(Bot::Win, Bot::Ev, games, 2), false);
    let b = report("EV(先) vs Win(後) の Win", m.battle(Bot::Ev, Bot::Win, games, 3), true);
    println!("先後平均: {:.3}% （{games} 局 × 3, {:.2?}）", (a + b) * 50.0, t0.elapsed());
}
