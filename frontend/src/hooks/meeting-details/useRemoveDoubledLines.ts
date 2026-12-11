import { useCallback, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { toast } from 'sonner';
import { Transcript } from '@/types';
import { findEchoes } from '@/lib/echoFilter';

interface TranscriptPage {
  transcripts: Transcript[];
  total_count: number;
}

async function fetchAll(meetingId: string): Promise<Transcript[]> {
  const first = await invoke<TranscriptPage>('api_get_meeting_transcripts', { meetingId, limit: 1, offset: 0 });
  if (first.total_count === 0) return [];
  const all = await invoke<TranscriptPage>('api_get_meeting_transcripts', {
    meetingId,
    limit: first.total_count,
    offset: 0,
  });
  return all.transcripts;
}

/**
 * Cleans a call that was saved before echo removal existed, or recorded on
 * speakers: finds microphone lines that repeat the call audio and, once the
 * user confirms, deletes them from the saved transcript.
 */
export function useRemoveDoubledLines(meetingId: string | undefined, onDone?: () => Promise<void>) {
  const [pendingIds, setPendingIds] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);

  const check = useCallback(async () => {
    if (!meetingId) return;
    setBusy(true);
    try {
      const echoes = findEchoes(await fetchAll(meetingId));
      if (echoes.length === 0) {
        toast.info('No doubled lines found in this call');
        return;
      }
      setPendingIds(echoes.map((line) => line.id));
    } catch (error) {
      console.error('Failed to check for doubled lines:', error);
      toast.error('Could not check this call for doubled lines');
    } finally {
      setBusy(false);
    }
  }, [meetingId]);

  const confirm = useCallback(async () => {
    const ids = pendingIds;
    setPendingIds([]);
    if (!meetingId || ids.length === 0) return;
    setBusy(true);
    try {
      const removed = await invoke<number>('api_delete_transcript_lines', { meetingId, transcriptIds: ids });
      if (onDone) await onDone();
      toast.success(`Removed ${removed} doubled ${removed === 1 ? 'line' : 'lines'}`);
    } catch (error) {
      console.error('Failed to remove doubled lines:', error);
      toast.error('Could not remove the doubled lines');
    } finally {
      setBusy(false);
    }
  }, [meetingId, pendingIds, onDone]);

  const cancel = useCallback(() => setPendingIds([]), []);

  return { check, confirm, cancel, busy, pendingCount: pendingIds.length };
}
