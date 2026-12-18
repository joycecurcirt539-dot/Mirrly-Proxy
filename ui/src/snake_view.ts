import type { Dict } from './i18n';
import { ACTION_ICONS } from './icons';
import { invoke, type SnakeGameState } from './types';
import { esc } from './ui_kit';

export interface SnakeHost {
  openSheet(html: string): HTMLElement;
  closeSheet(): void;
}

interface LeaderboardEntry {
  score: number;
  mode: 'AI' | 'MANUAL';
  generation: number;
  timeStr: string;
}

const LEADERBOARD_KEY = 'mirrly_snake_leaderboard_v1';
const HIGH_SCORE_KEY = 'mirrly_snake_best_score_v1';
const MAX_PARTICLES = 1400;

class ProceduralSnakeAudio {
  private ctx: AudioContext | null = null;
  public enabled = true;

  private tone(freqStart: number, freqEnd: number, durSec: number, gainPeak: number, type: OscillatorType): void {
    if (!this.enabled) return;
    try {
      const AC = window.AudioContext || (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
      if (!AC) return;
      if (!this.ctx) this.ctx = new AC();
      if (this.ctx.state === 'suspended') void this.ctx.resume();
      const now = this.ctx.currentTime;
      const osc = this.ctx.createOscillator();
      const gain = this.ctx.createGain();
      osc.type = type;
      osc.frequency.setValueAtTime(freqStart, now);
      osc.frequency.exponentialRampToValueAtTime(Math.max(40, freqEnd), now + durSec);
      gain.gain.setValueAtTime(0.0001, now);
      gain.gain.linearRampToValueAtTime(gainPeak, now + 0.008);
      gain.gain.exponentialRampToValueAtTime(0.0001, now + durSec);
      osc.connect(gain);
      gain.connect(this.ctx.destination);
      osc.start(now);
      osc.stop(now + durSec + 0.01);
    } catch {
      // Ignore if AudioContext blocked
    }
  }

  public playTurn(): void {
    this.tone(420, 620, 0.045, 0.035, 'triangle');
  }

  public playEat(): void {
    this.tone(540, 1080, 0.09, 0.055, 'sine');
  }

  public playDie(): void {
    this.tone(240, 58, 0.24, 0.08, 'sawtooth');
  }

  public release(): void {
    if (this.ctx) {
      void this.ctx.close().catch(() => {});
      this.ctx = null;
    }
  }
}

class ParticlePool {
  private px = new Float32Array(MAX_PARTICLES);
  private py = new Float32Array(MAX_PARTICLES);
  private vx = new Float32Array(MAX_PARTICLES);
  private vy = new Float32Array(MAX_PARTICLES);
  private life = new Float32Array(MAX_PARTICLES);
  private maxLife = new Float32Array(MAX_PARTICLES);
  private size = new Float32Array(MAX_PARTICLES);
  private kind = new Uint8Array(MAX_PARTICLES); // 0=accent, 1=amber, 2=danger, 3=white
  private count = 0;
  public activeLimit = 1200;

  public spawn(x: number, y: number, vx: number, vy: number, life: number, size: number, kind: number): void {
    const cap = Math.min(MAX_PARTICLES, this.activeLimit);
    if (this.count >= cap) return;
    const i = this.count++;
    this.px[i] = x;
    this.py[i] = y;
    this.vx[i] = vx;
    this.vy[i] = vy;
    this.life[i] = life;
    this.maxLife[i] = life;
    this.size[i] = size;
    this.kind[i] = kind;
  }

  public spawnBurst(x: number, y: number, count: number, kind: number, speed = 135): void {
    for (let k = 0; k < count; k++) {
      const a = Math.random() * Math.PI * 2;
      const sp = speed * (0.25 + Math.random() * 0.85);
      this.spawn(x, y, Math.cos(a) * sp, Math.sin(a) * sp, 0.28 + Math.random() * 0.35, 1.4 + Math.random() * 2.0, kind);
    }
  }

  public update(dt: number): void {
    let i = 0;
    while (i < this.count) {
      this.life[i] -= dt;
      if (this.life[i] <= 0) {
        const last = --this.count;
        if (i < last) {
          this.px[i] = this.px[last];
          this.py[i] = this.py[last];
          this.vx[i] = this.vx[last];
          this.vy[i] = this.vy[last];
          this.life[i] = this.life[last];
          this.maxLife[i] = this.maxLife[last];
          this.size[i] = this.size[last];
          this.kind[i] = this.kind[last];
        }
        continue;
      }
      this.px[i] += this.vx[i] * dt;
      this.py[i] += this.vy[i] * dt;
      this.vx[i] *= 0.96;
      this.vy[i] *= 0.96;
      i++;
    }
  }

