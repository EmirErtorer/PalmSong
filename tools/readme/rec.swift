// Records one window at 60 fps to a ProRes .mov, wherever it is on screen,
// without showing anything or taking focus. For the README clips.
//   swiftc -O tools/readme/rec.swift -o target/rec
//   target/rec palmsong 12 clip.mov      (an app's name, or a window id)
// macOS asks once for Screen Recording permission for the terminal.
import Foundation
import AppKit
let app = NSApplication.shared
app.setActivationPolicy(.prohibited)
import ScreenCaptureKit
import AVFoundation
import CoreMedia

let a = CommandLine.arguments
let which = a[1], secs = Double(a[2])!, out = URL(fileURLWithPath: a[3])
try? FileManager.default.removeItem(at: out)

final class Rec: NSObject, SCStreamOutput {
    let writer: AVAssetWriter; let input: AVAssetWriterInput
    var started = false; var frames = 0
    init(_ w: Int, _ h: Int, _ url: URL) throws {
        writer = try AVAssetWriter(outputURL: url, fileType: .mov)
        input = AVAssetWriterInput(mediaType: .video, outputSettings: [AVVideoCodecKey: AVVideoCodecType.proRes422, AVVideoWidthKey: w, AVVideoHeightKey: h])
        input.expectsMediaDataInRealTime = true
        writer.add(input)
    }
    func stream(_ s: SCStream, didOutputSampleBuffer sb: CMSampleBuffer, of type: SCStreamOutputType) {
        guard type == .screen, sb.isValid,
              let att = (CMSampleBufferGetSampleAttachmentsArray(sb, createIfNecessary: false) as? [[SCStreamFrameInfo: Any]])?.first,
              let st = att[.status] as? Int, SCFrameStatus(rawValue: st) == .complete else { return }
        if !started { writer.startWriting(); writer.startSession(atSourceTime: sb.presentationTimeStamp); started = true }
        if input.isReadyForMoreMediaData { input.append(sb); frames += 1 }
    }
}

let sem = DispatchSemaphore(value: 0)
Task {
    do {
        let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: false)
        guard let win = content.windows.first(where: {
            String($0.windowID) == which
                || ($0.owningApplication?.applicationName == which && $0.isOnScreen && $0.frame.width > 400)
        }) else { print("no window \(which)"); exit(1) }
        let filter = SCContentFilter(desktopIndependentWindow: win)
        let cfg = SCStreamConfiguration()
        let scale = 2
        cfg.width = Int(win.frame.width) * scale; cfg.height = Int(win.frame.height) * scale
        cfg.minimumFrameInterval = CMTime(value: 1, timescale: 60)
        cfg.showsCursor = false; cfg.queueDepth = 8
        cfg.pixelFormat = kCVPixelFormatType_32BGRA
        let rec = try Rec(cfg.width, cfg.height, out)
        let stream = SCStream(filter: filter, configuration: cfg, delegate: nil)
        try stream.addStreamOutput(rec, type: .screen, sampleHandlerQueue: DispatchQueue(label: "rec"))
        try await stream.startCapture()
        print("recording \(cfg.width)x\(cfg.height)"); fflush(stdout)
        try await Task.sleep(nanoseconds: UInt64(secs * 1e9))
        try await stream.stopCapture()
        rec.input.markAsFinished()
        await rec.writer.finishWriting()
        print("frames \(rec.frames) in \(secs) s, status \(rec.writer.status.rawValue)")
    } catch { print("error: \(error)") }
    sem.signal()
}
sem.wait()
