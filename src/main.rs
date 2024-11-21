use core::fmt;
use rand::Rng;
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
const DICE_CHAR: [&str; MAX_DICE + 1] = ["", "⚀", "⚁", "⚂", "⚃", "⚄", "⚅"];

trait Dice {
    fn rolls(n: usize) -> Vec<usize>;
}

struct AutoDice;
impl Dice for AutoDice {
    fn rolls(n: usize) -> Vec<usize> {
        let mut rng = rand::thread_rng();
        let mut rolls = (0..n)
            .map(|_| rng.gen_range(MIN_DICE..=MAX_DICE))
            .collect::<Vec<_>>();
        rolls.sort();
        rolls
    }
}
struct ManualDice;
impl Dice for ManualDice {
    fn rolls(n: usize) -> Vec<usize> {
        loop {
            let mut input = String::new();
            if let Err(err) = std::io::stdin().read_line(&mut input) {
                eprintln!("Error: {err}");
                continue;
            }
            let mut rolls = match input
                .split_whitespace()
                .map(|s| s.parse::<usize>())
                .collect::<Result<Vec<usize>, _>>()
            {
                Ok(rolls) => rolls,
                Err(err) => {
                    eprintln!("Error: {err}");
                    continue;
                }
            };
            if rolls.len() != n {
                eprintln!("Error: enter {n} numbers.");
                continue;
            }
            if rolls
                .iter()
                .any(|roll| !(MIN_DICE..=MAX_DICE).contains(roll))
            {
                eprintln!("Error: numbers must be between 1 to 6.");
                continue;
            }
            rolls.sort();
            break rolls;
        }
    }
}

trait YachtAction {
    fn select_keep(
        &self,
        achieved: usize,
        upper: usize,
        current_keep: &[usize],
        current_rolls: &[usize],
        current_attempt: usize,
    ) -> Vec<usize>;
    fn select_hand(&self, achieved: usize, upper: usize, rolls: &[usize]) -> Hand;
}

