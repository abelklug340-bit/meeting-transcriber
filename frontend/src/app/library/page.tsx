'use client';

import { useEffect, useMemo, useState } from 'react';
import { useRouter } from 'next/navigation';
import { invoke } from '@tauri-apps/api/core';
import { FileText, Search, Share, Trash2, X } from 'lucide-react';
import { toast } from 'sonner';
import { useSidebar } from '@/components/Sidebar/SidebarProvider';
import { ConfirmationModal } from '@/components/ConfirmationModel/confirmation-modal';
import { Tooltip, TooltipContent, TooltipProvider, TooltipTrigger } from '@/components/ui/tooltip';
import { MeetingPreview, PREVIEW_TOOLTIP_CLASS } from '@/components/MeetingPreview';
import { exportMeetingToTeamFolder } from '@/lib/teamFolder';
import {
  LibraryEntry,
  formatCallDate,
  formatCallLength,
  useMeetingLibrary,
} from '@/hooks/useMeetingLibrary';

type Period = 'all' | '7' | '30' | '90';
type NotesFilter = 'all' | 'with' | 'without';

interface SearchHit {
  id: string;
  matchContext: string;
}

const PERIODS: { value: Period; label: string }[] = [
  { value: 'all', label: 'All time' },
  { value: '7', label: 'Last 7 days' },
  { value: '30', label: 'Last 30 days' },
  { value: '90', label: 'Last 90 days' },
];

const NOTES_FILTERS: { value: NotesFilter; label: string }[] = [
  { value: 'all', label: 'All calls' },
  { value: 'with', label: 'With notes' },
  { value: 'without', label: 'Without notes' },
];

