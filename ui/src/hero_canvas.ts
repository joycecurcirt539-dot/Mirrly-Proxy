import type { AccentPalette } from './visuals';

export type HeroConnState = 'idle' | 'connecting' | 'connected' | 'disconnecting';

interface MascotParticle {
  relX: number;
  speed: number;
  radius: number;
  phase: number;
  alpha: number;
}

const MASCOT_PARTICLES: MascotParticle[] = [
  { relX: -0.32, speed: 0.55, radius: 2.0, phase: 0.12, alpha: 0.70 },
  { relX: -0.22, speed: 0.75, radius: 2.5, phase: 0.48, alpha: 0.85 },
  { relX: -0.12, speed: 0.45, radius: 1.8, phase: 0.82, alpha: 0.60 },
  { relX: -0.02, speed: 0.85, radius: 2.8, phase: 0.25, alpha: 0.90 },
  { relX: 0.08, speed: 0.60, radius: 2.2, phase: 0.63, alpha: 0.75 },
  { relX: 0.18, speed: 0.80, radius: 2.4, phase: 0.34, alpha: 0.85 },
  { relX: 0.28, speed: 0.50, radius: 1.8, phase: 0.91, alpha: 0.65 },
  { relX: 0.36, speed: 0.70, radius: 2.0, phase: 0.15, alpha: 0.70 },
  { relX: -0.26, speed: 0.90, radius: 1.6, phase: 0.71, alpha: 0.60 },
  { relX: -0.08, speed: 0.65, radius: 2.2, phase: 0.05, alpha: 0.80 },
  { relX: 0.02, speed: 0.95, radius: 2.6, phase: 0.52, alpha: 0.90 },
  { relX: 0.14, speed: 0.58, radius: 1.9, phase: 0.78, alpha: 0.65 },
  { relX: 0.24, speed: 0.82, radius: 2.3, phase: 0.22, alpha: 0.80 },
  { relX: -0.16, speed: 0.72, radius: 2.1, phase: 0.39, alpha: 0.75 },
];

export class HomeHeroCanvas {
  private ringCanvas: HTMLCanvasElement | null = null;
  private ringCtx: CanvasRenderingContext2D | null = null;
  private graphCanvas: HTMLCanvasElement | null = null;
  private graphCtx: CanvasRenderingContext2D | null = null;

  private connState: HeroConnState = 'idle';
  private palette: AccentPalette = {
    hex: '#00F5D4',
    secondary: '#00FF87',
    light: '#80FAEA',
    glow: '#00FF87',
    rgb: '0, 245, 212',
  };
  private animationsDisabled = false;
  private showRings = true;
  private activeConns = 0;
  private maxPool = 16;

  private sweepAnim = 0;
  private alphaAnim = 0;
  private strokeAnim = 3;
  private waveAmpAnim = 0;
  private rafId: number | null = null;
  private startTs = performance.now();
  private tiltProvider: () => { x: number; y: number } = () => ({ x: 0, y: 0 });

  public attach(
    ringCanvas: HTMLCanvasElement | null,
    graphCanvas: HTMLCanvasElement | null,
    tiltProvider: () => { x: number; y: number },
  ): void {
    this.ringCanvas = ringCanvas;
    this.ringCtx = ringCanvas ? ringCanvas.getContext('2d') : null;
    this.graphCanvas = graphCanvas;
    this.graphCtx = graphCanvas ? graphCanvas.getContext('2d') : null;
    this.tiltProvider = tiltProvider;
    this.syncSize();
    this.ensureLoop();
  }

  public detach(): void {
    this.ringCanvas = null;
    this.ringCtx = null;
    this.graphCanvas = null;
    this.graphCtx = null;
    if (this.rafId !== null) {
      cancelAnimationFrame(this.rafId);
      this.rafId = null;
    }
  }

