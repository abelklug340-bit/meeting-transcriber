import { invoke } from '@tauri-apps/api/core';
import { load } from '@tauri-apps/plugin-store';

// Where finished calls are copied so the rest of the team can see them.
// Stored on this computer only.

const SETTINGS_FILE = 'team-folder.json';

export interface TeamFolderSettings {
  teamFolder: string;
  agentName: string;
  /** Also copy dictation reports the person saves into the team folder. Off unless turned on. */
  shareReports: boolean;
  includeTranscript: boolean;
}

export interface ExportResult {
  notes_file: string;
  log_file: string;
  had_notes: boolean;
}

export async function getTeamFolderSettings(): Promise<TeamFolderSettings> {
  const store = await load(SETTINGS_FILE, { autoSave: false, defaults: {} });
  return {
    teamFolder: ((await store.get<string>('teamFolder')) ?? '').trim(),
    agentName: ((await store.get<string>('agentName')) ?? '').trim(),
    shareReports: (await store.get<boolean>('shareReports')) === true,
    includeTranscript: (await store.get<boolean>('includeTranscript')) === true,
  };
}

/**
 * Where a dictation report should also be copied, or null when the person has
 * not switched that on or has no team folder.
 */
export async function reportSharing(): Promise<{ teamFolder: string; agentName: string } | null> {
  const settings = await getTeamFolderSettings();
  if (!settings.shareReports || !settings.teamFolder) return null;
  return { teamFolder: settings.teamFolder, agentName: settings.agentName };
}

export async function saveTeamFolderSettings(settings: TeamFolderSettings): Promise<void> {
  const store = await load(SETTINGS_FILE, { autoSave: false, defaults: {} });
  await store.set('teamFolder', settings.teamFolder.trim());
  await store.set('agentName', settings.agentName.trim());
  await store.set('shareReports', settings.shareReports === true);
  await store.set('includeTranscript', settings.includeTranscript === true);
  await store.save();
}

export function previewTeamDirectory(teamFolder: string, agentName: string): Promise<string> {
  return invoke<string>('preview_team_directory', { teamFolder, agentName });
}

export async function chooseTeamFolder(): Promise<string | null> {
  return (await invoke<string | null>('select_team_folder')) ?? null;
}

type Destination = Pick<TeamFolderSettings, 'teamFolder' | 'agentName' | 'includeTranscript'>;
let recordingDestination: Destination | null = null;

export async function startWithTeamChoice(start: () => Promise<void>): Promise<void> {
  const choice = await getTeamFolderSettings().catch(() => null);
  await start();
  recordingDestination = choice?.teamFolder ? choice : null;
}

/** Capture the stopped call's choice before waiting for transcription or SQLite. */
export function takeRecordingShare() {
  const choice = recordingDestination;
  recordingDestination = null;
  return async (meetingId: string) => {
    if (choice) await exportMeetingToTeamFolder(meetingId, 'finished', choice);
  };
}

export async function exportMeetingToTeamFolder(
  meetingId: string, mode: 'manual' | 'refresh' | 'finished' = 'manual', recorded?: Destination
): Promise<ExportResult | null> {
  const settings = await getTeamFolderSettings();
  if (!settings.teamFolder) return null;
  const store = await load('meeting-sharing.json', { autoSave: false, defaults: {} });
  const choice = mode === 'manual' ? settings : recorded ?? await store.get<Destination>(meetingId);
  if (!choice || choice.teamFolder !== settings.teamFolder || choice.agentName !== settings.agentName) return null;
  const destination = { teamFolder: choice.teamFolder, agentName: choice.agentName,
    includeTranscript: choice.includeTranscript === true && settings.includeTranscript };
  if (mode !== 'refresh') {
    await store.set(meetingId, destination);
    await store.save();
  }
  return invoke<ExportResult>('export_meeting', { meetingId, ...destination });
}
