import { useEffect, useState } from 'react';
import { THEME_EVENT, isDark } from '@/lib/theme';

/** True while the app is showing its dark theme; updates when the theme changes. */
export function useIsDark(): boolean {
  const [dark, setDark] = useState(false);
  useEffect(() => {
    setDark(isDark());
    const onChange = (event: Event) => setDark(Boolean((event as CustomEvent<{ dark: boolean }>).detail?.dark));
    window.addEventListener(THEME_EVENT, onChange);
    return () => window.removeEventListener(THEME_EVENT, onChange);
  }, []);
  return dark;
}