  public update(params: {
    state: HeroConnState;
    palette: AccentPalette;
    animationsDisabled: boolean;
    showRings: boolean;
    activeConns: number;
    maxPool: number;
  }): void {
    const prefersReduced =
      typeof window !== 'undefined' &&
      typeof window.matchMedia === 'function' &&
      window.matchMedia('(prefers-reduced-motion: reduce)').matches;
    this.connState = params.state;
    this.palette = params.palette;
    this.animationsDisabled = params.animationsDisabled || prefersReduced;
    this.showRings = params.showRings;
    this.activeConns = params.activeConns;
    this.maxPool = Math.max(1, params.maxPool);
    this.drawFrame(performance.now());
    this.ensureLoop();
  }

  public syncSize(): void {
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    if (this.ringCanvas) {
      const rect = this.ringCanvas.getBoundingClientRect();
      const w = Math.max(220, Math.round(rect.width || 240));
      const h = Math.max(220, Math.round(rect.height || 240));
      if (this.ringCanvas.width !== Math.round(w * dpr) || this.ringCanvas.height !== Math.round(h * dpr)) {
        this.ringCanvas.width = Math.round(w * dpr);
        this.ringCanvas.height = Math.round(h * dpr);
      }
    }
    if (this.graphCanvas) {
      const rect = this.graphCanvas.getBoundingClientRect();
      const w = Math.max(200, Math.round(rect.width || 340));
      const h = Math.max(38, Math.round(rect.height || 44));
      if (this.graphCanvas.width !== Math.round(w * dpr) || this.graphCanvas.height !== Math.round(h * dpr)) {
        this.graphCanvas.width = Math.round(w * dpr);
        this.graphCanvas.height = Math.round(h * dpr);
      }
    }
  }

  private ensureLoop(): void {
    const isActive = this.connState !== 'idle' && !this.animationsDisabled && !document.hidden;
    if (isActive && this.rafId === null && (this.ringCanvas || this.graphCanvas)) {
      this.rafId = requestAnimationFrame((t) => this.tick(t));
    }
  }

  private tick(now: number): void {
    this.rafId = null;
    this.drawFrame(now);
    const settling =
      Math.abs(this.alphaAnim - (this.connState === 'idle' ? 0 : 1)) > 0.02 ||
      Math.abs(this.waveAmpAnim - (this.connState === 'idle' ? 0 : 0.2)) > 0.02;
    if ((this.connState !== 'idle' || settling) && !this.animationsDisabled && !document.hidden && (this.ringCanvas || this.graphCanvas)) {
      this.rafId = requestAnimationFrame((t) => this.tick(t));
    }
  }

  private drawFrame(now: number): void {
    const t = this.animationsDisabled ? 0 : (now - this.startTs) / 1000;
    this.drawRing(t);
    this.drawPoolGraph(t);
  }

