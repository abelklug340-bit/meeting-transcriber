"use client"

import { DictationHistory } from "@/components/DictationHistory"
import { DictationQuality } from "@/components/DictationQuality"
import { useCallback, useEffect, useRef, useState } from "react"
import { Keyboard, Play, X } from "lucide-react"
import { toast } from "sonner"
import { invoke } from "@tauri-apps/api/core"
import { Switch } from "./ui/switch"
import { MoreOptions, quietButton, quietSelect, SettingRow, SettingsCard } from "./ui/settings"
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

const buttonClass = quietButton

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
    <div>
      <div className="text-sm font-medium text-gray-900">{label}</div>
      <p className="text-sm text-gray-600 mt-0.5 mb-3">{help}</p>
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
          <span className="inline-flex items-center gap-2 px-3 py-1.5 text-sm rounded-lg border border-gray-300 bg-white font-medium min-w-[7rem]">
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
          <span className="text-sm text-gray-500">Quick picks</span>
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
      <div className="text-sm font-medium text-gray-900">Your words</div>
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
        className="mt-2 w-full px-3 py-2 text-sm font-mono border border-gray-300 rounded-lg bg-white"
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

/** What each writing style does, with the same sentence as an example. */
const STYLE_HELP: Record<string, string> = {
  standard: "Written as recognised: \"Yeah, I'm gonna send it today.\"",
  professional: "Capitalize sentences and add closing punctuation. Your spoken words are kept.",
  casual: "Like a chat message, no full stop at the end: \"Yeah, I'm gonna send it today\"",
  "very-casual": "Lower case and no full stop at the end: \"yeah, I'm gonna send it today\"",
}

