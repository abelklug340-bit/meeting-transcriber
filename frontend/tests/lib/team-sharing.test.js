import { beforeEach, describe, expect, mock, test } from "bun:test";

const files = new Map();
const invoke = mock(async () => ({}));
mock.module("@tauri-apps/api/core", () => ({ invoke }));
mock.module("@tauri-apps/plugin-store", () => ({ async load(name) {
  if (!files.has(name)) files.set(name, new Map());
  const state = files.get(name);
  return { get: key => state.get(key), set: (key, value) => state.set(key, value), save() {} };
} }));
const { startWithTeamChoice, takeRecordingShare, exportMeetingToTeamFolder, saveTeamFolderSettings } =
  await import("../../src/lib/teamFolder");
const choose = (teamFolder, includeTranscript = false) =>
  saveTeamFolderSettings({ teamFolder, agentName: "Agent", includeTranscript, shareReports: false });

describe("team folder scope", () => {
  beforeEach(() => { files.clear(); invoke.mockClear(); });
  test("opening an old call or enabling a folder mid-call never shares the call", async () => {
    await startWithTeamChoice(async () => {});
    await choose("Team A", true);
    await takeRecordingShare()("private");
    await exportMeetingToTeamFolder("private", "refresh");
    expect(invoke).not.toHaveBeenCalled();
  });
  test("automatic updates respect the original destination and transcript choice", async () => {
    await choose("Team A");
    await startWithTeamChoice(async () => {});
    await choose("Team A", true);
    await takeRecordingShare()("new");
    expect(invoke).toHaveBeenCalledWith("export_meeting", {
      meetingId: "new", teamFolder: "Team A", agentName: "Agent", includeTranscript: false,
    });
    await choose("Team B", true);
    await exportMeetingToTeamFolder("new", "refresh");
    expect(invoke).toHaveBeenCalledTimes(1);
  });
  test("a slow private save cannot consume the next call's sharing choice", async () => {
    await startWithTeamChoice(async () => {});
    const savePrivate = takeRecordingShare();
    await choose("Team A");
    await startWithTeamChoice(async () => {});
    await savePrivate("old-private");
    expect(invoke).not.toHaveBeenCalled();
    await takeRecordingShare()("new-shared");
    expect(invoke).toHaveBeenCalledTimes(1);
  });
  test("a deliberate export may share an old call and defaults to notes only", async () => {
    await choose("Team A");
    await exportMeetingToTeamFolder("archive", "manual");
    expect(invoke).toHaveBeenCalledWith("export_meeting", {
      meetingId: "archive", teamFolder: "Team A", agentName: "Agent", includeTranscript: false,
    });
  });
});