  private drawRing(t: number): void {
    const canvas = this.ringCanvas;
    const ctx = this.ringCtx;
    if (!canvas || !ctx) return;

    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const w = canvas.width / dpr;
    const h = canvas.height / dpr;
    ctx.save();
    ctx.scale(dpr, dpr);
    ctx.clearRect(0, 0, w, h);

    const targetSweep =
      this.connState === 'connecting' ? 160 : this.connState === 'connected' ? 260 : 0;
    const targetAlpha =
      this.connState === 'connecting'
        ? 1.0
        : this.connState === 'connected'
          ? 0.9
          : this.connState === 'disconnecting'
            ? 0.4
            : 0;
    const targetStroke =
      this.connState === 'connecting' || this.connState === 'disconnecting'
        ? 5.5
        : this.connState === 'connected'
          ? 4.6
          : 2.5;

    const ease = this.animationsDisabled ? 1 : 0.12;
    this.sweepAnim += (targetSweep - this.sweepAnim) * ease;
    this.alphaAnim += (targetAlpha - this.alphaAnim) * ease;
    this.strokeAnim += (targetStroke - this.strokeAnim) * ease;

    const cx = w * 0.5;
    const cy = h * 0.5;
    const diameter = Math.min(w, h);
    const tilt = this.tiltProvider();

    if (!this.showRings) {
      ctx.restore();
      return;
    }

    // Subtle track ring even when idle for sculptural AMOLED ring presence
    const outerInset = this.strokeAnim / 2 + Math.min(10, Math.max(4, diameter * 0.04));
    const outerR = (diameter - outerInset * 2) / 2;
    ctx.beginPath();
    ctx.arc(cx + tilt.x * 0.4, cy + tilt.y * 0.4, outerR, 0, Math.PI * 2);
    ctx.strokeStyle =
      this.alphaAnim > 0.02
        ? `rgba(20, 24, 36, ${(0.55 * Math.max(0.4, this.alphaAnim)).toFixed(2)})`
        : 'rgba(34, 34, 38, 0.72)';
    ctx.lineWidth = Math.max(1.5, this.strokeAnim * 0.52);
    ctx.stroke();

    if (this.alphaAnim <= 0.015) {
      ctx.restore();
      return;
    }

    const headColor =
      this.connState === 'connecting' ? this.palette.light : this.palette.hex;

    // Mascot ambient micro-particles rising inside hero when active
    if (!this.animationsDisabled) {
      for (const p of MASCOT_PARTICLES) {
        const prog = (t * p.speed + p.phase) % 1.0;
        const pY = cy + diameter * 0.25 - prog * (diameter * 0.52);
        const pX = cx + diameter * p.relX * 0.7 + Math.sin(t * 2.8 + p.phase * 6.28) * (diameter * 0.018);
        const pAlpha = Math.max(0, Math.min(1, Math.sin(prog * Math.PI) * p.alpha * this.alphaAnim));
        ctx.fillStyle = `rgba(${this.palette.rgb}, ${(pAlpha * 0.85).toFixed(2)})`;
        ctx.beginPath();
        ctx.arc(pX, pY, p.radius, 0, Math.PI * 2);
        ctx.fill();
        ctx.fillStyle = `rgba(255, 255, 255, ${(pAlpha * 0.85).toFixed(2)})`;
        ctx.beginPath();
        ctx.arc(pX, pY, p.radius * 0.32, 0, Math.PI * 2);
        ctx.fill();
      }
    }

    const waveAmp = Math.min(3.5, Math.max(1.8, diameter * 0.013));
    const outerAngleDeg = (t * 22 + Math.sin(t * 0.3) * 35) % 360;
    const outerAngleRad = (outerAngleDeg * Math.PI) / 180;
    const sweepRad = (this.sweepAnim * Math.PI) / 180;
    const ocx = cx + tilt.x * 0.85;
    const ocy = cy + tilt.y * 0.85;

    ctx.save();
    ctx.translate(ocx, ocy);
    ctx.rotate(outerAngleRad);

    const steps = 68;
    ctx.beginPath();
    let headX = 0;
    let headY = 0;
    for (let i = 0; i <= steps; i++) {
      const frac = i / steps;
      const curRad = frac * sweepRad;
      const rWave = outerR + waveAmp * Math.sin(4 * curRad + t * 1.6);
      const px = rWave * Math.cos(curRad);
      const py = rWave * Math.sin(curRad);
      if (i === 0) ctx.moveTo(px, py);
      else ctx.lineTo(px, py);
      if (i === steps) {
        headX = px;
        headY = py;
      }
    }
    const grad = ctx.createConicGradient(0, 0, 0);
    grad.addColorStop(0, `rgba(${this.palette.rgb}, ${(0.08 * this.alphaAnim).toFixed(2)})`);
    grad.addColorStop(Math.min(0.95, Math.max(0.15, (this.sweepAnim / 360) * 0.7)), headColor);
    grad.addColorStop(Math.min(1, Math.max(0.25, this.sweepAnim / 360)), headColor);
    ctx.strokeStyle = grad;
    ctx.globalAlpha = this.alphaAnim;
    ctx.lineWidth = this.strokeAnim;
    ctx.lineCap = 'round';
    ctx.stroke();

    // Glowing particle head dot + white core
    ctx.globalAlpha = this.alphaAnim;
    ctx.fillStyle = headColor;
    ctx.beginPath();
    ctx.arc(headX, headY, this.strokeAnim * 0.95, 0, Math.PI * 2);
    ctx.fill();
    ctx.fillStyle = '#FFFFFF';
    ctx.beginPath();
    ctx.arc(headX, headY, this.strokeAnim * 0.45, 0, Math.PI * 2);
    ctx.fill();
    ctx.restore();

    // Inner counter-rotating wavy arc
    const isDualForced = this.connState === 'connecting' || this.connState === 'disconnecting';
    const organicDual = 0.65 + 0.35 * Math.sin(t * 0.35);
    const innerAlphaFactor = isDualForced ? 1.0 : this.connState === 'connected' ? organicDual : 0;
    if (innerAlphaFactor > 0.05) {
      const innerInset = this.strokeAnim / 2 + Math.min(26, Math.max(15, diameter * 0.105));
      const innerR = (diameter - innerInset * 2) / 2;
      const innerSweep = Math.min(150, Math.max(80, 110 + 25 * Math.sin(t * 0.5)));
      const innerSweepRad = (innerSweep * Math.PI) / 180;
      const innerAngleRad = ((-(t * 26 + Math.cos(t * 0.35) * 28) % 360) * Math.PI) / 180;
      const icx = cx + tilt.x * 1.3;
      const icy = cy + tilt.y * 1.3;

      ctx.save();
      ctx.translate(icx, icy);
      ctx.rotate(innerAngleRad);
      ctx.beginPath();
      let ihx = 0;
      let ihy = 0;
      for (let i = 0; i <= 44; i++) {
        const frac = i / 44;
        const curRad = frac * innerSweepRad;
        const rWave = innerR + waveAmp * 0.7 * Math.sin(3 * curRad - t * 1.4);
        const px = rWave * Math.cos(curRad);
        const py = rWave * Math.sin(curRad);
        if (i === 0) ctx.moveTo(px, py);
        else ctx.lineTo(px, py);
        if (i === 44) {
          ihx = px;
          ihy = py;
        }
      }
      ctx.strokeStyle = `rgba(${this.palette.rgb}, ${(0.65 * this.alphaAnim * innerAlphaFactor).toFixed(2)})`;
      ctx.lineWidth = Math.max(1.5, this.strokeAnim * 0.58);
      ctx.lineCap = 'round';
      ctx.stroke();

      ctx.fillStyle = `rgba(${this.palette.rgb}, ${(0.85 * this.alphaAnim * innerAlphaFactor).toFixed(2)})`;
      ctx.beginPath();
      ctx.arc(ihx, ihy, this.strokeAnim * 0.62, 0, Math.PI * 2);
      ctx.fill();
      ctx.fillStyle = `rgba(255,255,255,${(0.9 * this.alphaAnim * innerAlphaFactor).toFixed(2)})`;
      ctx.beginPath();
      ctx.arc(ihx, ihy, this.strokeAnim * 0.28, 0, Math.PI * 2);
      ctx.fill();
      ctx.restore();
    }

    ctx.restore();
  }

