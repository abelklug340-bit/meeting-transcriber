"use client"

import { DictationHistory } from "@/components/DictationHistory"
import { useCallback, useEffect, useRef, useState } from "react"
import { Keyboard, Play, X } from "lucide-react"
import { toast } from "sonner"
import { Switch } from "./ui/switch"
import {
  beginKeyCapture,
  cancelKeyCapture,
  CapturedKey,
  KeyPreset,
  getInputState,
  InputSettings,
  InputState,
  onKeyCaptured,
  onKeyCapturing,
  openInputPermissionSettings,
  previewChime,
  previewOverlay,
  showLiveWindow,
  saveInputSettings,
} from "@/lib/inputSettings"
import { INSURANCE_VOCABULARY, mergeVocabulary } from "@/lib/profile"

type Target = "dictation" | "record"

const buttonClass =
  "px-3 py-2 text-sm border border-gray-300 rounded-md hover:bg-gray-100 transition-colors disabled:opacity-50"

function KeyRow({
  label,
  help,
  keyName,
  capturing,
  pressed,
  silent,
  problem,
  presets,
  currentKeys,
  onPick,
  disabled,
  onChange,
  onClear,
  onCancel,
}: {
  label: string
  help: string
  keyName: string
  capturing: boolean
  pressed: string
  /** Capture is on but no key has been heard for a while. */
  silent: boolean
  /** Why the last attempt was not saved. */
  problem: string
  presets: KeyPreset[]
  currentKeys: number[]
  onPick: (keys: number[]) => void
  disabled: boolean
  onChange: () => void
  onClear?: () => void
  onCancel: () => void
}) {
  return (
    <div className="p-4 border rounded-lg bg-gray-50">
      <div className="font-medium">{label}</div>
      <p className="text-sm text-gray-600 mt-1 mb-3">{help}</p>
      {capturing ? (
        <div className="flex flex-wrap items-center gap-3">
          <span
            className={`px-3 py-2 text-sm rounded-md border border-blue-400 bg-white text-blue-700 font-medium ${
              pressed ? "" : "animate-pulse"
            }`}
          >
            {pressed ? `${pressed} + …` : "Press one key, or up to four together or one after another"}
          </span>
          {pressed && <span className="text-sm text-gray-600">Let go to save it</span>}
          <button className={buttonClass} onClick={onCancel}>
            Cancel
          </button>
        </div>
      ) : (
        <div className="flex flex-wrap items-center gap-2">
          <span className="inline-flex items-center gap-2 px-3 py-2 text-sm rounded-md border border-gray-300 bg-white font-medium min-w-[7rem]">
            <Keyboard className="w-4 h-4 text-gray-500" />
            {keyName || "Not set"}
          </span>
          <button className={buttonClass} onClick={onChange} disabled={disabled}>
            {keyName ? "Change" : "Set key"}
          </button>
          {onClear && keyName && (
            <button className={buttonClass} onClick={onClear} disabled={disabled}>
              Clear
            </button>
          )}
        </div>
      )}
      {capturing && silent && !pressed && (
        <p className="mt-3 text-sm text-amber-800">
          SpOken isn't hearing your keyboard. Use a quick pick below, or restart SpOken and try again.
        </p>
      )}
      {problem && !capturing && <p className="mt-3 text-sm text-red-700">Not saved: {problem}</p>}
      {presets.length > 0 && (
        <div className="mt-3 flex flex-wrap items-center gap-2">
          <span className="text-sm text-gray-600">Quick picks:</span>
          {presets.map((preset) => {
            const selected = preset.keys.length === currentKeys.length && preset.keys.every((k) => currentKeys.includes(k))
            return (
              <button
                key={preset.name}
                className={`${buttonClass} ${selected ? "border-blue-500 text-blue-700 font-medium" : ""}`}
                aria-pressed={selected}
                onClick={() => onPick(preset.keys)}
              >
                {preset.name}
              </button>
            )
          })}
        </div>
      )}
    </div>
  )
}

