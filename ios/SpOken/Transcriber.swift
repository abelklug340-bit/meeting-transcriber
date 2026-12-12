import Speech

/// Turns a recording into text with Apple's speech recognition, kept on the
/// iPhone: `requiresOnDeviceRecognition` means the audio is never uploaded.
enum Transcriber {
    enum Problem: LocalizedError {
        case notAllowed, unavailable, notOnDevice

        var errorDescription: String? {
            switch self {
            case .notAllowed:
                return "Speech recognition is turned off for SpOken. Turn it on in Settings."
            case .unavailable:
                return "Speech recognition is not available for this language right now."
            case .notOnDevice:
                return "This iPhone cannot transcribe this language without the internet, so SpOken left it alone."
            }
        }
    }

    static func askForPermission() async -> Bool {
        await withCheckedContinuation { continuation in
            SFSpeechRecognizer.requestAuthorization { status in
                continuation.resume(returning: status == .authorized)
            }
        }
    }

    static func transcribe(url: URL) async throws -> [Line] {
        guard await askForPermission() else { throw Problem.notAllowed }
        guard let recognizer = SFSpeechRecognizer() ?? SFSpeechRecognizer(locale: Locale(identifier: "en-US")),
              recognizer.isAvailable else { throw Problem.unavailable }
        guard recognizer.supportsOnDeviceRecognition else { throw Problem.notOnDevice }

        let request = SFSpeechURLRecognitionRequest(url: url)
        request.requiresOnDeviceRecognition = true
        request.shouldReportPartialResults = false
        request.addsPunctuation = true

        let finished = Once()
        return try await withCheckedThrowingContinuation { continuation in
            recognizer.recognitionTask(with: request) { result, error in
                if let error {
                    if finished.claim() { continuation.resume(throwing: error) }
                } else if let result, result.isFinal {
                    if finished.claim() { continuation.resume(returning: lines(from: result.bestTranscription)) }
                }
            }
        }
    }

    /// Group the recognised words into lines: a new line after a pause, after
    /// the end of a sentence, or when a line is getting long.
    static func lines(from transcription: SFTranscription) -> [Line] {
        var lines: [Line] = []
        var words: [String] = []
        var start = 0.0
        var lastEnd = 0.0

        func close() {
            if !words.isEmpty {
                lines.append(Line(start: start, text: words.joined(separator: " ")))
                words = []
            }
        }

        for segment in transcription.segments {
            if !words.isEmpty, segment.timestamp - lastEnd > 0.9 || words.count >= 28 { close() }
            if words.isEmpty { start = segment.timestamp }
            words.append(segment.substring)
            lastEnd = segment.timestamp + segment.duration
            if let last = segment.substring.last, ".?!".contains(last), words.count >= 6 { close() }
        }
        close()
        return lines
    }
}

/// The recogniser can call back more than once; only the first answer counts.
private final class Once {
    private let lock = NSLock()
    private var used = false

    func claim() -> Bool {
        lock.lock()
        defer { lock.unlock() }
        if used { return false }
        used = true
        return true
    }
}
