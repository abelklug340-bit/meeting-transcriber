"use client"

import { useEffect, useState } from "react"
import { FolderOpen } from "lucide-react"
import { toast } from "sonner"
import {
  chooseTeamFolder,
  getTeamFolderSettings,
  saveTeamFolderSettings,
} from "@/lib/teamFolder"

export function TeamFolderSettings() {
  const [teamFolder, setTeamFolder] = useState("")
  const [agentName, setAgentName] = useState("")
  const [loaded, setLoaded] = useState(false)

  useEffect(() => {
    getTeamFolderSettings()
      .then((settings) => {
        setTeamFolder(settings.teamFolder)
        setAgentName(settings.agentName)
      })
      .catch((error) => console.error("Failed to load team folder settings:", error))
      .finally(() => setLoaded(true))
  }, [])

  const save = async (next: { teamFolder: string; agentName: string }, message?: string) => {
    try {
      await saveTeamFolderSettings(next)
      if (message) toast.success(message)
    } catch (error) {
      console.error("Failed to save team folder settings:", error)
      toast.error("Could not save the team folder setting")
    }
  }

  const handleChoose = async () => {
    try {
      const picked = await chooseTeamFolder()
      if (!picked) return
      setTeamFolder(picked)
      await save({ teamFolder: picked, agentName }, "Team folder set")
    } catch (error) {
      console.error("Failed to choose team folder:", error)
      toast.error("Could not open the folder picker")
    }
  }

  const handleClear = async () => {
    setTeamFolder("")
    await save({ teamFolder: "", agentName }, "Team folder turned off")
  }

  return (
    <div className="bg-white rounded-lg border border-gray-200 p-6 shadow-sm">
      <h3 className="text-lg font-semibold text-gray-900 mb-2">Team folder</h3>
      <p className="text-sm text-gray-600 mb-4">
        Finished calls are copied here as a notes file, with one row per call in your call log.
        Pick a folder your team shares, such as one synced by Google Drive.
      </p>

      <label className="block text-sm font-medium text-gray-800 mb-1" htmlFor="team-folder-name">
        Your name
      </label>
      <input
        id="team-folder-name"
        type="text"
        value={agentName}
        disabled={!loaded}
        onChange={(event) => setAgentName(event.target.value)}
        onBlur={() => save({ teamFolder, agentName })}
        placeholder="Shown in the call log and used for your subfolder"
        className="w-full max-w-md mb-4 px-3 py-2 text-sm border border-gray-300 rounded-md bg-white focus:outline-none focus:ring-2 focus:ring-blue-500"
      />

      <div className="p-4 border rounded-lg bg-gray-50">
        <div className="font-medium mb-2">Folder</div>
        <div className="text-sm text-gray-600 mb-3 break-all font-mono text-xs">
          {teamFolder || "Not set. Calls stay on this computer only."}
        </div>
        <div className="flex gap-2">
          <button
            onClick={handleChoose}
            disabled={!loaded}
            className="flex items-center gap-2 px-3 py-2 text-sm border border-gray-300 rounded-md hover:bg-gray-100 transition-colors"
          >
            <FolderOpen className="w-4 h-4" />
            {teamFolder ? "Change folder" : "Choose folder"}
          </button>
          {teamFolder && (
            <button
              onClick={handleClear}
              className="px-3 py-2 text-sm border border-gray-300 rounded-md hover:bg-gray-100 transition-colors"
            >
              Turn off
            </button>
          )}
        </div>
      </div>
    </div>
  )
}
