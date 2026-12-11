import { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';

export interface LibraryEntry {
  id: string;
  title: string;
  created_at: string;
  duration_seconds: number | null;
  has_notes: boolean;
  snippet: string;
}

/**
 * Every saved call with its date, length, whether notes exist and a short
 * preview. Pass a value that changes when the list of calls changes (for
 * example the number of calls) to reload.
 */
export function useMeetingLibrary(reloadKey: unknown = null) {
  const [entries, setEntries] = useState<LibraryEntry[]>([]);
  const [isLoading, setIsLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  const reload = useCallback(async () => {
    try {
      const result = await invoke<LibraryEntry[]>('api_get_meeting_library');
      setEntries(Array.isArray(result) ? result : []);
      setError(null);
    } catch (err) {
      console.error('Failed to load the library:', err);
      setError(String(err));
    } finally {
      setIsLoading(false);
    }
  }, []);

  useEffect(() => {
    void reload();
  }, [reload, reloadKey]);

  return { entries, isLoading, error, reload };
}

export function formatCallDate(createdAt: string): string {
  const date = new Date(createdAt);
  if (Number.isNaN(date.getTime())) return '';
  return date.toLocaleDateString(undefined, { year: 'numeric', month: 'short', day: 'numeric' });
}

export function formatCallLength(seconds: number | null): string {
  if (!seconds || seconds <= 0) return '';
  const minutes = Math.max(1, Math.round(seconds / 60));
  if (minutes >= 60) {
    return `${Math.floor(minutes / 60)} h ${String(minutes % 60).padStart(2, '0')} min`;
  }
  return `${minutes} min`;
}
