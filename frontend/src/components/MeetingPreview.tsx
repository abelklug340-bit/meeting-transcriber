import { LibraryEntry, formatCallDate, formatCallLength } from '@/hooks/useMeetingLibrary';

/** The small card shown when hovering a call: when, how long, and what it was about. */
export function MeetingPreview({ entry }: { entry: LibraryEntry }) {
  const details = [
    formatCallDate(entry.created_at),
    formatCallLength(entry.duration_seconds),
    entry.has_notes ? 'Notes written' : 'No notes yet',
  ].filter(Boolean);

  return (
    <div className="max-w-xs space-y-1.5">
      <p className="text-xs font-medium text-gray-500">{details.join(' · ')}</p>
      <p className="text-sm leading-snug text-gray-800">
        {entry.snippet || 'Nothing was transcribed in this call.'}
      </p>
    </div>
  );
}

/** Tooltip styling for a preview card: frosted and light, not the default dark chip. */
export const PREVIEW_TOOLTIP_CLASS =
  'glass-float border bg-popover text-popover-foreground px-3.5 py-3 rounded-xl';