  public draw(ctx: CanvasRenderingContext2D, accentRgb: string): void {
    if (this.count === 0) return;
    ctx.save();
    ctx.globalCompositeOperation = 'lighter';
    for (let i = 0; i < this.count; i++) {
      const a = Math.max(0, Math.min(1, this.life[i] / this.maxLife[i]));
      const k = this.kind[i];
      ctx.fillStyle =
        k === 1
          ? `rgba(255, 183, 3, ${(a * 0.85).toFixed(2)})`
          : k === 2
            ? `rgba(255, 23, 68, ${(a * 0.9).toFixed(2)})`
            : k === 3
              ? `rgba(255, 255, 255, ${(a * 0.85).toFixed(2)})`
              : `rgba(${accentRgb}, ${(a * 0.72).toFixed(2)})`;
      ctx.beginPath();
      ctx.arc(this.px[i], this.py[i], this.size[i] * (0.4 + 0.6 * a), 0, Math.PI * 2);
      ctx.fill();
    }
    ctx.restore();
  }

  public clear(): void {
    this.count = 0;
  }
}

export class SnakeViewController {
  private canvas: HTMLCanvasElement | null = null;
  private ctx: CanvasRenderingContext2D | null = null;
  private state: SnakeGameState | null = null;
  private prevBody: [number, number][] = [];
  private currBody: [number, number][] = [];
  private isAi = false;
  private wallsKill = false;
  private speedMs = 125;
  private particleLimit = 1200;
  private isDead = false;
  private highScore = Number(localStorage.getItem(HIGH_SCORE_KEY) || '0');
  private inputQueue: number[] = [];
  private currentHeading = 1; // 0=Up, 1=Right, 2=Down, 3=Left
  private stepAccMs = 0;
  private lastRafMs = 0;
  private rafId: number | null = null;
  private stepInFlight = false;
  private frameTick = 0;
  private audio = new ProceduralSnakeAudio();
  private particles = new ParticlePool();
  private keyHandler: ((e: KeyboardEvent) => void) | null = null;
  private host: SnakeHost | null = null;
  private dict: Dict | null = null;

  public mount(
    root: HTMLElement,
    dict: Dict,
    _showToast: (msg: string) => void,
    actionsEl?: HTMLElement,
    host?: SnakeHost,
  ): void {
    this.unmount();
    this.dict = dict;
    this.host = host ?? null;
    this.isDead = false;
    this.inputQueue = [];
    this.stepAccMs = 0;

    if (actionsEl) {
      actionsEl.innerHTML = `
        <button type="button" class="ico-btn" id="snk-rank-btn" title="${esc(dict.snakeLeaderboardTitle)}" aria-label="${esc(dict.snakeLeaderboardTitle)}">${ACTION_ICONS.crown}</button>
        <button type="button" class="ico-btn ${this.audio.enabled ? 'active' : ''}" id="snk-snd-btn" title="${esc(dict.snakeSound)}" aria-label="${esc(dict.snakeSound)}" aria-pressed="${this.audio.enabled}">${this.audio.enabled ? ACTION_ICONS.volumeOn : ACTION_ICONS.volumeOff}</button>
        <button type="button" class="ico-btn" id="snk-cfg-btn" title="${esc(dict.snakeSettingsTitle)}" aria-label="${esc(dict.snakeSettingsTitle)}">${ACTION_ICONS.settings}</button>
      `;
    }

    root.innerHTML = `
      <div class="snake-hud-card">
        <div class="snake-hud-metrics">
          <div class="snake-hud-metric">
            <span class="snake-hud-lbl">${esc(dict.snakeApples)}</span>
            <span class="snake-hud-val" id="snk-score">0</span>
          </div>
          <div class="snake-hud-metric">
            <span class="snake-hud-lbl">${esc(dict.snakeBest)}</span>
            <span class="snake-hud-val accent" id="snk-best">${this.highScore}</span>
          </div>
          <div class="snake-hud-metric">
            <span class="snake-hud-lbl">${esc(dict.snakeGeneration)}</span>
            <span class="snake-hud-val amber" id="snk-gen">#150</span>
          </div>
        </div>
        <div class="snake-hud-controls">
          <button type="button" class="snake-mode-pill ${this.wallsKill ? 'walls' : 'torus'}" id="snk-walls-pill">${esc(this.wallsKill ? dict.snakeWalls : dict.snakeTorus)}</button>
          <button type="button" class="snake-play-btn ${this.isAi ? 'ai' : ''}" id="snk-mode-pill" title="${esc(this.isAi ? dict.snakeAi : dict.snakeManual)}" aria-label="${esc(this.isAi ? dict.snakeAi : dict.snakeManual)}">${this.isAi ? ACTION_ICONS.brain : ACTION_ICONS.gamepad}</button>
        </div>
      </div>

      <div class="snake-arena-wrap">
        <canvas id="snake-canvas" width="320" height="480" role="img" aria-label="${esc(dict.snakeTitle)}"></canvas>
      </div>
    `;

    this.canvas = document.getElementById('snake-canvas') as HTMLCanvasElement;
    this.ctx = this.canvas.getContext('2d');
    this.particles.activeLimit = this.particleLimit;

    const actionRoot = actionsEl || root;
    actionRoot.querySelector('#snk-rank-btn')?.addEventListener('click', () => {
      this.audio.playTurn();
      this.openLeaderboardSheet();
    });

    const sndBtn = actionRoot.querySelector('#snk-snd-btn') as HTMLButtonElement | null;
    sndBtn?.addEventListener('click', () => {
      this.audio.enabled = !this.audio.enabled;
      sndBtn.classList.toggle('active', this.audio.enabled);
      sndBtn.setAttribute('aria-pressed', String(this.audio.enabled));
      sndBtn.innerHTML = this.audio.enabled ? ACTION_ICONS.volumeOn : ACTION_ICONS.volumeOff;
      if (this.audio.enabled) this.audio.playTurn();
    });

    actionRoot.querySelector('#snk-cfg-btn')?.addEventListener('click', () => {
      this.audio.playTurn();
      this.openSettingsSheet();
    });

    document.getElementById('snk-walls-pill')?.addEventListener('click', () => {
      void this.toggleWallsKill();
    });

    document.getElementById('snk-mode-pill')?.addEventListener('click', () => {
      this.isAi = !this.isAi;
      this.audio.playTurn();
      this.syncHud();
      if (this.isDead) {
        this.host?.closeSheet();
        this.isDead = false;
        void this.resetRun(false);
      }
    });

    this.bindControls();
    void this.initBoard();
  }

