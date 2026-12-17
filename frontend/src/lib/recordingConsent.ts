import { invoke } from '@tauri-apps/api/core';
import { playRecordingStartChime } from '@/lib/inputSettings';

export const RECORDING_CONSENT_DECLINED = 'RECORDING_CONSENT_DECLINED';

export function isRecordingConsentDeclined(error: unknown): boolean {
  const message = error instanceof Error ? error.message : String(error);
  return message.includes(RECORDING_CONSENT_DECLINED);
}

export async function requestRecordingConsent(meetingName: string): Promise<string> {
  const approval = await invoke<string>('confirm_recording_consent', { meetingName });
  await playRecordingStartChime();
  return approval;
}
