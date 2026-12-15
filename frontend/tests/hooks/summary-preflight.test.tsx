import { afterAll, beforeEach, describe, expect, mock, test } from 'bun:test';
import { act, create } from 'react-test-renderer';
import type { SummaryProcessResponse } from '../../src/types';

// The check that runs before notes are written: each failure gets its own
// message, shown once, and nothing is sent for summarising.

const originalAnalytics = { ...await import('../../src/lib/analytics') };
const originalPreferences = { ...await import('../../src/lib/summary-language-preferences') };
const originalToast = { ...await import('sonner') };
const originalCore = { ...await import('@tauri-apps/api/core') };
afterAll(() => {
  mock.module('../../src/lib/analytics', () => originalAnalytics);
  mock.module('../../src/lib/summary-language-preferences', () => originalPreferences);
  mock.module('sonner', () => originalToast);
  mock.module('@tauri-apps/api/core', () => originalCore);
});

mock.module('next/navigation', () => ({ usePathname: () => '/meeting-details', useRouter: () => ({}) }));
mock.module('../../src/contexts/RecordingStateContext', () => ({ useRecordingState: () => ({ isRecording: false }) }));
const toastError = mock((_message: string, _options?: Record<string, unknown>) => {});
const quiet = mock(() => {});
mock.module('sonner', () => ({ toast: { info: quiet, error: toastError, success: quiet, warning: quiet } }));
mock.module('../../src/lib/analytics', () => ({ default: {
  trackBackendConnection() {}, trackSummaryGenerationStarted: async () => {},
  trackSummaryGenerationCompleted: async () => {},
} }));
mock.module('../../src/lib/summary-language-preferences', () => ({
  readCachedDetectedSummaryLanguage: async () => null,
  detectAndCacheSummaryLanguage: async () => ({ language: 'en' }),
  readMeetingSummaryLanguage: async () => ({ language: 'en', storage: 'metadata' }),
}));

let ollama: () => Promise<unknown[]>;
let builtinReady: () => Promise<boolean>;
const invoke = mock(async (command: string): Promise<unknown> => {
  if (command === 'api_get_meetings') return [];
  if (command === 'doodle_sync') return null;
  if (command === 'api_get_meeting_transcripts') return { transcripts: [{ text: 'Hello', timestamp: '00:00' }], total_count: 1 };
  if (command === 'get_ollama_models') return ollama();
  if (command === 'builtin_ai_is_model_ready') return builtinReady();
  if (command === 'api_process_transcript') return { process_id: 'attempt' };
  if (command === 'api_get_summary') return { meeting_id: 'm', status: 'pending', start: 'attempt', end: null, data: null, error: null, meetingName: 'M' };
  throw new Error(`Unexpected command: ${command}`);
});
mock.module('@tauri-apps/api/core', () => ({ invoke }));
// Bun shares module mocks across test files, so the hook may already hold the
// real Tauri module from an earlier file. That module calls this, so point it
// at the same stand-in.
const originalWindow = Object.getOwnPropertyDescriptor(globalThis, 'window');
Object.defineProperty(globalThis, 'window', {
  configurable: true,
  value: { __TAURI_INTERNALS__: { invoke: (command: string) => invoke(command) } },
});
afterAll(() => {
  if (originalWindow) Object.defineProperty(globalThis, 'window', originalWindow);
  else Reflect.deleteProperty(globalThis, 'window');
});

const { SidebarProvider } = await import('../../src/components/Sidebar/SidebarProvider');
const { useSummaryGeneration } = await import('../../src/hooks/meeting-details/useSummaryGeneration');

let state: ReturnType<typeof useSummaryGeneration>;
const openSettings = mock(() => {});
function Notes({ provider, model }: { provider: string; model: string }) {
  state = useSummaryGeneration({
    meeting: { id: 'meeting-a', created_at: '2026-12-15T00:00:00Z' },
    transcripts: [], modelConfig: { provider: provider as 'ollama' | 'builtin-ai', model, whisperModel: 'base' },
    isModelConfigLoading: false, selectedTemplate: 'sales_call',
    setAiSummary: () => {}, updateMeetingTitle: () => {},
    initialSummary: null as unknown as SummaryProcessResponse,
    onOpenModelSettings: openSettings,
  });
  return null;
}
async function generate(provider: string, model: string, times = 1) {
  let renderer!: ReturnType<typeof create>;
  await act(async () => {
    renderer = create(<SidebarProvider><Notes provider={provider} model={model} /></SidebarProvider>);
  });
  for (let i = 0; i < times; i++) await act(async () => { await state.handleGenerateSummary(''); });
  await act(async () => renderer.unmount());
}
const sentForNotes = () => invoke.mock.calls.filter(([command]) => command === 'api_process_transcript').length;

const originalDocument = Object.getOwnPropertyDescriptor(globalThis, 'document');
afterAll(() => {
  if (originalDocument) Object.defineProperty(globalThis, 'document', originalDocument);
  else Reflect.deleteProperty(globalThis, 'document');
});
beforeEach(() => {
  Object.defineProperty(globalThis, 'document', {
    configurable: true,
    value: Object.assign(new EventTarget(), { visibilityState: 'visible' }),
  });
  toastError.mockClear(); invoke.mockClear(); openSettings.mockClear();
  ollama = async () => [{ name: 'gemma3:1b' }];
  builtinReady = async () => true;
});

describe('notes model check', () => {
  test('Ollama not running says so, offers Notes settings, and sends nothing', async () => {
    ollama = async () => { throw new Error('error sending request: connection refused'); };
    await generate('ollama', 'gemma3:1b');
    expect(toastError).toHaveBeenCalledTimes(1);
    const [message, options] = toastError.mock.calls[0];
    expect(message).toContain("Ollama isn't running on this computer");
    expect(message).toContain('Built-in');
    expect(options?.id).toBe('notes-preflight');
    const action = options?.action as { label: string; onClick: () => void };
    expect(action.label).toBe('Open Notes settings');
    action.onClick();
    expect(openSettings).toHaveBeenCalledTimes(1);
    expect(state.summaryStatus).toBe('error');
    expect(sentForNotes()).toBe(0);
  });

  test('a built-in model that cannot start gives the reason', async () => {
    builtinReady = async () => { throw new Error('Failed to initialize model manager: disk full'); };
    await generate('builtin-ai', 'qwen3.5:2b');
    const [message] = toastError.mock.calls[0];
    expect(message).toContain("the built-in notes model couldn't start");
    expect(message).toContain('disk full');
    expect(sentForNotes()).toBe(0);
  });

  test('a built-in model not downloaded yet says to download it', async () => {
    builtinReady = async () => false;
    await generate('builtin-ai', 'qwen3.5:2b');
    expect(toastError.mock.calls[0][0]).toContain("isn't downloaded yet");
    expect(sentForNotes()).toBe(0);
  });

  test('the same failure twice reuses one message instead of stacking', async () => {
    ollama = async () => { throw new Error('connection refused'); };
    await generate('ollama', 'gemma3:1b', 2);
    expect(toastError).toHaveBeenCalledTimes(2);
    const ids = new Set(toastError.mock.calls.map(([, options]) => options?.id));
    expect([...ids]).toEqual(['notes-preflight']);
  });

  test('a working Ollama goes on to write notes', async () => {
    await generate('ollama', 'gemma3:1b');
    expect(toastError).not.toHaveBeenCalled();
    expect(sentForNotes()).toBe(1);
  });
});
