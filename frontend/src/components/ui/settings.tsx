"use client"

import { ReactNode, useState } from "react"
import { ChevronDown } from "lucide-react"
import { cn } from "@/lib/utils"

/** The one card every settings group sits in. */
export function SettingsCard({
  title,
  description,
  action,
  children,
  className,
}: {
  title: string
  description?: ReactNode
  /** A control shown to the right of the title, usually the group's main switch. */
  action?: ReactNode
  children?: ReactNode
  className?: string
}) {
  return (
    <section className={cn("settings-card", className)}>
      <div className="flex items-start justify-between gap-4">
        <div className="min-w-0">
          <h3 className="text-base font-semibold text-gray-900">{title}</h3>
          {description && <p className="mt-1 text-sm text-gray-600">{description}</p>}
        </div>
        {action && <div className="shrink-0 pt-0.5">{action}</div>}
      </div>
      {children && <div className="mt-5 space-y-5">{children}</div>}
    </section>
  )
}

/** One setting: what it is on the left, its control on the right. */
export function SettingRow({
  label,
  help,
  children,
  htmlFor,
}: {
  label: string
  help?: ReactNode
  children: ReactNode
  htmlFor?: string
}) {
  return (
    <div className="flex items-start justify-between gap-6">
      <div className="min-w-0">
        <label htmlFor={htmlFor} className="block text-sm font-medium text-gray-900">
          {label}
        </label>
        {help && <p className="mt-0.5 text-sm text-gray-600">{help}</p>}
      </div>
      <div className="shrink-0 flex items-center gap-2">{children}</div>
    </div>
  )
}

/** A small heading over a run of cards. */
export function SectionHeading({ children }: { children: ReactNode }) {
  return <h2 className="px-1 text-xs font-semibold uppercase tracking-wider text-gray-500">{children}</h2>
}

/** Rarely used settings, folded away until asked for. */
export function MoreOptions({ label = "More options", children }: { label?: string; children: ReactNode }) {
  const [open, setOpen] = useState(false)
  return (
    <div className="border-t border-gray-200 pt-4">
      <button
        type="button"
        aria-expanded={open}
        onClick={() => setOpen((value) => !value)}
        className="inline-flex items-center gap-1.5 text-sm font-medium text-gray-600 hover:text-gray-900 transition-colors"
      >
        <ChevronDown className={cn("h-4 w-4 transition-transform duration-150", open && "rotate-180")} />
        {label}
      </button>
      {open && <div className="mt-4 space-y-5 fade-in-soft">{children}</div>}
    </div>
  )
}

/** The quiet button used beside settings. */
export const quietButton =
  "px-3 py-1.5 text-sm font-medium rounded-lg border border-gray-300 bg-white text-gray-800 hover:bg-gray-100 transition-colors disabled:opacity-50"

/** The select used beside settings. */
export const quietSelect =
  "px-3 py-1.5 text-sm rounded-lg border border-gray-300 bg-white text-gray-900 disabled:opacity-50"
