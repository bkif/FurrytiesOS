import type {
  GlassMaterialProfile,
  GlassPreset,
  ResolvedTheme,
  SchemeVariant,
  WallpaperOption,
} from '../types/onyx';

export const WALLPAPERS: WallpaperOption[] = [
  {
    id: 'obsidian-ridge',
    name: 'Obsidian Ridge',
    path: '/usr/share/backgrounds/onyx/obsidian-ridge.jpg',
    imageUrl: '/src/assets/images/wallpaper_obsidian_ridge_1795959044656.jpg',
    seedHex: '#7A67D6',
    preferredDark: true,
    description: 'Twilight Swiss Alpine ridge in deep obsidian and indigo mist',
  },
  {
    id: 'mineral-prism',
    name: 'Mineral Prism',
    path: '/usr/share/backgrounds/onyx/mineral-prism.jpg',
    imageUrl: '/src/assets/images/wallpaper_mineral_prism_1795959046413.jpg',
    seedHex: '#1F9E8E',
    preferredDark: true,
    description: 'Smoked quartz and emerald-teal optical monoliths on slate',
  },
  {
    id: 'alpine-dawn',
    name: 'Alpine Dawn',
    path: '/usr/share/backgrounds/onyx/alpine-dawn.jpg',
    imageUrl: '/src/assets/images/wallpaper_alpine_dawn_1795959046556.jpg',
    seedHex: '#3A7CA5',
    preferredDark: false,
    description: 'Morning mist over a Swiss glacial lake and granite cliffs',
  },
];

export const GLASS_PRESETS: { id: GlassPreset; label: string; summary: string }[] = [
  {
    id: 'frosted-obsidian',
    label: 'Frosted Obsidian',
    summary: 'Deep smoked glass with 4-pass Kawase blur and subtle specular rim',
  },
  {
    id: 'crystal-daylight',
    label: 'Crystal Daylight',
    summary: 'Bright crystal material tuned for daylight legibility',
  },
  {
    id: 'ultra-clear',
    label: 'Ultra Clear',
    summary: 'High-translucency glass showcasing wallpaper depth beneath',
  },
  {
    id: 'high-contrast',
    label: 'High Contrast',
    summary: 'WCAG AAA high-opacity glass minimizing backdrop distraction',
  },
  {
    id: 'gaming-hud',
    label: 'Gaming HUD',
    summary: 'Crisp low-latency 2-pass blur profile for high-refresh sessions',
  },
  {
    id: 'deep-focus',
    label: 'Deep Focus',
    summary: 'Heavy 5-pass frosted obsidian for distraction-free engineering',
  },
];

export const SCHEME_VARIANTS: { id: SchemeVariant; label: string }[] = [
  { id: 'tonal-spot', label: 'Tonal Spot' },
  { id: 'vibrant', label: 'Vibrant' },
  { id: 'expressive', label: 'Expressive' },
  { id: 'fidelity', label: 'Fidelity' },
  { id: 'monochrome', label: 'Monochrome' },
  { id: 'content', label: 'Content' },
  { id: 'rainbow', label: 'Rainbow' },
];

