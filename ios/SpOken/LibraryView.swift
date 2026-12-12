import SwiftUI

/// Every recording, newest first, with search across titles and transcripts.
struct LibraryView: View {
    @EnvironmentObject private var store: Store
    @State private var search = ""
    @State private var recording = false

    private var shown: [Recording] {
        let query = search.trimmingCharacters(in: .whitespaces).lowercased()
        guard !query.isEmpty else { return store.recordings }
        return store.recordings.filter { item in
            item.title.lowercased().contains(query) || item.lines.contains { $0.text.lowercased().contains(query) }
        }
    }

    var body: some View {
        NavigationStack {
            List {
                ForEach(shown) { item in
                    NavigationLink(value: item.id) { row(item) }
                }
                .onDelete { offsets in
                    for item in offsets.map({ shown[$0] }) { store.delete(item) }
                }
            }
            .overlay {
                if store.recordings.isEmpty {
                    ContentUnavailableView(
                        "No recordings yet",
                        systemImage: "waveform",
                        description: Text("Tap the orb to record a meeting. It is transcribed on this iPhone.")
                    )
                }
            }
            .navigationTitle("SpOken")
            .navigationDestination(for: UUID.self) { id in DetailView(id: id) }
            .searchable(text: $search, prompt: "Search what was said")
            .safeAreaInset(edge: .bottom) {
                Button { recording = true } label: {
                    OrbView(level: 0, active: false, size: 68)
                }
                .accessibilityLabel("Record a meeting")
                .padding(.bottom, 10)
            }
            .fullScreenCover(isPresented: $recording) { RecordView() }
        }
    }

    private func row(_ item: Recording) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(item.title).font(.headline)
            Text("\(item.date.formatted(date: .abbreviated, time: .shortened)) · \(clock(item.duration))")
                .font(.caption).foregroundStyle(.secondary)
            switch item.status {
            case .transcribing:
                Label("Transcribing…", systemImage: "hourglass").font(.caption).foregroundStyle(.secondary)
            case .failed:
                Label("Not transcribed", systemImage: "exclamationmark.triangle").font(.caption).foregroundStyle(.orange)
            case .done:
                Text(item.preview.isEmpty ? "No speech was heard." : item.preview)
                    .font(.subheadline).foregroundStyle(.secondary).lineLimit(2)
            }
        }
        .padding(.vertical, 2)
    }
}
