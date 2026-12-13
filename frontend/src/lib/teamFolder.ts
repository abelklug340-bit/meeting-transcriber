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
  await store.save();
}

export async function chooseTeamFolder(): Promise<string | null> {
  return (await invoke<string | null>('select_team_folder')) ?? null;
}

/**
 * Copy one call's notes and transcript into the team folder and update the
 * agent's call log. Returns null without doing anything when no team folder
 * has been chosen. Throws with a readable message if the folder can't be written.
 */
export async function exportMeetingToTeamFolder(meetingId: string): Promise<ExportResult | null> {
  const settings = await getTeamFolderSettings();
  if (!settings.teamFolder) return null;
  return invoke<ExportResult>('export_meeting', {
    meetingId,
    teamFolder: settings.teamFolder,
    agentName: settings.agentName,
  });
}