export function getGlassPresetProfile(
  preset: GlassPreset,
  darkMode: boolean
): GlassMaterialProfile {
  switch (preset) {
    case 'frosted-obsidian':
      return {
        tintAlpha: darkMode ? 0.72 : 0.76,
        accentTintMix: 0.08,
        specularRimAlpha: 0.24,
        shadowAlpha: 0.48,
        blurRadius: 20,
        refractionIor: 1.48,
        chromaticOffset: 0.0026,
        cornerRadius: 16,
        noiseGrainStrength: 0.032,
        backdropSaturation: 1.28,
        kawasePasses: 4,
      };
    case 'crystal-daylight':
      return {
        tintAlpha: darkMode ? 0.64 : 0.8,
        accentTintMix: 0.06,
        specularRimAlpha: 0.52,
        shadowAlpha: 0.22,
        blurRadius: 18,
        refractionIor: 1.52,
        chromaticOffset: 0.0022,
        cornerRadius: 16,
        noiseGrainStrength: 0.018,
        backdropSaturation: 1.35,
        kawasePasses: 4,
      };
    case 'ultra-clear':
      return {
        tintAlpha: darkMode ? 0.5 : 0.58,
        accentTintMix: 0.05,
        specularRimAlpha: 0.34,
        shadowAlpha: 0.34,
        blurRadius: 12,
        refractionIor: 1.54,
        chromaticOffset: 0.0034,
        cornerRadius: 18,
        noiseGrainStrength: 0.012,
        backdropSaturation: 1.42,
        kawasePasses: 3,
      };
    case 'high-contrast':
      return {
        tintAlpha: 0.94,
        accentTintMix: 0.03,
        specularRimAlpha: 0.55,
        shadowAlpha: 0.52,
        blurRadius: 8,
        refractionIor: 1.0,
        chromaticOffset: 0.0,
        cornerRadius: 12,
        noiseGrainStrength: 0.0,
        backdropSaturation: 1.0,
        kawasePasses: 2,
      };
    case 'gaming-hud':
      return {
        tintAlpha: 0.78,
        accentTintMix: 0.12,
        specularRimAlpha: 0.32,
        shadowAlpha: 0.42,
        blurRadius: 10,
        refractionIor: 1.33,
        chromaticOffset: 0.0012,
        cornerRadius: 10,
        noiseGrainStrength: 0.015,
        backdropSaturation: 1.15,
        kawasePasses: 2,
      };
    case 'deep-focus':
      return {
        tintAlpha: darkMode ? 0.86 : 0.88,
        accentTintMix: 0.05,
        specularRimAlpha: 0.18,
        shadowAlpha: 0.5,
        blurRadius: 28,
        refractionIor: 1.45,
        chromaticOffset: 0.0018,
        cornerRadius: 14,
        noiseGrainStrength: 0.045,
        backdropSaturation: 1.12,
        kawasePasses: 5,
      };
  }
}

function hexToRgb(hex: string): [number, number, number] {
  const clean = hex.replace('#', '').trim();
  const full =
    clean.length === 3
      ? clean
          .split('')
          .map((c) => c + c)
          .join('')
      : clean.padEnd(6, '0').slice(0, 6);
  const num = parseInt(full, 16);
  if (Number.isNaN(num)) return [103, 80, 164];
  return [(num >> 16) & 255, (num >> 8) & 255, num & 255];
}

function rgbToHsl(r: number, g: number, b: number): [number, number, number] {
  const rn = r / 255;
  const gn = g / 255;
  const bn = b / 255;
  const max = Math.max(rn, gn, bn);
  const min = Math.min(rn, gn, bn);
  let h = 0;
  let s = 0;
  const l = (max + min) / 2;

  if (max !== min) {
    const d = max - min;
    s = l > 0.5 ? d / (2 - max - min) : d / (max + min);
    switch (max) {
      case rn:
        h = (gn - bn) / d + (gn < bn ? 6 : 0);
        break;
      case gn:
        h = (bn - rn) / d + 2;
        break;
      case bn:
        h = (rn - gn) / d + 4;
        break;
    }
    h *= 60;
  }
  return [h, s * 100, l * 100];
}

