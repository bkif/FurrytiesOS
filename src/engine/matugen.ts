import type { MatugenPalette } from '../types/os';

function clamp(v: number, min: number, max: number): number {
  return Math.max(min, Math.min(max, v));
}

function rgbToHex(r: number, g: number, b: number): string {
  const toHex = (n: number) => clamp(Math.round(n), 0, 255).toString(16).padStart(2, '0');
  return `#${toHex(r)}${toHex(g)}${toHex(b)}`.toUpperCase();
}

function hexToRgb(hex: string): [number, number, number] {
  const cleaned = hex.replace('#', '');
  if (cleaned.length !== 6) return [111, 163, 220];
  return [
    parseInt(cleaned.slice(0, 2), 16),
    parseInt(cleaned.slice(2, 4), 16),
    parseInt(cleaned.slice(4, 6), 16),
  ];
}

function rgbToHsl(r: number, g: number, b: number): [number, number, number] {
  const rn = r / 255;
  const gn = g / 255;
  const bn = b / 255;
  const max = Math.max(rn, gn, bn);
  const min = Math.min(rn, gn, bn);
  const l = (max + min) / 2;
  if (max === min) return [0, 0, l];
  const d = max - min;
  const s = l > 0.5 ? d / (2 - max - min) : d / (max + min);
  let h = 0;
  if (max === rn) h = (gn - bn) / d + (gn < bn ? 6 : 0);
  else if (max === gn) h = (bn - rn) / d + 2;
  else h = (rn - gn) / d + 4;
  return [h * 60, s, l];
}

function hslToRgb(h: number, s: number, l: number): [number, number, number] {
  const hn = ((h % 360) + 360) % 360 / 360;
  if (s === 0) {
    const v = Math.round(l * 255);
    return [v, v, v];
  }
  const hue2rgb = (p: number, q: number, t: number) => {
    let tt = t;
    if (tt < 0) tt += 1;
    if (tt > 1) tt -= 1;
    if (tt < 1 / 6) return p + (q - p) * 6 * tt;
    if (tt < 1 / 2) return q;
    if (tt < 2 / 3) return p + (q - p) * (2 / 3 - tt) * 6;
    return p;
  };
  const q = l < 0.5 ? l * (1 + s) : l + s - l * s;
  const p = 2 * l - q;
  return [
    Math.round(hue2rgb(p, q, hn + 1 / 3) * 255),
    Math.round(hue2rgb(p, q, hn) * 255),
    Math.round(hue2rgb(p, q, hn - 1 / 3) * 255),
  ];
}

export function buildMatugenPalette(seedHex: string, opacity: number, toneName = 'Tonal Spot'): MatugenPalette {
  const [r, g, b] = hexToRgb(seedHex);
  const [h, s] = rgbToHsl(r, g, b);

  // Enforce high-legibility dark-mode primary accent (HCT Tone ~76)
  const [pr, pg, pb] = hslToRgb(h, clamp(s, 0.35, 0.72), 0.72);
  const [sr, sg, sb] = hslToRgb(h + 26, clamp(s * 0.65, 0.22, 0.52), 0.68);
  // Subtle cool/warm tinted neutral obsidian surface (<5% chroma bleed)
  const [bgR, bgG, bgB] = hslToRgb(h, clamp(s * 0.18, 0.06, 0.16), 0.08);
  const [strongR, strongG, strongB] = hslToRgb(h, clamp(s * 0.16, 0.05, 0.14), 0.06);

  const clampedOpacity = clamp(opacity, 0.45, 0.9);

  return {
    seedHex: seedHex.toUpperCase(),
    primary: rgbToHex(pr, pg, pb),
    onPrimary: '#09111B',
    primarySoft: `rgba(${pr}, ${pg}, ${pb}, 0.18)`,
    secondary: rgbToHex(sr, sg, sb),
    surfaceRgba: `rgba(${bgR}, ${bgG}, ${bgB}, ${clampedOpacity.toFixed(2)})`,
    surfaceStrongRgba: `rgba(${strongR}, ${strongG}, ${strongB}, ${Math.min(clampedOpacity + 0.16, 0.94).toFixed(2)})`,
    rimRgba: `rgba(${Math.min(pr + 70, 255)}, ${Math.min(pg + 70, 255)}, ${Math.min(pb + 70, 255)}, 0.22)`,
    toneName,
  };
}

/**
 * Extracts a perceptual Matugen seed color directly from an HTMLImageElement
 * by sampling pixels in an offscreen canvas and scoring chroma + luminance balance.
 */
export async function extractSeedFromImageUrl(url: string, fallbackHex: string): Promise<string> {
  return new Promise((resolve) => {
    const img = new Image();
    img.crossOrigin = 'anonymous';
    img.onload = () => {
      try {
        const canvas = document.createElement('canvas');
        const size = 48;
        canvas.width = size;
        canvas.height = size;
        const ctx = canvas.getContext('2d');
        if (!ctx) {
          resolve(fallbackHex);
          return;
        }
        ctx.drawImage(img, 0, 0, size, size);
        const { data } = ctx.getImageData(0, 0, size, size);

        // 12 hue buckets weighted by saturation & mid-tone luminance (HCT-inspired seed scoring)
        const buckets = Array.from({ length: 12 }, () => ({
          score: 0,
          r: 0,
          g: 0,
          b: 0,
          weight: 0,
        }));

        for (let i = 0; i < data.length; i += 4) {
          const r = data[i];
          const g = data[i + 1];
          const b = data[i + 2];
          const [h, s, l] = rgbToHsl(r, g, b);
          if (s < 0.14 || l < 0.15 || l > 0.85) continue;
          const idx = Math.floor(((h % 360) / 360) * 12) % 12;
          const w = s * (1 - Math.abs(l - 0.52) * 1.4);
          buckets[idx].score += w;
          buckets[idx].r += r * w;
          buckets[idx].g += g * w;
          buckets[idx].b += b * w;
          buckets[idx].weight += w;
        }

        buckets.sort((a, b) => b.score - a.score);
        const top = buckets[0];
        if (!top || top.weight <= 0.01) {
          resolve(fallbackHex);
          return;
        }
        resolve(rgbToHex(top.r / top.weight, top.g / top.weight, top.b / top.weight));
      } catch {
        resolve(fallbackHex);
      }
    };
    img.onerror = () => resolve(fallbackHex);
    img.src = url;
  });
}