struct Solver {
    dp: Box<[[f64; BONUS_BORDER + 1]; 1 << HAND_COUNT]>,
    all_rolls: Vec<Vec<usize>>,
    rolls_id: HashMap<Vec<usize>, usize>,
    rolls_by_size: Box<[Vec<usize>; ROLLS_SIZE + 1]>,
    unite: Box<[[usize; ALL_ROLLS_COUNT]; ALL_ROLLS_COUNT]>,
    subsets: Box<[Vec<usize>; ALL_ROLLS_COUNT]>,
    prob: Box<[f64; ALL_ROLLS_COUNT]>,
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
            let mut rolls_by_size: Box<[Vec<usize>; ROLLS_SIZE + 1]> =
                Box::new(std::array::from_fn(|_| Vec::new()));
            for i in 0..ALL_ROLLS_COUNT {
                rolls_by_size[all_rolls[i].len()].push(i);
            }
            rolls_by_size
        };

        let unite = {
            let mut unite = Box::new([[0; ALL_ROLLS_COUNT]; ALL_ROLLS_COUNT]);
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
                    unite[i][j] = *rolls_id.get(&rolls).unwrap();
                    all_rolls[j].iter().for_each(|&roll| hist[roll] -= 1);
                }
                all_rolls[i].iter().for_each(|&roll| hist[roll] -= 1);
            }
            unite
        };

        let subsets = {
            let mut subsets: Box<[Vec<usize>; ALL_ROLLS_COUNT]> =
                Box::new(std::array::from_fn(|_| Vec::new()));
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
            let mut prob = Box::new([0.0; ALL_ROLLS_COUNT]);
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
        let mut dp = Box::new([[0.0; BONUS_BORDER + 1]; 1 << HAND_COUNT]);
        for achieved in (0..1 << HAND_COUNT).rev() {
            for upper in (0..=BONUS_BORDER).rev() {
                let mut dp2 = [0.0; ALL_ROLLS_COUNT];
                for hand in Hand::iter() {
                    let hand_usize = hand as usize;
                    if (achieved >> hand_usize & 1) != 0 {
                        continue;
                    }
                    for rolls in 0..ALL_ROLLS_COUNT {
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
                        dp2[rolls].setmax(
                            dp[achieved | 1 << hand_usize][next_upper.min(BONUS_BORDER)]
                                + score as f64
                                + bonus as f64,
                        );
                    }
                }

                for _attempt in (0..MAX_ATTEMPTS).rev() {
                    let mut max_ev = [0.0; ALL_ROLLS_COUNT];
                    for &rolls in &rolls_by_size[ROLLS_SIZE] {
                        for &t in &subsets[rolls] {
                            max_ev[rolls].setmax(dp2[t]);
                        }
                    }
                    for keep in 0..ALL_ROLLS_COUNT {
                        dp2[keep] = 0.0;
                        for &s in &rolls_by_size[ROLLS_SIZE - all_rolls[keep].len()] {
                            dp2[keep] += prob[s] * max_ev[unite[keep][s]];
                        }
                    }
                }
                dp[achieved][upper] = dp2[EMPTY_ROLLS];
            }
        }
        eprintln!("{}", dp[0][0]);

        Self {
            dp,
            all_rolls,
            rolls_by_size,
            subsets,
            prob,
            unite,
            rolls_id,
        }
    }
}
impl YachtAction for Solver {
    fn select_keep(
        &self,
        achieved: usize,
        upper: usize,
        current_keep: &[usize],
        current_rolls: &[usize],
        current_attempt: usize,
    ) -> Vec<usize> {
        let mut dp2 = [0.0; ALL_ROLLS_COUNT];
        for hand in Hand::iter() {
            let hand_usize = hand as usize;
            if (achieved >> hand_usize & 1) != 0 {
                continue;
            }
            for rolls in 0..ALL_ROLLS_COUNT {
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
                dp2[rolls].setmax(
                    self.dp[achieved | 1 << hand_usize][next_upper.min(BONUS_BORDER)]
                        + score as f64
                        + bonus as f64,
                );
            }
        }

        for _attempt in (current_attempt + 1..MAX_ATTEMPTS).rev() {
            let mut max_ev = [0.0; ALL_ROLLS_COUNT];
            for &rolls in &self.rolls_by_size[ROLLS_SIZE] {
                for &t in &self.subsets[rolls] {
                    max_ev[rolls].setmax(dp2[t]);
                }
            }
            for keep in 0..ALL_ROLLS_COUNT {
                dp2[keep] = 0.0;
                for &s in &self.rolls_by_size[ROLLS_SIZE - self.all_rolls[keep].len()] {
                    dp2[keep] += self.prob[s] * max_ev[self.unite[keep][s]];
                }
            }
        }

        let current_keep = *self.rolls_id.get(current_keep).unwrap();
        let current_rolls = *self.rolls_id.get(current_rolls).unwrap();
        let mut selected = 0;
        let mut max = 0.0;
        for &t in &self.subsets[self.unite[current_keep][current_rolls]] {
            if max.setmax(dp2[t]) {
                selected = t;
            }
        }
        self.all_rolls[selected].clone()
    }

    fn select_hand(&self, achieved: usize, upper: usize, rolls: &[usize]) -> Hand {
        assert_ne!(achieved, (1 << HAND_COUNT) - 1);
        let mut selected = Hand::Ace;
        let mut max = f64::MIN;
        for hand in Hand::iter() {
            let hand_usize = hand as usize;
            if (achieved >> hand_usize & 1) != 0 {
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
                self.dp[achieved | 1 << hand_usize][next_upper.min(BONUS_BORDER)]
                    + score as f64
                    + bonus as f64,
            ) {
                selected = hand;
            }
        }
        selected
    }
}