function hslToHex(h: number, s: number, l: number): string {
  const hue = ((h % 360) + 360) % 360;
  const sat = Math.max(0, Math.min(100, s)) / 100;
  const lig = Math.max(0, Math.min(100, l)) / 100;
  const c = (1 - Math.abs(2 * lig - 1)) * sat;
  const x = c * (1 - Math.abs(((hue / 60) % 2) - 1));
  const m = lig - c / 2;
  let r = 0;
  let g = 0;
  let b = 0;
  if (hue < 60) [r, g, b] = [c, x, 0];
  else if (hue < 120) [r, g, b] = [x, c, 0];
  else if (hue < 180) [r, g, b] = [0, c, x];
  else if (hue < 240) [r, g, b] = [0, x, c];
  else if (hue < 300) [r, g, b] = [x, 0, c];
  else [r, g, b] = [c, 0, x];

  const toHex = (v: number) =>
    Math.round((v + m) * 255)
      .toString(16)
      .padStart(2, '0');
  return `#${toHex(r)}${toHex(g)}${toHex(b)}`.toUpperCase();
}

export function deriveThemeScheme(
  seedHex: string,
  darkMode: boolean,
  variant: SchemeVariant,
  preset: GlassPreset,
  glassOverride?: Partial<GlassMaterialProfile>
): ResolvedTheme {
  const [r, g, b] = hexToRgb(seedHex);
  const [rawH, rawS] = rgbToHsl(r, g, b);

  let primaryHue = rawH;
  let primarySat = Math.max(38, Math.min(72, rawS));
  let secondaryHue = rawH;
  let secondarySat = 22;
  let tertiaryHue = (rawH + 60) % 360;
  let neutralSat = 8;

  switch (variant) {
    case 'vibrant':
      primarySat = Math.min(88, Math.max(66, rawS + 20));
      secondaryHue = (rawH + 18) % 360;
      secondarySat = 36;
      tertiaryHue = (rawH + 35) % 360;
      neutralSat = 12;
      break;
    case 'expressive':
      primaryHue = (rawH + 240) % 360;
      secondaryHue = (rawH + 45) % 360;
      tertiaryHue = (rawH + 120) % 360;
      neutralSat = 10;
      break;
    case 'fidelity':
      primarySat = rawS;
      secondarySat = Math.max(18, rawS * 0.55);
      neutralSat = Math.min(12, rawS * 0.16);
      break;
    case 'monochrome':
      primarySat = 0;
      secondarySat = 0;
      neutralSat = 0;
      break;
    case 'content':
      primarySat = Math.max(30, rawS);
      tertiaryHue = (rawH + 32) % 360;
      neutralSat = Math.min(10, rawS * 0.14);
      break;
    case 'rainbow':
      primarySat = 68;
      neutralSat = 0;
      break;
    case 'tonal-spot':
    default:
      break;
  }

  const primary = darkMode
    ? hslToHex(primaryHue, primarySat, 76)
    : hslToHex(primaryHue, primarySat, 38);
  const onPrimary = darkMode
    ? hslToHex(primaryHue, primarySat, 16)
    : '#FFFFFF';
  const primaryContainer = darkMode
    ? hslToHex(primaryHue, Math.max(24, primarySat * 0.72), 28)
    : hslToHex(primaryHue, Math.max(24, primarySat * 0.8), 90);
  const onPrimaryContainer = darkMode
    ? hslToHex(primaryHue, Math.max(20, primarySat * 0.85), 92)
    : hslToHex(primaryHue, primarySat, 16);

  const secondary = darkMode
    ? hslToHex(secondaryHue, secondarySat, 78)
    : hslToHex(secondaryHue, secondarySat, 40);
  const tertiary = darkMode
    ? hslToHex(tertiaryHue, variant === 'monochrome' ? 0 : 48, 78)
    : hslToHex(tertiaryHue, variant === 'monochrome' ? 0 : 46, 42);

  const surface = darkMode
    ? hslToHex(primaryHue, neutralSat, 7)
    : hslToHex(primaryHue, Math.min(6, neutralSat), 97);
  const surfaceContainer = darkMode
    ? hslToHex(primaryHue, neutralSat, 12)
    : hslToHex(primaryHue, Math.min(8, neutralSat), 93);
  const onSurface = darkMode ? '#EAE7EF' : '#12131A';
  const onSurfaceVariant = darkMode ? '#A7A3B3' : '#4E5263';
  const outline = darkMode ? 'rgba(255,255,255,0.14)' : 'rgba(15,23,42,0.14)';

  const glass: GlassMaterialProfile = {
    ...getGlassPresetProfile(preset, darkMode),
    ...glassOverride,
  };

  const ansi16 = [
    surfaceContainer,
    darkMode ? '#F28B82' : '#C5221F',
    darkMode ? '#81C995' : '#137333',
    darkMode ? '#FDD663' : '#B06000',
    darkMode ? '#8AB4F8' : '#1967D2',
    primary,
    darkMode ? '#78D9EC' : '#007B83',
    onSurface,
    onSurfaceVariant,
    '#F6AEA9',
    '#A8DAB5',
    '#FDE293',
    '#AECBFA',
    tertiary,
    '#A1E4F2',
    '#FFFFFF',
  ];

  return {
    seedHex: seedHex.toUpperCase(),
    darkMode,
    variant,
    preset,
    primary,
    onPrimary,
    primaryContainer,
    onPrimaryContainer,
    secondary,
    tertiary,
    surface,
    surfaceContainer,
    onSurface,
    onSurfaceVariant,
    outline,
    error: darkMode ? '#F28B82' : '#C5221F',
    success: darkMode ? '#5CD68D' : '#15803D',
    warning: darkMode ? '#F5B841' : '#B45309',
    glass,
    ansi16,
  };
}

