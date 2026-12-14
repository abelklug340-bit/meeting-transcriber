"use client"

import { useEffect, useState } from "react"
import { FolderOpen } from "lucide-react"
import { toast } from "sonner"
import {
  chooseTeamFolder,
  getTeamFolderSettings,
  previewTeamDirectory,
  saveTeamFolderSettings,
} from "@/lib/teamFolder"

export function TeamFolderSettings() {
  const [teamFolder, setTeamFolder] = useState("")
  const [agentName, setAgentName] = useState("")
  const [shareReports, setShareReports] = useState(false)
  const [includeTranscript, setIncludeTranscript] = useState(false)
  const [loaded, setLoaded] = useState(false)
  const [agentDirectory, setAgentDirectory] = useState("")

  useEffect(() => {
    getTeamFolderSettings()
      .then((settings) => {
        setTeamFolder(settings.teamFolder)
        setAgentName(settings.agentName)
        setShareReports(settings.shareReports)
        setIncludeTranscript(settings.includeTranscript)
      })
      .catch((error) => console.error("Failed to load team folder settings:", error))
      .finally(() => setLoaded(true))
  }, [])

  useEffect(() => {
    let current = true
    setAgentDirectory("")
    if (teamFolder) {
      previewTeamDirectory(teamFolder, agentName).then(path => {
        if (current) setAgentDirectory(path)
      }).catch(() => undefined)
    }
    return () => { current = false }
  }, [teamFolder, agentName])

  const save = async (
    change: { teamFolder?: string; agentName?: string; shareReports?: boolean; includeTranscript?: boolean },
    message?: string,
  ) => {
    try {
      await saveTeamFolderSettings({ teamFolder, agentName, shareReports, includeTranscript, ...change })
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
      await save({ teamFolder: picked }, "Team folder set")
    } catch (error) {
      console.error("Failed to choose team folder:", error)
      toast.error("Could not open the folder picker")
    }
  }

  const handleClear = async () => {
    setTeamFolder("")
    await save({ teamFolder: "" }, "Team folder turned off")
  }

  return (
    <div className="settings-card">
      <h3 className="text-base font-semibold text-gray-900 mb-1">Team folder</h3>
      <p className="text-sm text-gray-600 mb-4">
        New calls recorded with this folder selected share notes and a call-log row. To share an older call, use its export button.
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
        onBlur={() => save({ agentName })}
        placeholder="Shown in the call log and used for your subfolder"
        className="w-full max-w-md mb-4 px-3 py-2 text-sm border border-gray-300 rounded-md bg-white focus:outline-none focus:ring-2 focus:ring-blue-500"
      />

      <div className="p-4 border rounded-lg bg-gray-50">
        <div className="font-medium mb-2">Folder</div>
        <div className="text-sm text-gray-600 mb-3 break-all font-mono text-xs">
          {agentDirectory || teamFolder || "Not set. Calls stay on this computer only."}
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

      <label className="mt-4 flex items-center gap-2 text-sm">
        <input type="checkbox" disabled={!loaded || !teamFolder} checked={includeTranscript}
          onChange={e => { setIncludeTranscript(e.target.checked); void save({ includeTranscript: e.target.checked }) }} />
        Include the full transcript when sharing calls
      </label>

      <label className="mt-4 flex items-start gap-2 text-sm text-gray-800">
        <input
          type="checkbox"
          className="mt-0.5"
          checked={shareReports && !!teamFolder}
          disabled={!loaded || !teamFolder}
          onChange={(event) => {
            setShareReports(event.target.checked)
            save(
              { shareReports: event.target.checked },
              event.target.checked ? "Dictation reports will be copied to the team folder" : "Dictation reports stay on this computer",
            )
          }}
        />
        <span>
          Also copy dictation reports I save to the team folder
          <span className="block text-xs text-gray-600">
            Only when you press Report on a dictation that came out wrong. The copy holds that one
            dictation&apos;s text. Audio is included only when you select it for that report.
            Anyone who can open the team folder can read it.
          </span>
        </span>
      </label>
    </div>
  )
}