  private drawPoolGraph(t: number): void {
    const canvas = this.graphCanvas;
    const ctx = this.graphCtx;
    if (!canvas || !ctx) return;

    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const w = canvas.width / dpr;
    const h = canvas.height / dpr;
    ctx.save();
    ctx.scale(dpr, dpr);
    ctx.clearRect(0, 0, w, h);

    const isActive = this.connState === 'connected' || this.connState === 'connecting';
    const targetAmp = isActive
      ? Math.max(0.24, Math.min(0.95, this.activeConns / this.maxPool + 0.22))
      : 0;
    this.waveAmpAnim += (targetAmp - this.waveAmpAnim) * (this.animationsDisabled ? 1 : 0.08);

    const midY = h * 0.54;
    const maxAmpPx = h * 0.34;
    const steps = 48;
    const pts: { x: number; y: number }[] = [];

    for (let i = 0; i <= steps; i++) {
      const frac = i / steps;
      const x = frac * w;
      if (this.waveAmpAnim < 0.015) {
        pts.push({ x, y: midY });
      } else {
        const env = Math.sin(frac * Math.PI);
        const w1 = Math.sin(frac * 9.5 - t * 2.8);
        const w2 = 0.45 * Math.sin(frac * 17.0 + t * 1.9);
        const w3 = 0.22 * Math.cos(frac * 27.0 - t * 3.7);
        const y = midY - (w1 + w2 + w3) * 0.58 * this.waveAmpAnim * maxAmpPx * (0.35 + 0.65 * env);
        pts.push({ x, y });
      }
    }

    // Fill gradient under waveform
    ctx.beginPath();
    ctx.moveTo(0, h);
    for (let i = 0; i < pts.length; i++) {
      if (i === 0) ctx.lineTo(pts[i].x, pts[i].y);
      else {
        const prev = pts[i - 1];
        const mx = (prev.x + pts[i].x) * 0.5;
        const my = (prev.y + pts[i].y) * 0.5;
        ctx.quadraticCurveTo(prev.x, prev.y, mx, my);
      }
    }
    ctx.lineTo(w, h);
    ctx.closePath();

    const fillGrad = ctx.createLinearGradient(0, 0, 0, h);
    fillGrad.addColorStop(
      0,
      isActive ? `rgba(${this.palette.rgb}, 0.26)` : 'rgba(53, 60, 79, 0.06)',
    );
    fillGrad.addColorStop(1, 'rgba(0, 0, 0, 0)');
    ctx.fillStyle = fillGrad;
    ctx.fill();

    // Main Neon Curve
    ctx.beginPath();
    for (let i = 0; i < pts.length; i++) {
      if (i === 0) ctx.moveTo(pts[i].x, pts[i].y);
      else {
        const prev = pts[i - 1];
        const mx = (prev.x + pts[i].x) * 0.5;
        const my = (prev.y + pts[i].y) * 0.5;
        ctx.quadraticCurveTo(prev.x, prev.y, mx, my);
      }
    }
    const lineGrad = ctx.createLinearGradient(0, 0, w, 0);
    if (isActive) {
      lineGrad.addColorStop(0, `rgba(${this.palette.rgb}, 0.28)`);
      lineGrad.addColorStop(0.55, this.palette.hex);
      lineGrad.addColorStop(1, this.palette.light);
    } else {
      lineGrad.addColorStop(0, 'rgba(65, 74, 96, 0.35)');
      lineGrad.addColorStop(1, 'rgba(65, 74, 96, 0.35)');
    }
    ctx.strokeStyle = lineGrad;
    ctx.lineWidth = isActive ? 1.8 : 1.1;
    ctx.lineCap = 'round';
    ctx.stroke();

    ctx.restore();
  }
}

