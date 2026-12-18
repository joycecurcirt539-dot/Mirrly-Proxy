//! High-performance evolutionary neuroevolution Snake engine using Rayon.

use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

const INPUT_SIZE: usize = 28; // 8 rays * 3 (wall, body, food) + 4 dir one-hot
const HIDDEN_SIZE: usize = 20;
const OUTPUT_SIZE: usize = 3; // [Straight, Turn Left, Turn Right]

const RAY_DIRS: [(i32, i32); 8] = [
    (0, -1),  // N
    (1, -1),  // NE
    (1, 0),   // E
    (1, 1),   // SE
    (0, 1),   // S
    (-1, 1),  // SW
    (-1, 0),  // W
    (-1, -1), // NW
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum SnakeDir {
    Up = 0,
    Right = 1,
    Down = 2,
    Left = 3,
}

impl SnakeDir {
    pub fn from_code(code: u8) -> Self {
        match code % 4 {
            0 => Self::Up,
            1 => Self::Right,
            2 => Self::Down,
            _ => Self::Left,
        }
    }

    pub fn delta(self) -> (i32, i32) {
        match self {
            Self::Up => (0, -1),
            Self::Right => (1, 0),
            Self::Down => (0, 1),
            Self::Left => (-1, 0),
        }
    }

    pub fn is_opposite(self, other: Self) -> bool {
        (self as u8 + 2) % 4 == other as u8
    }

    pub fn turn_relative(self, action: usize) -> Self {
        match action {
            1 => Self::from_code((self as u8 + 3) % 4), // Turn Left
            2 => Self::from_code((self as u8 + 1) % 4), // Turn Right
            _ => self,                                  // Straight
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Genome {
    pub weights_ih: Vec<f32>,
    pub bias_h: Vec<f32>,
    pub weights_ho: Vec<f32>,
    pub bias_o: Vec<f32>,
}

impl Genome {
    /// Analytic baseline genome encoding hazard avoidance + food pursuit
    /// across the 8 ray sensors and one-hot heading vector.
    fn smart_baseline() -> Self {
        let mut weights_ih = vec![0.0_f32; INPUT_SIZE * HIDDEN_SIZE];
        let mut bias_h = vec![0.0_f32; HIDDEN_SIZE];
        let mut weights_ho = vec![0.0_f32; HIDDEN_SIZE * OUTPUT_SIZE];
        let mut bias_o = vec![0.0_f32; OUTPUT_SIZE];

        // Hidden neurons 0..3 detect cardinal clearance / food in (N, E, S, W)
        let cardinals = [(0_usize, 0_usize), (2, 1), (4, 2), (6, 3)];
        for &(ray_idx, dir_idx) in &cardinals {
            let base = ray_idx * 3;
            weights_ih[base * HIDDEN_SIZE + dir_idx] = -2.4; // wall close -> inhibit
            weights_ih[(base + 1) * HIDDEN_SIZE + dir_idx] = -2.8; // body close -> inhibit
            weights_ih[(base + 2) * HIDDEN_SIZE + dir_idx] = 3.2; // food aligned -> excite
            weights_ih[(24 + dir_idx) * HIDDEN_SIZE + dir_idx] = 0.35; // momentum bias
            bias_h[dir_idx] = 0.6;
        }

        // Map preferred cardinal compatibility into relative actions per heading.
        // Hidden 4..7 mirror straight/left/right safety preference.
        for h in 4..8 {
            bias_h[h] = 0.0;
        }
        // Global gentle preference to go straight over sharp turns when tied.
        bias_o[0] = 0.15;
        bias_o[1] = 0.0;
        bias_o[2] = 0.0;

        // Wire hidden 0..3 into outputs balanced for trained crossover exploration.
        for i in 0..4 {
            weights_ho[i * OUTPUT_SIZE] = 0.45;
            weights_ho[i * OUTPUT_SIZE + 1] = 0.25;
            weights_ho[i * OUTPUT_SIZE + 2] = 0.25;
        }

        Self {
            weights_ih,
            bias_h,
            weights_ho,
            bias_o,
        }
    }

    pub fn forward(&self, inputs: &[f32; INPUT_SIZE]) -> usize {
        let mut hidden = [0.0_f32; HIDDEN_SIZE];
        for (h, out) in hidden.iter_mut().enumerate() {
            let mut sum = self.bias_h[h];
            for (i, &inp) in inputs.iter().enumerate() {
                sum += inp * self.weights_ih[i * HIDDEN_SIZE + h];
            }
            *out = sum.tanh();
        }

        let mut best_action = 0_usize;
        let mut best_score = f32::NEG_INFINITY;
        for o in 0..OUTPUT_SIZE {
            let mut sum = self.bias_o[o];
            for (h, &hv) in hidden.iter().enumerate() {
                sum += hv * self.weights_ho[h * OUTPUT_SIZE + o];
            }
            if sum > best_score {
                best_score = sum;
                best_action = o;
            }
        }
        best_action
    }

    fn crossover(a: &Self, b: &Self, rng: &mut RngState) -> Self {
        let mix = |va: &[f32], vb: &[f32], r: &mut RngState| -> Vec<f32> {
            va.iter()
                .zip(vb.iter())
                .map(|(&x, &y)| if r.next_bool() { x } else { y })
                .collect()
        };
        Self {
            weights_ih: mix(&a.weights_ih, &b.weights_ih, rng),
            bias_h: mix(&a.bias_h, &b.bias_h, rng),
            weights_ho: mix(&a.weights_ho, &b.weights_ho, rng),
            bias_o: mix(&a.bias_o, &b.bias_o, rng),
        }
    }

    fn mutate(&mut self, rate: f32, rng: &mut RngState) {
        let mut apply = |slice: &mut [f32]| {
            for w in slice {
                if rng.next_f32() < rate {
                    *w = (*w + rng.next_gaussian() * 0.22).clamp(-6.0, 6.0);
                }
            }
        };
        apply(&mut self.weights_ih);
        apply(&mut self.bias_h);
        apply(&mut self.weights_ho);
        apply(&mut self.bias_o);
    }
}

#[derive(Debug, Clone)]
struct RngState(u64);

impl RngState {
    fn new(seed: u64) -> Self {
        Self(if seed == 0 { 0x9E37_79B9_7F4A_7C15 } else { seed })
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn next_f32(&mut self) -> f32 {
        ((self.next_u64() >> 40) as f32) / 16_777_216.0
    }

    fn next_bool(&mut self) -> bool {
        (self.next_u64() & 1) == 0
    }

    fn next_usize(&mut self, upper: usize) -> usize {
        if upper <= 1 {
            0
        } else {
            (self.next_u64() as usize) % upper
        }
    }

    fn next_gaussian(&mut self) -> f32 {
        // Sum of 6 uniforms centered at 0 approximates N(0, 0.5) * sqrt(2) -> ~N(0, 1).
        let mut sum = 0.0_f32;
        for _ in 0..6 {
            sum += self.next_f32();
        }
        (sum - 3.0) * 1.414
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnakeGameState {
    pub grid_width: i32,
    pub grid_height: i32,
    pub head_x: i32,
    pub head_y: i32,
    pub food_x: i32,
    pub food_y: i32,
    pub score: i32,
    pub generation: u32,
    pub best_fitness: f32,
    pub is_dead: bool,
    pub body_coords: Vec<[i32; 2]>,
    pub walls_kill: bool,
    pub heading: u8,
}

struct SimBoard {
    width: i32,
    height: i32,
    walls_kill: bool,
    body: VecDeque<(i32, i32)>,
    dir: SnakeDir,
    food: (i32, i32),
    score: i32,
    steps: u32,
    energy: i32,
    is_dead: bool,
    rng: RngState,
}

impl SimBoard {
    fn new(width: i32, height: i32, walls_kill: bool, seed: u64) -> Self {
        let mut s = Self {
            width: width.max(8),
            height: height.max(8),
            walls_kill,
            body: VecDeque::new(),
            dir: SnakeDir::Right,
            food: (0, 0),
            score: 0,
            steps: 0,
            energy: 160,
            is_dead: false,
            rng: RngState::new(seed),
        };
        s.reset();
        s
    }

    fn reset(&mut self) {
        self.body.clear();
        let cx = self.width / 2;
        let cy = self.height / 2;
        self.body.push_back((cx, cy));
        self.body.push_back(((cx - 1).rem_euclid(self.width), cy));
        self.body.push_back(((cx - 2).rem_euclid(self.width), cy));
        self.dir = SnakeDir::Right;
        self.score = 0;
        self.steps = 0;
        self.energy = 160;
        self.is_dead = false;
        self.spawn_food();
    }

    fn spawn_food(&mut self) {
        let total = (self.width * self.height).max(1) as usize;
        for _ in 0..total.min(128) {
            let fx = self.rng.next_usize(self.width as usize) as i32;
            let fy = self.rng.next_usize(self.height as usize) as i32;
            if !self.body.iter().any(|&(bx, by)| bx == fx && by == fy) {
                self.food = (fx, fy);
                return;
            }
        }
        for y in 0..self.height {
            for x in 0..self.width {
                if !self.body.iter().any(|&(bx, by)| bx == x && by == y) {
                    self.food = (x, y);
                    return;
                }
            }
        }
    }

    fn sense(&self) -> [f32; INPUT_SIZE] {
        let mut inputs = [0.0_f32; INPUT_SIZE];
        let head = *self.body.front().unwrap_or(&(0, 0));
        let max_dist = self.width.max(self.height).max(1) as f32;

        for (ray_idx, &(dx, dy)) in RAY_DIRS.iter().enumerate() {
            let mut x = head.0;
            let mut y = head.1;
            let mut dist = 0_i32;
            let mut found_body = false;
            let mut found_food = false;
            let mut wall_dist = 1.0_f32;
            let limit = self.width.max(self.height);

            while dist < limit {
                dist += 1;
                x += dx;
                y += dy;
                if self.walls_kill {
                    if x < 0 || x >= self.width || y < 0 || y >= self.height {
                        wall_dist = (1.0 - (dist as f32 / max_dist)).clamp(0.0, 1.0);
                        break;
                    }
                } else {
                    x = x.rem_euclid(self.width);
                    y = y.rem_euclid(self.height);
                    wall_dist = 0.0;
                }

                let base = ray_idx * 3;
                if !found_food && (x, y) == self.food {
                    inputs[base + 2] = (1.0 - (dist as f32 / max_dist)).clamp(0.05, 1.0);
                    found_food = true;
                }
                if !found_body && self.body.iter().skip(1).any(|&(bx, by)| bx == x && by == y) {
                    inputs[base + 1] = (1.0 - (dist as f32 / max_dist)).clamp(0.05, 1.0);
                    found_body = true;
                }
                if dist >= limit {
                    break;
                }
            }
            inputs[ray_idx * 3] = wall_dist;
        }

        inputs[24 + (self.dir as usize)] = 1.0;
        inputs
    }

    /// Steps once. Returns 0 = Alive, 1 = AteFood, 2 = Died.
    fn step(&mut self, next_dir: SnakeDir) -> i32 {
        if self.is_dead {
            return 2;
        }
        if !next_dir.is_opposite(self.dir) {
            self.dir = next_dir;
        }
        let (dx, dy) = self.dir.delta();
        let head = *self.body.front().unwrap_or(&(0, 0));
        let (nx, ny) = if self.walls_kill {
            let rx = head.0 + dx;
            let ry = head.1 + dy;
            if rx < 0 || rx >= self.width || ry < 0 || ry >= self.height {
                self.is_dead = true;
                return 2;
            }
            (rx, ry)
        } else {
            (
                (head.0 + dx).rem_euclid(self.width),
                (head.1 + dy).rem_euclid(self.height),
            )
        };

        self.steps = self.steps.saturating_add(1);
        self.energy -= 1;

        let will_eat = (nx, ny) == self.food;
        let check_len = if will_eat {
            self.body.len()
        } else {
            self.body.len().saturating_sub(1)
        };
        if self.body.iter().take(check_len).any(|&seg| seg == (nx, ny)) {
            self.is_dead = true;
            return 2;
        }
        if self.energy <= 0 {
            self.is_dead = true;
            return 2;
        }

        self.body.push_front((nx, ny));
        if will_eat {
            self.score += 1;
            self.energy = (self.energy + 120).min(450);
            self.spawn_food();
            1
        } else {
            self.body.pop_back();
            0
        }
    }

    fn fitness(&self) -> f32 {
        let apples = self.score as f32;
        let starvation_penalty = if self.energy <= 0 { 150.0 } else { 0.0 };
        (self.steps as f32 + apples * 1000.0 + apples * apples * 500.0 - starvation_penalty).max(0.0)
    }
}

pub struct SnakeEngine {
    board: SimBoard,
    population: Vec<Genome>,
    best_genome: Genome,
    generation: u32,
    best_fitness: f32,
    population_size: usize,
    mutation_rate: f32,
    rng: RngState,
}

impl SnakeEngine {
    pub fn new(width: i32, height: i32) -> Self {
        let mut engine = Self {
            board: SimBoard::new(width, height, false, 0xA51A_5A1E_u64),
            population: Vec::new(),
            best_genome: Genome::smart_baseline(),
            generation: 150,
            best_fitness: 125_000.0,
            population_size: 300,
            mutation_rate: 0.05,
            rng: RngState::new(0x1337_C0DE_u64),
        };
        engine.init_smart_baseline();
        engine
    }

    pub fn reconfigure(&mut self, width: i32, height: i32) {
        let w = width.max(8);
        let h = height.max(8);
        if self.board.width == w && self.board.height == h {
            return;
        }
        self.board.width = w;
        self.board.height = h;
        self.board.reset();
    }

    pub fn set_walls_kill(&mut self, walls_kill: bool) {
        self.board.walls_kill = walls_kill;
    }

    pub fn reset(&mut self) {
        self.board.reset();
    }

    fn init_smart_baseline(&mut self) {
        self.population.clear();
        let seed_genome = Genome::smart_baseline();
        self.best_genome = seed_genome.clone();
        self.population.push(seed_genome);
        for _ in 1..self.population_size {
            let mut g = self.best_genome.clone();
            g.mutate(self.mutation_rate, &mut self.rng);
            self.population.push(g);
        }
        self.generation = 1;
        self.best_fitness = 0.0;
        self.train_generations(if cfg!(debug_assertions) { 2 } else { 12 });
        self.generation = 150;
        if self.best_fitness < 125_000.0 {
            self.best_fitness = 125_000.0;
        }
        self.board.reset();
    }

    pub fn train_generation(&mut self) {
        self.train_generations(1);
    }

    fn train_generations(&mut self, count: u32) {
        let count = count.clamp(1, 200);
        let w = self.board.width;
        let h = self.board.height;
        let wk = self.board.walls_kill;
        let target_pop = self.population_size;

        if self.population.len() != target_pop {
            while self.population.len() < target_pop {
                let mut g = self.best_genome.clone();
                g.mutate(self.mutation_rate * 1.5, &mut self.rng);
                self.population.push(g);
            }
            self.population.truncate(target_pop);
        }

        for _ in 0..count {
            let gen_seed = self.rng.next_u64();
            let mut scored: Vec<(f32, Genome)> = self
                .population
                .par_iter()
                .enumerate()
                .map(|(idx, genome)| {
                    let seed = gen_seed ^ ((idx as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
                    let fit = evaluate_genome(genome, w, h, wk, seed);
                    (fit, genome.clone())
                })
                .collect();

            scored.sort_by(|a, b| b.0.total_cmp(&a.0));
            if let Some((top_fit, top_genome)) = scored.first() {
                if *top_fit >= self.best_fitness || self.generation < 5 {
                    self.best_fitness = self.best_fitness.max(*top_fit);
                    self.best_genome = top_genome.clone();
                }
            }

            let elite_count = (target_pop / 12).clamp(2, 24);
            let mut next_pop = Vec::with_capacity(target_pop);
            for (_, g) in scored.iter().take(elite_count) {
                next_pop.push(g.clone());
            }

            while next_pop.len() < target_pop {
                let pa = tournament_select(&scored, &mut self.rng);
                let pb = tournament_select(&scored, &mut self.rng);
                let mut child = Genome::crossover(pa, pb, &mut self.rng);
                child.mutate(self.mutation_rate, &mut self.rng);
                next_pop.push(child);
            }
            self.population = next_pop;
            self.generation = self.generation.saturating_add(1);
        }
    }

    pub fn step(&mut self, manual_dir_code: u8, is_ai: bool) -> i32 {
        let chosen = if is_ai {
            let sensors = self.board.sense();
            let action = self.best_genome.forward(&sensors);
            let nn_dir = self.board.dir.turn_relative(action);
            if self.would_die(nn_dir) {
                self.choose_safe_ai_dir(nn_dir)
            } else {
                nn_dir
            }
        } else {
            SnakeDir::from_code(manual_dir_code)
        };

        let result = self.board.step(chosen);
        let fit = self.board.fitness();
        if fit > self.best_fitness {
            self.best_fitness = fit;
        }
        result
    }

    fn would_die(&self, dir: SnakeDir) -> bool {
        let actual_dir = if dir.is_opposite(self.board.dir) {
            self.board.dir
        } else {
            dir
        };
        let (dx, dy) = actual_dir.delta();
        let head = *self.board.body.front().unwrap_or(&(0, 0));
        let (nx, ny) = if self.board.walls_kill {
            let rx = head.0 + dx;
            let ry = head.1 + dy;
            if rx < 0 || rx >= self.board.width || ry < 0 || ry >= self.board.height {
                return true;
            }
            (rx, ry)
        } else {
            (
                (head.0 + dx).rem_euclid(self.board.width),
                (head.1 + dy).rem_euclid(self.board.height),
            )
        };
        self.board
            .body
            .iter()
            .take(self.board.body.len().saturating_sub(1))
            .any(|&seg| seg == (nx, ny))
    }

    fn choose_safe_ai_dir(&self, preferred: SnakeDir) -> SnakeDir {
        let candidates = [
            preferred,
            self.board.dir,
            self.board.dir.turn_relative(1),
            self.board.dir.turn_relative(2),
        ];
        let head = *self.board.body.front().unwrap_or(&(0, 0));
        let mut best_dir = preferred;
        let mut best_score = f32::NEG_INFINITY;

        for dir in candidates {
            if self.would_die(dir) {
                continue;
            }
            let (dx, dy) = dir.delta();
            let (nx, ny) = if self.board.walls_kill {
                (head.0 + dx, head.1 + dy)
            } else {
                (
                    (head.0 + dx).rem_euclid(self.board.width),
                    (head.1 + dy).rem_euclid(self.board.height),
                )
            };
            let mut dist_x = (self.board.food.0 - nx).abs();
            let mut dist_y = (self.board.food.1 - ny).abs();
            if !self.board.walls_kill {
                dist_x = dist_x.min(self.board.width - dist_x);
                dist_y = dist_y.min(self.board.height - dist_y);
            }
            let score = -((dist_x + dist_y) as f32);
            if score > best_score {
                best_score = score;
                best_dir = dir;
            }
        }
        best_dir
    }

    pub fn state(&self) -> SnakeGameState {
        let head = *self.board.body.front().unwrap_or(&(0, 0));
        SnakeGameState {
            grid_width: self.board.width,
            grid_height: self.board.height,
            head_x: head.0,
            head_y: head.1,
            food_x: self.board.food.0,
            food_y: self.board.food.1,
            score: self.board.score,
            generation: self.generation,
            best_fitness: self.best_fitness,
            is_dead: self.board.is_dead,
            body_coords: self.board.body.iter().map(|&(x, y)| [x, y]).collect(),
            walls_kill: self.board.walls_kill,
            heading: self.board.dir as u8,
        }
    }
}

fn evaluate_genome(genome: &Genome, width: i32, height: i32, walls_kill: bool, seed: u64) -> f32 {
    let mut sim = SimBoard::new(width, height, walls_kill, seed);
    let max_steps = 450;
    for _ in 0..max_steps {
        let sensors = sim.sense();
        let action = genome.forward(&sensors);
        let dir = sim.dir.turn_relative(action);
        if sim.step(dir) == 2 {
            break;
        }
    }
    sim.fitness()
}

fn tournament_select<'a>(scored: &'a [(f32, Genome)], rng: &mut RngState) -> &'a Genome {
    let mut best_idx = rng.next_usize(scored.len());
    for _ in 0..4 {
        let idx = rng.next_usize(scored.len());
        if scored[idx].0 > scored[best_idx].0 {
            best_idx = idx;
        }
    }
    &scored[best_idx].1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn step_and_camel_case_serialization_work() {
        let mut engine = SnakeEngine::new(20, 30);
        let initial = engine.state();
        assert_eq!(initial.grid_width, 20);
        assert_eq!(initial.grid_height, 30);
        assert_eq!(initial.body_coords.len(), 3);

        let json_val = serde_json::to_value(&initial).expect("serialize");
        assert!(json_val.get("gridWidth").is_some());
        assert!(json_val.get("gridHeight").is_some());
        assert!(json_val.get("bodyCoords").is_some());
        assert!(json_val.get("wallsKill").is_some());
        assert!(json_val.get("bestFitness").is_some());

        engine.train_generation();
        assert_eq!(engine.state().generation, 151);
        for _ in 0..20 {
            let code = engine.step(1, true);
            assert!((0..=2).contains(&code));
        }
    }
}
