"use client"

import { useCallback, useEffect, useState } from "react"
import { invoke } from "@tauri-apps/api/core"
import { listen } from "@tauri-apps/api/event"
import { toast } from "sonner"
import { Correction, findCorrections, vocabularyLine } from "@/lib/corrections"
import { reportSharing } from "@/lib/teamFolder"

interface Timing {
  speechMs: number
  waitMs: number
  transcribeMs: number
  rewriteMs: number
}

interface Entry {
  id: number
  text: string
  pasted: boolean
  timing?: Timing | null
  /** What the recognizer returned, when available. */
  original?: string | null
  /** "used", or "skipped: " and the reason. */
  rewrite?: string | null
  /** What the microphone delivered, one fact per line. */
  capture?: string | null
  /** One sentence when something about the audio looked wrong. */
  captureNote?: string | null
}

/** What saving a report did. */
interface SavedReport {
  folder: string
  hasAudio: boolean
  sharedTo?: string | null
  shareProblem?: string | null
}

const seconds = (ms: number) => `${(ms / 1000).toFixed(1)} s`

/** Why the AI clean-up was not used, when that is worth telling the speaker. */
function skipped(entry: Entry): string | null {
  const note = entry.rewrite ?? ""
  if (!note.startsWith("skipped: ") || note.includes("too short")) return null
  return `Clean-up not used: ${note.slice("skipped: ".length)}`
}

/** "0.9 s wait for 12.0 s of speech", so slow dictations can be seen and explained. */
function took(timing: Timing): string {
  const rewrite = timing.rewriteMs > 0 ? `, ${seconds(timing.rewriteMs)} of it rewriting` : ""
  return `${seconds(timing.waitMs)} wait for ${seconds(timing.speechMs)} of speech${rewrite}`
}

const buttonClass =
  "px-3 py-1.5 text-sm rounded-md border border-gray-300 bg-white hover:bg-gray-50 disabled:opacity-50 disabled:cursor-not-allowed"

function when(id: number): string {
  const minutes = Math.round((Date.now() - id) / 60000)
  if (minutes < 1) return "Just now"
  if (minutes < 60) return `${minutes} min ago`
  if (minutes < 24 * 60) return `${Math.round(minutes / 60)} h ago`
  return new Date(id).toLocaleDateString()
}

/**
 * The last dictations, with Copy and Fix. Fixing a word offers to remember it,
 * so the same mishearing is corrected automatically next time.
 */