function VocabularyEditor({
  lines,
  disabled,
  onSave,
}: {
  lines: string[]
  disabled: boolean
  onSave: (lines: string[]) => void
}) {
  const saved = lines.join("\n")
  const [draft, setDraft] = useState(saved)
  useEffect(() => setDraft(saved), [saved])
  const cleaned = draft.split("\n").map((line) => line.trim()).filter(Boolean)
  const changed = cleaned.join("\n") !== saved

  return (
    <div>
      <div className="font-medium text-gray-900">Your words</div>
      <p className="text-sm text-gray-600">
        Names, companies and terms SpOken should get right, in dictation and in call transcripts. One per line. Write{" "}
        <code className="px-1 rounded bg-gray-100">Etna =&gt; Aetna</code> to fix a word that is heard wrong, or just{" "}
        <code className="px-1 rounded bg-gray-100">UnitedHealthcare</code> to fix its spelling and capitals.
      </p>
      <textarea
        aria-label="Your words"
        value={draft}
        disabled={disabled}
        onChange={(event) => setDraft(event.target.value)}
        rows={Math.min(10, Math.max(4, cleaned.length + 1))}
        spellCheck={false}
        placeholder={"Etna => Aetna\nUnitedHealthcare\nDana Okafor"}
        className="mt-2 w-full px-3 py-2 text-sm font-mono border border-gray-300 rounded-md bg-white"
      />
      <div className="flex flex-wrap items-center gap-2 mt-2">
        <button className={buttonClass} disabled={disabled || !changed} onClick={() => onSave(cleaned)}>
          Save words
        </button>
        <button
          className={buttonClass}
          disabled={disabled}
          onClick={() => setDraft(mergeVocabulary(cleaned, INSURANCE_VOCABULARY).join("\n"))}
        >
          Add insurance carriers and terms
        </button>
        <span className="text-xs text-gray-500">
          Applies to new dictation and new calls. Whole words only, so "art" never changes "party".
        </span>
      </div>
    </div>
  )
}

