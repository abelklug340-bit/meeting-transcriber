/**
 * Recording consent gate.
 *
 * Every recording start goes through `requestRecordingConsent`, which shows a
 * dialog asking the user to confirm that everyone on the call has been told it
 * is being recorded. The answer is logged locally. If no dialog is mounted the
 * request is refused, so a recording can never start without the question
 * being asked.
 */
import { load } from '@tauri-apps/plugin-store';
import { playRecordingStartChime } from '@/lib/inputSettings';

export const RECORDING_CONSENT_DECLINED = 'RECORDING_CONSENT_DECLINED';

export const DEFAULT_RECORDING_NOTICE =
  "Quick heads-up: I'm recording this call so I can take accurate notes. Let me know if you'd rather I didn't.";

export interface ConsentLogEntry {
  meetingName: string;
  confirmedAt: string; // ISO timestamp
  notice: string;
}

type ConsentHandler = (meetingName: string) => Promise<boolean>;

const CONSENT_LOG_FILE = 'recording-consent-log.json';
const MAX_LOG_ENTRIES = 5000;

let handler: ConsentHandler | null = null;

/** Called by the dialog component to register (or clear) itself. */
export function setRecordingConsentHandler(next: ConsentHandler | null): void {
  handler = next;
}

export function isRecordingConsentDeclined(error: unknown): boolean {
  const message = error instanceof Error ? error.message : String(error);
  return message.includes(RECORDING_CONSENT_DECLINED);
}

/** Append one confirmation to the newest-last log, dropping the oldest past the cap. */
export function appendConsentEntry(log: ConsentLogEntry[], entry: ConsentLogEntry): ConsentLogEntry[] {
  return [...log, entry].slice(-MAX_LOG_ENTRIES);
}

async function logConsent(entry: ConsentLogEntry): Promise<void> {
  const store = await load(CONSENT_LOG_FILE, { autoSave: false, defaults: { entries: [] } });
  const existing = (await store.get<ConsentLogEntry[]>('entries')) ?? [];
  await store.set('entries', appendConsentEntry(existing, entry));
  await store.save();
}

/**
 * Ask the user to confirm consent for this recording.
 * Resolves true only when they confirm; throws nothing.
 */
export async function requestRecordingConsent(meetingName: string): Promise<boolean> {
  if (!handler) {
    console.error('Recording consent dialog is not mounted; refusing to start recording');
    return false;
  }
  const confirmed = await handler(meetingName);
  if (!confirmed) return false;
  try {
    await logConsent({
      meetingName,
      confirmedAt: new Date().toISOString(),
      notice: DEFAULT_RECORDING_NOTICE,
    });
  } catch (error) {
    // A failed log write must not silently pass as consent recorded.
    console.error('Failed to write recording consent log:', error);
    return false;
  }
  // Played before capture starts, so the chime is never part of the recording.
  await playRecordingStartChime();
  return true;
}