export default function LibraryPage() {
  const router = useRouter();
  const { meetings, setCurrentMeeting, refetchMeetings } = useSidebar();
  const { entries, isLoading, error, reload } = useMeetingLibrary(meetings.length);

  const [query, setQuery] = useState('');
  const [period, setPeriod] = useState<Period>('all');
  const [notesFilter, setNotesFilter] = useState<NotesFilter>('all');
  const [hits, setHits] = useState<Map<string, string> | null>(null);
  const [isSearching, setIsSearching] = useState(false);
  const [deleteId, setDeleteId] = useState<string | null>(null);

  // Search what was said, a moment after typing stops.
  useEffect(() => {
    const text = query.trim();
    if (!text) {
      setHits(null);
      setIsSearching(false);
      return;
    }
    setIsSearching(true);
    let cancelled = false;
    const timer = setTimeout(async () => {
      try {
        const results = await invoke<SearchHit[]>('api_search_transcripts', { query: text });
        if (cancelled) return;
        const map = new Map<string, string>();
        for (const hit of results ?? []) {
          if (!map.has(hit.id)) map.set(hit.id, hit.matchContext);
        }
        setHits(map);
      } catch (err) {
        if (cancelled) return;
        console.error('Library search failed:', err);
        setHits(new Map());
      } finally {
        if (!cancelled) setIsSearching(false);
      }
    }, 300);
    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  }, [query]);

  const visible = useMemo(() => {
    const text = query.trim().toLowerCase();
    const cutoff = period === 'all' ? null : Date.now() - Number(period) * 24 * 60 * 60 * 1000;
    return entries.filter((entry) => {
      if (cutoff !== null) {
        const time = new Date(entry.created_at).getTime();
        if (Number.isNaN(time) || time < cutoff) return false;
      }
      if (notesFilter === 'with' && !entry.has_notes) return false;
      if (notesFilter === 'without' && entry.has_notes) return false;
      if (text) {
        const inTitle = entry.title.toLowerCase().includes(text);
        const inTranscript = hits?.has(entry.id) ?? false;
        if (!inTitle && !inTranscript) return false;
      }
      return true;
    });
  }, [entries, query, period, notesFilter, hits]);

  const openCall = (entry: LibraryEntry) => {
    setCurrentMeeting({ id: entry.id, title: entry.title });
    router.push(`/meeting-details?id=${entry.id}`);
  };

  const exportCall = async (entry: LibraryEntry) => {
    try {
      const result = await exportMeetingToTeamFolder(entry.id);
      if (!result) {
        toast.error('No team folder is set', { description: 'Choose one in Settings, under General.' });
        return;
      }
      toast.success('Saved to the team folder', { description: result.notes_file });
    } catch (err) {
      console.error('Library export failed:', err);
      toast.error('Could not save to the team folder', { description: String(err) });
    }
  };

  const deleteCall = async (id: string) => {
    try {
      await invoke('api_delete_meeting', { meetingId: id });
      await refetchMeetings();
      await reload();
    } catch (err) {
      console.error('Failed to delete call:', err);
      toast.error('Could not delete the call', { description: String(err) });
    }
  };

  const deleteTarget = entries.find((entry) => entry.id === deleteId);

  return (
    <div className="h-screen overflow-y-auto custom-scrollbar fade-in-soft">
      <div className="mx-auto w-full max-w-5xl px-8 py-8">
        <h1 className="text-2xl font-semibold tracking-tight text-gray-900">Library</h1>
        <p className="mt-1 text-sm text-gray-600">
          Every call recorded on this computer, with its transcript and notes.
        </p>

        <div className="mt-6 flex flex-wrap items-center gap-3">
          <div className="relative min-w-[16rem] flex-1">
            <Search aria-hidden="true" className="pointer-events-none absolute left-3 top-1/2 h-4 w-4 -translate-y-1/2 text-gray-400" />
            <input
              type="text"
              value={query}
              onChange={(event) => setQuery(event.target.value)}
              placeholder="Search titles and everything that was said"
              aria-label="Search calls"
              className="w-full rounded-xl border border-gray-300 bg-white py-2 pl-9 pr-9 text-sm focus:outline-none focus:ring-2 focus:ring-blue-500"
            />
            {query && (
              <button
                type="button"
                onClick={() => setQuery('')}
                aria-label="Clear search"
                className="absolute right-2 top-1/2 -translate-y-1/2 rounded p-1 text-gray-500 hover:text-gray-800"
              >
                <X className="h-4 w-4" />
              </button>
            )}
          </div>
          <select
            value={period}
            onChange={(event) => setPeriod(event.target.value as Period)}
            aria-label="Filter by date"
            className="rounded-xl border border-gray-300 bg-white px-3 py-2 text-sm focus:outline-none focus:ring-2 focus:ring-blue-500"
          >
            {PERIODS.map((option) => (
              <option key={option.value} value={option.value}>{option.label}</option>
            ))}
          </select>
          <select
            value={notesFilter}
            onChange={(event) => setNotesFilter(event.target.value as NotesFilter)}
            aria-label="Filter by notes"
            className="rounded-xl border border-gray-300 bg-white px-3 py-2 text-sm focus:outline-none focus:ring-2 focus:ring-blue-500"
          >
            {NOTES_FILTERS.map((option) => (
              <option key={option.value} value={option.value}>{option.label}</option>
            ))}
          </select>
        </div>

        <p className="mt-4 text-xs text-gray-500" aria-live="polite">
          {isLoading
            ? ' '
            : isSearching
              ? 'Searching...'
              : `${visible.length} of ${entries.length} ${entries.length === 1 ? 'call' : 'calls'}`}
        </p>

        {isLoading && entries.length === 0 && (
          <div className="mt-4 space-y-3" aria-busy="true">
            {[0, 1, 2, 3].map((row) => (
              <div key={row} className="skeleton h-16 w-full" />
            ))}
          </div>
        )}

        {error && (
          <div className="mt-4 rounded-xl border border-red-200 bg-red-50 p-4 text-sm text-red-800">
            The library could not be loaded. {error}
          </div>
        )}

        {!isLoading && !error && entries.length === 0 && (
          <div className="mt-10 text-center text-gray-600">
            <FileText aria-hidden="true" className="mx-auto h-10 w-10 text-gray-300" />
            <p className="mt-3 font-medium text-gray-800">No calls yet</p>
            <p className="mt-1 text-sm">Record a call and it will appear here.</p>
          </div>
        )}

        {!isLoading && !error && entries.length > 0 && visible.length === 0 && (
          <p className="mt-10 text-center text-sm text-gray-600">No calls match these filters.</p>
        )}

        <TooltipProvider delayDuration={400}>
          <ul className="mt-3 space-y-2 pb-10 fade-in-soft">
            {visible.map((entry) => {
              const match = query.trim() ? hits?.get(entry.id) : undefined;
              const details = [formatCallDate(entry.created_at), formatCallLength(entry.duration_seconds)]
                .filter(Boolean)
                .join(' · ');
              return (
                <li key={entry.id} className="group glass-tile flex items-start gap-3 rounded-2xl px-4 py-3">
                  <Tooltip>
                    <TooltipTrigger asChild>
                      <button
                        type="button"
                        onClick={() => openCall(entry)}
                        className="min-w-0 flex-1 rounded-lg text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-blue-500"
                      >
                        <span className="flex flex-wrap items-center gap-x-2 gap-y-1">
                          <span className="truncate font-medium text-gray-900">{entry.title}</span>
                          <span
                            className={`rounded-full px-2 py-0.5 text-xs font-medium ${
                              entry.has_notes ? 'bg-blue-100 text-blue-800' : 'bg-gray-200 text-gray-600'
                            }`}
                          >
                            {entry.has_notes ? 'Notes' : 'No notes'}
                          </span>
                        </span>
                        <span className="mt-0.5 block text-xs text-gray-500">{details}</span>
                        <span className="mt-1 block text-sm text-gray-600 line-clamp-2">
                          {match ? (
                            <>
                              <span className="font-medium text-gray-800">Said in the call: </span>
                              {match}
                            </>
                          ) : (
                            entry.snippet || 'Nothing was transcribed in this call.'
                          )}
                        </span>
                      </button>
                    </TooltipTrigger>
                    <TooltipContent side="bottom" align="start" className={PREVIEW_TOOLTIP_CLASS}>
                      <MeetingPreview entry={entry} />
                    </TooltipContent>
                  </Tooltip>
                  <div className="flex flex-shrink-0 items-center gap-1 pt-0.5">
                    <button
                      type="button"
                      onClick={() => void exportCall(entry)}
                      title="Copy this call to the team folder"
                      aria-label={`Export ${entry.title} to the team folder`}
                      className="rounded-lg p-2 text-gray-500 hover:bg-gray-100 hover:text-gray-900"
                    >
                      <Share className="h-4 w-4" />
                    </button>
                    <button
                      type="button"
                      onClick={() => setDeleteId(entry.id)}
                      title="Delete this call"
                      aria-label={`Delete ${entry.title}`}
                      className="rounded-lg p-2 text-gray-500 hover:bg-red-50 hover:text-red-600"
                    >
                      <Trash2 className="h-4 w-4" />
                    </button>
                  </div>
                </li>
              );
            })}
          </ul>
        </TooltipProvider>
      </div>

      <ConfirmationModal
        isOpen={deleteId !== null}
        text={`Delete "${deleteTarget?.title ?? 'this call'}"? Its transcript and notes are removed from SpOken. The audio file in your recordings folder and any copy in the team folder are not deleted.`}
        onConfirm={() => {
          const id = deleteId;
          setDeleteId(null);
          if (id) void deleteCall(id);
        }}
        onCancel={() => setDeleteId(null)}
      />
    </div>
  );
}