  private isOpposite(a: number, b: number): boolean {
    return (a + 2) % 4 === b;
  }

  private enqueueDir(dir: number): void {
    const lastPlanned = this.inputQueue.length > 0 ? this.inputQueue[this.inputQueue.length - 1] : this.currentHeading;
    if (dir === lastPlanned || this.isOpposite(dir, lastPlanned)) return;
    if (this.inputQueue.length < 2) {
      this.inputQueue.push(dir);
      this.audio.playTurn();
    }
  }

  private bindControls(): void {
    this.keyHandler = (e: KeyboardEvent) => {
      let dir: number | null = null;
      if (e.key === 'ArrowUp' || e.key === 'w' || e.key === 'W') dir = 0;
      else if (e.key === 'ArrowRight' || e.key === 'd' || e.key === 'D') dir = 1;
      else if (e.key === 'ArrowDown' || e.key === 's' || e.key === 'S') dir = 2;
      else if (e.key === 'ArrowLeft' || e.key === 'a' || e.key === 'A') dir = 3;
      if (dir !== null) {
        e.preventDefault();
        if (this.isAi) {
          this.isAi = false;
          this.syncHud();
        }
        this.enqueueDir(dir);
      }
    };
    window.addEventListener('keydown', this.keyHandler);

    let startX = 0;
    let startY = 0;
    this.canvas?.addEventListener('pointerdown', (e) => {
      startX = e.clientX;
      startY = e.clientY;
    });
    this.canvas?.addEventListener('pointermove', (e) => {
      if (e.buttons !== 1 && e.pointerType === 'mouse') return;
      const dx = e.clientX - startX;
      const dy = e.clientY - startY;
      if (Math.hypot(dx, dy) < 22) return;
      startX = e.clientX;
      startY = e.clientY;
      const dir = Math.abs(dx) > Math.abs(dy) ? (dx > 0 ? 1 : 3) : dy > 0 ? 2 : 0;
      if (this.isAi) {
        this.isAi = false;
        this.syncHud();
      }
      this.enqueueDir(dir);
    });
  }

  private async toggleWallsKill(): Promise<void> {
    this.wallsKill = !this.wallsKill;
    this.audio.playTurn();
    this.state = await invoke<SnakeGameState>('snake_set_walls_kill', { wallsKill: this.wallsKill });
    this.syncHud();
  }

  private async initBoard(): Promise<void> {
    try {
      const st = await invoke<SnakeGameState>('snake_init', { width: 20, height: 30 });
      this.applyFreshState(st);
      this.startLoop();
    } catch {
      // Non-fatal if view closed mid-init
    }
  }

