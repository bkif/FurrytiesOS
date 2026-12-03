import React, { useEffect, useRef, useState } from 'react';
import type { LiveAnimationPreset } from '../types/os';

interface LiveWallpaperCanvasProps {
  imageUrl: string;
  title: string;
  preset: LiveAnimationPreset;
  paused?: boolean;
  interactive?: boolean;
  className?: string;
  onError?: () => void;
}

interface Petal {
  x: number;
  y: number;
  size: number;
  vx: number;
  vy: number;
  angle: number;
  spin: number;
  swayPhase: number;
  swayAmp: number;
  alpha: number;
  color: string;
}

interface Firefly {
  x: number;
  y: number;
  radius: number;
  phase: number;
  speedX: number;
  speedY: number;
  pulseSpeed: number;
  hue: string;
}

interface Star {
  x: number;
  y: number;
  r: number;
  phase: number;
  twinkleSpeed: number;
  color: string;
}

interface ShootingStar {
  x: number;
  y: number;
  vx: number;
  vy: number;
  life: number;
  maxLife: number;
  length: number;
}

interface RainStreak {
  x: number;
  y: number;
  len: number;
  speed: number;
  alpha: number;
  width: number;
}

interface GlassDrop {
  x: number;
  y: number;
  r: number;
  speed: number;
  wobblePhase: number;
  alpha: number;
}

interface SnowFlake {
  x: number;
  y: number;
  r: number;
  vy: number;
  vx: number;
  phase: number;
  alpha: number;
}

function seededRandom(seed: number): () => number {
  let s = seed % 2147483647;
  if (s <= 0) s += 2147483646;
  return () => {
    s = (s * 16807) % 2147483647;
    return (s - 1) / 2147483646;
  };
}

