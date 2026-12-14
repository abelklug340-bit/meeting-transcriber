'use client';

import { useCallback, useEffect, useRef, useState } from 'react';
import { listen } from '@tauri-apps/api/event';
import { ArrowRight, BookA, Briefcase, Check, Lock, Mic, ShieldCheck, Users } from 'lucide-react';
import { getInputState, InputState, openInputPermissionSettings, saveInputSettings } from '@/lib/inputSettings';
import {
  getProfile,
  INSURANCE_VOCABULARY,
  markTryItDone,
  mergeVocabulary,
  Profile,
  PROFILES,
  setProfile,
  tryItDone,
} from '@/lib/profile';

type Step = 'profile' | 'dictate' | 'done';

const PROFILE_ICONS: Record<Profile, typeof ShieldCheck> = {
  insurance: ShieldCheck,
  sales: Briefcase,
  general: Users,
};

const NEXT_STEPS = [
  { icon: Mic, title: 'Record a call', detail: 'Press the red microphone. Notes write themselves when you stop.' },
  { icon: BookA, title: 'Teach it your words', detail: 'Names and companies go in Settings, Dictation, Your words.' },
  { icon: Lock, title: 'It all stays here', detail: 'Speech is recognised on this computer. Nothing is uploaded.' },
];

/** The SpOken mark: a ring with a sound wave inside. */
function Mark({ size }: { size: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 32 32" aria-hidden="true">
      <defs>
        <linearGradient id="first-run-ring" x1="0" y1="0" x2="1" y2="1">
          <stop offset="0" stopColor="#60a5fa" />
          <stop offset="1" stopColor="#a78bfa" />
        </linearGradient>
      </defs>
      <circle cx="16" cy="16" r="11.5" fill="none" stroke="url(#first-run-ring)" strokeWidth="3.4" />
      <path d="M11.5 15v2M16 12.5v7M20.5 14.5v3" stroke="#4f46e5" strokeWidth="2.2" strokeLinecap="round" />
    </svg>
  );
}

/** A keyboard key that sinks while it is held. */
function Keycap({ label, held }: { label: string; held: boolean }) {
  return (
    <span
      className={`inline-flex items-center justify-center min-w-[7rem] px-6 py-4 rounded-2xl text-lg font-semibold text-gray-900 bg-gradient-to-b from-white to-gray-100 border border-gray-300 transition-all duration-100 ${
        held
          ? 'translate-y-1 shadow-[0_1px_0_#9ca3af,0_0_0_6px_rgba(99,102,241,0.25)] border-indigo-400'
          : 'shadow-[0_5px_0_#9ca3af,0_12px_24px_rgba(30,30,80,0.18)]'
      }`}
    >
      {label}
    </span>
  );
}

/** Bars that dance while the key is held. Decorative: the real level shows in the capsule. */
function Wave({ active }: { active: boolean }) {
  return (
    <span className="flex items-center justify-center gap-1.5 h-10" aria-hidden="true">
      {[0, 1, 2, 3, 4, 5, 6].map((n) => (
        <span
          key={n}
          className={`w-1.5 rounded-full bg-gradient-to-b from-sky-400 to-violet-500 ${active ? 'animate-pulse' : ''}`}
          style={{
            height: active ? `${14 + ((n * 7) % 5) * 6}px` : '6px',
            opacity: active ? 1 : 0.35,
            animationDelay: `${n * 90}ms`,
            animationDuration: '700ms',
            transition: 'height 160ms ease, opacity 160ms ease',
          }}
        />
      ))}
    </span>
  );
}

/**
 * Shown once after setup, full screen: pick what SpOken is for, dictate one
 * sentence, and see what to do next. The point is a first result within a
 * couple of minutes of installing.
 */
