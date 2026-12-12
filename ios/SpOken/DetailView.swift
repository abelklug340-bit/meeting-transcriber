import SwiftUI
import UIKit

/// One recording: its transcript, with copy and share.
struct DetailView: View {
    @EnvironmentObject private var store: Store
    let id: UUID
    @State private var copied = false
    @State private var title = ""

    var body: some View {
        if let item = store.recording(id) {
            content(item)
        } else {
            ContentUnavailableView("This recording was deleted", systemImage: "trash")
        }
    }

    private func content(_ item: Recording) -> some View {
        List {
            Section {
                TextField("Title", text: $title)
                    .font(.headline)
                    .onSubmit { rename() }
                Text("\(item.date.formatted(date: .long, time: .shortened)) · \(clock(item.duration))")
                    .font(.caption).foregroundStyle(.secondary)
            }
            Section("Transcript") {
                switch item.status {
                case .transcribing:
                    HStack { ProgressView(); Text("Transcribing on this iPhone…").foregroundStyle(.secondary) }
                case .failed:
                    VStack(alignment: .leading, spacing: 10) {
                        Text(item.problem ?? "The transcription did not finish.").foregroundStyle(.orange)
                        Button("Try again") { store.transcribe(item.id) }
                    }
                case .done:
                    if item.lines.isEmpty {
                        Text("No speech was heard.").foregroundStyle(.secondary)
                    }
                    ForEach(item.lines) { line in
                        HStack(alignment: .firstTextBaseline, spacing: 10) {
                            Text(clock(line.start))
                                .font(.caption.monospacedDigit()).foregroundStyle(.secondary)
                            Text(line.text).textSelection(.enabled)
                        }
                    }
                }
            }
        }
        .navigationBarTitleDisplayMode(.inline)
        .onAppear { title = item.title }
        .onDisappear { rename() }
        .toolbar {
            ToolbarItemGroup(placement: .topBarTrailing) {
                Button {
                    UIPasteboard.general.string = store.markdown(for: item)
                    copied = true
                } label: {
                    Label(copied ? "Copied" : "Copy transcript", systemImage: copied ? "checkmark" : "doc.on.doc")
                }
                .disabled(item.status != .done)
                ShareLink(item: store.markdown(for: item), subject: Text(item.title))
                    .disabled(item.status != .done)
            }
        }
    }

    private func rename() {
        let cleaned = title.trimmingCharacters(in: .whitespaces)
        guard !cleaned.isEmpty else { return }
        store.update(id) { $0.title = cleaned }
    }
}
