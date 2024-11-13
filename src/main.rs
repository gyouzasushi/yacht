use std::collections::HashMap;
use strum::IntoEnumIterator;

pub trait SetMinMax {
    fn setmin(&mut self, v: Self) -> bool;
    fn setmax(&mut self, v: Self) -> bool;
}
impl<T> SetMinMax for T
where
    T: PartialOrd,
{
    fn setmin(&mut self, v: T) -> bool {
        *self > v && {
            *self = v;
            true
        }
    }
    fn setmax(&mut self, v: T) -> bool {
        *self < v && {
            *self = v;
            true
        }
    }
}

const MIN_DICE: usize = 1;
const MAX_DICE: usize = 6;
const ROLLS_SIZE: usize = 5;
const MAX_ATTEMPTS: usize = 3;
const HAND_COUNT: usize = 12;
const ALL_ROLLS_COUNT: usize = 462;
const BONUS_BORDER: usize = 63;
const BONUS: usize = 35;
const FACTORIAL: [usize; ROLLS_SIZE + 1] = [1, 1, 2, 6, 24, 120];
const POW6: [usize; ROLLS_SIZE + 1] = [1, 6, 36, 216, 1296, 7776];
const EMPTY_ROLLS: usize = 0;
const EPS: f64 = 1e-9;

trait YachtAction {
    fn select_keep(
        &self,
        achived: usize,
        upper: usize,
        current_keep: &[usize],
        current_rolls: &[usize],
        current_attempt: usize,
    ) -> Vec<usize>;
    fn select_hand(&self, achived: usize, upper: usize, rolls: &[usize]) -> Hand;
}