  private applyFreshState(st: SnakeGameState): void {
    this.state = st;
    this.wallsKill = Boolean(st.wallsKill);
    this.currentHeading = typeof st.heading === 'number' ? st.heading : 1;
    this.currBody = Array.isArray(st.bodyCoords) ? st.bodyCoords.slice() : [];
    this.prevBody = this.currBody.slice();
    this.inputQueue = [];
    this.stepAccMs = 0;
    this.syncHud();
  }

  private async resetRun(evolve: boolean): Promise<void> {
    const next = await invoke<SnakeGameState>('snake_reset', { evolve });
    this.applyFreshState(next);
  }

  private startLoop(): void {
    if (this.rafId !== null) cancelAnimationFrame(this.rafId);
    this.lastRafMs = performance.now();
    const frame = (now: number) => {
      if (!this.canvas?.isConnected) {
        this.rafId = null;
        return;
      }
      const dtMs = Math.min(50, Math.max(1, now - this.lastRafMs));
      this.lastRafMs = now;

      this.particles.update(dtMs / 1000);
      this.spawnAmbientParticles();

      if (!this.isDead && !this.isOverlayOpen()) {
        const interval = this.isAi ? Math.max(35, this.speedMs * 0.75) : this.speedMs;
        this.stepAccMs += dtMs;
        if (this.stepAccMs >= interval && !this.stepInFlight) {
          this.stepAccMs %= interval;
          void this.advanceStep();
        }
      }

      const interval = this.isAi ? Math.max(35, this.speedMs * 0.75) : this.speedMs;
      const moveProgress = this.isDead ? 1 : Math.min(1, Math.max(0, this.stepAccMs / interval));
      this.drawFrame(moveProgress, now);
      this.rafId = requestAnimationFrame(frame);
    };
    this.rafId = requestAnimationFrame(frame);
  }

  private isOverlayOpen(): boolean {
    const sheetLayer = document.getElementById('sheet-layer');
    return Boolean(sheetLayer && !sheetLayer.classList.contains('hidden'));
  }

  private spawnAmbientParticles(): void {
    if (!this.canvas || !this.state) return;
    const gw = this.state.gridWidth || 20;
    const gh = this.state.gridHeight || 30;
    const pad = 12;
    const cell = Math.min((this.canvas.width - pad * 2) / gw, (this.canvas.height - pad * 2) / gh);
    const ox = (this.canvas.width - cell * gw) / 2;
    const oy = (this.canvas.height - cell * gh) / 2;
    const bw = cell * gw;
    const bh = cell * gh;

    this.frameTick += 1;
    if (this.frameTick % 2 === 0) {
      const fx = ox + (this.state.foodX + 0.5) * cell;
      const fy = oy + (this.state.foodY + 0.5) * cell;
      const a = Math.random() * Math.PI * 2;
      this.particles.spawn(fx + Math.cos(a) * cell * 0.45, fy + Math.sin(a) * cell * 0.45, -Math.cos(a) * 14, -Math.sin(a) * 14, 0.4, 1.3, 1);
    }

    if (this.wallsKill && this.frameTick % 3 === 0) {
      const edge = this.frameTick % 4;
      const sx = edge === 0 || edge === 1 ? ox + Math.random() * bw : edge === 2 ? ox : ox + bw;
      const sy = edge === 2 || edge === 3 ? oy + Math.random() * bh : edge === 0 ? oy : oy + bh;
      const vx = edge === 2 ? 26 : edge === 3 ? -26 : (Math.random() - 0.5) * 16;
      const vy = edge === 0 ? 26 : edge === 1 ? -26 : (Math.random() - 0.5) * 16;
      this.particles.spawn(sx, sy, vx, vy, 0.32, 1.5, 2);
    }
  }

