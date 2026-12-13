"use client"

import { useCallback, useEffect, useRef, useState } from "react"
import { invoke } from "@tauri-apps/api/core"
import { Check, Gauge, Target } from "lucide-react"
import { ParakeetAPI, ParakeetModelInfo } from "@/lib/parakeet"
import { SettingsCard } from "./ui/settings"

const FAST_MODEL = "parakeet-tdt-0.6b-v3-int8"
const FULL_MODEL = "parakeet-tdt-0.6b-v3-fp32"
const REWRITE_MODEL = "gemma3:1b"

type Tier = "fast" | "accurate"

const TIERS: { id: Tier; label: string; detail: string; size: string; icon: typeof Gauge; model: string; rewrite: boolean }[] = [
  { id: "fast", label: "Fast", detail: "Text appears almost at once.", size: "670 MB", icon: Gauge, model: FAST_MODEL, rewrite: false },
  { id: "accurate", label: "Accurate", detail: "The full-size speech model. A little slower.", size: "2.4 GB", icon: Target, model: FULL_MODEL, rewrite: false },
]

function isAvailable(models: ParakeetModelInfo[], name: string) {
  return models.find((model) => model.name === name)?.status === "Available"
}

function downloadProgress(models: ParakeetModelInfo[], name: string): number | null {
  const status = models.find((model) => model.name === name)?.status
  return typeof status === "object" && status !== null && "Downloading" in status ? status.Downloading.progress : null
}

/**
 * One choice in place of a model list: Fast or Accurate. The AI clean-up tier
 * was removed after testing: a small local model dropped meaning that fixed
 * rules keep. Anyone who had it selected is moved to Accurate.
 */