struct Solver {
    dp: [[f64; BONUS_BORDER + 1]; 1 << HAND_COUNT],
    all_rolls: Vec<Vec<usize>>,
    rolls_by_size: [Vec<usize>; ROLLS_SIZE + 1],
    cup: [[usize; ALL_ROLLS_COUNT]; ALL_ROLLS_COUNT],
    subsets: [Vec<usize>; ALL_ROLLS_COUNT],
    prob: [f64; ALL_ROLLS_COUNT],
}
impl Solver {
    fn new() -> Self {
        let (all_rolls, rolls_id) = {
            let mut all_rolls = vec![];
            let mut rolls_id = HashMap::<Vec<usize>, usize>::new();
            let mut rolls = vec![];
            fn dfs(
                all_rolls: &mut Vec<Vec<usize>>,
                rolls_id: &mut HashMap<Vec<usize>, usize>,
                rolls: &mut Vec<usize>,
            ) {
                let id = all_rolls.len();
                rolls_id.insert(rolls.clone(), id);
                all_rolls.push(rolls.clone());
                if rolls.len() == ROLLS_SIZE {
                    return;
                }
                let min = *rolls.last().unwrap_or(&MIN_DICE);
                for roll in min..=MAX_DICE {
                    rolls.push(roll);
                    dfs(all_rolls, rolls_id, rolls);
                    rolls.pop();
                }
            }
            dfs(&mut all_rolls, &mut rolls_id, &mut rolls);
            assert_eq!(all_rolls.len(), ALL_ROLLS_COUNT);
            assert_eq!(all_rolls[EMPTY_ROLLS], vec![]);
            (all_rolls, rolls_id)
        };

        let rolls_by_size = {
            let mut rolls_by_size: [Vec<usize>; ROLLS_SIZE + 1] =
                std::array::from_fn(|_| Vec::new());
            for i in 0..ALL_ROLLS_COUNT {
                rolls_by_size[all_rolls[i].len()].push(i);
            }
            rolls_by_size
        };

        let cup = {
            let mut cup = [[0; ALL_ROLLS_COUNT]; ALL_ROLLS_COUNT];
            let mut hist = [0; MAX_DICE + 1];
            for i in 0..ALL_ROLLS_COUNT {
                all_rolls[i].iter().for_each(|&roll| hist[roll] += 1);
                for j in 0..ALL_ROLLS_COUNT {
                    if all_rolls[i].len() + all_rolls[j].len() > ROLLS_SIZE {
                        continue;
                    }
                    all_rolls[j].iter().for_each(|&roll| hist[roll] += 1);
                    let rolls = hist
                        .iter()
                        .enumerate()
                        .flat_map(|(i, &count)| std::iter::repeat(i).take(count))
                        .collect::<Vec<_>>();
                    cup[i][j] = *rolls_id.get(&rolls).unwrap();
                    all_rolls[j].iter().for_each(|&roll| hist[roll] -= 1);
                }
                all_rolls[i].iter().for_each(|&roll| hist[roll] -= 1);
            }
            cup
        };

        let subsets = {
            let mut subsets: [Vec<usize>; ALL_ROLLS_COUNT] = std::array::from_fn(|_| Vec::new());
            for (i, rolls) in all_rolls.iter().enumerate() {
                for (j, other) in all_rolls.iter().enumerate() {
                    if (MIN_DICE..=MAX_DICE).all(|target| {
                        other.iter().filter(|&&roll| roll == target).count()
                            >= rolls.iter().filter(|&&roll| roll == target).count()
                    }) {
                        subsets[j].push(i);
                    }
                }
            }
            subsets
        };

        // prob[rolls] := サイコロを1回振って rolls が出る確率
        let prob = {
            // f[rolls] := サイコロの出目が rolls になる確率
            let mut prob = [0.0; ALL_ROLLS_COUNT];
            for (i, rolls) in all_rolls.iter().enumerate() {
                let n = rolls.len();
                let mut hist = [0; MAX_DICE + 1];
                rolls.iter().for_each(|&roll| hist[roll] += 1);
                let mut p = 1.0;
                p *= FACTORIAL[n] as f64;
                hist.iter().for_each(|&count| p /= FACTORIAL[count] as f64);
                p /= POW6[n] as f64;
                prob[i] = p;
            }
            prob
        };

        // dp[achihved][upper]
        let mut dp = [[0.0; BONUS_BORDER + 1]; 1 << HAND_COUNT];
        for achived in (0..1 << HAND_COUNT).rev() {
            for upper in (0..=BONUS_BORDER).rev() {
                // dp2[rolls][attempt]
                let mut dp2 = [[0.0; MAX_ATTEMPTS + 1]; ALL_ROLLS_COUNT];
                for rolls in 0..ALL_ROLLS_COUNT {
                    for hand in Hand::iter() {
                        let hand_usize = hand as usize;
                        if (achived >> hand_usize & 1) != 0 {
                            continue;
                        }
                        let score = hand.score(&all_rolls[rolls]);
                        let next_upper =
                            if (Hand::Ace as usize..=Hand::Six as usize).contains(&hand_usize) {
                                upper + score
                            } else {
                                upper
                            };
                        let bonus = if upper < BONUS_BORDER && next_upper >= BONUS_BORDER {
                            BONUS
                        } else {
                            0
                        };
                        dp2[rolls][MAX_ATTEMPTS].setmax(
                            dp[achived | 1 << hand_usize][next_upper.min(BONUS_BORDER)]
                                + score as f64
                                + bonus as f64,
                        );
                    }
                }
                for attempt in (0..MAX_ATTEMPTS).rev() {
                    for keep in 0..ALL_ROLLS_COUNT {
                        for &s in &rolls_by_size[ROLLS_SIZE - all_rolls[keep].len()] {
                            let mut max_ev = 0.0;
                            for &t in &subsets[s] {
                                max_ev.setmax(dp2[cup[keep][t]][attempt + 1]);
                            }
                            dp2[keep][attempt] += prob[s] * max_ev;
                        }
                    }
                }
                dp[achived][upper] = dp2[EMPTY_ROLLS][0];
            }
        }

        Self {
            dp,
            all_rolls,
            rolls_by_size,
            subsets,
            prob,
            cup,
        }
    }
}
impl YachtAction for Solver {
    fn select_keep(
        &self,
        achived: usize,
        upper: usize,
        current_keep: &[usize],
        current_rolls: &[usize],
        current_attempt: usize,
    ) -> Vec<usize> {
        let mut dp2 = [[0.0; MAX_ATTEMPTS + 1]; ALL_ROLLS_COUNT];
        for rolls in 0..ALL_ROLLS_COUNT {
            for hand in Hand::iter() {
                let hand_usize = hand as usize;
                if (achived >> hand_usize & 1) != 0 {
                    continue;
                }
                let score = hand.score(&self.all_rolls[rolls]);
                let next_upper = if (Hand::Ace as usize..=Hand::Six as usize).contains(&hand_usize)
                {
                    upper + score
                } else {
                    upper
                };
                let bonus = if upper < BONUS_BORDER && next_upper >= BONUS_BORDER {
                    BONUS
                } else {
                    0
                };
                dp2[rolls][MAX_ATTEMPTS].setmax(
                    self.dp[achived | 1 << hand_usize][next_upper.min(BONUS_BORDER)]
                        + score as f64
                        + bonus as f64,
                );
            }
        }

        let mut selected = 0;
        let mut max = 0.0;
        for attempt in (0..MAX_ATTEMPTS).rev() {
            for keep in 0..ALL_ROLLS_COUNT {
                for &s in &self.rolls_by_size[ROLLS_SIZE - self.all_rolls[keep].len()] {
                    let mut max_ev = 0.0;
                    for &t in &self.subsets[s] {
                        if attempt == current_attempt
                            && self.all_rolls[keep] == current_keep
                            && self.all_rolls[s] == current_rolls
                            && max.setmax(dp2[self.cup[keep][t]][attempt + 1])
                        {
                            selected = t;
                        }
                        max_ev.setmax(dp2[self.cup[keep][t]][attempt + 1]);
                    }
                    dp2[keep][attempt] += self.prob[s] * max_ev;
                }
            }
        }
        self.all_rolls[selected].clone()
    }

