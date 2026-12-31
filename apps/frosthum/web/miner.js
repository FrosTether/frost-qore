// FrostWeaver miner view. It only shows a round that is really running:
// every number comes from the frostweaver process on the node, through
// /api/miner. With no node there is nothing to show, and nothing is faked.
//
// Part A (0-150 s): the wave is written; you see and hear noise.
// Part B (150-300 s): RandomX searches; the noise resolves toward the sine.
// Block accepted: the strands lock into the block's own solfeggio tangle and
// the block's sound plays. That sound is the reward you just mined.
import * as T from './tones.js';

export class Weave {
  constructor(canvas) {
    this.c = canvas;
    this.g = canvas.getContext('2d');
    this.resolve = 0;      // 0 = noise, 1 = sine
    this.target = 0;
    this.plan = null;
    this.seedPts = Array.from({ length: 900 }, () => [Math.random(), Math.random() * 2 - 1, Math.random() * 2 - 1]);
    this.fit();
    addEventListener('resize', () => this.fit());
    requestAnimationFrame((t) => this.frame(t));
  }
  fit() {
    const dpr = Math.min(3, devicePixelRatio || 1), r = this.c.getBoundingClientRect();
    if (r.width) { this.c.width = Math.round(r.width * dpr); this.c.height = Math.round(r.width * dpr * 540 / 1920); }
  }
  set(target, plan) { this.target = target; if (plan) this.plan = plan; }
  frame(ms) {
    requestAnimationFrame((t) => this.frame(t));
    const { g, c } = this, w = c.width, h = c.height, t = ms / 1000;
    this.resolve += (this.target - this.resolve) * 0.03;
    const r = this.resolve;
    g.fillStyle = 'rgba(3,6,11,0.28)';
    g.fillRect(0, 0, w, h);
    if (!this.plan && r < 0.01) return;
    const p = this.plan || { body: { carrier: 528, beat: 7.83 } };
    const carrier = p.body.carrier, beat = p.body.beat;
    const strands = [[carrier, '61,231,250', -0.22], [carrier + beat, '255,193,120', 0.22]];
    for (const [f, rgb, lane] of strands) {
      for (const [u, n1, n2] of this.seedPts) {
        const x = u * w;
        const jitter = Math.sin(n1 * 97 + t * (3 + 9 * n2)) * (1 - r);
        const sine = Math.sin(u * f / 30 * Math.PI * 2 + t * 1.5) * (0.18 + 0.05 * Math.cos(t * beat / 4));
        const y = h * (0.5 + lane * r + (jitter * 0.45 + sine * r));
        const size = (1 + 2.2 * r) * (w / 1920) * 2;
        g.fillStyle = `rgba(${rgb},${0.25 + 0.6 * r})`;
        g.fillRect(x, y, size, size);
      }
    }
    if (r > 0.9) {   // resolved: draw the clean tangle line
      g.lineWidth = 2 * (w / 1920) * 2;
      for (const [f, rgb, lane] of strands) {
        g.strokeStyle = `rgba(${rgb},0.9)`;
        g.beginPath();
        for (let x = 0; x <= w; x += 3) {
          const y = h * (0.5 + lane + Math.sin((x / w) * f / 30 * Math.PI * 2 + t * 1.5) * (0.18 + 0.05 * Math.cos(t * beat / 4)));
          x ? g.lineTo(x, y) : g.moveTo(x, y);
        }
        g.stroke();
      }
    }
  }
}

// Noise that narrows into the carrier as the round resolves.
export class WeaveSound {
  constructor(ctx, out) {
    this.ctx = ctx;
    const len = ctx.sampleRate * 2, buf = ctx.createBuffer(2, len, ctx.sampleRate);
    for (let ch = 0; ch < 2; ch++) { const d = buf.getChannelData(ch); for (let i = 0; i < len; i++) d[i] = Math.random() * 2 - 1; }
    this.src = ctx.createBufferSource(); this.src.buffer = buf; this.src.loop = true;
    this.band = ctx.createBiquadFilter(); this.band.type = 'bandpass'; this.band.Q.value = 0.4; this.band.frequency.value = 600;
    this.noise = ctx.createGain(); this.noise.gain.value = 0;
    this.src.connect(this.band).connect(this.noise).connect(out);
    this.src.start();
  }
  set(resolve, carrier) {
    const now = this.ctx.currentTime;
    this.band.frequency.setTargetAtTime(carrier || 600, now, 0.5);
    this.band.Q.setTargetAtTime(0.4 + resolve * 40, now, 0.5);
    this.noise.gain.setTargetAtTime(resolve >= 1 ? 0 : 0.35 * (1 - resolve * 0.6), now, 0.5);
  }
  stop() { this.noise.gain.setTargetAtTime(0, this.ctx.currentTime, 0.3); }
}

// How far a real round is, from frostweaver's own report.
export function progress(m) {
  if (m.block && m.block.hash) return 1;
  if (!m.running) return 0;
  if (m.part === 'A') return 0.5 * (m.sec / 150);
  return 0.5 + 0.4 * (m.sec / 150);
}

export function planFor(m) {
  if (m.block && m.block.hash) return T.plan({ height: m.block.height, hash: m.block.hash });
  if (m.wave) return T.plan({ height: 0, hash: m.wave });
  return null;
}
