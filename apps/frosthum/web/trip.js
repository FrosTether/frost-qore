// Trip view: the two ears drawn as a living Lissajous figure.
//
// The left ear's frequency drives x and the right ear's drives y. Because the
// right ear sits a few hertz above the left, the figure slowly turns at the
// binaural beat, which is what you hear between your ears. Six-fold mirror
// symmetry, glowing trails and a colour wheel that turns with the beat make
// it a kaleidoscope. Every value comes from the block that is playing.

const TAU = Math.PI * 2;

// Reduce a frequency pair to a small drawable ratio that keeps its character.
function ratio(left, right) {
  const a = Math.max(1, Math.round(left / 100));
  return { a, b: a * (right / left) };
}

export class Trip {
  constructor(canvas) {
    this.c = canvas;
    this.g = canvas.getContext('2d');
    this.on = false;
    this.fit();
    addEventListener('resize', () => this.fit());
  }
  fit() {
    const dpr = Math.min(3, devicePixelRatio || 1), r = this.c.getBoundingClientRect();
    if (r.width) { this.c.width = Math.round(r.width * dpr); this.c.height = Math.round(r.height * dpr); }
  }
  // now = { left, right, beat } in Hz; t in seconds; level 0..1 (fades when paused)
  frame(now, t, level = 1) {
    const { g, c } = this, w = c.width, h = c.height;
    if (!w || !h) return;
    g.globalCompositeOperation = 'source-over';
    g.fillStyle = 'rgba(3, 4, 12, 0.14)';
    g.fillRect(0, 0, w, h);
    if (!now) return;
    const { a, b } = ratio(now.left, now.right);
    const spin = t * TAU * Math.min(now.beat, 12) / 24;      // turns with the beat
    const hue = (t * now.beat * 6) % 360;
    const R = Math.min(w, h) * 0.42;
    g.globalCompositeOperation = 'lighter';
    g.lineWidth = Math.max(1, w / 900);
    for (let k = 0; k < 6; k++) {
      const rot = spin + (k * TAU) / 6;
      const cos = Math.cos(rot), sin = Math.sin(rot);
      g.strokeStyle = `hsla(${(hue + k * 60) % 360}, 95%, 62%, ${0.22 * level})`;
      g.beginPath();
      for (let i = 0; i <= 720; i++) {
        const u = (i / 720) * TAU;
        const x = Math.sin(a * u + t * 0.7), y = Math.sin(b * u);
        const px = w / 2 + R * (x * cos - y * sin * 0.6);
        const py = h / 2 + R * (x * sin + y * cos * 0.6);
        i ? g.lineTo(px, py) : g.moveTo(px, py);
      }
      g.stroke();
    }
    // the beat as a breathing core
    const pulse = 0.5 + 0.5 * Math.sin(t * TAU * Math.min(now.beat, 12) / 3);
    const grad = g.createRadialGradient(w / 2, h / 2, 0, w / 2, h / 2, R * (0.18 + 0.12 * pulse));
    grad.addColorStop(0, `hsla(${(hue + 180) % 360}, 100%, 70%, ${0.35 * level})`);
    grad.addColorStop(1, 'hsla(0, 0%, 0%, 0)');
    g.fillStyle = grad;
    g.fillRect(0, 0, w, h);
  }
}

// A still sigil for a block hash or a wallet address: a rosette whose shape,
// petals and colours come from the 32 bytes.
export function sigil(canvas, hexString) {
  const bytes = (hexString.match(/../g) || []).map((x) => parseInt(x, 16));
  const dpr = Math.min(3, devicePixelRatio || 1);
  const size = canvas.clientWidth || canvas.width;
  canvas.width = canvas.height = Math.round(size * dpr);
  const g = canvas.getContext('2d'), n = canvas.width, R = n * 0.44;
  g.clearRect(0, 0, n, n);
  g.globalCompositeOperation = 'lighter';
  g.lineWidth = Math.max(1, n / 90);
  for (let layer = 0; layer < 4; layer++) {
    const p = bytes.slice(layer * 8, layer * 8 + 8);
    const a = 1 + (p[0] % 7), b = 1 + (p[1] % 9), petals = 3 + (p[2] % 6);
    const phase = (p[3] / 255) * TAU, hue = (p[4] / 255) * 360;
    g.strokeStyle = `hsla(${hue}, 90%, 62%, 0.7)`;
    g.beginPath();
    for (let i = 0; i <= 600; i++) {
      const u = (i / 600) * TAU;
      const r = R * (0.55 + 0.45 * Math.sin(petals * u + phase)) * (1 - layer * 0.15);
      const x = n / 2 + r * Math.sin(a * u), y = n / 2 + r * Math.sin(b * u + phase);
      i ? g.lineTo(x, y) : g.moveTo(x, y);
    }
    g.stroke();
  }
}