export function renderLiquidQualityOrb(
  score: number,
  active: boolean,
  isCalibrating: boolean,
  hex: string,
  sizePx = 36,
  uid = 'sqiClip',
): string {
  const pct = active ? Math.max(0, Math.min(100, Math.round(score))) : 0;
  const col =
    active && isCalibrating
      ? '#38BDF8'
      : !active
        ? '#586278'
        : pct < 50
          ? '#FF0055'
          : pct < 75
            ? '#FFB703'
            : hex;
  const fillFrac = active && isCalibrating ? 0.42 : active ? pct / 100 : 0;
  const waterY = 33 - fillFrac * 29;
  const yStr = waterY.toFixed(2);
  const yUp = (waterY - 2.1).toFixed(2);
  const yDn = (waterY + 2.1).toFixed(2);
  const label = active && isCalibrating ? '…' : `${pct}%`;
  const strokeOpacity = active ? '0.68' : '0.38';
  const fontSize = sizePx >= 56 ? '8.4' : '9.0';
  return `<svg class="sqi-orb-svg" width="${sizePx}" height="${sizePx}" style="width:${sizePx}px;height:${sizePx}px" viewBox="0 0 36 36">
    <defs>
      <clipPath id="${uid}"><circle cx="18" cy="18" r="15.2"/></clipPath>
    </defs>
    <circle cx="18" cy="18" r="16.4" fill="rgba(4,7,11,0.72)" stroke="${col}" stroke-opacity="${strokeOpacity}" stroke-width="1.2"/>
    <g clip-path="url(#${uid})">
      ${
        fillFrac > 0.01
          ? `<g class="sqi-wave-back">
               <path d="M -36 ${yStr} Q -27 ${yUp} -18 ${yStr} T 0 ${yStr} T 18 ${yStr} T 36 ${yStr} T 54 ${yStr} T 72 ${yStr} L 72 40 L -36 40 Z" fill="${col}" fill-opacity="0.34"/>
             </g>
             <g class="sqi-wave-front">
               <path d="M -36 ${yStr} Q -27 ${yDn} -18 ${yStr} T 0 ${yStr} T 18 ${yStr} T 36 ${yStr} T 54 ${yStr} T 72 ${yStr} L 72 40 L -36 40 Z" fill="${col}" fill-opacity="0.62"/>
               <path d="M -36 ${yStr} Q -27 ${yDn} -18 ${yStr} T 0 ${yStr} T 18 ${yStr} T 36 ${yStr} T 54 ${yStr} T 72 ${yStr}" fill="none" stroke="rgba(255,255,255,0.68)" stroke-width="0.95"/>
             </g>`
          : ''
      }
    </g>
    <text x="18" y="21.3" text-anchor="middle" fill="${active ? '#FFFFFF' : '#98A1B3'}" font-size="${fontSize}" font-weight="800" font-family="Cascadia Mono, Consolas, monospace" letter-spacing="-0.4">${label}</text>
  </svg>`;
}

