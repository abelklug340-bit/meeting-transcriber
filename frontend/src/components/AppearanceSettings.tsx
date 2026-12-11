'use client';

import { useEffect, useState } from 'react';
import { Monitor, Moon, Sun } from 'lucide-react';
import { ThemeChoice, getThemeChoice, setThemeChoice } from '@/lib/theme';

const OPTIONS: { id: ThemeChoice; label: string; icon: typeof Sun }[] = [
  { id: 'system', label: 'Match my computer', icon: Monitor },
  { id: 'light', label: 'Light', icon: Sun },
  { id: 'dark', label: 'Dark', icon: Moon },
];

export function AppearanceSettings() {
  const [choice, setChoice] = useState<ThemeChoice>('system');
  useEffect(() => setChoice(getThemeChoice()), []);

  return (
    <div className="bg-white rounded-lg border border-gray-200 p-6 shadow-sm">
      <h3 className="text-lg font-semibold text-gray-900 mb-1">Appearance</h3>
      <p className="text-sm text-gray-600 mb-4">Light or dark, for the app and the live meeting window.</p>
      <div role="radiogroup" aria-label="Appearance" className="grid grid-cols-3 gap-3 max-w-xl">
        {OPTIONS.map(({ id, label, icon: Icon }) => {
          const selected = choice === id;
          return (
            <button
              key={id}
              role="radio"
              aria-checked={selected}
              onClick={() => {
                setChoice(id);
                setThemeChoice(id);
              }}
              className={`flex items-center justify-center gap-2 rounded-lg border px-3 py-3 text-sm font-medium transition-colors ${
                selected
                  ? 'border-blue-500 bg-blue-50 text-blue-700 ring-2 ring-blue-500/30'
                  : 'border-gray-200 bg-white text-gray-700 hover:bg-gray-100'
              }`}
            >
              <Icon className="w-4 h-4" />
              {label}
            </button>
          );
        })}
      </div>
    </div>
  );
}