#[derive(Clone, Copy, Debug, strum::EnumIter)]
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
impl fmt::Display for Hand {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Hand::Ace => write!(f, "Ace"),
            Hand::Deuce => write!(f, "Deuce"),
            Hand::Trey => write!(f, "Trey"),
            Hand::Four => write!(f, "Four"),
            Hand::Five => write!(f, "Five"),
            Hand::Six => write!(f, "Six"),
            Hand::Choice => write!(f, "Choice"),
            Hand::FourDice => write!(f, "FourDice"),
            Hand::FullHouse => write!(f, "FullHouce"),
            Hand::ShortStraight => write!(f, "S.Straight"),
            Hand::BigStraight => write!(f, "B.Straight"),
            Hand::Yacht => write!(f, "Yacht"),
        }?;
        Ok(())
    }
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

struct Simulator {
    achieved: usize,
    scores: [usize; HAND_COUNT],
}
impl Simulator {
    fn new() -> Self {
        Self {
            achieved: 0,
            scores: [0; HAND_COUNT],
        }
    }
    fn advance<S: YachtAction, D: Dice>(&mut self, solver: &S) {
        let mut current_keep: Vec<usize> = vec![];
        for current_attempt in 0..MAX_ATTEMPTS {
            let current_rolls = D::rolls(ROLLS_SIZE - current_keep.len());
            eprintln!(
                "rolls: [{}] {}",
                Self::dice_str(&current_keep),
                Self::dice_str(&current_rolls)
            );
            current_keep = solver.select_keep(
                self.achieved,
                self.upper_score(),
                &current_keep,
                &current_rolls,
                current_attempt,
            );
            eprintln!("keep : [{}]", Self::dice_str(&current_keep),);
            if current_keep.len() == ROLLS_SIZE {
                break;
            }
        }
        let rolls = current_keep;
        let hand = solver.select_hand(self.achieved, self.upper_score(), &rolls);
        eprintln!("selected hand: {hand}");
        let score = hand.score(&rolls);
        self.scores[hand as usize] += score;
        self.achieved |= 1 << hand as usize;
        for hand in Hand::iter() {
            let score_str = if (self.achieved >> hand as usize & 1) == 0 {
                "-".to_string()
            } else {
                format!("{}", self.scores[hand as usize])
            };
            eprintln!("{:<10}: {score_str}", hand.to_string());
            if matches!(hand, Hand::Six) {
                let bonus = if self.upper_score() >= BONUS_BORDER {
                    BONUS
                } else {
                    0
                };
                eprintln!("---------");
                eprintln!("{:<10}: {bonus}", "bonus");
                eprintln!("---------");
            }
        }
        eprintln!("---------");
        eprintln!("{:<10}: {}", "total", self.total_score());
    }
    fn upper_score(&self) -> usize {
        (Hand::Ace as usize..=Hand::Six as usize)
            .map(|i| self.scores[i])
            .sum()
    }
    fn total_score(&self) -> usize {
        self.scores.iter().sum::<usize>()
            + if self.upper_score() >= BONUS_BORDER {
                BONUS
            } else {
                0
            }
    }
    fn dice_str(rolls: &[usize]) -> String {
        rolls
            .iter()
            .map(|&roll| DICE_CHAR[roll])
            .collect::<Vec<&str>>()
            .join(" ")
    }
}

fn main() {
    simulate::<AutoDice>(100_000);
    // loop {
    //     let mut simulator = Simulator::new();
    //     for turn in 0..HAND_COUNT {＝
    //         eprintln!("turn #{turn}");
    //         simulator.advance::<Solver, ManualDice>(&solver);
    //         if turn < HAND_COUNT - 1 {
    //             eprintln!();
    //         }
    //     }
    // }
}
fn simulate<D: Dice>(max: usize) {
    let solver = Solver::new();
    let mut score_sum = 0.0;
    for it in 1..=max {
        let mut simulator = Simulator::new();
        for _turn in 0..HAND_COUNT {
            simulator.advance::<Solver, D>(&solver);
        }
        let score = simulator.total_score() as f64;
        score_sum += score;
        if it % 100 == 0 {
            println!(
                "iter = {it}, score = {}, avg = {}",
                score,
                score_sum / it as f64
            );
        }
    }
}