export function ShortcutSettings() {
  const [state, setState] = useState<InputState | null>(null)
  const [capturing, setCapturing] = useState<Target | null>(null)
  const [pressed, setPressed] = useState("")
  const [silent, setSilent] = useState(false)
  const [problem, setProblem] = useState<{ target: Target; text: string } | null>(null)
  const lastError = useRef("")
  const capturingRef = useRef<Target | null>(null)
  const stateRef = useRef<InputState | null>(null)

  capturingRef.current = capturing
  stateRef.current = state

  // Say so when the picker is waiting but no key press is reaching SpOken.
  useEffect(() => {
    setSilent(false)
    if (!capturing || pressed) return
    const timer = window.setTimeout(() => setSilent(true), 5000)
    return () => window.clearTimeout(timer)
  }, [capturing, pressed])

  const refresh = useCallback(() => {
    getInputState()
      .then(setState)
      .catch((error) => console.error("Failed to load shortcut settings:", error))
  }, [])

  const save = useCallback(async (next: InputSettings, message?: string) => {
    try {
      setState(await saveInputSettings(next))
      if (message) toast.success(message)
      return true
    } catch (error) {
      lastError.current = typeof error === "string" ? error : "Could not save that setting"
      toast.error(lastError.current)
      return false
    }
  }, [])

  useEffect(() => {
    refresh()
    // Permission is granted outside the app, so re-check when the window comes back.
    window.addEventListener("focus", refresh)
    return () => window.removeEventListener("focus", refresh)
  }, [refresh])

  useEffect(() => {
    let active = true
    const progress = onKeyCapturing((name) => {
      if (active) setPressed(name)
    })
    const subscription = onKeyCaptured(async (captured: CapturedKey) => {
      const target = capturingRef.current
      const current = stateRef.current
      if (!active || !target || !current) return
      setCapturing(null)
      setPressed("")
      if (captured.refused) {
        toast.error(captured.refused)
        setProblem({ target, text: captured.refused })
        return
      }
      const next: InputSettings =
        target === "dictation"
          ? { ...current.settings, dictationKeys: captured.keys }
          : { ...current.settings, recordKeys: captured.keys }
      const saved = await save(next, `Set to ${captured.name}`)
      setProblem(saved ? null : { target, text: lastError.current })
      if (saved && captured.warning) toast.warning(captured.warning, { duration: 9000 })
    })
    return () => {
      active = false
      subscription.then((unlisten) => unlisten()).catch(() => undefined)
      progress.then((unlisten) => unlisten()).catch(() => undefined)
      if (capturingRef.current) cancelKeyCapture().catch(() => undefined)
    }
  }, [save])

  if (!state) return null
  const { settings } = state

  if (state.platform === "other") {
    return (
      <div className="bg-white rounded-lg border border-gray-200 p-6 shadow-sm">
        <h3 className="text-lg font-semibold text-gray-900 mb-2">Shortcuts and dictation</h3>
        <p className="text-sm text-gray-600">Not available on this system.</p>
      </div>
    )
  }

  const startCapture = async (target: Target) => {
    try {
      const next = await beginKeyCapture()
      setState(next)
      if (next.platform === "macos" && !next.permissionGranted) {
        await cancelKeyCapture()
        toast.error("Allow SpOken under Accessibility first, then try again.")
        return
      }
      setPressed("")
      setProblem(null)
      setCapturing(target)
    } catch (error) {
      console.error("Failed to start key capture:", error)
      toast.error("Could not listen for a key")
    }
  }

  const stopCapture = async () => {
    setCapturing(null)
    setPressed("")
    await cancelKeyCapture().catch(() => undefined)
  }

  const pick = async (target: Target, keys: number[]) => {
    if (capturing) await stopCapture()
    const next: InputSettings =
      target === "dictation" ? { ...settings, dictationKeys: keys } : { ...settings, recordKeys: keys }
    const saved = await save(next, "Key set")
    setProblem(saved ? null : { target, text: lastError.current })
  }
  const sameKeys = (a: number[], b: number[]) => a.length === b.length && a.every((k) => b.includes(k))

  const needsPermission =
    state.platform === "macos" &&
    !state.permissionGranted &&
    (settings.dictationEnabled || settings.recordKeys.length > 0)
  const busy = capturing !== null

  return (
    <div className="bg-white rounded-lg border border-gray-200 p-6 shadow-sm">
      <h3 className="text-lg font-semibold text-gray-900 mb-2">Shortcuts and dictation</h3>
      <p className="text-sm text-gray-600 mb-4">
        Bind any key, combination or mouse side button. These work while you are in any app.
      </p>

      {needsPermission && (
        <div className="mb-4 p-4 rounded-lg border border-amber-300 bg-amber-50 text-sm text-amber-900">
          <div className="font-medium mb-1">One permission needed</div>
          <p className="mb-3">
            To notice your key and type into other apps, macOS needs SpOken allowed under Privacy &amp; Security,
            Accessibility.
          </p>
          <button className={buttonClass} onClick={() => openInputPermissionSettings().catch(() => undefined)}>
            Open Accessibility settings
          </button>
        </div>
      )}
      {state.listener === "failed" && (
        <div className="mb-4 p-4 rounded-lg border border-red-300 bg-red-50 text-sm text-red-900">
          Key bindings are not working: {state.listenerError ?? "unknown error"}
        </div>
      )}

      <div className="space-y-4">
        <div className="flex items-start justify-between gap-4">
          <div>
            <div className="font-medium text-gray-900">Dictation</div>
            <p className="text-sm text-gray-600">
              Speak and the text is typed wherever your cursor is. It runs on this computer and nothing leaves it.
            </p>
          </div>
          <Switch
            checked={settings.dictationEnabled}
            disabled={busy}
            onCheckedChange={(checked) => save({ ...settings, dictationEnabled: checked })}
          />
        </div>

        {settings.dictationEnabled && (
          <>
            <KeyRow
              label="Dictation key"
              help="Text appears when you finish. Dictation pauses while a call is being recorded."
              keyName={state.dictationKeyName}
              capturing={capturing === "dictation"}
              pressed={pressed}
              silent={silent}
              problem={problem?.target === "dictation" ? problem.text : ""}
              presets={state.keyPresets ?? []}
              currentKeys={settings.dictationKeys}
              onPick={(keys) => pick("dictation", keys)}
              disabled={busy}
              onChange={() => startCapture("dictation")}
              onCancel={stopCapture}
            />
            <div className="flex flex-wrap items-center gap-3">
              <label className="text-sm font-medium text-gray-800" htmlFor="dictation-mode">
                How it works
              </label>
              <select
                id="dictation-mode"
                value={settings.dictationMode}
                disabled={busy}
                onChange={(event) =>
                  save({ ...settings, dictationMode: event.target.value === "toggle" ? "toggle" : "hold" })
                }
                className="px-3 py-2 text-sm border border-gray-300 rounded-md bg-white"
              >
                <option value="hold">Hold the key while talking</option>
                <option value="toggle">Press once to start, again to stop</option>
              </select>
            </div>
            <label className="flex items-start gap-3 text-sm text-gray-700">
              <Switch
                checked={settings.dictationTidy}
                disabled={busy}
                onCheckedChange={(checked) => save({ ...settings, dictationTidy: checked })}
              />
              <span>
                <span className="font-medium text-gray-900">Tidy up what I say</span>
                <br />
                Drops "um" and "uh" and stuttered words. Say "scratch that" to throw away the sentence you just said.
                Instant.
              </span>
            </label>
            <label className="flex items-start gap-3 text-sm text-gray-700">
              <Switch
                checked={settings.dictationPolish}
                disabled={busy}
                onCheckedChange={(checked) => save({ ...settings, dictationPolish: checked })}
              />
              <span>
                <span className="font-medium text-gray-900">Polish with a local AI model (experimental)</span>
                <br />
                Also fixes grammar and self-corrections, on this computer. Adds a few seconds. Uses the small Gemma 3
                1B model when it is downloaded in Settings, Summary, which is the fastest; otherwise your notes model.
                If the model changes too much or takes too long, you get the unpolished text.
              </span>
            </label>
          </>
        )}

        <DictationHistory
          enabled={settings.dictationHistory}
          disabled={busy}
          onToggle={(enabled) => save({ ...settings, dictationHistory: enabled })}
          onLearn={(line) =>
            save(
              { ...settings, vocabulary: mergeVocabulary(settings.vocabulary, [line]) },
              "Added to Your words",
            )
          }
        />

        <VocabularyEditor
          lines={settings.vocabulary}
          disabled={busy}
          onSave={(lines) => save({ ...settings, vocabulary: lines }, "Your words are saved")}
        />

        <KeyRow
          label="Start or stop a call recording"
          help="Press it from any app. You still confirm that everyone knows before recording starts."
          keyName={state.recordKeyName}
          capturing={capturing === "record"}
          pressed={pressed}
          silent={silent}
          problem={problem?.target === "record" ? problem.text : ""}
          presets={(state.keyPresets ?? []).filter((preset) => !sameKeys(preset.keys, settings.dictationKeys))}
          currentKeys={settings.recordKeys}
          onPick={(keys) => pick("record", keys)}
          disabled={busy}
          onChange={() => startCapture("record")}
          onClear={() => save({ ...settings, recordKeys: [] }, "Key cleared")}
          onCancel={stopCapture}
        />

        <div>
          <div className="font-medium text-gray-900">Dictation indicator</div>
          <p className="text-sm text-gray-600">
            A small capsule at the side of the screen that moves with your voice while you dictate. It never
            takes the keyboard or the mouse.
          </p>
          <div className="flex flex-wrap items-center gap-2 mt-2">
            <select
              aria-label="Indicator position"
              value={settings.overlayPosition}
              disabled={busy}
              onChange={(event) =>
                save({ ...settings, overlayPosition: event.target.value as typeof settings.overlayPosition })
              }
              className="px-3 py-2 text-sm border border-gray-300 rounded-md bg-white"
            >
              <option value="right">Right edge</option>
              <option value="left">Left edge</option>
              <option value="bottom">Bottom centre</option>
            </select>
            <button className={buttonClass} onClick={() => previewOverlay().catch(() => undefined)}>
              Show it
            </button>
          </div>
          <label className="flex items-center gap-2 mt-3 text-sm text-gray-700">
            <Switch
              checked={settings.overlayIdle}
              disabled={busy}
              onCheckedChange={(checked) => save({ ...settings, overlayIdle: checked })}
            />
            Keep a small see-through dot on screen when dictation is idle
          </label>
        </div>

        <div>
          <div className="flex items-start justify-between gap-4">
            <div>
              <div className="font-medium text-gray-900">Live meeting window</div>
              <p className="text-sm text-gray-600">
                A small window that stays on top during a call. It shows the words as they are transcribed, answers
                questions about the call so far with your notes model, and shrinks to a small pill. Drag it anywhere.
              </p>
            </div>
            <button className={buttonClass} onClick={() => showLiveWindow().catch(() => undefined)}>
              Show it
            </button>
          </div>
          <label className="flex items-center gap-2 mt-3 text-sm text-gray-700">
            <Switch
              checked={settings.liveOverlay}
              disabled={busy}
              onCheckedChange={(checked) => save({ ...settings, liveOverlay: checked })}
            />
            Open it automatically when a recording starts
          </label>
          <label className="flex items-center gap-2 mt-2 text-sm text-gray-700">
            <Switch
              checked={settings.livePrivate}
              disabled={busy}
              onCheckedChange={(checked) => save({ ...settings, livePrivate: checked })}
            />
            Keep it out of screen shares and screenshots
          </label>
          <p className="text-xs text-gray-500 mt-2">
            Answers come from the notes model chosen in Settings, Summary. A local model is free and private but slower
            and less sharp; an online one sends the transcript so far to that provider.
          </p>
        </div>

        <div className="flex items-start justify-between gap-4">
          <div>
            <div className="font-medium text-gray-900">Sounds</div>
            <p className="text-sm text-gray-600">
              A short chime when dictation starts listening and when the text is in, and when a call recording
              starts.
            </p>
          </div>
          <Switch
            checked={settings.chimes}
            disabled={busy}
            onCheckedChange={(checked) => save({ ...settings, chimes: checked })}
          />
        </div>
        {settings.chimes && (
          <div className="flex flex-wrap items-center gap-2">
            <select
              aria-label="Chime"
              value={settings.chimeStyle}
              disabled={busy}
              onChange={(event) => save({ ...settings, chimeStyle: Number(event.target.value) })}
              className="px-3 py-2 text-sm border border-gray-300 rounded-md bg-white"
            >
              {state.chimeStyles.map(([id, name]) => (
                <option key={id} value={id}>
                  {name}
                </option>
              ))}
            </select>
            <button
              className={`${buttonClass} inline-flex items-center gap-2`}
              onClick={() => previewChime(settings.chimeStyle, true).catch(() => undefined)}
            >
              <Play className="w-4 h-4" />
              Start sound
            </button>
            <button
              className={`${buttonClass} inline-flex items-center gap-2`}
              onClick={() => previewChime(settings.chimeStyle, false).catch(() => undefined)}
            >
              <Play className="w-4 h-4" />
              Done sound
            </button>
          </div>
        )}

        <div className="flex items-start justify-between gap-4">
          <div>
            <div className="font-medium text-gray-900">Ask to record when a call starts</div>
            <p className="text-sm text-gray-600">
              When another app starts using your microphone, SpOken asks whether to record. It never starts by
              itself. Calls on a mobile phone are not detected.
            </p>
          </div>
          <Switch
            checked={settings.callDetect}
            disabled={busy}
            onCheckedChange={(checked) => save({ ...settings, callDetect: checked })}
          />
        </div>
        {settings.callDetect && settings.ignoredApps.length > 0 && (
          <div>
            <div className="text-sm font-medium text-gray-800 mb-2">Never asks for</div>
            <div className="flex flex-wrap gap-2">
              {settings.ignoredApps.map((app) => (
                <span
                  key={app}
                  className="inline-flex items-center gap-1 pl-3 pr-1 py-1 text-sm rounded-full border border-gray-300 bg-white"
                >
                  {app}
                  <button
                    aria-label={`Ask again for ${app}`}
                    className="p-1 rounded-full hover:bg-gray-100"
                    onClick={() =>
                      save({ ...settings, ignoredApps: settings.ignoredApps.filter((name) => name !== app) })
                    }
                  >
                    <X className="w-3 h-3" />
                  </button>
                </span>
              ))}
            </div>
          </div>
        )}
      </div>
    </div>
  )
}
