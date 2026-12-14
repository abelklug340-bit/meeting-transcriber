/**
 * Key bindings, dictation, chimes and call detection. The settings live on the
 * Rust side (the key listener needs them before any window exists); this file
 * is the typed wrapper around those commands.
 */
import { invoke } from '@tauri-apps/api/core';
import { listen, UnlistenFn } from '@tauri-apps/api/event';

export interface InputSettings {
  dictationEnabled: boolean;
  dictationKeys: number[];
  dictationMode: 'hold' | 'toggle';
  dictationTidy: boolean;
  dictationEditCommands?: boolean;
  dictationPolish: boolean;
  dictationPunctuation: boolean;
  dictationSpokenPunctuation: boolean;
  dictationStyle: 'standard' | 'professional' | 'casual' | 'very-casual';
  dictationHistory: boolean;
  dictationKeepAudio: boolean;
  vocabulary: string[];
  recordKeys: number[];
  chimes: boolean;
  chimeStyle: number;
  chimeRevision?: number;
  callDetect: boolean;
  overlayPosition: 'right' | 'left' | 'bottom';
  overlayIdle: boolean;
  liveOverlay: boolean;
  livePrivate: boolean;
  ignoredApps: string[];
}

export interface InputState {
  settings: InputSettings;
  dictationKeyName: string;
  recordKeyName: string;
  listener: 'running' | 'needs_permission' | 'idle' | 'unsupported' | 'failed';
  listenerError: string | null;
  permissionGranted: boolean;
  platform: 'windows' | 'macos' | 'other';
  callDetectNamesApps: boolean;
  chimeStyles: [number, string][];
  keyPresets: KeyPreset[];
}

export interface KeyPreset {
  name: string;
  keys: number[];
}

export interface CapturedKey {
  keys: number[];
  name: string;
  refused: string | null;
  warning: string | null;
}

export const getInputState = () => invoke<InputState>('input_get_state');

export const saveInputSettings = (settings: InputSettings) =>
  invoke<InputState>('input_set_settings', { settings });

export const beginKeyCapture = () => invoke<InputState>('input_begin_capture');

export const cancelKeyCapture = () => invoke<void>('input_cancel_capture');

export const onKeyCaptured = (handler: (captured: CapturedKey) => void): Promise<UnlistenFn> =>
  listen<CapturedKey>('input-key-captured', (event) => handler(event.payload));

/** The keys chosen so far while a binding is being set, e.g. "Ctrl + Space". */
export const onKeyCapturing = (handler: (name: string) => void): Promise<UnlistenFn> =>
  listen<string>('input-key-capturing', (event) => handler(event.payload));

export const previewChime = (style: number, start: boolean) =>
  invoke<void>('input_play_chime', { style, start });

/** Opens the live meeting window (transcript, questions) whether or not a call is being recorded. */
export const showLiveWindow = () => invoke<void>('live_show');

/** Shows the dictation capsule for a moment at its current position. */
export const previewOverlay = () => invoke<void>('input_preview_overlay');

/** The chime before a call recording starts; silent when sounds are off. */
export async function playRecordingStartChime(): Promise<void> {
  try {
    await invoke<void>('input_play_chime', { start: true, onlyIfEnabled: true });
  } catch (error) {
    console.warn('Could not play the start chime:', error);
  }
}

export const openInputPermissionSettings = () => invoke<void>('input_open_permission_settings');
