import SwiftUI

/// The recording screen. Recording only starts after the person confirms
/// that everyone present knows about it.
struct RecordView: View {
    @EnvironmentObject private var store: Store
    @Environment(\.dismiss) private var dismiss
    @StateObject private var recorder = Recorder()

    @State private var everyoneKnows = false
    @State private var problem: String?
    @State private var audioURL: URL?

    private let notice = "I'm recording this conversation to keep accurate notes. Tell me if you'd rather I didn't."

    var body: some View {
        ZStack {
            LinearGradient(colors: [Color(hex: 0x070B22), Color(hex: 0x101A4A)], startPoint: .top, endPoint: .bottom)
                .ignoresSafeArea()
            VStack(spacing: 28) {
                Spacer()
                OrbView(level: recorder.level, active: recorder.isRecording)
                Text(recorder.isRecording ? clock(recorder.elapsed) : "Ready")
                    .font(.system(size: 34, weight: .semibold, design: .rounded))
                    .monospacedDigit()
                    .foregroundStyle(.white)
                Spacer()
                if recorder.isRecording {
                    Button(action: finish) {
                        Label("Stop and transcribe", systemImage: "stop.fill")
                            .frame(maxWidth: .infinity)
                    }
                    .buttonStyle(.borderedProminent)
                    .controlSize(.large)
                    .tint(.red)
                } else {
                    consent
                }
                if let problem {
                    Text(problem).font(.footnote).foregroundStyle(.orange).multilineTextAlignment(.center)
                }
            }
            .padding(24)
        }
        .preferredColorScheme(.dark)
        .interactiveDismissDisabled(recorder.isRecording)
    }

    private var consent: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("Before you record").font(.headline).foregroundStyle(.white)
            Text("Say this out loud, or something like it:")
                .font(.subheadline).foregroundStyle(.white.opacity(0.7))
            Text("“\(notice)”")
                .font(.subheadline).foregroundStyle(.white)
                .padding(12)
                .background(.white.opacity(0.08), in: RoundedRectangle(cornerRadius: 12))
            Toggle("Everyone here knows this is being recorded", isOn: $everyoneKnows)
                .font(.subheadline).foregroundStyle(.white)
            HStack {
                Button("Cancel") { dismiss() }
                    .buttonStyle(.bordered).controlSize(.large)
                Button(action: begin) {
                    Label("Start recording", systemImage: "record.circle").frame(maxWidth: .infinity)
                }
                .buttonStyle(.borderedProminent).controlSize(.large)
                .disabled(!everyoneKnows)
            }
        }
        .padding(18)
        .background(.ultraThinMaterial, in: RoundedRectangle(cornerRadius: 22))
    }

    private func begin() {
        problem = nil
        Task {
            guard await Recorder.askForMicrophone() else {
                problem = "SpOken is not allowed to use the microphone. Turn it on in Settings."
                return
            }
            let url = store.newAudioURL()
            do {
                try recorder.start(to: url)
                audioURL = url
            } catch {
                problem = error.localizedDescription
            }
        }
    }

    private func finish() {
        let length = recorder.stop()
        guard let audioURL else { dismiss(); return }
        let recording = Recording(
            title: "Meeting, " + Date().formatted(date: .abbreviated, time: .shortened),
            date: Date(),
            duration: length,
            fileName: audioURL.lastPathComponent
        )
        store.add(recording)
        store.transcribe(recording.id)
        dismiss()
    }
}