export function applyThemeToDocument(theme: ResolvedTheme): void {
  const root = document.documentElement;
  if (theme.darkMode) {
    root.classList.add('dark');
  } else {
    root.classList.remove('dark');
  }

  const [sr, sg, sb] = hexToRgb(theme.surface);
  const [cr, cg, cb] = hexToRgb(theme.surfaceContainer);

  root.style.setProperty('--onyx-primary', theme.primary);
  root.style.setProperty('--onyx-on-primary', theme.onPrimary);
  root.style.setProperty('--onyx-primary-container', theme.primaryContainer);
  root.style.setProperty('--onyx-on-primary-container', theme.onPrimaryContainer);
  root.style.setProperty('--onyx-secondary', theme.secondary);
  root.style.setProperty('--onyx-tertiary', theme.tertiary);
  root.style.setProperty('--onyx-surface', theme.surface);
  root.style.setProperty('--onyx-surface-container', theme.surfaceContainer);
  root.style.setProperty('--onyx-on-surface', theme.onSurface);
  root.style.setProperty('--onyx-on-surface-variant', theme.onSurfaceVariant);
  root.style.setProperty('--onyx-outline', theme.outline);

  const glassAlpha = theme.glass.tintAlpha;
  const elevatedAlpha = Math.min(0.97, glassAlpha + 0.12);
  root.style.setProperty(
    '--onyx-glass-bg',
    `rgba(${sr}, ${sg}, ${sb}, ${glassAlpha.toFixed(2)})`
  );
  root.style.setProperty(
    '--onyx-glass-elevated',
    `rgba(${cr}, ${cg}, ${cb}, ${elevatedAlpha.toFixed(2)})`
  );
  root.style.setProperty(
    '--onyx-glass-rim',
    theme.darkMode
      ? `rgba(255, 255, 255, ${theme.glass.specularRimAlpha.toFixed(2)})`
      : `rgba(15, 23, 42, ${(theme.glass.specularRimAlpha * 0.35).toFixed(2)})`
  );
  root.style.setProperty('--onyx-glass-blur', `${theme.glass.blurRadius}px`);
  root.style.setProperty('--onyx-glass-sat', `${theme.glass.backdropSaturation}`);
  root.style.setProperty('--onyx-glass-radius', `${theme.glass.cornerRadius}px`);
  root.style.setProperty(
    '--onyx-glass-shadow',
    `0 22px 54px rgba(0, 0, 0, ${theme.glass.shadowAlpha.toFixed(2)})`
  );
}