  private async advanceStep(): Promise<void> {
    if (this.stepInFlight || this.isDead) return;
    this.stepInFlight = true;
    try {
      const nextDir = this.inputQueue.length > 0 ? this.inputQueue.shift()! : this.currentHeading;
      const [evt, next] = await invoke<[number, SnakeGameState]>('snake_step', {
        manualDir: nextDir,
        isAi: this.isAi,
      });

      this.prevBody = this.currBody.slice();
      this.currBody = Array.isArray(next.bodyCoords) ? next.bodyCoords.slice() : [];
      this.state = next;
      if (this.currBody.length > 0 && this.prevBody.length > 0) {
        const nh = this.currBody[0];
        const oh = this.prevBody[0];
        let hdx = nh[0] - oh[0];
        let hdy = nh[1] - oh[1];
        const gw = next.gridWidth || 20;
        const gh = next.gridHeight || 30;
        if (hdx > gw / 2) hdx -= gw;
        else if (hdx < -gw / 2) hdx += gw;
        if (hdy > gh / 2) hdy -= gh;
        else if (hdy < -gh / 2) hdy += gh;
        if (hdx > 0) this.currentHeading = 1;
        else if (hdx < 0) this.currentHeading = 3;
        else if (hdy > 0) this.currentHeading = 2;
        else if (hdy < 0) this.currentHeading = 0;
      }

      if (next.score > this.highScore) {
        this.highScore = next.score;
        localStorage.setItem(HIGH_SCORE_KEY, String(this.highScore));
      }

      if (this.canvas) {
        const gw = next.gridWidth || 20;
        const gh = next.gridHeight || 30;
        const pad = 12;
        const cell = Math.min((this.canvas.width - pad * 2) / gw, (this.canvas.height - pad * 2) / gh);
        const ox = (this.canvas.width - cell * gw) / 2;
        const oy = (this.canvas.height - cell * gh) / 2;
        const hx = ox + (next.headX + 0.5) * cell;
        const hy = oy + (next.headY + 0.5) * cell;

        if (evt === 1) {
          this.audio.playEat();
          this.particles.spawnBurst(hx, hy, 34, 1, 130);
          this.particles.spawnBurst(hx, hy, 14, 3, 90);
        } else if (evt === 2 || evt === -1) {
          this.audio.playDie();
          this.particles.spawnBurst(hx, hy, 56, 2, 165);
          this.isDead = true;
          this.recordScore(next.score, next.generation);
          this.openGameOverSheet();
        } else if (this.currBody.length > 0) {
          const tail = this.currBody[this.currBody.length - 1];
          this.particles.spawn(ox + (tail[0] + 0.5) * cell, oy + (tail[1] + 0.5) * cell, (Math.random() - 0.5) * 18, (Math.random() - 0.5) * 18, 0.35, 1.4, 0);
        }
      }

      this.syncHud();
    } catch {
      // View closed mid-IPC
    } finally {
      this.stepInFlight = false;
    }
  }

  private recordScore(score: number, generation: number): void {
    if (score <= 0) return;
    try {
      const existing: LeaderboardEntry[] = JSON.parse(localStorage.getItem(LEADERBOARD_KEY) || '[]');
      const now = new Date().toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
      existing.push({
        score,
        mode: this.isAi ? 'AI' : 'MANUAL',
        generation,
        timeStr: now,
      });
      existing.sort((a, b) => b.score - a.score);
      localStorage.setItem(LEADERBOARD_KEY, JSON.stringify(existing.slice(0, 7)));
    } catch {
      // ignore storage errors
    }
  }

  private syncHud(): void {
    const scoreEl = document.getElementById('snk-score');
    const genEl = document.getElementById('snk-gen');
    const bestEl = document.getElementById('snk-best');
    const wallsPill = document.getElementById('snk-walls-pill');
    const modePill = document.getElementById('snk-mode-pill');
    if (scoreEl && this.state) scoreEl.textContent = String(this.state.score);
    if (genEl && this.state) genEl.textContent = `#${this.state.generation}`;
    if (bestEl) bestEl.textContent = String(this.highScore);
    if (wallsPill && this.dict) {
      wallsPill.textContent = this.wallsKill ? this.dict.snakeWalls : this.dict.snakeTorus;
      wallsPill.className = `snake-mode-pill ${this.wallsKill ? 'walls' : 'torus'}`;
    }
    if (modePill && this.dict) {
      modePill.className = `snake-play-btn ${this.isAi ? 'ai' : ''}`;
      modePill.innerHTML = this.isAi ? ACTION_ICONS.brain : ACTION_ICONS.gamepad;
      const lbl = this.isAi ? this.dict.snakeAi : this.dict.snakeManual;
      modePill.title = lbl;
      modePill.setAttribute('aria-label', lbl);
    }
  }

