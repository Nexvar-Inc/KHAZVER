import alan from '../assets/brand/alan_rune.png';
import zhigler from '../assets/brand/generated/rune-transparent.png';

export const RUNES = {
  zhigler: { name: 'ZHIGLER', image: zhigler },
  alan: { name: 'ALAN', image: alan },
} as const;

export type RuneTheme = keyof typeof RUNES;

const preferenceKey = 'khazver.rune-theme';

export function readRuneTheme(): RuneTheme {
  try {
    return localStorage.getItem(preferenceKey) === 'alan' ? 'alan' : 'zhigler';
  } catch {
    return 'zhigler';
  }
}

export function saveRuneTheme(theme: RuneTheme) {
  try {
    localStorage.setItem(preferenceKey, theme);
  } catch {
    // The selected theme still applies for this session if storage is unavailable.
  }
}

export function paintRuneTheme(theme: RuneTheme, swipe = 0) {
  const violet = theme === 'alan' ? 1 - swipe : swipe;
  document.documentElement.style.setProperty('--rune-hue-shift', `${-78 * violet}deg`);
}