export function renderUplinkDialSvg(activeChannel: number, active: boolean): string {
  // activeChannel: 0=Worker, 1=Flowseal Anycast, 2=WARP MASQUE
  const c0 = active && activeChannel === 0 ? 'var(--accent)' : 'rgba(205, 214, 232, 0.42)';
  const c1 = active && activeChannel === 1 ? 'var(--accent)' : 'rgba(205, 214, 232, 0.42)';
  const c2 = active && activeChannel === 2 ? 'var(--accent)' : 'rgba(205, 214, 232, 0.42)';
  const ringStroke = active ? 'rgba(var(--accent-rgb), 0.56)' : 'rgba(255, 255, 255, 0.24)';
  const centerStroke = active ? 'var(--accent)' : '#A4AEC2';
  return `<svg class="uplink-dial-svg" width="36" height="36" viewBox="0 0 38 38" fill="none">
    <circle cx="19" cy="18" r="14.5" fill="rgba(0,0,0,0.22)" stroke="${ringStroke}" stroke-width="1.35" stroke-dasharray="16 5 16 5"/>
    <circle cx="10.2" cy="9.6" r="2.2" fill="${c1}"/>
    <circle cx="19" cy="5.8" r="2.2" fill="${c0}"/>
    <circle cx="27.8" cy="9.6" r="2.2" fill="${c2}"/>
    <path d="M19 24.2V13.8M15 17.6L19 13.6l4 4" stroke="${centerStroke}" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round"/>
    <path d="M15.8 31.2l3.2 2.8 3.2-2.8" stroke="${centerStroke}" stroke-width="1.45" stroke-linecap="round" stroke-linejoin="round" opacity="0.88"/>
  </svg>`;
}
