/**
 * Light, dark or follow-the-computer appearance.
 *
 * The choice is kept in localStorage and applied as a `dark` class on <html>;
 * the colours themselves live in src/app/palette.css and globals.css. The
 * small script in THEME_BOOT applies it before the first paint so the window
 * never flashes the wrong theme.
 */
import { invoke } from '@tauri-apps/api/core';

export type ThemeChoice = 'system' | 'light' | 'dark';

const KEY = 'spoken.theme';
export const THEME_EVENT = 'spoken-theme-changed';

export const THEME_BOOT = `(function(){try{var c=localStorage.getItem('${KEY}')||'system';var d=c==='dark'||(c==='system'&&window.matchMedia('(prefers-color-scheme: dark)').matches);document.documentElement.classList.toggle('dark',d);}catch(e){}})();`;

export function getThemeChoice(): ThemeChoice {
  if (typeof window === 'undefined') return 'system';
  const saved = window.localStorage.getItem(KEY);
  return saved === 'light' || saved === 'dark' ? saved : 'system';
}

export function isDark(choice: ThemeChoice = getThemeChoice()): boolean {
  if (choice === 'system') {
    return typeof window !== 'undefined' && window.matchMedia('(prefers-color-scheme: dark)').matches;
  }
  return choice === 'dark';
}

/** Apply the current choice to this window, its title bar and the small overlay windows. */
export function applyTheme(): void {
  if (typeof window === 'undefined') return;
  const choice = getThemeChoice();
  const dark = isDark(choice);
  document.documentElement.classList.toggle('dark', dark);
  window.dispatchEvent(new CustomEvent(THEME_EVENT, { detail: { dark } }));
  // The live meeting window is a separate page; Rust passes the theme on.
  invoke('set_app_theme', { dark }).catch(() => undefined);
  // Title bar: an explicit choice is forced, "system" hands control back.
  import('@tauri-apps/api/window')
    .then(({ getCurrentWindow }) => getCurrentWindow().setTheme(choice === 'system' ? null : choice))
    .catch(() => undefined);
}

export function setThemeChoice(choice: ThemeChoice): void {
  window.localStorage.setItem(KEY, choice);
  applyTheme();
}

/** Keep following the computer while the choice is "system". Returns a clean-up function. */
export function watchSystemTheme(): () => void {
  const media = window.matchMedia('(prefers-color-scheme: dark)');
  const onChange = () => {
    if (getThemeChoice() === 'system') applyTheme();
  };
  media.addEventListener('change', onChange);
  return () => media.removeEventListener('change', onChange);
}