export function FirstRunTryIt() {
  const [open, setOpen] = useState(false);
  const [step, setStep] = useState<Step>('profile');
  const [input, setInput] = useState<InputState | null>(null);
  const [text, setText] = useState('');
  const [inserted, setInserted] = useState(false);
  const [held, setHeld] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const box = useRef<HTMLTextAreaElement>(null);

  useEffect(() => {
    if (tryItDone()) return;
    if (getProfile()) setStep('dictate');
    setOpen(true);
  }, []);

  // Keep the key name and the Mac permission state current while this is up.
  useEffect(() => {
    if (!open) return;
    let active = true;
    const refresh = () =>
      getInputState()
        .then((state) => active && setInput(state))
        .catch(() => undefined);
    refresh();
    const timer = setInterval(refresh, 1500);
    return () => {
      active = false;
      clearInterval(timer);
    };
  }, [open]);

  // The keycap sinks while a non-typing key (Ctrl, Alt, a function key) is down.
  useEffect(() => {
    if (!open || step !== 'dictate') return;
    const down = (event: KeyboardEvent) => event.key.length > 1 && event.key !== 'Tab' && setHeld(true);
    const up = () => setHeld(false);
    window.addEventListener('keydown', down);
    window.addEventListener('keyup', up);
    window.addEventListener('blur', up);
    return () => {
      window.removeEventListener('keydown', down);
      window.removeEventListener('keyup', up);
      window.removeEventListener('blur', up);
    };
  }, [open, step]);

  const close = useCallback(() => {
    markTryItDone();
    setOpen(false);
  }, []);

  const chooseProfile = useCallback(async (profile: Profile) => {
    setProfile(profile);
    setStep('dictate');
    try {
      let state = await getInputState();
      let settings = { ...state.settings, dictationEnabled: true };
      if (profile === 'insurance') {
        settings = { ...settings, vocabulary: mergeVocabulary(settings.vocabulary, INSURANCE_VOCABULARY) };
      }
      state = await saveInputSettings(settings);
      setInput(state);
    } catch (cause) {
      setError(typeof cause === 'string' ? cause : 'Could not turn dictation on. Try it in Settings, Dictation.');
    }
  }, []);

  const turnOn = useCallback(async () => {
    setError(null);
    try {
      const state = await getInputState();
      setInput(await saveInputSettings({ ...state.settings, dictationEnabled: true }));
    } catch (cause) {
      setError(typeof cause === 'string' ? cause : 'Could not turn dictation on. Try it in Settings, Dictation.');
    }
  }, []);

  const chooseKey = async (keys: number[]) => {
    try {
      const state = await getInputState();
      setInput(await saveInputSettings({ ...state.settings, dictationKeys: keys }));
      box.current?.focus();
    } catch (cause) {
      setError(typeof cause === 'string' ? cause : 'Could not change the key. Try it in Settings, Dictation.');
    }
  };

  if (!open) return null;

  const dictationOn = input?.settings.dictationEnabled ?? false;
  const keyName = input?.dictationKeyName || 'your key';
  const hasKey = (input?.settings.dictationKeys.length ?? 0) > 0;
  const needsPermission = input?.platform === 'macos' && !input.permissionGranted;
  useEffect(() => {
    if (!open || step !== 'dictate') return;
    let active = true;
    const subscription = listen('dictation-inserted', () => {
      if (active && document.hasFocus() && document.activeElement === box.current) setInserted(true);
    });
    return () => { active = false; void subscription.then(unlisten => unlisten()).catch(() => {}); };
  }, [open, step]);
  const worked = inserted && text.trim().length > 0;
  const stepIndex = step === 'profile' ? 0 : step === 'dictate' ? 1 : 2;

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label="Getting started"
      className="fixed inset-0 z-50 flex flex-col items-center overflow-y-auto bg-gradient-to-br from-sky-100 via-indigo-50 to-violet-200"
    >
      {/* Soft colour blooms behind the glass card */}
      <div className="pointer-events-none absolute -top-24 -left-24 w-96 h-96 rounded-full bg-sky-300/40 blur-3xl" />
      <div className="pointer-events-none absolute -bottom-32 -right-24 w-[28rem] h-[28rem] rounded-full bg-violet-400/30 blur-3xl" />

      <div className="relative w-full max-w-2xl flex items-center justify-between px-6 pt-6">
        <div className="flex items-center gap-2 text-gray-900 font-semibold tracking-tight">
          <Mark size={26} />
          SpOken
        </div>
        {step !== 'done' && (
          <button onClick={close} className="text-sm text-gray-500 hover:text-gray-800 transition-colors">
            Skip for now
          </button>
        )}
      </div>

      <div className="relative w-full max-w-2xl px-6 my-auto py-8">
        <div className="rounded-3xl border border-white/70 bg-white/60 backdrop-blur-2xl shadow-[0_30px_80px_rgba(40,40,110,0.18)] px-10 py-10">
          <div className="flex justify-center gap-2 mb-8" aria-hidden="true">
            {[0, 1, 2].map((n) => (
              <span
                key={n}
                className={`h-1.5 rounded-full transition-all duration-300 ${
                  n === stepIndex ? 'w-8 bg-indigo-500' : n < stepIndex ? 'w-3 bg-indigo-300' : 'w-3 bg-gray-300'
                }`}
              />
            ))}
          </div>

          {step === 'profile' && (
            <div className="animate-in fade-in slide-in-from-bottom-2 duration-300">
              <h2 className="text-3xl font-semibold tracking-tight text-gray-900 text-center">
                What will you use SpOken for?
              </h2>
              <p className="mt-2 text-center text-gray-600">
                It shapes the notes you get after a call. You can change it any time.
              </p>
              <div className="mt-8 space-y-3">
                {PROFILES.map((profile) => {
                  const Icon = PROFILE_ICONS[profile.id];
                  return (
                    <button
                      key={profile.id}
                      onClick={() => void chooseProfile(profile.id)}
                      className="group w-full flex items-center gap-4 text-left px-5 py-4 rounded-2xl border border-white bg-white/70 hover:bg-white hover:border-indigo-300 hover:shadow-[0_10px_30px_rgba(79,70,229,0.15)] hover:-translate-y-0.5 transition-all duration-150"
                    >
                      <span className="flex-none w-11 h-11 rounded-xl bg-gradient-to-br from-sky-100 to-violet-100 flex items-center justify-center text-indigo-600">
                        <Icon className="w-5 h-5" />
                      </span>
                      <span className="flex-1">
                        <span className="block font-semibold text-gray-900">{profile.title}</span>
                        <span className="block text-sm text-gray-600">{profile.detail}</span>
                      </span>
                      <ArrowRight className="w-4 h-4 text-gray-300 group-hover:text-indigo-500 group-hover:translate-x-0.5 transition-all" />
                    </button>
                  );
                })}
              </div>
            </div>
          )}

          {step === 'dictate' && (
            <div className="animate-in fade-in slide-in-from-bottom-2 duration-300 text-center">
              <h2 className="text-3xl font-semibold tracking-tight text-gray-900">
                {worked ? 'That was it.' : 'Say your first sentence'}
              </h2>
              <p className="mt-2 text-gray-600">
                {worked
                  ? 'It works the same way in every app: email, your CRM, a chat box.'
                  : 'Hold the key, talk, let go. Your words are typed wherever the cursor is.'}
              </p>

              {!dictationOn ? (
                <div className="mt-8">
                  <button
                    onClick={() => void turnOn()}
                    className="px-6 py-3 rounded-xl text-white font-medium bg-gradient-to-r from-blue-500 to-violet-500 hover:brightness-110 shadow-[0_10px_25px_rgba(79,70,229,0.3)] transition"
                  >
                    Turn dictation on
                  </button>
                </div>
              ) : needsPermission ? (
                <div className="mt-8 space-y-3 text-gray-700">
                  <p>
                    macOS asks for your permission before SpOken can see the dictation key. Allow SpOken under
                    Accessibility; this screen carries on by itself.
                  </p>
                  <button
                    onClick={() => void openInputPermissionSettings()}
                    className="px-5 py-2.5 rounded-xl border border-gray-300 bg-white hover:bg-gray-50 font-medium transition"
                  >
                    Open Accessibility settings
                  </button>
                </div>
              ) : !hasKey ? (
                <p className="mt-8 text-gray-700">
                  No dictation key is set on this computer yet. Pick one in Settings, Dictation, then dictate anywhere.
                </p>
              ) : (
                <>
                  <div className="mt-8 flex flex-col items-center gap-4">
                    {worked ? (
                      <span className="w-14 h-14 rounded-full bg-emerald-100 text-emerald-600 flex items-center justify-center animate-in zoom-in duration-300">
                        <Check className="w-7 h-7" />
                      </span>
                    ) : (
                      <>
                        <Keycap label={keyName} held={held} />
                        <Wave active={held} />
                        {(input?.keyPresets?.length ?? 0) > 1 && (
                          <div className="flex flex-wrap items-center justify-center gap-2">
                            <span className="text-xs text-gray-500">Use a different key:</span>
                            {input?.keyPresets
                              .filter((preset) => preset.name !== keyName)
                              .slice(0, 3)
                              .map((preset) => (
                                <button
                                  key={preset.name}
                                  onClick={() => void chooseKey(preset.keys)}
                                  className="px-2.5 py-1 text-xs rounded-lg border border-white bg-white/70 text-gray-700 hover:bg-white hover:border-indigo-300 transition"
                                >
                                  {preset.name}
                                </button>
                              ))}
                          </div>
                        )}
                      </>
                    )}
                  </div>
                  <textarea
                    ref={box}
                    autoFocus
                    aria-label="Dictation test"
                    value={text}
                    onChange={(event) => setText(event.target.value)}
                    onBlur={() => !worked && box.current?.focus()}
                    rows={2}
                    placeholder={held ? 'Listening…' : `Hold ${keyName} and speak`}
                    className="mt-4 w-full resize-none bg-transparent text-center text-xl leading-relaxed text-gray-900 placeholder:text-gray-400 outline-none border-0 focus:ring-0"
                  />
                  {!worked && (
                    <p className="text-xs text-gray-500">
                      Nothing appearing? The speech model may still be downloading. Give it a minute and try again.
                    </p>
                  )}
                </>
              )}
              {error && <p className="mt-4 text-sm text-red-600">{error}</p>}

              {worked && (
                <button
                  onClick={() => setStep('done')}
                  className="mt-6 inline-flex items-center gap-2 px-6 py-3 rounded-xl text-white font-medium bg-gradient-to-r from-blue-500 to-violet-500 hover:brightness-110 shadow-[0_10px_25px_rgba(79,70,229,0.3)] transition"
                >
                  Continue
                  <ArrowRight className="w-4 h-4" />
                </button>
              )}
            </div>
          )}

          {step === 'done' && (
            <div className="animate-in fade-in slide-in-from-bottom-2 duration-300">
              <h2 className="text-3xl font-semibold tracking-tight text-gray-900 text-center">You are set up</h2>
              <p className="mt-2 text-center text-gray-600">Three things worth knowing before you start.</p>
              <div className="mt-8 space-y-3">
                {NEXT_STEPS.map(({ icon: Icon, title, detail }) => (
                  <div key={title} className="flex items-center gap-4 px-5 py-4 rounded-2xl border border-white bg-white/70">
                    <span className="flex-none w-11 h-11 rounded-xl bg-gradient-to-br from-sky-100 to-violet-100 flex items-center justify-center text-indigo-600">
                      <Icon className="w-5 h-5" />
                    </span>
                    <span>
                      <span className="block font-semibold text-gray-900">{title}</span>
                      <span className="block text-sm text-gray-600">{detail}</span>
                    </span>
                  </div>
                ))}
              </div>
              <div className="mt-8 text-center">
                <button
                  onClick={close}
                  className="px-8 py-3 rounded-xl text-white font-medium bg-gradient-to-r from-blue-500 to-violet-500 hover:brightness-110 shadow-[0_10px_25px_rgba(79,70,229,0.3)] transition"
                >
                  Start using SpOken
                </button>
              </div>
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