  private drawFrame(progress: number, nowMs: number): void {
    if (!this.ctx || !this.canvas || !this.state) return;
    const ctx = this.ctx;
    const w = this.canvas.width;
    const h = this.canvas.height;
    const gw = this.state.gridWidth || 20;
    const gh = this.state.gridHeight || 30;
    const pad = 12;
    const cell = Math.min((w - pad * 2) / gw, (h - pad * 2) / gh);
    const gridW = cell * gw;
    const gridH = cell * gh;
    const left = (w - gridW) / 2;
    const top = (h - gridH) / 2;

    const styles = getComputedStyle(document.documentElement);
    const accentHex = styles.getPropertyValue('--accent').trim() || '#00F5D4';
    const accentRgb = styles.getPropertyValue('--accent-rgb').trim() || '0, 245, 212';

    ctx.clearRect(0, 0, w, h);

    // 1. Cyber guide lines every 4 cells
    ctx.strokeStyle = `rgba(${accentRgb}, 0.055)`;
    ctx.lineWidth = 1;
    for (let gx = 4; gx < gw; gx += 4) {
      ctx.beginPath();
      ctx.moveTo(left + gx * cell, top + 6);
      ctx.lineTo(left + gx * cell, top + gridH - 6);
      ctx.stroke();
    }
    for (let gy = 4; gy < gh; gy += 4) {
      ctx.beginPath();
      ctx.moveTo(left + 6, top + gy * cell);
      ctx.lineTo(left + gridW - 6, top + gy * cell);
      ctx.stroke();
    }

    // 2. Neon rounded arena frame
    const pulse = (Math.sin(nowMs / 150) + 1) * 0.5;
    ctx.save();
    if (this.wallsKill) {
      ctx.strokeStyle = `rgba(255, 23, 68, ${(0.82 + 0.18 * pulse).toFixed(2)})`;
      ctx.shadowColor = '#FF1744';
      ctx.shadowBlur = 10 + 6 * pulse;
      ctx.lineWidth = 2;
    } else {
      ctx.strokeStyle = `rgba(${accentRgb}, 0.45)`;
      ctx.shadowColor = accentHex;
      ctx.shadowBlur = 8;
      ctx.lineWidth = 1.4;
    }
    ctx.beginPath();
    ctx.roundRect(left, top, gridW, gridH, 12);
    ctx.stroke();
    ctx.restore();

    // 3. Quantum Food Singularity
    const fx = left + (this.state.foodX + 0.5) * cell;
    const fy = top + (this.state.foodY + 0.5) * cell;
    const foodR = cell * 0.38;
    ctx.save();
    ctx.globalCompositeOperation = 'lighter';
    ctx.fillStyle = `rgba(255, 183, 3, ${(0.28 + 0.18 * pulse).toFixed(2)})`;
    ctx.beginPath();
    ctx.arc(fx, fy, foodR * 1.85, 0, Math.PI * 2);
    ctx.fill();
    ctx.fillStyle = '#FFB703';
    ctx.beginPath();
    ctx.arc(fx, fy, foodR * (0.85 + 0.22 * pulse), 0, Math.PI * 2);
    ctx.fill();
    ctx.fillStyle = '#FFFFFF';
    ctx.beginPath();
    ctx.arc(fx, fy, foodR * 0.34, 0, Math.PI * 2);
    ctx.fill();
    ctx.restore();

    // 4. Interpolated snake segments
    const body = this.currBody;
    const len = body.length;
    if (len > 0) {
      const coords = new Float32Array(len * 2);
      for (let i = 0; i < len; i++) {
        const curr = body[i];
        const prev = i < this.prevBody.length ? this.prevBody[i] : curr;
        let px = prev[0];
        let py = prev[1];
        const cx = curr[0];
        const cy = curr[1];
        if (!this.wallsKill) {
          if (cx - px > gw / 2) px += gw;
          else if (px - cx > gw / 2) px -= gw;
          if (cy - py > gh / 2) py += gh;
          else if (py - cy > gh / 2) py -= gh;
        }
        let ix = px + (cx - px) * progress;
        let iy = py + (cy - py) * progress;
        if (!this.wallsKill) {
          ix = ((ix % gw) + gw) % gw;
          iy = ((iy % gh) + gh) % gh;
        }
        coords[i * 2] = left + (ix + 0.5) * cell;
        coords[i * 2 + 1] = top + (iy + 0.5) * cell;
      }

      ctx.save();
      ctx.globalCompositeOperation = 'lighter';
      ctx.lineCap = 'round';
      for (let i = 1; i < len; i++) {
        const x1 = coords[(i - 1) * 2];
        const y1 = coords[(i - 1) * 2 + 1];
        const x2 = coords[i * 2];
        const y2 = coords[i * 2 + 1];
        const dx = x2 - x1;
        const dy = y2 - y1;
        if (dx * dx + dy * dy < cell * cell * 3.5) {
          const p = 1 - i / Math.max(1, len);
          ctx.strokeStyle = `rgba(${accentRgb}, ${(0.42 * p).toFixed(2)})`;
          ctx.lineWidth = cell * 0.42 * (0.5 + 0.5 * p);
          ctx.beginPath();
          ctx.moveTo(x1, y1);
          ctx.lineTo(x2, y2);
          ctx.stroke();
        }
      }

      for (let i = len - 1; i >= 1; i--) {
        const sx = coords[i * 2];
        const sy = coords[i * 2 + 1];
        const p = 1 - i / Math.max(1, len);
        const r = cell * 0.33 * (0.5 + 0.5 * p);
        ctx.fillStyle = `rgba(${accentRgb}, ${(0.45 + 0.5 * p).toFixed(2)})`;
        ctx.beginPath();
        ctx.arc(sx, sy, r, 0, Math.PI * 2);
        ctx.fill();
        ctx.fillStyle = `rgba(255, 255, 255, ${(0.5 * p).toFixed(2)})`;
        ctx.beginPath();
        ctx.arc(sx, sy, r * 0.32, 0, Math.PI * 2);
        ctx.fill();
      }
      ctx.restore();

      const hx = coords[0];
      const hy = coords[1];
      const hr = cell * 0.42;
      ctx.save();
      ctx.fillStyle = `rgba(${accentRgb}, 0.32)`;
      ctx.beginPath();
      ctx.arc(hx, hy, hr * 1.45, 0, Math.PI * 2);
      ctx.fill();
      ctx.fillStyle = accentHex;
      ctx.beginPath();
      ctx.arc(hx, hy, hr, 0, Math.PI * 2);
      ctx.fill();
      const vx = this.currentHeading === 1 ? 1 : this.currentHeading === 3 ? -1 : 0;
      const vy = this.currentHeading === 2 ? 1 : this.currentHeading === 0 ? -1 : 0;
      ctx.fillStyle = 'rgba(255,255,255,0.95)';
      ctx.beginPath();
      ctx.arc(hx + vx * hr * 0.3, hy + vy * hr * 0.3, hr * 0.28, 0, Math.PI * 2);
      ctx.fill();
      ctx.restore();
    }

    // 5. Particle Pool
    this.particles.draw(ctx, accentRgb);
  }