    fn select_hand(&self, achived: usize, upper: usize, rolls: &[usize]) -> Hand {
        assert_ne!(achived, (1 << HAND_COUNT) - 1);
        let mut selected = Hand::Ace;
        let mut max = 0.0;
        for hand in Hand::iter() {
            let hand_usize = hand as usize;
            if (achived >> hand_usize & 1) != 0 {
                continue;
            }
            let score = hand.score(rolls);
            let next_upper = if (Hand::Ace as usize..=Hand::Six as usize).contains(&hand_usize) {
                upper + score
            } else {
                upper
            };
            let bonus = if upper < BONUS_BORDER && next_upper >= BONUS_BORDER {
                BONUS
            } else {
                0
            };
            if max.setmax(
                self.dp[achived | 1 << hand_usize][next_upper.min(BONUS_BORDER)]
                    + score as f64
                    + bonus as f64,
            ) {
                selected = hand;
            }
        }
        selected
    }
}

#[derive(Clone, Copy, strum::EnumIter)]
enum Hand {
    Ace,
    Deuce,
    Trey,
    Four,
    Five,
    Six,
    Choice,
    FourDice,
    FullHouse,
    ShortStraight,
    BigStraight,
    Yacht,
}

impl Hand {
    fn score(&self, rolls: &[usize]) -> usize {
        if rolls.len() < ROLLS_SIZE {
            return 0;
        }
        match self {
            Hand::Ace => rolls.iter().filter(|&&roll| roll == 1).sum(),
            Hand::Deuce => rolls.iter().filter(|&&roll| roll == 2).sum(),
            Hand::Trey => rolls.iter().filter(|&&roll| roll == 3).sum(),
            Hand::Four => rolls.iter().filter(|&&roll| roll == 4).sum(),
            Hand::Five => rolls.iter().filter(|&&roll| roll == 5).sum(),
            Hand::Six => rolls.iter().filter(|&&roll| roll == 6).sum(),
            Hand::Choice => rolls.iter().sum(),
            Hand::FourDice => {
                if (MIN_DICE..=MAX_DICE)
                    .any(|target| rolls.iter().filter(|&&roll| roll == target).count() >= 4)
                {
                    rolls.iter().sum()
                } else {
                    0
                }
            }
            Hand::FullHouse => {
                if ((MIN_DICE..=MAX_DICE)
                    .any(|target| rolls.iter().filter(|&&roll| roll == target).count() == 2)
                    && (MIN_DICE..=MAX_DICE)
                        .any(|target| rolls.iter().filter(|&&roll| roll == target).count() == 3))
                    || (MIN_DICE..=MAX_DICE)
                        .any(|target| rolls.iter().filter(|&&roll| roll == target).count() == 5)
                {
                    rolls.iter().sum()
                } else {
                    0
                }
            }
            Hand::ShortStraight => {
                if (1..=3)
                    .any(|l| (l..l + 4).all(|target| rolls.iter().any(|&roll| target == roll)))
                {
                    15
                } else {
                    0
                }
            }
            Hand::BigStraight => {
                if (1..=2)
                    .any(|l| (l..l + 5).all(|target| rolls.iter().any(|&roll| target == roll)))
                {
                    30
                } else {
                    0
                }
            }
            Hand::Yacht => {
                if rolls.iter().min() == rolls.iter().max() {
                    50
                } else {
                    0
                }
            }
        }
    }
}

fn main() {
    let solver = Solver::new();
}
