// SPDX-License-Identifier: MPL-2.0
//
// Recording a voice message (the nsh screens' `voiceStart`, `voiceSend`,
// `voiceCancel`, in `NshHost.swift`).

import AVFoundation
import SwiftUI
import UIKit

/// Records a voice message as AAC (`.m4a`), and how loud it was over time
/// for the waveform other clients draw.
@MainActor
final class VoiceRecorder: ObservableObject {
    @Published private(set) var recording = false
    @Published private(set) var seconds: TimeInterval = 0
    /// Loudness, 0 to 1, ten times a second.
    @Published private(set) var levels: [Float] = []
    @Published var problem: String?

    private var recorder: AVAudioRecorder?
    private var timer: Timer?
    /// Counts what was asked of the recorder: a start that waited for the
    /// microphone's permission records only where nothing was asked since
    /// (the screens gave up waiting, the recording was thrown away or
    /// sent), or it would record with no bar to stop it.
    private var asked = 0

    /// Where the recordings are, each in a folder of its own.
    nonisolated private static var recordings: URL {
        FileManager.default.temporaryDirectory.appendingPathComponent("voice", isDirectory: true)
    }

    /// Delete the recordings made more than `age` seconds ago (0: all).
    nonisolated static func tidy(olderThan age: TimeInterval) {
        let files = FileManager.default
        let folders = (try? files.contentsOfDirectory(
            at: recordings, includingPropertiesForKeys: [.creationDateKey])) ?? []
        for folder in folders {
            let made = (try? folder.resourceValues(forKeys: [.creationDateKey]))?.creationDate
            // One whose age is not known goes too.
            let old = made.map { Date().timeIntervalSince($0) > age } ?? true
            if age <= 0 || old {
                try? files.removeItem(at: folder)
            }
        }
    }

    func start() {
        // One still running (its bar went away without a word) stops and
        // its file goes: the new one is not taken for it.
        cancel()
        asked += 1
        let this = asked
        Task {
            let allowed = await AVAudioApplication.requestRecordPermission()
            // Not wanted any more by the time the user answered.
            guard this == asked else { return }
            guard allowed else {
                problem = "mothrix may not use the microphone (Settings → mothrix)."
                return
            }
            do {
                let session = AVAudioSession.sharedInstance()
                try session.setCategory(.playAndRecord, mode: .default, options: [.defaultToSpeaker])
                try session.setActive(true)
                // Recordings sent a while ago go: Rust has long read them
                // (it does not say when; the one just sent it may still be
                // reading).
                Self.tidy(olderThan: 3600)
                // Its own folder, so that the name other clients show can
                // be plain.
                let folder = Self.recordings.appendingPathComponent(UUID().uuidString)
                try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
                let file = folder.appendingPathComponent("Voice message.m4a")
                let recorder = try AVAudioRecorder(url: file, settings: [
                    AVFormatIDKey: kAudioFormatMPEG4AAC,
                    AVSampleRateKey: 44_100,
                    AVNumberOfChannelsKey: 1,
                    AVEncoderAudioQualityKey: AVAudioQuality.high.rawValue,
                ])
                recorder.isMeteringEnabled = true
                guard recorder.record() else {
                    problem = "Recording did not start."
                    return
                }
                self.recorder = recorder
                levels = []
                seconds = 0
                recording = true
                timer = Timer.scheduledTimer(withTimeInterval: 0.1, repeats: true) { [weak self] _ in
                    Task { @MainActor in self?.sample() }
                }
            } catch {
                problem = "Recording did not start: \(error.localizedDescription)"
            }
        }
    }

    private func sample() {
        guard let recorder, recorder.isRecording else { return }
        recorder.updateMeters()
        // -50 dB and quieter is silence; 0 dB is as loud as it gets.
        let power = recorder.averagePower(forChannel: 0)
        levels.append(max(0, min(1, (power + 50) / 50)))
        seconds = recorder.currentTime
    }

    /// Stop; the file, its length in milliseconds and its waveform (about a
    /// hundred values), unless it was too short to mean anything.
    func finish() -> (url: URL, durationMs: UInt64, waveform: [Float])? {
        asked += 1
        guard let recorder else { return nil }
        let length = recorder.currentTime
        stop()
        guard length >= 0.5 else {
            try? FileManager.default.removeItem(at: recorder.url.deletingLastPathComponent())
            return nil
        }
        return (recorder.url, UInt64(length * 1000), Self.shrink(levels, to: 100))
    }

    /// Stop and throw the recording away; a start still waiting for the
    /// permission does not record.
    func cancel() {
        asked += 1
        guard let recorder else { return }
        stop()
        try? FileManager.default.removeItem(at: recorder.url.deletingLastPathComponent())
    }

    private func stop() {
        timer?.invalidate()
        timer = nil
        recorder?.stop()
        recorder = nil
        recording = false
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
    }

    /// The loudest of each stretch, so that `count` values cover it all.
    static func shrink(_ levels: [Float], to count: Int) -> [Float] {
        guard levels.count > count else { return levels }
        let size = Double(levels.count) / Double(count)
        return (0..<count).map { index in
            let from = Int(Double(index) * size)
            let to = max(from + 1, Int(Double(index + 1) * size))
            return levels[from..<min(to, levels.count)].max() ?? 0
        }
    }
}