  private openSettingsSheet(): void {
    if (!this.host || !this.dict) return;
    const d = this.dict;
    const speeds: [number, string][] = [
      [125, d.snakeSpeedNormal],
      [80, d.snakeSpeedFast],
      [45, d.snakeSpeedTurbo],
    ];
    const parts = [3000, 1200, 400];
    const panel = this.host.openSheet(`
      <div class="sheet-title-row">
        <div>
          <div class="sheet-title">${esc(d.snakeSettingsTitle)}</div>
          <div class="sheet-desc mono">${esc(d.snakeGeneration)} #${this.state?.generation ?? 150}</div>
        </div>
        <button type="button" class="ico-btn" id="sh-x">${ACTION_ICONS.close}</button>
      </div>
      <div class="group-card" style="padding:12px;display:flex;flex-direction:column;gap:8px">
        <div class="field-lbl">${esc(d.snakeArenaTitle)}</div>
        <div class="inline-field-row">
          <button type="button" class="opt-chip ${!this.wallsKill ? 'active' : ''}" id="snk-sh-torus" style="flex:1;justify-content:center">${esc(d.snakeTorus)}</button>
          <button type="button" class="opt-chip ${this.wallsKill ? 'active' : ''}" id="snk-sh-walls" style="flex:1;justify-content:center">${esc(d.snakeWalls)}</button>
        </div>
      </div>
      <div class="group-card" style="padding:12px;display:flex;flex-direction:column;gap:10px">
        <div>
          <div class="field-lbl">${esc(d.lblParticleSpeed)}</div>
          <div class="inline-field-row">
            ${speeds.map(([ms, lbl]) => `<button type="button" class="opt-chip ${this.speedMs === ms ? 'active' : ''}" data-sh-spd="${ms}" style="flex:1;justify-content:center">${esc(lbl)}</button>`).join('')}
          </div>
        </div>
        <div>
          <div class="field-lbl">${esc(d.snakeParticlesTitle)}</div>
          <div class="inline-field-row">
            ${parts.map((cnt) => `<button type="button" class="opt-chip ${this.particleLimit === cnt ? 'active' : ''}" data-sh-pt="${cnt}" style="flex:1;justify-content:center">${cnt}</button>`).join('')}
          </div>
        </div>
      </div>
      <button type="button" class="btn-outline accent" id="snk-sh-done">${esc(d.snakeDone)}</button>
    `);
    panel.querySelector('#sh-x')?.addEventListener('click', () => this.host?.closeSheet());
    panel.querySelector('#snk-sh-done')?.addEventListener('click', () => {
      this.audio.playTurn();
      this.host?.closeSheet();
    });
    panel.querySelector('#snk-sh-torus')?.addEventListener('click', () => {
      if (this.wallsKill) void this.toggleWallsKill();
      this.openSettingsSheet();
    });
    panel.querySelector('#snk-sh-walls')?.addEventListener('click', () => {
      if (!this.wallsKill) void this.toggleWallsKill();
      this.openSettingsSheet();
    });
    panel.querySelectorAll<HTMLButtonElement>('[data-sh-spd]').forEach((b) => {
      b.addEventListener('click', () => {
        this.speedMs = Number(b.dataset.shSpd || '125');
        this.audio.playTurn();
        this.openSettingsSheet();
      });
    });
    panel.querySelectorAll<HTMLButtonElement>('[data-sh-pt]').forEach((b) => {
      b.addEventListener('click', () => {
        this.particleLimit = Number(b.dataset.shPt || '1200');
        this.particles.activeLimit = this.particleLimit;
        this.audio.playTurn();
        this.openSettingsSheet();
      });
    });
  }

