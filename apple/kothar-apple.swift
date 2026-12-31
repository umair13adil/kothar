// Talks to Apple Intelligence's on-device model for Kothar.
//
// `check` prints one line about whether it can be used. `chat` reads one JSON
// message per line and answers in the same way until its input closes. It uses
// only the model on this Mac, never Apple's servers.
//
// Built for macOS 26. On older systems it does not start, and Kothar takes
// that as "not available".

import Foundation
import FoundationModels

let instructions = """
    You are a friendly assistant in an app named Kothar, on the user's own \
    computer. Kothar is not the user's name. \
    Answer the question directly and briefly. You cannot open files, run \
    programs or go online. If the user needs that, say that another model in \
    Kothar can do it.
    """

func say(_ message: [String: Any]) {
    guard var data = try? JSONSerialization.data(withJSONObject: message) else { return }
    data.append(0x0A)
    FileHandle.standardOutput.write(data)
}

func state() -> String {
    switch SystemLanguageModel.default.availability {
    case .available: return "ready"
    case .unavailable(.appleIntelligenceNotEnabled): return "off"
    case .unavailable(.modelNotReady): return "preparing"
    default: return "unsupported"
    }
}

@MainActor
final class Chat {
    var session = LanguageModelSession(instructions: instructions)
    var last: (String, String)?
    private var answering = false
    private var stopped = false

    func begin() {
        answering = true
        stopped = false
    }

    /// Cancelling Apple's stream makes a later answer crash (macOS 26.6). So
    /// it finishes unseen instead, and the next question waits for that.
    func stop() {
        guard answering, !stopped else { return }
        stopped = true
        say(["done": true])
    }

    /// Nothing more is shown once the user stopped the answer.
    private func show(_ message: [String: Any]) {
        if !stopped { say(message) }
    }

    func answer(_ prompt: String, asked: String) async {
        defer { answering = false }
        do {
            try await stream(prompt)
        } catch LanguageModelSession.GenerationError.exceededContextWindowSize(_) {
            await startOver(prompt)
        } catch {
            show(["error": Self.explain(error)])
        }
        if let (_, reply) = last { last = (asked, reply) } // Without the skills.
        show(["done": true])
    }

    private func stream(_ prompt: String) async throws {
        var shown = ""
        for try await part in session.streamResponse(to: prompt) {
            let text = part.content
            if text.hasPrefix(shown) {
                show(["text": String(text.unicodeScalars.dropFirst(shown.unicodeScalars.count))])
            } else {
                show(["replace": text])
            }
            shown = text
        }
        last = (prompt, shown)
    }

    /// The conversation is too long for this model. Keep only the last exchange.
    private func startOver(_ prompt: String) async {
        session = LanguageModelSession(instructions: instructions)
        show(["note": "This chat got too long for Apple Intelligence, so it no longer sees the oldest messages."])
        var short = prompt
        if let (question, reply) = last {
            short = "Earlier the user asked: \(question.prefix(600))\nYou answered: \(reply.prefix(1200))\n\nNow the user says: \(prompt)"
        }
        do {
            try await stream(short)
        } catch {
            session = LanguageModelSession(instructions: instructions)
            show(["error": Self.explain(error)])
        }
    }

    private static func explain(_ error: Error) -> String {
        switch error {
        case LanguageModelSession.GenerationError.exceededContextWindowSize(_):
            return "That message is too long for Apple Intelligence. Try a shorter one, or another model."
        case LanguageModelSession.GenerationError.guardrailViolation(_):
            return "Apple Intelligence declined to answer that. Another model may answer it."
        case LanguageModelSession.GenerationError.unsupportedLanguageOrLocale(_):
            return "Apple Intelligence does not support this language. Try another model."
        default:
            return "Apple Intelligence could not answer: \(error.localizedDescription)"
        }
    }
}

@main
struct Main {
    @MainActor
    static func main() async {
        guard CommandLine.arguments.dropFirst().first == "chat" else {
            say(["state": state()])
            return
        }
        let chat = Chat()
        var running: Task<Void, Never>?
        do {
            for try await line in FileHandle.standardInput.bytes.lines {
                guard let data = line.data(using: .utf8),
                    let message = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
                else { continue }
                if message["cancel"] != nil {
                    chat.stop()
                } else if let prompt = message["prompt"] as? String {
                    let asked = message["asked"] as? String ?? prompt
                    await running?.value
                    chat.begin() // Here, so that a stop right after it counts.
                    running = Task { @MainActor in await chat.answer(prompt, asked: asked) }
                }
            }
        } catch {}
        exit(0) // Kothar closed the chat. Do not wait for an answer.
    }
}