export function DictationQuality({
  rewriteOn,
  disabled,
  onRewrite,
}: {
  rewriteOn: boolean
  disabled: boolean
  onRewrite: (on: boolean) => Promise<boolean>
}) {
  const [models, setModels] = useState<ParakeetModelInfo[]>([])
  const [selectedModel, setSelectedModel] = useState<string | null>(null)
  const [otherEngine, setOtherEngine] = useState(false)
  const [rewriteReady, setRewriteReady] = useState(false)
  const [pending, setPending] = useState<Tier | null>(null)
  const [problem, setProblem] = useState("")
  const applying = useRef(false)

  const refresh = useCallback(async () => {
    const [list, config, ready] = await Promise.all([
      ParakeetAPI.getAvailableModels().catch(() => [] as ParakeetModelInfo[]),
      invoke<{ provider?: string; model?: string } | null>("api_get_transcript_config").catch(() => null),
      invoke<boolean>("builtin_ai_is_model_ready", { modelName: REWRITE_MODEL, refresh: true }).catch(() => false),
    ])
    const safeList = Array.isArray(list) ? list : []
    setModels(safeList)
    setRewriteReady(ready === true)
    const provider = config?.provider ?? "parakeet"
    setOtherEngine(provider !== "parakeet")
    setSelectedModel(provider === "parakeet" ? config?.model || FAST_MODEL : null)
    return { list: safeList, ready: ready === true }
  }, [])

  useEffect(() => {
    refresh().catch(() => undefined)
  }, [refresh])

  useEffect(() => {
    if (rewriteOn) onRewrite(false).catch(() => undefined)
    // Once, for settings saved while the clean-up tier existed.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [rewriteOn])

  const apply = useCallback(
    async (tier: Tier) => {
      const choice = TIERS.find((option) => option.id === tier)
      if (!choice || applying.current) return
      applying.current = true
      try {
        await invoke("api_save_transcript_config", { provider: "parakeet", model: choice.model, apiKey: null })
        // The choice is saved either way; if the model will not load now,
        // dictation tries again and says which model it really used.
        const loadProblem = await ParakeetAPI.loadModel(choice.model)
          .then(() => null)
          .catch((error) => (typeof error === "string" ? error : "it could not be loaded"))
        await onRewrite(choice.rewrite)
        setSelectedModel(choice.model)
        setOtherEngine(false)
        setPending(null)
        setProblem(loadProblem ? `${choice.label} is selected, but it did not load: ${loadProblem}` : "")
      } catch (error) {
        setProblem(typeof error === "string" ? error : "Could not switch. Try again.")
        setPending(null)
      } finally {
        applying.current = false
      }
    },
    [onRewrite],
  )

  // While a choice is waiting on a download, check on it and switch when ready.
  useEffect(() => {
    if (!pending) return
    const choice = TIERS.find((option) => option.id === pending)
    if (!choice) return
    let active = true
    const check = async () => {
      const { list, ready } = await refresh()
      if (!active) return
      if (isAvailable(list, choice.model) && (!choice.rewrite || ready)) await apply(pending)
    }
    check().catch(() => undefined)
    const timer = window.setInterval(() => check().catch(() => undefined), 1500)
    return () => {
      active = false
      window.clearInterval(timer)
    }
  }, [pending, refresh, apply])

  const choose = (tier: Tier) => {
    const choice = TIERS.find((option) => option.id === tier)
    if (!choice) return
    setProblem("")
    if (!isAvailable(models, choice.model) && downloadProgress(models, choice.model) === null) {
      ParakeetAPI.downloadModel(choice.model).catch((error) => {
        setProblem(typeof error === "string" ? error : "The download did not finish. Choose it again to retry.")
        setPending(null)
      })
    }
    if (choice.rewrite && !rewriteReady) {
      invoke("builtin_ai_download_model", { modelName: REWRITE_MODEL }).catch((error) => {
        setProblem(typeof error === "string" ? error : "The download did not finish. Choose it again to retry.")
        setPending(null)
      })
    }
    setPending(tier)
  }

  const current: Tier | null = otherEngine
    ? null
    : selectedModel === FULL_MODEL
      ? "accurate"
      : "fast"

  return (
    <SettingsCard title="Quality" description="One choice for speed against accuracy. It applies to dictation and to call transcripts.">
      <div role="radiogroup" aria-label="Quality" className="grid gap-3 sm:grid-cols-2">
        {TIERS.map((option) => {
          const Icon = option.icon
          const selected = current === option.id && !pending
          const waiting = pending === option.id
          const modelReady = isAvailable(models, option.model)
          const ready = modelReady && (!option.rewrite || rewriteReady)
          const progress = waiting && !modelReady ? downloadProgress(models, option.model) : null
          return (
            <button
              key={option.id}
              type="button"
              role="radio"
              aria-checked={selected}
              disabled={disabled || (pending !== null && !waiting)}
              onClick={() => (waiting ? setPending(null) : choose(option.id))}
              className={`relative flex flex-col items-start gap-1.5 rounded-xl border px-4 py-3 text-left transition-colors disabled:opacity-50 ${
                selected
                  ? "border-blue-500 bg-blue-50 ring-2 ring-blue-500/30"
                  : "border-gray-200 bg-white hover:bg-gray-100"
              }`}
            >
              <span className="flex w-full items-center gap-2 text-sm font-semibold text-gray-900">
                <Icon className={`h-4 w-4 ${selected ? "text-blue-600" : "text-gray-500"}`} />
                {option.label}
                {selected && <Check className="ml-auto h-4 w-4 text-blue-600" />}
              </span>
              <span className="text-sm text-gray-600">{option.detail}</span>
              <span className="text-xs text-gray-500">
                {waiting
                  ? progress !== null
                    ? `Downloading ${Math.round(progress)}%. Click to cancel the switch.`
                    : "Getting it ready. Click to cancel the switch."
                  : ready
                    ? "Ready"
                    : `${option.size} download, once`}
              </span>
              {waiting && (
                <span className="mt-1 h-1 w-full overflow-hidden rounded-full bg-gray-200">
                  <span
                    className="block h-full rounded-full bg-gradient-to-r from-blue-500 to-violet-500 transition-all duration-300"
                    style={{ width: `${progress ?? 8}%` }}
                  />
                </span>
              )}
            </button>
          )
        })}
      </div>
      {otherEngine && (
        <p className="text-sm text-gray-600">
          A different speech engine is chosen in Settings, Transcription. Pick one above to switch back.
        </p>
      )}
      {problem && <p className="text-sm text-red-700">{problem}</p>}
    </SettingsCard>
  )
}