export function DictationHistory({
  enabled,
  disabled,
  onToggle,
  onLearn,
  troubleshooting,
}: {
  enabled: boolean
  disabled: boolean
  onToggle: (enabled: boolean) => void
  onLearn: (line: string) => Promise<boolean>
  /** The keep-audio switch is on: show what was measured about each dictation's audio. */
  troubleshooting: boolean
}) {
  const [entries, setEntries] = useState<Entry[]>([])
  // The dictations whose audio is still kept on this computer.
  const [kept, setKept] = useState<number[]>([])
  // Set while the Report box is open, when the report will also go to the team folder.
  const [sharing, setSharing] = useState<Awaited<ReturnType<typeof reportSharing>>>(null)
  const [editing, setEditing] = useState<number | null>(null)
  // The same box serves Fix and Report; this says which one is open.
  const [reporting, setReporting] = useState(false)
  const [includeAudio, setIncludeAudio] = useState(false)
  const [draft, setDraft] = useState("")
  const [offers, setOffers] = useState<{ id: number; corrections: Correction[] } | null>(null)

  const refresh = useCallback(() => {
    invoke<Entry[]>("dictation_history")
      .then((list) => setEntries(Array.isArray(list) ? list : []))
      .catch(() => undefined)
    invoke<number[]>("dictation_audio_kept")
      .then((ids) => setKept(Array.isArray(ids) ? ids : []))
      .catch(() => setKept([]))
  }, [])

  useEffect(() => {
    refresh()
    const subscription = listen("dictation-history-changed", refresh)
    return () => {
      subscription.then((unlisten) => unlisten()).catch(() => undefined)
    }
    // Turning the keep-audio switch off deletes the kept audio.
  }, [refresh, troubleshooting])

  useEffect(() => {
    if (!reporting || editing === null) return
    let current = true
    reportSharing().then(destination => {
      if (current) setSharing(destination)
    }).catch(() => undefined)
    return () => { current = false }
  }, [editing, reporting])

  const copy = async (text: string) => {
    try {
      await navigator.clipboard.writeText(text)
      toast.success("Copied")
    } catch {
      toast.error("Could not copy")
    }
  }

  const saveFix = async (entry: Entry) => {
    const fixed = draft.trim()
    setEditing(null)
    if (!fixed || fixed === entry.text) return
    await invoke("dictation_history_update", { id: entry.id, text: fixed }).catch(() => undefined)
    await copy(fixed)
    const corrections = findCorrections(entry.text, fixed)
    setOffers(corrections.length > 0 ? { id: entry.id, corrections } : null)
  }

  const saveReport = async (entry: Entry) => {
    const shouldBe = draft.trim()
    setEditing(null)
    if (!shouldBe) return
    const config = await invoke<{ provider?: string; model?: string } | null>("api_get_transcript_config").catch(() => null)
    // Read again at the moment of saving: the switch may have changed since the box opened.
    const latest = await reportSharing().catch(() => null)
    const share = sharing && latest && sharing.teamFolder === latest.teamFolder &&
      sharing.agentName === latest.agentName ? sharing : null
    try {
      const saved = await invoke<SavedReport>("dictation_report_save", {
        report: {
          id: entry.id,
          includeAudio: includeAudio && troubleshooting && kept.includes(entry.id),
          pasted: entry.text,
          shouldBe,
          asSpoken: entry.original ?? null,
          model: config ? `chosen in Settings: ${config.provider ?? "parakeet"} ${config.model ?? ""}`.trim() : null,
          speechMs: entry.timing?.speechMs ?? null,
          waitMs: entry.timing?.waitMs ?? null,
        },
        share,
      })
      const audio = saved.hasAudio ? ", with its audio" : ""
      if (saved.shareProblem) {
        toast.warning(`Report saved on this computer${audio}. ${saved.shareProblem}`)
      } else if (saved.sharedTo) {
        toast.success(`Report saved on this computer${audio} and copied to the team folder`)
      } else {
        toast.success(`Report saved on this computer${audio}`)
      }
    } catch (error) {
      toast.error(typeof error === "string" ? error : "Could not save the report")
    }
  }

  const openReport = (entry: Entry) => {
    setDraft(entry.text)
    setIncludeAudio(false); setReporting(true)
    setEditing(entry.id)
    setOffers(null)
    setSharing(null)
  }

  const remember = async (correction: Correction) => {
    if (await onLearn(vocabularyLine(correction))) {
      setOffers((current) =>
        current ? { ...current, corrections: current.corrections.filter((c) => c.heard !== correction.heard) } : current,
      )
    }
  }

  return (
    <div>
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="font-medium text-gray-900">Recent dictations</div>
        <label className="flex items-center gap-2 text-sm text-gray-700">
          <input
            type="checkbox"
            checked={enabled}
            disabled={disabled}
            onChange={(event) => onToggle(event.target.checked)}
          />
          Keep the last 20 on this computer
        </label>
      </div>
      <p className="text-sm text-gray-600">
        If a paste went to the wrong place, copy it again here. Fix a word and SpOken can remember it for next time.
        Nothing here leaves this computer.
      </p>

      {enabled && entries.length === 0 && <p className="mt-3 text-sm text-gray-500">Nothing dictated yet.</p>}

      <ul className="mt-3 space-y-2 fade-in-soft">
        {entries.map((entry) => (
          <li key={entry.id} className="p-3 border rounded-lg bg-gray-50">
            <div className="flex items-center gap-2 text-xs text-gray-500 mb-1">
              <span>{when(entry.id)}</span>
              {entry.timing && <span title="From letting go of the key to the text being pasted">{took(entry.timing)}</span>}
              {!entry.pasted && <span className="text-amber-700">Not pasted</span>}
              {entry.original && entry.original !== entry.text && <span>Text changed</span>}
              {kept.includes(entry.id) && <span title="This dictation's audio is still kept on this computer">Audio kept</span>}
            </div>
            {skipped(entry) && <p className="mb-1 text-xs text-amber-700">{skipped(entry)}</p>}
            {troubleshooting && entry.captureNote && <p className="mb-1 text-xs text-amber-700">{entry.captureNote}</p>}
            {editing === entry.id ? (
              <>
                <textarea
                  aria-label={reporting ? "What this dictation should have been" : "Fix this dictation"}
                  value={draft}
                  onChange={(event) => setDraft(event.target.value)}
                  rows={Math.min(8, Math.max(2, Math.ceil(draft.length / 80)))}
                  className="w-full px-3 py-2 text-sm border border-gray-300 rounded-md bg-white"
                />
                {reporting && (
                  <p className="mt-1 text-xs text-gray-600">
                    Correct the text to what you actually said, then save.{" "}
                    {includeAudio && troubleshooting && kept.includes(entry.id) ? "Includes microphone audio. " : "Text only. "}
                    {sharing
                      ? `The report is saved on this computer and copied to ${sharing.teamFolder}.`
                      : "The report stays on this computer until you send it."}
                  </p>
                )}
                {reporting && troubleshooting && kept.includes(entry.id) && (
                  <label className="flex items-center gap-2 text-sm"><input type="checkbox" checked={includeAudio} onChange={e => setIncludeAudio(e.target.checked)} /> Include audio in this report</label>
                )}
                <div className="flex flex-wrap gap-2 mt-2">
                  <button className={buttonClass} onClick={() => (reporting ? saveReport(entry) : saveFix(entry))}>
                    {reporting ? "Save report" : "Save and copy"}
                  </button>
                  <button className={buttonClass} onClick={() => setEditing(null)}>
                    Cancel
                  </button>
                </div>
              </>
            ) : (
              <>
                <p className="text-sm text-gray-800 whitespace-pre-wrap line-clamp-4">{entry.text}</p>
                {entry.original && entry.original !== entry.text && (
                  <div className="mt-2 p-2 rounded-md border border-gray-200 bg-white">
                    <div className="flex items-center justify-between gap-2 text-xs text-gray-500">
                      <span>As spoken, before the clean-up</span>
                      <button className={buttonClass} onClick={() => copy(entry.original ?? "")}>
                        Copy as spoken
                      </button>
                    </div>
                    <p className="mt-1 text-sm text-gray-700 whitespace-pre-wrap line-clamp-4">{entry.original}</p>
                  </div>
                )}
                <div className="flex flex-wrap gap-2 mt-2">
                  <button className={buttonClass} onClick={() => copy(entry.text)}>
                    Copy
                  </button>
                  <button
                    className={buttonClass}
                    onClick={() => {
                      setDraft(entry.text)
                      setReporting(false)
                      setEditing(entry.id)
                      setOffers(null)
                    }}
                  >
                    Fix
                  </button>
                  <button
                    className={buttonClass}
                    title="Save what came out wrong, to help improve SpOken"
                    onClick={() => openReport(entry)}
                  >
                    Report
                  </button>
                  <button
                    className={buttonClass}
                    onClick={() => invoke("dictation_history_remove", { id: entry.id }).catch(() => undefined)}
                  >
                    Remove
                  </button>
                </div>
                {troubleshooting && entry.capture && (
                  <details className="mt-2 text-xs text-gray-600">
                    <summary className="cursor-pointer select-none">What the microphone delivered</summary>
                    <pre className="mt-1 whitespace-pre-wrap font-mono">{entry.capture}</pre>
                  </details>
                )}
              </>
            )}
            {offers?.id === entry.id && offers.corrections.length > 0 && (
              <div className="mt-3 p-3 rounded-md border border-blue-200 bg-blue-50 text-sm text-gray-800 space-y-2">
                <div className="font-medium">Always fix these from now on?</div>
                {offers.corrections.map((correction) => (
                  <div key={correction.heard} className="flex flex-wrap items-center gap-2">
                    <span>
                      Write <strong>{correction.fixed}</strong> when SpOken hears <strong>{correction.heard}</strong>
                    </span>
                    <button className={buttonClass} disabled={disabled} onClick={() => remember(correction)}>
                      Remember
                    </button>
                  </div>
                ))}
                <p className="text-xs text-gray-600">
                  Only remember a fix that is always right. A common word such as "choice" would be changed every time
                  you say it.
                </p>
              </div>
            )}
          </li>
        ))}
      </ul>

      <div className="mt-3 flex flex-wrap gap-2">
        {entries.length > 0 && (
          <button className={buttonClass} onClick={() => invoke("dictation_history_clear").catch(() => undefined)}>
            Clear all
          </button>
        )}
        <button className={buttonClass} onClick={() => invoke("dictation_reports_show").catch(() => undefined)}>
          Show reports
        </button>
      </div>
    </div>
  )
}
