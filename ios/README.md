# SpOken for iPhone

A small native app, separate from the desktop one: record an in-person
meeting, have it transcribed on the phone, then search, copy or share the
transcript.

Status: written but **never compiled or run**. This repository's cloud
session has no Mac, so nothing here has been through Xcode yet.

## What it does

- Record through the microphone, after confirming everyone knows.
- Transcribe on the iPhone with Apple's speech recognition, with uploading
  turned off (`requiresOnDeviceRecognition`).
- Library with search across titles and transcripts.
- Copy the transcript, or share it (Files, Drive, Mail) to get it into the
  team folder.

## What it cannot do (Apple's rules, not missing work)

- Record phone calls or another app's audio. So there are no You / Them
  labels: one microphone hears the room.
- Dictate into other apps with a held key. That would need a keyboard
  extension, which is not built.

## Not built yet

Notes from templates, the dictation keyboard, automatic sync to the team
folder, speaker separation, and a better speech model than Apple's.

## Building

Needs a Mac with Xcode 16 or later and XcodeGen (`brew install xcodegen`).

    cd ios
    xcodegen generate
    open SpOken.xcodeproj

Running on a real iPhone, and giving it to teammates, needs an Apple
Developer account.
