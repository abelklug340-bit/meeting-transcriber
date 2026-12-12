import Foundation

/// One line of a transcript, with the time it starts in the recording.
struct Line: Identifiable, Codable, Hashable {
    var id = UUID()
    var start: Double
    var text: String
}

struct Recording: Identifiable, Codable, Hashable {
    enum Status: String, Codable {
        case transcribing, done, failed
    }

    var id = UUID()
    var title: String
    var date: Date
    var duration: Double
    var fileName: String
    var lines: [Line] = []
    var status: Status = .transcribing
    var problem: String?

    /// The start of the transcript, for the list.
    var preview: String {
        lines.prefix(3).map(\.text).joined(separator: " ")
    }
}

/// Every recording on this iPhone. Audio and the list both live in the app's
/// Documents folder; nothing is sent anywhere.
@MainActor
final class Store: ObservableObject {
    @Published private(set) var recordings: [Recording] = []

    private let folder: URL
    private let listFile: URL

    init() {
        let documents = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
        folder = documents.appendingPathComponent("audio", isDirectory: true)
        listFile = documents.appendingPathComponent("recordings.json")
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        if let data = try? Data(contentsOf: listFile),
           let saved = try? JSONDecoder().decode([Recording].self, from: data) {
            recordings = saved
        }
        // A transcription interrupted by the app closing can be retried.
        for index in recordings.indices where recordings[index].status == .transcribing {
            recordings[index].status = .failed
            recordings[index].problem = "Transcription was interrupted. Tap Try again."
        }
    }

    func newAudioURL() -> URL {
        folder.appendingPathComponent(UUID().uuidString + ".m4a")
    }

    func audioURL(for recording: Recording) -> URL {
        folder.appendingPathComponent(recording.fileName)
    }

    func recording(_ id: UUID) -> Recording? {
        recordings.first { $0.id == id }
    }

    func add(_ recording: Recording) {
        recordings.insert(recording, at: 0)
        save()
    }

    func update(_ id: UUID, _ change: (inout Recording) -> Void) {
        guard let index = recordings.firstIndex(where: { $0.id == id }) else { return }
        change(&recordings[index])
        save()
    }

    func delete(_ recording: Recording) {
        try? FileManager.default.removeItem(at: audioURL(for: recording))
        recordings.removeAll { $0.id == recording.id }
        save()
    }

    /// Turn the audio into text on this iPhone and store the result.
    func transcribe(_ id: UUID) {
        guard let recording = recording(id) else { return }
        update(id) { $0.status = .transcribing; $0.problem = nil }
        let url = audioURL(for: recording)
        Task {
            do {
                let lines = try await Transcriber.transcribe(url: url)
                update(id) { $0.lines = lines; $0.status = .done }
            } catch {
                update(id) { $0.status = .failed; $0.problem = error.localizedDescription }
            }
        }
    }

    /// The transcript as text to copy, share or save to the team folder.
    func markdown(for recording: Recording) -> String {
        let when = recording.date.formatted(date: .abbreviated, time: .shortened)
        var text = "# \(recording.title)\n\n\(when) · \(clock(recording.duration))\n\n"
        text += "Recorded on iPhone with SpOken. One microphone, so lines are not labelled by speaker.\n\n"
        text += recording.lines.map { "[\(clock($0.start))] \($0.text)" }.joined(separator: "\n")
        return text + "\n"
    }

    private func save() {
        if let data = try? JSONEncoder().encode(recordings) {
            try? data.write(to: listFile, options: .atomic)
        }
    }
}
