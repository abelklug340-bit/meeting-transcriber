# Install SpOken

SpOken does two things on your own computer: it turns what you say into text
wherever your cursor is (hold a key, talk, let go), and it records calls and
writes notes from them. Speech recognition runs locally. To share diagnostic audio,
you must select it when saving a problem report.

After a release is published, download the installer for your computer.

- **Windows:** [SpOken-Windows-Setup.exe](https://github.com/abelklug340-bit/meeting-transcriber/releases/latest/download/SpOken-Windows-Setup.exe)
- **Mac with Apple Silicon (M1 or later) and macOS 14.2 or newer:** [SpOken-Mac-Apple-Silicon.dmg](https://github.com/abelklug340-bit/meeting-transcriber/releases/latest/download/SpOken-Mac-Apple-Silicon.dmg)

For a test build, sign in to GitHub and open the successful build your team is
testing. Under **Artifacts**, download the ZIP for your operating system and
extract it. Open the installer in the Windows `nsis` folder or the Mac disk image.
The test builds are listed in [GitHub Actions](https://github.com/abelklug340-bit/meeting-transcriber/actions).

Older Intel Macs are not supported.

SpOken is not signed with a paid certificate, so Windows and macOS each show
a warning the first time. The steps below say what to click.

## Windows

1. Download the Windows file above and open it.
2. Windows shows **Windows protected your PC**. Click **More info**, then
   **Run anyway**.
3. Follow the installer, then open SpOken from the Start menu.

## Mac

1. Download the Mac file above, open it, and drag **SpOken** to
   **Applications**.
2. Open SpOken from Applications. If macOS blocks a test build you obtained
   from the team's GitHub repository, use **System Settings → Privacy & Security
   → Open Anyway** for that app. [Apple's instructions](https://support.apple.com/en-us/102445)
3. macOS asks for permissions. Allow the permissions for the features you use.
   If SpOken does not react afterwards, quit it and open it again.
   - **Microphone**: to hear you.
   - **Accessibility** and **Input Monitoring**: to see the dictation key and
     paste the text.
   - **System audio** (macOS may call it audio capture or screen and system
     audio recording): to hear the other side of a call.

   You can check them later in System Settings, Privacy & Security.

## First start

SpOken downloads its speech model once (about 670 MB) and, for call notes, a
notes model. Leave it open until that finishes. After that it works without
an internet connection.

## Your first dictation

1. Click into any place you can type: an email, a note, a chat box.
2. Hold the dictation key and talk. On Windows the key is **Ctrl + Windows**,
   on a Mac it is the **right Control** key. A small circle at the edge of
   the screen shows SpOken is listening.
3. Let go. The text appears where your cursor is.

To change the key, the sound, or the quality (Fast or Accurate), open
**Settings**, then **Dictation**.

## Recording a call

Click **Start Recording** in SpOken when the call starts. SpOken first asks
you to confirm that everyone on the call agrees. Choose **Copy notice** if you want to paste the wording into the call chat. Many places require
everyone on a call to agree to being recorded; follow your company's rule.

## When a dictation comes out wrong

1. Open **Settings**, **Dictation**, and scroll to **Recent dictations**.
2. Click **Report** on the one that came out wrong.
3. Correct the text to what you actually said. If audio was kept and you want to send it with this report, select **Include audio in this report**. Click **Save report**.

The report is saved on your computer. If your team uses a team folder and
you have switched on **Also copy dictation reports I save to the team
folder** (Settings, Calls), a copy goes there too. Reports are how
SpOken's mistakes get fixed.

## Updating

Download the newest file from the links above and install it over the old
one. Your settings, calls and notes are kept.

On a Mac, run the `xattr` line again after each update. macOS may also ask
for the permissions again; if dictation stops working after an update, open
System Settings, Privacy & Security, and switch SpOken off and on again under
Accessibility and Input Monitoring.

## What leaves your computer

Nothing, unless you choose it:

- The speech and notes models are downloaded once from Hugging Face.
- If you set up an online provider for notes in Settings, the transcript of
  that call is sent to that provider.
- Calls started with a team folder selected can share their notes and a call-log row. A separate setting includes the full transcript. For an older call, open it and choose **Export**.
- A saved problem report goes to the team only when report sharing is enabled. Its audio has a separate checkbox each time you save.
- If two older exports have the same notes filename, open each intended call in the Library and export it again. The new files have distinct names. Keep any edits your team made in the older shared file.

There is no usage tracking and no account.