export function ShortcutSettings({ section }: { section: "dictation" | "calls" }) {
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
      const saved = await save(next)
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
      <SettingsCard
        title={section === "dictation" ? "Dictation" : "Call shortcuts"}
        description="Not available on this system."
      />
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
    const saved = await save(next)
    setProblem(saved ? null : { target, text: lastError.current })
  }
  const sameKeys = (a: number[], b: number[]) => a.length === b.length && a.every((k) => b.includes(k))

  const needsPermission =
    state.platform === "macos" &&
    !state.permissionGranted &&
    (settings.dictationEnabled || settings.recordKeys.length > 0)
  const busy = capturing !== null

  const warnings = (
    <>
      {needsPermission && (
        <div className="p-4 rounded-xl border border-amber-300 bg-amber-50 text-sm text-amber-900">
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
        <div className="p-4 rounded-xl border border-red-300 bg-red-50 text-sm text-red-900">
          Key bindings are not working: {state.listenerError ?? "unknown error"}
        </div>
      )}
    </>
  )

  if (section === "calls") {
    return (
      <div className="space-y-6">
        {warnings}
        <SettingsCard
          title="Starting a recording"
          description="You always confirm that everyone knows before a recording starts."
        >
          <KeyRow
            label="Start or stop key"
            help="Press it from any app."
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
            onClear={() => save({ ...settings, recordKeys: [] })}
            onCancel={stopCapture}
          />
          <SettingRow
            label="Ask to record when a call starts"
            help="When another app starts using your microphone, SpOken asks. It never starts by itself. Calls on a mobile phone are not detected."
          >
            <Switch
              checked={settings.callDetect}
              disabled={busy}
              onCheckedChange={(checked) => save({ ...settings, callDetect: checked })}
            />
          </SettingRow>
          {settings.callDetect && settings.ignoredApps.length > 0 && (
            <div>
              <div className="text-sm font-medium text-gray-900 mb-2">Never asks for</div>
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
        </SettingsCard>

        <SettingsCard
          title="Live meeting window"
          description="A small window that stays on top during a call. It shows the words as they are transcribed and answers questions about the call so far."
          action={
            <button className={buttonClass} onClick={() => showLiveWindow().catch(e => toast.error(String(e)))}>
              Show it
            </button>
          }
        >
          <SettingRow label="Open it when a recording starts">
            <Switch
              checked={settings.liveOverlay}
              disabled={busy}
              onCheckedChange={(checked) => save({ ...settings, liveOverlay: checked })}
            />
          </SettingRow>
          <MoreOptions>
            <SettingRow label={state.platform === "macos" ? "Hide the live window while presenting" : "Request screen capture protection"} help={state.platform === "macos" ? "The window stays hidden until you turn this off. macOS screen sharing can capture visible windows." : "For a presentation that must stay private, close the live window before sharing."}>
              <Switch
                checked={settings.livePrivate}
                disabled={busy}
                onCheckedChange={(checked) => save({ ...settings, livePrivate: checked })}
              />
            </SettingRow>
            <p className="text-xs text-gray-500">
              Answers come from the notes model chosen in Settings, Notes. A local model is free and private but
              slower and less sharp; an online one sends the transcript so far to that provider.
            </p>
          </MoreOptions>
        </SettingsCard>
      </div>
    )
  }

  return (
    <div className="space-y-6">
      {warnings}
      <SettingsCard
        title="Dictation"
        description="Speak and the text is typed wherever your cursor is. It runs on this computer and nothing leaves it."
        action={
          <Switch
            aria-label="Dictation"
            checked={settings.dictationEnabled}
            disabled={busy}
            onCheckedChange={(checked) => save({ ...settings, dictationEnabled: checked })}
          />
        }
      >
        {settings.dictationEnabled && (
          <>
            <KeyRow
              label="Dictation key"
              help="Any key, combination or mouse side button. It works while you are in any app."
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
            <SettingRow
              label="How it works"
              help="Dictation pauses while a call is being recorded."
              htmlFor="dictation-mode"
            >
              <select
                id="dictation-mode"
                value={settings.dictationMode}
                disabled={busy}
                onChange={(event) =>
                  save({ ...settings, dictationMode: event.target.value === "toggle" ? "toggle" : "hold" })
                }
                className={quietSelect}
              >
                <option value="hold">Hold the key while talking</option>
                <option value="toggle">Press once to start, again to stop</option>
              </select>
            </SettingRow>
          </>
        )}
      </SettingsCard>

      <DictationQuality
        rewriteOn={settings.dictationPolish}
        disabled={busy}
        onRewrite={(on) => save({ ...(stateRef.current?.settings ?? settings), dictationPolish: on })}
      />

      <SettingsCard title="Text" description="What happens to your words before they are typed.">
        <SettingRow
          label="Tidy up what I say"
          help={'Drops "um" and "uh" and stuttered words. Say "scratch that" to throw away the sentence you just said.'}
        >
          <Switch
            checked={settings.dictationTidy}
            disabled={busy}
            onCheckedChange={(checked) => save({ ...settings, dictationTidy: checked })}
          />
        </SettingRow>
        {settings.dictationTidy && (
          <SettingRow label="Interpret spoken corrections" help='Can delete earlier words when you say “scratch that” or restart a phrase. Leave off to keep ambiguous wording.'>
            <Switch checked={settings.dictationEditCommands === true} disabled={busy}
              onCheckedChange={checked => save({ ...settings, dictationEditCommands: checked })} />
          </SettingRow>
        )}
        <SettingRow
          label="Fuller punctuation"
          help={'Adds capitals and full stops, commas after openers like "Yes" and after a greeting, question marks on questions, and writes "at 4 30" as 4:30.'}
        >
          <Switch
            checked={settings.dictationPunctuation}
            disabled={busy}
            onCheckedChange={(checked) => save({ ...settings, dictationPunctuation: checked })}
          />
        </SettingRow>
        <SettingRow
          label="Spoken punctuation"
          help={'Say "new line", "new paragraph", "comma", "full stop" or "question mark" and get the mark, not the words.'}
        >
          <Switch
            checked={settings.dictationSpokenPunctuation}
            disabled={busy}
            onCheckedChange={(checked) => save({ ...settings, dictationSpokenPunctuation: checked })}
          />
        </SettingRow>
        <SettingRow
          label="Writing style"
          help={STYLE_HELP[settings.dictationStyle] ?? STYLE_HELP.standard}
        >
          <select
            aria-label="Writing style"
            value={settings.dictationStyle}
            disabled={busy}
            onChange={(event) => save({ ...settings, dictationStyle: event.target.value as typeof settings.dictationStyle })}
            className={quietSelect}
          >
            <option value="standard">Standard</option>
            <option value="professional">Professional</option>
            <option value="casual">Casual</option>
            <option value="very-casual">Very casual</option>
          </select>
        </SettingRow>
        <VocabularyEditor
          lines={settings.vocabulary}
          disabled={busy}
          onSave={(lines) => save({ ...settings, vocabulary: lines }, "Your words are saved")}
        />
        <DictationHistory
          enabled={settings.dictationHistory}
          disabled={busy}
          onToggle={(enabled) => save({ ...settings, dictationHistory: enabled })}
          troubleshooting={settings.dictationKeepAudio}
          onLearn={(line) =>
            save(
              { ...settings, vocabulary: mergeVocabulary(settings.vocabulary, [line]) },
              "Added to Your words",
            )
          }
        />
      </SettingsCard>

      <SettingsCard title="Feel" description="The sound and the small circle that show dictation is listening.">
        <SettingRow label="Sounds" help="A short sound when listening starts and when the text is in. Also plays when a call recording starts.">
          <Switch
            checked={settings.chimes}
            disabled={busy}
            onCheckedChange={(checked) => save({ ...settings, chimes: checked })}
          />
        </SettingRow>
        {settings.chimes && (
          <div className="flex flex-wrap items-center gap-2">
            <select
              aria-label="Sound"
              value={settings.chimeStyle}
              disabled={busy}
              onChange={(event) => save({ ...settings, chimeStyle: Number(event.target.value) })}
              className={quietSelect}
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
              Start
            </button>
            <button
              className={`${buttonClass} inline-flex items-center gap-2`}
              onClick={() => previewChime(settings.chimeStyle, false).catch(() => undefined)}
            >
              <Play className="w-4 h-4" />
              Done
            </button>
          </div>
        )}
        <SettingRow
          label="Indicator position"
          help="A small circle that grows while you speak, with rings that follow your voice. It never takes the keyboard or the mouse."
        >
          <select
            aria-label="Indicator position"
            value={settings.overlayPosition}
            disabled={busy}
            onChange={(event) =>
              save({ ...settings, overlayPosition: event.target.value as typeof settings.overlayPosition })
            }
            className={quietSelect}
          >
            <option value="right">Right edge</option>
            <option value="left">Left edge</option>
            <option value="bottom">Bottom centre</option>
          </select>
          <button className={buttonClass} onClick={() => previewOverlay().catch(() => undefined)}>
            Show it
          </button>
        </SettingRow>
        <MoreOptions>
          <SettingRow label="Keep a small see-through dot on screen when idle" help="Drag it to move the indicator to another edge.">
            <Switch
              checked={settings.overlayIdle}
              disabled={busy}
              onCheckedChange={(checked) => save({ ...settings, overlayIdle: checked })}
            />
          </SettingRow>
          <SettingRow
            label="Keep the audio of my last 5 dictations (for troubleshooting)"
            help="Saves the audio of your five most recent dictations on this computer, so one that came out wrong can be investigated. Older ones are deleted as new ones arrive, nothing is uploaded, and turning this off deletes the files. While it is on, Recent dictations also shows what the microphone delivered."
          >
            <div className="flex items-center gap-3">
              {settings.dictationKeepAudio && (
                <button type="button" className={quietButton} onClick={() => invoke("dictation_audio_show").catch(() => undefined)}>
                  Show the files
                </button>
              )}
              {!settings.dictationKeepAudio && (
                <button type="button" className={quietButton} onClick={() => invoke("dictation_audio_delete")
                  .then(() => toast.success("Previous troubleshooting audio cleared"))
                  .catch(error => toast.error("Could not clear previous audio", { description: String(error) }))}>
                  Clear previous audio
                </button>
              )}
              <Switch
                checked={settings.dictationKeepAudio}
                disabled={busy}
                onCheckedChange={async (checked) => {
                  if (await save({ ...settings, dictationKeepAudio: checked }) && !checked) {
                    await invoke("dictation_audio_delete").catch(error => toast.error("Audio capture is off. Some previous files could not be deleted.", { description: String(error) }))
                  }
                }}
              />
            </div>
          </SettingRow>
        </MoreOptions>
      </SettingsCard>
    </div>
  )
}