  private openLeaderboardSheet(): void {
    if (!this.host || !this.dict) return;
    const d = this.dict;
    let entries: LeaderboardEntry[] = [];
    try {
      entries = JSON.parse(localStorage.getItem(LEADERBOARD_KEY) || '[]');
    } catch {
      entries = [];
    }
    const panel = this.host.openSheet(`
      <div class="sheet-title-row">
        <div>
          <div class="sheet-title">${esc(d.snakeLeaderboardTitle)}</div>
          <div class="sheet-desc">${esc(d.snakeLeaderboardSub)}</div>
        </div>
        <button type="button" class="ico-btn" id="sh-x">${ACTION_ICONS.close}</button>
      </div>
      ${
        entries.length === 0
          ? `<div class="empty-state-box"><span class="sheet-desc">${esc(d.snakeLeaderboardEmpty)}</span></div>`
          : `<div class="logs-cards-list">${entries
              .map(
                (e, i) => `<div class="log-card ${i === 0 ? 'lvl-W' : ''}">
                  <div class="log-card-head">
                    <span class="log-card-lvl" style="${i === 0 ? 'color:var(--amber)' : ''}">#${i + 1}</span>
                    <span class="log-card-tag">${esc(e.mode)} · #${e.generation}</span>
                    <span class="log-card-ts mono">${esc(String(e.score))} ${esc(d.snakePts)} · ${esc(e.timeStr)}</span>
                  </div>
                </div>`,
              )
              .join('')}</div>`
      }
      <button type="button" class="btn-outline accent" id="snk-lb-done">${esc(d.snakeDone)}</button>
    `);
    panel.querySelector('#sh-x')?.addEventListener('click', () => this.host?.closeSheet());
    panel.querySelector('#snk-lb-done')?.addEventListener('click', () => this.host?.closeSheet());
  }

  private openGameOverSheet(): void {
    if (!this.host || !this.dict || !this.state) return;
    const d = this.dict;
    const s = this.state;
    const panel = this.host.openSheet(`
      <div class="sheet-title-row">
        <div>
          <div class="sheet-title">${esc(d.snakeGameOver)}</div>
          <div class="sheet-desc">${esc(this.isAi ? `${d.snakeGeneration} #${s.generation}` : `${d.snakeApples}: ${s.score}`)}</div>
        </div>
        <button type="button" class="ico-btn" id="sh-x">${ACTION_ICONS.close}</button>
      </div>
      <div class="snake-over-card">
        <div class="hist-sum-col"><span class="hist-sum-val mono">${s.score}</span><span class="hist-sum-lbl">${esc(d.snakeApples)}</span></div>
        <div class="hist-sum-col"><span class="hist-sum-val mono accent">${this.highScore}</span><span class="hist-sum-lbl">${esc(d.snakeBest)}</span></div>
        <div class="hist-sum-col"><span class="hist-sum-val mono" style="color:var(--amber)">#${s.generation}</span><span class="hist-sum-lbl">${esc(d.snakeGeneration)}</span></div>
      </div>
      <button type="button" class="btn-outline accent" id="snk-go-btn">${esc(this.isAi ? d.snakeBtnEvolve : d.snakeBtnRetry)}</button>
    `);
    const restart = async () => {
      this.audio.playTurn();
      this.isDead = false;
      this.host?.closeSheet();
      await this.resetRun(this.isAi);
    };
    panel.querySelector('#sh-x')?.addEventListener('click', () => void restart());
    panel.querySelector('#snk-go-btn')?.addEventListener('click', () => void restart());
  }

  public unmount(): void {
    if (this.rafId !== null) {
      cancelAnimationFrame(this.rafId);
      this.rafId = null;
    }
    if (this.keyHandler) {
      window.removeEventListener('keydown', this.keyHandler);
      this.keyHandler = null;
    }
    this.particles.clear();
    this.audio.release();
    this.canvas = null;
    this.ctx = null;
  }
}