export const LiveWallpaperCanvas: React.FC<LiveWallpaperCanvasProps> = ({
  imageUrl,
  title,
  preset,
  paused = false,
  interactive = false,
  className = '',
  onError,
}) => {
  const containerRef = useRef<HTMLDivElement | null>(null);
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const imgRef = useRef<HTMLImageElement | null>(null);
  const pointerTarget = useRef({ x: 0, y: 0 });
  const pointerSmooth = useRef({ x: 0, y: 0 });
  const [reducedMotion, setReducedMotion] = useState(false);

  useEffect(() => {
    if (typeof window === 'undefined' || !window.matchMedia) return;
    const mq = window.matchMedia('(prefers-reduced-motion: reduce)');
    const sync = () => setReducedMotion(mq.matches);
    sync();
    mq.addEventListener?.('change', sync);
    return () => mq.removeEventListener?.('change', sync);
  }, []);

  useEffect(() => {
    if (!interactive || paused || reducedMotion) {
      pointerTarget.current = { x: 0, y: 0 };
      return;
    }
    const onPointerMove = (e: PointerEvent) => {
      const nx = (e.clientX / Math.max(1, window.innerWidth) - 0.5) * 2;
      const ny = (e.clientY / Math.max(1, window.innerHeight) - 0.5) * 2;
      pointerTarget.current = { x: nx, y: ny };
    };
    window.addEventListener('pointermove', onPointerMove, { passive: true });
    return () => window.removeEventListener('pointermove', onPointerMove);
  }, [interactive, paused, reducedMotion]);

  useEffect(() => {
    const container = containerRef.current;
    const canvas = canvasRef.current;
    if (!container || !canvas) return;

    const ctx = canvas.getContext('2d');
    if (!ctx) return;

    let width = container.clientWidth || 1280;
    let height = container.clientHeight || 720;
    const dpr = Math.min(window.devicePixelRatio || 1, 2);

    const resize = () => {
      width = Math.max(1, container.clientWidth);
      height = Math.max(1, container.clientHeight);
      canvas.width = Math.round(width * dpr);
      canvas.height = Math.round(height * dpr);
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    };
    resize();

    const observer = new ResizeObserver(resize);
    observer.observe(container);

    const isCompact = width < 480;
    const density = isCompact ? 0.55 : 1;
    const rand = seededRandom(
      preset === 'sakura'
        ? 104729
        : preset === 'aurora'
          ? 224737
          : preset === 'fireflies'
            ? 350377
            : preset === 'cosmos'
              ? 479909
              : 611953
    );

    // Preset-specific particle pools
    const petals: Petal[] = [];
    if (preset === 'sakura') {
      const count = Math.round(44 * density);
      const colors = ['#FFD6E5', '#F9B8D0', '#FFE8F0', '#F497B8'];
      for (let i = 0; i < count; i++) {
        petals.push({
          x: rand() * width,
          y: rand() * height,
          size: 4.5 + rand() * 7.5,
          vx: 18 + rand() * 30,
          vy: 16 + rand() * 26,
          angle: rand() * Math.PI * 2,
          spin: (rand() - 0.5) * 2.2,
          swayPhase: rand() * Math.PI * 2,
          swayAmp: 12 + rand() * 24,
          alpha: 0.45 + rand() * 0.45,
          color: colors[Math.floor(rand() * colors.length)],
        });
      }
    }

    const snow: SnowFlake[] = [];
    const auroraStars: Star[] = [];
    if (preset === 'aurora') {
      const flakeCount = Math.round(36 * density);
      for (let i = 0; i < flakeCount; i++) {
        snow.push({
          x: rand() * width,
          y: rand() * height,
          r: 1 + rand() * 2.2,
          vy: 14 + rand() * 22,
          vx: -8 + rand() * 16,
          phase: rand() * Math.PI * 2,
          alpha: 0.25 + rand() * 0.45,
        });
      }
      const starCount = Math.round(52 * density);
      for (let i = 0; i < starCount; i++) {
        auroraStars.push({
          x: rand() * width,
          y: rand() * height * 0.52,
          r: 0.8 + rand() * 1.5,
          phase: rand() * Math.PI * 2,
          twinkleSpeed: 1.4 + rand() * 2.6,
          color: rand() > 0.35 ? '#E6FFF9' : '#B7F4E8',
        });
      }
    }

    const fireflies: Firefly[] = [];
    if (preset === 'fireflies') {
      const count = Math.round(42 * density);
      const hues = ['#FFD97D', '#FFB85C', '#FFF0B3', '#F59E42'];
      for (let i = 0; i < count; i++) {
        fireflies.push({
          x: rand() * width,
          y: height * (0.18 + rand() * 0.82),
          radius: 1.8 + rand() * 3.4,
          phase: rand() * Math.PI * 2,
          speedX: (rand() - 0.5) * 18,
          speedY: -5 - rand() * 12,
          pulseSpeed: 1.2 + rand() * 2.4,
          hue: hues[Math.floor(rand() * hues.length)],
        });
      }
    }

    const cosmosStars: Star[] = [];
    const shootingStars: ShootingStar[] = [];
    let nextMeteorIn = 1.6;
    if (preset === 'cosmos') {
      const count = Math.round(95 * density);
      const starColors = ['#FFFFFF', '#E6D6FF', '#C4E4FF', '#FFD9F0'];
      for (let i = 0; i < count; i++) {
        cosmosStars.push({
          x: rand() * width,
          y: rand() * height * 0.72,
          r: 0.7 + rand() * 2.1,
          phase: rand() * Math.PI * 2,
          twinkleSpeed: 1.1 + rand() * 2.8,
          color: starColors[Math.floor(rand() * starColors.length)],
        });
      }
    }

    const rainStreaks: RainStreak[] = [];
    const glassDrops: GlassDrop[] = [];
    if (preset === 'rain') {
      const streakCount = Math.round(90 * density);
      for (let i = 0; i < streakCount; i++) {
        rainStreaks.push({
          x: rand() * width,
          y: rand() * height,
          len: 16 + rand() * 34,
          speed: 360 + rand() * 290,
          alpha: 0.12 + rand() * 0.24,
          width: 0.8 + rand() * 0.9,
        });
      }
      const dropCount = Math.round(28 * density);
      for (let i = 0; i < dropCount; i++) {
        glassDrops.push({
          x: rand() * width,
          y: rand() * height,
          r: 1.6 + rand() * 3.2,
          speed: 14 + rand() * 32,
          wobblePhase: rand() * Math.PI * 2,
          alpha: 0.22 + rand() * 0.34,
        });
      }
    }

    const drawFrame = (t: number, dt: number) => {
      ctx.clearRect(0, 0, width, height);

      // Smooth breathing motion + optional pointer parallax on underlying artwork
      if (imgRef.current && !reducedMotion) {
        pointerSmooth.current.x += (pointerTarget.current.x - pointerSmooth.current.x) * Math.min(1, dt * 4);
        pointerSmooth.current.y += (pointerTarget.current.y - pointerSmooth.current.y) * Math.min(1, dt * 4);
        const breathScale = 1.055 + Math.sin(t * 0.32) * 0.015;
        const driftX = Math.sin(t * 0.21) * 7 - pointerSmooth.current.x * 12;
        const driftY = Math.cos(t * 0.17) * 5 - pointerSmooth.current.y * 8;
        imgRef.current.style.transform = `translate3d(${driftX.toFixed(2)}px, ${driftY.toFixed(2)}px, 0) scale(${breathScale.toFixed(4)})`;
      }

      if (preset === 'sakura') {
        // Warm drifting twilight glow in top-left sky
        const glow = ctx.createRadialGradient(
          width * (0.24 + Math.sin(t * 0.25) * 0.04),
          height * 0.22,
          10,
          width * 0.24,
          height * 0.22,
          width * 0.45
        );
        glow.addColorStop(0, 'rgba(255, 198, 224, 0.16)');
        glow.addColorStop(1, 'rgba(255, 198, 224, 0)');
        ctx.fillStyle = glow;
        ctx.fillRect(0, 0, width, height);

        for (const p of petals) {
          p.x += (p.vx + Math.sin(t * 0.9 + p.swayPhase) * p.swayAmp) * dt;
          p.y += p.vy * dt;
          p.angle += p.spin * dt;
          if (p.x > width + 24) p.x = -24;
          if (p.y > height + 24) {
            p.y = -24;
            p.x = rand() * width;
          }

          ctx.save();
          ctx.translate(p.x, p.y);
          ctx.rotate(p.angle);
          const flutter = 0.55 + 0.45 * Math.abs(Math.sin(t * 2.1 + p.swayPhase));
          ctx.scale(1, flutter);
          ctx.globalAlpha = p.alpha;
          ctx.fillStyle = p.color;
          ctx.beginPath();
          ctx.moveTo(0, -p.size * 0.55);
          ctx.bezierCurveTo(
            p.size * 0.65,
            -p.size * 0.85,
            p.size * 0.95,
            p.size * 0.25,
            0,
            p.size * 0.75
          );
          ctx.bezierCurveTo(
            -p.size * 0.95,
            p.size * 0.25,
            -p.size * 0.65,
            -p.size * 0.85,
            0,
            -p.size * 0.55
          );
          ctx.fill();
          ctx.restore();
        }
      } else if (preset === 'aurora') {
        // Twinkling arctic stars
        for (const s of auroraStars) {
          const twinkle = 0.3 + 0.7 * (0.5 + 0.5 * Math.sin(t * s.twinkleSpeed + s.phase));
          ctx.globalAlpha = twinkle * 0.85;
          ctx.fillStyle = s.color;
          ctx.beginPath();
          ctx.arc(s.x, s.y, s.r, 0, Math.PI * 2);
          ctx.fill();
        }

        // Shimmering translucent aurora curtains
        ctx.save();
        ctx.globalCompositeOperation = 'screen';
        const ribbons = [
          { yBase: height * 0.22, amp: 28, freq: 0.0045, speed: 0.55, c0: 'rgba(62, 232, 186, 0.24)', c1: 'rgba(64, 182, 240, 0.08)' },
          { yBase: height * 0.30, amp: 34, freq: 0.0036, speed: -0.42, c0: 'rgba(130, 114, 246, 0.20)', c1: 'rgba(62, 232, 186, 0.05)' },
        ];
        for (const r of ribbons) {
          const grad = ctx.createLinearGradient(0, r.yBase - 90, 0, r.yBase + 130);
          grad.addColorStop(0, 'rgba(0,0,0,0)');
          grad.addColorStop(0.35, r.c0);
          grad.addColorStop(0.75, r.c1);
          grad.addColorStop(1, 'rgba(0,0,0,0)');
          ctx.fillStyle = grad;

          ctx.beginPath();
          ctx.moveTo(0, r.yBase + 130);
          const step = Math.max(16, Math.round(width / 36));
          for (let x = 0; x <= width + step; x += step) {
            const wave =
              Math.sin(x * r.freq + t * r.speed) * r.amp +
              Math.cos(x * r.freq * 1.9 - t * r.speed * 1.4) * (r.amp * 0.45);
            ctx.lineTo(x, r.yBase + wave - 75);
          }
          ctx.lineTo(width, r.yBase + 130);
          ctx.closePath();
          ctx.fill();
        }
        ctx.restore();

        // Gentle arctic snowfall
        for (const f of snow) {
          f.y += f.vy * dt;
          f.x += (f.vx + Math.sin(t * 0.8 + f.phase) * 10) * dt;
          if (f.y > height + 8) {
            f.y = -8;
            f.x = rand() * width;
          }
          if (f.x < -8) f.x = width + 8;
          if (f.x > width + 8) f.x = -8;
          ctx.globalAlpha = f.alpha;
          ctx.fillStyle = '#E8FAFF';
          ctx.beginPath();
          ctx.arc(f.x, f.y, f.r, 0, Math.PI * 2);
          ctx.fill();
        }
      } else if (preset === 'fireflies') {
        // Warm autumn lantern haze breathing near lower center
        const lanternGlow = ctx.createRadialGradient(
          width * 0.5,
          height * 0.62,
          12,
          width * 0.5,
          height * 0.62,
          width * 0.42
        );
        const lanternAlpha = 0.08 + 0.04 * Math.sin(t * 1.4);
        lanternGlow.addColorStop(0, `rgba(255, 186, 86, ${lanternAlpha.toFixed(3)})`);
        lanternGlow.addColorStop(1, 'rgba(255, 186, 86, 0)');
        ctx.fillStyle = lanternGlow;
        ctx.fillRect(0, 0, width, height);

        ctx.save();
        ctx.globalCompositeOperation = 'screen';
        for (const f of fireflies) {
          f.x += (f.speedX + Math.sin(t * 0.9 + f.phase) * 14) * dt;
          f.y += (f.speedY + Math.cos(t * 0.7 + f.phase) * 8) * dt;
          if (f.y < -16) {
            f.y = height + 12;
            f.x = rand() * width;
          }
          if (f.x < -16) f.x = width + 12;
          if (f.x > width + 16) f.x = -12;

          const pulse = 0.25 + 0.75 * (0.5 + 0.5 * Math.sin(t * f.pulseSpeed + f.phase));
          const halo = ctx.createRadialGradient(f.x, f.y, 0, f.x, f.y, f.radius * 5.2);
          halo.addColorStop(0, f.hue);
          halo.addColorStop(0.35, 'rgba(255, 186, 86, 0.45)');
          halo.addColorStop(1, 'rgba(255, 186, 86, 0)');
          ctx.globalAlpha = pulse * 0.88;
          ctx.fillStyle = halo;
          ctx.beginPath();
          ctx.arc(f.x, f.y, f.radius * 5.2, 0, Math.PI * 2);
          ctx.fill();

          ctx.globalAlpha = Math.min(1, pulse + 0.15);
          ctx.fillStyle = '#FFF9E2';
          ctx.beginPath();
          ctx.arc(f.x, f.y, f.radius * 0.65, 0, Math.PI * 2);
          ctx.fill();
        }
        ctx.restore();
      } else if (preset === 'cosmos') {
        // Soft pastel nebula shimmer
        ctx.save();
        ctx.globalCompositeOperation = 'screen';
        const neb = ctx.createRadialGradient(
          width * (0.68 + Math.cos(t * 0.18) * 0.05),
          height * (0.28 + Math.sin(t * 0.15) * 0.04),
          10,
          width * 0.68,
          height * 0.28,
          width * 0.46
        );
        neb.addColorStop(0, 'rgba(202, 146, 246, 0.18)');
        neb.addColorStop(0.55, 'rgba(116, 178, 255, 0.08)');
        neb.addColorStop(1, 'rgba(0, 0, 0, 0)');
        ctx.fillStyle = neb;
        ctx.fillRect(0, 0, width, height);

        // Twinkling stars
        for (const s of cosmosStars) {
          const twinkle = 0.22 + 0.78 * (0.5 + 0.5 * Math.sin(t * s.twinkleSpeed + s.phase));
          ctx.globalAlpha = twinkle * 0.92;
          ctx.fillStyle = s.color;
          ctx.beginPath();
          ctx.arc(s.x, s.y, s.r, 0, Math.PI * 2);
          ctx.fill();
        }

        // Occasional shooting stars
        nextMeteorIn -= dt;
        if (nextMeteorIn <= 0 && shootingStars.length < 2) {
          nextMeteorIn = 2.4 + rand() * 3.6;
          const startX = width * (0.2 + rand() * 0.75);
          const startY = height * (0.04 + rand() * 0.28);
          shootingStars.push({
            x: startX,
            y: startY,
            vx: -(360 + rand() * 220),
            vy: 150 + rand() * 120,
            life: 0,
            maxLife: 0.75 + rand() * 0.45,
            length: 75 + rand() * 65,
          });
        }

        for (let i = shootingStars.length - 1; i >= 0; i--) {
          const m = shootingStars[i];
          m.life += dt;
          m.x += m.vx * dt;
          m.y += m.vy * dt;
          if (m.life >= m.maxLife) {
            shootingStars.splice(i, 1);
            continue;
          }
          const progress = m.life / m.maxLife;
          const alpha = Math.sin(progress * Math.PI);
          const mag = Math.hypot(m.vx, m.vy) || 1;
          const tailX = m.x - (m.vx / mag) * m.length;
          const tailY = m.y - (m.vy / mag) * m.length;

          const grad = ctx.createLinearGradient(m.x, m.y, tailX, tailY);
          grad.addColorStop(0, `rgba(255, 250, 255, ${(alpha * 0.95).toFixed(3)})`);
          grad.addColorStop(0.4, `rgba(204, 166, 255, ${(alpha * 0.45).toFixed(3)})`);
          grad.addColorStop(1, 'rgba(204, 166, 255, 0)');
          ctx.strokeStyle = grad;
          ctx.lineWidth = 2;
          ctx.lineCap = 'round';
          ctx.beginPath();
          ctx.moveTo(m.x, m.y);
          ctx.lineTo(tailX, tailY);
          ctx.stroke();
        }
        ctx.restore();
      } else if (preset === 'rain') {
        // Warm cozy lamp reflection breathing in bottom-right
        const lamp = ctx.createRadialGradient(
          width * 0.76,
          height * 0.72,
          8,
          width * 0.76,
          height * 0.72,
          width * 0.36
        );
        const lampAlpha = 0.08 + 0.03 * Math.sin(t * 1.1);
        lamp.addColorStop(0, `rgba(255, 198, 128, ${lampAlpha.toFixed(3)})`);
        lamp.addColorStop(1, 'rgba(255, 198, 128, 0)');
        ctx.fillStyle = lamp;
        ctx.fillRect(0, 0, width, height);

        // Angled twilight rain streaks
        ctx.lineCap = 'round';
        for (const r of rainStreaks) {
          r.y += r.speed * dt;
          r.x -= r.speed * 0.16 * dt;
          if (r.y > height + r.len) {
            r.y = -r.len;
            r.x = rand() * (width + 120);
          }
          if (r.x < -40) r.x = width + 40;
          ctx.strokeStyle = `rgba(206, 228, 255, ${r.alpha.toFixed(3)})`;
          ctx.lineWidth = r.width;
          ctx.beginPath();
          ctx.moveTo(r.x, r.y);
          ctx.lineTo(r.x + r.len * 0.16, r.y - r.len);
          ctx.stroke();
        }

        // Slow-gliding window glass droplets with specular highlight
        for (const d of glassDrops) {
          d.y += d.speed * dt;
          d.x += Math.sin(t * 1.6 + d.wobblePhase) * 4 * dt;
          if (d.y > height + 12) {
            d.y = -12;
            d.x = rand() * width;
          }
          ctx.globalAlpha = d.alpha;
          ctx.fillStyle = 'rgba(218, 236, 255, 0.38)';
          ctx.beginPath();
          ctx.ellipse(d.x, d.y, d.r * 0.85, d.r * 1.25, 0, 0, Math.PI * 2);
          ctx.fill();

          ctx.fillStyle = 'rgba(255, 255, 255, 0.78)';
          ctx.beginPath();
          ctx.arc(d.x - d.r * 0.25, d.y - d.r * 0.35, d.r * 0.32, 0, Math.PI * 2);
          ctx.fill();
        }
      }

      ctx.globalAlpha = 1;
    };

    // Always draw one clean static frame initially (also covers paused / reduced-motion)
    drawFrame(0, 0);

    if (paused || reducedMotion) {
      return () => {
        observer.disconnect();
      };
    }

    let rafId = 0;
    let lastTime = performance.now();
    let elapsed = 0;

    const tick = (now: number) => {
      if (document.hidden) {
        lastTime = now;
        rafId = window.requestAnimationFrame(tick);
        return;
      }
      const dt = Math.min(0.05, Math.max(0.001, (now - lastTime) / 1000));
      lastTime = now;
      elapsed += dt;
      drawFrame(elapsed, dt);
      rafId = window.requestAnimationFrame(tick);
    };

    rafId = window.requestAnimationFrame(tick);

    return () => {
      window.cancelAnimationFrame(rafId);
      observer.disconnect();
    };
  }, [preset, paused, reducedMotion]);

  return (
    <div ref={containerRef} className={`relative w-full h-full overflow-hidden ${className}`}>
      <img
        ref={imgRef}
        src={imageUrl}
        alt={title}
        referrerPolicy="no-referrer"
        onError={onError}
        className="w-full h-full object-cover object-center will-change-transform"
        style={{ transform: reducedMotion ? 'none' : 'scale(1.055)' }}
      />
      <canvas
        ref={canvasRef}
        aria-hidden="true"
        className="absolute inset-0 w-full h-full pointer-events-none"
      />
    </div>
  );
};
